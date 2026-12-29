//! Brushes on a large mesh: only the touched region is computed. Same formulas as Blender 5.2.2 (measured, see
//! blender_pinceaux.py): smooth falloff, Inflate along the normals of the start of the stroke, Laplacian Smooth.
use glam::Vec3;
use rayon::prelude::*;
use std::cmp::Reverse;

const NODE: usize = 2000; // triangles per piece

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Brush { Smooth, Inflate, Mask, Flatten, Clay, Grab }

impl Brush {
    pub const ALL: [Brush; 6] = [Brush::Smooth, Brush::Inflate, Brush::Mask, Brush::Flatten, Brush::Clay, Brush::Grab];
    pub fn strength(self) -> f32 { match self { Brush::Smooth => 0.7, Brush::Mask => 1.0, Brush::Grab => 0.4, _ => 0.5 } }
    /// Distance between two dabs, as a part of the diameter.
    pub fn spacing(self) -> f32 { if matches!(self, Brush::Smooth | Brush::Clay) { 0.05 } else { 0.10 } }
    /// Blender's "Adjust Strength for Spacing": 1 / (sum of overlapping falloffs), 0.2 at 10 %. Smooth and Clay do not
    /// use it, Mask and Flatten take (1 + 0.2) / 2 (measured on a real mouse stroke).
    pub fn overlap(self) -> f32 { match self { Brush::Smooth | Brush::Clay | Brush::Grab => 1.0, Brush::Inflate => 0.2, Brush::Mask | Brush::Flatten => 0.6 } }
    pub fn hardness(self) -> f32 { match self { Brush::Mask | Brush::Clay => 0.5, _ => 0.0 } }
    /// Aimed at the surface as it is now, not as it was when the stroke began.
    pub fn follows(self) -> bool { matches!(self, Brush::Smooth | Brush::Flatten | Brush::Clay) }
}

/// What the brush touches around the point aimed at.
#[derive(Clone, Copy)]
pub enum Reach {
    /// Blender: everything in a ball, the other face of a thin wall included.
    Ball(Vec3),
    /// Meshmixer's Unwrap Brush: distance walked on the surface, from a point of a triangle.
    Surface(Vec3, u32),
}

struct Node { verts: std::ops::Range<u32>, tris: std::ops::Range<u32>, min: Vec3, max: Vec3 }

/// A vertex before the stroke.
#[derive(Clone, Copy)]
pub struct Before { index: u32, pos: Vec3, normal: Vec3, mask: f32 }

pub struct Sculpt {
    pub pos: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub mask: Vec<f32>,
    pub tris: Vec<[u32; 3]>,
    /// New vertex number -> number in the original mesh.
    #[allow(dead_code)]
    pub order: Vec<u32>,
    nodes: Vec<Node>,
    node_of: Vec<u32>,
    faces: (Vec<u32>, Vec<u32>),      // vertex -> triangles (starts, list)
    neighbours: (Vec<u32>, Vec<u32>), // vertex -> vertices; a rim vertex only sees the rim
    before: Vec<Before>,
    slot: Vec<u32>, // place in `before`, u32::MAX = untouched by this stroke
    stale: Vec<u32>, // moved since the last flush
    mark: Vec<u32>,
    round: u32,
    walked: Vec<f32>, // distance on the surface, infinite outside the last region
    /// Distance / radius of the region shown under the mouse, FAR elsewhere.
    pub zone: Vec<f32>,
    shown: Vec<u32>,
    held: Vec<(u32, f32)>,
}

pub const FAR: f32 = 2.0;
/// Clay Strips: height of the plane it fills up to (part of the radius: 0.18 + the brush's own 0.15), and its gain.
const CLAY_LIFT: f32 = 0.33;
const CLAY_GAIN: f32 = 0.13;

pub fn falloff(d: f32, radius: f32, hardness: f32) -> f32 {
    let r = d / radius;
    if r >= 1.0 { return 0.0; }
    let p = if r <= hardness { 1.0 } else { 1.0 - (r - hardness) / (1.0 - hardness) };
    p * p * (3.0 - 2.0 * p)
}

fn split(ids: &mut [u32], centre: &(impl Fn(u32) -> Vec3 + Sync)) -> Vec<usize> {
    if ids.len() <= NODE { return vec![ids.len()]; }
    let (lo, hi) = ids.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), i| { let c = centre(*i); (a.min(c), b.max(c)) });
    let axis = (hi - lo).max_position();
    let mid = ids.len() / 2;
    ids.select_nth_unstable_by(mid, |a, b| centre(*a)[axis].total_cmp(&centre(*b)[axis]));
    let (a, b) = ids.split_at_mut(mid);
    let (mut x, y) = rayon::join(|| split(a, centre), || split(b, centre));
    x.extend(y);
    x
}

fn lists(n: usize, pairs: impl Iterator<Item = (u32, u32)> + Clone) -> (Vec<u32>, Vec<u32>) {
    let mut start = vec![0u32; n + 1];
    for (a, _) in pairs.clone() { start[a as usize + 1] += 1; }
    for i in 0..n { start[i + 1] += start[i]; }
    let mut at = start.clone();
    let mut list = vec![0; start[n] as usize];
    for (a, b) in pairs { list[at[a as usize] as usize] = b; at[a as usize] += 1; }
    (start, list)
}

fn of((start, list): &(Vec<u32>, Vec<u32>), i: u32) -> &[u32] { &list[start[i as usize] as usize..start[i as usize + 1] as usize] }

fn ray_box(o: Vec3, inv: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let (a, b) = ((lo - o) * inv, (hi - o) * inv);
    let (near, far) = (a.min(b).max_element().max(0.0), a.max(b).min_element());
    (near <= far).then_some(near)
}

fn ray_triangle(o: Vec3, d: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (e, f) = (b - a, c - a);
    let p = d.cross(f);
    let det = e.dot(p);
    if det == 0.0 { return None; }
    let s = (o - a) / det;
    let u = s.dot(p);
    let q = s.cross(e);
    let v = d.dot(q);
    let t = f.dot(q);
    (u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6 && t > 0.0).then_some(t)
}

/// Vertex numbers need no careful hashing.
#[derive(Default, Clone)]
struct Fast;
struct FastHash(u64);
impl std::hash::BuildHasher for Fast { type Hasher = FastHash; fn build_hasher(&self) -> FastHash { FastHash(0) } }
impl std::hash::Hasher for FastHash {
    fn write(&mut self, b: &[u8]) { for x in b { self.0 = (self.0 ^ *x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15); } }
    fn write_u32(&mut self, i: u32) { self.0 = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15); }
    fn finish(&self) -> u64 { self.0 }
}

/// Distance at `c` when it is known at `a` and `b`: lay the triangle flat, find where the start would be on the
/// other side of a-b, go straight. Infinite if the straight line does not pass between a and b.
fn across(a: Vec3, b: Vec3, c: Vec3, da: f32, db: f32) -> f32 {
    let ab = b - a;
    let l = ab.length();
    if l < 1e-9 { return f32::INFINITY; }
    let u = ab / l;
    let cx = (c - a).dot(u);
    let cy = ((c - a) - u * cx).length();
    let sx = (da * da - db * db + l * l) / (2.0 * l);
    let sy = (da * da - sx * sx).max(0.0).sqrt();
    if cy + sy < 1e-9 { return f32::INFINITY; }
    let x = sx + (cx - sx) * sy / (sy + cy);
    if (0.0..=l).contains(&x) { (cx - sx).hypot(cy + sy) } else { f32::INFINITY }
}

impl Sculpt {
    pub fn new(verts: &[Vec3], tris: &[[u32; 3]]) -> Self {
        let mut ids: Vec<u32> = (0..tris.len() as u32).collect();
        let centre = |i: u32| tris[i as usize].iter().map(|k| verts[*k as usize]).sum::<Vec3>();
        let sizes = split(&mut ids, &centre);
        // Vertices are renumbered piece by piece: a touched region is a few continuous runs for the graphics card.
        let mut number = vec![u32::MAX; verts.len()];
        let (mut order, mut new_tris, mut nodes, mut node_of) = (Vec::with_capacity(verts.len()), Vec::with_capacity(tris.len()), Vec::new(), Vec::new());
        let mut at = 0;
        for n in sizes {
            let first = order.len() as u32;
            for &i in &ids[at..at + n] {
                new_tris.push(tris[i as usize].map(|k| {
                    if number[k as usize] == u32::MAX { number[k as usize] = order.len() as u32; order.push(k); }
                    number[k as usize]
                }));
            }
            node_of.resize(order.len(), nodes.len() as u32);
            nodes.push(Node { verts: first..order.len() as u32, tris: at as u32..(at + n) as u32, min: Vec3::ZERO, max: Vec3::ZERO });
            at += n;
        }
        let n = order.len();
        let faces = lists(n, new_tris.iter().enumerate().flat_map(|(i, t)| t.map(|v| (v, i as u32))));
        // Neighbours, and the rim: an edge used by one triangle only.
        let around: Vec<Vec<(u32, bool)>> = (0..n as u32).into_par_iter().map(|v| {
            let mut l: Vec<u32> = of(&faces, v).iter().flat_map(|f| new_tris[*f as usize]).filter(|k| *k != v).collect();
            l.sort_unstable();
            l.chunk_by(|a, b| a == b).map(|c| (c[0], c.len() == 1)).collect()
        }).collect();
        let kept = around.iter().enumerate().flat_map(|(v, l)| {
            let rim = l.iter().any(|k| k.1);
            l.iter().filter(move |k| !rim || k.1).map(move |k| (v as u32, k.0))
        });
        let neighbours = lists(n, kept);
        let mut s = Self {
            pos: order.iter().map(|i| verts[*i as usize]).collect(), normals: vec![], mask: vec![0.0; n], tris: new_tris, order, nodes, node_of, faces, neighbours,
            before: vec![], slot: vec![u32::MAX; n], stale: vec![], mark: vec![0; n], round: 0, walked: vec![f32::INFINITY; n], zone: vec![FAR; n], shown: vec![], held: vec![],
        };
        s.normals = (0..n as u32).into_par_iter().map(|v| s.normal(v)).collect();
        for i in 0..s.nodes.len() { (s.nodes[i].min, s.nodes[i].max) = s.bounds(i); }
        s
    }

    fn bounds(&self, i: usize) -> (Vec3, Vec3) {
        let t = &self.nodes[i].tris;
        self.tris[t.start as usize..t.end as usize].iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), k| { let p = self.pos[*k as usize]; (a.min(p), b.max(p)) })
    }

    /// Triangle normals weighted by the angle at the vertex, like Blender.
    fn normal(&self, v: u32) -> Vec3 {
        of(&self.faces, v).iter().map(|f| {
            let t = self.tris[*f as usize];
            let k = t.iter().position(|i| *i == v).unwrap();
            let [p, q, r] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]].map(|i| self.pos[i as usize]);
            let (a, b) = ((q - p).normalize_or_zero(), (r - p).normalize_or_zero());
            a.cross(b).normalize_or_zero() * a.dot(b).clamp(-1.0, 1.0).acos()
        }).sum::<Vec3>().normalize_or_zero()
    }

    fn start_pos(&self, i: u32) -> Vec3 { match self.slot[i as usize] { u32::MAX => self.pos[i as usize], s => self.before[s as usize].pos } }

    /// Distance along the ray to the surface, now or as it was when the stroke began, and the triangle met.
    pub fn hit(&self, o: Vec3, d: Vec3, at_start: bool) -> Option<(f32, u32)> {
        let inv = Vec3::select(d.cmpeq(Vec3::ZERO), Vec3::splat(1e-20), d).recip(); // no 0 x infinity on a box's face
        let mut near: Vec<(f32, usize)> = self.nodes.iter().enumerate().filter_map(|(i, n)| ray_box(o, inv, n.min, n.max).map(|t| (t, i))).collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = (f32::INFINITY, 0);
        for (t, i) in near {
            if t > best.0 { break; }
            let r = &self.nodes[i].tris;
            for k in r.clone() {
                let c = self.tris[k as usize].map(|k| if at_start { self.start_pos(k) } else { self.pos[k as usize] });
                if let Some(t) = ray_triangle(o, d, c) && t < best.0 { best = (t, k); }
            }
        }
        best.0.is_finite().then_some(best)
    }

    /// Distances walked on the surface up to `radius` (fast marching: a front spreads triangle by triangle; each
    /// triangle is laid flat to keep going straight). The ring just outside is included, for drawing the edge.
    fn walk(&mut self, from: Vec3, tri: u32, radius: f32, at_start: bool) -> Vec<(u32, f32)> {
        let mut d = std::mem::take(&mut self.walked);
        let at = |i: u32| if at_start { self.start_pos(i) } else { self.pos[i as usize] };
        // Bits of a positive float sort like the float itself.
        let mut front = std::collections::BinaryHeap::new();
        let mut met: Vec<u32> = Vec::new();
        let mut done = std::collections::HashSet::<u32, _>::with_hasher(Fast::default());
        for i in self.tris[tri as usize] {
            d[i as usize] = at(i).distance(from);
            met.push(i);
            front.push(Reverse((d[i as usize].to_bits(), i)));
        }
        while let Some(Reverse((bits, v))) = front.pop() {
            let dv = f32::from_bits(bits);
            if dv > radius { break; }
            if dv > d[v as usize] || !done.insert(v) { continue; }
            let pv = at(v);
            for f in of(&self.faces, v) {
                let t = self.tris[*f as usize];
                let k = t.iter().position(|i| *i == v).unwrap();
                let others = [t[(k + 1) % 3], t[(k + 2) % 3]];
                for (to, side) in [(others[0], others[1]), (others[1], others[0])] {
                    let pt = at(to);
                    let mut new = dv + pv.distance(pt);
                    let ds = d[side as usize];
                    if ds.is_finite() { new = new.min(across(pv, at(side), pt, dv, ds)); }
                    if new < d[to as usize] {
                        if d[to as usize].is_infinite() { met.push(to); }
                        d[to as usize] = new;
                        front.push(Reverse((new.to_bits(), to)));
                    }
                }
            }
        }
        let out = met.iter().map(|i| (*i, d[*i as usize])).collect();
        for i in met { d[i as usize] = f32::INFINITY; }
        self.walked = d;
        out
    }

    /// Region to show under the mouse (None = nothing), a little wider than the brush so that its edge is clean; the runs of `zone` that changed.
    pub fn show(&mut self, place: Option<(Vec3, u32, f32)>, at_start: bool) -> Vec<std::ops::Range<u32>> {
        let mut changed = std::mem::take(&mut self.shown);
        for i in &changed { self.zone[*i as usize] = FAR; }
        if let Some((from, tri, radius)) = place {
            for (i, d) in self.walk(from, tri, radius * 1.3, at_start) { self.zone[i as usize] = (d / radius).min(FAR); self.shown.push(i); }
            changed.extend(&self.shown);
        }
        self.runs(changed.into_iter())
    }

    /// Whole pieces containing these vertices, as continuous runs.
    fn runs(&self, of: impl Iterator<Item = u32>) -> Vec<std::ops::Range<u32>> {
        let mut dirty = vec![false; self.nodes.len()];
        for v in of { dirty[self.node_of[v as usize] as usize] = true; }
        let mut runs: Vec<std::ops::Range<u32>> = Vec::new();
        for (n, _) in self.nodes.iter().zip(dirty).filter(|(n, d)| *d && !n.verts.is_empty()) {
            match runs.last_mut() { Some(r) if r.end == n.verts.start => r.end = n.verts.end, _ => runs.push(n.verts.clone()) }
        }
        runs
    }

    fn keep(&mut self, i: u32) {
        if self.slot[i as usize] == u32::MAX {
            self.slot[i as usize] = self.before.len() as u32;
            let k = i as usize;
            self.before.push(Before { index: i, pos: self.pos[k], normal: self.normals[k], mask: self.mask[k] });
        }
    }

    fn place(&mut self, i: u32, p: Vec3) {
        self.pos[i as usize] = p;
        self.stale.push(i);
    }

    /// Keep the pieces' boxes large enough for both the start of the stroke and now.
    fn grow(&mut self, moved: &[(u32, f32)]) {
        self.round += 1;
        for (i, _) in moved {
            let p = self.pos[*i as usize];
            for f in of(&self.faces, *i) {
                let n = self.nodes.partition_point(|n| n.tris.end <= *f);
                self.nodes[n].min = self.nodes[n].min.min(p);
                self.nodes[n].max = self.nodes[n].max.max(p);
            }
        }
    }

    /// One touch of the brush. `strength` is the slider, `overlap` Blender's spacing correction.
    pub fn dab(&mut self, brush: Brush, reach: Reach, radius: f32, strength: f32, overlap: f32, invert: bool) {
        let weight = |s: &Self, i: u32, d: f32| {
            let f = falloff(d, radius, brush.hardness());
            let f = if brush == Brush::Mask { f } else { f * (1.0 - s.mask[i as usize]) };
            (f > 0.0).then_some((i, f))
        };
        let touched: Vec<(u32, f32)> = match reach {
        Reach::Surface(from, tri) => self.walk(from, tri, radius, !brush.follows()).into_iter().filter_map(|(i, d)| weight(self, i, d)).collect(),
        Reach::Ball(centre) => self.nodes.par_iter().flat_map_iter(|n| {
            let near = centre.clamp(n.min, n.max).distance_squared(centre) < radius * radius;
            let r = if near { n.verts.clone() } else { 0..0 };
            r.filter_map(|i| weight(self, i, self.pos[i as usize].distance(centre)))
        }).collect(),
        };
        for (i, _) in &touched { self.keep(*i); }
        let s = strength * strength;
        match brush {
            Brush::Flatten | Brush::Clay => {
                let centre = match reach { Reach::Ball(c) | Reach::Surface(c, _) => c };
                let (normal, middle) = self.mean_plane(&touched, centre, radius, if brush == Brush::Clay { 1.0 } else { 0.75 });
                if normal == Vec3::ZERO { return; }
                if brush == Brush::Flatten {
                    // Reversed, Blender divides by 6: 0.5, and the plain correction.
                    let k = s * overlap * if invert { -1.0 / 6.0 } else { 1.0 };
                    for &(i, f) in &touched { let p = self.pos[i as usize]; self.place(i, p - normal * ((p - middle).dot(normal) * f * k)); }
                } else {
                    // Up to a plane a little above the surface, never pulled down to it.
                    let way = if invert { -normal } else { normal };
                    let top = middle + way * (radius * CLAY_LIFT);
                    for &(i, f) in &touched { let p = self.pos[i as usize]; let under = (top - p).dot(way); if under > 0.0 { self.place(i, p + way * (under * f * s * CLAY_GAIN)); } }
                }
            }
            Brush::Grab => self.held = touched.iter().map(|(i, f)| (*i, f * strength)).collect(),
            Brush::Inflate => {
                let amount = radius * s * overlap * if invert { -0.125 } else { 0.25 };
                for &(i, f) in &touched { let n = self.before[self.slot[i as usize] as usize].normal; self.place(i, self.pos[i as usize] + n * (f * amount)); }
            }
            Brush::Smooth => {
                let (whole, rest) = ((s * 4.0).floor(), (s * 4.0).fract());
                for k in (0..whole as usize).map(|_| 1.0).chain((rest > 0.0).then_some(rest)) {
                    let next: Vec<Vec3> = touched.par_iter().with_min_len(512).map(|(i, f)| {
                        let (l, p) = (of(&self.neighbours, *i), self.pos[*i as usize]);
                        if l.is_empty() { return p; }
                        let mean = l.iter().map(|j| self.pos[*j as usize]).sum::<Vec3>() / l.len() as f32;
                        p + (mean - p) * (f * k)
                    }).collect();
                    for ((i, _), p) in touched.iter().zip(next) { self.pos[*i as usize] = p; }
                }
                self.stale.extend(touched.iter().map(|t| t.0));
            }
            Brush::Mask => for &(i, f) in &touched {
                let m = &mut self.mask[i as usize];
                let a = f * s * overlap;
                *m = if invert { *m - a * *m } else { *m + a * (1.0 - *m) }.clamp(0.0, 1.0);
                self.stale.push(i);
            }
        }
        if !matches!(brush, Brush::Mask | Brush::Grab) { self.grow(&touched); }
    }

    /// Mean direction and place of the surface under the brush, the middle counting most.
    fn mean_plane(&self, touched: &[(u32, f32)], centre: Vec3, radius: f32, part: f32) -> (Vec3, Vec3) {
        let (mut n, mut p, mut w) = (Vec3::ZERO, Vec3::ZERO, 0.0);
        for (i, _) in touched {
            let (at, d) = (self.pos[*i as usize], self.pos[*i as usize].distance(centre));
            n += self.normals[*i as usize] * falloff(d, radius * part, 0.0);
            let f = falloff(d, radius, 0.0);
            p += at * f;
            w += f;
        }
        (n.normalize_or_zero(), if w > 0.0 { p / w } else { centre })
    }

    /// What `dab(Grab)` took hold of, moved by this much since the start of the stroke.
    pub fn pull(&mut self, by: Vec3) {
        let held = std::mem::take(&mut self.held);
        for (i, f) in &held { let from = self.before[self.slot[*i as usize] as usize].pos; self.place(*i, from + by * *f); }
        self.grow(&held);
        self.held = held;
    }

    /// Smooth everything the mask leaves free, once.
    pub fn relax(&mut self, strength: f32) {
        let touched: Vec<(u32, f32)> = (0..self.pos.len() as u32).filter(|i| self.mask[*i as usize] < 1.0).map(|i| (i, 1.0 - self.mask[i as usize])).collect();
        let next: Vec<Vec3> = touched.par_iter().with_min_len(512).map(|(i, f)| {
            let (l, p) = (of(&self.neighbours, *i), self.pos[*i as usize]);
            if l.is_empty() { p } else { p + (l.iter().map(|j| self.pos[*j as usize]).sum::<Vec3>() / l.len() as f32 - p) * (f * strength) }
        }).collect();
        for ((i, _), p) in touched.iter().zip(next) { self.keep(*i); self.place(*i, p); }
        self.grow(&touched);
    }

    pub fn set_masks(&mut self, f: impl Fn(f32) -> f32) {
        for i in 0..self.pos.len() as u32 {
            let m = f(self.mask[i as usize]);
            if m != self.mask[i as usize] { self.keep(i); self.mask[i as usize] = m; self.stale.push(i); }
        }
    }

    /// Every mask at once, given in the order of the original mesh.
    pub fn give_masks(&mut self, m: &[f32]) {
        for i in 0..self.pos.len() as u32 {
            let m = m.get(self.order[i as usize] as usize).copied().unwrap_or(0.0);
            if m != self.mask[i as usize] { self.keep(i); self.mask[i as usize] = m; self.stale.push(i); }
        }
    }

    /// End of the stroke: what is needed to undo it.
    pub fn finish(&mut self) -> Vec<Before> {
        for b in &self.before { self.slot[b.index as usize] = u32::MAX; }
        self.held.clear();
        let b = std::mem::take(&mut self.before);
        self.refit(&b);
        b
    }

    fn refit(&mut self, b: &[Before]) {
        let mut hit = vec![false; self.nodes.len()];
        for b in b { for f in of(&self.faces, b.index) { hit[self.nodes.partition_point(|n| n.tris.end <= *f)] = true; } }
        let new: Vec<_> = (0..self.nodes.len()).into_par_iter().filter(|i| hit[*i]).map(|i| (i, self.bounds(i))).collect();
        for (i, (lo, hi)) in new { (self.nodes[i].min, self.nodes[i].max) = (lo, hi); }
    }

    /// Put the vertices back; the returned list does the opposite (undo <-> redo).
    pub fn swap(&mut self, step: &[Before]) -> Vec<Before> {
        let back = step.iter().map(|b| {
            let k = b.index as usize;
            let now = Before { index: b.index, pos: self.pos[k], normal: self.normals[k], mask: self.mask[k] };
            (self.pos[k], self.normals[k], self.mask[k]) = (b.pos, b.normal, b.mask);
            self.stale.push(b.index);
            now
        }).collect();
        self.refit(step);
        back
    }

    /// Recompute normals around what moved; the runs of vertices to send to the graphics card.
    pub fn flush(&mut self) -> Vec<std::ops::Range<u32>> {
        if self.stale.is_empty() { return vec![]; }
        self.round += 1;
        let mut around = Vec::new();
        for i in std::mem::take(&mut self.stale) {
            for f in of(&self.faces, i) {
                for v in self.tris[*f as usize] {
                    if self.mark[v as usize] != self.round { self.mark[v as usize] = self.round; around.push(v); }
                }
            }
        }
        let new: Vec<Vec3> = around.par_iter().with_min_len(512).map(|v| self.normal(*v)).collect();
        for (v, n) in around.iter().zip(new) { self.normals[*v as usize] = n; }
        self.runs(around.into_iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::bumpy_ball;

    fn ball() -> (crate::mesh::Mesh, Sculpt) { let m = bumpy_ball(Vec3::new(90.0, 80.0, 75.0), 80); let s = Sculpt::new(&m.verts, &m.tris); (m, s) }

    #[test]
    fn same_surface_as_the_mesh() {
        let (m, s) = ball();
        for k in 0..200 {
            let d = Vec3::new((k as f32).sin(), (k as f32 * 1.7).cos(), 0.6).normalize();
            let o = Vec3::new(90.0, 80.0, 75.0) - d * 90.0 + Vec3::new(3.0, 1.0, -2.0);
            assert!((m.hit(o, d).unwrap().0 - s.hit(o, d, false).unwrap().0).abs() < 1e-3);
        }
    }

    #[test]
    fn strokes_respect_the_mask_and_are_undone_exactly() {
        let (_, mut s) = ball();
        let o = Vec3::new(90.0, -20.0, 75.0);
        let at = |s: &Sculpt| o + Vec3::Y * s.hit(o, Vec3::Y, true).unwrap().0;
        let c = at(&s);
        for i in 0..s.pos.len() { if s.pos[i].x > 90.0 { s.mask[i] = 1.0; } }
        let start = s.pos.clone();
        let normals = s.normals.clone();
        for k in 0..30 { s.dab([Brush::Inflate, Brush::Smooth][k % 2], Reach::Ball(c + Vec3::Z * (k as f32 * 0.3)), 8.0, 0.7, 1.0, false); if k % 5 == 0 { s.flush(); } }
        // The surface at the start of the stroke is still known, and the present one is higher.
        assert!((at(&s) - c).length() < 1e-4);
        assert!(s.hit(o - Vec3::X, Vec3::Y, false).unwrap().0 < s.hit(o - Vec3::X, Vec3::Y, true).unwrap().0 - 0.5);
        let step = s.finish();
        s.flush();
        assert!(s.pos.iter().zip(&start).zip(&s.mask).all(|((a, b), m)| *m < 1.0 || a == b));
        // Local normals = normals computed again everywhere.
        assert!((0..s.pos.len()).all(|i| s.normals[i].distance(s.normal(i as u32)) < 1e-5));
        let end = s.pos.clone();
        assert_ne!(end, start);
        let redo = s.swap(&step);
        s.flush();
        assert_eq!(s.pos, start);
        assert!(s.normals.iter().zip(&normals).all(|(a, b)| a.distance(*b) < 1e-5));
        s.swap(&redo);
        assert_eq!(s.pos, end);
    }

    #[test]
    fn a_rim_stays_on_its_plane() {
        let m = bumpy_ball(Vec3::ZERO, 40);
        let half: Vec<_> = m.tris.iter().filter(|t| t.iter().all(|i| m.verts[*i as usize].z > 0.0)).copied().collect();
        let mut s = Sculpt::new(&m.verts, &half);
        let low = |s: &Sculpt| s.pos.iter().fold(f32::MAX, |a, p| a.min(p.z));
        let z = low(&s);
        for _ in 0..20 { s.dab(Brush::Smooth, Reach::Ball(Vec3::new(30.0, 0.0, 0.0)), 10.0, 1.0, 1.0, false); }
        assert!(low(&s) >= z && low(&s) < z + 0.3);
    }

    /// Closed plate, 40 x 40 mm and 3 mm thick, a vertex every 0.5 mm.
    fn plate() -> Sculpt {
        let mut c = Vec::new();
        let size = [80usize, 80, 6];
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for end in [0, size[axis]] {
                let at = |i: usize, j: usize| { let mut p = [0.0; 3]; p[axis] = end as f32 * 0.5; p[a] = i as f32 * 0.5; p[b] = j as f32 * 0.5; Vec3::from(p) };
                for i in 0..size[a] { for j in 0..size[b] {
                    let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                    c.extend(if end > 0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] }.map(|k| q[k]));
                } }
            }
        }
        let m = crate::mesh::Mesh::from_corners(&c).unwrap();
        Sculpt::new(&m.verts, &m.tris)
    }

    #[test]
    fn surface_reach_spares_the_other_face_of_a_thin_wall() {
        let o = Vec3::new(20.13, 19.87, 50.0);
        let after = |surface: bool| {
            let mut s = plate();
            let start = s.pos.clone();
            let (t, tri) = s.hit(o, Vec3::NEG_Z, true).unwrap();
            let p = o - Vec3::Z * t;
            s.dab(Brush::Inflate, if surface { Reach::Surface(p, tri) } else { Reach::Ball(p) }, 6.0, 1.0, 1.0, false);
            let low = (0..start.len()).filter(|i| start[*i].z < 0.1).map(|i| s.pos[i].distance(start[i])).fold(0.0, f32::max);
            let high: Vec<f32> = (0..start.len()).filter(|i| start[*i].z > 2.9).map(|i| s.pos[i].distance(start[i])).collect();
            // What is shown is what moved.
            s.show(Some((p, tri, 6.0)), true);
            if surface { assert!((0..start.len()).all(|i| (s.zone[i] < 0.999) == (s.pos[i] != start[i]) || s.zone[i] > 0.98)); }
            (low, high)
        };
        let ((ball_low, ball), (low, walked)) = (after(false), after(true));
        assert!(ball_low > 0.1, "the ball reaches the other face");
        assert_eq!(low, 0.0);
        // On a flat face both agree.
        let gap = ball.iter().zip(&walked).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(gap < 0.02 * 1.5, "{gap}");
    }

    #[test]
    fn distances_walked_on_a_ball() {
        let m = bumpy_ball(Vec3::ZERO, 60);
        let round: Vec<Vec3> = m.verts.iter().map(|p| p.normalize() * 30.0).collect();
        let mut s = Sculpt::new(&round, &m.tris);
        let (t, tri) = s.hit(Vec3::new(1.0, -60.0, 2.0), Vec3::Y, false).unwrap();
        let p = Vec3::new(1.0, -60.0 + t, 2.0);
        let worst = s.walk(p, tri, 25.0, false).into_iter().map(|(i, d)| (d - 30.0 * p.normalize().angle_between(s.pos[i as usize].normalize())).abs()).fold(0.0, f32::max);
        assert!(worst < 0.02 * 25.0, "{worst}");
        s.show(Some((p, tri, 5.0)), false);
        s.show(None, false);
        assert!(s.zone.iter().all(|z| *z == FAR));
    }

    #[test]
    fn flattened_filled_and_pulled() {
        let (_, mut s) = ball();
        let o = Vec3::new(90.0, -20.0, 75.0);
        let c = o + Vec3::Y * s.hit(o, Vec3::Y, false).unwrap().0;
        // How far from flat the middle of the region is.
        let bumps = |s: &Sculpt| { let l: Vec<f32> = s.pos.iter().filter(|p| p.distance(c) < 5.0).map(|p| p.y).collect(); let m = l.iter().sum::<f32>() / l.len() as f32; (l.iter().map(|y| (y - m).abs()).fold(0.0, f32::max), m) };
        let start = bumps(&s);
        for _ in 0..40 { s.dab(Brush::Flatten, Reach::Ball(c), 10.0, 1.0, 0.6, false); s.flush(); }
        assert!(bumps(&s).0 < 0.9 * start.0, "{:?} {:?}", bumps(&s), start);
        let step = s.finish(); s.swap(&step); s.flush();
        for _ in 0..10 { let c = o + Vec3::Y * s.hit(o, Vec3::Y, false).unwrap().0; s.dab(Brush::Clay, Reach::Ball(c), 10.0, 0.7, 1.0, false); s.flush(); }
        // Added: towards the outside (-Y here).
        assert!(bumps(&s).1 < start.1 - 0.5);
        let step = s.finish(); s.swap(&step); s.flush();
        s.dab(Brush::Grab, Reach::Ball(c), 10.0, 1.0, 1.0, false);
        s.pull(Vec3::NEG_Y * 4.0);
        s.pull(Vec3::NEG_Y * 2.0);
        let up = c.y - s.hit(o, Vec3::Y, false).map(|h| o.y + h.0).unwrap();
        assert!((up - 2.0).abs() < 0.05, "{up}");
        let step = s.finish(); s.swap(&step);
        assert!((bumps(&s).1 - start.1).abs() < 1e-5);
    }

    /// Against strokes made by Blender itself: STROKES=<folder> cargo test -- --ignored (see essais/vue_3d/blender_pinceaux_atelier.py).
    #[test]
    #[ignore]
    fn same_as_blender() {
        let dir = std::env::var("STROKES").unwrap();
        let read = |n: &str| -> Vec<f32> { std::fs::read(format!("{dir}/{n}")).unwrap().chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect() };
        let points = |n: &str| -> Vec<Vec3> { read(n).chunks(3).map(Vec3::from_slice).collect() };
        let v = points("v.bin");
        let t: Vec<[u32; 3]> = std::fs::read(format!("{dir}/t.bin")).unwrap().chunks(12).map(|b| [0, 4, 8].map(|k| u32::from_le_bytes(b[k..k + 4].try_into().unwrap()))).collect();
        let mm = read("mm.bin")[0];
        for (name, brush, invert, line) in [("flatten1", Brush::Flatten, false, false), ("contrast1", Brush::Flatten, true, false), ("flatten_line", Brush::Flatten, false, true), ("clay_line", Brush::Clay, false, true), ("clay_back", Brush::Clay, true, true), ("grab", Brush::Grab, false, false)] {
            let want = points(&format!("{name}.co"));
            let mut s = Sculpt::new(&v, &t);
            let r = 50.0 * mm;
            // Seen from the front: right = +X, up = +Z.
            let at = |s: &Sculpt, x: f32, y: f32| { let o = Vec3::new(x * mm, -100.0, y * mm); s.hit(o, Vec3::Y, !brush.follows()).map(|h| o + Vec3::Y * h.0).unwrap() };
            let mut x = if line { -60.0 } else { 20.0 };
            let end = if line { 60.0 } else { 20.0 };
            // Blender's first dab of these brushes does nothing: it has no direction yet.
            if line { x += 4.0; }
            while x <= end + 1e-3 {
                let c = at(&s, x, 10.0);
                s.dab(brush, Reach::Ball(c), r, brush.strength(), 1.0, invert); // a stroke given as a list: one dab per place, no spacing correction
                if brush == Brush::Grab { s.pull(Vec3::new(30.0 * mm, 0.0, 20.0 * mm)); }
                s.flush();
                x += 4.0;
            }
            let (mut worst, mut ours, mut theirs) = (0.0f32, 0.0f32, 0.0f32);
            for (k, i) in s.order.iter().enumerate() {
                let (a, b, o) = (s.pos[k], want[*i as usize], v[*i as usize]);
                worst = worst.max(a.distance(b)); ours = ours.max(a.distance(o)); theirs = theirs.max(b.distance(o));
            }
            eprintln!("{name}: {ours:.4} mm here, {theirs:.4} in Blender, worst gap {worst:.4}");
        }
    }
}
