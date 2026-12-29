//! Does a surface cross itself? Triangles without a common vertex must not cut each other.
use crate::mesh::Mesh;
use glam::DVec3;
use rayon::prelude::*;

fn edge_cuts(p: DVec3, q: DVec3, t: [DVec3; 3]) -> bool {
    let vol = |a: DVec3, b: DVec3, c: DVec3, d: DVec3| (b - a).cross(c - a).dot(d - a);
    let (s, e) = (vol(t[0], t[1], t[2], p), vol(t[0], t[1], t[2], q));
    if s * e >= 0.0 { return false; }
    let (a, b, c) = (vol(p, q, t[0], t[1]), vol(p, q, t[1], t[2]), vol(p, q, t[2], t[0]));
    (a > 0.0 && b > 0.0 && c > 0.0) || (a < 0.0 && b < 0.0 && c < 0.0)
}

/// Number of triangles that cut another one.
pub fn count(m: &Mesh) -> usize {
    let corners = |i: u32| m.tris()[i as usize].map(|k| m.verts()[k as usize].as_dvec3());
    (0..m.tris().len() as u32).into_par_iter().filter(|&i| {
        let (t, a) = (m.tris()[i as usize], corners(i));
        let near = m.bvh.triangle(i).local_aabb();
        m.bvh.bvh().intersect_aabb(&near).any(|j| {
            if j == i || m.tris()[j as usize].iter().any(|k| t.contains(k)) { return false; }
            let b = corners(j);
            (0..3).any(|k| edge_cuts(a[k], a[(k + 1) % 3], b) || edge_cuts(b[k], b[(k + 1) % 3], a))
        })
    }).count()
}
