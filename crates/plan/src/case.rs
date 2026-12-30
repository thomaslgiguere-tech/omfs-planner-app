//! The case: everything the plan holds. A value like any other: copying it is cheap (surfaces are shared), so the
//! undo list simply keeps former cases.
use crate::json::{Data, Json};
use crate::{choices, record};
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::volume::Volume;
use kernel::{Mesh, Progress};
use std::collections::BTreeMap;
use std::sync::Arc;

pub type Id = u32;

choices! {
    /// What an object is: its colour and its first lock. Never what may be done with it.
    pub enum Role {
        Other = "Autre", Bone = "Os", Teeth = "Dents", Scan = "Empreinte (scan)", Nerve = "Nerf", Skin = "Peau", Airway = "Voies aériennes",
        Segment = "Segment", Guide = "Guide", Splint = "Splint", Model = "Modèle", Screw = "Vis", Part = "Pièce de travail", Analysis = "Analyse",
    }
}

impl Role {
    pub fn color(self) -> [f32; 4] {
        match self {
            Role::Bone => [0.90, 0.84, 0.70, 1.0], Role::Teeth => [0.55, 0.75, 0.95, 1.0], Role::Scan => [0.95, 0.60, 0.60, 1.0], Role::Nerve => [0.95, 0.85, 0.20, 1.0],
            Role::Skin => [0.85, 0.68, 0.58, 1.0], Role::Airway => [0.45, 0.75, 1.0, 0.6], Role::Segment => [0.55, 0.85, 0.55, 1.0], Role::Guide => [0.95, 0.70, 0.30, 1.0],
            Role::Splint => [0.70, 0.90, 0.95, 1.0], Role::Model => [0.85, 0.85, 0.80, 1.0], Role::Screw => crate::params::SCREW_COLOUR, Role::Part => [0.35, 0.65, 1.0, 0.6],
            Role::Analysis => [1.0, 0.1, 0.1, 1.0], Role::Other => [0.6, 0.6, 0.6, 1.0],
        }
    }
    pub fn locked(self) -> bool { matches!(self, Role::Bone | Role::Teeth | Role::Nerve | Role::Skin | Role::Airway) }

    /// From a file's name. Words shorter than four letters must stand alone ("os" is not in "position").
    pub fn of_file(name: &str) -> Role {
        const WORDS: [(Role, &[&str]); 5] = [
            (Role::Scan, &["scan", "empreinte", "intraoral", "ios", "arcade", "upperjaw", "lowerjaw", "arch"]),
            (Role::Nerve, &["nerve", "nerf", "canal", "ian"]),
            (Role::Skin, &["skin", "peau", "soft", "tissu", "tissue"]),
            (Role::Teeth, &["teeth", "tooth", "dent", "dents"]),
            (Role::Bone, &["bone", "os", "mandible", "mandibule", "maxilla", "maxillaire", "skull", "crane", "crâne", "ramus"]),
        ];
        let stem = name.rsplit_once('.').map_or(name, |x| x.0).to_lowercase();
        let words: Vec<&str> = stem.split(|c: char| !c.is_alphanumeric()).collect();
        WORDS.iter().find(|(_, l)| l.iter().any(|k| if k.chars().count() < 4 { words.contains(k) } else { stem.contains(k) })).map_or(Role::Other, |x| x.0)
    }
}

/// A surface shared by the cases of the undo list. In a file: its number, the triangles are stored beside.
#[derive(Clone)]
pub struct Shape(pub Arc<Mesh>);
/// The CBCT, shared the same way.
#[derive(Clone)]
pub struct Scan(pub Arc<Volume>);

thread_local! { // filled by file.rs while a case is read
    pub(crate) static SHAPES: std::cell::RefCell<BTreeMap<u64, Shape>> = const { std::cell::RefCell::new(BTreeMap::new()) };
    pub(crate) static SCAN: std::cell::RefCell<Option<Scan>> = const { std::cell::RefCell::new(None) };
}

impl PartialEq for Shape { fn eq(&self, o: &Self) -> bool { self.0.uid == o.0.uid } }
impl std::fmt::Debug for Shape { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Shape({})", self.0.tris.len()) } }
impl std::ops::Deref for Shape { type Target = Mesh; fn deref(&self) -> &Mesh { &self.0 } }
impl From<Mesh> for Shape { fn from(m: Mesh) -> Self { Shape(Arc::new(m)) } }
impl Default for Shape { fn default() -> Self { Mesh::new(vec![], vec![]).into() } }
impl Data for Shape {
    fn save(&self) -> Json { Json::Num(self.0.uid as f64) }
    fn load(j: &Json) -> Result<Self, String> { let k = u64::load(j)?; SHAPES.with_borrow(|s| s.get(&k).cloned()).ok_or_else(|| format!("surface {k} absente du fichier")) }
}
impl PartialEq for Scan { fn eq(&self, o: &Self) -> bool { Arc::ptr_eq(&self.0, &o.0) } }
impl std::fmt::Debug for Scan { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Scan({:?})", self.0.size) } }
impl std::ops::Deref for Scan { type Target = Volume; fn deref(&self) -> &Volume { &self.0 } }
impl Data for Scan {
    fn save(&self) -> Json { Json::Bool(true) }
    fn load(_: &Json) -> Result<Self, String> { SCAN.with_borrow(|s| s.clone()).ok_or_else(|| "radiographies absentes du fichier".into()) }
}

record! {
    pub struct Object {
        pub id: Id = 0,
        pub name: String = String::new(),
        pub role: Role = Role::Other,
        pub color: [f32; 4] = Role::Other.color(),
        pub visible: bool = true,
        /// Cannot be clicked, moved or sculpted.
        pub locked: bool = false,
        pub mesh: Shape = Shape::default(),
        pub pose: DAffine3 = DAffine3::IDENTITY,
        /// What made it, when an operation did: redoing the operation replaces it.
        pub made_by: String = String::new(),
        /// The object it was made from, or works for.
        pub of: Option<Id> = None,
        pub movement: Option<crate::movement::Movement> = None,
        /// Protection and visible zones, drawn on the vertices (empty: none).
        pub zones: crate::case::Zones = Zones::default(),
        /// A printed part: what it starts from and what is done to it (`mesh` is the result).
        pub part: Option<crate::parts::Part> = None,
        /// Anything a tool wants to remember about it.
        pub note: Json = Json::Null,
    }
}

/// One number per vertex, shared (sculpt mask: 1 = protected). In a file: packed text.
#[derive(Clone, Default)]
pub struct Zones(pub Arc<Vec<f32>>);
impl PartialEq for Zones { fn eq(&self, o: &Self) -> bool { Arc::ptr_eq(&self.0, &o.0) || self.0 == o.0 } }
impl std::fmt::Debug for Zones { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Zones({})", self.0.len()) } }
impl Data for Zones {
    // Runs of equal values, in hundredths: masks are mostly flat.
    fn save(&self) -> Json {
        Json::Str(self.0.chunk_by(|a, b| (a * 100.0).round() == (b * 100.0).round()).map(|c| format!("{}x{}", (c[0] * 100.0).round(), c.len())).collect::<Vec<_>>().join(" "))
    }
    fn load(j: &Json) -> Result<Self, String> {
        let mut out = vec![];
        for run in j.text().unwrap_or("").split_whitespace() {
            let (v, n) = run.split_once('x').and_then(|(v, n)| Some((v.parse::<f32>().ok()?, n.parse::<usize>().ok()?))).ok_or("zones illisibles")?;
            if out.len() + n > 1 << 30 { return Err("zones illisibles".into()); }
            out.extend(std::iter::repeat_n(v / 100.0, n));
        }
        Ok(Zones(Arc::new(out)))
    }
}

impl Object {
    pub fn world(&self, p: Vec3) -> DVec3 { self.pose.transform_point3(p.as_dvec3()) }
    /// Its box along the patient's axes, where it stands.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let m: kernel::glam::Affine3A = kernel::glam::Affine3A::from_mat4(self.pose.as_affine3().into());
        let (lo, hi) = self.mesh.verts.iter().fold((kernel::glam::Vec3::INFINITY, kernel::glam::Vec3::NEG_INFINITY), |(l, h), v| { let p = m.transform_point3(*v); (l.min(p), h.max(p)) });
        (lo.as_dvec3(), hi.as_dvec3())
    }
    pub fn center(&self) -> DVec3 { self.world(self.mesh.center()) }
    /// Its surface where it is now, in patient coordinates.
    pub fn placed(&self) -> Mesh { self.mesh.moved(&self.pose) }
    /// The same before holes and texts.
    pub fn placed_base(&self) -> Mesh { crate::parts::base(self).moved(&self.pose) }
    /// Nearest point of its surface to a patient point, and the outside direction there.
    pub fn nearest(&self, p: DVec3) -> (DVec3, DVec3) {
        let n = self.mesh.nearest(self.pose.inverse().transform_point3(p).as_vec3());
        (self.world(n.point), self.pose.transform_vector3(self.mesh.outward(&n).as_dvec3()).normalize_or_zero())
    }
}

record! { pub struct Landmark { pub at: DVec3 = DVec3::ZERO, pub ai: bool = false, pub on: Option<Id> = None } }
record! { pub struct Measure { pub a: DVec3 = DVec3::ZERO, pub b: DVec3 = DVec3::ZERO } }

record! {
    pub struct Case {
        pub name: String = String::new(),
        pub next: Id = 1,
        pub objects: Vec<Object> = vec![],
        pub scan: Option<Scan> = None,
        /// A segmentation being checked. Never in the file.
        pub seg: Option<crate::seg::Seg> = None,
        /// The mandible redrawn from the CBCT, and what it was before.
        pub fit: Option<crate::fit::Fit> = None,
        /// The skin and the airway taken from the CBCT.
        pub tissue: Option<crate::tissue::Tissue> = None,
        pub landmarks: BTreeMap<String, Landmark> = BTreeMap::new(),
        /// Axes of the clinical frame: columns left, posterior, up; origin at nasion.
        pub frame: Option<DAffine3> = None,
        pub measures: Vec<Measure> = vec![],
        pub registrations: Vec<crate::registration::Registration> = vec![],
        pub fused: Vec<crate::registration::Fused> = vec![],
        pub genio: crate::genio::Genio = Default::default(),
        pub ortho: crate::ortho::Ortho = Default::default(),
        pub occlusion: crate::occlusion::Occlusion = Default::default(),
        pub intermediate: crate::intermediate::Step = Default::default(),
        pub splint: crate::splint::Splints = Default::default(),
        pub guide: crate::guide::Workshop = Default::default(),
        pub model: crate::model::Model = Default::default(),
        pub soft: crate::soft::Soft = Default::default(),
        pub plate: crate::plate::Plate = Default::default(),
        pub writing: crate::parts::Writing = Default::default(),
        pub studio: crate::studio::Studio = Default::default(),
        pub notes: BTreeMap<String, Json> = BTreeMap::new(),
    }
}

impl Case {
    pub fn get(&self, id: Id) -> Option<&Object> { self.objects.iter().find(|o| o.id == id) }
    pub fn get_mut(&mut self, id: Id) -> Option<&mut Object> { self.objects.iter_mut().find(|o| o.id == id) }
    pub fn at(&self, id: Option<Id>) -> Option<&Object> { id.and_then(|i| self.get(i)) }
    pub fn need(&self, id: Option<Id>, what: &str) -> Result<&Object, String> { self.at(id).ok_or_else(|| format!("Choisissez d'abord {what}")) }
    pub fn named(&self, name: &str) -> Option<&Object> { self.objects.iter().find(|o| o.name == name) }
    pub fn of_role(&self, role: Role) -> impl Iterator<Item = &Object> { self.objects.iter().filter(move |o| o.role == role) }
    pub fn made_by(&self, by: &str) -> Option<&Object> { self.objects.iter().find(|o| o.made_by == by) }

    pub fn free_name(&self, name: &str) -> String {
        if self.named(name).is_none() { return name.into(); }
        (2..).map(|k| format!("{name} {k}")).find(|n| self.named(n).is_none()).unwrap()
    }

    pub fn add(&mut self, name: &str, role: Role, mesh: impl Into<Shape>) -> &mut Object {
        let o = Object { id: self.next, name: self.free_name(name), role, color: role.color(), locked: role.locked(), mesh: mesh.into(), ..Default::default() };
        self.next += 1;
        self.objects.push(o);
        self.objects.last_mut().unwrap()
    }

    /// Replace what the same operation made before (its place in the list is kept), or add it.
    pub fn put(&mut self, by: &str, name: &str, role: Role, mesh: impl Into<Shape>) -> &mut Object {
        if let Some(k) = self.objects.iter().position(|o| o.made_by == by) {
            let o = &mut self.objects[k];
            (o.mesh, o.pose, o.visible, o.zones, o.part) = (mesh.into(), DAffine3::IDENTITY, true, Zones::default(), None);
            return o;
        }
        let o = self.add(name, role, mesh);
        o.made_by = by.into();
        o
    }

    pub fn remove(&mut self, id: Id) {
        crate::movement::release(self, id);
        crate::occlusion::forget(self, id);
        crate::guide::forget(self, id);
        self.studio.forms.retain(|f| f.object != id);
        self.studio.straps.retain(|s| s.object != id);
        self.studio.wraps.retain(|w| w.object != id);
        crate::swap::forget(self, id);
        crate::fit::forget(self, id);
        self.objects.retain(|o| o.id != id);
        self.registrations.retain(|r| r.scan != id);
        self.fused.retain(|f| f.teeth != id);
        self.splint.made.retain(|m| m.id != id);
        self.splint.cover.retain(|c| c.on != id);
        for o in &mut self.objects {
            if let Some(m) = &mut o.movement { m.followers.retain(|f| f.0 != id); }
        }
    }
    pub fn remove_made(&mut self, by: &str) { while let Some(id) = self.made_by(by).map(|o| o.id) { self.remove(id); } }

    pub fn mark(&self, id: &str) -> Option<DVec3> { self.landmarks.get(id).map(|l| l.at) }

    /// (left, posterior, up): the clinical frame's once built, else the patient's.
    pub fn axes(&self) -> [DVec3; 3] { self.frame.map_or([DVec3::X, DVec3::Y, DVec3::Z], |f| [f.matrix3.x_axis, f.matrix3.y_axis, f.matrix3.z_axis]) }
}

/// A case and its history.
#[derive(Clone)]
pub struct Handed { pub case: Case, pub undo: Vec<(String, Case)>, pub redo: Vec<(String, Case)> }

/// The open case and its history.
pub struct Editor {
    pub case: Case,
    undo: Vec<(String, Case)>,
    redo: Vec<(String, Case)>,
    /// A drag or a slider in progress: its changes are one step.
    holding: bool,
    /// Goes up at every change: tells the window what to redraw.
    pub version: u64,
    pub saved: u64,
}

const KEPT: usize = 200;

impl Default for Editor { fn default() -> Self { Self::new(Case::default()) } }

impl Editor {
    pub fn new(case: Case) -> Self { Self { case, undo: vec![], redo: vec![], holding: false, version: 1, saved: 1 } }

    /// All of it, to go on in another copy of the application.
    pub fn handed(&self) -> Handed { Handed { case: self.case.clone(), undo: self.undo.clone(), redo: self.redo.clone() } }
    pub fn resumed(h: Handed) -> Self { Self { undo: h.undo, redo: h.redo, ..Self::new(h.case) } }

    /// The only door to a change of the case. If it fails, nothing has changed.
    pub fn edit<T>(&mut self, label: &str, change: impl FnOnce(&mut Case) -> Result<T, String>) -> Result<T, String> {
        let mut next = self.case.clone();
        let out = change(&mut next)?;
        self.commit(label, next);
        Ok(out)
    }

    pub fn commit(&mut self, label: &str, mut next: Case) {
        self.holding = false;
        crate::guide::sync(&mut next);
        crate::plate::sync(&mut next);
        crate::soft::sync(&mut next);
        if next == self.case { return; }
        let before = std::mem::replace(&mut self.case, next);
        self.push(label, before);
    }

    fn push(&mut self, label: &str, before: Case) {
        self.undo.push((label.into(), before));
        if self.undo.len() > KEPT { self.undo.remove(0); }
        self.redo.clear();
        self.version += 1;
    }

    /// Many small changes, one step: from the first call until `release` (or another label).
    pub fn drag(&mut self, label: &str, change: impl FnOnce(&mut Case)) {
        let before = self.case.clone();
        change(&mut self.case);
        crate::soft::sync(&mut self.case);
        if self.case == before { return; }
        if self.holding && self.undo.last().is_some_and(|u| u.0 == label) { self.redo.clear(); self.version += 1; } else { self.push(label, before); }
        self.holding = true;
    }
    /// The skin had to be linked again in the background: bring it up to date, without a step to undo.
    pub fn soften(&mut self) { if crate::soft::sync(&mut self.case) { self.version += 1; } }
    /// The parts are made again once the hand lets go, not at every small change.
    pub fn release(&mut self) { if std::mem::take(&mut self.holding) && crate::guide::sync(&mut self.case) { self.version += 1; } }

    /// Give up the drag in progress.
    pub fn abandon(&mut self) { if self.holding { self.undo(); self.redo.pop(); } }

    fn turn(&mut self, back: bool) -> Option<String> {
        self.holding = false;
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let (label, case) = from.pop()?;
        to.push((label.clone(), std::mem::replace(&mut self.case, case)));
        self.version += 1;
        Some(label)
    }
    pub fn undo(&mut self) -> Option<String> { self.turn(true) }
    pub fn redo(&mut self) -> Option<String> { self.turn(false) }
    pub fn next_undo(&self) -> Option<&str> { self.undo.last().map(|u| u.0.as_str()) }
    pub fn next_redo(&self) -> Option<&str> { self.redo.last().map(|u| u.0.as_str()) }
    pub fn dirty(&self) -> bool { self.version != self.saved }
}

/// A calculation on the case, long or short: changes it, returns what to say. Works in the window, in the background,
/// and without a window.
pub type Action = Box<dyn FnOnce(&mut Case, &Progress) -> Result<String, String> + Send>;

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::shapes::bumpy_ball;

    #[test]
    fn roles_from_names() {
        for (n, r) in [("Upper scan.stl", Role::Scan), ("os.stl", Role::Bone), ("position.stl", Role::Other), ("Canal mandibulaire.stl", Role::Nerve), ("Dents du haut.stl", Role::Teeth), ("Mandibule.stl", Role::Bone)] {
            assert_eq!(Role::of_file(n), r, "{n}");
        }
    }

    #[test]
    fn undo_redo_and_drag() {
        let mut e = Editor::default();
        let id = e.edit("Importer", |c| Ok(c.add("Os", Role::Bone, bumpy_ball(Vec3::ZERO, 4)).id)).unwrap();
        assert!(e.edit("Rater", |c| { c.remove(id); Err::<(), _>("non".into()) }).is_err());
        assert_eq!(e.case.objects.len(), 1);
        for k in 0..10 { e.drag("Couleur", |c| c.get_mut(id).unwrap().color[0] = k as f32 / 10.0); }
        e.release();
        e.drag("Couleur", |c| c.get_mut(id).unwrap().color[0] = 1.0);
        e.release();
        assert_eq!(e.undo().as_deref(), Some("Couleur"));
        assert_eq!(e.case.get(id).unwrap().color[0], 0.9);
        e.undo();
        assert_eq!(e.case.get(id).unwrap().color[0], Role::Bone.color()[0]);
        e.redo(); e.redo();
        assert_eq!(e.case.get(id).unwrap().color[0], 1.0);
        assert!(e.redo().is_none());
        e.undo(); e.undo(); e.undo();
        assert!(e.case.objects.is_empty() && e.undo().is_none());
    }
}
