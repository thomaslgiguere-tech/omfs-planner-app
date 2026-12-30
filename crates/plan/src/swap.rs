//! Two objects brought together: one placed on the other by pairs of points, the part of it to keep chosen by a line,
//! then united to it, or put in the place of the part another line delimits. The objects one starts from never change.
use crate::case::{Case, Id, Object, Role, Zones};
use crate::params::*;
use crate::{guide, parts, record, studio};
use kernel::glam::{DAffine3, DQuat, DVec3};
use kernel::{Mesh, Progress, fit, swap};
use std::sync::Arc;

record! {
    /// A plane drawn across an object, in the object's own coordinates; the side `normal` points to is the chosen one.
    pub struct Line { pub at: DVec3 = DVec3::ZERO, pub normal: DVec3 = DVec3::Z }
}
record! {
    /// The same place on the object that moves and on the one that stays, each in its object's own coordinates.
    pub struct Couple { pub moves: DVec3 = DVec3::ZERO, pub stays: Option<DVec3> = None }
}
record! {
    /// An object made by a swap, and what its receiver kept: triangles.
    pub struct Made { pub object: Id = 0, pub host: Id = 0, pub donor: Id = 0, pub kept: f64 = 0.0, pub open: f64 = 0.0, pub open_before: f64 = 0.0, pub notes: Vec<String> = vec![] }
}
record! {
    pub struct Swap {
        /// The object that stays, the one that is brought to it.
        pub host: Option<Id> = None, pub donor: Option<Id> = None,
        pub pairs: Vec<Couple> = vec![],
        /// Also give it the size the points ask for.
        pub size: bool = true,
        /// mm left between the points once aligned (negative: not aligned).
        pub left: f64 = -1.0,
        /// The part of the donor to keep; the part of the host to replace.
        pub keep: Option<Line> = None, pub limit: Option<Line> = None,
        pub transition: f64 = SWAP_TRANSITION, pub neck: f64 = SWAP_NECK, pub shape: f64 = SWAP_SHAPE, pub softness: f64 = SWAP_SOFTNESS, pub cell: f64 = SWAP_CELL,
        /// The copies that are moved and cut in the place of the objects given.
        pub copies: Vec<Id> = vec![],
        pub made: Vec<Made> = vec![],
    }
}

/// An object leaves the case.
pub fn forget(case: &mut Case, id: Id) {
    let s = &mut case.studio.swap;
    if s.host == Some(id) { (s.host, s.limit) = (None, None); s.pairs.clear(); }
    if s.donor == Some(id) { (s.donor, s.keep) = (None, None); s.pairs.clear(); }
    s.copies.retain(|i| *i != id);
    s.made.retain(|m| m.object != id);
}

pub fn host(case: &Case) -> Option<&Object> { case.at(case.studio.swap.host) }
pub fn donor(case: &Case) -> Option<&Object> { case.at(case.studio.swap.donor) }

pub fn set_host(case: &mut Case, id: Option<Id>) {
    if case.studio.swap.host == id { return; }
    if id.is_some() && case.studio.swap.donor == id { set_donor(case, None); }
    let s = &mut case.studio.swap;
    (s.host, s.limit, s.left) = (id, None, -1.0);
    s.pairs.clear();
}
pub fn set_donor(case: &mut Case, id: Option<Id>) {
    if case.studio.swap.donor == id { return; }
    if id.is_some() && case.studio.swap.host == id { set_host(case, None); }
    let s = &mut case.studio.swap;
    (s.donor, s.keep, s.left) = (id, None, -1.0);
    s.pairs.clear();
}

/// The donor, or its working copy as soon as something is about to change it.
fn work(case: &mut Case) -> Result<Id, String> {
    let id = donor(case).ok_or("Choisissez l'objet à amener")?.id;
    if case.studio.swap.copies.contains(&id) { return Ok(id); }
    let target = case.guide.target;
    let new = guide::copy(case, id)?;
    case.guide.target = target;
    let name = case.free_name(&format!("{} (à placer)", case.get(id).unwrap().name));
    let o = case.get_mut(new).unwrap();
    (o.name, o.color, o.visible, o.locked) = (name, SWAP_COPY_COLOR, true, false);
    if let Some(m) = studio::righted(&case.get(new).unwrap().mesh) { parts::set_base(case, new, m)?; }
    case.studio.swap.donor = Some(new);
    case.studio.swap.copies.push(new);
    Ok(new)
}

/// The working copy moved, turned or stretched, given in the patient's coordinates: what was placed on it follows.
pub fn shift(case: &mut Case, m: DAffine3) -> Result<(), String> {
    let id = work(case)?;
    let bake = studio::stretch(case, id, m)?;
    let normals = bake.matrix3.inverse().transpose();
    let s = &mut case.studio.swap;
    for c in &mut s.pairs { c.moves = bake.transform_point3(c.moves); }
    if let Some(l) = &mut s.keep { *l = Line { at: bake.transform_point3(l.at), normal: (normals * l.normal).normalize() }; }
    case.studio.swap.left = -1.0;
    Ok(())
}

/// The working copy beside the other object, to place the points comfortably. With the size to be adapted: half as big.
pub fn beside(case: &mut Case) -> Result<(), String> {
    let (lo, hi) = host(case).ok_or("Choisissez l'objet qui ne bouge pas")?.bounds();
    let id = work(case)?;
    let (l, h) = case.get(id).unwrap().bounds();
    let k = if case.studio.swap.size { SWAP_BESIDE * (hi - lo).max_element() / (h - l).max_element().max(1e-6) } else { 1.0 };
    let half = (h - l) * k / 2.0;
    // On the patient's right: the left of the screen seen from the front, the panels being on the right.
    let to = DVec3::new(lo.x - half.x - 0.1 * (hi.x - lo.x), (lo.y + hi.y) / 2.0, (lo.z + hi.z) / 2.0);
    shift(case, DAffine3::from_translation(to) * DAffine3::from_scale(DVec3::splat(k)) * DAffine3::from_translation(-(l + h) / 2.0))
}

// --- Pairs of points

/// Does the next click start a pair, on the object that moves?
pub fn starts(case: &Case) -> bool { case.studio.swap.pairs.last().is_none_or(|p| p.stays.is_some()) }
pub fn click(case: &mut Case, at: DVec3) -> Result<(), String> {
    let first = starts(case);
    let o = if first { donor(case) } else { host(case) }.ok_or("Choisissez d'abord les deux objets")?;
    let p = o.pose.inverse().transform_point3(at);
    let s = &mut case.studio.swap;
    if first { s.pairs.push(Couple { moves: p, stays: None }); } else { s.pairs.last_mut().unwrap().stays = Some(p); }
    Ok(())
}
/// The last click taken back.
pub fn unclick(case: &mut Case) { let l = &mut case.studio.swap.pairs; if let Some(p) = l.last_mut() { if p.stays.take().is_none() { l.pop(); } } }

/// Both ends of the whole pairs, in the patient's coordinates.
fn ends(case: &Case) -> Option<(Vec<DVec3>, Vec<DVec3>)> {
    let (a, b) = (donor(case)?.pose, host(case)?.pose);
    Some(case.studio.swap.pairs.iter().filter_map(|p| Some((a.transform_point3(p.moves), b.transform_point3(p.stays?)))).unzip())
}
pub fn whole(case: &Case) -> usize { case.studio.swap.pairs.iter().filter(|p| p.stays.is_some()).count() }

/// The object brought so that its points fall on the other's. Says what is left between them.
pub fn align(case: &mut Case) -> Result<String, String> {
    let (from, to) = ends(case).ok_or("Choisissez d'abord les deux objets")?;
    if from.len() < 3 { return Err("Placez au moins 3 paires de points".into()); }
    if fit::spread(&from).min(fit::spread(&to)) < 0.05 { return Err("Les points sont presque alignés : placez-en un à l'écart des autres".into()); }
    let m = if case.studio.swap.size { fit::similar(&from, &to) } else { fit::rigid(&from, &to, None) };
    shift(case, m)?;
    let (a, b) = ends(case).unwrap();
    let left = (a.iter().zip(&b).map(|(p, q)| p.distance_squared(*q)).sum::<f64>() / a.len() as f64).sqrt();
    case.studio.swap.left = left;
    Ok(format!("Aligné : écart des points {left:.2} mm").replace('.', ","))
}

// --- Lines

fn on(case: &Case, kept: bool) -> Option<&Object> { if kept { donor(case) } else { host(case) } }
fn line(case: &Case, kept: bool) -> Option<&Line> { let s = &case.studio.swap; if kept { s.keep.as_ref() } else { s.limit.as_ref() } }
fn slot(case: &mut Case, kept: bool) -> &mut Option<Line> { let s = &mut case.studio.swap; if kept { &mut s.keep } else { &mut s.limit } }
/// From the plane (height above it is z) to the coordinates of what it is drawn in.
fn frame(l: &Line) -> DAffine3 { DAffine3::from_rotation_translation(DQuat::from_rotation_arc(DVec3::Z, l.normal.normalize()), l.at) }
/// The same, in the patient's coordinates.
pub fn plane(case: &Case, kept: bool) -> Option<DAffine3> { Some(on(case, kept)?.pose * frame(line(case, kept)?)) }
pub fn set_plane(case: &mut Case, kept: bool, world: DAffine3) {
    let Some(inv) = on(case, kept).map(|o| o.pose.inverse()) else { return };
    let m = inv * world;
    *slot(case, kept) = Some(Line { at: m.translation, normal: m.matrix3.z_axis.normalize() });
}

/// A line drawn through an object: the plane through it (patient coordinates). The smaller side is chosen.
pub fn draw(case: &mut Case, kept: bool, at: DVec3, normal: DVec3) -> Result<(), String> {
    if kept { work(case)?; }
    let o = on(case, kept).ok_or("Choisissez d'abord les deux objets")?;
    let inv = o.pose.inverse();
    let l = Line { at: inv.transform_point3(at), normal: inv.transform_vector3(normal).try_normalize().ok_or("Ligne absente")? };
    let turned = Line { normal: -l.normal, ..l.clone() };
    let area = |l: &Line| swap::selected(&o.mesh, &frame(l).inverse(), false).map_or(0.0, |m| m.area());
    let (a, b) = (area(&l), area(&turned));
    if a == 0.0 && b == 0.0 { return Err(format!("La ligne doit traverser {}", o.name)); }
    *slot(case, kept) = Some(if a == 0.0 || b > 0.0 && b < a { turned } else { l });
    Ok(())
}
pub fn turn(case: &mut Case, kept: bool) { if let Some(l) = slot(case, kept) { l.normal = -l.normal; } }

/// What a line selects, in the coordinates of its object: kept in green, replaced in red.
pub fn zone(case: &Case, kept: bool) -> Option<Result<Mesh, String>> { Some(swap::selected(&on(case, kept)?.mesh, &frame(line(case, kept)?).inverse(), !kept)) }

/// Only the green part of the object is kept, cut flat and closed.
pub fn cut(case: &mut Case) -> Result<String, String> {
    let l = case.studio.swap.keep.clone().ok_or("Tracez d'abord la ligne sur l'objet à amener")?;
    let id = work(case)?;
    let m = swap::keep_side(&case.get(id).unwrap().mesh, &frame(&l).inverse())?;
    let o = case.get_mut(id).unwrap();
    o.part = None;
    parts::set_base(case, id, m)?;
    case.studio.swap.keep = None;
    Ok("Seule la partie verte est gardée ; l'objet de départ est intact".into())
}

// --- The swap

pub fn made(case: &Case, id: Id) -> Option<&Made> { case.studio.swap.made.iter().find(|m| m.object == id) }
/// The object already made with this receiver, made again when a setting changes.
pub fn result(case: &Case) -> Option<Id> { let s = &case.studio.swap; s.made.iter().rev().find(|m| Some(m.host) == s.host && Some(m.donor) == s.donor).map(|m| m.object).filter(|i| case.get(*i).is_some()) }

/// What is still missing before the swap, in words.
pub fn missing(case: &Case) -> Option<&'static str> {
    let s = &case.studio.swap;
    if host(case).is_none() || donor(case).is_none() { return Some("Choisissez les deux objets"); }
    if s.limit.is_none() { return Some("Tracez la ligne d'arrêt sur l'objet qui ne bouge pas"); }
    None
}

pub fn make(case: &mut Case, p: &Progress) -> Result<String, String> {
    if let Some(m) = missing(case) { return Err(m.into()); }
    let s = case.studio.swap.clone();
    let (h, d) = (host(case).unwrap(), donor(case).unwrap());
    let to = (h.pose * frame(s.limit.as_ref().unwrap())).inverse();
    let (hm, dm) = (studio::righted(&h.mesh), studio::righted(&d.mesh));
    let rules = swap::Rules { transition: s.transition, neck: s.neck, shape: s.shape, softness: s.softness, cell: s.cell };
    let r = swap::replace(hm.as_ref().unwrap_or(&h.mesh), &(to * h.pose), dm.as_ref().unwrap_or(&d.mesh), &(to * d.pose), &rules, p)?;
    let first = |id: Id| case.get(id).and_then(|o| case.at(o.of)).map_or(String::new(), |o| o.name.clone());
    let (pose, hid, did) = (h.pose, h.id, d.id);
    let name = format!("{} + {}", h.name, if s.copies.contains(&did) { first(did) } else { d.name.clone() });
    let m = Made { object: 0, host: hid, donor: did, kept: r.kept as f64, open: r.open as f64, open_before: r.open_before as f64, notes: r.notes };
    let id = match result(case) {
        Some(id) => { let o = case.get_mut(id).unwrap(); (o.part, o.pose, o.visible) = (None, pose, true); o.zones = Default::default(); parts::set_base(case, id, r.mesh)?; id }
        None => { let name = case.free_name(&name); let o = case.add(&name, Role::Other, r.mesh); (o.pose, o.color) = (pose, SWAP_COLOR); o.id }
    };
    for i in [hid, did] { case.get_mut(i).unwrap().visible = false; }
    case.guide.target = Some(id);
    let l = &mut case.studio.swap.made;
    l.retain(|x| x.object != id);
    l.push(Made { object: id, ..m });
    Ok(if r.open == 0 { "Partie remplacée : raccord fermé, le reste intact. Les objets de départ sont cachés".into() } else { format!("Partie remplacée, mais {} bords ouverts au raccord : bougez la ligne ou augmentez la transition", r.open) })
}

/// The result or the objects it was made from.
pub fn show(case: &mut Case, result: Id, made: bool) {
    let Some(m) = self::made(case, result).cloned() else { return };
    for (id, on) in [(result, made), (m.host, !made), (m.donor, !made)] { if let Some(o) = case.get_mut(id) { o.visible = on; } }
}

/// The result becomes the receiver of another object: what is done is not computed again.
pub fn next(case: &mut Case) -> Result<(), String> {
    let id = result(case).ok_or("Remplacez d'abord une partie")?;
    show(case, id, true);
    set_donor(case, None);
    set_host(case, Some(id));
    for c in std::mem::take(&mut case.studio.swap.copies) { if case.get(c).is_some() { case.remove(c); } }
    case.guide.target = Some(id);
    Ok(())
}

/// How many of the receiver's triangles are still there, to the last decimal.
pub fn intact(case: &Case, id: Id) -> Option<(usize, usize)> {
    let m = made(case, id)?;
    let (o, h) = (case.get(id)?, case.get(m.host)?);
    Some((swap::unchanged(parts::base(o), &h.mesh), m.kept as usize))
}
/// The brushes leave alone what was not replaced: 1 = protected.
pub fn protected(case: &Case, id: Id) -> Option<Zones> {
    let h = case.get(made(case, id)?.host)?;
    let m = parts::base(case.get(id)?);
    let mut v = vec![0.0f32; m.verts.len()];
    for (t, same) in m.tris.iter().zip(swap::same(m, &h.mesh)) { if same { for i in t { v[*i as usize] = 1.0; } } }
    Some(Zones(Arc::new(v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::Vec3;
    use kernel::{repair, shapes};

    fn two() -> (Case, Id, Id) {
        let mut c = Case::default();
        let (x, y, z) = (DVec3::X, DVec3::Y, DVec3::Z);
        let post = |x: f64| shapes::tube(&(0..=30).map(|i| DVec3::new(x, 0.0, -2.0 + i as f64)).collect::<Vec<_>>(), |i| 5.0 + 0.3 * (i as f64 * 0.4).sin(), 48);
        let join = |a: &Mesh, b: &Mesh| kernel::solid::boolean(a, b, &DAffine3::IDENTITY, kernel::solid::Op::Union).unwrap().mesh;
        let bone = join(&join(&shapes::slab(DVec3::new(15.0, 0.0, -5.0), [x, y, z], DVec3::new(50.0, 20.0, 10.0)), &post(0.0)), &post(30.0));
        let o = c.add("Mandibule", Role::Bone, bone);
        o.pose = DAffine3::from_translation(DVec3::new(4.0, -7.0, 50.0)) * DAffine3::from_rotation_y(0.2);
        let h = o.id;
        // Twice too big, elsewhere, turned; on a stand.
        let bust = join(&shapes::ball(Vec3::Z * 40.0, 50, |d| 18.0 + 1.5 * (d.x * 5.0).sin()), &shapes::slab(z * 12.0, [x, y, z], DVec3::new(10.0, 10.0, 24.0)));
        let bust = join(&bust, &shapes::slab(DVec3::ZERO, [x, y, z], DVec3::new(50.0, 40.0, 6.0)));
        let o = c.add("Buste", Role::Other, bust);
        o.pose = DAffine3::from_translation(DVec3::new(-90.0, 0.0, 0.0)) * DAffine3::from_rotation_x(0.9);
        let d = o.id;
        set_host(&mut c, Some(h));
        set_donor(&mut c, Some(d));
        (c, h, d)
    }
    /// Where a point of the donor should end up, in the host's coordinates.
    fn goal(p: DVec3) -> DVec3 { DVec3::new(0.0, 0.0, 4.0) + DQuat::from_rotation_z(0.6) * p * 0.5 }

    #[test]
    fn brought_by_points_with_and_without_its_size() {
        let (mut c, h, d) = two();
        let before = (c.get(d).unwrap().mesh.print(), c.get(d).unwrap().pose, c.get(h).unwrap().mesh.print());
        beside(&mut c).unwrap();
        let w = c.studio.swap.donor.unwrap();
        assert!(w != d && !c.get(d).unwrap().visible && c.get(w).unwrap().visible && c.studio.swap.copies == [w]);
        let (a, b) = (c.get(w).unwrap().bounds(), c.get(h).unwrap().bounds());
        assert!(a.1.x < b.0.x && ((a.1 - a.0).max_element() / (b.1 - b.0).max_element() - 0.5).abs() < 1e-3, "{a:?} {b:?}");
        // The same places as on the object given, wherever the copy stands and whatever its size.
        let k = (c.get(w).unwrap().mesh.max.z / c.get(d).unwrap().mesh.max.z) as f64;
        let points = [DVec3::new(5.0, 5.0, 10.0), DVec3::new(-5.0, 5.0, 12.0), DVec3::new(5.0, -5.0, 15.0), DVec3::new(0.0, 0.0, 58.0)];
        assert_eq!(align(&mut c).unwrap_err(), "Placez au moins 3 paires de points");
        for p in points {
            assert!(starts(&c));
            let at = c.get(w).unwrap().pose.transform_point3(p * k);
            click(&mut c, at).unwrap();
            assert!(!starts(&c));
            let at = c.get(h).unwrap().pose.transform_point3(goal(p));
            click(&mut c, at).unwrap();
        }
        let said = align(&mut c).unwrap();
        assert!(said.contains("0,00 mm") && c.studio.swap.left < 1e-4, "{said}");
        let (o, q) = (c.get(w).unwrap(), c.get(h).unwrap());
        for v in c.get(d).unwrap().mesh.verts.iter().zip(&o.mesh.verts).step_by(97) { assert!(o.pose.transform_point3(v.1.as_dvec3()).distance(q.pose.transform_point3(goal(v.0.as_dvec3()))) < 1e-3); }
        assert!((o.pose.matrix3.determinant() - 1.0).abs() < 1e-9 && o.mesh.volume() > 0.0);
        assert_eq!((c.get(d).unwrap().mesh.print(), c.get(d).unwrap().pose, c.get(h).unwrap().mesh.print()), before);
        // Size left alone: the best place there is, the points not quite together.
        let size = c.get(w).unwrap().mesh.volume();
        shift(&mut c, DAffine3::from_scale(DVec3::splat(1.1))).unwrap();
        c.studio.swap.size = false;
        align(&mut c).unwrap();
        assert!((c.get(w).unwrap().mesh.volume() / size - 1.331).abs() < 1e-3 && c.studio.swap.left > 0.3);
        // Points on one line say nothing of the turn.
        c.studio.swap.pairs = (0..4).map(|i| Couple { moves: DVec3::X * i as f64, stays: Some(DVec3::Y * i as f64) }).collect();
        assert!(align(&mut c).unwrap_err().contains("presque alignés"));
        unclick(&mut c);
        assert!(!starts(&c) && whole(&c) == 3);
        unclick(&mut c);
        assert!(starts(&c) && c.studio.swap.pairs.len() == 3);
    }

    #[test]
    fn the_stand_left_out_and_a_condyle_replaced() {
        let (mut c, h, d) = two();
        let pose = c.get(d).unwrap().pose;
        // Any side of the line: the smaller part is chosen, then the other one asked for.
        draw(&mut c, true, pose.transform_point3(DVec3::new(0.0, 5.0, 14.0)), pose.transform_vector3(DVec3::Z)).unwrap();
        let w = c.studio.swap.donor.unwrap();
        let up = |c: &Case| c.studio.swap.keep.as_ref().unwrap().normal.z > 0.0;
        if !up(&c) { turn(&mut c, true); }
        assert!(zone(&c, true).unwrap().unwrap().min.z > 13.9);
        cut(&mut c).unwrap();
        let m = c.get(w).unwrap().mesh.clone();
        assert!(repair::is_closed(&m.tris) && (m.min.z - 14.0).abs() < 1e-4 && c.studio.swap.keep.is_none() && c.get(d).unwrap().mesh.min.z < -2.9);
        // In its place, on the first post; the second one is not touched.
        let to = c.get(h).unwrap().pose * DAffine3::from_translation(DVec3::Z * 4.0) * DAffine3::from_scale(DVec3::splat(0.5)) * c.get(w).unwrap().pose.inverse();
        shift(&mut c, to).unwrap();
        assert_eq!(missing(&c), Some("Tracez la ligne d'arrêt sur l'objet qui ne bouge pas"));
        let pose = c.get(h).unwrap().pose;
        draw(&mut c, false, pose.transform_point3(DVec3::new(0.0, -5.0, 14.0)), pose.transform_vector3(-DVec3::Z)).unwrap();
        assert!(c.studio.swap.limit.as_ref().unwrap().normal.z > 0.99 && missing(&c).is_none());
        c.studio.swap.cell = 0.15;
        make(&mut c, &Default::default()).unwrap();
        let id = result(&c).unwrap();
        let o = c.get(id).unwrap();
        assert!(o.name == "Mandibule + Buste" && o.visible && !c.get(h).unwrap().visible && !c.get(w).unwrap().visible, "{}", o.name);
        assert!(repair::is_closed(&o.mesh.tris) && o.mesh.max.z > 32.0);
        let (now, kept) = intact(&c, id).unwrap();
        assert!(now == kept && kept > 100);
        // The brushes reach the new part only.
        let z = protected(&c, id).unwrap();
        assert!(z.0.iter().zip(&o.mesh.verts).all(|(z, v)| if v.z <= 14.0 || v.x > 20.0 { *z == 1.0 } else { v.z < 16.0 || *z == 0.0 }));
        // Made again in the same object; kept in the file.
        c.studio.swap.transition = 4.0;
        make(&mut c, &Default::default()).unwrap();
        assert!(result(&c) == Some(id) && c.studio.swap.made.len() == 1);
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        assert_eq!(r.studio.swap, c.studio.swap);
        // Another object on the same receiver, without computing the first again.
        next(&mut c).unwrap();
        assert!(c.studio.swap.host == Some(id) && c.studio.swap.donor.is_none() && c.studio.swap.limit.is_none() && c.get(w).is_none() && c.get(d).is_some() && c.get(h).is_some());
        let first = c.get(id).unwrap().mesh.clone();
        set_donor(&mut c, Some(d));
        beside(&mut c).unwrap();
        let w = c.studio.swap.donor.unwrap();
        let pose = c.get(id).unwrap().pose;
        let k = c.get(w).unwrap().mesh.max.z as f64 / 58.0;
        let to = pose * DAffine3::from_translation(DVec3::new(30.0, 0.0, 4.0)) * DAffine3::from_scale(DVec3::splat(0.5 / k)) * c.get(w).unwrap().pose.inverse();
        shift(&mut c, to).unwrap();
        draw(&mut c, false, pose.transform_point3(DVec3::new(30.0, -5.0, 16.0)), pose.transform_vector3(DVec3::Z)).unwrap();
        make(&mut c, &Default::default()).unwrap();
        let two = result(&c).unwrap();
        let (now, kept) = intact(&c, two).unwrap();
        assert!(two != id && now == kept && kept > first.tris.len() / 2 && repair::is_closed(&c.get(two).unwrap().mesh.tris));
        c.remove(two);
        assert!(result(&c).is_none() && made(&c, id).is_some());
    }

    #[test]
    fn stretched_where_it_stands() {
        let (mut c, _, d) = two();
        let o = c.get(d).unwrap();
        let (a, mid) = (o.bounds(), o.center());
        shift(&mut c, DAffine3::from_translation(mid) * DAffine3::from_scale(DVec3::new(1.0, 1.0, 1.5)) * DAffine3::from_translation(-mid)).unwrap();
        let b = donor(&c).unwrap().bounds();
        assert!(((b.1.z - b.0.z) / (a.1.z - a.0.z) - 1.5).abs() < 1e-4 && ((b.1.x - b.0.x) / (a.1.x - a.0.x) - 1.0).abs() < 1e-4 && ((b.0.z - mid.z) / (a.0.z - mid.z) - 1.5).abs() < 1e-4);
    }
}
