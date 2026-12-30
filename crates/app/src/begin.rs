//! From the CBCT to the bones: the segmentation programs in the background, then their surfaces checked and corrected.
use crate::app::{App, Section};
use crate::more::{comma, plan_button};
use crate::tools::Tool;
use crate::widgets::*;
use eframe::egui::{self, Ui as Panel};
use kernel::glam::DVec3;
use plan::case::{Id, Role, Shape};
use plan::{fit, seg, tissue};
use services::ai::{self, End, Run, Work};
use std::path::{Path, PathBuf};

enum Sent { Voxels(seg::Seg), Bone(Id, Shape) }

pub struct Ui {
    /// The CBCT as files: the programs read it themselves.
    pub cbct: Option<PathBuf>,
    queue: Vec<Work>,
    run: Option<Run>,
    failed: Option<String>,
    /// To whom a clicked piece goes (None: it disappears).
    pub target: Option<usize>,
    /// The file opened came from this CBCT: the mandible can be drawn again from it.
    own: bool,
    remake: bool,
    /// The mandible follows as soon as the file is open.
    after: bool,
    /// A segmentation was open at the last frame.
    was: bool,
    /// What a mandible is being computed for.
    sent: Option<Sent>,
}
impl Default for Ui { fn default() -> Self { Self { cbct: None, queue: vec![], run: None, failed: None, target: Some(seg::MANDIBLE), own: false, remake: false, after: false, was: false, sent: None } } }

fn time(s: f64) -> String { let s = s.max(0.0) as u64; if s >= 60 { format!("{} min {:02} s", s / 60, s % 60) } else { format!("{s} s") } }

/// Once per frame: what ended, what comes next.
pub fn before_frame(app: &mut App) {
    if let Some(r) = &mut app.ui.more.begin.run {
        let end = r.poll();
        let (work, cbct) = (r.work, app.ui.more.begin.cbct.clone());
        if let Some(end) = end {
            // Its files are erased with it, once they have been read.
            let _ended = app.ui.more.begin.run.take();
            match end {
                End::Failed(e) => { app.warn(format!("{} : {e}", work.label())); app.ui.more.begin.failed = Some(format!("{} : {e}", work.label())); }
                End::Ready(file, said) => match work {
                    Work::Mandible(_) => take_mandible(app, &file, &said),
                    Work::Segmentation => {
                        if let Some((_, w)) = said.split_once("à vérifier, ") { app.warn(format!("Dents à vérifier : {w}")); }
                        // Straight into the view when there is nothing to disturb.
                        if app.case().of_role(Role::Bone).next().is_none() && app.job.is_none() { open(app, file); } else { app.say("Segmentation prête : « Ouvrir » dans Nouveau cas"); }
                    }
                },
            }
        }
        let b = &mut app.ui.more.begin;
        if b.run.is_none() && !b.queue.is_empty() && let Some(c) = cbct { let next = b.queue.remove(0); launch(app, next, &c); }
        app.ctx.request_repaint_after(std::time::Duration::from_millis(700));
    }
    // Opened by any way, even dropped in the window: its panel comes by itself.
    let is = app.case().seg.is_some();
    if is != std::mem::replace(&mut app.ui.more.begin.was, is) && is { app.open.insert(Section::Seg); app.enter(Section::Seg); app.ui.scroll_to = Some(Section::Seg); }
    let idle = app.job.is_none() && !app.ctx.input(|i| i.pointer.any_down());
    if app.ui.more.begin.remake && idle {
        app.ui.more.begin.remake = false;
        let l = seg::stale(app.case());
        if !l.is_empty() { app.run("Mettre la surface à jour", Box::new(move |c, _| seg::rebuild(c, &l).map(|_| String::new()))); }
    }
}

fn launch(app: &mut App, w: Work, cbct: &Path) {
    let voxels = if let Work::Mandible(_) = w {
        let s = app.case().seg.clone();
        app.ui.more.begin.sent = s.clone().map(Sent::Voxels);
        let Some(s) = s else { return };
        Some(Box::new(move || Ok((seg::write(&s)?, None))) as ai::Voxels)
    } else { None };
    app.ui.more.begin.failed = None;
    match ai::start(w, Some(cbct), voxels) { Ok(r) => app.ui.more.begin.run = Some(r), Err(e) => app.warn(e) }
}
/// Now, or after what is running.
fn ask(app: &mut App, w: Work) {
    let b = &mut app.ui.more.begin;
    let Some(cbct) = b.cbct.clone() else { return };
    if b.run.is_some() { if !b.queue.contains(&w) { b.queue.push(w); } } else { launch(app, w, &cbct); }
}

impl Ui { pub fn running(&self) -> bool { self.run.is_some() } }

pub fn open(app: &mut App, file: PathBuf) {
    let cbct = app.ui.more.begin.cbct.clone();
    let own = cbct.as_ref().is_some_and(|c| ai::found(c, ai::PROBABILITIES).as_ref() == Some(&file));
    app.ui.more.begin.own = own;
    let ready = own && ai::problem(Work::Mandible(None)).is_none();
    app.run("Ouvrir la segmentation", Box::new(move |c, p| {
        p.say("Lecture de la segmentation");
        let b = std::fs::read(&file).map_err(|e| e.to_string())?;
        seg::open(c, seg::read(&b)?, p)
    }));
    // As soon as it is open, the CBCT gives the mandible its true surface.
    if ready { app.ui.more.begin.queue.retain(|w| !matches!(w, Work::Mandible(_))); app.ui.more.begin.after = true; }
}

fn take_mandible(app: &mut App, file: &Path, said: &str) {
    let j = plan::json::Json::parse(said.trim()).unwrap_or(plan::json::Json::Null);
    let n = |k: &str| j.get(k).num().unwrap_or(0.0);
    let hu = n("seuil");
    let sent = match app.ui.more.begin.sent.take() {
        Some(Sent::Voxels(s)) => s,
        Some(Sent::Bone(id, from)) => return match std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| seg::read(&b)) {
            Ok(o) => app.run("Ajuster la mandibule au CBCT", Box::new(move |c, p| fit::take(c, (id, from), &o, hu, p).map(comma))),
            Err(e) => app.warn(e),
        },
        None => return,
    };
    let Some(now) = app.case().seg.as_ref() else { return };
    // A piece was corrected meanwhile: from the new voxels.
    if !now.same_voxels(&sent) { return ask(app, Work::Mandible(None)); }
    let other = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| seg::read(&b));
    let text = comma(format!("Mandible : de {:.1} à {:.1} cm³ (ajouté {:.1}, retiré {:.1}, dont {:.1} repris au maxillaire)", n("volume_ia"), n("volume"), n("ajoute"), n("retire"), n("repris_au_maxillaire"))).replace("Mandible", "Mandibule");
    match other { Ok(o) => app.run("Ajuster la mandibule au CBCT", Box::new(move |c, _| seg::take_mandible(c, &o, hu, text))), Err(e) => app.warn(e) }
}

/// In « Nouveau cas », under the choice of files.
pub fn new_case(app: &mut App, ui: &mut Panel) { segmentation(app, ui); by_gray(app, ui); hounsfield(app, ui); }
fn segmentation(app: &mut App, ui: &mut Panel) {
    let cbct = app.ui.more.begin.cbct.clone();
    if cbct.is_none() && app.case().scan.is_none() { return; }
    let title = "Segmentation par l'IA";
    boxed(ui, title, |ui| {
        let Some(cbct) = cbct else {
            help(ui, "Où est ce CBCT sur l'ordinateur ? Les programmes d'IA le lisent eux-mêmes.");
            if ui.button("Dossier du CBCT…").clicked() { app.choose("Dossier du CBCT", services::system::Ask::Folder, &[], |a, f| a.ui.more.begin.cbct = f.into_iter().next()); }
            return;
        };
        ui.horizontal(|ui| {
            help(ui, format!("CBCT : {}", cbct.file_name().unwrap_or_default().to_string_lossy()));
            if ui.small_button("Changer…").clicked() { app.choose("Dossier du CBCT", services::system::Ask::Folder, &[], |a, f| a.ui.more.begin.cbct = f.into_iter().next()); }
        });
        let map = ai::found(&cbct, ai::PROBABILITIES);
        let free = app.job.is_none();
        // What is already there is taken, not computed again.
        if let Some(f) = &map { ui.horizontal(|ui| { sign(ui, Some(true)); ui.label("Segmentation"); if ui.add_enabled(free, plan_button("Ouvrir")).on_hover_text("Ses surfaces, à vérifier et à corriger").clicked() { open(app, f.clone()); } }); }
        let old = map.as_deref().and_then(ai::outdated);
        // The mandible has its own box, just below.
        if let Some(r) = app.ui.more.begin.run.as_ref().filter(|r| !matches!(r.work, Work::Mandible(_))) {
            let mut t = format!("{} · {}", r.work.label(), time(r.started.elapsed().as_secs_f64()));
            if let Some(l) = r.left { t += &format!(" · reste environ {}", time(l)); }
            let said = r.said().to_string();
            ui.add(egui::ProgressBar::new(r.fraction.unwrap_or(0.0)).desired_height(6.0).animate(true));
            ui.label(t);
            if !said.is_empty() { help(ui, said); }
            let next: Vec<&str> = app.ui.more.begin.queue.iter().map(|w| w.label()).collect();
            if !next.is_empty() { help(ui, format!("Ensuite : {}", next.join(", "))); }
            if ui.button("Arrêter").clicked() { app.ui.more.begin.queue.clear(); app.ui.more.begin.run = None; app.say("Calcul arrêté"); }
            return;
        }
        let own = Work::Mandible(None).label();
        if let Some(e) = app.ui.more.begin.failed.as_ref().filter(|e| !e.starts_with(own)) { bad(ui, e.clone()); }
        let mut todo = vec![];
        if map.is_none() {
            match ai::problem(Work::Segmentation) {
                Some(e) => { bad(ui, e); if ui.button("Dossier du programme…").on_hover_text("Le dossier « segmentation » d'OMFS Planner").clicked() { app.choose("Dossier « segmentation »", services::system::Ask::Folder, &[], |a, f| { let ok = f[0].join("segment.py").is_file(); if ok { let _ = services::system::remember("segmentation", plan::json::Json::str(f[0].to_string_lossy())); } else { a.warn("segment.py n'est pas dans ce dossier"); } }); } }
                None => { help(ui, "Environ 3 minutes"); todo.push(Work::Segmentation); }
            }
        }
        // Made by the earlier program: usable, but better can be had. It is kept under another name.
        if let Some(lying) = old && ai::problem(Work::Segmentation).is_none() {
            if lying { bad(ui, "Ancienne segmentation, faite sur des coupes couchées : des dents ou de la mandibule peuvent manquer"); } else { help(ui, "Ancienne segmentation : les dents peuvent être plus fidèles"); }
            if ui.button("Refaire (environ 3 min)").on_hover_text("L'ancienne est gardée à côté, sous un autre nom").clicked() { ask(app, Work::Segmentation); }
        }
        if !todo.is_empty() && big(ui, "Démarrer").on_hover_text("En arrière-plan : on peut continuer à travailler. Rien ne quitte l'ordinateur ; les résultats sont écrits à côté du CBCT").clicked() { for w in todo { ask(app, w); } }
    });
}

fn launch_fit(app: &mut App, hu: Option<f64>) {
    let Some((id, from)) = fit::start(app.case()) else { return };
    let case = app.case().clone();
    app.ui.more.begin.failed = None;
    match ai::start(Work::Mandible(hu), None, Some(Box::new(move || fit::given(&case).map(|g| (g.maps, Some(g.gray)))))) {
        Ok(r) => { app.ui.more.begin.sent = Some(Sent::Bone(id, from)); app.ui.more.begin.run = Some(r); }
        Err(e) => app.warn(e),
    }
}

/// The mandible of the plan, even from a file: its surface taken from the CBCT, away from the teeth.
fn hounsfield(app: &mut App, ui: &mut Panel) {
    if app.case().seg.is_some() || fit::problem(app.case()).is_some() { return; }
    let name = fit::bone(app.case()).map_or(String::new(), |o| o.name.clone());
    boxed(ui, "Mandibule par unités Hounsfield", |ui| {
        if let Some(r) = &app.ui.more.begin.run {
            let mine = matches!(r.work, Work::Mandible(_));
            if mine { ui.add(egui::ProgressBar::new((r.started.elapsed().as_secs_f32() / 100.0).min(0.95)).desired_height(6.0).animate(true)); }
            ui.label(if mine { format!("Calcul en cours (1 à 2 min) · {}", time(r.started.elapsed().as_secs_f64())) } else { format!("Après : {}", r.work.label()) });
            if mine { help(ui, "On peut continuer à travailler, sans modifier la mandibule."); if ui.button("Arrêter").clicked() { app.ui.more.begin.run = None; app.say("Calcul arrêté"); } }
            return;
        }
        if let Some(e) = ai::problem(Work::Mandible(None)) { return bad(ui, e); }
        let done = fit::current(app.case()).cloned();
        match &done {
            Some(f) => good(ui, comma(f.said.clone())),
            None => help(ui, format!("Loin des dents (corps, branche montante, condyles), le bord de « {name} » est repris du CBCT. Près des dents, il reste comme il est. Dents et canal ne changent pas.")),
        }
        if !fit::has_teeth(app.case()) { bad(ui, "Pas de dents séparées : les couronnes ne sont pas protégées"); }
        if done.is_some() { app.number(ui, "Seuil", unit(-1000.0, 3000.0, " HU"), |c| c.fit.as_ref().map_or(0.0, |f| f.hu), |c, v| if let Some(f) = &mut c.fit { f.hu = v; }); help(ui, "Plus bas : l'os s'épaissit. Plus haut : il s'amincit."); }
        let hu = done.as_ref().map(|f| f.hu);
        let free = app.job.is_none();
        ui.add_enabled_ui(free, |ui| {
            if done.is_none() { if big(ui, "Ajuster la mandibule au CBCT").clicked() { launch_fit(app, None); } }
            else { ui.horizontal(|ui| {
                if ui.button("Recalculer").on_hover_text("Avec ce seuil, à partir de la mandibule d'avant").clicked() { launch_fit(app, hu); }
                if ui.button("Mandibule d'avant").on_hover_text("Revenir à celle d'avant l'ajustement").clicked() { app.run("Mandibule d'avant", Box::new(fit::back)); }
            }); }
        });
        if let Some(f) = &done && f.guides.iter().any(|g| app.case().get(*g).is_some()) { bad(ui, "Un guide a été fait sur l'ancienne mandibule : refaites-le"); }
        if let Some(e) = app.ui.more.begin.failed.as_ref().filter(|e| e.starts_with(Work::Mandible(None).label())) { bad(ui, e.clone()); }
    });
}

/// Without AI, by the CBCT's gray values alone: the bone, the skin and the airway.
fn by_gray(app: &mut App, ui: &mut Panel) {
    if app.case().scan.is_none() { return; }
    boxed(ui, "Par unités Hounsfield, sans IA", |ui| {
        let (free, hu) = (app.job.is_none(), app.case().tissue.as_ref().map(|t| t.hu));
        ui.horizontal(|ui| {
            if ui.add_enabled(free && app.case().seg.is_none(), egui::Button::new("Os")).on_hover_text("Un seul solide : ce qui est plus dense que le seuil").clicked() {
                app.run("Os par unités Hounsfield", Box::new(|c, p| { p.say("Seuil"); let s = seg::from_gray(c)?; seg::open(c, s, p) }));
            }
            if hu.is_none() && ui.add_enabled(free, egui::Button::new("Peau et voies aériennes")).on_hover_text("La peau du visage et le pharynx, sans l'air du nez ni de la bouche. Remplace ceux déjà au plan").clicked() { app.run("Peau et voies aériennes", Box::new(|c, p| tissue::make(c, None, p).map(comma))); }
        });
        if hu.is_none() { return; }
        let volume = tissue::airway(app.case()).map(|o| o.mesh.volume() / 1000.0);
        for (o, t) in [(plan::soft::skin(app.case()), "Peau".to_string()), (tissue::airway(app.case()), volume.map_or(String::new(), |v| comma(format!("Voies aériennes : {v:.1} cm³"))))].into_iter().filter_map(|(o, t)| Some(((o?.id, o?.visible), t))).collect::<Vec<_>>() {
            ui.horizontal(|ui| { if eye(ui, o.1).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(o.0).unwrap().visible = !o.1; Ok(()) }); } ui.label(t); });
        }
        app.number(ui, "Seuil air / tissus", unit(-1000.0, 1000.0, " HU"), |c| c.tissue.as_ref().map_or(0.0, |t| t.hu), |c, v| if let Some(t) = &mut c.tissue { t.hu = v; });
        ui.horizontal(|ui| {
            if ui.add_enabled(free, egui::Button::new("Recalculer")).on_hover_text("Peau et voies aériennes, avec ce seuil").clicked() { app.run("Peau et voies aériennes", Box::new(move |c, p| tissue::make(c, hu, p).map(comma))); }
            if ui.add_enabled(free, egui::Button::new("Seuil automatique")).on_hover_text("Le milieu entre l'air et les tissus de ce CBCT").clicked() { app.run("Peau et voies aériennes", Box::new(|c, p| tissue::make(c, None, p).map(comma))); }
        });
    });
}

/// « Segmentation à vérifier »: there only while one is open.
pub fn panel(app: &mut App, ui: &mut Panel) {
    let Some(s) = app.case().seg.clone() else { return };
    if app.ui.more.begin.after && app.job.is_none() { app.ui.more.begin.after = false; ask(app, Work::Mandible(None)); }
    let mut changed = false;
    let mut doubt = vec![];
    for (k, p) in s.pieces.iter().enumerate() {
        let id: Id = p.object;
        let Some((seen, color)) = app.case().get(id).map(|o| (plan::teeth::seen(app.case(), id), o.color)) else { continue };
        boxed(ui, "", |ui| ui.push_id(k, |ui| {
            ui.horizontal(|ui| {
                if eye(ui, seen).clicked() { app.now("Montrer ou cacher", move |c| { plan::teeth::show(c, id, !seen); Ok(()) }); }
                dot(ui, color);
                ui.strong(s.name(k));
            });
            let n = p.volumes.len();
            let all: f64 = p.volumes.iter().sum::<f64>() / 1000.0;
            if n == 0 { help(ui, "vide"); }
            else if s.doubtful(k) { doubt.push(s.name(k)); bad(ui, comma(format!("{n} morceaux : {} cm³", p.volumes.iter().take(4).map(|v| format!("{:.1}", v / 1000.0)).collect::<Vec<_>>().join(" ; ")))); }
            else { help(ui, comma(format!("{n} morceau{} · {all:.1} cm³", if n > 1 { "x" } else { "" }))); }
            if !s.gray() && seen && seg::STRUCTURES[k].1 == plan::case::Role::Nerve && let Some(o) = app.case().get(id) { crate::canal::legend(app, ui, o); }
            if !s.gray() && n > 0 && seg::STRUCTURES[k].1 == plan::case::Role::Teeth {
                let shared = plan::teeth::of(app.case(), id).count();
                ui.horizontal(|ui| {
                    let on = shared > 0;
                    if ui.add_enabled_ui(app.job.is_none(), |ui| toggle(ui, on, "Une dent à la fois")).inner.on_hover_text(if on { "Revenir à l'arcade en une pièce" } else { "Chaque dent devient un objet, avec son numéro quand il est sûr. L'arcade est cachée et reste intacte" }).clicked() {
                        if on { app.now("Arcade en une pièce", move |c| plan::teeth::join(c, id).map(|_| ())); } else { app.run("Une dent à la fois", Box::new(move |c, p| plan::teeth::split(c, id, p))); }
                    }
                    if on { help(ui, format!("{shared} dents")); }
                });
                if shared > 0 { return; }
            }
            if !seen { return; }
            macro_rules! row { ($ui:expr, $t:expr, $n:expr, $f:ident) => { changed |= app.number($ui, $t, $n, |c| c.seg.as_ref().map_or(0.0, |s| s.pieces[k].$f), |c, v| if let Some(s) = &mut c.seg { s.pieces[k].$f = v; }) } }
            if s.gray() { row!(ui, "Seuil", unit(-1000.0, 3000.0, " HU"), level) } else if s.probabilities() { row!(ui, "Seuil", unit(5.0, 95.0, " %"), level) }
            ui.collapsing("Réglages", |ui| {
                row!(ui, "Plus petit morceau", unit(0.0, 2000.0, " mm³"), least);
                row!(ui, "Lissage", count(0.0, 60.0), smooth);
                changed |= app.tick(ui, "Retirer les cavités internes", "Poches fermées, invisibles du dehors et gênantes à l'impression", |c| c.seg.as_ref().is_some_and(|s| s.pieces[k].pockets), |c, v| if let Some(s) = &mut c.seg { s.pieces[k].pockets = v; });
            });
        }));
    }
    if changed { app.ui.more.begin.remake = true; }

    if !s.gray() {
        boxed(ui, "Corriger un morceau", |ui| {
            help(ui, "Un morceau mal étiqueté, par exemple un bout de maxillaire collé à la mandibule : à qui le donner, puis cliquez-le.");
            ui.horizontal_wrapped(|ui| {
                for (i, t) in seg::STRUCTURES.iter().map(|s| s.0).enumerate() { ui.selectable_value(&mut app.ui.more.begin.target, Some(i), t); }
                ui.selectable_value(&mut app.ui.more.begin.target, None, "Supprimer");
            });
            let on = app.tool == Tool::Piece;
            if toggle(ui, on, "Cliquer un morceau").clicked() { app.stop_brush(); app.tool = if on { Tool::None } else { Tool::Piece }; app.redraw(); }
        });
    }
    if s.probabilities() && app.ui.more.begin.own {
        boxed(ui, "Mandibule par unités Hounsfield", |ui| {
            if let Some(r) = app.ui.more.begin.run.as_ref().filter(|r| matches!(r.work, Work::Mandible(_))) {
                ui.label(format!("Calcul en cours (environ 1 min) · {}", time(r.started.elapsed().as_secs_f64())));
                if ui.button("Arrêter").clicked() { app.ui.more.begin.run = None; }
                return;
            }
            match &s.mandible { Some((_, t)) => good(ui, t.clone()), None => help(ui, "Mandibule de l'IA. L'ajuster : loin des dents, sa surface vient du CBCT ; dents et canal ne changent pas.") }
            let hu = s.mandible.as_ref().map(|m| m.0);
            if hu.is_some() { app.number(ui, "Seuil", unit(-1000.0, 3000.0, " HU"), |c| c.seg.as_ref().and_then(|s| s.mandible.as_ref()).map_or(0.0, |m| m.0), |c, v| if let Some(m) = c.seg.as_mut().and_then(|s| s.mandible.as_mut()) { m.0 = v; }); }
            ui.horizontal(|ui| {
                if ui.button(if hu.is_some() { "Recalculer" } else { "Ajuster la mandibule au CBCT" }).clicked() { ask(app, Work::Mandible(hu)); }
                if s.can_go_back() && ui.button("Mandibule de l'IA").on_hover_text("Revenir à celle d'avant l'ajustement").clicked() { app.now("Mandibule de l'IA", seg::back_to_ai); }
            });
        });
    }
    if !doubt.is_empty() { bad(ui, format!("À vérifier : {} en plusieurs morceaux", doubt.join(", "))); }
    let busy = app.job.is_some() || app.ui.more.begin.run.as_ref().is_some_and(|r| matches!(r.work, Work::Mandible(_)));
    if ui.add_enabled_ui(!busy, |ui| big(ui, "Valider")).inner.on_hover_text("Garde les structures visibles comme os, dents et nerf du plan ; les voxels quittent la mémoire").clicked() && app.tell("Valider la segmentation", seg::finish) {
        app.tool = Tool::None;
        app.enter(Section::Case);
    }
    help(ui, "Les structures cachées ici ne sont pas gardées.");
}

pub fn click(app: &mut App, object: Id, at: DVec3) {
    let to = app.ui.more.begin.target;
    app.run("Corriger un morceau", Box::new(move |c, _| seg::give(c, object, at, to)));
}
