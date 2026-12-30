//! The guide workshop: zones painted on the bone, shells, cuts, screws and sleeves, holes, pins, struts, brushes.
use crate::app::{App, Paint, Section};
use crate::decor::{Decor, Extra};
use crate::more::comma;
use crate::tools::{Hit, Spot, Tool};
use crate::view::Drag;
use crate::widgets::*;
use eframe::egui::{Button, CollapsingHeader, RichText, Ui as Panel};
use kernel::glam::{Affine3A, DVec3, Vec2, Vec3};
use kernel::sculpt::Brush;
use kernel::{Mesh, shapes};
use plan::case::{Case, Id, Object, Role, Zones};
use plan::guide::{self, Change, Patch, What};
use plan::outline::{self, Limit};
use plan::splint::fr;
use plan::{movement, occlusion, params, parts, pins};
use rayon::prelude::*;
use std::sync::Arc;

/// How a zone is chosen: brush, whole face up to its folds, or a loop drawn around it.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Pick { #[default] Brush, Facet, Lasso }

#[derive(Default)]
pub struct Ui {
    pub pick: Pick,
    /// What a click would add, shown before it.
    ghost: Vec<Arc<Mesh>>,
    /// The screw and the place on it under the mouse.
    on_screw: Option<(Id, f64)>,
    /// Where the pin being placed stands now.
    foot: DVec3,
    /// Where the mouse took a placed point.
    pub pressed: Vec2,
    /// The outline drawn on the bone, for its points, and its length.
    line: Option<(On, Arc<Mesh>, f64)>,
    /// The surface inside it and its area (mm²), or why there is none.
    within: Option<(On, Result<(Arc<Mesh>, f64), String>)>,
}
/// A surface and the points on it.
type On = (u64, Vec<DVec3>);

const GHOST: [f32; 4] = [0.35, 0.7, 1.0, 0.55];
const GOLD: [f32; 4] = params::SCREW_COLOUR;
const PIN: [f32; 4] = [0.3, 0.75, 1.0, 1.0];
fn here(app: &App) -> bool { matches!(app.active, Section::Guide | Section::Model | Section::Create) }
/// The part the tool in hand works on.
fn worked(app: &App) -> Option<Id> { if app.active == Section::Model { plan::model::pin_models(app.case()).0 } else { target(app) } }
fn target(app: &App) -> Option<Id> {
    // The free workshop never works on another object than the one it shows.
    if app.active == Section::Create { return crate::studio::chosen(app).filter(|i| guide::is_part(app.case(), app.case().get(*i).unwrap())); }
    guide::target(app.case(), app.selected) 
}

// --- In the view

/// The bone circled by points, when that is how the zone is chosen.
fn circled(app: &App) -> Option<&Object> { let c = app.case(); c.get(guide::source(c)?).filter(|_| app.active == Section::Guide && c.guide.limit == Limit::Points) }
/// The outline helps until the guide is there; its tool brings it back.
fn outline_shown(app: &App) -> bool { app.tool == Tool::Outline || matches!(app.drag, Some(Drag::Spot(Spot::Outline(_)))) || !app.case().objects.iter().any(|o| o.role == Role::Guide && o.visible) }
pub fn outlined(app: &App) -> bool { circled(app).is_some_and(|o| outline::ready(app.case(), o.id)) }
/// The first point chooses the bone; the others stay on it.
pub fn aim_bone(app: &App, p: Vec2) -> Option<Hit> {
    let c = app.case();
    let on = guide::source(c).filter(|id| !outline::points(c, *id).is_empty());
    app.pick_where(app.cam.ray(p, app.view_size()), |o| match on { Some(id) => o.id == id, None => matches!(o.role, Role::Bone | Role::Segment | Role::Teeth | Role::Scan) })
}

pub fn before_frame(app: &mut App) {
    let Some(o) = circled(app).filter(|_| outline_shown(app)) else { return };
    let (c, m) = (app.case(), o.mesh.clone());
    let placed: On = (m.uid, outline::points(c, o.id).to_vec());
    // The point under the mouse counts already.
    let next = || {
        let r = app.panes[3].rect.filter(|r| app.tool == Tool::Outline && app.drag.is_none() && r.contains(app.pointer.to_array().into()))?;
        let p = app.pointer - Vec2::new(r.min.x, r.min.y);
        if app.spot_at(p).is_some() { return None; }
        Some(outline::with(c, o.id, aim_bone(app, p)?.at))
    };
    let on = (m.uid, next().unwrap_or_else(|| placed.1.clone()));
    let u = &app.ui.more.shop;
    let line = (on.1.len() > 1 && u.line.as_ref().is_none_or(|l| l.0 != on)).then(|| {
        let l = outline::curve(&m, &on.1);
        let long = l.windows(2).map(|w| w[0].distance(w[1])).sum();
        (on.clone(), Arc::new(shapes::tube(&l, |_| params::SPLINT_TUBE_RADIUS, 8)), long)
    });
    // The surface, once the mouse has let go.
    let within = (placed.1.len() > 2 && app.drag.is_none() && u.within.as_ref().is_none_or(|l| l.0 != placed)).then(|| {
        let s = outline::inside(&m, &placed.1).map(|s| {
            // A hair off the bone, so that the two do not fight.
            let n = s.normals();
            (Arc::new(Mesh::new(s.verts.iter().zip(n.iter()).map(|(v, n)| *v + *n * 0.05).collect(), s.tris.clone())), s.area())
        });
        (placed.clone(), s)
    });
    if on.1.len() < 2 { app.ui.more.shop.line = None; }
    if placed.1.len() < 3 { app.ui.more.shop.within = None; }
    if let Some(l) = line { app.ui.more.shop.line = Some(l); app.redraw(); }
    if let Some(w) = within { app.ui.more.shop.within = Some(w); app.redraw(); }
}

fn draw_outline(app: &App, d: &mut Decor) {
    let Some(o) = circled(app).filter(|_| outline_shown(app)) else { return };
    let (c, u) = (app.case(), &app.ui.more.shop);
    if app.tool == Tool::Outline { for g in c.of_role(Role::Guide) { d.faded.insert(g.id, 0.35); } }
    let pose = Affine3A::from_mat4(o.pose.as_affine3().into());
    let mut show = |mesh: &Arc<Mesh>, color| d.meshes.push(Extra { mesh: mesh.clone(), pose, color, flat: false });
    if let Some((_, m, _)) = &u.line { show(m, params::SPLINT_TUBE_COLOUR); }
    if let Some((on, Ok((m, _)))) = &u.within && on.1 == outline::points(c, o.id) { let k = Paint::Guide.color(); show(m, [k[0], k[1], k[2], 0.55]); }
    for (i, p) in outline::points(c, o.id).iter().enumerate() { d.spot(Spot::Outline(i), o.pose.transform_point3(*p), params::SPLINT_BALL_RADIUS as f32, params::SPLINT_BALL_COLOUR, String::new(), true); }
}

pub fn outline_prompt(app: &App) -> String {
    let n = circled(app).map_or(0, |o| outline::points(app.case(), o.id).len());
    if n < 3 { "Contour : cliquez des points sur l'os, tout autour de la zone d'appui   ·   Retour : enlever le dernier   ·   Échap : arrêter".into() }
    else { "Contour : cliquez un autre point, ou la courbe pour en ajouter un entre deux ; glissez un point pour le corriger\nCliquez le premier point ou Entrée : terminer   ·   Retour : annuler le dernier geste".into() }
}

pub fn decor(app: &App, d: &mut Decor) {
    draw_outline(app, d);
    let (c, u) = (app.case(), &app.ui.more.shop);
    if let Tool::Screw(Some(a)) = app.tool { d.ball(a, 0.8, GOLD); }
    if let Tool::Irrigation(Some(a)) = app.tool { d.ball(a, 0.6, GHOST); }
    if let Tool::Bar(Some((a, _))) = app.tool { d.ball(a, 0.8, GHOST); }
    forming(app, d);
    if free(&app.tool) { for m in &u.ghost { d.show(m.clone(), GHOST, false); } }
    if !here(app) { return; }
    // Handles only when nothing else is in hand: a clean view while painting, sculpting or clicking.
    if app.tool != Tool::None && !matches!(app.tool, Tool::Screw(_)) || app.session.is_some() { return; }
    let model = app.active == Section::Model;
    let seen = |id: Id| c.get(id).is_some_and(|o| o.visible);
    for s in c.guide.sites.iter().filter(|s| seen(s.part) && s.model == model) { if let Some((p, _)) = pins::stop(c, s) { 
        // With its male, the shoulder would hide a small ball.
        let r = if s.arm.is_some() || s.male { c.guide.pins.shoulder as f32 / 2.0 + 0.3 } else { 1.0 };
        d.spot(Spot::Pin(s.n, model), p, r, PIN, String::new(), true);
    } }
    if model { return; }
    for (k, s) in c.guide.screws.iter().enumerate() {
        if c.get(s.object).is_some_and(|o| o.visible) { for (end, p) in [(false, s.a), (true, s.b)] { d.spot(Spot::Screw(k, end), p, 0.9, GOLD, String::new(), true); } }
    }
    for s in c.guide.sleeves.iter().filter(|s| seen(s.part)) { if let Some((p, u)) = guide::sleeve_now(c, s) { d.spot(Spot::Sleeve(s.n), p - u * (s.length / 2.0 + 1.5), 0.8, GHOST, String::new(), true); } }
}

/// Between two clicks: what the second one would make where the mouse is now.
fn forming(app: &App, d: &mut Decor) {
    let half = |k: &str| (!occlusion::starts(app.case(), k)).then(|| occlusion::ends(app.case()).into_iter().find(|e| e.0 == k).map(|e| e.1)).flatten();
    let a = match &app.tool { Tool::Spring(k) => { let Some(a) = half(k) else { return }; a } Tool::Screw(Some(a)) | Tool::Irrigation(Some(a)) | Tool::Bar(Some((a, _))) | Tool::Text(_, Some((a, _))) => *a, _ => return };
    let c = app.case();
    // The hole goes through the part: seen inside it.
    let part = target(app).filter(|_| matches!(app.tool, Tool::Irrigation(_)));
    if let Some(id) = part { d.faded.insert(id, 0.5); }
    let Some(r) = app.panes[3].rect.filter(|r| r.contains(app.pointer.to_array().into())) else { return };
    let p = app.pointer - Vec2::new(r.min.x, r.min.y);
    let hit = crate::tools::aim(app, p);
    // Beside the surface it still follows, paler: a click there makes nothing.
    let (b, on) = hit.as_ref().map_or_else(|| (on_plane(ray(app, p), (a, app.cam.back().as_dvec3()), a), false), |h| (h.at, true));
    let mesh = match &app.tool {
        Tool::Screw(_) => guide::screw_shape(c, a, b),
        Tool::Irrigation(_) => guide::irrigation_shape(c, a, b),
        Tool::Bar(Some(from)) => match (hit, worked(app)) { (Some(h), Some(id)) => guide::bar_shape(c, id, *from, (h.at, h.normal)), _ => (a.distance(b) >= 2.0).then(|| shapes::cone(a, b, c.guide.bar / 2.0, c.guide.bar / 2.0, 32)) },
        _ => { d.path(&[a, b], [1.0, 0.85, 0.2, 1.0], true); None }
    };
    let Some(mesh) = mesh else { return };
    let k = if matches!(app.tool, Tool::Screw(_)) { GOLD } else { PIN };
    d.show(Arc::new(mesh), [k[0], k[1], k[2], if on { 1.0 } else { 0.35 }], false);
    d.labels.push((b, comma(format!("{:.1} mm", a.distance(b))), eframe::egui::Color32::from_rgb(255, 225, 70)));
}

// --- Gestures

/// Tools that follow the mouse through the air.
pub fn free(t: &Tool) -> bool { matches!(t, Tool::Sleeve | Tool::Female(Some(_)) | Tool::Form(_)) }

pub fn aim(app: &App, p: Vec2) -> Option<Hit> {
    let ray = app.cam.ray(p, app.view_size());
    match &app.tool {
        Tool::Screw(_) => app.pick_where(ray, |o| matches!(o.role, Role::Bone | Role::Segment)),
        Tool::Rest => app.pick_where(ray, |o| o.role == Role::Bone),
        Tool::Arm(model) => { let id = arm_from(app.case(), *model)?; app.pick_where(ray, |o| o.id == id) }
        _ => { let id = worked(app)?; app.pick_where(ray, |o| o.id == id) }
    }
}
fn arm_from(c: &Case, model: bool) -> Option<Id> { if model { pins::waiting(c, true)?.cap } else { pins::cap(c) } }

pub fn ray(app: &App, p: Vec2) -> (DVec3, DVec3) { let (o, d) = app.cam.ray(p, app.view_size()); (o.as_dvec3(), d.as_dvec3()) }
/// The place in a plane under the mouse. Seen almost edge-on, where a pixel would mean centimetres: only sideways, at the depth of `from`.
fn on_plane((o, d): (DVec3, DVec3), (p, n): (DVec3, DVec3), from: DVec3) -> DVec3 {
    let k = d.dot(n);
    if k.abs() > 0.25 { return o + d * ((p - o).dot(n) / k); }
    let side = d.cross(n).normalize();
    from + side * (o - from).dot(side)
}

pub fn hover(app: &mut App, p: Vec2) {
    let r = ray(app, p);
    let c = app.case();
    let mut l = vec![];
    let mut on = None;
    let mut foot = app.ui.more.shop.foot;
    match &app.tool {
        Tool::Sleeve => if let Some((id, t)) = guide::screw_at(c, r) && let Some(s) = c.guide.screws.iter().find(|s| s.object == id) {
            on = Some((id, t));
            let (u, n) = ((s.b - s.a).normalize(), &c.guide.next_sleeve);
            let at = s.a + u * t;
            for (d, h) in [(n.tube, n.length / 2.0), (n.bore, n.length / 2.0 + params::SLEEVE_BORE_OVERSHOOT)] { if d > 0.0 { l.push(Arc::new(shapes::cone(at - u * h, at + u * h, d / 2.0, d / 2.0, 48))); } }
        },
        Tool::Female(Some(part)) => if let Some(q) = pins::slide_plane(c, *part) {
            foot = on_plane(r, q, foot);
            if let Ok(s) = pins::draft(c, *part, foot) { l = pins::ghost(c, &s).into_iter().map(Arc::new).collect(); }
        },
        Tool::Form(k) => { let (at, n) = form_at(app, p); l.push(Arc::new(plan::studio::preview(*k, at, n))); }
        _ => {}
    }
    (app.ui.more.shop.ghost, app.ui.more.shop.on_screw, app.ui.more.shop.foot) = (l, on, foot);
    app.redraw();
}

/// On the surface under the mouse, along its normal; in the air, upright at the depth one looks at.
fn form_at(app: &App, p: Vec2) -> (DVec3, DVec3) {
    if let Some(h) = app.pick(p) { return (h.at, h.normal); }
    let c = app.cam.center.as_dvec3();
    (on_plane(ray(app, p), (c, app.cam.back().as_dvec3()), c), DVec3::Z)
}

pub fn click_free(app: &mut App, p: Vec2) {
    hover(app, p);
    match app.tool.clone() {
        Tool::Sleeve => {
            let Some((screw, t)) = app.ui.more.shop.on_screw else { return app.warn("Approchez la souris d'une vis") };
            let Some(part) = target(app) else { return app.warn("Choisissez d'abord le guide") };
            app.tell("Manchon", |c| guide::add_sleeve(c, part, screw, t));
        }
        Tool::Female(Some(part)) => {
            let at = app.ui.more.shop.foot;
            app.tell("Pin femelle", |c| { let s = pins::draft(c, part, at)?; pins::add(c, s) });
            app.tool = Tool::Female(None);
        }
        Tool::Form(k) => { let (at, n) = form_at(app, p); crate::studio::placed(app, k, at, n); }
        _ => {}
    }
    app.ui.more.shop.ghost.clear();
    app.redraw();
}

pub fn click(app: &mut App, h: Hit) {
    let part = h.object;
    match app.tool.clone() {
        Tool::Screw(None) => app.tool = Tool::Screw(Some(h.at)),
        Tool::Screw(Some(a)) => if app.tell("Vis", |c| guide::add_screw(c, a, h.at)) { app.tool = Tool::Screw(None); },
        Tool::Fixation => { app.tell("Trou de fixation", |c| guide::add_fixation(c, part, h.at, h.normal)); }
        Tool::Irrigation(None) => app.tool = Tool::Irrigation(Some(h.at)),
        Tool::Irrigation(Some(a)) => if app.tell("Trou d'irrigation", |c| guide::add_irrigation(c, part, a, h.at)) { app.tool = Tool::Irrigation(None); },
        Tool::Bar(None) => app.tool = Tool::Bar(Some((h.at, h.normal))),
        Tool::Bar(Some(a)) => if app.tell("Renfort", |c| guide::add_bar(c, part, a, (h.at, h.normal))) { app.tool = Tool::Bar(None); },
        // It appears where one clicked, then follows the mouse in the plane until the next click.
        Tool::Female(None) => if pins::slide_plane(app.case(), part).is_none() { app.warn("Il faut le trait d'ostéotomie (panneau Ostéotomie)"); } else if let Some(e) = pins::draft(app.case(), part, h.at).err() { app.warn(e); } else {
            app.tool = Tool::Female(Some(part));
            if let Some(f) = pins::foot_at(app.case(), part, h.at, h.normal) && let Ok(s) = pins::draft(app.case(), part, f) { app.ui.more.shop.foot = f; app.ui.more.shop.ghost = pins::ghost(app.case(), &s).into_iter().map(Arc::new).collect(); }
        },
        Tool::Arm(model) => if let Some(n) = pins::waiting(app.case(), model).map(|s| s.n) {
            app.tell("Bras", |c| pins::set_arm(c, n, model, part, h.at, h.normal));
            if pins::waiting(app.case(), model).is_none() { app.tool = Tool::None; }
        },
        Tool::Rest => { app.tell("Appui osseux", |c| pins::set_rest(c, part, h.at)); }
        _ => {}
    }
}

/// A line drawn across the part, seen from here.
pub fn cut_along(app: &mut App, from: Vec2, to: Vec2) {
    let Some(id) = target(app) else { return app.warn("Choisissez d'abord la pièce à couper") };
    if from.distance(to) < 12.0 { return app.warn("Glissez pour tracer une ligne à travers la pièce"); }
    let (a, b, m) = (ray(app, from), ray(app, to), ray(app, (from + to) / 2.0));
    let far = (app.case().get(id).unwrap().center() - m.0).dot(m.1);
    if app.tell("Coupe plane", |c| guide::add_trim(c, id, a.0 + a.1 * (far / a.1.dot(m.1)), b.0 + b.1 * (far / b.1.dot(m.1)), m.1)) { app.tool = Tool::None; }
}

pub fn aim_spot(app: &App, s: &Spot, p: Vec2) -> Option<Hit> {
    let r = ray(app, p);
    let c = app.case();
    let air = |object: Id, at: DVec3| Hit { object, at, normal: DVec3::Z, view: r.1, tri: 0 };
    match s {
        Spot::Screw(..) => app.pick_where(app.cam.ray(p, app.view_size()), |o| matches!(o.role, Role::Bone | Role::Segment)),
        Spot::Sleeve(n) => {
            let s = c.guide.sleeves.iter().find(|s| s.n == *n)?;
            // Along the screw as it is on the part now; the ball stands off the tube's end.
            let (mid, u) = guide::sleeve_now(c, s)?;
            let t = guide::along(mid, mid + u, r).0 + s.length / 2.0 + 1.5;
            Some(air(s.part, DVec3::new((s.along + t).clamp(-60.0, 60.0), 0.0, 0.0)))
        }
        Spot::Pin(n, model) => {
            let s = c.guide.sites.iter().find(|s| s.n == *n && s.model == *model)?;
            { let q = pins::stop(c, s)?; Some(air(s.part, on_plane(r, q, q.0))) }
        }
        _ => None,
    }
}
pub fn drag(c: &mut Case, s: &Spot, h: Hit) {
    match s {
        Spot::Screw(k, end) => guide::move_screw(c, *k, *end, h.at),
        Spot::Sleeve(n) => if let Some(s) = c.guide.sleeves.iter_mut().find(|s| s.n == *n) { s.along = h.at.x; },
        Spot::Pin(n, model) => pins::slide(c, *n, *model, h.at),
        _ => {}
    }
}
pub fn spot_name(c: &Case, s: &Spot) -> Option<String> {
    Some(match s {
        Spot::Screw(k, end) => format!("{}, {}", guide::screw_name(c, c.guide.screws.get(*k)?.object), if *end { "sortie" } else { "entrée" }),
        Spot::Sleeve(n) => format!("Manchon sur {}", guide::screw_name(c, c.guide.sleeves.iter().find(|s| s.n == *n)?.screw)),
        Spot::Pin(n, model) => c.guide.sites.iter().find(|s| s.n == *n && s.model == *model)?.name(),
        _ => return None,
    })
}

pub fn back(app: &mut App) -> bool {
    app.tool = match app.tool.clone() {
        Tool::Screw(Some(_)) => Tool::Screw(None),
        Tool::Irrigation(Some(_)) => Tool::Irrigation(None),
        Tool::Bar(Some(_)) => Tool::Bar(None),
        Tool::Female(Some(_)) => Tool::Female(None),
        _ => return false,
    };
    app.ui.more.shop.ghost.clear();
    true
}

pub fn prompt(app: &App) -> Option<String> {
    let end = "   ·   Échap : terminer";
    Some(match &app.tool {
        Tool::Screw(None) => format!("Vis : cliquez l'entrée sur l'os{end}"),
        Tool::Screw(Some(_)) => "Vis : tournez la vue et cliquez la sortie, sur l'autre corticale   ·   Retour : reprendre".into(),
        Tool::Sleeve => format!("Manchon : approchez d'une vis, glissez le long de son axe, cliquez pour le fixer{end}"),
        Tool::Fixation => format!("Trous de fixation : cliquez sur le guide{end}"),
        Tool::Irrigation(None) => format!("Irrigation : cliquez où le trou commence{end}"),
        Tool::Irrigation(Some(_)) => "Irrigation : cliquez où il finit   ·   Retour : reprendre".into(),
        Tool::Trim => format!("Coupe : glissez une ligne à travers la pièce. Le plus petit côté est enlevé{end}"),
        Tool::Bar(None) => format!("Renfort : cliquez le premier point{end}"),
        Tool::Bar(Some(_)) => "Renfort : cliquez le deuxième point   ·   Retour : reprendre".into(),
        Tool::Female(None) if app.active == Section::Model => format!("Pin : cliquez sur la paroi du modèle du bas{end}"),
        Tool::Female(None) => format!("Pin femelle : cliquez sur le bord du guide{end}"),
        Tool::Female(Some(_)) => "Pin femelle : glissez dans son plan, cliquez pour la fixer   ·   Retour : reprendre".into(),
        Tool::Arm(m) => format!("Bras de {} : cliquez son départ sur {}{end}", pins::waiting(app.case(), *m)?.name(), app.case().at(arm_from(app.case(), *m))?.name),
        Tool::Rest => format!("Appui osseux : cliquez sur l'os, au-dessus du trait, sous un bras{end}"),
        _ => return None,
    })
}

/// A zone chosen by a click on a face or a loop: added, or taken away with Ctrl.
pub fn mask_face(app: &mut App, tri: u32, add: bool) {
    // The triangles were put in another order for the brushes: found again by their place.
    let Some(s) = &app.session else { return };
    let t = s.sculpt.tris[tri as usize];
    let at = t.iter().map(|i| s.sculpt.pos[*i as usize]).sum::<Vec3>() / 3.0;
    let angle = app.case().guide.sharp;
    app.change_mask(move |m, z| { let n = m.nearest(at).tri; guide::with_facet(m, z, n, angle, add) });
}
pub fn lasso(app: &mut App, loop_: &[Vec2], add: bool) {
    if loop_.len() < 3 { return; }
    let Some(o) = app.session.as_ref().and_then(|s| app.case().get(s.id)) else { return };
    let (cam, size, pose, l) = (app.cam, app.view_size(), o.pose, loop_.to_vec());
    app.change_mask(move |m, z| {
        m.bvh();
        let normals = m.normals();
        let inv = pose.inverse();
        let mut v = if z.0.len() == m.verts.len() { z.0.to_vec() } else { vec![0.0; m.verts.len()] };
        v.par_iter_mut().enumerate().for_each(|(i, v)| {
            let Some(p) = cam.project(pose.transform_point3(m.verts[i].as_dvec3()).as_vec3(), size) else { return };
            let mut inside = false;
            for k in 0..l.len() { let (a, b) = (l[k], l[(k + 1) % l.len()]); if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { inside = !inside; } }
            if !inside { return; }
            // Only what is seen: the back of the bone stays out.
            let (o, d) = cam.ray(p, size);
            let (o, d) = (inv.transform_point3(o.as_dvec3()).as_vec3(), inv.transform_vector3(d.as_dvec3()).as_vec3());
            if normals[i].dot(d) > 0.0 { return; }
            if m.hit(o, d).is_some_and(|(t, _)| t < (m.verts[i] - o).dot(d) - 0.3) { return; }
            *v = if add { 1.0 } else { 0.0 };
        });
        Zones(Arc::new(v))
    });
}

// --- Panel

pub fn fold(ui: &mut Panel, title: &str, open: bool, body: impl FnOnce(&mut Panel)) {
    eframe::egui::Frame::NONE.fill(eframe::egui::Color32::from_gray(38)).corner_radius(5.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        folding(ui, title, CollapsingHeader::new(RichText::new(title).strong()).id_salt((title, open)).default_open(open), |h, ui| h.show_unindented(ui, body));
    });
}
fn take(app: &mut App, t: Tool) {
    if matches!(t, Tool::Fixation | Tool::Irrigation(_) | Tool::Trim | Tool::Bar(_) | Tool::Sleeve) && app.active == Section::Create { let Some(id) = crate::studio::chosen(app) else { return app.warn("Choisissez d'abord un objet") }; if crate::studio::mine(app, id, false).is_none() { return; } }
    app.stop_brush(); let on = !same(&app.tool, &t); app.tool = if on { t } else { Tool::None }; app.ui.more.shop.ghost.clear(); app.redraw(); }
/// The same tool, whichever click of it one is at.
fn same(a: &Tool, b: &Tool) -> bool { if let (Tool::Form(a), Tool::Form(b)) = (a, b) { a == b } else { std::mem::discriminant(a) == std::mem::discriminant(b) } }
pub fn tool(app: &mut App, ui: &mut Panel, label: &str, tip: &str, t: Tool) { let on = same(&app.tool, &t); if ui.add(Button::new(label).selected(on)).on_hover_text(tip).clicked() { take(app, t); } }

pub fn panel(app: &mut App, ui: &mut Panel) {
    let id = target(app);
    // The list chooses the object itself: the parts, and the bones, which can only be copied or moved.
    let listed = |c: &Case, o: &Object| guide::is_part(c, o) || o.movement.is_some() || o.visible && matches!(o.role, Role::Bone | Role::Teeth | Role::Scan | Role::Segment);
    let now = app.object().filter(|o| listed(app.case(), o)).map(|o| o.id);
    if let Some(v) = choose_object(ui, app.case(), "Objet modifié", now, id, |o| listed(app.case(), o)) {
        if app.session.as_ref().is_some_and(|s| Some(s.id) != v) { app.end_sculpt(); }
        app.selected = v;
        if v.is_none_or(|v| app.case().get(v).is_some_and(|o| guide::is_part(app.case(), o))) && app.case().guide.target != v { app.now("Objet modifié", |c| { c.guide.target = v; Ok(()) }); }
        app.redraw();
    }
    let id = target(app);
    if let Some(o) = app.object() && !guide::is_part(app.case(), o) && o.role != Role::Screw {
        let (k, name) = (o.id, o.name.clone());
        help(ui, format!("{name} vient du patient : il n'est jamais modifié."));
        if ui.button("Copie modifiable").on_hover_text("L'original est caché et reste intact").clicked() && let Some(new) = app.now("Copie modifiable", |c| guide::copy(c, k)) { app.selected = Some(new); }
        crate::panels::move_it(app, ui);
        if let Some(g) = id.and_then(|i| app.case().get(i)).map(|o| o.name.clone()) { help(ui, format!("Les réglages plus bas sont ceux de « {g} ».")); }
    }
    let problem = app.case().guide.problem.clone();
    for p in problem.lines() { bad(ui, p); }
    let first = app.case().of_role(Role::Guide).next().is_none();
    fold(ui, "1. Zone sur l'os", first, |ui| zone(app, ui));
    if let Some(id) = id {
        if guide::shell(app.case(), id).is_some() { fold(ui, "2. Coque", true, |ui| shell(app, ui, id)); }
        fold(ui, "3. Bord et coupe plane", false, |ui| cuts(app, ui, id));
    }
    fold(ui, "4. Vis", false, |ui| screws(app, ui));
    let Some(id) = id else { return };
    fold(ui, "5. Manchons et trous", false, |ui| sleeves(app, ui, id));
    fold(ui, "6. Pins et chape", false, |ui| pin(app, ui, id));
    fold(ui, "7. Renforts", false, |ui| bars(app, ui, id));
    fold(ui, "8. Pinceaux", false, |ui| brushes(app, ui, id));
    fold(ui, "9. Modifier une zone", false, |ui| area(app, ui, id));
    if app.case().get(id).is_some() { boxed(ui, "10. Vérifier et exporter", |ui| crate::splints::finish(app, ui, id)); }
}

/// The three ways to choose a zone, and what changes it.
fn picking(app: &mut App, ui: &mut Panel, id: Id, what: Option<Paint>, tip: &str) {
    let on = match what { Some(p) => app.painting(id, p), None => app.brush == Some(Brush::Mask) && app.session.as_ref().is_some_and(|s| s.id == id && s.paint.is_none()) };
    ui.horizontal(|ui| for (p, name, how) in [(Pick::Brush, "Peindre", tip), (Pick::Lasso, "Lasso", "Entourez la zone : seule la surface visible est prise. Ctrl : enlever"), (Pick::Facet, "Face", "Cliquez une face : prise jusqu'à ses arêtes vives. Ctrl : enlever")] {
        let now = on && app.ui.more.shop.pick == p;
        if toggle(ui, now, name).on_hover_text(how).clicked() {
            let Some(id) = crate::studio::mine(app, id, true) else { return };
            app.ui.more.shop.pick = p;
            if now { app.stop_brush(); } else if !on { match what { Some(w) => app.paint(id, w), None => { app.selected = Some(id); app.take_brush(Brush::Mask); } } }
        }
    });
    if on && app.ui.more.shop.pick == Pick::Facet { app.number(ui, "Angle d'arête vive", deg(1.0, 90.0), |c| c.guide.sharp, |c, v| c.guide.sharp = v); }
    ui.horizontal_wrapped(|ui| for how in Change::ALL {
        if ui.small_button(how.label()).clicked() {
            let Some(id) = crate::studio::mine(app, id, true) else { return };
            if !on { match what { Some(w) => app.paint(id, w), None => { app.selected = Some(id); if app.brush != Some(Brush::Mask) { app.take_brush(Brush::Mask); } } } }
            app.change_mask(|m, z| guide::changed(m, z, *how));
        }
    });
}

/// The zone circled by points joined by a curve.
fn circling(app: &mut App, ui: &mut Panel, id: Id) {
    help(ui, "Des points tout autour de la zone, reliés par une courbe qui suit l'os. Le guide s'arrête sur la courbe.");
    if ui.add(Button::new("Tracer le contour").selected(app.tool == Tool::Outline)).on_hover_text("Les points restent déplaçables à la souris").clicked() {
        take(app, Tool::Outline);
        if app.tool == Tool::Outline && !app.case().get(id).is_some_and(|o| o.visible) { app.now("Montrer", |c| { c.get_mut(id).ok_or("objet introuvable")?.visible = true; Ok(()) }); }
    }
    let n = outline::points(app.case(), id).len();
    if n == 0 { return; }
    ui.horizontal(|ui| {
        sign(ui, if n > 2 { Some(true) } else { None });
        let long = app.ui.more.shop.line.as_ref().filter(|l| l.0.1 == outline::points(app.case(), id)).map_or(String::new(), |l| format!(", {:.0} mm", l.2));
        ui.label(format!("{n} point{}{long}", if n > 1 { "s" } else { "" }));
        if cross(ui).on_hover_text("Effacer le contour").clicked() { app.now("Effacer le contour", |c| { c.guide.outline.clear(); Ok(()) }); }
    });
    if n < 3 { return help(ui, "Il faut au moins 3 points."); }
    let within = app.ui.more.shop.within.as_ref().filter(|w| w.0.1 == outline::points(app.case(), id)).map(|w| w.1.as_ref().map(|s| s.1).map_err(|e| e.clone()));
    match within { Some(Ok(a)) => help(ui, comma(format!("Zone entourée : {:.1} cm²", a / 100.0))), Some(Err(_)) if app.tool == Tool::Outline => help(ui, "Continuez autour de la zone."),
        Some(Err(e)) => bad(ui, e), None => {} }
}

fn zone(app: &mut App, ui: &mut Panel) {
    let found = guide::source(app.case());
    app.object_of(ui, "Os", found, |o| matches!(o.role, Role::Bone | Role::Segment | Role::Teeth | Role::Scan), |c| c.guide.source, |c, v| c.guide.source = v);
    let Some(id) = found else { return help(ui, "Importez d'abord un os.") };
    let was = app.case().guide.limit;
    ui.label("Délimiter la zone");
    app.choice(ui, "Délimiter la zone", &[(Limit::Brush, "Dessin"), (Limit::Points, "Contour par points")], |c| c.guide.limit, |c, v| c.guide.limit = v);
    let points = app.case().guide.limit == Limit::Points;
    if was != app.case().guide.limit { app.stop_brush(); app.tool = Tool::None; }
    if points { circling(app, ui, id); } else { picking(app, ui, id, Some(Paint::Guide), "Glissez sur l'os. Ctrl : enlever. F : taille du pinceau"); }
    app.number(ui, "Jeu avec l'os", fine(0.0, 2.0), |c| c.guide.gap, |c, v| c.guide.gap = v);
    app.number(ui, "Épaisseur", mm(0.5, 10.0), |c| c.guide.thickness, |c, v| c.guide.thickness = v);
    let ready = if points { outline::ready(app.case(), id) } else { !guide::zone(app.case(), id).0.is_empty() || app.painting(id, Paint::Guide) };
    if ready && !points { let a = guide::area(&app.case().get(id).unwrap().mesh, &guide::zone(app.case(), id)); if a > 0.0 && !app.painting(id, Paint::Guide) { help(ui, comma(format!("Zone peinte : {:.1} cm²", a / 100.0))); } }
    if ui.add_enabled_ui(ready && app.job.is_none(), |ui| big(ui, "Créer le guide")).inner.on_hover_text("La zone devient une coque posée sur l'os. L'os n'est pas touché").clicked() { app.stop_brush(); app.tool = Tool::None; app.run("Créer le guide", Box::new(guide::extract)); }
}

fn shell(app: &mut App, ui: &mut Panel, id: Id) {
    let sculpted = guide::shell(app.case(), id).is_some_and(|s| s.sculpted);
    if sculpted {
        help(ui, "Modifié à la main : jeu et épaisseur sont figés.");
        if ui.button("Revenir à la coque").on_hover_text("Efface la sculpture. Manchons, trous et pins restent").clicked() { app.now("Revenir à la coque", |c| guide::reshape(c, id, |_| {})); }
    } else {
        let get = move |c: &Case| guide::shell(c, id).cloned().unwrap_or_default();
        app.number(ui, "Jeu avec l'os", fine(0.0, 2.0), move |c| get(c).gap, move |c, v| { let _ = guide::reshape(c, id, |s| s.gap = v); });
        app.number(ui, "Épaisseur", mm(0.5, 10.0), move |c| get(c).thickness, move |c, v| { let _ = guide::reshape(c, id, |s| s.thickness = v); });
        app.number(ui, "Lisser l'extérieur", count(0.0, 100.0), move |c| get(c).smooth as f64, move |c, v| { let _ = guide::reshape(c, id, |s| s.smooth = v as usize); });
        help(ui, "L'intrados n'est jamais lissé : il garde la forme de l'os.");
    }
    ui.collapsing("Refaire le maillage", |ui| {
        help(ui, "Si la surface se croise : tout est refait en petits triangles égaux.");
        app.number(ui, "Finesse", fine(0.1, 1.0), |c| c.guide.cell, |c, v| c.guide.cell = v);
        if ui.add_enabled(app.job.is_none(), Button::new("Refaire")).clicked() { app.run("Refaire le maillage", Box::new(move |c, p| guide::remesh(c, id, p))); }
    });
}

fn cuts(app: &mut App, ui: &mut Panel, id: Id) {
    ui.label("Bord au trait d'ostéotomie");
    let now = app.case().guide.edges.iter().find(|e| e.part == id).map(|e| e.above);
    ui.horizontal_wrapped(|ui| for (v, name) in [(None, "Aucun"), (Some(true), "Garder au-dessus"), (Some(false), "Garder en dessous")] {
        if ui.selectable_label(now == v, name).clicked() && now != v { app.now("Bord au trait", |c| guide::set_edge(c, id, v)); }
    });
    if now.is_some() { help(ui, "Suit le trait de génioplastie s'il change."); }
    ui.separator();
    trims(app, ui, id, false);
}

/// Plane cuts drawn as a line; `halves`: the other side can be kept as well.
pub fn trims(app: &mut App, ui: &mut Panel, id: Id, halves: bool) {
    tool(app, ui, "Couper par une ligne", "Placez la vue, puis glissez une ligne à travers la pièce", Tool::Trim);
    for (n, name) in app.case().guide.trims.iter().filter(|t| t.part == id).enumerate().map(|(i, t)| (t.n, format!("Coupe {}", i + 1))).collect::<Vec<_>>() {
        ui.push_id(n, |ui| {
            ui.horizontal(|ui| {
                ui.label(&name);
                if ui.small_button("Autre côté").clicked() { app.now("Autre côté", |c| { if let Some(t) = c.guide.trims.iter_mut().find(|t| t.n == n) { (t.normal, t.shift) = (-t.normal, -t.shift); } Ok(()) }); }
                if halves && ui.small_button("Garder les deux").on_hover_text("La moitié enlevée devient un objet à part").clicked() { app.now("Garder les deux moitiés", |c| plan::studio::other_half(c, id, n)); }
                if cross(ui).on_hover_text("Enlever cette coupe").clicked() { app.now("Enlever une coupe", |c| { guide::remove(c, What::Trim, n); Ok(()) }); }
            });
            app.number(ui, "Décaler", mm(-100.0, 100.0), move |c| c.guide.trims.iter().find(|t| t.n == n).map_or(0.0, |t| t.shift), move |c, v| if let Some(t) = c.guide.trims.iter_mut().find(|t| t.n == n) { t.shift = v; });
        });
    }
}

pub fn screws(app: &mut App, ui: &mut Panel) {
    tool(app, ui, "Placer des vis", "Deux clics sur l'os : l'entrée, puis la sortie. Les bouts restent déplaçables", Tool::Screw(None));
    crate::panels::see_through(app, ui);
    app.number(ui, "Diamètre", mm(0.5, 6.0), |c| c.guide.screw, |c, v| c.guide.screw = v);
    let l: Vec<(Id, String, bool)> = app.case().guide.screws.iter().filter_map(|s| { let o = app.case().get(s.object)?; Some((o.id, format!("{} : {} mm", o.name, fr(s.a.distance(s.b), 1)), o.visible)) }).collect();
    if l.is_empty() { return; }
    let any = l.iter().any(|x| x.2);
    if ui.small_button(if any { "Cacher les vis" } else { "Montrer les vis" }).clicked() { let ids: Vec<Id> = l.iter().map(|x| x.0).collect(); app.now("Montrer ou cacher", |c| { for i in ids { c.get_mut(i).unwrap().visible = !any; } Ok(()) }); }
    for (id, name, _) in l { ui.push_id(id, |ui| ui.horizontal(|ui| { ui.label(name); if cross(ui).on_hover_text("Enlever la vis et ses manchons").clicked() { app.now("Enlever une vis", |c| { c.remove(id); Ok(()) }); } })); }
}

fn sleeves(app: &mut App, ui: &mut Panel, id: Id) {
    drills(app, ui, id);
    ui.separator();
    ui.label(RichText::new("Trous").strong());
    holes(app, ui, id);
}

pub fn drills(app: &mut App, ui: &mut Panel, id: Id) {
    ui.label(RichText::new("Manchons de forage").strong());
    app.number(ui, "Ø du tube (0 : sans)", mm(0.0, 20.0), |c| c.guide.next_sleeve.tube, |c, v| c.guide.next_sleeve.tube = v);
    app.number(ui, "Ø du trou (0 : sans)", fine(0.0, 20.0), |c| c.guide.next_sleeve.bore, |c, v| c.guide.next_sleeve.bore = v);
    app.number(ui, "Longueur", mm(1.0, 30.0), |c| c.guide.next_sleeve.length, |c, v| c.guide.next_sleeve.length = v);
    if app.case().guide.screws.is_empty() { help(ui, "Placez d'abord les vis (étape 4)."); } else { tool(app, ui, "Placer des manchons", "Glissez le long d'une vis, cliquez pour fixer", Tool::Sleeve); }
    for (n, name) in app.case().guide.sleeves.iter().filter(|s| s.part == id).map(|s| (s.n, guide::screw_name(app.case(), s.screw))).collect::<Vec<_>>() {
        ui.push_id(("manchon", n), |ui| ui.collapsing(format!("Manchon sur {name}"), |ui| {
            let get = move |c: &Case| c.guide.sleeves.iter().find(|s| s.n == n).cloned().unwrap_or_default();
            fn set(c: &mut Case, n: u32, f: impl FnOnce(&mut guide::Sleeve)) { if let Some(s) = c.guide.sleeves.iter_mut().find(|s| s.n == n) { f(s); } }
            app.number(ui, "Position sur l'axe", mm(-60.0, 60.0), move |c| get(c).along, move |c, v| set(c, n, |s| s.along = v));
            app.number(ui, "Ø du tube", mm(0.0, 20.0), move |c| get(c).tube, move |c, v| set(c, n, |s| s.tube = v));
            app.number(ui, "Ø du trou", fine(0.0, 20.0), move |c| get(c).bore, move |c, v| set(c, n, |s| s.bore = v));
            app.number(ui, "Longueur", mm(1.0, 30.0), move |c| get(c).length, move |c, v| set(c, n, |s| s.length = v));
            if ui.small_button("Enlever").clicked() { app.now("Enlever un manchon", |c| { guide::remove(c, What::Sleeve, n); Ok(()) }); }
        }));
    }
}

pub fn holes(app: &mut App, ui: &mut Panel, id: Id) {
    ui.horizontal(|ui| { tool(app, ui, "Fixation (1 clic)", "Droit à travers le guide, sous le clic", Tool::Fixation); tool(app, ui, "Irrigation (2 clics)", "D'un point à l'autre, où vous voulez", Tool::Irrigation(None)); });
    app.number(ui, "Ø fixation", fine(0.5, 10.0), |c| c.guide.fixation, |c, v| c.guide.fixation = v);
    app.number(ui, "Ø irrigation", fine(0.5, 10.0), |c| c.guide.irrigation, |c, v| c.guide.irrigation = v);
    let l: Vec<(u32, String)> = app.case().guide.holes.iter().filter(|h| h.part == id).map(|h| (h.n, format!("{} Ø {}", h.kind.label(), fr(h.diameter, 2)))).collect();
    for (n, name) in l { ui.push_id(("trou", n), |ui| ui.horizontal(|ui| { ui.label(name); if cross(ui).on_hover_text("Enlever ce trou").clicked() { app.now("Enlever un trou", |c| { guide::remove(c, What::Hole, n); Ok(()) }); } })); }
}

pub fn pin_sizes(app: &mut App, ui: &mut Panel, model: bool) {
    ui.collapsing("Dimensions des pins", |ui| {
        type Row = (&'static str, Num, fn(&pins::Settings) -> f64, fn(&mut pins::Settings, f64));
        let rows: [Row; 10] = [
            ("Ø à la base", mm(1.0, 15.0), |p| p.base, |p, v| p.base = v), ("Ø au bout", mm(0.5, 15.0), |p| p.tip, |p, v| p.tip = v), ("Longueur du cône", mm(1.0, 20.0), |p| p.cone, |p, v| p.cone = v),
            ("Jeu", fine(0.0, 1.0), |p| p.clearance, |p, v| p.clearance = v), ("Vide au bout", fine(0.0, 2.0), |p| p.tip_gap, |p, v| p.tip_gap = v), ("Paroi", mm(0.5, 6.0), |p| p.wall, |p, v| p.wall = v), ("Fond", mm(0.5, 6.0), |p| p.floor, |p, v| p.floor = v),
            ("Ø de l'épaule", mm(1.0, 20.0), |p| p.shoulder, |p, v| p.shoulder = v), ("Ø du bras", mm(1.0, 12.0), |p| p.arm, |p, v| p.arm = v), ("Enfoncé dans le guide", mm(0.0, 5.0), |p| p.embed, |p, v| p.embed = v),
        ];
        for (name, n, get, set) in rows { app.number(ui, name, n, |c| get(&c.guide.pins), |c, v| set(&mut c.guide.pins, v)); }
        if model { app.number(ui, "Ø de la tige", mm(1.0, 12.0), |c| c.guide.pins.stem, |c, v| c.guide.pins.stem = v); }
    });
}
pub fn pin_list(app: &mut App, ui: &mut Panel, model: bool) {
    for (n, name, arm, rest) in app.case().guide.sites.iter().filter(|s| s.model == model).map(|s| (s.n, s.name(), s.arm.is_some(), s.rest.is_some())).collect::<Vec<_>>() {
        ui.push_id(("pin", n), |ui| ui.horizontal(|ui| {
            sign(ui, if arm { Some(true) } else { None });
            ui.label(format!("{name}{}", if arm { "" } else { " : sans bras" }));
            if rest && ui.small_button("Sans appui").on_hover_text("Enlever l'appui osseux").clicked() { app.now("Enlever l'appui", |c| { if let Some(s) = c.guide.sites.iter_mut().find(|s| s.n == n && s.model == model) { s.rest = None; } Ok(()) }); }
            if cross(ui).on_hover_text("Enlever cette pin, des deux côtés").clicked() { app.now("Enlever une pin", |c| { pins::remove(c, n, model); Ok(()) }); }
        }));
    }
}

pub fn pin(app: &mut App, ui: &mut Panel, id: Id) {
    if pins::plane(app.case()).is_none() { return help(ui, "Les pins s'arrêtent sur le trait d'ostéotomie : placez-le d'abord (panneau Ostéotomie)."); }
    let cap = pins::cap(app.case());
    if cap != Some(id) { tool(app, ui, "Pin femelle sur le guide", "Cliquez sur le bord du guide, glissez dans le plan du trait, cliquez pour fixer", Tool::Female(None)); }
    app.object_of(ui, "Chape", cap, |o| parts::can_carry(o) && matches!(o.role, Role::Splint | Role::Guide | Role::Other), |c| c.guide.pins.cap, |c, v| c.guide.pins.cap = v);
    ui.horizontal(|ui| {
        if cap.is_some() && pins::waiting(app.case(), false).is_some() { tool(app, ui, "Bras depuis la chape", "Un clic sur la chape par pin", Tool::Arm(false)); }
        if app.case().guide.sites.iter().any(|s| !s.model && s.arm.is_some()) { tool(app, ui, "Appui osseux", "Cliquez sur l'os au-dessus du trait, sous un bras", Tool::Rest); }
    });
    if cap.is_none() && !app.case().guide.sites.is_empty() { help(ui, "Faites la chape (panneau Splint et chape) pour les bras."); }
    pin_list(app, ui, false);
    if app.case().guide.sites.iter().filter(|s| !s.model && s.arm.is_some()).count() > 1 {
        app.tick(ui, "Renforts entre les bras", "Un tube droit d'un bras à l'autre", |c| c.guide.pins.braces, |c, v| c.guide.pins.braces = v);
        if app.case().guide.pins.braces {
            app.number(ui, "Position sur les bras", part(), |c| c.guide.pins.brace_at, |c, v| c.guide.pins.brace_at = v.clamp(0.05, 0.95));
            app.number(ui, "Ø du renfort", mm(0.5, 10.0), |c| c.guide.pins.brace, |c, v| c.guide.pins.brace = v);
        }
    }
    pin_sizes(app, ui, false);
}

pub fn bars(app: &mut App, ui: &mut Panel, id: Id) {
    app.number(ui, "Diamètre", mm(1.0, 20.0), |c| c.guide.bar, |c, v| c.guide.bar = v);
    tool(app, ui, "Renfort entre deux points", "Deux clics sur la pièce : un tube les relie, ses bouts fondus dans la surface", Tool::Bar(None));
    for (i, n) in app.case().guide.bars.iter().filter(|b| b.part == id).map(|b| b.n).enumerate().collect::<Vec<_>>() {
        ui.push_id(("renfort", n), |ui| {
            ui.horizontal(|ui| { ui.label(format!("Renfort {}", i + 1)); if cross(ui).on_hover_text("Enlever ce renfort").clicked() { app.now("Enlever un renfort", |c| { guide::remove(c, What::Bar, n); Ok(()) }); } });
            app.number(ui, "Ø", mm(1.0, 20.0), move |c| c.guide.bars.iter().find(|b| b.n == n).map_or(0.0, |b| b.diameter), move |c, v| if let Some(b) = c.guide.bars.iter_mut().find(|b| b.n == n) { b.diameter = v; });
        });
    }
}

pub fn brush_name(b: Brush) -> (&'static str, &'static str) {
    match b {
        Brush::Smooth => ("Lisser", "Polit la surface. Shift le prend avec n'importe quel pinceau"),
        Brush::Inflate => ("Gonfler", "Gonfle. Ctrl : dégonfle"),
        Brush::Clay => ("Ajouter", "Ajoute de la matière. Ctrl : en retire"),
        Brush::Flatten => ("Aplatir", "Ramène vers un plan. Ctrl : accentue"),
        Brush::Grab => ("Tirer", "Prend la surface sous le cercle et la tire"),
        Brush::Mask => ("Masque", "Protège une zone des autres pinceaux. Ctrl : efface"),
    }
}

pub fn brushes(app: &mut App, ui: &mut Panel, id: Id) {
    let sculpting = app.session.as_ref().is_some_and(|s| s.id == id && s.paint.is_none());
    ui.horizontal_wrapped(|ui| for b in [Brush::Smooth, Brush::Inflate, Brush::Clay, Brush::Flatten, Brush::Grab, Brush::Mask] {
        let (name, tip) = brush_name(b);
        if toggle(ui, sculpting && app.brush == Some(b), name).on_hover_text(tip).clicked() { let Some(id) = crate::studio::mine(app, id, true) else { return }; app.selected = Some(id); app.ui.more.shop.pick = Pick::Brush; if !sculpting { app.end_sculpt(); app.brush = None; } app.take_brush(b); }
    });
    if let Some(b) = app.brush.filter(|_| sculpting) {
        let (new, _) = number(ui, "Force (Shift + F)", app.strength[b as usize] as f64, part());
        if let Some(v) = new { app.strength[b as usize] = v as f32; }
        let (new, _) = number(ui, "Taille (F), en points", app.brush_radius as f64, count(3.0, 400.0));
        if let Some(v) = new { app.brush_radius = v as f32; }
    }
    ui.horizontal(|ui| {
        ui.label("Zone");
        if ui.selectable_label(!app.surface_reach, "Sphère").on_hover_text("Comme Blender : tout ce qui est dans la boule").clicked() { app.surface_reach = false; }
        if ui.selectable_label(app.surface_reach, "Surface").on_hover_text("Suit la surface, sans traverser une paroi mince").clicked() { app.surface_reach = true; }
    });
    let carried = app.case().get(id).is_some_and(|o| !parts::steps(o).is_empty());
    if carried { help(ui, "Pendant qu'on sculpte, manchons, trous et textes sont mis de côté. Ils reviennent ensuite."); }
    ui.separator();
    ui.label(RichText::new("Protection (masque)").strong());
    help(ui, "Sur un guide ou une gouttière, la face posée sur le patient est protégée d'elle-même.");
    ui.horizontal(|ui| {
        if ui.button("Protéger l'intrados").on_hover_text("Tout ce qui est à moins de 1 mm d'un os, de dents ou d'un scan").clicked() {
            let Some(id) = crate::studio::mine(app, id, true) else { return };
            app.selected = Some(id);
            if app.brush.is_none() || !sculpting { app.end_sculpt(); app.brush = None; app.take_brush(Brush::Mask); }
            match guide::intrados(app.case(), id) { Some(z) => app.change_mask(move |_, old| if old.0.len() == z.0.len() { Zones(Arc::new(old.0.iter().zip(z.0.iter()).map(|(a, b)| a.max(*b)).collect())) } else { z }), None => app.warn("Aucune surface de cette pièce n'est près d'un os, de dents ou d'un scan") }
        }
        if ui.button("Polir le reste").on_hover_text("Lisse d'un coup tout ce qui n'est pas protégé").clicked() {
            let Some(id) = crate::studio::mine(app, id, true) else { return };
            app.selected = Some(id);
            if !sculpting { app.end_sculpt(); app.brush = None; app.take_brush(Brush::Smooth); }
            app.polish();
        }
    });
    picking(app, ui, id, None, "Peindre la protection. Ctrl : enlever");
}

pub fn area(app: &mut App, ui: &mut Panel, id: Id) {
    help(ui, "Peignez une zone de la pièce (en violet), puis choisissez quoi en faire.");
    picking(app, ui, id, Some(Paint::Area), "Glissez sur la pièce. Ctrl : enlever");
    let ready = !guide::area_of(app.case(), id).0.is_empty() || app.painting(id, Paint::Area);
    ui.add_enabled_ui(ready, |ui| ui.horizontal_wrapped(|ui| for (how, tip) in [(Patch::Erase, "Enlève la zone et tend une surface lisse à la place"), (Patch::Densify, "Triangles plus fins, même forme : pour sculpter un détail"), (Patch::Smooth, "Lisse la zone seulement"), (Patch::Separate, "La zone devient un objet à part")] {
        if ui.button(how.label()).on_hover_text(tip).clicked() { app.stop_brush(); app.tell(how.label(), |c| guide::patch(c, id, how)); }
    }));
}

/// In the movement panels: the guide goes along with its segment, or comes back.
pub fn follows(app: &mut App, ui: &mut Panel, segment: Id) {
    let c = app.case();
    let guides: Vec<(Id, String, bool)> = c.of_role(Role::Guide).map(|o| (o.id, o.name.clone(), movement::guide_moved(o))).collect();
    if guides.is_empty() { return; }
    boxed(ui, "Guide", |ui| for (id, name, moved) in guides {
        ui.push_id(id, |ui| ui.horizontal(|ui| {
            if moved { if ui.button("Guide en préop").on_hover_text("Le remet sur l'os avant le mouvement").clicked() { app.now("Guide en préop", |c| { movement::guide_back(c, id); Ok(()) }); } }
            else if ui.button("Appliquer le même mouvement").on_hover_text("Le guide, ses manchons et ses pins suivent le segment").clicked() { app.now("Déplacer le guide", |c| movement::guide_follows(c, segment, id)); }
            ui.label(name);
        }));
    });
}
