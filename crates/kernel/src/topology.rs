//! How triangles hang together: pieces, rims, neighbours, smoothing.
use crate::mesh::{Mesh, Tri};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashMap;

/// Compressed lists: `of(i)` = everything attached to i.
pub struct Lists { start: Vec<u32>, list: Vec<u32> }

impl Lists {
    pub fn new(n: usize, pairs: impl Iterator<Item = (u32, u32)> + Clone) -> Self {
        let mut start = vec![0u32; n + 1];
        for (a, _) in pairs.clone() { start[a as usize + 1] += 1; }
        for i in 0..n { start[i + 1] += start[i]; }
        let (mut at, mut list) = (start.clone(), vec![0; start[n] as usize]);
        for (a, b) in pairs { list[at[a as usize] as usize] = b; at[a as usize] += 1; }
        Self { start, list }
    }
    pub fn of(&self, i: u32) -> &[u32] { &self.list[self.start[i as usize] as usize..self.start[i as usize + 1] as usize] }
    pub fn len(&self) -> usize { self.start.len() - 1 }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
}

/// Vertex -> triangles.
pub fn faces(n: usize, tris: &[Tri]) -> Lists { Lists::new(n, tris.iter().enumerate().flat_map(|(i, t)| t.map(|v| (v, i as u32)))) }

/// For the eye: a surface whose edges sharper than `angle` stay sharp, the rest smooth.
/// (the vertex each one comes from, normals, triangles)
pub fn crisp(m: &crate::Mesh, angle: f32) -> (Vec<u32>, Vec<crate::glam::Vec3>, Vec<Tri>) {
    use crate::glam::Vec3;
    let limit = angle.to_radians().cos();
    let around = faces(m.verts.len(), &m.tris);
    let flat: Vec<Vec3> = (0..m.tris.len() as u32).into_par_iter().map(|t| m.cross(t).normalize_or_zero()).collect();
    // A thin sliver weighs by its angle at the vertex, not by being there.
    let weight = |t: u32, v: u32| {
        let t = m.tris[t as usize];
        let k = t.iter().position(|x| *x == v).unwrap();
        let [a, b, c] = [0, 1, 2].map(|i| m.verts[t[(k + i) % 3] as usize]);
        (b - a).normalize_or_zero().dot((c - a).normalize_or_zero()).clamp(-1.0, 1.0).acos()
    };
    let split: Vec<Vec<(Vec3, Vec<u32>)>> = (0..m.verts.len() as u32).into_par_iter().map(|v| {
        let l = around.of(v);
        let smooth = |t: u32| l.iter().filter(|x| flat[**x as usize].dot(flat[t as usize]) > limit).map(|x| flat[*x as usize] * weight(*x, v)).sum::<Vec3>().normalize_or(flat[t as usize]);
        let mut out: Vec<(Vec3, Vec<u32>)> = vec![];
        for t in l {
            let n = smooth(*t);
            match out.iter_mut().find(|o| o.0.dot(n) > 0.9999) { Some(o) => o.1.push(*t), None => out.push((n, vec![*t])) }
        }
        out
    }).collect();
    let (mut from, mut normals, mut tris) = (vec![], vec![], m.tris.clone());
    for (v, l) in split.into_iter().enumerate() {
        for (n, l) in l {
            for t in l { let k = m.tris[t as usize].iter().position(|x| *x == v as u32).unwrap(); tris[t as usize][k] = from.len() as u32; }
            from.push(v as u32);
            normals.push(n);
        }
    }
    (from, normals, tris)
}

/// Vertex -> vertices, each once.
pub fn neighbours(n: usize, tris: &[Tri]) -> Lists {
    let f = faces(n, tris);
    let around: Vec<Vec<u32>> = (0..n as u32).into_par_iter().map(|v| {
        let mut l: Vec<u32> = f.of(v).iter().flat_map(|t| tris[*t as usize]).filter(|k| *k != v).collect();
        l.sort_unstable();
        l.dedup();
        l
    }).collect();
    Lists::new(n, around.iter().enumerate().flat_map(|(v, l)| l.iter().map(move |k| (v as u32, *k))))
}

struct Joined(Vec<u32>);
impl Joined {
    fn root(&mut self, mut i: u32) -> u32 { while self.0[i as usize] != i { let p = self.0[self.0[i as usize] as usize]; self.0[i as usize] = p; i = p; } i }
    fn join(&mut self, a: u32, b: u32) { let (a, b) = (self.root(a), self.root(b)); if a != b { self.0[a.max(b) as usize] = a.min(b); } }
}

/// Piece number of each triangle (pieces touch by a vertex or more), and how many pieces.
pub fn components(n: usize, tris: &[Tri]) -> (Vec<u32>, usize) {
    let mut j = Joined((0..n as u32).collect());
    for t in tris { j.join(t[0], t[1]); j.join(t[1], t[2]); }
    let mut number = HashMap::new();
    let ids = tris.iter().map(|t| { let k = number.len() as u32; *number.entry(j.root(t[0])).or_insert(k) }).collect();
    (ids, number.len())
}

/// Separate pieces, largest number of triangles first.
pub fn pieces(m: &Mesh) -> Vec<Mesh> {
    let (ids, n) = components(m.verts.len(), &m.tris);
    if n == 1 { return vec![Mesh::new(m.verts.clone(), m.tris.clone())]; }
    let mut sorted: Vec<(u32, Vec<Tri>)> = (0..n as u32).map(|k| (k, vec![])).collect();
    for (t, id) in m.tris.iter().zip(ids) { sorted[id as usize].1.push(*t); }
    sorted.sort_by_key(|(k, t)| (std::cmp::Reverse(t.len()), *k));
    let mut number = vec![u32::MAX; m.verts.len()];
    sorted.into_iter().map(|(_, mut tris)| {
        let mut verts = Vec::new();
        for i in tris.iter_mut().flatten() {
            let k = &mut number[*i as usize];
            if *k == u32::MAX { *k = verts.len() as u32; verts.push(m.verts[*i as usize]); }
            *i = *k;
        }
        Mesh::new(verts, tris)
    }).collect()
}

/// Rims of an open surface as closed loops, each walked with the surface on its left.
pub fn rims(tris: &[Tri]) -> Vec<Vec<u32>> {
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for (a, b) in crate::repair::open_edges(tris) { next.entry(a).or_default().push(b); }
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut out = Vec::new();
    for s in starts {
        while next.get(&s).is_some_and(|l| !l.is_empty()) {
            let mut path = vec![s];
            while let Some(n) = next.get_mut(path.last().unwrap()).and_then(|l| l.pop()) {
                if let Some(k) = path.iter().position(|p| *p == n) {
                    out.push(path.split_off(k));
                    path.push(n);
                    if path.len() == 1 { break; }
                } else { path.push(n); }
            }
        }
    }
    out
}

/// Blender's Smooth modifier: every vertex goes a part of the way to the mean of its neighbours, several times.
/// `weight`: 0 keeps the vertex exactly where it is.
pub fn smooth(m: &Mesh, factor: f32, times: usize, weight: impl Fn(u32) -> f32 + Sync) -> Mesh {
    let around = neighbours(m.verts.len(), &m.tris);
    let w: Vec<f32> = (0..m.verts.len() as u32).into_par_iter().map(|i| weight(i) * factor).collect();
    let mut p = m.verts.clone();
    for _ in 0..times {
        p = (0..p.len()).into_par_iter().map(|i| {
            let l = around.of(i as u32);
            if w[i] == 0.0 || l.is_empty() { return p[i]; }
            p[i].lerp(l.iter().map(|k| p[*k as usize]).sum::<Vec3>() / l.len() as f32, w[i])
        }).collect();
    }
    Mesh::new(p, m.tris.clone())
}

/// Values carried by the vertices, evened out the same way.
pub fn smooth_values(around: &Lists, values: &mut Vec<f32>, times: usize) {
    for _ in 0..times {
        *values = (0..values.len()).into_par_iter().map(|i| {
            let l = around.of(i as u32);
            if l.is_empty() { values[i] } else { 0.5 * values[i] + 0.5 * l.iter().map(|k| values[*k as usize]).sum::<f32>() / l.len() as f32 }
        }).collect();
    }
}

/// Every edge longer than `max` is cut in half until none is left, neighbours included: no crack appears.
/// Positions of the original vertices are kept.
pub fn subdivide(m: &Mesh, max: f32, inside: impl Fn(Vec3) -> bool) -> Mesh { cut_long(m, max, 12, |v, a, b| inside((v[a as usize] + v[b as usize]) / 2.0)) }

/// The same, a few rounds only, on the edges chosen by their two ends (added vertices: numbers after the original ones).
pub fn halve(m: &Mesh, max: f32, rounds: usize, chosen: impl Fn(u32, u32) -> bool) -> Mesh { cut_long(m, max, rounds, |_, a, b| chosen(a, b)) }

fn cut_long(m: &Mesh, max: f32, rounds: usize, chosen: impl Fn(&[Vec3], u32, u32) -> bool) -> Mesh {
    let (mut v, mut t) = (m.verts.clone(), m.tris.clone());
    for _ in 0..rounds {
        let mut middle: HashMap<(u32, u32), u32> = HashMap::new();
        for f in &t {
            for k in 0..3 {
                let (a, b) = (f[k].min(f[(k + 1) % 3]), f[k].max(f[(k + 1) % 3]));
                let (p, q) = (v[a as usize], v[b as usize]);
                if p.distance(q) > max && chosen(&v, a, b) { middle.entry((a, b)).or_insert_with(|| { v.push((p + q) / 2.0); v.len() as u32 - 1 }); }
            }
        }
        if middle.is_empty() { break; }
        let mid = |a: u32, b: u32| middle.get(&(a.min(b), a.max(b))).copied();
        let mut next = Vec::with_capacity(t.len() * 2);
        for f in &t {
            let m = [mid(f[0], f[1]), mid(f[1], f[2]), mid(f[2], f[0])];
            match m.iter().flatten().count() {
                0 => next.push(*f),
                3 => { let [a, b, c] = m.map(Option::unwrap); next.extend([[f[0], a, c], [f[1], b, a], [f[2], c, b], [a, b, c]]); }
                1 => { let k = m.iter().position(|x| x.is_some()).unwrap(); let (p, q, r, x) = (f[k], f[(k + 1) % 3], f[(k + 2) % 3], m[k].unwrap()); next.extend([[p, x, r], [x, q, r]]); }
                _ => {
                    let k = m.iter().position(|x| x.is_none()).unwrap(); // edge k is whole
                    let (p, q, r) = (f[k], f[(k + 1) % 3], f[(k + 2) % 3]);
                    let (x, y) = (m[(k + 1) % 3].unwrap(), m[(k + 2) % 3].unwrap()); // on q-r, r-p
                    next.push([x, r, y]);
                    if v[p as usize].distance(v[x as usize]) < v[q as usize].distance(v[y as usize]) { next.extend([[p, q, x], [p, x, y]]); } else { next.extend([[p, q, y], [q, x, y]]); }
                }
            }
        }
        t = next;
    }
    Mesh::new(v, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;

    #[test]
    fn pieces_rims_and_subdivision() {
        let (a, b) = (bumpy_ball(Vec3::ZERO, 8), bumpy_ball(Vec3::X * 100.0, 12));
        let two = Mesh::joined([&a, &b]);
        let p = pieces(&two);
        assert_eq!((p.len(), p[0].tris.len(), p[1].tris.len()), (2, b.tris.len(), a.tris.len()));
        let (cup, _) = b.part(|t| b.corners(t)[0].z > 5.0);
        let r = rims(&cup.tris);
        assert_eq!(r.iter().filter(|r| r.len() > 10).count(), 1);
        let fine = subdivide(&a, 2.0, |_| true);
        assert!(crate::repair::is_closed(&fine.tris) && (fine.volume() / a.volume() - 1.0).abs() < 1e-5);
        assert!(fine.tris.iter().all(|t| (0..3).all(|k| fine.verts[t[k] as usize].distance(fine.verts[t[(k + 1) % 3] as usize]) <= 2.0)));
    }

    #[test]
    fn smoothing_respects_weights() {
        let m = bumpy_ball(Vec3::ZERO, 30);
        let s = smooth(&m, 0.5, 10, |i| if m.verts[i as usize].x > 0.0 { 0.0 } else { 1.0 });
        assert!((0..m.verts.len()).all(|i| m.verts[i].x <= 0.0 || m.verts[i] == s.verts[i]));
        assert!(s.verts != m.verts);
    }
}
