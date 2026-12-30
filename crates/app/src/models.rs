//! The model panel: a scan closed on a base, teeth and bone in one solid, the bite's opinion, pins between two models.
use crate::app::{App, Section};
use crate::decor::{Decor, Extra};
use crate::more::{comma, plan_button};
use crate::panels::thousands;
use crate::tools::Tool;
use crate::widgets::*;
use crate::workshop::{fold, pin_list, pin_sizes, tool};
use eframe::egui::Ui as Panel;
use kernel::glam::Affine3A;
use plan::case::{Id, Object, Role};
use plan::model::{self, Dental};
use plan::{params, pins};

pub fn decor(app: &App, d: &mut Decor) {
    let c = app.case();
    if app.active != Section::Model || !c.model.ghost { return; }
    // Where the bite says it belongs; the bite itself does not move.
    let Some(b) = c.model.checked.as_ref().filter(|b| !model::stale(c, b)) else { return };
    let Some(o) = c.get(b.objects[0]) else { return };
    d.meshes.push(Extra { mesh: o.mesh.0.clone(), pose: Affine3A::from_mat4(b.pose.as_affine3().into()), color: if b.ok { [0.35, 0.85, 0.5, 0.6] } else { [1.0, 0.45, 0.3, 0.6] }, flat: false });
}

pub fn panel(app: &mut App, ui: &mut Panel) {
    if let Some(id) = app.ui.more.remake && app.job.is_none() && !app.ctx.input(|i| i.pointer.any_down()) {
        app.ui.more.remake = None;
        app.run("Mettre le modèle à jour", Box::new(move |c, p| model::make(c, id, p)));
    }
    let pinned = app.case().guide.sites.iter().any(|s| s.model);
    fold(ui, "1. Fermer un scan d'arcade", true, |ui| one(app, ui));
    let cut = model::scan(app.case()).is_some_and(|s| !model::of(app.case(), s).cuts.is_empty());
    fold(ui, "2. Couper en segments", cut, |ui| crate::pieces::panel(app, ui));
    fold(ui, "3. Exporter tous les modèles", false, |ui| crate::pieces::export(app, ui));
    fold(ui, "4. Pins de repositionnement", pinned, |ui| pin(app, ui));
    fold(ui, "5. Occlusion et STL Bite", app.case().model.checked.is_some(), |ui| bite(app, ui));
    fold(ui, "6. Dents et os en un seul modèle", app.case().model.merged.is_some(), |ui| merge(app, ui));
}

fn one(app: &mut App, ui: &mut Panel) {
    // Dropped in the scene under any name: one click says what they are.
    let l = model::unknown(app.case());
    let none = model::scan(app.case()).is_none();
    let chosen = app.selected;
    for id in l.into_iter().filter(|i| none || chosen == Some(*i)).take(6) {
        let name = app.case().get(id).unwrap().name.clone();
        if wide(ui, format!("Utiliser « {name} » comme empreinte")).on_hover_text("Un scan d'arcade : une surface ouverte").clicked() { app.run("Utiliser comme empreinte", Box::new(move |c, _| model::adopt(c, id))); }
    }
    let Some(id) = model::scan(app.case()) else { return help(ui, "Glissez un scan d'arcade (STL) dans la fenêtre.") };
    app.object_of(ui, "Scan", Some(id), |o| o.role == Role::Scan, |c| c.model.scan, |c, v| c.model.scan = v);
    let d = model::of(app.case(), id);
    let mut changed = false;
    type Row = (&'static str, Num, fn(&Dental) -> f64, fn(&mut Dental, f64));
    let mut rows = |app: &mut App, ui: &mut Panel, l: &[Row]| for (name, n, get, set) in l.iter().copied() { changed |= app.number(ui, name, n, |c| get(&model::of(c, id)), |c, v| model::set(c, id, |d| set(d, v))); };
    rows(app, ui, &[("Hauteur du modèle", mm(5.0, 45.0), |d| d.height, |d, v| d.height = v)]);
    ui.collapsing("Réglages fins", |ui| rows(app, ui, &[
        ("Frange retirée", mm(0.0, 5.0), |d| d.fringe, |d, v| d.fringe = v),
        ("Lissage du contour", count(0.0, 200.0), |d| d.outline as f64, |d, v| d.outline = v as usize),
        ("Zone des dents protégée", mm(0.0, 15.0), |d| d.band, |d, v| d.band = v),
        ("Rayon de voisinage", mm(1.0, 15.0), |d| d.radius, |d, v| d.radius = v),
        ("Diamètre de la barre", mm(1.0, 15.0), |d| d.bar_diameter, |d, v| d.bar_diameter = v),
    ]));
    if let Some(s) = plan::pieces::odd_size(&app.case().get(id).unwrap().mesh) { bad(ui, format!("Taille inhabituelle : {s:.0} mm. Vérifiez l'unité du fichier")); }
    let side = model::side(app.case(), id);
    let low = side == Some(false);
    ui.horizontal(|ui| {
        ui.label("Arcade");
        for (t, up) in [("Haut", true), ("Bas", false)] { if ui.selectable_label(side == Some(up), t).clicked() && side != Some(up) { app.now("Arcade du haut ou du bas", |c| { model::set(c, id, |d| d.upper = Some(up)); Ok(()) }); changed = true; } }
        if side.is_none() { sign(ui, Some(false)); ui.label("Laquelle ?"); }
    });
    if !low { changed |= app.tick(ui, "Inclure le palais", "Modèle du haut. Décoché : fer à cheval fermé par la barre, comme le bas", |c| model::of(c, id).palate, |c, v| model::set(c, id, |d| d.palate = v)); }
    changed |= app.tick(ui, "Barre de renfort", "Relie les deux bouts du fer à cheval, au ras de la base", |c| model::of(c, id).bar, |c, v| model::set(c, id, |d| d.bar = v));
    changed |= app.tick(ui, "Inverser l'axe", "Si la base apparaît du côté des dents", |c| model::of(c, id).flip, |c, v| model::set(c, id, |d| d.flip = v));
    if changed && d.id.is_some() { app.ui.more.remake = Some(id); }
    if !plan::pieces::segments_of(app.case(), id).is_empty() { return help(ui, "En segments : annulez la séparation pour changer ces réglages."); }
    let free = app.job.is_none();
    let made = d.id.and_then(|m| app.case().get(m)).map(|o| (o.id, o.name.clone(), o.visible));
    if ui.add_enabled_ui(free, |ui| if made.is_none() { big(ui, "Créer le modèle") } else { wide(ui, "Recréer le modèle") }).inner.on_hover_text("Aucun point du scan ne bouge, et rien n'est retiré près des dents").clicked() { app.run("Créer le modèle", Box::new(move |c, p| model::make(c, id, p))); }
    let Some((m, name, seen)) = made else { return };
    ui.horizontal(|ui| {
        if eye(ui, seen).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(m).unwrap().visible = !seen; Ok(()) }); }
        if ui.selectable_label(app.selected == Some(m), name).clicked() { app.selected = Some(m); app.redraw(); }
    });
    if !d.error.is_empty() { bad(ui, format!("Modèle pas à jour : {}. Celui affiché vient des réglages précédents", d.error)); }
    if model::moved(app.case(), &d) { bad(ui, "Le scan a bougé depuis : recréez le modèle"); }
    let base = comma(format!("base à {:.1} mm", d.done_height));
    if d.full { good(ui, format!("Palais complet : {base}")); } else {
        mark(ui, !d.bar || d.barred && d.joined, format!("{} : {base}{}", if d.no_palate { "Palais retiré, fer à cheval" } else { "Fer à cheval" }, if !d.barred { ", sans barre" } else if d.joined { ", barre bien ancrée" } else { ", barre mal reliée : changez son diamètre ou la hauteur" }));
    }
    if d.lost > 0 { bad(ui, format!("{} points retirés près des dents", thousands(d.lost))); }
    help(ui, format!("Scan intact : {} points gardés, {} retirés{}", thousands(d.kept), thousands(d.removed), if d.patched > 0 { format!(", {} trou{} comblé{}", d.patched, if d.patched > 1 { "s" } else { "" }, if d.patched > 1 { "s" } else { "" }) } else { String::new() }));
    crate::splints::finish(app, ui, m);
}

fn pin(app: &mut App, ui: &mut Panel) {
    let (lower, upper) = model::pin_models(app.case());
    if lower.is_none() || upper.is_none() { return help(ui, "Créez d'abord les modèles du bas et du haut. Imprimés, ils s'emboîteront dans l'occlusion planifiée."); }
    let is = |o: &Object| o.role == Role::Model;
    app.object_of(ui, "Modèle du bas", lower, is, |c| c.model.pin_lower, |c, v| c.model.pin_lower = v);
    app.object_of(ui, "Modèle du haut", upper, is, |c| c.model.pin_upper, |c, v| c.model.pin_upper = v);
    let shown = [lower, upper].iter().all(|i| app.case().at(*i).is_some_and(|o| o.visible));
    if !shown && ui.button("Montrer les deux modèles").clicked() { app.now("Montrer", |c| { for i in [lower, upper].into_iter().flatten() { c.get_mut(i).unwrap().visible = true; } Ok(()) }); }
    tool(app, ui, "Femelle sur le modèle du bas", "Cliquez sur la paroi, glissez sur le plan de la base, cliquez pour fixer", Tool::Female(None));
    if pins::waiting(app.case(), true).is_some() { tool(app, ui, "Bras depuis le modèle du haut", "Un clic par pin", Tool::Arm(true)); }
    pin_list(app, ui, true);
    pin_sizes(app, ui, true);
    let said = app.case().guide.problem.clone();
    if said.contains("modèle") { bad(ui, said); }
}

fn bite(app: &mut App, ui: &mut Panel) {
    let l = model::bite_scans(app.case());
    let is = |o: &Object| o.role == Role::Scan;
    app.object_of(ui, "STL Bite", l[0], is, |c| c.model.bite, |c, v| c.model.bite = v);
    app.object_of(ui, "Haut", l[1], is, |c| c.model.upper, |c, v| c.model.upper = v);
    app.object_of(ui, "Bas", l[2], is, |c| c.model.lower, |c, v| c.model.lower = v);
    if ui.add_enabled(app.job.is_none() && l.iter().all(|i| i.is_some()), plan_button("Vérifier l'occlusion")).on_hover_text("Cherche la place du bite sur les deux arcades, puis compare ses deux moitiés. Rien ne bouge").clicked() { app.run("Vérifier l'occlusion", Box::new(model::check_bite)); }
    let Some(b) = app.case().model.checked.clone() else { return };
    if model::stale(app.case(), &b) { return help(ui, "Un objet a bougé depuis : revérifiez"); }
    mark(ui, b.ok, if b.ok { "L'occlusion correspond au STL Bite" } else { "L'occlusion ne correspond pas au STL Bite" });
    mark(ui, b.together >= params::BITE_MIN_FIT, format!("Posé sur les deux arcades : {:.0} % de ses points", b.together * 100.0));
    mark(ui, b.upper.min(b.lower) >= params::BITE_MIN_SHARE, format!("Parties : haut {:.0} %, bas {:.0} %", b.upper * 100.0, b.lower * 100.0));
    if let Some(g) = b.gap { mark(ui, g <= params::BITE_TOLERANCE && b.angle <= params::BITE_MAX_ANGLE, comma(format!("Écart haut et bas : {g:.2} mm, {:.1}°", b.angle))); }
    app.tick(ui, "Montrer le bite à sa place", "Vert : il correspond. Orange : non", |c| c.model.ghost, |c, v| c.model.ghost = v);
}

fn merge(app: &mut App, ui: &mut Panel) {
    let (b, t) = model::sources(app.case());
    app.object_of(ui, "Os", b, |o| matches!(o.role, Role::Bone | Role::Segment), |c| c.model.bone, |c, v| c.model.bone = v);
    app.object_of(ui, "Dents", t, |o| o.role == Role::Teeth, |c| c.model.teeth, |c, v| c.model.teeth = v);
    app.number(ui, "Espace comblé", mm(0.4, 3.0), |c| c.model.gap, |c, v| c.model.gap = v);
    if ui.add_enabled(app.job.is_none() && b.is_some() && t.is_some(), plan_button("Fusionner dents + os")).on_hover_text("L'espace mince autour des racines est comblé. L'os et les dents d'origine restent intacts, cachés").clicked() { app.run("Fusionner dents + os", Box::new(model::merge)); }
    if let Some(id) = app.case().at(app.case().model.merged).map(|o: &Object| -> Id { o.id }) { crate::splints::finish(app, ui, id); }
}
