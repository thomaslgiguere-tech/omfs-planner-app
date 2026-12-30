//! The upper arch in segments: where the teeth touch, the cuts between them midway between the roots, each segment
//! seated on its own, then the same cuts carried to the Le Fort's bone. Everything is worked out at position zero
//! (the arch before the seating); a segment's pose is its movement from there.
use crate::case::{Case, Id, Object, Role};
use crate::movement::{self, Preset};
use crate::params::*;
use crate::seating::{Arch, Job, Obstacle, Spring, turned};
use crate::{occlusion, record, registration};
use kernel::cloud::Cloud;
use kernel::glam::{DAffine3, DVec2, DVec3, Vec3};
use kernel::mesh::Tri;
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress, fit};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

record! {
    /// A contact point shared with a neighbour, in each segment's own coordinates.
    pub struct Shared { pub other: Id = 0, pub here: DVec3 = DVec3::ZERO, pub there: DVec3 = DVec3::ZERO }
}
record! {
    pub struct Segment {
        pub id: Id = 0,
        /// Holds the incisors: its angulation is kept whole.
        pub anterior: bool = false,
        /// %: how much its angulation is kept while seating.
        pub hold: f64 = SEG_HOLD_DEFAULT,
        pub start: DAffine3 = DAffine3::IDENTITY,
        /// Degrees turned by the last seating.
        pub turned: f64 = 0.0,
        pub contacts: Vec<Shared> = vec![],
    }
}
record! {
    /// A piece of the Le Fort's bone and its teeth; the number is the segment's, from 0.
    pub struct Bony { pub number: usize = 0, pub bone: Id = 0, pub teeth: Option<Id> = None }
}

pub const MAKER: &str = "Montage occlusal: segment";
pub const BONY_MAKER: &str = "Montage occlusal: os";

// --- The arch seen flat

#[derive(Clone)]
pub struct Frame { pub origin: DVec3, pub anterior: DVec3, pub left: DVec3, pub occlusal: DVec3 }
impl Frame {
    /// (left, anterior) and the height towards the cusps.
    pub(crate) fn flat(&self, p: DVec3) -> (DVec2, f64) { let r = p - self.origin; (DVec2::new(r.dot(self.left), r.dot(self.anterior)), r.dot(self.occlusal)) }
    pub fn flat2(&self, p: DVec3) -> DVec2 { self.flat(p).0 }
    pub(crate) fn dir(&self, q: DVec2) -> DVec3 { q.x * self.left + q.y * self.anterior }
    pub fn at(&self, q: DVec2, h: f64) -> DVec3 { self.origin + self.dir(q) + h * self.occlusal }
}

/// Two pieces of plane without thickness: between two teeth, tilted midway between their roots; then across the
/// palate, upright, to the midline cut.
#[derive(Clone)]
pub struct Cut {
    pub s: f64, right: bool, pub central: bool,
    pub point: DVec3, normal: DVec3, across: DVec3,
    q: DVec2, end: DVec2, m: DVec2,
    /// Narrowest gap between the two roots, mm.
    pub root_gap: Option<f64>,
}

pub struct Setup {
    pub frame: Frame,
    curve: Vec<DVec2>, tangent: Vec<DVec2>, s: Vec<f64>, near: Cloud, inner: DVec2, mid: f64, stop: f64,
    pub cuts: Vec<Cut>,
    /// The arch at position zero.
    pub mesh: Mesh,
    pub lines: Vec<Vec<[Vec3; 2]>>, pub midline: Vec<[Vec3; 2]>,
}

pub(crate) fn flat3(p: DVec2) -> Vec3 { Vec3::new(p.x as f32, p.y as f32, 0.0) }
fn mean(p: impl Iterator<Item = DVec3>) -> DVec3 { let (s, n) = p.fold((DVec3::ZERO, 0usize), |(s, n), p| (s + p, n + 1)); s / n.max(1) as f64 }
pub(crate) fn median(mut v: Vec<f64>, share: f64) -> f64 { if v.is_empty() { return 0.0; } v.sort_by(f64::total_cmp); let x = share * (v.len() - 1) as f64; let k = x as usize; v[k] + (v[(k + 1).min(v.len() - 1)] - v[k]) * x.fract() }
fn main_axes(p: &[DVec3]) -> [DVec3; 3] {
    let c = mean(p.iter().copied());
    let mut a = [[0.0; 3]; 3];
    for q in p { let d = (*q - c).to_array(); for i in 0..3 { for j in 0..3 { a[i][j] += d[i] * d[j]; } } }
    let e = fit::eigen(a);
    [0, 1, 2].map(|k| e[k].1.into())
}

/// `crown`, `gum`: points of the crowns and of the rest (palate).
fn frame(crown: &[DVec3], gum: &[DVec3], up: DVec3, incisor: Option<DVec3>) -> Frame {
    let origin = mean(crown.iter().copied());
    let [e1, e2, mut occlusal] = main_axes(crown);
    // The palate is on the other side of the cusps; without palate, the cusps of the upper arch point down.
    let away = if gum.len() > 100 { mean(gum.iter().copied()) - origin } else { up };
    if away.dot(occlusal) > 0.0 { occlusal = -occlusal; }
    let anterior = if let Some(i) = incisor { let d = i - origin; (d - d.dot(occlusal) * occlusal).normalize() } else {
        let p: Vec<DVec2> = crown.iter().step_by((crown.len() / 1500).max(1)).map(|p| DVec2::new((*p - origin).dot(e1), (*p - origin).dot(e2))).collect();
        let c = Cloud::new(p.iter().map(|q| flat3(*q)).collect());
        // The axis about which the arch is its own mirror image.
        let error = |a: DVec2| { let n = a.perp(); p.iter().map(|q| c.distance(flat3(*q - 2.0 * q.dot(n) * n)) as f64).sum::<f64>() };
        let a = if error(DVec2::X) <= error(DVec2::Y) { DVec2::X } else { DVec2::Y };
        let (sum, n) = p.iter().filter(|q| q.dot(a.perp()).abs() < SEG_MIDLINE_BAND).fold((0.0, 0), |(s, n), q| (s + q.dot(a), n + 1));
        let a = if n > 0 && sum < 0.0 { -a } else { a };
        a.x * e1 + a.y * e2
    };
    Frame { origin, anterior, left: anterior.cross(occlusal), occlusal }
}

/// Through the middle of the crowns, from the patient's right end to the left one.
pub(crate) fn arch_curve(p: &[DVec2]) -> (Vec<DVec2>, Vec<f64>) {
    let mut bins = vec![vec![]; 180];
    for q in p { bins[(((q.x.atan2(q.y).to_degrees() + 179.0) / 2.0).floor().clamp(0.0, 179.0)) as usize].push(*q); }
    let mut st: Vec<DVec2> = bins.into_iter().filter(|b| b.len() >= SEG_MIN_BIN_POINTS).map(|b| DVec2::new(median(b.iter().map(|q| q.x).collect(), 0.5), median(b.iter().map(|q| q.y).collect(), 0.5))).collect();
    if st.len() < 5 { return (vec![], vec![]); }
    for _ in 0..3 { let o = st.clone(); for i in 1..o.len() - 1 { st[i] = (o[i - 1] + 2.0 * o[i] + o[i + 1]) / 4.0; } }
    let mut s = vec![0.0];
    for w in st.windows(2) { s.push(s.last().unwrap() + w[0].distance(w[1])); }
    let all = *s.last().unwrap();
    let fine: Vec<f64> = (0..).map(|i| i as f64 * SEG_STEP).take_while(|x| *x < all).collect();
    let mut k = 0;
    let curve = fine.iter().map(|x| { while s[k + 1] < *x { k += 1; } st[k].lerp(st[k + 1], (x - s[k]) / (s[k + 1] - s[k]).max(1e-9)) }).collect();
    (curve, fine)
}

pub(crate) struct Points { pub flat: Vec<(DVec2, f64)>, pub normal: Vec<DVec2> }

/// At each place along the arch: how many surface points face along it, in a thin slice across it. Those are the
/// walls between two teeth: a slice through the middle of a tooth meets only its outline. `under`: how far below the
/// crowns' edge it is read, mm.
pub(crate) fn walls(curve: &[DVec2], tangent: &[DVec2], p: &Points, crown: &[(DVec2, f64)], under: f64) -> Vec<f64> {
    let sharp = SEG_WALL_ANGLE.to_radians().cos();
    curve.par_iter().zip(tangent).map(|(c, t)| {
        let n = t.perp();
        let near: Vec<f64> = crown.iter().filter(|(q, _)| { let d = *q - *c; d.dot(*t).abs() < 2.0 && d.dot(n).abs() < SEG_CROSS }).map(|x| x.1).collect();
        if near.len() < 3 { return 0.0; }
        let gum = median(near, 0.02);
        p.flat.iter().zip(&p.normal).filter(|((q, h), m)| { let d = *q - *c; d.dot(*t).abs() < SEG_SLAB && d.dot(n).abs() < SEG_CROSS && *h > gum - under && m.dot(*t).abs() > sharp * m.length().max(1e-9) }).count() as f64
    }).collect()
}

/// Clear peaks of the walls' signal, away from the ends: the contacts. No assumption on the width of the teeth.
pub(crate) fn contacts(s: &[f64], all: &[Vec<f64>], mid: f64) -> Vec<f64> {
    let n = s.len();
    let mut score = vec![0.0; n];
    for w in all {
        let m = w.iter().sum::<f64>() / n as f64;
        let sd = (w.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n as f64).sqrt();
        if sd > 0.0 { for (a, b) in score.iter_mut().zip(w) { *a += (b - m) / sd; } }
    }
    let k = (SEG_SMOOTH / SEG_STEP) as usize;
    let score: Vec<f64> = (0..n).map(|i| score[i.saturating_sub(k)..(i + k + 1).min(n)].iter().sum::<f64>() / (2 * k + 1) as f64).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| score[*b].total_cmp(&score[*a]));
    let gap = (SEG_MIN_GAP / SEG_STEP) as usize;
    let mut taken: Vec<usize> = vec![];
    for i in order {
        if score[i] < SEG_PEAK { break; }
        if s[i] > s[0] + SEG_END_MARGIN && s[i] < s[n - 1] - SEG_END_MARGIN && taken.iter().all(|j| i.abs_diff(*j) > gap) { taken.push(i); }
    }
    let mut out: Vec<f64> = taken.into_iter().map(|i| s[i]).collect();
    if !out.is_empty() && out.iter().all(|x| (x - mid).abs() > SEG_MIDLINE_SEARCH) { out.push(mid); }
    out.sort_by(f64::total_cmp);
    out
}

/// Direction of the curve, averaged over this many mm either side.
pub(crate) fn tangents(curve: &[DVec2], span: f64) -> Vec<DVec2> {
    let (k, n) = ((span / SEG_STEP) as usize, curve.len());
    (0..n).map(|i| (curve[(i + k).min(n - 1)] - curve[i.saturating_sub(k)]).normalize_or_zero()).collect()
}

impl Setup {
    fn station(&self, q: DVec2) -> usize { self.near.nearest(flat3(q), f32::MAX).map_or(0, |x| x.0 as usize) }
    /// How far inside the middle of the crowns, towards the palate.
    fn inside(&self, q: DVec2) -> f64 { let i = self.station(q); let n = self.tangent[i].perp(); (q - self.curve[i]).dot(if n.dot(self.inner - self.curve[i]) < 0.0 { -n } else { n }) }

    fn new(mesh: Mesh, crown: &[f32], teeth: Option<&Mesh>, incisor: Option<DVec3>, up: DVec3) -> Result<Setup, String> {
        let is = |i: usize| crown.len() != mesh.verts.len() || crown[i] > 0.5;
        // The teeth read on the scan itself; the crowns painted for the registration, when the scan does not say.
        let row = crate::row::of(&mesh, up);
        let is = |i: usize| row.as_ref().map_or_else(|| is(i), |r| r.crown[i]);
        let (mut c, mut gum) = (vec![], vec![]);
        for (i, v) in mesh.verts.iter().enumerate() { if is(i) { c.push(v.as_dvec3()) } else { gum.push(v.as_dvec3()) } }
        if c.len() < 1000 { return Err("Trop peu de couronnes sur cette empreinte pour trouver les dents".into()); }
        let f = row.as_ref().map_or_else(|| frame(&c, &gum, up, incisor), |r| r.frame.clone());
        let flat = |m: &Mesh, keep: &dyn Fn(usize) -> bool| { let mut p = Points { flat: vec![], normal: vec![] }; for (i, (v, n)) in m.verts.iter().zip(m.normals()).enumerate() { if keep(i) { p.flat.push(f.flat(v.as_dvec3())); let n = n.as_dvec3(); p.normal.push(DVec2::new(n.dot(f.left), n.dot(f.anterior))); } } p };
        let scan = flat(&mesh, &is);
        let (curve, s) = row.as_ref().map_or_else(|| arch_curve(&scan.flat.iter().map(|x| x.0).collect::<Vec<_>>()), |r| (r.curve.clone(), r.s.clone()));
        if curve.len() < 40 { return Err("La forme de l'arcade n'a pas été reconnue".into()); }
        let n = curve.len();
        let tangent = tangents(&curve, SEG_TANGENT_SPAN);
        let t = teeth.map(|t| flat(t, &|_| true));
        let mut signal = vec![walls(&curve, &tangent, &scan, &scan.flat, SEG_ROOT_DEPTH)];
        if let Some(t) = &t { signal.push(walls(&curve, &tangent, t, &scan.flat, SEG_ROOT_DEPTH)); }
        let m = (0..n).min_by(|a, b| { let v = |i: &usize| curve[*i].x.abs() + if curve[*i].y < 0.0 { 1000.0 } else { 0.0 }; v(a).total_cmp(&v(b)) }).unwrap();
        let found = row.as_ref().map_or_else(|| contacts(&s, &signal, s[m]), |r| r.between.iter().map(|b| b.s).collect());
        let turn: Vec<f64> = row.as_ref().map_or_else(|| vec![0.0; found.len()], |r| r.between.iter().map(|b| b.turn).collect());
        let front: Vec<f64> = scan.flat.iter().filter(|(q, _)| q.x.abs() < SEG_MIDLINE_BAND && q.y > 0.0).map(|x| x.0.y).collect();
        let stop = if front.is_empty() { curve[m].y - 8.0 } else { front.into_iter().fold(f64::MAX, f64::min) } - SEG_STOP_BEHIND;
        let mut out = Setup { near: Cloud::new(curve.iter().map(|q| flat3(*q)).collect()), inner: DVec2::new(0.0, curve.iter().map(|q| q.y).sum::<f64>() / n as f64), mid: s[m], frame: f, curve, tangent, s, stop, cuts: vec![], mesh, lines: vec![], midline: vec![] };
        // Height of the middle of the crowns along the arch: where a cut's plane turns.
        let mut heights = vec![vec![]; n];
        for (q, h) in &scan.flat { heights[out.station(*q)].push(*h); }
        let mut last = 0.0;
        let middle: Vec<f64> = heights.into_iter().map(|h| { if !h.is_empty() { last = median(h, 0.5); } last }).collect();
        let roots: Option<Vec<DVec3>> = teeth.map(|t| t.verts.iter().map(|v| v.as_dvec3()).collect());
        let ends: Vec<f64> = std::iter::once(out.s[0]).chain(found.iter().copied()).chain([out.s[n - 1]]).collect();
        let axes: Vec<DVec3> = roots.as_ref().map_or_else(|| vec![out.frame.occlusal; ends.len() - 1], |t| out.long_axes(t, &ends));
        out.cuts = found.iter().enumerate().map(|(k, at)| out.cut(*at, turn[k], axes[k] + axes[k + 1], &middle, roots.as_deref())).collect();
        out.midline = out.midline_drawing(false);
        out.lines = out.cuts.par_iter().map(|c| out.drawing(c)).collect();
        Ok(out)
    }

    /// Long axis of each tooth between two contacts, from its crown and root on the CBCT.
    fn long_axes(&self, teeth: &[DVec3], cuts: &[f64]) -> Vec<DVec3> {
        let place: Vec<(f64, f64)> = teeth.par_iter().map(|p| { let q = self.frame.flat(*p).0; let i = self.station(q); (self.s[i], q.distance(self.curve[i])) }).collect();
        cuts.windows(2).map(|w| {
            let margin = 0.2 * (w[1] - w[0]);
            let p: Vec<DVec3> = teeth.iter().zip(&place).filter(|(_, (s, d))| *s > w[0] + margin && *s < w[1] - margin && *d < SEG_CROSS).map(|x| *x.0).collect();
            if p.len() < 50 { return self.frame.occlusal; }
            let a = main_axes(&p)[0];
            let a = if a.dot(self.frame.occlusal) > 0.0 { a } else { -a };
            if a.dot(self.frame.occlusal) > SEG_AXIS_MIN_COS { a } else { self.frame.occlusal }
        }).collect()
    }

    fn cut(&self, at: f64, turn: f64, axis: DVec3, middle: &[f64], roots: Option<&[DVec3]>) -> Cut {
        let i = self.s.partition_point(|x| *x < at).min(self.s.len() - 1);
        let (p, t) = (self.curve[i] + self.tangent[i] * (at - self.s[i]), self.tangent[i]);
        let left = at > self.mid;
        let away = if left { t } else { -t };
        let u = DVec2::from_angle(-turn).rotate(t.perp());
        let u = if u.dot(self.inner - p) < 0.0 { -u } else { u };
        let point = self.frame.at(p, middle[i]);
        let b = axis.normalize();
        let mut across = self.frame.dir(u);
        across = (across - across.dot(b) * b).normalize();
        let away3 = self.frame.dir(away);
        let face = |n: DVec3| if n.dot(away3) < 0.0 { -n } else { n };
        let mut normal = face(across.cross(b));
        let mut root_gap = None;
        if let Some((n, gap)) = roots.and_then(|r| between_roots(point, normal, across, self.frame.occlusal, r)) {
            (normal, root_gap) = (face(n), Some(gap));
            across = (across - across.dot(normal) * normal).normalize();
        }
        let q = p + u * SEG_REACH_IN;
        let end = DVec2::new(0.0, q.y.min(self.stop));
        let m = (end - q).perp().normalize_or_zero();
        Cut { s: at, right: !left, central: p.x.abs() < SEG_MIDLINE_BAND && (at - self.mid).abs() < SEG_MIDLINE_SEARCH, point, normal, across, q, end, m: if m.dot(away) < 0.0 { -m } else { m }, root_gap }
    }

    /// Beyond this cut, away from the midline? Never the other half of the palate.
    fn beyond(&self, c: &Cut, p: DVec3, q: DVec2, inside: f64) -> bool {
        if q.y <= self.stop && (q.x > 0.0) == c.right && q.x != 0.0 { return false; }
        if inside <= SEG_REACH_IN { (p - c.point).dot(c.normal) > 0.0 } else { (q - c.q).dot(c.m) > 0.0 }
    }

    pub fn chosen(&self, at: &[f64]) -> Vec<&Cut> { self.cuts.iter().filter(|c| at.iter().any(|x| (x - c.s).abs() < 1e-3)).collect() }

    fn drawing(&self, c: &Cut) -> Vec<[Vec3; 2]> {
        if c.central { return self.midline_drawing(true); }
        let mid = |e: &[Vec3; 2]| ((e[0] + e[1]) / 2.0).as_dvec3();
        let mut out = self.mesh.section(c.normal.as_vec3(), c.normal.dot(c.point) as f32);
        out.retain(|e| { let u = (mid(e) - c.point).dot(c.across); u > -SEG_REACH_OUT && u < SEG_REACH_IN });
        let w = c.end - c.q;
        let n = self.frame.dir(w.perp());
        if n.length() > 1e-6 {
            let n = n.normalize();
            let mut more = self.mesh.section(n.as_vec3(), n.dot(self.frame.at(c.q, 0.0)) as f32);
            more.retain(|e| { let f = (self.frame.flat(mid(e)).0 - c.q).dot(w) / w.length_squared(); f > 0.0 && f < 1.0 });
            out.extend(more);
        }
        out
    }
    fn midline_drawing(&self, through: bool) -> Vec<[Vec3; 2]> {
        let f = &self.frame;
        let mut out = self.mesh.section(f.left.as_vec3(), f.left.dot(f.origin) as f32);
        out.retain(|e| ((((e[0] + e[1]) / 2.0).as_dvec3() - f.origin).dot(f.anterior) > self.stop) == through);
        out
    }
}

/// The cut turned about the contact point so as to pass midway between the two roots that face each other.
fn between_roots(point: DVec3, mut normal: DVec3, across: DVec3, cusps: DVec3, roots: &[DVec3]) -> Option<(DVec3, f64)> {
    let near: Vec<DVec3> = roots.iter().map(|p| *p - point).filter(|p| p.length() < 25.0).collect();
    let mut gap = f64::MAX;
    for _ in 0..2 { // once more with the plane found, which tells the roots apart
        let up = { let u = normal.cross(across); if u.dot(cusps) > 0.0 { u } else { -u } };
        let p: Vec<(f64, f64)> = near.iter().filter(|p| p.dot(across).abs() < SEG_ROOT_ACROSS && p.dot(normal).abs() < SEG_ROOT_REACH).map(|p| (p.dot(normal), p.dot(up))).collect();
        let mut a = [[0.0; 3]; 3];
        let mut n = 0;
        gap = f64::MAX;
        let mut level = SEG_ROOT_LEVELS[0];
        while level < SEG_ROOT_LEVELS[1] {
            let here: Vec<f64> = p.iter().filter(|x| (x.1 + level).abs() < SEG_ROOT_STEP / 2.0).map(|x| x.0).collect();
            let (before, after): (Vec<f64>, Vec<f64>) = here.into_iter().filter(|x| *x != 0.0).partition(|x| *x < 0.0);
            if before.len() >= 3 && after.len() >= 3 {
                let (b, c) = (before.into_iter().fold(f64::MIN, f64::max), after.into_iter().fold(f64::MAX, f64::min));
                let v = (-level * up + (b + c) / 2.0 * normal).to_array();
                for i in 0..3 { for j in 0..3 { a[i][j] += v[i] * v[j]; } }
                gap = gap.min(c - b);
                n += 1;
            }
            level += SEG_ROOT_STEP;
        }
        if n < 2 { return None; }
        let d: DVec3 = fit::eigen(a)[0].1.into();
        let new = (across - across.dot(d) * d).normalize().cross(d);
        normal = if new.dot(normal) > 0.0 { new } else { -new };
    }
    Some((normal, gap))
}

// --- Which segment a point belongs to

/// The chosen cuts, ready to sort points. Segments are numbered from the patient's right.
pub struct Sorter<'a> { s: &'a Setup, right: Vec<&'a Cut>, left: Vec<&'a Cut>, central: bool }

impl<'a> Sorter<'a> {
    pub fn new(s: &'a Setup, at: &[f64]) -> Self {
        let cuts = s.chosen(at);
        let mut right: Vec<&Cut> = cuts.iter().filter(|c| c.right && !c.central).copied().collect();
        right.reverse(); // from the midline out
        Self { s, right, left: cuts.iter().filter(|c| !c.right && !c.central).copied().collect(), central: cuts.iter().any(|c| c.central) }
    }
    pub fn count(&self) -> usize { self.right.len() + self.left.len() + 1 + self.central as usize }
    pub fn of(&self, p: DVec3) -> usize {
        let q = self.s.frame.flat(p).0;
        let inside = self.s.inside(q);
        let last = |l: &[&Cut]| l.iter().rposition(|c| self.s.beyond(c, p, q, inside)).map(|i| i + 1);
        let n = self.right.len();
        if let Some(j) = last(&self.right) { return n - j; }
        if let Some(j) = last(&self.left) { return n + self.central as usize + j; }
        n + (self.central && q.x >= 0.0) as usize
    }
    /// Where the edge a-b, whose ends are in two segments, meets the sheet between them: fraction from a.
    fn meets(&self, a: DVec3, b: DVec3) -> f64 {
        let f = &self.s.frame;
        let (qa, qb) = (f.flat(a).0, f.flat(b).0);
        let (ia, ib) = (self.s.inside(qa), self.s.inside(qb));
        let v = |c: &Cut, p: DVec3, q: DVec2, i: f64| if i <= SEG_REACH_IN { (p - c.point).dot(c.normal) } else { (q - c.q).dot(c.m) };
        // On the midline, the two ends are also on either side of a cut, without its sheet passing between them.
        let (x, y) = self.right.iter().chain(&self.left).filter(|c| self.s.beyond(c, a, qa, ia) != self.s.beyond(c, b, qb, ib))
            .map(|c| (v(c, a, qa, ia), v(c, b, qb, ib))).find(|(x, y)| x * y <= 0.0).unwrap_or((qa.x, qb.x));
        if x == y { 0.5 } else { (x / (x - y)).clamp(0.0, 1.0) }
    }

    /// A surface (at position zero) in one part per segment, cut without thickness: the triangles crossed are split
    /// on the sheets, nothing is removed.
    pub fn split(&self, m: &Mesh) -> Vec<Mesh> {
        let of: Vec<usize> = m.verts.par_iter().map(|v| self.of(v.as_dvec3())).collect();
        let mut verts = m.verts.clone();
        let mut new = HashMap::<(u32, u32), u32>::new();
        let mut tris: Vec<Tri> = vec![];
        for t in &m.tris {
            let mut mid = [None; 3];
            for k in 0..3 {
                let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                if of[a as usize] == of[b as usize] { continue; }
                mid[k] = Some(*new.entry((a, b)).or_insert_with(|| { let (p, q) = (m.verts[a as usize], m.verts[b as usize]); verts.push(p.lerp(q, self.meets(p.as_dvec3(), q.as_dvec3()) as f32)); verts.len() as u32 - 1 }));
            }
            match mid {
                [None, None, None] => tris.push(*t),
                [Some(x), Some(y), Some(z)] => tris.extend([[t[0], x, z], [t[1], y, x], [t[2], z, y], [x, y, z]]),
                _ => for k in 0..3 { // the corner between the two edges cut
                    if let (Some(x), Some(z)) = (mid[k], mid[(k + 2) % 3]) { let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]); tris.extend([[a, x, z], [x, b, c], [x, c, z]]); }
                },
            }
        }
        let all = Mesh::new(verts, tris);
        let of: Vec<usize> = (0..all.tris.len() as u32).into_par_iter().map(|t| { let [a, b, c] = all.corners(t); self.of(((a + b + c) / 3.0).as_dvec3()) }).collect();
        (0..self.count()).into_par_iter().map(|k| all.part(|t| of[t as usize] == k).0).collect()
    }

    /// Closed surface around the side of segment k within a box, its walls on the sheets, moved in by half the saw.
    fn cutter(&self, k: usize, min: DVec3, max: DVec3, shift: f64, kerf: f64) -> Option<Mesh> {
        let h = BONY_GRID_STEP;
        let from = min - DVec3::splat((2.0 + shift) * h);
        let n = ((max - from) / h).ceil().as_uvec3().to_array().map(|x| x as usize + 3);
        let at = |i: [usize; 3]| from + DVec3::new(i[0] as f64, i[1] as f64, i[2] as f64) * h;
        let key = |i: [usize; 3]| (i[2] * n[1] + i[1]) * n[0] + i[0];
        let split = |i: usize| [i % n[0], i / n[0] % n[1], i / n[0] / n[1]];
        let edge = |i: [usize; 3]| (0..3).any(|d| i[d] == 0 || i[d] == n[d] - 1);
        let of: Vec<bool> = (0..n[0] * n[1] * n[2]).into_par_iter().map(|i| { let i = split(i); !edge(i) && self.of(at(i)) == k }).collect();
        // One vertex per cube the border crosses, at the mean of the crossings of its edges.
        let mut cubes = HashMap::<usize, (DVec3, u32, u32)>::new();
        let mut quads = vec![];
        for d in 0..3 { for i in 0..of.len() {
            let a = split(i);
            if a[d] + 1 >= n[d] { continue; }
            let mut b = a;
            b[d] += 1;
            if of[i] == of[key(b)] { continue; }
            let p = if edge(a) || edge(b) { (at(a) + at(b)) / 2.0 } else { at(a).lerp(at(b), self.meets(at(a), at(b))) };
            let (e, f) = ((d + 1) % 3, (d + 2) % 3);
            let mut ring = [(1, 1), (0, 1), (0, 0), (1, 0)].map(|(x, y)| { let mut c = a; c[e] -= x; c[f] -= y; key(c) });
            for c in ring { let l = cubes.len() as u32; let x = cubes.entry(c).or_insert((DVec3::ZERO, 0, l)); x.0 += p; x.1 += 1; }
            if !of[i] { ring.reverse(); }
            quads.push(ring);
        } }
        if quads.is_empty() { return None; }
        let mut verts = vec![Vec3::ZERO; cubes.len()];
        for (p, n, i) in cubes.values() { verts[*i as usize] = (*p / *n as f64).as_vec3(); }
        let tris: Vec<Tri> = quads.iter().flat_map(|r| { let r = r.map(|c| cubes[&c].2); [[r[0], r[1], r[2]], [r[0], r[2], r[3]]] }).collect();
        let normals = kernel::mesh::vertex_normals(&verts, &tris);
        for (v, n) in verts.iter_mut().zip(normals) { *v -= n * (kerf / 2.0) as f32; }
        Some(Mesh::new(verts, tris))
    }
}

// --- In the case

type Key = (u64, u64, [f64; 12], [f64; 12], Option<DVec3>, usize);
static LAST: Mutex<Option<(Key, Arc<Setup>)>> = Mutex::new(None);

fn cbct(case: &Case, scan: Id) -> Option<(&Object, DAffine3)> { case.at(registration::partners(case, scan).0).filter(|t| t.role == Role::Teeth).map(|t| (t, movement::preop(case, t))) }
fn key(case: &Case) -> Option<Key> {
    let u = case.at(case.occlusion.upper)?;
    let teeth = cbct(case, u.id);
    let crowns = case.registrations.iter().find(|r| r.scan == u.id).filter(|r| !r.crowns.0.is_empty()).map_or(0, |r| Arc::as_ptr(&r.crowns.0) as usize);
    Some((u.mesh.uid, teeth.as_ref().map_or(0, |t| t.0.mesh.uid), occlusion::start(case)?.to_cols_array(), teeth.as_ref().map_or([0.0; 12], |t| t.1.to_cols_array()), case.mark("UI"), crowns))
}
/// The analysis of the upper arch at its position zero (the last one is kept).
pub fn setup(case: &Case) -> Result<Arc<Setup>, String> {
    if let Some(s) = ready(case) { return Ok(s); }
    let u = case.need(case.occlusion.upper, "l'empreinte du haut")?;
    let (key, zero) = (key(case).unwrap(), occlusion::start(case).unwrap());
    let crowns = registration::of(case, u.id).crowns;
    let teeth = cbct(case, u.id);
    let placed = teeth.map(|(t, p)| t.mesh.moved(&p));
    let s = Arc::new(Setup::new(u.mesh.moved(&zero), &crowns.0, placed.as_ref(), case.mark("UI"), case.axes()[2])?);
    *LAST.lock().unwrap() = Some((key, s.clone()));
    Ok(s)
}

/// The analysis if it is already done, whatever moved since.
pub fn ready(case: &Case) -> Option<Arc<Setup>> { let k = key(case)?; LAST.lock().unwrap().as_ref().filter(|l| l.0 == k).map(|l| l.1.clone()) }

/// Movement of the whole arch since position zero.
pub fn motion(case: &Case) -> DAffine3 { match (case.at(case.occlusion.upper), occlusion::start(case)) { (Some(u), Some(s)) => u.pose * s.inverse(), _ => DAffine3::IDENTITY } }

pub fn toggle(case: &mut Case, at: f64) -> Result<(), String> {
    if case.occlusion.split() { return Err("Recollez d'abord les segments pour changer les traits".into()); }
    let l = &mut case.occlusion.cuts;
    match l.iter().position(|x| (x - at).abs() < 1e-3) { Some(k) => { l.remove(k); } None => { l.push(at); l.sort_by(f64::total_cmp); } }
    Ok(())
}

pub fn split(case: &mut Case) -> Result<String, String> {
    if case.occlusion.split() { return Err("L'arcade est déjà en segments".into()); }
    let s = setup(case)?;
    if s.chosen(&case.occlusion.cuts).is_empty() { return Err("Choisissez d'abord au moins un trait".into()); }
    let sorter = Sorter::new(&s, &case.occlusion.cuts);
    let now = motion(case);
    let upper = case.occlusion.upper.unwrap();
    occlusion::hold_start(case, upper);
    let front = s.curve[s.s.partition_point(|x| *x < s.mid).min(s.s.len() - 1)];
    let fronts = [-1.0, 1.0].map(|x| sorter.of(s.frame.at(DVec2::new(x, front.y), 0.0)));
    let mut by = HashMap::new();
    let mut out = vec![];
    for (k, m) in sorter.split(&s.mesh).into_iter().enumerate() {
        if m.is_empty() { continue; }
        let o = case.add(&format!("Segment {}", k + 1), Role::Scan, m);
        (o.made_by, o.of, o.pose) = (MAKER.into(), Some(upper), now);
        let [r, g, b, _] = SEG_COLOURS[k % SEG_COLOURS.len()];
        o.color = [r, g, b, 1.0];
        let anterior = fronts.contains(&k);
        by.insert(k, out.len());
        out.push(Segment { id: o.id, anterior, hold: if anterior { 100.0 } else { SEG_HOLD_DEFAULT }, start: now, ..Default::default() });
    }
    // The contact point of each cut belongs to both its segments: the curve of the arch goes through them.
    for c in s.chosen(&case.occlusion.cuts) {
        let d = 0.3 * if c.central { s.frame.left } else { c.normal };
        let (Some(a), Some(b)) = (by.get(&sorter.of(c.point - d)), by.get(&sorter.of(c.point + d))) else { continue };
        if a == b { continue; }
        for (x, y) in [(*a, *b), (*b, *a)] { let other = out[y].id; out[x].contacts.push(Shared { other, here: c.point, there: c.point }); }
    }
    let n = out.len();
    case.occlusion.segments = out;
    case.occlusion.record = None;
    case.get_mut(upper).unwrap().visible = false;
    Ok(format!("{n} segments, numérotés de la droite vers la gauche du patient"))
}

pub fn unsplit(case: &mut Case) {
    remove_bony(case);
    for s in std::mem::take(&mut case.occlusion.segments) { case.remove(s.id); }
    case.occlusion.record = None;
    if let Some(u) = case.occlusion.upper && let Some(o) = case.get_mut(u) { o.visible = true; }
}
pub fn back(case: &mut Case, id: Id) { if let Some(s) = case.occlusion.segments.iter_mut().find(|s| s.id == id) { s.turned = 0.0; let p = s.start; case.get_mut(id).unwrap().pose = p; } }

pub fn seat(case: &mut Case, id: Id, curve: bool, p: &Progress) -> Result<String, String> {
    let l = case.need(case.occlusion.lower, "l'empreinte du bas")?;
    let s = case.occlusion.segments.iter().find(|s| s.id == id).ok_or("Ce n'est pas un segment de l'arcade")?;
    if curve && s.contacts.is_empty() { return Err("Ce segment n'a pas de voisin".into()); }
    let o = case.get(id).unwrap();
    let others: Vec<(Arch, &Object)> = case.occlusion.segments.iter().filter(|x| x.id != id).filter_map(|x| case.get(x.id)).filter(|x| x.visible).map(|x| (Arch::new(&x.mesh), x)).collect();
    let (low, me) = (Arch::new(&l.mesh), Arch::new(&o.mesh));
    let reach = |from: &Mesh, m: DAffine3, to: &Arch| {
        let l: Vec<DVec3> = from.verts.par_iter().map(|v| v.as_dvec3()).filter(|v| to.mesh.nearest_within(m.transform_point3(*v).as_vec3(), SEG_NEIGHBOUR_REACH as f32).is_some()).collect();
        let n = l.len().min(SEG_NEIGHBOUR_POINTS);
        (0..n).map(|i| l[i * l.len() / n]).collect::<Vec<_>>()
    };
    let obstacles: Vec<Obstacle> = others.iter().map(|(a, x)| Obstacle { arch: a, pose: x.pose, theirs: reach(&x.mesh, o.pose.inverse() * x.pose, &me), mine: reach(&o.mesh, x.pose.inverse() * o.pose, a) }).filter(|o| !o.theirs.is_empty() || !o.mine.is_empty()).collect();
    let limit = if s.anterior { case.occlusion.anterior } else { case.occlusion.posterior };
    let up = case.axes()[2];
    let h = s.hold / 100.0;
    let springs: Vec<Spring> = if curve { s.contacts.iter().filter_map(|c| Some(Spring { mobile: c.here, fixed: case.get(c.other)?.pose.transform_point3(c.there), weight: 1.0 })).collect() } else { vec![] };
    let job = Job {
        fixed: &low, fixed_pose: l.pose, mobile: &me, fixed_zone: None, mobile_zone: None, limits: [limit; 2], release: 1.0,
        share: if springs.is_empty() { 0.0 } else { SEG_CURVE_SHARE }, springs,
        hold: (h > 0.0 && h < 0.999).then(|| (SEG_HOLD_STIFFNESS * h / (1.0 - h), o.pose.matrix3)),
        free: (h >= 0.999).then(|| (3..6).map(|i| std::array::from_fn(|k| (k == i) as u8 as f64)).collect()),
        obstacles, open: None,
    };
    let mut pose = o.pose;
    job.clear(&mut pose);
    let mut steps = 0;
    let mut settle = |pose: &mut DAffine3| -> Result<bool, String> {
        for round in 0..SEG_RESEAT_ROUNDS {
            // Against a neighbour, a step can look worse for a moment and stop the search too soon: started again.
            let before = pose.translation;
            let (n, ok) = job.seat(pose, &mut vec![], p)?;
            steps += n;
            if round + 1 == SEG_RESEAT_ROUNDS || job.obstacles.is_empty() || (round > 0 && pose.translation.distance(before) < SEG_RESEAT_STILL) { return Ok(ok); }
        }
        Ok(false)
    };
    let mut ok = settle(&mut pose)?;
    // Wedged between a neighbour and the lower teeth: lifted clear of them, then down again. The best one is kept.
    let mut deep = job.deepest(&pose);
    for _ in 0..SEG_RESEAT_ROUNDS {
        if deep <= limit + OCC_LIMIT_MARGIN { break; }
        let mut other = pose;
        other.translation += up * (deep + 1.0);
        job.clear(&mut other);
        let fine = settle(&mut other)?;
        let d = job.deepest(&other);
        if d >= deep { break; }
        (pose, ok, deep) = (other, fine, d);
    }
    // Already in a better place than the one found: it stays there.
    if !curve { let (was, now) = (job.contact(&o.pose), job.contact(&pose)); if was.1 <= OCC_LIMIT_MARGIN && was.0 > now.0 { (pose, ok) = (o.pose, true); } }
    let angle = turned(&pose.matrix3, &o.pose.matrix3).length().to_degrees();
    let said = format!("{} assis en {steps} étapes : rotation {angle:.1}°, chevauchement max {:.2} mm{}", o.name, deep, if ok { "" } else { " ; pas tout à fait stable" }).replace('.', ",");
    case.get_mut(id).unwrap().pose = pose;
    case.occlusion.segments.iter_mut().find(|s| s.id == id).unwrap().turned = angle;
    Ok(said)
}

// --- The same cuts on the bone

pub fn remove_bony(case: &mut Case) {
    let old = std::mem::take(&mut case.occlusion.bony);
    if old.is_empty() { return; }
    for b in old { case.remove(b.bone); if let Some(t) = b.teeth { case.remove(t); } }
    if let Some((bone, teeth)) = sources(case) { for id in std::iter::once(bone).chain(teeth) { case.get_mut(id).unwrap().visible = true; } }
}
fn sources(case: &Case) -> Option<(Id, Option<Id>)> {
    let l = movement::segment(case, Preset::Lefort)?;
    Some((l.id, l.movement.as_ref()?.followers.iter().filter_map(|f| case.get(f.0)).find(|o| o.role == Role::Teeth && o.made_by != BONY_MAKER).map(|o| o.id)))
}

pub fn carry(case: &mut Case, p: &Progress) -> Result<String, String> {
    if !case.occlusion.split() { return Err("Séparez d'abord le montage en segments".into()); }
    remove_bony(case);
    let (bone, teeth) = sources(case).ok_or("Séparez d'abord le Le Fort I (Ostéotomies orthognathiques)")?;
    p.say("Report des traits sur l'os");
    let s = setup(case)?;
    let sorter = Sorter::new(&s, &case.occlusion.cuts);
    let cut = |id: Id, kerf: f64| -> Result<Vec<(usize, Mesh)>, String> {
        let o = case.get(id).unwrap();
        let zero = movement::preop(case, o);
        let placed = o.mesh.moved(&zero);
        let whole = solid::solid(&placed, &DAffine3::IDENTITY)?;
        (0..sorter.count()).into_par_iter().map(|k| {
            p.check()?;
            let mut last = Ok(None);
            for shift in [0.0, 0.37, 0.61] { // the grid of the cutter can fall badly once
                let Some(c) = sorter.cutter(k, placed.min.as_dvec3(), placed.max.as_dvec3(), shift, kerf) else { return Ok(None) };
                last = solid::solid(&c, &DAffine3::IDENTITY).and_then(|c| whole.apply(Op::Intersection, &c)).and_then(|c| c.finish()).map(|c| (!c.mesh.is_empty()).then_some((k, c.mesh)));
                if last.is_ok() { break; }
            }
            last
        }).collect::<Result<Vec<_>, String>>().map(|l| l.into_iter().flatten().collect())
    };
    let bones = cut(bone, ORTHO_KERF)?;
    p.set(0.6);
    let crowns = match teeth {
        None => vec![],
        // Teeth that cannot be closed are cut as an open surface.
        Some(t) => cut(t, 0.0).or_else(|e| { p.check()?; let o = case.get(t).unwrap(); let l: Vec<_> = sorter.split(&o.mesh.moved(&movement::preop(case, o))).into_iter().enumerate().filter(|x| !x.1.is_empty()).collect(); if l.is_empty() { Err(e) } else { Ok(l) } })?,
    };
    let mut crowns: HashMap<usize, Mesh> = crowns.into_iter().collect();
    let mut made = vec![];
    for (k, m) in bones {
        let [r, g, b, _] = SEG_COLOURS[k % SEG_COLOURS.len()];
        let mut add = |name: String, role: Role, m: Mesh, from: Id| { let o = case.add(&name, role, m); (o.made_by, o.of, o.color, o.locked) = (BONY_MAKER.into(), Some(from), [r, g, b, 1.0], true); o.id };
        let id = add(format!("Le Fort segment {}", k + 1), Role::Segment, m, bone);
        let t = crowns.remove(&k).map(|m| add(format!("Dents du haut segment {}", k + 1), Role::Teeth, m, teeth.unwrap()));
        made.push(Bony { number: k, bone: id, teeth: t });
    }
    if made.is_empty() { return Err("Aucun segment osseux : les traits ne touchent pas l'os du Le Fort".into()); }
    for id in std::iter::once(bone).chain(teeth) { case.get_mut(id).unwrap().visible = false; }
    let m = case.get_mut(bone).unwrap().movement.as_mut().unwrap();
    for b in &made { for o in std::iter::once(b.bone).chain(b.teeth) { m.followers.push((o, DAffine3::IDENTITY)); } }
    let n = made.len();
    case.occlusion.bony = made;
    movement::apply(case, bone);
    if case.occlusion.record.is_some() { occlusion::show_rest(case); }
    Ok(format!("{n} segments osseux{}", if case.occlusion.record.is_none() { " ; validez l'occlusion pour les placer" } else { ", placés selon l'occlusion validée" }))
}

/// Movement of a maxillary landmark, `w` being the Le Fort's: that of the bony segment it is on. ANS, A and PNS are
/// midline bone: the Le Fort's movement alone.
pub fn landmark(case: &Case, id: &str, at: DVec3, w: DAffine3) -> DAffine3 {
    if case.occlusion.bony.is_empty() || matches!(id, "ANS" | "A" | "PNS") { return w; }
    let of = |b: &Bony| case.get(b.bone).map(|o| o.pose);
    if id == "UI" {
        let l: Vec<DAffine3> = case.occlusion.bony.iter().filter(|b| case.occlusion.segments.get(b.number).is_some_and(|s| s.anterior)).filter_map(of).collect();
        match l[..] { [a, b, ..] => return occlusion::halfway(&a, &b), [a] => return a, [] => {} }
    }
    let away = |b: &Bony| [Some(b.bone), b.teeth].into_iter().flatten().filter_map(|i| case.get(i)).map(|o| o.mesh.nearest(at.as_vec3()).distance).fold(f32::MAX, f32::min);
    case.occlusion.bony.iter().min_by(|a, b| away(a).total_cmp(&away(b))).and_then(of).unwrap_or(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::shapes::ball;

    /// Fourteen round teeth on a horseshoe, cusps down, touching each other; roots up.
    fn horseshoe() -> (Mesh, Vec<f32>, Vec<DVec3>) {
        let at = |a: f64| DVec3::new(26.0 * a.sin(), -34.0 * a.cos(), 0.0);
        // Equal steps along the ellipse.
        let fine: Vec<DVec3> = (0..=4000).map(|i| at((i as f64 / 4000.0 - 0.5) * 3.0)).collect();
        let mut s = vec![0.0];
        for w in fine.windows(2) { s.push(s.last().unwrap() + w[0].distance(w[1])); }
        let step = s.last().unwrap() / 14.0;
        let place = |x: f64| fine[s.partition_point(|v| *v < x).min(4000)];
        let mut parts = vec![];
        for i in 0..14 { let c = place((i as f64 + 0.5) * step); parts.push(ball(c.as_vec3(), 12, |d| (step / 2.0 + 0.15) as f32 * (1.0 + 0.5 * (-d.z).max(0.0).powi(8)))); }
        let crowns = Mesh::joined(&parts);
        let palate = kernel::shapes::slab(DVec3::new(0.0, -8.0, 9.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(48.0, 40.0, 1.0));
        let palate = kernel::topology::subdivide(&palate, 1.5, |_| true);
        let mut mask = vec![1.0; crowns.verts.len()];
        mask.resize(crowns.verts.len() + palate.verts.len(), 0.0);
        (Mesh::joined([&crowns, &palate]), mask, (1..14).map(|i| place(i as f64 * step)).collect())
    }

    fn case() -> (Case, Vec<DVec3>) {
        let (m, mask, at) = horseshoe();
        let mut c = Case::default();
        let low = Mesh::new(m.verts.iter().map(|v| Vec3::new(v.x, v.y, -v.z - 12.0)).collect(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect());
        let l = c.add("Bas", Role::Scan, low).id;
        let u = c.add("Haut", Role::Scan, m).id;
        (c.occlusion.upper, c.occlusion.lower) = (Some(u), Some(l));
        registration::of_mut(&mut c, u).crowns = crate::case::Zones(Arc::new(mask));
        (c, at)
    }

    #[test]
    fn contacts_are_found_between_the_teeth() {
        let (c, at) = case();
        let s = setup(&c).unwrap();
        assert!(s.frame.anterior.dot(-DVec3::Y) > 0.99 && s.frame.left.dot(DVec3::X) > 0.99 && s.frame.occlusal.dot(-DVec3::Z) > 0.99);
        for p in &at { let c = s.cuts.iter().min_by(|a, b| a.point.distance(*p).total_cmp(&b.point.distance(*p))).unwrap(); assert!((*p - c.point).dot(c.normal).abs() < 0.1, "{}", (*p - c.point).dot(c.normal)); }
        for p in &at { let near = s.cuts.iter().map(|c| c.point.truncate().distance(p.truncate())).fold(f64::MAX, f64::min); assert!(near < 1.0, "{p} {near} {}", s.cuts.len()); }
        assert_eq!(s.cuts.len(), 13);
        assert_eq!(s.cuts.iter().filter(|c| c.central).count(), 1);
        assert!(s.lines.iter().all(|l| l.len() > 10));
    }

    #[test]
    fn split_seated_and_joined_again() {
        let (mut c, _) = case();
        let p = Progress::default();
        assert!(split(&mut c).is_err());
        let s = setup(&c).unwrap();
        for k in [3, 9] { toggle(&mut c, s.cuts[k].s).unwrap(); }
        let u = c.occlusion.upper.unwrap();
        let area = c.get(u).unwrap().mesh.area();
        c.get_mut(u).unwrap().pose = DAffine3::from_translation(DVec3::Z * 1.0);
        c.occlusion.start = Some(DAffine3::IDENTITY);
        split(&mut c).unwrap();
        let ids: Vec<Id> = c.occlusion.segments.iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), 3);
        let sum: f64 = ids.iter().map(|i| c.get(*i).unwrap().mesh.area()).sum();
        assert!((sum - area).abs() < 1e-3 * area, "{sum} {area}");
        // Cut clean on the midline: neither half passes it.
        let line = |k: usize, f: fn(f32, f32) -> f32| c.get(ids[k]).unwrap().mesh.verts.iter().filter(|v| v.y > 5.0).map(|v| v.x).reduce(f);
        if let (Some(a), Some(b)) = (line(0, f32::max), line(2, f32::min)) { assert!(a < b + 0.01 && a.abs() < 0.2, "{a} {b}"); }
        // From the right (-X) to the left, the middle one anterior, neighbours sharing a contact.
        let x: Vec<f64> = ids.iter().map(|i| c.get(*i).unwrap().center().x).collect();
        assert!(x[0] < -5.0 && x[2] > 5.0);
        assert_eq!(c.occlusion.segments.iter().map(|s| (s.anterior, s.contacts.len())).collect::<Vec<_>>(), [(false, 1), (true, 2), (false, 1)]);
        seat(&mut c, ids[0], true, &p).unwrap();
        assert!(occlusion::overlap(&c).unwrap().max() < 0.35);
        // Already in place: seated again, a segment stays there instead of sliding under its neighbour.
        for k in [2, 1, 0] {
            let was = c.get(ids[k]).unwrap().center();
            seat(&mut c, ids[k], false, &p).unwrap();
            assert!(c.occlusion.segments[k].turned < 3.0 && c.get(ids[k]).unwrap().center().distance(was) < 1.5, "{k} {}", c.occlusion.segments[k].turned);
        }
        occlusion::validate(&mut c).unwrap();
        assert_eq!(c.occlusion.record.as_ref().unwrap().segments.len(), 3);
        back(&mut c, ids[0]);
        assert!((c.get(ids[0]).unwrap().pose.translation.z - 1.0).abs() < 1e-9);
        let back = crate::file::from_bytes(&crate::file::to_bytes(&c, &p).unwrap()).unwrap();
        assert_eq!(back.occlusion.segments, c.occlusion.segments);
        unsplit(&mut c);
        assert!(c.objects.len() == 2 && c.get(u).unwrap().visible && c.occlusion.cuts.len() == 2);
    }

    #[test]
    fn the_same_cuts_on_the_bone() {
        let (mut c, _) = case();
        let p = Progress::default();
        c.frame = Some(DAffine3::IDENTITY);
        let block = kernel::shapes::slab(DVec3::new(0.0, -12.0, 14.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(70.0, 60.0, 10.0));
        let volume = block.volume();
        let bone = c.add("Le Fort", Role::Segment, block).id;
        movement::start(&mut c, bone, Preset::Lefort, None, &[]);
        let s = setup(&c).unwrap();
        for k in [3, 6, 9] { toggle(&mut c, s.cuts[k].s).unwrap(); }
        split(&mut c).unwrap();
        carry(&mut c, &p).unwrap();
        assert_eq!(c.occlusion.bony.len(), 4);
        let sum: f64 = c.occlusion.bony.iter().map(|b| c.get(b.bone).unwrap().mesh.volume()).sum();
        assert!(sum < volume && sum > 0.96 * volume, "{sum} {volume}"); // only the saw is missing
        // A posterior segment moved, the occlusion validated: its bone follows, with the Le Fort's own movement.
        let side = c.occlusion.segments[0].id;
        c.get_mut(side).unwrap().pose = DAffine3::from_translation(DVec3::new(-2.0, 0.0, 0.0));
        occlusion::validate(&mut c).unwrap();
        c.get_mut(bone).unwrap().movement.as_mut().unwrap().shift = [0.0, 4.0, 0.0];
        movement::apply(&mut c, bone);
        let at = |k: usize| c.get(c.occlusion.bony[k].bone).unwrap().pose.translation;
        assert!(at(0).distance(DVec3::new(-2.0, -4.0, 0.0)) < 1e-9 && at(1).distance(DVec3::new(0.0, -4.0, 0.0)) < 1e-9, "{} {}", at(0), at(1));
        assert!(landmark(&c, "UI", DVec3::new(0.0, -34.0, 0.0), DAffine3::IDENTITY).translation.y < -3.9);
        unsplit(&mut c);
        assert!(c.get(bone).unwrap().visible && c.occlusion.bony.is_empty());
    }
}
