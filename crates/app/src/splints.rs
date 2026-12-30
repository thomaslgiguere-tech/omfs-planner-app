//! Splints and caps, the intermediate step, and the text tool shared by every printed part.
use plan::params::CMD;
use crate::app::App;
use crate::app::Section;
use crate::decor::{Decor, Extra};
use crate::more::{comma, plan_button};
use crate::tools::{Hit, Spot, Tool};
use crate::widgets::*;
use eframe::egui::{Button, RichText, TextEdit, Ui as Panel};
use kernel::Mesh;
use kernel::glam::Affine3A;
use plan::case::{Case, Id, Object, Role};
use plan::parts::{self, Check};
use plan::splint::{self, Kind, fr};
use plan::text::Text;
use plan::{condyle, intermediate, params};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Zones = Vec<(Arc<Mesh>, [f32; 4])>;

#[derive(Default)]
pub struct Ui {
    /// The text being changed: its part and step.
    text: Option<(Id, u32)>,
    /// Last checks, with the surface they were made on.
    checks: Arc<Mutex<HashMap<Id, (u64, Check)>>>,
    /// The clicked limits as tubes, for one state of the points and arches.
    tubes: Option<(String, Vec<Arc<Mesh>>)>,
    zones: Option<((Id, u64), Zones)>,
    /// A setting of the block just changed: it is made again as soon as the mouse lets go.
    rebuild: bool,
}

fn pose(o: &Object) -> Affine3A { Affine3A::from_mat4(o.pose.as_affine3().into()) }
fn here(app: &App) -> bool { app.active == Section::Splint || (app.active == Section::Intermediate && app.case().intermediate.active) }
/// Lines drawn over everything, for what is on the case when the points are being placed.
fn placing(app: &App) -> bool { matches!(app.tool, Tool::Cover | Tool::Curve) }

// --- In the view

pub fn before_frame(app: &mut App) {
    if !here(app) { return; }
    if app.ui.more.splint.rebuild && app.job.is_none() && !app.ctx.input(|i| i.pointer.any_down()) { app.ui.more.splint.rebuild = false; app.run("Mettre le bloc à jour", Box::new(splint::build)); }
    let c = app.case();
    let k = splint::key(c);
    if app.grab.is_none() && app.ui.more.splint.tubes.as_ref().is_none_or(|t| t.0 != k) {
        let lines = if c.splint.kind == Kind::Cap { vec![splint::cap_drawn(c)] } else { vec![splint::limit(c, true), splint::limit(c, false)] };
        let tubes = lines.into_iter().filter(|l| l.len() > 1).map(|l| Arc::new(kernel::shapes::tube(&l, |_| params::SPLINT_TUBE_RADIUS, 8))).collect();
        app.ui.more.splint.tubes = Some((k, tubes));
        app.redraw();
    }
    let c = app.case();
    let Some(o) = splint::current(c, app.selected) else { return };
    let now = (o.id, parts::base(o).0.uid);
    if app.ui.more.splint.zones.as_ref().is_none_or(|z| z.0 != now) {
        let z = splint::relieved(c, o.id).filter(|z| z.len() == parts::base(o).verts.len()).map(|z| {
            let m = parts::base(o);
            let of: Vec<f32> = m.tris.iter().map(|t| t.iter().map(|v| z[*v as usize]).fold(0.0, f32::max)).collect();
            let n = m.normals();
            // A hair off the splint, so that the two do not fight.
            let off = Mesh::new(m.verts.iter().zip(n.iter()).map(|(v, n)| *v + *n * 0.03).collect(), m.tris.clone());
            [1.0f32, 2.0].iter().map(|k| (Arc::new(off.part(|t| of[t as usize] == *k).0), params::RELIEF_COLOURS[*k as usize - 1])).filter(|x| !x.0.is_empty()).collect()
        }).unwrap_or_default();
        app.ui.more.splint.zones = Some((now, z));
        app.redraw();
    }
}

pub fn decor(app: &App, d: &mut Decor) {
    let (c, u) = (app.case(), &app.ui.more.splint);
    if let Tool::Text(_, Some((a, _))) = &app.tool { d.ball(*a, 0.4, [1.0, 0.85, 0.2, 1.0]); }
    if let Some((id, step)) = u.text && matches!(app.active, Section::Splint | Section::Text | Section::Model | Section::Guide | Section::Create) && let Some(o) = c.get(id).filter(|o| o.visible) && let Some(t) = parts::steps(o).iter().find(|s| s.id == step).and_then(|s| s.text.as_ref()) {
        for p in [t.start, t.end] { d.ball(o.pose.transform_point3(p), 0.4, [1.0, 0.85, 0.2, 1.0]); }
    }
    if !here(app) { return; }
    // The points and the line belong to the blank: once it is solid, they leave the view.
    let drawing = placing(app) || splint::blank(c).is_some_and(|b| b.visible) || splint::solids(c).iter().all(|o| !o.visible);
    if drawing {
        if let Some((_, l)) = &u.tubes { for m in l { d.show(m.clone(), params::SPLINT_TUBE_COLOUR, false); } }
        let r = params::SPLINT_BALL_RADIUS as f32;
        if c.splint.kind == Kind::Cap { for (i, p) in c.splint.curve.iter().enumerate() { d.spot(Spot::Curve(i), *p, r, params::SPLINT_BALL_COLOUR, String::new(), true); } }
        else {
            let on: Vec<Id> = splint::arches(c).iter().map(|o| o.id).collect();
            for (i, p) in c.splint.cover.iter().enumerate() { if on.contains(&p.on) && let Some(o) = c.get(p.on) { d.spot(Spot::Cover(i), o.pose.transform_point3(p.at), r, params::SPLINT_BALL_COLOUR, String::new(), true); } }
        }
    }
    if c.splint.show_relief && let Some(((id, _), l)) = &u.zones && let Some(o) = c.get(*id).filter(|o| o.visible && d.faded.get(id) != Some(&0.0)) {
        for (m, k) in l { d.meshes.push(Extra { mesh: m.clone(), pose: pose(o), color: *k, flat: false }); }
    }
}

// --- Clicks

pub fn can_aim(app: &App, id: Id) -> bool { if app.case().splint.kind == Kind::Cap { splint::cap_pieces(app.case()) } else { splint::arches(app.case()) }.iter().any(|o| o.id == id) }

pub fn click(app: &mut App, h: Hit) {
    match app.tool.clone() {
        Tool::Cover => { app.now("Point de couverture", |c| splint::cover_at(c, h.at, h.object, None)); }
        Tool::Curve => { app.now("Point de la courbe", |c| { c.splint.curve.push(h.at); Ok(()) }); }
        Tool::Wire => { app.tell("Trou pour fil", |c| splint::wire_hole(c, h.object, h.at)); }
        Tool::Text(id, None) => app.tool = Tool::Text(id, Some((h.at, h.normal))),
        Tool::Text(id, Some((a, n))) => {
            let done = app.now("Placer un texte", |c| {
                let t = c.writing.next.clone();
                parts::write(c, id, a, h.at, n + h.normal, &t)?;
                parts::steps(c.get(id).unwrap()).last().map(|s| s.id).ok_or_else(|| "Texte non placé".to_string())
            });
            app.tool = if done.is_some() { Tool::None } else { Tool::Text(id, None) };
            if let Some(s) = done { app.ui.more.splint.text = Some((id, s)); }
        }
        _ => {}
    }
}

// --- Panels

pub fn splint(app: &mut App, ui: &mut Panel) {
    let step = app.case().intermediate.active;
    if step { good(ui, "Étape intermédiaire : haut en préop, bas opéré"); }
    ui.add_enabled_ui(!step, |ui| app.choice(ui, "Sorte de gouttière", &[(Kind::Intermediate, "Intermédiaire"), (Kind::Final, "Finale"), (Kind::Cap, "Chape")], |c| c.splint.kind, |c, v| c.splint.kind = v));
    let cap = app.case().splint.kind == Kind::Cap;
    boxed(ui, "Arcades", |ui| arches(app, ui, cap));
    if splint::arches(app.case()).is_empty() { return; }
    if cap { boxed(ui, "1. Courbe d'arcade", |ui| curve(app, ui)); } else { boxed(ui, "1. Points de couverture", |ui| cover(app, ui)); }
    boxed(ui, "2. Bloc paramétrique", |ui| block(app, ui, cap));
    if splint::blank(app.case()).is_none() && splint::solids(app.case()).is_empty() { return; }
    boxed(ui, "4. Objet solide", |ui| solid(app, ui));
    let Some(id) = splint::current(app.case(), app.selected).map(|o| o.id) else { return };
    if !cap { boxed(ui, "Trous pour fil d'ostéosynthèse (au besoin)", |ui| wire(app, ui, id)); }
    if !cap && app.case().get(id).unwrap().made_by == splint::SOLID { boxed(ui, "Ouverture de la mâchoire (au besoin)", |ui| relief(app, ui, id)); }
    boxed(ui, "5. Texte et vérification", |ui| { writing(app, ui, id); finish(app, ui, id); });
}

fn arches(app: &mut App, ui: &mut Panel, cap: bool) {
    let step = app.case().intermediate.active;
    let keep = |o: &Object| !splint::is_part(o) && !matches!(o.role, Role::Analysis | Role::Skin | Role::Airway | Role::Nerve | Role::Screw);
    if cap { app.object_of(ui, "Arcade", None, keep, |c| c.splint.cap, |c, v| c.splint.cap = v); }
    else {
        for upper in [true, false] {
            let found = splint::arch(app.case(), upper).map(|o| o.id);
            ui.add_enabled_ui(!step, |ui| app.object_of(ui, if upper { "Haut" } else { "Bas" }, found, keep, |c| if upper { c.splint.upper } else { c.splint.lower }, |c, v| if upper { c.splint.upper = v } else { c.splint.lower = v }));
            let n = splint::pieces(app.case(), upper).len();
            if n > 1 { help(ui, format!("{n} segments")); }
        }
    }
    let (case, l) = (app.case(), splint::arches(app.case()));
    if l.is_empty() { return bad(ui, if cap { "Choisissez l'arcade à couvrir" } else { "Choisissez les arcades, ou validez d'abord l'occlusion" }); }
    help(ui, if cap { "La chape couvre les dents de cette arcade." } else { "Arcades déjà en place, l'une contre l'autre. Les trous sont permis aux points de contact." });
    let ct = l.iter().filter(|o| splint::is_cbct(case, o)).count();
    if ct > 0 { bad(ui, "Dents du CBCT : moins précises que l'empreinte"); }
    if ct > 0 && ct < l.len() { bad(ui, "Une arcade vient du CBCT, l'autre d'une empreinte"); }
}

fn take(app: &mut App, t: Tool) {
    app.stop_brush();
    let on = app.tool != t;
    app.tool = if on { t } else { Tool::None };
    if on && placing(app) {
        // What hides the teeth steps aside.
        let ids: Vec<Id> = app.case().objects.iter().filter(|o| splint::is_part(o) && o.visible).map(|o| o.id).collect();
        let arches: Vec<Id> = splint::arches(app.case()).iter().filter(|o| !o.visible).map(|o| o.id).collect();
        if !ids.is_empty() || !arches.is_empty() { app.now("Montrer les arcades", |c| { for (l, v) in [(&ids, false), (&arches, true)] { for i in l { c.get_mut(*i).unwrap().visible = v; } } Ok(()) }); }
    }
    app.redraw();
}

fn cover(app: &mut App, ui: &mut Panel) {
    help(ui, "Jusqu'où la gouttière descend sur les dents : 3 à 5 points par arcade, d'un bout à l'autre, du côté de la joue.");
    if ui.add(Button::new("Placer les points").selected(app.tool == Tool::Cover)).clicked() { take(app, Tool::Cover); }
    for upper in [true, false] {
        let on: Vec<Id> = splint::pieces(app.case(), upper).iter().map(|o| o.id).collect();
        let l: Vec<usize> = app.case().splint.cover.iter().enumerate().filter(|(_, p)| on.contains(&p.on)).map(|x| x.0).collect();
        ui.horizontal(|ui| {
            sign(ui, if l.len() >= 3 { Some(true) } else { None });
            ui.label(format!("{} : {} point{}", if upper { "Haut" } else { "Bas" }, l.len(), if l.len() > 1 { "s" } else { "" }));
            if !l.is_empty() && ui.small_button("Dernier").on_hover_text("Enlever le dernier").clicked() { app.now("Enlever un point", |c| { c.splint.cover.remove(*l.last().unwrap()); Ok(()) }); }
            if !l.is_empty() && cross(ui).on_hover_text("Effacer ceux de cette arcade").clicked() { app.now("Effacer les points", |c| { c.splint.cover.retain(|p| !on.contains(&p.on)); Ok(()) }); }
        });
    }
    let n = splint::elsewhere(app.case());
    if n > 0 { ui.horizontal(|ui| { bad(ui, format!("{n} sur d'autres arcades (ignorés)")); if cross(ui).on_hover_text("Les effacer").clicked() { app.now("Effacer des points", |c| { let on: Vec<Id> = splint::arches(c).iter().map(|o| o.id).collect(); c.splint.cover.retain(|p| on.contains(&p.on)); Ok(()) }); } }); }
}

fn curve(app: &mut App, ui: &mut Panel) {
    help(ui, "5 à 7 points sur les cuspides, d'un bout à l'autre de l'arcade.");
    if ui.add(Button::new("Tracer la courbe").selected(app.tool == Tool::Curve)).on_hover_text("Les points restent déplaçables à la souris").clicked() { take(app, Tool::Curve); }
    let p = &app.case().splint.curve;
    if p.is_empty() { return; }
    let l: f64 = splint::arch_curve(p, 16).windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = p.len();
    ui.horizontal(|ui| {
        sign(ui, if n >= 5 { Some(true) } else { None });
        ui.label(format!("{n} points, {l:.0} mm"));
        if ui.small_button("Dernier").on_hover_text("Enlever le dernier").clicked() { app.now("Enlever un point", |c| { c.splint.curve.pop(); Ok(()) }); }
        if cross(ui).on_hover_text("Effacer la courbe").clicked() { app.now("Effacer la courbe", |c| { c.splint.curve.clear(); Ok(()) }); }
    });
}

fn block(app: &mut App, ui: &mut Panel, cap: bool) {
    let free = app.job.is_none();
    let mut changed = false;
    if cap {
        let above = if splint::cap_on_upper(app.case()) { "Épaisseur au-dessous" } else { "Épaisseur au-dessus" };
        changed |= app.number(ui, above, mm(0.5, 15.0), |c| c.splint.depth, |c, v| c.splint.depth = v);
        changed |= app.number(ui, "Descente sur les dents", mm(0.0, 15.0), |c| c.splint.cap_depth, |c, v| c.splint.cap_depth = v);
        changed |= app.number(ui, "Débord vers la joue", mm(0.0, 10.0), |c| c.splint.cap_buccal, |c, v| c.splint.cap_buccal = v);
        changed |= app.number(ui, "Débord vers la langue", mm(0.0, 10.0), |c| c.splint.cap_lingual, |c, v| c.splint.cap_lingual = v);
        changed |= app.number(ui, "Arrondi des bords", mm(0.0, 3.0), |c| c.splint.cap_round, |c, v| c.splint.cap_round = v);
    } else {
        changed |= app.number(ui, "Débord vers la joue", mm(0.0, 10.0), |c| c.splint.buccal, |c, v| c.splint.buccal = v);
        changed |= app.number(ui, "Débord vers la langue", mm(0.0, 15.0), |c| c.splint.lingual, |c, v| c.splint.lingual = v);
        changed |= app.number(ui, "Arrondi des bords", mm(0.0, 3.0), |c| c.splint.round, |c, v| c.splint.round = v);
    }
    ui.collapsing("Réglages fins", |ui| {
        changed |= app.number(ui, "Rondeur du contour", mm(0.0, 30.0), |c| c.splint.outline, |c, v| c.splint.outline = v);
        changed |= app.number(ui, "Finesse du maillage", fine(0.05, 1.0), |c| c.splint.resolution, |c, v| c.splint.resolution = v);
    });
    ui.label(RichText::new("3. Empreinte des dents").strong());
    changed |= app.tick(ui, "Creuser l'empreinte des dents", "Sans cette case, le bloc reste plein : pour juger sa forme", |c| c.splint.imprint, |c, v| c.splint.imprint = v);
    if app.case().splint.imprint { changed |= app.number(ui, "Jeu avec les dents", fine(0.0, 1.0), |c| c.splint.clearance, |c, v| c.splint.clearance = v); }
    app.ui.more.splint.rebuild |= changed && splint::blank(app.case()).is_some();
    let (blank, stale) = (splint::blank(app.case()).map(|b| b.id), splint::stale(app.case()));
    let label = if blank.is_none() { "Construire le bloc" } else if stale { "Mettre le bloc à jour" } else { "Reconstruire" };
    if ui.add_enabled_ui(free, |ui| if blank.is_none() || stale { big(ui, label) } else { wide(ui, label) }).inner.clicked() { app.tool = Tool::None; app.run("Construire le bloc", Box::new(splint::build)); }
    if stale { bad(ui, "Points, réglages ou arcades modifiés depuis"); }
    if let Some(m) = blank.and_then(|b| splint::made(app.case(), b)) {
        let i = &m.info;
        help(ui, comma(format!("Longueur {:.0} mm, largeur {:.1} à {:.1} mm", i.length, i.width_min, i.width_max)));
        if i.imprint {
            // Holes where the teeth meet have no thickness: only their area says something.
            if i.contact <= 0.0 { mark(ui, i.thinnest >= params::PRINT_MIN_WALL, comma(format!("Épaisseur min. {:.2} mm", i.thinnest))); }
            if !cap { help(ui, format!("Trous aux contacts : {:.0} mm²", i.contact)); }
        }
    }
}

fn solid(app: &mut App, ui: &mut Panel) {
    let free = app.job.is_none();
    if let Some(b) = splint::blank(app.case()) {
        let (id, seen) = (b.id, b.visible);
        let imprint = splint::made(app.case(), id).is_some_and(|m| m.info.imprint);
        if !imprint { bad(ui, "Le bloc n'a pas encore l'empreinte des dents"); }
        ui.horizontal(|ui| {
            if ui.add_enabled(free, Button::new("Solidifier")).on_hover_text("Une copie prête pour les trous, le texte et l'impression. Le bloc est caché").clicked() { app.run("Solidifier", Box::new(splint::solidify)); }
            if toggle(ui, seen, "Voir le bloc").clicked() { app.now("Montrer ou cacher", |c| { let solids: Vec<Id> = splint::solids(c).iter().map(|o| o.id).collect(); c.get_mut(id).unwrap().visible = !seen; if !seen { for s in solids { c.get_mut(s).unwrap().visible = false; } } Ok(()) }); }
        });
    }
    let l: Vec<(Id, String, bool)> = splint::solids(app.case()).iter().map(|o| (o.id, o.name.clone(), o.visible)).collect();
    let now = splint::current(app.case(), app.selected).map(|o| o.id);
    for (id, name, seen) in l {
        ui.push_id(id, |ui| ui.horizontal(|ui| {
            if eye(ui, seen).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(id).unwrap().visible = !seen; Ok(()) }); }
            if ui.selectable_label(now == Some(id), name).clicked() { app.selected = Some(id); if !seen { app.now("Montrer", |c| { c.get_mut(id).unwrap().visible = true; Ok(()) }); } app.redraw(); }
            if cross(ui).on_hover_text(format!("Supprimer. {CMD}+Z la ramène")).clicked() { app.now("Supprimer une gouttière", |c| { c.remove(id); Ok(()) }); }
        }));
    }
}

fn wire(app: &mut App, ui: &mut Panel, id: Id) {
    if let Some(w) = splint::other_step(app.case(), id) { help(ui, w); return; }
    if app.number(ui, "Diamètre", mm(0.5, 5.0), |c| c.splint.wire, |c, v| c.splint.wire = v) && !splint::wire_holes(app.case().get(id).unwrap()).is_empty() { app.slide("Diamètre", |c| { let _ = splint::wire_resize(c, id); }); }
    if ui.add(Button::new("Placer des trous").selected(app.tool == Tool::Wire)).on_hover_text("Cliquez dans le débord vers la joue. Le trou s'écarte tout seul des dents").clicked() { take(app, Tool::Wire); }
    let l: Vec<(u32, String)> = splint::wire_holes(app.case().get(id).unwrap()).iter().map(|s| (s.id, s.name.clone())).collect();
    if !l.is_empty() { ui.horizontal_wrapped(|ui| for (i, (s, name)) in l.into_iter().enumerate() {
        ui.label(format!("{}", i + 1)).on_hover_text(name);
        if cross(ui).on_hover_text("Enlever ce trou").clicked() { app.now("Enlever un trou", |c| parts::remove(c, id, s)); }
    }); }
}

fn relief(app: &mut App, ui: &mut Panel, id: Id) {
    help(ui, "La mandibule s'ouvre autour des condyles : le dessous est creusé là où les dents du bas accrochent.");
    app.number(ui, "Marge", fine(0.0, 2.0), |c| c.splint.relief, |c, v| c.splint.relief = v);
    let done = splint::made(app.case(), id).and_then(|m| m.relief.clone());
    if ui.add_enabled(app.job.is_none(), Button::new(if done.is_some() { "Refaire l'allégement" } else { "Alléger pour l'ouverture" })).on_hover_text("Sur une copie : l'original est gardé, caché").clicked() { app.run("Alléger pour l'ouverture", Box::new(move |c, p| splint::relieve(c, id, p))); }
    if app.case().ortho.axis.is_none() && condyle::placed_axis(app.case()).is_none() { help(ui, "Demande les deux repères des condyles (axe charnière)."); }
    if let Some(r) = done {
        let (l, warn) = splint::summary(&r);
        for (i, t) in l.into_iter().enumerate() { if warn && i > 1 { bad(ui, t); } else { help(ui, t); } }
        app.tick(ui, "Montrer la zone allégée", "Orange : creusé. Rouge : devenu mince", |c| c.splint.show_relief, |c, v| c.splint.show_relief = v);
    }
}

/// The splint between the two times of the surgery: the upper before, the mandible after.
pub fn step(app: &mut App, ui: &mut Panel) {
    if !app.case().intermediate.active {
        help(ui, "Mandibule d'abord : l'arcade du haut reste en préop, celle du bas suit la mandibule opérée.");
        app.choice(ui, "Arcades de l'étape", &[(intermediate::Source::Scans, "Empreintes"), (intermediate::Source::Teeth, "Dents de la scène")], |c| c.intermediate.source, |c, v| c.intermediate.source = v);
        let keep = |o: &Object| matches!(o.role, Role::Scan | Role::Teeth) && !intermediate::own(o);
        for upper in [true, false] {
            let s = intermediate::sources(app.case());
            let found = if upper { s.0 } else { s.1 }.map(|o| o.id);
            app.object_of(ui, if upper { "Haut" } else { "Bas" }, found, keep, |c| if upper { c.intermediate.upper } else { c.intermediate.lower }, |c, v| if upper { c.intermediate.upper = v } else { c.intermediate.lower = v });
        }
        let why = intermediate::problem(app.case());
        if let Some(w) = &why { bad(ui, w.clone()); }
        ui.add_enabled_ui(why.is_none(), |ui| if big(ui, "Préparer le splint intermédiaire").on_hover_text("Montre les deux arcades de l'étape. Le reste du plan est mis de côté, puis revient").clicked() && app.tell("Splint intermédiaire", intermediate::enter) {
            app.tool = Tool::None;
            if let Some(id) = intermediate::arches(app.case()).map(|a| a.0.id) { crate::more::look_at(app, id); }
        });
        return;
    }
    boxed(ui, "Ouverture de la mandibule", |ui| {
        if app.case().ortho.axis.is_none() { help(ui, "Sans l'axe des condyles, la mandibule reste où le plan la met."); if ui.button("Préparer la rotation").clicked() { app.tell("Axe des condyles", condyle::take_axis); } }
        else { crate::panels::opening(app, ui); if wide(ui, "Fermer au premier contact").clicked() { app.tell("Fermer au premier contact", intermediate::close); } }
        if wide(ui, "Mesurer l'écart").clicked() { app.tell("Mesurer l'écart", |c| Ok(intermediate::measure(c))); }
        if let Some(t) = intermediate::measured(app.case()).map(str::to_string) { mark(ui, !app.case().intermediate.overlapping, t); }
    });
    splint(app, ui);
    if big(ui, "Retour au plan").on_hover_text("La gouttière est gardée. La mandibule reprend l'ouverture du plan").clicked() { app.tool = Tool::None; app.now("Retour au plan", |c| { intermediate::leave(c); Ok(()) }); }
}

// --- Text, check and export: the same on every part

/// The part the text panel works on.
fn target(app: &App) -> Option<Id> {
    let ok = |id: Option<Id>| app.case().at(id).filter(|o| writable(o)).map(|o| o.id);
    ok(app.selected).or_else(|| ok(app.case().writing.part))
}
fn writable(o: &Object) -> bool { parts::can_carry(o) && !o.role.locked() && o.role != Role::Scan }

pub fn text(app: &mut App, ui: &mut Panel) {
    help(ui, "Sur n'importe quelle pièce à imprimer : modèle, gouttière, chape, guide.");
    let at = target(app);
    app.object_of(ui, "Pièce", at, writable, |c| c.writing.part, |c, v| c.writing.part = v);
    if let Some(o) = app.object() && at != Some(o.id) && !writable(o) { let t = format!("{} vient du patient ou est verrouillé : écrivez sur une pièce", o.name); help(ui, t); }
    if let Some(id) = at { writing(app, ui, id); finish(app, ui, id); }
}

fn settings(app: &mut App, ui: &mut Panel, get: &dyn Fn(&Case) -> Text, set: &dyn Fn(&mut Case, Text)) {
    let now = get(app.case());
    let mut s = now.text.clone();
    let r = ui.add(TextEdit::singleline(&mut s).hint_text("Texte à écrire").desired_width(f32::INFINITY));
    if r.changed() { let t = Text { text: s, ..now.clone() }; app.slide("Changer le texte", |c| set(c, t)); }
    if r.lost_focus() { app.editor.release(); }
    app.choice(ui, "Gravé ou en relief", &[(false, "Gravé"), (true, "En relief")], |c| get(c).raised, |c, v| set(c, Text { raised: v, ..get(c) }));
    app.number(ui, "Hauteur max des lettres", mm(0.5, 30.0), |c| get(c).height, |c, v| set(c, Text { height: v, ..get(c) }));
    app.number(ui, "Profondeur", mm(0.1, 5.0), |c| get(c).depth, |c, v| set(c, Text { depth: v, ..get(c) }));
}

pub fn writing(app: &mut App, ui: &mut Panel, id: Id) {
    let Some(o) = app.case().get(id) else { return };
    ui.label(format!("Sur : {}", o.name));
    let texts: Vec<(u32, String)> = parts::steps(o).iter().filter(|s| s.text.is_some()).map(|s| (s.id, s.name.clone())).collect();
    let chosen = app.ui.more.splint.text.filter(|t| t.0 == id && texts.iter().any(|x| x.0 == t.1)).map(|t| t.1);
    if let Some(step) = chosen {
        settings(app, ui, &move |c| c.get(id).and_then(|o| parts::steps(o).iter().find(|s| s.id == step)).and_then(|s| s.text.clone()).unwrap_or_default(), &move |c, t| { let _ = parts::rewrite(c, id, step, t); });
        if ui.button("Nouveau texte").clicked() { app.ui.more.splint.text = None; app.redraw(); }
    } else {
        settings(app, ui, &|c| c.writing.next.clone(), &|c, t| c.writing.next = t);
        let on = matches!(app.tool, Tool::Text(i, _) if i == id);
        let ready = !app.case().writing.next.text.trim().is_empty();
        if ui.add_enabled(ready, Button::new("Placer le texte (2 clics)").selected(on)).on_hover_text("Où il commence, puis où il finit : les lettres remplissent l'espace et se lisent de l'extérieur").clicked() { app.stop_brush(); app.tool = if on { Tool::None } else { Tool::Text(id, None) }; app.redraw(); }
    }
    for (s, name) in texts {
        ui.horizontal(|ui| {
            if ui.selectable_label(chosen == Some(s), name).on_hover_text("Le choisir pour le modifier").clicked() { app.ui.more.splint.text = Some((id, s)); app.redraw(); }
            if cross(ui).on_hover_text("Enlever ce texte").clicked() { app.now("Enlever un texte", |c| parts::remove(c, id, s)); }
        });
    }
}

/// Checked, then exported.
pub fn finish(app: &mut App, ui: &mut Panel, id: Id) {
    let Some(o) = app.case().get(id) else { return };
    let (uid, name) = (o.mesh.0.uid, o.name.clone());
    ui.horizontal(|ui| {
        if ui.add_enabled(app.job.is_none(), plan_button("Vérifier")).on_hover_text("Fermé, d'un seul morceau, sans surfaces qui se croisent ; textes lisibles et assez de matière dessous").clicked() {
            let to = app.ui.more.splint.checks.clone();
            app.run("Vérifier la pièce", Box::new(move |c, p| { let o = c.get(id).ok_or("Pièce introuvable")?; let k = parts::check(o, p)?; let ok = k.ready(); to.lock().unwrap().insert(id, (o.mesh.0.uid, k)); Ok(if ok { "Prêt à imprimer".into() } else { "À corriger : voir le panneau".into() }) }));
        }
        if ui.button("Exporter le STL…").clicked() { export(app, id, name); }
    });
    crate::thick::panel(app, ui, id);
    let Some(k) = app.ui.more.splint.checks.lock().unwrap().get(&id).filter(|k| k.0 == uid).map(|k| k.1.clone()) else { return };
    if k.open > 0 { bad(ui, format!("{} arêtes ouvertes", k.open)); } else { mark(ui, k.volume > 0.0, if k.volume > 0.0 { "Maillage fermé" } else { "Maillage à l'envers (Mode création : Réparer)" }); }
    if k.crossings > 0 { bad(ui, format!("Surface qui se croise : {} triangles", k.crossings)); }
    if k.pieces != 1 { bad(ui, format!("{} morceaux séparés", k.pieces)); }
    for t in &k.texts {
        mark(ui, t.letters >= params::TEXT_MIN_HEIGHT - 1e-6, format!("{} : lettres de {} mm", t.name, fr(t.letters, 1)));
        if let Some(w) = t.wall { mark(ui, w >= params::PRINT_MIN_WALL, format!("{} mm de matière dessous", fr(w, 2))); }
        if t.missed > 0 { bad(ui, "Une partie du texte dépasse de la pièce"); }
    }
    for i in &k.idle { bad(ui, format!("{i} : sans effet sur la pièce")); }
    mark(ui, k.ready(), if k.ready() { "Prêt à imprimer" } else { "À corriger" });
}

pub fn export(app: &mut App, id: Id, name: String) {
    app.choose("Exporter le STL", services::system::Ask::Save(format!("{name}.stl")), &[], move |a, f| {
        let mut p = f[0].clone();
        if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("stl")) { p.set_extension("stl"); }
        let Some(o) = a.case().get(id) else { return };
        let uid = o.mesh.0.uid;
        let ready = a.ui.more.splint.checks.lock().unwrap().get(&id).filter(|k| k.0 == uid).map(|k| k.1.ready());
        let out = std::fs::write(&p, parts::stl(o));
        let file = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        match (out, ready) {
            (Err(e), _) => a.warn(format!("STL non écrit : {e}")),
            (_, Some(true)) => a.say(format!("{file} enregistré")),
            (_, Some(false)) => a.warn(format!("{file} enregistré, mais la pièce est à corriger")),
            (_, None) => a.warn(format!("{file} enregistré sans vérification : cliquez Vérifier avant d'imprimer")),
        }
    });
}

pub fn drag(c: &mut Case, s: &Spot, h: Hit) {
    match s {
        Spot::Cover(i) => { let _ = splint::cover_at(c, h.at, h.object, Some(*i)); }
        Spot::Curve(i) => if let Some(p) = c.splint.curve.get_mut(*i) { *p = h.at; },
        _ => {}
    }
}
