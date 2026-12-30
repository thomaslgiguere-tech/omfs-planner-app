//! Rotation about the condylar hinge axis, and the mandible carried by the Le Fort in the validated occlusion.
use crate::case::{Case, Object};
use crate::movement::{self, Preset};
use crate::{frame, ortho};
use kernel::glam::{DAffine3, DQuat, DVec3};

pub fn turn([right, left]: [DVec3; 2], degrees: f64) -> DAffine3 {
    let q = DQuat::from_axis_angle((left - right).normalize(), degrees.to_radians());
    DAffine3::from_translation(right) * DAffine3::from_quat(q) * DAffine3::from_translation(-right)
}

/// Opening of the whole mandible; + = opens.
pub fn opening(case: &Case) -> DAffine3 {
    match case.ortho.axis { Some(a) if case.ortho.opening != 0.0 => turn(a, case.ortho.opening), _ => DAffine3::IDENTITY }
}

pub fn placed_axis(case: &Case) -> Option<[DVec3; 2]> { Some([case.mark("HA_R")?, case.mark("HA_L")?]) }
pub fn axis_changed(case: &Case) -> bool { matches!((case.ortho.axis, placed_axis(case)), (Some(a), Some(b)) if a[0].distance(b[0]) > 1e-3 || a[1].distance(b[1]) > 1e-3) }

pub fn problem(case: &Case) -> Option<String> {
    if case.frame.is_none() { return Some("Construisez d'abord le référentiel".into()); }
    if movement::segment(case, Preset::Bsso).is_none() { return Some("Séparez d'abord la mandibule (BSSO)".into()); }
    let m = ortho::missing_marks(case, &["HA_R", "HA_L"]);
    (!m.is_empty()).then(|| format!("À placer, au centre de chaque condyle : {}", m.join(", ")))
}

pub fn mandible(case: &Case) -> Vec<&Object> { [Preset::Bsso, Preset::ProxR, Preset::ProxL].iter().filter_map(|p| movement::segment(case, *p)).collect() }
fn place(case: &mut Case) { for id in mandible(case).iter().map(|o| o.id).collect::<Vec<_>>() { movement::apply(case, id); } }

/// Take the axis where the landmarks are now; each proximal segment turns about its own condyle.
/// The first time the condyles are marked on a separated mandible: nothing more to ask.
pub fn ready(case: &mut Case) { if case.ortho.axis.is_none() && problem(case).is_none() { let _ = take_axis(case); } }
pub fn take_axis(case: &mut Case) -> Result<String, String> {
    if let Some(p) = problem(case) { return Err(p); }
    if case.ortho.axis.is_none() { case.ortho.opening = 0.0; }
    case.ortho.axis = placed_axis(case);
    for (p, k) in [(Preset::ProxR, "HA_R"), (Preset::ProxL, "HA_L")] {
        if let Some(id) = movement::segment(case, p).map(|o| o.id) { movement::set_pivot(case, id, k)?; }
    }
    place(case);
    Ok("Axe des condyles pris".into())
}

pub fn set_opening(case: &mut Case, degrees: f64) { case.ortho.opening = degrees; place(case); }

/// (left, anterior, up) the opening alone gives the lower incisors.
pub fn incisors(case: &Case) -> Option<[f64; 3]> {
    let seg = movement::segment(case, Preset::Bsso)?;
    let p = movement::current(seg).transform_point3(case.mark("LI")?);
    Some(frame::clinical(&case.frame?.matrix3, p - opening(case).inverse().transform_point3(p)))
}

// --- Mandible in occlusion

pub fn snap_problem(case: &Case) -> Option<&'static str> {
    if case.occlusion.record.is_none() { Some("Validez d'abord l'occlusion (Assise de l'occlusion)") }
    else if movement::segment(case, Preset::Lefort).is_none() { Some("Séparez d'abord le Le Fort I") }
    else if movement::segment(case, Preset::Bsso).is_none() { Some("Séparez d'abord la mandibule (BSSO)") }
    else if case.frame.is_none() { Some("Construisez d'abord le référentiel") }
    else { None }
}

/// The mandible where the validated occlusion puts it, wherever the Le Fort is now.
pub fn snap(case: &mut Case) {
    let (Some(rec), Some(l), Some(id)) = (&case.occlusion.record, movement::segment(case, Preset::Lefort), movement::segment(case, Preset::Bsso).map(|o| o.id)) else { return };
    let w = opening(case) * movement::current(l) * rec.lower;
    movement::set_world(case, id, w);
}

pub fn put_in_occlusion(case: &mut Case, on: bool) -> Result<String, String> {
    if on && let Some(p) = snap_problem(case) { return Err(p.into()); }
    case.ortho.in_occlusion = on;
    if on { snap(case); }
    Ok(if on { "La mandibule suit le Le Fort dans l'occlusion validée" } else { "Mandibule détachée : elle reste où elle est" }.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::occlusion::Record;
    use crate::ortho::tests::{cut_both, ortho_case};

    #[test]
    fn opens_about_the_condyles_and_follows_the_lefort() {
        let mut c = ortho_case();
        cut_both(&mut c);
        assert!(!take_axis(&mut c).unwrap().is_empty());
        set_opening(&mut c, 10.0);
        let d = incisors(&c).unwrap();
        assert!(d[2] < -10.0 && d[0].abs() < 1e-9, "{d:?}");
        let prox = movement::segment(&c, Preset::ProxR).unwrap();
        assert!(movement::current(prox).transform_point3(c.mark("HA_R").unwrap()).distance(c.mark("HA_R").unwrap()) < 1e-9);
        set_opening(&mut c, 0.0);
        let id = movement::segment(&c, Preset::Lefort).unwrap().id;
        assert!(put_in_occlusion(&mut c, true).is_err());
        let relation = DAffine3::from_translation(DVec3::new(0.0, -3.0, 1.0));
        c.occlusion.record = Some(Record { lower: relation, ..Default::default() });
        put_in_occlusion(&mut c, true).unwrap();
        c.get_mut(id).unwrap().movement.as_mut().unwrap().shift = [0.0, 5.0, 0.0];
        movement::apply(&mut c, id);
        let m = movement::segment(&c, Preset::Bsso).unwrap();
        assert!((m.pose.translation - DVec3::new(0.0, -8.0, 1.0)).length() < 1e-9, "{}", m.pose.translation);
        assert!((m.movement.as_ref().unwrap().shift[1] - 8.0).abs() < 1e-9);
    }
}
