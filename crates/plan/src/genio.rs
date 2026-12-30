//! Sliding genioplasty: one plane laid under the mental foramina, and the chin segment cut out of a copy of the bone.
use crate::case::{Case, Id, Role, Shape};
use crate::json::Json;
use crate::movement::{self, Movement, Preset};
use crate::{params, record};
use kernel::glam::{DAffine3, DMat3, DVec3, EulerRot};
use kernel::shapes::prism;
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress};

pub const MADE_BY: &str = "Génioplastie";
const LATERAL: f64 = 80.0; // mm each side of the midline: wider than any mandible
const ANTERIOR: f64 = 60.0; // mm in front of the foramina
const DEPTH: f64 = 100.0; // mm below the plane
const HALF: f64 = 200.0; // mm: bigger than any guide

record! {
    pub struct Genio {
        /// The cut is being planned: its plane is drawn and the bone is see-through.
        pub planned: bool = false,
        pub visible: bool = true,
        pub source: Option<Id> = None,
        pub below: f64 = params::CUT_BELOW_FORAMINA,
        pub profile: f64 = params::CUT_PROFILE_ANGLE,
        pub frontal: f64 = params::CUT_FRONTAL_ANGLE,
        pub back_r: f64 = params::CUT_POSTERIOR_EXTENT,
        pub back_l: f64 = params::CUT_POSTERIOR_EXTENT,
        /// Also while the chin is moved and while screws are placed.
        pub see_through: bool = true,
        /// The segment where it was, while it is moved.
        pub ghost: bool = true,
        /// The settings the present segment was cut with.
        pub applied: Json = Json::Null,
    }
}

/// Frame's axes at the middle of the mental foramina.
pub fn anchor(case: &Case) -> Option<DAffine3> {
    Some(DAffine3::from_mat3_translation(case.frame?.matrix3, (case.mark("MF_R")? + case.mark("MF_L")?) / 2.0))
}

/// Unit normal on the anchor's axes. + profile: rises to the front; + frontal: left side higher.
pub fn normal(g: &Genio) -> DVec3 { DMat3::from_euler(EulerRot::ZYX, 0.0, (-g.frontal).to_radians(), (-g.profile).to_radians()) * DVec3::Z }

fn height(g: &Genio, x: f64, y: f64) -> f64 { let n = normal(g); -g.below - (n.x * x + n.y * y) / n.z }

/// Outline of the cut on the anchor's axes, counter-clockwise from above.
pub fn outline(g: &Genio) -> Vec<DVec3> {
    let mut p = vec![(-LATERAL, -ANTERIOR), (LATERAL, -ANTERIOR), (LATERAL, g.back_l)];
    if g.back_l != g.back_r { p.extend([(0.0, g.back_l), (0.0, g.back_r)]); }
    p.push((-LATERAL, g.back_r));
    p.into_iter().map(|(x, y)| DVec3::new(x, y, height(g, x, y))).collect()
}

fn cutter(g: &Genio, at: &DAffine3) -> Mesh {
    let top: Vec<DVec3> = outline(g);
    let place = |l: &[DVec3]| -> Vec<DVec3> { l.iter().map(|p| at.transform_point3(*p)).collect() };
    prism(&place(&top), &place(&top.iter().map(|p| *p - DVec3::Z * DEPTH).collect::<Vec<_>>()))
}

/// Everything on one side of the cut plane, not limited to the cut's outline (to split a guide).
pub fn half_space(case: &Case, below: bool) -> Option<Mesh> {
    let (g, at) = (&case.genio, anchor(case)?);
    let plane: Vec<DVec3> = [(-HALF, -HALF), (HALF, -HALF), (HALF, HALF), (-HALF, HALF)].iter().map(|(x, y)| DVec3::new(*x, *y, height(g, *x, *y))).collect();
    let away: Vec<DVec3> = plane.iter().map(|p| *p + DVec3::Z * if below { -2.0 * HALF } else { 2.0 * HALF }).collect();
    let p = |l: &[DVec3]| -> Vec<DVec3> { l.iter().map(|p| at.transform_point3(*p)).collect() };
    Some(if below { prism(&p(&plane), &p(&away)) } else { prism(&p(&away), &p(&plane)) })
}

pub fn plan(case: &mut Case) -> Result<String, String> {
    if case.frame.is_none() { return Err("Construisez d'abord le référentiel".into()); }
    if anchor(case).is_none() { return Err("Placez d'abord les deux foramens mentonniers".into()); }
    if case.at(case.genio.source).is_none() {
        // The bone the pogonion (or menton) sits on; else the nearest bone to it.
        let on = ["POG", "ME", "MF_R"].iter().find_map(|k| { let l = case.landmarks.get(*k)?; l.on.filter(|i| case.get(*i).is_some()) });
        let near = || {
            let p = case.mark("POG").or(case.mark("ME")).or(case.mark("MF_R"))?;
            case.of_role(Role::Bone).filter(|o| o.visible).map(|o| (o.nearest(p).0.distance(p), o.id)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
        };
        case.genio.source = on.or_else(near);
    }
    (case.genio.planned, case.genio.visible) = (true, true);
    Ok("Trait de génioplastie placé".into())
}

fn state(case: &Case) -> Json {
    use crate::json::Data;
    let g = &case.genio;
    Json::obj([("cut", [g.below, g.profile, g.frontal, g.back_r, g.back_l].save()), ("source", g.source.save()), ("surface", case.at(g.source).map(|o| o.mesh.0.uid).save()), ("at", anchor(case).save())])
}
pub fn segment(case: &Case) -> Option<&crate::Object> { case.made_by(MADE_BY) }
/// Where the segment was, once it has moved and until its movement is locked.
pub fn ghost(case: &Case) -> Option<(&crate::Object, DAffine3)> {
    let o = movement::segment(case, Preset::Genio).filter(|o| case.genio.ghost && o.visible)?;
    let m = o.movement.as_ref().filter(|m| !m.locked)?;
    (!o.pose.abs_diff_eq(m.preop, 1e-6)).then_some((o, m.preop))
}
/// The settings changed since the segment was cut.
pub fn stale(case: &Case) -> bool { segment(case).is_some() && case.genio.applied != state(case) }

pub fn apply(case: &mut Case, p: &Progress) -> Result<String, String> {
    let at = anchor(case).ok_or("Placez le référentiel et les deux foramens mentonniers")?;
    let source = case.need(case.genio.source, "l'os à couper")?.clone();
    p.say("Coupe du menton");
    let cut = solid::solid(&source.mesh, &source.pose)?.apply(Op::Intersection, &solid::solid(&cutter(&case.genio, &at), &DAffine3::IDENTITY)?)?.finish()?;
    p.check()?;
    if cut.mesh.is_empty() { return Err("Le trait ne touche pas cet os".into()); }
    let before: Option<Movement> = segment(case).and_then(|o| o.movement.clone());
    let filled = cut.patches.tris.len();
    let seg = case.put(MADE_BY, &format!("{} segment", source.name), Role::Segment, Shape::from(cut.mesh));
    seg.of = Some(source.id);
    let id = seg.id;
    movement::start(case, id, Preset::Genio, before, &[]);
    case.genio.visible = false;
    case.genio.applied = state(case);
    let extra = if filled > 0 { format!(" ; {filled} triangles ajoutés pour fermer l'os") } else { String::new() };
    let apart = if cut.pieces > 1 { format!(" ; attention : {} morceaux séparés", cut.pieces) } else { String::new() };
    Ok(format!("Menton coupé : {:.0} mm³{apart}{extra}", cut.volume))
}

/// (label, distance in mm above the cut, margin): negative = the cut goes through it. A distance to a place of the canal
/// that the CBCT does not show says so.
pub fn safety(case: &Case) -> Vec<(String, Option<f64>, f64)> {
    let Some(at) = anchor(case) else { return vec![] };
    let (g, i, n) = (&case.genio, at.inverse(), normal(&case.genio));
    let above = |p: DVec3| (p + DVec3::Z * g.below).dot(n);
    let mut out = vec![];
    for (k, margin) in [("MF_R", params::NERVE_SAFETY_MARGIN), ("MF_L", params::NERVE_SAFETY_MARGIN), ("CA_R", params::ROOT_SAFETY_MARGIN), ("CA_L", params::ROOT_SAFETY_MARGIN)] {
        if let Some(p) = case.mark(k) { out.push((crate::landmarks::name(k).to_string(), Some(above(i.transform_point3(p))), margin)); }
    }
    for (role, label, margin) in [(Role::Nerve, "Canal du nerf", params::NERVE_SAFETY_MARGIN), (Role::Teeth, "Racines", params::ROOT_SAFETY_MARGIN)] {
        for o in case.of_role(role).filter(|o| o.visible) {
            let m = i * o.pose;
            let canal = crate::canal::of(case, o);
            let mut low = [(f64::MAX, 0); 2];
            for (k, v) in o.mesh.verts.iter().enumerate() {
                let p = m.transform_point3(v.as_dvec3());
                let side = (p.x >= 0.0) as usize;
                if p.y <= [g.back_r, g.back_l][side] && p.x.abs() <= LATERAL { let d = above(p); if d < low[side].0 { low[side] = (d, k); } }
            }
            for (side, name) in ["D", "G"].iter().enumerate() {
                let near = (low[side].0 < f64::MAX).then_some(low[side].0);
                let guessed = near.is_some() && canal.as_ref().is_some_and(|c| !c.reading.sees(low[side].1));
                out.push((format!("{label} {name}{}", if guessed { " (deviné ici)" } else { "" }), near, margin));
            }
        }
    }
    out
}

/// Yellow stars on the bone, a little under each foramen.
pub fn stars(case: &Case) -> Vec<(DVec3, DVec3)> {
    let (Some(f), Some(bone)) = (case.frame, case.at(case.genio.source)) else { return vec![] };
    ["MF_R", "MF_L"].iter().filter_map(|k| Some(bone.nearest(case.mark(k)? - f.matrix3.z_axis * params::STAR_BELOW_FORAMEN))).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Editor, frame, landmarks};
    use kernel::glam::Vec3;

    /// A block as mandible: chin forwards (-Y), foramina on its sides.
    pub fn chin_case() -> Case {
        let mut c = Case::default();
        for (k, p) in [("PO_R", [-60.0, 100.0, 0.0]), ("PO_L", [60.0, 100.0, 0.0]), ("OR_R", [-30.0, 0.0, 0.0]), ("OR_L", [30.0, 0.0, 0.0]), ("N", [0.0, 0.0, 30.0]), ("BA", [0.0, 100.0, -5.0]),
            ("MF_R", [-20.0, 10.0, -80.0]), ("MF_L", [20.0, 10.0, -80.0]), ("POG", [0.0, -5.0, -95.0]), ("ME", [0.0, 0.0, -100.0])] { landmarks::place(&mut c, k, p.into(), None).unwrap(); }
        frame::build(&mut c).unwrap();
        c.add("Mandibule", Role::Bone, kernel::shapes::slab(DVec3::new(0.0, 20.0, -80.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(40.0, 50.0, 40.0)));
        c
    }

    #[test]
    fn planned_cut_moved_and_cut_again() {
        let mut e = Editor::new(chin_case());
        e.edit("Planifier", plan).unwrap();
        assert_eq!(e.case.genio.source, e.case.named("Mandibule").map(|o| o.id));
        e.edit("Couper", |c| apply(c, &Default::default())).unwrap();
        let s = segment(&e.case).unwrap();
        // 5 mm below z = -80, and no farther back than 30 mm behind the foramina (y = 40).
        assert!((s.mesh.volume() - 40.0 * 45.0 * 15.0).abs() < 0.5, "{}", s.mesh.volume());
        assert!((s.mesh.max.z + 85.0).abs() < 1e-4 && (s.mesh.max.y - 40.0).abs() < 1e-4 && s.mesh.min.y == -5.0);
        let id = s.id;
        assert_eq!(s.movement.as_ref().unwrap().pivot_kind, "POG");
        assert!(ghost(&e.case).is_none());
        e.edit("Avancer", |c| { c.get_mut(id).unwrap().movement.as_mut().unwrap().shift = [0.0, 6.0, 0.0]; movement::apply(c, id); Ok(()) }).unwrap();
        assert!((e.case.get(id).unwrap().pose.translation - DVec3::new(0.0, -6.0, 0.0)).length() < 1e-9);
        // Its ghost stays exactly where it was cut, and leaves once the movement is locked.
        let (g, at) = ghost(&e.case).unwrap();
        assert!(g.id == id && at == DAffine3::IDENTITY);
        e.edit("Verrouiller", |c| { c.get_mut(id).unwrap().movement.as_mut().unwrap().locked = true; Ok(()) }).unwrap();
        assert!(ghost(&e.case).is_none());
        e.undo();
        assert!(!stale(&e.case));
        e.edit("Régler", |c| { c.genio.profile = 10.0; Ok(()) }).unwrap();
        assert!(stale(&e.case));
        e.edit("Couper", |c| apply(c, &Default::default())).unwrap();
        // The planned movement is kept, on the new cut's own axes: forward now also goes up.
        let t = e.case.get(id).unwrap().pose.translation;
        assert!((t.length() - 6.0).abs() < 1e-9 && (t.z - 6.0 * 10f64.to_radians().sin()).abs() < 1e-9 && t.x.abs() < 1e-9, "{t}");
        assert!(e.case.objects.len() == 2 && !e.case.genio.visible);
    }

    #[test]
    fn angles_and_safety() {
        let mut c = chin_case();
        plan(&mut c).unwrap();
        (c.genio.profile, c.genio.frontal) = (10.0, 5.0);
        let g = &c.genio;
        assert!(height(g, 0.0, -10.0) > height(g, 0.0, 10.0) && height(g, 10.0, 0.0) > height(g, -10.0, 0.0));
        (c.genio.profile, c.genio.frontal) = (0.0, 0.0);
        c.add("Canal", Role::Nerve, kernel::shapes::cylinder(Vec3::new(15.0, 30.0, -78.0), Vec3::Y, 1.0, 40.0));
        let s = safety(&c);
        assert_eq!(s[0], ("Foramen mentonnier D".into(), Some(5.0), 4.0));
        let left = s.iter().find(|r| r.0 == "Canal du nerf G").unwrap().1.unwrap();
        assert!((left - 6.0).abs() < 1e-3);
        assert_eq!(s.iter().find(|r| r.0 == "Canal du nerf D").unwrap().1, None);
        assert_eq!(stars(&c).len(), 2);
    }
}
