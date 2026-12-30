//! Printed models: a scan closed on a flat base, the teeth and their bone in one solid, and the bite's own opinion of
//! the occlusion. The scan, the bone and the teeth themselves never change.
use crate::case::{Case, Id, Object, Role};
use crate::params::*;
use crate::splint::fr;
use crate::{ortho, parts, record};
use kernel::cloud::Cloud;
use kernel::glam::{DAffine3, DMat3, DVec3, Vec3};
use kernel::{Mesh, Progress, base, fit, solid};
use rayon::prelude::*;

record! {
    /// One scan's model: its settings, and what was done.
    pub struct Dental {
        pub scan: Id = 0,
        pub id: Option<Id> = None,
        pub height: f64 = MODEL_HEIGHT, pub fringe: f64 = MODEL_FRINGE, pub outline: usize = MODEL_OUTLINE_SMOOTH,
        pub band: f64 = MODEL_TEETH_BAND, pub radius: f64 = MODEL_TEETH_RADIUS,
        pub palate: bool = true, pub bar: bool = true, pub bar_diameter: f64 = MODEL_BAR_DIAMETER, pub flip: bool = false,
        /// The surgeon's own answer: the upper arch, or the lower one. None: said by the name.
        pub upper: Option<bool> = None,
        /// Towards the teeth, in the model's own coordinates; and what the last build found.
        pub up: DVec3 = DVec3::Z,
        pub kept: usize = 0, pub removed: usize = 0, pub patched: usize = 0, pub protected: usize = 0, pub lost: usize = 0, pub lost_edge: usize = 0,
        pub full: bool = false, pub no_palate: bool = false, pub barred: bool = false, pub joined: bool = false, pub done_height: f64 = 0.0,
        /// The cuts of its segments.
        pub cuts: Vec<crate::pieces::Mark> = vec![],
        /// Why the last build failed: the model shown is that of the settings before.
        pub error: String = String::new(),
    }
}
record! {
    pub struct Bite {
        pub objects: Vec<Id> = vec![], pub poses: Vec<DAffine3> = vec![],
        /// Where the bite fits both arches at once.
        pub pose: DAffine3 = DAffine3::IDENTITY,
        pub together: f64 = 0.0, pub upper: f64 = 0.0, pub lower: f64 = 0.0,
        pub gap: Option<f64> = None, pub angle: f64 = 0.0,
        pub ok: bool = false,
    }
}
record! {
    pub struct Model {
        pub scan: Option<Id> = None,
        pub made: Vec<Dental> = vec![],
        pub bite: Option<Id> = None, pub upper: Option<Id> = None, pub lower: Option<Id> = None,
        pub checked: Option<Bite> = None,
        pub ghost: bool = true,
        pub pin_lower: Option<Id> = None, pub pin_upper: Option<Id> = None,
        pub bone: Option<Id> = None, pub teeth: Option<Id> = None, pub gap: f64 = TOOTH_BONE_GAP,
        pub merged: Option<Id> = None,
    }
}

const BITE_WORDS: [&str; 4] = ["bite", "byte", "occlu", "mordu"];
pub fn is_bite(name: &str) -> bool { let n = name.to_lowercase(); BITE_WORDS.iter().any(|w| n.contains(w)) }

// --- One scan, one model

/// The scan chosen in the panel, else the first arch without a model.
pub fn scan(case: &Case) -> Option<Id> {
    let is = |o: &&Object| o.role == Role::Scan && !is_bite(&o.name);
    case.at(case.model.scan).filter(is).or_else(|| case.of_role(Role::Scan).filter(is).find(|o| of(case, o.id).id.is_none())).or_else(|| case.of_role(Role::Scan).find(is)).map(|o| o.id)
}
/// Its settings, with the model only if it is still there.
pub fn of(case: &Case, scan: Id) -> Dental {
    let mut d = case.model.made.iter().find(|d| d.scan == scan).cloned().unwrap_or(Dental { scan, ..Default::default() });
    if case.at(d.id).is_none() { d.id = None; }
    d
}
fn put(case: &mut Case, d: Dental) { match case.model.made.iter_mut().find(|x| x.scan == d.scan) { Some(x) => *x = d, None => case.model.made.push(d) } }

/// The upper arch (true) or the lower one, once it is known.
pub fn side(case: &Case, scan: Id) -> Option<bool> {
    let name = &case.get(scan)?.name;
    of(case, scan).upper.or_else(|| {
        let is = |l: [Option<Id>; 2], by: fn(&str) -> bool| l.contains(&Some(scan)) || by(name);
        if is([case.model.upper, case.occlusion.upper], ortho::is_upper) { Some(true) } else { is([case.model.lower, case.occlusion.lower], ortho::is_lower).then_some(false) }
    })
}
/// An object of the scene becomes a scan to close, whatever its file was called.
pub fn adopt(case: &mut Case, id: Id) -> Result<String, String> {
    let o = case.get_mut(id).ok_or("Objet introuvable")?;
    if kernel::repair::is_closed(&o.mesh.tris) { return Err(format!("« {} » est déjà fermé : ce n'est pas une empreinte", o.name)); }
    if !matches!(o.role, Role::Other | Role::Part) { return Err(format!("« {} » a déjà un autre rôle", o.name)); }
    (o.role, o.color, o.visible) = (Role::Scan, Role::Scan.color(), true);
    let t = format!("« {} » : utilisé comme empreinte", o.name);
    case.model.scan = Some(id);
    Ok(t)
}
/// Objects that may be scans nobody recognised by their names.
pub fn unknown(case: &Case) -> Vec<Id> { case.objects.iter().filter(|o| matches!(o.role, Role::Other | Role::Part) && o.visible && !o.locked && o.part.is_none() && o.made_by.is_empty() && !o.mesh.is_empty()).map(|o| o.id).collect() }

/// The closed surface, with or without its bar.
pub fn build(case: &Case, scan: Id, bar: bool) -> Result<(Mesh, base::Report, DVec3), String> {
    let d = of(case, scan);
    let o = case.get(scan).filter(|o| o.role == Role::Scan || !kernel::repair::is_closed(&o.mesh.tris)).ok_or("Choisissez d'abord une surface ouverte (un scan d'arcade)")?;
    let known = case.frame.map(|_| o.pose.inverse().transform_vector3(case.axes()[2]).normalize());
    let up = base::occlusal(&o.mesh, known) * if d.flip { -1.0 } else { 1.0 };
    let side = side(case, scan);
    let (upper, lower) = (side == Some(true), side == Some(false));
    let rules = base::Rules {
        height: d.height, fringe: d.fringe, teeth_band: d.band, teeth_radius: d.radius, outline_smooth: d.outline, scrap: MODEL_SCRAP_FRACTION,
        bar: (bar && d.bar).then_some(d.bar_diameter), palate: d.palate || lower, upper, lower, min_wall: MODEL_MIN_WALL, spread: MODEL_OCCLUSAL_SPREAD,
        smooth_max: MODEL_OUTLINE_SMOOTH_MAX, pinch: MODEL_PINCH_MAX, under_palate: MODEL_UNDER_PALATE, palate_margin: MODEL_PALATE_MARGIN,
        bar_inset: MODEL_BAR_INSET, bar_max_inset: MODEL_BAR_MAX_INSET, reattach: MODEL_REATTACH_RINGS,
    };
    base::build(&o.mesh, up, &rules).map(|(m, r)| (m, r, up))
}

pub fn make(case: &mut Case, scan: Id, p: &Progress) -> Result<String, String> {
    let mut d = of(case, scan);
    if !crate::pieces::segments_of(case, scan).is_empty() { return Err("Annulez d'abord la séparation en segments".into()); }
    p.say("Fermeture du scan en modèle");
    let o = case.get(scan).ok_or("Choisissez d'abord une surface ouverte (un scan d'arcade)")?;
    let (mesh, r, up) = match build(case, scan, true) { Ok(x) => x, Err(e) => { d.error = e.clone(); if d.id.is_some() { put(case, d); return Ok(format!("Modèle pas à jour : {e}")); } return Err(e); } };
    p.check()?;
    let (pose, name) = (o.pose, format!("Modèle {}", o.name));
    (d.up, d.kept, d.removed, d.patched, d.protected, d.lost, d.lost_edge) = (up, r.kept, r.removed, r.patched, r.protected, r.lost, r.lost_edge);
    (d.full, d.no_palate, d.barred, d.joined, d.done_height, d.error) = (r.palate, r.palate_removed, r.bar.is_some(), r.anchored && r.pieces == 1, r.height, String::new());
    match d.id {
        // Its texts, holes and pins follow the new surface.
        Some(id) => { parts::set_base(case, id, mesh)?; let o = case.get_mut(id).unwrap(); (o.pose, o.visible) = (pose, true); }
        None => { let o = case.add(&name, Role::Model, mesh); o.pose = pose; d.id = Some(o.id); if let Some(s) = case.get_mut(scan) { s.visible = false; } }
    }
    case.model.scan = Some(scan);
    put(case, d);
    Ok(format!("{name} : fermé, prêt à vérifier"))
}
/// Change a setting: an existing model is made again.
pub fn set(case: &mut Case, scan: Id, change: impl FnOnce(&mut Dental)) { let mut d = of(case, scan); change(&mut d); case.model.scan = Some(scan); put(case, d); }
/// Has the scan moved since?
pub fn moved(case: &Case, d: &Dental) -> bool { match (case.get(d.scan), case.at(d.id)) { (Some(s), Some(m)) => !s.pose.abs_diff_eq(m.pose, 1e-5), _ => false } }

// --- Pins between two models

pub fn pin_models(case: &Case) -> (Option<Id>, Option<Id>) {
    let whole = |o: &&Object| o.made_by != crate::pieces::MAKER && !is_bite(&o.name);
    let made = |up: bool| case.model.made.iter().filter(|d| side(case, d.scan) == Some(up)).find_map(|d| case.at(d.id)).map(|o| o.id);
    let by = |f: fn(&str) -> bool| made(f("haut")).or_else(|| case.of_role(Role::Model).filter(whole).find(|o| f(&o.name)).map(|o| o.id));
    (case.at(case.model.pin_lower).map(|o| o.id).or_else(|| by(ortho::is_lower)), case.at(case.model.pin_upper).map(|o| o.id).or_else(|| by(ortho::is_upper)))
}
/// Base plane of a model where it is: (a point of it, direction to the teeth).
pub fn floor(case: &Case, id: Id) -> Option<(DVec3, DVec3)> {
    let o = case.get(id)?;
    let up = case.model.made.iter().find(|d| d.id == Some(id)).map(|d| d.up).unwrap_or(o.pose.inverse().transform_vector3(case.axes()[2])).normalize();
    let m = parts::base(o);
    let low = m.verts.iter().map(|v| v.as_dvec3()).min_by(|a, b| a.dot(up).total_cmp(&b.dot(up)))?;
    Some((o.pose.transform_point3(low), o.pose.transform_vector3(up).normalize()))
}

// --- Teeth and bone in one solid

pub fn sources(case: &Case) -> (Option<Id>, Option<Id>) {
    let m = &case.model;
    let bone = case.at(m.bone).or_else(|| case.of_role(Role::Bone).find(|o| ortho::is_lower(&o.name))).map(|o| o.id);
    let teeth = case.at(m.teeth).or_else(|| case.of_role(Role::Teeth).find(|o| ortho::is_lower(&o.name))).map(|o| o.id);
    (bone, teeth)
}
pub fn merge(case: &mut Case, p: &Progress) -> Result<String, String> {
    let (b, t) = sources(case);
    if b == t { return Err("Choisissez un os et des dents".into()); }
    let (bone, teeth) = (case.need(b, "l'os")?, case.need(t, "les dents (avec leurs racines)")?);
    let gap = case.model.gap;
    p.say("Préparation de l'os et des dents");
    let sound = |o: &Object| solid::sound(&o.placed(), TOOTH_BONE_MIN_PIECE).map_err(|e| format!("{} : {e} (il faut un volume fermé, pas une empreinte)", o.name));
    let (sb, st) = rayon::join(|| sound(bone), || sound(teeth));
    let (sb, st) = (sb?, st?);
    p.check()?;
    p.set(0.2);
    p.say("Remplissage autour des racines");
    let filler = solid::between(&sb.mesh(), &st.mesh(), gap, TOOTH_BONE_VOXEL)?.ok_or_else(|| format!("{} et {} sont à plus de {} mm l'un de l'autre : vérifiez les deux objets choisis, ou augmentez l'espace comblé", teeth.name, bone.name, fr(gap, 1)))?;
    p.check()?;
    p.set(0.8);
    p.say("Union");
    let shared = sb.apply(solid::Op::Intersection, &st)?.volume();
    let all = solid::Solid::union_all(&[sb.clone(), solid::sound(&filler, TOOTH_BONE_VOXEL.powi(3))?, st.clone()]);
    if all.volume() < TOOTH_BONE_VOLUME_MIN * (sb.volume() + st.volume() - shared) { return Err("L'union n'a pas fonctionné (volume trop petit) : rien n'a été créé".into()); }
    let made = solid::sound(&all.finish()?.mesh, TOOTH_BONE_MIN_PIECE)?.finish()?;
    let (name, color) = (format!("{} + dents", bone.name), bone.color);
    let (ids, pieces) = ([bone.id, teeth.id], made.pieces);
    let id = match case.at(case.model.merged).map(|o| o.id) {
        Some(id) => { parts::set_base(case, id, made.mesh)?; case.get_mut(id).unwrap().visible = true; id }
        None => { let o = case.add(&name, Role::Model, made.mesh); o.color = color; o.id }
    };
    case.model.merged = Some(id);
    for i in ids { case.get_mut(i).unwrap().visible = false; }
    Ok(if pieces == 1 { format!("{name} : un seul volume fermé") } else { format!("{name} : {pieces} morceaux séparés, à vérifier") })
}

// --- What the bite says of the occlusion

pub fn bite_scans(case: &Case) -> [Option<Id>; 3] {
    let m = &case.model;
    let scan = |id: Option<Id>, f: &dyn Fn(&str) -> bool| case.at(id).or_else(|| case.of_role(Role::Scan).find(|o| f(&o.name))).map(|o| o.id);
    [scan(m.bite, &is_bite), scan(m.upper.or(case.occlusion.upper), &|n| ortho::is_upper(n) && !is_bite(n)), scan(m.lower.or(case.occlusion.lower), &|n| ortho::is_lower(n) && !is_bite(n))]
}
pub fn stale(case: &Case, b: &Bite) -> bool {
    let now = bite_scans(case);
    now.iter().map(|i| i.unwrap_or(0)).ne(b.objects.iter().copied()) || b.objects.iter().zip(&b.poses).any(|(i, p)| case.get(*i).is_none_or(|o| !o.pose.abs_diff_eq(*p, 1e-5)))
}

/// Bring points onto a surface (point to plane). With `trim`, only that share of the closest pairs pulls.
fn onto(m: &[&Mesh], local: &[DVec3], mut pose: DAffine3, rounds: usize, reach: f64, trim: Option<f64>) -> DAffine3 {
    for _ in 0..rounds {
        let found: Vec<(DVec3, DVec3, DVec3, f64)> = local.iter().filter_map(|v| {
            let q = pose.transform_point3(*v);
            let (k, n) = m.iter().filter_map(|s| s.nearest_within(q.as_vec3(), reach as f32).map(|n| (*s, n))).min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))?;
            Some((q, n.point.as_dvec3(), k.face_normal(n.tri).as_dvec3(), q.distance(n.point.as_dvec3())))
        }).collect();
        if found.len() < 12 { break; }
        let mut d: Vec<f64> = found.iter().map(|f| f.3).collect();
        d.sort_by(f64::total_cmp);
        let limit = match trim { Some(t) => d[((d.len() - 1) as f64 * t) as usize], None => (3.0 * d[d.len() / 2]).max(0.05) };
        let step = fit::to_planes(&found.iter().filter(|f| f.3 <= limit).map(|f| (f.0, f.1, f.2, 1.0)).collect::<Vec<_>>());
        let c = pose.transform_point3(local[0]);
        let next = fit::as_rigid(&(step * pose));
        let still = next.transform_point3(local[0]).distance(c) < 1e-5 && next.transform_point3(local[local.len() / 2]).distance(pose.transform_point3(local[local.len() / 2])) < 1e-5;
        pose = next;
        if still { break; }
    }
    pose
}
fn axes_of(p: &[DVec3]) -> (DVec3, [DVec3; 3]) {
    let c = p.iter().sum::<DVec3>() / p.len().max(1) as f64;
    let mut a = [[0.0; 3]; 3];
    for q in p { let d = (*q - c).to_array(); for i in 0..3 { for j in 0..3 { a[i][j] += d[i] * d[j]; } } }
    let e = fit::eigen(a);
    (c, [e[0].1.into(), e[1].1.into(), e[2].1.into()])
}

/// The bite is a picture of the side of the intercuspation: a strip of upper teeth and a strip of lower teeth taken
/// together. Fitted on both arches, then each strip on its own arch: in the right occlusion both give the same place.
pub fn check_bite(case: &mut Case, p: &Progress) -> Result<String, String> {
    let ids = bite_scans(case);
    let missing: Vec<&str> = ["le STL Bite", "l'arcade du haut", "l'arcade du bas"].into_iter().zip(ids).filter(|x| x.1.is_none()).map(|x| x.0).collect();
    if !missing.is_empty() { return Err(format!("Introuvable : {} (choisissez-le dans le panneau)", missing.join(", "))); }
    let ids = ids.map(Option::unwrap);
    p.say("Recherche de la place du bite");
    let objects = ids.map(|i| case.get(i).unwrap());
    let (upper, lower) = (objects[1].placed(), objects[2].placed());
    let both = [&upper, &lower];
    for m in both { m.bvh(); }
    let some = |v: &[Vec3], n: usize| -> Vec<DVec3> { let n = n.min(v.len()); (0..n).map(|k| v[k * v.len() / n].as_dvec3()).collect() };
    let (coarse, fine) = (some(&objects[0].mesh.verts, 300), some(&objects[0].mesh.verts, 3000));
    if fine.len() < 100 { return Err("Le STL Bite est vide".into()); }
    let share = |pose: &DAffine3, l: &[DVec3]| l.iter().filter(|v| { let q = pose.transform_point3(**v).as_vec3(); both.iter().any(|m| m.nearest_within(q, BITE_INLIER as f32).is_some()) }).count() as f64 / l.len() as f64;

    // Starts spread over the arches: the bite's length along the arch, its height or its thickness across it, both ways.
    let sample: Vec<DVec3> = [some(&upper.verts, 2000), some(&lower.verts, 2000)].concat();
    let up = axes_of(&sample).1[2];
    let (centre, bite) = axes_of(&fine);
    let mut spots = vec![sample[0]];
    let mut far: Vec<f64> = sample.iter().map(|q| q.distance(sample[0])).collect();
    while spots.len() < BITE_SEARCH_SPOTS {
        let k = (0..far.len()).max_by(|a, b| far[*a].total_cmp(&far[*b])).unwrap();
        spots.push(sample[k]);
        for (f, q) in far.iter_mut().zip(&sample) { *f = f.min(q.distance(sample[k])); }
    }
    let cloud = Cloud::new(sample.iter().map(|q| q.as_vec3()).collect());
    let mut starts = vec![];
    for s in &spots {
        let l: Vec<DVec3> = cloud.within(s.as_vec3(), BITE_NEIGHBOURHOOD as f32).into_iter().map(|i| { let q = sample[i as usize]; q - up * q.dot(up) }).collect();
        if l.len() < 10 { continue; }
        let along = axes_of(&l).1[0];
        for h in [1, 2] { for a in [1.0, -1.0] { for b in [1.0, -1.0] {
            let from = DMat3::from_cols(bite[0], bite[h], bite[0].cross(bite[h]));
            let (x, y) = (along * a, (up - along * up.dot(along)).normalize() * b);
            let turn = DMat3::from_cols(x, y, x.cross(y)) * from.transpose();
            starts.push(DAffine3::from_translation(*s) * DAffine3::from_mat3(turn) * DAffine3::from_translation(-centre));
        } } }
    }
    let done = std::sync::atomic::AtomicUsize::new(0);
    let mut tries: Vec<(f64, DAffine3)> = starts.par_iter().filter_map(|s| {
        p.check().ok()?;
        let m = onto(&both, &coarse, *s, 12, 4.0, Some(0.8));
        p.set(0.7 * done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f32 / starts.len() as f32);
        Some((share(&m, &coarse), m))
    }).collect();
    p.check()?;
    tries.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (together, best) = tries[..tries.len().min(6)].par_iter().map(|t| { let m = onto(&both, &fine, t.1, 25, 2.0, Some(0.8)); (share(&m, &fine), m) }).max_by(|a, b| a.0.total_cmp(&b.0)).ok_or("Le bite ne trouve pas sa place sur les arcades")?;
    p.set(0.9);

    let near = |m: &Mesh, q: DVec3| m.nearest_within(q.as_vec3(), 1.0).map_or(f64::MAX, |n| n.distance as f64);
    let (mut on_upper, mut on_lower) = (vec![], vec![]);
    for v in &fine {
        let q = best.transform_point3(*v);
        let (u, l) = (near(&upper, q), near(&lower, q));
        if u < BITE_INLIER && u < l { on_upper.push(*v); } else if l < BITE_INLIER { on_lower.push(*v); }
    }
    let n = fine.len() as f64;
    let mut r = Bite { objects: ids.to_vec(), poses: objects.iter().map(|o| o.pose).collect(), pose: best, together, upper: on_upper.len() as f64 / n, lower: on_lower.len() as f64 / n, ..Default::default() };
    if r.upper.min(r.lower) >= BITE_MIN_SHARE {
        let (a, b) = (onto(&[&upper], &on_upper, best, 40, 1.0, None), onto(&[&lower], &on_lower, best, 40, 1.0, None));
        let c = on_upper.iter().chain(&on_lower).sum::<DVec3>() / (on_upper.len() + on_lower.len()) as f64;
        let gap = a.transform_point3(c).distance(b.transform_point3(c));
        r.angle = kernel::glam::DQuat::from_mat3(&(a * b.inverse()).matrix3).normalize().to_axis_angle().1.to_degrees();
        r.angle = r.angle.abs().min((360.0 - r.angle).abs());
        r.gap = Some(gap);
        r.ok = together >= BITE_MIN_FIT && gap <= BITE_TOLERANCE && r.angle <= BITE_MAX_ANGLE;
    }
    let said = if r.ok { "L'occlusion correspond au STL Bite" } else { "L'occlusion ne correspond pas au STL Bite" };
    case.model.checked = Some(r);
    Ok(said.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::shapes;

    #[test]
    fn teeth_and_bone_become_one_solid() {
        let mut c = Case::default();
        // A block of bone with a socket 0.6 mm wider than the root all around.
        let block = shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(20.0, 20.0, 16.0));
        let socket = shapes::cone(DVec3::Z * -4.0, DVec3::Z * 10.0, 3.6, 3.6, 48);
        let bone = solid::boolean(&block, &socket, &DAffine3::IDENTITY, solid::Op::Difference).unwrap().mesh;
        let crumb = shapes::sphere(Vec3::new(30.0, 0.0, 0.0), 0.5, 4);
        let (vb, tooth) = (bone.volume(), shapes::cone(DVec3::Z * -3.4, DVec3::Z * 16.0, 3.0, 3.0, 48));
        let vt = tooth.volume();
        c.add("Mandibule", Role::Bone, Mesh::joined([&bone, &crumb]));
        c.add("Dents du bas", Role::Teeth, tooth);
        assert_eq!(merge(&mut c, &Progress::default()).unwrap(), "Mandibule + dents : un seul volume fermé");
        let m = c.at(c.model.merged).unwrap();
        // The gap around the root is full: 11.4 mm high, plus the bottom.
        let gap = std::f64::consts::PI * (3.6f64.powi(2) - 9.0) * 11.4 + std::f64::consts::PI * 3.6 * 3.6 * 0.6;
        assert!((m.mesh.volume() - vb - vt - gap).abs() < 0.12 * gap, "{} {}", m.mesh.volume() - vb - vt, gap);
        assert!(!c.of_role(Role::Bone).any(|o| o.visible));
        c.get_mut(2).unwrap().pose = DAffine3::from_translation(DVec3::Z * 40.0);
        assert!(merge(&mut c, &Progress::default()).is_err());
    }

    /// Bumps that repeat nowhere, on the outer side of an arch.
    fn arch(z: f64, seed: f64) -> Mesh {
        let (n, m) = (300, 24);
        let v: Vec<Vec3> = (0..n * m).map(|k| { let (i, j) = ((k / m) as f64 / (n - 1) as f64, (k % m) as f64 / (m - 1) as f64);
            let a = std::f64::consts::PI * i;
            let r = 25.0 + 1.2 * (a * 9.0 + seed).sin() * (j * 5.0 + a * 3.0).cos() + 0.9 * (a * 23.0 + seed * 2.0 + j * 4.0).sin();
            DVec3::new(r * a.cos(), -1.3 * r * a.sin(), z + 8.0 * j).as_vec3() }).collect();
        let id = |i: usize, j: usize| (i * m + j) as u32;
        Mesh::new(v, (0..n - 1).flat_map(|i| (0..m - 1).flat_map(move |j| [[id(i, j), id(i + 1, j), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i, j + 1)]])).collect())
    }
    #[test]
    fn a_bite_knows_the_right_occlusion() {
        let mut c = Case::default();
        let (u, l) = (arch(0.6, 1.0), arch(-8.6, 4.0));
        let strip = |m: &Mesh| m.part(|t| { let p = m.corners(t)[0]; p.x > 8.0 && p.y < -10.0 }).0;
        let away = DAffine3::from_rotation_translation(kernel::glam::DQuat::from_rotation_z(0.8), DVec3::new(40.0, 10.0, 25.0));
        let bite = Mesh::joined([&strip(&u), &strip(&l)]).moved(&away);
        let up = c.add("Arcade du haut", Role::Scan, u).id;
        c.add("Arcade du bas", Role::Scan, l);
        c.add("Bite droit", Role::Scan, bite);
        check_bite(&mut c, &Progress::default()).unwrap();
        let b = c.model.checked.clone().unwrap();
        assert!(b.ok && b.gap.unwrap() < 0.02, "{b:?}");
        c.get_mut(up).unwrap().pose = DAffine3::from_translation(DVec3::new(0.9, 0.4, 0.3));
        assert!(stale(&c, &b));
        check_bite(&mut c, &Progress::default()).unwrap();
        let b = c.model.checked.clone().unwrap();
        assert!(!b.ok, "{b:?}");
    }

    #[test]
    fn a_model_follows_its_settings() {
        // An open cup, higher in the middle of its rim: enough of an arch for the settings.
        let m = shapes::sphere(Vec3::ZERO, 20.0, 40);
        let v: Vec<f32> = m.verts.iter().map(|p| p.z).collect();
        let mut c = Case::default();
        let s = c.add("Empreinte", Role::Scan, kernel::topology::above(&m, &v, -5.0)).id;
        make(&mut c, s, &Progress::default()).unwrap();
        let d = of(&c, s);
        let height = |c: &Case| { let m = &c.at(of(c, s).id).unwrap().mesh; m.max.z - m.min.z };
        // A full plate: 3 mm under the deepest point of the 25 mm cup, whatever the 20 mm asked.
        assert!(d.full && (height(&c) - 28.0).abs() < 0.3, "{} {d:?}", height(&c));
        assert!(!c.get(s).unwrap().visible && d.error.is_empty());
        set(&mut c, s, |d| d.height = 30.0);
        make(&mut c, s, &Progress::default()).unwrap();
        assert!((height(&c) - 30.0).abs() < 0.1);
        assert_eq!(c.of_role(Role::Model).count(), 1);
        let (at, up) = floor(&c, d.id.unwrap()).unwrap();
        assert!((at.z + 10.0).abs() < 0.1 && up.z > 0.99);
    }
}
