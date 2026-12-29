//! Live cephalometry of the plan: SNA, SNB, ANB, occlusal plane; and how far each point moves. Angles are measured in
//! profile, on the midsagittal plane. ANB keeps its sign (negative = class III).
use crate::case::Case;
use crate::movement::{self, Preset};
use crate::{frame, landmarks, ortho};
use kernel::glam::{DAffine3, DMat3, DVec3};
use std::collections::BTreeMap;

pub const MAXILLA: [&str; 6] = ["A", "ANS", "UI", "U6_R", "U6_L", "PNS"];
pub const MANDIBLE: [&str; 6] = ["B", "POG", "ME", "LI", "L6_R", "L6_L"];
const NEEDED: [&str; 7] = ["S", "N", "A", "B", "UI", "CUSP_R", "CUSP_L"];

/// Where each landmark is before and after the plan.
pub fn positions(case: &Case) -> BTreeMap<&'static str, [DVec3; 2]> {
    let of = |p| movement::segment(case, p).map_or(DAffine3::IDENTITY, movement::current);
    let (up, low) = (of(Preset::Lefort), of(Preset::Bsso));
    // The chin's own movement adds to the mandible's when a genioplasty was cut out of it.
    let chin = movement::segment(case, Preset::Genio).map(movement::current);
    landmarks::all().filter_map(|k| {
        let p = case.mark(k.id)?;
        let q = match k.id {
            "POG" | "ME" => chin.unwrap_or(low).transform_point3(p),
            i if MANDIBLE.contains(&i) => low.transform_point3(p),
            i if MAXILLA.contains(&i) || ortho::OCCLUSAL.contains(&i) => crate::segments::landmark(case, i, p, up).transform_point3(p),
            "S" | "N" => p,
            _ => return None,
        };
        Some((k.id, [p, q]))
    }).collect()
}

fn angle(axes: &DMat3, vertex: DVec3, a: DVec3, b: DVec3) -> Option<f64> {
    let arm = |p: DVec3| { let c = frame::clinical(axes, p - vertex); [c[1], c[2]] };
    let (a, b) = (arm(a), arm(b));
    let l = a[0].hypot(a[1]) * b[0].hypot(b[1]);
    (l > 1e-12).then(|| ((a[0] * b[0] + a[1] * b[1]) / l).clamp(-1.0, 1.0).acos().to_degrees())
}

pub struct Row { pub label: &'static str, pub before: Option<f64>, pub after: Option<f64> }

pub fn angles(case: &Case) -> Vec<Row> {
    let Some(f) = case.frame else { return vec![] };
    let p = positions(case);
    let at = |k: &str, t: usize| p.get(k).map(|x| x[t]);
    let both = |label, f: &dyn Fn(usize) -> Option<f64>| Row { label, before: f(0), after: f(1) };
    let s = |k: &'static str| { let f = &f; let at = &at; move |t: usize| angle(&f.matrix3, at("N", t)?, at("S", t)?, at(k, t)?) };
    let occ = |k: usize| { let f = &f; let at = &at; move |t: usize| Some(ortho::plane_angles(&f.matrix3, [at("UI", t)?, at("CUSP_R", t)?, at("CUSP_L", t)?])[k]) };
    vec![both("SNA", &s("A")), both("SNB", &s("B")), both("ANB", &|t| Some(s("A")(t)? - s("B")(t)?)), both("Plan occlusal max.", &occ(0)), both("Cant occlusal", &occ(1))]
}

pub fn missing(case: &Case) -> Vec<String> { ortho::missing_marks(case, &NEEDED) }

/// (group, landmark, (left, anterior, up) in mm)
pub fn displacements(case: &Case) -> Vec<(&'static str, &'static str, [f64; 3])> {
    let Some(f) = case.frame else { return vec![] };
    let p = positions(case);
    [("Maxillaire", MAXILLA), ("Mandibule", MANDIBLE)].into_iter()
        .flat_map(|(g, ids)| ids.map(|k| (g, k))).filter_map(|(g, k)| { let [a, b] = p.get(k)?; Some((g, landmarks::kind(k)?.name, frame::clinical(&f.matrix3, *b - *a))) }).collect()
}

/// "0.4 G", "5.6 Ant", "1.6 Bas"
pub fn cells(d: [f64; 3]) -> [String; 3] {
    let c = |v: f64, plus, minus| if v.abs() < 0.05 { "0.0".into() } else { format!("{:.1} {}", v.abs(), if v > 0.0 { plus } else { minus }) };
    [c(d[0], "G", "D"), c(d[1], "Ant", "Post"), c(d[2], "Haut", "Bas")]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ortho::tests::{cut_both, ortho_case};

    #[test]
    fn advancing_the_maxilla_opens_sna_only() {
        let mut c = ortho_case();
        cut_both(&mut c);
        let before = angles(&c);
        assert!(before.iter().all(|r| (r.before.unwrap() - r.after.unwrap()).abs() < 1e-9));
        let id = movement::segment(&c, Preset::Lefort).unwrap().id;
        c.get_mut(id).unwrap().movement.as_mut().unwrap().shift = [0.0, 5.0, 0.0];
        movement::apply(&mut c, id);
        let r = angles(&c);
        assert!(r[0].after.unwrap() > r[0].before.unwrap() + 2.0 && r[1].after == r[1].before);
        assert!(((r[2].after.unwrap() - r[2].before.unwrap()) - (r[0].after.unwrap() - r[0].before.unwrap())).abs() < 1e-9);
        let d = displacements(&c);
        assert_eq!(cells(d.iter().find(|x| x.1 == "Point A").unwrap().2), ["0.0", "5.0 Ant", "0.0"]);
    }
}
