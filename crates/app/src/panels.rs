//! The top bar and the right-hand panels, in the add-on's order.
use plan::params::CMD;
use crate::app::{App, Section};
use crate::camera::Axis;
use crate::more::comma;
use crate::tools::Tool;
use crate::widgets::*;
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Ui as Panel, vec2};
use plan::case::{Case, Id, Object, Role};
use plan::movement::{self, Preset};
use plan::ortho::{self, Kind, Stop, Stopped};
use plan::section::Plane;
use plan::{analysis, ceph, condyle, frame, genio, landmarks, params};
use std::path::PathBuf;

/// How one looks and what one is about to do: nothing here belongs to the case.
pub struct Ui {
    pub ask_open: Option<PathBuf>,
    pub names: bool,
    pub planes: bool,
    pub planes_always: bool,
    pub measures_always: bool,
    pub section: plan::section::Section,
    pub pair: [Option<Id>; 2],
    pub map_pair: [Option<Id>; 2],
    /// The distance map shown.
    pub map: Option<(Id, Id)>,
    pub bands: (f64, f64),
    pub closest: bool,
    pub rename: Option<(Id, String)>,
    pub safety: Option<(u64, Vec<(String, Option<f64>, f64)>)>,
    pub more: crate::more::Ui,
    pub scroll_to: Option<Section>,
    /// The window of the movements over the view.
    pub table: crate::table::Place,
    pub over_table: bool,
}
impl Default for Ui {
    fn default() -> Self {
        Self { ask_open: None, names: false, planes: true, planes_always: false, measures_always: false, section: Default::default(), pair: [None; 2], map_pair: [None; 2], map: None, bands: analysis::DEFAULTS, closest: true, rename: None, safety: None, more: Default::default(), scroll_to: None, table: crate::table::Place::kept(), over_table: false }
    }
}

pub const MESHES: &[&str] = &["stl", "obj", "ply"];

pub fn ask_files(app: &mut App) {
    app.choose("Fichiers à ouvrir : cas, STL, CBCT", services::system::Ask::Files, &[], |a, f| a.take_files(f));
}
fn ask_folder(app: &mut App) { app.choose("Dossier à importer (CBCT, STL)", services::system::Ask::Folder, &[], |a, f| a.take_files(f)); }

pub fn delete_selected(app: &mut App) {
    let Some(o) = app.object() else { return };
    if o.locked { let t = format!("{} est verrouillé : ouvrez son cadenas pour le supprimer", o.name); return app.warn(t); }
    let (id, name) = (o.id, o.name.clone());
    if app.now("Supprimer", |c| { c.remove(id); Ok(()) }).is_some() { app.selected = None; app.say(format!("{name} supprimé   ·   {CMD}+Z pour le ravoir")); }
}

pub fn all(app: &mut App, ui: &mut Panel) {
    top(app, ui);
    bottom(app, ui);
    let side = egui::Panel::right("panneau").resizable(true).default_size(app.refresh.width).size_range(300.0..=520.0).show(ui, |ui| {
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        // Held while the folds open: the panel is too short before.
        if let Some((y, t)) = app.refresh.scroll_to { area = area.vertical_scroll_offset(y); if t.elapsed().as_millis() > 400 { app.refresh.scroll_to = None; } ui.ctx().request_repaint(); }
        let out = area.show(ui, |ui| {
            ui.add_space(2.0);
            if app.ui.more.print.open { return crate::print::panels(app, ui); }
            fold_guide(app, ui);
            case_panel(app, ui);
            if app.case().seg.is_some() { section(app, ui, Section::Seg, "Segmentation à vérifier", crate::begin::panel); }
            section(app, ui, Section::Objects, "Objets", objects);
            section(app, ui, Section::View, "Vue", view);
            section(app, ui, Section::Analysis, "Coupe et analyses", analyses);
            section(app, ui, Section::Registration, "Superposition des empreintes", crate::more::registration);
            section(app, ui, Section::Landmarks, "Repères", landmarks_panel);
            section(app, ui, Section::Frame, "Référentiel", frame_panel);
            section(app, ui, Section::Genio, "Génioplastie : trait", genio_panel);
            section(app, ui, Section::GenioMove, "Génioplastie : mouvement", genio_move);
            section(app, ui, Section::Ortho, "Ostéotomies orthognathiques", ortho_panel);
            section(app, ui, Section::Lefort, "Mouvement du Le Fort", lefort);
            section(app, ui, Section::Condyle, "Rotation condylienne", condyle_panel);
            section(app, ui, Section::Intermediate, "Splint intermédiaire", crate::splints::step);
            section(app, ui, Section::Ceph, "Céphalométrie du plan", ceph_panel);
            crate::more::panels(app, ui);
            section(app, ui, Section::Assistant, "Assistant IA (MCP)", assistant);
            ui.add_space(30.0);
        });
        app.refresh.scroll = out.state.clamped_offset().y;
    });
    app.refresh.width = side.response.rect.width();
    floating(app, ui.ctx());
    ask(app, ui.ctx());
    app.recover_windows();
}

/// A folding panel. The last one used is the active one: a blue mark, and its helpers in the view.
pub fn section(app: &mut App, ui: &mut Panel, s: Section, title: &str, body: fn(&mut App, &mut Panel)) {
    if !app.has(s) { return; }
    let open = app.open.contains(&s);
    let active = app.active == s && open;
    let (r, head) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if active { Color32::from_rgb(44, 66, 96) } else if head.hovered() { Color32::from_gray(62) } else { Color32::from_gray(52) });
    if active { p.rect_filled(egui::Rect::from_min_size(r.min, vec2(3.0, r.height())), 1.0, Color32::from_rgb(90, 165, 255)); }
    let c = r.left_center() + vec2(14.0, 0.0);
    let t = if open { vec![c + vec2(-4.5, -2.5), c + vec2(4.5, -2.5), c + vec2(0.0, 3.5)] } else { vec![c + vec2(-2.5, -4.5), c + vec2(3.5, 0.0), c + vec2(-2.5, 4.5)] };
    p.add(egui::Shape::convex_polygon(t, Color32::from_gray(190), egui::Stroke::NONE));
    p.text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(14.0), Color32::from_gray(235));
    if app.ui.scroll_to == Some(s) { app.ui.scroll_to = None; ui.scroll_to_rect(r, Some(egui::Align::TOP)); }
    if head.clicked() { if open { app.open.remove(&s); } else { app.open.insert(s); app.enter(s); } }
    if !open { return; }
    let shown = egui::Frame::NONE.inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 8 }).show(ui, |ui| ui.push_id(title, |ui| body(app, ui)));
    // A press anywhere in it makes it the active one.
    if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| shown.response.rect.intersect(ui.clip_rect()).contains(p)) && app.bare_panel(ui) { app.enter(s); }
}

impl App {
    fn bare_panel(&self, ui: &Panel) -> bool { ui.input(|i| i.pointer.interact_pos()).and_then(|p| ui.ctx().layer_id_at(p)).is_none_or(|l| l.order == egui::Order::Background) }
}

fn top(app: &mut App, ui: &mut Panel) {
    egui::Panel::top("barre").show(ui, |ui| ui.horizontal(|ui| {
        ui.add_space(4.0);
        let free = app.job.is_none();
        if ui.add_enabled(free, egui::Button::new("Ouvrir…")).on_hover_text(format!("Un cas enregistré, des STL, un CBCT ({CMD}+O). On peut aussi les glisser dans la fenêtre")).clicked() { ask_files(app); }
        if ui.add_enabled(free, egui::Button::new("Enregistrer")).on_hover_text(format!("{CMD}+S")).clicked() { app.save(false); }
        ui.separator();
        let sculpting = app.session.as_ref().map(|s| (!s.undo.is_empty(), !s.redo.is_empty()));
        let back = app.editor.next_undo().map(|s| s.to_string());
        let on = app.editor.next_redo().map(|s| s.to_string());
        if ui.add_enabled(free && (back.is_some() || sculpting.is_some_and(|s| s.0)), egui::Button::new("Annuler")).on_hover_text(format!("{} ({CMD}+Z)", back.unwrap_or_default())).clicked() { app.undo(false); }
        if ui.add_enabled(free && (on.is_some() || sculpting.is_some_and(|s| s.1)), egui::Button::new("Refaire")).on_hover_text(format!("{} ({CMD}+Shift+Z)", on.unwrap_or_default())).clicked() { app.undo(true); }
        ui.separator();
        ui.label("Objet actif");
        let name = app.object().map_or("aucun".to_string(), |o| o.name.clone());
        egui::ComboBox::from_id_salt("actif").width(190.0).selected_text(RichText::new(name).strong()).truncate().show_ui(ui, |ui| {
            let list: Vec<_> = app.case().objects.iter().filter(|o| o.visible).map(|o| (o.id, o.name.clone(), o.color)).collect();
            for (id, name, c) in list { ui.horizontal(|ui| { dot(ui, c); if ui.selectable_label(app.selected == Some(id), name).clicked() { app.selected = Some(id); app.end_sculpt(); app.redraw(); } }); }
        });
        if app.selected.is_some() && !app.ui.more.print.open {
            if ui.selectable_label(app.isolated.is_some(), "Isoler").on_hover_text("Ne montrer que lui ; encore une fois pour tout revoir (/)").clicked() { app.isolate(); }
            if app.object().is_some_and(|o| o.movement.as_ref().map_or(!o.locked, |m| !m.locked)) && ui.selectable_label(app.show.handles, "Poignées").on_hover_text("Flèches et anneaux pour le déplacer. Au clavier : G et R").clicked() { app.show.handles = !app.show.handles; app.redraw(); }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(6.0);
            let mut dirty = false;
            ui.menu_button("Modules", |ui| {
                help(ui, "La base est toujours là. Cochez ce dont vous vous servez.");
                for m in crate::app::Module::ALL { let mut on = !app.off.contains(m); if ui.checkbox(&mut on, m.label()).changed() { app.set_module(*m, on); } }
                ui.separator();
                let mut on = app.refresh.auto;
                if ui.checkbox(&mut on, "Actualiser toute seule").on_hover_text("Dès qu'une nouvelle version est prête et que vous ne touchez à rien. Sinon, un bouton « Actualiser » apparaît").changed() { app.set_auto_refresh(on); }
            });
            if app.refresh.newer() && ui.add_enabled(app.job.is_none(), egui::Button::new(RichText::new("Actualiser").strong().color(Color32::WHITE)).fill(Color32::from_rgb(40, 105, 190))).on_hover_text(format!("Une nouvelle version est prête. Votre travail, {CMD}+Z et la vue restent comme ils sont")).clicked() { app.refresh(); }
            if app.can_wire() { dirty |= ui.toggle_value(&mut app.show.wire, "Maillage").on_hover_text("Arêtes des triangles, et sommets quand on s'approche (W)").changed(); }
            let plan = !app.ui.more.print.open;
            if plan { dirty |= ui.toggle_value(&mut app.show.landmarks, "Repères").on_hover_text("Les garder toujours visibles. Sinon ils n'apparaissent que dans les panneaux qui s'en servent").changed(); }
            if plan && app.case().scan.is_some() {
                let mut on = app.show.planes_3d.iter().any(|p| *p);
                if ui.toggle_value(&mut on, "Radiographies en 3D").on_hover_text("Les trois coupes du CBCT dans la vue 3D").changed() { app.show.planes_3d = [on; 3]; dirty = true; }
                if ui.toggle_value(&mut app.show.slices, "Coupes").on_hover_text("Les trois vues de coupe à gauche").changed() {
                    dirty = true;
                    // One view had all the place: the slices come back first.
                    if app.full.pane.is_some() { app.show.slices = true; app.enlarge(3); }
                }
            }
            if dirty { app.redraw(); }
            if app.remote.server.is_some() && ui.button(RichText::new("Assistant branché").color(Color32::from_rgb(255, 190, 80))).on_hover_text("Un assistant peut voir le cas et agir dessus. Cliquer pour débrancher").clicked() { app.remote.server = None; }
        });
    }));
}

fn bottom(app: &mut App, ui: &mut Panel) {
    egui::Panel::bottom("aide").show(ui, |ui| ui.horizontal(|ui| {
        if let Some(j) = &app.job {
            ui.spinner();
            let t = j.started.elapsed().as_secs();
            ui.label(format!("{} : {}", j.label, j.progress.step()));
            ui.add(egui::ProgressBar::new(j.progress.get()).desired_width(220.0).text(format!("{} min {:02} s", t / 60, t % 60)));
            if ui.button("Arrêter").clicked() { j.progress.stop(); }
            return;
        }
        let p: egui::Pos2 = app.pointer.to_array().into();
        let slice = app.panes[..3].iter().any(|q| q.rect.is_some_and(|r| r.contains(p)));
        let twice = if app.full.pane.is_some() { "Double-clic : revenir aux quatre vues   ·   " } else if app.show.slices && app.case().scan.is_some() && !app.ui.more.print.open { "Double-clic : agrandir   ·   " } else { "" };
        let t = if app.ui.over_table { "Glisser : déplacer la fenêtre   ·   glisser un coin : changer sa taille   ·   double-clic : la remettre à sa place" }
            else if app.grab.is_some() { "X Y Z : axe   ·   chiffres : valeur exacte   ·   Shift : précis   ·   Ctrl : par crans   ·   clic ou Entrée : accepter   ·   Échap : annuler" }
            else if app.brush == Some(kernel::sculpt::Brush::Mask) && !slice && app.ui.more.shop.pick != crate::workshop::Pick::Brush { if app.ui.more.shop.pick == crate::workshop::Pick::Lasso { "Glisser : entourer la zone   ·   Ctrl : enlever   ·   deux doigts ou bouton du milieu : tourner   ·   Échap : terminer" } else { "Cliquer : prendre la face jusqu'à ses arêtes vives   ·   Ctrl : enlever   ·   glisser ou deux doigts : tourner   ·   Échap : terminer" } }
            else if app.session.as_ref().is_some_and(|s| s.paint.is_some()) && !slice { "Glisser : peindre   ·   Ctrl : effacer   ·   F : taille   ·   deux doigts ou bouton du milieu : tourner   ·   Échap : terminer" }
            else if app.brush.is_some() && !slice { "Glisser : sculpter   ·   Shift : lisser   ·   Ctrl : inverser   ·   F : taille   ·   Shift + F : force   ·   W : maillage   ·   deux doigts ou bouton du milieu : tourner   ·   Échap : ranger le pinceau" }
            else if slice { &format!("{twice}Molette ou deux doigts : coupe suivante   ·   glisser : viseur   ·   glisser à droite : contraste   ·   gauche + droite : défiler   ·   Ctrl + molette : zoom   ·   bouton du milieu : déplacer") }
            else { &format!("{twice}Glisser : tourner   ·   Shift + glisser : déplacer   ·   molette ou pincer : zoom   ·   C : centrer   ·   1 3 7 : vues   ·   5 : perspective   ·   clic : choisir   ·   G R : bouger, tourner   ·   H : cacher   ·   / : isoler") };
        ui.add(egui::Label::new(RichText::new(t).size(12.0).color(DIM)).truncate());
    }));
}

/// Messages, the plan's numbers over the view, the question before leaving a case.
fn floating(app: &mut App, ctx: &egui::Context) {
    app.notes.retain(|n| n.at.elapsed().as_secs() < if n.bad { 14 } else { 6 });
    let Some(view) = app.panes[3].rect.or(app.full.pane.and_then(|k| app.panes[k].rect)).filter(|_| app.snap.to.is_none()) else { return };
    if !app.notes.is_empty() {
        egui::Area::new(egui::Id::unique("messages")).fixed_pos(view.center_bottom() - vec2(0.0, 14.0)).pivot(Align2::CENTER_BOTTOM).interactable(false).show(ctx, |ui| {
            ui.set_max_width(view.width() * 0.7);
            for n in app.notes.iter().rev().take(4).rev() {
                egui::Frame::NONE.fill(if n.bad { Color32::from_rgb(120, 60, 20) } else { Color32::from_rgb(30, 70, 45) }).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| ui.label(RichText::new(&n.text).size(14.0).color(Color32::WHITE)));
            }
        });
    }
    // Only while a movement is being set: a locked one leaves the view clear.
    let moving = |p: &[Preset]| p.iter().filter_map(|p| movement::segment(app.case(), *p)).any(|o| o.visible && o.movement.as_ref().is_some_and(|m| !m.locked));
    let on = app.show.table && app.panes[3].rect.is_some() && match app.active { Section::Lefort | Section::Ceph => moving(&[Preset::Lefort, Preset::Bsso]), Section::Condyle => moving(&[Preset::ProxR, Preset::ProxL, Preset::Bsso]), Section::GenioMove => moving(&[Preset::Genio]), _ => false };
    app.ui.over_table = false;
    if !on || app.case().frame.is_none() { return; }
    let jaws = app.active != Section::GenioMove;
    let mut close = false;
    let presets: &[Preset] = match app.active { Section::GenioMove => &[Preset::Genio], Section::Condyle => &[Preset::Bsso, Preset::ProxR, Preset::ProxL], _ => &[Preset::Lefort, Preset::Bsso] };
    let mut place = app.ui.table;
    let over = crate::table::show(ctx, view, &mut place, |ui, k| {
        if jaws { ceph_table(app.case(), ui, "flottant", k); ui.add_space(6.0 * k); }
        moved_table(app.case(), ui, presets, k);
        if ui.small_button("Cacher").on_hover_text("Il revient par « Tableau dans la vue »").clicked() { close = true; }
    });
    app.ui.table = place;
    match over { Ok(o) => app.ui.over_table = o, Err(e) => app.warn(format!("Place de la fenêtre non gardée : {e}")) }
    if close { app.show.table = false; }
}

fn moved_table(case: &Case, ui: &mut Panel, presets: &[Preset], k: f32) {
    let Some(f) = case.frame else { return };
    egui::Grid::new("deplaces").num_columns(5).spacing([14.0 * k, 3.0 * k]).striped(true).show(ui, |ui| {
        for t in ["Déplacement", "Total", "G / D", "Ant / Post", "Haut / Bas"] { ui.label(RichText::new(t).color(DIM).size(12.0 * k)); }
        ui.end_row();
        for o in presets.iter().filter_map(|p| movement::segment(case, *p)) {
            for (name, a, b) in movement::tracked(case, o) {
                let d = frame::clinical(&f.matrix3, b - a);
                ui.label(name);
                ui.label(comma(format!("{:.1}", a.distance(b))));
                for c in ceph::cells(d) { ui.label(RichText::new(comma(c.clone())).color(if c == "0.0" { DIM } else { Color32::from_rgb(255, 200, 64) })); }
                ui.end_row();
            }
        }
    });
}

fn ceph_table(case: &Case, ui: &mut Panel, id: &str, k: f32) {
    egui::Grid::new(("ceph", id)).num_columns(4).spacing([14.0 * k, 3.0 * k]).striped(true).show(ui, |ui| {
        for t in ["Mesures", "Préop", "Planifié", "Écart"] { ui.label(RichText::new(t).color(DIM).size(12.0 * k)); }
        ui.end_row();
        let w = |v: Option<f64>| v.map_or("—".into(), |v| comma(format!("{v:.1}°")));
        for r in ceph::angles(case) {
            ui.label(r.label);
            ui.label(w(r.before));
            ui.label(w(r.after));
            match (r.before, r.after) { (Some(a), Some(b)) => { let d = b - a; ui.label(RichText::new(comma(format!("{d:+.1}°"))).color(if d.abs() >= 0.05 { Color32::from_rgb(255, 200, 64) } else { DIM })); } _ => { ui.label("—"); } }
            ui.end_row();
        }
    });
}

fn ask(app: &mut App, ctx: &egui::Context) {
    let Some(path) = app.ui.ask_open.clone() else { return };
    egui::Window::new("Changements non enregistrés").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| ui.horizontal(|ui| {
        if ui.button("Enregistrer d'abord").clicked() { app.ui.ask_open = None; app.save(false); }
        if ui.button("Ouvrir sans enregistrer").clicked() { app.ui.ask_open = None; app.open_now(path); }
        if ui.button("Rester ici").clicked() { app.ui.ask_open = None; }
    }));
}

// --- Panels

fn case_panel(app: &mut App, ui: &mut Panel) { section(app, ui, Section::Case, "Nouveau cas", new_case); }

fn new_case(app: &mut App, ui: &mut Panel) {
    let free = app.job.is_none();
    ui.add_enabled_ui(free, |ui| {
        if big(ui, "Choisir des fichiers…").on_hover_text("STL, CBCT, cas enregistré (.omfs)").clicked() { ask_files(app); }
        if wide(ui, "Choisir un dossier (CBCT, STL)…").clicked() { ask_folder(app); }
    });
    help(ui, "Ou glissez le tout dans la fenêtre : CBCT, os, dents, empreintes, peau. Le rôle de chaque objet est deviné par son nom.");
    crate::begin::new_case(app, ui);
    let c = app.case();
    if c.objects.is_empty() && c.scan.is_none() { return; }
    boxed(ui, "Prochaines étapes", |ui| for (done, t) in steps(app.case()) { ui.horizontal(|ui| { sign(ui, done.then_some(true)); ui.label(RichText::new(t).color(if done { DIM } else { Color32::from_gray(225) })); }); });
}

fn steps(c: &Case) -> Vec<(bool, &'static str)> {
    let has = |r: Role| c.of_role(r).next().is_some();
    vec![
        (c.scan.is_some(), "CBCT importé"),
        (has(Role::Bone), "Os segmentés"),
        (has(Role::Scan), "Empreintes des arcades"),
        (!c.landmarks.is_empty(), "Repères placés"),
        (c.frame.is_some(), "Référentiel construit"),
        (has(Role::Segment), "Os coupé"),
        (c.objects.iter().any(|o| o.movement.as_ref().is_some_and(|m| m.moved())), "Mouvement planifié"),
        (c.occlusion.record.is_some(), "Occlusion validée"),
        (has(Role::Splint) || has(Role::Guide), "Splint ou guide créé"),
    ]
}

fn objects(app: &mut App, ui: &mut Panel) {
    let list: Vec<(Id, String, Role, [f32; 4], bool, bool)> = app.case().objects.iter().map(|o| (o.id, o.name.clone(), o.role, o.color, o.visible, o.locked)).collect();
    if list.is_empty() { return help(ui, "Rien encore. Importez un cas."); }
    ui.horizontal(|ui| {
        if ui.button("Tout montrer").on_hover_text("Alt + H").clicked() { app.isolated = None; app.now("Tout montrer", |c| { for o in &mut c.objects { o.visible = true; } Ok(()) }); }
        if ui.button("Cacher les autres").on_hover_text("Shift + H").clicked() { let id = app.selected; app.now("Cacher les autres", |c| { for o in &mut c.objects { if Some(o.id) != id { o.visible = false; } } Ok(()) }); }
    });
    for (id, name, role, color, visible, locked) in list {
        let chosen = app.selected == Some(id);
        ui.horizontal(|ui| {
            if eye(ui, visible).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(id).unwrap().visible = !visible; Ok(()) }); }
            if padlock(ui, locked).clicked() { app.now("Verrou", |c| { c.get_mut(id).unwrap().locked = !locked; Ok(()) }); }
            dot(ui, color);
            let text = RichText::new(&name).color(if visible { Color32::from_gray(225) } else { Color32::from_gray(120) });
            let r = ui.add(egui::Button::selectable(chosen, text).truncate()).on_hover_text(format!("{name}\n{}", role.label()));
            if r.clicked() { if app.session.as_ref().is_some_and(|s| s.id != id) { app.end_sculpt(); } app.selected = Some(id); app.redraw(); }
            if r.double_clicked() { let c = app.case().get(id).unwrap(); let to = app.cam.framed((c.center().as_vec3(), (c.mesh.max - c.mesh.min).length() / 2.0), app.view_size()); app.go(to); }
        });
    }
    let Some(o) = app.object() else { return };
    let (id, color, tris, open) = (o.id, o.color, o.mesh.tris.len(), o.role);
    let name = o.name.clone();
    boxed(ui, "", |ui| {
        let editing = app.ui.rename.as_ref().is_some_and(|r| r.0 == id);
        let mut text = if editing { app.ui.rename.as_ref().unwrap().1.clone() } else { name.clone() };
        ui.horizontal(|ui| {
            ui.label("Nom");
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY));
            if r.changed() || r.gained_focus() { app.ui.rename = Some((id, text.clone())); }
            if r.lost_focus() && editing { app.ui.rename = None; let t = text.trim().to_string(); if !t.is_empty() && t != name { app.now("Renommer", |c| { let n = c.free_name(&t); c.get_mut(id).unwrap().name = n; Ok(()) }); } }
        });
        move_it(app, ui);
        ui.horizontal(|ui| {
            ui.label("Rôle");
            egui::ComboBox::from_id_salt("role").selected_text(open.label()).show_ui(ui, |ui| for r in Role::ALL {
                if ui.selectable_label(*r == open, r.label()).clicked() { app.now("Rôle", |c| { let o = c.get_mut(id).unwrap(); (o.role, o.color, o.locked) = (*r, r.color(), r.locked()); Ok(()) }); }
            });
            let mut rgb = [color[0], color[1], color[2]];
            if ui.color_edit_button_rgb(&mut rgb).on_hover_text("Couleur").changed() { app.slide("Couleur", |c| { let o = c.get_mut(id).unwrap(); o.color = [rgb[0], rgb[1], rgb[2], o.color[3]]; }); }
        });
        app.number(ui, "Opacité", Num { unit: " %", min: 5.0, max: 100.0, digits: 0, speed: 0.5 }, |c| c.get(id).map_or(100.0, |o| o.color[3] as f64 * 100.0), |c, v| c.get_mut(id).unwrap().color[3] = v as f32 / 100.0);
        ui.horizontal(|ui| {
            help(ui, format!("{} triangles", thousands(tris)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Supprimer").on_hover_text(format!("X. {CMD}+Z le ramène")).clicked() { delete_selected(app); }
                if ui.button("Copier").on_hover_text("Une copie libre, que l'on peut modifier ; l'original reste intact").clicked() { copy(app, id); }
            });
        });
    });
}

pub fn copy(app: &mut App, id: Id) {
    let new = app.now("Copier", |c| {
        let o = c.need(Some(id), "un objet")?.clone();
        let role = if o.role.locked() || o.role == Role::Scan { Role::Part } else { o.role };
        let n = c.add(&format!("{} copie", o.name), role, o.mesh.clone());
        (n.pose, n.of, n.color, n.zones) = (o.pose, Some(o.id), if role == Role::Part { [0.55, 0.75, 1.0, 1.0] } else { o.color }, o.zones.clone());
        let new = n.id;
        c.get_mut(id).unwrap().visible = false;
        Ok(new)
    });
    if let Some(n) = new { app.selected = Some(n); app.say("Copie prête ; l'original est caché"); }
}

pub fn thousands(n: usize) -> String { let s = n.to_string(); let mut out = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { out.push(' '); } out.push(c); } out }

fn view(app: &mut App, ui: &mut Panel) {
    let views = [("Face", Axis::Front), ("Dos", Axis::Back), ("Profil droit", Axis::Left), ("Profil gauche", Axis::Right), ("Sous-mentale", Axis::Bottom), ("Vertex", Axis::Top)];
    let w = (ui.available_width() - 6.0) / 2.0;
    for row in views.chunks(2) { ui.horizontal(|ui| for (n, a) in row { if ui.add_sized([w, 24.0], egui::Button::new(*n)).clicked() { let to = app.facing(app.cam, *a); app.go(to); } }); }
    if wide(ui, "Tout cadrer").on_hover_text("Touche Début").clicked() { let to = app.cam.framed(app.bounds(), app.view_size()); app.go(to); }
    if app.case().scan.is_some() {
        let mut dirty = false;
        ui.horizontal(|ui| { ui.label("Radiographies en 3D"); for (k, n) in ["Axiale", "Sagittale", "Coronale"].iter().enumerate() { dirty |= ui.checkbox(&mut app.show.planes_3d[k], *n).changed(); } });
        if ui.button("Contraste automatique").clicked() { app.window = app.case().scan.as_ref().unwrap().auto_window(); dirty = true; }
        if dirty { app.redraw(); }
    }
    if ui.checkbox(&mut app.cam.ortho, "Orthographique").on_hover_text("Touche 5").changed() { app.cam.auto_ortho = false; app.redraw(); }
}

fn analyses(app: &mut App, ui: &mut Panel) {
    let mut u = app.ui.section.clone();
    let framed = app.case().frame.is_some();
    boxed(ui, "Plan de coupe", |ui| {
        ui.checkbox(&mut u.on, "Montrer la coupe");
        ui.add_enabled_ui(u.on, |ui| {
            ui.horizontal(|ui| for p in Plane::ALL { ui.selectable_value(&mut u.plane, *p, p.label()); });
            if u.plane == Plane::Object { if let Some(v) = choose_object(ui, app.case(), "Selon l'objet", u.object, None, |_| true) { u.object = v; } }
            else if framed { ui.checkbox(&mut u.use_frame, "Suivre le référentiel"); }
            else { help(ui, "Axes de l'appareil (pas encore de référentiel)"); }
            ui.horizontal(|ui| {
                if ui.button("Centrer").on_hover_text("Au milieu des objets visibles").clicked() && let Some(m) = plan::section::matrix(app.case(), &plan::section::Section { offset: 0.0, ..u.clone() }) { u.offset = (app.bounds().0.as_dvec3() - m.translation).dot(m.matrix3.z_axis); }
                if ui.button("Regarder en face").clicked() && let Some(r) = plan::section::view(app.case(), &u) {
                    let b = app.bounds();
                    let mut to = app.cam.framed(b, app.view_size());
                    (to.rot, to.ortho, to.auto_ortho) = (kernel::glam::Quat::from_mat3(&r.as_mat3()).normalize(), true, true);
                    app.go(to);
                }
                ui.checkbox(&mut u.flip, "Autre côté");
            });
            for (l, v, n) in [("Position", &mut u.offset, mm(-250.0, 250.0)), ("Épaisseur", &mut u.thickness, mm(params::SECTION_THICKNESS_MIN, params::SECTION_THICKNESS_MAX))] { if let Some(x) = number(ui, l, *v, n).0 { *v = x; } }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut u.slab_only, "Tranche seule").on_hover_text("Cache tout ce qui est hors de la tranche ; les objets ne changent pas");
                ui.checkbox(&mut u.show_plane, "Plan");
                ui.checkbox(&mut u.contours, "Contours");
                ui.add_enabled(u.slab_only, egui::Checkbox::new(&mut u.caps, "Remplir"));
                ui.checkbox(&mut u.overlap, "Chevauchements");
            });
            if u.overlap && let Some(c) = app.section_now() {
                if c.overlaps.is_empty() { good(ui, "Aucun chevauchement sur la coupe"); }
                for o in &c.overlaps { bad(ui, format!("{} × {} : {:.1} mm²", o.0, o.1, o.2)); }
            }
        });
    });
    if u != app.ui.section { app.ui.section = u; app.redraw(); }
    if ui.button("Enregistrer l'image de la vue…").on_hover_text("PNG avec la légende de la coupe et l'échelle ; aussi sans coupe").clicked() { app.snapshot(); }

    boxed(ui, "Mesures", |ui| {
        let on = matches!(app.tool, Tool::Measure(_));
        if toggle(ui, on, "Mesurer (deux clics)").clicked() { app.tool = if on { Tool::None } else { Tool::Measure(None) }; app.redraw(); }
        let all: Vec<f64> = app.case().measures.iter().map(|m| m.a.distance(m.b)).collect();
        for (i, d) in all.iter().enumerate() { ui.horizontal(|ui| { ui.label(format!("{}.   {d:.2} mm", i + 1).replace('.', ",").replacen(',', ".", 1)); if cross(ui).clicked() { app.now("Effacer une mesure", |c| { c.measures.remove(i); Ok(()) }); } }); }
        if !all.is_empty() {
            ui.horizontal(|ui| {
                if ui.button("Tout effacer").clicked() { app.now("Effacer les mesures", |c| { c.measures.clear(); Ok(()) }); }
                if ui.checkbox(&mut app.ui.measures_always, "Toujours visibles").changed() { app.redraw(); }
            });
        }
    });

    let solid = |o: &Object| !matches!(o.role, Role::Analysis);
    boxed(ui, "Volume commun de deux objets", |ui| {
        for (k, l) in ["A", "B"].iter().enumerate() { if let Some(v) = choose_object(ui, app.case(), l, app.ui.pair[k], None, solid) { app.ui.pair[k] = v; } }
        ui.horizontal(|ui| {
            if let [Some(a), Some(b)] = app.ui.pair && ui.button("Calculer").clicked() { app.run("Volume commun", Box::new(move |c, p| analysis::intersection(c, a, b, p))); }
            if app.case().made_by(analysis::INTERSECTION).is_some() && ui.button("Retirer").clicked() { app.now("Retirer le volume commun", |c| { c.remove_made(analysis::INTERSECTION); Ok(()) }); }
        });
    });
    boxed(ui, "Carte de distance", |ui| {
        for (k, l) in ["Surface colorée", "Distance à"].iter().enumerate() { if let Some(v) = choose_object(ui, app.case(), l, app.ui.map_pair[k], None, solid) { app.ui.map_pair[k] = v; if app.ui.map.is_some() { app.ui.map = None; app.redraw(); } } }
        let mut b = app.ui.bands;
        for (l, v) in [("Rouge sous", &mut b.0), ("Jaune sous", &mut b.1)] { if let Some(x) = number(ui, l, *v, mm(0.0, 20.0)).0 { *v = x; } }
        if b != app.ui.bands { app.ui.bands = b; app.redraw(); }
        if let [Some(a), Some(t)] = app.ui.map_pair {
            let mut on = app.ui.map.is_some();
            if ui.checkbox(&mut on, "Montrer la carte").changed() { app.ui.map = on.then_some((a, t)); app.redraw(); }
        }
        match app.map_now() {
            Some(Ok(m)) => { let d = m.closest.0 as f64; mark(ui, d >= b.0, if d >= 0.0 { format!("Minimum : {d:.2} mm") } else { format!("À l'intérieur de la cible : {:.2} mm", -d) });
                for (t, c) in analysis::legend(b.0, b.1).iter().zip(analysis::BANDS) { ui.horizontal(|ui| { dot(ui, c); help(ui, t.replace('.', ",")); }); } }
            Some(Err(e)) => bad(ui, e.clone()),
            None => {}
        }
    });
}

fn landmarks_panel(app: &mut App, ui: &mut Panel) {
    if ui.checkbox(&mut app.ui.names, "Noms").on_hover_text("Écrire le nom à côté de chaque point").changed() { app.redraw(); }
    let ai = app.case().landmarks.values().filter(|l| l.ai).count();
    if ai > 0 {
        bad(ui, format!("{ai} repères proposés par l'IA, en orange : à vérifier"));
        if ui.button("Retirer ceux de l'IA").on_hover_text("Ceux placés ou corrigés à la main restent").clicked() { app.now("Retirer les repères de l'IA", |c| { c.landmarks.retain(|_, l| !l.ai); Ok(()) }); }
    }
    help(ui, "« Placer », puis un clic sur la surface 3D ou dans une coupe ; le suivant du groupe s'enchaîne. Un point placé se corrige en le glissant, en 3D ou dans une coupe.");
    for (g, kinds) in landmarks::GROUPS {
        let done = kinds.iter().filter(|k| app.case().landmarks.contains_key(k.id)).count();
        folding(ui, g, egui::CollapsingHeader::new(format!("{g}   {done}/{}", kinds.len())).id_salt(g).default_open(done > 0 && done < kinds.len() || *g == landmarks::GROUPS[0].0), |h, ui| h.show(ui, |ui| for k in *kinds {
            let placed = app.case().landmarks.get(k.id).cloned();
            let placing = app.tool == Tool::Landmark(k.id);
            ui.horizontal(|ui| {
                sign(ui, placed.as_ref().map(|_| true));
                let c = match &placed { Some(l) if l.ai => Color32::from_rgb(255, 160, 70), _ => Color32::from_gray(220) };
                let name = ui.add(egui::Label::new(RichText::new(k.name).color(c)).truncate().sense(Sense::click())).on_hover_text(k.help);
                if name.clicked() && let Some(l) = &placed { show_point(app, l.at); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if placed.is_some() && cross(ui).on_hover_text("Effacer").clicked() { app.now("Effacer un repère", |c| { c.landmarks.remove(k.id); Ok(()) }); }
                    if toggle(ui, placing, if placed.is_some() { "Replacer" } else { "Placer" }).clicked() { app.stop_brush(); app.tool = if placing { Tool::None } else { Tool::Landmark(k.id) }; app.redraw(); }
                });
            });
        }));
    }
}

/// Slices and view on a point.
pub fn show_point(app: &mut App, at: kernel::glam::DVec3) {
    app.set_cursor(at.as_vec3());
    let to = crate::camera::Camera { center: at.as_vec3(), ..app.cam };
    app.go(to);
}

fn frame_panel(app: &mut App, ui: &mut Panel) {
    let missing = frame::missing(app.case());
    if !missing.is_empty() {
        bad(ui, "Placez d'abord :");
        for m in missing { ui.label(format!("     {m}")); }
        return;
    }
    let built = app.case().frame.is_some();
    if big(ui, if built { "Mettre à jour" } else { "Construire le référentiel" }).clicked() { app.tell("Référentiel", frame::build); }
    if !built { return; }
    let mut dirty = ui.checkbox(&mut app.ui.planes, "Montrer les plans").changed();
    if app.ui.planes { dirty |= ui.checkbox(&mut app.ui.planes_always, "Aussi dans les autres panneaux").changed(); }
    if dirty { app.redraw(); }
    help(ui, "Valeurs positives : gauche, avant, haut. Origine : nasion sur Frankfort.");
}

fn genio_panel(app: &mut App, ui: &mut Panel) {
    if app.case().frame.is_none() { return bad(ui, "Construisez d'abord le référentiel"); }
    if genio::anchor(app.case()).is_none() { return bad(ui, "Placez les deux foramens mentonniers (Repères)"); }
    if !app.case().genio.planned { if big(ui, "Placer le trait").clicked() { app.tell("Trait de génioplastie", genio::plan); } return; }
    app.tick(ui, "Montrer le trait et les étoiles", "", |c| c.genio.visible, |c, v| c.genio.visible = v);
    app.object_of(ui, "Os à couper", None, |o| matches!(o.role, Role::Bone | Role::Segment | Role::Part), |c| c.genio.source, |c, v| c.genio.source = v);
    see_through(app, ui);
    app.number(ui, "Sous les foramens", mm(-10.0, 30.0), |c| c.genio.below, |c, v| c.genio.below = v);
    app.number(ui, "Angle de profil (+ avant monte)", deg(-45.0, 45.0), |c| c.genio.profile, |c, v| c.genio.profile = v);
    app.number(ui, "Angle de face (+ gauche monte)", deg(-30.0, 30.0), |c| c.genio.frontal, |c, v| c.genio.frontal = v);
    app.number(ui, "Étendue postérieure droite", mm(-20.0, 80.0), |c| c.genio.back_r, |c, v| c.genio.back_r = v);
    app.number(ui, "Étendue postérieure gauche", mm(-20.0, 80.0), |c| c.genio.back_l, |c, v| c.genio.back_l = v);
    // Reading every root and nerve vertex: once per change.
    if app.ui.safety.as_ref().is_none_or(|s| s.0 != app.editor.version) { app.ui.safety = Some((app.editor.version, genio::safety(app.case()))); }
    let rows = app.ui.safety.as_ref().unwrap().1.clone();
    boxed(ui, "Distance au-dessus du trait", |ui| for (l, d, margin) in rows {
        match d { None => help(ui, format!("{l} : hors de la coupe")), Some(d) if d < 0.0 => bad(ui, format!("{l} : TRAVERSÉ PAR LE TRAIT")), Some(d) => mark(ui, d >= margin, format!("{l} : {d:.1} mm (marge {margin} mm)")) }
    });
    if let Some(o) = app.case().of_role(Role::Nerve).find(|o| o.visible) { crate::canal::legend(app, ui, o); }
    if app.case().genio.source.is_none() { return; }
    let (cut, stale) = (genio::segment(app.case()).is_some(), genio::stale(app.case()));
    if stale { bad(ui, "Le trait a changé depuis la coupe"); }
    if big(ui, if stale { "Recouper" } else if cut { "Refaire la coupe" } else { "Couper" }).clicked() { app.run("Couper le menton", Box::new(genio::apply)); app.open.insert(Section::GenioMove); }
}

/// Lock, back to pre-op, labels.
fn segment_head(app: &mut App, ui: &mut Panel, id: Id) {
    let m = app.case().get(id).unwrap().movement.clone().unwrap();
    ui.horizontal(|ui| {
        if toggle(ui, m.locked, if m.locked { "Mouvement verrouillé" } else { "Verrouiller le mouvement" }).on_hover_text("Verrouillé : ni poignées, ni étiquettes, ni tableau dans la vue").clicked() { app.now("Verrouiller le mouvement", |c| { let m = c.get_mut(id).unwrap().movement.as_mut().unwrap(); m.locked = !m.locked; Ok(()) }); }
        if ui.add_enabled(!m.locked && m.moved(), egui::Button::new("Retour préop")).clicked() { app.now("Retour préop", |c| { movement::back_to_preop(c, id); Ok(()) }); }
    });
    if !m.locked {
        ui.horizontal(|ui| {
            app.tick(ui, "Étiquettes", "Déplacement de chaque point, dans la vue", |c| c.get(id).unwrap().movement.as_ref().unwrap().labels, |c, v| c.get_mut(id).unwrap().movement.as_mut().unwrap().labels = v);
            if ui.checkbox(&mut app.show.table, "Tableau dans la vue").changed() { app.redraw(); }
        });
    }
}

fn numbers(app: &mut App, ui: &mut Panel, id: Id, slides: bool) {
    let locked = app.case().get(id).unwrap().movement.as_ref().unwrap().locked;
    ui.add_enabled_ui(!locked, |ui| {
        if slides {
            ui.label("Translation du pivot");
            for (k, l) in [(1, "Avance (+) / recul"), (2, "Haut (+) / bas"), (0, "Gauche (+) / droite")] {
                app.number(ui, l, mm(-40.0, 40.0), |c| c.get(id).unwrap().movement.as_ref().unwrap().shift[k], |c, v| { c.get_mut(id).unwrap().movement.as_mut().unwrap().shift[k] = v; movement::apply(c, id); });
            }
        }
        ui.label("Rotation autour du pivot");
        for (k, l) in [(0, "Pitch (+ avant vers le haut)"), (1, "Roll (+ gauche vers le haut)"), (2, "Yaw (+ avant vers la gauche)")] {
            app.number(ui, l, deg(-60.0, 60.0), |c| c.get(id).unwrap().movement.as_ref().unwrap().turn[k], |c, v| { c.get_mut(id).unwrap().movement.as_mut().unwrap().turn[k] = v; movement::apply(c, id); });
        }
    });
}

fn pivots(app: &mut App, ui: &mut Panel, id: Id) {
    let m = app.case().get(id).unwrap().movement.clone().unwrap();
    ui.add_enabled_ui(!m.locked, |ui| ui.horizontal(|ui| {
        ui.label("Pivot");
        egui::ComboBox::from_id_salt("pivot").selected_text(movement::pivot_name(&m.pivot_kind)).show_ui(ui, |ui| for k in m.preset.pivots() {
            if ui.selectable_label(m.pivot_kind == *k, movement::pivot_name(k)).clicked() { app.now("Pivot", |c| movement::set_pivot(c, id, k)); }
        });
    }));
}

/// One setting for the cut, the movement and the screws.
pub fn see_through(app: &mut App, ui: &mut Panel) { app.tick(ui, "Voir à travers la mandibule", "Pendant qu'on règle le trait, qu'on déplace le menton et qu'on place les vis", |c| c.genio.see_through, |c, v| c.genio.see_through = v); }

fn genio_move(app: &mut App, ui: &mut Panel) {
    if app.case().frame.is_none() { return bad(ui, "Construisez d'abord le référentiel"); }
    let Some(o) = movement::segment(app.case(), Preset::Genio) else { return help(ui, "Coupez d'abord le menton (Génioplastie : trait)") };
    let (id, name) = (o.id, o.name.clone());
    crate::more::soft(app, ui);
    ui.label(RichText::new(name).strong());
    segment_head(app, ui, id);
    let m = app.case().get(id).unwrap().movement.clone().unwrap();
    if !m.locked {
        app.tick(ui, "Fantôme à la position de départ", "Le segment, en transparence, là où il était avant d'être déplacé", |c| c.genio.ghost, |c, v| c.genio.ghost = v);
        see_through(app, ui);
    }
    ui.add_enabled_ui(!m.locked, |ui| ui.horizontal(|ui| {
        ui.label("Axes");
        for (v, l) in [(false, "Référentiel"), (true, "Plan du trait")] { if ui.selectable_label(m.on_cut == v, l).clicked() && m.on_cut != v { app.now("Axes", |c| { movement::set_axes(c, id, v); Ok(()) }); } }
    }));
    numbers(app, ui, id, true);
    pivots(app, ui, id);
    let case = app.case();
    let o = case.get(id).unwrap();
    let rows = movement::tracked(case, o);
    if rows.is_empty() { help(ui, "Placez le pogonion et le menton pour les suivre"); }
    let (f, on) = (case.frame.unwrap().matrix3, movement::axes(case, &m));
    for (name, a, b) in rows {
        boxed(ui, &format!("{name} : {:.1} mm", a.distance(b)), |ui| {
            if m.on_cut && let Some(x) = on { help(ui, "Sur le plan du trait :"); for t in movement::words(frame::clinical(&x, b - a)) { ui.label(t); } help(ui, "Sur le visage :"); }
            for t in movement::words(frame::clinical(&f, b - a)) { ui.label(t); }
        });
    }
    crate::more::guide_follows(app, ui, id);
}

fn ortho_panel(app: &mut App, ui: &mut Panel) {
    help(ui, "Le Fort : de face, cliquez les points de la coupe puis Entrée ; les stops postérieurs viennent des repères PTM, ou d'un clic de chaque côté. BSSO : de côté, 2 points bleus sur la corticale vestibulaire ; des points orange en haut, là où le trait entre ; puis, vu d'en dessous, sur le bord inférieur, là où il sort. Entre les deux, il passe seul au milieu de l'os.");
    app.tick(ui, "Montrer les traits", "", |c| c.ortho.cuts_visible, |c, v| c.ortho.cuts_visible = v);
    for (upper, title, kinds) in [(true, "Maxillaire", &[Kind::Lefort][..]), (false, "Mandibule", &[Kind::BssoR, Kind::BssoL][..])] {
        boxed(ui, title, |ui| ui.push_id(title, |ui| {
            let found = ortho::bone(app.case(), upper).map(|o| o.id);
            app.object_of(ui, "Os", found, |o| o.role == Role::Bone, move |c| if upper { c.ortho.maxilla } else { c.ortho.mandible }, move |c, v| if upper { c.ortho.maxilla = v } else { c.ortho.mandible = v });
            if !upper {
                ui.horizontal(|ui| { ui.label("Le trait vertical s'arrête"); app.choice(ui, "Arrêt de la BSSO", &[(Stop::Teeth, "près des dents"), (Stop::Nerve, "au nerf")], |c| c.ortho.stop, |c, v| c.ortho.stop = v); });
                if app.case().ortho.stop == Stop::Teeth { app.number(ui, "Distance aux dents", mm(0.0, 10.0), |c| c.ortho.teeth_distance, |c, v| c.ortho.teeth_distance = v); }
            }
            for k in kinds { one_cut(app, ui, *k); }
            let Some(source) = found else { return bad(ui, "Aucun os de ce rôle") };
            let cuts: Vec<_> = app.case().ortho.cuts.iter().filter(|c| kinds.contains(&c.kind)).collect();
            let ready = !cuts.is_empty() && cuts.iter().all(|c| if c.kind.split() { c.vertical.len() == 2 && !c.points.is_empty() } else { c.points.len() >= 2 && c.stops.iter().all(|s| s.is_some()) });
            let pieces: Vec<String> = ortho::pieces(app.case(), source).iter().map(|o| o.name.clone()).collect();
            ui.add_enabled_ui(ready, |ui| if big(ui, if pieces.is_empty() { "Séparer les segments" } else { "Séparer de nouveau" }).clicked() { app.tool = Tool::None; app.run("Séparer", Box::new(move |c, p| ortho::separate(c, upper, p))); app.open.insert(Section::Lefort); });
            if !pieces.is_empty() {
                for p in &pieces { good(ui, p); }
                if ui.button("Recoller").on_hover_text("Retire les segments et remontre l'os entier").clicked() { app.now("Recoller", |c| { ortho::rejoin(c, source); Ok(()) }); }
            }
        }));
    }
}

fn one_cut(app: &mut App, ui: &mut Panel, k: Kind) {
    let cut = ortho::cut(app.case(), k).cloned();
    let drawing = app.tool == Tool::Cut(k);
    ui.horizontal(|ui| {
        if toggle(ui, drawing, if cut.is_none() { format!("Tracer {}", k.label()) } else { format!("Retracer {}", k.label()) }).clicked() {
            if drawing { app.tool = Tool::None; }
            else {
                let view = -app.cam.back().as_dvec3();
                if app.now("Tracer", |c| ortho::begin(c, k, view)).is_some() { app.stop_brush(); app.tool = Tool::Cut(k); }
            }
            app.redraw();
        }
        if cut.is_some() {
            if !drawing && ui.button("+ points").clicked() { app.tool = Tool::Cut(k); app.redraw(); }
            if cross(ui).on_hover_text("Effacer ce trait").clicked() { app.tool = Tool::None; app.now("Effacer un trait", |c| { c.ortho.cuts.retain(|c| c.kind != k); Ok(()) }); }
        }
    });
    let Some(c) = cut else { return };
    if k.split() {
        help(ui, format!("{} points bleus, {} orange. Glissez-les pour les corriger", c.vertical.len(), c.points.len()));
        if let Some(s) = app.sheet(k).cloned() {
            let low = s.lower.iter().filter(|l| **l).count();
            if s.lines.is_empty() { if !c.points.is_empty() { help(ui, if low == 0 { "Aucun point sur le bord inférieur : le trait descend tout droit" } else { "Aucun point en haut : le trait est tout droit" }); } }
            else { good(ui, format!("{} en haut, {low} en bas : le trait passe au milieu de l'os", s.lower.len() - low)); }
            let d = s.depth;
            let (ok, t) = match s.stopped { Stopped::Teeth => (true, format!("Arrêt en dehors des dents : {d:.1} mm de profondeur")), Stopped::Nerve => (true, format!("Arrêt au nerf : {d:.1} mm de profondeur")), Stopped::TooClose => (false, format!("Dents trop près de la corticale : {d:.1} mm au minimum")), Stopped::Default => (false, format!("Ni dents ni nerf trouvés : {d:.1} mm par défaut")) };
            mark(ui, ok, t);
            if let Some(g) = s.teeth_gap { mark(ui, g >= app.case().ortho.teeth_distance / 2.0, format!("Dent la plus proche du trait : {g:.1} mm")); }
        }
    } else {
        help(ui, format!("{} points. Glissez-les pour les corriger", c.points.len()));
        ui.horizontal(|ui| for (i, n) in ["droit", "gauche"].iter().enumerate() {
            sign(ui, Some(c.stops[i].is_some()));
            if toggle(ui, app.tool == Tool::Stop(i), format!("Stop {n}")).on_hover_text("Jonction ptérygo-maxillaire").clicked() { app.tool = Tool::Stop(i); app.see_stop(); app.redraw(); }
        });
    }
}

fn lefort(app: &mut App, ui: &mut Panel) {
    if app.case().frame.is_none() { return bad(ui, "Construisez d'abord le référentiel"); }
    let Some(o) = movement::segment(app.case(), Preset::Lefort) else { return help(ui, "Séparez d'abord le Le Fort I (Ostéotomies orthognathiques)") };
    let (id, name) = (o.id, o.name.clone());
    crate::more::soft(app, ui);
    segment_head(app, ui, id);
    boxed(ui, "Bougent ensemble", |ui| {
        ui.label(name);
        let with: Vec<(Id, String)> = app.case().get(id).unwrap().movement.as_ref().unwrap().followers.iter().filter_map(|f| Some((f.0, app.case().get(f.0)?.name.clone()))).collect();
        for (f, n) in &with { ui.horizontal(|ui| { ui.label(n); if cross(ui).on_hover_text("Ne suit plus").clicked() { app.now("Détacher", |c| { movement::unfollow(c, id, *f); Ok(()) }); } }); }
        if let Some(Some(f)) = choose_object(ui, app.case(), "Ajouter", None, None, |o| o.id != id && !with.iter().any(|w| w.0 == o.id) && o.movement.is_none()) { app.now("Attacher", |c| movement::follow(c, id, f)); }
    });
    numbers(app, ui, id, true);
    pivots(app, ui, id);
    boxed(ui, "Déplacement des points (mm)", |ui| {
        moved_table(app.case(), ui, &[Preset::Lefort], 1.0);
        let missing = ortho::missing_marks(app.case(), Preset::Lefort.tracked());
        if !missing.is_empty() { help(ui, format!("À placer : {}", missing.join(", "))); }
    });
    boxed(ui, "Plan occlusal / Frankfort", |ui| {
        let rows: Vec<_> = ceph::angles(app.case()).into_iter().skip(3).collect();
        if rows.iter().all(|r| r.before.is_none()) { return help(ui, "Placez le milieu incisif du haut et les deux cuspides prémolaires"); }
        app.tick(ui, "Montrer le plan", "", |c| c.ortho.show_plane, |c, v| c.ortho.show_plane = v);
        for r in rows { if let (Some(a), Some(b)) = (r.before, r.after) { ui.label(comma(format!("{} : de {a:.1}° à {b:.1}°  ({:+.1}°)", r.label, b - a))); } }
        help(ui, "Sagittal + : descend vers l'avant. Cant + : gauche plus haut.");
    });
    boxed(ui, "Bloc maxillo-mandibulaire", |ui| {
        if app.case().ortho.in_occlusion {
            good(ui, "La mandibule est en occlusion : elle suit le Le Fort");
            if ui.button("Libérer la mandibule").clicked() { app.tell("Libérer la mandibule", |c| condyle::put_in_occlusion(c, false)); }
        } else {
            let why = condyle::snap_problem(app.case());
            ui.add_enabled_ui(why.is_none(), |ui| if big(ui, "Mandibule en occlusion").clicked() { app.tell("Mandibule en occlusion", |c| condyle::put_in_occlusion(c, true)); });
            if let Some(w) = why { help(ui, w); }
        }
    });
}

/// From any panel to the one that moves this segment.
pub fn move_it(app: &mut App, ui: &mut Panel) {
    let Some(s) = mover(app) else { return };
    if ui.button("Bouger ce segment").on_hover_text("Ouvre le panneau de son mouvement").clicked() { go(app, s); }
}
fn mover(app: &App) -> Option<Section> {
    let s = match app.object()?.movement.as_ref()?.preset { Preset::Genio => Section::GenioMove, Preset::Lefort => Section::Lefort, Preset::ProxR | Preset::ProxL => Section::Condyle, Preset::Bsso => return None };
    app.has(s).then_some(s)
}
fn go(app: &mut App, s: Section) { app.stop_brush(); app.open.insert(s); app.enter(s); app.ui.scroll_to = Some(s); app.redraw(); }
/// Working on the guide, one clicks a segment that can still move: its own panel takes over, and the guide's folds.
pub fn follow(app: &mut App) {
    if app.active != Section::Guide || !app.open.contains(&Section::Guide) || app.object().and_then(|o| o.movement.as_ref()).is_none_or(|m| m.locked) { return; }
    if let Some(s) = mover(app) { go(app, s); }
}
/// The guide's panel is long and names its own object: it folds as soon as another one is in use.
/// Not while the button is down, or what is being pressed would move away.
fn fold_guide(app: &mut App, ui: &Panel) {
    if app.active == Section::Guide || !app.open.contains(&Section::Guide) || ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) { return; }
    app.open.remove(&Section::Guide);
    if matches!(app.active, Section::Print | Section::Assistant) && app.open.contains(&app.active) { app.ui.scroll_to = Some(app.active); }
    app.redraw();
}

fn condyle_panel(app: &mut App, ui: &mut Panel) {
    let why = condyle::problem(app.case());
    if app.case().ortho.axis.is_none() {
        if let Some(w) = &why { help(ui, w.clone()); }
        if movement::segment(app.case(), Preset::Bsso).is_some() && app.case().frame.is_some() {
            for k in ["HA_R", "HA_L"] { ui.horizontal(|ui| {
                sign(ui, Some(app.case().mark(k).is_some()));
                if toggle(ui, app.tool == Tool::Landmark(k), format!("Placer {}", landmarks::name(k))).on_hover_text("Au centre du condyle : cliquez dessus, ou dans une coupe").clicked() { app.stop_brush(); app.tool = Tool::Landmark(k); app.redraw(); }
            }); }
        }
        ui.add_enabled_ui(why.is_none(), |ui| if big(ui, "Préparer la rotation").clicked() { app.tell("Axe des condyles", condyle::take_axis); });
        return;
    }
    boxed(ui, "Toute la mandibule, axe des condyles", |ui| {
        opening(app, ui);
        match condyle::incisors(app.case()) {
            None => help(ui, "Placez le milieu incisif du bas pour lire l'ouverture en mm"),
            Some(d) => { ui.label(comma(format!("Aux incisives : {:.1} mm", (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()))); let w = movement::words(d); ui.label(comma(format!("{}, {}", w[0], w[1]))); }
        }
        app.tick(ui, "Montrer l'axe", "", |c| c.ortho.show_axis, |c, v| c.ortho.show_axis = v);
        if condyle::axis_changed(app.case()) { bad(ui, "Les repères des condyles ont bougé"); if ui.button("Reprendre l'axe").clicked() { app.tell("Axe des condyles", condyle::take_axis); } }
    });
    for (p, t, mark_) in [(Preset::ProxR, "Proximal droit (son condyle)", "GO_R"), (Preset::ProxL, "Proximal gauche (son condyle)", "GO_L")] {
        boxed(ui, t, |ui| ui.push_id(t, |ui| {
            let Some(id) = movement::segment(app.case(), p).map(|o| o.id) else { return help(ui, "Introuvable (BSSO de ce côté ?)") };
            if toggle(ui, app.selected == Some(id), "Tourner à la main").on_hover_text("Montre les anneaux autour du condyle").clicked() { app.selected = Some(id); app.redraw(); }
            segment_head(app, ui, id);
            numbers(app, ui, id, false);
            let _ = mark_;
            let case = app.case();
            for (n, a, b) in movement::tracked(case, case.get(id).unwrap()) { if let Some(f) = case.frame { ui.label(comma(format!("{n} : {}", movement::short_words(frame::clinical(&f.matrix3, b - a))))); } }
        }));
    }
}

pub fn opening(app: &mut App, ui: &mut Panel) {
    ui.horizontal(|ui| {
        let mut v = app.case().ortho.opening;
        let r = ui.add(egui::Slider::new(&mut v, params::HINGE_MIN..=params::HINGE_MAX).suffix("°").custom_formatter(|v, _| shown(v, 1)).custom_parser(|s| s.replace(',', ".").trim_end_matches('°').trim().parse().ok()).text("Ouverture"));
        if r.changed() { app.slide("Ouverture", |c| condyle::set_opening(c, v)); }
        if r.drag_stopped() || r.lost_focus() { app.editor.release(); }
        if ui.button("0").on_hover_text("Fermer").clicked() { app.now("Fermer", |c| { condyle::set_opening(c, 0.0); Ok(()) }); }
    });
}

fn assistant(app: &mut App, ui: &mut Panel) {
    help(ui, format!("Permet à un assistant (Claude, par exemple) de voir ce cas, d'en lire l'état et d'utiliser les mêmes commandes que vous. Chaque geste s'annule avec {CMD}+Z."));
    bad(ui, "L'assistant envoie en ligne ce qu'il voit : seulement avec un cas anonymisé");
    match app.remote.server.as_ref().map(|s| (s.port, s.key.clone())) {
        None => if wide(ui, "Brancher un assistant").on_hover_text("Écoute seulement sur cet ordinateur, et seulement qui a sa clé").clicked() { app.connect(); },
        Some((port, key)) => {
            good(ui, format!("Branché sur cet ordinateur, port {port}. {} demandes", app.remote.calls_seen));
            if wide(ui, "Copier pour une conversation").on_hover_text("Un message à coller dans une conversation Claude Code de cet ordinateur, même déjà ouverte").clicked() { ui.ctx().copy_text(crate::remote::message()); app.say("Copié : collez-le dans la conversation Claude Code"); }
            help(ui, "À coller dans une conversation Claude Code, même déjà ouverte.");
            if ui.button("Copier la commande pour le Terminal").on_hover_text("À faire une seule fois : les prochaines conversations Claude Code auront les outils d'elles-mêmes").clicked() { ui.ctx().copy_text(crate::remote::command(port, &key)); app.say("Copié : collez-la dans le Terminal, puis ouvrez une nouvelle conversation"); }
            help(ui, "Une seule fois, dans le Terminal. Les conversations ouvertes ensuite verront cette fenêtre dès qu'elle est branchée.");
            if ui.button("Débrancher").clicked() { app.remote.server = None; }
        }
    }
}

fn ceph_panel(app: &mut App, ui: &mut Panel) {
    if app.case().frame.is_none() { return bad(ui, "Construisez d'abord le référentiel"); }
    if ui.checkbox(&mut app.show.table, "Tableau dans la vue, pendant les mouvements").changed() { app.redraw(); }
    boxed(ui, "Mesures (°), de profil", |ui| {
        ceph_table(app.case(), ui, "panneau", 1.0);
        let m = ceph::missing(app.case());
        if !m.is_empty() { help(ui, format!("À placer : {}", m.join(", "))); }
        help(ui, "ANB < 0 : classe III. Plan occlusal / Frankfort, + : descend vers l'avant. Cant, + : gauche plus haut.");
    });
    boxed(ui, "Déplacement des points (mm)", |ui| {
        let rows = ceph::displacements(app.case());
        if rows.is_empty() { return help(ui, "Placez les points du maxillaire et de la mandibule"); }
        egui::Grid::new("dep").num_columns(4).spacing([10.0, 3.0]).striped(true).show(ui, |ui| {
            let mut group = "";
            for (g, n, d) in rows {
                if g != group { group = g; for t in [g, "G / D", "Ant / Post", "Haut / Bas"] { ui.label(RichText::new(t).color(DIM).size(12.0)); } ui.end_row(); }
                ui.label(n);
                for c in ceph::cells(d) { ui.label(comma(c.to_string())); }
                ui.end_row();
            }
        });
        help(ui, "Mandibule : depuis sa position au CBCT.");
    });
}
