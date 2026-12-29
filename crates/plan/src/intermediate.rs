//! The intermediate splint, mandible first: the operated mandible against the upper arch still at its pre-op place.
//! The plan is not touched: two arches of its own are shown, locked; leaving the step gives everything back.
use crate::case::{Case, Id, Object, Role, Shape};
use crate::movement::{self, Preset};
use crate::params::*;
use crate::seating::Arch;
use crate::splint::{self, Kind, fr};
use crate::{choices, condyle, occlusion, record};
use kernel::glam::DAffine3;
use rayon::prelude::*;

choices! { pub enum Source { Scans = "Empreintes", Teeth = "Dents de la scène" } }
record! {
    pub struct Step {
        pub source: Source = Source::Scans,
        /// None: the arches of the occlusion.
        pub upper: Option<Id> = None,
        pub lower: Option<Id> = None,
        pub active: bool = false,
        /// The step's own opening, found again when coming back; and the plan's, given back.
        pub opening: Option<f64> = None,
        pub plan_opening: f64 = 0.0,
        pub hidden: Vec<Id> = vec![],
        pub shown: Vec<Id> = vec![],
        pub former: (Option<Id>, Option<Id>) = (None, None),
        pub former_kind: Kind = Kind::Final,
        /// Last measure, and the place of the arches when it was taken.
        pub measured: String = String::new(),
        pub overlapping: bool = false,
        pub at: String = String::new(),
    }
}

const UPPER: &str = "intermediaire-haut";
const LOWER: &str = "intermediaire-bas";
const GHOST: &str = "intermediaire-lefort";

/// The CBCT teeth of one jaw, uncut.
pub fn cbct_teeth(case: &Case, upper: bool) -> Option<&Object> {
    let bony = |id: Id| case.occlusion.bony.iter().any(|b| b.teeth == Some(id));
    case.of_role(Role::Teeth).filter(|o| !bony(o.id)).find(|o| if upper { crate::ortho::is_upper(&o.name) } else { crate::ortho::is_lower(&o.name) })
}
pub fn sources(case: &Case) -> (Option<&Object>, Option<&Object>) {
    let (s, o) = (&case.intermediate, &case.occlusion);
    match s.source {
        Source::Teeth => (cbct_teeth(case, true), cbct_teeth(case, false)),
        Source::Scans => (case.at(s.upper).or_else(|| case.at(o.upper)), case.at(s.lower).or_else(|| case.at(o.lower))),
    }
}
/// Where an arch was before any movement, the seating of the occlusion included.
fn preop(case: &Case, o: &Object) -> DAffine3 {
    if case.occlusion.upper == Some(o.id) && let Some(s) = case.occlusion.start { return s; }
    movement::preop(case, o)
}

pub fn problem(case: &Case) -> Option<String> {
    if movement::segment(case, Preset::Bsso).is_none() { return Some("Séparez d'abord la mandibule (BSSO)".into()); }
    match sources(case) {
        (Some(u), Some(l)) if u.id == l.id => Some("Le haut et le bas sont la même arcade".into()),
        (Some(_), Some(_)) => None,
        (u, _) => Some(format!("Arcade {} introuvable : choisissez-la, ou prenez l'autre source", if u.is_none() { "du haut" } else { "du bas" })),
    }
}
/// An impression never registered on the CBCT teeth would be anywhere in the plan.
fn unregistered(case: &Case) -> Option<String> {
    if case.intermediate.source == Source::Teeth { return None; }
    let (u, l) = sources(case);
    for (upper, scan) in [(true, u?), (false, l?)] {
        let Some(teeth) = cbct_teeth(case, upper).filter(|t| t.id != scan.id) else { continue };
        let m = preop(case, teeth).inverse() * preop(case, scan);
        teeth.mesh.bvh();
        let p: Vec<_> = occlusion::some(&scan.mesh, INTERMEDIATE_FIT_SAMPLES).collect();
        let share = p.par_iter().filter(|p| teeth.mesh.nearest_within(m.transform_point3(p.as_dvec3()).as_vec3(), INTERMEDIATE_FIT_REACH as f32).is_some()).count() as f64 / p.len().max(1) as f64;
        if share < INTERMEDIATE_FIT_MIN { return Some(format!("« {} » n'est pas sur les dents du CBCT ({:.0} % de contact) : superposez-la d'abord", scan.name, share * 100.0)); }
    }
    None
}

pub fn arches(case: &Case) -> Option<(&Object, &Object)> { Some((case.made_by(UPPER)?, case.made_by(LOWER)?)) }
pub fn own(o: &Object) -> bool { [UPPER, LOWER, GHOST].contains(&o.made_by.as_str()) }

fn copy(case: &mut Case, mesh: Shape, by: &str, name: &str, color: [f32; 4], pose: DAffine3) {
    let o = case.put(by, name, Role::Other, mesh);
    (o.color, o.pose, o.locked) = (color, pose, true);
}
fn lower_pose(case: &Case) -> Option<DAffine3> {
    Some(movement::current(movement::segment(case, Preset::Bsso)?) * preop(case, sources(case).1?))
}
/// The step's arches made, or brought up to date with the plan.
pub fn update(case: &mut Case) {
    let (Some(u), Some(l)) = sources(case) else { return };
    let (um, up, lm) = (u.mesh.clone(), preop(case, u), l.mesh.clone());
    let lp = lower_pose(case).unwrap_or(DAffine3::IDENTITY);
    copy(case, um, UPPER, "Arcade du haut (préop)", INTERMEDIATE_COLOURS[0], up);
    copy(case, lm, LOWER, "Arcade du bas (opérée)", INTERMEDIATE_COLOURS[1], lp);
    if let Some(s) = movement::segment(case, Preset::Lefort) {
        let (m, p) = (s.mesh.clone(), movement::preop(case, s));
        copy(case, m, GHOST, "Le Fort (préop)", INTERMEDIATE_GHOST_COLOUR, p);
    }
}
/// The mandible moved: its arch goes with it while the step is open.
pub fn follow(case: &mut Case) {
    if !case.intermediate.active { return; }
    if let Some(p) = lower_pose(case) && let Some(id) = case.made_by(LOWER).map(|o| o.id) { case.get_mut(id).unwrap().pose = p; }
}

fn show(case: &mut Case, ids: &[Id], on: bool) { for id in ids { if let Some(o) = case.get_mut(*id) { o.visible = on; } } }
fn blank_seen(case: &mut Case, on: bool) {
    let on = on && !splint::stale(case);
    if let Some(id) = splint::blank(case).map(|o| o.id) { case.get_mut(id).unwrap().visible = on; }
}

pub fn enter(case: &mut Case) -> Result<String, String> {
    if case.intermediate.active { return Err("L'étape est déjà ouverte".into()); }
    if let Some(p) = problem(case).or_else(|| unregistered(case)) { return Err(p); }
    // What would be drawn over the step's arches.
    let bony: Vec<Id> = case.occlusion.bony.iter().flat_map(|b| [Some(b.bone), b.teeth]).flatten().chain(case.occlusion.segments.iter().map(|s| s.id)).collect();
    let lefort = movement::segment(case, Preset::Lefort).map(|o| o.id);
    let hidden: Vec<Id> = case.objects.iter().filter(|o| o.visible && !own(o) && (matches!(o.role, Role::Teeth | Role::Scan) || bony.contains(&o.id) || Some(o.id) == lefort || splint::is_part(o))).map(|o| o.id).collect();
    update(case);
    show(case, &hidden, false);
    let s = &mut case.intermediate;
    (s.active, s.hidden, s.plan_opening) = (true, hidden, case.ortho.opening);
    (s.former, s.former_kind) = ((case.splint.upper, case.splint.lower), case.splint.kind);
    let (opening, shown) = (s.opening, s.shown.clone());
    show(case, &shown, true);
    if let Some(a) = opening && case.ortho.axis.is_some() { condyle::set_opening(case, a); }
    follow(case);
    let (u, l) = arches(case).map(|(u, l)| (u.id, l.id)).unwrap();
    (case.splint.upper, case.splint.lower, case.splint.kind) = (Some(u), Some(l), Kind::Intermediate);
    blank_seen(case, true);
    Ok("Haut en préop, bas avec la mandibule opérée".into())
}

pub fn leave(case: &mut Case) {
    if !case.intermediate.active { return; }
    let solids: Vec<Id> = splint::solids(case).iter().filter(|o| o.visible).map(|o| o.id).collect();
    show(case, &solids, false);
    let mine: Vec<Id> = case.objects.iter().filter(|o| own(o)).map(|o| o.id).collect();
    show(case, &mine, false);
    let open = case.ortho.opening;
    let s = &mut case.intermediate;
    (s.shown, s.opening, s.active) = (solids, Some(open), false); // from here the lower arch stays where the splint was made
    let (plan, hidden, former, kind) = (s.plan_opening, std::mem::take(&mut s.hidden), s.former, s.former_kind);
    if case.ortho.axis.is_some() { condyle::set_opening(case, plan); }
    show(case, &hidden, true);
    (case.splint.upper, case.splint.lower, case.splint.kind) = (former.0, former.1, kind);
    let seen = splint::blank(case).is_some_and(|b| hidden.contains(&b.id));
    blank_seen(case, seen);
}

// --- Contact

/// (deepest overlap over a real area, smallest gap if any within reach), the lower arch being at `pose`.
fn contact(up: &Arch, up_pose: &DAffine3, low: &Object, area: &[f64], pose: DAffine3) -> (f64, Option<f64>) {
    let m = up_pose.inverse() * pose;
    let d: Vec<f64> = low.mesh.verts.par_iter().map(|v| up.touch(m.transform_point3(v.as_dvec3()), OCC_SEARCH_DISTANCE).map_or(f64::NAN, |t| t.d)).collect();
    let mut l: Vec<(f64, f64)> = d.iter().copied().zip(area.iter().copied()).collect();
    (occlusion::robust(&mut l), d.iter().filter(|x| x.is_finite()).map(|x| x.abs()).reduce(f64::min))
}

/// The mandible closed about the condyles from wide open, up to the first contact of the teeth.
pub fn close(case: &mut Case) -> Result<String, String> {
    let axis = case.ortho.axis.ok_or("Préparez d'abord la rotation des condyles")?;
    let (u, l) = arches(case).filter(|_| case.intermediate.active).ok_or("Ouvrez d'abord l'étape")?;
    let shut = condyle::opening(case).inverse() * l.pose;
    let (up, area) = (Arch::new(&u.mesh), occlusion::areas(&l.mesh));
    let touches = |a: f64| contact(&up, &u.pose, l, &area, condyle::turn(axis, a) * shut).0 > INTERMEDIATE_TOUCH;
    let mut a = HINGE_MAX;
    if touches(a) { return Err(format!("Les arcades se chevauchent encore à {a:.0}° d'ouverture")); }
    while !touches(a - INTERMEDIATE_STEP) {
        a -= INTERMEDIATE_STEP;
        if a <= HINGE_MIN { return Err(format!("Aucun contact jusqu'à {HINGE_MIN:.0}°")); }
    }
    let (mut free, mut stuck) = (a, a - INTERMEDIATE_STEP);
    while free - stuck > 0.01 { let m = (free + stuck) / 2.0; if touches(m) { stuck = m; } else { free = m; } }
    condyle::set_opening(case, free);
    measure(case);
    Ok(format!("Premier contact à {}°", fr(free, 1)))
}

fn place(case: &Case) -> String { arches(case).map_or(String::new(), |(u, l)| format!("{}{}{:?}", u.mesh.0.uid, l.mesh.0.uid, [u.pose, l.pose].map(|p| p.to_cols_array().map(|x| (x * 1e4).round())))) }
pub fn measure(case: &mut Case) -> String {
    let Some((u, l)) = arches(case) else { return String::new() };
    let (over, gap) = contact(&Arch::new(&u.mesh), &u.pose, l, &occlusion::areas(&l.mesh), l.pose);
    let hit = over > INTERMEDIATE_TOUCH;
    let say = if hit { format!("Chevauchement max : {} mm", fr(over, 2)) } else { gap.map_or(format!("Plus petit écart : plus de {OCC_SEARCH_DISTANCE:.0} mm"), |g| format!("Plus petit écart : {} mm", fr(g, 2))) };
    let at = place(case);
    let s = &mut case.intermediate;
    (s.measured, s.overlapping, s.at) = (say.clone(), hit, at);
    say
}
/// The last measure, once the arches have not moved since.
pub fn measured(case: &Case) -> Option<&str> { (!case.intermediate.at.is_empty() && case.intermediate.at == place(case)).then_some(case.intermediate.measured.as_str()) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ortho::tests::{cut_both, ortho_case};
    use crate::splint::tests::arch_mesh;
    use kernel::glam::DVec3;

    #[test]
    fn operated_mandible_against_the_preop_upper_arch() {
        let mut c = ortho_case();
        cut_both(&mut c);
        condyle::take_axis(&mut c).unwrap();
        let at = c.mark("LI").unwrap();
        let shift = DAffine3::from_translation(at + DVec3::new(0.0, 40.0, 0.0));
        let l = c.add("Empreinte du bas", Role::Scan, arch_mesh(-8.5, 1.0, 0.0)).id;
        let u = c.add("Empreinte du haut", Role::Scan, arch_mesh(8.6, -1.0, 1.0)).id;
        for id in [l, u] { c.get_mut(id).unwrap().pose = shift; }
        (c.occlusion.upper, c.occlusion.lower, c.occlusion.start) = (Some(u), Some(l), Some(shift));
        c.get_mut(u).unwrap().pose = DAffine3::from_translation(DVec3::X * 3.0) * shift; // moved by the seating
        let b = movement::segment(&c, Preset::Bsso).unwrap().id;
        movement::follow(&mut c, b, l).unwrap();
        c.get_mut(b).unwrap().movement.as_mut().unwrap().shift = [0.0, 4.0, 0.0];
        movement::apply(&mut c, b);
        c.ortho.opening = 0.0;
        let (before, seen) = (c.clone(), |c: &Case| c.objects.iter().filter(|o| o.visible).map(|o| o.id).collect::<Vec<_>>());
        assert!(enter(&mut c).unwrap_err().contains("superposez"));
        for o in c.objects.iter_mut().filter(|o| o.role == Role::Teeth) { o.role = Role::Other; }
        let before = Case { objects: c.objects.clone(), ..before };
        enter(&mut c).unwrap();
        let (up, low) = arches(&c).unwrap();
        assert!(up.pose == shift && (low.pose.translation - shift.translation - DVec3::Y * -4.0).length() < 1e-9 && !c.get(u).unwrap().visible, "{:?}", low.pose.translation);
        assert!(c.splint.kind == Kind::Intermediate && c.splint.upper == Some(up.id) && enter(&mut c).is_err());
        close(&mut c).unwrap();
        let open = c.ortho.opening;
        assert!(measured(&c).is_some() && !c.intermediate.overlapping, "{}", c.intermediate.measured);
        condyle::set_opening(&mut c, open - 1.0);
        assert!(measured(&c).is_none());
        assert!(measure(&mut c).contains("Chevauchement"), "{}", c.intermediate.measured);
        condyle::set_opening(&mut c, open);
        leave(&mut c);
        assert!(c.ortho.opening == 0.0 && c.splint.kind == Kind::Final && c.splint.upper.is_none());
        assert_eq!(seen(&c), seen(&before));
        enter(&mut c).unwrap();
        assert_eq!(c.ortho.opening, open);
    }
}
