//! A printed upper model in segments, for a segmental Le Fort set-up on models. The arch is read on the scan alone (no
//! landmark, no CBCT); cuts are proposed between the teeth, or placed freely anywhere along the arch. Every cut is
//! perpendicular to the base and removes nothing. The closed model is cut, not the scan, so each segment is a closed
//! solid on the same base plane. The roots are not seen: this never plans an osteotomy.
use crate::case::{Case, Id, Object, Role};
use crate::params::*;
use crate::segments::{self, Frame, Points, flat3};
use crate::{model, parts};
use kernel::cloud::Cloud;
use kernel::glam::{DAffine3, DMat3, DQuat, DVec2, DVec3, Vec3, dvec2};
use kernel::solid::{self, Op, Solid};
use kernel::{Mesh, Progress, base};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const MAKER: &str = "Modèle: segment";
/// Distances are kept to a hundredth: the same place read twice is the same cut.
const SAME: f64 = 1e-3;

/// Seen from above: from far outside the arch, across it through the contact, then to the midline.
#[derive(Clone)]
pub struct Cut {
    pub s: f64,
    /// Placed by hand, whatever the software proposes.
    pub free: bool,
    left: bool,
    pub point: DVec2, pub along: DVec2,
    /// Everything behind the cut on its side: the outline of the cutting solid.
    outline: Vec<DVec2>,
    /// Its line on the teeth and the palate, in the model's coordinates.
    pub line: Vec<[Vec3; 2]>,
}

/// An upper arch read from its scan, in the scan's own coordinates (the model's too).
pub struct Arch {
    pub frame: Frame,
    pub curve: Vec<DVec2>, s: Vec<f64>, along: Vec<DVec2>,
    pub mid: f64, pub stop: f64, back: f64, inner: f64,
    /// Middle of the crowns' height.
    pub height: f64,
    pub proposed: Vec<Cut>,
    /// The scan's own faces on the model: no wall, no base.
    surface: Mesh,
    /// Along the crowns, dashed; the palatal midline, with dashes where there is no palate.
    pub guide: Vec<[Vec3; 2]>, pub midline: Vec<[Vec3; 2]>,
}

/// Mean distance from the points mirrored about this axis to the nearest point.
fn lopsided(p: &[DVec2], c: &Cloud, degrees: f64) -> f64 {
    let n = DVec2::from_angle(degrees.to_radians()).perp();
    p.par_iter().map(|q| c.distance(flat3(*q - 2.0 * q.dot(n) * n)) as f64).sum::<f64>()
}

fn frame(crown: &[DVec3], up: DVec3) -> Frame {
    let origin = crown.iter().sum::<DVec3>() / crown.len() as f64;
    let (u, v) = up.any_orthonormal_pair();
    let p: Vec<DVec2> = crown.iter().map(|p| dvec2((*p - origin).dot(u), (*p - origin).dot(v))).collect();
    let few: Vec<DVec2> = p.iter().step_by((p.len() / 1500).max(1)).copied().collect();
    let cloud = Cloud::new(few.iter().map(|q| flat3(*q)).collect());
    let mut best = 0.0;
    for (from, n, step) in [(0.0, 37, 5.0), (-5.0, 11, 1.0), (-1.0, 11, 0.2)] { // coarse, then finer around the best
        best += (0..n).map(|i| from + i as f64 * step).map(|d| (lopsided(&few, &cloud, best + d), d)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
    }
    let axis = DVec2::from_angle(best.to_radians());
    // The bend of the U is the front.
    let front: f64 = p.iter().filter(|q| q.dot(axis.perp()).abs() < SEG_MIDLINE_BAND).map(|q| q.dot(axis)).sum();
    let anterior = front.signum() * (axis.x * u + axis.y * v);
    Frame { origin, anterior, left: anterior.cross(up), occlusal: up }
}

impl Arch {
    pub fn read(scan: &Mesh, model: &Mesh, up: DVec3) -> Result<Arch, String> { Self::facing(scan, model, up, None) }
    /// `front`: where the front of the arch is, when it is known; else its axis of symmetry says.
    pub fn facing(scan: &Mesh, model: &Mesh, up: DVec3, front: Option<DVec3>) -> Result<Arch, String> {
        // The teeth themselves, when they are recognised; else what stands near the cusps' plane, gum included.
        let row = crate::row::of(scan, -up).filter(|r| r.frame.occlusal.dot(up) > 0.7 && front.is_none_or(|f| r.frame.anterior.dot(f) > 0.7));
        let crown = row.as_ref().map_or_else(|| base::crowns(scan, up, SEG_CROWN_BAND, MODEL_TEETH_RADIUS, MODEL_OCCLUSAL_SPREAD), |r| r.crown.clone());
        let mut c = vec![];
        let mut m = vec![];
        for ((v, n), k) in scan.verts.iter().zip(scan.normals()).zip(&crown) { if *k { c.push(v.as_dvec3()); m.push(n.as_dvec3()); } }
        if c.len() < 1000 { return Err("Trop peu de couronnes sur ce scan pour lire l'arcade".into()); }
        let mut frame = row.as_ref().map_or_else(|| frame(&c, up), |r| Frame { origin: r.frame.origin, anterior: r.frame.anterior, left: r.frame.left, occlusal: up });
        // Upright on the model's base, whatever the slope of the teeth.
        if let Some(f) = front.or(row.as_ref().map(|r| r.frame.anterior)) { frame.anterior = (f - f.dot(up) * up).normalize(); frame.left = frame.anterior.cross(up); }
        let p = Points { flat: c.iter().map(|q| frame.flat(*q)).collect(), normal: m.iter().map(|n| dvec2(n.dot(frame.left), n.dot(frame.anterior))).collect() };
        let (curve, s) = row.as_ref().map_or_else(|| segments::arch_curve(&p.flat.iter().map(|x| x.0).collect::<Vec<_>>()), |r| (r.curve.iter().zip(&r.tops).map(|(q, z)| frame.flat2(r.frame.at(*q, *z))).collect(), r.s.clone()));
        if curve.len() < 40 { return Err("La forme de l'arcade n'a pas été reconnue".into()); }
        let near = segments::tangents(&curve, SEG_TANGENT_SPAN);
        let walls = segments::walls(&curve, &near, &p, &p.flat, 0.0);
        let at_front = |q: &DVec2| q.x.abs() + if q.y < 0.0 { 1000.0 } else { 0.0 };
        let k = (0..curve.len()).min_by(|a, b| at_front(&curve[*a]).total_cmp(&at_front(&curve[*b]))).unwrap();
        let mid = s[k];
        let behind = p.flat.iter().filter(|(q, _)| q.x.abs() < SEG_MIDLINE_BAND && q.y > 0.0).map(|x| x.0.y).fold(f64::MAX, f64::min);
        let stop = if behind == f64::MAX { curve[k].y - 8.0 } else { behind } - SEG_STOP_BEHIND;
        let back = scan.verts.iter().chain(&model.verts).map(|v| frame.flat(v.as_dvec3()).0.y).fold(f64::MAX, f64::min) - 10.0;
        let own = Cloud::new(scan.verts.clone());
        let on: Vec<bool> = model.verts.par_iter().map(|v| own.nearest(*v, 0.01).is_some()).collect();
        let surface = model.part(|t| model.tris[t as usize].iter().all(|v| on[*v as usize])).0;
        let mut a = Arch {
            along: segments::tangents(&curve, SEG_DIRECTION_SPAN), inner: curve.iter().map(|q| q.y).sum::<f64>() / curve.len() as f64,
            height: segments::median(p.flat.iter().map(|x| x.1).collect(), 0.5), frame, curve, s, mid, stop, back, proposed: vec![], surface, guide: vec![], midline: vec![],
        };
        a.proposed = match &row {
            Some(r) => r.between.par_iter().map(|b| a.cut_along(b.s, r.along(b), false)).collect(),
            None => a.refined(&segments::contacts(&a.s, &[walls], mid), &p.flat).par_iter().map(|at| a.cut(*at, false)).collect(),
        };
        let step = ((SEG_GUIDE_DASH / SEG_STEP) as usize).max(1);
        let l: Vec<Vec3> = a.curve.iter().step_by(step).map(|q| a.frame.at(*q, a.height).as_vec3()).collect();
        a.guide = l.chunks_exact(2).map(|w| [w[0], w[1]]).collect();
        a.midline = a.middle();
        Ok(a)
    }

    /// Each contact moved to the lowest point of the teeth's outline seen from the side: the walls on each side can
    /// pull the first reading off by a millimetre. Of two that end up too close, the one in the deeper gap stays.
    fn refined(&self, found: &[f64], p: &[(DVec2, f64)]) -> Vec<f64> {
        let reach = (SEG_REFINE / SEG_STEP) as usize;
        let mut out: Vec<(f64, f64)> = vec![];
        for at in found {
            let i = self.s.partition_point(|x| x < at);
            let l: Vec<usize> = (i.saturating_sub(reach)..(i + reach + 1).min(self.s.len())).collect();
            let tops: Vec<f64> = l.par_iter().map(|j| {
                let here: Vec<f64> = p.iter().filter(|(q, _)| { let d = *q - self.curve[*j]; d.dot(self.along[*j]).abs() < SEG_SLAB / 2.0 && d.length() < SEG_CROSS }).map(|x| x.1).collect();
                if here.len() >= 3 { segments::median(here, 0.95) } else { f64::INFINITY }
            }).collect();
            let low = tops.iter().copied().fold(f64::INFINITY, f64::min);
            let flat: Vec<f64> = tops.iter().enumerate().filter(|x| *x.1 <= low + 0.05).map(|x| x.0 as f64).collect();
            let mut new = (if low.is_finite() { self.s[l[segments::median(flat, 0.5) as usize]] } else { *at }, low);
            if let Some(last) = out.last() && new.0 - last.0 < SEG_MIN_GAP { let last = out.pop().unwrap(); if last.1 <= new.1 { new = last; } }
            out.push(new);
        }
        out.into_iter().map(|x| x.0).collect()
    }

    /// Where along the arch a place seen from above is.
    fn on(&self, s: f64) -> (DVec2, DVec2) {
        let s = s.clamp(self.s[0], *self.s.last().unwrap());
        let i = self.s.partition_point(|x| *x <= s).clamp(1, self.s.len() - 1);
        let f = (s - self.s[i - 1]) / (self.s[i] - self.s[i - 1]);
        (self.curve[i - 1].lerp(self.curve[i], f), self.along[i - 1].lerp(self.along[i], f).normalize())
    }

    pub fn cut(&self, s: f64, free: bool) -> Cut { self.cut_along(s, self.on(s).1, free) }
    fn cut_along(&self, s: f64, along: DVec2, free: bool) -> Cut {
        let point = self.on(s).0;
        let inward = if along.perp().dot(dvec2(0.0, self.inner) - point) < 0.0 { -along.perp() } else { along.perp() };
        // The cut between the centrals counts as the first of the left side.
        let left = s >= self.mid - SEG_MIDLINE_SEARCH;
        let (inner, out) = (point + inward * SEG_REACH_IN, point - inward * SEG_CUTTER_OUT);
        let end = dvec2(0.0, inner.y.min(self.stop));
        let far = if left { SEG_CUTTER_SIDE } else { -SEG_CUTTER_SIDE };
        let mut outline = vec![out, inner, end, dvec2(0.0, self.back), dvec2(far, self.back), dvec2(far, out.y)];
        outline.dedup_by(|a, b| a.distance(*b) < SAME);
        let mut line = self.across(out, inner);
        line.extend(self.across(inner, end));
        Cut { s, free, left, point, along, outline, line }
    }

    /// The surface cut by the upright plane through two points seen from above, between them.
    fn across(&self, a: DVec2, b: DVec2) -> Vec<[Vec3; 2]> {
        let (way, l) = (b - a, a.distance(b));
        if l < SAME { return vec![]; }
        let n = self.frame.dir(way.perp() / l);
        let mut out = self.surface.section(n.as_vec3(), n.dot(self.frame.at(a, 0.0)) as f32);
        out.retain(|e| { let t = (self.frame.flat(((e[0] + e[1]) / 2.0).as_dvec3()).0 - a).dot(way) / l; t > 0.0 && t < l });
        out
    }

    fn middle(&self) -> Vec<[Vec3; 2]> {
        let end = self.curve.iter().map(|q| q.y).fold(f64::MAX, f64::min);
        let mut out = self.across(dvec2(0.0, self.stop), dvec2(0.0, self.back));
        let at: Vec<f64> = out.iter().map(|e| self.frame.flat(((e[0] + e[1]) / 2.0).as_dvec3()).0.y).collect();
        let mut y = self.stop - SEG_GUIDE_DASH;
        while y > end {
            if !at.iter().any(|a| *a > y && *a < y + SEG_GUIDE_DASH) { out.push([0.0, SEG_GUIDE_DASH].map(|d| self.frame.at(dvec2(0.0, y + d), self.height).as_vec3())); }
            y -= 2.0 * SEG_GUIDE_DASH;
        }
        out
    }

    /// Position along the arch of the free cut through this point seen from above; none too far from the arch, or against
    /// a chosen cut.
    pub fn place(&self, q: DVec2, chosen: &[Mark]) -> Option<f64> {
        let away: Vec<f64> = self.curve.iter().map(|c| c.distance(q)).collect();
        let near = away.iter().copied().fold(f64::MAX, f64::min);
        if near > SEG_MANUAL_REACH { return None; }
        // How far the point is past the cut at each station: 0 on the cut.
        let ahead: Vec<f64> = self.curve.iter().zip(&self.along).map(|(c, t)| (q - *c).dot(*t)).collect();
        let i = (0..ahead.len()).filter(|i| away[*i] < near + 2.0).min_by(|a, b| ahead[*a].abs().total_cmp(&ahead[*b].abs()))?;
        let mut s = self.s[i];
        for j in [i.wrapping_sub(1), i + 1] {
            if j < ahead.len() && ahead[i] * ahead[j] < 0.0 { s += (self.s[j] - s) * ahead[i] / (ahead[i] - ahead[j]); break; }
        }
        chosen.iter().all(|m| (m.s - s).abs() >= SEG_MANUAL_GAP).then_some(s)
    }

    /// What can be clicked: the free cuts, and the proposed ones that are chosen or not right beside a free one.
    pub fn shown(&self, chosen: &[Mark]) -> Vec<Cut> {
        let mut l: Vec<Cut> = chosen.iter().filter(|m| m.free).map(|m| self.cut(m.s, true)).collect();
        l.extend(self.proposed.iter().filter(|c| picked(chosen, c) || chosen.iter().all(|m| !m.free || (m.s - c.s).abs() >= SEG_MANUAL_GAP)).cloned());
        l.sort_by(|a, b| a.s.total_cmp(&b.s));
        l
    }
    pub fn chosen(&self, chosen: &[Mark]) -> Vec<Cut> { self.shown(chosen).into_iter().filter(|c| picked(chosen, c)).collect() }

    /// Middle of each segment's stretch of the arch, for its number, from the patient's right.
    pub fn numbers(&self, chosen: &[Mark]) -> Vec<DVec3> {
        let mut e: Vec<f64> = chosen.iter().map(|m| m.s).chain([self.s[0], *self.s.last().unwrap()]).collect();
        e.sort_by(f64::total_cmp);
        e.windows(2).map(|w| self.frame.at(self.on((w[0] + w[1]) / 2.0).0, self.height)).collect()
    }

    /// Looking straight at the cusps, incisors up, the patient's right on the left of the screen (camera to model).
    pub fn from_above(&self) -> DQuat { DQuat::from_mat3(&DMat3::from_cols(self.frame.left, self.frame.anterior, self.frame.occlusal)).normalize() }

    /// The closed model in one closed solid per segment, from the patient's right.
    pub fn split(&self, whole: &Mesh, chosen: &[Mark]) -> Result<Vec<Mesh>, String> {
        let cuts = self.chosen(chosen);
        if cuts.is_empty() { return Err("Choisissez d'abord au moins un trait".into()); }
        let h = whole.verts.iter().map(|v| self.frame.flat(v.as_dvec3()).1);
        let (low, high) = h.fold((f64::MAX, f64::MIN), |(a, b), h| (a.min(h), b.max(h)));
        let tool = |c: &Cut, lap: bool| {
            let mut o = c.outline.clone();
            if lap {
                let past = if c.left { -SEG_CUTTER_LAP } else { SEG_CUTTER_LAP };
                let k = o.iter().position(|q| q.x == 0.0 && q.y == self.back).unwrap();
                o.splice(k..=k, [dvec2(past, o[k - 1].y), dvec2(past, self.back)]);
            }
            let at = |z: f64| o.iter().map(|q| self.frame.at(*q, z)).collect::<Vec<_>>();
            let (mut top, mut bottom) = (at(high + SEG_CUTTER_OVER), at(low - SEG_CUTTER_OVER));
            // Counter-clockwise seen from the cusps (left, anterior, occlusal are right-handed).
            if (0..o.len()).map(|i| o[i].perp_dot(o[(i + 1) % o.len()])).sum::<f64>() < 0.0 { top.reverse(); bottom.reverse(); }
            solid::solid(&kernel::shapes::prism(&top, &bottom), &DAffine3::IDENTITY)
        };
        let mut rest = solid::solid(whole, &DAffine3::IDENTITY)?;
        let mut cut = false;
        // From the midline out on each side: what is behind a cut is cut by the next one.
        let mut sides: [Vec<Solid>; 2] = [vec![], vec![]];
        for (side, left) in [false, true].into_iter().enumerate() {
            let mut l: Vec<&Cut> = cuts.iter().filter(|c| c.left == left).collect();
            if !left { l.reverse(); }
            let mut behind: Option<Solid> = None;
            for c in l {
                let (from, tool) = (behind.as_ref().unwrap_or(&rest), tool(c, cut)?);
                cut = true;
                let (inside, before) = rayon::join(|| from.apply(Op::Intersection, &tool), || from.apply(Op::Difference, &tool));
                match behind.replace(inside?) { None => rest = before?, Some(_) => sides[side].push(before?) }
            }
            sides[side].extend(behind);
        }
        let [mut right, left] = sides;
        right.reverse();
        right.into_iter().chain([rest]).chain(left).collect::<Vec<_>>().into_iter().map(|s| {
            let l = s.pieces();
            let kept: Vec<Solid> = l.iter().filter(|p| p.volume() >= SEG_CRUMB_VOLUME).cloned().collect();
            if kept.is_empty() { return Err("Un des segments serait vide : enlevez un trait".into()); }
            Ok(if kept.len() == l.len() { s } else { Solid::union_all(&kept) }.finish()?.mesh)
        }).collect()
    }
}

crate::record! {
    /// A chosen cut: its place along the arch, mm.
    pub struct Mark { pub s: f64 = 0.0, pub free: bool = false }
}
pub fn picked(l: &[Mark], c: &Cut) -> bool { l.iter().any(|m| (m.s - c.s).abs() < SAME && m.free == c.free) }

// --- In the case

type Key = (u64, u64, [f64; 3]);
static LAST: Mutex<Option<(Key, Arc<Arch>)>> = Mutex::new(None);

/// A scan's model, if it can be cut: the upper one, once made.
pub fn cuttable(case: &Case, scan: Id) -> Result<Id, String> {
    if model::side(case, scan) == Some(false) { return Err("Seul le modèle du haut se coupe en segments (Le Fort)".into()); }
    model::of(case, scan).id.ok_or("Créez d'abord le modèle fermé".into())
}
fn key(case: &Case, scan: Id) -> Option<Key> {
    let d = model::of(case, scan);
    Some((case.get(scan)?.mesh.uid, case.at(d.id)?.mesh.uid, d.up.to_array()))
}
/// The arch if it is already read (the last one is kept).
pub fn ready(case: &Case, scan: Id) -> Option<Arc<Arch>> { let k = key(case, scan)?; LAST.lock().unwrap().as_ref().filter(|l| l.0 == k).map(|l| l.1.clone()) }
pub fn read(case: &Case, scan: Id) -> Result<Arc<Arch>, String> {
    if let Some(a) = ready(case, scan) { return Ok(a); }
    let id = cuttable(case, scan)?;
    let a = Arc::new(Arch::read(&case.get(scan).unwrap().mesh, parts::base(case.get(id).unwrap()), model::of(case, scan).up.normalize())?);
    *LAST.lock().unwrap() = key(case, scan).map(|k| (k, a.clone()));
    Ok(a)
}

pub fn segments_of(case: &Case, scan: Id) -> Vec<Id> { case.objects.iter().filter(|o| o.made_by == MAKER && o.of == Some(scan)).map(|o| o.id).collect() }

/// Choose a cut, or remove it if it was chosen.
pub fn toggle(case: &mut Case, scan: Id, m: Mark) -> Result<(), String> {
    if !segments_of(case, scan).is_empty() { return Err("Annulez d'abord la séparation pour changer les traits".into()); }
    model::set(case, scan, |d| match d.cuts.iter().position(|x| x.free == m.free && (x.s - m.s).abs() < SAME) {
        Some(k) => { d.cuts.remove(k); }
        None => { d.cuts.push(m); d.cuts.sort_by(|a, b| a.s.total_cmp(&b.s)); }
    });
    Ok(())
}

pub fn split(case: &mut Case, scan: Id, p: &Progress) -> Result<String, String> {
    let id = cuttable(case, scan)?;
    if !segments_of(case, scan).is_empty() { return Err("Le modèle est déjà en segments".into()); }
    p.say("Lecture de l'arcade");
    let a = read(case, scan)?;
    let d = model::of(case, scan);
    if d.cuts.is_empty() { return Err("Choisissez d'abord au moins un trait".into()); }
    p.check()?;
    p.set(0.3);
    p.say("Coupe du modèle");
    // The bar joins the two ends of the arch: it has no place in the segments. The texts and holes stay.
    let o = case.get(id).unwrap();
    let whole = if d.barred {
        let bare = model::build(case, scan, false)?.0;
        match &o.part { Some(k) => { let mut k = k.clone(); k.base = bare.into(); parts::made(&k, None)?.0 } None => bare.into() }
    } else { o.mesh.clone() };
    p.check()?;
    p.set(0.6);
    let l = a.split(&whole, &d.cuts)?;
    let (pose, name) = (o.pose, case.get(scan).unwrap().name.clone());
    let n = l.len();
    for (k, m) in l.into_iter().enumerate() {
        let o = case.add(&format!("{name} segment {}", k + 1), Role::Model, m);
        let [r, g, b, _] = SEG_COLOURS[k % SEG_COLOURS.len()];
        (o.made_by, o.of, o.pose, o.color) = (MAKER.into(), Some(scan), pose, [r, g, b, 1.0]);
    }
    case.get_mut(id).unwrap().visible = false;
    Ok(format!("{n} segments, numérotés de la droite vers la gauche du patient"))
}

/// Back to the whole model: the segments and their texts go, the chosen cuts stay.
pub fn unsplit(case: &mut Case, scan: Id) {
    for id in segments_of(case, scan) { case.remove(id); }
    if let Some(id) = model::of(case, scan).id && let Some(o) = case.get_mut(id) { o.visible = true; }
}

// --- Export of every model at once

/// What can be exported from here: the models and the segments.
pub fn printable(case: &Case) -> Vec<Id> { case.of_role(Role::Model).filter(|o| !o.mesh.is_empty()).map(|o| o.id).collect() }

#[derive(Clone, Debug)]
pub struct Written { pub object: Id, pub uid: u64, pub file: String, pub volume: f64, pub size: Vec3, pub problems: Vec<String>, pub check: parts::Check }

const STAMP: &[u8] = b"OMFS Planner";
/// Never over a file this application did not write: a scan may bear the same name.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || "-_ .+".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('.');
    let clean = if clean.is_empty() { "modele" } else { clean };
    let ours = |p: &Path| { let mut b = [0u8; 12]; !p.exists() || std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok() && b == STAMP };
    (0..).map(|k| folder.join(match k { 0 => format!("{clean}.stl"), 1 => format!("{clean}_imprimable.stl"), k => format!("{clean}_imprimable_{k}.stl") })).find(|p| ours(p)).unwrap()
}

/// One STL per object, in mm, in the patient's coordinates; each file is read again and checked.
pub fn export(case: &Case, ids: &[Id], folder: &Path, p: &Progress) -> Result<Vec<Written>, String> {
    if ids.is_empty() { return Err("Cochez au moins un modèle".into()); }
    let mut names: Vec<PathBuf> = vec![];
    let mut out = vec![];
    for (k, id) in ids.iter().enumerate() {
        let o = case.get(*id).ok_or("Modèle introuvable")?;
        let mut path = free_name(folder, &o.name);
        let mut n = 2;
        while names.contains(&path) { path = free_name(folder, &format!("{} {n}", o.name)); n += 1; }
        std::fs::write(&path, parts::stl(o)).map_err(|e| format!("{} n'a pas été écrit : {e}", path.display()))?;
        out.push(verify(o, &path, p)?);
        names.push(path);
        p.check()?;
        p.set((k + 1) as f32 / ids.len() as f32);
    }
    Ok(out)
}
fn verify(o: &Object, path: &Path, p: &Progress) -> Result<Written, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let m = kernel::mesh::read_stl(&bytes)?;
    let check = parts::check(o, p)?;
    let mut problems = vec![];
    let open = kernel::repair::open_edges(&m.tris).len();
    if open > 0 { problems.push(format!("{open} arêtes ouvertes")); } else if m.volume() <= 0.0 { problems.push("surface à l'envers".into()); }
    let pieces = kernel::topology::components(m.verts.len(), &m.tris).1;
    if pieces != 1 { problems.push(format!("{pieces} morceaux séparés")); }
    if (m.volume() - o.mesh.volume()).abs() > 1e-3 * o.mesh.volume().abs() { problems.push("le fichier ne correspond pas à la pièce".into()); }
    if check.crossings > 0 { problems.push(format!("surface qui se croise : {} triangles", check.crossings)); }
    for t in &check.texts { if !parts::Check::text_ok(t) || t.missed > 0 { problems.push(format!("texte « {} » à vérifier", t.name)); } }
    Ok(Written { object: o.id, uid: o.mesh.uid, file: path.file_name().unwrap_or_default().to_string_lossy().into(), volume: m.volume(), size: m.max - m.min, problems, check })
}

/// Largest side of a scan, when it is not that of an arch in mm.
pub fn odd_size(m: &Mesh) -> Option<f64> { let s = (m.max - m.min).max_element() as f64; (!m.is_empty() && !(SCAN_SIZE[0]..=SCAN_SIZE[1]).contains(&s)).then_some(s) }

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f64 = 7.6;
    const TEETH: usize = 12;
    /// (left, anterior) at t mm along the arch from the midline: a half circle, then two straight ends.
    fn on(t: f64) -> DVec2 { let (r, half) = (22.0, 11.0 * std::f64::consts::PI); if t.abs() <= half { dvec2(r * (t / r).sin(), r * (t / r).cos()) } else { dvec2(t.signum() * r, half - t.abs()) } }
    /// The synthetic scan of the mini OMFS Planner's own trials: rounded teeth touching each other, gum, no palate.
    fn arch() -> Mesh {
        let (step, ends) = (0.5, TEETH as f64 * WIDTH / 2.0);
        let (nx, ny) = (136, 144);
        let curve: Vec<(f64, DVec2)> = (0..=(2.0 * ends / 0.25) as usize).map(|i| -ends + i as f64 * 0.25).map(|t| (t, on(t))).collect();
        let near: Vec<(DVec2, f64, f64)> = (0..nx * ny).into_par_iter().map(|i| {
            let q = dvec2(-34.0 + (i / ny) as f64 * step, -38.0 + (i % ny) as f64 * step);
            let (t, d) = curve.iter().map(|(t, c)| (*t, c.distance(q))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            let along = ((t + ends) % WIDTH) / WIDTH * 2.0 - 1.0;
            let crown = (1.0 - along.powi(4) * 0.9 - (d / 4.5f64).powi(4)).max(0.0).sqrt() * 8.0;
            (q, if crown > 0.0 { crown } else { -0.6 * (d - 4.0).clamp(0.0, 10.0) }, d)
        }).collect();
        let v = near.iter().map(|(q, h, _)| Vec3::new(q.x as f32, q.y as f32, *h as f32)).collect();
        let mut t = vec![];
        for i in 0..nx - 1 { for j in 0..ny - 1 { let [a, b, c, d] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| (i * ny + j) as u32); t.extend([[a, b, c], [a, c, d]]); } }
        let m = Mesh::new(v, t);
        m.part(|t| m.tris[t as usize].iter().all(|v| near[*v as usize].2 < 9.0)).0
    }
    fn case() -> (Case, Id) {
        let mut c = Case::default();
        let s = c.add("Empreinte du haut", Role::Scan, arch()).id;
        // Lying as in a patient: cusps down, front forward (-Y), the patient's left at +X.
        c.get_mut(s).unwrap().pose = DAffine3::from_mat3(DMat3::from_cols(DVec3::X, -DVec3::Y, -DVec3::Z));
        model::make(&mut c, s, &Progress::default()).unwrap();
        (c, s)
    }
    fn choose(c: &mut Case, s: Id, at: &[f64]) {
        let a = read(c, s).unwrap();
        for t in at { let k = a.proposed.iter().min_by(|x, y| (x.s - a.mid - t).abs().total_cmp(&(y.s - a.mid - t).abs())).unwrap(); assert!((k.s - a.mid - t).abs() < 3.0); toggle(c, s, Mark { s: k.s, free: false }).unwrap(); }
    }

    #[test]
    fn every_contact_is_proposed() {
        let (c, s) = case();
        let a = read(&c, s).unwrap();
        assert!(a.frame.left.dot(DVec3::X) > 0.99 && a.frame.anterior.dot(DVec3::Y) > 0.99);
        for k in 1..TEETH { let q = on((k as f64 - 6.0) * WIDTH).extend(0.0); let d = a.proposed.iter().map(|x| a.frame.at(x.point, 0.0).truncate().distance(q.truncate())).fold(f64::MAX, f64::min); assert!(d < 1.5, "{k} {d}"); }
        assert!(a.proposed.len() <= TEETH + 1 && a.proposed.iter().all(|x| x.line.len() > 10) && !a.midline.is_empty());
    }

    #[test]
    fn segments_are_closed_and_nothing_is_lost() {
        for at in [&[-15.2, 15.2][..], &[22.8], &[-22.8, 0.0, 22.8], &[0.0], &[-30.4, -15.2, 15.2, 30.4]] {
            let (mut c, s) = case();
            model::set(&mut c, s, |d| d.bar = false);
            model::make(&mut c, s, &Progress::default()).unwrap();
            choose(&mut c, s, at);
            let whole = c.at(model::of(&c, s).id).unwrap();
            let up = model::of(&c, s).up;
            let low = |m: &Mesh| m.verts.iter().map(|p| p.as_dvec3().dot(up)).fold(f64::MAX, f64::min);
            let (v, floor) = (whole.mesh.volume(), low(&whole.mesh));
            split(&mut c, s, &Progress::default()).unwrap();
            let l: Vec<&Object> = segments_of(&c, s).into_iter().map(|i| c.get(i).unwrap()).collect();
            assert_eq!(l.len(), at.len() + 1);
            for o in &l { assert!(kernel::repair::is_closed(&o.mesh.tris) && kernel::topology::components(o.mesh.verts.len(), &o.mesh.tris).1 == 1 && (low(&o.mesh) - floor).abs() < 1e-3, "{at:?} {}", o.name); }
            let sum: f64 = l.iter().map(|o| o.mesh.volume()).sum();
            assert!((sum - v).abs() < 1e-3 * v, "{at:?} {sum} {v}");
            assert!(l[0].center().x < l.last().unwrap().center().x);
        }
    }

    #[test]
    fn the_bar_goes_and_the_separation_is_undone() {
        let (mut c, s) = case();
        choose(&mut c, s, &[-15.2, 15.2]);
        let id = model::of(&c, s).id.unwrap();
        assert!(model::of(&c, s).barred);
        split(&mut c, s, &Progress::default()).unwrap();
        let sum: f64 = segments_of(&c, s).iter().map(|i| c.get(*i).unwrap().mesh.volume()).sum();
        assert!(sum < c.get(id).unwrap().mesh.volume() - 100.0 && !c.get(id).unwrap().visible);
        assert!(model::make(&mut c, s, &Progress::default()).is_err() && toggle(&mut c, s, Mark { s: 1.0, free: true }).is_err());
        unsplit(&mut c, s);
        assert!(segments_of(&c, s).is_empty() && c.get(id).unwrap().visible && model::of(&c, s).cuts.len() == 2);
    }

    #[test]
    fn a_free_cut_goes_where_the_mouse_is() {
        let (mut c, s) = case();
        let a = read(&c, s).unwrap();
        let n = a.proposed.len();
        let q = on(2.5 * WIDTH);
        for d in [dvec2(0.0, 0.0), dvec2(0.07, 0.03), dvec2(1.1, -0.6), dvec2(-2.0, 3.0)] {
            let q = a.frame.flat((q + d).extend(8.0)).0;
            let k = a.cut(a.place(q, &[]).unwrap(), true);
            assert!((q - k.point).dot(k.along).abs() < 0.03 && !k.line.is_empty() && k.along.dot(k.outline[1] - k.point).abs() < 1e-9);
        }
        let q = a.frame.flat(q.extend(8.0)).0;
        let m = Mark { s: a.place(q, &[]).unwrap(), free: true };
        toggle(&mut c, s, m.clone()).unwrap();
        let l = model::of(&c, s).cuts;
        assert!(a.place(q, &l).is_none() && a.place(DVec2::ZERO, &[]).is_none());
        assert_eq!((a.shown(&l).len(), a.chosen(&l).len(), a.numbers(&l).len()), (n + 1, 1, 2));
        split(&mut c, s, &Progress::default()).unwrap();
        assert_eq!(segments_of(&c, s).len(), 2);
        unsplit(&mut c, s);
        toggle(&mut c, s, m).unwrap();
        assert_eq!(a.shown(&model::of(&c, s).cuts).len(), n);
    }

    #[test]
    fn all_are_written_and_read_again() {
        let (mut c, s) = case();
        choose(&mut c, s, &[-15.2, 15.2]);
        split(&mut c, s, &Progress::default()).unwrap();
        let folder = std::env::temp_dir().join(format!("omfs-pieces-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // A scan that has the name of a segment is never written over.
        let scan = folder.join("Empreinte du haut segment 1.stl");
        std::fs::write(&scan, b"solid scan").unwrap();
        let ids = segments_of(&c, s);
        for _ in 0..2 {
            let l = export(&c, &ids, &folder, &Progress::default()).unwrap();
            assert_eq!(l.iter().map(|w| w.file.as_str()).collect::<Vec<_>>(), ["Empreinte du haut segment 1_imprimable.stl", "Empreinte du haut segment 2.stl", "Empreinte du haut segment 3.stl"]);
            assert!(l.iter().all(|w| w.problems.is_empty() && w.volume > 100.0), "{l:?}");
        }
        assert_eq!(std::fs::read(&scan).unwrap(), b"solid scan");
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(odd_size(&c.get(s).unwrap().mesh).is_none() && odd_size(&c.get(s).unwrap().mesh.moved(&DAffine3::from_scale(DVec3::splat(0.1)))).is_some());
    }
}
