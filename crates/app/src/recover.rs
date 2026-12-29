//! Nothing lost: a copy of the unsaved work beside the application's settings, and a question before the window closes.
//! The copy never leaves this computer and goes away once the case is saved, or closed on purpose.
use crate::app::App;
use eframe::egui::{self, Align2, vec2};
use plan::case::{Case, Scan};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub const WORK: &str = "travail.omfs";
/// Written once per CBCT: it is by far the heaviest and never changes.
const SCAN: &str = "radiographies.omfs";
/// Holds the lock while the application lives, and the place of the case being worked on.
const LOCK: &str = "en-cours";

#[derive(Default)]
pub struct Recover {
    /// Ours: made at the first copy.
    mine: Option<(PathBuf, File)>,
    copied: Option<(Mark, Instant)>,
    scan: Option<Scan>,
    writing: Option<Receiver<Result<(), String>>>,
    /// Left by a window that did not close by itself.
    found: Vec<Found>,
    /// Being opened again.
    taken: Option<Found>,
    /// The question before closing.
    closing: bool,
    /// « Fermer sans enregistrer ».
    leave: bool,
    /// « Enregistrer et fermer »: the file is being written.
    after_save: bool,
}
struct Found { dir: PathBuf, of: Option<PathBuf>, at: Option<Duration>, _lock: File }
/// Which state of the work a copy holds: the case, and the strokes of the brush in hand.
type Mark = (u64, u64);

fn root() -> PathBuf { services::system::settings_folder().join("recuperation") }

pub fn claim(dir: &Path) -> Option<File> {
    let f = File::options().read(true).write(true).create(true).truncate(false).open(dir.join(LOCK)).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// A folder of ours for a copy of the work.
pub fn folder() -> Result<PathBuf, String> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = root().join(format!("{since}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

impl Recover {
    pub fn busy(&self) -> bool { self.writing.is_some() }
    pub fn asking(&self) -> bool { self.closing || !self.found.is_empty() }
    pub fn place(&self) -> Option<PathBuf> { self.mine.as_ref().map(|m| m.0.clone()) }
}

fn found(root: &Path) -> Vec<Found> {
    let Ok(l) = std::fs::read_dir(root) else { return vec![] };
    let mut l: Vec<Found> = l.flatten().filter_map(|d| {
        let dir = d.path();
        let lock = claim(&dir)?;
        if !dir.join(WORK).is_file() { drop(lock); let _ = std::fs::remove_dir_all(&dir); return None; } // stopped before its first copy was whole
        let of = std::fs::read_to_string(dir.join(LOCK)).ok().filter(|t| !t.is_empty()).map(PathBuf::from);
        let at = std::fs::metadata(dir.join(WORK)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        Some(Found { dir, of, at, _lock: lock })
    }).collect();
    l.sort_by_key(|f| f.at);
    l
}

/// The case without its CBCT, and the CBCT by itself when it is not there yet.
fn write(dir: &Path, mut case: Case, scan: bool) -> Result<(), String> {
    let p = kernel::Progress::default();
    if scan {
        let only = Case { scan: case.scan.clone(), ..Case::default() };
        plan::file::save(&only, &dir.join(SCAN), &p)?;
    }
    case.scan = None;
    plan::file::save(&case, &dir.join(WORK), &p)
}
fn read(dir: &Path) -> Result<Case, String> {
    let mut c = plan::file::open(&dir.join(WORK))?;
    if dir.join(SCAN).is_file() { c.scan = plan::file::open(&dir.join(SCAN))?.scan; }
    Ok(c)
}

impl App {
    fn mark(&self) -> Mark { (self.editor.version, self.session.as_ref().map_or(0, |s| if s.undo.is_empty() { 0 } else { s.epoch + 1 })) }
    pub fn unsaved(&self) -> bool { (self.editor.dirty() || self.mark().1 > 0) && !(self.case().objects.is_empty() && self.case().scan.is_none()) }

    pub fn look_for_lost_work(&mut self) { self.recover.found = found(&root()); }

    /// Saved, or left on purpose: the copy has no more use.
    pub fn forget_copy(&mut self) {
        self.recover.writing = None;
        if let Some((dir, lock)) = self.recover.mine.take() { drop(lock); let _ = std::fs::remove_dir_all(dir); }
        (self.recover.copied, self.recover.scan) = (None, None);
    }

    pub fn before_frame_recover(&mut self) {
        let ctx = self.ctx.clone();
        let (quit, small) = ctx.input(|i| (i.modifiers.command && (i.key_pressed(egui::Key::Q) || i.key_pressed(egui::Key::W)), i.modifiers.command && i.key_pressed(egui::Key::M)));
        if small { ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)); }
        if quit { if self.unsaved() { self.recover.closing = true; } else { ctx.send_viewport_cmd(egui::ViewportCommand::Close); } }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.recover.leave || !self.unsaved() { self.forget_copy(); } else { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.recover.closing = true; }
        }
        if self.recover.leave { return; } // no new copy on the way out
        // « Enregistrer » was chosen while closing: leave once it is done.
        if self.recover.after_save && self.job.is_none() { self.recover.after_save = false; if !self.unsaved() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); } }

        if let Some(r) = &self.recover.writing {
            match r.try_recv() {
                Ok(Ok(())) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.recover.writing = None,
                Ok(Err(e)) => { self.recover.writing = None; self.recover.scan = None; self.warn(format!("Copie de sécurité impossible ({e}) : enregistrez vous-même")); }
                Err(_) => {}
            }
        }
        let busy = self.recover.writing.is_some() || self.job.is_some() || self.grab.is_some() || self.drag.is_some();
        if !self.unsaved() { if self.recover.writing.is_none() && self.recover.mine.is_some() { self.forget_copy(); } return; }
        let mark = self.mark();
        if self.recover.copied.is_some_and(|c| c.0 == mark) { return; }
        let since = self.recover.copied.map_or(Duration::MAX, |c| c.1.elapsed());
        let every = Duration::from_secs(plan::params::SAFETY_COPY_EVERY_S);
        if since < every { ctx.request_repaint_after(every - since); return; }
        if busy { ctx.request_repaint_after(Duration::from_secs(1)); return; }
        if let Err(e) = self.copy_now(mark) { self.recover.copied = Some((mark, Instant::now())); self.warn(format!("Copie de sécurité impossible ({e}) : enregistrez vous-même")); }
    }

    fn copy_now(&mut self, mark: Mark) -> Result<(), String> {
        if self.recover.mine.is_none() {
            let dir = folder()?;
            let lock = claim(&dir).ok_or("dossier déjà pris")?;
            self.recover.mine = Some((dir, lock));
        }
        let (dir, lock) = self.recover.mine.as_mut().unwrap();
        let of = self.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        use std::io::{Seek, Write};
        lock.set_len(0).and_then(|_| lock.rewind()).and_then(|_| lock.write_all(of.as_bytes())).map_err(|e| e.to_string())?;
        let (dir, mut case) = (dir.clone(), self.case().clone());
        let scan = case.scan.is_some() && case.scan != self.recover.scan;
        self.recover.scan = case.scan.clone();
        let strokes = self.session.as_ref().filter(|s| !s.undo.is_empty()).map(|s| s.strokes(&case));
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            // Two threads only: the hand keeps the rest of the computer.
            let work = move || { if let Some(s) = strokes { s.apply(&mut case)?; } write(&dir, case, scan) };
            let out = rayon::ThreadPoolBuilder::new().num_threads(2).build().map_err(|e| e.to_string()).and_then(|p| p.install(work));
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        self.recover.writing = Some(rx);
        self.recover.copied = Some((mark, Instant::now()));
        Ok(())
    }

    pub fn recover_windows(&mut self) {
        let ctx = self.ctx.clone();
        let window = |t: &str| egui::Window::new(t.to_string()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0));
        if self.recover.closing {
            window("Fermer sans enregistrer ?").show(&ctx, |ui| {
                ui.label("Le cas a des changements non enregistrés.");
                ui.horizontal(|ui| {
                    if ui.button("Enregistrer et fermer").clicked() { self.recover.closing = false; self.save_then(self.path.clone(), |a| a.recover.after_save = true); }
                    if ui.button("Fermer sans enregistrer").clicked() { self.recover.leave = true; self.forget_copy(); ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                    if ui.button("Rester ici").clicked() { self.recover.closing = false; }
                });
            });
            return;
        }
        let Some(f) = self.recover.found.first() else { return };
        let name = f.of.as_ref().and_then(|p| p.file_stem()).map_or("cas jamais enregistré".into(), |s| s.to_string_lossy().into_owned());
        let ago = f.at.map_or(String::new(), |d| { let m = d.as_secs() / 60; if m < 60 { format!(", copié il y a {m} min") } else if m < 2880 { format!(", copié il y a {} h", m / 60) } else { format!(", copié il y a {} jours", m / 1440) } });
        let mut pick = None;
        window("Travail non enregistré retrouvé").show(&ctx, |ui| {
            ui.label(format!("{name}{ago}"));
            ui.label("L'application s'est arrêtée avant que ce travail soit enregistré.");
            ui.horizontal(|ui| for (i, (t, tip)) in [("Reprendre", "Rouvrir ce travail ; votre fichier n'est pas touché avant d'enregistrer"), ("Plus tard", "Le proposer à la prochaine ouverture"), ("Effacer", "Supprimer cette copie ; votre fichier enregistré reste comme il est")].into_iter().enumerate() { if ui.button(t).on_hover_text(tip).clicked() { pick = Some(i); } });
        });
        match pick {
            Some(0) if self.unsaved() => self.warn("Enregistrez d'abord le travail en cours"),
            Some(0) if self.job.is_none() => { let f = self.recover.found.remove(0); self.open_lost(f.dir.clone(), f.of.clone(), f); }
            Some(1) => { self.recover.found.remove(0); }
            Some(2) => { let f = self.recover.found.remove(0); let _ = std::fs::remove_dir_all(&f.dir); }
            _ => {}
        }
    }

    fn open_lost(&mut self, dir: PathBuf, of: Option<PathBuf>, f: Found) {
        self.launch("Reprendre", Box::new(move |c, p| { p.say("Lecture du travail retrouvé"); *c = read(&dir)?; Ok("Travail retrouvé : enregistrez-le".into()) }), crate::app::After::Recovered(of));
        self.recover.taken = Some(f);
    }
    /// The relay of a refresh is the safety copy until the next one is written over it.
    pub fn adopt(&mut self, dir: PathBuf, lock: File) { self.recover.mine = Some((dir, lock)); self.recover.copied = Some((self.mark(), Instant::now())); }
    /// The found copy is let go only once its content is in a copy of ours.
    pub fn recovered(&mut self) {
        let mark = self.mark();
        if let Some(f) = self.recover.taken.take() { self.recover.mine = Some((f.dir, f._lock)); self.recover.scan = self.case().scan.clone(); self.recover.copied = Some((mark, Instant::now())); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plan::case::Role;

    #[test]
    fn a_copy_comes_back_whole_and_only_once_its_window_is_gone() {
        let base = std::env::temp_dir().join(format!("omfs-recup-{}", std::process::id()));
        let dir = base.join("a");
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Case::default();
        c.add("Mandibule", Role::Bone, kernel::shapes::cone(kernel::glam::DVec3::ZERO, kernel::glam::DVec3::Z * 9.0, 4.0, 4.0, 24));
        c.scan = Some(Scan(kernel::volume::Volume::new((0..60).collect(), [3, 4, 5], kernel::glam::Mat3::IDENTITY, kernel::glam::Vec3::ONE).into()));
        let lock = claim(&dir).unwrap();
        write(&dir, c.clone(), true).unwrap();
        assert!(found(&base).is_empty(), "taken while its window lives");
        drop(lock);
        let f = found(&base);
        assert_eq!(f.len(), 1);
        let back = read(&f[0].dir).unwrap();
        assert_eq!(back.objects[0].mesh.verts, c.objects[0].mesh.verts);
        assert_eq!(back.scan.unwrap().0.data, c.scan.unwrap().0.data);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
