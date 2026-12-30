//! Segment movement: six numbers on clinical axes, about a pivot. The pose is always recomputed from the numbers and
//! the pre-op pose, so "back to pre-op" is exact and the numbers never drift.
use crate::case::{Case, Id, Object, Role};
use crate::json::Data;
use crate::{choices, frame, landmarks, record};
use kernel::glam::{DAffine3, DMat3, DVec3, EulerRot};

choices! {
    pub enum Preset { Genio = "Menton (génioplastie)", Lefort = "Le Fort I", Bsso = "Mandibule distale", ProxR = "Proximal droit", ProxL = "Proximal gauche" }
}
impl Preset {
    pub fn tracked(self) -> &'static [&'static str] { match self { Preset::Genio => &["POG", "ME"], Preset::Lefort => &["ANS", "A", "UI", "PNS"], Preset::Bsso => &["LI", "B", "POG", "ME"], Preset::ProxR => &["GO_R"], Preset::ProxL => &["GO_L"] } }
    pub fn pivots(self) -> &'static [&'static str] { match self { Preset::Genio => &["POG", "ME", "CENTRE"], Preset::Lefort => &["UI", "ANS", "A", "PNS", "CENTRE"], Preset::Bsso => &["LI", "POG", "CENTRE"], Preset::ProxR => &["HA_R"], Preset::ProxL => &["HA_L"] } }
    pub fn proximal(self) -> bool { matches!(self, Preset::ProxR | Preset::ProxL) }
    pub fn mandibular(self) -> bool { self.proximal() || self == Preset::Bsso }
}

record! {
    pub struct Movement {
        pub preset: Preset = Preset::Genio,
        /// mm: left (+), anterior (+), up (+).
        pub shift: [f64; 3] = [0.0; 3],
        /// degrees: pitch (+ front up), roll (+ left side up), yaw (+ front to the left).
        pub turn: [f64; 3] = [0.0; 3],
        /// On the osteotomy plane's axes instead of the reference frame's.
        pub on_cut: bool = false,
        pub pivot_kind: String = "CENTRE".into(),
        /// Patient coordinates, before the movement.
        pub pivot: DVec3 = DVec3::ZERO,
        pub preop: DAffine3 = DAffine3::IDENTITY,
        /// Movement decided: no handles, no labels, no window over the view.
        pub locked: bool = false,
        pub labels: bool = true,
        /// Objects carried along, with their own pre-op pose.
        pub followers: Vec<(Id, DAffine3)> = vec![],
    }
}

impl Movement {
    pub fn moved(&self) -> bool { self.shift.iter().chain(&self.turn).any(|v| v.abs() > 1e-6) }
}

pub fn pivot_name(kind: &str) -> &str { if kind == "CENTRE" { "Centre du segment" } else { landmarks::name(kind) } }

/// Left, posterior, up on the genioplasty's cut: advancing slides along the cut, never sideways.
fn cut_axes(case: &Case) -> Option<DMat3> {
    let f = case.frame?.matrix3;
    let up = (crate::genio::anchor(case)?.matrix3 * crate::genio::normal(&case.genio)).normalize();
    let back = up.cross(f.x_axis).normalize();
    Some(DMat3::from_cols(back.cross(up), back, up))
}

pub fn axes(case: &Case, m: &Movement) -> Option<DMat3> {
    m.on_cut.then(|| cut_axes(case)).flatten().or(case.frame.map(|f| f.matrix3))
}

fn rotation(t: [f64; 3]) -> DMat3 { let r = f64::to_radians; DMat3::from_euler(EulerRot::ZYX, r(t[2]), r(-t[1]), r(-t[0])) }

/// The movement the numbers describe, in patient coordinates.
pub fn world(case: &Case, m: &Movement) -> DAffine3 {
    let Some(a) = axes(case, m) else { return DAffine3::IDENTITY };
    let turn = a * rotation(m.turn) * a.transpose();
    let to = a * DVec3::new(m.shift[0], -m.shift[1], m.shift[2]) + m.pivot;
    let own = DAffine3::from_mat3_translation(turn, to - turn * m.pivot);
    if m.preset.mandibular() { crate::condyle::opening(case) * own } else { own }
}

/// Write the numbers that give this movement, on the present axes and pivot.
pub fn set_world(case: &mut Case, id: Id, w: DAffine3) {
    let Some(m) = case.get(id).and_then(|o| o.movement.clone()) else { return };
    let Some(a) = axes(case, &m) else { return };
    let w = if m.preset.mandibular() { crate::condyle::opening(case).inverse() * w } else { w };
    let (z, y, x) = (a.transpose() * w.matrix3 * a).to_euler(EulerRot::ZYX);
    let shift = frame::clinical(&a, w.transform_point3(m.pivot) - m.pivot);
    let m = case.get_mut(id).unwrap().movement.as_mut().unwrap();
    (m.shift, m.turn) = (shift, [-x, -y, z].map(f64::to_degrees));
    apply(case, id);
}

/// Where the segment is now against its pre-op pose.
pub fn current(o: &Object) -> DAffine3 { o.movement.as_ref().map_or(DAffine3::IDENTITY, |m| o.pose * m.preop.inverse()) }

/// Place the segment and what follows it.
pub fn apply(case: &mut Case, id: Id) {
    let Some(m) = case.get(id).and_then(|o| o.movement.clone()) else { return };
    if case.frame.is_none() { return; }
    let w = world(case, &m);
    case.get_mut(id).unwrap().pose = w * m.preop;
    for (f, preop) in &m.followers { if let Some(o) = case.get_mut(*f) { o.pose = w * *preop; } }
    if m.preset == Preset::Lefort {
        crate::occlusion::place_segments(case);
        if case.ortho.in_occlusion { crate::condyle::snap(case); }
    }
    if m.preset == Preset::Bsso { crate::intermediate::follow(case); }
    for g in guides_on(case, id) { set_guide(case, g, w); }
}
pub fn apply_all(case: &mut Case) {
    for id in case.objects.iter().filter(|o| o.movement.is_some()).map(|o| o.id).collect::<Vec<_>>() { apply(case, id); }
}

pub fn segment(case: &Case, p: Preset) -> Option<&Object> { case.objects.iter().find(|o| o.movement.as_ref().is_some_and(|m| m.preset == p) && o.role != Role::Part) }

/// Taken by a click although its bone is locked: it is there to be moved.
pub fn can_be_chosen(o: &Object) -> bool { !o.locked || o.movement.is_some() }
/// A proximal segment turns about its condyle, never about anything else: what is missing for that.
pub fn no_condyle(o: &Object) -> Option<&'static str> { o.movement.as_ref().filter(|m| m.preset.proximal() && m.pivot_kind == "CENTRE").map(|m| m.preset.pivots()[0]) }

pub fn pivot_at(case: &Case, o: &Object, kind: &str) -> Option<DVec3> {
    if kind == "CENTRE" { let p = o.movement.as_ref().map_or(o.pose, |m| m.preop); return Some(p.transform_point3(o.mesh.center().as_dvec3())); }
    case.mark(kind)
}

/// Give a new segment its movement: what it had before being cut again, or a new one.
pub fn start(case: &mut Case, id: Id, preset: Preset, before: Option<Movement>, followers: &[Id]) {
    let Some(o) = case.get(id) else { return };
    let preop = o.pose;
    let m = before.map(|b| Movement { preop, ..b }).unwrap_or_else(|| {
        let kind = preset.pivots().iter().find(|k| pivot_at(case, o, k).is_some()).copied().unwrap_or("CENTRE");
        Movement {
            preset, preop, on_cut: preset == Preset::Genio, pivot_kind: kind.into(), pivot: pivot_at(case, o, kind).unwrap_or(o.center()),
            followers: followers.iter().filter_map(|f| Some((*f, case.get(*f)?.pose))).collect(), ..Default::default()
        }
    });
    case.get_mut(id).unwrap().movement = Some(m);
    apply(case, id);
}

/// Turn about another point from now on: the segment does not move, its numbers are rewritten.
pub fn set_pivot(case: &mut Case, id: Id, kind: &str) -> Result<(), String> {
    let o = case.get(id).ok_or("segment introuvable")?;
    let at = pivot_at(case, o, kind).ok_or_else(|| format!("Placez d'abord le repère {}", pivot_name(kind)))?;
    let w = current(o);
    let m = case.get_mut(id).unwrap().movement.as_mut().ok_or("cet objet n'a pas de mouvement")?;
    (m.pivot, m.pivot_kind) = (at, kind.into());
    set_world(case, id, w);
    Ok(())
}

pub fn set_axes(case: &mut Case, id: Id, on_cut: bool) {
    let Some(w) = case.get(id).map(current) else { return };
    if let Some(m) = case.get_mut(id).and_then(|o| o.movement.as_mut()) { m.on_cut = on_cut; }
    set_world(case, id, w);
}

pub fn back_to_preop(case: &mut Case, id: Id) {
    if let Some(m) = case.get_mut(id).and_then(|o| o.movement.as_mut()) { (m.shift, m.turn) = ([0.0; 3], [0.0; 3]); }
    apply(case, id);
}

pub fn follow(case: &mut Case, id: Id, who: Id) -> Result<(), String> {
    let o = case.get(who).ok_or("objet introuvable")?;
    if who == id || o.movement.is_some() { return Err(format!("{} est lui-même un segment", o.name)); }
    if case.objects.iter().any(|s| s.movement.as_ref().is_some_and(|m| m.followers.iter().any(|f| f.0 == who))) { return Err(format!("{} suit déjà un segment", o.name)); }
    let preop = o.pose;
    case.get_mut(id).and_then(|o| o.movement.as_mut()).ok_or("segment introuvable")?.followers.push((who, preop));
    apply(case, id);
    Ok(())
}

pub fn unfollow(case: &mut Case, id: Id, who: Id) {
    let Some(m) = case.get_mut(id).and_then(|o| o.movement.as_mut()) else { return };
    let Some(k) = m.followers.iter().position(|f| f.0 == who) else { return };
    let (_, preop) = m.followers.remove(k);
    if let Some(o) = case.get_mut(who) { o.pose = preop; }
}

/// Before a segment disappears: everything it carried goes back to its place.
pub fn release(case: &mut Case, id: Id) {
    while let Some(f) = case.get(id).and_then(|o| o.movement.as_ref()).and_then(|m| m.followers.first()).map(|f| f.0) { unfollow(case, id, f); }
    for g in guides_on(case, id) { guide_back(case, g); }
}

/// An object's pose before any planned movement.
pub fn preop(case: &Case, o: &Object) -> DAffine3 {
    if case.occlusion.upper == Some(o.id) && let Some(s) = case.occlusion.start { return s; }
    if let Some(m) = &o.movement { return m.preop; }
    if let Some(p) = guide_preop(o) { return p; }
    case.objects.iter().filter_map(|s| s.movement.as_ref()).flat_map(|m| &m.followers).find(|f| f.0 == o.id).map_or(o.pose, |f| f.1)
}

// --- A guide that goes along with a segment

fn guide_preop(o: &Object) -> Option<DAffine3> { DAffine3::load(o.note.get("preop")).ok() }
fn guides_on(case: &Case, id: Id) -> Vec<Id> { case.objects.iter().filter(|o| o.note.get("follows").num() == Some(id as f64)).map(|o| o.id).collect() }
fn set_guide(case: &mut Case, guide: Id, w: DAffine3) { if let Some(o) = case.get_mut(guide) && let Some(p) = guide_preop(o) { o.pose = w * p; } }

pub fn guide_follows(case: &mut Case, segment: Id, guide: Id) -> Result<(), String> {
    use crate::json::Json;
    let g = case.get(guide).ok_or("Choisissez le guide")?;
    let p = guide_preop(g).unwrap_or(g.pose);
    case.get_mut(guide).unwrap().note = Json::obj([("preop", p.save()), ("follows", Json::Num(segment as f64))]);
    apply(case, segment);
    Ok(())
}
pub fn guide_back(case: &mut Case, guide: Id) {
    if let Some(o) = case.get_mut(guide) && let Some(p) = guide_preop(o) { (o.pose, o.note) = (p, crate::json::Json::Null); }
}
pub fn guide_moved(o: &Object) -> bool { guide_preop(o).is_some() }

// --- Words and numbers shown

/// (landmark, pre-op point, planned point) of the points followed on this segment.
pub fn tracked(case: &Case, o: &Object) -> Vec<(&'static str, DVec3, DVec3)> {
    let (Some(m), w) = (&o.movement, current(o)) else { return vec![] };
    m.preset.tracked().iter().filter_map(|k| { let p = case.mark(k)?; Some((landmarks::kind(k)?.name, p, w.transform_point3(p))) }).collect()
}

/// "6.0 mm avance", "2.0 mm bas", "0.3 mm gauche" from (left, anterior, up).
pub fn words(d: [f64; 3]) -> [String; 3] {
    let w = |v: f64, plus, minus| if v.abs() < 0.05 { format!("0.0 mm {plus}/{minus}") } else { format!("{:.1} mm {}", v.abs(), if v > 0.0 { plus } else { minus }) };
    [w(d[1], "avance", "recul"), w(d[2], "haut", "bas"), w(d[0], "gauche", "droite")]
}
/// "av 6.0 · bas 2.0 · g 0.3"
pub fn short_words(d: [f64; 3]) -> String {
    let w = |v: f64, plus: &str, minus: &str| (v.abs() >= 0.05).then(|| format!("{} {:.1}", if v > 0.0 { plus } else { minus }, v.abs()));
    let l: Vec<String> = [w(d[1], "av", "rec"), w(d[2], "haut", "bas"), w(d[0], "g", "d")].into_iter().flatten().collect();
    if l.is_empty() { "0.0".into() } else { l.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::Vec3;
    use kernel::shapes::bumpy_ball;

    fn setup() -> (Case, Id) {
        let mut c = Case::default();
        for (k, p) in frame::sample() { landmarks::place(&mut c, k, p, None).unwrap(); }
        frame::build(&mut c).unwrap();
        landmarks::place(&mut c, "UI", DVec3::new(1.0, 5.0, -60.0), None).unwrap();
        landmarks::place(&mut c, "PNS", DVec3::new(0.0, 50.0, -40.0), None).unwrap();
        let id = c.add("Maxillaire distal", Role::Segment, bumpy_ball(Vec3::new(0.0, 30.0, -50.0), 6)).id;
        start(&mut c, id, Preset::Lefort, None, &[]);
        (c, id)
    }
    fn near(a: DAffine3, b: DAffine3) { assert!(a.abs_diff_eq(b, 1e-9), "{a:?} {b:?}"); }

    #[test]
    fn numbers_and_pose_agree() {
        let (mut c, id) = setup();
        let m = c.get_mut(id).unwrap().movement.as_mut().unwrap();
        assert_eq!(m.pivot_kind, "UI");
        (m.shift, m.turn) = ([1.0, 5.0, -2.0], [4.0, -3.0, 2.0]);
        apply(&mut c, id);
        let o = c.get(id).unwrap().clone();
        // The pivot's net displacement is exactly the translation asked for.
        let d = frame::clinical(&c.frame.unwrap().matrix3, current(&o).transform_point3(c.mark("UI").unwrap()) - c.mark("UI").unwrap());
        assert!(d.iter().zip([1.0, 5.0, -2.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        let pose = o.pose;
        set_pivot(&mut c, id, "PNS").unwrap();
        near(c.get(id).unwrap().pose, pose);
        assert!((c.get(id).unwrap().movement.as_ref().unwrap().shift[1] - 5.0).abs() > 1e-3);
        set_pivot(&mut c, id, "UI").unwrap();
        let m = c.get(id).unwrap().movement.as_ref().unwrap();
        assert!(m.turn.iter().zip([4.0, -3.0, 2.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        back_to_preop(&mut c, id);
        near(c.get(id).unwrap().pose, DAffine3::IDENTITY);
    }

    #[test]
    fn signs() {
        let (mut c, id) = setup();
        let front = DVec3::new(0.0, -30.0, -60.0);
        let side = DVec3::new(40.0, 5.0, -60.0); // patient's left
        for (k, p, axis) in [(0, front, 2), (1, side, 2), (2, front, 0)] {
            let m = c.get_mut(id).unwrap().movement.as_mut().unwrap();
            m.turn = [0.0; 3];
            m.turn[k] = 5.0;
            apply(&mut c, id);
            assert!((current(c.get(id).unwrap()).transform_point3(p) - p)[axis] > 1.0, "rotation {k}");
        }
        assert_eq!(words([-0.3, 6.0, -2.0]), ["6.0 mm avance", "2.0 mm bas", "0.3 mm droite"]);
        assert_eq!(short_words([0.0, 6.0, -2.0]), "av 6.0 · bas 2.0");
    }

    #[test]
    fn followers_and_guides_go_back_exactly() {
        let (mut c, id) = setup();
        let teeth = c.add("Dents", Role::Teeth, bumpy_ball(Vec3::ZERO, 4)).id;
        let guide = c.add("Guide", Role::Guide, bumpy_ball(Vec3::ZERO, 4)).id;
        follow(&mut c, id, teeth).unwrap();
        assert!(follow(&mut c, id, teeth).is_err());
        guide_follows(&mut c, id, guide).unwrap();
        c.get_mut(id).unwrap().movement.as_mut().unwrap().shift = [0.0, 7.0, 0.0];
        apply(&mut c, id);
        near(c.get(teeth).unwrap().pose, c.get(id).unwrap().pose);
        near(c.get(guide).unwrap().pose, c.get(id).unwrap().pose);
        near(preop(&c, c.get(guide).unwrap()), DAffine3::IDENTITY);
        c.remove(id);
        near(c.get(teeth).unwrap().pose, DAffine3::IDENTITY);
        near(c.get(guide).unwrap().pose, DAffine3::IDENTITY);
    }
}
