//! Surface where a grid of values crosses a level (marching cubes built from the faces of each cell, so that two cells
//! always agree and the surface is closed). Structures of a segmentation kept as maps of 0-255.
use crate::Mesh;
use crate::mesh::Tri;
use glam::{DMat3, DVec3, Vec3};
use rayon::prelude::*;

/// Cube corner c: bit a = step along axis a. Edge e = (corner, axis).
const EDGES: [(usize, usize); 12] = {
    let mut out = [(0, 0); 12];
    let (mut n, mut c) = (0, 0);
    while c < 8 { let mut a = 0; while a < 3 { if c >> a & 1 == 0 { out[n] = (c, a); n += 1; } a += 1; } c += 1; }
    out
};
fn edge(a: usize, b: usize) -> usize { let axis = (a ^ b).trailing_zeros() as usize; EDGES.iter().position(|e| *e == (a.min(b), axis)).unwrap() }

/// Loops of crossed edges of a cell, for each of the 256 ways its corners can be in or out; the inside is behind.
fn table() -> Vec<Vec<Vec<usize>>> {
    (0..256usize).map(|mask| {
        let inside = |c: usize| mask >> c & 1 == 1;
        let mut next = [usize::MAX; 12];
        for axis in 0..3 { for side in 0..2 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let at = |i: usize, j: usize| side << axis | i << u | j << v;
            // Counter-clockwise seen from outside the cell.
            let mut ring = [at(0, 0), at(1, 0), at(1, 1), at(0, 1)];
            if side == 0 { ring.reverse(); }
            // Each run of inside corners is cut off by one segment: from where it is left to where it is entered.
            for k in 0..4 {
                if !(inside(ring[k]) && !inside(ring[(k + 1) % 4])) { continue; }
                let mut b = k;
                while inside(ring[(b + 3) % 4]) { b = (b + 3) % 4; }
                next[edge(ring[k], ring[(k + 1) % 4])] = edge(ring[(b + 3) % 4], ring[b]);
            }
        } }
        let mut loops = vec![];
        for s in 0..12 {
            if next[s] == usize::MAX { continue; }
            let (mut l, mut e) = (vec![], s);
            while next[e] != usize::MAX { l.push(e); e = std::mem::replace(&mut next[e], usize::MAX); }
            loops.push(l);
        }
        loops
    }).collect()
}

/// `value(i, j, k)` inside the grid; outside it, always under the level: the surface is closed.
pub fn surface(size: [usize; 3], value: impl Fn(usize, usize, usize) -> f32 + Sync, level: f32, dirs: DMat3, origin: DVec3) -> Mesh {
    let loops = table();
    let flip = dirs.determinant() > 0.0;
    // One more sample all around.
    let n = size.map(|s| s + 2);
    let slice = |k: usize| -> Vec<f32> {
        let mut out = vec![f32::NEG_INFINITY; n[0] * n[1]];
        if k > 0 && k <= size[2] { for j in 0..size[1] { for i in 0..size[0] { out[(j + 1) * n[0] + i + 1] = value(i, j, k - 1); } } }
        out
    };
    let point = |c: [usize; 3], a: usize, x: f32, y: f32| -> Vec3 {
        // The outside sample next to the border has no value: the surface passes just past the last voxel.
        let t = if !x.is_finite() { 0.5 } else if !y.is_finite() { 0.5 } else { ((level - x) / (y - x)).clamp(0.001, 0.999) };
        let mut p = DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) - 1.0;
        p[a] += t as f64;
        (dirs * p + origin).as_vec3()
    };
    const BLOCK: usize = 8;
    // The crossings of each layer: position, and which edge (3 * column + axis).
    let layers: Vec<Vec<(u32, Vec3)>> = (0..n[2].div_ceil(BLOCK)).into_par_iter().flat_map_iter(|b| {
        let mut now = slice(b * BLOCK);
        let point = &point;
        let slice = &slice;
        (b * BLOCK..((b + 1) * BLOCK).min(n[2])).map(move |k| {
            let above = if k + 1 < n[2] { slice(k + 1) } else { vec![] };
            let mut out = vec![];
            for j in 0..n[1] { for i in 0..n[0] {
                let c = j * n[0] + i;
                let x = now[c];
                let mut put = |a: usize, y: f32| if (x > level) != (y > level) { out.push(((3 * c + a) as u32, point([i, j, k], a, x, y))); };
                if i + 1 < n[0] { put(0, now[c + 1]); }
                if j + 1 < n[1] { put(1, now[c + n[0]]); }
                if k + 1 < n[2] { put(2, above[c]); }
            } }
            now = above;
            out
        }).collect::<Vec<_>>()
    }).collect();
    let starts: Vec<u32> = layers.iter().scan(0u32, |s, l| { let at = *s; *s += l.len() as u32; Some(at) }).collect();
    let total: u32 = layers.iter().map(|l| l.len() as u32).sum();
    // Triangles; a long loop turns around a point of its own (numbered after the crossings).
    let made: Vec<(Vec<Tri>, Vec<Vec3>)> = (0..n[2] - 1).into_par_iter().map(|k| {
        let (mut tris, mut extra): (Vec<Tri>, Vec<Vec3>) = (vec![], vec![]);
        if layers[k].is_empty() { return (tris, extra); }
        let ids = |k: usize| { let mut v = vec![u32::MAX; 3 * n[0] * n[1]]; for (i, e) in layers[k].iter().enumerate() { v[e.0 as usize] = i as u32; } v };
        let known = [ids(k), ids(k + 1)];
        let (here, above) = (slice(k), slice(k + 1));
        for j in 0..n[1] - 1 { for i in 0..n[0] - 1 {
            let c = j * n[0] + i;
            let mut mask = 0;
            for q in 0..8 { if (if q >> 2 == 0 { &here } else { &above })[c + (q & 1) + (q >> 1 & 1) * n[0]] > level { mask |= 1 << q; } }
            for l in &loops[mask] {
                let v: Vec<(usize, u32)> = l.iter().map(|e| {
                    let (q, a) = EDGES[*e];
                    let up = q >> 2;
                    (k + up, known[up][3 * (c + (q & 1) + (q >> 1 & 1) * n[0]) + a])
                }).collect();
                let id = |x: &(usize, u32)| starts[x.0] + x.1;
                if v.len() <= 4 { for t in 1..v.len() - 1 { tris.push([id(&v[0]), id(&v[t]), id(&v[t + 1])]); } }
                else {
                    // Marked by the top bit until every layer's count is known.
                    let own = 1 << 31 | extra.len() as u32;
                    extra.push(v.iter().map(|x| layers[x.0][x.1 as usize].1).sum::<Vec3>() / v.len() as f32);
                    for t in 0..v.len() { tris.push([own, id(&v[t]), id(&v[(t + 1) % v.len()])]); }
                }
            }
        } }
        (tris, extra)
    }).collect();
    let mut verts: Vec<Vec3> = Vec::with_capacity(total as usize);
    for l in &layers { verts.extend(l.iter().map(|e| e.1)); }
    let mut tris = Vec::with_capacity(made.iter().map(|m| m.0.len()).sum());
    for (t, extra) in &made {
        let base = verts.len() as u32;
        tris.extend(t.iter().map(|t| { let t = t.map(|v| if v >> 31 == 1 { base + (v & !(1 << 31)) } else { v }); if flip { [t[0], t[2], t[1]] } else { t } }));
        verts.extend(extra);
    }
    Mesh::new(verts, tris)
}

/// One structure on the grid of the image: only the box around it is kept. 0-255.
#[derive(Clone)]
pub struct Map { pub low: [usize; 3], pub size: [usize; 3], pub data: Vec<u8> }
impl Map {
    pub fn empty() -> Map { Map { low: [0; 3], size: [0; 3], data: vec![] } }
    /// The box of what is not zero in a whole image, i fastest.
    pub fn of(whole: [usize; 3], value: impl Fn(usize) -> u8 + Sync) -> Map {
        let spans: Vec<Option<[usize; 6]>> = (0..whole[2]).into_par_iter().map(|k| {
            let mut b: Option<[usize; 6]> = None;
            for j in 0..whole[1] { for i in 0..whole[0] {
                if value(i + whole[0] * (j + whole[1] * k)) == 0 { continue; }
                let x = b.get_or_insert([i, j, k, i, j, k]);
                (x[0], x[1], x[3], x[4]) = (x[0].min(i), x[1].min(j), x[3].max(i), x[4].max(j));
            } }
            b
        }).collect();
        let Some(b) = spans.into_iter().flatten().reduce(|a, b| std::array::from_fn(|q| if q < 3 { a[q].min(b[q]) } else { a[q].max(b[q]) })) else { return Map::empty() };
        // One more voxel around, where the image has it: a surface that ends on the box stays where its values say.
        let b: [usize; 6] = std::array::from_fn(|q| if q < 3 { b[q].saturating_sub(1) } else { (b[q] + 1).min(whole[q - 3] - 1) });
        let (low, size) = ([b[0], b[1], b[2]], [b[3] - b[0] + 1, b[4] - b[1] + 1, b[5] - b[2] + 1]);
        let data = (0..size[2]).into_par_iter().flat_map_iter(|k| { let value = &value; (0..size[1]).flat_map(move |j| (0..size[0]).map(move |i| value(i + low[0] + whole[0] * (j + low[1] + whole[1] * (k + low[2])))) ) }).collect();
        Map { low, size, data }
    }
    /// A surface back on a grid: 255 inside, 0 outside, and next to it the distance to it, so that `surface` at half finds
    /// it again. A row that meets a hole of the surface is outvoted by the rows of the two other axes.
    pub fn within(m: &Mesh, size: [usize; 3], dirs: DMat3, origin: DVec3) -> Map {
        if m.is_empty() { return Map::empty(); }
        let at = |p: [f64; 3]| (origin + dirs * DVec3::from(p)).as_vec3();
        let [w, h, _] = size;
        // Never exactly on the grid: surfaces made from such a grid have their corners there.
        const ASIDE: [f64; 2] = [0.0137, 0.0071];
        let votes: Vec<std::sync::atomic::AtomicU8> = (0..size.iter().product::<usize>()).into_par_iter().map(|_| 0.into()).collect();
        for a in 0..3 {
            let (u, v) = ((a + 1) % 3, (a + 2) % 3);
            let step = dirs.col(a).length();
            let along = (dirs.col(a) / step).as_vec3();
            (0..size[u] * size[v]).into_par_iter().for_each(|r| {
                let (i, j) = (r % size[u], r / size[u]);
                let mut p = [0.0; 3];
                (p[a], p[u], p[v]) = (-1.0, i as f64 + ASIDE[0], j as f64 + ASIDE[1]);
                // Same place, same crossing: two triangles share that edge.
                let hits: Vec<f64> = m.crossings(at(p), along).into_iter().map(|x| x.0 as f64 / step - 1.0).collect();
                for pair in hits.chunks_exact(2) {
                    for q in pair[0].ceil().max(0.0) as usize..((pair[1].floor() + 1.0).max(0.0) as usize).min(size[a]) {
                        let mut c = [0; 3];
                        (c[a], c[u], c[v]) = (q, i, j);
                        votes[c[0] + w * (c[1] + h * c[2])].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
        let inside: Vec<bool> = votes.into_par_iter().map(|v| v.into_inner() >= 2).collect();
        let reach = (0..3).map(|a| dirs.col(a).length()).fold(0.0, f64::max) as f32;
        let (inside, m) = (&inside, &m);
        let whole: Vec<u8> = (0..inside.len()).into_par_iter().map(|c| {
            let p = [c % w, c / w % h, c / w / h];
            let steps = [1, w, w * h];
            let edge = (0..3).any(|a| p[a] > 0 && inside[c - steps[a]] != inside[c] || p[a] + 1 < size[a] && inside[c + steps[a]] != inside[c]);
            if !edge { return if inside[c] { 255 } else { 0 }; }
            let d = m.nearest_within(at(p.map(|x| x as f64)), 2.0 * reach).map_or(1.0, |n| (n.distance / reach).min(1.0));
            if inside[c] { 128 + (127.0 * d).round() as u8 } else { 127 - (127.0 * d).round() as u8 }
        }).collect();
        Map::of(size, |c| whole[c])
    }

    pub fn get(&self, p: [usize; 3]) -> u8 { if (0..3).all(|a| p[a] >= self.low[a] && p[a] < self.low[a] + self.size[a]) { self.data[self.index(p)] } else { 0 } }
    fn index(&self, p: [usize; 3]) -> usize { p[0] - self.low[0] + self.size[0] * (p[1] - self.low[1] + self.size[1] * (p[2] - self.low[2])) }
    pub fn surface(&self, level: f32, dirs: DMat3, origin: DVec3) -> Mesh {
        let low = DVec3::new(self.low[0] as f64, self.low[1] as f64, self.low[2] as f64);
        surface(self.size, |i, j, k| self.data[i + self.size[0] * (j + self.size[1] * k)] as f32, level, dirs, origin + dirs * low)
    }
    /// The same with a box large enough for another one.
    fn wide(&self, low: [usize; 3], high: [usize; 3]) -> Map {
        if self.data.is_empty() { let size = std::array::from_fn(|a| high[a] - low[a] + 1); return Map { low, size, data: vec![0; size.iter().product()] }; }
        let l: [usize; 3] = std::array::from_fn(|a| self.low[a].min(low[a]));
        let size: [usize; 3] = std::array::from_fn(|a| (self.low[a] + self.size[a]).max(high[a] + 1) - l[a]);
        if l == self.low && size == self.size { return self.clone(); }
        let mut out = Map { low: l, size, data: vec![0; size.iter().product()] };
        for k in 0..self.size[2] { for j in 0..self.size[1] {
            let from = self.size[0] * (j + self.size[1] * k);
            let to = out.index([self.low[0], self.low[1] + j, self.low[2] + k]);
            out.data[to..to + self.size[0]].copy_from_slice(&self.data[from..from + self.size[0]]);
        } }
        out
    }

    /// The piece above the level under a point (voxel coordinates, at most `radius` away) moves to another map, with one
    /// voxel around it. Returns both, and how many voxels the piece has.
    pub fn give(&self, to: &Map, at: DVec3, radius: usize, level: f32) -> Option<(Map, Map, usize)> {
        let inside = |c: usize| self.data[c] as f32 > level;
        let r = radius as isize;
        let centre = [at.x.round() as isize, at.y.round() as isize, at.z.round() as isize];
        let mut best: Option<(f64, usize)> = None;
        for dk in -r..=r { for dj in -r..=r { for di in -r..=r {
            let p = [centre[0] + di, centre[1] + dj, centre[2] + dk];
            if (0..3).any(|a| p[a] < self.low[a] as isize || p[a] >= (self.low[a] + self.size[a]) as isize) { continue; }
            let c = self.index(p.map(|x| x as usize));
            let d = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64).distance(at);
            if inside(c) && best.is_none_or(|b| d < b.0) { best = Some((d, c)); }
        } } }
        let start = best?.1;
        let [w, h, l] = self.size;
        let near = |c: usize| {
            let (i, j, k) = (c % w, c / w % h, c / w / h);
            [(i > 0).then(|| c - 1), (i + 1 < w).then(|| c + 1), (j > 0).then(|| c - w), (j + 1 < h).then(|| c + w), (k > 0).then(|| c - w * h), (k + 1 < l).then(|| c + w * h)].into_iter().flatten()
        };
        let mut seen = vec![false; self.data.len()];
        let (mut piece, mut done) = (vec![start], 0);
        seen[start] = true;
        while done < piece.len() { let c = piece[done]; done += 1; for x in near(c) { if !seen[x] && inside(x) { seen[x] = true; piece.push(x); } } }
        let count = piece.len();
        for q in 0..count { for x in near(piece[q]) { if !seen[x] && !inside(x) { seen[x] = true; piece.push(x); } } }
        let place = |c: usize| [c % w + self.low[0], c / w % h + self.low[1], c / w / h + self.low[2]];
        let (mut lo, mut hi) = ([usize::MAX; 3], [0; 3]);
        for c in &piece { let p = place(*c); for a in 0..3 { lo[a] = lo[a].min(p[a]); hi[a] = hi[a].max(p[a]); } }
        let (mut from, mut to) = (self.clone(), to.wide(lo, hi));
        for c in piece { let q = to.index(place(c)); to.data[q] = to.data[q].max(from.data[c]); from.data[c] = 0; }
        Some((from, to, count))
    }
}

/// The surface without its loose pieces smaller than `least` mm³, nor its closed pockets. Volumes of what stays, largest first.
pub fn cleaned(m: &Mesh, least: f64, pockets: bool) -> (Mesh, Vec<f64>) {
    let (piece, n) = crate::topology::components(m.verts.len(), &m.tris);
    let mut volume = vec![0.0f64; n];
    let o = m.center().as_dvec3();
    for (t, p) in m.tris.iter().zip(&piece) { let [a, b, c] = t.map(|v| m.verts[v as usize].as_dvec3() - o); volume[*p as usize] += a.dot(b.cross(c)) / 6.0; }
    let keep: Vec<bool> = volume.iter().map(|v| v.abs() >= least && (!pockets || *v > 0.0)).collect();
    let mut left: Vec<f64> = volume.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0.abs()).collect();
    left.sort_by(|a, b| b.total_cmp(a));
    (m.part(|t| keep[piece[t as usize] as usize]).0, left)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repair::is_closed;

    fn sphere_at(c: DVec3, r: f64) -> impl Fn(usize, usize, usize) -> f32 { move |i, j, k| ((r - DVec3::new(i as f64, j as f64, k as f64).distance(c)) * 60.0 + 127.5).clamp(0.0, 255.0) as f32 }

    #[test]
    fn a_ball_has_its_volume_and_faces_out() {
        let d = DMat3::from_diagonal(DVec3::new(0.3, 0.3, 0.4));
        for (dirs, name) in [(d, "right"), (DMat3::from_diagonal(DVec3::new(0.3, -0.3, 0.4)), "left")] {
            let m = surface([40, 40, 40], sphere_at(DVec3::splat(20.3), 12.0), 127.5, dirs, DVec3::new(5.0, 6.0, 7.0));
            let want = 4.0 / 3.0 * std::f64::consts::PI * 12f64.powi(3) * 0.036;
            assert!(is_closed(&m.tris) && (m.volume() / want - 1.0).abs() < 0.005, "{name} {} {want}", m.volume());
        }
        // Cut by the border of the image: still closed.
        assert!(is_closed(&surface([20, 40, 40], sphere_at(DVec3::splat(20.0), 12.0), 127.5, d, DVec3::ZERO).tris));
    }

    /// Every mixture of corners: always closed, and a solid for the cutting engine.
    #[test]
    fn noise_is_closed() {
        let mut s = 12345u32;
        let v: Vec<f32> = (0..16 * 16 * 16).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; (s % 256) as f32 }).collect();
        for level in [60.0, 127.5, 200.0] {
            let m = surface([16; 3], |i, j, k| v[i + 16 * (j + 16 * k)], level, DMat3::IDENTITY, DVec3::ZERO);
            assert!(is_closed(&m.tris), "{level}");
            let s = crate::solid::solid(&m, &glam::DAffine3::IDENTITY).unwrap();
            assert!((s.volume() / m.volume() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn a_piece_changes_hands() {
        let (a, b) = (sphere_at(DVec3::splat(10.0), 5.0), sphere_at(DVec3::new(30.0, 10.0, 10.0), 4.0));
        let at = |c: usize| [c % 40, c / 40 % 20, c / 800];
        let one = Map::of([40, 20, 20], |c| { let p = at(c); a(p[0], p[1], p[2]).max(b(p[0], p[1], p[2])) as u8 });
        let full = one.data.iter().filter(|v| **v > 127).count();
        let (from, to, n) = one.give(&Map::empty(), DVec3::new(30.0, 10.0, 15.0), 4, 127.5).unwrap();
        assert!(n > 200 && from.data.iter().filter(|v| **v > 127).count() + n == full && to.data.iter().filter(|v| **v > 127).count() == n);
        assert!(one.give(&Map::empty(), DVec3::new(20.0, 10.0, 10.0), 2, 127.5).is_none());
        // Its surface is the same in its new map.
        let d = DMat3::IDENTITY;
        let (_, l) = cleaned(&one.surface(127.5, d, DVec3::ZERO), 1.0, true);
        assert_eq!(l.len(), 2);
        assert!((to.surface(127.5, d, DVec3::ZERO).volume() - l[1]).abs() < 1e-2);
    }

    #[test]
    fn pockets_and_crumbs_go() {
        let hollow = |i: usize, j: usize, k: usize| { let (a, b, c) = (sphere_at(DVec3::splat(15.0), 10.0), sphere_at(DVec3::splat(15.0), 4.0), sphere_at(DVec3::splat(28.0), 1.5)); a(i, j, k).min(255.0 - b(i, j, k)).max(c(i, j, k)) };
        let m = surface([32; 3], hollow, 127.5, DMat3::IDENTITY, DVec3::ZERO);
        assert_eq!(cleaned(&m, 0.0, false).1.len(), 3);
        assert_eq!(cleaned(&m, 60.0, true).1.len(), 1);
    }
}
