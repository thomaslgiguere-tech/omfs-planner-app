//! The guide workshop: a zone painted on the bone becomes a shell, then receives its cuts, sleeves, holes and pins.
//! Everything added is remembered as what was asked for (this screw, this diameter), and the steps of the parts are
//! derived from it by `sync`: move a screw or the osteotomy, and the guide follows.
use crate::case::{Case, Id, Object, Role, Shape, Zones};
use crate::outline::Limit;
use crate::params::*;
use crate::parts::{self, Kind, Step};
use crate::pins;
use crate::{choices, genio, movement, record};
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress, shapes, topology};
use rayon::prelude::*;
use std::sync::Arc;

/// What marks the steps made here, among the others of a part.
pub const OWN: &str = "atelier";
pub const LEVEL: f32 = 0.5;
const CRUMB: f64 = 5.0; // mm²: a stray touch of the brush is not a guide

choices! { pub enum Use { Fixation = "Trou de fixation", Irrigation = "Trou d'irrigation" } }
record! {
    /// A guide as extracted: the surface painted on the bone, and how it was thickened.
    pub struct Shell { pub part: Id = 0, pub sheet: Shape = Shape::default(), pub gap: f64 = GUIDE_CLEARANCE, pub thickness: f64 = GUIDE_THICKNESS, pub smooth: usize = GUIDE_SMOOTH, pub sculpted: bool = false,
        /// Its outer edge levelled along the outline (mm; 0: a painted zone, as in Blender).
        pub edge: f64 = 0.0 }
}
record! {
    /// The bone a guide was taken from, around it (the part's coordinates), and the same grown by the clearance: nothing joined to the guide enters it.
    pub struct Fit { pub part: Id = 0, pub bone: Shape = Shape::default(), pub gap: f64 = -1.0, pub clear: Shape = Shape::default() }
}
record! { pub struct Screw { pub object: Id = 0, pub a: DVec3 = DVec3::ZERO, pub b: DVec3 = DVec3::ZERO } }
record! {
    /// A drill sleeve on a screw's axis: a tube added, a bore through it (0 = without).
    pub struct Sleeve {
        pub n: u32 = 0, pub part: Id = 0, pub screw: Id = 0,
        /// mm from the screw's entry to the middle of the tube; negative = outside the bone.
        pub along: f64 = 0.0,
        pub tube: f64 = SLEEVE_TUBE_DIAMETER, pub bore: f64 = SLEEVE_OUTER_DIAMETER + SLEEVE_FIT_CLEARANCE, pub length: f64 = SLEEVE_TUBE_LENGTH,
        /// Where the part was when the sleeve was placed.
        pub pose: DAffine3 = DAffine3::IDENTITY,
    }
}
record! { pub struct Hole { pub n: u32 = 0, pub part: Id = 0, pub kind: Use = Use::Fixation, pub a: DVec3 = DVec3::ZERO, pub b: DVec3 = DVec3::ZERO, pub diameter: f64 = FIXATION_HOLE_DIAMETER } }
record! {
    /// A plane cut: what lies on the side of the normal goes.
    pub struct Trim { pub n: u32 = 0, pub part: Id = 0, pub point: DVec3 = DVec3::ZERO, pub normal: DVec3 = DVec3::Z, pub shift: f64 = 0.0 }
}
record! { pub struct Edge { pub part: Id = 0, pub above: bool = true } }
record! {
    /// A strut between two points of a part, its ends flared on the surface.
    pub struct Bar { pub n: u32 = 0, pub part: Id = 0, pub a: DVec3 = DVec3::ZERO, pub b: DVec3 = DVec3::ZERO, pub na: DVec3 = DVec3::Z, pub nb: DVec3 = DVec3::Z, pub diameter: f64 = REINFORCE_DIAMETER }
}
record! {
    pub struct Workshop {
        /// Where the zone is painted (none: the bone of the genioplasty).
        pub source: Option<Id> = None,
        pub zone: Zones = Zones::default(),
        pub zone_on: Option<Id> = None,
        /// Or circled by points (in the bone's coordinates), and which of the two makes the guide.
        pub limit: Limit = Limit::Brush,
        pub outline: Vec<DVec3> = vec![],
        pub outline_on: Option<Id> = None,
        /// The part of a printed piece to erase, refine, smooth or separate (on the piece before its steps).
        pub area: Zones = Zones::default(),
        pub area_on: Option<Id> = None,
        /// The object being modified.
        pub target: Option<Id> = None,
        pub gap: f64 = GUIDE_CLEARANCE,
        pub thickness: f64 = GUIDE_THICKNESS,
        pub smooth: usize = GUIDE_SMOOTH,
        pub cell: f64 = GUIDE_REMESH_VOXEL,
        pub sharp: f64 = SCULPT_SHARP_ANGLE,
        pub shells: Vec<Shell> = vec![],
        pub fits: Vec<Fit> = vec![],
        pub screw: f64 = SCREW_DIAMETER,
        /// The diameter the screws are drawn with.
        pub drawn: f64 = SCREW_DIAMETER,
        pub screws: Vec<Screw> = vec![],
        pub next_sleeve: Sleeve = Sleeve::default(),
        pub sleeves: Vec<Sleeve> = vec![],
        pub fixation: f64 = FIXATION_HOLE_DIAMETER,
        pub irrigation: f64 = IRRIGATION_DIAMETER,
        pub holes: Vec<Hole> = vec![],
        pub trims: Vec<Trim> = vec![],
        pub edges: Vec<Edge> = vec![],
        pub bar: f64 = REINFORCE_DIAMETER,
        pub bars: Vec<Bar> = vec![],
        pub pins: pins::Settings = Default::default(),
        pub sites: Vec<pins::Site> = vec![],
        pub next: u32 = 1,
        /// What could not be done the last time, in words.
        pub problem: String = String::new(),
    }
}
impl Workshop {
    pub fn shapes(&self) -> Vec<&Shape> { self.shells.iter().map(|s| &s.sheet).chain(self.fits.iter().flat_map(|f| [&f.bone, &f.clear])).collect() }
    pub fn number(&mut self) -> u32 { self.next += 1; self.next - 1 }
}

/// An object leaves the case: nothing here speaks of it any more.
pub fn forget(case: &mut Case, id: Id) {
    let g = &mut case.guide;
    g.shells.retain(|x| x.part != id);
    g.fits.retain(|x| x.part != id);
    g.screws.retain(|x| x.object != id);
    g.sleeves.retain(|x| x.part != id && x.screw != id);
    g.holes.retain(|x| x.part != id);
    g.trims.retain(|x| x.part != id);
    g.edges.retain(|x| x.part != id);
    g.bars.retain(|x| x.part != id);
    g.sites.retain(|x| x.part != id);
    for s in &mut g.sites { if s.cap == Some(id) { (s.cap, s.male, s.arm) = (None, false, None); } if s.rest.is_some_and(|r| r.0 == id) { s.rest = None; } }
    for o in [&mut g.source, &mut g.target, &mut g.zone_on, &mut g.outline_on, &mut g.area_on, &mut g.pins.cap] { if *o == Some(id) { *o = None; } }
}

// --- The object being modified

pub fn is_part(case: &Case, o: &Object) -> bool { parts::can_carry(o) && !o.role.locked() && o.movement.is_none() && !(o.role == Role::Scan && case.registrations.iter().any(|r| r.scan == o.id)) }
/// The selected object, else the last one worked on, else the only guide.
pub fn target(case: &Case, selected: Option<Id>) -> Option<Id> {
    let ok = |id: Option<Id>| case.at(id).filter(|o| is_part(case, o)).map(|o| o.id);
    let only = || { let mut l = case.of_role(Role::Guide).filter(|o| is_part(case, o)); let a = l.next()?; l.next().is_none().then_some(a.id) };
    ok(selected).or_else(|| ok(case.guide.target)).or_else(only)
}

/// Anatomy is never changed: a free copy of it is.
pub fn copy(case: &mut Case, id: Id) -> Result<Id, String> {
    let o = case.get(id).ok_or("Objet introuvable")?.clone();
    let c = case.add(&format!("{} (copie)", o.name), Role::Other, o.mesh.clone());
    (c.pose, c.color, c.of) = (o.pose, o.color, Some(id));
    let new = c.id;
    case.get_mut(id).unwrap().visible = false;
    crate::wrap::copied(case, id, new, false);
    case.guide.target = Some(new);
    Ok(new)
}

// --- Zones

pub fn source(case: &Case) -> Option<Id> {
    case.at(case.guide.source).map(|o| o.id).or_else(|| case.at(case.genio.source).map(|o| o.id)).or_else(|| case.of_role(Role::Bone).find(|o| o.visible).map(|o| o.id))
}
pub fn zone(case: &Case, id: Id) -> Zones { if case.guide.zone_on == Some(id) { case.guide.zone.clone() } else { Zones::default() } }
pub fn set_zone(case: &mut Case, id: Id, z: Zones) { (case.guide.zone_on, case.guide.zone) = (Some(id), z); }
pub fn area_of(case: &Case, id: Id) -> Zones { if case.guide.area_on == Some(id) { case.guide.area.clone() } else { Zones::default() } }
pub fn set_area(case: &mut Case, id: Id, z: Zones) { (case.guide.area_on, case.guide.area) = (Some(id), z); }

choices! { pub enum Change { Grow = "Agrandir", Shrink = "Réduire", Smooth = "Lisser le bord", Invert = "Inverser", Clear = "Effacer" } }

/// A zone changed by its border, one row of vertices at a time.
pub fn changed(m: &Mesh, z: &Zones, how: Change) -> Zones {
    let n = m.verts.len();
    let v = if z.0.len() == n { z.0.to_vec() } else { vec![0.0; n] };
    let around = |f: fn(f32, f32) -> f32| { let l = topology::neighbours(n, &m.tris); (0..n).into_par_iter().map(|i| l.of(i as u32).iter().fold(v[i], |a, k| f(a, v[*k as usize]))).collect::<Vec<f32>>() };
    let v = match how {
        Change::Grow => around(f32::max),
        Change::Shrink => around(f32::min),
        Change::Smooth => { let l = topology::neighbours(n, &m.tris); let mut v = v; topology::smooth_values(&l, &mut v, 3); v }
        Change::Invert => v.into_iter().map(|x| 1.0 - x).collect(),
        Change::Clear => return Zones::default(),
    };
    if v.iter().any(|x| *x > 0.0) { Zones(Arc::new(v)) } else { Zones::default() }
}
pub fn area(m: &Mesh, z: &Zones) -> f64 { if z.0.len() != m.verts.len() { return 0.0; } (0..m.tris.len() as u32).into_par_iter().filter(|t| m.tris[*t as usize].iter().filter(|i| z.0[**i as usize] > LEVEL).count() > 1).map(|t| m.cross(t).length() as f64 / 2.0).sum() }

/// The surface of the painted zone.
fn painted(case: &Case, id: Id) -> Result<Mesh, String> {
    let (o, z) = (case.get(id).unwrap(), zone(case, id));
    if z.0.len() != o.mesh.verts.len() { return Err("Peignez d'abord la zone du guide sur l'os".into()); }
    // One row in, as Blender's extraction does: the guide stops just inside what was painted, never past it.
    let z = changed(&o.mesh, &z, Change::Shrink);
    if z.0.is_empty() { return Err("Zone trop petite : peignez une surface plus grande".into()); }
    // Only the neighbourhood of the zone: the bone can be large.
    let near = changed(&o.mesh, &z, Change::Grow).0;
    let (m, from) = o.mesh.part(|t| o.mesh.tris[t as usize].iter().any(|i| near[*i as usize] > 0.0));
    let mut v: Vec<f32> = from.iter().map(|i| z.0[*i as usize]).collect();
    topology::smooth_values(&topology::neighbours(m.verts.len(), &m.tris), &mut v, 3);
    Ok(topology::above(&m, &v, LEVEL))
}

/// The zone, painted or circled, as a new guide, thickened outwards. The bone is not touched.
pub fn extract(case: &mut Case, p: &Progress) -> Result<String, String> {
    let id = source(case).ok_or("Choisissez l'os qui porte le guide")?;
    p.say("Extraction de la zone");
    let whole = if case.guide.limit == Limit::Points { crate::outline::inside(&case.get(id).unwrap().mesh, crate::outline::points(case, id))? } else { painted(case, id)? };
    let o = case.get(id).unwrap();
    let l: Vec<Mesh> = topology::pieces(&whole).into_iter().filter(|m| m.area() > CRUMB).collect();
    if l.is_empty() { return Err("Zone trop petite : prenez une surface plus grande".into()); }
    p.check()?;
    let n = l.len();
    let sheet = clean_rim(Mesh::joined(&l));
    let pose = o.pose;
    let g = &case.guide;
    let shell = Shell { part: 0, sheet: sheet.into(), gap: g.gap, thickness: g.thickness, smooth: g.smooth, sculpted: false, edge: if g.limit == Limit::Points { GUIDE_EDGE } else { 0.0 } };
    p.say("Épaisseur");
    let mesh = thick(&shell);
    if !kernel::repair::is_closed(&mesh.tris) { return Err("la coque n'est pas fermée : changez un peu le bord de la zone et recommencez".into()); }
    let o = case.add("Guide", Role::Guide, mesh);
    (o.pose, o.of) = (pose, Some(id));
    let new = o.id;
    case.guide.shells.push(Shell { part: new, ..shell });
    case.guide.target = Some(new);
    let folds = kernel::crossing::count(&case.get(new).unwrap().mesh);
    Ok(format!("Guide créé{}{}", if n > 1 { format!(", en {n} morceaux") } else { String::new() }, if folds > 0 { format!(" ; {folds} triangles se croisent : lissez plus, ou refaites le maillage") } else { String::new() }))
}

/// Vertices where the border touches itself would make an edge of four triangles: their ears are taken off.
fn clean_rim(mut m: Mesh) -> Mesh {
    for _ in 0..10 {
        let mut uses = vec![0u8; m.verts.len()];
        for (a, _) in kernel::repair::open_edges(&m.tris) { uses[a as usize] = uses[a as usize].saturating_add(1); }
        if uses.iter().all(|n| *n < 2) { break; }
        let next = m.part(|t| m.tris[t as usize].iter().all(|i| uses[*i as usize] < 2)).0;
        if next.is_empty() { break; }
        m = next;
    }
    m
}

fn thick(s: &Shell) -> Mesh { topology::shell_edged(&s.sheet, s.gap as f32, s.thickness as f32, s.smooth, s.edge as f32) }

pub fn shell(case: &Case, id: Id) -> Option<&Shell> { case.guide.shells.iter().find(|s| s.part == id) }

/// The shell made again with other settings: what was sculpted on it is lost.
pub fn reshape(case: &mut Case, id: Id, f: impl FnOnce(&mut Shell)) -> Result<(), String> {
    let s = case.guide.shells.iter_mut().find(|s| s.part == id).ok_or("Ce n'est pas un guide extrait d'une zone")?;
    f(s);
    s.sculpted = false;
    let m = thick(s);
    parts::set_base(case, id, m)
}
/// The start of a part was changed by hand.
pub fn by_hand(case: &mut Case, id: Id) { if let Some(s) = case.guide.shells.iter_mut().find(|s| s.part == id) { s.sculpted = true; } }

pub fn remesh(case: &mut Case, id: Id, p: &Progress) -> Result<String, String> {
    p.say("Maillage refait");
    let m = kernel::solid::remeshed(parts::base(case.get(id).ok_or("Pièce introuvable")?), case.guide.cell)?;
    p.check()?;
    let n = m.tris.len();
    parts::set_base(case, id, m)?;
    by_hand(case, id);
    Ok(format!("Maillage refait : {n} triangles, fermé"))
}

// --- A painted area of a part, and what is done to it

choices! { pub enum Patch { Erase = "Effacer et combler", Densify = "Densifier", Smooth = "Lisser", Separate = "Séparer" } }

pub fn patch(case: &mut Case, id: Id, how: Patch) -> Result<String, String> {
    let o = case.get(id).ok_or("Pièce introuvable")?;
    if !parts::can_carry(o) { return Err(format!("« {} » est protégé : faites-en une copie", o.name)); }
    let (m, z) = (parts::base(o).clone(), area_of(case, id));
    if z.0.len() != m.verts.len() { return Err("Peignez d'abord la zone à modifier".into()); }
    let on = |i: u32| z.0[i as usize] > LEVEL;
    let new = match how {
        Patch::Erase => topology::erase_fill(&m, on, ERASE_FILL_EDGE_FACTOR as f32, ERASE_FILL_SMOOTH_ITERATIONS)?,
        Patch::Densify => topology::halve(&m, 0.0, DENSIFY_CUTS, |a, b| on(a) && on(b)),
        Patch::Smooth => topology::smooth(&m, 0.5, 5, |i| z.0[i as usize]),
        Patch::Separate => {
            let inside = |t: u32| m.tris[t as usize].iter().all(|i| on(*i));
            let (a, b) = (m.part(inside).0, m.part(|t| !inside(t)).0);
            if a.is_empty() || b.is_empty() { return Err("La zone doit être une partie de l'objet".into()); }
            let (name, role, pose, color) = (format!("{} (partie)", o.name), o.role, o.pose, o.color);
            let n = case.add(&name, role, a);
            (n.pose, n.color) = (pose, color);
            let n = n.id;
            if let Some(f) = case.guide.fits.iter().find(|f| f.part == id).cloned() { case.guide.fits.push(Fit { part: n, ..f }); }
            b
        }
    };
    let grew = new.tris.len() != m.tris.len();
    parts::set_base(case, id, new)?;
    set_area(case, id, if how == Patch::Smooth { z } else { Zones::default() });
    by_hand(case, id);
    Ok(if grew { format!("{} : {} triangles", how.label(), parts::base(case.get(id).unwrap()).tris.len()) } else { String::new() })
}

/// One face up to its sharp folds, added to a zone or taken from it.
pub fn with_facet(m: &Mesh, z: &Zones, tri: u32, angle: f64, add: bool) -> Zones {
    let mut v = if z.0.len() == m.verts.len() { z.0.to_vec() } else { vec![0.0; m.verts.len()] };
    for t in topology::facet(m, tri, angle as f32) { for i in m.tris[t as usize] { v[i as usize] = if add { 1.0 } else { 0.0 }; } }
    if v.iter().any(|x| *x > 0.0) { Zones(Arc::new(v)) } else { Zones::default() }
}

/// The face that fits the patient, wholly protected: closer than 1 mm to a bone, teeth or a scan, or the inside face of a shell.
pub fn intrados(case: &Case, id: Id) -> Option<Zones> {
    let o = case.get(id)?;
    let m = parts::base(o);
    let near = GUIDE_PROTECT_DISTANCE;
    let world: Vec<DVec3> = m.verts.par_iter().map(|v| o.world(*v)).collect();
    let (lo, hi) = world.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let mut z = vec![0.0f32; m.verts.len()];
    for s in case.objects.iter().filter(|s| s.id != id && matches!(s.role, Role::Bone | Role::Segment | Role::Teeth | Role::Scan) && !s.mesh.is_empty()) {
        let c = (0..8).map(|k| s.world(Vec3::new([s.mesh.min.x, s.mesh.max.x][k & 1], [s.mesh.min.y, s.mesh.max.y][k >> 1 & 1], [s.mesh.min.z, s.mesh.max.z][k >> 2]))).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
        if c.0.cmpgt(hi + near).any() || c.1.cmplt(lo - near).any() { continue; }
        s.mesh.bvh();
        let inv = s.pose.inverse();
        z.par_iter_mut().zip(&world).for_each(|(z, p)| if *z == 0.0 && s.mesh.nearest_within(inv.transform_point3(*p).as_vec3(), near as f32).is_some() { *z = 1.0; });
    }
    if let Some(s) = shell(case, id) { let n = s.sheet.verts.len(); if z.len() == 2 * n { z[..n].fill(1.0); } }
    z.iter().any(|x| *x > 0.0).then(|| Zones(Arc::new(z)))
}

/// What nothing joined to this part may enter.
pub fn clear(case: &Case, id: Id) -> Option<&Shape> { case.guide.fits.iter().find(|f| f.part == id).map(|f| &f.clear).filter(|m| !m.is_empty()) }

/// The bone around the shell, solid (marrow included).
fn around(sheet: &Mesh, bone: &Mesh) -> Result<Mesh, String> {
    let (lo, hi) = (sheet.min.as_dvec3() - GUIDE_FIT_REACH, sheet.max.as_dvec3() + GUIDE_FIT_REACH);
    let near = shapes::slab((lo + hi) / 2.0, [DVec3::X, DVec3::Y, DVec3::Z], hi - lo);
    Ok(solid::sound(bone, 1.0)?.apply(Op::Intersection, &solid::solid(&near, &DAffine3::IDENTITY)?)?.mesh())
}
/// Every face moved out by at least `by`, on sharp edges as well.
fn grown(m: &Mesh, by: f32) -> Mesh {
    let normals = m.normals();
    let mut least = vec![1.0f32; m.verts.len()];
    for (t, i) in m.tris.iter().enumerate() { let n = m.face_normal(t as u32); if n != Vec3::ZERO { for i in i { let l = &mut least[*i as usize]; *l = l.min(normals[*i as usize].dot(n)); } } }
    Mesh::new(m.verts.iter().zip(normals).zip(least).map(|((p, n), l)| *p + *n * by / l.max(0.5)).collect(), m.tris.clone())
}
/// Every guide knows the bone it fits; the bone is taken once, the clearance follows the guide's.
fn fit(case: &mut Case) {
    for s in case.guide.shells.clone() {
        let k = case.guide.fits.iter().position(|f| f.part == s.part).unwrap_or_else(|| {
            // Same coordinates as the bone's own: the shell was cut from it.
            let bone = case.get(s.part).and_then(|o| case.at(o.of)).and_then(|b| around(&s.sheet, &b.mesh).ok()).unwrap_or_else(|| Mesh::new(vec![], vec![]));
            case.guide.fits.push(Fit { part: s.part, bone: bone.into(), ..Default::default() });
            case.guide.fits.len() - 1
        });
        let f = &mut case.guide.fits[k];
        if f.gap == s.gap || f.bone.is_empty() { continue; }
        let by = (s.gap + GUIDE_FIT_MARGIN) as f32;
        f.clear = grown(&f.bone, by).into();
        f.gap = s.gap;
    }
}

// --- Screws

pub fn screw_name(case: &Case, id: Id) -> String { case.get(id).map_or("Vis".into(), |o| o.name.clone()) }
fn rod(a: DVec3, b: DVec3, d: f64, sides: usize) -> Mesh { shapes::cone(a, b, d / 2.0, d / 2.0, sides) }

/// What the second click would make, there: the same shapes, in patient coordinates.
pub fn screw_shape(case: &Case, a: DVec3, b: DVec3) -> Option<Mesh> { (a.distance(b) >= 1.0).then(|| rod(a, b, case.guide.screw, 24)) }
pub fn irrigation_shape(case: &Case, a: DVec3, b: DVec3) -> Option<Mesh> { let (a, b) = irrigation_ends(a, b)?; Some(rod(a, b, case.guide.irrigation, 32)) }
fn irrigation_ends(a: DVec3, b: DVec3) -> Option<(DVec3, DVec3)> { let u = (b - a).normalize_or_zero() * IRRIGATION_OVERSHOOT; (a.distance(b) >= 1.0).then_some((a - u, b + u)) }
pub fn bar_shape(case: &Case, part: Id, a: (DVec3, DVec3), b: (DVec3, DVec3)) -> Option<Mesh> { let o = case.get(part)?; Some(strut(parts::base(o), &new_bar(case, part, a, b).ok()?).moved(&o.pose)) }

/// A bicortical screw from its entry to its exit, both clicked on the bone.
pub fn add_screw(case: &mut Case, a: DVec3, b: DVec3) -> Result<String, String> {
    let shape = screw_shape(case, a, b).ok_or("Les deux points sont au même endroit")?;
    let n = (1..).find(|n| case.named(&format!("Vis {n}")).is_none()).unwrap();
    let o = case.add(&format!("Vis {n}"), Role::Screw, shape);
    o.locked = true;
    let id = o.id;
    case.guide.screws.push(Screw { object: id, a, b });
    Ok(format!("Vis {n} : {} mm", crate::splint::fr(a.distance(b), 1)))
}
fn redraw_screws(case: &mut Case) {
    let d = case.guide.screw.max(0.5);
    (case.guide.screw, case.guide.drawn) = (d, d);
    for s in case.guide.screws.clone() { if s.a.distance(s.b) > 0.1 && let Some(o) = case.get_mut(s.object) { o.mesh = rod(s.a, s.b, d, 24).into(); } }
}
pub fn move_screw(case: &mut Case, k: usize, end: bool, at: DVec3) {
    let d = case.guide.screw;
    let Some(s) = case.guide.screws.get_mut(k) else { return };
    if at.distance(if end { s.a } else { s.b }) < 1.0 { return; }
    if end { s.b = at } else { s.a = at }
    let s = s.clone();
    if let Some(o) = case.get_mut(s.object) { o.mesh = rod(s.a, s.b, d, 24).into(); }
}

/// (mm along the axis from its entry to the point nearest the ray, distance there)
pub fn along(a: DVec3, b: DVec3, (o, d): (DVec3, DVec3)) -> (f64, f64) {
    let (u, d) = ((b - a).normalize(), d.normalize());
    let w = a - o;
    let (b, e, f) = (u.dot(d), u.dot(w), d.dot(w));
    let k = 1.0 - b * b;
    let t = if k < 1e-9 { 0.0 } else { (b * f - e) / k };
    let q = a + u * t - o;
    (t, (q - d * q.dot(d)).length())
}
const REACH: f64 = 30.0; // mm past a screw's ends: sleeves stand outside the bone
const PICK: f64 = 10.0; // mm: farther from every axis, no screw is meant
pub fn screw_at(case: &Case, ray: (DVec3, DVec3)) -> Option<(Id, f64)> {
    case.guide.screws.iter().filter_map(|s| {
        let t = along(s.a, s.b, ray).0.clamp(-REACH, s.a.distance(s.b) + REACH);
        let q = s.a + (s.b - s.a).normalize() * t - ray.0;
        let d = (q - ray.1.normalize() * q.dot(ray.1.normalize())).length();
        (d < PICK).then_some((d, (s.object, t)))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

// --- Sleeves and holes

pub fn axis_of(case: &Case, s: &Sleeve) -> Option<(DVec3, DVec3)> { let v = case.guide.screws.iter().find(|v| v.object == s.screw)?; let u = (v.b - v.a).normalize(); Some((v.a + u * s.along, u)) }
/// Its middle and direction where the part is now.
pub fn sleeve_now(case: &Case, s: &Sleeve) -> Option<(DVec3, DVec3)> { let (c, u) = axis_of(case, s)?; let m = case.get(s.part)?.pose * s.pose.inverse(); Some((m.transform_point3(c), m.transform_vector3(u))) }

pub fn add_sleeve(case: &mut Case, part: Id, screw: Id, along: f64) -> Result<String, String> {
    let pose = case.get(part).ok_or("Choisissez le guide")?.pose;
    let n = case.guide.number();
    let next = case.guide.next_sleeve.clone();
    if next.tube <= 0.0 && next.bore <= 0.0 { return Err("Choisissez un tube, un trou, ou les deux".into()); }
    case.guide.sleeves.push(Sleeve { n, part, screw, along, pose, ..next });
    sync(case);
    Ok(format!("Manchon sur {}", screw_name(case, screw)))
}

/// Through the part from the clicked point, straight in.
pub fn add_fixation(case: &mut Case, part: Id, at: DVec3, normal: DVec3) -> Result<String, String> {
    let o = case.get(part).ok_or("Choisissez le guide")?;
    let (p, n) = (o.pose.inverse().transform_point3(at), o.pose.inverse().transform_vector3(normal).normalize());
    let deep = parts::base(o).crossings(p.as_vec3(), -n.as_vec3()).iter().map(|c| c.0 as f64).find(|t| *t > 0.2).unwrap_or(GUIDE_THICKNESS);
    let (k, diameter) = (case.guide.number(), case.guide.fixation);
    case.guide.holes.push(Hole { n: k, part, kind: Use::Fixation, a: p + n * FIXATION_HOLE_OVERSHOOT, b: p - n * (deep + FIXATION_HOLE_OVERSHOOT), diameter });
    sync(case);
    Ok("Trou de fixation".into())
}
pub fn add_irrigation(case: &mut Case, part: Id, a: DVec3, b: DVec3) -> Result<String, String> {
    let (a, b) = irrigation_ends(a, b).ok_or("Les deux points sont au même endroit")?;
    let to = case.get(part).ok_or("Choisissez le guide")?.pose.inverse();
    let (n, diameter) = (case.guide.number(), case.guide.irrigation);
    case.guide.holes.push(Hole { n, part, kind: Use::Irrigation, a: to.transform_point3(a), b: to.transform_point3(b), diameter });
    sync(case);
    Ok("Trou d'irrigation".into())
}

// --- Plane cut

/// The plane through a line drawn on the screen: two points, and the way one looks. The smaller side goes.
pub fn add_trim(case: &mut Case, part: Id, a: DVec3, b: DVec3, view: DVec3) -> Result<String, String> {
    let o = case.get(part).ok_or("Choisissez la pièce à couper")?;
    let to = o.pose.inverse();
    let n = to.transform_vector3((b - a).cross(view)).normalize_or_zero();
    if n == DVec3::ZERO { return Err("Tracez une ligne à travers la pièce".into()); }
    let point = to.transform_point3((a + b) / 2.0);
    let m = parts::base(o);
    let above: f64 = (0..m.tris.len() as u32).map(|t| { let c = m.corners(t); let s = ((c[0] + c[1] + c[2]).as_dvec3() / 3.0 - point).dot(n); m.cross(t).length() as f64 * s.signum() }).sum();
    if (0..m.verts.len()).all(|i| (m.verts[i].as_dvec3() - point).dot(n) > 0.0) || (0..m.verts.len()).all(|i| (m.verts[i].as_dvec3() - point).dot(n) < 0.0) { return Err("La ligne ne traverse pas la pièce".into()); }
    let k = case.guide.number();
    case.guide.trims.push(Trim { n: k, part, point, normal: if above > 0.0 { -n } else { n }, shift: 0.0 });
    sync(case);
    Ok("Coupe plane".into())
}
pub fn behind(t: &Trim) -> Mesh {
    let (u, v) = t.normal.any_orthonormal_pair();
    let half = TRIM_BOX_SIZE / 2.0;
    shapes::slab(t.point + t.normal * (t.shift + half), [u, v, u.cross(v)], DVec3::splat(TRIM_BOX_SIZE))
}

// --- A strut between two points

fn turned_like(m: &Mesh, p: DVec3, n: DVec3, reach: f64) -> Option<DVec3> {
    let (t, tri) = m.hit((p + n * reach).as_vec3(), -n.as_vec3())?;
    (t as f64 <= 2.0 * reach && m.face_normal(tri).as_dvec3().dot(n) >= REINFORCE_SAME_FACE.to_radians().cos()).then(|| p + n * (reach - t as f64))
}
const SIDES: usize = 48;
pub fn strut(m: &Mesh, b: &Bar) -> Mesh {
    let (r, fillet) = (b.diameter / 2.0, REINFORCE_FILLET);
    let length = b.a.distance(b.b);
    let u = (b.b - b.a) / length;
    let (v, w) = shapes::across(u);
    let flare = (r + fillet).min(length / 2.0);
    let k = ((flare / REINFORCE_RING_STEP).ceil() as usize).max(4);
    let mut at: Vec<f64> = (0..=k).map(|i| flare * i as f64 / k as f64).collect();
    let middle = ((length - 2.0 * flare) / 2.0) as usize + 2;
    at.extend((1..middle).map(|i| flare + (length - 2.0 * flare) * i as f64 / middle as f64));
    at.extend((0..=k).rev().map(|i| length - flare * i as f64 / k as f64));
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let reach = r + fillet + 1.0;
    let deep = |p: DVec3, n: DVec3| { let t = m.crossings((p - n * 0.01).as_vec3(), -n.as_vec3()).iter().map(|c| c.0 as f64).find(|t| *t > 0.0).unwrap_or(50.0); (REINFORCE_CAP_DEPTH * t).min(r).max(0.2) };
    let mut verts: Vec<Vec3> = vec![];
    for s in &at {
        let t = (1.0 - s.min(length - s) / flare).max(0.0);
        let weight = t * t * (3.0 - 2.0 * t);
        let n = if *s < length / 2.0 { b.na } else { b.nb };
        for j in 0..SIDES {
            let a = j as f64 / SIDES as f64 * std::f64::consts::TAU;
            let out = v * a.cos() + w * a.sin();
            let plain = b.a + u * *s + out * r;
            let wide = b.a + u * *s + out * (r + fillet * t * t);
            verts.push(if weight > 0.0 { turned_like(m, wide, n, reach).map_or(plain, |on| wide + (on - wide) * weight) } else { wide }.as_vec3());
        }
    }
    let rings = at.len();
    verts.push((b.a - b.na * deep(b.a, b.na)).as_vec3());
    verts.push((b.b - b.nb * deep(b.b, b.nb)).as_vec3());
    let id = |i: usize, j: usize| (i * SIDES + j % SIDES) as u32;
    let mut tris = vec![];
    for i in 0..rings - 1 { for j in 0..SIDES { tris.extend([[id(i, j), id(i, j + 1), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i + 1, j)]]); } }
    let (s, e) = ((rings * SIDES) as u32, (rings * SIDES) as u32 + 1);
    for j in 0..SIDES { tris.extend([[s, id(0, j + 1), id(0, j)], [e, id(rings - 1, j), id(rings - 1, j + 1)]]); }
    Mesh::new(verts, tris)
}
fn new_bar(case: &Case, part: Id, (a, na): (DVec3, DVec3), (b, nb): (DVec3, DVec3)) -> Result<Bar, String> {
    if a.distance(b) < 2.0 { return Err("Les deux points sont trop proches".into()); }
    let o = case.get(part).ok_or("Choisissez la pièce à renforcer")?;
    let to = o.pose.inverse();
    let dir = |n: DVec3| to.transform_vector3(n).normalize();
    Ok(Bar { part, a: to.transform_point3(a), b: to.transform_point3(b), na: dir(na), nb: dir(nb), diameter: case.guide.bar, ..Default::default() })
}
pub fn add_bar(case: &mut Case, part: Id, a: (DVec3, DVec3), b: (DVec3, DVec3)) -> Result<String, String> {
    let mut bar = new_bar(case, part, a, b)?;
    let o = case.get(part).unwrap();
    // The tube itself, where it stands, against the clicked face.
    let (m, r) = (parts::base(o), bar.diameter / 2.0);
    let (v, w) = shapes::across((bar.b - bar.a).normalize());
    let over = |p: DVec3, n: DVec3| (0..24).filter(|k| { let a = *k as f64 / 24.0 * std::f64::consts::TAU; turned_like(m, p + (v * a.cos() + w * a.sin()) * r, n, r + REINFORCE_FILLET + 1.0).is_none() }).count() as f64 / 24.0 > 0.05;
    let past = over(bar.a, bar.na) || over(bar.b, bar.nb);
    bar.n = case.guide.number();
    let n = bar.n;
    let count = |c: &Case| { let m = &c.get(part).unwrap().mesh; topology::components(m.verts.len(), &m.tris).1 };
    let before = count(case);
    case.guide.bars.push(bar);
    sync(case);
    // Past the rim, the flared end has nothing to melt into and falls to crumbs.
    if past && count(case) > before { remove(case, What::Bar, n); return Err("Le renfort dépasse le rebord de la pièce : cliquez plus loin du bord, ou réduisez le diamètre".into()); }
    Ok(if past { "Renfort ajouté, mais le tube dépasse le rebord : cliquez plus loin du bord, ou réduisez le diamètre".into() } else { "Renfort ajouté".into() })
}

// --- From what is asked for to the steps of the parts

/// A drilled or added cylinder in patient coordinates: two ends and a diameter.
#[derive(Clone, Copy)]
pub struct Rod { pub a: DVec3, pub b: DVec3, pub d: f64 }
impl Rod {
    fn crosses(&self, o: &Rod) -> bool { segments(self.a, self.b, o.a, o.b) < (self.d + o.d) / 2.0 }
}
fn segments(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    // Close enough for a test of contact: sampled on one, exact on the other.
    let on = |p: DVec3| { let u = b - a; let t = ((p - a).dot(u) / u.length_squared().max(1e-12)).clamp(0.0, 1.0); (a + u * t).distance(p) };
    (0..=24).map(|k| on(c.lerp(d, k as f64 / 24.0))).fold(f64::MAX, f64::min)
}

fn wanted(case: &Case) -> (Vec<(Id, Step)>, Vec<String>) {
    let g = &case.guide;
    let mut out: Vec<(Id, Step)> = vec![];
    let mut said = vec![];
    let mut push = |part: Id, source: String, name: String, kind: Kind, add: bool, mesh: Mesh| out.push((part, Step { source: format!("{OWN} {source}"), name, kind, add, mesh: mesh.into(), ..Default::default() }));
    let mut drills: Vec<(Id, String, String, Rod)> = vec![]; // in patient coordinates
    for t in &g.trims { if case.get(t.part).is_some() { push(t.part, format!("coupe {}", t.n), format!("Coupe plane {}", t.n), Kind::Plane, false, behind(t)); } }
    for s in &g.sleeves {
        let (Some(o), Some((c, u)), Some(v)) = (case.get(s.part), axis_of(case, s), case.get(s.screw)) else { continue };
        let to = s.pose.inverse();
        let ends = |h: f64| (to.transform_point3(c - u * h), to.transform_point3(c + u * h));
        for (d, h, kind, add, what) in [(s.tube, s.length / 2.0, Kind::Join, true, "Tube"), (s.bore, s.length / 2.0 + SLEEVE_BORE_OVERSHOOT, Kind::Cut, false, "Trou de manchon")] {
            if d <= 0.0 { continue; }
            let (a, b) = ends(h);
            let name = format!("{what} : {}", v.name);
            push(s.part, format!("manchon {} {what}", s.n), name.clone(), kind, add, rod(a, b, d, 64));
            drills.push((s.part, format!("manchon {} {what}", s.n), name, Rod { a: o.pose.transform_point3(a), b: o.pose.transform_point3(b), d }));
        }
    }
    for h in &g.holes {
        let Some(o) = case.get(h.part) else { continue };
        let name = format!("{} {}", h.kind.label(), h.n);
        push(h.part, format!("trou {}", h.n), name.clone(), Kind::Hole, false, rod(h.a, h.b, h.diameter, 64));
        drills.push((h.part, format!("trou {}", h.n), name, Rod { a: o.pose.transform_point3(h.a), b: o.pose.transform_point3(h.b), d: h.diameter }));
    }
    for e in &g.edges {
        let Some(o) = case.get(e.part) else { continue };
        match genio::half_space(case, e.above) {
            Some(m) => push(e.part, "trait".into(), "Bord au trait d'ostéotomie".into(), Kind::Edge, false, m.moved(&movement::preop(case, o).inverse())),
            None => said.push("Bord au trait : le trait d'ostéotomie n'existe plus".into()),
        }
    }
    for b in &g.bars { if let Some(o) = case.get(b.part) { push(b.part, format!("renfort {}", b.n), format!("Renfort {}", b.n), Kind::Join, true, strut(parts::base(o), b)); } }
    let p = pins::made(case);
    for (part, source, name, kind, add, mesh) in p.pieces { push(part, source, name, kind, add, mesh); }
    said.extend(p.said);
    // A sleeve or a hole that meets a pin of the cap goes through it too.
    for (cap, l) in &p.on_cap {
        let Some(o) = case.get(*cap) else { continue };
        for (part, source, name, r) in &drills {
            if part != cap && l.iter().any(|(guide, x)| guide == part && x.crosses(r)) {
                let to = o.pose.inverse();
                push(*cap, format!("passage {source}"), format!("Passage : {name}"), Kind::Hole, false, rod(to.transform_point3(r.a), to.transform_point3(r.b), r.d, 64));
            }
        }
    }
    (out, said)
}

/// The steps of the parts brought in line with what is asked for. True if a part changed.
pub fn sync(case: &mut Case) -> bool {
    if case.guide.screw != case.guide.drawn { redraw_screws(case); }
    let gaps: Vec<f64> = case.guide.fits.iter().map(|f| f.gap).collect();
    fit(case);
    let regrown = case.guide.fits.iter().map(|f| f.gap).ne(gaps);
    let (want, mut said) = wanted(case);
    let same = |a: &Step, b: &Step| a.source == b.source && a.kind == b.kind && a.add == b.add && a.name == b.name && a.mesh.verts == b.mesh.verts && a.mesh.tris.len() == b.mesh.tris.len();
    let ids: Vec<Id> = case.objects.iter().map(|o| o.id).collect();
    let mut any = false;
    for id in ids {
        let new: Vec<&Step> = want.iter().filter(|w| w.0 == id).map(|w| &w.1).collect();
        let o = case.get(id).unwrap();
        let old: Vec<&Step> = parts::steps(o).iter().filter(|s| s.source.starts_with(OWN)).collect();
        if new.is_empty() && old.is_empty() || !regrown && new.len() == old.len() && new.iter().zip(&old).all(|(a, b)| same(a, b)) { continue; }
        let mut part = o.part.clone().unwrap_or(parts::Part { base: o.mesh.clone(), ..Default::default() });
        let was = part.steps.clone();
        part.steps.retain(|s| !s.source.starts_with(OWN));
        for s in new {
            let mut s = s.clone();
            // An unchanged step keeps its number; one switched off stays off.
            if let Some(w) = was.iter().find(|w| w.source == s.source) { (s.id, s.on) = (w.id, w.on); if same(w, &s) { s.mesh = w.mesh.clone(); } } else { s.id = part.next; part.next += 1; }
            part.steps.push(s);
        }
        match parts::made(&part, clear(case, id)) {
            Ok((mesh, steps)) => { part.steps = steps; let o = case.get_mut(id).unwrap(); (o.mesh, o.part) = (mesh, Some(part)); any = true; }
            Err(e) => said.push(format!("{} : {e}", o.name)),
        }
    }
    // A bore that stops inside the guide would only be found out on the printed part.
    for s in case.guide.sleeves.iter().filter(|s| s.bore > 0.0) {
        let (Some((c, u)), Some(o)) = (axis_of(case, s), case.get(s.part)) else { continue };
        let (c, u) = (s.pose.inverse().transform_point3(c) + u.any_orthonormal_vector() * 0.13, s.pose.inverse().transform_vector3(u));
        if o.mesh.crossings(c.as_vec3(), u.as_vec3()).iter().any(|x| (x.0 as f64).abs() < s.length / 2.0 + SLEEVE_BORE_OVERSHOOT + 2.0) { said.push(format!("Manchon sur {} : le trou ne traverse pas le guide, glissez-le le long de la vis", screw_name(case, s.screw))); }
    }
    let said = said.join("\n");
    if case.guide.problem != said { case.guide.problem = said; any = true; }
    any
}

choices! { pub enum What { Screw = "Vis", Sleeve = "Manchon", Hole = "Trou", Trim = "Coupe plane", Bar = "Renfort", Edge = "Bord au trait", Pin = "Pin", ModelPin = "Pin modèle" } }
/// Take something back by its number (a screw or an edge: the number of its object or part).
pub fn remove(case: &mut Case, what: What, n: u32) {
    let g = &mut case.guide;
    match what {
        What::Screw => return case.remove(n),
        What::Sleeve => g.sleeves.retain(|x| x.n != n),
        What::Hole => g.holes.retain(|x| x.n != n),
        What::Trim => g.trims.retain(|x| x.n != n),
        What::Bar => g.bars.retain(|x| x.n != n),
        What::Edge => g.edges.retain(|x| x.part != n),
        What::Pin | What::ModelPin => return pins::remove(case, n, what == What::ModelPin),
    }
    sync(case);
}
pub fn set_edge(case: &mut Case, part: Id, above: Option<bool>) -> Result<(), String> {
    case.guide.edges.retain(|e| e.part != part);
    if let Some(above) = above {
        if pins::plane(case).is_none() { return Err("Placez d'abord le trait d'ostéotomie".into()); }
        case.guide.edges.push(Edge { part, above });
    }
    sync(case);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use kernel::repair::is_closed;

    /// A guide painted on the front of the chin of the test case (a block, front face at y = -5), above and below the cut.
    fn guided() -> (Editor, Id, Id) {
        let mut c = genio::tests::chin_case();
        let bone = c.named("Mandibule").unwrap().id;
        let fine = topology::subdivide(&c.get(bone).unwrap().mesh, 2.0, |_| true);
        c.get_mut(bone).unwrap().mesh = fine.into();
        genio::plan(&mut c).unwrap();
        let mut e = Editor::new(c);
        e.edit("Zone", |c| {
            let m = c.get(bone).unwrap().mesh.clone();
            let z: Vec<f32> = m.verts.iter().map(|p| if p.y < -4.9 && p.x.abs() < 14.0 && (p.z + 80.0).abs() < 12.0 { 1.0 } else { 0.0 }).collect();
            set_zone(c, bone, Zones(Arc::new(z)));
            extract(c, &Progress::default())
        }).unwrap();
        let g = target(&e.case, None).unwrap();
        (e, bone, g)
    }
    fn closed(e: &Editor, id: Id) -> f64 { let m = &e.case.get(id).unwrap().mesh; assert!(is_closed(&m.tris)); assert_eq!(e.case.guide.problem, ""); m.volume() }

    #[test]
    fn a_zone_becomes_a_guide_that_can_be_thickened() {
        let (mut e, _, g) = guided();
        let m = e.case.get(g).unwrap().mesh.clone();
        // 0.10 mm off the bone, 3 mm thick, outwards.
        assert!((m.max.y + 5.1).abs() < 1e-3 && (m.min.y + 8.1).abs() < 0.02, "{} {}", m.max.y, m.min.y);
        let v = closed(&e, g);
        // It stops just inside the paint (28 x 24 mm), within a row of this coarse mesh (2 mm at most).
        let (x, z) = ((m.max.x - m.min.x) as f64, (m.max.z - m.min.z) as f64);
        assert!((24.0..28.0).contains(&x) && (20.0..24.0).contains(&z), "{x} {z}");
        assert!((v / (x * z * 3.0) - 1.0).abs() < 0.12, "{v}");
        e.edit("Épaissir", |c| reshape(c, g, |s| s.thickness = 5.0)).unwrap();
        assert!((closed(&e, g) / v - 5.0 / 3.0).abs() < 0.05);
        let z = intrados(&e.case, g).unwrap();
        let m = &e.case.get(g).unwrap().mesh;
        assert!(m.verts.iter().zip(z.0.iter()).all(|(p, z)| (*z == 1.0) == (p.y > -6.0)));
        assert!(e.undo().is_some() && (closed(&e, g) - v).abs() < 1e-9);
    }

    #[test]
    fn sleeves_follow_the_screw_and_the_edge_follows_the_cut() {
        let (mut e, _, g) = guided();
        let v = closed(&e, g);
        e.edit("Vis", |c| add_screw(c, DVec3::new(5.0, -5.0, -75.0), DVec3::new(5.0, 10.0, -75.0))).unwrap();
        let s = e.case.guide.screws[0].object;
        assert_eq!(screw_at(&e.case, (DVec3::new(6.0, -8.0, 0.0), -DVec3::Z)).map(|x| (x.0, (x.1 * 100.0).round())), Some((s, -300.0)));
        assert!(screw_at(&e.case, (DVec3::new(30.0, -8.0, 0.0), -DVec3::Z)).is_none());
        e.edit("Manchon", |c| add_sleeve(c, g, s, -3.0)).unwrap();
        // Bored through on the screw's axis, and the tube stands out.
        let through = |e: &Editor, x: f32| e.case.get(g).unwrap().mesh.crossings(Vec3::new(x, 0.0, -75.0), Vec3::Y).len();
        closed(&e, g);
        assert_eq!((through(&e, 5.0), through(&e, 5.0 + 2.9)), (0, 2));
        e.edit("Déplacer la vis", |c| { move_screw(c, 0, false, DVec3::new(-5.0, -5.0, -75.0)); move_screw(c, 0, true, DVec3::new(-5.0, 10.0, -75.0)); Ok(()) }).unwrap();
        assert_eq!((through(&e, 5.0), through(&e, -5.0)), (2, 0));
        e.edit("Trait", |c| set_edge(c, g, Some(true))).unwrap();
        assert!((e.case.get(g).unwrap().mesh.min.z + 85.0).abs() < 1e-3);
        e.edit("Descendre le trait", |c| { c.genio.below = 7.0; Ok(()) }).unwrap();
        assert!((e.case.get(g).unwrap().mesh.min.z + 87.0).abs() < 1e-3);
        e.edit("Trop loin", |c| { c.guide.sleeves[0].along = -4.0; Ok(()) }).unwrap();
        assert!(e.case.guide.problem.contains("ne traverse pas"));
        e.undo();
        // Deleting the screw takes its sleeve; the start comes back whole.
        e.edit("Retirer", |c| { c.remove(s); set_edge(c, g, None) }).unwrap();
        assert!((closed(&e, g) - v).abs() < 1e-6);
    }

    #[test]
    fn nothing_joined_to_a_guide_goes_past_its_fitting_face() {
        let (mut e, _, g) = guided();
        e.edit("Vis", |c| add_screw(c, DVec3::new(5.0, -5.0, -75.0), DVec3::new(9.0, 10.0, -73.0))).unwrap();
        let s = e.case.guide.screws[0].object;
        // Beside the guide too: the tube overhangs its rim (x = 12 to 14).
        e.edit("Vis", |c| add_screw(c, DVec3::new(12.0, -5.0, -82.0), DVec3::new(12.0, 10.0, -82.0))).unwrap();
        let r = e.case.guide.screws[1].object;
        for k in [s, r] { e.edit("Manchon", |c| add_sleeve(c, g, k, -1.8)).unwrap(); }
        e.edit("Renfort", |c| { let n = c.guide.number(); c.guide.bars.push(Bar { n, part: g, a: DVec3::new(-10.0, -8.1, -78.0), b: DVec3::new(-4.0, -2.0, -78.0), na: -DVec3::Y, nb: -DVec3::Y, ..Default::default() }); Ok(()) }).unwrap();
        closed(&e, g);
        let o = e.case.get(g).unwrap();
        let (bone, inner) = (&e.case.guide.fits[0].bone, parts::base(o).max.y);
        // The bone's front is at y = -5: the face stays at the clearance, and nothing is nearer.
        assert!((o.mesh.max.y - inner).abs() < 1e-4, "{} {inner}", o.mesh.max.y);
        assert!(o.mesh.verts.iter().all(|p| bone.signed_distance(*p) > 0.0999));
        // The bores are open all the way, and the tubes are there.
        let open = |x: f64, z: f64, u: DVec3| o.mesh.crossings(DVec3::new(x, -5.0, z).as_vec3(), u.normalize().as_vec3()).is_empty();
        assert!(open(5.0, -75.0, DVec3::new(4.0, 15.0, 2.0)) && open(12.0, -82.0, DVec3::Y));
        assert!(o.mesh.max.x > 15.0);
        // Driven through the whole bone: nothing is left behind it.
        let v = closed(&e, g);
        e.edit("Traverser", |c| { c.guide.bars[0].b = DVec3::new(-4.0, 12.0, -78.0); Ok(()) }).unwrap();
        let o = e.case.get(g).unwrap();
        assert!((o.mesh.max.y - inner).abs() < 1e-4 && topology::pieces(&o.mesh).len() == 1 && closed(&e, g) < v + 10.0, "{} {} {v}", o.mesh.max.y, closed(&e, g));
        e.undo();
        // A wider clearance pushes them back as well.
        e.edit("Jeu", |c| reshape(c, g, |s| s.gap = 0.5)).unwrap();
        let m = &e.case.get(g).unwrap().mesh;
        assert!((m.max.y + 5.5).abs() < 1e-3, "{}", m.max.y);
        assert!(m.verts.iter().all(|p| e.case.guide.fits[0].bone.signed_distance(*p) > 0.4999));
    }

    #[test]
    fn cuts_holes_and_struts() {
        let (mut e, _, g) = guided();
        let v = closed(&e, g);
        e.edit("Trou", |c| add_fixation(c, g, DVec3::new(-6.0, -8.1, -76.0), -DVec3::Y)).unwrap();
        let d = v - closed(&e, g);
        assert!((d / (std::f64::consts::PI * 1.025f64.powi(2) * 3.0) - 1.0).abs() < 0.02, "{d}");
        e.edit("Irrigation", |c| add_irrigation(c, g, DVec3::new(-6.0, -8.1, -84.0), DVec3::new(-3.0, -5.1, -84.0))).unwrap();
        assert!(closed(&e, g) < v - d - 5.0);
        assert!(e.edit("Couper", |c| add_trim(c, g, DVec3::new(50.0, 0.0, -80.0), DVec3::new(50.0, 0.0, -90.0), DVec3::Y)).is_err());
        // A vertical line at x = 10: the small side goes, then the other one.
        e.edit("Couper", |c| add_trim(c, g, DVec3::new(10.0, 0.0, -60.0), DVec3::new(10.0, 0.0, -100.0), DVec3::Y)).unwrap();
        assert!((e.case.get(g).unwrap().mesh.max.x - 10.0).abs() < 1e-3);
        e.edit("Autre côté", |c| { let t = &mut c.guide.trims[0]; t.normal = -t.normal; Ok(()) }).unwrap();
        assert!((e.case.get(g).unwrap().mesh.min.x - 10.0).abs() < 1e-3);
        let n = e.case.guide.trims[0].n;
        e.edit("Retirer", |c| { remove(c, What::Trim, n); Ok(()) }).unwrap();
        let before = closed(&e, g);
        assert_eq!(e.edit("Renfort", |c| { c.guide.bar = 4.0; add_bar(c, g, (DVec3::new(-8.0, -8.1, -78.0), -DVec3::Y), (DVec3::new(8.0, -8.1, -78.0), -DVec3::Y)) }).unwrap(), "Renfort ajouté");
        assert!(closed(&e, g) > before + 50.0);
    }

    #[test]
    fn pins_between_a_guide_and_its_cap() {
        let (mut e, bone, g) = guided();
        let v = closed(&e, g);
        let cap = e.edit("Chape", |c| Ok(c.add("Chape", Role::Splint, topology::subdivide(&shapes::slab(DVec3::new(0.0, -10.0, -40.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(50.0, 14.0, 8.0)), 4.0, |_| true)).id)).unwrap();
        let cv = closed(&e, cap);
        e.edit("Bord", |c| set_edge(c, g, Some(false))).unwrap();
        for x in [-8.0, 8.0] {
            e.edit("Femelle", |c| { let f = pins::foot_at(c, g, DVec3::new(x, -8.0, -90.0), -DVec3::Y).unwrap(); let s = pins::draft(c, g, f)?; pins::add(c, s) }).unwrap();
        }
        let (stop, axis) = pins::stop(&e.case, &e.case.guide.sites[0]).unwrap();
        assert!((stop - DVec3::new(-8.0, -11.0, -85.0)).length() < 1e-3 && axis.z > 0.999, "{stop}");
        // The bore is open at the plane and closed 1.5 mm under its end.
        let m = &e.case.get(g).unwrap().mesh;
        let l: Vec<f32> = m.crossings(Vec3::new(-7.9, -11.23, -85.0), -Vec3::Z).iter().map(|c| c.0).collect();
        assert!(l.len() == 2 && (l[0] - 5.0).abs() < 1e-3 && (l[1] - 6.5).abs() < 1e-3, "{l:?}");
        assert_eq!(e.case.guide.sites.iter().map(|s| s.name()).collect::<Vec<_>>(), ["Pin 1", "Pin 2"]);
        for (n, x) in [(1, -12.0), (2, 12.0)] { e.edit("Bras", |c| pins::set_arm(c, n, false, cap, DVec3::new(x, -17.0, -42.0), -DVec3::Y)).unwrap(); }
        assert!(closed(&e, cap) > cv + 500.0);
        assert!((e.case.get(cap).unwrap().mesh.min.z + 85.0 + PIN_CONE_LENGTH as f32 - PIN_TIP_GAP as f32).abs() < 1e-3);
        // The male and the female leave the clearance all around.
        let (male, female) = (&e.case.get(cap).unwrap().mesh, &e.case.get(g).unwrap().mesh);
        let near = male.verts.iter().filter(|p| p.z < -85.5 && p.x < 0.0).map(|p| female.nearest(*p).distance).fold(f32::MAX, f32::min);
        assert!((near - 0.25).abs() < 0.03, "{near}");
        let plain = closed(&e, cap);
        e.edit("Renforts", |c| { c.guide.pins.braces = true; Ok(()) }).unwrap();
        assert!(closed(&e, cap) > plain + 50.0);
        let braced = closed(&e, cap);
        // Under the plane: refused. Above: a block down to the bone.
        assert!(e.edit("Appui", |c| pins::set_rest(c, bone, DVec3::new(-8.0, -5.0, -84.5))).unwrap_err().contains("trait"));
        e.edit("Appui", |c| pins::set_rest(c, bone, DVec3::new(-9.0, -5.0, -70.0))).unwrap();
        assert!(closed(&e, cap) > braced + 5.0);
        let foot = e.case.get(cap).unwrap().mesh.nearest(Vec3::new(-9.0, -5.0, -70.0));
        assert!(foot.distance < 0.02, "{}", foot.distance);
        // Slid 12 mm away from the guide: a bridge joins it.
        let bridged = |e: &Editor| parts::steps(e.case.get(g).unwrap()).iter().any(|s| s.name.ends_with("pont"));
        assert!(!bridged(&e));
        e.edit("Glisser", |c| { pins::slide(c, 1, false, stop - DVec3::Y * 12.0); Ok(()) }).unwrap();
        assert!(bridged(&e));
        assert_eq!(topology::pieces(&e.case.get(g).unwrap().mesh).len(), 1);
        // Kept through a file.
        let back = crate::file::from_bytes(&crate::file::to_bytes(&e.case, &Progress::default()).unwrap()).unwrap();
        assert_eq!(back.guide.sites, e.case.guide.sites);
        assert_eq!(back.guide.shells[0].sheet.verts, e.case.guide.shells[0].sheet.verts);
        assert!((back.get(cap).unwrap().mesh.volume() - closed(&e, cap)).abs() < 1e-9);
        for n in [1, 2] { e.edit("Retirer", |c| { pins::remove(c, n, false); Ok(()) }).unwrap(); }
        e.edit("Bord", |c| set_edge(c, g, None)).unwrap();
        assert!((closed(&e, cap) - cv).abs() < 1e-6 && (closed(&e, g) - v).abs() < 1e-6);
    }

    #[test]
    fn a_guide_goes_along_with_the_segment_and_its_pins_too() {
        let (mut e, _, g) = guided();
        e.edit("Couper", |c| genio::apply(c, &Progress::default())).unwrap();
        e.edit("Femelle", |c| { let f = pins::foot_at(c, g, DVec3::new(0.0, -8.0, -90.0), -DVec3::Y).unwrap(); let s = pins::draft(c, g, f)?; pins::add(c, s) }).unwrap();
        let seg = genio::segment(&e.case).unwrap().id;
        e.edit("Suivre", |c| { c.get_mut(seg).unwrap().movement.as_mut().unwrap().shift = [0.0, 6.0, 0.0]; movement::apply(c, seg); movement::guide_follows(c, seg, g) }).unwrap();
        let (stop, _) = pins::stop(&e.case, &e.case.guide.sites[0]).unwrap();
        assert!((stop - DVec3::new(0.0, -17.0, -85.0)).length() < 1e-3, "{stop}");
        assert_eq!(e.case.guide.problem, "");
    }

    #[test]
    fn a_painted_part_erased_densified_and_separated() {
        let (mut e, _, g) = guided();
        let v = closed(&e, g);
        let paint = |c: &mut Case, f: &dyn Fn(Vec3) -> bool| { let z = parts::base(c.get(g).unwrap()).verts.iter().map(|p| if f(*p) { 1.0 } else { 0.0 }).collect(); set_area(c, g, Zones(Arc::new(z))); };
        e.edit("Densifier", |c| { paint(c, &|p| p.y < -7.0 && p.x > 0.0); patch(c, g, Patch::Densify) }).unwrap();
        assert!((closed(&e, g) - v).abs() < 0.5 && e.case.guide.area.0.is_empty());
        assert!(shell(&e.case, g).unwrap().sculpted);
        e.edit("Effacer", |c| { paint(c, &|p| p.y < -7.0 && p.x.abs() < 5.0 && (p.z + 80.0).abs() < 5.0); patch(c, g, Patch::Erase) }).unwrap();
        closed(&e, g);
        e.edit("Séparer", |c| { paint(c, &|p| p.x > 5.0); patch(c, g, Patch::Separate) }).unwrap();
        assert!(e.case.named("Guide (partie)").is_some());
        e.undo();
        e.edit("Refaire", |c| { c.guide.cell = 0.5; remesh(c, g, &Progress::default()) }).unwrap();
        assert!((closed(&e, g) / v - 1.0).abs() < 0.03);
    }
}
