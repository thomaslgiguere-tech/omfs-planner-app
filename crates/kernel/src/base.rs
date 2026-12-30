//! An open arch scan closed into a printable dental model: straight wall, flat base, bar across a horseshoe.
//! No vertex of the scan ever moves; only triangles are left out (scraps, ragged border, below the base), never near the teeth.
use crate::cloud::Cloud;
use crate::mesh::Tri;
use crate::{Mesh, repair, solid, topology};
use glam::{DVec2, DVec3, Vec3, dvec2};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct Rules {
    pub height: f64, pub fringe: f64, pub teeth_band: f64, pub teeth_radius: f64, pub outline_smooth: usize, pub scrap: f64,
    /// Diameter of the bar; None: no bar.
    pub bar: Option<f64>,
    pub palate: bool,
    /// The upper arch, known as such: a partial palate goes too when the palate is left out.
    pub upper: bool,
    /// The lower arch, known as such: whatever lies in its middle is the floor of the mouth, never a palate.
    pub lower: bool,
    pub min_wall: f64, pub spread: f64, pub smooth_max: usize, pub pinch: usize, pub under_palate: f64, pub palate_margin: f64,
    pub bar_inset: f64, pub bar_max_inset: f64, pub reattach: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub kept: usize, pub removed: usize, pub patched: usize,
    /// The whole palate is there: full plate, no bar.
    pub palate: bool,
    pub palate_removed: bool,
    pub bar: Option<[DVec3; 2]>,
    pub anchored: bool,
    pub pieces: usize,
    pub protected: usize,
    /// Protected vertices left out: at the scan's own ragged edge, and elsewhere (should be none).
    pub lost_edge: usize, pub lost: usize,
    pub height: f64,
    pub open: usize,
}

/// Direction in which the arch is thinnest, away from its open border: towards the teeth.
pub fn occlusal(m: &Mesh, known: Option<DVec3>) -> DVec3 {
    let up = known.unwrap_or_else(|| { let step = (m.verts.len() / 20_000).max(1); crate::fit::plane(&m.verts.iter().step_by(step).map(|v| v.as_dvec3()).collect::<Vec<_>>()).1 });
    let mean = |l: &mut dyn Iterator<Item = u32>| { let (mut s, mut n) = (0.0, 0usize); for i in l { s += m.verts[i as usize].as_dvec3().dot(up); n += 1; } s / n.max(1) as f64 };
    let border = rim_vertices(&m.tris);
    if !border.is_empty() && mean(&mut border.iter().copied()) > mean(&mut (0..m.verts.len() as u32)) { -up } else { up }
}

fn rim_vertices(tris: &[Tri]) -> Vec<u32> {
    let mut l: Vec<u32> = repair::open_edges(tris).into_iter().flat_map(|(a, b)| [a, b]).collect();
    l.sort_unstable();
    l.dedup();
    l
}

/// A flat grid of cells seen along the occlusal axis.
struct Seen { low: DVec2, cell: f64, w: i64, h: i64 }
impl Seen {
    fn new(flat: &[DVec2], cell: f64, margin: f64) -> Seen {
        let (lo, hi) = flat.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let (lo, hi) = (lo - margin, hi + margin);
        Seen { low: lo, cell, w: ((hi.x - lo.x) / cell) as i64 + 2, h: ((hi.y - lo.y) / cell) as i64 + 2 }
    }
    fn at(&self, p: DVec2) -> (i64, i64) { let q = (p - self.low) / self.cell; ((q.x.floor() as i64).clamp(0, self.w - 1), (q.y.floor() as i64).clamp(0, self.h - 1)) }
    fn id(&self, (i, j): (i64, i64)) -> usize { (i * self.h + j) as usize }
    fn len(&self) -> usize { (self.w * self.h) as usize }
    /// Highest value within r cells of each cell.
    fn grown(&self, v: &[f64], r: i64) -> Vec<f64> {
        let disc: Vec<(i64, i64)> = (-r..=r).flat_map(|i| (-r..=r).map(move |j| (i, j))).filter(|(i, j)| i * i + j * j <= r * r).collect();
        (0..self.len() as i64).into_par_iter().map(|k| {
            let (i, j) = (k / self.h, k % self.h);
            disc.iter().map(|d| (i + d.0, j + d.1)).filter(|c| c.0 >= 0 && c.1 >= 0 && c.0 < self.w && c.1 < self.h).map(|c| v[self.id(c)]).fold(f64::NEG_INFINITY, f64::max)
        }).collect()
    }
}

/// Crowns and the gingiva right under them: less than `band` below the cusp tips around.
fn teeth_zone(flat: &[DVec2], h: &[f64], r: &Rules) -> Vec<bool> { zone(flat, h, r.teeth_band, r.teeth_radius, r.spread) }
fn zone(flat: &[DVec2], h: &[f64], band: f64, radius: f64, spread: f64) -> Vec<bool> {
    let g = Seen::new(flat, 1.0, 0.0);
    let mut top = vec![f64::NEG_INFINITY; g.len()];
    for (p, h) in flat.iter().zip(h) { let k = g.id(g.at(*p)); top[k] = top[k].max(*h); }
    let most = h.iter().copied().fold(f64::MIN, f64::max);
    for t in &mut top { if *t < most - spread { *t = f64::NEG_INFINITY; } } // not a cusp tip
    let near = g.grown(&top, radius.ceil() as i64);
    flat.iter().zip(h).map(|(p, h)| { let t = near[g.id(g.at(*p))]; t.is_finite() && *h > t - band }).collect()
}
/// The crowns of an open scan: its points less than `band` below the cusp tips within `radius`.
pub fn crowns(m: &Mesh, up: DVec3, band: f64, radius: f64, spread: f64) -> Vec<bool> {
    let (u, v) = up.any_orthonormal_pair();
    let flat: Vec<DVec2> = m.verts.iter().map(|p| { let p = p.as_dvec3(); dvec2(p.dot(u), p.dot(v)) }).collect();
    let h: Vec<f64> = m.verts.iter().map(|p| p.as_dvec3().dot(up)).collect();
    zone(&flat, &h, band, radius, spread)
}
fn middle(flat: &[DVec2], keep: &[bool]) -> DVec2 {
    let (s, n) = flat.iter().zip(keep).filter(|x| *x.1).fold((DVec2::ZERO, 0usize), |(s, n), x| (s + *x.0, n + 1));
    s / n.max(1) as f64
}
/// Seen from above, is the middle of the arch covered by the scan?
fn full_palate(flat: &[DVec2], keep: &[bool]) -> bool {
    let g = Seen::new(flat, 1.0, 0.0);
    let mut there = vec![false; g.len()];
    for p in flat { there[g.id(g.at(*p))] = true; }
    let (i, j) = g.at(middle(flat, keep));
    let l: Vec<bool> = (i - 2..=i + 2).flat_map(|i| (j - 2..=j + 2).map(move |j| (i, j))).filter(|c| c.0 >= 0 && c.1 >= 0 && c.0 < g.w && c.1 < g.h).map(|c| there[g.id(c)]).collect();
    2 * l.iter().filter(|x| **x).count() > l.len()
}
/// Beyond the margin from the teeth, and reached from the middle of the arch without crossing them.
fn palate_zone(flat: &[DVec2], keep: &[bool], margin: f64) -> Vec<bool> {
    let g = Seen::new(flat, 0.5, 1.0);
    let mut teeth = vec![0.0; g.len()];
    for (p, k) in flat.iter().zip(keep) { if *k { teeth[g.id(g.at(*p))] = 1.0; } }
    let near = g.grown(&teeth, (margin / g.cell).ceil() as i64);
    let c = middle(flat, keep);
    flat.par_iter().map(|p| near[g.id(g.at(*p))] < 0.5 && (0..120).all(|k| teeth[g.id(g.at(c.lerp(*p, k as f64 / 119.0)))] < 0.5)).collect()
}

/// For each vertex, the number of its piece and the sizes of the pieces in vertices (used vertices only).
fn pieces(n: usize, tris: &[Tri]) -> (Vec<u32>, Vec<usize>) {
    let (ids, count) = topology::components(n, tris);
    let mut of = vec![u32::MAX; n];
    for (t, id) in tris.iter().zip(&ids) { for v in t { of[*v as usize] = *id; } }
    let mut size = vec![0; count];
    for id in &of { if *id != u32::MAX { size[*id as usize] += 1; } }
    (of, size)
}
fn biggest(size: &[usize]) -> u32 { (0..size.len()).max_by_key(|k| (size[*k], std::cmp::Reverse(*k))).unwrap_or(0) as u32 }

/// Which triangle runs along each directed edge.
fn sides(tris: &[Tri]) -> HashMap<(u32, u32), u32> { tris.iter().enumerate().flat_map(|(k, t)| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].map(|e| (e, k as u32))).collect() }

/// Spikes along the border: two open edges, a tip in no other triangle, nothing protected.
fn without_spikes(mut tris: Vec<Tri>, n: usize, keep: &[bool]) -> Vec<Tri> {
    for _ in 0..100 {
        let mut uses = vec![0u32; n];
        for v in tris.iter().flatten() { uses[*v as usize] += 1; }
        let open: HashSet<(u32, u32)> = repair::open_edges(&tris).into_iter().collect();
        let before = tris.len();
        tris.retain(|t| {
            let o: [bool; 3] = std::array::from_fn(|k| open.contains(&(t[k], t[(k + 1) % 3])));
            // The tip lies between two open edges.
            let tip = (0..3).find(|k| o[*k] && o[(k + 1) % 3]).map(|k| t[(k + 1) % 3]);
            !(tip.is_some_and(|v| uses[v as usize] == 1) && !t.iter().any(|v| keep[*v as usize]))
        });
        if tris.len() == before { break; }
    }
    tris
}

/// Slivers hanging on the rest by one vertex only: taken away. Returns the vertices that went.
fn without_pinched(tris: &mut Vec<Tri>, most: usize) -> Vec<u32> {
    let mut count: HashMap<u32, usize> = HashMap::new();
    for (a, b) in repair::open_edges(tris) { *count.entry(a).or_default() += 1; *count.entry(b).or_default() += 1; }
    let mut pinched: Vec<u32> = count.into_iter().filter(|c| c.1 > 2).map(|c| c.0).collect();
    if pinched.is_empty() { return vec![]; }
    pinched.sort_unstable();
    let side = sides(tris);
    let mut around: HashMap<u32, Vec<u32>> = pinched.iter().map(|v| (*v, vec![])).collect();
    for (k, t) in tris.iter().enumerate() { for v in t { if let Some(l) = around.get_mut(v) { l.push(k as u32); } } }
    let (mut gone, mut out) = (HashSet::new(), vec![]);
    for v in pinched {
        let (mut parts, mut seen): (Vec<(bool, HashSet<u32>)>, HashSet<u32>) = (vec![], HashSet::new());
        for start in around[&v].iter().filter(|f| !gone.contains(*f)) {
            if !seen.insert(*start) { continue; }
            let (mut part, mut todo) = (HashSet::new(), vec![*start]);
            while part.len() <= most && let Some(f) = todo.pop() {
                part.insert(f);
                let t = tris[f as usize];
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    if a == v || b == v { continue; }
                    // Never through the vertex itself.
                    if let Some(o) = side.get(&(b, a)) && !gone.contains(o) && seen.insert(*o) { todo.push(*o); }
                }
            }
            // Two fans joined around: the second is found again from the first.
            parts.push((part.len() > most, part));
        }
        if parts.len() < 2 || parts.iter().all(|p| !p.0) { continue; }
        for (_, part) in parts.iter().filter(|p| !p.0) {
            for f in part { gone.insert(*f); out.extend(tris[*f as usize].iter().filter(|x| **x != v)); }
        }
    }
    if !gone.is_empty() { let mut k = 0u32; tris.retain(|_| { k += 1; !gone.contains(&(k - 1)) }); }
    out
}

/// Open borders, each in the direction its triangles run; the longest first. Exact where a border touches itself.
fn borders(tris: &[Tri]) -> Vec<Vec<u32>> {
    let side = sides(tris);
    let mut open: Vec<(u32, u32)> = side.keys().filter(|(a, b)| !side.contains_key(&(*b, *a))).copied().collect();
    open.sort_unstable();
    let mut left: HashSet<(u32, u32)> = open.iter().copied().collect();
    let next = |(a, b): (u32, u32)| {
        let mut e = (a, b);
        for _ in 0..10_000 {
            let t = tris[side[&e] as usize];
            let c = t[(t.iter().position(|v| *v == b).unwrap() + 1) % 3];
            if !side.contains_key(&(c, b)) { return Some((b, c)); }
            e = (c, b);
        }
        None
    };
    let mut out = vec![];
    for first in open {
        if !left.remove(&first) { continue; }
        let (mut ring, mut e) = (vec![first.0], first);
        while let Some(n) = next(e) { if n == first || !left.remove(&n) { break; } ring.push(n.0); e = n; }
        out.push(ring);
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.len()));
    out
}

fn smoothed(mut p: Vec<DVec2>, times: usize) -> Vec<DVec2> {
    let n = p.len();
    for _ in 0..times { p = (0..n).map(|i| p[i] * 0.5 + (p[(i + n - 1) % n] + p[(i + 1) % n]) * 0.25).collect(); }
    p
}
/// Times a closed outline crosses itself.
fn crossings(p: &[DVec2]) -> usize {
    let n = p.len();
    (0..n).into_par_iter().map(|k| {
        let (a, r) = (p[k], p[(k + 1) % n] - p[k]);
        (k + 2..n).filter(|j| (*j + 1) % n != k).filter(|j| {
            let (c, d) = (p[*j], p[(*j + 1) % n] - p[*j]);
            let den = r.perp_dot(d);
            let (t, s) = ((c - a).perp_dot(d) / den, (c - a).perp_dot(r) / den);
            t > 1e-9 && t < 1.0 - 1e-9 && s > 1e-9 && s < 1.0 - 1e-9
        }).count()
    }).sum()
}
fn area(p: &[DVec2]) -> f64 { (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0 }

/// The outline filled exactly, its triangles turning like it.
fn plate(p: &[DVec2]) -> Option<Vec<Tri>> {
    let whole = area(p);
    let ring: Vec<[f64; 2]> = if whole > 0.0 { p.iter().map(|q| q.to_array()).collect() } else { p.iter().rev().map(|q| q.to_array()).collect() };
    let n = p.len() as u32;
    let tris: Vec<Tri> = solid::triangulate(&[ring]).into_iter().map(|t| if whole > 0.0 { t } else { t.map(|i| n - 1 - i) }).collect();
    let sum: f64 = tris.iter().map(|t| (p[t[1] as usize] - p[t[0] as usize]).perp_dot(p[t[2] as usize] - p[t[0] as usize]).abs() / 2.0).sum();
    (tris.len() == p.len() - 2 && (sum - whole.abs()).abs() < 1e-6 * whole.abs()).then_some(tris)
}

fn hull(p: &[DVec2]) -> Vec<DVec2> {
    let mut l = p.to_vec();
    l.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |it: &mut dyn Iterator<Item = &DVec2>| {
        let mut o: Vec<DVec2> = vec![];
        for q in it { while o.len() >= 2 && (o[o.len() - 1] - o[o.len() - 2]).perp_dot(*q - o[o.len() - 2]) <= 0.0 { o.pop(); } o.push(*q); }
        o.pop();
        o
    };
    let mut a = half(&mut l.iter());
    a.extend(half(&mut l.iter().rev()));
    a
}
/// Ends of the bar across the horseshoe's opening, each in the middle of one branch.
fn bar_ends(p: &[DVec2], radius: f64, r: &Rules) -> Option<[DVec2; 2]> {
    let ring = hull(p);
    let k = (0..ring.len()).max_by(|a, b| { let d = |k: usize| ring[k].distance(ring[(k + 1) % ring.len()]); d(*a).total_cmp(&d(*b)) })?;
    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
    let along = (b - a).normalize();
    let inwards = along.perp();
    let mut offset = radius + r.bar_inset;
    while offset < r.bar_max_inset {
        let start = a + inwards * offset;
        let mut t: Vec<f64> = (0..p.len()).filter_map(|i| {
            let (c, d) = (p[i], p[(i + 1) % p.len()] - p[i]);
            let den = along.perp_dot(d);
            let s = (c - start).perp_dot(along) / den;
            (den != 0.0 && (0.0..1.0).contains(&s)).then(|| (c - start).perp_dot(d) / den)
        }).collect();
        t.sort_by(f64::total_cmp);
        if t.len() >= 4 { let n = t.len(); return Some([start + along * (t[0] + t[1]) / 2.0, start + along * (t[n - 2] + t[n - 1]) / 2.0]); }
        offset += 0.5;
    }
    None
}

pub fn build(scan: &Mesh, up: DVec3, r: &Rules) -> Result<(Mesh, Report), String> {
    let n = scan.verts.len();
    if scan.is_empty() { return Err("Le scan est vide".into()); }
    let (u, v) = up.any_orthonormal_pair();
    let v = if u.cross(v).dot(up) < 0.0 { -v } else { v };
    let h: Vec<f64> = scan.verts.iter().map(|p| p.as_dvec3().dot(up)).collect();
    let flat: Vec<DVec2> = scan.verts.iter().map(|p| { let p = p.as_dvec3(); dvec2(p.dot(u), p.dot(v)) }).collect();
    let top = h.iter().copied().fold(f64::MIN, f64::max);
    let keep = teeth_zone(&flat, &h, r);
    let mut palate = !r.lower && full_palate(&flat, &keep);
    let palate_removed = !r.palate && (palate || r.upper);
    if palate_removed { palate = false; }
    let (of, size) = pieces(n, &scan.tris);
    let main = biggest(&size);
    let mut height = r.height;
    if palate { height = height.max(top - (0..n).filter(|i| of[*i] == main).map(|i| h[i]).fold(f64::MAX, f64::min) + r.under_palate); }
    let base = top - height;

    // What is left out: below the base, scraps, ragged border, palate; never what touches the teeth zone.
    let rim = rim_vertices(&scan.tris);
    if rim.is_empty() { return Err("Le scan n'a pas de bord ouvert : rien à fermer".into()); }
    let cloud = Cloud::new(rim.iter().map(|i| scan.verts[*i as usize]).collect());
    let ragged: Vec<bool> = if r.fringe > 0.0 { scan.verts.par_iter().map(|p| cloud.nearest(*p, r.fringe as f32).is_some_and(|d| (d.1 as f64) < r.fringe)).collect() } else { vec![false; n] };
    let roof = if palate_removed { palate_zone(&flat, &keep, r.palate_margin) } else { vec![false; n] };
    let small = |i: u32| of[i as usize] == u32::MAX || (size[of[i as usize] as usize] as f64) < r.scrap * n as f64;
    // (gone, may come back)
    let mut state: Vec<(bool, bool)> = scan.tris.par_iter().map(|t| {
        let any = |f: &dyn Fn(u32) -> bool| t.iter().any(|i| f(*i));
        let low = any(&|i| h[i as usize] < base + r.min_wall) || any(&small);
        let fringe = any(&|i| ragged[i as usize]);
        let gone = (low || fringe || any(&|i| roof[i as usize])) && !any(&|i| keep[i as usize]);
        (gone, gone && fringe && !low)
    }).collect();
    let current = |s: &[(bool, bool)]| scan.tris.iter().zip(s).filter(|x| !x.1.0).map(|x| *x.0).collect::<Vec<Tri>>();
    // Trimming the border must never cut off a protected part: it comes back ring by ring.
    for _ in 0..r.reattach {
        let (of, size) = pieces(n, &current(&state));
        let main = biggest(&size);
        let cut: HashSet<u32> = (0..n).filter(|i| keep[*i] && of[*i] != main && of[*i] != u32::MAX).map(|i| of[i]).collect();
        if cut.is_empty() { break; }
        let mut any = false;
        for (t, s) in scan.tris.iter().zip(state.iter_mut()) { if s.1 && t.iter().any(|i| cut.contains(&of[*i as usize])) { *s = (false, false); any = true; } }
        if !any { break; }
    }
    let mut tris = current(&state);
    let mut slivers = vec![];
    for _ in 0..10 {
        tris = without_spikes(tris, n, &keep);
        let gone = without_pinched(&mut tris, r.pinch);
        if gone.is_empty() { break; }
        slivers.extend(gone);
    }
    let (now, sizes) = pieces(n, &tris);
    let one = biggest(&sizes);
    tris.retain(|t| now[t[0] as usize] == one);
    let mut present = vec![false; n];
    for i in tris.iter().flatten() { present[*i as usize] = true; }
    // Lost at the scan's own edge (or in a loose scrap) is expected; elsewhere it is said.
    let largest = size.iter().copied().max().unwrap_or(0);
    let mut edge: Vec<bool> = (0..n).map(|i| of[i] == u32::MAX || size[of[i] as usize] < largest).collect();
    for i in rim.iter().chain(&slivers) { edge[*i as usize] = true; }
    for _ in 0..2 { let was = edge.clone(); for t in &scan.tris { if t.iter().any(|i| was[*i as usize]) { for i in t { edge[*i as usize] = true; } } } }
    let lost: Vec<usize> = (0..n).filter(|i| keep[*i] && !present[*i]).collect();
    let mut rep = Report { kept: present.iter().filter(|x| **x).count(), palate, palate_removed, height, protected: keep.iter().filter(|x| **x).count(), ..Default::default() };
    rep.removed = n - rep.kept;
    rep.lost_edge = lost.iter().filter(|i| edge[**i]).count();
    rep.lost = lost.len() - rep.lost_edge;

    let rings = borders(&tris);
    let outer = rings.first().ok_or("Le scan n'a pas de bord ouvert : rien à fermer")?;
    for hole in &rings[1..] { patch(&scan.verts, hole, &mut tris); rep.patched += 1; }

    // Wall and base: only new vertices move.
    let mut line = smoothed(outer.iter().map(|i| flat[*i as usize]).collect(), r.outline_smooth);
    let mut extra = 0;
    while crossings(&line) > 0 && extra < r.smooth_max { line = smoothed(line, 10); extra += 10; }
    let floor = plate(&line).ok_or("La base ne peut pas être fermée (son contour se croise) : changez la hauteur du modèle ou le lissage du contour")?;
    let mut verts = scan.verts.clone();
    let (m, count) = (n as u32, outer.len() as u32);
    verts.extend(line.iter().map(|p| (u * p.x + v * p.y + up * base).as_vec3()));
    for k in 0..count {
        let l = (k + 1) % count;
        let (a, b) = (outer[k as usize], outer[l as usize]);
        tris.extend([[b, a, m + k], [b, m + k, m + l]]);
    }
    tris.extend(floor.iter().map(|t| [m + t[2], m + t[1], m + t[0]]));
    let mut mesh = Mesh::new(verts, tris).part(|_| true).0;
    if mesh.volume() < 0.0 { return Err("La base est du côté des dents : inversez l'axe".into()); }
    if !palate && let Some(d) = r.bar && let Some(e) = bar_ends(&line, d / 2.0, r) {
        let ends = e.map(|p| u * p.x + v * p.y + up * (base + d / 2.0));
        rep.bar = Some(ends);
        rep.anchored = ends.iter().all(|p| mesh.signed_distance(p.as_vec3()) < 0.0);
        let bar = crate::shapes::cone(ends[0], ends[1], d / 2.0, d / 2.0, 32);
        mesh = solid::boolean(&mesh, &bar, &glam::DAffine3::IDENTITY, solid::Op::Union)?.mesh;
    }
    rep.pieces = topology::components(mesh.verts.len(), &mesh.tris).1;
    rep.open = repair::open_edges(&mesh.tris).len();
    Ok((mesh, rep))
}

/// A hole filled without moving anything: least area when small, else flat triangles seen from in front of it.
fn patch(verts: &[Vec3], hole: &[u32], tris: &mut Vec<Tri>) {
    let back: Vec<u32> = hole.iter().rev().copied().collect();
    if back.len() <= 250 { repair::fill(verts, &back, tris); return; }
    let p: Vec<DVec3> = back.iter().map(|i| verts[*i as usize].as_dvec3()).collect();
    let c = p.iter().sum::<DVec3>() / p.len() as f64;
    let turn: DVec3 = (0..p.len()).map(|i| (p[i] - c).cross(p[(i + 1) % p.len()] - c)).sum();
    let (a, b) = turn.normalize_or(DVec3::Z).any_orthonormal_pair();
    let b = if a.cross(b).dot(turn) < 0.0 { -b } else { b };
    let flat = p.iter().map(|q| [q.dot(a), q.dot(b)]).collect();
    let l = solid::triangulate(&[flat]);
    if l.len() == back.len() - 2 { tris.extend(l.iter().map(|t| t.map(|i| back[i as usize]))); } else { repair::fill(verts, &back, tris); }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A horseshoe of bumpy teeth on a gum, open below: a small synthetic arch, in mm.
    pub fn arch(plate: bool) -> Mesh {
        let (n, m) = (241, 41);
        let mut verts = vec![];
        for i in 0..n {
            let a = std::f64::consts::PI * i as f64 / (n - 1) as f64;
            for j in 0..m {
                let s = j as f64 / (m - 1) as f64 * 2.0 - 1.0; // from the tongue to the cheek
                let r = 22.0 + 7.0 * s;
                let crown = 8.0 * (-(s * 2.2).powi(4)).exp() * (0.8 + 0.2 * (a * 28.0).cos().abs());
                verts.push(Vec3::new((r * a.cos()) as f32, (-1.3 * r * a.sin()) as f32, (crown - 9.0 * s.abs().powi(3)) as f32));
            }
        }
        let id = |i: usize, j: usize| (i * m + j) as u32;
        let mut tris = vec![];
        for i in 0..n - 1 { for j in 0..m - 1 { tris.extend([[id(i, j), id(i, j + 1), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i + 1, j)]]); } }
        if plate { // the palate: the tongue side closed by a fan to a point in the middle
            let c = verts.len() as u32;
            verts.push(Vec3::new(0.0, -8.0, 0.0));
            for i in 0..n - 1 { tris.push([c, id(i, 0), id(i + 1, 0)]); }
        }
        let m = Mesh::new(verts, tris);
        if m.face_normal((20 * (m.verts.len() as u32 / 241)).min(m.tris.len() as u32 - 1)).z < 0.0 { Mesh::new(m.verts.clone(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect()) } else { m }
    }
    pub fn rules() -> Rules { Rules { height: 20.0, fringe: 1.0, teeth_band: 6.0, teeth_radius: 6.0, outline_smooth: 30, scrap: 0.01, bar: Some(4.0), palate: true, upper: false, lower: false, min_wall: 1.0, spread: 6.0, smooth_max: 500, pinch: 300, under_palate: 3.0, palate_margin: 3.0, bar_inset: 1.0, bar_max_inset: 20.0, reattach: 30 } }

    #[test]
    fn a_horseshoe_becomes_a_closed_model() {
        let s = arch(false);
        let up = occlusal(&s, None);
        assert!(up.z > 0.95, "{up}");
        // A scrap and a small hole.
        let ball = crate::shapes::sphere(Vec3::new(0.0, -10.0, 5.0), 1.0, 4);
        let holed = s.part(|t| t != 9000 && t != 9001).0;
        let scan = Mesh::joined([&holed, &ball]);
        let (m, r) = build(&scan, DVec3::Z, &rules()).unwrap();
        assert_eq!((r.open, r.pieces, r.lost, r.palate, r.patched), (0, 1, 0, false, 1), "{r:?}");
        assert!(r.bar.is_some() && r.anchored);
        assert!((m.max.z - m.min.z - 20.0).abs() < 1e-3);
        assert_eq!(crate::crossing::count(&m), 0);
        // The vertices kept are the scan's own, to the bit.
        let of: HashSet<[u32; 3]> = scan.verts.iter().map(|v| v.to_array().map(f32::to_bits)).collect();
        let same = m.verts.iter().filter(|v| of.contains(&v.to_array().map(f32::to_bits))).count();
        assert!(same as f64 > 0.99 * r.kept as f64, "{same} {}", r.kept);
        let bare = build(&scan, DVec3::Z, &Rules { bar: None, ..rules() }).unwrap();
        assert!(bare.1.bar.is_none() && bare.0.volume() < m.volume());
    }

    #[test]
    fn the_palate_is_kept_or_taken_away() {
        let s = topology::subdivide(&arch(true), 1.0, |_| true);
        let (full, r) = build(&s, DVec3::Z, &rules()).unwrap();
        assert!(r.palate && r.bar.is_none() && r.open == 0 && r.pieces == 1, "{r:?}");
        let (shoe, r) = build(&s, DVec3::Z, &Rules { palate: false, upper: true, ..rules() }).unwrap();
        assert!(r.palate_removed && r.bar.is_some() && r.open == 0 && r.pieces == 1 && r.lost == 0, "{r:?}");
        assert!(shoe.volume() < full.volume());
        assert!(build(&crate::shapes::sphere(Vec3::ZERO, 10.0, 8), DVec3::Z, &rules()).is_err());
    }
}
