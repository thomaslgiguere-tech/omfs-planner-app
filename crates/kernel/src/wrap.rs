//! A smooth surface around an object, also where the object has a hole or was cut short by the limits of an exam.
//! Seen from a point inside, it is a distance in each direction: it touches what stands out, passes over the hollows,
//! and goes on with the same curvature where there is nothing. It never goes into the object.
use crate::glam::{DVec3, Vec3};
use crate::solid::{Op, Solid, solid};
use crate::{Mesh, Progress, topology};
use rayon::prelude::*;
use std::collections::HashMap;

/// The part of an object's largest size, below its highest point, that tells its shape.
const ENOUGH: f64 = 0.5;

pub struct Rules {
    /// Side kept: the points where `n . p > d`.
    pub limit: Option<(DVec3, f64)>,
    /// mm between the object and the shell, and its own thickness.
    pub gap: f64, pub thickness: f64,
    /// Hollows narrower than about this (mm) are passed over.
    pub smooth: f64,
    /// Large flat faces are where the object was cut: they are passed over too.
    pub over_cuts: bool,
}

/// The object is still looked at this far beyond the limit (mm), so that the edge of the shell follows it.
const BEYOND: f64 = 15.0;
/// What is this far under the smooth surface (mm) no longer pulls on it: the inside seen through a hole.
const DEEP: f64 = 10.0;
/// A flat face is a cut from this area on (mm²), unless most of the object is flat.
const CUT_AREA: f64 = 300.0;
const MOSTLY: f64 = 0.4;
/// Times each edge of the icosahedron is halved: 10 242 directions.
const LEVEL: usize = 5;

/// A cone-beam exam stops on a cylinder, closed above and below by cones, all around one upright axis. Radius at a
/// height: `radius + slope * z`.
#[derive(Clone, Copy, Debug)]
struct Turned { x: f64, y: f64, radius: f64, slope: f64 }
impl Turned {
    /// How far from it a point is, and how well a direction agrees with its own.
    fn off(&self, p: DVec3, n: DVec3) -> (f64, f64) {
        let (dx, dy) = (p.x - self.x, p.y - self.y);
        let r = dx.hypot(dy).max(1e-9);
        let k = (1.0 + self.slope * self.slope).sqrt();
        ((r - self.radius - self.slope * p.z) / k, (n.x * dx / r + n.y * dy / r - n.z * self.slope).abs() / k)
    }
    /// From two places of it and their directions.
    fn through([(p, n), (q, o)]: [(DVec3, DVec3); 2]) -> Option<Turned> {
        let (a, b) = (n.truncate(), o.truncate());
        if a.length() < 0.1 || b.length() < 0.1 || (n.z / a.length() - o.z / b.length()).abs() > 0.3 { return None; }
        let (u, v) = (a.normalize(), b.normalize());
        let turn = u.perp_dot(v);
        if turn.abs() < 0.2 { return None; }
        let t = (q.truncate() - p.truncate()).perp_dot(v) / turn;
        let c = p.truncate() + u * t;
        let slope = -(n.z / a.length() + o.z / b.length()) / 2.0 * if t < 0.0 { 1.0 } else { -1.0 };
        let r = (p.truncate().distance(c) - slope * p.z + q.truncate().distance(c) - slope * q.z) / 2.0;
        (slope.abs() < 12.0 && p.truncate().distance(c) < 400.0).then_some(Turned { x: c.x, y: c.y, radius: r, slope })
    }
    /// Closer to the points it nearly goes through, from those within `far` mm down to those within 0.2.
    fn better(mut self, l: &[(DVec3, DVec3)], far: f64) -> Turned {
        for round in 0..16 {
            let near = far * (0.2 / far).powf(round as f64 / 15.0);
            let mut a = [[0.0f64; 5]; 4];
            for (p, n) in l {
                let (e, along) = self.off(*p, *n);
                if e.abs() > near || along < 0.85 { continue; }
                let (dx, dy) = (p.x - self.x, p.y - self.y);
                let r = dx.hypot(dy).max(1e-9);
                let row = [dx / r, dy / r, 1.0, p.z];
                let e = r - self.radius - self.slope * p.z;
                for i in 0..4 { for j in 0..4 { a[i][j] += row[i] * row[j]; } a[i][4] += row[i] * e; }
            }
            for i in 0..4 {
                let k = (i..4).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
                a.swap(i, k);
                if a[i][i].abs() < 1e-9 { return self; }
                for r in 0..4 { if r != i { let f = a[r][i] / a[i][i]; for c in 0..5 { a[r][c] -= f * a[i][c]; } } }
            }
            let d: Vec<f64> = (0..4).map(|i| a[i][4] / a[i][i]).collect();
            (self.x, self.y, self.radius, self.slope) = (self.x + d[0], self.y + d[1], self.radius + d[2], self.slope + d[3]);
        }
        self
    }
}
/// mm, how closely the surface of an exam's limit is one of these.
const ON_WALL: f64 = 0.35;
/// A wall is at least this large (mm²) and this long from top to bottom, or from its rim inwards (mm): a rounded skull is not straight that far.
const WALL_AREA: f64 = 1200.0;
const WALL_LONG: f64 = 30.0;

/// The walls of a cone-beam exam in a surface, beside `known`.
fn walls(m: &Mesh, known: &[bool]) -> Vec<Turned> {
    let normals = m.normals();
    let place = |t: u32| { let c = m.corners(t); let n: Vec3 = m.tris[t as usize].iter().map(|i| normals[*i as usize].normalize_or_zero()).sum(); (((c[0] + c[1] + c[2]) / 3.0).as_dvec3(), n.as_dvec3().normalize_or_zero()) };
    // The same places each time, spread by area.
    let mut dice = 0x2545_f491_4f6c_dd1du64;
    let mut roll = move || { dice ^= dice << 13; dice ^= dice >> 7; dice ^= dice << 17; dice };
    let mut sum = 0.0;
    let grown: Vec<f64> = (0..m.tris.len()).map(|t| { if !known[t] { sum += m.cross(t as u32).length() as f64 / 2.0; } sum }).collect();
    if sum < WALL_AREA { return vec![]; }
    const PLACES: usize = 6000;
    let mut left: Vec<(DVec3, DVec3)> = (0..PLACES).map(|_| { let a = roll() as f64 / u64::MAX as f64 * sum; place(grown.partition_point(|g| *g < a).min(m.tris.len() - 1) as u32) }).collect();
    let each = sum / PLACES as f64;
    let mut out = vec![];
    for _ in 0..4 {
        if left.len() < 100 { break; }
        let tries: Vec<[usize; 2]> = (0..6000).map(|_| [roll() as usize % left.len(), roll() as usize % left.len()]).collect();
        let count = |w: &Turned, near: f64| left.iter().filter(|(p, n)| { let (e, a) = w.off(*p, *n); e.abs() < near && a > 0.9 }).count();
        let mut best: Vec<(usize, Turned)> = tries.par_iter().filter_map(|k| Turned::through(k.map(|i| left[i]))).map(|w| (count(&w, 1.0), w)).collect();
        best.sort_by(|a, b| b.0.cmp(&a.0));
        let fit = |w: Turned| {
            // A round surface only brushes against a cone: a little further from it there is much more of it. A wall lies on it everywhere.
            let near = count(&w, ON_WALL);
            if (near as f64) * each < WALL_AREA || (near as f64) < 0.75 * count(&w, 3.0 * ON_WALL) as f64 { return None; }
            // How far it goes along its straight lines.
            let mut on: Vec<f64> = left.iter().filter(|(p, n)| { let (e, a) = w.off(*p, *n); e.abs() < ON_WALL && a > 0.9 }).map(|(p, _)| ((p.x - w.x).hypot(p.y - w.y) * w.slope + p.z) / (1.0 + w.slope * w.slope).sqrt()).collect();
            on.sort_by(f64::total_cmp);
            (on[on.len() * 19 / 20] - on[on.len() / 20] > WALL_LONG).then_some((near, w))
        };
        let Some((_, w)) = best.par_iter().take(1500).flat_map_iter(|b| [3.0, 1.0].map(|far| b.1.better(&left, far))).filter_map(fit).max_by_key(|b| b.0) else { break };
        left.retain(|(p, n)| { let (e, a) = w.off(*p, *n); e.abs() > 2.0 * ON_WALL || a < 0.9 });
        out.push(w);
    }
    out
}

/// Triangles where an exam stopped: large flat faces, and the cylinder and cones of a cone-beam exam. Not the object's own surface.
pub fn cuts(m: &Mesh) -> Vec<bool> {
    let flat = flats(m);
    let walls = walls(m, &flat);
    if walls.is_empty() { return flat; }
    let normals = m.normals();
    let cut: Vec<bool> = (0..m.tris.len()).into_par_iter().map(|t| flat[t] || {
        let c = m.corners(t as u32);
        let p = ((c[0] + c[1] + c[2]) / 3.0).as_dvec3();
        let n = m.tris[t].iter().map(|i| normals[*i as usize].normalize_or_zero()).sum::<Vec3>().as_dvec3().normalize_or_zero();
        let face = m.cross(t as u32).as_dvec3().normalize_or_zero();
        walls.iter().any(|w| {
            let (e, a) = w.off(p, n);
            // Along its rim the smoothed direction leans over: the triangle's own counts too.
            let a = a.max(w.off(p, face).1);
            // The point of a cone has no direction, and an exam leaves a small button there.
            let point = w.slope.abs() > 1.0 && (p.x - w.x).hypot(p.y - w.y) < 6.0 && e.abs() < 3.0;
            point || e.abs() < 2.0 * ON_WALL && a > 0.85
        })
    }).collect();
    let area: f64 = (0..m.tris.len()).filter(|t| cut[*t]).map(|t| m.cross(t as u32).length() as f64 / 2.0).sum();
    // A plain cylinder or cone is not an exam: all of it would go.
    if area > m.area() * 0.85 { flat } else { cut }
}
fn flats(m: &Mesh) -> Vec<bool> {
    let key = |t: u32| -> Option<([i32; 3], i64)> {
        let n = m.cross(t).as_dvec3().try_normalize()?;
        let d = n.dot(m.corners(t)[0].as_dvec3());
        Some(((n * 200.0).round().as_ivec3().to_array(), (d * 10.0).round() as i64))
    };
    let keys: Vec<_> = (0..m.tris.len() as u32).into_par_iter().map(key).collect();
    let mut area: HashMap<([i32; 3], i64), f64> = HashMap::new();
    for (t, k) in keys.iter().enumerate() { if let Some(k) = k { *area.entry(*k).or_default() += m.cross(t as u32).length() as f64 / 2.0; } }
    area.retain(|_, a| *a > CUT_AREA);
    if area.values().sum::<f64>() > m.area() * MOSTLY { return vec![false; m.tris.len()]; }
    keys.iter().map(|k| k.is_some_and(|k| area.contains_key(&k))).collect()
}

/// Directions all around, evenly spread, and the neighbours of each.
fn directions(level: usize) -> (Mesh, topology::Lists) {
    let g = (1.0 + 5f32.sqrt()) / 2.0;
    let v = [(-1.0, g, 0.0), (1.0, g, 0.0), (-1.0, -g, 0.0), (1.0, -g, 0.0), (0.0, -1.0, g), (0.0, 1.0, g), (0.0, -1.0, -g), (0.0, 1.0, -g), (g, 0.0, -1.0), (g, 0.0, 1.0), (-g, 0.0, -1.0), (-g, 0.0, 1.0)].map(|p| Vec3::from(p).normalize());
    let t = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    let (mut v, mut t) = (v.to_vec(), t.to_vec());
    for _ in 0..level {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut half = |a: u32, b: u32, v: &mut Vec<Vec3>| *mid.entry((a.min(b), a.max(b))).or_insert_with(|| { v.push(((v[a as usize] + v[b as usize]) / 2.0).normalize()); v.len() as u32 - 1 });
        t = t.iter().flat_map(|[a, b, c]: &[u32; 3]| { let (x, y, z) = (half(*a, *b, &mut v), half(*b, *c, &mut v), half(*c, *a, &mut v)); [[*a, x, z], [x, *b, y], [z, y, *c], [x, y, z]] }).collect();
    }
    let l = topology::neighbours(v.len(), &t);
    (Mesh::new(v, t), l)
}

/// The ellipsoid nearest to some points: centre and half axes.
fn ellipsoid(p: &[DVec3]) -> (DVec3, DVec3) {
    let (lo, hi) = p.iter().fold((DVec3::MAX, DVec3::MIN), |b, q| (b.0.min(*q), b.1.max(*q)));
    let (mid, half) = ((lo + hi) / 2.0, ((hi - lo) / 2.0).max(DVec3::splat(1.0)));
    // `same`: one curvature for all three axes. In coordinates where the box is a unit cube, or keeps its shape.
    let fit = |same: bool| -> Option<(DVec3, DVec3)> {
        let unit = if same { DVec3::splat(half.max_element()) } else { half };
        let n = if same { 4 } else { 6 };
        let mut a = [[0.0f64; 7]; 6];
        for q in p {
            let q = (*q - mid) / unit;
            let s = q * q;
            let row: Vec<f64> = if same { vec![s.x + s.y + s.z, q.x, q.y, q.z] } else { vec![s.x, s.y, s.z, q.x, q.y, q.z] };
            for i in 0..n { for j in 0..n { a[i][j] += row[i] * row[j]; } a[i][6] += row[i]; }
        }
        // A little of a round shape, for the directions the points say nothing about.
        for i in 0..n { a[i][i] += 1e-6 * p.len() as f64; }
        for i in 0..n {
            let k = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
            a.swap(i, k);
            if a[i][i].abs() < 1e-12 { return None; }
            for r in 0..n { if r != i { let f = a[r][i] / a[i][i]; for c in 0..7 { a[r][c] -= f * a[i][c]; } } }
        }
        let x: Vec<f64> = (0..n).map(|i| a[i][6] / a[i][i]).collect();
        let (s, l) = if same { (DVec3::splat(x[0]), DVec3::new(x[1], x[2], x[3])) } else { (DVec3::new(x[0], x[1], x[2]), DVec3::new(x[3], x[4], x[5])) };
        if s.min_element() <= 1e-6 { return None; }
        let c = -l / (2.0 * s);
        let r = ((DVec3::ONE + s * c * c).dot(DVec3::ONE) - 2.0).max(1e-6); // 1 + sum(s c²)
        let axes = DVec3::new((r / s.x).sqrt(), (r / s.y).sqrt(), (r / s.z).sqrt()) * unit;
        let c = mid + c * unit;
        // Believed only when it looks like the points: inside their box or nearly, and neither tiny nor huge.
        let fair = ((c - mid) / half).abs().max_element() < 1.2 && (axes / half).max_element() < 2.5 && (axes / half).min_element() > 0.6;
        fair.then_some((c, axes))
    };
    fit(false).or_else(|| fit(true)).unwrap_or((mid, half * 1.2))
}

/// Least bending, held by `aim` where `hold` is not zero. `f`: where to start from, then the result.
fn relax(around: &topology::Lists, hold: &[f64], aim: &[f64], stiff: f64, f: &mut [f64], times: usize) {
    let n = f.len();
    // The mean of the neighbours less the value itself; the same matrix transposed.
    let lap = |x: &[f64]| -> Vec<f64> { (0..n).into_par_iter().with_min_len(1024).map(|i| { let l = around.of(i as u32); l.iter().map(|j| x[*j as usize]).sum::<f64>() / l.len() as f64 - x[i] }).collect() };
    let back = |x: &[f64]| -> Vec<f64> { (0..n).into_par_iter().with_min_len(1024).map(|i| around.of(i as u32).iter().map(|j| x[*j as usize] / around.of(*j).len() as f64).sum::<f64>() - x[i]).collect() };
    let apply = |x: &[f64]| -> Vec<f64> { let l = back(&lap(x)); (0..n).map(|i| hold[i] * x[i] + stiff * l[i]).collect() };
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let ease: Vec<f64> = (0..n).map(|i| 1.0 / (hold[i] + stiff * 1.17)).collect();
    let ax = apply(f);
    let mut r: Vec<f64> = (0..n).map(|i| hold[i] * aim[i] - ax[i]).collect();
    let mut z: Vec<f64> = r.iter().zip(&ease).map(|(r, e)| r * e).collect();
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let start = rz;
    for _ in 0..times {
        if rz <= start * 1e-10 || rz < 1e-20 { break; }
        let q = apply(&p);
        let a = rz / dot(&p, &q);
        for i in 0..n { f[i] += a * p[i]; r[i] -= a * q[i]; z[i] = r[i] * ease[i]; }
        let next = dot(&r, &z);
        let b = next / rz;
        rz = next;
        for i in 0..n { p[i] = z[i] + b * p[i]; }
    }
}

/// The shell, open at the limit.
pub fn around(m: &Mesh, r: &Rules, progress: &Progress) -> Result<Mesh, String> {
    if m.is_empty() { return Err("Cet objet est vide".into()); }
    let cut = if r.over_cuts { cuts(m) } else { vec![false; m.tris.len()] };
    // What lies below the line tells the shape too, more so when little is left above it: the shell there is cut off anyway.
    let beyond = r.limit.map_or(0.0, |(n, d)| {
        let high = m.verts.iter().map(|v| n.dot(v.as_dvec3())).fold(f64::MIN, f64::max);
        BEYOND.max(((m.max - m.min).max_element() as f64 * ENOUGH) - (high - d))
    });
    let seen = |p: DVec3| r.limit.is_none_or(|(n, d)| n.dot(p) > d - beyond);
    // The points that stand out the most.
    let mut real = vec![false; m.verts.len()];
    for (t, c) in m.tris.iter().zip(&cut) { if !c { for i in t { real[*i as usize] = true; } } }
    let out: Vec<DVec3> = m.verts.iter().zip(&real).filter(|(v, k)| **k && seen(v.as_dvec3())).map(|(v, _)| v.as_dvec3()).collect();
    let above = |p: &DVec3| r.limit.is_none_or(|(n, d)| n.dot(*p) > d);
    if out.iter().filter(|p| above(p)).count() < 50 { return Err("Il n'y a presque rien de ce côté de la ligne : cliquez « Autre côté » ou retracez-la".into()); }
    let coarse = directions(4).0;
    let tips = |p: &[DVec3], c: DVec3, a: DVec3| -> Vec<DVec3> { coarse.verts.par_iter().map(|n| { let n = n.as_dvec3() / a; *p.iter().max_by(|x, y| (**x - c).dot(n).total_cmp(&(**y - c).dot(n))).unwrap() }).collect() };
    let few: Vec<DVec3> = out.iter().step_by((out.len() / 30_000).max(1)).copied().collect();
    let (c, axes) = ellipsoid(&tips(&few, DVec3::ZERO, DVec3::ONE));
    progress.set(0.1);
    progress.check()?;

    let (ball, near) = directions(LEVEL);
    let size = (axes.x * axes.y * axes.z).cbrt();
    // The outermost surface met in each direction, as a part of the ellipsoid.
    m.bvh();
    let met: Vec<Option<f64>> = ball.verts.par_iter().map(|d| {
        let way = axes * d.as_dvec3();
        let long = way.length();
        let dir = (way / long).as_vec3();
        let far = m.crossings(c.as_vec3(), dir).into_iter().rev().find(|(t, k)| *t > 0.0 && !cut[*k as usize] && m.cross(*k).dot(dir) > 0.0)?.0 as f64;
        seen(c + way / long * far).then_some(far / long)
    }).collect();
    let found: Vec<DVec3> = ball.verts.iter().zip(&met).filter_map(|(d, t)| t.map(|t| d.as_dvec3() * t)).chain(few.iter().map(|p| (*p - c) / axes)).collect();
    if met.iter().flatten().count() < ball.verts.len() / 20 { return Err("Cet objet ne s'enveloppe pas d'un seul tenant : essayez sur une partie plus ronde".into()); }
    // Where to start: stretched over everything, like a skin of rubber.
    let high: Vec<f64> = coarse.verts.par_iter().map(|n| found.iter().map(|p| p.dot(n.as_dvec3())).fold(0.0, f64::max)).collect();
    let tight: Vec<f64> = ball.verts.par_iter().map(|d| coarse.verts.iter().zip(&high).filter_map(|(n, h)| { let k = n.dot(*d) as f64; (k > 0.1).then(|| h / k) }).fold(f64::MAX, f64::min)).collect();
    progress.set(0.3);
    progress.check()?;

    let space = (4.0 * std::f64::consts::PI / ball.verts.len() as f64 * 1.155).sqrt() * size;
    let stiff = 16.0 * (r.smooth.max(1.0) / 4.0 / space).powi(4);
    let aim: Vec<f64> = met.iter().map(|t| t.unwrap_or(0.0)).collect();
    let mut f = tight.clone();
    const ROUNDS: usize = 8;
    for k in 0..ROUNDS {
        let hold: Vec<f64> = met.iter().zip(&f).map(|(t, f)| t.map_or(1e-9, |t| { let under = (f - t) * size; if under < 0.0 { 30.0 } else { 1.0 / (1.0 + (under / DEEP).powi(4)) } })).collect();
        relax(&near, &hold, &aim, stiff, &mut f, if k == 0 { 3000 } else { 800 });
        progress.set(0.3 + 0.5 * (k + 1) as f32 / ROUNDS as f32);
        progress.check()?;
    }
    // Nothing may stick out, not even between two directions: raised there, gently around.
    ball.bvh();
    let need: Vec<([u32; 3], f64)> = m.verts.par_iter().filter(|v| seen(v.as_dvec3())).filter_map(|v| {
        let p = (v.as_dvec3() - c) / axes;
        let long = p.length();
        let (_, t) = ball.hit(Vec3::ZERO, (p / long).as_vec3())?;
        let k = ball.tris[t as usize];
        let w = crate::mesh::barycentric((p / long).as_vec3() * ball.corners(t)[0].dot(ball.face_normal(t)) / (p / long).as_vec3().dot(ball.face_normal(t)), ball.corners(t));
        let over = long - (0..3).map(|i| w[i] as f64 * f[k[i] as usize]).sum::<f64>();
        (over > 0.0).then_some((k, over))
    }).collect();
    let mut least = vec![0.0f64; f.len()];
    for (k, over) in need { for i in k { least[i as usize] = least[i as usize].max(over); } }
    let mut lift = least.clone();
    for _ in 0..3 { lift = (0..f.len()).map(|i| near.of(i as u32).iter().map(|j| lift[*j as usize]).fold(lift[i], f64::max)).collect(); }
    for _ in 0..4 { lift = (0..f.len()).map(|i| { let l = near.of(i as u32); (lift[i] + l.iter().map(|j| lift[*j as usize]).sum::<f64>()) / (l.len() + 1) as f64 }).collect(); }
    for i in 0..f.len() { f[i] += lift[i].max(least[i]); }

    // Moved out by the gap, then by the thickness, measured across the surface.
    let place = |f: &[f64]| Mesh::new(ball.verts.iter().zip(f).map(|(d, f)| (c + axes * d.as_dvec3() * *f).as_vec3()).collect(), ball.tris.clone());
    let base = place(&f);
    let lean: Vec<f64> = ball.verts.iter().zip(base.normals()).map(|(d, n)| { let way = axes * d.as_dvec3(); 1.0 / (way.normalize().dot(n.as_dvec3().normalize()).max(0.35) * way.length()) }).collect();
    let moved = |by: f64| place(&f.iter().zip(&lean).map(|(f, l)| f + by * l).collect::<Vec<_>>());
    let whole = |m: &Mesh| solid(m, &crate::glam::DAffine3::IDENTITY);
    let mut s: Solid = whole(&moved(r.gap + r.thickness.max(0.2)))?.apply(Op::Difference, &whole(&moved(r.gap))?)?;
    if let Some((n, d)) = r.limit { s = s.half(n, d); }
    progress.set(1.0);
    Ok(s.finish()?.mesh)
}

/// Triangles of a shell that lie on nothing measured: `most` mm or more away from the object's own surface.
pub fn invented(shell: &Mesh, m: &Mesh, most: f64) -> Vec<bool> {
    let cut = cuts(m);
    m.bvh();
    let far: Vec<bool> = shell.verts.par_iter().map(|v| m.nearest_where(*v, most as f32, |t| !cut[t as usize]).is_none()).collect();
    shell.tris.iter().map(|t| t.iter().filter(|i| far[**i as usize]).count() > 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use crate::repair::open_edges;

    const RULES: Rules = Rules { limit: Some((DVec3::Z, 0.0)), gap: 1.0, thickness: 3.0, smooth: 30.0, over_cuts: true };
    /// An egg like a skull: 75 x 95 x 80 mm, off centre.
    fn egg() -> Mesh { let b = shapes::sphere(Vec3::ZERO, 1.0, 60); Mesh::new(b.verts.iter().map(|v| *v * Vec3::new(75.0, 95.0, 80.0) + Vec3::new(4.0, -6.0, 0.0)).collect(), b.tris) }
    fn egg_radius(v: &Vec3) -> f64 { ((v.as_dvec3() - DVec3::new(4.0, -6.0, 0.0)) / DVec3::new(75.0, 95.0, 80.0)).length() }

    #[test]
    fn a_cap_where_the_exam_stopped() {
        // Cut flat at the top and at the back, as an exam does, once closed by the cut, once left open.
        let s = solid(&egg(), &crate::glam::DAffine3::IDENTITY).unwrap().half(DVec3::NEG_Z, -55.0).half(DVec3::NEG_Y, -70.0);
        let closed = s.finish().unwrap().mesh;
        let flat = cuts(&closed);
        assert!(flat.iter().any(|c| *c));
        let open = closed.part(|t| !flat[t as usize]).0;
        for m in [&closed, &open] {
            let t = std::time::Instant::now();
            let cap = around(m, &RULES, &Progress::default()).unwrap();
            println!("enveloppe : {} ms", t.elapsed().as_millis());
            assert!(open_edges(&cap.tris).is_empty() && topology::components(cap.verts.len(), &cap.tris).1 == 1 && cap.min.z > -1e-3);
            // The same egg goes on where nothing was measured: within 3 mm at 25 mm past the cut.
            assert!((cap.max.z - 84.0).abs() < 3.0, "{}", cap.max.z);
            let r: Vec<f64> = cap.verts.iter().map(egg_radius).collect();
            assert!(r.iter().all(|r| (1.0..1.09).contains(r)), "{:?}", r.iter().fold((9.0f64, 0.0f64), |a, r| (a.0.min(*r), a.1.max(*r))));
            // Clear of the object everywhere, by the gap where it lies on it.
            m.normals();
            let near = cap.verts.iter().map(|v| m.nearest(*v).distance).fold(f32::MAX, f32::min);
            assert!((0.7..1.1).contains(&near), "{near}");
            let new = invented(&cap, m, 1.0 + 3.0 + 3.0);
            for (t, n) in new.iter().enumerate() { let p = cap.corners(t as u32)[0]; if p.z < 45.0 && p.y < 60.0 { assert!(!n, "{p}"); } if p.z > 75.0 { assert!(*n, "{p}"); } }
        }
    }

    #[test]
    fn a_high_line_changes_little() {
        let m = solid(&egg(), &crate::glam::DAffine3::IDENTITY).unwrap().half(DVec3::NEG_Z, -55.0).half(DVec3::NEG_Y, -70.0).finish().unwrap().mesh;
        for at in [0.0, 15.0, 30.0] {
            let cap = around(&m, &Rules { limit: Some((DVec3::Z, at)), ..RULES }, &Progress::default()).unwrap();
            assert!((cap.max.z - 84.0).abs() < 4.0, "{at} {}", cap.max.z);
        }
    }

    #[test]
    fn the_walls_of_a_cone_beam_exam() {
        // The egg seen by a round exam: a cylinder of 75 mm, a cone above it.
        let id = crate::glam::DAffine3::IDENTITY;
        let field = Mesh::joined([&shapes::cone(DVec3::new(0.0, -30.0, -120.0), DVec3::new(0.0, -30.0, 45.0), 75.0, 75.0, 256), &shapes::cone(DVec3::new(0.0, -30.0, 45.0), DVec3::new(0.0, -30.0, 66.0), 75.0, 0.01, 256)]);
        let field = crate::solid::united(&field).unwrap();
        let m = solid(&egg(), &id).unwrap().apply(Op::Intersection, &field).unwrap().finish().unwrap().mesh;
        let m = topology::subdivide(&m, 3.0, |_| true);
        let cut = cuts(&m);
        for t in 0..m.tris.len() {
            let p = m.corners(t as u32).iter().sum::<Vec3>() / 3.0;
            let real = (egg_radius(&p) - 1.0).abs() < 2e-3;
            // Where the egg itself comes within a millimetre of the wall, either answer is right.
            let q = p - Vec3::new(0.0, -30.0, 0.0);
            let beside = (q.truncate().length() - 75.0).abs() < 1.0 || ((q.truncate().length() - 75.0) * 21.0 + (p.z - 45.0) * 75.0).abs() < 77.9;
            // A splinter without area has no direction.
            if m.cross(t as u32).length() < 0.02 { continue; }
            assert!(cut[t] != real || real && beside, "{p} {real} {}", egg_radius(&p));
        }
        let cap = around(&m, &RULES, &Progress::default()).unwrap();
        assert!((cap.max.z - 84.0).abs() < 4.0, "{}", cap.max.z);
        // Nothing of the kind on a whole egg.
        assert!(!cuts(&topology::subdivide(&egg(), 4.0, |_| true)).iter().any(|c| *c));
    }

    #[test]
    fn hollows_are_followed_or_passed_over() {
        // A bowl 40 mm wide and 6 mm deep on one side.
        let bite = shapes::sphere(Vec3::new(4.0 + 75.0 + 26.0, -6.0, 35.0), 40.0, 40);
        let id = crate::glam::DAffine3::IDENTITY;
        let m = solid(&egg(), &id).unwrap().apply(Op::Difference, &solid(&bite, &id).unwrap()).unwrap().finish().unwrap().mesh;
        let at = |smooth: f64| { let cap = around(&m, &Rules { smooth, ..RULES }, &Progress::default()).unwrap(); cap.hit(Vec3::new(4.0, -6.0, 35.0), Vec3::X).unwrap().0 };
        let (tight, loose) = (at(8.0), at(120.0));
        println!("creux : {tight} {loose}");
        assert!(loose > tight + 2.0, "{tight} {loose}");
    }

    #[test]
    fn a_line_beside_the_object_is_refused() { assert!(around(&egg(), &Rules { limit: Some((DVec3::Z, 200.0)), ..RULES }, &Progress::default()).is_err()); }
}
