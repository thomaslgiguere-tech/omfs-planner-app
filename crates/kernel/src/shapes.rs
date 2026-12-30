//! Simple closed shapes, and synthetic anatomy for the tests.
use crate::mesh::Mesh;
use glam::{DVec3, Vec3};

/// Radius of the synthetic bone in a direction (also used to fill the synthetic volume).
pub fn bump(d: Vec3) -> f32 { 30.0 + 2.0 * (d.x * 7.0).sin() * (d.y * 5.0).cos() + 1.5 * (d.z * 9.0 + d.x * 4.0).sin() }

/// Closed ball made of a subdivided cube, 12 n² triangles, radius given by direction.
pub fn ball(center: Vec3, n: usize, radius: impl Fn(Vec3) -> f32) -> Mesh {
    let mut corners = Vec::with_capacity(36 * n * n);
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let at = |i: usize, j: usize| {
                let (a, b) = (i as f32 / n as f32 * 2.0 - 1.0, j as f32 / n as f32 * 2.0 - 1.0);
                let mut p = [0.0; 3];
                p[axis] = sign; p[(axis + 1) % 3] = a; p[(axis + 2) % 3] = b;
                let d = Vec3::from(p).normalize();
                center + d * radius(d)
            };
            for i in 0..n { for j in 0..n {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                corners.extend(if sign > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] }.map(|k| q[k]));
            } }
        }
    }
    Mesh::from_corners(&corners).unwrap()
}

pub fn bumpy_ball(center: Vec3, n: usize) -> Mesh { ball(center, n, bump) }
pub fn sphere(center: Vec3, radius: f32, n: usize) -> Mesh { ball(center, n, |_| radius) }

/// Two directions across an axis, the same as the add-on's pins: the facets of round parts then fall at the same places.
pub fn across(axis: DVec3) -> (DVec3, DVec3) {
    let u = axis.cross(if axis.x.abs() < 0.9 { DVec3::X } else { DVec3::Y }).normalize();
    (u, axis.cross(u))
}
/// The same for its cylinders, the second one kept as upright as can be (Blender's "track to").
pub fn upright(axis: DVec3) -> (DVec3, DVec3) {
    let v = (DVec3::Z - axis * axis.z).try_normalize().filter(|_| axis.z.abs() < 1.0 - 1e-12).unwrap_or(DVec3::Y);
    (v.cross(axis), v)
}

/// Straight tube or cone frustum between two points.
pub fn cone(a: DVec3, b: DVec3, ra: f64, rb: f64, sides: usize) -> Mesh {
    let (u, v) = upright((b - a).normalize());
    let ring = |c: DVec3, r: f64, k: usize| { let t = k as f64 / sides as f64 * std::f64::consts::TAU; (c + (u * t.cos() + v * t.sin()) * r).as_vec3() };
    let mut verts: Vec<Vec3> = (0..sides).map(|k| ring(a, ra, k)).chain((0..sides).map(|k| ring(b, rb, k))).collect();
    verts.extend([a.as_vec3(), b.as_vec3()]);
    let n = sides as u32;
    let mut tris = Vec::new();
    for k in 0..n {
        let j = (k + 1) % n;
        tris.extend([[k, j, n + j], [k, n + j, n + k], [2 * n, j, k], [2 * n + 1, n + k, n + j]]);
    }
    Mesh::new(verts, tris)
}

pub fn cylinder(center: Vec3, axis: Vec3, radius: f32, length: f32) -> Mesh {
    let h = axis.as_dvec3().normalize() * (length as f64 / 2.0);
    cone(center.as_dvec3() - h, center.as_dvec3() + h, radius as f64, radius as f64, 64)
}

/// Box from its centre, three unit axes and full sizes.
pub fn slab(center: DVec3, axes: [DVec3; 3], size: DVec3) -> Mesh {
    let p = |x: f64, y: f64, z: f64| (center + axes[0] * (x * size.x) + axes[1] * (y * size.y) + axes[2] * (z * size.z)).as_vec3();
    let q: Vec<Vec3> = (0..8).map(|c| p((c & 1) as f64 - 0.5, (c >> 1 & 1) as f64 - 0.5, (c >> 2 & 1) as f64 - 0.5)).collect();
    let mut t = vec![[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
    if axes[0].cross(axes[1]).dot(axes[2]) < 0.0 { t.iter_mut().for_each(|t| t.swap(1, 2)); }
    Mesh::new(q, t)
}

/// The profile of a rounded edge: from 0 to a quarter turn.
const ROUND: usize = 12;
/// A cylinder along Z around the origin, its two rims rounded by `edge`.
pub fn rounded_cylinder(radius: f64, length: f64, edge: f64, sides: usize) -> Mesh {
    let e = edge.min(radius * 0.999).min(length / 2.0 * 0.999);
    let turn = |k: usize| (k as f64 / ROUND as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
    let up = (0..=ROUND).map(|k| { let (s, c) = turn(k); (radius - e + e * s, length / 2.0 - e + e * c) });
    let down = (0..=ROUND).map(|k| { let (s, c) = turn(k); (radius - e + e * c, -length / 2.0 + e - e * s) });
    let rings: Vec<(f64, f64)> = up.chain(down).collect();
    let mut v: Vec<Vec3> = rings.iter().flat_map(|(r, z)| (0..sides).map(move |k| { let a = k as f64 / sides as f64 * std::f64::consts::TAU; DVec3::new(r * a.cos(), r * a.sin(), *z).as_vec3() })).collect();
    let at = |i: usize, k: usize| (i * sides + k % sides) as u32;
    let mut t: Vec<[u32; 3]> = (0..rings.len() - 1).flat_map(|i| (0..sides).flat_map(move |k| [[at(i, k), at(i + 1, k), at(i + 1, k + 1)], [at(i, k), at(i + 1, k + 1), at(i, k + 1)]])).collect();
    let n = v.len() as u32;
    v.extend([Vec3::Z * (length / 2.0) as f32, Vec3::NEG_Z * (length / 2.0) as f32]);
    for k in 0..sides { t.extend([[n, at(0, k), at(0, k + 1)], [n + 1, at(rings.len() - 1, k + 1), at(rings.len() - 1, k)]]); }
    Mesh::new(v, t)
}

/// A box around the origin, its edges and corners rounded by `edge`.
pub fn rounded_box(size: DVec3, edge: f64) -> Mesh {
    let half = size / 2.0;
    let e = edge.min(half.min_element() * 0.999);
    // Each face goes from one corner to the other: a quarter of a ball at both ends, flat between them.
    let steps: Vec<(f64, f64)> = [-1.0, 1.0].into_iter().flat_map(|s: f64| (0..=ROUND / 2).map(move |k| { let k = k as f64 / (ROUND / 2) as f64; (s, if s < 0.0 { k - 1.0 } else { k }) })).collect();
    let n = steps.len();
    let (mut v, mut t) = (vec![], vec![]);
    for axis in 0..3 { for side in [-1.0, 1.0] {
        let from = v.len() as u32;
        for (sj, j) in &steps { for (si, i) in &steps {
            let mut to = DVec3::ZERO;
            // Equal angles along the edge, not equal lengths.
            (to[axis], to[(axis + 1) % 3], to[(axis + 2) % 3]) = (side, (i * std::f64::consts::FRAC_PI_4).tan(), (j * std::f64::consts::FRAC_PI_4).tan());
            let mut corner = DVec3::ZERO;
            (corner[axis], corner[(axis + 1) % 3], corner[(axis + 2) % 3]) = (side, *si, *sj);
            v.push((corner * (half - e) + to.normalize() * e).as_vec3());
        } }
        for j in 0..n - 1 { for i in 0..n - 1 {
            let p = |i: usize, j: usize| from + (j * n + i) as u32;
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            if side > 0.0 { t.extend([[a, b, c], [a, c, d]]); } else { t.extend([[a, c, b], [a, d, c]]); }
        } }
    } }
    let (v, t) = crate::mesh::weld(&v, &t);
    Mesh::new(v, t)
}

/// Closed solid between two outlines, both counter-clockwise seen from `top`'s side. Quadrilateral walls.
pub fn prism(top: &[DVec3], bottom: &[DVec3]) -> Mesh {
    let n = top.len() as u32;
    // Flat outline: triangulated in the plane where it is largest.
    let normal = (0..top.len()).map(|i| (top[i] - top[0]).cross(top[(i + 1) % top.len()] - top[0])).sum::<DVec3>().normalize();
    let (u, v) = normal.any_orthonormal_pair();
    let flat: Vec<[f64; 2]> = top.iter().map(|p| [p.dot(u), p.dot(v)]).collect();
    let cap = crate::solid::triangulate(&[flat]);
    let mut t: Vec<[u32; 3]> = cap.clone();
    t.extend(cap.iter().map(|t| [t[0] + n, t[2] + n, t[1] + n]));
    for i in 0..n { let j = (i + 1) % n; t.extend([[i, n + i, n + j], [i, n + j, j]]); }
    Mesh::new(top.iter().chain(bottom).map(|p| p.as_vec3()).collect(), t)
}

/// Round tube along a path, closed by flat ends; `radius(k)` at each point.
pub fn tube(path: &[DVec3], radius: impl Fn(usize) -> f64, sides: usize) -> Mesh {
    let n = path.len();
    let dir = |i: usize| (path[(i + 1).min(n - 1)] - path[i.max(1) - 1]).normalize();
    let mut u = across(dir(0)).0;
    let (mut verts, mut tris) = (Vec::new(), Vec::new());
    for i in 0..n {
        let d = dir(i);
        u = (u - d * u.dot(d)).normalize(); // carried along: no twist
        let v = d.cross(u);
        for k in 0..sides { let a = k as f64 / sides as f64 * std::f64::consts::TAU; verts.push((path[i] + (u * a.cos() + v * a.sin()) * radius(i)).as_vec3()); }
    }
    let at = |i: usize, k: usize| (i * sides + k % sides) as u32;
    for i in 0..n - 1 { for k in 0..sides { tris.extend([[at(i, k), at(i, k + 1), at(i + 1, k + 1)], [at(i, k), at(i + 1, k + 1), at(i + 1, k)]]); } }
    verts.extend([path[0].as_vec3(), path[n - 1].as_vec3()]);
    let (a, b) = ((n * sides) as u32, (n * sides) as u32 + 1);
    for k in 0..sides { tris.extend([[a, at(0, k + 1), at(0, k)], [b, at(n - 1, k), at(n - 1, k + 1)]]); }
    Mesh::new(verts, tris)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repair::open_edges;

    #[test]
    fn closed_and_outward() {
        let l = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 30.0], [0.0, 30.0]];
        let top: Vec<_> = l.iter().map(|p| DVec3::new(p[0], p[1], 5.0 + p[0] * 0.2)).collect();
        let low: Vec<_> = top.iter().map(|p| *p - DVec3::Z * 7.0).collect();
        let path: Vec<_> = (0..20).map(|k| { let a = k as f64 * 0.1; DVec3::new(20.0 * a.cos(), 20.0 * a.sin(), k as f64) }).collect();
        for (m, v) in [(prism(&top, &low), 500.0 * 7.0), (slab(DVec3::ONE, [DVec3::Y, DVec3::X, DVec3::Z], DVec3::new(2.0, 3.0, 4.0)), 24.0),
            (cone(DVec3::ZERO, DVec3::X * 9.0, 2.0, 1.0, 96), std::f64::consts::PI * 9.0 / 3.0 * 7.0), (cylinder(Vec3::ZERO, Vec3::Y, 2.0, 5.0), 20.0 * std::f64::consts::PI)] {
            assert!(open_edges(&m.tris).is_empty());
            assert!((m.volume() / v - 1.0).abs() < 3e-3, "{} {v}", m.volume());
        }
        // Rounded: what the edges lose, and never past the sizes asked.
        use std::f64::consts::PI;
        for e in [0.5, 2.0, 50.0] {
            let m = rounded_box(DVec3::new(20.0, 12.0, 8.0), e);
            let r = e.min(3.996);
            let (a, b, c) = (20.0 - 2.0 * r, 12.0 - 2.0 * r, 8.0 - 2.0 * r);
            let v = a * b * c + 2.0 * r * (a * b + b * c + a * c) + PI * r * r * (a + b + c) + 4.0 / 3.0 * PI * r.powi(3);
            assert!(open_edges(&m.tris).is_empty() && (m.volume() / v - 1.0).abs() < 6e-3, "{e}: {} {v}", m.volume());
            assert!((m.max - Vec3::new(10.0, 6.0, 4.0)).length() < 1e-4 && (m.min + m.max).length() < 1e-4);
            let m = rounded_cylinder(5.0, 12.0, e, 96);
            let r = e.min(4.995);
            // Straight part, then the two ends: a disc growing by a quarter circle.
            let v = PI * 25.0 * (12.0 - 2.0 * r) + 2.0 * PI * ((5.0 - r).powi(2) * r + (5.0 - r) * PI * r * r / 2.0 + 2.0 / 3.0 * r.powi(3));
            assert!(open_edges(&m.tris).is_empty() && (m.volume() / v - 1.0).abs() < 4e-3, "{e}: {} {v}", m.volume());
            assert!(crate::crossing::count(&m) == 0 && crate::crossing::count(&rounded_box(DVec3::splat(9.0), e)) == 0);
        }
        let t = tube(&path, |_| 1.5, 24);
        assert!(open_edges(&t.tris).is_empty() && t.volume() > 0.0);
    }
}
