//! Skin and pharynx straight from the gray values of a CBCT: air on one side of a threshold, tissue on the other. The
//! rest is knowing which air is which: around the head, in the nose, sinuses and mouth, or in the pharynx.
use crate::iso;
use crate::volume::Volume;
use crate::{Mesh, Progress};
use glam::{DMat3, DVec3, Vec3};
use rayon::prelude::*;

#[derive(Clone, Copy)]
pub struct Rules {
    /// mm between two samples: the skin does not need the image's own.
    pub step: f64,
    /// mm: air narrower than twice this does not lead inside (nostrils, lips, ears).
    pub plug: f64,
    /// mm the skin still goes into such an opening, and fully into any right-angled fold.
    pub fold: f64,
    /// mm: half the thickness under which something around the head is not the patient (chin rest, strap).
    pub sheet: f64,
    /// mm: cracks of the skin narrower than twice this are closed over.
    pub crack: f64,
    /// mm: the pharynx stops where the air is narrower than twice this (choanae, fauces); past it, by `reach`.
    pub neck: f64,
    pub reach: f64,
    /// mm: under and above the field of view, holes narrower than this do not count as its limit.
    pub floor: f64,
    /// mm from the middle of the head, and mm³, for a piece of the pharynx.
    pub middle: f64,
    pub least: f64,
    pub smooth_skin: usize,
    pub smooth_airway: usize,
    pub factor: f32,
}

pub struct Tissue { pub level: f64, pub skin: Mesh, pub airway: Mesh }

/// Halfway between the air and the soft tissue of this very image: a CBCT is not calibrated.
pub fn level(v: &Volume) -> Option<f64> {
    let mut s: Vec<i16> = v.data.iter().step_by((v.data.len() / 2_000_000).max(1)).copied().collect();
    s.sort_unstable();
    let (lo, hi) = (*s.first()? as f64, s[(s.len() - 1) * 99 / 100] as f64);
    if hi - lo < 1.0 { return None; }
    let mut t = (lo + hi) / 2.0;
    for _ in 0..50 {
        let n = s.partition_point(|g| *g as f64 <= t);
        if n == 0 || n == s.len() { return None; }
        let next = (s[n / 2] as f64 + s[(n + s.len()) / 2] as f64) / 2.0;
        if (next - t).abs() < 0.5 { break; }
        t = next;
    }
    Some(t)
}

type Size = [usize; 3];

/// Distance, in samples, to the nearest marked one (0 on it).
fn distance(marked: &[bool], [w, h, l]: Size) -> Vec<f32> {
    // Lower envelope of parabolas, one axis after the other.
    fn line(f: &[f32], out: &mut [f32], v: &mut Vec<usize>, z: &mut Vec<f32>) {
        v.clear();
        z.clear();
        for q in 0..f.len() {
            if !f[q].is_finite() { continue; }
            let mut s = f32::NEG_INFINITY;
            while let Some(&p) = v.last() {
                s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2 * (q - p)) as f32;
                if s > *z.last().unwrap() { break; }
                v.pop();
                z.pop();
                s = f32::NEG_INFINITY;
            }
            v.push(q);
            z.push(s);
        }
        if v.is_empty() { out.fill(f32::INFINITY); return; }
        let mut k = 0;
        for (q, o) in out.iter_mut().enumerate() {
            while k + 1 < v.len() && z[k + 1] < q as f32 { k += 1; }
            let d = q as f32 - v[k] as f32;
            *o = d * d + f[v[k]];
        }
    }
    let mut d: Vec<f32> = vec![0.0; w * h * l];
    d.par_chunks_mut(w * h).enumerate().for_each(|(k, plane)| {
        let (mut v, mut z) = (vec![], vec![]);
        for j in 0..h {
            let row: Vec<f32> = marked[w * (j + h * k)..][..w].iter().map(|m| if *m { 0.0 } else { f32::INFINITY }).collect();
            line(&row, &mut plane[w * j..][..w], &mut v, &mut z);
        }
        let (mut from, mut to) = (vec![0.0; h], vec![0.0; h]);
        for i in 0..w {
            for j in 0..h { from[j] = plane[i + w * j]; }
            line(&from, &mut to, &mut v, &mut z);
            for j in 0..h { plane[i + w * j] = to[j]; }
        }
    });
    let columns: Vec<Vec<f32>> = (0..h).into_par_iter().map(|j| {
        let (mut out, mut from) = (vec![0.0; w * l], vec![0.0; l]);
        let (mut v, mut z) = (vec![], vec![]);
        for i in 0..w {
            for k in 0..l { from[k] = d[i + w * (j + h * k)]; }
            line(&from, &mut out[i * l..][..l], &mut v, &mut z);
        }
        out
    }).collect();
    d.par_chunks_mut(w * h).enumerate().for_each(|(k, plane)| for j in 0..h { for i in 0..w { plane[i + w * j] = columns[j][i * l + k].sqrt(); } });
    d
}

fn near(c: usize, [w, h, l]: Size) -> impl Iterator<Item = usize> {
    let (i, j, k) = (c % w, c / w % h, c / w / h);
    [(i > 0).then(|| c - 1), (i + 1 < w).then(|| c + 1), (j > 0).then(|| c - w), (j + 1 < h).then(|| c + w), (k > 0).then(|| c - w * h), (k + 1 < l).then(|| c + w * h)].into_iter().flatten()
}
/// The pieces of what is marked: one number each from 1 (0: not marked), and their sizes.
fn pieces(marked: &[bool], size: Size) -> (Vec<u32>, Vec<usize>) {
    let (mut out, mut sizes, mut todo) = (vec![0u32; marked.len()], vec![0], vec![]);
    for s in 0..marked.len() {
        if !marked[s] || out[s] != 0 { continue; }
        let n = sizes.len() as u32;
        out[s] = n;
        todo.push(s);
        let mut count = 0;
        while let Some(c) = todo.pop() { count += 1; for x in near(c, size) { if marked[x] && out[x] == 0 { out[x] = n; todo.push(x); } } }
        sizes.push(count);
    }
    (out, sizes)
}
fn largest(marked: &mut [bool], size: Size) {
    let (l, n) = pieces(marked, size);
    let best = (1..n.len()).max_by_key(|i| n[*i]).unwrap_or(0) as u32;
    marked.par_iter_mut().zip(&l).for_each(|(m, l)| *m = *l != 0 && *l == best);
}

/// Height of the first tissue of each column from below (or from above), without its peaks narrower than `reach`.
fn limit(air: &[bool], [w, h, l]: Size, up: bool, reach: usize) -> Vec<usize> {
    let mut f: Vec<usize> = (0..w * h).into_par_iter().map(|c| (0..l).find(|k| !air[c + w * h * if up { *k } else { l - 1 - *k }]).unwrap_or(l)).collect();
    for lowest in [true, false] {
        let best = |a: usize, b: usize| if lowest { a.min(b) } else { a.max(b) };
        let span = |x: usize, n: usize| x.saturating_sub(reach)..(x + reach + 1).min(n);
        let g: Vec<usize> = (0..w * h).into_par_iter().map(|c| span(c % w, w).map(|i| f[i + c / w * w]).reduce(best).unwrap()).collect();
        f = (0..w * h).into_par_iter().map(|c| span(c / w, h).map(|j| g[c % w + j * w]).reduce(best).unwrap()).collect();
    }
    f
}

/// `at`: the threshold; none: found in the image.
pub fn find(v: &Volume, at: Option<f64>, r: &Rules, p: &Progress) -> Result<Tissue, String> {
    p.say("Air et tissus");
    let t = at.or_else(|| level(v)).ok_or("Ni air ni tissus dans cette image")? as f32;
    // On a grid of its own, along the patient's axes, whatever those of the image.
    let (lo, hi) = v.corners().iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), c| (a.min(*c), b.max(*c)));
    let step = (r.step as f32).max(((hi - lo).element_product() / 60e6).cbrt());
    let size: Size = (((hi - lo) / step).ceil().as_uvec3() + 1).to_array().map(|x| x as usize);
    let [w, h, l] = size;
    let origin = (lo + hi) / 2.0 - Vec3::from(size.map(|s| (s - 1) as f32)) * step / 2.0;
    let air_value = *v.data.par_iter().min().unwrap() as f32;
    let g: Vec<f32> = (0..w * h * l).into_par_iter().map(|c| {
        let q = origin + Vec3::new((c % w) as f32, (c / w % h) as f32, (c / w / h) as f32) * step;
        (0..8).map(|b| v.sample(q + (Vec3::new((b & 1) as f32, (b >> 1 & 1) as f32, (b >> 2) as f32) - 0.5) * step / 2.0).unwrap_or(air_value)).sum::<f32>() / 8.0
    }).collect();
    let mm = |x: f64| x as f32 / step;
    let air: Vec<bool> = g.par_iter().map(|g| *g <= t).collect();
    if air.iter().all(|a| *a) || !air.iter().any(|a| *a) { return Err("Ce seuil ne sépare pas l'air des tissus".into()); }
    p.check()?;
    p.set(0.15);

    p.say("Peau");
    let solid: Vec<bool> = air.par_iter().map(|a| !a).collect();
    let room = distance(&solid, size);
    let side = |c: usize| { let (i, j) = (c % w, c / w % h); i == 0 || j == 0 || i + 1 == w || j + 1 == h };
    // The field of view ends in a cone: the pharynx opens under it, not into the air around the head.
    let reach = mm(r.floor / 2.0).round() as usize;
    let (floor, roof, first) = (limit(&air, size, true, reach), limit(&air, size, false, reach), limit(&air, size, true, 0));
    let past = |c: usize| { let (q, k) = (c % (w * h), c / w / h); k < floor[q] || l - 1 - k < roof[q] };
    // Where a passage opens in that limit, the air around the head stops: it goes on beside it.
    let door = |c: usize| { let (q, k) = (c % (w * h), c / w / h); let f = floor[q]; first[q] > f + 1 && k + 1 >= f && (k as f32) < f as f32 + mm(r.plug) };
    p.check()?;
    let (pc, n) = pieces(&(0..g.len()).into_par_iter().map(|c| room[c] > mm(r.plug) && !door(c)).collect::<Vec<_>>(), size);
    let mut around = vec![false; n.len()];
    for c in 0..pc.len() { if side(c) { around[pc[c] as usize] = true; } }
    around[0] = false;
    let core = distance(&pc.par_iter().map(|q| around[*q as usize]).collect::<Vec<_>>(), size);
    // The passage above such a door, down to it: the air around does not reach into it.
    let mut way = vec![false; g.len()];
    for q in 0..w * h {
        let top = floor[q] + mm(r.plug).ceil() as usize;
        if first[q] <= floor[q] + 1 || top >= l || !(top..(top + 2).min(l)).any(|k| { let n = pc[q + w * h * k]; n != 0 && !around[n as usize] }) { continue; }
        for k in floor[q]..top { way[q + w * h * k] = true; }
    }
    let way = distance(&way, size);
    let rim = distance(&(0..g.len()).into_par_iter().map(|c| air[c] && side(c)).collect::<Vec<_>>(), size);
    let mut body: Vec<bool> = (0..g.len()).into_par_iter().map(|c| !(air[c] && (core[c] <= mm(r.plug + r.fold) && way[c] > mm(r.plug) + 1.0 || rim[c] <= mm(r.fold) || past(c)))).collect();
    drop((core, rim, way, pc));
    p.check()?;
    p.set(0.4);
    let outside = distance(&body.par_iter().map(|b| !b).collect::<Vec<_>>(), size);
    let thick = distance(&outside.par_iter().map(|d| *d > mm(r.sheet)).collect::<Vec<_>>(), size);
    body.par_iter_mut().zip(&thick).for_each(|(b, d)| *b &= *d <= mm(r.sheet) + 1.0);
    drop((outside, thick));
    // Cracks (streaks of the metal, edge of a plugged nostril) are closed over.
    let skin = distance(&body, size);
    let open = distance(&skin.par_iter().map(|d| *d > mm(r.crack)).collect::<Vec<_>>(), size);
    body.par_iter_mut().zip(&open).for_each(|(b, d)| *b |= *d > mm(r.crack) + 0.5);
    drop((skin, open));
    largest(&mut body, size);
    if !body.iter().any(|b| *b) { return Err("Aucune peau à ce seuil".into()); }
    p.check()?;
    p.set(0.6);
    // Where the outside does not follow the gray values (plugged nostril), it passes midway between two samples.
    const FAR: f32 = 300.0;
    let dirs = DMat3::from_diagonal(DVec3::splat(step as f64));
    let index = |i: usize, j: usize, k: usize| i + w * (j + h * k);
    let skin = iso::surface(size, |i, j, k| { let c = index(i, j, k); if body[c] { if air[c] { t + FAR } else { g[c].min(t + 3.0 * FAR) } } else if air[c] { g[c] } else { t - FAR } }, t, dirs, origin.as_dvec3());
    let (skin, _) = iso::cleaned(&skin, r.least, true);
    let skin = crate::topology::smooth(&skin, r.factor, r.smooth_skin, |_| 1.0);
    p.check()?;
    p.set(0.8);

    p.say("Voies aériennes");
    let inner: Vec<bool> = (0..g.len()).into_par_iter().map(|c| air[c] && body[c] && !past(c)).collect();
    let mine = pharynx(&inner, &room, size, step, r);
    let airway = if mine.iter().any(|m| *m) {
        let m = iso::surface(size, |i, j, k| { let c = index(i, j, k); if mine[c] { -g[c] } else if air[c] { -t - FAR } else { -g[c].min(t + 3.0 * FAR) } }, -t, dirs, origin.as_dvec3());
        crate::topology::smooth(&iso::cleaned(&m, r.least, true).0, r.factor, r.smooth_airway, |_| 1.0)
    } else { Mesh::new(vec![], vec![]) };
    p.set(1.0);
    Ok(Tissue { level: t as f64, skin, airway })
}

/// The tall air passage in the middle, at the back. The nose and the mouth meet it through a narrower place, the sinuses
/// not at all; one that is itself narrowed is followed past the narrow place.
fn pharynx(inner: &[bool], room: &[f32], size: Size, step: f32, r: &Rules) -> Vec<bool> {
    let [w, h, _] = size;
    let mm = |x: f64| x as f32 / step;
    let (pc, n) = pieces(&(0..inner.len()).into_par_iter().map(|c| inner[c] && room[c] > mm(r.neck)).collect::<Vec<_>>(), size);
    // Of each: lowest and highest sample, middle.
    let mut boxes = vec![([usize::MAX, 0], [0f64; 2]); n.len()];
    for (c, q) in pc.iter().enumerate() {
        if *q == 0 { continue; }
        let b = &mut boxes[*q as usize];
        let k = c / w / h;
        b.0 = [b.0[0].min(k), b.0[1].max(k)];
        b.1[0] += (c % w) as f64;
        b.1[1] += (c / w % h) as f64;
    }
    let s = step as f64;
    let about = |q: usize| (boxes[q].1[0] / n[q] as f64 * s, boxes[q].1[1] / n[q] as f64 * s);
    let tall = |q: usize| (boxes[q].0[1] - boxes[q].0[0] + 1) as f64 * s;
    let central = |q: usize| (about(q).0 - (w - 1) as f64 * s / 2.0).abs() <= r.middle;
    let big: Vec<usize> = (1..n.len()).filter(|q| n[*q] as f64 * s.powi(3) >= r.least && central(*q)).collect();
    let score = |q: &usize| tall(*q) + about(*q).1;
    let Some(main) = big.iter().copied().max_by(|a, b| score(a).total_cmp(&score(b))) else { return vec![false; inner.len()] };
    // Each sample of air goes to the piece it is closest to through the air; which pieces touch.
    let mut to = pc.clone();
    let mut now: Vec<usize> = (0..pc.len()).filter(|c| pc[*c] != 0).collect();
    let mut touch = std::collections::HashSet::new();
    while !now.is_empty() {
        let mut next = vec![];
        for c in now { for x in near(c, size) {
            if !inner[x] { continue; }
            if to[x] == 0 { to[x] = to[c]; next.push(x); } else if to[x] != to[c] { touch.insert((to[x].min(to[c]) as usize, to[x].max(to[c]) as usize)); }
        } }
        now = next;
    }
    let mut mine = vec![main];
    loop {
        let more = big.iter().copied().find(|q| !mine.contains(q) && mine.iter().any(|m| {
            // Above or below, not in front.
            let (a, b) = (boxes[*m].0, boxes[*q].0);
            let shared = (a[1].min(b[1]) as f64 + 1.0 - a[0].max(b[0]) as f64) * s;
            touch.contains(&((*q).min(*m), (*q).max(*m))) && shared < tall(*q) / 2.0 && about(*q).1 > about(main).1 - r.middle
        }));
        match more { Some(q) => mine.push(q), None => break }
    }
    let core = distance(&pc.par_iter().map(|q| *q != 0 && mine.contains(&(*q as usize))).collect::<Vec<_>>(), size);
    // Between two of them, the narrow place whole.
    let joined = mine.len() > 1;
    let ends: Vec<[usize; 2]> = mine.iter().map(|q| boxes[*q].0).collect();
    let between = |k: usize| joined && !ends.iter().any(|e| k >= e[0] && k <= e[1]) && ends.iter().any(|e| e[1] < k) && ends.iter().any(|e| e[0] > k);
    let mut out: Vec<bool> = (0..inner.len()).into_par_iter().map(|c| inner[c] && mine.contains(&(to[c] as usize)) && (core[c] <= mm(r.neck + r.reach) || between(c / w / h))).collect();
    largest(&mut out, size);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat3;

    pub const RULES: Rules = Rules { step: 0.6, plug: 5.0, fold: 2.5, sheet: 1.5, crack: 1.5, neck: 2.5, reach: 1.2, floor: 45.0, middle: 18.0, least: 1000.0, smooth_skin: 10, smooth_airway: 4, factor: 0.25 };

    #[test]
    fn distances_are_exact() {
        let size = [17, 12, 9];
        let on = [3 + 17 * (4 + 12 * 2), 15 + 17 * (10 + 12 * 8), 0];
        let mut m = vec![false; 17 * 12 * 9];
        for c in on { m[c] = true; }
        let at = |c: usize| Vec3::new((c % 17) as f32, (c / 17 % 12) as f32, (c / 17 / 12) as f32);
        for (c, d) in distance(&m, size).iter().enumerate() { let want = on.iter().map(|o| at(*o).distance(at(c))).fold(f32::MAX, f32::min); assert!((d - want).abs() < 1e-3, "{c} {d} {want}"); }
        assert!(distance(&[false; 8], [2; 3]).iter().all(|d| d.is_infinite()));
    }

    fn tube(p: DVec3, a: DVec3, b: DVec3, r: f64) -> f64 { let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0); r - p.distance(a.lerp(b, t)) }

    /// A round head cut by the bottom of the image: nostril, nose, mouth and a pharynx open below; a thin strap in front.
    /// `tight`: the pharynx narrows to that radius halfway.
    fn head(tight: f64) -> (Volume, f64) {
        let (n, s) = (240usize, 0.5f64);
        let c = DVec3::new(60.0, 60.0, 50.0);
        let waist = |z: f64| 8.0 - (8.0 - tight) * (1.0 - ((z - 32.0) / 6.0).abs()).max(0.0);
        let at = |p: DVec3| {
            let around = 45.0 - p.distance(c);
            // Round ends would add to the volume: cut flat at 75 mm.
            let throat = (waist(p.z) - (p.truncate() - glam::DVec2::new(60.0, 75.0)).length()).min(75.0 - p.z);
            let nose = tube(p, DVec3::new(60.0, 28.0, 66.0), DVec3::new(60.0, 60.0, 66.0), 7.0);
            let choana = tube(p, DVec3::new(60.0, 60.0, 66.0), DVec3::new(60.0, 75.0, 66.0), 1.5);
            let nostril = tube(p, DVec3::new(60.0, 10.0, 66.0), DVec3::new(60.0, 30.0, 66.0), 2.0);
            let mouth = tube(p, DVec3::new(60.0, 35.0, 45.0), DVec3::new(60.0, 52.0, 45.0), 9.0);
            let fauces = tube(p, DVec3::new(60.0, 50.0, 45.0), DVec3::new(60.0, 75.0, 45.0), 1.5);
            let strap = (0.5 - (p.distance(c) - 57.0).abs()).min(40.0 - p.y);
            let inside = around.min(-[throat, nose, choana, nostril, mouth, fauces].into_iter().fold(f64::MIN, f64::max)).max(strap);
            (-1000.0 + 1050.0 * (inside / s + 0.5).clamp(0.0, 1.0)) as i16
        };
        let data = (0..n * n * n).into_par_iter().map(|q| at(DVec3::new((q % n) as f64, (q / n % n) as f64, (q / n / n) as f64) * s)).collect();
        // The pharynx from the bottom of the ball (above the bottom of the image) to its flat top.
        let area = |z: f64| std::f64::consts::PI * waist(z).powi(2);
        let low = c.z - (45.0f64.powi(2) - 15.0f64.powi(2)).sqrt();
        let volume = (0..7500).map(|k| k as f64 / 100.0).filter(|z| *z >= low).map(|z| area(z) * 0.01).sum();
        (Volume::new(data, [n; 3], Mat3::from_diagonal(Vec3::splat(s as f32)), Vec3::ZERO), volume)
    }

    #[test]
    fn a_head_has_its_skin_and_its_pharynx() {
        for tight in [8.0, 1.8] {
            let (v, want) = head(tight);
            let f = find(&v, None, &RULES, &Progress::default()).unwrap();
            assert!((f.level + 475.0).abs() < 5.0, "{}", f.level);
            let ball = 4.0 / 3.0 * std::f64::consts::PI * 45f64.powi(3);
            assert!(crate::repair::is_closed(&f.skin.tris) && crate::repair::is_closed(&f.airway.tris));
            assert_eq!([&f.skin, &f.airway].map(|m| crate::topology::components(m.verts.len(), &m.tris).1), [1, 1]);
            let mut off: Vec<f32> = f.skin.verts.iter().filter(|p| p.distance(Vec3::new(60.0, 15.0, 66.0)) > 12.0 && p.truncate().distance(glam::Vec2::new(60.0, 75.0)) > 14.0).map(|p| (p.distance(Vec3::new(60.0, 60.0, 50.0)) - 45.0).abs()).collect();
            off.sort_by(f32::total_cmp);
            println!("tight {tight}: skin {:.4} edge {:.3}  airway {:.4}", f.skin.volume() / ball, off[off.len() * 95 / 100], f.airway.volume() / want);
            assert!((f.skin.volume() / ball - 1.0).abs() < 0.01 && off[off.len() * 95 / 100] < 0.1);
            assert!((f.airway.volume() / want - 1.0).abs() < 0.03);
        }
    }
}
