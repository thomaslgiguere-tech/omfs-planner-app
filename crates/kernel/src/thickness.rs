//! How thick a solid is under each part of its surface: straight in, until the matter ends. The object is only read.
use crate::glam::Vec3;
use crate::mesh::ray_triangle;
use crate::{Mesh, Progress, repair, topology};
use parry3d::query::Ray;
use rayon::prelude::*;

/// mm, a ray starts this far under the surface
const START: f32 = 0.002;
/// Rays leaning this much from the straight one (tangent of 30 degrees) tell a wall from the edge of something bulky.
const LEAN: f32 = 0.577;
/// Beside an edge, one of them goes this many times further than the straight one.
const BULK: f32 = 2.5;
/// Two faces that make at least 45 degrees between them (cosine): an edge. Sharper, it is a blade and counts as thin.
const EDGE: f32 = -std::f32::consts::FRAC_1_SQRT_2;
/// mm², both faces together: a thin place smaller than this is a crumb, counted but not listed
pub const CRUMB: f64 = 1.0;
/// Largest number of places looked at: beyond, the step grows.
const PLACES: f64 = 1.5e6;

pub struct Map {
    /// The surface in small triangles, at the same place.
    pub mesh: Mesh,
    /// mm through the matter, for each triangle; `most` where it is at least that.
    pub through: Vec<f32>,
    /// Where the matter ends, on the other side.
    out: Vec<Vec3>,
    pub most: f32,
    /// mm, largest triangle side: a thin place smaller than this may be missed.
    pub step: f32,
}

/// One thin place, both of its faces together.
#[derive(Clone, Debug)]
pub struct Zone {
    pub least: f32,
    pub at: Vec3,
    pub normal: Vec3,
    pub area: f64,
    /// Nothing stands in front of it, seen along `normal`; false: every part of it is inside or behind something.
    pub open: bool,
}

/// Matter crossed from `p` along `d`, as far as `most`: pieces that go into one another count as one.
fn through(m: &Mesh, p: Vec3, d: Vec3, most: f32) -> Option<(f32, u32)> {
    let ray = Ray::new(p, d);
    let mut l: Vec<(f32, u32)> = m.bvh().leaves(|n| n.cast_ray(&ray, most) <= most).filter_map(|i| ray_triangle(p, d, m.corners(i)).filter(|t| *t <= most).map(|t| (t, i))).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut deep = 1;
    // The edge between two triangles is met twice: once is enough.
    let mut last = (f32::MIN, 0);
    for k in 0..l.len() {
        let (t, i) = l[k];
        let way = if m.cross(i).dot(d) > 0.0 { -1 } else { 1 };
        if t - last.0 < 1e-5 && way == last.1 { continue; }
        last = (t, way);
        deep += way;
        // Out of a piece and into the one that touches it: still the same matter.
        if deep <= 0 && !l[k + 1..].iter().take_while(|n| n.0 - t < 1e-3).any(|n| m.cross(n.1).dot(d) < 0.0) { return Some((t, i)); }
    }
    None
}
/// Inside a piece? A line that runs exactly along an edge may count it wrong: three of them, leaning a little, must agree.
fn buried(m: &Mesh, p: Vec3, n: Vec3) -> bool {
    let x = n.any_orthonormal_vector();
    let y = n.cross(x);
    [(0.031, 0.017), (-0.023, 0.041), (0.007, -0.037)].iter().all(|(a, b)| around(m, p, (n + x * *a + y * *b).normalize()) > 0)
}
/// How many solids lie around a point.
fn around(m: &Mesh, p: Vec3, d: Vec3) -> i32 {
    let mut last = (f32::MIN, 0);
    m.crossings(p, d).into_iter().filter(|c| c.0 > 0.0).map(|(t, i)| {
        let way = if m.cross(i).dot(d) > 0.0 { 1 } else { -1 };
        if t - last.0 < 1e-4 && way == last.1 { return 0; }
        last = (t, way);
        way
    }).sum()
}

/// `step`: mm between the places looked at. `most`: mm, beyond which it is only said to be thick.
pub fn map(m: &Mesh, step: f32, most: f32, progress: &Progress) -> Result<Map, String> {
    if m.is_empty() { return Err("Pièce vide".into()); }
    let open = repair::open_edges(&m.tris).len();
    if open > 0 { return Err(format!("Surface ouverte ({open} arêtes) : elle n'a pas d'épaisseur. Fermez-la d'abord (Nettoyer le maillage, Réparer)")); }
    if m.volume() <= 0.0 { return Err("Surface à l'envers : réparez-la d'abord (Nettoyer le maillage, Réparer)".into()); }
    // A triangle of side s covers about a third of s².
    let step = step.max((m.area() / PLACES * 3.0).sqrt() as f32);
    let fine = topology::subdivide(m, step, |_| true);
    progress.set(0.1);
    progress.check()?;
    m.bvh();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let n = fine.tris.len();
    let all: Vec<(f32, Vec3)> = (0..n as u32).into_par_iter().map(|t| {
        if progress.stopped() { return (most, Vec3::ZERO); }
        let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if k % 4096 == 0 { progress.set(0.1 + 0.9 * k as f32 / n as f32); }
        let c = fine.corners(t);
        let n = fine.face_normal(t);
        let p = (c[0] + c[1] + c[2]) / 3.0 - n * START;
        let thick = (most, p);
        // A splinter without area has no direction: it says nothing.
        if fine.cross(t).length() < 1e-9 { return thick; }
        let Some((w, i)) = through(m, p, -n, most) else { return thick };
        let w = w + START;
        // A face buried in another piece is not a surface of the whole.
        if buried(m, p + n * 2.0 * START, n) { return thick; }
        if m.face_normal(i).dot(n) > EDGE {
            let x = n.any_orthonormal_vector();
            let y = n.cross(x);
            let far = (BULK * w * 1.155).min(most);
            let bulky = (0..8).any(|k| { let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos(); through(m, p, (-n + (x * c + y * s) * LEAN).normalize(), far).is_none() });
            if bulky { return thick; }
        }
        (w, p - n * w)
    }).collect();
    progress.check()?;
    let (through, out) = all.into_iter().unzip();
    Ok(Map { mesh: fine, through, out, most, step })
}

impl Map {
    /// The places thinner than `min` (mm), thinnest first, and how many crumbs were left out. The two faces of a wall are
    /// one place.
    pub fn zones(&self, min: f32) -> (Vec<Zone>, usize) {
        let m = &self.mesh;
        let thin: Vec<u32> = (0..m.tris.len() as u32).filter(|t| self.through[*t as usize] < min).collect();
        if thin.is_empty() { return (vec![], 0); }
        let mut j = topology::Joined((0..m.tris.len() as u32).collect());
        let mut at: std::collections::HashMap<u32, u32> = Default::default();
        for t in &thin { for v in m.tris[*t as usize] { let first = *at.entry(v).or_insert(*t); j.join(first, *t); } }
        m.bvh();
        let faces: Vec<(u32, u32)> = thin.par_iter().filter_map(|t| m.nearest_within(self.out[*t as usize], self.step).map(|n| (*t, n.tri))).collect();
        for (a, b) in faces { if self.through[b as usize] < min { j.join(a, b); } }
        let mut l: std::collections::HashMap<u32, Vec<(f32, f64, u32)>> = Default::default();
        for t in thin { l.entry(j.root(t)).or_default().push((self.through[t as usize], m.cross(t).length() as f64 / 2.0, t)); }
        let all = l.len();
        let mut l: Vec<Zone> = l.into_values().filter_map(|mut z| {
            let area: f64 = z.iter().map(|t| t.1).sum();
            if area < CRUMB { return None; }
            z.sort_by(|a, b| a.0.total_cmp(&b.0));
            // One fold of the surface is not the thickness of a place: that of its thinnest tenth.
            let mut left = (area / 10.0).min(CRUMB);
            let (least, _, t) = *z.iter().find(|t| { left -= t.1; left <= 0.0 }).unwrap_or(z.last().unwrap());
            // Shown from where it can be seen: the thinnest part with nothing in front, on either face.
            let place = |t: u32| { let c = m.corners(t); ((c[0] + c[1] + c[2]) / 3.0, m.face_normal(t)) };
            let seen = z.iter().step_by((z.len() / 200).max(1)).map(|t| place(t.2)).find(|(p, n)| m.hit(*p + *n * 0.02, *n).is_none());
            let (at, normal) = seen.unwrap_or(place(t));
            Some(Zone { least, at, normal, area, open: seen.is_some() })
        }).collect();
        l.sort_by(|a, b| a.least.total_cmp(&b.least).then(b.area.total_cmp(&a.area)));
        let crumbs = all - l.len();
        (l, crumbs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glam::{DAffine3, DVec3};
    use crate::{shapes, solid};

    fn block(center: DVec3, size: DVec3) -> Mesh { shapes::slab(center, [DVec3::X, DVec3::Y, DVec3::Z], size) }
    fn run(m: &Mesh) -> Map { map(m, 0.5, 12.0, &Progress::default()).unwrap() }
    fn middle(m: &Map, t: usize) -> Vec3 { let c = m.mesh.corners(t as u32); (c[0] + c[1] + c[2]) / 3.0 }

    #[test]
    fn a_plate_and_its_edges() {
        let m = run(&block(DVec3::ZERO, DVec3::new(30.0, 20.0, 2.0)));
        let flat: Vec<usize> = (0..m.through.len()).filter(|t| m.mesh.face_normal(*t as u32).z.abs() > 0.9).collect();
        assert!(flat.len() > 5000 && flat.iter().all(|t| (m.through[*t] - 2.0).abs() < 0.01));
        // The narrow sides look along the plate: thick, not thin.
        assert!((0..m.through.len()).filter(|t| m.mesh.face_normal(*t as u32).z.abs() < 0.1).all(|t| m.through[t] >= 12.0));
        // Both faces are one place; at a scale of 50 % it prints at 1 mm, so the limit is twice as far.
        let z = m.zones(2.1).0;
        assert!(z.len() == 1 && (z[0].least - 2.0).abs() < 0.01 && (z[0].area - 1200.0).abs() < 1.0, "{z:?}");
        assert!(m.zones(1.9).0.is_empty() && m.zones(1.01 / 0.5).0.len() == 1 && m.zones(0.99 / 0.5).0.is_empty());
    }

    #[test]
    fn a_hollow_ball() {
        let (out, inside) = (shapes::sphere(Vec3::ZERO, 20.0, 80), shapes::sphere(Vec3::ZERO, 18.5, 80));
        let turned = Mesh::new(inside.verts.clone(), inside.tris.iter().map(|t| [t[0], t[2], t[1]]).collect());
        let m = run(&Mesh::joined([&out, &turned]));
        let (a, b) = m.through.iter().fold((f32::MAX, 0.0f32), |a, w| (a.0.min(*w), a.1.max(*w)));
        // The ball is seen from outside, a cavity in the middle of a block is not.
        assert!(m.zones(1.6).0[0].open && m.zones(1.6).0[0].at.length() > 19.0);
        assert!(a > 1.47 && b < 1.55, "{a} {b}");
        assert_eq!(m.zones(1.6).0.len(), 1);
    }

    #[test]
    fn a_wedge_is_red_up_to_the_right_place() {
        // From 0 to 5 mm over 40 mm.
        let p = |x: f64, z: f64| [DVec3::new(x, 0.0, z), DVec3::new(x, 20.0, z)];
        let (a, b, c) = (p(0.0, 0.0), p(40.0, 0.0), p(40.0, 5.0));
        let m = run(&shapes::prism(&[a[0], b[0], c[0]], &[a[1], b[1], c[1]]));
        for t in 0..m.through.len() {
            let (q, n) = (middle(&m, t), m.mesh.face_normal(t as u32));
            // Straight up from the flat side: an eighth of the way along.
            if n.z < -0.99 && q.x > 0.5 && q.x < 39.5 { assert!((m.through[t] - q.x / 8.0).abs() < 0.02, "{q} {}", m.through[t]); }
        }
        assert_eq!(m.zones(1.0).0.len(), 1);
    }

    #[test]
    fn a_thin_hollow_behind_two_large_triangles() {
        let id = DAffine3::IDENTITY;
        let plate = block(DVec3::ZERO, DVec3::new(40.0, 40.0, 2.0));
        let cut = solid::boolean(&plate, &shapes::sphere(Vec3::new(3.0, 2.0, 9.3), 10.0, 60), &id, solid::Op::Difference).unwrap().mesh;
        // The far face is still two triangles.
        assert_eq!((0..cut.tris.len() as u32).filter(|t| cut.face_normal(*t).z < -0.99).count(), 2);
        let m = run(&cut);
        let z = m.zones(0.5).0;
        assert!(z.len() == 1 && (z[0].least - 0.3).abs() < 0.03 && z[0].at.truncate().distance(crate::glam::Vec2::new(3.0, 2.0)) < 1.0, "{z:?}");
    }

    #[test]
    fn an_edge_is_not_a_thin_wall_but_a_thin_rod_is() {
        // A bulky prism with edges of 60 degrees, then the same as a rod of 1 mm.
        let prism = |side: f64| { let p = |y: f64| [0.0, 1.0, 2.0].map(|k: f64| { let a = k * std::f64::consts::TAU / 3.0; DVec3::new(a.cos() * side / 3f64.sqrt(), y, a.sin() * side / 3f64.sqrt()) }); shapes::prism(&p(0.0), &p(30.0)) };
        let closed = |m: Mesh| if m.volume() < 0.0 { Mesh::new(m.verts.clone(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect()) } else { m };
        assert!(run(&closed(prism(20.0))).zones(1.0).0.is_empty());
        let rod = run(&closed(prism(1.0)));
        let z = rod.zones(1.0).0;
        // Its three corners are edges too; the faces between them are not.
        assert!(z.len() == 1 && z[0].area > 50.0, "{z:?}");
        // A plate standing on a block is thin up to it.
        let t = solid::united(&Mesh::joined([&block(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0)), &block(DVec3::Z * 9.0, DVec3::new(20.0, 0.8, 10.0))])).unwrap().finish().unwrap().mesh;
        let z = run(&t).zones(1.0).0;
        assert!(z.len() == 1 && (z[0].area - 2.0 * 20.0 * 9.0).abs() < 25.0, "{z:?}");
    }

    #[test]
    fn pieces_into_one_another_count_as_one() {
        // Two blocks that share 0.4 mm: thick everywhere, though a face of each lies inside the other.
        let two = Mesh::joined([&block(DVec3::ZERO, DVec3::splat(10.0)), &block(DVec3::X * 9.6, DVec3::splat(10.0))]);
        assert!(run(&two).zones(1.0).0.is_empty());
    }

    #[test]
    fn an_open_surface_is_refused_and_nothing_moves() {
        let m = block(DVec3::ZERO, DVec3::splat(10.0));
        let open = m.part(|t| t > 0).0;
        assert!(map(&open, 0.5, 12.0, &Progress::default()).err().unwrap().contains("ouverte"));
        let (v, t) = (m.verts.clone(), m.tris.clone());
        run(&m);
        assert!(m.verts.iter().zip(&v).all(|(a, b)| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits)) && m.tris == t);
        let stop = Progress::default();
        stop.stop();
        assert!(map(&m, 0.5, 12.0, &stop).is_err());
    }

    /// Measured, not checked: 1.6 million triangles.
    #[test]
    #[ignore]
    fn time_on_a_large_surface() {
        let m = shapes::sphere(Vec3::ZERO, 60.0, 900);
        let t = std::time::Instant::now();
        let r = run(&m);
        println!("{} triangles, {} places : {} ms", m.tris.len(), r.mesh.tris.len(), t.elapsed().as_millis());
        let t = std::time::Instant::now();
        println!("zones : {} en {} ms", r.zones(12.0).0.len(), t.elapsed().as_millis());
    }
}
