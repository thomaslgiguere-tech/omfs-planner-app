//! « Actualiser »: a newer build of the application takes the place of this one. The case, its history and the view go
//! along in a folder of recover.rs; this window stays until the new one shows them, and stays for good if it cannot.
use crate::app::{After, App, Paint, Section};
use crate::camera::Camera;
use eframe::egui;
use kernel::glam::{Quat, Vec2, Vec3};
use kernel::sculpt::Brush;
use plan::case::{Handed, Id};
use plan::json::{Data, Json};
use plan::params;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How things were being looked at.
const VIEW: &str = "vue.json";
/// Written by the new window once it shows the case.
const READY: &str = "pret";

pub struct Refresh {
    newer: Arc<AtomicBool>,
    /// The build that failed to start: not tried again by itself.
    failed: Arc<Mutex<Option<SystemTime>>>,
    pub auto: bool,
    touched: Instant,
    /// Panel, for the next window.
    pub scroll: f32,
    pub width: f32,
    pub scroll_to: Option<(f32, Instant)>,
    /// Frames before saying we are ready, and to whom.
    ready: Option<(u32, PathBuf)>,
    serve: Option<(u16, String, Instant)>,
}

fn built() -> Option<(PathBuf, SystemTime)> { let p = std::env::current_exe().ok()?; let t = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?; Some((p, t)) }

impl Refresh {
    pub fn new(ctx: &egui::Context) -> Self {
        let (newer, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        if let Some((exe, mine)) = built() {
            let (newer, failed, ctx) = (newer.clone(), failed.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut before = mine;
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    // Missing or still being written: wait until it is the same twice.
                    let Ok(now) = std::fs::metadata(&exe).and_then(|m| m.modified()) else { continue };
                    let is = now != mine && now == before && *failed.lock().unwrap() != Some(now);
                    before = now;
                    if newer.swap(is, Ordering::Relaxed) != is || is { ctx.request_repaint(); }
                }
            });
        }
        let auto = services::system::settings().get("actualiser_seule") == &Json::Bool(true);
        Self { newer, failed, auto, touched: Instant::now(), scroll: 0.0, width: 340.0, scroll_to: None, ready: None, serve: None }
    }
    pub fn newer(&self) -> bool { self.newer.load(Ordering::Relaxed) }
}

/// What the window before left us.
pub struct Relay { dir: PathBuf, lock: std::fs::File, work: Handed, view: Json }

impl Relay {
    pub fn read(dir: PathBuf) -> Result<Self, String> {
        let lock = crate::recover::claim(&dir).ok_or("relais déjà pris")?;
        let view = Json::parse(&std::fs::read_to_string(dir.join(VIEW)).map_err(|e| e.to_string())?)?;
        let work = plan::file::take_over(&dir.join(crate::recover::WORK))?;
        use rayon::prelude::*;
        work.case.objects.par_iter().filter(|o| !o.mesh.is_empty()).for_each(|o| { o.mesh.normals(); o.mesh.bvh(); });
        Ok(Self { dir, lock, work, view })
    }
    /// The new window comes exactly over the one it replaces.
    pub fn place(&self, v: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let (at, size): (Option<[f32; 2]>, Option<[f32; 2]>) = (get(&self.view, "place"), get(&self.view, "taille"));
        let v = if let Some(s) = size { v.with_inner_size(s) } else { v };
        let v = if let Some(p) = at { v.with_position(p) } else { v };
        if get(&self.view, "plein_ecran") == Some(true) { v.with_fullscreen(true) } else { v }
    }
}

/// Anything the new build does not understand any more keeps its usual value.
fn get<T: Data>(j: &Json, k: &str) -> Option<T> { T::load(j.get(k)).ok() }
fn sections(j: &Json) -> Vec<Section> { j.list().iter().filter_map(|s| Section::ALL.into_iter().find(|x| Some(format!("{x:?}").as_str()) == s.text())).collect() }
fn two(v: Vec2) -> Json { v.to_array().save() }

impl App {
    fn seen_as(&self) -> Json {
        let (s, u, r) = (&self.show, &self.ui, &self.refresh);
        let v = self.ctx.input(|i| i.viewport().clone());
        let c = self.anim.as_ref().map_or(self.cam, |a| a.1);
        let hand = self.brush.zip(self.session.as_ref()).map(|(b, s)| (Brush::ALL.iter().position(|x| *x == b).unwrap() as u32, s.paint.map_or(String::new(), |p| format!("{p:?}"))));
        Json::obj([
            ("place", v.outer_rect.map(|r| [r.min.x, r.min.y]).save()), ("taille", v.inner_rect.map(|r| [r.width(), r.height()]).save()), ("plein_ecran", (v.fullscreen == Some(true)).save()),
            ("fichier", self.path.as_ref().map(|p| p.to_string_lossy().into_owned()).save()), ("a_enregistrer", self.unsaved().save()), ("cbct", self.ui.more.begin.cbct.as_ref().map(|p| p.to_string_lossy().into_owned()).save()),
            ("camera", Json::obj([("rot", c.rot.to_array().save()), ("center", c.center.save()), ("dist", c.dist.save()), ("ortho", c.ortho.save()), ("auto_ortho", c.auto_ortho.save())])),
            ("viseur", self.cursor.save()), ("contraste", self.window.save()), ("zoom", self.zoom.save()), ("decalage", Json::Arr(self.pan.map(two).to_vec())), ("agrandie", self.full.pane.map(|k| (k as u32, self.full.by)).save()),
            ("objet", self.selected.save()), ("ouverts", Json::Arr(self.open.iter().map(|s| Json::Str(format!("{s:?}"))).collect())), ("actif", Json::Arr(vec![Json::Str(format!("{:?}", self.active))])),
            ("montrer", vec![s.slices, s.landmarks, s.wire, s.table, s.handles].save()), ("coupes_3d", s.planes_3d.save()),
            ("aides", vec![u.names, u.planes, u.planes_always, u.measures_always, u.closest].save()), ("coupe", u.section.save()), ("isole", self.isolated.save()),
            ("rayon", self.brush_radius.save()), ("force", self.strength.save()), ("surface", self.surface_reach.save()), ("pinceau", hand.save()),
            ("plis", crate::widgets::Folds::with(&self.ctx, |f| f.now.save())), ("defilement", r.scroll.save()), ("largeur", r.width.save()),
            ("serveur", self.remote.server.as_ref().map(|s| (s.port as u32, s.key.clone())).save()),
        ])
    }

    /// Go on in the newer build. Nothing here changes before it is ready.
    pub fn refresh(&mut self) {
        if self.job.is_some() { return self.warn("Un calcul est en cours : attendez, ou arrêtez-le"); }
        if self.case().seg.is_some() { return self.warn("Validez d'abord la segmentation : elle ne survivrait pas à l'actualisation"); }
        if self.ui.more.begin.running() || self.ui.more.print.running() { return self.warn("Un programme travaille encore (IA ou impression) : actualisez ensuite"); }
        if self.recover.busy() { return self.warn("Copie de sécurité en cours : réessayez dans un instant"); }
        self.grab = None;
        let view = self.seen_as();
        self.end_sculpt();
        self.editor.release();
        let made = crate::recover::folder().and_then(|dir| Ok((crate::recover::claim(&dir).ok_or("dossier déjà pris")?, dir)));
        let (lock, dir) = match made { Ok(m) => m, Err(e) => return self.warn(format!("Actualisation impossible : {e}")) };
        let (work, mine, failed) = (self.editor.handed(), self.recover.place(), self.refresh.failed.clone());
        let of = self.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        self.launch("Actualiser", Box::new(move |_, p| {
            let build = built();
            let done = hand_to(&dir, lock, &of, &work, &view, p);
            if let Err(e) = done {
                let _ = std::fs::remove_dir_all(&dir);
                if !p.stopped() { *failed.lock().unwrap() = build.map(|b| b.1); }
                return Err(e);
            }
            // Behind the new window, the system no longer asks this one for frames: it leaves from here.
            if let Some(d) = mine { let _ = std::fs::remove_dir_all(d); }
            leave()
        }), After::Commit);
    }

    /// In the new window: everything as it was.
    pub fn resume(&mut self, r: Relay) {
        let j = &r.view;
        self.ui.more.bite.springs = r.work.case.occlusion.record.is_none();
        self.editor = plan::case::Editor::resumed(r.work);
        self.path = get::<String>(j, "fichier").map(Into::into);
        self.ui.more.begin.cbct = get::<String>(j, "cbct").map(Into::into);
        self.settle();
        self.sync_scan();
        let c = j.get("camera");
        if let (Some(rot), Some(center), Some(dist), Some(ortho), Some(auto_ortho)) = (get::<[f32; 4]>(c, "rot"), get(c, "center"), get(c, "dist"), get(c, "ortho"), get(c, "auto_ortho")) { self.cam = Camera { rot: Quat::from_array(rot), center, dist, ortho, auto_ortho }; }
        if let Some(v) = get::<Vec3>(j, "viseur") { self.cursor = v; }
        if let Some(v) = get(j, "contraste") { self.window = v; }
        if let Some(v) = get(j, "zoom") { self.zoom = v; }
        if let Some(v) = get::<[[f32; 2]; 3]>(j, "decalage") { self.pan = v.map(Vec2::from_array); }
        if let Some((k, by)) = get::<(u32, f32)>(j, "agrandie") && k < 4 { (self.full.pane, self.full.by) = (Some(k as usize), by); }
        self.selected = get::<Id>(j, "objet").filter(|i| self.case().get(*i).is_some());
        self.open = sections(j.get("ouverts")).into_iter().collect();
        if let Some(s) = sections(j.get("actif")).first() { self.active = *s; }
        if let Some(v) = get::<[bool; 5]>(j, "montrer") { let s = &mut self.show; [s.slices, s.landmarks, s.wire, s.table, s.handles] = v; }
        if let Some(v) = get(j, "coupes_3d") { self.show.planes_3d = v; }
        if let Some(v) = get::<[bool; 5]>(j, "aides") { let u = &mut self.ui; [u.names, u.planes, u.planes_always, u.measures_always, u.closest] = v; }
        if let Some(v) = get(j, "coupe") { self.ui.section = v; }
        if let Some(v) = get(j, "isole") { self.isolated = v; }
        if let Some(v) = get(j, "rayon") { self.brush_radius = v; }
        if let Some(v) = get(j, "force") { self.strength = v; }
        if let Some(v) = get(j, "surface") { self.surface_reach = v; }
        if let Some(v) = get(j, "largeur") { self.refresh.width = v; }
        if let Some(v) = get(j, "plis") { crate::widgets::Folds::with(&self.ctx, |f| f.wanted = v); }
        self.refresh.scroll_to = get(j, "defilement").map(|y| (y, Instant::now()));
        if let (Some((b, what)), Some(id)) = (get::<(u32, String)>(j, "pinceau"), self.selected) {
            match ([Paint::Crowns, Paint::Guide, Paint::Area].into_iter().find(|p| format!("{p:?}") == what), Brush::ALL.get(b as usize)) {
                (Some(p), _) => self.paint(id, p),
                (None, Some(b)) if what.is_empty() => self.take_brush(*b),
                _ => {}
            }
        }
        if let Some((port, key)) = get::<(u32, String)>(j, "serveur") { self.refresh.serve = Some((port as u16, key, Instant::now())); }
        self.refresh.ready = Some((3, r.dir.join(READY)));
        if get(j, "a_enregistrer") == Some(true) { self.editor.saved = 0; self.adopt(r.dir, r.lock); } else { self.refresh.leftover(r.dir, r.lock); }
        self.say("Application actualisée");
    }

    pub fn before_frame_refresh(&mut self) {
        let ctx = self.ctx.clone();
        if let Some((n, f)) = &mut self.refresh.ready {
            ctx.request_repaint();
            if *n > 0 { *n -= 1; } else {
                let f = f.clone();
                self.refresh.ready = None;
                let _ = std::fs::write(&f, "");
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        // The same door for the assistant, as soon as the window before has let it go.
        if self.refresh.ready.is_none() && let Some((port, key, t)) = self.refresh.serve.take() {
            if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() || t.elapsed() > Duration::from_secs(10) { self.serve(port, Some(key)); } else { self.refresh.serve = Some((port, key, t)); ctx.request_repaint_after(Duration::from_millis(100)); }
        }
        if ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) { self.refresh.touched = Instant::now(); }
        if !self.refresh.auto || !self.refresh.newer() { return; }
        let free = self.job.is_none() && self.grab.is_none() && self.drag.is_none() && self.case().seg.is_none() && !self.ui.more.begin.running() && !self.ui.more.print.running() && !self.recover.busy() && !self.recover.asking() && ctx.memory(|m| m.focused().is_none());
        if free && self.refresh.touched.elapsed().as_secs() >= params::REFRESH_IDLE_S { self.refresh(); } else { ctx.request_repaint_after(Duration::from_millis(500)); }
    }

    pub fn set_auto_refresh(&mut self, on: bool) {
        self.refresh.auto = on;
        if let Err(e) = services::system::remember("actualiser_seule", Json::Bool(on)) { self.warn(format!("Réglages non enregistrés : {e}")); }
    }
}

impl Refresh {
    /// Nothing unsaved: the relay goes away once the window before has seen that we are ready.
    fn leftover(&self, dir: PathBuf, lock: std::fs::File) {
        std::thread::spawn(move || {
            let t = Instant::now();
            while !dir.join(READY).exists() && t.elapsed().as_secs() < params::REFRESH_LIMIT_S { std::thread::sleep(Duration::from_millis(100)); }
            std::thread::sleep(Duration::from_secs(2));
            drop(lock);
            let _ = std::fs::remove_dir_all(dir);
        });
    }
}

fn hand_to(dir: &Path, mut lock: std::fs::File, of: &str, work: &Handed, view: &Json, p: &kernel::Progress) -> Result<(), String> {
    use std::io::Write;
    lock.write_all(of.as_bytes()).and_then(|_| std::fs::write(dir.join(VIEW), view.write())).map_err(|e| e.to_string())?;
    plan::file::hand_over(work, &dir.join(crate::recover::WORK), p)?;
    p.check()?;
    p.say("Ouverture de la nouvelle version");
    drop(lock); // the new window takes it
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe).args(std::env::args().skip(1).filter(|a| a == "--petit" || a == "--essai")).arg(format!("--relais={}", dir.display())).spawn().map_err(|e| format!("La nouvelle version ne démarre pas ({e}) : vous restez sur celle-ci, rien n'a changé"))?;
    let t = Instant::now();
    let why = loop {
        if dir.join(READY).exists() { return Ok(()); }
        if let Ok(Some(_)) = child.try_wait() { break "La nouvelle version s'est arrêtée en s'ouvrant".to_string(); }
        if t.elapsed().as_secs() > params::REFRESH_LIMIT_S { break "La nouvelle version ne répond pas".into(); }
        if let Err(e) = p.check() { let _ = child.kill(); let _ = child.wait(); return Err(e); }
        std::thread::sleep(Duration::from_millis(30));
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(format!("{why} : vous restez sur celle-ci, rien n'a changé"))
}

/// Out at once: the case is already in the other window, and closing the graphics card here could only fail.
fn leave() -> ! {
    unsafe extern "C" { fn _exit(code: i32) -> !; }
    unsafe { _exit(0) }
}
