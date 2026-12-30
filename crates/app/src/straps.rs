//! The strap in the view: points clicked on a part, the band under the mouse before the click, points that slide.
use crate::app::{App, Section};
use crate::decor::{Decor, Extra};
use crate::more::plan_button;
use crate::tools::{Hit, Spot, Tool};
use crate::view::Drag;
use crate::widgets::*;
use eframe::egui::Ui as Panel;
use kernel::Mesh;
use kernel::glam::{Affine3A, DVec3, Vec2};
use plan::case::{Case, Id};
use plan::params;
use plan::strap::{self, Strap};
use plan::studio::{self, Blend};
use std::sync::Arc;

/// The strap as it would be with the point under the mouse.
#[derive(Default)]
pub struct Ui { ghost: Option<((Strap, DVec3), Option<Arc<Mesh>>)> }

const LABEL: &str = "Point de la sangle";

/// The strap one works on: the chosen object, when it is one.
pub fn held(app: &App) -> Option<&Strap> { app.selected.filter(|_| app.active == Section::Create).and_then(|i| strap::get(app.case(), i)) }
/// Its points help while it is being laid or corrected, not while something else is in hand.
fn shown(app: &App) -> bool { app.tool == Tool::None && app.brush.is_none() && app.session.is_none() || matches!(app.tool, Tool::Strap(_)) }
/// What it is about to become: the one in hand, or its first point alone.
fn base(app: &App) -> Option<Strap> {
    let Tool::Strap(first) = &app.tool else { return None };
    match first { Some((on, a)) => strap::begun(app.case(), *on, *a), None => held(app).filter(|s| !s.closed).cloned() }
}

pub fn aim(app: &App, p: Vec2) -> Option<Hit> {
    let on = match &app.tool { Tool::Strap(Some((on, _))) => *on, _ => held(app).map(|s| s.on).or_else(|| crate::studio::chosen(app))? };
    app.pick_where(app.cam.ray(p, app.view_size()), |o| o.id == on)
}

pub fn before_frame(app: &mut App) {
    let next = || {
        let s = base(app)?;
        let r = app.panes[3].rect.filter(|r| app.drag.is_none() && r.contains(app.pointer.to_array().into()))?;
        let p = app.pointer - Vec2::new(r.min.x, r.min.y);
        if app.spot_at(p).is_some() { return None; }
        Some((s, aim(app, p)?.at))
    };
    let Some(key) = next() else { app.ui.more.strap.ghost = None; return };
    if app.ui.more.strap.ghost.as_ref().is_some_and(|g| g.0 == key) { return; }
    let m = strap::preview(app.case(), &key.0, Some(key.1)).map(Arc::new);
    app.ui.more.strap.ghost = Some((key, m));
    app.redraw();
}

pub fn decor(app: &App, d: &mut Decor) {
    if app.active != Section::Create || !shown(app) { return; }
    let c = app.case();
    if let Some(((s, _), Some(m))) = &app.ui.more.strap.ghost && let Some(o) = c.get(s.on) {
        d.faded.insert(s.object, 0.0);
        let k = params::STRAP_COLOR;
        d.meshes.push(Extra { mesh: m.clone(), pose: Affine3A::from_mat4(o.pose.as_affine3().into()), color: [k[0], k[1], k[2], 0.75], flat: false });
    }
    let l = match &app.tool { Tool::Strap(Some((_, a))) => vec![*a], _ => held(app).map_or(vec![], |s| strap::handles(c, s)) };
    for (i, p) in l.into_iter().enumerate() { d.spot(Spot::Strap(i), p, params::SPLINT_BALL_RADIUS as f32, params::SPLINT_BALL_COLOUR, String::new(), true); }
}

pub fn click(app: &mut App, h: Hit) {
    let Tool::Strap(first) = app.tool.clone() else { return };
    match (first, held(app).map(|s| s.object)) {
        (Some((on, a)), _) => if let Some(id) = app.now("Sangle", |c| strap::along(c, on, &[a, h.at], false)) { app.selected = Some(id); app.tool = Tool::Strap(None); },
        (None, Some(id)) => { app.now(LABEL, |c| strap::add(c, id, h.at)); }
        (None, None) => app.tool = Tool::Strap(Some((h.object, h.at))),
    }
}
/// The first point clicked again: the loop is closed.
pub fn close(app: &mut App) {
    let Some((id, n)) = held(app).map(|s| (s.object, s.points.len())) else { return };
    if n < 3 { return app.warn("Il faut au moins 3 points pour fermer la sangle"); }
    if app.now("Fermer la sangle", |c| strap::change(c, id, |s| s.closed = true)).is_some() { app.tool = Tool::None; }
}
pub fn back(app: &mut App) {
    if let Tool::Strap(Some(_)) = app.tool { app.tool = Tool::Strap(None); return; }
    let Some(id) = held(app).map(|s| s.object) else { app.undo(false); return };
    if let Some(Some(left)) = app.now("Retirer un point", |c| strap::unclick(c, id)) { app.tool = Tool::Strap(Some(left)); }
}
/// Coarse while the mouse holds it; `settle` gives it its real surface, in the same step.
pub fn move_point(app: &mut App, i: usize, h: Hit) {
    let Some(id) = held(app).map(|s| s.object) else { return };
    app.slide(LABEL, move |c| {
        let Some(at) = c.get(h.object).map(|o| o.pose.inverse().transform_point3(h.at)) else { return };
        let _ = strap::change(c, id, |s| { s.rough = true; if let Some(p) = s.points.get_mut(i) { *p = at; } });
    });
}
pub fn settle(app: &mut App, label: &str) {
    let Some(id) = held(app).filter(|s| s.rough).map(|s| s.object) else { return };
    app.slide(label, move |c| { let _ = strap::change(c, id, |s| s.rough = false); });
}

pub fn prompt(app: &App) -> String {
    match (&app.tool, held(app)) {
        (Tool::Strap(Some(_)), _) => "Sangle : cliquez le point suivant   ·   Retour : reprendre   ·   Échap : arrêter".into(),
        (_, Some(s)) if s.points.len() < 3 => "Sangle : cliquez un autre point ; glissez un point pour le corriger   ·   Retour : enlever le dernier   ·   Entrée : terminer".into(),
        (_, Some(_)) => "Sangle : cliquez un autre point, ou la sangle pour en ajouter un entre deux ; glissez un point pour le corriger\nCliquez le premier point : fermer la boucle   ·   Retour : enlever le dernier   ·   Entrée : terminer".into(),
        _ => "Sangle : cliquez le premier point sur la pièce   ·   Échap : arrêter".into(),
    }
}
pub fn spot_name(app: &App, i: usize) -> String {
    let closes = i == 0 && app.tool == Tool::Strap(None) && held(app).is_some_and(|s| !s.closed && s.points.len() > 2);
    if closes { "Premier point : cliquer pour fermer la boucle".into() } else { LABEL.into() }
}

fn size(app: &mut App, ui: &mut Panel, id: Id, label: &str, now: f64, most: f64, set: fn(&mut Strap, f64)) {
    let (new, over) = number(ui, label, now, fine(if label == EDGE { 0.0 } else { 0.5 }, most));
    if let Some(v) = new { app.slide(label, move |c| { let _ = strap::change(c, id, |s| { s.rough = true; set(s, v); }); }); }
    if over { settle(app, label); app.editor.release(); }
}
const EDGE: &str = "Arrondi des bords";

/// What can be changed of the chosen strap.
pub fn panel(app: &mut App, ui: &mut Panel) {
    let Some(s) = held(app).cloned() else { return };
    let id = s.object;
    boxed(ui, "Sangle", |ui| {
        help(ui, "Glissez un point bleu pour la corriger.");
        app.choice(ui, "Forme de la sangle", &[(false, "Plate"), (true, "Ronde")], |c| strap::get(c, id).is_some_and(|s| s.round), |c, v| { let _ = strap::change(c, id, |s| s.round = v); });
        if s.round { size(app, ui, id, "Diamètre", s.width, 40.0, |s, v| s.width = v); }
        else {
            size(app, ui, id, "Largeur", s.width, 100.0, |s, v| s.width = v);
            size(app, ui, id, "Épaisseur", s.thickness, 20.0, |s, v| s.thickness = v);
            size(app, ui, id, EDGE, s.edge, 10.0, |s, v| s.edge = v);
        }
        if s.points.len() > 2 { app.tick(ui, "Boucle fermée", "Le dernier point rejoint le premier", |c: &Case| strap::get(c, id).is_some_and(|s| s.closed), |c, v| { let _ = strap::change(c, id, |s| s.closed = v); }); }
        let name = app.case().get(s.on).map_or(String::new(), |o| o.name.clone());
        ui.horizontal_wrapped(|ui| {
            if !s.closed && toggle(ui, matches!(app.tool, Tool::Strap(_)), "Ajouter des points").clicked() { take(app); }
            if ui.add_enabled(app.job.is_none(), plan_button("Unir à la pièce")).on_hover_text(format!("Un seul volume avec « {name} ». Une anatomie du patient est copiée d'abord")).clicked() {
                app.stop_brush();
                app.tool = Tool::None;
                app.selected = Some(s.on);
                let on = s.on;
                app.run("Unir la sangle", Box::new(move |c, p| studio::combine(c, on, &[id], Blend::Union, p)));
            }
        });
    });
}

/// The tool in hand, or put down.
pub fn take(app: &mut App) {
    if crate::studio::chosen(app).is_none() { return app.warn("Choisissez d'abord un objet"); }
    app.stop_brush();
    app.show.handles = false;
    app.tool = if matches!(app.tool, Tool::Strap(_)) { Tool::None } else { Tool::Strap(None) };
    app.redraw();
}
pub fn let_go(app: &mut App, d: &Drag, click: bool) {
    let Drag::Spot(Spot::Strap(i)) = d else { return };
    settle(app, LABEL);
    app.editor.release();
    if click && *i == 0 && app.tool == Tool::Strap(None) && held(app).is_some_and(|s| !s.closed) { close(app); }
}
