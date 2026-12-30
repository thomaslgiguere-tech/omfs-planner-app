//! The row of teeth read on an arch scan alone, whatever its axes: which way the cusps point, where the front is, the
//! line through the edges and cusps, the crowns, and where two teeth touch. No CBCT, no landmark, no trained network:
//! seen from the cusps, the crowns are cut across the row, and between two teeth there is least of them.
use crate::params::*;
use crate::segments::{Frame, flat3, median};
use kernel::cloud::Cloud;
use kernel::glam::{DVec2, DVec3, dvec2};
use kernel::{Mesh, fit};
use rayon::prelude::*;
use std::sync::{Arc, Mutex};

/// Place along the row, and how far the narrowest way between the two teeth is turned from square across it.
#[derive(Clone, Copy, Debug)]
pub struct Between { pub s: f64, pub turn: f64 }

pub struct Row {
    /// x = 0 at the midline.
    pub frame: Frame,
    /// From the patient's right end to the left one, every SEG_STEP mm, with the height of the edges and cusps.
    pub curve: Vec<DVec2>, pub tops: Vec<f64>, pub s: Vec<f64>,
    pub between: Vec<Between>,
    /// The scan's points on the crowns.
    pub crown: Vec<bool>,
    /// Middle of the central incisors' edges, in the scan's coordinates.
    pub incisal: DVec3,
}

/// Height of the scan seen from the cusps.
struct Map { low: DVec2, w: usize, h: usize, z: Vec<f64> }
const NONE: f64 = f64::NEG_INFINITY;
impl Map {
    fn new(m: &Mesh, f: &Frame) -> Map {
        let p: Vec<(DVec2, f64)> = m.verts.par_iter().map(|v| f.flat(v.as_dvec3())).collect();
        let (lo, hi) = p.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), q| (a.min(q.0), b.max(q.0)));
        let low = lo - 3.0;
        let n = ((hi + 3.0 - low) / ROW_CELL).ceil().as_uvec2() + 1;
        let (w, h) = (n.x as usize, n.y as usize);
        let mut z = vec![NONE; w * h];
        for t in &m.tris {
            let c = t.map(|i| { let (q, z) = p[i as usize]; ((q - low) / ROW_CELL, z) });
            let area = (c[1].0 - c[0].0).perp_dot(c[2].0 - c[0].0);
            for (q, v) in c { let k = q.round().as_uvec2(); let e = &mut z[k.y as usize * w + k.x as usize]; *e = e.max(v); }
            if area.abs() < 1e-9 { continue; }
            let (a, b) = (c[0].0.min(c[1].0).min(c[2].0).ceil().as_uvec2(), c[0].0.max(c[1].0).max(c[2].0).floor().as_uvec2());
            for y in a.y..=b.y { for x in a.x..=b.x {
                let q = dvec2(x as f64, y as f64);
                let l = [1, 2, 0].map(|k| (c[(k + 1) % 3].0 - c[k].0).perp_dot(q - c[k].0) / area);
                if l.iter().any(|v| *v < 0.0) { continue; }
                let e = &mut z[y as usize * w + x as usize];
                *e = e.max(l[0] * c[0].1 + l[1] * c[1].1 + l[2] * c[2].1);
            } }
        }
        Map { low, w, h, z }
    }
    fn cells(&self) -> impl Iterator<Item = (DVec2, f64)> + '_ { self.z.iter().enumerate().filter(|x| *x.1 > NONE).map(|(i, z)| (self.low + dvec2((i % self.w) as f64, (i / self.w) as f64) * ROW_CELL, *z)) }
    /// How much of the scan stands above a height here, at most `most`.
    fn above(&self, q: DVec2, floor: f64, most: f64) -> f64 {
        let g = (q - self.low) / ROW_CELL;
        let i = g.floor();
        if i.x < 0.0 || i.y < 0.0 || i.x as usize + 1 >= self.w || i.y as usize + 1 >= self.h { return 0.0; }
        let (f, x, y) = (g - i, i.x as usize, i.y as usize);
        let at = |x: usize, y: usize| (self.z[y * self.w + x] - floor).clamp(0.0, most);
        (at(x, y) * (1.0 - f.x) + at(x + 1, y) * f.x) * (1.0 - f.y) + (at(x, y + 1) * (1.0 - f.x) + at(x + 1, y + 1) * f.x) * f.y
    }
    /// The edges and cusps in every direction around the inside of the arch: (left, anterior, height).
    fn ridge(&self) -> Vec<DVec3> {
        let high = median(self.cells().map(|c| c.1).collect(), 0.9995);
        let p: Vec<(DVec2, f64)> = self.cells().filter(|c| c.1 > high - ROW_SPREAD).collect();
        let (lo, hi) = p.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), q| (a.min(q.0), b.max(q.0)));
        let c = dvec2((lo.x + hi.x) / 2.0, lo.y + ROW_INSIDE * (hi.y - lo.y));
        let mut bins = vec![vec![]; 360];
        for (q, z) in p { let d = q - c; bins[(d.x.atan2(d.y).to_degrees() + 180.0).clamp(0.0, 359.0) as usize].push((d.length(), z)); }
        let l: Vec<(f64, f64, f64)> = (30..=330).step_by(3).filter_map(|a| {
            let here: Vec<(f64, f64)> = (a - 3..a + 3).flat_map(|k| bins[k as usize].iter().copied()).collect();
            if here.len() < 20 { return None; }
            let mut z: Vec<f64> = here.iter().map(|x| x.1).collect();
            z.sort_by(f64::total_cmp);
            let top = z[z.len() - 5];
            Some(((a as f64 - 180.0).to_radians(), median(here.iter().filter(|x| x.1 > top - ROW_TIP).map(|x| x.0).collect(), 0.5), top))
        }).collect();
        // A place that jumps away from its neighbours is a scrap, or the palate.
        let n = l.len();
        (0..n).filter(|i| (l[*i].1 - median((i.saturating_sub(2)..(i + 3).min(n)).map(|k| l[k].1).collect(), 0.5)).abs() < 3.0)
            .map(|i| { let (a, r, z) = l[i]; dvec2(a.sin(), a.cos()).extend(0.0) * r + c.extend(z) }).collect()
    }
}

fn smooth(v: &[f64], sigma: f64) -> Vec<f64> {
    let k = (3.0 * sigma).ceil() as i64;
    let w: Vec<f64> = (-k..=k).map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp()).collect();
    let all: f64 = w.iter().sum();
    let n = v.len() as i64;
    (0..n).map(|i| w.iter().enumerate().map(|(j, w)| w * v[(i + j as i64 - k).clamp(0, n - 1) as usize]).sum::<f64>() / all).collect()
}

/// Dips of a signal and how deep each is: up to the lower of the two crests before something lower.
fn dips(v: &[f64]) -> Vec<(usize, f64)> {
    let n = v.len();
    (1..n.saturating_sub(1)).filter(|i| v[*i] < v[i - 1] && v[*i] <= v[i + 1]).map(|i| {
        let crest = |l: &mut dyn Iterator<Item = usize>| { let mut c = v[i]; for j in l { if v[j] < v[i] { break; } c = c.max(v[j]); } c };
        (i, crest(&mut (0..i).rev()).min(crest(&mut (i + 1..n))) - v[i])
    }).collect()
}

static KNOWN: Mutex<Vec<(u64, Option<Arc<Row>>)>> = Mutex::new(vec![]);
/// The row of teeth of this scan; the last few are kept.
pub fn of(m: &Mesh, away: DVec3) -> Option<Arc<Row>> {
    if let Some(r) = KNOWN.lock().unwrap().iter().find(|k| k.0 == m.uid) { return r.1.clone(); }
    let r = Row::read(m, away).ok().filter(|r| r.between.len() >= ROW_MIN_CONTACTS).map(Arc::new);
    let mut l = KNOWN.lock().unwrap();
    if l.len() >= 8 { l.remove(0); }
    l.push((m.uid, r.clone()));
    r
}

impl Row {
    /// `away`: which way the gum is, used only if the scan itself does not say.
    pub fn read(m: &Mesh, away: DVec3) -> Result<Row, String> {
        const LOST: &str = "La rangée de dents n'a pas été reconnue sur cette empreinte";
        if m.verts.len() < 500 { return Err(LOST.into()); }
        let step = (m.verts.len() / 20_000).max(1);
        let (origin, up) = fit::plane(&m.verts.iter().step_by(step).map(|v| v.as_dvec3()).collect::<Vec<_>>());
        // The outside of an open scan is on the cusps' side.
        let out: DVec3 = (0..m.tris.len()).map(|t| m.cross(t as u32).as_dvec3()).sum();
        let open = out.length() > 0.2 * m.area();
        let mut up = if (if open { out.dot(up) } else { -away.dot(up) }) < 0.0 { -up } else { up };
        let any = up.any_orthonormal_vector();
        let turned = |origin: DVec3, up: DVec3, front: DVec3| { let anterior = (front - front.dot(up) * up).normalize_or_zero(); Frame { origin, anterior, left: anterior.cross(up), occlusal: up } };
        let mut f = turned(origin, up, any);
        // Which way is the front: the arch is its own mirror image, and only the front teeth are on that line.
        let high = { let map = Map::new(m, &f); let top = median(map.cells().map(|c| c.1).collect(), 0.9995); let l: Vec<DVec2> = map.cells().filter(|c| c.1 > top - ROW_SPREAD).map(|c| c.0).collect(); let k = (l.len() / 1500).max(1); l.into_iter().step_by(k).collect::<Vec<_>>() };
        if high.len() < 200 { return Err(LOST.into()); }
        let (axis, at) = mirror(&high, None);
        let sum: f64 = high.iter().map(|q| *q - at).filter(|q| q.dot(axis.perp()).abs() < SEG_MIDLINE_BAND).map(|q| q.dot(axis)).sum();
        f = turned(f.at(at, 0.0), up, f.dir(if sum < 0.0 { -axis } else { axis }));
        // The plane of the edges and cusps, then the front again, from the teeth only.
        for _ in 0..2 {
            let ridge = Map::new(m, &f).ridge();
            if ridge.len() < 20 { return Err(LOST.into()); }
            let mut l: Vec<DVec3> = ridge.iter().map(|q| f.at(q.truncate(), q.z)).collect();
            for _ in 0..3 {
                let (c, n) = fit::plane(&l);
                let n = if n.dot(up) < 0.0 { -n } else { n };
                if n.dot(f.occlusal) < 0.8 { break; }
                up = n;
                l = ridge.iter().map(|q| f.at(q.truncate(), q.z)).filter(|p| (*p - c).dot(n).abs() < ROW_LEVEL).collect();
                if l.len() < 15 { break; }
            }
            f = turned(f.origin, up, f.anterior);
            let flat: Vec<DVec2> = l.iter().map(|p| f.flat2(*p)).collect();
            let (axis, at) = mirror(&flat, Some(DVec2::Y));
            f = turned(f.at(at, 0.0), up, f.dir(axis));
        }
        let map = Map::new(m, &f);
        let ridge = map.ridge();
        if ridge.len() < 20 { return Err(LOST.into()); }
        // An arch is empty inside, or has a palate well below its teeth; a flat bumpy surface is not a row of teeth.
        let level = median(ridge.iter().map(|q| q.z).collect(), 0.5) - ROW_BAND;
        let (lo, hi) = ridge.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), q| (a.min(q.truncate()), b.max(q.truncate())));
        let c = dvec2((lo.x + hi.x) / 2.0, lo.y + 0.4 * (hi.y - lo.y));
        let (all, high) = map.cells().filter(|x| x.0.distance(c) < 5.0).fold((0, 0), |(n, k), x| (n + 1, k + (x.1 > level) as usize));
        if 3 * high > all && high as f64 * ROW_CELL * ROW_CELL > 10.0 { return Err(LOST.into()); }
        let mut along = vec![0.0];
        for w in ridge.windows(2) { along.push(along.last().unwrap() + w[0].truncate().distance(w[1].truncate())); }
        let all = *along.last().unwrap();
        if all < ROW_SHORTEST { return Err(LOST.into()); }
        let s: Vec<f64> = (0..).map(|i| i as f64 * SEG_STEP).take_while(|x| *x < all).collect();
        let mut k = 0;
        let line: Vec<DVec3> = s.iter().map(|x| { while along[k + 1] < *x { k += 1; } ridge[k].lerp(ridge[k + 1], (x - along[k]) / (along[k + 1] - along[k]).max(1e-9)) }).collect();
        let [x, y, tops] = [0, 1, 2].map(|j| smooth(&line.iter().map(|p| p[j]).collect::<Vec<_>>(), ROW_SMOOTH / SEG_STEP));
        let curve: Vec<DVec2> = x.into_iter().zip(y).map(|(x, y)| dvec2(x, y)).collect();
        let n = curve.len();
        let tangent: Vec<DVec2> = (0..n).map(|i| (curve[(i + 1).min(n - 1)] - curve[i.saturating_sub(1)]).normalize_or_zero()).collect();
        // How much crown stands on the narrowest way across the row, at each place.
        let across = |i: usize, turn: f64| { let d = DVec2::from_angle(-turn).rotate(tangent[i].perp()); let k = (ROW_CROSS / ROW_CELL) as i64; (-k..=k).map(|j| map.above(curve[i] + d * (j as f64 * ROW_CELL), tops[i] - ROW_BAND, ROW_BAND + 2.0)).sum::<f64>() * ROW_CELL };
        let (least, turn): (Vec<f64>, Vec<f64>) = (0..n).into_par_iter().map(|i| (-6..=6).map(|k| { let a = k as f64 * 5.0; (across(i, a.to_radians()) * (1.0 + a.abs() / 300.0), a.to_radians()) }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()).unzip();
        let least = smooth(&least, 1.5);
        let near = |i: usize, mm: f64| { let k = (mm / SEG_STEP) as usize; i.saturating_sub(k)..(i + k + 1).min(n) };
        let found = dips(&least);
        let inside = |i: usize| s[i] > SEG_END_MARGIN && s[i] < s[n - 1] - SEG_END_MARGIN;
        let mut taken: Vec<usize> = vec![];
        let mut add = |mut l: Vec<(usize, f64)>| { l.sort_by(|a, b| b.1.total_cmp(&a.1)); for (i, _) in l { if taken.iter().all(|j| i.abs_diff(*j) as f64 * SEG_STEP > SEG_MIN_GAP) { taken.push(i); } } };
        add(found.iter().copied().filter(|(i, d)| inside(*i) && *d > ROW_DIP && least[*i] < 0.75 * near(*i, 10.0).map(|j| least[j]).fold(0.0, f64::max)).collect());
        // Thin incisors side by side: a shallow dip is enough there. A groove on a molar is as deep, but a molar is thick.
        add(found.iter().copied().filter(|(i, d)| inside(*i) && *d > ROW_DIP_THIN && median(near(*i, 6.0).map(|j| least[j]).collect(), 0.5) < ROW_THIN).collect());
        taken.sort_unstable();
        // Behind the last molar the gum is smooth, and what is left of the row is short: no tooth, no contact.
        let tooth = |a: usize, b: usize| {
            if s[b] - s[a] < ROW_LAST_TOOTH { return false; }
            let (c, half) = ((a + b) / 2, ((s[b] - s[a]) / 2.0).min(4.0));
            let mut p = vec![];
            for i in -14..=14 { for j in -16..=16 {
                let (u, v) = (i as f64 / 4.0, j as f64 / 4.0);
                let z = map.above(curve[c] + tangent[c].perp() * u + tangent[c] * v, tops[c] - 5.0, 20.0);
                if v.abs() <= half && z > 0.0 { p.push(([1.0, u, v, u * u, u * v, v * v], z)); }
            } }
            s[b] - s[a] >= ROW_WIDE_TOOTH || relief(&p) > ROW_RELIEF
        };
        while let Some(i) = taken.first().copied() { if tooth(0, i) { break; } taken.remove(0); }
        while let Some(i) = taken.last().copied() { if tooth(i, n - 1) { break; } taken.pop(); }
        // Closer: the narrowest way itself, by twentieths of a millimetre and by degrees.
        let between: Vec<Between> = taken.par_iter().map(|i| {
            let about = turn[*i];
            let section = |along: f64, a: f64| { let d = DVec2::from_angle(-a).rotate(tangent[*i].perp()); let c = curve[*i] + tangent[*i] * along; let k = (ROW_CROSS / 0.1) as i64; (-k..=k).map(|j| map.above(c + d * (j as f64 * 0.1), tops[*i] - ROW_BAND, ROW_BAND + 2.0)).sum::<f64>() * 0.1 };
            let l: Vec<(f64, f64, f64)> = (-5..=5).flat_map(|t| (-12..=12).map(move |x| (x as f64 * 0.05, about + (t as f64).to_radians()))).map(|(x, a)| (section(x, a) * (1.0 + a.to_degrees().abs() / 300.0), x, a)).collect();
            let low = l.iter().map(|x| x.0).fold(f64::MAX, f64::min);
            // The middle of the places as narrow as the narrowest: teeth apart leave a whole width without any crown.
            let same: Vec<_> = l.iter().filter(|x| x.0 <= low * 1.01 + 0.01).collect();
            let mean = |f: &dyn Fn(&(f64, f64, f64)) -> f64| same.iter().map(|x| f(x)).sum::<f64>() / same.len() as f64;
            Between { s: s[*i] + mean(&|x| x.1), turn: mean(&|x| x.2) }
        }).collect();
        // The midline passes between two teeth.
        let at = |x: f64| { let k = ((x / SEG_STEP) as usize).min(n - 2); curve[k].lerp(curve[k + 1], x / SEG_STEP - k as f64) };
        let x = between.iter().map(|b| at(b.s)).filter(|q| q.y > 0.0).map(|q| q.x).min_by(|a, b| a.abs().total_cmp(&b.abs())).filter(|x| x.abs() < ROW_MIDLINE).unwrap_or(0.0);
        f.origin += f.left * x;
        let curve: Vec<DVec2> = curve.into_iter().map(|q| q - dvec2(x, 0.0)).collect();
        let near = Cloud::new(curve.iter().map(|q| flat3(*q)).collect());
        let crown = m.verts.par_iter().map(|v| { let (q, h) = f.flat(v.as_dvec3()); near.nearest(flat3(q), SEG_CROSS as f32).is_some_and(|x| h > tops[x.0 as usize] - ROW_BAND) }).collect();
        // The edge of the central incisors: the highest places of narrow columns either side of the midline.
        let columns: Vec<DVec3> = (-8..=8).filter_map(|k| {
            let c = dvec2(k as f64 * 0.5, 0.0);
            let i = (0..n).filter(|i| curve[*i].y > 0.0).min_by(|a, b| (curve[*a].x - c.x).abs().total_cmp(&(curve[*b].x - c.x).abs()))?;
            let l: Vec<(f64, f64)> = (-25..=25).map(|j| { let y = curve[i].y + j as f64 * ROW_CELL; (y, map.above(dvec2(c.x + x, y), tops[i] - 10.0, 20.0)) }).collect();
            let top = l.iter().map(|z| z.1).fold(0.0, f64::max);
            let edge: Vec<f64> = l.iter().filter(|z| z.1 > top - 0.3).map(|z| z.0).collect();
            (top > 0.0).then(|| dvec2(c.x, edge.iter().sum::<f64>() / edge.len() as f64).extend(top + tops[i] - 10.0))
        }).collect();
        let [y, z] = [1, 2].map(|j| median(columns.iter().map(|p| p[j]).collect(), 0.5));
        let incisal = f.at(dvec2(0.0, y), z);
        Ok(Row { frame: f, curve, tops, s, between, crown, incisal })
    }

    /// Along the arch there, square to the narrowest way between the two teeth.
    pub fn along(&self, b: &Between) -> DVec2 {
        let i = self.s.partition_point(|x| *x < b.s).min(self.s.len() - 1);
        DVec2::from_angle(-b.turn).rotate((self.curve[(i + 1).min(self.s.len() - 1)] - self.curve[i.saturating_sub(1)]).normalize_or_zero())
    }

    /// Between the canine and the first premolar, right then left, in the scan's coordinates: the third contact from
    /// the midline, if it is where such a contact can be.
    pub fn behind_canines(&self) -> Option<[DVec3; 2]> {
        let at = |b: &Between| { let k = ((b.s / SEG_STEP) as usize).min(self.curve.len() - 1); (self.curve[k], self.tops[k]) };
        let mid = (0..self.between.len()).filter(|i| at(&self.between[*i]).0.y > 0.0).min_by(|a, b| at(&self.between[*a]).0.x.abs().total_cmp(&at(&self.between[*b]).0.x.abs()))?;
        if at(&self.between[mid]).0.x.abs() > 0.5 { return None; }
        let one = |k: usize| { let b = self.between.get(k)?; ROW_CANINE.contains(&(b.s - self.between[mid].s).abs()).then(|| { let (q, h) = at(b); self.frame.at(q, h) }) };
        Some([one(mid.checked_sub(3)?)?, one(mid + 3)?])
    }
}

/// Root mean square distance to the smooth surface that fits best.
fn relief(p: &[([f64; 6], f64)]) -> f64 {
    if p.len() < 50 { return 0.0; }
    let mut a = [[0.0; 7]; 6];
    for (r, z) in p { for i in 0..6 { for j in 0..6 { a[i][j] += r[i] * r[j]; } a[i][6] += r[i] * z; } }
    for i in 0..6 {
        let k = (i..6).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
        a.swap(i, k);
        if a[i][i].abs() < 1e-9 { return 0.0; }
        for r in 0..6 { if r != i { let f = a[r][i] / a[i][i]; for c in i..7 { a[r][c] -= f * a[i][c]; } } }
    }
    let x: [f64; 6] = std::array::from_fn(|i| a[i][6] / a[i][i]);
    (p.iter().map(|(r, z)| (z - (0..6).map(|i| r[i] * x[i]).sum::<f64>()).powi(2)).sum::<f64>() / p.len() as f64).sqrt()
}

/// The line about which a flat shape is best its own mirror image, a tooth missing on one side not counting for much:
/// its direction and a point of it. `about`: search only near this direction.
fn mirror(p: &[DVec2], about: Option<DVec2>) -> (DVec2, DVec2) {
    let c = p.iter().sum::<DVec2>() / p.len() as f64;
    let few: Vec<DVec2> = p.iter().step_by((p.len() / 300).max(1)).map(|q| *q - c).collect();
    let cloud = Cloud::new(few.iter().map(|q| flat3(*q)).collect());
    let error = |a: f64, off: f64| { let n = DVec2::from_angle(a).perp(); few.iter().map(|q| (cloud.distance(flat3(*q - 2.0 * (q.dot(n) - off) * n)) as f64).min(4.0)).sum::<f64>() };
    let start = about.map_or(0.0, |d| d.to_angle());
    let mut best = (f64::MAX, start, 0.0);
    let half = if about.is_some() { 12 } else { 90 };
    for (da, na, dw, nw) in [(2.0f64, half / 2, 1.0, 5), (0.5, 4, 0.25, 4)] {
        let (_, a0, w0) = best;
        let l: Vec<(f64, f64)> = (-na..=na).flat_map(|i| (-nw..=nw).map(move |j| (a0 + (i as f64 * da).to_radians(), w0 + j as f64 * dw))).collect();
        best = l.into_par_iter().map(|(a, w)| (error(a, w), a, w)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    }
    let d = DVec2::from_angle(best.1);
    (d, c + d.perp() * best.2)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kernel::glam::{DAffine3, Vec3};

    /// Widths of the teeth of half an arch, from the central incisor to the second molar.
    pub const UPPER: [f64; 7] = [8.5, 6.8, 7.6, 7.0, 6.8, 10.2, 9.6];
    pub const LOWER: [f64; 7] = [5.4, 6.0, 6.9, 7.0, 7.1, 11.0, 10.4];
    /// (left, anterior) at t mm along the arch from the midline: a half circle, then two straight ends.
    pub fn on(r: f64, t: f64) -> DVec2 { let half = r * std::f64::consts::FRAC_PI_2; if t.abs() <= half { dvec2(r * (t / r).sin(), r * (t / r).cos()) } else { dvec2(t.signum() * r, half - t.abs()) } }
    /// The contacts between the teeth, from the midline out.
    pub fn contacts(w: &[f64; 7]) -> Vec<f64> { let mut at = 0.0; std::iter::once(0.0).chain(w[..6].iter().map(|x| { at += x; at })).collect() }

    /// A made-up scan, cusps up, the front at +Y: thin edges in front, two rows of cusps behind, gum on both sides.
    /// `gone`: a tooth missing on the left side.
    pub fn arch(r: f64, w: &[f64; 7], gone: Option<usize>) -> Mesh {
        let (step, end) = (0.4, w.iter().sum::<f64>());
        let c: Vec<(f64, DVec2)> = (0..=(2.0 * end / 0.2) as usize).map(|i| -end + i as f64 * 0.2).map(|t| (t, on(r, t))).collect();
        let (nx, ny) = ((2.0 * (r + 11.0) / step) as usize, ((2.0 * r + 40.0) / step) as usize);
        let p: Vec<(DVec2, f64, f64)> = (0..nx * ny).into_par_iter().map(|i| {
            let q = dvec2(-r - 11.0 + (i / ny) as f64 * step, -r - 29.0 + (i % ny) as f64 * step);
            let (t, d) = c.iter().map(|(t, c)| (*t, c.distance(q))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            let (mut k, mut from) = (0, 0.0);
            while k < 6 && t.abs() > from + w[k] { from += w[k]; k += 1; }
            let a = ((t.abs() - from) / w[k] * 2.0 - 1.0).clamp(-1.0, 1.0);
            let gum = 1.5 - 0.5 * (d - 4.0).clamp(0.0, 12.0);
            let h = if gone == Some(k) && t > 0.0 { 0.0 } else if k < 3 {
                (1.0 - (d / (3.6 * (1.0 - 0.45 * a.powi(4)))).powf(1.3)) * 9.0 - a.powi(6) * 1.0
            } else {
                let x = d / (4.8 * (1.0 - 0.3 * a.powi(4)));
                (1.0 - x.powi(6)).max(0.0).sqrt() * 8.8 - 1.6 * (-(d / 1.3).powi(2)).exp() - a.powi(6) * 1.8
            };
            (q, h.max(gum), d)
        }).collect();
        let mut t = vec![];
        for i in 0..nx - 1 { for j in 0..ny - 1 { let [a, b, c, d] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| (i * ny + j) as u32); t.extend([[a, b, c], [a, c, d]]); } }
        let m = Mesh::new(p.iter().map(|(q, h, _)| Vec3::new(q.x as f32, q.y as f32, *h as f32)).collect(), t);
        m.part(|t| m.tris[t as usize].iter().all(|v| p[*v as usize].2 < 9.0)).0
    }
    fn moved(m: &Mesh, by: &DAffine3) -> Mesh { Mesh::new(m.verts.iter().map(|v| by.transform_point3(v.as_dvec3()).as_vec3()).collect(), m.tris.clone()) }

    /// Every contact, and nothing else, whatever the scanner's axes and without being told where the gum is.
    #[test]
    fn every_contact_whatever_the_axes() {
        for (r, w) in [(24.0, UPPER), (22.0, LOWER)] {
            let m = arch(r, &w, None);
            for by in [DAffine3::IDENTITY, DAffine3::from_axis_angle(DVec3::new(0.3, -0.8, 0.5).normalize(), 2.1) * DAffine3::from_translation(DVec3::new(40.0, -15.0, 80.0))] {
                let row = Row::read(&moved(&m, &by), by.transform_vector3(DVec3::Z)).unwrap(); // told the wrong way on purpose
                assert!(row.frame.occlusal.dot(by.transform_vector3(DVec3::Z)) > 0.99 && row.frame.anterior.dot(by.transform_vector3(DVec3::Y)) > 0.99);
                assert_eq!(row.between.len(), 13);
                let back = by.inverse();
                let found: Vec<DVec2> = row.between.iter().map(|b| { let i = ((b.s / SEG_STEP).round() as usize).min(row.curve.len() - 1); back.transform_point3(row.frame.at(row.curve[i], row.tops[i])).truncate() }).collect();
                for t in contacts(&w) { for t in [t, -t] { let d = found.iter().map(|q| q.distance(on(r, t))).fold(f64::MAX, f64::min); assert!(d < 1.0, "{r} {t} {d}"); } }
                // The gum is not taken for teeth.
                let low = m.verts.iter().zip(&row.crown).filter(|x| *x.1).map(|x| x.0.z).fold(f32::MAX, f32::min);
                assert!(low > 1.0 && row.behind_canines().is_some(), "{low}");
            }
        }
    }

    /// A missing tooth takes away its own contacts only.
    #[test]
    fn a_gap_does_not_invent_teeth() {
        let row = Row::read(&arch(24.0, &UPPER, Some(4)), -DVec3::Z).unwrap();
        let found: Vec<DVec2> = row.between.iter().map(|b| { let i = ((b.s / SEG_STEP).round() as usize).min(row.curve.len() - 1); row.frame.at(row.curve[i], row.tops[i]).truncate() }).collect();
        let l = contacts(&UPPER);
        assert!((11..=13).contains(&found.len()), "{found:?}");
        // Inside the gap, anywhere will do.
        let gap = |q: &DVec2| (0..=20).any(|i| on(24.0, l[4] + (l[5] - l[4]) * i as f64 / 20.0).distance(*q) < 1.5);
        for q in &found { assert!(gap(q) || l.iter().flat_map(|t| [*t, -*t]).any(|t| on(24.0, t).distance(*q) < 1.5), "{q} {found:?}"); }
        for t in l.iter().flat_map(|t| [*t, -*t]).filter(|t| *t != l[4] && *t != l[5]) { assert!(found.iter().any(|q| on(24.0, t).distance(*q) < 1.5), "{t} {found:?}"); }
    }

    #[test]
    fn a_bumpy_sheet_is_not_a_row_of_teeth() {
        let n = 80u32;
        let v = (0..n * n).map(|i| { let (x, y) = ((i / n) as f32 * 0.5, (i % n) as f32 * 0.5); Vec3::new(x, y, (x * 1.1).sin() * (y * 0.9).cos()) }).collect();
        let t = (0..n - 1).flat_map(|i| (0..n - 1).flat_map(move |j| { let a = i * n + j; [[a, a + n, a + n + 1], [a, a + n + 1, a + 1]] })).collect();
        assert!(of(&Mesh::new(v, t), -DVec3::Z).is_none());
    }
}
