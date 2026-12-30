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

pub(crate) struct Joined(pub Vec<u32>);
impl Joined {
    pub fn root(&mut self, mut i: u32) -> u32 { while self.0[i as usize] != i { let p = self.0[self.0[i as usize] as usize]; self.0[i as usize] = p; i = p; } i }
    pub fn join(&mut self, a: u32, b: u32) { let (a, b) = (self.root(a), self.root(b)); if a != b { self.0[a.max(b) as usize] = a.min(b); } }
}

/// Piece number of each triangle (pieces touch by a vertex or more), and how many pieces.
pub fn components(n: usize, tris: &[Tri]) -> (Vec<u32>, usize) {
    let mut j = Joined((0..n as u32).collect());
    for t in tris { j.join(t[0], t[1]); j.join(t[1], t[2]); }
    let mut number = HashMap::new();
    let ids = tris.iter().map(|t| { let k = number.len() as u32; *number.entry(j.root(t[0])).or_insert(k) }).collect();
    (ids, number.len())
}

/// Piece number of each triangle, solids that only touch counted apart: files merge the points two of them have in
/// common, so that along a common edge four faces or more meet. There, the two faces around the same matter go together.
pub fn solids(m: &Mesh) -> (Vec<u32>, usize) {
    // Every use of an edge: its ends, the triangle, the way it runs.
    let mut e: Vec<(u64, u32, bool)> = m.tris.par_iter().enumerate().flat_map_iter(|(i, t)| {
        [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].map(|(a, b)| ((a.min(b) as u64) << 32 | a.max(b) as u64, i as u32, a < b))
    }).collect();
    e.par_sort_unstable();
    let mut j = Joined((0..m.tris.len() as u32).collect());
    let shared: Vec<&[(u64, u32, bool)]> = e.chunk_by(|a, b| a.0 == b.0).filter(|c| {
        if c.len() == 2 { j.join(c[0].1, c[1].1); }
        c.len() > 2
    }).collect();
    // Patches between those edges, put together by what most of their common edge says: one flat triangle may be wrong.
    let mut votes: HashMap<(u32, u32), (f64, f64)> = HashMap::new();
    for c in shared {
        let (a, b) = (m.verts[(c[0].0 >> 32) as usize].as_dvec3(), m.verts[c[0].0 as u32 as usize].as_dvec3());
        let length = a.distance(b);
        let u = (b - a) / length;
        let x = u.any_orthonormal_vector();
        let y = u.cross(x);
        let mut l: Vec<(i64, bool, u32)> = c.iter().map(|&(k, t, along)| {
            let far = m.tris[t as usize].into_iter().find(|&i| i != (k >> 32) as u32 && i != k as u32).unwrap_or(k as u32);
            let d = m.verts[far as usize].as_dvec3() - a;
            // Two faces lying on one another: the one that closes its solid comes before the one that opens the next.
            ((d.dot(y).atan2(d.dot(x)) / SAME_ANGLE).round() as i64, !along, t)
        }).collect();
        l.sort_unstable();
        let mut mate = vec![usize::MAX; l.len()];
        let mut open: Vec<usize> = vec![];
        // Matter goes from a face running backwards to the next one running forwards; twice round, for the one astride.
        for k in (0..l.len()).chain(0..l.len()) {
            if mate[k] != usize::MAX { continue; }
            if l[k].1 { if !open.contains(&k) { open.push(k); } } else if let Some(o) = open.pop() { (mate[k], mate[o]) = (o, k); }
        }
        for p in 0..l.len() { for q in p + 1..l.len() {
            let (r, s) = (j.root(l[p].2), j.root(l[q].2));
            if r == s { continue; }
            let v = votes.entry((r.min(s), r.max(s))).or_default();
            if mate[p] == q { v.0 += length } else { v.1 += length }
        } }
    }
    for ((a, b), (yes, no)) in votes { if yes > no { j.join(a, b); } }
    let mut number = HashMap::new();
    let ids = (0..m.tris.len() as u32).map(|t| { let k = number.len() as u32; *number.entry(j.root(t)).or_insert(k) }).collect();
    (ids, number.len())
}
/// rad, faces closer than this around an edge lie on one another
const SAME_ANGLE: f64 = 2e-3;

/// Separate pieces, largest number of triangles first.
pub fn pieces(m: &Mesh) -> Vec<Mesh> { sorted(m, components(m.verts.len(), &m.tris)) }
/// The same, solids that only touch taken apart.
pub fn solid_pieces(m: &Mesh) -> Vec<Mesh> { sorted(m, solids(m)) }
fn sorted(m: &Mesh, (ids, n): (Vec<u32>, usize)) -> Vec<Mesh> {
    if n == 1 { return vec![Mesh::new(m.verts.clone(), m.tris.clone())]; }
    let mut sorted: Vec<(u32, Vec<Tri>)> = (0..n as u32).map(|k| (k, vec![])).collect();
    for (t, id) in m.tris.iter().zip(ids) { sorted[id as usize].1.push(*t); }
    sorted.sort_by_key(|(k, t)| (std::cmp::Reverse(t.len()), *k));
    // Solids that touch share vertices: each has its own numbers.
    let mut number = vec![(u32::MAX, 0u32); m.verts.len()];
    sorted.into_iter().map(|(piece, mut tris)| {
        let mut verts = Vec::new();
        for i in tris.iter_mut().flatten() {
            let k = &mut number[*i as usize];
            if k.0 != piece { *k = (piece, verts.len() as u32); verts.push(m.verts[*i as usize]); }
            *i = k.1;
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

/// Every vertex goes a part of the way to the mean of its neighbours, several times. (Blender's Smooth modifier with a
/// factor f does half of f: it aims at the middles of the edges.)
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

/// The part of a surface where a value carried by its vertices is above a level, cut clean along that level: no
/// staircase. Points of the cut stay on the surface.
pub fn above(m: &Mesh, values: &[f32], level: f32) -> Mesh {
    let (mut verts, mut tris) = (m.verts.clone(), vec![]);
    let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        let on = t.map(|i| values[i as usize] > level);
        let n = on.iter().filter(|x| **x).count();
        if n == 3 { tris.push(*t); }
        if n == 0 || n == 3 { continue; }
        // Start at the vertex alone on its side.
        let k = (0..3).find(|k| on[*k] == (n == 1)).unwrap();
        let [a, b, c] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
        let mut between = |p: u32, q: u32| *cut.entry((p.min(q), p.max(q))).or_insert_with(|| {
            let (p, q) = (p.min(q), p.max(q));
            let (u, w) = (values[p as usize], values[q as usize]);
            // Never against an end: no sliver.
            verts.push(m.verts[p as usize].lerp(m.verts[q as usize], ((level - u) / (w - u)).clamp(0.1, 0.9)));
            verts.len() as u32 - 1
        });
        let (x, y) = (between(a, b), between(a, c));
        if n == 1 { tris.push([a, x, y]); } else { tris.extend([[x, b, c], [x, c, y]]); }
    }
    Mesh::new(verts, tris).part(|_| true).0
}

/// Triangles reached from one of them without crossing a fold sharper than `angle` (degrees).
pub fn facet(m: &Mesh, from: u32, angle: f32) -> Vec<u32> {
    let around = faces(m.verts.len(), &m.tris);
    let limit = angle.to_radians().cos();
    let mut seen = vec![false; m.tris.len()];
    seen[from as usize] = true;
    let mut out = vec![from];
    let mut k = 0;
    while k < out.len() {
        let f = out[k];
        k += 1;
        let (t, n) = (m.tris[f as usize], m.face_normal(f));
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            for g in around.of(a) {
                if !seen[*g as usize] && m.tris[*g as usize].contains(&b) && (m.face_normal(*g).dot(n) > limit || m.cross(*g).length() < 1e-9) { seen[*g as usize] = true; out.push(*g); }
            }
        }
    }
    out
}

/// A thick shell on an open surface: its inside face `gap` away along the normals, its outside face `gap + thickness`
/// away along evened normals, then smoothed; the inside face is never smoothed. The first half of the vertices is inside.
pub fn shell(sheet: &Mesh, gap: f32, thickness: f32, smoothing: usize) -> Mesh { shell_edged(sheet, gap, thickness, smoothing, 0.0) }

/// Values along a closed rim, each the mean of those around it (bell of half-width `wide` mm).
fn along_rim(at: &[Vec3], values: &[Vec3], wide: f32) -> Vec<Vec3> {
    let n = at.len();
    let step: Vec<f32> = (0..n).map(|i| at[i].distance(at[(i + 1) % n])).collect();
    (0..n).into_par_iter().map(|i| {
        // Each place counts for the length of rim it stands for: crowded vertices weigh no more.
        let part = |k: usize| (step[k] + step[(k + n - 1) % n]) / 2.0;
        let (mut sum, mut w) = (values[i] * part(i), part(i));
        for forward in [true, false] {
            let (mut k, mut d) = (i, 0.0);
            for _ in 0..n / 2 {
                if forward { d += step[k]; k = (k + 1) % n; } else { k = (k + n - 1) % n; d += step[k]; }
                if d > 2.5 * wide { break; }
                let g = (-(d / wide).powi(2) / 2.0).exp() * part(k);
                sum += values[k] * g;
                w += g;
            }
        }
        if w > 0.0 { sum / w } else { values[i] }
    }).collect()
}

/// The same, its outer edge as even as the inner one when `edge` > 0: the relief of the bone there is levelled over
/// that many mm. The inside face stays as it is.
pub fn shell_edged(sheet: &Mesh, gap: f32, thickness: f32, smoothing: usize, edge: f32) -> Mesh {
    let n = sheet.verts.len();
    let around = neighbours(n, &sheet.tris);
    let normals = sheet.normals();
    let mut even = normals.to_vec();
    for _ in 0..smoothing {
        even = (0..n).into_par_iter().map(|i| { let l = around.of(i as u32); (even[i] + l.iter().map(|k| even[*k as usize]).sum::<Vec3>() / l.len().max(1) as f32).normalize_or(even[i]) }).collect();
    }
    let rims = if edge > 0.0 { rims(&sheet.tris) } else { vec![] };
    let mut on_rim = vec![false; n];
    let mut out: Vec<(Vec3, Vec3)> = vec![];
    for r in &rims {
        let at: Vec<Vec3> = r.iter().map(|i| sheet.verts[*i as usize]).collect();
        let way = along_rim(&at, &r.iter().map(|i| even[*i as usize]).collect::<Vec<_>>(), edge);
        for (i, w) in r.iter().zip(way) { on_rim[*i as usize] = true; even[*i as usize] = w.normalize_or(even[*i as usize]); out.push((sheet.verts[*i as usize], even[*i as usize])); }
    }
    // The way out of the surface near the rim goes over to that of the rim.
    if !out.is_empty() {
        let wide = edge * 2.0;
        even = (0..n).into_par_iter().map(|i| {
            let Some((d, w)) = out.iter().map(|(p, w)| (p.distance(sheet.verts[i]), *w)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 < wide) else { return even[i] };
            let t = d / wide;
            w.lerp(even[i], t * t * (3.0 - 2.0 * t)).normalize_or(even[i])
        }).collect();
    }
    let mut outside: Vec<Vec3> = (0..n).map(|i| sheet.verts[i] + normals[i] * gap + even[i] * thickness).collect();
    for r in &rims { let at: Vec<Vec3> = r.iter().map(|i| outside[*i as usize]).collect(); for (i, p) in r.iter().zip(along_rim(&at, &at, edge / 3.0)) { outside[*i as usize] = p; } }
    let outside = smooth(&Mesh::new(outside, sheet.tris.clone()), 0.5, smoothing, |i| if on_rim[i as usize] { 0.0 } else { 1.0 });
    let verts: Vec<Vec3> = (0..n).map(|i| sheet.verts[i] + normals[i] * gap).chain(outside.verts.iter().copied()).collect();
    let up = n as u32;
    let mut tris: Vec<Tri> = sheet.tris.iter().map(|t| [t[0], t[2], t[1]]).collect();
    tris.extend(sheet.tris.iter().map(|t| t.map(|i| i + up)));
    for (a, b) in crate::repair::open_edges(&sheet.tris) { tris.extend([[a, b, b + up], [a, b + up, a + up]]); }
    Mesh::new(verts, tris)
}

/// Erase the chosen vertices' triangles and close each hole left by a membrane stretched on its rim. The rest does not move.
pub fn erase_fill(m: &Mesh, chosen: impl Fn(u32) -> bool, edge: f32, times: usize) -> Result<Mesh, String> {
    let before: std::collections::HashSet<(u32, u32)> = crate::repair::open_edges(&m.tris).into_iter().collect();
    let kept = m.part(|t| !m.tris[t as usize].iter().all(|i| chosen(*i)));
    if kept.0.tris.len() == m.tris.len() { return Err("Rien à effacer : peignez d'abord la zone".into()); }
    if kept.0.tris.len() < 4 { return Err("Il ne resterait rien de la pièce".into()); }
    let k = kept.0;
    let old = k.verts.len() as u32;
    let (mut verts, mut tris) = (k.verts.clone(), k.tris.clone());
    let mut mean = (0.0, 0usize);
    // A rim that was already there is an open border, not a hole of ours.
    let old_rim: std::collections::HashSet<[u32; 3]> = before.iter().flat_map(|e| [e.0, e.1]).map(|i| m.verts[i as usize].to_array().map(f32::to_bits)).collect();
    for r in rims(&k.tris) {
        if r.iter().all(|i| old_rim.contains(&k.verts[*i as usize].to_array().map(f32::to_bits))) { continue; }
        let c = r.iter().map(|i| verts[*i as usize]).sum::<Vec3>() / r.len() as f32;
        let n = verts.len() as u32;
        verts.push(c);
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            tris.push([b, a, n]);
            mean = (mean.0 + k.verts[a as usize].distance(k.verts[b as usize]), mean.1 + 1);
        }
    }
    let max = edge * mean.0 / mean.1.max(1) as f32;
    let filled = halve(&Mesh::new(verts, tris), max, 8, |a, b| a >= old || b >= old);
    Ok(smooth(&filled, 1.0, times, |i| if i >= old { 1.0 } else { 0.0 }))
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

    #[test]
    fn a_shell_on_a_part_of_a_ball() {
        let m = sphere(Vec3::ZERO, 20.0, 40);
        let v: Vec<f32> = m.verts.iter().map(|p| p.z).collect();
        let cap = above(&m, &v, 12.0);
        // Cut clean: the rim is at the level, but for the slivers avoided.
        let rim: Vec<u32> = rims(&cap.tris).remove(0);
        assert!(rim.iter().all(|i| (cap.verts[*i as usize].z - 12.0).abs() < 0.15) && cap.verts.iter().all(|p| p.length() < 20.01));
        assert!((cap.area() / (std::f64::consts::TAU * 20.0 * 8.0) - 1.0).abs() < 0.01, "{}", cap.area());
        let s = shell(&cap, 0.1, 3.0, 4);
        assert!(crate::repair::is_closed(&s.tris) && s.volume() > 0.0 && crate::crossing::count(&s) == 0);
        let n = cap.verts.len();
        assert!(s.verts[..n].iter().all(|p| (p.length() - 20.1).abs() < 0.02));
        let far: Vec<f32> = s.verts[n..].iter().map(|p| p.length()).collect();
        assert!(far.iter().all(|r| *r > 22.8 && *r < 23.15));
        // The inside face, picked by its folds.
        let inside = facet(&s, 0, 20.0);
        assert_eq!(inside.len(), cap.tris.len());
        let round = crate::solid::remeshed(&s, 0.5).unwrap();
        assert!(crate::repair::is_closed(&round.tris) && (round.volume() / s.volume() - 1.0).abs() < 0.03, "{} {}", round.volume(), s.volume());
    }

    #[test]
    fn a_bump_erased() {
        let m = ball(Vec3::ZERO, 40, |d| 20.0 + 3.0 * (-((1.0 - d.z) * 30.0).powi(2)).exp());
        assert!(m.max.z > 22.9);
        let e = erase_fill(&m, |i| { let p = m.verts[i as usize]; p.z > 0.0 && p.truncate().length() < 7.5 }, 1.5, 200).unwrap();
        assert!(crate::repair::is_closed(&e.tris) && e.max.z < 19.2 && e.max.z > 18.0, "{}", e.max.z);
        assert_eq!(crate::crossing::count(&e), 0);
        assert!(erase_fill(&m, |_| false, 1.5, 10).is_err());
    }
}
