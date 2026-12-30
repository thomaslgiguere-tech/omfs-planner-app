//! The zone of a guide circled by points: a smooth closed curve laid on the bone, and the surface inside it, cut
//! exactly along the curve.
use crate::case::{Case, Id};
use crate::choices;
use crate::splint::arch_curve;
use kernel::glam::{DVec3, Vec3};
use kernel::{Mesh, topology};
use rayon::prelude::*;

/// mm between two places of the curve once on the bone.
const STEP: f64 = 0.4;
/// On each side of the curve (mm), where a side is told by the curve itself.
const BAND: f32 = 1.5;
/// Triangles near the curve are no longer than this (mm).
const FINE: f32 = 0.8;
/// Around the points (mm): the bone looked at.
const AROUND: f32 = 15.0;
/// mm between the rays that look for one place of the curve.
const SLIP: f32 = 0.02;
/// A click this near the curve (mm) adds its point there, not at the end.
pub const NEAR: f64 = 1.5;

choices! { pub enum Limit { Brush = "Dessin", Points = "Contour par points" } }

/// The points on this bone, in its own coordinates.
pub fn points(case: &Case, id: Id) -> &[DVec3] { if case.guide.outline_on == Some(id) { &case.guide.outline } else { &[] } }
pub fn ready(case: &Case, id: Id) -> bool { points(case, id).len() > 2 }

/// The place of the new point among the others: on the curve when the click is on it, else the last.
fn place(m: &Mesh, p: &[DVec3], at: DVec3) -> usize {
    if p.len() < 3 { return p.len(); }
    let (l, of) = laid(m, p);
    let near = l.iter().zip(&of).map(|(q, k)| (q.0.as_dvec3().distance(at), *k)).min_by(|a, b| a.0.total_cmp(&b.0));
    near.filter(|n| n.0 < NEAR).map_or(p.len(), |n| n.1 + 1)
}
/// `at`: a point of the patient.
pub fn add(case: &mut Case, id: Id, at: DVec3) -> Result<(), String> {
    let o = case.get(id).ok_or("Choisissez l'os")?;
    let at = o.pose.inverse().transform_point3(at);
    let mut l = points(case, id).to_vec();
    if l.iter().any(|p| p.distance(at) < 0.5) { return Err("Il y a déjà un point ici".into()); }
    l.insert(place(&o.mesh, &l, at), at);
    let g = &mut case.guide;
    (g.source, g.limit, g.outline_on, g.outline) = (Some(id), Limit::Points, Some(id), l);
    Ok(())
}

/// The outline as it would be with one more point.
pub fn with(case: &Case, id: Id, at: DVec3) -> Vec<DVec3> {
    let Some(o) = case.get(id) else { return vec![] };
    let at = o.pose.inverse().transform_point3(at);
    let mut l = points(case, id).to_vec();
    if l.iter().all(|p| p.distance(at) >= 0.5) { l.insert(place(&o.mesh, &l, at), at); }
    l
}

/// Direction out of the bone around a place of its surface.
pub(crate) fn out(m: &Mesh, p: Vec3) -> Vec3 {
    let n = m.nearest(p);
    let f = m.face_normal(n.tri);
    let r = Vec3::splat(2.0);
    m.in_box(n.point - r, n.point + r).iter().map(|t| m.cross(*t)).filter(|c| c.dot(f) > 0.0).sum::<Vec3>().normalize_or(f)
}

/// The curve on the bone: each place with its direction outwards, and after which point it is. Closed from three points on.
fn laid(m: &Mesh, p: &[DVec3]) -> (Vec<(Vec3, Vec3)>, Vec<usize>) { let (l, after, _) = trace(m, p, p.len() > 2, false); (l, after) }
/// The same, closed or not. `bridge`: where the surface is missing or drops away, the curve goes on in the air; the
/// last list tells where it lies on it.
pub(crate) fn trace(m: &Mesh, p: &[DVec3], closed: bool, bridge: bool) -> (Vec<(Vec3, Vec3)>, Vec<usize>, Vec<bool>) {
    let n = p.len();
    if n < 2 { return (p.iter().map(|q| (q.as_vec3(), out(m, q.as_vec3()))).collect(), vec![0; n], vec![true; n]); }
    m.bvh();
    let normals: Vec<Vec3> = p.iter().map(|q| out(m, q.as_vec3())).collect();
    let closed = closed && n > 2;
    // The same curve as the arch's; going round, its first and last points are ordinary ones.
    let l: Vec<DVec3> = if closed { [n - 1].into_iter().chain(0..n).chain([0, 1]).map(|k| p[k]).collect() } else { p.to_vec() };
    const FINE: usize = 32;
    let c = arch_curve(&l, FINE);
    let c = if closed { &c[FINE..FINE * (n + 1) + 1] } else { &c[..] };
    let mut at = vec![];
    for k in 0..if closed { n } else { n - 1 } {
        let part = &c[k * FINE..=(k + 1) * FINE];
        let long: f64 = part.windows(2).map(|w| w[0].distance(w[1])).sum();
        let steps = (long / STEP).ceil().max(2.0) as usize;
        for i in 0..steps {
            let t = i as f64 / steps as f64;
            let (j, u) = ((t * FINE as f64) as usize, (t * FINE as f64).fract());
            at.push((part[j].lerp(part[(j + 1).min(FINE)], u).as_vec3(), normals[k].lerp(normals[(k + 1) % n], t as f32).normalize_or(normals[k]), k));
        }
    }
    if !closed { at.push((p[n - 1].as_vec3(), normals[n - 1], n - 2)); }
    let on: Vec<((Vec3, Vec3), bool)> = at.par_iter().map(|(q, u, k)| {
        // From outside, the first wall met is the outer one: neither the other side of the bone nor a canal inside it.
        // Between two points the bone swells out of the straight line no more than this; further is another bone.
        let end = |i: usize| q.distance(p[i].as_vec3());
        let far = end(*k).min(end((k + 1) % n));
        let high = (far + 4.0).min(25.0);
        let deep = if bridge { (far * 0.35 + 4.0).min(25.0) } else { 25.0 };
        let from = *q + *u * high;
        let first = |from: Vec3| m.crossings(from, -*u).into_iter().filter(|(t, tri)| *t > 0.0 && *t < high + deep && m.face_normal(*tri).dot(*u) > 0.0).map(|h| h.0).min_by(f32::total_cmp);
        // A ray right on an edge can slip between its two triangles and meet the wall behind: three, a hair apart.
        let (a, b) = u.any_orthonormal_pair();
        let hit = [a, b, -a - b].into_iter().filter_map(|d| first(from + d * SLIP)).min_by(f32::total_cmp);
        let place = hit.map(|t| from - *u * t).or_else(|| if bridge { None } else { m.nearest_where(*q, 25.0, |t| m.face_normal(t).dot(*u) > 0.0).map(|n| n.point) });
        ((place.unwrap_or(*q), *u), place.is_some())
    }).collect();
    let (on, lies) = on.into_iter().unzip();
    (on, at.into_iter().map(|a| a.2).collect(), lies)
}

/// The curve as it is drawn, in the bone's coordinates: closed, its first place comes again at the end.
pub fn curve(m: &Mesh, p: &[DVec3]) -> Vec<DVec3> {
    let mut l: Vec<DVec3> = laid(m, p).0.into_iter().map(|q| q.0.as_dvec3()).collect();
    if p.len() > 2 { l.push(l[0]); }
    l
}

const LEAK: &str = "Le contour ne se referme pas bien sur l'os : ajoutez un point là où la courbe quitte la surface";
/// The surface of the bone inside the outline.
pub fn inside(bone: &Mesh, p: &[DVec3]) -> Result<Mesh, String> {
    if p.len() < 3 { return Err("Placez au moins 3 points autour de la zone".into()); }
    let l = laid(bone, p).0;
    let n = l.len();
    let (lo, hi) = l.iter().fold((Vec3::MAX, Vec3::MIN), |b, q| (b.0.min(q.0), b.1.max(q.0)));
    let r = Vec3::splat(AROUND);
    let mut keep = vec![false; bone.tris.len()];
    for t in bone.in_box(lo - r, hi + r) { keep[t as usize] = true; }
    let m = bone.part(|t| keep[t as usize]).0;
    // Nearest place of the curve on the same face of the bone.
    let near = |q: Vec3, max: f32| -> Option<(usize, f32)> {
        if q.cmplt(lo - max).any() || q.cmpgt(hi + max).any() { return None; }
        l.iter().enumerate().map(|(k, c)| (k, c.0.distance(q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|b| b.1 < max)
    };
    // Long triangles first: only the middle of an edge is asked whether it is near.
    let m = topology::subdivide(&m, 3.0, |_| true);
    let m = topology::subdivide(&m, FINE, |q| near(q, BAND + 2.0 * FINE).is_some());
    let normals = m.normals();
    // Signed distance to the curve, on the surface: which side is which is only told by the way round.
    let mut v: Vec<f32> = m.verts.par_iter().zip(normals).map(|(q, u)| {
        if near(*q, BAND).is_none() { return 0.0; }
        let Some((k, _)) = l.iter().enumerate().filter(|(_, c)| c.1.dot(*u) > -0.3).map(|(k, c)| (k, c.0.distance_squared(*q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|b| b.1 < BAND * BAND) else { return 0.0 };
        // Of the two pieces of curve that meet there, the nearer one.
        let piece = |a: usize| { let (a, b) = (l[a].0, l[(a + 1) % n].0); let d = b - a; a + d * ((*q - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0) };
        let c = [piece(k), piece((k + n - 1) % n)].into_iter().min_by(|a, b| a.distance_squared(*q).total_cmp(&b.distance_squared(*q))).unwrap();
        // Its direction over a few steps: the relief of the bone does not turn it round.
        let along = (l[(k + 2) % n].0 - l[(k + n - 2) % n].0).normalize_or_zero();
        let d = *q - c;
        let d = d - l[k].1 * d.dot(l[k].1);
        let s = d.dot(along.cross(l[k].1));
        d.length().max(0.02).copysign(s)
    }).collect();
    // Away from the curve: whatever is reached from one side without crossing it.
    let around = topology::neighbours(m.verts.len(), &m.tris);
    let mut done: Vec<bool> = v.iter().map(|x| *x != 0.0).collect();
    for i in 0..m.verts.len() {
        if done[i] { continue; }
        done[i] = true;
        let (mut group, mut k, mut sides) = (vec![i as u32], 0, [0usize; 2]);
        while k < group.len() {
            for j in around.of(group[k]) {
                let x = v[*j as usize];
                if x != 0.0 { sides[(x > 0.0) as usize] += 1; } else if !done[*j as usize] { done[*j as usize] = true; group.push(*j); }
            }
            k += 1;
        }
        if sides == [0, 0] { continue; }
        // Both sides reach it: a speck beside the curve goes with the greater number, more is a hole in the curve.
        if sides[0] > 0 && sides[1] > 0 {
            let b = group.iter().fold((Vec3::MAX, Vec3::MIN), |b, i| (b.0.min(m.verts[*i as usize]), b.1.max(m.verts[*i as usize])));
            if (b.1 - b.0).max_element() > 2.0 * BAND { return Err(LEAK.into()); }
        }
        let x = if sides[1] > sides[0] { BAND } else { -BAND };
        for i in group { v[i as usize] = f32::MIN_POSITIVE.copysign(x); }
    }
    for x in &mut v { if x.abs() == f32::MIN_POSITIVE { *x = BAND.copysign(*x); } }
    // The outside goes on beyond the neighbourhood; else it is the larger one.
    let far = |s: f32| v.iter().zip(&m.verts).any(|(x, q)| x * s > 0.0 && (q.cmplt(lo - r).any() || q.cmpgt(hi + r).any()));
    let area = |s: f32| -> f32 { m.tris.iter().enumerate().filter(|(_, t)| t.iter().all(|i| v[*i as usize] * s > 0.0)).map(|(t, _)| m.cross(t as u32).length()).sum() };
    let turned = match (far(1.0), far(-1.0)) { (true, false) => true, (false, true) => false, _ => area(1.0) > area(-1.0) };
    for x in &mut v { *x = if *x == 0.0 { -BAND } else if turned { -*x } else { *x }; }
    let sheet = topology::above(&m, &v, 0.0);
    if sheet.is_empty() { return Err("Zone trop petite : éloignez les points".into()); }
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::case::Role;
    use crate::{guide, parts};
    use kernel::Progress;

    fn circle(n: usize, r: f64, f: impl Fn(f64, f64) -> DVec3) -> Vec<DVec3> { (0..n).map(|k| { let a = k as f64 / n as f64 * std::f64::consts::TAU; f(r * a.cos(), r * a.sin()) }).collect() }

    #[test]
    fn a_circled_zone_stops_exactly_at_the_curve() {
        let bone = kernel::shapes::sphere(Vec3::ZERO, 30.0, 60);
        // A round zone in front of the ball, clicked one way round, then the other.
        let r = 12.0f64;
        let mut p = circle(8, r, |x, z| DVec3::new(x, -(900.0 - r * r).sqrt(), z));
        for _ in 0..2 {
            let s = inside(&bone, &p).unwrap();
            let cap = std::f64::consts::TAU * 30.0 * (30.0 - (900.0 - r * r).sqrt());
            assert!((s.area() / cap - 1.0).abs() < 0.03, "{} {cap}", s.area());
            assert!(s.verts.iter().all(|v| v.y < 0.0));
            let rim: Vec<f64> = kernel::repair::open_edges(&s.tris).iter().map(|e| s.verts[e.0 as usize]).map(|v| (v.x as f64).hypot(v.z as f64)).collect();
            assert!(!rim.is_empty() && rim.iter().all(|d| (d - r).abs() < 0.25), "{rim:?}");
            assert_eq!(topology::pieces(&s).len(), 1);
            p.reverse();
        }
        assert!(inside(&bone, &p[..2]).is_err());
    }

    #[test]
    fn the_curve_never_slips_through_the_bone() {
        // A bone with a cavity: behind the outer wall, another one that faces the same way.
        let bone = kernel::solid::boolean(&kernel::shapes::sphere(Vec3::ZERO, 30.0, 90), &kernel::shapes::sphere(Vec3::ZERO, 24.0, 90), &kernel::glam::DAffine3::IDENTITY, kernel::solid::Op::Difference).unwrap().mesh;
        for k in 0..200 {
            let r = 6.0 + (k % 20) as f64 * 0.5;
            let turn = kernel::glam::DQuat::from_rotation_z(k as f64 * 0.37) * kernel::glam::DQuat::from_rotation_x(k as f64 * 0.11);
            let l = curve(&bone, &circle(8, r, |x, z| turn * DVec3::new(x, -(900.0 - r * r).sqrt(), z)));
            for w in l.windows(2) { assert!(w[0].distance(w[1]) < 1.0 && w[0].length() > 29.0, "{k}: {:?} {:?}", w[0], w[1]); }
        }
    }

    #[test]
    fn it_goes_round_the_chin_and_leaves_the_back_of_the_bone() {
        // A thin curved wall, 3 mm: the zone runs over 150 degrees of its front.
        let wall = kernel::solid::boolean(&kernel::shapes::cylinder(Vec3::ZERO, Vec3::Z, 25.0, 40.0), &kernel::shapes::cylinder(Vec3::ZERO, Vec3::Z, 22.0, 60.0), &kernel::glam::DAffine3::IDENTITY, kernel::solid::Op::Difference).unwrap().mesh;
        let on = |deg: f64, z: f64| { let a = deg.to_radians(); DVec3::new(25.0 * a.sin(), -25.0 * a.cos(), z) };
        let p: Vec<DVec3> = [-75.0, -40.0, 0.0, 40.0, 75.0].iter().map(|a| on(*a, 8.0)).chain([75.0, 40.0, 0.0, -40.0, -75.0].iter().map(|a| on(*a, -8.0))).collect();
        let s = inside(&wall, &p).unwrap();
        // The curve swells a little past its two ends.
        assert!(s.verts.iter().all(|v| v.truncate().length() > 24.8 && v.y < 1.0), "back of the wall taken");
        let flat = 150f64.to_radians() * 25.0 * 16.0;
        assert!((0.95..1.2).contains(&(s.area() / flat)), "{} {flat}", s.area());
    }

    #[test]
    fn the_points_make_a_closed_guide_and_follow_the_bone() {
        let mut c = Case::default();
        let id = c.add("Os", Role::Bone, kernel::shapes::sphere(Vec3::ZERO, 30.0, 60)).id;
        c.get_mut(id).unwrap().pose = kernel::glam::DAffine3::from_translation(DVec3::X * 100.0);
        for p in circle(6, 12.0, |x, z| DVec3::new(100.0 + x, -(900.0f64 - 144.0).sqrt(), z)) { add(&mut c, id, p).unwrap(); }
        // On the curve between the second and the third points: it goes there.
        let l = points(&c, id).to_vec();
        let q = curve(&c.get(id).unwrap().mesh, &l);
        let mid = *q.iter().min_by(|a, b| { let f = |x: &DVec3| (x.distance(l[1]) - x.distance(l[2])).abs() + x.distance(l[1]); f(a).total_cmp(&f(b)) }).unwrap();
        add(&mut c, id, mid + DVec3::X * 100.0).unwrap();
        assert!(points(&c, id)[2].distance(mid) < 1e-9);
        guide::extract(&mut c, &Progress::default()).unwrap();
        let g = c.get(guide::target(&c, None).unwrap()).unwrap();
        let m = parts::base(g);
        assert!(kernel::repair::is_closed(&m.tris) && m.volume() > 1000.0);
        assert_eq!(g.pose.translation.x, 100.0);
        // The point asked for is gone with its bone.
        guide::forget(&mut c, id);
        assert!(points(&c, id).is_empty());
    }
}
