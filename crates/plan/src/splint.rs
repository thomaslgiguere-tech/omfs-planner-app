//! Splints and caps. A closed slab follows the arch, as wide as the crowns plus a margin; its two faces are pushed along
//! the insertion axis onto the teeth, so undercuts are filled and the splint goes on and off. Holes where the teeth meet.
use crate::case::{Case, Id, Object, Role, Shape};
use crate::params::*;
use crate::parts::{self, Step};
use crate::{choices, condyle, record};
use kernel::glam::{DAffine3, DVec2, DVec3, Vec3, dvec2};
use kernel::{Mesh, Progress};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

choices! { pub enum Kind { Intermediate = "Intermédiaire", Final = "Finale", Cap = "Chape" } }

record! { /// How far the splint covers the teeth there: a point of an arch (its own coordinates).
    pub struct Cover { pub upper: bool = true, pub on: Id = 0, pub at: DVec3 = DVec3::ZERO } }
record! {
    pub struct Info {
        pub length: f64 = 0.0, pub width_min: f64 = 0.0, pub width_max: f64 = 0.0, pub imprint: bool = false,
        pub contact: f64 = 0.0, pub thinnest: f64 = 0.0,
    }
}
record! {
    /// What the relief for the opening did.
    pub struct Relief {
        pub margin: f64 = 0.0, pub last: f64 = 0.0, pub area: f64 = 0.0, pub thin_area: f64 = 0.0, pub deepest: f64 = 0.0, pub stuck: f64 = 0.0,
        pub thinnest: Option<f64> = None,
        /// The splint it was made from, hidden; and the shape given here: changed by hand since, the copy is its own start.
        pub from: Id = 0, pub shape: Shape = Shape::default(),
    }
}
record! { pub struct Made { pub id: Id = 0, pub kind: Kind = Kind::Final, pub blank: bool = true, pub key: String = String::new(), pub info: Info = Info::default(), pub relief: Option<Relief> = None } }
record! {
    pub struct Splints {
        pub kind: Kind = Kind::Final,
        /// None: the arches of the occlusion.
        pub upper: Option<Id> = None,
        pub lower: Option<Id> = None,
        pub cap: Option<Id> = None,
        pub cover: Vec<Cover> = vec![],
        /// The cap's line, clicked on the cusps.
        pub curve: Vec<DVec3> = vec![],
        pub buccal: f64 = SPLINT_BUCCAL_CLEARANCE,
        pub lingual: f64 = SPLINT_LINGUAL_CLEARANCE,
        pub cap_buccal: f64 = SPLINT_BUCCAL_MARGIN,
        pub cap_lingual: f64 = SPLINT_LINGUAL_MARGIN,
        /// The cap: thickness away from the teeth, and how far it goes down on them.
        pub depth: f64 = SPLINT_DEPTH,
        pub cap_depth: f64 = SPLINT_CAP_DEPTH,
        pub outline: f64 = SPLINT_OUTLINE_SMOOTH,
        pub resolution: f64 = SPLINT_RESOLUTION,
        pub round: f64 = SPLINT_SPLINT_EDGE_ROUND,
        pub cap_round: f64 = SPLINT_EDGE_ROUND,
        pub imprint: bool = false,
        pub clearance: f64 = SPLINT_CLEARANCE,
        pub wire: f64 = SPLINT_WIRE_HOLE_DIAMETER,
        pub relief: f64 = RELIEF_MARGIN,
        pub show_relief: bool = true,
        pub made: Vec<Made> = vec![],
    }
}
impl Splints { pub fn shapes(&self) -> Vec<&Shape> { self.made.iter().filter_map(|m| m.relief.as_ref()).map(|r| &r.shape).collect() } }

/// Rays start this far from the slab.
const REACH: f64 = 15.0;
/// A step of the blank wide enough to be printed finer than needed: more points than this is refused.
const MOST: usize = 4_000_000;

// --- The arches

/// Every object an arch is made of: a cut arch stands for all its pieces.
pub fn pieces_of(case: &Case, id: Id) -> Vec<&Object> {
    let o = &case.occlusion;
    if o.bony.iter().any(|b| b.teeth == Some(id)) { return o.bony.iter().filter_map(|b| case.at(b.teeth)).collect(); }
    if o.split() && (o.upper == Some(id) || o.segments.iter().any(|s| s.id == id)) { return o.segments.iter().filter_map(|s| case.get(s.id)).collect(); }
    case.get(id).into_iter().collect()
}
pub fn arch(case: &Case, upper: bool) -> Option<&Object> {
    let (s, o) = (&case.splint, &case.occlusion);
    case.at(if upper { s.upper } else { s.lower }).or_else(|| case.at(if upper { o.upper } else { o.lower }))
}
pub fn pieces(case: &Case, upper: bool) -> Vec<&Object> { arch(case, upper).map_or(vec![], |o| pieces_of(case, o.id)) }
pub fn cap_pieces(case: &Case) -> Vec<&Object> { case.at(case.splint.cap).map_or(vec![], |o| pieces_of(case, o.id)) }
pub fn arches(case: &Case) -> Vec<&Object> {
    if case.splint.kind == Kind::Cap { return cap_pieces(case); }
    pieces(case, true).into_iter().chain(pieces(case, false)).collect()
}
/// CBCT teeth without the impression's crowns: less precise, said in the panel.
pub fn is_cbct(case: &Case, o: &Object) -> bool { o.role == Role::Teeth && !case.fused.iter().any(|f| f.teeth == o.id || o.of == Some(f.teeth)) }

fn thinnest(l: &[&Object]) -> (DVec3, DVec3) {
    let p: Vec<DVec3> = l.iter().flat_map(|o| crate::occlusion::some(&o.mesh, 20_000 / l.len()).map(|v| o.world(v))).collect();
    let (c, n) = kernel::fit::plane(&p);
    (n, c)
}
/// The occlusal axis of one arch pointed at its teeth: away from the open border of a scan, or from a model's flat base.
fn towards_teeth(o: &Object, axis: DVec3) -> DVec3 {
    let h = |v: u32| o.world(o.mesh.verts[v as usize]).dot(axis);
    let border = kernel::repair::open_edges(&o.mesh.tris);
    let ahead = if border.is_empty() {
        let a = o.pose.inverse().transform_vector3(axis).normalize().as_vec3();
        let flat = |s: f32| (0..o.mesh.tris.len() as u32).map(|t| { let c = o.mesh.cross(t); let l = c.length(); if c.dot(a) * s > 0.999 * l { l as f64 } else { 0.0 } }).sum::<f64>();
        flat(-1.0) > flat(1.0)
    } else {
        let rim = border.iter().map(|e| h(e.0)).sum::<f64>() / border.len() as f64;
        rim < (0..o.mesh.verts.len() as u32).map(h).sum::<f64>() / o.mesh.verts.len() as f64
    };
    if ahead { axis } else { -axis }
}
/// The insertion axis: the clinical frame's up, else the patient's with CBCT teeth, else found from the arches.
pub fn up(case: &Case) -> DVec3 {
    if case.frame.is_some() { return case.axes()[2]; }
    let l = arches(case);
    if l.is_empty() || l.iter().any(|o| o.role == Role::Teeth) { return DVec3::Z; }
    if case.splint.kind == Kind::Cap { return towards_teeth(l.iter().max_by_key(|o| o.mesh.verts.len()).unwrap(), thinnest(&l).0); }
    let (u, d) = (pieces(case, true), pieces(case, false));
    if u.is_empty() || d.is_empty() { return DVec3::Z; }
    let ((a, high), (b, low)) = (thinnest(&u), thinnest(&d));
    let n = (a + b * a.dot(b).signum()).normalize_or(DVec3::Z);
    if n.dot(high - low) < 0.0 { -n } else { n }
}

// --- Small tools on curves

/// Value at x of a broken line; held past the ends.
fn read(x: f64, at: &[f64], v: &[f64]) -> f64 {
    let i = at.partition_point(|a| *a <= x);
    if i == 0 { return v[0]; }
    if i == at.len() { return v[i - 1]; }
    let k = (x - at[i - 1]) / (at[i] - at[i - 1]).max(1e-300);
    v[i - 1] + (v[i] - v[i - 1]) * k
}
fn even(from: f64, to: f64, n: usize) -> Vec<f64> { (0..n).map(|k| from + (to - from) * k as f64 / (n - 1) as f64).collect() }
/// Smoothing by a bell of `sigma` samples, the ends held.
fn bell(v: &[f64], sigma: f64) -> Vec<f64> {
    if sigma < 0.5 || v.len() < 3 { return v.to_vec(); }
    let half = (3.0 * sigma) as i64;
    let w: Vec<f64> = (-half..=half).map(|k| (-0.5 * (k as f64 / sigma).powi(2)).exp()).collect();
    let sum: f64 = w.iter().sum();
    (0..v.len() as i64).map(|i| (-half..=half).map(|k| w[(k + half) as usize] * v[(i + k).clamp(0, v.len() as i64 - 1) as usize]).sum::<f64>() / sum).collect()
}
/// Highest value around, then the mean of those: covers every tooth, without corners.
fn cover(v: &[f64], window: usize) -> Vec<f64> {
    let half = (window / 2).max(1) as i64;
    let around = |v: &[f64], f: &dyn Fn(&[f64]) -> f64| -> Vec<f64> {
        (0..v.len() as i64).map(|i| f(&(-half..=half).map(|k| v[(i + k).clamp(0, v.len() as i64 - 1) as usize]).collect::<Vec<_>>())).collect()
    };
    let most = around(v, &|l| l.iter().copied().fold(f64::MIN, f64::max));
    around(&most, &|l| l.iter().sum::<f64>() / l.len() as f64)
}
/// Where nothing was measured, between the neighbours.
fn fill(v: &[f64]) -> Option<Vec<f64>> {
    let known: Vec<(f64, f64)> = v.iter().enumerate().filter(|x| x.1.is_finite()).map(|(i, x)| (i as f64, *x)).collect();
    if known.is_empty() { return None; }
    let (at, k): (Vec<f64>, Vec<f64>) = known.into_iter().unzip();
    Some((0..v.len()).map(|i| read(i as f64, &at, &k)).collect())
}
fn lengths<T: Copy>(l: &[T], d: impl Fn(T, T) -> f64) -> Vec<f64> { let mut s = vec![0.0]; for w in l.windows(2) { s.push(s[s.len() - 1] + d(w[0], w[1])); } s }
fn walk(l: &[DVec2], at: &[f64], where_: &[f64]) -> Vec<DVec2> {
    let (x, y): (Vec<f64>, Vec<f64>) = l.iter().map(|p| (p.x, p.y)).unzip();
    where_.iter().map(|s| dvec2(read(*s, at, &x), read(*s, at, &y))).collect()
}
fn resample(l: &[DVec2], step: f64) -> Vec<DVec2> {
    let s = lengths(l, |a, b| a.distance(b));
    let end = s[s.len() - 1];
    walk(l, &s, &even(0.0, end, ((end / step).round() as usize + 1).max(3)))
}
fn slopes(l: &[DVec2]) -> Vec<DVec2> { let n = l.len(); (0..n).map(|i| (l[(i + 1).min(n - 1)] - l[i.max(1) - 1]).normalize_or_zero()).collect() }
fn closest(l: &[DVec2], p: DVec2) -> usize { let mut b = (0, f64::MAX); for (i, q) in l.iter().enumerate() { let d = q.distance_squared(p); if d < b.1 { b = (i, d); } } b.0 }
/// (first, last) place along the line reached by the points.
fn span(l: &[DVec2], arc: &[f64], dir: &[DVec2], p: &[DVec2]) -> (f64, f64) {
    p.par_iter().map(|p| { let i = closest(l, *p); let s = arc[i] + (*p - l[i]).dot(dir[i]); (s, s) }).reduce(|| (f64::MAX, f64::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The slab's middle line: one station every step, with the direction towards the cheek and the depth above and below.
#[derive(Clone, Debug)]
pub struct Line { pub at: Vec<DVec3>, pub along: Vec<DVec3>, pub out: Vec<DVec3>, pub length: f64, pub above: Vec<f64>, pub below: Vec<f64>, pub up: DVec3 }

/// The line seen from above, moved to the middle of the crowns, then stopped flush with the last tooth of the shorter
/// arch; it always goes past the last coverage point, never past the teeth.
fn centred(mut l: Vec<DVec2>, flat: &[DVec2], tips: &[Vec<DVec2>], must: &[DVec2], step: f64) -> Vec<DVec2> {
    l = resample(&l, step);
    for _ in 0..3 {
        let n: Vec<DVec2> = slopes(&l).iter().map(|t| t.perp()).collect();
        let near: Vec<(usize, f64)> = flat.par_iter().map(|p| { let i = closest(&l, *p); (i, (*p - l[i]).dot(n[i])) }).collect();
        let mut wide = vec![(f64::MAX, f64::MIN); l.len()];
        for (i, d) in near { let w = &mut wide[i]; *w = (w.0.min(d), w.1.max(d)); }
        let shift = fill(&wide.iter().map(|w| if w.0 <= w.1 { (w.0 + w.1) / 2.0 } else { f64::NAN }).collect::<Vec<_>>()).unwrap_or(vec![0.0; l.len()]);
        let shift = bell(&shift, 3.0);
        l = resample(&l.iter().zip(&n).zip(&shift).map(|((p, n), s)| *p + *n * *s).collect::<Vec<_>>(), step);
    }
    let n = l.len();
    let (first, last) = ((l[0] - l[1]).normalize(), (l[n - 1] - l[n - 2]).normalize());
    let mut long = vec![l[0] + first * 30.0];
    long.extend(&l);
    long.push(l[n - 1] + last * 30.0);
    let long = resample(&long, step / 2.0);
    let (arc, dir) = (lengths(&long, |a, b| a.distance(b)), slopes(&long));
    let ends: Vec<(f64, f64)> = tips.iter().map(|t| span(&long, &arc, &dir, t)).collect();
    let (mut a, mut b) = (ends.iter().map(|e| e.0).fold(f64::MIN, f64::max) - SPLINT_END_MARGIN, ends.iter().map(|e| e.1).fold(f64::MAX, f64::min) + SPLINT_END_MARGIN);
    let (teeth, wanted) = (span(&long, &arc, &dir, flat), span(&long, &arc, &dir, must));
    a = a.min(wanted.0 - SPLINT_POINT_END).max(teeth.0);
    b = b.max(wanted.1 + SPLINT_POINT_END).min(teeth.1);
    resample(&walk(&long, &arc, &even(a, b, (((b - a) / step).round().max(0.0) as usize + 1).max(3))), step)
}

/// Coverage points in the patient's coordinates.
pub fn covers(case: &Case, upper: bool) -> Vec<DVec3> {
    let on: Vec<Id> = pieces(case, upper).iter().map(|o| o.id).collect();
    case.splint.cover.iter().filter(|c| c.upper == upper && on.contains(&c.on)).filter_map(|c| Some(case.get(c.on)?.pose.transform_point3(c.at))).collect()
}
/// Points left on other arches: not used, never hidden from the count.
pub fn elsewhere(case: &Case) -> usize { case.splint.cover.len() - covers(case, true).len() - covers(case, false).len() }

fn world_points(l: &[&Object]) -> Vec<DVec3> { l.iter().flat_map(|o| o.mesh.verts.par_iter().map(|v| o.world(*v)).collect::<Vec<_>>()).collect() }
fn stations(l: &[DVec3], length: f64, n: usize, up: DVec3) -> (Vec<DVec3>, Vec<DVec3>, Vec<DVec3>) {
    let s = lengths(l, |a, b| a.distance(b));
    let part = |k: usize| -> Vec<f64> { let v: Vec<f64> = l.iter().map(|p| p[k]).collect(); even(0.0, length, n).iter().map(|x| read(*x, &s, &v)).collect() };
    let (x, y, z) = (part(0), part(1), part(2));
    let at: Vec<DVec3> = (0..n).map(|i| DVec3::new(x[i], y[i], z[i])).collect();
    let along: Vec<DVec3> = (0..n).map(|i| (at[(i + 1).min(n - 1)] - at[i.max(1) - 1]).reject_from(up).normalize_or_zero()).collect();
    let mut out: Vec<DVec3> = along.iter().map(|t| t.cross(up)).collect();
    let c = at.iter().sum::<DVec3>() / n as f64;
    if at.iter().zip(&out).map(|(p, o)| o.dot(*p - c)).sum::<f64>() < 0.0 { out.iter_mut().for_each(|o| *o = -*o); } // the cheek is away from the inside of the arch
    (at, along, out)
}

fn auto_line(case: &Case, step: f64) -> Result<Line, String> {
    let (u, d) = (pieces(case, true), pieces(case, false));
    if u.is_empty() || d.is_empty() { return Err("Choisissez les deux arcades".into()); }
    let (tops, bottoms) = (covers(case, true), covers(case, false));
    if tops.is_empty() || bottoms.is_empty() { return Err("Placez au moins un point de couverture sur les dents du haut et un sur celles du bas".into()); }
    let up = up(case);
    let hi = tops.iter().map(|p| p.dot(up)).fold(f64::MIN, f64::max);
    let lo = bottoms.iter().map(|p| p.dot(up)).fold(f64::MAX, f64::min);
    if hi <= lo { return Err("Les points du haut doivent être plus hauts que ceux du bas".into()); }
    let (e1, e2) = up.any_orthonormal_pair();
    let seen = |p: DVec3| dvec2(p.dot(e1), p.dot(e2));
    let crowns = |l: &[&Object]| -> Vec<DVec3> { world_points(l).into_par_iter().filter(|p| { let h = p.dot(up); h > lo && h < hi }).collect() };
    let arches = [crowns(&u), crowns(&d)];
    let flat: Vec<DVec2> = arches.iter().flatten().map(|p| seen(*p)).collect();
    if flat.len() < 50 { return Err("Aucune dent entre les points du haut et du bas".into()); }
    // A round arch: the median distance from the middle, by sectors, from one side of the arch's opening to the other.
    let middle = flat.iter().sum::<DVec2>() / flat.len() as f64;
    let polar: Vec<(f64, f64)> = flat.iter().map(|p| { let r = *p - middle; (r.y.atan2(r.x), r.length()) }).collect();
    let mut turn: Vec<f64> = polar.iter().map(|p| p.0).collect();
    turn.sort_by(f64::total_cmp);
    let (tau, n) = (std::f64::consts::TAU, turn.len());
    let gap = |i: usize| if i + 1 < n { turn[i + 1] - turn[i] } else { turn[0] + tau - turn[n - 1] };
    let widest = (0..n).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap();
    let start = turn[(widest + 1) % n];
    let turned: Vec<f64> = polar.iter().map(|p| (p.0 - start).rem_euclid(tau)).collect();
    let wide = turned.iter().copied().fold(0.0, f64::max);
    let bins = ((wide / SPLINT_ARCH_BIN.to_radians()).ceil() as usize + 1).max(3);
    let mut l = vec![vec![]; bins];
    for (t, p) in turned.iter().zip(&polar) { l[((t / wide * (bins - 1) as f64).round() as usize).min(bins - 1)].push(p.1); }
    let median = |v: &mut Vec<f64>| { if v.is_empty() { return f64::NAN; } v.sort_by(f64::total_cmp); let k = v.len() / 2; if v.len() % 2 == 1 { v[k] } else { (v[k - 1] + v[k]) / 2.0 } };
    let radius = bell(&fill(&l.iter_mut().map(median).collect::<Vec<_>>()).unwrap(), SPLINT_ARCH_SMOOTH / SPLINT_ARCH_BIN);
    let round: Vec<DVec2> = even(0.0, wide, bins).iter().zip(&radius).map(|(a, r)| middle + DVec2::from_angle(start + a) * *r).collect();
    let mut tips: Vec<Vec<DVec2>> = arches.iter().map(|a| a.iter().filter(|p| (p.dot(up) - (hi + lo) / 2.0).abs() < SPLINT_END_BAND).map(|p| seen(*p)).collect()).collect();
    tips.retain(|t: &Vec<DVec2>| t.len() > 10);
    if tips.is_empty() { tips.push(flat.clone()); }
    let must: Vec<DVec2> = tops.iter().chain(&bottoms).map(|p| seen(*p)).collect();
    let l: Vec<DVec3> = centred(round, &flat, &tips, &must, step).iter().map(|p| e1 * p.x + e2 * p.y).collect();
    let length = l.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let n = ((length / step).round() as usize + 1).max(2);
    let (at, along, out) = stations(&l, length, n, up);
    // The two surfaces pass by the points, smoothly.
    let s = even(0.0, length, n);
    let through = |p: &[DVec3]| -> Vec<f64> {
        let mut k: Vec<(f64, f64)> = p.iter().map(|p| { let f = p.reject_from(up); (s[(0..n).min_by(|a, b| at[*a].distance_squared(f).total_cmp(&at[*b].distance_squared(f))).unwrap()], p.dot(up)) }).collect();
        k.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (x, y): (Vec<f64>, Vec<f64>) = k.into_iter().unzip();
        bell(&s.iter().map(|v| read(*v, &x, &y)).collect::<Vec<_>>(), SPLINT_SURFACE_SMOOTH / step / 2.0)
    };
    let (top, low) = (through(&tops), through(&bottoms));
    if top.iter().zip(&low).any(|(a, b)| a <= b) { return Err("Les surfaces se croisent : les points du haut doivent rester au-dessus de ceux du bas".into()); }
    let half: Vec<f64> = top.iter().zip(&low).map(|(a, b)| (a - b) / 2.0).collect();
    Ok(Line { at: at.iter().zip(&top).zip(&half).map(|((p, t), h)| *p + up * (t - h)).collect(), along, out, length, above: half.clone(), below: half, up })
}

/// Smooth curve through the points, the way Blender's automatic handles do.
pub fn arch_curve(p: &[DVec3], steps: usize) -> Vec<DVec3> {
    let n = p.len();
    if n < 2 { return p.to_vec(); }
    let handles: Vec<(DVec3, DVec3)> = (0..n).map(|i| {
        let (a, b) = (if i > 0 { p[i] - p[i - 1] } else { p[1] - p[0] }, if i + 1 < n { p[i + 1] - p[i] } else { p[n - 1] - p[n - 2] });
        let t = a.normalize_or_zero() + b.normalize_or_zero();
        let k = (t.length() * 2.5614).max(1e-12);
        (p[i] - t * (a.length() / k), p[i] + t * (b.length() / k))
    }).collect();
    let mut out = vec![];
    for i in 0..n - 1 {
        for k in 0..steps { let t = k as f64 / steps as f64; let u = 1.0 - t; out.push(p[i] * (u * u * u) + handles[i].1 * (3.0 * u * u * t) + handles[i + 1].0 * (3.0 * u * t * t) + p[i + 1] * (t * t * t)); }
    }
    out.push(p[n - 1]);
    out
}
/// A cap on the upper arch hangs under it: the arch is above the line.
pub fn cap_on_upper(case: &Case) -> bool {
    let (l, c) = (cap_pieces(case), &case.splint.curve);
    if l.is_empty() || c.is_empty() { return false; }
    let up = up(case);
    l.iter().map(|o| o.center().dot(up)).sum::<f64>() / l.len() as f64 > c.iter().map(|p| p.dot(up)).sum::<f64>() / c.len() as f64
}
fn cap_line(case: &Case, step: f64) -> Result<Line, String> {
    let s = &case.splint;
    if cap_pieces(case).is_empty() { return Err("Choisissez l'arcade de la chape".into()); }
    if s.curve.len() < 2 { return Err("Cliquez d'abord la courbe d'arcade (2 points au moins)".into()); }
    let up = up(case);
    let l = arch_curve(&s.curve, 24);
    let length = l.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let n = ((length / step).round() as usize + 1).max(2);
    let (at, along, out) = stations(&l, length, n, up);
    let (a, b) = if cap_on_upper(case) { (s.cap_depth, s.depth) } else { (s.depth, s.cap_depth) };
    Ok(Line { at, along, out, length, above: vec![a; n], below: vec![b; n], up })
}

/// Everything the line and the widths depend on.
pub fn key(case: &Case) -> String {
    let s = &case.splint;
    let round = |p: DVec3| (p * 1e4).round().to_array();
    let mut k = if s.kind == Kind::Cap { format!("C{:?}{:.3}{:.3}", s.curve.iter().map(|p| round(*p)).collect::<Vec<_>>(), s.depth, s.cap_depth) }
        else { format!("S{:?}{:?}", covers(case, true).into_iter().map(round).collect::<Vec<_>>(), covers(case, false).into_iter().map(round).collect::<Vec<_>>()) };
    for o in arches(case) { k += &format!("|{}{:?}", o.mesh.0.print(), o.pose.to_cols_array().map(|x| (x * 1e6).round())); }
    k += &format!("|{:?}", (up(case) * 1e6).round());
    k
}
type Known = (String, Result<(Line, Vec<f64>, Vec<f64>), String>);
static LAST: Mutex<Option<Arc<Known>>> = Mutex::new(None);

/// The middle line and the crowns' reach on each side (tongue, cheek), kept until something moves.
fn measured(case: &Case) -> Arc<Known> {
    let k = key(case);
    if let Some(l) = LAST.lock().unwrap().as_ref() && l.0 == k { return l.clone(); }
    let step = SPLINT_MEASURE_STEP;
    let made = (|| {
        let l = if case.splint.kind == Kind::Cap { cap_line(case, step)? } else { auto_line(case, step)? };
        let n = l.at.len();
        let high = (0..n).map(|i| l.at[i].dot(l.up) + l.above[i]).fold(f64::MIN, f64::max);
        let low = (0..n).map(|i| l.at[i].dot(l.up) - l.below[i]).fold(f64::MAX, f64::min);
        let none = || vec![(f64::NAN, f64::NAN); n];
        let wide = world_points(&arches(case)).par_iter().fold(none, |mut w, p| {
            let h = p.dot(l.up);
            if h > low && h < high {
                let i = (0..n).min_by(|a, b| l.at[*a].distance_squared(*p).total_cmp(&l.at[*b].distance_squared(*p))).unwrap();
                let r = *p - l.at[i];
                if r.dot(l.along[i]).abs() <= 0.75 * step && r.dot(l.up) <= l.above[i] && r.dot(l.up) >= -l.below[i] { let d = r.dot(l.out[i]); w[i] = (w[i].0.max(-d), w[i].1.max(d)); }
            }
            w
        }).reduce(none, |mut a, b| { for (x, y) in a.iter_mut().zip(b) { *x = (x.0.max(y.0), x.1.max(y.1)); } a });
        let none = "Aucune dent trouvée le long de l'arcade : vérifiez les arcades et les points";
        let tongue = fill(&wide.iter().map(|w| w.0).collect::<Vec<_>>()).ok_or(none)?;
        let cheek = fill(&wide.iter().map(|w| w.1).collect::<Vec<_>>()).ok_or(none)?;
        Ok((l, tongue, cheek))
    })();
    let made = Arc::new((k, made));
    *LAST.lock().unwrap() = Some(made.clone());
    made
}
pub fn line(case: &Case) -> Result<Line, String> { measured(case).1.as_ref().map(|x| x.0.clone()).map_err(|e| e.clone()) }

// --- The slab and its imprint

/// Distance to the first tooth met from each point, along one direction.
fn first_hits(o: &Object, pose: &DAffine3, from: &[DVec3], dir: DVec3) -> Vec<f64> {
    let to = pose.inverse();
    let d = to.transform_vector3(dir).normalize().as_vec3();
    o.mesh.bvh();
    from.par_iter().map(|p| o.mesh.hit(to.transform_point3(*p).as_vec3(), d).map_or(f64::INFINITY, |h| h.0 as f64)).collect()
}

/// How far the teeth reach, pushed out by a ball rolled on them: `gap` above, `radius` beside the walls.
fn dilate(h: &[f64], w: usize, gap: f64, radius: f64, row: f64, col: &[f64]) -> Vec<f64> {
    let rows = col.len();
    let (jm, km) = ((radius / row + 1e-9) as i64, (radius / col.iter().copied().fold(f64::MAX, f64::min) + 1e-9) as i64);
    let mut out = vec![f64::NEG_INFINITY; h.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(r, line)| {
        let bumps: Vec<(i64, i64, f64)> = (-jm..=jm).filter(|j| (0..rows as i64).contains(&(r as i64 + j)))
            .flat_map(|j| (-km..=km).filter_map(move |k| { let d = (j as f64 * row).hypot(k as f64 * col[r]) / radius; (d <= 1.0).then(|| (j, k, gap * (1.0 - d * d).max(0.0).sqrt())) })).collect();
        for (c, x) in line.iter_mut().enumerate() {
            for (j, k, b) in &bumps { let q = c as i64 + k; if (0..w as i64).contains(&q) { *x = x.max(h[(r as i64 + j) as usize * w + q as usize] + b); } }
        }
    });
    out
}

/// The slab: its top points then its bottom points, row by row along the arch; closed.
/// Rows of the block that would cross where the arch turns sharply are fanned out, just enough. Untouched otherwise.
fn unfold(c: &[DVec3], out: Vec<DVec3>, lin: &mut [f64], buc: &mut [f64]) -> Vec<DVec3> {
    let row = c.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() / (c.len() - 1) as f64;
    let crossing = |n: &[DVec3], lin: &[f64], buc: &[f64]| (1..c.len()).any(|i| {
        let along = c[i] - c[i - 1];
        let go = |a: DVec3, b: DVec3| (b - a).dot(along) < 0.1 * along.length_squared();
        go(c[i - 1] - n[i - 1] * lin[i - 1], c[i] - n[i] * lin[i]) || go(c[i - 1] + n[i - 1] * buc[i - 1], c[i] + n[i] * buc[i])
    });
    let mut sigma = 1.0;
    while sigma < 30.0 {
        let n = if sigma == 1.0 { out.clone() } else {
            let v: Vec<Vec<f64>> = (0..3).map(|k| bell(&out.iter().map(|x| x[k]).collect::<Vec<_>>(), sigma / row)).collect();
            (0..c.len()).map(|i| DVec3::new(v[0][i], v[1][i], v[2][i]).normalize()).collect()
        };
        // A slanted row reaches as far from the middle line as the straight one did.
        let wide = |w: &[f64]| -> Vec<f64> {
            let l: Vec<f64> = w.iter().enumerate().map(|(i, w)| w / n[i].dot(out[i]).max(0.7)).collect();
            if sigma == 1.0 { l } else { let k = 3.0 * sigma / row; bell(&cover(&l, k as usize), k / 4.0) }
        };
        let (a, b) = (wide(lin), wide(buc));
        if !crossing(&n, &a, &b) { if sigma > 1.0 { lin.copy_from_slice(&a); buc.copy_from_slice(&b); } return n; }
        sigma *= 1.25;
    }
    out
}

pub fn slab(case: &Case, p: &Progress) -> Result<(Mesh, Info), String> {
    let s = &case.splint;
    p.say("Ligne d'arcade");
    let known = measured(case);
    let (l, tongue, cheek) = known.1.as_ref().map_err(|e| e.clone())?;
    let (up, step) = (l.up, SPLINT_MEASURE_STEP);
    let cap = s.kind == Kind::Cap;
    let widen = |v: &[f64], margin: f64| -> Vec<f64> {
        if cap { return cover(v, (SPLINT_SMOOTH / step).round() as usize).iter().map(|x| x + margin).collect(); }
        let w = (s.outline / step).round();
        bell(&cover(v, w as usize), w / 4.0).iter().map(|x| x + margin).collect()
    };
    let (tongue, cheek) = if cap { (widen(tongue, s.cap_lingual), widen(cheek, s.cap_buccal)) } else { (widen(tongue, s.lingual), widen(cheek, s.buccal)) };
    let res = s.resolution.max(0.05);
    let rows = ((l.length / res).ceil() as usize + 1).max(2);
    let from = even(0.0, l.length, l.at.len());
    let rs = even(0.0, l.length, rows);
    let on = |v: &[f64]| -> Vec<f64> { rs.iter().map(|x| read(*x, &from, v)).collect() };
    let axis = |v: &[DVec3]| -> Vec<DVec3> { let c: Vec<Vec<f64>> = (0..3).map(|k| on(&v.iter().map(|p| p[k]).collect::<Vec<_>>())).collect(); (0..rows).map(|i| DVec3::new(c[0][i], c[1][i], c[2][i])).collect() };
    let c = axis(&l.at);
    let (mut lin, mut buc, above, below) = (on(&tongue), on(&cheek), on(&l.above), on(&l.below));
    let n = unfold(&c, axis(&l.out).iter().map(|v| v.normalize()).collect(), &mut lin, &mut buc);
    let width: Vec<f64> = lin.iter().zip(&buc).map(|(a, b)| a + b).collect();
    if width.iter().any(|w| *w <= 0.0) { return Err("Le débord est négatif au point de faire disparaître la gouttière".into()); }
    let w = (width.iter().copied().fold(0.0, f64::max) / res).ceil() as usize + 1;
    if rows * w > MOST { return Err("Résolution trop fine pour cette arcade".into()); }
    let (row, col): (f64, Vec<f64>) = (l.length / (rows - 1) as f64, width.iter().map(|x| x / (w - 1) as f64).collect());
    let base: Vec<DVec3> = (0..rows).into_par_iter().flat_map_iter(|i| { let (n, c) = (n[i].normalize(), c[i]); let (a, d) = (lin[i], col[i]); (0..w).map(move |j| c + n * (d * j as f64 - a)) }).collect();
    let (mut top, mut low): (Vec<f64>, Vec<f64>) = (0..rows * w).map(|k| (above[k / w], -below[k / w])).unzip();
    let mut met = vec![false; rows * w];
    let meet = |top: &mut Vec<f64>, low: &mut Vec<f64>, met: &mut Vec<bool>| for k in 0..top.len() { if top[k] < low[k] { let m = (top[k] + low[k]) / 2.0; (top[k], low[k], met[k]) = (m, m, true); } };
    if s.imprint {
        p.say("Empreinte des dents");
        let faces: Vec<(&Object, bool)> = if cap { let t = cap_on_upper(case); cap_pieces(case).into_iter().map(|o| (o, t)).collect() }
            else { pieces(case, true).into_iter().map(|o| (o, true)).chain(pieces(case, false).into_iter().map(|o| (o, false))).collect() };
        for (k, (o, high)) in faces.iter().enumerate() {
            p.check()?;
            let side = if *high { 1.0 } else { -1.0 };
            let start: Vec<DVec3> = base.par_iter().map(|b| *b - up * (side * REACH)).collect();
            let into: Vec<f64> = first_hits(o, &o.pose, &start, up * side).par_iter().map(|d| REACH - d).collect();
            let into = dilate(&into, w, s.clearance, s.clearance.max(res), row, &col);
            if *high { top.iter_mut().zip(into).for_each(|(t, r)| *t = t.min(-r)); } else { low.iter_mut().zip(into).for_each(|(t, r)| *t = t.max(r)); }
            p.set((k + 1) as f32 / (faces.len() + 1) as f32);
        }
        meet(&mut top, &mut low, &mut met);
    }
    let radius = if cap { s.cap_round } else { s.round };
    if radius > 0.0 {
        for k in 0..rows * w {
            let (i, j) = (k / w, k % w);
            let r = radius.min(0.45 * (above[i] + below[i]));
            let u = (j.min(w - 1 - j) as f64 * col[i]).min(rs[i].min(l.length - rs[i]));
            if u >= r || met[k] { continue; }
            let drop = r - (r * r - (r - u) * (r - u)).max(0.0).sqrt();
            (top[k], low[k]) = (top[k].min(above[i] - drop), low[k].max(drop - below[i]));
        }
        meet(&mut top, &mut low, &mut met);
    }
    // Teeth meeting on the outline: a thin rim stays, so that a hole never opens the wall.
    for k in 0..rows * w {
        let (i, j) = (k / w, k % w);
        if met[k] && (i == 0 || i == rows - 1 || j == 0 || j == w - 1) { let m = (top[k] + low[k]) / 2.0; (top[k], low[k], met[k]) = (m + SPLINT_RIM_MIN / 2.0, m - SPLINT_RIM_MIN / 2.0, false); }
    }
    let verts: Vec<Vec3> = base.iter().zip(&top).chain(base.iter().zip(&low)).map(|(b, h)| (*b + up * *h).as_vec3()).collect();
    let (at, m) = (|i: usize, j: usize| (i * w + j) as u32, (rows * w) as u32);
    let mut t = Vec::with_capacity(4 * rows * w + 4 * (rows + w));
    for i in 0..rows - 1 { for j in 0..w - 1 {
        let (a, b, c, d) = (at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j));
        t.extend([[a, b, c], [a, c, d], [a + m, c + m, b + m], [a + m, d + m, c + m]]);
    } }
    let mut wall = |a: u32, b: u32| t.extend([[b, a, a + m], [b, a + m, b + m]]); // a -> b as the top runs
    for j in 0..w - 1 { wall(at(0, j), at(0, j + 1)); wall(at(rows - 1, j + 1), at(rows - 1, j)); }
    for i in 0..rows - 1 { wall(at(i + 1, 0), at(i, 0)); wall(at(i, w - 1), at(i + 1, w - 1)); }
    let mut mesh = Mesh::new(verts, t);
    if mesh.volume() < 0.0 { mesh = Mesh::new(mesh.verts.clone(), mesh.tris.iter().map(|t| [t[0], t[2], t[1]]).collect()); }
    let info = Info {
        length: l.length, width_min: width.iter().copied().fold(f64::MAX, f64::min), width_max: width.iter().copied().fold(0.0, f64::max), imprint: s.imprint,
        contact: met.iter().enumerate().filter(|x| *x.1).map(|(k, _)| row * col[k / w]).fold(0.0, |a, b| a + b),
        thinnest: (0..rows * w).filter(|k| !met[*k]).map(|k| top[k] - low[k]).reduce(f64::min).unwrap_or(0.0),
    };
    Ok((mesh, info))
}

/// Holes opened where top and bottom touch, their rims welded: one closed solid. Where two holes would share an edge,
/// they are kept apart.
pub fn opened(m: &Mesh) -> Mesh {
    let n = m.verts.len() / 2;
    let mut touch: Vec<bool> = (0..n).map(|i| m.verts[i].distance(m.verts[i + n]) < 1e-4).collect();
    if !touch.iter().any(|t| *t) { return Mesh::new(m.verts.clone(), m.tris.clone()); }
    let mut kept = vec![];
    for _ in 0..20 {
        let inside = |t: &[u32; 3]| t.iter().all(|v| touch[*v as usize % n]) && t.iter().all(|v| (*v as usize) < n) | t.iter().all(|v| (*v as usize) >= n);
        let mut rim = vec![false; n];
        for t in m.tris.iter().filter(|t| inside(t)) { for v in t { rim[*v as usize % n] = true; } }
        kept = m.tris.iter().filter(|t| !inside(t)).map(|t| t.map(|v| if rim[v as usize % n] { v % n as u32 } else { v })).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect::<Vec<_>>();
        let mut used: HashMap<(u32, u32), u8> = HashMap::new();
        for t in &kept { for k in 0..3 { let (a, b) = (t[k], t[(k + 1) % 3]); if touch[a as usize % n] || touch[b as usize % n] { *used.entry((a.min(b), a.max(b))).or_insert(0) += 1; } } }
        let pinched: Vec<u32> = used.into_iter().filter(|e| e.1 > 2).flat_map(|e| [e.0.0, e.0.1]).collect();
        if pinched.is_empty() { break; }
        for v in pinched { touch[v as usize % n] = false; }
    }
    Mesh::new(m.verts.clone(), kept).part(|_| true).0
}

// --- The objects

const BLANK: &str = "splint-bloc";
pub const SOLID: &str = "splint-solide";
pub const COLOUR: [f32; 4] = [0.95, 0.70, 0.30, 0.55];

pub fn made(case: &Case, id: Id) -> Option<&Made> { case.splint.made.iter().find(|m| m.id == id) }
pub fn blank(case: &Case) -> Option<&Object> { case.made_by(BLANK) }
pub fn solids(case: &Case) -> Vec<&Object> { case.objects.iter().filter(|o| o.made_by == SOLID).collect() }
pub fn is_part(o: &Object) -> bool { o.made_by == BLANK || o.made_by == SOLID }
/// The points, the line or the arches changed since the blank was made.
pub fn stale(case: &Case) -> bool { blank(case).is_some_and(|b| made(case, b.id).is_none_or(|m| m.key != key(case))) }
/// The splint worked on: the selected one, else the last solid shown, else the blank.
pub fn current(case: &Case, selected: Option<Id>) -> Option<&Object> {
    case.at(selected).filter(|o| is_part(o) && o.visible).or_else(|| solids(case).into_iter().rfind(|o| o.visible)).or_else(|| blank(case))
}
fn note(case: &mut Case, m: Made) {
    let ids: Vec<Id> = case.objects.iter().map(|o| o.id).collect();
    case.splint.made.retain(|x| x.id != m.id && ids.contains(&x.id));
    case.splint.made.push(m);
}

pub fn build(case: &mut Case, p: &Progress) -> Result<String, String> {
    let (mesh, info) = slab(case, p)?;
    p.check()?;
    let id = match blank(case).map(|o| o.id) {
        Some(id) => { parts::set_base(case, id, mesh)?; id }
        None => { let o = case.add("Gouttière (bloc)", Role::Splint, mesh); (o.made_by, o.color) = (BLANK.into(), COLOUR); o.id }
    };
    let o = case.get_mut(id).unwrap();
    (o.visible, o.pose) = (true, DAffine3::IDENTITY);
    let (k, kind) = (key(case), case.splint.kind);
    let say = format!("Bloc de {:.0} mm de long, {} à {} mm de large", info.length, fr(info.width_min, 1), fr(info.width_max, 1));
    note(case, Made { id, kind, blank: true, key: k, info, relief: None });
    Ok(say)
}
pub fn fr(v: f64, digits: usize) -> String { format!("{v:.digits$}").replace('.', ",") }

pub fn solidify(case: &mut Case, p: &Progress) -> Result<String, String> {
    let b = blank(case).ok_or("Construisez d'abord le bloc")?;
    if stale(case) { return Err("Les points, la courbe ou les arcades ont changé : mettez le bloc à jour d'abord".into()); }
    p.say("Objet solide");
    let (id, m) = (b.id, opened(parts::base(b)));
    let steps = parts::steps(b).to_vec();
    let from = made(case, id).unwrap().clone();
    let open = kernel::repair::open_edges(&m.tris).len();
    if open > 0 { return Err(format!("Le bloc n'est pas fermé ({open} arêtes)")); }
    let o = case.add(&format!("{} (solide)", from.kind.label()), Role::Splint, m);
    (o.made_by, o.color) = (SOLID.into(), Role::Splint.color());
    let new = o.id;
    if !steps.is_empty() { let p = parts::part_of(case.get_mut(new).unwrap()); p.next = steps.iter().map(|s| s.id).max().unwrap() + 1; p.steps = steps; parts::refresh(case, new)?; }
    case.get_mut(id).unwrap().visible = false;
    note(case, Made { id: new, blank: false, ..from });
    Ok(format!("« {} » : maillage fermé", case.get(new).unwrap().name))
}

/// A coverage point where one clicked; which arch says which side. A new point, or the one moved.
pub fn cover_at(case: &mut Case, at: DVec3, on: Id, moved: Option<usize>) -> Result<(), String> {
    let upper = if pieces(case, true).iter().any(|o| o.id == on) { true } else if pieces(case, false).iter().any(|o| o.id == on) { false } else { return Err("Cliquez sur une des deux arcades".into()) };
    let c = Cover { upper, on, at: case.get(on).unwrap().pose.inverse().transform_point3(at) };
    match moved { Some(k) => *case.splint.cover.get_mut(k).ok_or("Point introuvable")? = c, None => case.splint.cover.push(c) }
    Ok(())
}

/// The clicked points joined along the teeth, to be drawn: how far the splint covers them.
pub fn limit(case: &Case, upper: bool) -> Vec<DVec3> {
    let (mut p, l, up) = (covers(case, upper), pieces(case, upper), up(case));
    if p.len() < 2 || l.is_empty() { return vec![]; }
    let c = thinnest(&l).1;
    let (e1, e2) = up.any_orthonormal_pair();
    let turn = |p: &DVec3| { let r = *p - c; r.dot(e2).atan2(r.dot(e1)) };
    p.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    let n = p.len();
    let gap = |i: usize| if i + 1 < n { turn(&p[i + 1]) - turn(&p[i]) } else { turn(&p[0]) + std::f64::consts::TAU - turn(&p[n - 1]) };
    let first = (0..n).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap() + 1;
    p.rotate_left(first % n);
    // Seen from outside the arch, at the height of the straight line between two points.
    let step = 0.5;
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let k = ((w[1].distance(w[0]) / step).ceil() as usize).max(2);
        let side = (w[1] - w[0]).cross(up).normalize_or_zero();
        let side = if side.dot((w[0] + w[1]) / 2.0 - c) < 0.0 { -side } else { side };
        let off: Vec<f64> = (0..=k).map(|i| {
            if i == 0 || i == k { return 0.0; }
            let q = w[0].lerp(w[1], i as f64 / k as f64);
            l.iter().filter_map(|o| { let to = o.pose.inverse(); o.mesh.hit(to.transform_point3(q + side * REACH).as_vec3(), to.transform_vector3(-side).as_vec3()).map(|h| REACH - h.0 as f64) }).reduce(f64::max).filter(|d| *d > -8.0).unwrap_or(f64::NAN)
        }).collect();
        let off = bell(&fill(&off).unwrap(), 1.5);
        out.extend((1..=k).map(|i| w[0].lerp(w[1], i as f64 / k as f64) + side * if i == k { 0.0 } else { off[i] }));
    }
    out
}
/// The cap's line, lifted onto the cusps where it goes through them.
pub fn cap_drawn(case: &Case) -> Vec<DVec3> {
    let (l, up) = (cap_pieces(case), up(case));
    arch_curve(&case.splint.curve, 16).into_iter().map(|p| {
        let top = l.iter().filter_map(|o| { let to = o.pose.inverse(); o.mesh.hit(to.transform_point3(p + up * REACH).as_vec3(), to.transform_vector3(-up).as_vec3()).map(|h| REACH - h.0 as f64) }).reduce(f64::max);
        p + up * top.filter(|h| *h > 0.0 && *h < 8.0).unwrap_or(0.0)
    }).collect()
}

// --- Holes for the osteosynthesis wire: in the flange towards the cheek, never in an imprint

const WIRE: &str = "fil";
pub fn wire_holes(o: &Object) -> Vec<&Step> { parts::steps(o).iter().filter(|s| s.source == WIRE).collect() }

/// Where a hole clicked at `p` may go: pushed towards the cheek until clear of the teeth. Its centre, or why not.
pub fn wire_place(case: &Case, part: &Object, p: DVec3) -> Result<(DVec3, Line), String> {
    let l = line(case)?;
    let (d, up) = (case.splint.wire, l.up);
    let flat = |p: DVec3| p.reject_from(up);
    let i = (0..l.at.len()).min_by(|a, b| flat(l.at[*a]).distance_squared(flat(p)).total_cmp(&flat(l.at[*b]).distance_squared(flat(p)))).unwrap();
    let (c, n) = (l.at[i], l.out[i]);
    if (p - c).dot(n) <= 0.0 { return Err("Côté langue : les trous vont seulement dans le débord vers la joue".into()); }
    let mut q = p - up * (p - c).dot(up) + up * ((l.above[i] - l.below[i]) / 2.0);
    let high = l.at.iter().zip(&l.above).map(|(p, a)| p.dot(up) + a).fold(f64::MIN, f64::max) + 0.5;
    let low = l.at.iter().zip(&l.below).map(|(p, a)| p.dot(up) - a).fold(f64::MAX, f64::min) - 0.5;
    let need = d / 2.0 + SPLINT_WIRE_HOLE_TEETH_GAP;
    let teeth: Vec<DVec3> = world_points(&arches(case)).into_par_iter().filter(|v| { let h = v.dot(up); h > low && h < high && flat(*v).distance(flat(q)) < 12.0 + need }).map(flat).collect();
    let mut pushed = 0.0;
    while teeth.par_iter().any(|t| t.distance_squared(flat(q)) < need * need) {
        if pushed >= 10.0 { return Err("Pas de place hors des dents ici".into()); }
        q += n * 0.1;
        pushed += 0.1;
    }
    let (e1, e2) = up.any_orthonormal_pair();
    let to = part.pose.inverse();
    let r = d / 2.0 + SPLINT_WIRE_HOLE_WALL;
    let inside = (0..16).all(|k| { let a = k as f64 / 16.0 * std::f64::consts::TAU; part.mesh.hit(to.transform_point3(q + up * 20.0 + (e1 * a.cos() + e2 * a.sin()) * r).as_vec3(), to.transform_vector3(-up).as_vec3()).is_some_and(|h| h.0 < 40.0) });
    if !inside { return Err("Trop près du bord : élargissez le débord vers la joue, ou placez le trou entre deux dents".into()); }
    Ok((q, l))
}
fn wire_rod(o: &Object, l: &Line, q: DVec3, d: f64) -> Shape {
    let i = (0..l.at.len()).min_by(|a, b| l.at[*a].distance_squared(q).total_cmp(&l.at[*b].distance_squared(q))).unwrap();
    let h = l.up * (l.above[i] + l.below[i] + 2.0 * SPLINT_WIRE_HOLE_OVERSHOOT);
    parts::placed(o, &kernel::shapes::cone(q - h, q + h, d / 2.0, d / 2.0, 32))
}
/// The holes keep away from the arches the splint was made on: those of its step must be in place.
pub fn other_step(case: &Case, id: Id) -> Option<&'static str> {
    let own = made(case, id)?.kind == Kind::Intermediate;
    match (own, case.intermediate.active) {
        (true, false) => Some("Splint intermédiaire : « Préparer le splint intermédiaire » remet ses arcades en place pour les trous"),
        (false, true) => Some("Cette gouttière n'est pas de l'étape intermédiaire : « Retour au plan » d'abord"),
        _ => None,
    }
}
pub fn wire_hole(case: &mut Case, id: Id, p: DVec3) -> Result<String, String> {
    if let Some(w) = other_step(case, id) { return Err(w.into()); }
    let o = case.get(id).ok_or("Choisissez la gouttière")?;
    let (q, l) = wire_place(case, o, p)?;
    let s = Step { name: format!("Trou pour fil {}", wire_holes(o).len() + 1), kind: parts::Kind::Hole, add: false, mesh: wire_rod(o, &l, q, case.splint.wire), points: vec![o.pose.inverse().transform_point3(q)], source: WIRE.into(), ..Default::default() };
    parts::add(case, id, s)?;
    Ok("Trou placé".into())
}
/// All the holes at the diameter chosen.
pub fn wire_resize(case: &mut Case, id: Id) -> Result<(), String> {
    if let Some(w) = other_step(case, id) { return Err(w.into()); }
    let l = line(case)?;
    let o = case.get(id).ok_or("Choisissez la gouttière")?;
    let d = case.splint.wire;
    let new: Vec<(u32, Shape)> = wire_holes(o).iter().map(|s| (s.id, wire_rod(o, &l, o.pose.transform_point3(s.points[0]), d))).collect();
    if let Some(p) = &mut case.get_mut(id).unwrap().part { for (k, m) in new { p.steps.iter_mut().find(|s| s.id == k).unwrap().mesh = m; } }
    parts::refresh(case, id)
}

// --- Relief: once the splint is wired above, the lower teeth must leave it along the arc of the condyles

fn heights(l: &[&Object], p: &[DVec3], up: DVec3, w: &DAffine3) -> Vec<f64> {
    let from: Vec<DVec3> = p.iter().map(|p| *p + up * REACH).collect();
    let mut out = vec![f64::NEG_INFINITY; p.len()];
    for o in l { for (h, d) in out.iter_mut().zip(first_hits(o, &(*w * o.pose), &from, -up)) { *h = h.max(REACH - d); } }
    out
}

/// Every pair of points closer than `reach` seen from above: (other, rise of the other, distance), point by point.
fn around(p: &[DVec3], up: DVec3, reach: f64) -> Vec<Vec<(u32, f32, f32)>> {
    let (e1, e2) = up.any_orthonormal_pair();
    let flat: Vec<DVec2> = p.iter().map(|p| dvec2(p.dot(e1), p.dot(e2))).collect();
    let cell = |q: DVec2| ((q.x / reach).floor() as i32, (q.y / reach).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, q) in flat.iter().enumerate() { grid.entry(cell(*q)).or_default().push(i as u32); }
    flat.par_iter().enumerate().map(|(i, q)| {
        let (x, y) = cell(*q);
        (-1..=1).flat_map(|a| (-1..=1).map(move |b| (x + a, y + b))).filter_map(|c| grid.get(&c)).flatten()
            .filter_map(|j| { let d = flat[*j as usize].distance(*q); (d <= reach).then(|| (*j, (p[*j as usize] - p[i]).dot(up) as f32, d as f32)) }).collect()
    }).collect()
}

/// How far each point must rise to let the teeth out, and the last opening where they still catch.
fn sweep(l: &[&Object], pts: &[DVec3], up: DVec3, axis: [DVec3; 2], margin: f64, p: &Progress) -> Result<(Vec<f64>, f64), String> {
    let near = if margin > 0.0 { around(pts, up, margin) } else { vec![] };
    let mut need = vec![0.0f64; pts.len()];
    let (mut last, mut angle, mut step, mut clear) = (0.0, 0.0, RELIEF_STEP, 0.0);
    while angle + step <= RELIEF_OPENING + 1e-6 {
        p.set((angle / RELIEF_OPENING) as f32);
        p.check()?;
        angle += step;
        let mut h = heights(l, pts, up, &condyle::turn(axis, angle));
        let touching = h.par_iter().any(|x| *x > RELIEF_TOUCH);
        let gap = margin * (angle / RELIEF_RAMP).min(1.0);
        if gap > 0.0 {
            h = near.par_iter().map(|n| n.iter().filter(|x| x.2 as f64 <= gap).map(|(j, rise, d)| h[*j as usize] + *rise as f64 + (gap * gap - (*d as f64).powi(2)).max(0.0).sqrt()).fold(f64::NEG_INFINITY, f64::max)).collect();
        }
        let reached = h.par_iter().any(|x| *x > RELIEF_TOUCH);
        if reached && step > RELIEF_STEP { (angle, step, clear) = (angle - step, RELIEF_STEP, 0.0); continue; }
        if touching { last = angle; }
        need.par_iter_mut().zip(&h).for_each(|(n, x)| *n = n.max(*x));
        clear = if reached { 0.0 } else { clear + step };
        if clear >= RELIEF_COARSE_STEP { step = RELIEF_COARSE_STEP; }
    }
    Ok((need.into_iter().map(|n| if n > RELIEF_TOUCH { n } else { 0.0 }).collect(), last))
}

/// The underside hollowed where the lower teeth catch, on a copy. The original is kept, hidden.
pub fn relieve(case: &mut Case, id: Id, p: &Progress) -> Result<String, String> {
    p.say("Simulation de l'ouverture");
    let o = case.get(id).ok_or("Solidifiez d'abord la gouttière")?;
    if o.made_by != SOLID { return Err("Solidifiez d'abord la gouttière".into()); }
    // A copy already relieved is made again from its original, unless it was changed by hand since.
    let copy = made(case, id).and_then(|m| m.relief.as_ref()).filter(|r| r.shape == *parts::base(o)).and_then(|r| case.get(r.from)).map(|s| s.id);
    let src = case.get(copy.unwrap_or(id)).unwrap();
    let axis = case.ortho.axis.or_else(|| condyle::placed_axis(case)).ok_or("Placez d'abord les deux condyles (repères de l'axe charnière, droit et gauche)")?;
    let lower = pieces(case, false);
    if lower.is_empty() { return Err("Choisissez l'arcade du bas".into()); }
    let (up, margin) = (up(case), case.splint.relief);
    let m = src.placed_base();
    let n = m.normals();
    let under: Vec<usize> = (0..m.verts.len()).filter(|i| n[*i].as_dvec3().dot(up) < -0.01).collect();
    if under.is_empty() { return Err("La plaque est vide".into()); }
    let pts: Vec<DVec3> = under.iter().map(|i| m.verts[*i].as_dvec3()).collect();
    let h = heights(&lower, &pts, up, &DAffine3::IDENTITY);
    let share = |f: &dyn Fn(f64) -> bool| h.iter().filter(|x| f(**x)).count() as f64 / h.len() as f64;
    if share(&|x| x > SPLINT_CLEARANCE) > RELIEF_OVERLAP_MAX || share(&|x| x.abs() < RELIEF_SEATED) < RELIEF_SEATED_MIN {
        return Err("Les dents du bas ne sont pas dans les empreintes de cette plaque : remettez-les où elles étaient quand elle a été faite (ouverture, arcade du bas, étape intermédiaire)".into());
    }
    let (need, last) = sweep(&lower, &pts, up, axis, margin, p)?;
    p.say("Dessous de la plaque");
    let u = up.as_vec3();
    m.bvh();
    // Thickness left above each point of the underside; none where there is more splint below.
    // On a wall the ray would graze it: it starts a hair inside.
    let left: Vec<Option<f64>> = pts.par_iter().zip(&need).zip(&under).map(|((q, need), i)| {
        if *need <= 0.0 { return None; }
        [0.02, 0.0, -0.02].iter().find_map(|k| {
            let q = q.as_vec3() - n[*i].reject_from(u) * *k;
            if m.hit(q - u * 1e-3, -u).is_some_and(|h| h.0 > 0.3) { return None; }
            m.hit(q + u * 1e-3, u).filter(|h| m.face_normal(h.1).dot(u) > 0.0).map(|h| h.0 as f64 + 1e-3)
        })
    }).collect();
    let (mut raise, mut thin) = (vec![0.0f64; m.verts.len()], vec![false; m.verts.len()]);
    let mut r = Relief { margin, last, from: src.id, ..Default::default() };
    for ((i, n), l) in under.iter().zip(&need).zip(&left) {
        let Some(l) = l else { continue };
        let up = n.min((l - RELIEF_KEEP).max(0.0));
        (raise[*i], thin[*i]) = (up, l - up < RELIEF_THIN && *l >= RELIEF_THIN);
        r.deepest = r.deepest.max(up);
        r.stuck = r.stuck.max(n - up);
        if up > RELIEF_TOUCH { r.thinnest = Some(r.thinnest.unwrap_or(f64::MAX).min(l - up)); }
    }
    // A lone point on an edge, whose thickness could not be read: no lower than its neighbours.
    let beside = kernel::topology::neighbours(m.verts.len(), &m.tris);
    let level = |i: usize, raise: &[f64]| m.verts[i].as_dvec3().dot(up) + raise[i];
    for ((i, n), _) in under.iter().zip(&need).zip(&left).filter(|x| *x.0.1 > 0.0 && x.1.is_none()) {
        if let Some(h) = beside.of(*i as u32).iter().filter(|j| raise[**j as usize] > 0.0).map(|j| level(*j as usize, &raise)).reduce(f64::max) { raise[*i] = (h - level(*i, &raise)).clamp(0.0, *n); }
    }
    for (k, t) in m.tris.iter().enumerate() {
        if t.iter().any(|v| raise[*v as usize] > RELIEF_TOUCH) {
            let a = (m.cross(k as u32).as_dvec3().dot(up) / 2.0).abs();
            r.area += a;
            if t.iter().any(|v| thin[*v as usize]) { r.thin_area += a; }
        }
    }
    let back = src.pose.inverse();
    let mesh = Mesh::new(m.verts.iter().zip(&raise).map(|(v, d)| back.transform_point3(v.as_dvec3() + up * *d).as_vec3()).collect(), m.tris.clone());
    let zones: Vec<f32> = raise.iter().zip(&thin).map(|(d, t)| if *d > RELIEF_TOUCH { if *t { 2.0 } else { 1.0 } } else { 0.0 }).collect();
    let (src_id, name, steps, pose, mut m) = (src.id, src.name.clone(), src.part.clone(), src.pose, made(case, src.id).cloned().unwrap_or_default());
    let to = if copy.is_some() { id } else { let o = case.add(&format!("{name} allégée"), Role::Splint, Shape::default()); o.made_by = SOLID.into(); o.id };
    let shape: Shape = mesh.into();
    let o = case.get_mut(to).unwrap();
    (o.mesh, o.pose, o.visible) = (shape.clone(), pose, true);
    o.part = steps.map(|p| parts::Part { base: shape.clone(), ..p });
    parts::refresh(case, to)?;
    r.shape = shape;
    let say = summary(&r).0.join(" ; ");
    (m.id, m.blank, m.relief) = (to, false, Some(r));
    note(case, m);
    case.notes.insert(format!("allegement {to}"), crate::json::Data::save(&crate::case::Zones(Arc::new(zones))));
    case.get_mut(src_id).unwrap().visible = false;
    Ok(say)
}
/// Per vertex of the relieved base: 1 raised, 2 raised and left thin.
pub fn relieved(case: &Case, id: Id) -> Option<Vec<f32>> { <crate::case::Zones as crate::json::Data>::load(case.notes.get(&format!("allegement {id}"))?).ok().map(|z| z.0.to_vec()) }

/// (lines to show, something is to be looked at)
pub fn summary(r: &Relief) -> (Vec<String>, bool) {
    if r.area == 0.0 { return (vec!["Rien n'accroche à l'ouverture".into()], false); }
    let mut l = vec![format!("Allégé : {:.0} mm², {} mm au plus", r.area, fr(r.deepest, 2)), if r.last > 0.0 { format!("Accrochait jusqu'à {}°", fr(r.last, 1)) } else { "Marge seulement, rien n'accrochait".into() }];
    if let Some(t) = r.thinnest { l.push(format!("Épaisseur min. : {} mm", fr(t, 2))); }
    if r.thin_area > 0.0 { l.push(format!("Devenu mince (< {} mm) : {} mm²", fr(RELIEF_THIN, 1), fr(r.thin_area, 1))); }
    if r.stuck > RELIEF_TOUCH { l.push(format!("Reste {} mm (marge comprise) : la plaque y est trop mince", fr(r.stuck, 2))); }
    let warn = r.thin_area > 0.0 || r.stuck > RELIEF_TOUCH;
    (l, warn)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use kernel::repair::open_edges;

    /// Two horseshoes of round cusps, one above the other, meeting at a few places.
    pub fn arch_mesh(z: f64, side: f64, seed: f64) -> Mesh {
        let (nu, nv) = (360usize, 40usize);
        let mut v = vec![];
        for i in 0..=nu {
            let a = std::f64::consts::PI * (i as f64 / nu as f64);
            let c = DVec3::new(-26.0 * a.cos(), -40.0 * a.sin(), 0.0);
            let out = DVec3::new(-a.cos() / 26.0, -a.sin() / 40.0, 0.0).normalize();
            for j in 0..=nv {
                let t = j as f64 / nv as f64 * 2.0 - 1.0; // from the tongue to the cheek
                let half = 4.0 + 0.5 * (a * 14.0).cos();
                let cusp = 0.6 * (a * 28.0 + seed).cos() * (1.0 - t * t);
                let h = 8.0 * (1.0 - t.abs().powi(6)) + cusp;
                v.push((c + out * (t * half) + DVec3::Z * (z + side * h)).as_vec3());
            }
        }
        let at = |i: usize, j: usize| (i * (nv + 1) + j) as u32;
        let mut t = vec![];
        for i in 0..nu { for j in 0..nv { let (a, b, c, d) = (at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)); if side > 0.0 { t.extend([[a, c, b], [a, d, c]]) } else { t.extend([[a, b, c], [a, c, d]]) } } }
        Mesh::new(v, t)
    }
    pub fn splint_case() -> Case {
        let mut c = Case::default();
        let l = c.add("Empreinte du bas", Role::Scan, arch_mesh(-8.5, 1.0, 0.0)).id;
        let u = c.add("Empreinte du haut", Role::Scan, arch_mesh(8.4, -1.0, 1.0)).id;
        (c.occlusion.upper, c.occlusion.lower) = (Some(u), Some(l));
        for (id, z) in [(u, 3.2), (l, -3.2)] {
            for a in [0.25, 1.57, 2.9] {
                let o = c.get(id).unwrap();
                let from = DVec3::new(-26.0 * f64::cos(a), -40.0 * f64::sin(a), z);
                let p = o.nearest(from + DVec3::new(-f64::cos(a), -f64::sin(a), 0.0) * 6.0).0;
                cover_at(&mut c, p, id, None).unwrap();
            }
        }
        c
    }

    /// A tight turn: the rows of the block do not cross, and a gentle arch is left as it is.
    #[test]
    fn rows_do_not_cross_in_a_tight_turn() {
        for (radius, tight) in [(25.0, false), (6.0, true)] {
            // Straight, a quarter turn, straight.
            let q = radius * std::f64::consts::FRAC_PI_2;
            let (mut c, mut out) = (vec![], vec![]);
            for k in 0..=400 {
                let s = (40.0 + q) * k as f64 / 400.0;
                let a = ((s - 20.0) / radius).clamp(0.0, std::f64::consts::FRAC_PI_2);
                let turn = DVec3::new(a.sin(), 1.0 - a.cos(), 0.0) * radius;
                c.push(DVec3::X * s.min(20.0) + turn + DVec3::Y * (s - 20.0 - q).max(0.0));
                out.push(DVec3::new(a.sin(), -a.cos(), 0.0));
            }
            let (mut lin, mut buc) = (vec![12.0; c.len()], vec![5.0; c.len()]);
            let n = unfold(&c, out.clone(), &mut lin, &mut buc);
            assert_eq!(n == out, !tight);
            for i in 1..c.len() { assert!(((c[i] - n[i] * lin[i]) - (c[i - 1] - n[i - 1] * lin[i - 1])).dot(c[i] - c[i - 1]) > 0.0, "{radius} {i}"); }
            assert!(lin.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3), "no notch in the edge");
            assert!(!tight || lin.iter().zip(&n).zip(&out).all(|((l, n), o)| l * n.dot(*o) > 11.9 || n.dot(*o) < 0.7));
        }
    }

    #[test]
    fn slab_imprint_holes_and_wire() {
        let mut c = splint_case();
        c.splint.resolution = 0.25;
        assert!(up(&c).dot(DVec3::Z) > 0.999, "{}", up(&c));
        let l = line(&c).unwrap();
        assert!(l.length > 85.0 && l.length < 115.0, "{}", l.length);
        assert!(l.out[l.out.len() / 2].y < -0.95);
        build(&mut c, &Default::default()).unwrap();
        let flat = blank(&c).unwrap().mesh.volume();
        c.splint.imprint = true;
        build(&mut c, &Default::default()).unwrap();
        let b = blank(&c).unwrap();
        let i = made(&c, b.id).unwrap().info.clone();
        assert!(open_edges(&b.mesh.tris).is_empty() && b.mesh.volume() < flat * 0.6 && b.mesh.volume() > 0.0, "{} {flat}", b.mesh.volume());
        assert!(i.contact > 0.5 && !stale(&c), "{i:?}");
        let p = Progress::default();
        assert!(!stale(&crate::file::from_bytes(&crate::file::to_bytes(&c, &p).unwrap()).unwrap()), "opened again");
        // The clearance is respected on both sides, everywhere outside the contacts.
        let (u, d) = (c.at(c.occlusion.upper).unwrap(), c.at(c.occlusion.lower).unwrap());
        let n = b.mesh.verts.len() / 2;
        let inside = (0..n).step_by(7).filter(|k| b.mesh.verts[*k].distance(b.mesh.verts[*k + n]) > 0.05).filter(|k| {
            let (t, l) = (b.mesh.verts[*k], b.mesh.verts[*k + n]);
            u.mesh.hit(t - Vec3::Z * 40.0, Vec3::Z).is_some_and(|h| h.0 < 40.0 + 0.09) || d.mesh.hit(l + Vec3::Z * 40.0, -Vec3::Z).is_some_and(|h| h.0 < 40.0 + 0.09)
        }).count();
        assert_eq!(inside, 0);
        solidify(&mut c, &Default::default()).unwrap();
        let s = solids(&c)[0];
        let id = s.id;
        assert!(open_edges(&s.mesh.tris).is_empty() && !blank(&c).unwrap().visible && s.name == "Finale (solide)");
        assert!((s.mesh.volume() - blank(&c).unwrap().mesh.volume()).abs() < 0.5);
        kernel::solid::solid(&s.mesh, &DAffine3::IDENTITY).unwrap();
        // A wire hole towards the cheek; refused towards the tongue; needs a flange wide enough.
        let k = l.at.len() / 2;
        assert!(wire_hole(&mut c, id, l.at[k] - l.out[k] * 3.0).unwrap_err().contains("langue"));
        assert!(wire_hole(&mut c, id, l.at[k] + l.out[k] * 4.0).unwrap_err().contains("bord"));
        c.splint.buccal = 3.5;
        build(&mut c, &Default::default()).unwrap();
        solidify(&mut c, &Default::default()).unwrap();
        let id = solids(&c)[1].id;
        let before = c.get(id).unwrap().mesh.volume();
        wire_hole(&mut c, id, l.at[k] + l.out[k] * 4.0).unwrap();
        let o = c.get(id).unwrap();
        assert!(o.mesh.volume() < before - 5.0 && open_edges(&o.mesh.tris).is_empty(), "{} {before}", o.mesh.volume());
        c.splint.wire = 2.0;
        wire_resize(&mut c, id).unwrap();
        assert!(c.get(id).unwrap().mesh.volume() < before - 8.0);
        assert!(crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).is_ok());
    }

    #[test]
    fn cap_follows_the_clicked_line() {
        let mut c = splint_case();
        (c.splint.kind, c.splint.cap, c.splint.resolution, c.splint.imprint) = (Kind::Cap, c.occlusion.lower, 0.25, true);
        assert!(build(&mut c, &Default::default()).unwrap_err().contains("courbe"));
        c.splint.curve = (0..7).map(|k| { let a = 0.4 + k as f64 * 0.39; DVec3::new(-26.0 * f64::cos(a), -40.0 * f64::sin(a), 0.0) }).collect();
        assert!(!cap_on_upper(&c) && up(&c).z > 0.99);
        build(&mut c, &Default::default()).unwrap();
        solidify(&mut c, &Default::default()).unwrap();
        let s = solids(&c)[0];
        assert!(open_edges(&s.mesh.tris).is_empty() && s.name == "Chape (solide)" && s.mesh.max.z > 2.9 && s.mesh.min.z > -1.0);
        let q = arch_curve(&c.splint.curve, 10);
        assert!(q.iter().any(|p| p.distance(c.splint.curve[3]) < 1e-9) && q.windows(2).all(|w| w[0].distance(w[1]) < 2.5));
    }

    #[test]
    fn lower_teeth_leave_when_the_jaw_opens() {
        let mut c = splint_case();
        (c.splint.resolution, c.splint.imprint) = (0.25, true);
        build(&mut c, &Default::default()).unwrap();
        solidify(&mut c, &Default::default()).unwrap();
        let id = solids(&c)[0].id;
        assert!(relieve(&mut c, id, &Default::default()).unwrap_err().contains("condyles"));
        c.ortho.axis = Some([DVec3::new(-50.0, 60.0, 35.0), DVec3::new(50.0, 60.0, 35.0)]);
        relieve(&mut c, id, &Default::default()).unwrap();
        let o = solids(&c)[1];
        let r = made(&c, o.id).unwrap().relief.clone().unwrap();
        assert!(r.area > 1.0 && r.deepest > 0.05 && o.name.ends_with("allégée") && !c.get(id).unwrap().visible, "{r:?}");
        // At every opening, no tooth is left inside where the splint was thick enough.
        let (l, up) = (pieces(&c, false), up(&c));
        let n = o.mesh.normals();
        let pts: Vec<DVec3> = o.mesh.verts.iter().zip(n).filter(|(_, n)| n.z < -0.05).map(|(v, _)| v.as_dvec3()).collect();
        for a in [0.3, 1.0, 3.0, 8.0] {
            let h = heights(&l, &pts, up, &condyle::turn(c.ortho.axis.unwrap(), a));
            let worst = h.iter().copied().fold(f64::MIN, f64::max);
            assert!(worst < r.stuck + 0.06, "{a} {worst} {r:?}");
        }
        // Done again: from the original, the same copy.
        let (copy, before) = (o.id, o.mesh.volume());
        c.splint.relief = 0.0;
        relieve(&mut c, copy, &Default::default()).unwrap();
        assert!(solids(&c).len() == 2 && c.get(copy).unwrap().mesh.volume() > before);
    }
}
