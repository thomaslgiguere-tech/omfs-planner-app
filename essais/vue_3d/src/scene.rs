//! The case shown: objects, movements, undo, background loading.
use crate::mesh::{self, Mesh};
use crate::sculpt::{Before, Sculpt};
use crate::volume::{self, Volume};
use glam::{Affine3A, Mat3, Quat, Vec3};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub struct Object {
    pub name: String,
    pub color: [f32; 3],
    pub visible: bool,
    pub locked: bool,
    pub mesh: Mesh,
    pub pose: Affine3A,
    /// A copy being sculpted: its surface replaces `mesh`.
    pub sculpt: Option<Box<Sculpt>>,
}

impl Object {
    pub fn pivot(&self) -> Vec3 { self.pose.transform_point3((self.mesh.min + self.mesh.max) / 2.0) }

    pub fn hit(&self, origin: Vec3, dir: Vec3) -> Option<f32> {
        let inv = self.pose.inverse();
        let (o, d) = (inv.transform_point3(origin), inv.transform_vector3(dir));
        match &self.sculpt { Some(s) => s.hit(o, d, false).map(|h| h.0), None => self.mesh.hit(o, d) }
    }

    /// Section by the world plane n . p = d, in world coordinates.
    pub fn section(&self, n: Vec3, d: f32) -> Vec<[Vec3; 2]> {
        let local_n = self.pose.inverse().transform_vector3(n);
        let d = d - n.dot(self.pose.translation.into());
        let mut s = match &self.sculpt { Some(s) => mesh::section(&s.pos, &s.tris, local_n, d), None => self.mesh.section(local_n, d) };
        if self.pose != Affine3A::IDENTITY { s.iter_mut().flatten().for_each(|p| *p = self.pose.transform_point3(*p)); }
        s
    }
}

/// One thing to undo.
enum Step { Pose(usize, Affine3A), Stroke(usize, Vec<Before>) }

#[derive(Default)]
pub struct Scene {
    pub objects: Vec<Object>,
    pub volume: Option<Volume>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl Scene {
    /// Centre and radius of what is visible.
    pub fn bounds(&self) -> (Vec3, f32) {
        let mut b = (Vec3::MAX, Vec3::MIN);
        for o in self.objects.iter().filter(|o| o.visible) {
            for c in 0..8 {
                let p = Vec3::select(glam::BVec3::new(c & 1 > 0, c & 2 > 0, c & 4 > 0), o.mesh.min, o.mesh.max);
                let p = o.pose.transform_point3(p);
                b = (b.0.min(p), b.1.max(p));
            }
        }
        if b.0.x > b.1.x {
            let Some(v) = &self.volume else { return (Vec3::ZERO, 100.0) };
            b = v.corners().iter().fold(b, |b, p| (b.0.min(*p), b.1.max(*p)));
        }
        ((b.0 + b.1) / 2.0, (b.1 - b.0).length() / 2.0)
    }

    /// First visible surface along a ray: (object, world point).
    pub fn pick(&self, origin: Vec3, dir: Vec3) -> Option<(usize, Vec3)> {
        self.objects.iter().enumerate().filter(|(_, o)| o.visible)
            .filter_map(|(i, o)| o.hit(origin, dir).map(|t| (i, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, t)| (i, origin + dir * t))
    }

    pub fn commit(&mut self, i: usize, before: Affine3A) {
        if self.objects[i].pose != before { self.undo.push(Step::Pose(i, before)); self.redo.clear(); }
    }

    /// End of a brush stroke.
    pub fn commit_stroke(&mut self, i: usize) {
        let before = self.objects[i].sculpt.as_mut().unwrap().finish();
        if !before.is_empty() { self.undo.push(Step::Stroke(i, before)); self.redo.clear(); }
    }

    pub fn undo(&mut self, redo: bool) {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        match from.pop() {
            Some(Step::Pose(i, pose)) => to.push(Step::Pose(i, std::mem::replace(&mut self.objects[i].pose, pose))),
            Some(Step::Stroke(i, b)) => to.push(Step::Stroke(i, self.objects[i].sculpt.as_mut().unwrap().swap(&b))),
            None => {}
        }
    }
}

/// Turn a pose by `q` about a world point, then move it.
pub fn moved(pose: Affine3A, pivot: Vec3, q: Quat, t: Vec3) -> Affine3A {
    let r = Mat3::from_quat(q);
    Affine3A::from_mat3_translation(r * Mat3::from(pose.matrix3), r * (Vec3::from(pose.translation) - pivot) + pivot + t)
}

/// Colours of the add-on's roles, visible and locked at first.
fn role(name: &str) -> ([f32; 3], bool, bool) {
    let n = name.to_lowercase();
    let has = |k: &[&str]| k.iter().any(|k| n.contains(k));
    if has(&["scan", "empreinte"]) { ([0.95, 0.60, 0.60], true, false) }
    else if has(&["canal", "nerf"]) { ([0.95, 0.85, 0.20], true, true) }
    else if has(&["teeth", "dents"]) { ([0.55, 0.75, 0.95], true, true) }
    else if has(&["peau"]) { ([0.85, 0.68, 0.58], false, true) }
    else if has(&["voies"]) { ([0.45, 0.75, 1.00], false, true) }
    else if has(&["vertebres", "base_crane"]) { ([0.75, 0.72, 0.66], false, true) }
    else if has(&["segment"]) { ([0.55, 0.85, 0.55], true, false) }
    else { ([0.90, 0.84, 0.70], true, true) }
}

pub fn object(name: String, mesh: Mesh) -> Object {
    let (color, visible, locked) = role(&name);
    Object { name, color, visible, locked, mesh, pose: Affine3A::IDENTITY, sculpt: None }
}

pub enum Loaded { Object(Box<Object>), Copy(Box<Object>, usize), Volume(Box<Volume>), Note(String), Done }

pub struct Loader { pub rx: Receiver<Loaded>, tx: Sender<Loaded>, pub pending: usize }

impl Loader {
    pub fn new() -> Self { let (tx, rx) = channel(); Self { rx, tx, pending: 0 } }

    /// STL files, a .nrrd, a folder (searched for STL and one DICOM series). Read only.
    pub fn open(&mut self, path: PathBuf, wake: impl Fn() + Send + 'static) {
        let tx = self.tx.clone();
        self.pending += 1;
        std::thread::spawn(move || {
            let send = |l| { let _ = tx.send(l); wake(); };
            for item in find(&path) {
                let t = Instant::now();
                let name = item.file_stem().unwrap_or_default().to_string_lossy().to_string();
                match load(&item) {
                    Ok(l) => {
                        eprintln!("lu en {:.2} s : {}", t.elapsed().as_secs_f32(), match &l {
                            Loaded::Object(o) => format!("{} triangles", o.mesh.tris().len()),
                            Loaded::Volume(v) => format!("CBCT {:?}", v.size),
                            _ => String::new() });
                        send(l)
                    }
                    Err(e) => send(Loaded::Note(format!("{name} : {e}"))),
                }
            }
            send(Loaded::Done);
        });
    }

    /// A free copy to sculpt. The original is only read.
    pub fn copy(&mut self, from: usize, o: &Object, wake: impl Fn() + Send + 'static) {
        self.pending += 1;
        let (tx, name, color, pose) = (self.tx.clone(), format!("{} (copie)", o.name), o.color, o.pose);
        let (verts, tris) = match &o.sculpt { Some(s) => (s.pos.clone(), s.tris.clone()), None => (o.mesh.verts().to_vec(), o.mesh.tris().to_vec()) };
        std::thread::spawn(move || {
            let sculpt = Some(Box::new(Sculpt::new(&verts, &tris)));
            match Mesh::new(verts, tris) {
                Ok(mesh) => { let _ = tx.send(Loaded::Copy(Box::new(Object { name, color, visible: true, locked: false, mesh, pose, sculpt }), from)); }
                Err(e) => { let _ = tx.send(Loaded::Note(e)); }
            }
            let _ = tx.send(Loaded::Done);
            wake();
        });
    }

    pub fn synthetic(&mut self, n: usize) {
        self.pending += 1;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let c = Vec3::new(90.0, 80.0, 75.0);
            let _ = tx.send(Loaded::Object(Box::new(object("Os synthétique".into(), mesh::bumpy_ball(c, n)))));
            let _ = tx.send(Loaded::Object(Box::new(object("Segment synthétique".into(), mesh::cylinder(c - Vec3::Y * 34.0, Vec3::X, 6.0, 40.0)))));
            let _ = tx.send(Loaded::Volume(Box::new(volume::synthetic(c, 300, 0.3))));
            let _ = tx.send(Loaded::Done);
        });
    }
}

fn is_dicom(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dcm")) }

fn find(path: &Path) -> Vec<PathBuf> {
    if !path.is_dir() { return vec![path.into()]; }
    let mut out = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    if entries.iter().any(|p| is_dicom(p)) { out.push(path.into()); }
    for p in entries {
        if p.is_dir() { out.extend(find(&p)); }
        else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl")) { out.push(p); }
    }
    out
}

fn load(path: &Path) -> Result<Loaded, String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if path.is_dir() || ext == "dcm" { return dicom(path).map(|v| Loaded::Volume(Box::new(v))); }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    match ext.as_str() {
        "stl" => Ok(Loaded::Object(Box::new(object(name, mesh::read_stl(&bytes)?)))),
        "nrrd" => Ok(Loaded::Volume(Box::new(volume::read_nrrd(&bytes)?))),
        _ => Err("format non pris en charge dans cet essai".into()),
    }
}

/// The add-on's own reader (Python) writes a temporary volume, deleted as soon as it is read.
fn dicom(path: &Path) -> Result<Volume, String> {
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../omfs-planner/segmentation");
    let out = std::env::temp_dir().join(format!("vue_3d_{}.nrrd", std::process::id()));
    let run = std::process::Command::new(tools.join(".venv/bin/python")).arg(tools.join("dicom_to_nrrd.py")).arg(path).arg("--sortie").arg(&out).output();
    let read = std::fs::read(&out);
    let _ = std::fs::remove_file(&out);
    let run = run.map_err(|e| format!("lecteur DICOM introuvable ({e})"))?;
    if !run.status.success() { return Err("lecture DICOM échouée".into()); }
    volume::read_nrrd(&read.map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_are_exact_and_undone_exactly() {
        let mut s = Scene { objects: vec![object("Segment".into(), mesh::cylinder(Vec3::splat(80.0), Vec3::X, 5.0, 20.0))], ..Default::default() };
        let start = s.objects[0].pose;
        let pivot = s.objects[0].pivot();
        for k in 0..50 {
            let before = s.objects[0].pose;
            s.objects[0].pose = moved(before, s.objects[0].pivot(), Quat::from_rotation_y(0.1 * k as f32), Vec3::new(0.3, -0.7, 1.1));
            s.commit(0, before);
        }
        let end = s.objects[0].pose;
        assert!((s.objects[0].pivot() - pivot - Vec3::new(15.0, -35.0, 55.0)).length() < 1e-3);
        for _ in 0..50 { s.undo(false); }
        assert_eq!(s.objects[0].pose, start);
        for _ in 0..50 { s.undo(true); }
        assert_eq!(s.objects[0].pose, end);
    }

    #[test]
    fn section_and_pick_follow_the_movement() {
        let mut o = object("Segment".into(), mesh::cylinder(Vec3::ZERO, Vec3::Z, 5.0, 40.0));
        o.pose = moved(o.pose, Vec3::ZERO, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(100.0, 0.0, 0.0));
        assert!(o.section(Vec3::Y, 10.0).iter().flatten().all(|p| (p.y - 10.0).abs() < 1e-3 && ((p.x - 100.0).hypot(p.z) - 5.0).abs() < 0.01));
        assert!((o.hit(Vec3::new(100.0, 0.0, 50.0), Vec3::NEG_Z).unwrap() - 45.0).abs() < 1e-3);
    }
}
