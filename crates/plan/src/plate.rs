//! The printer's virtual plate: which parts lie on it, how they are turned, the base under them. The parts are those of
//! the plan as they are now; only their place on the plate is kept. Bed coordinates: mm, origin at the plate's centre,
//! +X right, +Y back, +Z away from the plate.
use crate::case::{Case, Id, Object, Role, Shape};
use crate::params::*;
use crate::{choices, parts, record};
use kernel::glam::{DAffine3, DMat3, DQuat, DVec2, DVec3, Vec3};
use kernel::solid::{Op, solid};
use kernel::{Mesh, shapes, topology};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

choices! {
    pub enum Base { Raft = "Radeau", Pad = "Socle par pièce", Bare = "Aucune" }
}
record! {
    pub struct Plate {
        /// Profiles, by their file name (empty: the favourite one).
        pub printer: String = String::new(), pub resin: String = String::new(),
        pub supports: bool = true, pub live: bool = PRINT_LIVE_DEFAULT,
        pub density: f64 = PRINT_SUPPORT_DENSITY as f64, pub tip: f64 = PRINT_SUPPORT_TIP, pub lift: f64 = PRINT_SUPPORT_LIFT,
        pub base: Base = Base::Raft,
        pub thickness: f64 = PRINT_RAFT_THICKNESS, pub margin: f64 = PRINT_RAFT_MARGIN, pub lip: f64 = PRINT_RAFT_LIP,
        /// In the file's name: never the patient's.
        pub name: String = "CAS01".into(),
        pub parts: Vec<Part> = vec![],
    }
}
record! {
    pub struct Part {
        pub object: Id = 0,
        pub at: [f64; 2] = [0.0; 2],
        pub turn: DAffine3 = DAffine3::IDENTITY,
    }
}

/// A part ready for the plate: centred on its own box, with the side that fits the patient known.
pub struct Piece {
    pub mesh: Shape,
    /// Faces that lie on the bone, the teeth or the scan: no support there.
    pub bearing: Vec<bool>,
    /// The slab over them given to the slicer: no support starts nor ends in it.
    pub blocker: Option<Shape>,
    /// Turns the bearing side up.
    pub up: DQuat,
}

/// What was made for the patient; a raw scan is an open sheet, its model is the printable one.
pub fn printable(o: &Object) -> bool { parts::can_carry(o) && o.role != Role::Scan && !o.role.locked() && !o.mesh.is_empty() && o.made_by != "seg" }

type Kept = Vec<((u64, [u64; 12]), Arc<Piece>)>;
static KEPT: Mutex<Kept> = Mutex::new(vec![]);

/// Computed once per shape and place.
pub fn piece(case: &Case, id: Id) -> Option<Arc<Piece>> {
    let o = case.get(id)?;
    let key = (o.mesh.uid, o.pose.to_cols_array().map(f64::to_bits));
    if let Some(p) = KEPT.lock().unwrap().iter().find(|p| p.0 == key) { return Some(p.1.clone()); }
    let world = o.placed();
    let bearing = if o.made_by == TEST { (0..world.tris.len() as u32).map(|t| world.tris[t as usize].iter().all(|i| (world.verts[*i as usize].z - world.min.z).abs() < 1e-4)).collect() } else { bearing(case, id, &world) };
    let c = world.center().as_dvec3();
    let mesh = world.moved(&DAffine3::from_translation(-c));
    let mut n = DVec3::ZERO;
    for (t, _) in bearing.iter().enumerate().filter(|b| *b.1) { let [a, b, c] = mesh.tris[t].map(|i| mesh.verts[i as usize].as_dvec3()); n += (b - a).cross(c - a); }
    let up = if n.length() > 1e-9 { DQuat::from_rotation_arc(n.normalize(), DVec3::Z) } else { DQuat::IDENTITY };
    let p = Arc::new(Piece { blocker: blocker(&mesh, &bearing), mesh: mesh.into(), bearing, up });
    let mut kept = KEPT.lock().unwrap();
    if kept.len() > 24 { kept.remove(0); }
    kept.push((key, p.clone()));
    Some(p)
}

/// Faces close to what the part fits on, and looking at it: a side wall that starts on the bone is not one.
fn bearing(case: &Case, id: Id, m: &Mesh) -> Vec<bool> {
    let reach = PRINT_BEARING_DISTANCE;
    let mut near: Vec<Option<DVec3>> = vec![None; m.verts.len()];
    for s in case.objects.iter().filter(|s| s.id != id && matches!(s.role, Role::Bone | Role::Segment | Role::Teeth | Role::Scan) && !s.mesh.is_empty()) {
        let (lo, hi) = (0..8).map(|k| s.world(Vec3::new([s.mesh.min.x, s.mesh.max.x][k & 1], [s.mesh.min.y, s.mesh.max.y][k >> 1 & 1], [s.mesh.min.z, s.mesh.max.z][k >> 2]))).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
        if lo.cmpgt(m.max.as_dvec3() + reach).any() || hi.cmplt(m.min.as_dvec3() - reach).any() { continue; }
        s.mesh.bvh();
        let inv = s.pose.inverse();
        near.par_iter_mut().zip(&m.verts).filter(|(n, _)| n.is_none()).for_each(|(n, p)| {
            if let Some(h) = s.mesh.nearest_within(inv.transform_point3(p.as_dvec3()).as_vec3(), reach as f32) { *n = Some(s.pose.transform_vector3(s.mesh.face_normal(h.tri).as_dvec3())); }
        });
    }
    (0..m.tris.len() as u32).into_par_iter().map(|t| {
        let [Some(a), Some(b), Some(c)] = m.tris[t as usize].map(|i| near[i as usize]) else { return false };
        ((a + b + c) / 3.0).dot(m.face_normal(t).as_dvec3()) < -0.5
    }).collect()
}

/// The bearing faces and the small faces around them (it must go past the edges, or a support lands on the rim),
/// thickened on both sides.
fn blocker(m: &Mesh, bearing: &[bool]) -> Option<Shape> {
    if !bearing.iter().any(|b| *b) { return None; }
    let mut touched = vec![false; m.verts.len()];
    for (t, _) in bearing.iter().enumerate().filter(|b| *b.1) { for i in m.tris[t] { touched[i as usize] = true; } }
    // Only small neighbours: on a coarse mesh a neighbour is a whole wall.
    let small = |t: &[u32; 3]| (0..3).all(|k| m.verts[t[k] as usize].distance(m.verts[t[(k + 1) % 3] as usize]) <= 4.0 * PRINT_BLOCKER_HALF as f32);
    let tris: Vec<[u32; 3]> = m.tris.iter().enumerate().filter(|(i, t)| bearing[*i] || t.iter().any(|v| touched[*v as usize]) && small(t)).map(|x| *x.1).collect();
    let mut at = vec![u32::MAX; m.verts.len()];
    let mut verts = vec![];
    let tris = tris.into_iter().map(|t| t.map(|i| { if at[i as usize] == u32::MAX { at[i as usize] = verts.len() as u32; verts.push(m.verts[i as usize]); } at[i as usize] })).collect();
    Some(topology::shell(&Mesh::new(verts, tris), -PRINT_BLOCKER_HALF as f32, 2.0 * PRINT_BLOCKER_HALF as f32, 0).into())
}

pub fn tilted(up: DQuat, degrees: f64, sideways: bool, over: bool) -> DAffine3 {
    let a = degrees.to_radians();
    DAffine3::from_quat((if sideways { DQuat::from_rotation_y(a) } else { DQuat::from_rotation_x(a) } * if over { DQuat::from_rotation_x(std::f64::consts::PI) } else { DQuat::IDENTITY } * up).normalize())
}

/// Lowest and highest corner of the part once turned, from its centre.
pub fn extent(p: &Piece, turn: &DAffine3) -> (DVec3, DVec3) {
    let r: DMat3 = turn.matrix3;
    p.mesh.verts.par_iter().fold(|| (DVec3::MAX, DVec3::MIN), |(a, b), v| { let q = r * v.as_dvec3(); (a.min(q), b.max(q)) }).reduce(|| (DVec3::MAX, DVec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Where the part is shown, its lowest point `height` above the plate.
pub fn pose(p: &Part, low: DVec3, height: f64) -> DAffine3 { DAffine3::from_translation(DVec3::new(p.at[0], p.at[1], height - low.z)) * p.turn }

/// Height of a part before its supports are known.
pub fn waiting_height(p: &Plate) -> f64 { if !p.supports { 0.0 } else { p.lift + if p.base == Base::Pad { 2.0 } else { 0.0 } } }

pub fn add(case: &mut Case, ids: &[Id]) -> Result<usize, String> {
    let mut n = 0;
    for id in ids {
        if case.plate.parts.iter().any(|p| p.object == *id) { continue; }
        let o = case.need(Some(*id), "une pièce")?;
        if !printable(o) { return Err(format!("{} ne s'imprime pas : c'est l'anatomie du patient ou une empreinte brute", o.name)); }
        let p = piece(case, *id).unwrap();
        let tilt = if p.blocker.is_some() { PRINT_TILT_DEFAULT } else { 0.0 };
        case.plate.parts.push(Part { object: *id, turn: tilted(p.up, tilt, false, false), ..Default::default() });
        n += 1;
    }
    Ok(n)
}
/// Parts whose object was deleted leave the plate.
pub fn sync(case: &mut Case) { if case.plate.parts.iter().any(|p| case.get(p.object).is_none()) { let left: Vec<Id> = case.objects.iter().map(|o| o.id).collect(); case.plate.parts.retain(|p| left.contains(&p.object)); } }

pub fn part_mut(case: &mut Case, id: Id) -> Result<&mut Part, String> { case.plate.parts.iter_mut().find(|p| p.object == id).ok_or("Choisissez une pièce du plateau".into()) }

pub fn tilt(case: &mut Case, id: Id, degrees: f64, sideways: bool, over: bool) -> Result<(), String> {
    let up = piece(case, id).ok_or("Choisissez une pièce du plateau")?.up;
    part_mut(case, id)?.turn = tilted(up, degrees, sideways, over);
    Ok(())
}

/// Side by side in rows, centred. `boxes`: what each part's supports occupy, from its place on the plate.
pub fn arrange(case: &mut Case, boxes: &HashMap<Id, (DVec2, DVec2)>, width: f64) {
    let gap = PRINT_PART_GAP + if case.plate.supports && case.plate.base == Base::Raft { case.plate.margin } else { 0.0 };
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0f64);
    let mut placed = vec![];
    for (k, p) in case.plate.parts.iter().enumerate() {
        let Some(q) = piece(case, p.object) else { continue };
        let (a, b) = extent(&q, &p.turn);
        let (mut a, mut b) = (a.truncate(), b.truncate());
        if let Some(s) = boxes.get(&p.object) { a = a.min(s.0); b = b.max(s.1); }
        let s = b - a;
        if x > 0.0 && x + s.x > width - 2.0 * gap { (x, y, row) = (0.0, y + row + gap, 0.0); }
        placed.push((k, DVec2::new(x, y) - a, DVec2::new(x, y), DVec2::new(x, y) + s));
        x += s.x + gap;
        row = row.max(s.y);
    }
    let (lo, hi) = placed.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(p.2), b.max(p.3)));
    for (k, at, _, _) in placed { case.plate.parts[k].at = (at - (lo + hi) / 2.0).to_array(); }
}

// --- Raft

/// Convex outline, counter-clockwise.
pub fn hull(mut p: Vec<DVec2>) -> Vec<DVec2> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    if p.len() < 3 { return p; }
    let mut out: Vec<DVec2> = vec![];
    for half in 0..2 {
        let start = out.len();
        let it: Box<dyn Iterator<Item = &DVec2>> = if half == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for q in it {
            while out.len() >= start + 2 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(*q - out[out.len() - 1]) <= 1e-9 { out.pop(); }
            out.push(*q);
        }
        out.pop();
    }
    out
}

pub fn outline(points: Vec<DVec2>, margin: f64) -> Vec<DVec2> {
    let h = hull(points);
    if margin <= 0.0 { return h; }
    hull(h.iter().flat_map(|p| (0..12).map(move |k| *p + DVec2::from_angle(k as f64 * std::f64::consts::TAU / 12.0) * margin)).collect())
}

/// One rigid plate under everything; its top goes past its foot by the lip, so that a scraper slides under it.
pub fn raft(foot: &[DVec2], thickness: f64, lip: f64) -> Option<Mesh> {
    let n = foot.len();
    if n < 3 { return None; }
    let normal = |i: usize| { let e = foot[(i + 1) % n] - foot[i]; DVec2::new(e.y, -e.x).normalize_or_zero() };
    let top: Vec<DVec3> = (0..n).map(|i| { let (a, b) = (normal((i + n - 1) % n), normal(i)); (foot[i] + (a + b) / (a + b).dot(b).max(0.3) * lip).extend(thickness) }).collect();
    Some(shapes::prism(&top, &foot.iter().map(|p| p.extend(0.0)).collect::<Vec<_>>()))
}

// --- Test piece

pub const TEST: &str = "print_test";

/// One small print that answers for the first one: which way round (corner cut and a raised R), the scale (30 × 20 mm,
/// steps of 1, 1.5, 2 and 2.5 mm), the drill sleeve's bore, the fixation screw's hole, and supports kept off a bearing side.
pub fn test_piece() -> Result<Mesh, String> {
    let [w, d, t] = PRINT_TEST_PLATE;
    let cut = 6.0;
    let flat = [(0.0, 0.0), (w, 0.0), (w, d - cut), (w - cut, d), (0.0, d)];
    let at = |z: f64| flat.map(|(x, y)| DVec3::new(x, y, z)).to_vec();
    let id = DAffine3::IDENTITY;
    let mut s = solid(&shapes::prism(&at(t), &at(0.0)), &id)?;
    let rod = |x: f64, y: f64, d: f64, a: f64, b: f64| solid(&shapes::cone(DVec3::new(x, y, a), DVec3::new(x, y, b), d / 2.0, d / 2.0, 48), &id);
    let high = t + SLEEVE_TUBE_LENGTH;
    s = s.apply(Op::Union, &rod(8.0, 12.0, SLEEVE_TUBE_DIAMETER, t - 0.2, high)?)?;
    for (k, h) in [1.0, 1.5, 2.0].into_iter().enumerate() {
        let x = w - 12.0 + 4.0 * k as f64 + 2.0;
        s = s.apply(Op::Difference, &solid(&shapes::slab(DVec3::new(x, 2.99, h + t / 2.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(4.0, 6.0, t)), &id)?)?;
    }
    s = s.apply(Op::Difference, &rod(8.0, 12.0, SLEEVE_OUTER_DIAMETER + SLEEVE_FIT_CLEARANCE, -1.0, high + 1.0)?)?;
    s = s.apply(Op::Difference, &rod(8.0, 4.0, FIXATION_HOLE_DIAMETER, -1.0, t + 1.0)?)?;
    s = s.apply(Op::Union, &solid(&crate::text::raised("R", 9.0, DVec3::new(14.0, 8.5, t - 0.05), 0.8), &id)?)?;
    Ok(s.finish()?.mesh)
}
pub fn add_test(case: &mut Case) -> Result<Id, String> {
    let id = match case.made_by(TEST) { Some(o) => o.id, None => { let m = test_piece()?; let o = case.add("Pièce test", Role::Guide, m); o.made_by = TEST.into(); o.visible = false; o.id } };
    add(case, &[id])?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_piece_lies_bearing_side_up() {
        let mut c = Case::default();
        let id = add_test(&mut c).unwrap();
        let m = &c.get(id).unwrap().mesh;
        assert!(kernel::repair::open_edges(&m.tris).is_empty());
        assert!((m.max - m.min).distance(Vec3::new(30.0, 20.0, (2.5 + SLEEVE_TUBE_LENGTH) as f32)) < 1e-3, "{:?}", m.max - m.min);
        let p = piece(&c, id).unwrap();
        let area: f64 = p.bearing.iter().enumerate().filter(|b| *b.1).map(|(t, _)| { let [a, b, c] = p.mesh.tris[t].map(|i| p.mesh.verts[i as usize].as_dvec3()); (b - a).cross(c - a).length() / 2.0 }).sum();
        let holes = [SLEEVE_OUTER_DIAMETER + SLEEVE_FIT_CLEARANCE, FIXATION_HOLE_DIAMETER].iter().map(|d| std::f64::consts::PI * d * d / 4.0).sum::<f64>();
        assert!((area - (600.0 - 18.0 - holes)).abs() < 0.1, "{area}");
        // Up, then tilted 30° forward.
        let n = c.plate.parts[0].turn.transform_vector3(-DVec3::Z);
        assert!((n.z - 30f64.to_radians().cos()).abs() < 1e-9);
        let b = p.blocker.as_ref().unwrap();
        assert!(kernel::repair::open_edges(&b.tris).is_empty() && (b.max.z - b.min.z) > 0.59);
        let (lo, _) = extent(&p, &c.plate.parts[0].turn);
        let at = pose(&c.plate.parts[0], lo, 5.0);
        let low = p.mesh.verts.iter().map(|v| at.transform_point3(v.as_dvec3()).z).fold(f64::MAX, f64::min);
        assert!((low - 5.0).abs() < 1e-6);
        c.remove(id);
        sync(&mut c);
        assert!(c.plate.parts.is_empty());
    }

    #[test]
    fn a_guide_bears_on_the_bone_only() {
        let mut c = Case::default();
        let slab = |z: f64, h: f64, more: f64| topology::subdivide(&shapes::slab(DVec3::new(0.0, 0.0, z), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(20.0 + more, 10.0 + more, h)), 1.0, |_| true);
        c.add("Mandibule", Role::Bone, slab(-5.0, 10.0, 6.0));
        let id = c.add("Guide", Role::Guide, slab(1.6, 3.0, 0.0)).id; // its underside 0.1 mm above the bone
        add(&mut c, &[id]).unwrap();
        let p = piece(&c, id).unwrap();
        for (t, b) in p.bearing.iter().enumerate() { assert_eq!(*b, p.mesh.face_normal(t as u32).z < -0.9, "{t}"); }
        assert!((p.up * -DVec3::Z).z > 0.999);
        assert!(add(&mut c, &[1]).unwrap_err().contains("anatomie"));
    }

    #[test]
    fn two_parts_and_their_raft() {
        let mut c = Case::default();
        let ids: Vec<Id> = (0..2).map(|k| c.add(&format!("Pièce {k}"), Role::Model, shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(100.0, 20.0, 5.0))).id).collect();
        add(&mut c, &ids).unwrap();
        arrange(&mut c, &HashMap::new(), 153.36);
        // One row each, 3 + 2 mm apart, centred.
        assert_eq!(c.plate.parts.iter().map(|p| p.at.map(|x| (x * 1e6).round() / 1e6)).collect::<Vec<_>>(), [[0.0, -12.5], [0.0, 12.5]]);
        let foot = outline(vec![DVec2::new(-50.0, -10.0), DVec2::new(50.0, -10.0), DVec2::new(50.0, 10.0), DVec2::new(-50.0, 10.0), DVec2::ZERO], 2.0);
        let r = raft(&foot, 1.2, 1.0).unwrap();
        assert!(kernel::repair::open_edges(&r.tris).is_empty() && r.volume() > 104.0 * 24.0 * 1.2 - 20.0);
        assert!((r.max.x - 53.0).abs() < 1e-3 && (r.min.y + 13.0).abs() < 1e-3, "{:?} {:?}", r.min, r.max);
    }
}
