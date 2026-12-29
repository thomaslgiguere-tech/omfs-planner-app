//! Does a surface cross itself? Triangles without a common vertex must not cut each other.
use crate::mesh::Mesh;
use glam::DVec3;
use rayon::prelude::*;

/// mm: vertices are kept in single precision, a few millionths of a millimetre off at 100 mm.
const ROUNDING: f64 = 1e-4;

fn edge_cuts(p: DVec3, q: DVec3, t: [DVec3; 3]) -> bool {
    let vol = |a: DVec3, b: DVec3, c: DVec3, d: DVec3| (b - a).cross(c - a).dot(d - a);
    let (s, e) = (vol(t[0], t[1], t[2], p), vol(t[0], t[1], t[2], q));
    if s * e >= 0.0 { return false; }
    // Triangles thinner than a rounding cross each other by nothing one could print.
    let two = (t[1] - t[0]).cross(t[2] - t[0]).length();
    let longest = (0..3).map(|k| t[k].distance(t[(k + 1) % 3])).fold(0.0, f64::max);
    if two < longest * ROUNDING || s.abs().min(e.abs()) < two * ROUNDING { return false; }
    let (a, b, c) = (vol(p, q, t[0], t[1]), vol(p, q, t[1], t[2]), vol(p, q, t[2], t[0]));
    (a > 0.0 && b > 0.0 && c > 0.0) || (a < 0.0 && b < 0.0 && c < 0.0)
}

/// Number of triangles that cut another one.
pub fn count(m: &Mesh) -> usize {
    let corners = |i: u32| m.corners(i).map(|p| p.as_dvec3());
    (0..m.tris.len() as u32).into_par_iter().filter(|&i| {
        let (t, a) = (m.tris[i as usize], corners(i));
        let c = m.corners(i);
        m.in_box(c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2])).into_iter().any(|j| {
            if j == i || m.tris[j as usize].iter().any(|k| t.contains(k)) { return false; }
            let b = corners(j);
            (0..3).any(|k| edge_cuts(a[k], a[(k + 1) % 3], b) || edge_cuts(b[k], b[(k + 1) % 3], a))
        })
    }).count()
}
