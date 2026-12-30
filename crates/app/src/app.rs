//! The state of the window, long calculations in the background, files, sculpting.
use crate::camera::Camera;
use crate::decor::Decor;
use crate::gpu::{Gpu, GpuMesh, Line, Target};
use crate::grab::Grab;
use crate::tools::Tool;
use crate::view::{Dial, Drag};
use eframe::egui::{self, Modifiers, Rect};
use eframe::egui_wgpu::RenderState;
use kernel::glam::{Vec2, Vec3};
use kernel::sculpt::{Before, Brush, Sculpt};
use kernel::Progress;
use plan::case::{Action, Case, Editor, Id, Object, Shape, Zones};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::Instant;

/// The panels, in the add-on's order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Section { Case, Seg, Objects, View, Analysis, Registration, Landmarks, Frame, Genio, GenioMove, Ortho, Lefort, Condyle, Intermediate, Ceph, Occlusion, Splint, Model, Text, Guide, Create, Print, Assistant }
impl Section { pub const ALL: [Section; 23] = { use Section::*; [Case, Seg, Objects, View, Analysis, Registration, Landmarks, Frame, Genio, GenioMove, Ortho, Lefort, Condyle, Intermediate, Ceph, Occlusion, Splint, Model, Text, Guide, Create, Print, Assistant] }; }

plan::choices! {
    /// Parts of the application one can do without. What is not in one of them is always there.
    pub enum Module { Genio = "Génioplastie", Ortho = "Orthognathique", Occlusion = "Occlusion et splints", Model = "Modèles imprimés", Guide = "Guides et atelier" }
}
impl Section {
    /// It is there as long as one of these is on; none: always.
    pub fn modules(self) -> &'static [Module] {
        use Section::*;
        match self {
            Genio | GenioMove => &[Module::Genio],
            Ortho | Lefort | Condyle | Ceph => &[Module::Ortho],
            Registration | Intermediate | Occlusion | Splint => &[Module::Occlusion],
            Model => &[Module::Model],
            // The surgical guide goes with the bone cuts; the free workshop stands alone.
            Guide => &[Module::Genio, Module::Ortho],
            Text => &[Module::Guide, Module::Genio, Module::Ortho, Module::Model, Module::Occlusion],
            Create => &[Module::Guide],
            Case | Seg | Objects | View | Analysis | Landmarks | Frame | Print | Assistant => &[],
        }
    }
}

pub enum After { Commit, Opened(PathBuf), Recovered(Option<PathBuf>), Saved(PathBuf, u64) }
pub struct Job { pub label: String, pub progress: Arc<Progress>, rx: Receiver<Result<(Case, String), String>>, pub started: Instant, after: After }

/// Files chosen in the computer's own window, and what to do with them.
pub type Chosen = Box<dyn FnOnce(&mut App, Vec<PathBuf>) + Send>;

/// The object under the brushes: strokes are undone one by one, then the whole becomes one step.
/// Or the zone being painted on an object whose shape is never touched.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint { Crowns, Guide, Area }
impl Paint {
    pub fn color(self) -> [f32; 4] { match self { Paint::Crowns => [1.0, 0.45, 0.1, 1.0], Paint::Guide => [0.2, 0.75, 0.55, 1.0], Paint::Area => [0.65, 0.35, 0.95, 1.0] } }
    fn label(self) -> &'static str { match self { Paint::Crowns => "Peindre les couronnes", Paint::Guide => "Peindre la zone du guide", Paint::Area => "Peindre la zone à modifier" } }
    /// A part is painted as it is under its sleeves and holes.
    fn mesh(self, o: &Object) -> &Shape { if self == Paint::Area { plan::parts::base(o) } else { &o.mesh } }
    fn get(self, c: &Case, id: Id) -> Zones { match self { Paint::Crowns => plan::registration::of(c, id).crowns, Paint::Guide => plan::guide::zone(c, id), Paint::Area => plan::guide::area_of(c, id) } }
    fn set(self, c: &mut Case, id: Id, z: Zones) { match self { Paint::Crowns => plan::registration::of_mut(c, id).crowns = z, Paint::Guide => { c.guide.source = Some(id); plan::guide::set_zone(c, id, z) }, Paint::Area => plan::guide::set_area(c, id, z) } }
}

pub struct Session { pub id: Id, pub paint: Option<Paint>, pub sculpt: Sculpt, pub gpu: GpuMesh, pub undo: Vec<Vec<Before>>, pub redo: Vec<Vec<Before>>, pub epoch: u64 }

/// What the brush did, ready to go into the case.
pub struct Strokes { id: Id, paint: Option<Paint>, mesh: Option<kernel::Mesh>, mask: Vec<f32> }

impl Session {
    pub fn strokes(&self, c: &Case) -> Strokes {
        let none = Strokes { id: self.id, paint: self.paint, mesh: None, mask: vec![] };
        let Some(o) = c.get(self.id) else { return none };
        let m = match self.paint { Some(p) => p.mesh(o), None => plan::parts::base(o) };
        let mut mask = vec![0.0; m.verts.len()];
        for (new, old) in self.sculpt.order.iter().enumerate() { mask[*old as usize] = self.sculpt.mask[new]; }
        if self.paint.is_some() { return Strokes { mask, ..none }; }
        let mut verts = m.verts.clone();
        for (new, old) in self.sculpt.order.iter().enumerate() { verts[*old as usize] = self.sculpt.pos[new]; }
        Strokes { mesh: (verts != m.verts).then(|| kernel::Mesh::new(verts, m.tris.clone())), mask, ..none }
    }
}
impl Strokes {
    pub fn apply(self, c: &mut Case) -> Result<(), String> {
        let mask = self.mask;
        if let Some(what) = self.paint { what.set(c, self.id, Zones(Arc::new(mask))); return Ok(()); }
        // Protected of itself, nothing painted by hand: found again next time, and nothing stays dark in the meantime.
        let usual = plan::swap::protected(c, self.id).is_some_and(|z| *z.0 == mask);
        let Some(o) = c.get_mut(self.id) else { return Ok(()) };
        // No protection left on a guide: that was chosen, and is kept.
        let chosen = matches!(o.role, plan::case::Role::Guide | plan::case::Role::Splint);
        o.zones = if chosen || !usual && mask.iter().any(|m| *m > 0.0) { Zones(Arc::new(mask)) } else { Zones::default() };
        if let Some(m) = self.mesh { plan::guide::by_hand(c, self.id); plan::parts::set_base(c, self.id, Shape::from(m))?; }
        Ok(())
    }
}

/// Region under the brush.
#[derive(Clone, Copy)]
pub struct Zone { pub centre: Vec3, pub radius: f32 }

#[derive(Default)]
pub struct Pane { pub target: Option<Target>, pub id: Option<egui::TextureId>, pub rect: Option<Rect>, pub dirty: bool }

pub struct Note { pub text: String, pub bad: bool, pub at: Instant }

/// What the view shows besides the objects.
pub struct Show { pub slices: bool, pub planes_3d: [bool; 3], pub landmarks: bool, pub wire: bool, pub table: bool, pub handles: bool }

pub struct App {
    pub ctx: egui::Context,
    pub state: RenderState,
    pub gpu: Gpu,
    pub editor: Editor,
    pub path: Option<PathBuf>,
    /// Surfaces on the graphics card, and the last frame that used them.
    pub meshes: HashMap<(u64, usize), (GpuMesh, u64)>,
    pub frame: u64,
    scan: usize,
    seen: (u64, bool),
    pub cam: Camera,
    pub anim: Option<(Camera, Camera, Instant)>,
    pub panes: [Pane; 4], // axial, sagittal, coronal, 3D
    pub cursor: Vec3,
    pub window: (f32, f32),
    pub zoom: [f32; 3], // mm per point, 0 = fitted
    pub full: crate::view::Full,
    pub pan: [Vec2; 3],
    pub contours: [(Option<(f32, u64, u64)>, Vec<Line>); 3],
    /// The object being worked on.
    pub selected: Option<Id>,
    pub grab: Option<Grab>,
    pub drag: Option<Drag>,
    pub pointer: Vec2,
    pub wheel_rest: f32,
    pub ended: Option<Instant>,
    pub coasting: bool,
    pub mods: Modifiers,
    pub tool: Tool,
    pub open: BTreeSet<Section>,
    /// The panel in use: only its helpers are drawn.
    pub active: Section,
    pub show: Show,
    pub decor: Decor,
    pub brush: Option<Brush>,
    pub session: Option<Session>,
    pub brush_radius: f32,
    pub strength: [f32; 6],
    pub surface_reach: bool,
    pub resize: Option<Dial>,
    pub zone: Option<Zone>,
    pub job: Option<Job>,
    pub snap: crate::snapshot::Snap,
    pub chosen: (Sender<(Chosen, Vec<PathBuf>)>, Receiver<(Chosen, Vec<PathBuf>)>),
    pub notes: Vec<Note>,
    check: Receiver<Vec<String>>,
    /// The cutting engine's own check at start: `Some(empty)` = right.
    pub engine: Option<Vec<String>>,
    pub isolated: Option<Vec<(Id, bool)>>,
    pub ui: crate::panels::Ui,
    waiting: Vec<PathBuf>,
    pub remote: crate::remote::Remote,
    pub dropped_test: Vec<PathBuf>,
    title: String,
    pub recover: crate::recover::Recover,
    pub refresh: crate::refresh::Refresh,
    /// Modules put away.
    pub off: Vec<Module>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> Self {
        let state = cc.wgpu_render_state.clone().expect("wgpu");
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        crate::widgets::style(&cc.egui_ctx);
        let (tx, check) = channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || { let _ = tx.send(kernel::solid::self_check()); ctx.request_repaint(); });
        Self {
            ctx: cc.egui_ctx.clone(), gpu: Gpu::new(state.device.clone(), state.queue.clone(), crate::gpu::storage(&state.adapter)), state, editor: Editor::default(), path: None, meshes: HashMap::new(), frame: 0, scan: 0, seen: (0, false),
            cam: Camera::new(), anim: None, panes: Default::default(), cursor: Vec3::ZERO, window: (4000.0, 1000.0), zoom: [0.0; 3], full: Default::default(), pan: [Vec2::ZERO; 3], contours: Default::default(),
            selected: None, grab: None, drag: None, pointer: Vec2::ZERO, wheel_rest: 0.0, ended: None, coasting: false, mods: Modifiers::NONE, tool: Tool::None,
            open: [Section::Case, Section::Objects, Section::View].into(), active: Section::Case,
            show: Show { slices: true, planes_3d: [false; 3], landmarks: false, wire: false, table: true, handles: false }, decor: Decor::default(),
            brush: None, session: None, brush_radius: 25.0, strength: Brush::ALL.map(Brush::strength), surface_reach: false, resize: None, zone: None,
            job: None, snap: Default::default(), chosen: channel(), notes: vec![], check, engine: None, isolated: None, ui: Default::default(), waiting: files, remote: Default::default(), dropped_test: vec![], recover: Default::default(), refresh: crate::refresh::Refresh::new(&cc.egui_ctx), title: String::new(), off: services::system::settings().get("modules_off").list().iter().filter_map(|j| plan::json::Data::load(j).ok()).collect(),
        }
    }

    pub fn case(&self) -> &Case { &self.editor.case }
    pub fn redraw(&mut self) { self.panes.iter_mut().for_each(|p| p.dirty = true); self.ctx.request_repaint(); }
    pub fn object(&self) -> Option<&Object> { self.case().at(self.selected) }
    pub fn go(&mut self, to: Camera) { self.anim = Some((self.cam, to, Instant::now())); self.ctx.request_repaint(); }

    pub fn say(&mut self, text: impl Into<String>) { let t = text.into(); let bad = t.starts_with('⚠'); self.note(t, bad); }
    pub fn warn(&mut self, text: impl Into<String>) { self.note(text.into(), true); }
    fn note(&mut self, text: String, bad: bool) {
        if text.is_empty() { return; }
        let text = crate::more::comma(text.trim_start_matches(['⚠', ' ']).into()); // no such sign in the font
        self.notes.retain(|n| n.text != text);
        self.notes.push(Note { text, bad, at: Instant::now() });
        self.ctx.request_repaint_after(std::time::Duration::from_secs(8));
    }

    // --- Changing the case

    /// A short change, done at once.
    pub fn now<T>(&mut self, label: &str, change: impl FnOnce(&mut Case) -> Result<T, String>) -> Option<T> {
        if self.job.is_some() { self.warn("Un calcul est en cours : attendez, ou arrêtez-le"); return None; }
        self.end_sculpt();
        match self.editor.edit(label, change) { Ok(t) => { self.redraw(); Some(t) } Err(e) => { self.warn(e); None } }
    }
    /// The same, and say what it answers.
    pub fn tell(&mut self, label: &str, change: impl FnOnce(&mut Case) -> Result<String, String>) -> bool {
        let said = self.now(label, change);
        let done = said.is_some();
        if let Some(t) = said { self.say(t); }
        done
    }

    /// A slider or a drag: many changes, one step.
    pub fn slide(&mut self, label: &str, change: impl FnOnce(&mut Case)) {
        if self.job.is_some() { return; }
        self.end_sculpt();
        self.editor.drag(label, change);
        self.redraw();
    }

    /// A calculation of its own, on a copy of the case, in the background.
    pub fn run(&mut self, label: &str, action: Action) { self.launch(label, action, After::Commit); }

    pub fn launch(&mut self, label: &str, action: Action, after: After) {
        if self.job.is_some() { self.warn("Un calcul est en cours : attendez, ou arrêtez-le"); return; }
        self.end_sculpt();
        self.editor.release();
        let (tx, rx) = channel();
        let progress = Arc::new(Progress::default());
        let (p, ctx, mut case) = (progress.clone(), self.ctx.clone(), self.case().clone());
        let known: BTreeSet<u64> = case.objects.iter().map(|o| o.mesh.uid).collect();
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let said = action(&mut case, &p)?;
                p.check()?;
                // Ready for the view and the mouse before the window gets them.
                for o in case.objects.iter().filter(|o| !known.contains(&o.mesh.uid)) { o.mesh.normals(); if !o.mesh.is_empty() { o.mesh.bvh(); } }
                Ok((case, said))
            })).unwrap_or_else(|_| Err("Erreur inattendue dans le calcul : rien n'a changé".into()));
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        self.job = Some(Job { label: label.into(), progress, rx, started: Instant::now(), after });
    }

    fn poll(&mut self) {
        let Some(j) = &self.job else { return };
        match j.rx.try_recv() {
            Ok(out) => {
                let j = self.job.take().unwrap();
                match (out, j.after) {
                    (Ok((case, said)), After::Commit) => {
                        let first = self.case().objects.is_empty() && self.case().scan.is_none();
                        let before: BTreeSet<Id> = self.case().objects.iter().map(|o| o.id).collect();
                        self.editor.commit(&j.label, case);
                        // What was just made is what one works on next.
                        let new = |o: &&plan::case::Object| !before.contains(&o.id) && !o.locked && o.visible;
                        let c = self.case();
                        if let Some(o) = c.at(c.guide.target).filter(new).or_else(|| c.objects.iter().rev().find(new)) { self.selected = Some(o.id); }
                        self.say(said);
                        if first { self.settle(); }
                    }
                    (Ok((case, said)), After::Opened(path)) => { self.forget_copy(); self.ui.more.bite.springs = case.occlusion.record.is_none(); self.editor = Editor::new(case); self.path = Some(path); self.selected = None; self.session = None; self.tool = Tool::None; self.brush = None; self.say(said); self.settle(); }
                    (Ok((case, said)), After::Recovered(path)) => { self.ui.more.bite.springs = case.occlusion.record.is_none(); self.editor = Editor::new(case); self.path = path; self.editor.saved = 0; self.selected = None; self.session = None; self.tool = Tool::None; self.brush = None; self.say(said); self.settle();  self.recovered(); }
                    (Ok((_, said)), After::Saved(path, version)) => { self.path = Some(path); self.editor.saved = version; self.say(said); }
                    (Err(e), _) => self.warn(e),
                }
                self.redraw();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => self.ctx.request_repaint_after(std::time::Duration::from_millis(60)),
            Err(_) => { self.job = None; }
        }
    }

    /// First look at a case: everything in the view, slices on its centre.
    pub fn settle(&mut self) {
        let b = self.bounds();
        self.cursor = self.case().scan.as_ref().map_or(b.0, |v| v.clamped(b.0));
        if let Some(v) = &self.case().scan { self.window = v.auto_window(); }
        (self.zoom, self.pan) = ([0.0; 3], [Vec2::ZERO; 3]);
        self.cam = Camera::new().framed(b, self.view_size());
        self.anim = None;
    }

    pub fn undo(&mut self, forward: bool) {
        if self.job.is_some() { return; }
        if let Some(s) = &mut self.session {
            let (from, to) = if forward { (&mut s.redo, &mut s.undo) } else { (&mut s.undo, &mut s.redo) };
            if let Some(step) = from.pop() { to.push(s.sculpt.swap(&step)); s.epoch += 1; self.redraw(); return; }
            if forward { return; }
            self.stop_brush();
        }
        let said = if forward { self.editor.redo().map(|l| format!("Refait : {l}")) } else { self.editor.undo().map(|l| format!("Annulé : {l}")) };
        if let Some(t) = said { self.notes.clear(); self.say(t); }
        if self.case().at(self.selected).is_none() { self.selected = None; }
        self.redraw();
    }

    // --- Files

    /// The computer's own window, without freezing ours.
    pub fn choose(&mut self, title: &str, ask: services::system::Ask, kinds: &'static [&'static str], then: impl FnOnce(&mut App, Vec<PathBuf>) + Send + 'static) {
        let (tx, ctx, title) = (self.chosen.0.clone(), self.ctx.clone(), title.to_string());
        std::thread::spawn(move || {
            let files = services::system::choose(&title, ask, kinds);
            if !files.is_empty() { let _ = tx.send((Box::new(then), files)); ctx.request_repaint(); }
        });
    }

    /// Whatever was dropped or chosen: a saved case opens, the rest is imported.
    pub fn take_files(&mut self, files: Vec<PathBuf>) {
        crate::print::close(self);
        if let Some(f) = files.iter().find(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("omfs"))) { return self.open_case(f.clone()); }
        if let Some(c) = services::import::cbct(&files) { self.ui.more.begin.cbct = Some(c); }
        self.run("Importer", services::import::everything(files));
    }

    pub fn open_case(&mut self, path: PathBuf) {
        if self.unsaved() { self.ui.ask_open = Some(path); return; }
        self.open_now(path);
    }
    pub fn open_now(&mut self, path: PathBuf) {
        let from = path.clone();
        self.launch("Ouvrir", Box::new(move |c, p| { p.say("Lecture du cas"); *c = plan::file::open(&from)?; Ok("Cas ouvert".into()) }), After::Opened(path));
    }

    pub fn save(&mut self, elsewhere: bool) { self.save_then(self.path.clone().filter(|_| !elsewhere), |_| ()); }
    /// `then` runs once the writing has begun: never if the file window is cancelled.
    pub fn save_then(&mut self, to: Option<PathBuf>, then: impl FnOnce(&mut App) + Send + 'static) {
        if let Some(p) = to { self.save_to(p); return then(self); }
        let name = if self.case().name.is_empty() { "Cas".to_string() } else { self.case().name.clone() };
        self.choose("Enregistrer le cas", services::system::Ask::Save(format!("{name}.omfs")), &[], |a, f| { let mut p = f[0].clone(); if p.extension().is_none_or(|e| e != "omfs") { p.set_extension("omfs"); } a.save_to(p); then(a); });
    }
    pub fn save_to(&mut self, path: PathBuf) {
        self.end_sculpt();
        let (to, version) = (path.clone(), self.editor.version);
        self.launch("Enregistrer", Box::new(move |c, p| { p.say("Écriture du cas"); plan::file::save(c, &to, p)?; Ok("Cas enregistré".into()) }), After::Saved(path, version));
    }

    // --- Sculpting

    /// Take a brush for the selected object, or put it away.
    pub fn take_brush(&mut self, b: Brush) {
        if self.brush == Some(b) { return self.stop_brush(); }
        let Some(o) = self.object() else { return self.warn("Choisissez d'abord l'objet à sculpter") };
        if o.role.locked() || o.role == plan::case::Role::Scan { let t = format!("{} vient du patient : il n'est jamais modifié. Faites-en une copie (Mode création)", o.name); return self.warn(t); }
        if o.locked { let t = format!("{} est verrouillé : ouvrez son cadenas", o.name); return self.warn(t); }
        self.tool = Tool::None;
        self.brush = Some(b);
        if self.session.as_ref().is_none_or(|s| Some(s.id) != self.selected) { self.end_sculpt(); self.start_sculpt(); }
        self.redraw();
    }

    fn start_sculpt(&mut self) {
        let Some(o) = self.object() else { return };
        // Under its texts and holes: they are done again on the new shape.
        let m = plan::parts::base(o);
        let mut sculpt = Sculpt::new(&m.verts, &m.tris);
        // The face made to fit the patient is protected without having to think of it.
        let mask = if o.zones.0.len() == m.verts.len() { o.zones.clone() } else if matches!(o.role, plan::case::Role::Guide | plan::case::Role::Splint) { plan::guide::intrados(self.case(), o.id).unwrap_or_default() } else { plan::swap::protected(self.case(), o.id).unwrap_or_default() };
        if mask.0.len() == m.verts.len() { sculpt.mask = sculpt.order.iter().map(|i| mask.0[*i as usize]).collect(); }
        let gpu = self.gpu.upload_sculpt(&sculpt);
        self.session = Some(Session { id: o.id, paint: None, sculpt, gpu, undo: vec![], redo: vec![], epoch: 0 });
    }

    /// Paint a zone on an object, locked or not: its shape stays as it is. The same button again puts the brush away.
    pub fn paint(&mut self, id: Id, what: Paint) {
        if self.painting(id, what) { return self.stop_brush(); }
        self.end_sculpt();
        if !self.case().get(id).is_some_and(|o| o.visible) { self.now("Montrer", |c| { c.get_mut(id).ok_or("objet introuvable")?.visible = true; Ok(()) }); }
        let Some(o) = self.case().get(id) else { return };
        let m = what.mesh(o);
        let mut sculpt = Sculpt::new(&m.verts, &m.tris);
        let z = what.get(self.case(), id);
        if z.0.len() == m.verts.len() { sculpt.mask = sculpt.order.iter().map(|i| z.0[*i as usize]).collect(); }
        let gpu = self.gpu.upload_sculpt(&sculpt);
        self.tool = Tool::None;
        self.selected = Some(id);
        self.session = Some(Session { id, paint: Some(what), sculpt, gpu, undo: vec![], redo: vec![], epoch: 0 });
        self.brush = Some(Brush::Mask);
        self.redraw();
    }
    pub fn painting(&self, id: Id, what: Paint) -> bool { self.session.as_ref().is_some_and(|s| s.id == id && s.paint == Some(what)) && self.brush.is_some() }

    pub fn stop_brush(&mut self) { self.brush = None; self.resize = None; self.end_sculpt(); self.redraw(); }

    /// The strokes become one step of the case.
    pub fn end_sculpt(&mut self) {
        self.zone = None;
        let Some(s) = self.session.take() else { return };
        self.brush = None;
        if s.undo.is_empty() || self.case().get(s.id).is_none() { return; }
        let strokes = s.strokes(self.case());
        let done = self.editor.edit(s.paint.map_or("Sculpter", Paint::label), |c| strokes.apply(c));
        if let Err(e) = done { self.warn(format!("Sculpture non gardée : {e}")); }
    }

    pub fn set_masks(&mut self, f: impl Fn(f32) -> f32) {
        let Some(s) = &mut self.session else { return };
        s.sculpt.set_masks(f);
        self.step_sculpt();
    }

    /// The mask or the painted zone of the object in hand, changed as a whole.
    pub fn change_mask(&mut self, f: impl FnOnce(&kernel::Mesh, &Zones) -> Zones) {
        let Some(s) = &self.session else { return };
        let Some(o) = self.case().get(s.id) else { return };
        let m = if s.paint.is_none_or(|p| p == Paint::Area) { plan::parts::base(o) } else { &o.mesh }.clone();
        let mut mask = vec![0.0; m.verts.len()];
        for (new, old) in s.sculpt.order.iter().enumerate() { mask[*old as usize] = s.sculpt.mask[new]; }
        // The strokes not yet kept count: the shape is the one on the screen.
        let mut verts = m.verts.clone();
        for (new, old) in s.sculpt.order.iter().enumerate() { verts[*old as usize] = s.sculpt.pos[new]; }
        let z = if verts == m.verts { f(&m, &Zones(Arc::new(mask))) } else { f(&kernel::Mesh::new(verts, m.tris.clone()), &Zones(Arc::new(mask))) };
        self.session.as_mut().unwrap().sculpt.give_masks(&z.0);
        self.step_sculpt();
    }
    pub fn polish(&mut self) {
        let Some(s) = &mut self.session else { return };
        s.sculpt.relax(plan::params::POLISH_STRENGTH);
        self.step_sculpt();
    }
    fn step_sculpt(&mut self) {
        let Some(s) = &mut self.session else { return };
        let step = s.sculpt.finish();
        if !step.is_empty() { s.undo.push(step); s.redo.clear(); s.epoch += 1; }
        self.redraw();
    }

    pub fn has(&self, s: Section) -> bool { s.modules().is_empty() || s.modules().iter().any(|m| !self.off.contains(m)) }
    pub fn set_module(&mut self, m: Module, on: bool) {
        self.off.retain(|x| *x != m);
        if !on { self.off.push(m); }
        let off = plan::json::Data::save(&self.off);
        if let Err(e) = services::system::remember("modules_off", off) { self.warn(format!("Réglages non enregistrés : {e}")); }
        if !self.has(self.active) { self.enter(Section::Objects); }
        self.redraw();
    }

    /// The panel in use: helpers of the others leave the view.
    pub fn enter(&mut self, s: Section) {
        if self.active == s { return; }
        self.active = s;
        // These panels move their own segment.
        if matches!(s, Section::GenioMove | Section::Lefort) && self.object().is_some_and(|o| o.movement.as_ref().is_some_and(|m| m.preset.proximal())) { self.selected = None; }
        if self.grab.is_none() { self.tool = Tool::None; }
        self.show.handles = false;
        self.redraw();
    }

    pub fn sync_scan(&mut self) {
        let k = self.case().scan.as_ref().map_or(0, |s| Arc::as_ptr(&s.0) as usize);
        if k == self.scan { return; }
        self.scan = k;
        if let Some(v) = self.case().scan.clone() { self.gpu.set_volume(&v); self.window = v.auto_window(); self.cursor = v.clamped(self.cursor); }
        self.redraw();
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        self.play(raw);
        // The toolkit was built without the computer's clipboard: what it pastes is only its own last text.
        for e in &mut raw.events { if let egui::Event::Paste(t) = e { *t = services::system::pasted().unwrap_or_default(); } }
        raw.events.retain(|e| !matches!(e, egui::Event::Paste(t) if t.is_empty()));
    }

    fn output_hook(&mut self, _: &egui::Context, out: &mut egui::FullOutput) {
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c && let Err(e) = services::system::copy(t) { self.warn(format!("Rien n'a été copié : {e}")); }
        }
        // It pastes nothing at all while it holds no text of its own.
        if self.frame == 1 { out.platform_output.commands.push(egui::OutputCommand::CopyText(" ".into())); }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.poll();
        crate::more::relink(self);
        while let Ok((then, files)) = self.chosen.1.try_recv() { then(self, files); }
        if let Ok(wrong) = self.check.try_recv() { if !wrong.is_empty() { self.warn("Le moteur de coupe se trompe sur cet ordinateur : les coupes sont bloquées"); } self.engine = Some(wrong); }
        if !self.waiting.is_empty() && self.job.is_none() { let f = std::mem::take(&mut self.waiting); self.take_files(f); }
        let mut dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().into()).collect());
        dropped.append(&mut self.dropped_test);
        if !dropped.is_empty() { self.take_files(dropped); }
        self.before_frame_recover();
        self.before_frame_refresh();
        self.sync_scan();
        self.take_snapshot();
        crate::begin::before_frame(self);
        crate::print::before_frame(self);
        crate::bite::before_frame(self);
        crate::pieces::before_frame(self);
        crate::splints::before_frame(self);
        crate::workshop::before_frame(self);
        crate::straps::before_frame(self);
        crate::wraps::before_frame(self);
        crate::swaps::before_frame(self);
        crate::thick::before_frame(self);
        crate::studio::before_frame(self);
        self.answer_calls();
        self.events(&ctx);
        if let Some((a, b, t)) = self.anim {
            let k = t.elapsed().as_secs_f32() / 0.2; // Blender's smooth view
            self.cam = Camera::mix(&a, &b, k);
            if k >= 1.0 { self.anim = None; }
            self.panes[3].dirty = true;
            ctx.request_repaint();
        }
        crate::panels::all(self, ui);
        if self.seen != (self.editor.version, self.job.is_some()) { self.seen = (self.editor.version, self.job.is_some()); self.redraw(); }
        self.central(ui);
        self.see_words();
        // Surfaces nobody has looked at for a while leave the graphics card.
        let f = self.frame;
        if f % 600 == 0 { self.meshes.retain(|_, m| m.1 + 600 > f); }
        let title = format!("{}{} — OMFS Planner", self.path.as_ref().and_then(|p| p.file_stem()).map_or("Nouveau cas".into(), |s| s.to_string_lossy().into_owned()), if self.unsaved() { " •" } else { "" });
        if title != self.title { ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone())); self.title = title; }
    }
}
