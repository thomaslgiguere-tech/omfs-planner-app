//! Conical pins between a guide and its cap (or between two dental models): the female under the osteotomy plane, the
//! male hanging from the cap by a curved arm, bone rests under the arms, braces between them. Only places are kept;
//! every solid is derived from them, so it follows the osteotomy, the segment and the sizes.
use crate::case::{Case, Id, Object, Role};
use crate::guide::{self, Rod};
use crate::params::*;
use crate::parts::{self, Kind};
use crate::splint::fr;
use crate::json::Json;
use crate::{genio, movement, record};
use kernel::glam::DVec3;
use kernel::{Mesh, shapes};

const SIDES: usize = 48;
const SINK: f64 = 0.5; // mm the arm goes past both ends, into what it joins
const OVERSHOOT: f64 = 1.0; // mm the bore goes past the plane

record! {
    pub struct Settings {
        pub cap: Option<Id> = None,
        pub base: f64 = PIN_BASE_DIAMETER, pub tip: f64 = PIN_TIP_DIAMETER, pub cone: f64 = PIN_CONE_LENGTH,
        pub clearance: f64 = PIN_CLEARANCE, pub tip_gap: f64 = PIN_TIP_GAP,
        pub wall: f64 = PIN_WALL, pub floor: f64 = PIN_FLOOR, pub embed: f64 = PIN_EMBED,
        pub shoulder: f64 = PIN_SHOULDER_DIAMETER, pub back: f64 = PIN_BACK_LENGTH,
        pub arm: f64 = PIN_ARM_DIAMETER, pub stem: f64 = PIN_STEM_DIAMETER,
        pub rest: f64 = BONE_REST_THICKNESS, pub rest_gap: f64 = BONE_REST_GAP,
        pub braces: bool = false, pub brace_at: f64 = PIN_BRACE_AT, pub brace: f64 = PIN_BRACE_DIAMETER,
    }
}
record! {
    pub struct Site {
        pub n: u32 = 0,
        /// Between two dental models, not a guide and its cap.
        pub model: bool = false,
        /// Carries the female.
        pub part: Id = 0,
        /// A point of the pin's axis, on the part; for models, on the base plane.
        pub foot: DVec3 = DVec3::ZERO,
        /// Direction out of the female, on the part (guides: that of the osteotomy when it was placed).
        pub up: DVec3 = DVec3::Z,
        /// Carries the male and its arm.
        pub cap: Option<Id> = None,
        pub male: bool = false,
        /// Where the arm leaves the cap and the direction out of it, on the cap.
        pub arm: Option<(DVec3, DVec3)> = None,
        /// (bone, point on it)
        pub rest: Option<(Id, DVec3)> = None,
    }
}
impl Site { pub fn name(&self) -> String { format!("{} {}", if self.model { "Pin modèle" } else { "Pin" }, self.n) } }

/// (part, source, name, kind, added, mesh in the part's coordinates)
type Piece = (Id, String, String, Kind, bool, Mesh);
#[derive(Default)]
pub struct Made {
    pub pieces: Vec<Piece>,
    pub said: Vec<String>,
    /// Per cap: what its pins occupy near each guide, in patient coordinates.
    pub on_cap: Vec<(Id, Vec<(Id, Rod)>)>,
}

fn revolve(profile: &[(f64, f64)], at: DVec3, axis: DVec3) -> Mesh {
    let (u, v) = axis.any_orthonormal_pair();
    // The pair turned so that u, v, axis are right-handed whatever the axis.
    let v = if u.cross(v).dot(axis) < 0.0 { -v } else { v };
    let mut verts = vec![];
    for (h, r) in profile { for k in 0..SIDES { let a = k as f64 / SIDES as f64 * std::f64::consts::TAU; verts.push((at + axis * *h + (u * a.cos() + v * a.sin()) * *r).as_vec3()); } }
    let rings = profile.len();
    verts.extend([(at + axis * profile[0].0).as_vec3(), (at + axis * profile[rings - 1].0).as_vec3()]);
    let id = |i: usize, k: usize| (i * SIDES + k % SIDES) as u32;
    let (a, b) = ((rings * SIDES) as u32, (rings * SIDES) as u32 + 1);
    let mut tris = vec![];
    for k in 0..SIDES {
        for i in 0..rings - 1 { tris.extend([[id(i, k), id(i, k + 1), id(i + 1, k + 1)], [id(i, k), id(i + 1, k + 1), id(i + 1, k)]]); }
        tris.extend([[a, id(0, k + 1), id(0, k)], [b, id(rings - 1, k), id(rings - 1, k + 1)]]);
    }
    Mesh::new(verts, tris)
}
fn male(p: &Settings) -> Vec<(f64, f64)> { let (b, t) = (p.base / 2.0, p.tip / 2.0); vec![(-p.cone + p.tip_gap, t + (b - t) * p.tip_gap / p.cone), (0.0, b), (0.0, p.shoulder / 2.0), (p.back, p.shoulder / 2.0)] }
fn bore(p: &Settings) -> Vec<(f64, f64)> { let (b, t) = (p.base / 2.0 + p.clearance, p.tip / 2.0 + p.clearance); vec![(-p.cone, t), (0.0, b), (OVERSHOOT, b)] }
fn boss(p: &Settings) -> Vec<(f64, f64)> { let r = p.base / 2.0 + p.wall; vec![(-p.cone - p.floor, r), (0.0, r)] }

/// The osteotomy plane before any movement: a point, and its normal towards the teeth.
pub fn plane(case: &Case) -> Option<(DVec3, DVec3)> {
    if !case.genio.planned && case.genio.applied == Json::Null { return None; }
    let at = genio::anchor(case)?;
    Some((at.transform_point3(-DVec3::Z * case.genio.below), at.transform_vector3(genio::normal(&case.genio)).normalize()))
}
/// The same on a part, in its own coordinates: it goes along with the guide.
fn plane_on(case: &Case, o: &Object) -> Option<(DVec3, DVec3)> { let to = movement::preop(case, o).inverse(); plane(case).map(|(p, n)| (to.transform_point3(p), to.transform_vector3(n).normalize())) }

/// Where the shoulder stops and the direction out of the female, on the part.
fn stop_on(case: &Case, o: &Object, s: &Site) -> (DVec3, DVec3) {
    let p = &case.guide.pins;
    if s.model { return (s.foot + s.up * (p.cone + p.floor), s.up); }
    match plane_on(case, o) { Some((point, n)) => (s.foot + n * (point - s.foot).dot(n), n), None => (s.foot, s.up) }
}
/// The same in patient coordinates.
pub fn stop(case: &Case, s: &Site) -> Option<(DVec3, DVec3)> { let o = case.get(s.part)?; let (p, n) = stop_on(case, o, s); Some((o.pose.transform_point3(p), o.pose.transform_vector3(n))) }

/// From a point to the closest place of a part, across `axis`: end sunk into it, distance.
fn reach_to(m: &Mesh, from: DVec3, axis: DVec3) -> (DVec3, f64) {
    let d = m.nearest(from.as_vec3()).point.as_dvec3() - from;
    let flat = d - axis * d.dot(axis);
    let gap = flat.length();
    if gap < 1e-6 { (from, 0.0) } else { (from + flat / gap * (gap + PIN_STEM_SINK), gap) }
}

fn arm_path(start: DVec3, normal: DVec3, end: DVec3, axis: DVec3) -> Vec<DVec3> {
    let long = end.distance(start);
    let n = ((long / 0.5) as usize).max(16);
    let p = [start - normal * SINK, start + normal * long / 3.0, end + axis * long / 3.0, end - axis * SINK];
    (0..n).map(|k| { let t = k as f64 / (n - 1) as f64; let s = 1.0 - t; p[0] * s * s * s + p[1] * 3.0 * s * s * t + p[2] * 3.0 * s * t * t + p[3] * t * t * t }).collect()
}
/// Smallest radius of curvature: under the tube's radius, it folds on itself.
fn tightest(path: &[DVec3]) -> f64 {
    path.windows(3).map(|w| { let (a, b, c) = (w[1] - w[0], w[2] - w[1], w[2] - w[0]); let k = a.cross(b).length(); if k < 1e-9 { f64::MAX } else { a.length() * b.length() * c.length() / (2.0 * k) } }).fold(f64::MAX, f64::min)
}

/// The arm's middle line in patient coordinates.
pub fn arm(case: &Case, s: &Site) -> Option<Vec<DVec3>> {
    let (cap, (at, n)) = (case.at(s.cap)?, s.arm?);
    let (stop, axis) = stop(case, s)?;
    Some(arm_path(cap.pose.transform_point3(at), cap.pose.transform_vector3(n), stop + axis * case.guide.pins.back, axis))
}
fn along(path: &[DVec3], f: f64) -> DVec3 {
    let total: f64 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = f * total;
    for w in path.windows(2) { let l = w[0].distance(w[1]); if left <= l { return w[0].lerp(w[1], left / l.max(1e-12)); } left -= l; }
    path[path.len() - 1]
}

/// A block from the arm down to the bone, its foot fitted to the bone. Patient coordinates.
fn rest(case: &Case, s: &Site) -> Result<Mesh, String> {
    let p = &case.guide.pins;
    let (id, at) = s.rest.ok_or("sans appui")?;
    let bone = case.get(id).ok_or("l'os cliqué n'est plus dans le cas")?;
    let path = arm(case, s).ok_or("faites d'abord le bras")?;
    let (r, to) = (p.arm / 2.0, bone.pose.transform_point3(at));
    let i = (0..path.len()).min_by(|a, b| path[*a].distance(to).total_cmp(&path[*b].distance(to))).unwrap();
    let length = path[i].distance(to);
    if length < r { return Err("le bras touche déjà l'os à cet endroit".into()); }
    let down = (to - path[i]) / length;
    let tangent = path[(i + 1).min(path.len() - 1)] - path[i.max(1) - 1];
    let across = tangent.cross(down).try_normalize().unwrap_or_else(|| down.any_orthonormal_vector());
    let forward = across.cross(down);
    let top = path[i] - down * 0.3 * r; // past the middle line: no tangent contact with the tube
    let n = ((2.0 * r / BONE_REST_GRID).ceil() as usize).max(2) + 1;
    let m = ((p.rest / BONE_REST_GRID).ceil() as usize).max(2) + 1;
    let inv = bone.pose.inverse();
    let (mut tops, mut feet) = (vec![], vec![]);
    for a in 0..n {
        for b in 0..m {
            let q = top + across * (2.0 * a as f64 / (n - 1) as f64 - 1.0) * r + forward * (b as f64 / (m - 1) as f64 - 0.5) * p.rest;
            let hit = bone.mesh.hit(inv.transform_point3(q).as_vec3(), inv.transform_vector3(down).as_vec3()).map(|h| h.0 as f64).filter(|t| *t < 2.0 * length + 10.0);
            // Off the bone's edge: flat, at the clicked depth.
            feet.push(q + down * hit.map_or((to - q).dot(down), |t| t - p.rest_gap));
            tops.push(q);
        }
    }
    if let Some((point, normal)) = plane(case) {
        let low = feet.iter().map(|f| (*f - point).dot(normal)).fold(f64::MAX, f64::min);
        if low < BONE_REST_CUT_MARGIN { return Err(format!("trop près du trait d'ostéotomie : {} mm, il faut au moins {} mm au-dessus", fr(low, 1), fr(BONE_REST_CUT_MARGIN, 1))); }
    }
    let k = (n * m) as u32;
    let id = |a: usize, b: usize| (a * m + b) as u32;
    let mut tris = vec![];
    for a in 0..n - 1 {
        for b in 0..m - 1 {
            let [p, q, r, s] = [id(a, b), id(a + 1, b), id(a + 1, b + 1), id(a, b + 1)];
            tris.extend([[p, q, r], [p, r, s], [r + k, q + k, p + k], [s + k, r + k, p + k]]);
        }
    }
    for (a, b) in kernel::repair::open_edges(&tris[..].iter().filter(|t| t[0] < k).copied().collect::<Vec<_>>()) { tris.extend([[b, a, a + k], [b, a + k, b + k]]); }
    Ok(Mesh::new(tops.iter().chain(&feet).map(|p| p.as_vec3()).collect(), tris))
}

/// Pairs of neighbouring arms across the face.
fn neighbours(case: &Case) -> Vec<(&Site, &Site)> {
    let side = case.axes()[0];
    let mut l: Vec<(f64, &Site)> = case.guide.sites.iter().filter(|s| !s.model && arm(case, s).is_some()).filter_map(|s| Some((stop(case, s)?.0.dot(side), s))).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    l.windows(2).map(|w| (w[0].1, w[1].1)).collect()
}

/// Everything the pins ask of the parts.
pub fn made(case: &Case) -> Made {
    let p = &case.guide.pins;
    let mut out = Made::default();
    for s in &case.guide.sites {
        let Some(o) = case.get(s.part) else { continue };
        let (at, axis) = stop_on(case, o, s);
        let name = s.name();
        let tag = |what: &str| format!("pin {} {what}", s.n);
        out.pieces.push((s.part, tag("bossage"), format!("{name} : bossage"), Kind::Join, true, revolve(&boss(p), at, axis)));
        if let Some(m) = stem_on(case, o, s) { out.pieces.push((s.part, tag("pont"), format!("{name} : {}", if s.model { "tige" } else { "pont" }), Kind::Join, true, m)); }
        out.pieces.push((s.part, tag("logement"), format!("{name} : logement"), Kind::Cut, false, revolve(&bore(p), at, axis)));
        if !s.male { continue; }
        let Some(cap) = case.at(s.cap) else { continue };
        if !s.model && in_the_way(parts::base(o), at, axis, p) {
            let r = p.shoulder / 2.0 + p.clearance;
            out.pieces.push((s.part, tag("passage"), format!("{name} : passage du mâle"), Kind::Cut, false, revolve(&[(0.0, r), (PIN_MALE_CHANNEL, r)], at, axis)));
        }
        let to = cap.pose.inverse();
        let (at, axis) = (o.pose.transform_point3(at), o.pose.transform_vector3(axis).normalize());
        let mut rods = vec![(s.part, Rod { a: at - axis * p.cone, b: at, d: p.base }), (s.part, Rod { a: at, b: at + axis * p.back, d: p.shoulder })];
        out.pieces.push((cap.id, tag("mâle"), format!("{name} : mâle"), Kind::Join, true, revolve(&male(p), to.transform_point3(at), to.transform_vector3(axis))));
        if let Some(path) = arm(case, s) {
            if tightest(&path) < p.arm / 2.0 { out.said.push(format!("{name} : le bras se plie trop serré (départ trop proche de la pin)")); }
            rods.extend(path.windows(2).map(|w| (s.part, Rod { a: w[0], b: w[1], d: p.arm })));
            let local: Vec<DVec3> = path.iter().map(|q| to.transform_point3(*q)).collect();
            out.pieces.push((cap.id, tag("bras"), format!("{name} : bras"), Kind::Join, true, shapes::tube(&local, |_| p.arm / 2.0, SIDES)));
            if s.rest.is_some() { match rest(case, s) {
                Ok(m) => out.pieces.push((cap.id, tag("appui"), format!("{name} : appui osseux"), Kind::Join, true, m.moved(&to))),
                Err(e) => out.said.push(format!("{name} : appui osseux retiré, {e}")),
            } }
        }
        match out.on_cap.iter_mut().find(|c| c.0 == cap.id) { Some(c) => c.1.extend(rods), None => out.on_cap.push((cap.id, rods)) }
    }
    if p.braces { for (a, b) in neighbours(case) {
        let (Some(pa), Some(pb), Some(cap)) = (arm(case, a), arm(case, b), case.at(a.cap)) else { continue };
        let (x, y) = (along(&pa, p.brace_at), along(&pb, p.brace_at));
        let Some(u) = (y - x).try_normalize() else { continue };
        let (x, y) = (x - u * p.arm / 4.0, y + u * p.arm / 4.0);
        let name = format!("Renfort entre bras {}-{}", a.n, b.n);
        let near = (1..15).map(|k| x.lerp(y, k as f64 / 15.0)).flat_map(|q| case.of_role(Role::Bone).filter(|o| o.visible).map(move |o| o.nearest(q).0.distance(q))).fold(f64::MAX, f64::min) - p.brace / 2.0;
        if near < PIN_BRACE_BONE_CLEARANCE { out.said.push(format!("{name} à {} mm de l'os : déplacez-le le long des bras", fr(near.max(0.0), 1))); }
        let to = cap.pose.inverse();
        if let Some(c) = out.on_cap.iter_mut().find(|c| c.0 == cap.id) { c.1.push((a.part, Rod { a: x, b: y, d: p.brace })); }
        out.pieces.push((cap.id, format!("renfort bras {}-{}", a.n, b.n), name, Kind::Join, true, shapes::cone(to.transform_point3(x), to.transform_point3(y), p.brace / 2.0, p.brace / 2.0, SIDES)));
    } }
    out
}

/// What joins a female slid away to its part: a bridge as deep as the boss, or a rod lying on a model's base.
fn stem_on(case: &Case, o: &Object, s: &Site) -> Option<Mesh> {
    let p = &case.guide.pins;
    let (at, axis) = stop_on(case, o, s);
    let m = parts::base(o);
    if s.model {
        let from = s.foot + axis * p.stem / 2.0;
        let (end, gap) = reach_to(m, from, axis);
        return (gap > 1e-6).then(|| shapes::cone(from, end, p.stem / 2.0, p.stem / 2.0, SIDES));
    }
    let (depth, half) = (p.cone + p.floor, p.base / 2.0 + p.wall);
    let from = at - axis * depth / 2.0;
    let (end, gap) = reach_to(m, from, axis);
    if gap <= half - p.embed { return None; }
    let u = (end - from).normalize();
    Some(shapes::slab((from + end) / 2.0, [u, axis.cross(u), axis], DVec3::new(end.distance(from), 2.0 * half, depth)))
}
/// Does the male, above the plane, meet the guide's own body?
fn in_the_way(m: &Mesh, at: DVec3, axis: DVec3, p: &Settings) -> bool {
    let (u, v) = axis.any_orthonormal_pair();
    (1..=8).any(|h| {
        let c = at + axis * (h as f64 / 8.0 * p.back);
        std::iter::once(c).chain((1..=3).flat_map(|r| (0..16).map(move |k| (r, k))).map(|(r, k)| { let a = k as f64 / 8.0 * std::f64::consts::PI; c + (u * a.cos() + v * a.sin()) * p.shoulder / 2.0 * r as f64 / 3.0 })).any(|q| m.signed_distance(q.as_vec3()) < 0.0)
    })
}

// --- Placing them

/// The axis of a female for a click on the guide (patient coordinates): its boss just sinks into the clicked face.
pub fn foot_at(case: &Case, part: Id, click: DVec3, normal: DVec3) -> Option<DVec3> {
    let o = case.get(part)?;
    let n = slide_plane(case, part)?.1;
    let p = &case.guide.pins;
    if o.role == Role::Model {
        // On the base plane, beside the wall clicked on.
        let (q, out) = (slide_plane(case, part)?.0, normal - n * normal.dot(n));
        let side = if out.length() > 0.5 { out.normalize() * (p.base / 2.0 + p.wall) } else { DVec3::ZERO };
        return Some(click - n * (click - q).dot(n) + side);
    }
    Some(click + (normal - n * normal.dot(n)).normalize_or_zero() * (p.base / 2.0 + p.wall - p.embed))
}
/// The plane where a female slides, in patient coordinates.
pub fn slide_plane(case: &Case, part: Id) -> Option<(DVec3, DVec3)> { let o = case.get(part)?; if o.role == Role::Model { return crate::model::floor(case, part); } let (p, n) = plane_on(case, o)?; Some((o.pose.transform_point3(p), o.pose.transform_vector3(n))) }

fn number(case: &Case, model: bool) -> u32 { (1..).find(|n| !case.guide.sites.iter().any(|s| s.n == *n && s.model == model)).unwrap() }

/// A female not placed yet, to be shown under the mouse.
pub fn draft(case: &Case, part: Id, foot: DVec3) -> Result<Site, String> {
    let o = case.get(part).ok_or("Choisissez le guide")?;
    if o.role == Role::Model {
        let upper = crate::model::pin_models(case).1.ok_or("Créez d'abord le modèle du haut")?;
        return draft_model(case, part, upper, foot, crate::model::floor(case, part).ok_or("Modèle introuvable")?.1);
    }
    let (_, up) = plane_on(case, o).ok_or("Il faut le trait d'ostéotomie (panneau Ostéotomie)")?;
    Ok(Site { n: number(case, false), part, foot: o.pose.inverse().transform_point3(foot), up, ..Default::default() })
}
/// The same standing on a model's base plane (point on it, direction to the teeth, on the model).
pub fn draft_model(case: &Case, lower: Id, upper: Id, foot: DVec3, up: DVec3) -> Result<Site, String> {
    let o = case.get(lower).ok_or("Choisissez le modèle du bas")?;
    let to = o.pose.inverse();
    Ok(Site { n: number(case, true), model: true, part: lower, foot: to.transform_point3(foot), up: to.transform_vector3(up).normalize(), cap: Some(upper), ..Default::default() })
}
/// Its shape in patient coordinates.
pub fn ghost(case: &Case, s: &Site) -> Vec<Mesh> {
    let Some(o) = case.get(s.part) else { return vec![] };
    let (at, axis) = stop_on(case, o, s);
    let mut l = vec![revolve(&boss(&case.guide.pins), at, axis)];
    l.extend(stem_on(case, o, s));
    l.into_iter().map(|m| m.moved(&o.pose)).collect()
}
pub fn add(case: &mut Case, s: Site) -> Result<String, String> {
    let name = s.name();
    case.guide.sites.push(s);
    guide::sync(case);
    Ok(format!("{name} placée"))
}
pub fn slide(case: &mut Case, n: u32, model: bool, foot: DVec3) {
    let Some(k) = case.guide.sites.iter().position(|s| s.n == n && s.model == model) else { return };
    let Some(to) = case.get(case.guide.sites[k].part).map(|o| o.pose.inverse()) else { return };
    let s = &mut case.guide.sites[k];
    let p = to.transform_point3(foot);
    // Along the plane only: never up or down the axis.
    s.foot = if s.model { p - s.up * (p - s.foot).dot(s.up) } else { p };
    guide::sync(case);
}
pub fn remove(case: &mut Case, n: u32, model: bool) { case.guide.sites.retain(|s| s.n != n || s.model != model); guide::sync(case); }

/// The object that receives the arms: chosen, else the only cap.
pub fn cap(case: &Case) -> Option<Id> {
    case.at(case.guide.pins.cap).map(|o| o.id).or_else(|| { let l: Vec<Id> = case.of_role(Role::Splint).map(|o| o.id).collect(); match l[..] { [a] => Some(a), _ => case.splint.made.iter().rev().find(|m| m.kind == crate::splint::Kind::Cap && case.get(m.id).is_some()).map(|m| m.id) } })
}
/// The next pin waiting for its arm.
pub fn waiting(case: &Case, model: bool) -> Option<&Site> { case.guide.sites.iter().find(|s| s.model == model && s.arm.is_none()) }
pub fn set_arm(case: &mut Case, n: u32, model: bool, cap: Id, at: DVec3, normal: DVec3) -> Result<String, String> {
    let to = case.get(cap).filter(|o| parts::can_carry(o)).ok_or("Choisissez la chape")?.pose.inverse();
    let s = case.guide.sites.iter_mut().find(|s| s.n == n && s.model == model).ok_or("Pin introuvable")?;
    if s.part == cap { return Err("La chape et le guide sont le même objet".into()); }
    (s.cap, s.male, s.arm) = (Some(cap), true, Some((to.transform_point3(at), to.transform_vector3(normal).normalize())));
    let name = s.name();
    if !model { case.guide.pins.cap = Some(cap); }
    guide::sync(case);
    Ok(format!("{name} : bras fait"))
}
/// A bone rest under the arm that passes closest to the clicked point; refused where it would hinder the cut.
pub fn set_rest(case: &mut Case, bone: Id, at: DVec3) -> Result<String, String> {
    let k = (0..case.guide.sites.len()).filter(|k| !case.guide.sites[*k].model).filter_map(|k| Some((arm(case, &case.guide.sites[k])?.iter().map(|q| q.distance(at)).fold(f64::MAX, f64::min), k))).min_by(|a, b| a.0.total_cmp(&b.0)).ok_or("Faites d'abord les bras depuis la chape")?.1;
    let local = case.get(bone).ok_or("Cliquez sur l'os")?.pose.inverse().transform_point3(at);
    let s = Site { rest: Some((bone, local)), ..case.guide.sites[k].clone() };
    rest(case, &s).map_err(|e| format!("{} : {e}", s.name()))?;
    let name = s.name();
    case.guide.sites[k] = s;
    guide::sync(case);
    Ok(format!("{name} : appui osseux"))
}
