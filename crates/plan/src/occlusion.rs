//! Seating of the occlusion: the two arches, their springs, the upper one seated on the lower one, what they overlap,
//! and the validated relation the bones then follow. Only positions change, never the shape of a scan.
use crate::case::{Case, Id, Object, Shape, Zones};
use crate::params::*;
use crate::row::{self, Row};
use crate::seating::{Arch, Job, Spring, Zone, in_zone, turned};
use crate::segments::{self, Bony, Segment};
use crate::{frame, movement, record, registration};
use kernel::glam::{DAffine3, DMat3, DVec3, Vec3};
use kernel::{Mesh, Progress, fit};
use rayon::prelude::*;
use std::sync::Arc;

record! {
    /// Where every piece is around the anterior upper segment.
    pub struct Record {
        pub lower: DAffine3 = DAffine3::IDENTITY,
        /// By segment, from the patient's right; empty: the arch in one piece.
        pub segments: Vec<DAffine3> = vec![],
    }
}
record! {
    /// Two points to bring together, each in its arch's own coordinates. Canines weigh more than the others.
    pub struct Pair { pub key: String = String::new(), pub upper: DVec3 = DVec3::ZERO, pub lower: Option<DVec3> = None }
}
record! { pub struct Untrimmed { pub scan: Id = 0, pub mesh: Shape = Shape::default(), pub crowns: Zones = Zones::default() } }
record! {
    pub struct Occlusion {
        pub upper: Option<Id> = None,
        pub lower: Option<Id> = None,
        /// Pose of the upper arch before the seating (None: it has not moved).
        pub start: Option<DAffine3> = None,
        pub springs: Vec<Pair> = vec![],
        pub canine_weight: f64 = OCC_CANINE_WEIGHT,
        /// %: the springs' share of the guidance, the magnet has the rest.
        pub spring_share: f64 = OCC_SPRING_SHARE,
        pub spring_release: f64 = OCC_SPRING_RELEASE,
        pub anterior: f64 = OCC_TOLERATED_ANTERIOR,
        pub posterior: f64 = OCC_TOLERATED_POSTERIOR,
        /// Objects hidden to leave the arches alone on the screen.
        pub aside: Vec<Id> = vec![],
        pub untrimmed: Vec<Untrimmed> = vec![],
        /// The upper arch is being placed by hand before the seating: that place becomes its start.
        pub placing: bool = false,
        /// Cuts chosen between the teeth (places along the arch, mm from the patient's right end).
        pub cuts: Vec<f64> = vec![],
        pub segments: Vec<Segment> = vec![],
        pub bony: Vec<Bony> = vec![],
        pub record: Option<Record> = None,
    }
}

pub const NAMED: [(&str, &str); 3] = [("CR", "Canine droite"), ("CL", "Canine gauche"), ("ML", "Midline")];
/// Springs made from two landmarks: key, name, the cusp above, the fossa below it meets.
pub const MOLARS: [(&str, &str, &str, &str); 2] = [("R6", "Molaire 16 – 46", "U6_R", "L6_R"), ("L6", "Molaire 26 – 36", "U6_L", "L6_L")];
pub fn label(key: &str) -> String { NAMED.iter().copied().chain(MOLARS.map(|m| (m.0, m.1))).find(|n| n.0 == key).map_or_else(|| format!("Ressort {key}"), |n| n.1.to_string()) }
fn canine(key: &str) -> bool { matches!(key, "CR" | "CL") }

impl Occlusion {
    pub fn shapes(&self) -> Vec<&Shape> { self.untrimmed.iter().map(|u| &u.mesh).collect() }
    pub fn split(&self) -> bool { !self.segments.is_empty() }
    pub fn full(&self) -> usize { self.springs.iter().filter(|s| s.lower.is_some()).count() }
}

pub fn arches(case: &Case) -> Option<(&Object, &Object)> { Some((case.at(case.occlusion.upper)?, case.at(case.occlusion.lower)?)) }
fn both(case: &Case) -> Result<(&Object, &Object), String> { arches(case).ok_or_else(|| "Choisissez d'abord les deux empreintes".into()) }
/// Pose of the upper arch before the seating.
pub fn start(case: &Case) -> Option<DAffine3> { let u = case.at(case.occlusion.upper)?; Some(case.occlusion.start.unwrap_or(u.pose)) }

pub fn set_arch(case: &mut Case, upper: bool, id: Option<Id>) {
    if upper && case.occlusion.upper != id {
        if !case.occlusion.segments.is_empty() { segments::unsplit(case); }
        back_to_start(case);
        case.occlusion.cuts.clear();
    }
    let o = &mut case.occlusion;
    if (if upper { o.upper } else { o.lower }) != id { o.springs.clear(); o.record = None; }
    *(if upper { &mut o.upper } else { &mut o.lower }) = id;
    fill_molars(case);
}
/// Before anything moves the upper arch: remember where it was.
pub fn hold_start(case: &mut Case, id: Id) {
    if case.occlusion.upper == Some(id) && !case.occlusion.placing && case.occlusion.start.is_none() { case.occlusion.start = case.get(id).map(|o| o.pose); }
}
pub fn back_to_start(case: &mut Case) {
    let (Some(p), Some(u)) = (case.occlusion.start.take(), case.occlusion.upper) else { return };
    if let Some(o) = case.get_mut(u) { o.pose = p; }
}
/// An object goes away: nothing may refer to it any more.
pub fn forget(case: &mut Case, id: Id) {
    let o = &mut case.occlusion;
    if o.upper == Some(id) { (o.upper, o.start) = (None, None); o.springs.clear(); }
    if o.lower == Some(id) { o.lower = None; o.springs.clear(); }
    o.aside.retain(|x| *x != id);
    o.untrimmed.retain(|x| x.scan != id);
    if o.segments.iter().any(|s| s.id == id) { o.segments.retain(|s| s.id != id); }
    o.bony.retain(|b| b.bone != id);
    for b in &mut o.bony { if b.teeth == Some(id) { b.teeth = None; } }
}

// --- Two arches alone on the screen, their borders clean

pub fn prepare(case: &mut Case) -> Result<String, String> {
    let ids = { let (u, l) = both(case)?; [u.id, l.id] };
    isolate(case, &ids);
    let mut gone = 0;
    for id in ids {
        if case.occlusion.untrimmed.iter().any(|x| x.scan == id) { continue; }
        let mesh = case.get(id).unwrap().mesh.clone();
        let crowns = registration::of(case, id).crowns;
        let (m, from) = kernel::fringe::clean(&mesh, OCC_TRIM_BAND as f32, OCC_TRIM_SPIKE_ANGLE as f32, OCC_TRIM_MIN_ISLAND / 100.0);
        if m.is_empty() { return Err("Il ne resterait rien d'une des empreintes : ses bords ne sont pas nettoyés".into()); }
        gone += mesh.verts.len() - m.verts.len();
        if crowns.0.len() == mesh.verts.len() { registration::of_mut(case, id).crowns = Zones(Arc::new(from.iter().map(|i| crowns.0[*i as usize]).collect())); }
        case.occlusion.untrimmed.push(Untrimmed { scan: id, mesh, crowns });
        let o = case.get_mut(id).unwrap();
        (o.mesh, o.zones) = (m.into(), Zones::default());
    }
    Ok(format!("Les deux empreintes sont seules à l'écran ; {gone} points de bord enlevés"))
}
pub fn isolate(case: &mut Case, ids: &[Id]) {
    let mut aside = std::mem::take(&mut case.occlusion.aside);
    for o in &mut case.objects { if ids.contains(&o.id) { o.visible = true; } else if o.visible { o.visible = false; aside.push(o.id); } }
    aside.retain(|x| !ids.contains(x));
    aside.sort_unstable();
    aside.dedup();
    case.occlusion.aside = aside;
}
pub fn show_rest(case: &mut Case) {
    for id in std::mem::take(&mut case.occlusion.aside) { if let Some(o) = case.get_mut(id) { o.visible = true; } }
    // Once locked in, the arches are only the set-up: beside the plan they would show a place the bones do not have.
    if case.occlusion.record.is_some() {
        for id in [case.occlusion.upper, case.occlusion.lower].into_iter().flatten() { if registration::partners(case, id).0.is_some() && let Some(o) = case.get_mut(id) { o.visible = false; } }
        if !case.occlusion.bony.is_empty() { for id in case.occlusion.segments.iter().map(|s| s.id).collect::<Vec<_>>() { if let Some(o) = case.get_mut(id) { o.visible = false; } } }
    }
}
pub fn restore_borders(case: &mut Case) {
    for u in std::mem::take(&mut case.occlusion.untrimmed) {
        if let Some(o) = case.get_mut(u.scan) { (o.mesh, o.zones) = (u.mesh, Zones::default()); }
        if u.crowns.0.is_empty() && !case.registrations.iter().any(|r| r.scan == u.scan) { continue; }
        registration::of_mut(case, u.scan).crowns = u.crowns;
    }
}

/// Scans often come each in the scanner's own frame, teeth up, one inside the other: the upper one is turned teeth
/// down and put above the lower one.
pub fn flip_above(case: &mut Case) -> Result<(), String> {
    let (u, l) = both(case)?;
    if registration::frozen(case, u.id) { return Err("Position initiale de l'arcade du haut cannée sur le CBCT : elle ne change plus".into()); }
    let file = registration::of(case, l.id).file.inverse(); // back to the scanner's frame, where both are teeth up
    let turn = DMat3::from_rotation_y(std::f64::consts::PI);
    let low: Vec<DVec3> = l.mesh.verts.iter().map(|v| file.transform_point3(v.as_dvec3())).collect();
    let up: Vec<DVec3> = u.mesh.verts.iter().map(|v| turn * v.as_dvec3()).collect();
    let mean = |l: &[DVec3]| l.iter().sum::<DVec3>() / l.len().max(1) as f64;
    let shift = (mean(&low) - mean(&up)).truncate().extend(low.iter().map(|p| p.z).fold(f64::MIN, f64::max) + OCC_PREPOSITION_GAP - up.iter().map(|p| p.z).fold(f64::MAX, f64::min));
    let pose = l.pose * file.inverse() * DAffine3::from_mat3_translation(turn, shift);
    let id = u.id;
    case.get_mut(id).unwrap().pose = fit::as_rigid(&pose);
    case.occlusion.start = None;
    Ok(())
}

// --- Springs

/// First click on the upper arch, second on the lower one. Doing a named spring again replaces it.
pub fn click(case: &mut Case, key: &str, at: DVec3) -> Result<(), String> {
    let (u, l) = both(case)?;
    let (up, low) = (u.pose.inverse().transform_point3(at), l.pose.inverse().transform_point3(at));
    let s = &mut case.occlusion.springs;
    match s.iter_mut().find(|p| p.key == key && p.lower.is_none()) {
        Some(p) => p.lower = Some(low),
        None => { s.retain(|p| p.key != key); s.push(Pair { key: key.into(), upper: up, lower: None }); }
    }
    sort(s);
    Ok(())
}
fn sort(s: &mut [Pair]) { s.sort_by_key(|p| (NAMED.iter().map(|n| n.0).chain(MOLARS.iter().map(|m| m.0)).position(|n| n == p.key).unwrap_or(9), p.key.parse::<u32>().unwrap_or(0))); }

/// A landmark brought onto its scan, in the scan's own coordinates. It was placed on the CBCT teeth, in a slice, or on
/// the scan itself, before the seating or after: the place of the scan it is closest to is the right one.
fn on_scan(case: &Case, upper: bool, id: &str) -> Result<DVec3, String> {
    let (u, l) = both(case)?;
    let p = case.mark(id).ok_or_else(|| format!("Placez d'abord « {} » dans Repères", crate::landmarks::name(id)))?;
    let (o, poses) = if upper { (u, vec![start(case).unwrap_or(u.pose), u.pose]) } else { (l, vec![l.pose]) };
    let (d, q) = poses.iter().map(|w| { let n = o.mesh.nearest(w.inverse().transform_point3(p).as_vec3()); (n.distance as f64, n.point.as_dvec3()) }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    if d > OCC_POINT_REACH { return Err(format!("« {} » est à {d:.1} mm de l'empreinte : superposez l'empreinte, ou replacez le point", crate::landmarks::name(id)).replace('.', ",")); }
    Ok(q)
}
/// The spring of a molar, from its two landmarks.
pub fn molar(case: &mut Case, key: &str) -> Result<(), String> {
    let m = MOLARS.iter().find(|m| m.0 == key).ok_or("Ce ressort ne vient pas de repères")?;
    let (up, low) = (on_scan(case, true, m.2)?, on_scan(case, false, m.3)?);
    let s = &mut case.occlusion.springs;
    s.retain(|p| p.key != key);
    s.push(Pair { key: key.into(), upper: up, lower: Some(low) });
    sort(s);
    Ok(())
}
/// Those still missing, when their landmarks and the arches are there.
pub fn fill_molars(case: &mut Case) { for m in MOLARS { if case.occlusion.springs.iter().all(|s| s.key != m.0) { let _ = molar(case, m.0); } } }
/// A landmark was placed or moved: its spring follows. One it cannot make stays as it is.
pub fn landmark_moved(case: &mut Case, id: &str) { if let Some(m) = MOLARS.iter().find(|m| m.2 == id || m.3 == id) { let _ = molar(case, m.0); } }
/// The vertices of a scan were moved for good: what is written in its coordinates too.
pub fn baked(case: &mut Case, scan: Id, pose: &DAffine3) {
    let o = &mut case.occlusion;
    for s in &mut o.springs {
        if o.upper == Some(scan) { s.upper = pose.transform_point3(s.upper); }
        if o.lower == Some(scan) { s.lower = s.lower.map(|q| pose.transform_point3(q)); }
    }
    for u in &mut o.untrimmed { if u.scan == scan { u.mesh = u.mesh.moved(pose).into(); } }
}
pub fn free_key(case: &Case) -> String { (case.occlusion.springs.iter().filter_map(|p| p.key.parse::<u32>().ok()).max().unwrap_or(0) + 1).to_string() }
/// Is the next click on the upper arch?
pub fn starts(case: &Case, key: &str) -> bool { !case.occlusion.springs.iter().any(|p| p.key == key && p.lower.is_none()) }
/// (name, upper end, lower end) where they are now.
pub fn ends(case: &Case) -> Vec<(&str, DVec3, Option<DVec3>)> {
    let Some((u, l)) = arches(case) else { return vec![] };
    case.occlusion.springs.iter().map(|p| (p.key.as_str(), u.pose.transform_point3(p.upper), p.lower.map(|q| l.pose.transform_point3(q)))).collect()
}

/// Least-spread direction of an arch, in its own coordinates.
fn occlusal(m: &Mesh) -> (DVec3, DVec3) { let n = m.verts.len().min(4000); fit::plane(&(0..n).map(|i| m.verts[i * m.verts.len() / n].as_dvec3()).collect::<Vec<_>>()) }

/// The plane closing the anterior teeth of an arch, through its canine points, in its own coordinates.
fn zone(m: &Mesh, right: Option<DVec3>, left: Option<DVec3>, margin: f64) -> Zone {
    let (r, l) = (right?, left?);
    let (centre, up) = occlusal(m);
    let n = (l - r).cross(up).normalize_or_zero();
    let mid = (l + r) / 2.0;
    let n = if (mid - centre).dot(n) < 0.0 { -n } else { n };
    Some((mid - n * margin, n))
}
/// Zones of the upper and lower arches, each in its own coordinates. The upper point is the canine's tip, so its
/// distal slope needs a margin; the lower one is the embrasure, already the limit.
pub fn zones(case: &Case) -> [Zone; 2] {
    let Some((u, l)) = arches(case) else { return [None, None] };
    let at = |k: &str| case.occlusion.springs.iter().find(|p| p.key == k);
    let full = |k: &str| at(k).is_some_and(|p| p.lower.is_some());
    if !(full("CR") && full("CL")) && let Some((up, low)) = rows(case) { // no canine clicked: read on the scans
        let one = |m: &Mesh, r: &Row| r.behind_canines().and_then(|[a, b]| zone(m, Some(a), Some(b), 0.0));
        return [one(&u.mesh, &up), one(&l.mesh, &low)];
    }
    [zone(&u.mesh, at("CR").map(|p| p.upper), at("CL").map(|p| p.upper), OCC_CANINE_ZONE_MARGIN), zone(&l.mesh, at("CR").and_then(|p| p.lower), at("CL").and_then(|p| p.lower), 0.0)]
}
pub fn zone_ready(case: &Case) -> bool { zones(case).iter().all(|z| z.is_some()) }

fn at(pose: &DAffine3, z: Zone) -> Zone { z.map(|(o, n)| (pose.transform_point3(o), pose.transform_vector3(n))) }

/// The rows of teeth of both scans, when both can be read.
pub type Rows = (Arc<Row>, Arc<Row>);
pub fn rows(case: &Case) -> Option<Rows> {
    let (u, l) = arches(case)?;
    let up = case.axes()[2];
    Some((row::of(&u.mesh, u.pose.inverse().transform_vector3(up))?, row::of(&l.mesh, l.pose.inverse().transform_vector3(-up))?))
}

/// Pairs of points needed before seating: fewer when both rows of teeth are read.
pub fn springs_needed(case: &Case) -> usize { if rows(case).is_some() { OCC_MIN_SPRINGS } else { 3 } }

/// Horizontal and vertical overlap of the central incisors, edge to edge, mm: positive when the upper ones are in
/// front of the lower ones, and cover them.
pub fn incisors(rows: &Rows, up: &DAffine3, low: &DAffine3) -> [f64; 2] {
    let d = up.transform_point3(rows.0.incisal) - low.transform_point3(rows.1.incisal);
    [d.dot(low.transform_vector3(rows.1.frame.anterior)), -d.dot(low.transform_vector3(rows.1.frame.occlusal))]
}

/// Where the seating starts, the two rows of teeth known: facing each other, flat on each other, turned and slid as
/// the springs ask. Springs alone would also tilt it, and three clicks almost in line can turn it over.
fn facing(rows: &Rows, low: &DAffine3, springs: &[Spring]) -> DAffine3 {
    let (u, l) = (&rows.0.frame, &rows.1.frame);
    let (front, up) = (low.transform_vector3(l.anterior), low.transform_vector3(l.occlusal));
    let turn = DMat3::from_cols(front.cross(-up), front, -up) * DMat3::from_cols(u.anterior.cross(u.occlusal), u.anterior, u.occlusal).transpose();
    let [far, over] = OCC_USUAL_OVERLAP;
    let (mut m, mut to) = (rows.0.incisal, low.transform_point3(rows.1.incisal) + front * far - up * over);
    let mut angle = 0.0;
    if !springs.is_empty() {
        let all: f64 = springs.iter().map(|s| s.weight).sum();
        m = springs.iter().map(|s| s.mobile * s.weight).sum::<DVec3>() / all;
        to = springs.iter().map(|s| s.fixed * s.weight).sum::<DVec3>() / all;
        let (mut sin, mut cos, mut wide) = (0.0, 0.0, 0.0f64);
        for s in springs {
            let (a, b) = (turn * (s.mobile - m), s.fixed - to);
            let (a, b) = (a - up * a.dot(up), b - up * b.dot(up));
            sin += s.weight * a.cross(b).dot(up);
            cos += s.weight * a.dot(b);
            wide = wide.max(a.length());
        }
        if wide > 5.0 { angle = f64::atan2(sin, cos); }
    }
    let turn = DMat3::from_axis_angle(up, angle) * turn;
    let mut pose = DAffine3::from_mat3_translation(turn, to - turn * m);
    // Just above the lower row, whatever height the clicks give.
    let height = |r: &Row, p: &DAffine3| (0..r.curve.len()).map(|i| p.transform_point3(r.frame.at(r.curve[i], r.tops[i])).dot(up)).sum::<f64>() / r.curve.len() as f64;
    pose.translation += up * (height(&rows.1, low) + OCC_START_ABOVE - height(&rows.0, &pose));
    fit::as_rigid(&pose)
}

/// How good a place is: the contact it has, spread right, front and left, the springs kept short, and the upper
/// incisors in front of the lower ones and over them.
struct Judge<'a> { rows: &'a Rows, up: &'a Arch<'a>, low: DAffine3, springs: &'a [Spring], limits: [f64; 2], /// Points of the lower crowns: place, area, region.
    points: Vec<(DVec3, f64, usize)> }
impl<'a> Judge<'a> {
    fn new(rows: &'a Rows, up: &'a Arch<'a>, l: &Object, zone: &Zone, springs: &'a [Spring], limits: [f64; 2]) -> Self {
        let (r, area) = (&rows.1, areas(&l.mesh));
        let points = l.mesh.verts.iter().enumerate().filter(|(i, _)| r.crown[*i]).step_by(3).map(|(i, v)| {
            let (q, p) = (r.frame.flat2(v.as_dvec3()), l.world(*v));
            let front = if zone.is_some() { in_zone(zone, p) } else { q.x.abs() < OCC_ANTERIOR_HALF_WIDTH && q.y > 0.0 };
            (p, 3.0 * area[i], if front { 1 } else if q.x < 0.0 { 0 } else { 2 })
        }).collect();
        Self { rows, up, low: l.pose, springs, limits, points }
    }
    /// None: the rows of teeth lean on each other, or face the wrong way.
    fn worth(&self, pose: &DAffine3) -> Option<f64> {
        let axis = |r: &Row, p: &DAffine3| (p.transform_vector3(r.frame.occlusal), p.transform_vector3(r.frame.anterior));
        let ((a, b), (c, d)) = (axis(&self.rows.0, pose), axis(&self.rows.1, &self.low));
        if -a.dot(c) < OCC_MAX_LEAN.to_radians().cos() || b.dot(d) < 0.5 { return None; }
        let back = pose.inverse();
        let (mut by, mut deep) = ([0.0; 3], 0.0);
        for (k, v, d) in self.points.par_iter().filter_map(|(p, area, k)| { let t = self.up.touch(back.transform_point3(*p), OCC_GAP_FAR)?; Some((*k, area * ((OCC_GAP_FAR - t.d) / (OCC_GAP_FAR - OCC_CONTACT)).clamp(0.0, 1.0), if t.d < -self.limits[(*k != 1) as usize] - OCC_LIMIT_MARGIN { *area } else { 0.0 })) }).collect::<Vec<_>>() { by[k] += v; deep += d; }
        let all: f64 = by.iter().sum();
        let least = by.iter().copied().fold(f64::MAX, f64::min);
        let mut out = all * (0.5 + 0.5 * (3.0 * least / all.max(1e-9)).min(1.0));
        let w: f64 = self.springs.iter().map(|s| s.weight).sum();
        if w > 0.0 { out *= (-self.springs.iter().map(|s| s.weight * pose.transform_point3(s.mobile).distance_squared(s.fixed)).sum::<f64>() / w / (2.0 * OCC_SPRING_TRUST * OCC_SPRING_TRUST)).exp(); }
        if incisors(self.rows, pose, &self.low).iter().any(|v| *v <= 0.0) { out *= 0.2; }
        if deep > OCC_OVERLAP_MIN_AREA { out *= 0.5; } // past what is allowed
        Some(out)
    }
}

/// Seat the upper arch on the lower one. From here: only the last millimetres, the arch may close and tilt but not
/// slide, so a place adjusted by hand is kept.
pub fn seat(case: &mut Case, from_here: bool, path: &mut Vec<DAffine3>, p: &Progress) -> Result<String, String> {
    let (u, l) = both(case)?;
    let o = &case.occlusion;
    if o.split() { return Err("L'arcade du haut est en segments : assoyez chaque segment, ou recollez-la d'abord".into()); }
    let springs: Vec<Spring> = o.springs.iter().filter_map(|s| Some(Spring { mobile: s.upper, fixed: l.pose.transform_point3(s.lower?), weight: if canine(&s.key) { o.canine_weight } else { 1.0 } })).collect();
    let rows = rows(case);
    let (mut up, mut low) = (Arch::new(&u.mesh), Arch::new(&l.mesh));
    if let Some(r) = &rows { (up, low) = (up.on_teeth(&r.0.crown), low.on_teeth(&r.1.crown)); }
    let mut free = None;
    if from_here {
        let near = u.mesh.verts.par_iter().step_by(20).any(|v| low.touch(l.pose.inverse().transform_point3(u.world(*v)), OCC_MAGNET_RANGE).is_some());
        if !(near && o.spring_share < 100.0) && (springs.is_empty() || o.spring_share <= 0.0) { return Err(format!("Rien ne guide l'assise : ajoutez un ressort, ou rapprochez les arcades à moins de {OCC_MAGNET_RANGE} mm")); }
        let axis = u.pose.transform_vector3(occlusal(&u.mesh).1).normalize();
        let low_at = |k: &str| o.springs.iter().find(|s| s.key == k).and_then(|s| s.lower).map(|q| l.pose.transform_point3(q));
        let across = if let (Some(r), Some(l)) = (low_at("CR"), low_at("CL")) { l - r } else { case.axes()[0] };
        let across = (across - axis * across.dot(axis)).normalize();
        let front = axis.cross(across);
        free = Some(vec![[across.x, across.y, across.z, 0.0, 0.0, 0.0], [front.x, front.y, front.z, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, axis.x, axis.y, axis.z]]);
    } else if rows.is_some() {
        if springs.len() < OCC_MIN_SPRINGS { return Err("Placez au moins 2 ressorts, par exemple les deux canines".into()); }
    } else {
        if springs.len() < 3 { return Err("Placez au moins 3 paires de points".into()); }
        if spread(&springs.iter().map(|s| s.mobile).collect::<Vec<_>>()) < 3.0 { return Err("Points presque alignés : étalez-les, par exemple les incisives et les molaires des deux côtés".into()); }
    }
    let [uz, lz] = zones(case);
    let job = Job { fixed: &low, fixed_pose: l.pose, mobile: &up, springs: springs.clone(), fixed_zone: at(&l.pose, lz), mobile_zone: uz, limits: [o.anterior, o.posterior], share: o.spring_share / 100.0, release: o.spring_release, hold: None, free, obstacles: vec![], open: rows.as_ref().map(|r| l.pose.transform_vector3(r.1.frame.occlusal)) };
    let mut pose = u.pose;
    path.push(pose);
    p.say("Assise de l'occlusion");
    let mut done = None;
    if !from_here && let Some(r) = &rows {
        let judge = Judge::new(r, &up, l, &at(&l.pose, lz), &springs, [o.anterior, o.posterior]);
        let first = facing(r, &l.pose, &springs);
        let [front, high] = [r.1.frame.anterior, r.1.frame.occlusal].map(|v| l.pose.transform_vector3(v));
        let c = first.transform_point3(u.mesh.center().as_dvec3());
        let mut starts = vec![];
        for f in OCC_TRY_FORWARD { for s in OCC_TRY_SIDE { for t in OCC_TRY_TURN {
            starts.push(DAffine3::from_translation(c + front * f + front.cross(high) * s) * DAffine3::from_axis_angle(high, t.to_radians()) * DAffine3::from_translation(-c) * first);
        } } }
        let side = front.cross(high);
        let mut nudges = vec![];
        for k in [-1.0, 1.0] {
            for v in [front, side] { nudges.push(DAffine3::from_translation(v * k * OCC_NUDGE)); }
            for v in [high, front, side] { nudges.push(DAffine3::from_axis_angle(v, (k * OCC_NUDGE_TURN).to_radians())); }
        }
        done = job.best(&starts, &nudges, &|x| judge.worth(x), &mut pose, path, p)?;
        if done.is_none() { return Err("Aucune place ne fait se toucher les dents : vérifiez les ressorts, et que l'arcade du haut et celle du bas ne sont pas inversées".into()); }
    } else if !from_here { pose = job.points_only(&pose); path.push(pose); }
    let (n, ok) = match done { Some(x) => x, None => job.seat(&mut pose, path, p)? };
    let id = u.id;
    hold_start(case, id);
    case.get_mut(id).unwrap().pose = pose;
    Ok(format!("Assise en {n} étapes{}", if ok { "" } else { " ; pas tout à fait stable : reprenez d'ici, ou vérifiez les ressorts" }))
}

/// Second largest spread of points: near zero, they are on one line.
fn spread(p: &[DVec3]) -> f64 {
    let c = p.iter().sum::<DVec3>() / p.len() as f64;
    let mut a = [[0.0; 3]; 3];
    for q in p { let d = (*q - c).to_array(); for i in 0..3 { for j in 0..3 { a[i][j] += d[i] * d[j]; } } }
    fit::eigen(a)[1].0.max(0.0).sqrt()
}

/// (left, forward, up) mm of the arch's centre and degrees, since the start. None: it has not moved.
pub fn summary(case: &Case) -> Option<([f64; 3], f64)> {
    let u = case.at(case.occlusion.upper)?;
    let s = start(case)?;
    let c = u.mesh.center().as_dvec3();
    let (d, a) = (u.pose.transform_point3(c) - s.transform_point3(c), turned(&u.pose.matrix3, &s.matrix3).length());
    if d.length() < 1e-4 && a < 1e-4 { return None; }
    let [x, y, z] = case.axes();
    Some((frame::clinical(&DMat3::from_cols(x, y, z), d), a.to_degrees()))
}

// --- What overlaps

#[derive(Clone, Default)]
pub struct Overlap {
    /// Signed distance of each vertex (negative: overlap; NaN: nothing near), by object.
    pub maps: Vec<(Id, Vec<f32>)>,
    /// Deepest overlap, anterior and posterior.
    pub deepest: [f64; 2],
    /// Contact area on the lower arch, mm²: right, anterior, left.
    pub areas: [f64; 3],
    /// Horizontal and vertical overlap of the central incisors, the arch in one piece and both rows of teeth read.
    pub incisors: Option<[f64; 2]>,
}
impl Overlap {
    pub fn max(&self) -> f64 { self.deepest[0].max(self.deepest[1]) }
    pub fn tripod(&self) -> bool { self.areas.iter().all(|a| *a >= OCC_TRIPOD_MIN_AREA) }
}

pub const MAP_COLOURS: [[f32; 4]; 7] = [[1.0, 0.0, 1.0, 1.0], [0.9, 0.1, 0.1, 1.0], [1.0, 0.5, 0.0, 1.0], [1.0, 0.9, 0.1, 1.0], [0.1, 0.8, 0.2, 1.0], [0.4, 0.7, 1.0, 1.0], [0.6, 0.6, 0.6, 1.0]];
pub fn legend() -> [String; 7] {
    let [a, b, c] = OCC_OVERLAP_STEPS;
    [format!("Chevauchement > {c} mm"), format!("Chevauchement {b} – {c} mm"), format!("Chevauchement {a} – {b} mm"), format!("Chevauchement 0 – {a} mm"), format!("Contact (écart < {OCC_CONTACT} mm)"), format!("Écart {OCC_CONTACT} – {OCC_GAP_FAR} mm"), format!("Écart > {OCC_GAP_FAR} mm")].map(|t| t.replace('.', ","))
}
pub fn band(d: f32) -> usize {
    let (d, [a, b, c]) = (d as f64, OCC_OVERLAP_STEPS);
    if d.is_nan() { 6 } else if -d > c { 0 } else if -d > b { 1 } else if -d > a { 2 } else if d < 0.0 { 3 } else if d < OCC_CONTACT { 4 } else if d < OCC_GAP_FAR { 5 } else { 6 }
}

pub fn areas(m: &Mesh) -> Vec<f64> { let mut a = vec![0.0; m.verts.len()]; for (i, t) in m.tris.iter().enumerate() { let s = m.cross(i as u32).length() as f64 / 6.0; for v in t { a[*v as usize] += s; } } a }

/// Deepest overlap reached over a real area: a lone spike of a scan does not count.
pub fn robust(l: &mut Vec<(f64, f64)>) -> f64 {
    l.retain(|x| x.0 < 0.0);
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sum = 0.0;
    for (d, a) in l.iter() { sum += a; if sum >= OCC_OVERLAP_MIN_AREA { return -d; } }
    l.last().map_or(0.0, |x| -x.0)
}

pub fn overlap(case: &Case) -> Option<Overlap> {
    let (u, l) = arches(case)?;
    let pieces: Vec<(&Object, Option<bool>)> = if case.occlusion.split() { case.occlusion.segments.iter().filter_map(|s| Some((case.get(s.id)?, Some(s.anterior)))).filter(|x| x.0.visible).collect() } else { vec![(u, None)] };
    let [uz, lz] = zones(case);
    let lz = at(&l.pose, lz);
    let low = Arch::new(&l.mesh);
    let ups: Vec<(Arch, DAffine3, Zone, Option<bool>, Id)> = pieces.iter().map(|(o, a)| (Arch::new(&o.mesh), o.pose, if a.is_none() { at(&o.pose, uz) } else { None }, *a, o.id)).collect();
    let r = OCC_SEARCH_DISTANCE;
    let mut out = Overlap { incisors: if case.occlusion.split() { None } else { rows(case).map(|r| incisors(&r, &u.pose, &l.pose)) }, ..Default::default() };
    let mut deep: [Vec<(f64, f64)>; 2] = [vec![], vec![]];
    // The lower arch against the nearest upper piece.
    let area = areas(&l.mesh);
    let invs: Vec<DAffine3> = ups.iter().map(|x| x.1.inverse()).collect();
    let d: Vec<(f64, bool)> = l.mesh.verts.par_iter().map(|v| {
        let p = l.world(*v);
        let mut best = (f64::NAN, false);
        for (x, i) in ups.iter().zip(&invs) {
            if let Some(t) = x.0.touch(i.transform_point3(p), r) && !(t.d >= best.0) { best = (t.d, in_zone(&lz, p) || x.3.unwrap_or_else(|| in_zone(&x.2, x.1.transform_point3(t.on)))); }
        }
        best
    }).collect();
    for ((d, front), a) in d.iter().zip(&area) { deep[!front as usize].push((*d, *a)); }
    // Right, front, left: by the lower canines, else around the middle.
    let low_at = |k: &str| case.occlusion.springs.iter().find(|p| p.key == k).and_then(|p| p.lower).map(|q| l.pose.transform_point3(q));
    let (mid, left) = if let (Some(r), Some(l)) = (low_at("CR"), low_at("CL")) { ((r + l) / 2.0, (l - r).normalize_or_zero()) } else { (l.center(), case.axes()[0]) };
    let ready = lz.is_some() && (uz.is_some() || case.occlusion.split());
    for ((v, (d, front)), a) in l.mesh.verts.iter().zip(&d).zip(&area) {
        if !(*d < OCC_CONTACT) { continue; }
        let x = (l.world(*v) - mid).dot(left);
        let front = if ready { *front } else { x.abs() <= OCC_ANTERIOR_HALF_WIDTH };
        out.areas[if front { 1 } else if x < 0.0 { 0 } else { 2 }] += a;
    }
    out.maps.push((l.id, d.iter().map(|x| x.0 as f32).collect()));
    // Each upper piece against the lower arch.
    let back = l.pose.inverse();
    for (a, pose, z, front, id) in &ups {
        let area = areas(a.mesh);
        let d: Vec<(f64, bool)> = a.mesh.verts.par_iter().map(|v| {
            let p = pose.transform_point3(v.as_dvec3());
            low.touch(back.transform_point3(p), r).map_or((f64::NAN, false), |t| (t.d, front.unwrap_or_else(|| in_zone(z, p)) || in_zone(&lz, l.pose.transform_point3(t.on))))
        }).collect();
        for ((d, front), a) in d.iter().zip(&area) { deep[!front as usize].push((*d, *a)); }
        out.maps.push((*id, d.iter().map(|x| x.0 as f32).collect()));
    }
    for k in 0..2 { out.deepest[k] = robust(&mut deep[k]); }
    Some(out)
}

// --- The validated occlusion

/// The movement of each piece around the anterior upper one, which dictates the maxilla's pre-op place.
pub fn validate(case: &mut Case) -> Result<String, String> {
    let u = both(case)?.0;
    let o = &case.occlusion;
    if o.springs.iter().any(|s| s.lower.is_none()) { return Err("Une paire de points est commencée".into()); }
    let pieces: Vec<(DAffine3, bool)> = o.segments.iter().filter_map(|s| Some((case.get(s.id)?.pose, s.anterior))).collect();
    let anchor = if pieces.is_empty() { u.pose * start(case).unwrap().inverse() } else {
        let front: Vec<&DAffine3> = pieces.iter().filter(|p| p.1).map(|p| &p.0).collect();
        match front[..] { [a, b, ..] => halfway(a, b), [a] => *a, [] => pieces[pieces.len() / 2].0 }
    };
    let back = anchor.inverse();
    case.occlusion.record = Some(Record { lower: back, segments: pieces.iter().map(|p| back * p.0).collect() });
    place_segments(case);
    if case.ortho.in_occlusion { crate::condyle::snap(case); }
    let n = case.occlusion.bony.len();
    Ok(if n > 0 { format!("Occlusion validée ; {n} segments osseux placés") } else { "Occlusion validée".into() })
}
pub fn halfway(a: &DAffine3, b: &DAffine3) -> DAffine3 {
    use kernel::glam::DQuat;
    DAffine3::from_rotation_translation(DQuat::from_mat3(&a.matrix3).slerp(DQuat::from_mat3(&b.matrix3), 0.5), a.translation.lerp(b.translation, 0.5))
}

/// Each bony segment where the validated occlusion puts it around the anterior one, with the Le Fort's movement.
pub fn place_segments(case: &mut Case) {
    let Some(l) = movement::segment(case, movement::Preset::Lefort) else { return };
    let (w, id) = (movement::current(l), l.id);
    for b in case.occlusion.bony.clone() {
        let r = case.occlusion.record.as_ref().and_then(|r| r.segments.get(b.number)).copied().unwrap_or(DAffine3::IDENTITY);
        for o in [Some(b.bone), b.teeth].into_iter().flatten() {
            if let Some(m) = case.get_mut(id).and_then(|l| l.movement.as_mut()) && let Some(f) = m.followers.iter_mut().find(|f| f.0 == o) { f.1 = r; }
            if let Some(o) = case.get_mut(o) { o.pose = w * r; }
        }
    }
}

/// Points of a surface, sampled for a glance.
pub fn some(m: &Mesh, n: usize) -> impl Iterator<Item = Vec3> + '_ { let k = m.verts.len().min(n); (0..k).map(move |i| m.verts[i * m.verts.len() / k]) }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::case::Role;
    use crate::seating::tests::sheet;

    fn bump(x: f32, y: f32) -> f32 { 1.5 * (x * 0.8).sin() * (y * 0.8).cos() }

    pub fn two_sheets() -> Case {
        let mut c = Case::default();
        let l = c.add("Bas", Role::Scan, sheet(true, 80, 0.5, bump)).id;
        let u = c.add("Haut", Role::Scan, sheet(false, 60, 0.5, bump)).id;
        (c.occlusion.upper, c.occlusion.lower) = (Some(u), Some(l));
        c.get_mut(u).unwrap().pose = DAffine3::from_translation(DVec3::new(3.0, -2.0, 20.0));
        c
    }

    #[test]
    fn seated_measured_validated() {
        let mut c = two_sheets();
        let p = Progress::default();
        assert!(seat(&mut c, false, &mut vec![], &p).is_err());
        let up = c.get(c.occlusion.upper.unwrap()).unwrap().pose;
        for (k, x, y) in [("CR", -8.0, 9.0), ("CL", 8.0, 9.0), ("1", -10.0, -9.0), ("2", 10.0, -9.0)] {
            let q = DVec3::new(x, y, bump(x as f32, y as f32) as f64);
            assert!(starts(&c, k));
            click(&mut c, k, up.transform_point3(q)).unwrap();
            assert!(!starts(&c, k));
            click(&mut c, k, q).unwrap();
        }
        assert!(zone_ready(&c) && c.occlusion.full() == 4 && free_key(&c) == "3");
        let mut path = vec![];
        seat(&mut c, false, &mut path, &p).unwrap();
        assert!(path.len() >= 2 && start(&c).unwrap() == up);
        let o = overlap(&c).unwrap();
        assert!(o.deepest[0] < 0.1 && o.deepest[1] < 0.3 && o.areas.iter().all(|a| *a > 1.0), "{:?} {:?}", o.deepest, o.areas);
        let (s, _) = summary(&c).unwrap();
        assert!((s[2] + 20.0).abs() < 0.5, "{s:?}");
        validate(&mut c).unwrap();
        // The lower arch, relative to the upper one: the reverse of the upper one's movement.
        assert!((c.occlusion.record.as_ref().unwrap().lower.translation.z - 20.0).abs() < 0.5);
        c.get_mut(c.occlusion.upper.unwrap()).unwrap().pose.translation.z += 0.8;
        seat(&mut c, true, &mut vec![], &p).unwrap();
        assert!(overlap(&c).unwrap().tripod());
        back_to_start(&mut c);
        assert!(summary(&c).is_none());
    }

    /// Two rows of teeth, the upper one 2 mm outside, far from its place, turned and tilted.
    fn two_rows() -> Case {
        use crate::row::tests::{LOWER, UPPER, arch};
        let mut c = Case::default();
        // The patient's front is at -Y, the left at +X.
        let l = c.add("Bas", Role::Scan, arch(22.0, &LOWER, None)).id;
        let u = c.add("Haut", Role::Scan, arch(24.0, &UPPER, None)).id;
        (c.occlusion.upper, c.occlusion.lower) = (Some(u), Some(l));
        c.get_mut(l).unwrap().pose = DAffine3::from_rotation_z(std::f64::consts::PI);
        c.get_mut(u).unwrap().pose = DAffine3::from_translation(DVec3::new(4.0, -6.0, 45.0)) * DAffine3::from_axis_angle(DVec3::new(0.6, -0.4, 0.7).normalize(), 0.35) * DAffine3::from_rotation_x(std::f64::consts::PI);
        c
    }
    /// Points of the arches t mm from the midline (the patient's left is positive), clicked `off` mm beside.
    fn spring(c: &mut Case, k: &str, up: f64, low: f64, off: [DVec3; 2]) {
        use crate::row::tests::on;
        let [u, l] = [c.occlusion.upper, c.occlusion.lower].map(|i| c.get(i.unwrap()).unwrap().pose);
        let (a, b) = (on(24.0, up).extend(8.5) + off[0], on(22.0, -low).extend(8.5) + off[1]);
        click(c, k, u.transform_point3(a)).unwrap();
        click(c, k, l.transform_point3(b)).unwrap();
    }

    /// Two canines, or three points almost in line, clicked a little beside: flat on the lower arch, in contact right,
    /// front and left, the upper incisors in front of the lower ones and over them. Springs alone would turn it over.
    #[test]
    fn few_springs_never_turn_the_arch_over() {
        let p = Progress::default();
        let (cusp, gap) = (19.1, 18.3);
        for (midline, off) in [(false, 0.0), (true, 0.0), (true, 1.0)] {
            let mut c = two_rows();
            assert_eq!(springs_needed(&c), 2);
            assert!(seat(&mut c, false, &mut vec![], &p).is_err());
            let o = [DVec3::new(0.5, -0.6, 0.6), DVec3::new(-0.7, 0.3, -0.6)].map(|v| v * off);
            spring(&mut c, "CR", -cusp, -gap, o);
            spring(&mut c, "CL", cusp, gap, [-o[1], o[0]]);
            if midline { spring(&mut c, "ML", 0.0, 0.0, [o[1], -o[0]]); }
            seat(&mut c, false, &mut vec![], &p).unwrap();
            let (u, r) = (c.get(c.occlusion.upper.unwrap()).unwrap().pose, rows(&c).unwrap());
            let l = c.get(c.occlusion.lower.unwrap()).unwrap().pose;
            let tilt = u.transform_vector3(r.0.frame.occlusal).dot(-l.transform_vector3(r.1.frame.occlusal)).acos().to_degrees();
            let front = u.transform_vector3(r.0.frame.anterior).dot(l.transform_vector3(r.1.frame.anterior));
            let o = overlap(&c).unwrap();
            let [h, v] = o.incisors.unwrap();
            assert!(tilt < 6.0 && front > 0.99, "{tilt} {front}");
            assert!(h > 0.3 && v > 0.3 && h < 5.0 && v < 5.0, "{h} {v}");
            assert!(o.tripod() && o.deepest[0] < 0.06 && o.deepest[1] < 0.26, "{:?} {:?}", o.areas, o.deepest);
        }
    }

    /// The two landmarks of a molar make its spring: on the scans, whether placed before or after the arch moved.
    #[test]
    fn molar_springs_come_from_the_landmarks() {
        let mut c = two_sheets();
        let (u, l) = (c.occlusion.upper.unwrap(), c.occlusion.lower.unwrap());
        let up = c.get(u).unwrap().pose;
        let on = |x: f64, y: f64| DVec3::new(x, y, bump(x as f32, y as f32) as f64);
        let mark = |c: &mut Case, id: &str, p: DVec3| crate::landmarks::place(c, id, p, None).unwrap();
        // In a slice: a little beside the surface.
        mark(&mut c, "U6_R", up.transform_point3(on(-10.0, -9.0)) + DVec3::Z * 0.4);
        assert!(c.occlusion.springs.is_empty());
        mark(&mut c, "L6_R", on(-10.0, -9.0) - DVec3::Z * 0.4);
        assert_eq!(c.occlusion.springs.iter().map(|s| (s.key.as_str(), s.lower.is_some())).collect::<Vec<_>>(), [("R6", true)]);
        let s = c.occlusion.springs[0].clone();
        assert!(s.upper.distance(on(-10.0, -9.0)) < 0.45 && s.lower.unwrap().distance(on(-10.0, -9.0)) < 0.45);
        // Too far from the scan: nothing, and the reason.
        mark(&mut c, "U6_L", DVec3::new(0.0, 0.0, 90.0));
        mark(&mut c, "L6_L", on(10.0, -9.0));
        assert!(c.occlusion.springs.len() == 1 && molar(&mut c, "L6").unwrap_err().contains("mm de l'empreinte"));
        // The scan put in place afterwards: the same teeth.
        let shift = DAffine3::from_translation(DVec3::new(0.0, 5.0, 0.0));
        mark(&mut c, "U6_L", up.transform_point3(on(10.0, -9.0)));
        assert_eq!(c.occlusion.springs.len(), 2);
        let was = c.occlusion.springs.clone();
        let m = c.get(l).unwrap().mesh.moved(&shift);
        c.get_mut(l).unwrap().mesh = m.into();
        baked(&mut c, l, &shift);
        assert!(c.occlusion.springs[1].lower.unwrap().distance(was[1].lower.unwrap() + DVec3::Y * 5.0) < 1e-9 && c.occlusion.springs[1].upper == was[1].upper);
        let mut c = two_sheets();
        for (id, x) in [("U6_R", -10.0), ("U6_L", 10.0)] { mark(&mut c, id, up.transform_point3(on(x, -9.0))); }
        for (id, x) in [("L6_R", -10.0), ("L6_L", 10.0)] { mark(&mut c, id, on(x, -9.0)); }
        for q in [up.transform_point3(on(0.0, 10.0)), on(0.0, 10.0)] { click(&mut c, "ML", q).unwrap(); }
        assert_eq!(c.occlusion.springs.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["ML", "R6", "L6"]);
        // Three springs are enough to seat; then a landmark corrected on the seated arch still lands on the same tooth.
        seat(&mut c, false, &mut vec![], &Progress::default()).unwrap();
        assert!(ends(&c).iter().all(|e| e.1.distance(e.2.unwrap()) < 1.0));
        let now = c.get(u).unwrap().pose;
        mark(&mut c, "U6_R", now.transform_point3(on(-9.0, -9.0)));
        assert!(c.occlusion.springs.iter().find(|s| s.key == "R6").unwrap().upper.distance(on(-9.0, -9.0)) < 0.1);
        // Another scan: its springs again.
        set_arch(&mut c, false, None);
        assert!(c.occlusion.springs.is_empty());
        set_arch(&mut c, false, Some(l));
        assert_eq!(c.occlusion.full(), 2);
    }

    #[test]
    fn prepared_and_put_back() {
        let mut c = two_sheets();
        let bone = c.add("Os", Role::Bone, sheet(true, 4, 1.0, |_, _| 0.0)).id;
        let (u, n) = (c.occlusion.upper.unwrap(), c.get(c.occlusion.upper.unwrap()).unwrap().mesh.verts.len());
        registration::of_mut(&mut c, u).crowns = Zones(Arc::new((0..n).map(|i| (i % 2) as f32).collect()));
        prepare(&mut c).unwrap();
        assert!(!c.get(bone).unwrap().visible && c.get(u).unwrap().mesh.verts.len() < n);
        assert_eq!(registration::of(&c, u).crowns.0.len(), c.get(u).unwrap().mesh.verts.len());
        let saved = crate::file::from_bytes(&crate::file::to_bytes(&c, &Progress::default()).unwrap()).unwrap();
        assert_eq!(saved.occlusion.untrimmed[0].mesh.verts.len(), c.occlusion.untrimmed[0].mesh.verts.len());
        restore_borders(&mut c);
        show_rest(&mut c);
        assert!(c.get(bone).unwrap().visible && c.get(u).unwrap().mesh.verts.len() == n && registration::of(&c, u).crowns.0.len() == n);
        flip_above(&mut c).unwrap();
        assert!(c.get(u).unwrap().center().z > 5.0);
    }
}
