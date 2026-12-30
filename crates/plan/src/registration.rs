//! An intraoral scan brought onto the CBCT teeth: point pairs, then refined on the crowns only. The CBCT teeth never
//! move; the scan moves rigidly, its shape never changes. Freezing makes the place found its position zero.
use crate::case::{Case, Id, Object, Role, Shape, Zones};
use crate::{movement, params, record};
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::{Mesh, Progress, fit};
use rayon::prelude::*;
use std::sync::Arc;

record! {
    /// One pair: the point on the scan (in its own coordinates, so it follows it), and on the CBCT teeth.
    pub struct Pair { pub scan: DVec3 = DVec3::ZERO, pub teeth: Option<DVec3> = None }
}
record! {
    pub struct Fitted { pub mean: f64 = 0.0, pub rms: f64 = 0.0, pub p95: f64 = 0.0, pub rounds: usize = 0 }
}
record! {
    pub struct Registration {
        pub scan: Id = 0,
        /// Nothing chosen: found by itself.
        pub teeth: Option<Id> = None,
        pub bone: Option<Id> = None,
        pub pairs: Vec<Pair> = vec![],
        /// 1 for the scan's vertices used by the refinement.
        pub crowns: Zones = Zones::default(),
        pub points_rms: Option<f64> = None,
        pub fit: Option<Fitted> = None,
        pub frozen: bool = false,
        /// File coordinates -> position zero.
        pub file: DAffine3 = DAffine3::IDENTITY,
    }
}
record! {
    /// CBCT teeth whose crowns were taken from a scan, and what they were before.
    pub struct Fused {
        pub teeth: Id = 0,
        pub scan: Id = 0,
        pub original: Shape = Shape::default(),
        pub crowns: Zones = Zones::default(),
        pub exact: usize = 0,
        pub note: String = String::new(),
        pub mean: f64 = 0.0,
        pub p95: f64 = 0.0,
        pub max: f64 = 0.0,
    }
}

pub fn of(case: &Case, scan: Id) -> Registration { case.registrations.iter().find(|r| r.scan == scan).cloned().unwrap_or(Registration { scan, ..Default::default() }) }
pub fn of_mut(case: &mut Case, scan: Id) -> &mut Registration {
    let k = case.registrations.iter().position(|r| r.scan == scan).unwrap_or_else(|| { case.registrations.push(Registration { scan, ..Default::default() }); case.registrations.len() - 1 });
    &mut case.registrations[k]
}
pub fn count(z: &Zones) -> usize { z.0.iter().filter(|w| **w > 0.5).count() }
pub fn frozen(case: &Case, scan: Id) -> bool { case.registrations.iter().any(|r| r.scan == scan && r.frozen) }

fn boxed(o: &Object) -> (DVec3, DVec3) {
    let c: Vec<DVec3> = (0..8).map(|k| o.world(Vec3::new([o.mesh.min.x, o.mesh.max.x][k & 1], [o.mesh.min.y, o.mesh.max.y][k >> 1 & 1], [o.mesh.min.z, o.mesh.max.z][k >> 2]))).collect();
    (c.iter().copied().fold(DVec3::MAX, DVec3::min), c.iter().copied().fold(DVec3::MIN, DVec3::max))
}
fn shared(a: &Object, b: &Object) -> f64 { let (a, b) = (boxed(a), boxed(b)); (a.1.min(b.1) - a.0.max(b.0)).max(DVec3::ZERO).element_product() }

/// The CBCT teeth and bone this scan is brought onto: the ones chosen, else the arch of its name.
pub fn partners(case: &Case, scan: Id) -> (Option<Id>, Option<Id>) {
    let r = of(case, scan);
    let upper = case.occlusion.upper == Some(scan) || case.get(scan).is_some_and(|o| { let n = o.name.to_lowercase(); ["haut", "sup", "upper", "max"].iter().any(|w| n.contains(w)) });
    let of_arch = |o: &&Object| { let n = o.name.to_lowercase(); if upper { ["haut", "sup", "upper", "max"].iter().any(|w| n.contains(w)) } else { ["bas", "inf", "lower", "mand"].iter().any(|w| n.contains(w)) } };
    // Teeth named after the other arch are never proposed.
    let named = |o: &&Object| { let n = o.name.to_lowercase(); ["haut", "sup", "upper", "max", "bas", "inf", "lower", "mand"].iter().any(|w| n.contains(w)) };
    let teeth = r.teeth.or_else(|| case.of_role(Role::Teeth).find(of_arch).or_else(|| case.of_role(Role::Teeth).find(|o| !named(o))).map(|o| o.id));
    // Closed mouth: the box of the mandible, up to the coronoids, also holds the upper teeth.
    let bone = r.bone.or_else(|| { let t = case.at(teeth)?; case.of_role(Role::Bone).filter(|b| shared(b, t) > 0.0 && !if upper { crate::ortho::is_lower(&b.name) } else { crate::ortho::is_upper(&b.name) }).max_by(|a, b| shared(a, t).total_cmp(&shared(b, t))).map(|o| o.id) });
    (teeth, bone)
}

fn working(case: &Case, scan: Id) -> Result<&Object, String> {
    if frozen(case, scan) { return Err("Position dentaire initiale cannée : décannez-la pour refaire la superposition".into()); }
    if case.occlusion.upper == Some(scan) && case.occlusion.start.is_some() { return Err("L'arcade du haut est assise en occlusion : « Départ » (Assise de l'occlusion) avant de refaire la superposition".into()); }
    case.need(Some(scan), "l'empreinte")
}

/// First click on the scan, second on the CBCT teeth.
pub fn click(case: &mut Case, scan: Id, at: DVec3) -> Result<(), String> {
    let local = working(case, scan)?.pose.inverse().transform_point3(at);
    let r = of_mut(case, scan);
    match r.pairs.last_mut() { Some(p) if p.teeth.is_none() => p.teeth = Some(at), _ => r.pairs.push(Pair { scan: local, teeth: None }) }
    Ok(())
}
/// Is the next click on the scan?
pub fn starts(case: &Case, scan: Id) -> bool { of(case, scan).pairs.last().is_none_or(|p| p.teeth.is_some()) }

pub fn align(case: &mut Case, scan: Id) -> Result<String, String> {
    if case.occlusion.upper == Some(scan) { crate::occlusion::back_to_start(case); }
    let pose = working(case, scan)?.pose;
    let full: Vec<(DVec3, DVec3)> = of(case, scan).pairs.iter().filter_map(|p| Some((pose.transform_point3(p.scan), p.teeth?))).collect();
    if full.len() < 3 { return Err("Placez au moins 3 paires de points".into()); }
    let (a, b): (Vec<DVec3>, Vec<DVec3>) = full.into_iter().unzip();
    let m = fit::rigid(&a, &b, None);
    let rms = (a.iter().zip(&b).map(|(p, q)| m.transform_point3(*p).distance_squared(*q)).sum::<f64>() / a.len() as f64).sqrt();
    case.get_mut(scan).unwrap().pose = fit::as_rigid(&(m * pose));
    let r = of_mut(case, scan);
    (r.points_rms, r.fit) = (Some(rms), None);
    crate::occlusion::fill_molars(case);
    Ok(format!("Points superposés, écart {rms:.2} mm").replace('.', ","))
}

/// The CBCT teeth outside the bone and away from it, in patient coordinates: the crowns.
pub fn crown_region(case: &Case, scan: Id) -> Result<Mesh, String> {
    let (t, b) = partners(case, scan);
    let teeth = case.need(t, "les dents du CBCT")?;
    // Teeth segmented with their bone, or alone: the whole surface serves.
    let Some(bone) = case.at(b) else { return Ok(teeth.mesh.moved(&teeth.pose)) };
    let to = bone.pose.inverse() * teeth.pose;
    bone.mesh.bvh();
    let crown: Vec<bool> = teeth.mesh.verts.par_iter().map(|v| {
        let p = to.transform_point3(v.as_dvec3()).as_vec3();
        let n = bone.mesh.nearest(p);
        n.distance as f64 > params::REG_CROWN_BONE_CLEARANCE && (p - n.point).dot(bone.mesh.face_normal(n.tri)) > 0.0
    }).collect();
    Ok(teeth.mesh.part(|i| teeth.mesh.tris[i as usize].iter().all(|v| crown[*v as usize])).0.moved(&teeth.pose))
}

pub fn suggest(case: &mut Case, scan: Id) -> Result<String, String> {
    let region = crown_region(case, scan)?;
    if region.is_empty() { return Err("Aucune couronne trouvée hors de l'os : vérifiez les dents et l'os choisis".into()); }
    region.bvh();
    let o = case.need(Some(scan), "l'empreinte")?;
    let w: Vec<f32> = o.mesh.verts.par_iter().map(|v| region.nearest_within(o.world(*v).as_vec3(), params::REG_SUGGEST_DISTANCE as f32).is_some() as u8 as f32).collect();
    let z = Zones(Arc::new(w));
    let n = count(&z);
    of_mut(case, scan).crowns = z;
    if n == 0 { return Err("Aucun point de l'empreinte près des couronnes du CBCT : superposez d'abord par points".into()); }
    Ok(format!("Couronnes proposées : {n} points"))
}

/// Refine on the crowns, then measure on all of them, against the whole teeth.
pub fn refine(case: &mut Case, scan: Id, p: &Progress) -> Result<String, String> {
    if case.occlusion.upper == Some(scan) { crate::occlusion::back_to_start(case); }
    working(case, scan)?;
    let r = of(case, scan);
    if count(&r.crowns) < 100 { return Err("Choisissez d'abord les couronnes (Proposer)".into()); }
    p.say("Superposition sur les couronnes");
    let region = crown_region(case, scan)?;
    region.bvh();
    let o = case.get(scan).unwrap();
    let used: Vec<DVec3> = o.mesh.verts.iter().zip(r.crowns.0.iter()).filter(|(_, w)| **w > 0.5).map(|(v, _)| v.as_dvec3()).collect();
    let sample: Vec<DVec3> = if used.len() <= params::ICP_SAMPLES { used.clone() } else { (0..params::ICP_SAMPLES).map(|k| used[k * used.len() / params::ICP_SAMPLES]).collect() };
    let mut pose = o.pose;
    let mut rounds = 0;
    for k in 1..=params::ICP_MAX_ITERATIONS {
        p.check()?;
        p.set(k as f32 / params::ICP_MAX_ITERATIONS as f32);
        rounds = k;
        let found: Vec<(DVec3, DVec3, DVec3)> = sample.par_iter().filter_map(|v| {
            let q = pose.transform_point3(*v);
            let n = region.nearest_within(q.as_vec3(), params::ICP_MAX_PAIR_DISTANCE as f32)?;
            Some((q, n.point.as_dvec3(), region.face_normal(n.tri).as_dvec3()))
        }).collect();
        if found.len() < 10 { return Err("L'empreinte est trop loin des dents : superposez d'abord par points".into()); }
        let mut d: Vec<f64> = found.iter().map(|f| f.0.distance(f.1)).collect();
        d.sort_by(f64::total_cmp);
        let limit = (3.0 * (d[d.len() / 2] + d[(d.len() - 1) / 2]) / 2.0).max(0.2); // gingiva and artefacts left out
        let kept: Vec<_> = found.into_iter().filter(|f| f.0.distance(f.1) <= limit).map(|f| (f.0, f.1, f.2, 1.0)).collect();
        let step = fit::to_planes(&kept);
        let next = fit::as_rigid(&(step * pose));
        let moved = sample.iter().step_by(97).map(|v| next.transform_point3(*v).distance(pose.transform_point3(*v))).fold(0.0, f64::max);
        pose = next;
        if moved < 1e-4 { break; }
    }
    let t = case.at(partners(case, scan).0).unwrap();
    let to = t.pose.inverse() * pose;
    t.mesh.bvh();
    let mut d: Vec<f64> = used.par_iter().map(|v| t.mesh.nearest(to.transform_point3(*v).as_vec3()).distance as f64).collect();
    d.sort_by(f64::total_cmp);
    let f = summary(&d, rounds);
    let said = format!("Écart moyen {:.2} mm, 95 % sous {:.2} mm", f.mean, f.p95).replace('.', ",");
    let o = case.get_mut(scan).unwrap();
    (o.pose, o.locked) = (pose, true);
    of_mut(case, scan).fit = Some(f);
    Ok(said)
}
/// Of sorted distances.
pub fn summary(d: &[f64], rounds: usize) -> Fitted {
    let n = d.len().max(1) as f64;
    let at = 0.95 * (n - 1.0); // as numpy: between two values
    let p95 = d.get(at as usize).map_or(0.0, |a| a + (d.get(at as usize + 1).unwrap_or(a) - a) * at.fract());
    Fitted { mean: d.iter().sum::<f64>() / n, rms: (d.iter().map(|x| x * x).sum::<f64>() / n).sqrt(), p95, rounds }
}

/// The crowns of the scan in three surfaces, by distance to the CBCT teeth, and the rest: (surfaces, their colours).
pub fn map(case: &Case, scan: Id) -> Option<Vec<(Mesh, [f32; 4])>> {
    let (o, t) = (case.get(scan)?, case.at(partners(case, scan).0)?);
    let r = of(case, scan);
    if r.crowns.0.len() != o.mesh.verts.len() { return None; }
    let to = movement::preop(case, t).inverse() * movement::preop(case, o);
    t.mesh.bvh();
    let d: Vec<f64> = o.mesh.verts.par_iter().zip(r.crowns.0.par_iter()).map(|(v, w)| if *w > 0.5 { t.mesh.nearest(to.transform_point3(v.as_dvec3()).as_vec3()).distance as f64 } else { -1.0 }).collect();
    let of_tri = |i: u32| { let l = o.mesh.tris[i as usize].map(|v| d[v as usize]); if l.iter().any(|x| *x < 0.0) { 3 } else { let m = l.into_iter().fold(0.0, f64::max); if m <= params::REG_TARGET_ERROR { 0 } else if m <= params::REG_WARN_ERROR { 1 } else { 2 } } };
    Some((0..4).map(|k| (o.mesh.part(|i| of_tri(i) == k).0, [crate::analysis::BANDS[2], crate::analysis::BANDS[1], crate::analysis::BANDS[0], [0.6, 0.6, 0.6, 1.0]][k])).collect())
}

pub fn reset(case: &mut Case, scan: Id) -> Result<(), String> {
    working(case, scan)?;
    case.get_mut(scan).unwrap().pose = DAffine3::IDENTITY;
    let r = of_mut(case, scan);
    (r.points_rms, r.fit) = (None, None);
    Ok(())
}

/// "Canner": the same rigid motion given to every vertex; from now on the scan is at home where it is.
pub fn freeze(case: &mut Case, scan: Id) -> Result<String, String> {
    if case.occlusion.upper == Some(scan) { crate::occlusion::back_to_start(case); }
    let o = working(case, scan)?;
    let r = of(case, scan);
    if r.fit.is_none() && r.points_rms.is_none() { return Err("Superposez d'abord l'empreinte sur les dents du CBCT".into()); }
    let (pose, name) = (fit::as_rigid(&o.pose), o.name.clone());
    let mesh = o.mesh.moved(&pose);
    // Copies made of it keep their place.
    let o = case.get_mut(scan).unwrap();
    (o.mesh, o.pose, o.locked) = (mesh.into(), DAffine3::IDENTITY, true);
    let r = of_mut(case, scan);
    for p in &mut r.pairs { p.scan = pose.transform_point3(p.scan); }
    r.file = pose * r.file;
    r.frozen = true;
    crate::occlusion::baked(case, scan, &pose);
    crate::occlusion::fill_molars(case);
    Ok(format!("{name} : position dentaire initiale cannée"))
}
pub fn unfreeze(case: &mut Case, scan: Id) { of_mut(case, scan).frozen = false; }

// --- Crowns of the scan given to the CBCT teeth

pub fn fused(case: &Case, teeth: Id) -> Option<&Fused> { case.fused.iter().find(|f| f.teeth == teeth) }

pub fn fuse(case: &mut Case, scan: Id, p: &Progress) -> Result<String, String> {
    let r = of(case, scan);
    if !r.frozen { return Err("Cannez d'abord la position dentaire initiale".into()); }
    if count(&r.crowns) < 100 { return Err("Il faut les couronnes de l'empreinte (étape 2)".into()); }
    let (s, t) = (case.get(scan).ok_or("Empreinte introuvable")?, case.need(partners(case, scan).0, "les dents du CBCT")?);
    let (teeth, name) = (t.id, t.name.clone());
    let original = fused(case, teeth).map_or(t.mesh.clone(), |f| f.original.clone());
    let out = crate::fusion::fuse(&s.mesh, &r.crowns.0, &(movement::preop(case, t).inverse() * movement::preop(case, s)), &original, p)?;
    let f = Fused { teeth, scan, original, crowns: Zones(Arc::new(out.crowns)), exact: out.exact, note: out.note, mean: out.fit.mean, p95: out.fit.p95, max: out.max };
    let said = format!("{name} : couronnes de l'empreinte, écart moyen {:.3} mm, 95 % sous {:.3} mm", f.mean, f.p95).replace('.', ",");
    case.fused.retain(|x| x.teeth != teeth);
    case.fused.push(f);
    case.get_mut(teeth).unwrap().mesh = out.mesh.into();
    case.get_mut(scan).unwrap().visible = false;
    Ok(said)
}
pub fn restore(case: &mut Case, teeth: Id) -> Result<(), String> {
    let k = case.fused.iter().position(|f| f.teeth == teeth).ok_or("Ces dents sont déjà celles du CBCT")?;
    let f = case.fused.remove(k);
    if let Some(o) = case.get_mut(teeth) { o.mesh = f.original; }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::Editor;
    use kernel::glam::DQuat;
    use kernel::shapes::sphere;

    /// A row of teeth (bumpy balls) half in a bone, and a finer scan of the crowns, out of place.
    pub fn arch() -> (Case, Id, DAffine3) {
        let mut c = Case::default();
        let places: Vec<Vec3> = (0..8).map(|k| { let a = (k as f32 - 3.5) * 0.36; Vec3::new(26.0 * a.sin(), -26.0 * a.cos(), 0.0) }).collect();
        let tooth = |at: Vec3, n: usize, k: usize| { let m = sphere(Vec3::ZERO, 4.0, n); Mesh::new(m.verts.iter().map(|v| { let d = v.normalize_or_zero(); at + *v * (1.0 + 0.10 * (3.0 * d.x + k as f32).sin() * (4.0 * d.y).cos() + 0.06 * (5.0 * d.z + 2.0 * d.x).sin()) }).collect(), m.tris.clone()) };
        let teeth: Vec<Mesh> = places.iter().enumerate().map(|(k, p)| tooth(*p, 24, k)).collect();
        let fine: Vec<Mesh> = places.iter().enumerate().map(|(k, p)| tooth(*p, 60, k)).collect();
        c.add("Dents du bas", Role::Teeth, Mesh::joined(&teeth));
        c.add("Mandibule", Role::Bone, kernel::shapes::slab(DVec3::new(0.0, -15.0, -10.5), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(80.0, 50.0, 19.0)));
        let all = Mesh::joined(&fine);
        let scan = all.part(|t| all.corners(t).iter().all(|v| v.z > 0.4)).0;
        let away = DAffine3::from_rotation_translation(DQuat::from_axis_angle(DVec3::new(0.3, 1.0, 0.4).normalize(), 0.7), DVec3::new(60.0, 12.0, -40.0));
        let id = c.add("Empreinte du bas", Role::Scan, scan.moved(&away)).id;
        (c, id, away)
    }

    /// Seated in occlusion, the scan still gives its crowns where the CBCT has them.
    #[test]
    fn crowns_come_from_the_start_not_from_the_occlusion() {
        let (mut c, id, away) = arch();
        let p = Progress::default();
        c.get_mut(id).unwrap().pose = away.inverse();
        suggest(&mut c, id).unwrap();
        refine(&mut c, id, &p).unwrap();
        freeze(&mut c, id).unwrap();
        let teeth = c.named("Dents du bas").map(|o| o.id);
        of_mut(&mut c, id).teeth = teeth; // whatever arch the scan is said to be
        let mut seated = c.clone();
        let home = c.get(id).unwrap().pose;
        (seated.occlusion.upper, seated.occlusion.start) = (Some(id), Some(home));
        seated.get_mut(id).unwrap().pose = DAffine3::from_translation(DVec3::new(0.5, -3.0, 2.0)) * home;
        for c in [&mut c, &mut seated] { fuse(c, id, &p).unwrap(); }
        let at = |c: &Case| { let t = partners(c, id).0.unwrap(); (fused(c, t).unwrap().max, c.get(t).unwrap().mesh.volume()) };
        assert!((at(&c).0 - at(&seated).0).abs() < 1e-9 && (at(&c).1 - at(&seated).1).abs() < 1e-6, "{:?} {:?}", at(&c), at(&seated));
    }

    /// The mouth closed, the mandible's box also holds the upper teeth.
    #[test]
    fn the_upper_scan_does_not_take_the_mandible() {
        let (mut c, _, _) = arch();
        let teeth = c.add("Dents du haut", Role::Teeth, sphere(Vec3::new(0.0, -20.0, -8.0), 4.0, 12)).id;
        let bone = c.add("Maxillaire", Role::Bone, sphere(Vec3::new(0.0, -20.0, -3.0), 5.0, 12)).id;
        let scan = c.add("Empreinte du haut", Role::Scan, sphere(Vec3::ZERO, 4.0, 12)).id;
        assert_eq!(partners(&c, scan), (Some(teeth), Some(bone)));
    }

    #[test]
    fn a_scan_comes_back_to_its_teeth() {
        let (mut c, id, away) = arch();
        let p = Progress::default();
        assert!(align(&mut c, id).is_err() && refine(&mut c, id, &p).is_err());
        // Three pairs, clicked half a millimetre wrong.
        for (k, q) in [DVec3::new(-20.0, -12.0, 3.0), DVec3::new(0.0, -26.0, 4.0), DVec3::new(20.0, -13.0, 3.0), DVec3::new(9.0, -24.0, 4.0)].into_iter().enumerate() {
            assert!(starts(&c, id));
            click(&mut c, id, away.transform_point3(q)).unwrap();
            assert!(!starts(&c, id));
            click(&mut c, id, q + DVec3::new([0.5, -0.4, 0.3, -0.5][k], 0.3, 0.2)).unwrap();
        }
        align(&mut c, id).unwrap();
        suggest(&mut c, id).unwrap();
        println!("{}", refine(&mut c, id, &p).unwrap());
        // Every vertex back where it was, but for the coarseness of the CBCT teeth.
        let err = |c: &Case| { let o = c.get(id).unwrap(); let r = of(c, id); let m = o.pose * r.file * away; [DVec3::X * 26.0, DVec3::Y * -26.0, DVec3::Z * 5.0].iter().map(|p| m.transform_point3(*p).distance(*p)).fold(0.0, f64::max) };
        assert!(err(&c) < 0.05, "{}", err(&c));
        assert!(of(&c, id).fit.unwrap().mean < 0.1);
        assert!(map(&c, id).unwrap()[0].0.tris.len() > 100);
        freeze(&mut c, id).unwrap();
        assert!(c.get(id).unwrap().pose == DAffine3::IDENTITY && err(&c) < 0.05);
        assert!(align(&mut c, id).unwrap_err().contains("cannée") && reset(&mut c, id).is_err());
        // Saved and read back.
        let mut e = Editor::new(c.clone());
        e.edit("x", |c| { unfreeze(c, id); Ok(()) }).unwrap();
        let back = crate::file::from_bytes(&crate::file::to_bytes(&c, &p).unwrap()).unwrap();
        assert_eq!(back.registrations[0].pairs, c.registrations[0].pairs);
    }

    #[test]
    fn crowns_given_to_the_teeth() {
        let (mut c, id, away) = arch();
        let p = Progress::default();
        c.get_mut(id).unwrap().pose = away.inverse();
        suggest(&mut c, id).unwrap();
        refine(&mut c, id, &p).unwrap();
        assert!(fuse(&mut c, id, &p).is_err());
        freeze(&mut c, id).unwrap();
        let teeth = c.named("Dents du bas").unwrap().id;
        let before = c.get(teeth).unwrap().mesh.clone();
        println!("{}", fuse(&mut c, id, &p).unwrap());
        let f = fused(&c, teeth).unwrap().clone();
        println!("exact {} note {:?} max {}", f.exact, f.note, f.max);
        let after = c.get(teeth).unwrap().mesh.clone();
        assert!(f.exact > 1000, "{}", f.note);
        assert!(kernel::repair::is_closed(&after.tris));
        assert!(f.mean < 0.02);
        // The roots have not moved: every vertex well below the crowns is still there.
        let there: std::collections::BTreeSet<[u32; 3]> = after.verts.iter().map(|v| v.to_array().map(f32::to_bits)).collect();
        assert!(before.verts.iter().filter(|v| v.z < -1.5).all(|v| there.contains(&v.to_array().map(f32::to_bits))));
        let b = crate::file::from_bytes(&crate::file::to_bytes(&c, &p).unwrap()).unwrap();
        assert_eq!(b.fused[0].original.tris, before.tris);
        restore(&mut c, teeth).unwrap();
        assert!(c.get(teeth).unwrap().mesh == before);
    }
}
