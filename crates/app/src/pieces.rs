//! The upper printed model cut into segments: seen from above, a dashed cut follows the mouse along the arch and a double
//! click places it; those proposed between the teeth are chosen with a click. Then every model written at once.
use crate::app::{App, Section};
use crate::bite::{lines, pose};
use crate::camera::Camera;
use crate::decor::{Decor, Extra};
use crate::more::comma;
use crate::tools::Tool;
use crate::view::DOUBLE_CLICK;
use crate::widgets::*;
use eframe::egui::{Color32, Ui as Panel};
use kernel::Mesh;
use kernel::glam::{DVec3, Vec2};
use plan::case::Id;
use plan::pieces::{self, Arch, Cut, Mark, Written};
use plan::splint::fr;
use plan::{model, params};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What is drawn for the chosen cuts of a model.
struct Shown { key: (usize, u64), chosen: Vec<Mark>, cuts: Vec<Cut>, tinted: Vec<Arc<Mesh>> }
#[derive(Default)]
pub struct Ui {
    hover: Option<usize>,
    /// The free cut under the mouse.
    free: Option<Cut>,
    shown: Option<Shown>,
    last: Option<(Instant, Vec2)>,
    /// Look at it from above as soon as it is read.
    look: bool,
    /// Ticked or not by hand; else what is visible is exported.
    ticked: HashMap<Id, bool>,
    written: Arc<Mutex<Vec<Written>>>,
}

fn now(app: &App) -> Option<(Id, Id, Arc<Arch>)> {
    let scan = if let Tool::Saw(id) = app.tool { id } else { model::scan(app.case())? };
    let id = pieces::cuttable(app.case(), scan).ok()?;
    if !pieces::segments_of(app.case(), scan).is_empty() { return None; }
    Some((scan, id, pieces::ready(app.case(), scan)?))
}

pub fn prompt(app: &App) -> String {
    let n = now(app).map_or(0, |(s, ..)| model::of(app.case(), s).cuts.len());
    format!("Double-clic : poser le trait jaune   ·   Clic : choisir ou enlever un trait   ·   {n} trait(s), {} segment(s)   ·   Entrée ou Échap : terminer", n + 1)
}

pub fn take(app: &mut App, scan: Id) {
    let on = app.tool == Tool::Saw(scan);
    app.stop_brush();
    app.tool = if on { Tool::None } else { Tool::Saw(scan) };
    let u = &mut app.ui.more.pieces;
    (u.hover, u.free, u.last, u.look) = (None, None, None, !on);
    if !on {
        if let Some(m) = model::of(app.case(), scan).id && app.case().get(m).is_some_and(|o| !o.visible) { app.now("Montrer le modèle", |c| { c.get_mut(m).unwrap().visible = true; Ok(()) }); }
        if pieces::ready(app.case(), scan).is_none() { app.run("Lire l'arcade", Box::new(move |c, _| pieces::read(c, scan).map(|a| format!("{} traits proposés entre les dents", a.proposed.len())))); }
    }
    app.redraw();
}

pub fn before_frame(app: &mut App) {
    if app.active != Section::Model && !matches!(app.tool, Tool::Saw(_)) { return; }
    let Some((scan, id, a)) = now(app) else { app.ui.more.pieces.shown = None; return };
    let chosen = model::of(app.case(), scan).cuts;
    let o = app.case().get(id).unwrap();
    let (key, place) = ((Arc::as_ptr(&a) as usize, o.mesh.uid), o.pose);
    if app.ui.more.pieces.shown.as_ref().is_none_or(|s| s.key != key || s.chosen != chosen) {
        let tinted = if chosen.is_empty() { vec![] } else { a.split(&o.mesh, &chosen).unwrap_or_default().into_iter().map(Arc::new).collect() };
        let u = &mut app.ui.more.pieces;
        (u.shown, u.hover, u.free) = (Some(Shown { key, cuts: a.shown(&chosen), chosen, tinted }), None, None);
        app.redraw();
    }
    if std::mem::take(&mut app.ui.more.pieces.look) {
        let o = app.case().get(id).unwrap();
        let (lo, hi) = (o.mesh.min, o.mesh.max);
        let to = Camera { rot: (kernel::glam::DQuat::from_mat3(&place.matrix3) * a.from_above()).as_quat().normalize(), ortho: true, auto_ortho: true, ..app.cam };
        let to = to.framed((o.center().as_vec3(), (hi - lo).length() / 2.0), app.view_size());
        app.go(to);
    }
}

pub fn decor(app: &App, d: &mut Decor) {
    let cutting = matches!(app.tool, Tool::Saw(_));
    if app.active != Section::Model && !cutting { return; }
    let (Some((_, id, a)), Some(s)) = (now(app), &app.ui.more.pieces.shown) else { return };
    let o = app.case().get(id).unwrap();
    if !o.visible || !cutting && s.chosen.is_empty() { return; }
    // Only the model, while it is cut: the other arch would be in front of it.
    if cutting { for x in app.case().objects.iter().filter(|x| x.visible && x.id != id) { d.faded.insert(x.id, 0.0); } }
    if s.tinted.len() > 1 {
        for (i, m) in s.tinted.iter().enumerate() {
            let c = params::SEG_COLOURS[i % params::SEG_COLOURS.len()];
            let mix = |k: usize| o.color[k] * 0.55 + c[k] * 0.45;
            d.meshes.push(Extra { mesh: m.clone(), pose: pose(&o.pose), color: [mix(0), mix(1), mix(2), 1.0], flat: false });
        }
        for (i, p) in a.numbers(&s.chosen).into_iter().enumerate() { d.labels.push((o.pose.transform_point3(p), format!("{}", i + 1), Color32::WHITE)); }
        d.faded.insert(id, 0.0);
    }
    let u = &app.ui.more.pieces;
    if cutting { lines(d, &a.guide, &o.pose, params::SEG_ARCH_COLOUR, None); }
    lines(d, &a.midline, &o.pose, params::SEG_MIDLINE_COLOUR, None);
    // Dashes measured as seen from above: regular even on the steep sides of the teeth.
    let dashed = |c: &Cut| c.line.iter().filter(|e| (a.frame.flat2(((e[0] + e[1]) / 2.0).as_dvec3()).distance(c.point) / params::SEG_DASH) as i64 % 2 == 0).copied().collect::<Vec<_>>();
    for (i, c) in s.cuts.iter().enumerate() {
        if cutting && u.hover == Some(i) { lines(d, &c.line, &o.pose, params::SEG_HOVER_COLOUR, None); }
        else if pieces::picked(&s.chosen, c) { lines(d, &c.line, &o.pose, params::SEG_CHOSEN_COLOUR, None); }
        else if cutting { lines(d, &dashed(c), &o.pose, params::SEG_CANDIDATE_COLOUR, None); }
    }
    if cutting && let Some(c) = &u.free { lines(d, &dashed(c), &o.pose, params::SEG_HOVER_COLOUR, None); }
}

fn cut_at(app: &App, id: Id, p: Vec2) -> Option<usize> {
    let (m, size) = (pose(&app.case().get(id)?.pose), app.view_size());
    app.ui.more.pieces.shown.as_ref()?.cuts.iter().enumerate().filter_map(|(i, c)| {
        let d = c.line.iter().filter_map(|e| app.cam.project(m.transform_point3((e[0] + e[1]) / 2.0), size)).map(|q| q.distance(p)).fold(f32::MAX, f32::min);
        (d < params::SEG_HOVER_PX as f32).then_some((d, i))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}
/// The free cut through the mouse: on the model, else in the plane of the crowns.
fn free_at(app: &App, scan: Id, id: Id, a: &Arch, p: Vec2) -> Option<f64> {
    let ray = app.cam.ray(p, app.view_size());
    let back = app.case().get(id)?.pose.inverse();
    let at: DVec3 = match app.pick_where(ray, |o| o.id == id) {
        Some(h) => back.transform_point3(h.at),
        None => {
            let (o, d) = (back.transform_point3(ray.0.as_dvec3()), back.transform_vector3(ray.1.as_dvec3()));
            let n = a.frame.occlusal;
            if d.dot(n).abs() < 1e-6 { return None; }
            o + d * ((a.frame.at(Default::default(), a.height) - o).dot(n) / d.dot(n))
        }
    };
    a.place(a.frame.flat2(at), &model::of(app.case(), scan).cuts)
}

pub fn hover(app: &mut App, scan: Id, p: Vec2) {
    let Some((_, id, a)) = now(app) else { return };
    let on = cut_at(app, id, p);
    let free = if on.is_none() { free_at(app, scan, id, &a, p).map(|s| a.cut(s, true)) } else { None };
    let u = &mut app.ui.more.pieces;
    if u.hover != on || u.free.as_ref().map(|c| c.s) != free.as_ref().map(|c| c.s) { (u.hover, u.free) = (on, free); app.redraw(); }
}

pub fn click(app: &mut App, scan: Id, p: Vec2) {
    let Some((_, id, a)) = now(app) else { return };
    let second = app.ui.more.pieces.last.replace((Instant::now(), p)).is_some_and(|l| l.0.elapsed().as_millis() < DOUBLE_CLICK && l.1.distance(p) < params::SEG_HOVER_PX as f32);
    let on = cut_at(app, id, p).and_then(|i| app.ui.more.pieces.shown.as_ref().map(|s| Mark { s: s.cuts[i].s, free: s.cuts[i].free }));
    match (on, second) {
        (Some(m), false) => { app.now("Trait sur le modèle", |c| pieces::toggle(c, scan, m)); }
        (None, true) => match free_at(app, scan, id, &a, p) {
            Some(s) => { app.now("Trait libre sur le modèle", |c| pieces::toggle(c, scan, Mark { s, free: true })); }
            None => app.warn("Trop loin de l'arcade, ou trop près d'un trait choisi"),
        },
        _ => {}
    }
}

pub fn panel(app: &mut App, ui: &mut Panel) {
    let Some(scan) = model::scan(app.case()) else { return help(ui, "Créez d'abord le modèle du haut.") };
    let free = app.job.is_none();
    let made = pieces::segments_of(app.case(), scan);
    if !made.is_empty() {
        for id in made {
            let o = app.case().get(id).unwrap();
            let (name, seen, color, ml) = (o.name.clone(), o.visible, o.color, o.mesh.volume() / 1000.0);
            ui.horizontal(|ui| {
                if eye(ui, seen).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(id).unwrap().visible = !seen; Ok(()) }); }
                dot(ui, color);
                if ui.selectable_label(app.selected == Some(id), comma(format!("{name}   {ml:.1} mL"))).clicked() { app.selected = Some(id); app.redraw(); }
            });
        }
        help(ui, "Chaque segment est un solide fermé, sur la même base. Un texte s'ajoute dans « Texte ».");
        if ui.add_enabled_ui(free, |ui| wide(ui, "Annuler la séparation")).inner.on_hover_text("Les segments et leurs textes sont enlevés, les traits choisis restent").clicked() { app.now("Annuler la séparation", |c| { pieces::unsplit(c, scan); Ok(()) }); }
        return;
    }
    if let Err(e) = pieces::cuttable(app.case(), scan) { return help(ui, format!("{e}.")); }
    let cutting = app.tool == Tool::Saw(scan);
    if ui.add_enabled_ui(free, |ui| ui.add_sized([ui.available_width(), 28.0], eframe::egui::Button::new("Choisir les traits").selected(cutting))).inner.on_hover_text("Vue de dessus. Le trait jaune suit la souris : double-cliquez pour le poser. Pointillés noirs : un clic les choisit").clicked() { take(app, scan); }
    let n = model::of(app.case(), scan).cuts.len();
    if n > 0 {
        ui.horizontal(|ui| {
            sign(ui, Some(true));
            ui.label(format!("{n} trait{}, {} segments", if n > 1 { "s" } else { "" }, n + 1));
            if cross(ui).on_hover_text("Effacer les traits").clicked() { app.now("Effacer les traits", |c| { model::set(c, scan, |d| d.cuts.clear()); Ok(()) }); }
        });
        if ui.add_enabled_ui(free, |ui| big(ui, "Séparer les segments")).inner.on_hover_text("Sans épaisseur de coupe : rien n'est retiré. Le modèle entier est gardé, caché. La barre de renfort n'est pas dans les segments").clicked() {
            app.tool = Tool::None;
            app.run("Séparer les segments", Box::new(move |c, p| pieces::split(c, scan, p)));
        }
    }
    help(ui, "Racines non visibles sans CBCT : pour un montage sur modèles, jamais pour planifier l'ostéotomie.");
}

pub fn export(app: &mut App, ui: &mut Panel) {
    let all = pieces::printable(app.case());
    if all.is_empty() { return help(ui, "Aucun modèle à exporter pour l'instant."); }
    let mut wanted = vec![];
    for id in all {
        let o = app.case().get(id).unwrap();
        let (name, uid) = (o.name.clone(), o.mesh.uid);
        let mut on = *app.ui.more.pieces.ticked.get(&id).unwrap_or(&o.visible);
        if ui.checkbox(&mut on, name).changed() { app.ui.more.pieces.ticked.insert(id, on); }
        if on { wanted.push(id); }
        let l = app.ui.more.pieces.written.lock().unwrap().iter().find(|w| w.object == id && w.uid == uid).cloned();
        if let Some(w) = l {
            ui.indent(id, |ui| if w.problems.is_empty() { good(ui, format!("{} : fermé, {} mL, {:.0} × {:.0} × {:.0} mm", w.file, fr(w.volume / 1000.0, 1), w.size.x, w.size.y, w.size.z)) } else { bad(ui, format!("{} : {}", w.file, w.problems.join(", "))) });
        }
    }
    let n = wanted.len();
    if ui.add_enabled_ui(app.job.is_none() && n > 0, |ui| wide(ui, if n > 1 { format!("Exporter {n} STL…") } else { "Exporter le STL…".into() })).inner.on_hover_text("Un fichier par modèle, en mm, dans le dossier choisi. Chaque fichier est relu et vérifié. Un scan d'origine n'est jamais écrasé").clicked() {
        app.choose("Dossier des STL", services::system::Ask::Folder, &[], move |a, f| {
            let (folder, to) = (f[0].clone(), a.ui.more.pieces.written.clone());
            a.run("Exporter les modèles", Box::new(move |c, p| {
                let l = pieces::export(c, &wanted, &folder, p)?;
                let bad = l.iter().filter(|w| !w.problems.is_empty()).count();
                let t = if bad == 0 { format!("{} STL enregistrés, relus : prêts à imprimer", l.len()) } else { format!("⚠ {} STL enregistrés, {bad} à corriger avant d'imprimer", l.len()) };
                *to.lock().unwrap() = l;
                Ok(t)
            }));
        });
    }
}
