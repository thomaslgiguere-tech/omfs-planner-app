//! The skin in front of a moved segment follows it, by soft / hard tissue ratios from the literature: a second skin is
//! made from the patient's, which never changes. Only the link is kept; the shape is always computed again from it.
use crate::case::{Case, Id, Object, Role};
use crate::movement::{self, Preset};
use crate::params::*;
use crate::record;
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::{Mesh, Progress};
use rayon::prelude::*;
use std::sync::{Arc, Mutex};

record! {
    pub struct Soft {
        /// The patient's skin; None: the only one.
        pub skin: Option<Id> = None,
        /// The predicted one, once linked.
        pub made: Option<Id> = None,
        /// The movements it was last made for.
        pub done: Vec<(Id, DAffine3)> = vec![],
    }
}
const MADE_BY: &str = "peau prédite";

fn ratios(p: Preset) -> &'static [(&'static str, f64)] {
    // Orders of magnitude from the literature, to be validated by the surgeon.
    match p {
        Preset::Genio => &[("POG", 0.9), ("ME", 0.9), ("B", 0.6)],
        Preset::Bsso => &[("POG", 1.0), ("ME", 1.0), ("B", 0.95), ("LI", 0.75)],
        Preset::Lefort => &[("A", 0.55), ("ANS", 0.25), ("UI", 0.7)],
        _ => &[],
    }
}

/// For each segment, how much each point of the skin follows it, and the point of the bone it hangs from (pre-op).
struct Link { key: Vec<u64>, parts: Vec<(Vec<f32>, Vec<Vec3>)> }
static LINK: Mutex<Option<Arc<Link>>> = Mutex::new(None);

pub fn skin(case: &Case) -> Option<&Object> { case.at(case.soft.skin).or_else(|| case.of_role(Role::Skin).find(|o| o.made_by != MADE_BY)) }
pub fn made(case: &Case) -> Option<&Object> { case.at(case.soft.made) }
fn movers(case: &Case) -> Vec<&Object> { case.objects.iter().filter(|o| o.movement.is_some() && o.role == Role::Segment).collect() }
pub fn possible(case: &Case) -> bool { skin(case).is_some() && !movers(case).is_empty() }

fn key(case: &Case) -> Vec<u64> {
    let mut k = vec![];
    let pose = |k: &mut Vec<u64>, p: DAffine3| k.extend(p.to_cols_array().map(f64::to_bits));
    if let Some(s) = skin(case) { k.push(s.mesh.0.uid); pose(&mut k, s.pose); }
    for o in movers(case) {
        let m = o.movement.as_ref().unwrap();
        k.push(o.mesh.0.uid);
        pose(&mut k, m.preop);
        for f in &m.followers { k.push(f.0 as u64); }
    }
    k
}
fn link(case: &Case) -> Option<Arc<Link>> { let k = key(case); LINK.lock().unwrap().clone().filter(|l| l.key == k) }
fn now(case: &Case) -> Vec<(Id, DAffine3)> { movers(case).iter().map(|o| (o.id, movement::current(o))).collect() }
/// Linked, but the link has to be found again (case just opened, segment cut again).
pub fn waiting(case: &Case) -> bool { made(case).is_some() && possible(case) && link(case).is_none() }

/// The long part: distances from every point of the skin to what moves and what does not.
pub fn prepare(case: &Case, p: &Progress) -> Result<(), String> {
    let s = skin(case).ok_or("Importez d'abord la peau")?;
    let found = movers(case);
    if found.is_empty() { return Err("Coupez d'abord un segment : la peau le suivra".into()); }
    let points: Vec<Vec3> = s.mesh.verts.iter().map(|v| s.world(*v).as_vec3()).collect();
    let members: Vec<Vec<(Id, DAffine3)>> = found.iter().map(|o| { let m = o.movement.as_ref().unwrap(); [(o.id, m.preop)].into_iter().chain(m.followers.iter().copied()).collect() }).collect();
    let moving: Vec<Id> = members.iter().flatten().map(|m| m.0).collect();
    // (mesh, its pose, triangles that count)
    type Surface<'a> = (&'a Mesh, DAffine3, Option<Vec<bool>>);
    let distance = |l: &[Surface], reach: f64| -> Vec<(f32, Vec3)> {
        for x in l { x.0.bvh(); }
        points.par_iter().map(|q| {
            let mut best = (f32::INFINITY, *q);
            for (m, pose, keep) in l {
                let local = pose.inverse().transform_point3(q.as_dvec3()).as_vec3();
                let limit = best.0.min(reach as f32);
                let n = match keep { Some(k) => m.nearest_where(local, limit, |t| k[t as usize]), None => m.nearest_within(local, limit) };
                if let Some(n) = n && n.distance < best.0 { best = (n.distance, pose.transform_point3(n.point.as_dvec3()).as_vec3()); }
            }
            best
        }).collect()
    };
    p.say("Os qui ne bouge pas");
    // Of the bone a segment was cut from, only what is left.
    let fixed: Vec<Surface> = case.objects.iter().filter(|o| matches!(o.role, Role::Bone | Role::Teeth | Role::Segment) && !moving.contains(&o.id)).filter_map(|o| {
        let cut: Vec<&Object> = case.objects.iter().filter(|x| x.of == Some(o.id) && x.role == Role::Segment).collect();
        if cut.is_empty() { return Some((&*o.mesh.0, o.pose, None)); }
        // Separated for good: its pieces speak for themselves.
        if cut.len() > 1 && !o.visible { return None; }
        for x in &cut { x.mesh.bvh(); }
        let keep = (0..o.mesh.tris.len() as u32).into_par_iter().map(|t| {
            let c = o.pose.transform_point3((o.mesh.corners(t).iter().sum::<Vec3>() / 3.0).as_dvec3());
            !cut.iter().any(|x| x.mesh.nearest_within(movement::preop(case, x).inverse().transform_point3(c).as_vec3(), 0.2).is_some())
        }).collect();
        Some((&*o.mesh.0, o.pose, Some(keep)))
    }).collect();
    let still = distance(&fixed, SOFT_ZERO_MM + SOFT_BLEND_MM);
    p.set(0.4);
    p.check()?;
    p.say("Os qui bouge");
    let near: Vec<Vec<(f32, Vec3)>> = members.iter().map(|l| distance(&l.iter().filter_map(|(id, pose)| Some((&*case.get(*id)?.mesh.0, *pose, None))).collect::<Vec<_>>(), SOFT_ZERO_MM)).collect();
    p.set(0.8);
    p.check()?;
    p.say("Lien avec la peau");
    let around = kernel::topology::neighbours(points.len(), &s.mesh.tris);
    let parts = found.iter().enumerate().map(|(k, o)| {
        let marks: Vec<(DVec3, f64)> = ratios(o.movement.as_ref().unwrap().preset).iter().filter_map(|(l, r)| Some((case.mark(l)?, *r))).collect();
        let mut w: Vec<f32> = (0..points.len()).into_par_iter().map(|i| {
            let (d, a) = near[k][i];
            if !d.is_finite() || (0..near.len()).any(|j| near[j][i].0 < d || j < k && near[j][i].0 == d) { return 0.0; }
            let d = d as f64;
            let fall = ((SOFT_ZERO_MM - d) / (SOFT_ZERO_MM - SOFT_FULL_MM)).clamp(0.0, 1.0);
            let share = (0.5 + (still[i].0 as f64 - d) / (2.0 * SOFT_BLEND_MM)).clamp(0.0, 1.0);
            let (sum, all) = marks.iter().map(|(p, r)| { let w = 1.0 / (a.as_dvec3().distance_squared(*p) + 1.0); (w * r, w) }).fold((0.0, 0.0), |x, y| (x.0 + y.0, x.1 + y.1));
            (fall * share * if marks.is_empty() { SOFT_DEFAULT_RATIO } else { sum / all }) as f32
        }).collect();
        for _ in 0..SOFT_SMOOTH_STEPS { w = (0..w.len()).into_par_iter().map(|i| { let l = around.of(i as u32); (w[i] + l.iter().map(|j| w[*j as usize]).sum::<f32>()) / (l.len() + 1) as f32 }).collect(); }
        (w, near[k].iter().map(|n| n.1).collect())
    }).collect();
    *LINK.lock().unwrap() = Some(Arc::new(Link { key: key(case), parts }));
    Ok(())
}

/// The patient's skin moved by the present movements.
fn predicted(case: &Case, l: &Link) -> Option<Mesh> {
    let s = skin(case)?;
    let to = s.pose.matrix3.inverse();
    let w: Vec<DAffine3> = movers(case).iter().map(|o| movement::current(o)).collect();
    let verts = s.mesh.verts.par_iter().enumerate().map(|(i, v)| {
        let mut by = DVec3::ZERO;
        for ((weight, from), w) in l.parts.iter().zip(&w) { if weight[i] > 1e-4 { let a = from[i].as_dvec3(); by += (w.transform_point3(a) - a) * weight[i] as f64; } }
        if by == DVec3::ZERO { *v } else { (v.as_dvec3() + to * by).as_vec3() }
    }).collect();
    Some(Mesh::new(verts, s.mesh.tris.clone()))
}

/// Link the skin to the segments.
pub fn bind(case: &mut Case, p: &Progress) -> Result<String, String> {
    prepare(case, p)?;
    let s = skin(case).unwrap();
    let (id, pose, color, name) = (s.id, s.pose, s.color, format!("{} prédite", s.name));
    let first = made(case).is_none();
    let shape = s.mesh.clone();
    let o = case.put(MADE_BY, &name, Role::Skin, shape);
    (o.pose, o.locked) = (pose, true);
    if first { o.color = if color == SOFT_PREOP_COLOUR { Role::Skin.color() } else { color }; }
    let made = o.id;
    case.soft = Soft { skin: Some(id), made: Some(made), done: vec![] };
    // The patient's own becomes the pre-op profile: light blue, shown when asked.
    let o = case.get_mut(id).unwrap();
    o.color = SOFT_PREOP_COLOUR;
    o.visible = false;
    sync(case);
    let n = movers(case).len();
    Ok(format!("Peau liée à {n} segment{}", if n > 1 { "s" } else { "" }))
}
pub fn unbind(case: &mut Case) {
    if let Some(id) = case.soft.made { case.remove(id); }
    if let Some(id) = case.soft.skin && let Some(o) = case.get_mut(id) { (o.color, o.visible) = (Role::Skin.color(), true); }
    case.soft = Soft::default();
}

/// Bring the predicted skin up to date with the movements, if the link is known.
pub fn sync(case: &mut Case) -> bool {
    let Some(id) = made(case).map(|o| o.id) else { return false };
    let to = now(case);
    if case.soft.done == to { return false; }
    let Some(l) = link(case) else { return false };
    let Some(m) = predicted(case, &l) else { return false };
    case.get_mut(id).unwrap().mesh = m.into();
    case.soft.done = to;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landmarks;
    use kernel::shapes;

    #[test]
    fn the_skin_follows_the_chin_by_the_ratio() {
        let mut c = Case::default();
        c.frame = Some(DAffine3::IDENTITY);
        let axes = [DVec3::X, DVec3::Y, DVec3::Z];
        // A bone 30 mm high, its lower third cut free; a skin 8 mm in front.
        let bone = c.add("Mandibule", Role::Bone, shapes::slab(DVec3::ZERO, axes, DVec3::new(40.0, 10.0, 60.0))).id;
        let seg = c.add("Menton", Role::Segment, shapes::slab(DVec3::Z * -20.0, axes, DVec3::new(40.0, 10.0, 20.0))).id;
        c.get_mut(seg).unwrap().of = Some(bone);
        let flat = shapes::slab(DVec3::new(0.0, -13.0, 0.0), axes, DVec3::new(100.0, 0.5, 160.0));
        let skin = c.add("Peau", Role::Skin, kernel::topology::subdivide(&flat, 2.0, |_| true)).id;
        landmarks::place(&mut c, "POG", DVec3::new(0.0, -5.0, -24.0), Some(bone)).unwrap();
        movement::start(&mut c, seg, Preset::Genio, None, &[]);
        assert_eq!(bind(&mut c, &Progress::default()).unwrap(), "Peau liée à 1 segment");
        let at = |c: &Case, x: f32, z: f32| { let (a, b) = (c.get(skin).unwrap(), made(c).unwrap()); let i = a.mesh.verts.iter().enumerate().min_by(|p, q| { let d = |v: &Vec3| (v.x - x).powi(2) + (v.z - z).powi(2); d(p.1).total_cmp(&d(q.1)) }).unwrap().0; b.mesh.verts[i] - a.mesh.verts[i] };
        assert!(at(&c, 0.0, -24.0).length() < 1e-4);
        movement::set_world(&mut c, seg, DAffine3::from_translation(DVec3::Y * -6.0));
        assert!(sync(&mut c) && !sync(&mut c));
        assert!((at(&c, 0.0, -25.0).y + 5.4).abs() < 0.05, "{}", at(&c, 0.0, -25.0));
        assert!(at(&c, 0.0, 20.0).length() < 1e-3 && at(&c, 0.0, 78.0).length() < 1e-6);
        // Halfway at the cut, without a step.
        let mid = -at(&c, 0.0, -10.0).y;
        assert!(mid > 1.5 && mid < 4.0, "{mid}");
        movement::back_to_preop(&mut c, seg);
        sync(&mut c);
        assert!(at(&c, 0.0, -25.0).length() < 1e-5);
        unbind(&mut c);
        assert!(c.of_role(Role::Skin).count() == 1 && c.get(skin).unwrap().visible);
    }
}
