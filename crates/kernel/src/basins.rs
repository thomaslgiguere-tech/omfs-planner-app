//! One solid shared between the bodies it is made of, where it is narrowest: the teeth of an arch, touching each other.
//! Nothing is added or removed; each voxel goes to one body.
use crate::iso::Map;
use glam::DVec3;
use rayon::prelude::*;

/// Lines of a box along an axis: (first voxel, step, length).
fn lines(size: [usize; 3], a: usize) -> (Vec<usize>, usize, usize) {
    let steps = [1, size[0], size[0] * size[1]];
    let (u, v) = ((a + 1) % 3, (a + 2) % 3);
    ((0..size[u] * size[v]).map(|r| (r % size[u]) * steps[u] + (r / size[u]) * steps[v]).collect(), steps[a], size[a])
}
fn along(d: &mut [f32], size: [usize; 3], a: usize, f: impl Fn(&[f32]) -> Vec<f32> + Sync) {
    let (starts, step, n) = lines(size, a);
    let old: &[f32] = d;
    let new: Vec<Vec<f32>> = starts.par_iter().map(|s| f(&(0..n).map(|i| old[s + i * step]).collect::<Vec<_>>())).collect();
    for (s, l) in starts.iter().zip(new) { for (i, x) in l.into_iter().enumerate() { d[s + i * step] = x; } }
}

/// Distance (mm) of each voxel inside to the nearest one outside; the border of the box is outside.
fn depth(inside: &[bool], size: [usize; 3], step: DVec3) -> Vec<f32> {
    let mut d: Vec<f32> = inside.iter().map(|i| if *i { f32::MAX } else { 0.0 }).collect();
    for a in 0..3 {
        let w = step[a] as f32;
        // Lowest of the parabolas standing on the line (Felzenszwalb and Huttenlocher).
        along(&mut d, size, a, |l| {
            let n = l.len() as isize;
            let f = |q: isize| if q < 0 || q >= n { 0.0 } else { l[q as usize] };
            let mut hull: Vec<(isize, f32)> = vec![(-1, f32::NEG_INFINITY)];
            for q in 0..=n {
                if f(q) == f32::MAX { continue; }
                let from = loop {
                    let (p, start) = *hull.last().unwrap();
                    let x = ((f(q) - f(p)) / (w * w) + (q * q - p * p) as f32) / (2 * (q - p)) as f32;
                    if x > start { break x; }
                    hull.pop();
                };
                hull.push((q, from));
            }
            let mut k = 0;
            (0..n).map(|q| { while k + 1 < hull.len() && hull[k + 1].1 < q as f32 { k += 1; } let (p, _) = hull[k]; let x = (q - p) as f32 * w; x * x + f(p) }).collect()
        });
    }
    d.par_iter_mut().for_each(|x| *x = x.sqrt());
    d
}

fn blurred(d: &mut [f32], size: [usize; 3], step: DVec3, sigma: f64) {
    for a in 0..3 {
        let s = sigma / step[a];
        let r = (3.0 * s).ceil() as isize;
        let w: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * s * s)).exp() as f32).collect();
        let sum: f32 = w.iter().sum();
        along(d, size, a, |l| (0..l.len() as isize).map(|i| (-r..=r).map(|o| l.get((i + o) as usize).unwrap_or(&0.0) * w[(o + r) as usize]).sum::<f32>() / sum).collect());
    }
}

fn root(up: &mut [u32], mut x: u32) -> u32 { while up[x as usize] != x { up[x as usize] = up[up[x as usize] as usize]; x = up[x as usize]; } x }

/// The bodies of what is above `level`, in no order. Two hills of depth are two bodies when the pass between them is at
/// least `rise` mm lower than the smaller one. `step`: mm between voxels. Bodies under `least` mm³ are left out.
/// Each comes with its own values, those of the void around it, and nothing of its neighbours.
pub fn split(map: &Map, level: f32, step: DVec3, rise: f32, blur: f64, least: f64) -> Vec<Map> {
    let size = map.size;
    let inside: Vec<bool> = map.data.iter().map(|v| *v as f32 > level).collect();
    let mut d = depth(&inside, size, step);
    blurred(&mut d, size, step, blur);
    let mut order: Vec<u32> = (0..inside.len() as u32).filter(|c| inside[*c as usize]).collect();
    // The index settles equal depths: always the same answer.
    order.par_sort_unstable_by(|a, b| d[*b as usize].total_cmp(&d[*a as usize]).then(a.cmp(b)));
    let [w, h, l] = size;
    let near = |c: usize| {
        let (i, j, k) = (c % w, c / w % h, c / w / h);
        [(i > 0).then(|| c - 1), (i + 1 < w).then(|| c + 1), (j > 0).then(|| c - w), (j + 1 < h).then(|| c + w), (k > 0).then(|| c - w * h), (k + 1 < l).then(|| c + w * h)].into_iter().flatten()
    };
    // From the deepest voxel outward: each joins its deepest neighbour's body, or starts one.
    const NONE: u32 = u32::MAX;
    let mut of = vec![NONE; inside.len()];
    let (mut up, mut peak): (Vec<u32>, Vec<f32>) = (vec![], vec![]);
    for c in order {
        let c = c as usize;
        let best = near(c).filter(|x| of[*x] != NONE).max_by(|a, b| d[*a].total_cmp(&d[*b]));
        let Some(best) = best else { of[c] = up.len() as u32; up.push(of[c]); peak.push(d[c]); continue };
        of[c] = of[best];
        for x in near(c) {
            if of[x] == NONE { continue; }
            let (a, b) = (root(&mut up, of[c]), root(&mut up, of[x]));
            let (high, low) = if peak[a as usize] >= peak[b as usize] { (a, b) } else { (b, a) };
            if a != b && peak[low as usize] - d[c] < rise { up[low as usize] = high; }
        }
    }
    for x in &mut of { if *x != NONE { *x = root(&mut up, *x); } }
    let mut found: Vec<(usize, [usize; 3], [usize; 3])> = vec![(0, [usize::MAX; 3], [0; 3]); up.len()];
    for (c, o) in of.iter().enumerate() {
        if *o == NONE { continue; }
        let (f, p) = (&mut found[*o as usize], [c % w, c / w % h, c / w / h]);
        f.0 += 1;
        for a in 0..3 { f.1[a] = f.1[a].min(p[a]); f.2[a] = f.2[a].max(p[a]); }
    }
    let voxel = step.x * step.y * step.z;
    let of = &of;
    found.par_iter().enumerate().filter(|(_, f)| f.0 as f64 * voxel >= least).map(|(b, f)| {
        let lo = f.1.map(|x| x.saturating_sub(1));
        let n: [usize; 3] = std::array::from_fn(|a| (f.2[a] + 1).min(size[a] - 1) - lo[a] + 1);
        let data = (0..n.iter().product::<usize>()).map(|q| {
            let c = q % n[0] + lo[0] + w * (q / n[0] % n[1] + lo[1] + h * (q / n[0] / n[1] + lo[2]));
            if of[c] == b as u32 || of[c] == NONE { map.data[c] } else { 0 }
        }).collect();
        Map { low: std::array::from_fn(|a| lo[a] + map.low[a]), size: n, data }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_exact() {
        // Against every voxel outside, on a grid with three different steps.
        let (size, step) = ([14, 11, 9], DVec3::new(0.3, 0.5, 0.7));
        let mut s = 7u32;
        let inside: Vec<bool> = (0..14 * 11 * 9).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; !s.is_multiple_of(9) }).collect();
        let at = |i: isize, j: isize, k: isize| DVec3::new(i as f64, j as f64, k as f64) * step;
        let d = depth(&inside, size, step);
        for (c, d) in d.iter().enumerate() {
            let p = at((c % 14) as isize, (c / 14 % 11) as isize, (c / 154) as isize);
            let mut want = if inside[c] { f64::MAX } else { 0.0 };
            for k in -1..=9isize { for j in -1..=11isize { for i in -1..=14isize {
                let border = i < 0 || j < 0 || k < 0 || i == 14 || j == 11 || k == 9;
                if border || !inside[(i + 14 * (j + 11 * k)) as usize] { want = want.min(at(i, j, k).distance(p)); }
            } } }
            assert!((*d as f64 - want).abs() < 1e-4, "{c}: {d} {want}");
        }
    }

    #[test]
    fn touching_balls_are_shared() {
        // Three balls in a row, each overlapping the next; the last one has two hills hardly apart.
        let balls = [([12.0, 15.0, 15.0], 9.0), ([28.0, 15.0, 15.0], 9.0), ([44.0, 15.0, 15.0], 9.0), ([47.0, 15.0, 15.0], 9.0)];
        let m = Map::of([60, 30, 30], |c| {
            let p = DVec3::new((c % 60) as f64, (c / 60 % 30) as f64, (c / 1800) as f64);
            balls.iter().map(|(b, r)| ((r - p.distance(DVec3::from(*b))) * 100.0 + 127.5).clamp(0.0, 255.0) as u8).max().unwrap()
        });
        let mut l = split(&m, 127.5, DVec3::splat(0.4), 0.5, 0.3, 5.0);
        l.sort_by_key(|m| m.low[0]);
        assert_eq!(l.len(), 3);
        let count = |m: &Map| m.data.iter().filter(|v| **v > 127).count();
        // Every voxel to one body, and the border at the narrowest place.
        assert_eq!(l.iter().map(count).sum::<usize>(), count(&m));
        assert!(l[1].low[0].abs_diff(19) <= 1 && l[2].low[0].abs_diff(35) <= 1, "{:?} {:?}", l[1].low, l[2].low);
        assert_eq!(split(&m, 127.5, DVec3::splat(0.4), 9.0, 0.3, 5.0).len(), 1);
        assert!(split(&Map::empty(), 127.5, DVec3::ONE, 0.5, 0.3, 5.0).is_empty());
    }
}
