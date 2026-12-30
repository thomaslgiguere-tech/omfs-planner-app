//! The mandibular canal: the line in the middle of its tube, and where the image shows a wall around it.
use crate::Mesh;
use crate::volume::Volume;
use crate::topology::{components, neighbours};
use glam::Vec3;
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// One place of the canal, every `step` mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station { pub at: Vec3, pub dir: Vec3, pub radius: f32 }

/// A piece of canal, from one end to the other.
pub type Line = Vec<Station>;

/// The middle of each piece of tube, and for each corner of the surface its piece and its station.
pub fn lines(m: &Mesh, step: f32) -> (Vec<Line>, Vec<(u32, u32)>) {
    let n = m.verts.len();
    let (faces, count) = components(n, &m.tris);
    let around = neighbours(n, &m.tris);
    let mut of = vec![vec![]; count];
    let mut piece = vec![u32::MAX; n];
    for (t, p) in m.tris.iter().zip(&faces) { for v in t { if piece[*v as usize] == u32::MAX { piece[*v as usize] = *p; of[*p as usize].push(*v); } } }
    // Distances along the surface: from anywhere to the farthest end, then from that end.
    let walk = |from: u32, far: &mut Vec<f32>| {
        let mut last = (0.0f32, from);
        let mut heap = BinaryHeap::from([(Reverse(ordered(0.0)), from)]);
        far[from as usize] = 0.0;
        while let Some((Reverse(d), v)) = heap.pop() {
            let d = f32::from_bits(d);
            if d > far[v as usize] { continue; }
            if d > last.0 { last = (d, v); }
            for w in around.of(v) {
                let e = d + m.verts[v as usize].distance(m.verts[*w as usize]);
                if e < far[*w as usize] { far[*w as usize] = e; heap.push((Reverse(ordered(e)), *w)); }
            }
        }
        last
    };
    let mut place = vec![(0, 0); n];
    let mut out = vec![];
    for (k, l) in of.iter().enumerate() {
        let mut far = vec![f32::MAX; n];
        let (_, end) = walk(l[0], &mut far);
        for v in l { far[*v as usize] = f32::MAX; }
        let (long, _) = walk(end, &mut far);
        let bins = (long / step).round() as usize + 1;
        let mut sum = vec![(Vec3::ZERO, 0.0f32); bins];
        for v in l {
            let b = (far[*v as usize] / step).round() as usize;
            place[*v as usize] = (k as u32, b as u32);
            // Shared between the two nearest: the middle does not jump with the triangles.
            for c in b.saturating_sub(1)..(b + 2).min(bins) {
                let w = (1.0 - (far[*v as usize] / step - c as f32).abs() / 1.5).max(0.0);
                sum[c] = (sum[c].0 + m.verts[*v as usize] * w, sum[c].1 + w);
            }
        }
        let mut mid: Vec<Vec3> = vec![];
        for (s, w) in &sum { mid.push(if *w > 0.0 { *s / *w } else { *mid.last().unwrap_or(&m.verts[l[0] as usize]) }); }
        for _ in 0..(1.0 / step).ceil() as usize * 4 { let old = mid.clone(); for i in 1..bins.max(1) - 1 { mid[i] = (old[i - 1] + 2.0 * old[i] + old[i + 1]) / 4.0; } }
        // Along a bend the surface is longer than the middle: measured again on the middle line.
        let mut along = vec![0.0f32; bins];
        for i in 1..bins { along[i] = along[i - 1] + mid[i].distance(mid[i - 1]); }
        let count = (along[bins - 1] / step).round() as usize + 1;
        let old = mid;
        let mid: Vec<Vec3> = (0..count).map(|k| {
            let d = k as f32 * step;
            let i = along.partition_point(|a| *a <= d).clamp(1, bins.max(2) - 1);
            if bins < 2 { return old[0]; }
            old[i - 1].lerp(old[i], ((d - along[i - 1]) / (along[i] - along[i - 1]).max(1e-6)).clamp(0.0, 1.0))
        }).collect();
        for v in l { let p = &mut place[*v as usize].1; *p = ((along[*p as usize] / step).round() as u32).min(count as u32 - 1); }
        let bins = count;
        let reach = (1.0 / step).ceil() as usize;
        let dir = |i: usize| (mid[(i + reach).min(bins - 1)] - mid[i.saturating_sub(reach)]).normalize_or(Vec3::Y);
        let mut wide = vec![(0.0f32, 0.0f32); bins];
        for v in l { let b = place[*v as usize].1 as usize; let d = m.verts[*v as usize] - mid[b]; wide[b].0 += (d - dir(b) * d.dot(dir(b))).length(); wide[b].1 += 1.0; }
        out.push((0..bins).map(|i| {
            let (s, c) = wide[i.saturating_sub(2)..(i + 3).min(bins)].iter().fold((0.0, 0.0), |a, w| (a.0 + w.0, a.1 + w.1));
            Station { at: mid[i], dir: dir(i), radius: s / f32::max(c, 1.0) }
        }).collect());
    }
    (out, place)
}
/// Positive numbers in order, as a heap wants them.
fn ordered(d: f32) -> u32 { d.to_bits() }

/// How the wall is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// mm from the middle: the inside, up to here; the wall, between these two. The same for every canal: the tube's own
    /// width depends on the threshold it was drawn with.
    pub inside: f32, pub wall: [f32; 2],
    /// Part of the directions around the canal that must meet a wall.
    pub share: f32,
    /// A wall is brighter than the inside by this part of the cortex's own contrast, at least...
    pub least: f32,
    /// ...and enough for no more than this part of false canals, drawn in the same bone, to be called seen.
    pub lucky: f32,
    /// mm: the wall is looked at over this length at once.
    pub over: f32,
    /// mm: shorter stretches seen are not kept, shorter stretches missed between two seen are.
    pub run: f32, pub gap: f32,
}

/// Where a canal is seen: for each piece, one answer per station.
#[derive(Clone, Debug)]
pub struct Reading { pub lines: Vec<Line>, pub place: Vec<(u32, u32)>, pub seen: Vec<Vec<bool>>, pub step: f32,
    /// Wall found at each station, and what was asked (parts of the cortex's contrast).
    pub walls: Vec<Vec<f32>>, pub asked: f32, grays: (f32, f32) }
impl Reading {
    /// The corner of the surface with this number is where the image shows the canal.
    pub fn sees(&self, corner: usize) -> bool { let (p, s) = self.place[corner]; self.seen[p as usize][s as usize] }
    /// Part of other false canals (turned, at other distances) that would be called seen too.
    pub fn fooled(&self, v: &Volume, r: &Rule, turn: f32, aside: [f32; 3]) -> f32 { False::beside(v, &self.lines, r, self.step, self.grays, turn, aside).fooled(self.asked, r, self.step) }
    /// mm of canal, and mm seen.
    pub fn length(&self) -> (f32, f32) {
        let l = self.seen.iter().map(|s| s.len().saturating_sub(1)).sum::<usize>() as f32 * self.step;
        (l, self.seen.iter().flatten().filter(|s| **s).count() as f32 * self.step.min(l))
    }
}

const AROUND: usize = 36;
const STEP: f32 = 0.2;
/// mm: false canals are drawn this far beside the real one.
const ASIDE: [f32; 3] = [4.0, 5.0, 6.0];

/// Two directions across the canal, the first as upright as possible.
fn across(d: Vec3) -> (Vec3, Vec3) {
    let up = if d.z.abs() > 0.95 { Vec3::NEG_Y } else { Vec3::Z };
    let u = (up - d * up.dot(d)).normalize();
    (u, d.cross(u))
}
fn turned(k: f32, of: usize) -> (f32, f32) { let a = k / of as f32 * std::f32::consts::TAU; (a.cos(), a.sin()) }

/// For each station: gray inside, and the wall's height that `share` of the directions reach.
fn walls(v: &Volume, l: &[Station], r: &Rule, step: f32) -> Vec<(f32, f32)> {
    let far = (r.wall[1] / STEP).round() as usize + 1;
    let gray: Vec<Vec<f32>> = l.iter().map(|s| {
        let (a, b) = across(s.dir);
        (0..AROUND * far).map(|k| { let (x, y) = turned((k / far) as f32, AROUND); v.sample(s.at + (a * x + b * y) * (k % far) as f32 * STEP).unwrap_or(f32::MIN) }).collect()
    }).collect();
    let wide = (r.over / 2.0 / step).round() as usize;
    (0..l.len()).map(|i| {
        // At an end the length stays whole: half of it would be twice as grainy.
        let from = i.saturating_sub(wide).min(l.len().saturating_sub(2 * wide + 1));
        let near = &gray[from..(from + 2 * wide + 1).min(l.len())];
        let mean: Vec<f32> = (0..AROUND * far).map(|k| near.iter().map(|g| g[k]).sum::<f32>() / near.len() as f32).collect();
        let mut inside: Vec<f32> = mean.iter().enumerate().filter(|(k, _)| (k % far) as f32 * STEP <= r.inside + 1e-3).map(|x| *x.1).collect();
        let inside = middle(&mut inside, 0.5);
        let mut high: Vec<f32> = mean.chunks(far).map(|c| c.iter().enumerate().filter(|(k, _)| { let d = *k as f32 * STEP; d >= r.wall[0] - 1e-3 }).map(|x| *x.1).fold(f32::MIN, f32::max) - inside).collect();
        (inside, middle(&mut high, 1.0 - r.share))
    }).collect()
}
/// The value under which this part of a list is.
fn middle(l: &mut [f32], part: f32) -> f32 { if l.is_empty() { return 0.0; } l.sort_unstable_by(f32::total_cmp); l[((l.len() - 1) as f32 * part).round() as usize] }

/// Where the image shows the canal. None: it is not in this image.
pub fn read(v: &Volume, m: &Mesh, r: &Rule, step: f32) -> Option<Reading> {
    let (lines, place) = lines(m, step);
    if lines.iter().flatten().filter(|s| v.sample(s.at).is_some()).count() * 2 < lines.iter().map(Vec::len).sum::<usize>().max(1) { return None; }
    let found: Vec<Vec<(f32, f32)>> = lines.par_iter().map(|l| walls(v, l, r, step)).collect();
    let marrow = middle(&mut found.iter().flatten().map(|f| f.0).collect::<Vec<_>>(), 0.5);
    let mut about: Vec<f32> = lines.par_iter().flatten().flat_map_iter(|s| { let (a, b) = across(s.dir); (0..12 * 20).filter_map(move |k| { let (x, y) = turned((k / 20) as f32, 12); v.sample(s.at + (a * x + b * y) * (k % 20) as f32 * STEP) }) }).collect();
    let contrast = middle(&mut about, 0.97) - marrow;
    if !(contrast > 0.0) { return None; }
    let luck = False::beside(v, &lines, r, step, (marrow, contrast), 0.0, ASIDE);
    let asked = (0..60).map(|k| r.least + k as f32 * 0.01).find(|a| luck.fooled(*a, r, step) <= r.lucky).unwrap_or(1.0);
    let walls: Vec<Vec<f32>> = found.iter().map(|l| l.iter().map(|f| f.1 / contrast).collect()).collect();
    let seen = walls.iter().map(|l| answer(l.iter().copied(), asked, r, step)).collect();
    Some(Reading { lines, place, seen, step, walls, asked, grays: (marrow, contrast) })
}
fn answer(walls: impl Iterator<Item = f32>, asked: f32, r: &Rule, step: f32) -> Vec<bool> {
    let mut s: Vec<bool> = walls.map(|w| w > asked).collect();
    settle(&mut s, false, r.gap / step);
    settle(&mut s, true, r.run / step);
    s
}

/// The canal's own line drawn beside it: the walls found there, and whether that place is marrow, bone all around.
struct False(Vec<Vec<(f32, bool)>>);
impl False {
    fn beside(v: &Volume, lines: &[Line], r: &Rule, step: f32, (marrow, contrast): (f32, f32), turn: f32, aside: [f32; 3]) -> False {
        let bone = |s: &Station| { let (a, b) = across(s.dir); (0..12).filter(|k| { let (x, y) = turned(*k as f32, 12); (1..=30).any(|d| v.sample(s.at + (a * x + b * y) * d as f32 * 0.4).is_some_and(|g| g > marrow + 0.5 * contrast)) }).count() >= 11 };
        False(lines.par_iter().flat_map(|l| (0..12 * aside.len()).into_par_iter().map(move |k| {
            let (x, y) = turned((k / aside.len()) as f32 + turn, 12);
            let l: Line = l.iter().map(|s| { let (a, b) = across(s.dir); Station { at: s.at + (a * x + b * y) * aside[k % aside.len()], ..*s } }).collect();
            walls(v, &l, r, step).into_iter().zip(&l).map(|((g, h), s)| (h / contrast, g < marrow + 0.25 * contrast && bone(s))).collect()
        })).collect())
    }
    fn fooled(&self, asked: f32, r: &Rule, step: f32) -> f32 {
        let (mut all, mut wrong) = (0, 0);
        for l in &self.0 { for (s, x) in answer(l.iter().map(|x| x.0), asked, r, step).iter().zip(l) { if x.1 { all += 1; wrong += *s as usize; } } }
        wrong as f32 / all.max(1) as f32
    }
}

/// Stretches of `value` that are too short take the answer around them.
fn settle(l: &mut [bool], value: bool, least: f32) {
    let mut i = 0;
    while i < l.len() {
        let end = i + l[i..].iter().take_while(|x| **x == l[i]).count();
        // A stretch missed at an end stays missed.
        if l[i] == value && ((end - i) as f32) < least && (value || (i > 0 && end < l.len())) { l[i..end].fill(!value); }
        i = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    /// An arc of a circle of 40 mm, 63 mm long.
    pub fn bend(i: usize) -> DVec3 { let a = i as f64 / 126.0 * std::f64::consts::FRAC_PI_2; DVec3::new(40.0 * a.cos(), 40.0 * a.sin(), 3.0 * a) }

    #[test]
    fn middle_of_a_bent_tube() {
        let path: Vec<DVec3> = (0..=126).map(bend).collect();
        let m = crate::topology::subdivide(&crate::shapes::tube(&path, |_| 1.3, 16), 0.6, |_| true);
        let (l, place) = lines(&m, 0.5);
        assert_eq!((l.len(), place.len()), (1, m.verts.len()));
        let s = &l[0];
        assert!((s.len() as f64 * 0.5 - 63.0).abs() < 1.5, "{}", s.len());
        for s in &s[6..s.len() - 6] {
            let p = s.at.as_dvec3();
            let d = path.windows(2).map(|w| { let t = ((p - w[0]).dot(w[1] - w[0]) / (w[1] - w[0]).length_squared()).clamp(0.0, 1.0); p.distance(w[0].lerp(w[1], t)) }).fold(9.0, f64::min);
            assert!(d < 0.12 && (s.radius - 1.3).abs() < 0.12, "{d} {}", s.radius);
        }
    }

    const RULE: Rule = Rule { inside: 0.7, wall: [0.6, 1.8], share: 0.8, least: 0.08, lucky: 0.05, over: 3.0, run: 5.0, gap: 2.0 };
    /// The same numbers every time, between -1 and 1.
    fn grain(i: usize, j: usize, k: usize, seed: u64) -> f32 {
        let mut h = seed;
        for x in [i, j, k] { h = (h ^ x as u64).wrapping_add(0x9E37_79B9_7F4A_7C15); h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9); h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB); h ^= h >> 31; }
        (h & 0xFFFF) as f32 / 32767.5 - 1.0
    }

    /// Marrow 12 mm wide between two plates, a canal along Y whose wall is only there up to `until`; grains 1.2 mm wide.
    fn image(until: f32, porous: f32, noise: f32, seed: u64) -> Volume {
        let (n, h) = ([80usize, 200, 100], 0.3f32);
        let mut data = vec![0i16; n[0] * n[1] * n[2]];
        for (c, g) in data.iter_mut().enumerate() {
            let (i, j, k) = (c % n[0], c / n[0] % n[1], c / n[0] / n[1]);
            let p = Vec3::new(i as f32, j as f32, k as f32) * h;
            let d = Vec3::new(p.x - 10.0, 0.0, p.z - 14.0).length();
            let bone = p.x < 5.0 || p.x > 18.0 || p.z < 5.0 || p.z > 26.0;
            let wall = p.y < until && (1.2..2.0).contains(&d);
            let inside = p.y < until && d < 1.2;
            *g = (if bone { 1600.0 } else if wall { 600.0 } else if inside { 100.0 } else { 100.0 + porous * grain(i / 4, j / 4, k / 4, seed) } + noise * grain(i, j, k, seed + 99)) as i16;
        }
        Volume::new(data, n, glam::Mat3::from_diagonal(Vec3::splat(h)), Vec3::ZERO)
    }
    fn tube_at(x: f64, z: f64) -> Mesh { crate::topology::subdivide(&crate::shapes::tube(&(0..=50).map(|k| DVec3::new(x, 4.0 + k as f64, z)).collect::<Vec<_>>(), |_| 1.2, 16), 0.6, |_| true) }

    #[test]
    fn seen_where_the_wall_is() {
        // Criteria of essais/canal_lu, written before the code: the limit within 3 mm. Beyond it: nothing in even marrow, and in
        // porous marrow, where chance makes tubes, one mm in ten at most.
        let (mut wrong, mut guessed) = (0, 0);
        for (seed, (porous, noise)) in [(0.0, 60.0), (150.0, 100.0), (300.0, 100.0), (150.0, 100.0), (300.0, 100.0), (300.0, 100.0)].into_iter().enumerate() {
            for until in [20.0f32, 34.0] {
                let r = read(&image(until, porous, noise, seed as u64), &tube_at(10.0, 14.0), &RULE, 0.5).unwrap();
                let l: Vec<(f32, bool)> = r.lines[0].iter().map(|s| s.at.y).zip(r.seen[0].iter().copied()).collect();
                assert!(l.iter().filter(|x| x.0 < until - 3.0).all(|x| x.1), "{porous} {noise} {until}: {}", r.asked);
                guessed += l.iter().filter(|x| x.0 > until + 3.0).count();
                wrong += l.iter().filter(|x| x.0 > until + 3.0 && x.1).count();
            }
            // Even marrow: never fooled.
            assert!(porous > 0.0 || wrong == 0);
            // An invented canal in the same marrow.
            let r = read(&image(54.0, porous, noise, seed as u64), &tube_at(14.5, 20.0), &RULE, 0.5).unwrap();
            guessed += r.seen[0].len();
            wrong += r.seen[0].iter().filter(|x| **x).count();
        }
        assert!(wrong * 10 <= guessed, "{wrong} / {guessed}");
        // Beside the image: no answer rather than a wrong one.
        assert!(read(&image(20.0, 0.0, 0.0, 0), &tube_at(200.0, 14.0), &RULE, 0.5).is_none());
    }

    #[test]
    fn short_stretches_follow_their_neighbours() {
        let l = |s: &str| s.chars().map(|c| c == '#').collect::<Vec<_>>();
        let mut a = l("..####.####..#..");
        settle(&mut a, false, 2.0);
        assert_eq!(a, l("..#########..#.."));
        settle(&mut a, true, 4.0);
        assert_eq!(a, l("..#########....."));
    }
}
