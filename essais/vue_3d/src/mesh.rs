//! Triangle meshes: STL reading, welding, normals, ray picking, plane section.
use glam::Vec3;
#[cfg(test)]
use parry3d::query::PointQuery;
use parry3d::query::{Ray, RayCast};
use parry3d::shape::TriMesh;
use rayon::prelude::*;

pub struct Mesh {
    pub bvh: TriMesh,
    pub normals: Vec<Vec3>,
    pub min: Vec3,
    pub max: Vec3,
}

impl Mesh {
    /// `corners`: three positions per triangle. Identical positions become one vertex, nothing moves.
    pub fn from_corners(corners: &[Vec3]) -> Result<Self, String> {
        if corners.len() < 3 || corners.len() > u32::MAX as usize { return Err("maillage vide ou trop grand".into()); }
        if corners.par_iter().any(|p| !p.is_finite()) { return Err("coordonnées invalides".into()); }
        let bits = |v: f32| (v + 0.0).to_bits() as u128; // + 0.0: -0 and 0 are the same place
        let mut keys: Vec<u128> = corners.par_iter().enumerate()
            .map(|(i, p)| bits(p.x) << 96 | bits(p.y) << 64 | bits(p.z) << 32 | i as u128).collect();
        keys.par_sort_unstable();
        let mut first = vec![0u32; corners.len()];
        let mut head = keys[0];
        for &k in &keys {
            if k >> 32 != head >> 32 { head = k; }
            first[k as u32 as usize] = head as u32;
        }
        drop(keys);
        let (mut ids, mut verts) = (vec![0u32; corners.len()], Vec::new());
        for i in 0..corners.len() {
            let f = first[i] as usize;
            ids[i] = if f == i { verts.push(corners[i]); verts.len() as u32 - 1 } else { ids[f] };
        }
        let tris: Vec<[u32; 3]> = ids.chunks_exact(3).map(|t| [t[0], t[1], t[2]])
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect();
        Self::new(verts, tris)
    }

    pub fn new(verts: Vec<Vec3>, tris: Vec<[u32; 3]>) -> Result<Self, String> {
        let mut normals = vec![Vec3::ZERO; verts.len()];
        for t in &tris {
            let [a, b, c] = t.map(|i| verts[i as usize]);
            let n = (b - a).cross(c - a);
            for i in t { normals[*i as usize] += n; }
        }
        normals.par_iter_mut().for_each(|n| *n = n.normalize_or_zero());
        let (min, max) = verts.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let bvh = TriMesh::new(verts, tris).map_err(|e| format!("{e:?}"))?;
        Ok(Self { bvh, normals, min, max })
    }

    pub fn verts(&self) -> &[Vec3] { self.bvh.vertices() }
    pub fn tris(&self) -> &[[u32; 3]] { self.bvh.indices() }

    /// Distance along the ray to the first surface met.
    pub fn hit(&self, origin: Vec3, dir: Vec3) -> Option<f32> {
        self.bvh.cast_local_ray(&Ray::new(origin, dir), f32::MAX, false)
    }

    #[cfg(test)]
    pub fn distance(&self, p: Vec3) -> f32 {
        (self.bvh.project_local_point(p, false).point - p).length()
    }

    /// Segments where the plane n . p = d crosses the mesh. A vertex on the plane counts as above it.
    pub fn section(&self, n: Vec3, d: f32) -> Vec<[Vec3; 2]> {
        section(self.verts(), self.tris(), n, d)
    }
}

pub fn section(v: &[Vec3], tris: &[[u32; 3]], n: Vec3, d: f32) -> Vec<[Vec3; 2]> {
        let side: Vec<f32> = v.par_iter().with_min_len(8192).map(|p| n.dot(*p) - d).collect();
        tris.par_chunks(16384).flat_map_iter(|chunk| {
            let mut out = Vec::new();
            for t in chunk {
                let s = t.map(|i| side[i as usize]);
                let up = s.map(|x| x >= 0.0);
                if up[0] == up[1] && up[1] == up[2] { continue; }
                let mut ends = [Vec3::ZERO; 2];
                let mut k = 0;
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    if up[a] != up[b] {
                        let f = s[a] / (s[a] - s[b]);
                        ends[k] = v[t[a] as usize].lerp(v[t[b] as usize], f);
                        k += 1;
                    }
                }
                out.push(ends);
            }
            out
        }).collect()
}

pub fn read_stl(bytes: &[u8]) -> Result<Mesh, String> {
    if bytes.len() < 84 { return Err("fichier trop court".into()); }
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    if bytes.len() < 84 + 50 * n || (n == 0) { return Err("STL texte ou tronqué (non pris en charge dans cet essai)".into()); }
    let f = |b: &[u8], o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let corners: Vec<Vec3> = bytes[84..84 + 50 * n].par_chunks_exact(50).flat_map_iter(|t| {
        (0..3).map(move |c| Vec3::new(f(t, 12 + 12 * c), f(t, 16 + 12 * c), f(t, 20 + 12 * c)))
    }).collect();
    Mesh::from_corners(&corners)
}

/// Radius of the synthetic bone in a direction (also used to fill the synthetic volume).
pub fn bump(d: Vec3) -> f32 {
    30.0 + 2.0 * (d.x * 7.0).sin() * (d.y * 5.0).cos() + 1.5 * (d.z * 9.0 + d.x * 4.0).sin()
}

/// Closed bumpy ball made of a subdivided cube: 12 n² triangles.
pub fn bumpy_ball(center: Vec3, n: usize) -> Mesh {
    let mut corners = Vec::with_capacity(36 * n * n);
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let at = |i: usize, j: usize| {
                let (a, b) = (i as f32 / n as f32 * 2.0 - 1.0, j as f32 / n as f32 * 2.0 - 1.0);
                let mut p = [0.0; 3];
                p[axis] = sign; p[(axis + 1) % 3] = a; p[(axis + 2) % 3] = b;
                let d = Vec3::from(p).normalize();
                center + d * bump(d)
            };
            for i in 0..n { for j in 0..n {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                let o = if sign > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                corners.extend(o.map(|k| q[k]));
            } }
        }
    }
    Mesh::from_corners(&corners).unwrap()
}

pub fn cylinder(center: Vec3, axis: Vec3, radius: f32, length: f32) -> Mesh {
    let (u, v) = axis.any_orthonormal_pair();
    let ring = |k: usize, s: f32| {
        let a = k as f32 / 64.0 * std::f32::consts::TAU;
        center + axis * (s * length / 2.0) + (u * a.cos() + v * a.sin()) * radius
    };
    let mut c = Vec::new();
    for k in 0..64 {
        let (a, b, d, e) = (ring(k, -1.0), ring((k + 1) % 64, -1.0), ring(k, 1.0), ring((k + 1) % 64, 1.0));
        c.extend([a, b, e, a, e, d, center - axis * (length / 2.0), b, a, center + axis * (length / 2.0), d, e]);
    }
    Mesh::from_corners(&c).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welded_and_closed() {
        let m = bumpy_ball(Vec3::splat(90.0), 40);
        assert_eq!(m.tris().len(), 12 * 40 * 40);
        assert_eq!(m.verts().len(), 6 * 40 * 40 + 2); // Euler: closed, one piece
        let outward = m.verts().iter().zip(&m.normals).all(|(v, n)| (*v - 90.0).dot(*n) > 0.0);
        assert!(outward);
    }

    #[test]
    fn section_of_a_cylinder() {
        let m = cylinder(Vec3::new(10.0, 20.0, 30.0), Vec3::Z, 5.0, 40.0);
        let cut = m.section(Vec3::Z, 33.0);
        let length: f32 = cut.iter().map(|s| s[0].distance(s[1])).sum();
        let polygon = 64.0 * 2.0 * 5.0 * (std::f32::consts::PI / 64.0).sin();
        assert!((length - polygon).abs() < 1e-2, "{length} {polygon}");
        assert!(cut.iter().flatten().all(|p| (p.z - 33.0).abs() < 1e-4));
        assert!(m.section(Vec3::Z, 60.0).is_empty());
    }

    #[test]
    fn click_lands_on_the_surface() {
        use crate::camera::Camera;
        use glam::Vec2;
        let c = Vec3::new(90.0, 80.0, 75.0);
        let m = bumpy_ball(c, 200);
        let size = Vec2::new(1400.0, 900.0);
        let mut worst = 0.0f32;
        let mut hits = 0;
        for ortho in [true, false] {
            let cam = Camera { ortho, center: c, dist: 150.0, ..Camera::new() }.orbit(size / 2.0, Vec2::new(900.0, 300.0), size);
            for i in 0..40 { for j in 0..40 {
                let p = Vec2::new(i as f32 * 35.0, j as f32 * 22.5);
                let (o, d) = cam.ray(p, size);
                if let Some(t) = m.hit(o, d) {
                    let w = o + d * t;
                    let back = cam.project(w, size).unwrap();
                    worst = worst.max(m.distance(w)).max((back - p).length() * cam.mm_per_pixel(size));
                    hits += 1;
                }
            } }
        }
        println!("{hits} clics, pire écart {worst} mm");
        assert!(hits > 300 && worst < 0.01);
    }
}
