//! « Peau et voies aériennes » by Hounsfield units: two surfaces taken from the CBCT by one threshold, no AI.
use crate::case::{Case, Id, Object, Role, Shape, Zones};
use crate::params::*;
use crate::record;
use kernel::Progress;
use kernel::glam::DAffine3;
use kernel::tissue::{Rules, find};

record! {
    /// The threshold the two surfaces were made with (or will be).
    pub struct Tissue { pub hu: f64 = 0.0 }
}
const RULES: Rules = Rules {
    step: TISSUE_STEP, plug: TISSUE_PLUG, fold: TISSUE_FOLD, sheet: TISSUE_SHEET, crack: TISSUE_CRACK, neck: TISSUE_NECK, reach: TISSUE_REACH, floor: TISSUE_FLOOR, middle: TISSUE_MIDDLE,
    least: TISSUE_LEAST, smooth_skin: TISSUE_SMOOTH_SKIN, smooth_airway: TISSUE_SMOOTH_AIRWAY, factor: VOL_SMOOTH_FACTOR as f32 / 2.0,
};
const MADE_BY: &str = "unités Hounsfield";

pub fn airway(case: &Case) -> Option<&Object> { case.of_role(Role::Airway).next() }

/// The one of the plan takes the new surface, whoever made it: what hangs from it stays.
fn put(case: &mut Case, there: Option<Id>, name: &str, role: Role, mesh: Shape) {
    let id = there.unwrap_or_else(|| case.add(name, role, mesh.clone()).id);
    let o = case.get_mut(id).unwrap();
    (o.mesh, o.pose, o.zones, o.part, o.visible, o.locked, o.made_by) = (mesh, DAffine3::IDENTITY, Zones::default(), None, true, true, MADE_BY.into());
}

/// `hu`: none: found in the image, halfway between its air and its soft tissue.
pub fn make(case: &mut Case, hu: Option<f64>, p: &Progress) -> Result<String, String> {
    let scan = case.scan.clone().ok_or("Importez d'abord le CBCT")?;
    let t = find(&scan, hu, &RULES, p)?;
    case.tissue = Some(Tissue { hu: t.level.round() });
    let skin = crate::soft::skin(case).map(|o| o.id);
    put(case, skin, "Peau", Role::Skin, t.skin.into());
    if t.airway.is_empty() { return Ok("Peau trouvée ; pas de voies aériennes reconnues dans ce CBCT".into()); }
    let volume = t.airway.volume() / 1000.0;
    let air = airway(case).map(|o| o.id);
    put(case, air, "Voies aériennes", Role::Airway, t.airway.into());
    Ok(format!("Peau et voies aériennes ({volume:.1} cm³) prises dans le CBCT"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use kernel::glam::Vec3;

    /// It replaces the surfaces already there without a new object, and one undo gives everything back.
    #[test]
    fn takes_the_place_of_the_former_skin() {
        let mut c = Case::default();
        assert!(make(&mut c, None, &Progress::default()).is_err());
        c.scan = Some(crate::case::Scan(kernel::volume::synthetic(Vec3::ZERO, 80, 1.0).into()));
        let old = c.add("Peau", Role::Skin, kernel::shapes::sphere(Vec3::ZERO, 5.0, 8)).id;
        let mut e = Editor::new(c);
        let before = e.case.get(old).unwrap().mesh.clone();
        e.edit("Peau", |c| make(c, None, &Progress::default())).unwrap();
        let o = e.case.get(old).unwrap();
        assert!(e.case.of_role(Role::Skin).count() == 1 && o.mesh != before && o.locked && o.visible);
        assert_eq!(e.case.tissue.as_ref().unwrap().hu, 500.0);
        assert!(airway(&e.case).is_none());
        let b = crate::file::from_bytes(&crate::file::to_bytes(&e.case, &Default::default()).unwrap()).unwrap();
        assert!(b.tissue == e.case.tissue);
        e.undo();
        assert!(e.case.get(old).unwrap().mesh == before && e.case.tissue.is_none());
    }
}
