//! Orthognathic osteotomies. Le Fort I: a line clicked from the front, pushed back to the pterygomaxillary junctions,
//! then straight down. BSSO: a vertical buccal cut that stops beside the teeth or at the nerve, then a curve back to
//! the lingual cortex. Separating cuts a copy; the bone itself is only hidden.
use crate::case::{Case, Id, Object, Role};
use crate::movement::{self, Movement, Preset};
use crate::{choices, landmarks, params, record};
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress};
use rayon::prelude::*;

choices! { pub enum Kind { Lefort = "Le Fort I", BssoR = "BSSO droite", BssoL = "BSSO gauche" } }
choices! { pub enum Stop { Teeth = "Dents", Nerve = "Nerf" } }
impl Kind {
    pub fn split(self) -> bool { self != Kind::Lefort }
}

record! {
    pub struct Cut {
        pub kind: Kind = Kind::Lefort,
        pub source: Id = 0,
        /// BSSO: the two blue points of the buccal cut.
        pub vertical: Vec<DVec3> = vec![],
        /// The Le Fort's line, or the BSSO's orange curve.
        pub points: Vec<DVec3> = vec![],
        /// Where the saw goes: the view's direction when it was drawn.
        pub direction: DVec3 = DVec3::Y,
        /// Le Fort's posterior stops, right and left.
        pub stops: [Option<DVec3>; 2] = [None, None],
    }
}
record! {
    pub struct Ortho {
        pub maxilla: Option<Id> = None,
        pub mandible: Option<Id> = None,
        pub cuts: Vec<Cut> = vec![],
        pub cuts_visible: bool = true,
        pub stop: Stop = Stop::Teeth,
        pub teeth_distance: f64 = params::ORTHO_BSSO_TEETH_DISTANCE,
        /// The mandible follows the Le Fort in the validated occlusion.
        pub in_occlusion: bool = false,
        pub show_plane: bool = true,
        /// Opening about the condylar axis, degrees.
        pub opening: f64 = 0.0,
        pub axis: Option<[DVec3; 2]> = None,
        pub show_axis: bool = true,
    }
}

pub fn is_upper(name: &str) -> bool { let n = name.to_lowercase(); ["haut", "upper", "maxill", "sup"].iter().any(|w| n.contains(w)) }
/// « Base du crâne » is not « bas ».
pub fn is_lower(name: &str) -> bool { let n = name.to_lowercase().replace("base", ""); ["bas", "lower", "mandib", "inf"].iter().any(|w| n.contains(w)) }

/// The bone a cut goes through: the one chosen, else the usual names of the segmentation.
pub fn bone(case: &Case, upper: bool) -> Option<&Object> {
    case.at(if upper { case.ortho.maxilla } else { case.ortho.mandible }).or_else(|| {
        let names: &[&str] = if upper { &["maxil", "crâne", "crane", "skull"] } else { &["mandib"] };
        // In that order: beside a « Maxillaire », « Base du crâne » is the skull without it.
        names.iter().find_map(|n| case.of_role(Role::Bone).find(|o| o.of.is_none() && o.name.to_lowercase().contains(n)))
    })
}
pub fn bone_for(case: &Case, kind: Kind) -> Option<&Object> { bone(case, kind == Kind::Lefort) }
pub fn cut(case: &Case, kind: Kind) -> Option<&Cut> { case.ortho.cuts.iter().find(|c| c.kind == kind) }

/// Start a cut again from nothing; the Le Fort keeps its stops, or takes the PTM landmarks.
pub fn begin(case: &mut Case, kind: Kind, direction: DVec3) -> Result<(), String> {
    let source = bone_for(case, kind).ok_or("Choisissez d'abord l'os à couper")?.id;
    let old = cut(case, kind).map_or([None, None], |c| c.stops);
    let stops = [case.mark("PTM_R").or(old[0]), case.mark("PTM_L").or(old[1])];
    case.ortho.cuts.retain(|c| c.kind != kind);
    case.ortho.cuts.push(Cut { kind, source, direction: direction.normalize(), stops: if kind == Kind::Lefort { stops } else { [None, None] }, ..Default::default() });
    case.ortho.cuts_visible = true;
    Ok(())
}

/// A click on the bone: next point of the cut.
pub fn click(case: &mut Case, kind: Kind, at: DVec3, view: DVec3) -> Result<(), String> {
    let c = case.ortho.cuts.iter_mut().find(|c| c.kind == kind).ok_or("Tracez d'abord ce trait")?;
    if kind.split() && c.vertical.len() < 2 {
        c.vertical.push(at);
        if c.vertical.len() == 2 { c.direction = view.normalize(); }
    } else { c.points.push(at); }
    Ok(())
}
pub fn unclick(case: &mut Case, kind: Kind) { if let Some(c) = case.ortho.cuts.iter_mut().find(|c| c.kind == kind) && c.points.pop().is_none() { c.vertical.pop(); } }

// --- Lines

/// Smooth curve through the points (Catmull-Rom), ends included.
pub fn smooth_line(p: &[DVec3], steps: usize) -> Vec<DVec3> {
    if p.len() < 3 { return (0..=steps).map(|k| p[0].lerp(p[p.len() - 1], k as f64 / steps as f64)).collect(); }
    let mut e = vec![2.0 * p[0] - p[1]];
    e.extend_from_slice(p);
    e.push(2.0 * p[p.len() - 1] - p[p.len() - 2]);
    let mut out = vec![];
    for w in e.windows(4) {
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            out.push(0.5 * (2.0 * w[1] + (w[2] - w[0]) * t + (2.0 * w[0] - 5.0 * w[1] + 4.0 * w[2] - w[3]) * t * t + (3.0 * w[1] - w[0] - 3.0 * w[2] + w[3]) * t * t * t));
        }
    }
    out.push(p[p.len() - 1]);
    out
}

/// How a BSSO's buccal cut stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stopped { Teeth, TooClose, Nerve, Default }
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Front to back (Le Fort) or upper and lower edges (BSSO); each row has the same number of points.
    pub rows: Vec<Vec<DVec3>>,
    pub depth: f64,
    pub stopped: Stopped,
    /// mm from the whole path to the nearest lower tooth, seen from above.
    pub teeth_gap: Option<f64>,
}

pub fn sheet(case: &Case, c: &Cut) -> Option<Sheet> { if c.kind.split() { split_sheet(case, c) } else { lefort_sheet(case, c) } }

fn lefort_sheet(case: &Case, c: &Cut) -> Option<Sheet> {
    let (right, left) = (c.stops[0]?, c.stops[1]?);
    if c.points.len() < 2 { return None; }
    let across = (left - right).normalize_or_zero();
    let back = (c.direction - across * c.direction.dot(across)).normalize_or_zero();
    let mut normal = across.cross(back);
    if normal.dot(case.axes()[2]) < 0.0 { normal = -normal; }
    let line = smooth_line(&c.points, params::ORTHO_SMOOTH_STEPS);
    let uvh: Vec<[f64; 3]> = line.iter().map(|p| [p.dot(across), p.dot(back), p.dot(normal)]).collect();
    let (lo, hi) = (uvh.iter().map(|p| p[0]).fold(f64::MAX, f64::min), uvh.iter().map(|p| p[0]).fold(f64::MIN, f64::max));
    let (reach, step) = (params::ORTHO_END_EXTENSION_LEFORT, params::ORTHO_LEFORT_SPACING);
    let n = (((hi - lo + 2.0 * reach) / step).ceil() as usize + 1).max(2);
    let columns: Vec<f64> = (0..n).map(|k| lo - reach + (hi - lo + 2.0 * reach) * k as f64 / (n - 1) as f64).collect();
    let (ur, vr, ul, vl) = (right.dot(across), right.dot(back), left.dot(across), left.dot(back));
    let slope = (vl - vr) / if (ul - ur).abs() > 1e-9 { ul - ur } else { 1e-9 };
    let start = uvh.iter().map(|p| p[1]).fold(f64::MAX, f64::min) - params::ORTHO_MARGIN;
    let depth: Vec<f64> = columns.iter().map(|u| (vr + (u - ur) * slope - start).max(step)).collect();
    let rows_n = ((depth.iter().copied().fold(0.0, f64::max) / step).ceil() as usize + 1).max(2);
    let mut rows: Vec<Vec<DVec3>> = (0..rows_n).map(|r| columns.iter().zip(&depth).map(|(u, d)| {
        let v = start + d * r as f64 / (rows_n - 1) as f64;
        let (mut sum, mut weight) = (0.0, 0.0);
        for p in &uvh { let w = 1.0 / ((u - p[0]).powi(2) + (v - p[1]).powi(2)).max(1e-6); sum += w * p[2]; weight += w; }
        across * *u + back * v + normal * (sum / weight)
    }).collect()).collect();
    rows.push(rows[rows_n - 1].iter().map(|p| *p - normal * params::ORTHO_PTM_DROP).collect());
    Some(Sheet { rows, depth: 0.0, stopped: Stopped::Default, teeth_gap: None })
}

/// Vertices of an object where the bone is cut: before any planned movement, on (down, into, along) axes from `o`.
fn seen(case: &Case, obj: &Object, o: DVec3, f: [DVec3; 3]) -> Vec<DVec3> {
    let pose = movement::preop(case, obj);
    obj.mesh.verts.par_iter().map(|v| { let p = pose.transform_point3(v.as_dvec3()) - o; DVec3::new(p.dot(f[0]), p.dot(f[1]), p.dot(f[2])) }).collect()
}

fn split_sheet(case: &Case, c: &Cut) -> Option<Sheet> {
    if c.vertical.len() < 2 { return None; }
    let (top, bottom) = (c.vertical[0], c.vertical[1]);
    let down = (bottom - top).normalize_or_zero();
    let into = (c.direction - down * c.direction.dot(down)).try_normalize()?;
    let along = down.cross(into);
    let axes = [down, into, along];
    let height = bottom.distance(top);
    // The nerve canal: centre of the first canal met going in.
    let mut depths: Vec<f64> = case.of_role(Role::Nerve).flat_map(|o| seen(case, o, top, axes))
        .filter(|q| q.z.abs() < params::ORTHO_BSSO_NERVE_BAND && q.y > 0.0 && q.x > -10.0 && q.x < height + 10.0).map(|q| q.y).collect();
    depths.sort_by(f64::total_cmp);
    let nerve = depths.first().map(|f| { let l: Vec<f64> = depths.iter().copied().take_while(|d| *d < f + params::ORTHO_BSSO_CANAL).collect(); l.iter().sum::<f64>() / l.len() as f64 });
    // The lower teeth: where the plane first meets one, and their outline from above.
    let margin = params::ORTHO_BSSO_TEETH_HEIGHT;
    let level = |h: f64| h > -margin && h < height + margin;
    let (mut tooth, mut outline) = (f64::MAX, vec![]);
    for o in case.of_role(Role::Teeth).filter(|o| !is_upper(&o.name)) {
        let q = seen(case, o, top, axes);
        outline.extend(q.iter().filter(|q| level(q.x)).copied());
        for t in &o.mesh.tris {
            for k in 0..3 {
                let (a, b) = (q[t[k] as usize], q[t[(k + 1) % 3] as usize]);
                if (a.z < 0.0) != (b.z < 0.0) {
                    let p = a.lerp(b, a.z / (a.z - b.z));
                    if level(p.x) && p.y > -params::ORTHO_BSSO_OUTSIDE { tooth = tooth.min(p.y); }
                }
            }
        }
    }
    let beside = tooth - case.ortho.teeth_distance;
    let (depth, stopped) = if case.ortho.stop == Stop::Teeth && tooth < f64::MAX && nerve.is_none_or(|n| beside < n) {
        if beside < params::ORTHO_BSSO_MIN_DEPTH { (params::ORTHO_BSSO_MIN_DEPTH, Stopped::TooClose) } else { (beside, Stopped::Teeth) }
    } else { nerve.map_or((params::ORTHO_BSSO_DEFAULT_DEPTH, Stopped::Default), |n| (n, Stopped::Nerve)) };

    let corner = top + into * depth;
    let outside = top - into * params::ORTHO_BSSO_OUTSIDE;
    let n = (((params::ORTHO_BSSO_OUTSIDE + depth) / params::ORTHO_BSSO_SPACING).ceil() as usize + 1).max(2);
    let mut path: Vec<DVec3> = (0..n).map(|k| outside.lerp(corner, k as f64 / (n - 1) as f64)).collect();
    if !c.points.is_empty() {
        let mut flat = vec![corner];
        flat.extend(c.points.iter().map(|q| *q - down * (*q - top).dot(down)));
        let curve = smooth_line(&flat, params::ORTHO_SMOOTH_STEPS * 2);
        path.extend_from_slice(&curve[1..]);
        let e = curve.len();
        path.push(curve[e - 1] + (curve[e - 1] - curve[e - 2]).normalize_or_zero() * params::ORTHO_BSSO_EXIT);
    }
    let gap = path.windows(2).map(|w| {
        let (a, b) = ((w[0] - top).reject_from_normalized(down), (w[1] - top).reject_from_normalized(down));
        let (a, b) = ([a.dot(into), a.dot(along)], [b.dot(into), b.dot(along)]);
        let d = [b[0] - a[0], b[1] - a[1]];
        outline.par_iter().map(|q| {
            let r = [q.y - a[0], q.z - a[1]];
            let t = ((r[0] * d[0] + r[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
            (r[0] - t * d[0]).hypot(r[1] - t * d[1])
        }).reduce(|| f64::MAX, f64::min)
    }).fold(f64::MAX, f64::min);
    // The bone's height around each point of the path.
    let bone = case.get(c.source)?;
    let pose = bone.pose;
    let q: Vec<DVec3> = bone.mesh.verts.par_iter().step_by(2).map(|v| { let p = pose.transform_point3(v.as_dvec3()) - top; DVec3::new(p.dot(down), p.dot(into), p.dot(along)) }).collect();
    let spans: Vec<Option<(f64, f64)>> = path.par_iter().map(|p| {
        let (x, y) = ((*p - top).dot(into), (*p - top).dot(along));
        q.iter().filter(|q| (q.y - x).powi(2) + (q.z - y).powi(2) < params::ORTHO_BSSO_HEIGHT_RADIUS.powi(2)).fold(None, |s: Option<(f64, f64)>, q| Some(s.map_or((q.x, q.x), |s| (s.0.min(q.x), s.1.max(q.x)))))
    }).collect();
    let near = |k: usize| spans.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i.abs_diff(k), s))).min_by_key(|x| x.0).map_or((-10.0, height + 10.0), |x| x.1);
    let full: Vec<(f64, f64)> = (0..path.len()).map(near).collect();
    let m = params::ORTHO_BSSO_HEIGHT_MARGIN;
    let around = |k: usize| full[k.saturating_sub(2)..(k + 3).min(full.len())].iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    let rows = [0, 1].map(|low| path.iter().enumerate().map(|(k, p)| { let (a, b) = around(k); *p + down * if low == 0 { (a - m).min(-m) } else { (b + m).max(height + m) } }).collect()).to_vec();
    Some(Sheet { rows, depth, stopped, teeth_gap: (!outline.is_empty()).then_some(gap) })
}

/// The cutting surface as a mesh, to be drawn.
pub fn surface(s: &Sheet) -> Mesh {
    let k = s.rows[0].len() as u32;
    let mut t = vec![];
    for r in 0..s.rows.len() as u32 - 1 { for i in 0..k - 1 { let a = r * k + i; t.extend([[a, a + 1, a + k + 1], [a, a + k + 1, a + k]]); } }
    Mesh::new(s.rows.iter().flatten().map(|p| p.as_vec3()).collect(), t)
}

/// Thickened to the saw's kerf: a closed slab.
pub fn slab(m: &Mesh, thickness: f64) -> Mesh {
    let n = m.verts.len() as u32;
    let half = (thickness / 2.0) as f32;
    let normals = m.normals();
    let verts: Vec<Vec3> = m.verts.iter().zip(normals).map(|(p, n)| *p + *n * half).chain(m.verts.iter().zip(normals).map(|(p, n)| *p - *n * half)).collect();
    let mut t = m.tris.clone();
    t.extend(m.tris.iter().map(|t| [t[0] + n, t[2] + n, t[1] + n]));
    for (a, b) in kernel::repair::open_edges(&m.tris) { t.extend([[b, a, a + n], [b, a + n, b + n]]); }
    let s = Mesh::new(verts, t);
    if s.volume() < 0.0 { Mesh::new(s.verts, s.tris.iter().map(|t| [t[0], t[2], t[1]]).collect()) } else { s }
}

// --- Separation

fn mass(m: &Mesh) -> (f64, DVec3) {
    let o = m.center().as_dvec3();
    let (v, c) = m.tris.par_iter().map(|t| { let [a, b, c] = t.map(|i| m.verts[i as usize].as_dvec3() - o); let v = a.dot(b.cross(c)) / 6.0; (v, (a + b + c) / 4.0 * v) }).reduce(|| (0.0, DVec3::ZERO), |a, b| (a.0 + b.0, a.1 + b.1));
    (v, if v.abs() > 1e-9 { o + c / v } else { o })
}

fn maker(source: Id) -> String { format!("Ostéotomie {source}") }
pub fn pieces(case: &Case, source: Id) -> Vec<&Object> { let by = maker(source); case.objects.iter().filter(|o| o.made_by == by).collect() }

pub fn rejoin(case: &mut Case, source: Id) {
    if movement::segment(case, Preset::Lefort).is_some_and(|o| o.of == Some(source)) { crate::segments::remove_bony(case); }
    case.remove_made(&maker(source));
    if let Some(o) = case.get_mut(source) { o.visible = true; }
    case.ortho.cuts_visible = true;
}

/// Teeth whose roots sit in the segment, and the scans registered on them.
pub fn default_followers(case: &Case, seg: &Object) -> Vec<Id> {
    let to = seg.pose.inverse();
    let taken = |o: &Object| o.movement.is_some() || case.objects.iter().any(|s| s.movement.as_ref().is_some_and(|m| m.followers.iter().any(|f| f.0 == o.id)));
    let teeth: Vec<Id> = case.of_role(Role::Teeth).filter(|o| !taken(o)).filter(|o| {
        let v = &o.mesh.verts;
        let some: Vec<Vec3> = v.iter().step_by((v.len() / 2000).max(1)).map(|p| to.transform_point3(o.world(*p)).as_vec3()).collect();
        some.par_iter().filter(|p| seg.mesh.nearest_within(**p, params::LEFORT_TEETH_REACH as f32).is_some()).count() as f64 >= params::LEFORT_TEETH_SHARE * some.len() as f64
    }).map(|o| o.id).collect();
    let scans = case.of_role(Role::Scan).filter(|o| !taken(o) && o.of.is_some_and(|t| teeth.contains(&t))).map(|o| o.id).collect::<Vec<_>>();
    teeth.into_iter().chain(scans).collect()
}

pub fn separate(case: &mut Case, upper: bool, p: &Progress) -> Result<String, String> {
    let source = bone(case, upper).ok_or("Choisissez l'os")?.clone();
    let cuts: Vec<Cut> = case.ortho.cuts.iter().filter(|c| c.source == source.id).cloned().collect();
    if cuts.iter().any(|c| c.kind == Kind::Lefort && c.stops.contains(&None)) { return Err("Placez d'abord les deux stops ptérygo-maxillaires (droit et gauche)".into()); }
    p.say("Préparation des traits");
    let sheets: Vec<Mesh> = cuts.iter().filter_map(|c| sheet(case, c)).map(|s| slab(&surface(&s), params::ORTHO_KERF)).collect();
    if sheets.is_empty() { return Err("Tracez d'abord un trait sur cet os".into()); }
    let before: Vec<Movement> = pieces(case, source.id).iter().filter_map(|o| o.movement.clone()).collect();
    rejoin(case, source.id);
    p.set(0.2);
    p.say("Coupe de l'os");
    let slabs = Mesh::joined(&sheets);
    let tools: Vec<_> = sheets.iter().map(|s| solid::solid(s, &DAffine3::IDENTITY)).collect::<Result<_, _>>()?;
    let bone = solid::solid(&source.mesh, &source.pose)?.apply(Op::Difference, &solid::Solid::union_all(&tools))?.finish()?;
    p.check()?;
    p.set(0.6);
    p.say("Tri des morceaux");
    let parts: Vec<(Mesh, f64, DVec3, bool)> = kernel::topology::pieces(&bone.mesh).into_par_iter().map(|m| {
        let (v, c) = mass(&m);
        let touched = m.verts.par_iter().any(|p| p.cmpge(slabs.min - 1.0).all() && p.cmple(slabs.max + 1.0).all() && slabs.nearest_within(*p, (params::ORTHO_KERF + 0.3) as f32).is_some());
        (m, v, c, touched)
    }).collect();
    let mut big: Vec<usize> = (0..parts.len()).filter(|i| parts[*i].3 && parts[*i].1 >= params::ORTHO_MIN_PIECE).collect();
    if big.is_empty() { big = (0..parts.len()).max_by(|a, b| parts[*a].1.total_cmp(&parts[*b].1)).into_iter().collect(); }
    let [left, _, up] = case.axes();
    let lefort = cuts.iter().any(|c| c.kind == Kind::Lefort);
    let total: f64 = big.iter().map(|i| parts[*i].1).sum();
    let centre = big.iter().map(|i| parts[*i].2 * parts[*i].1).sum::<DVec3>() / total;
    let key = |i: &usize| if lefort { parts[*i].2.dot(up) } else { (parts[*i].2 - centre).dot(left).abs() };
    let distal = *big.iter().min_by(|a, b| key(a).total_cmp(&key(b))).ok_or("La coupe n'a rien donné")?;
    // Chips and other bones join the nearest fixed piece (a small chip of the cut may stay with the distal one).
    let mut groups: Vec<Vec<usize>> = big.iter().map(|i| vec![*i]).collect();
    for i in (0..parts.len()).filter(|i| !big.contains(i)) {
        let near = |k: &usize| parts[*k].2.distance(parts[i].2);
        let fixed = big.iter().copied().filter(|k| *k != distal).min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(distal);
        let to = if parts[i].3 && parts[i].1 < params::ORTHO_MIN_PIECE && near(&distal) < near(&fixed) { distal } else { fixed };
        groups[big.iter().position(|k| *k == to).unwrap()].push(i);
    }
    let expected = if lefort { 2 } else { 1 + cuts.iter().filter(|c| c.kind.split()).count() };
    let (mut names, mut sides) = (vec![], [0, 0]);
    groups.sort_by_key(|g| g[0] != distal); // the distal one first
    for g in groups {
        let mesh = if g.len() == 1 { Mesh::new(parts[g[0]].0.verts.clone(), parts[g[0]].0.tris.clone()) } else { Mesh::joined(g.iter().map(|i| &parts[*i].0)) };
        let is_distal = g[0] == distal;
        let on_left = (parts[g[0]].2 - parts[distal].2).dot(left) > 0.0;
        if !is_distal && !lefort { sides[on_left as usize] += 1; }
        let (name, role, preset) = match (is_distal, lefort) {
            (true, true) => (format!("{} distal (Le Fort I)", source.name), Role::Segment, Some(Preset::Lefort)),
            (true, false) => (format!("{} distale", source.name), Role::Segment, Some(Preset::Bsso)),
            (false, true) => (format!("{} proximal", source.name), Role::Bone, None),
            (false, false) => (format!("{} proximal {}", source.name, if on_left { "gauche" } else { "droit" }), Role::Bone, Some(if on_left { Preset::ProxL } else { Preset::ProxR })),
        };
        let o = case.add(&name, role, mesh);
        (o.made_by, o.of) = (maker(source.id), Some(source.id));
        let id = o.id;
        names.push(o.name.clone());
        if let Some(k) = preset {
            let old = before.iter().find(|m| m.preset == k).cloned();
            let follow = if is_distal { default_followers(case, case.get(id).unwrap()) } else { vec![] };
            // Followers were released: they are at their pre-op place again.
            let old = old.map(|m| Movement { followers: follow.iter().filter_map(|f| Some((*f, case.get(*f)?.pose))).collect(), ..m });
            movement::start(case, id, k, old, &follow);
        }
    }
    case.get_mut(source.id).unwrap().visible = false;
    case.ortho.cuts_visible = false;
    // As many pieces as cuts is not enough: one side can give two and the other none.
    let missed = cuts.iter().any(|c| c.kind.split() && sides[(c.kind == Kind::BssoL) as usize] == 0);
    if names.len() < expected || missed {
        let how = if lefort { "prolongez le trait au-delà de l'os ou vérifiez les stops ptérygo-maxillaires" } else { "prolongez la courbe orange jusqu'à sortir par le cortex lingual" };
        let which = match (missed, sides) { (true, [0, _]) if sides[1] > 0 => " à droite", (true, [_, 0]) if sides[0] > 0 => " à gauche", _ => "" };
        return Ok(format!("⚠ Coupe incomplète{which} : {} morceau(x), {expected} attendus ; {how}", names.len()));
    }
    if names.len() > expected { return Ok(format!("⚠ {} morceaux au lieu de {expected} : un trait coupe l'os deux fois ({})", names.len(), names.join(", "))); }
    Ok(format!("{} segments : {}", names.len(), names.join(", ")))
}

/// Middle of the upper incisors and both premolar cusps.
pub const OCCLUSAL: [&str; 3] = ["UI", "CUSP_R", "CUSP_L"];
/// (sagittal, cant) in degrees against Frankfort. + = goes down to the front; + = left side higher.
pub fn plane_angles(axes: &kernel::glam::DMat3, [incisor, right, left]: [DVec3; 3]) -> [f64; 2] {
    let a = crate::frame::clinical(axes, incisor - (right + left) / 2.0);
    let b = crate::frame::clinical(axes, left - right);
    [(-a[2]).atan2(a[1]).to_degrees(), b[2].atan2(b[0]).to_degrees()]
}
/// The occlusal plane where the Le Fort takes it.
pub fn occlusal(case: &Case) -> Option<[DVec3; 3]> {
    let w = movement::segment(case, Preset::Lefort).map_or(DAffine3::IDENTITY, movement::current);
    let [a, b, c] = OCCLUSAL.map(|k| case.mark(k).map(|p| w.transform_point3(p)));
    Some([a?, b?, c?])
}

pub fn missing_marks(case: &Case, ids: &[&str]) -> Vec<String> { ids.iter().filter(|k| case.mark(k).is_none()).map(|k| landmarks::name(k).to_string()).collect() }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kernel::shapes::slab as block;

    /// Real surfaces have vertices everywhere.
    pub fn fine(m: Mesh) -> Mesh { kernel::topology::subdivide(&m, 1.5, |_| true) }

    /// Two blocks: maxilla above z = -40 .. 20, mandible as a flat U with rami.
    pub fn ortho_case() -> Case {
        let mut c = crate::genio::tests::chin_case();
        c.objects.clear();
        let xyz = [DVec3::X, DVec3::Y, DVec3::Z];
        c.add("Maxillaire", Role::Bone, block(DVec3::new(0.0, 40.0, -20.0), xyz, DVec3::new(60.0, 80.0, 60.0)));
        let bar = |x: f64| solid::solid(&block(DVec3::new(x, 45.0, -80.0), xyz, DVec3::new(12.0, 100.0, 25.0)), &DAffine3::IDENTITY).unwrap();
        let front = solid::solid(&block(DVec3::new(0.0, 0.0, -80.0), xyz, DVec3::new(62.0, 12.0, 25.0)), &DAffine3::IDENTITY).unwrap();
        c.add("Mandibule", Role::Bone, solid::Solid::union_all(&[bar(-25.0), bar(25.0), front]).mesh());
        c.add("Dents du haut", Role::Teeth, fine(block(DVec3::new(0.0, 20.0, -50.0), xyz, DVec3::new(40.0, 12.0, 8.0))));
        for (k, p) in [("UI", [0.0, 5.0, -54.0]), ("CUSP_R", [-20.0, 25.0, -53.0]), ("CUSP_L", [20.0, 25.0, -53.0]), ("PTM_R", [-20.0, 60.0, -30.0]), ("PTM_L", [20.0, 60.0, -30.0]), ("HA_R", [-25.0, 90.0, -70.0]), ("HA_L", [25.0, 90.0, -70.0]),
            ("LI", [0.0, -5.0, -68.0]), ("S", [0.0, 70.0, 20.0]), ("A", [0.0, 2.0, -40.0]), ("B", [0.0, -5.0, -80.0])] { landmarks::place(&mut c, k, p.into(), None).unwrap(); }
        c
    }
    pub fn cut_both(c: &mut Case) {
        begin(c, Kind::Lefort, DVec3::Y).unwrap();
        for x in [-28.0, 0.0, 28.0] { click(c, Kind::Lefort, DVec3::new(x, 0.0, -25.0), DVec3::Y).unwrap(); }
        separate(c, true, &Default::default()).unwrap();
        for (kind, s) in [(Kind::BssoR, -1.0), (Kind::BssoL, 1.0)] {
            let view = DVec3::new(-s, 0.0, 0.0);
            begin(c, kind, view).unwrap();
            for p in [[s * 31.0, 30.0, -68.0], [s * 31.0, 30.0, -92.0], [s * 25.0, 50.0, -68.0], [s * 19.0, 65.0, -68.0]] { click(c, kind, p.into(), view).unwrap(); }
        }
        let said = separate(c, false, &Default::default()).unwrap();
        assert!(said.starts_with("3 segments"), "{said}");
    }

    #[test]
    fn lefort_and_bsso() {
        let mut c = ortho_case();
        cut_both(&mut c);
        let l = movement::segment(&c, Preset::Lefort).unwrap();
        // Below z = -25 and in front of the stops (y < 60).
        let v = 60.0 * (60.0 - 0.25) * (25.0 - 0.25);
        assert!((l.mesh.volume() / v - 1.0).abs() < 0.01, "{} {v}", l.mesh.volume());
        assert_eq!(l.movement.as_ref().unwrap().followers.len(), 1);
        assert!(!c.named("Maxillaire").unwrap().visible);
        let (r, g) = (c.named("Mandibule proximal droit").unwrap(), c.named("Mandibule proximal gauche").unwrap());
        assert!(r.center().x < 0.0 && g.center().x > 0.0 && r.center().y > 50.0);
        assert!((r.mesh.volume() / g.mesh.volume() - 1.0).abs() < 1e-3);
        let id = c.named("Mandibule").unwrap().id;
        rejoin(&mut c, id);
        assert!(c.get(id).unwrap().visible && pieces(&c, id).is_empty());
    }

    #[test]
    fn buccal_cut_stops_beside_the_teeth_or_at_the_nerve() {
        let mut c = ortho_case();
        let view = -DVec3::X;
        begin(&mut c, Kind::BssoL, view).unwrap();
        for p in [[31.0, 30.0, -68.0], [31.0, 30.0, -92.0]] { click(&mut c, Kind::BssoL, p.into(), view).unwrap(); }
        let s = |c: &Case| sheet(c, cut(c, Kind::BssoL).unwrap()).unwrap();
        assert_eq!((s(&c).stopped, s(&c).depth), (Stopped::Default, 6.0));
        c.add("Canal", Role::Nerve, kernel::shapes::cylinder(Vec3::new(24.0, 30.0, -85.0), Vec3::Y, 1.0, 60.0));
        // A straight cylinder has vertices only at its ends: cut it finely.
        let n = c.objects.last_mut().unwrap();
        n.mesh = kernel::topology::subdivide(&n.mesh, 1.5, |_| true).into();
        assert_eq!(s(&c).stopped, Stopped::Nerve);
        assert!((s(&c).depth - 7.0).abs() < 0.2, "{}", s(&c).depth);
        c.add("Dents du bas", Role::Teeth, fine(block(DVec3::new(22.0, 30.0, -70.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(8.0, 30.0, 10.0))));
        let t = s(&c); // teeth 5 mm in, stop 2 mm before
        assert_eq!(t.stopped, Stopped::Teeth);
        assert!((t.depth - 3.0).abs() < 1e-4 && (t.teeth_gap.unwrap() - 2.0).abs() < 1.0);
        c.ortho.stop = Stop::Nerve;
        assert_eq!(s(&c).stopped, Stopped::Nerve);
    }
}
