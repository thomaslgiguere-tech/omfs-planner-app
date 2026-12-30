//! Two objects aligned by pairs of points, the part of one kept by a line, a part of the other replaced: the gestures
//! and the panels. Points, planes and colours are there only while their panel is open.
use crate::app::{App, Section};
use crate::decor::{Decor, Extra};
use crate::grab::Kind;
use crate::more::plan_button;
use crate::tools::{Hit, Spot, Tool};
use crate::widgets::*;
use crate::workshop::{fold, ray};
use eframe::egui::{self, Ui as Panel};
use kernel::Mesh;
use kernel::glam::{Affine3A, DAffine3, DMat3, DQuat, DVec3, Vec2, Vec3};
use plan::case::{Case, Id, Object, Role};
use plan::studio::{self, Blend};
use plan::{params, swap};
use std::sync::Arc;

type Shown = ((u64, [u64; 6]), Result<Arc<Mesh>, String>);
#[derive(Default)]
pub struct Ui {
    /// Panels open now, and as they are being drawn: align, replace.
    pub open: [bool; 2],
    pub next: [bool; 2],
    /// The line whose handles are shown; `true`: that of the part kept.
    pub line: Option<bool>,
    zones: [Option<Shown>; 2],
    /// What is left of the receiver in the result shown: (its surface, (now, expected)).
    intact: Option<(u64, Option<(usize, usize)>)>,
}

const MOVES: [f32; 4] = [1.0, 0.5, 0.1, 1.0];
const STAYS: [f32; 4] = [0.2, 0.75, 1.0, 1.0];

fn guess(app: &App) -> (Option<Id>, Option<Id>) {
    let (c, s) = (app.case(), &app.case().studio.swap);
    let on = |o: &&Object| o.visible && !o.mesh.is_empty() && !matches!(o.role, Role::Analysis | Role::Skin);
    let h = s.host.or_else(|| crate::studio::chosen(app).filter(|i| Some(*i) != s.donor));
    let d = s.donor.or_else(|| c.objects.iter().rev().filter(on).find(|o| Some(o.id) != h && studio::own(c, o)).map(|o| o.id));
    (h, d)
}
/// The two objects found become the two objects chosen, and are both in sight.
fn settle(app: &mut App) -> bool {
    let (h, d) = guess(app);
    let (Some(h), Some(d)) = (h, d) else { app.warn("Choisissez d'abord les deux objets"); return false };
    let s = &app.case().studio.swap;
    if s.host != Some(h) || s.donor != Some(d) || [h, d].iter().any(|i| app.case().get(*i).is_some_and(|o| !o.visible)) {
        return app.now("Objets à aligner", |c| {
            if let Some(r) = swap::result(c) { swap::show(c, r, false); }
            swap::set_host(c, Some(h));
            swap::set_donor(c, Some(d));
            for i in [h, d] { c.get_mut(i).unwrap().visible = true; }
            Ok(())
        }).is_some();
    }
    true
}
fn clear(app: &mut App) { app.stop_brush(); app.tool = Tool::None; app.show.handles = false; app.ui.more.swap.line = None; }

// --- The view

/// The line one can move now: which, and its plane.
pub fn held(app: &App) -> Option<(bool, DAffine3)> {
    let k = app.ui.more.swap.line.filter(|k| app.active == Section::Create && app.ui.more.swap.open[!*k as usize] && !app.show.handles && app.tool == Tool::None && app.brush.is_none())?;
    seen(app, k).then(|| Some((k, swap::plane(app.case(), k)?)))?
}
fn seen(app: &App, kept: bool) -> bool { let c = app.case(); if kept { swap::donor(c) } else { swap::host(c) }.is_some_and(|o| o.visible) }

pub fn aim(app: &App, p: Vec2) -> Option<Hit> {
    let c = app.case();
    let id = if swap::starts(c) { swap::donor(c) } else { swap::host(c) }?.id;
    app.pick_where(app.cam.ray(p, app.view_size()), |o| o.id == id)
}
pub fn aim_end(app: &App, moves: bool, p: Vec2) -> Option<Hit> {
    let id = if moves { swap::donor(app.case()) } else { swap::host(app.case()) }?.id;
    app.pick_where(app.cam.ray(p, app.view_size()), |o| o.id == id)
}
pub fn drag(c: &mut Case, i: usize, moves: bool, h: Hit) {
    let Some(q) = c.get(h.object).map(|o| o.pose.inverse().transform_point3(h.at)) else { return };
    let s = &mut c.studio.swap;
    if let Some(p) = s.pairs.get_mut(i) { if moves { p.moves = q } else { p.stays = Some(q) } }
    s.left = -1.0;
}

/// A line dragged across the object: the plane through it, straight ahead.
pub fn along(app: &mut App, kept: bool, from: Vec2, to: Vec2) {
    if from.distance(to) < 12.0 { return app.warn("Glissez pour tracer une ligne à travers l'objet"); }
    let c = app.case();
    let Some((id, name)) = if kept { swap::donor(c) } else { swap::host(c) }.map(|o| (o.id, o.name.clone())) else { return };
    // The point of the object under the line nearest its middle: that part is the one meant.
    let mid = (from + to) / 2.0;
    let hit = (0..=40).flat_map(|i| [mid.lerp(from, i as f32 / 40.0), mid.lerp(to, i as f32 / 40.0)]).find_map(|p| app.pick_where(app.cam.ray(p, app.view_size()), |o| o.id == id));
    let Some(at) = hit.map(|h| h.at) else { return app.warn(format!("La ligne doit traverser {name}")) };
    let (a, b, m) = (ray(app, from), ray(app, to), ray(app, mid));
    let far = |r: (DVec3, DVec3)| r.0 + r.1 * ((at - r.0).dot(m.1) / r.1.dot(m.1));
    let n = (far(b) - far(a)).cross(m.1);
    if app.now(if kept { "Partie à garder" } else { "Ligne d'arrêt" }, |c| swap::draw(c, kept, at, n)).is_some() { clear(app); app.ui.more.swap.line = Some(kept); }
}

pub fn before_frame(app: &mut App) {
    let u = &mut app.ui.more.swap;
    if app.active != Section::Create { u.next = [false; 2]; }
    if u.open != u.next { u.open = u.next; app.redraw(); }
    // The original gave its place to a copy: the copy is the object in hand.
    let s = &app.editor.case.studio.swap;
    if let Some(d) = s.donor.filter(|d| app.ui.more.swap.open[0] && s.copies.contains(d)) && app.selected.and_then(|i| app.editor.case.get(i)).is_some_and(|o| !o.visible) { app.selected = Some(d); }
    for k in [true, false] {
        let i = !k as usize;
        let c = &app.editor.case;
        let line = if k { &c.studio.swap.keep } else { &c.studio.swap.limit };
        let on = if k { swap::donor(c) } else { swap::host(c) };
        let (Some(l), Some(o), true) = (line, on, app.ui.more.swap.open[i]) else { if app.ui.more.swap.zones[i].take().is_some() { app.redraw(); } continue };
        // While the plane is in the hand the colour follows, unless the object is too heavy for it.
        if app.grab.is_some() && o.mesh.tris.len() > 400_000 { continue; }
        let key = (o.mesh.uid, [l.at.x, l.at.y, l.at.z, l.normal.x, l.normal.y, l.normal.z].map(f64::to_bits));
        if app.ui.more.swap.zones[i].as_ref().is_some_and(|z| z.0 == key) { continue; }
        let lift = 0.0015 * (o.mesh.max - o.mesh.min).max_element();
        let m = swap::zone(c, k).unwrap().map(|m| { let n = m.normals(); Arc::new(Mesh::new(m.verts.iter().zip(n).map(|(v, n)| *v + *n * lift).collect(), m.tris.clone())) });
        app.ui.more.swap.zones[i] = Some((key, m));
        app.redraw();
    }
}

fn affine(m: DAffine3) -> Affine3A { Affine3A::from_mat4(m.as_affine3().into()) }
pub fn decor(app: &App, d: &mut Decor) {
    // An object whose size is in the hand: shown as it would be.
    if let Some((id, m)) = sizing(app) && let Some(o) = app.case().get(id) {
        d.faded.insert(id, 0.0);
        d.meshes.push(Extra { mesh: o.mesh.0.clone(), pose: affine(m * o.pose), color: o.color, flat: false });
    }
    if app.active != Section::Create { return; }
    let c = app.case();
    let open = app.ui.more.swap.open;
    for (k, color) in [(true, params::SWAP_KEEP_COLOR), (false, params::SWAP_LIMIT_COLOR)] {
        let Some((_, Ok(m))) = app.ui.more.swap.zones[!k as usize].as_ref().filter(|_| open[!k as usize] && seen(app, k)) else { continue };
        let o = if k { swap::donor(c) } else { swap::host(c) }.unwrap();
        if d.faded.get(&o.id) == Some(&0.0) { continue; }
        d.meshes.push(Extra { mesh: m.clone(), pose: affine(o.pose), color, flat: false });
    }
    if let Some((_, p)) = held(app) {
        let o = if app.ui.more.swap.line == Some(true) { swap::donor(c) } else { swap::host(c) }.unwrap();
        let half = 0.175 * (o.mesh.max - o.mesh.min).max_element() as f64;
        let l: Vec<DVec3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().map(|(x, y)| p.transform_point3(DVec3::new(x * half, y * half, 0.0))).collect();
        d.path(&l, [1.0, 0.75, 0.2, 1.0], true);
        d.show(Arc::new(Mesh::new(l[..4].iter().map(|p| p.as_vec3()).collect(), vec![[0, 1, 2], [0, 2, 3]])), [1.0, 0.75, 0.2, 0.18], true);
    }
    // Points help while they are placed or corrected, not while something else is in hand.
    let free = app.tool == Tool::None && app.brush.is_none() && app.ui.more.swap.line.is_none();
    if open[0] && (app.tool == Tool::Match || free) {
        for (i, p) in c.studio.swap.pairs.iter().enumerate() {
            let n = format!("{}", i + 1);
            for (moves, o, q, color) in [(true, swap::donor(c), Some(p.moves), MOVES), (false, swap::host(c), p.stays, STAYS)] {
                let (Some(o), Some(q)) = (o.filter(|o| o.visible), q) else { continue };
                let r = 0.009 * (o.mesh.max - o.mesh.min).max_element();
                d.spot(Spot::Match(i, moves), o.pose.transform_point3(q), r.clamp(0.3, 3.0), color, n.clone(), true);
            }
        }
    }
}

// --- Changing the size with S, as in Blender

/// What is being resized, and how, in the patient's coordinates.
fn sizing(app: &App) -> Option<(Id, DAffine3)> {
    let g = app.grab.as_ref()?;
    let Kind::Size(axis) = g.kind else { return None };
    let crate::grab::Grabbed::Object(id) = g.what else { return None };
    Some((id, scaled(g.pivot.as_dvec3(), axis.map(|a| a.as_dvec3()), g.factor(&app.cam, app.view_size(), app.mods.ctrl) as f64)))
}
fn scaled(c: DVec3, axis: Option<DVec3>, f: f64) -> DAffine3 {
    let m = match axis { None => DMat3::from_diagonal(DVec3::splat(f)), Some(a) => DMat3::IDENTITY + DMat3::from_cols(a * a.x, a * a.y, a * a.z) * (f - 1.0) };
    DAffine3::from_mat3_translation(m, c - m * c)
}
/// The hand lets go: the surface takes its new size.
pub fn resized(app: &mut App) {
    let Some((id, m)) = sizing(app) else { return };
    app.now("Taille", |c| if c.studio.swap.donor == Some(id) { swap::shift(c, m) } else { studio::stretch(c, id, m).map(|_| ()) });
}
/// May the size of the chosen object be changed? Never what comes from the patient: a copy of it.
pub fn can_size(app: &mut App) -> bool {
    if app.active != Section::Create { app.warn("La taille se change dans « Mode création », sur une pièce ou une copie"); return false; }
    let Some(id) = app.object().filter(|o| o.visible).map(|o| o.id) else { app.warn("Choisissez d'abord un objet"); return false };
    let c = app.case();
    c.studio.swap.donor == Some(id) || crate::studio::mine(app, id, true).is_some()
}

// --- Panels

fn failed(app: &App, ui: &mut Panel, kept: bool) { if let Some((_, Err(e))) = &app.ui.more.swap.zones[!kept as usize] { bad(ui, e.clone()); } }
fn line(app: &mut App, ui: &mut Panel, kept: bool, label: &str, tip: &str) {
    ui.horizontal_wrapped(|ui| {
        if toggle(ui, app.tool == Tool::Divide(kept), label).on_hover_text(tip).clicked() {
            let on = app.tool == Tool::Divide(kept);
            if settle(app) { clear(app); if !on { app.tool = Tool::Divide(kept); } }
        }
        let s = &app.case().studio.swap;
        if if kept { &s.keep } else { &s.limit }.is_none() { return; }
        if ui.button("Autre côté").clicked() { app.now("Autre côté", |c| { swap::turn(c, kept); Ok(()) }); }
        let on = app.ui.more.swap.line == Some(kept) && !app.show.handles;
        if toggle(ui, on, "Ajuster").on_hover_text("Flèches et anneaux sur la ligne").clicked() { if settle(app) { clear(app); if !on { app.ui.more.swap.line = Some(kept); } } }
    });
    failed(app, ui, kept);
}

/// Bringing one object onto another.
pub fn align(app: &mut App, ui: &mut Panel) {
    app.ui.more.swap.next = [false; 2];
    fold(ui, "Aligner deux objets", false, |ui| {
        app.ui.more.swap.next[0] = true;
        objects(app, ui);
        let free = app.job.is_none();
        ui.horizontal_wrapped(|ui| {
        if ui.button("Inverser les rôles").on_hover_text("Celui qui bouge devient celui qui reste").clicked() { clear(app); let (h, d) = guess(app); app.now("Inverser les rôles", |c| { swap::set_host(c, None); swap::set_donor(c, h); swap::set_host(c, d); Ok(()) }); }
        if ui.add_enabled(free, plan_button("Mettre côte à côte")).on_hover_text("Pose une copie de l'objet à amener à côté de l'autre, pour placer les points à l'aise. L'original est caché et intact").clicked() && settle(app) { clear(app); if app.now("Côte à côte", swap::beside).is_some() { app.see_all(); } }
        });
        boxed(ui, "Partie à garder (facultatif)", |ui| {
            help(ui, "Pour laisser un socle de côté : tracez une ligne, seul le vert est gardé.");
            line(app, ui, true, "Tracer la ligne", "Placez la vue, puis glissez une ligne à travers l'objet à amener");
            if app.case().studio.swap.keep.is_some() && ui.add_enabled(free, plan_button("Garder la partie verte")).on_hover_text("Coupée à plat et refermée. L'objet de départ reste intact").clicked() { clear(app); app.tell("Garder une partie", swap::cut); }
        });
        boxed(ui, "Points", |ui| {
            let placing = app.tool == Tool::Match;
            if toggle(ui, placing, "Placer des paires de points").on_hover_text("Un clic sur l'objet à amener, puis un clic au même endroit sur l'autre").clicked() && (placing || settle(app)) { clear(app); if !placing { app.tool = Tool::Match; } app.redraw(); }
            let n = app.case().studio.swap.pairs.len();
            ui.horizontal_wrapped(|ui| for i in 0..n {
                ui.push_id(("paire", i), |ui| { ui.label(format!("Paire {}{}", i + 1, if app.case().studio.swap.pairs[i].stays.is_none() { " (à finir)" } else { "" })); if cross(ui).on_hover_text("Enlever cette paire").clicked() { app.now("Enlever une paire", |c| { let s = &mut c.studio.swap; if i < s.pairs.len() { s.pairs.remove(i); } s.left = -1.0; Ok(()) }); } });
            });
            app.tick(ui, "Adapter aussi la taille", "Décochez pour deux objets déjà à la bonne grandeur : il ne fera que bouger et tourner", |c| c.studio.swap.size, |c, v| c.studio.swap.size = v);
            let whole = swap::whole(app.case());
            if ui.add_enabled_ui(whole >= 3 && free, |ui| big(ui, "Aligner par points")).inner.clicked() { clear(app); app.tell("Aligner par points", swap::align); }
            let left = app.case().studio.swap.left;
            if whole < 3 { help(ui, format!("{whole} paire{} sur 3 au moins, bien écartées.", if whole > 1 { "s" } else { "" })); }
            else if left >= 0.0 { mark(ui, true, format!("Écart des points : {} mm", shown(left, 2))); }
        });
        boxed(ui, "Ajuster", |ui| {
            ui.horizontal_wrapped(|ui| {
                let id = app.case().studio.swap.donor;
                let on = app.show.handles && app.selected == id;
                if toggle(ui, on, "Déplacer à la main").on_hover_text("Flèches et anneaux. Au clavier : G déplacer, R tourner, S agrandir").clicked() && settle(app) {
                    clear(app);
                    if !on && app.now("Copie à placer", |c| swap::shift(c, DAffine3::IDENTITY)).is_some() { app.selected = app.case().studio.swap.donor; app.show.handles = true; }
                }
            });
            fold(ui, "Petits pas, selon l'écran", false, |ui| steps(app, ui));
        });
        ui.add_enabled_ui(free, |ui| {
            ui.label("Une fois en place");
            ui.horizontal_wrapped(|ui| for (t, how, tip) in [("Unir", Blend::Union, "Un seul volume avec l'objet qui ne bouge pas"), ("Soustraire", Blend::Subtract, "Enlève de l'objet qui ne bouge pas tout ce que l'autre occupe")] {
                if ui.button(t).on_hover_text(tip).clicked() && settle(app) {
                    clear(app);
                    let (h, d) = (app.case().studio.swap.host.unwrap(), app.case().studio.swap.donor.unwrap());
                    app.selected = Some(h);
                    app.run(how.label(), Box::new(move |c, p| studio::combine(c, h, &[d], how, p)));
                }
            });
            help(ui, "Ou, plus bas : « Remplacer une partie ».");
        });
    });
}

fn objects(app: &mut App, ui: &mut Panel) {
    let (h, d) = guess(app);
    let s = &app.case().studio.swap;
    let (sh, sd) = (s.host, s.donor);
    let keep = |o: &Object| !o.mesh.is_empty() && o.role != Role::Analysis && (o.visible || Some(o.id) == sh || Some(o.id) == sd);
    if let Some(v) = choose_object(ui, app.case(), "Ne bouge pas", sh, h, keep) { clear(app); app.now("Objet qui ne bouge pas", |c| { swap::set_host(c, v); Ok(()) }); }
    if let Some(v) = choose_object(ui, app.case(), "À amener", sd, d, keep) { clear(app); app.now("Objet à amener", |c| { swap::set_donor(c, v); Ok(()) }); }
}

/// Small steps in the directions of the screen.
fn steps(app: &mut App, ui: &mut Panel) {
    let (right, up, near) = { let r = app.cam.rot; ((r * Vec3::X).as_dvec3(), (r * Vec3::Y).as_dvec3(), (r * Vec3::Z).as_dvec3()) };
    let (mm, deg, k) = (params::SWAP_STEP_MM, params::SWAP_STEP_DEG.to_radians(), 1.0 + params::SWAP_STEP_SIZE / 100.0);
    let slide = |v: DVec3| DAffine3::from_translation(v * mm);
    let mut go = None;
    let mut row = |ui: &mut Panel, name: &str, a: &str, b: &str, x: Step, y: Step| ui.horizontal(|ui| {
        ui.add_sized([92.0, 20.0], egui::Label::new(name));
        for (t, s) in [(a, x), (b, y)] { if ui.add_sized([74.0, 22.0], egui::Button::new(t)).clicked() { go = Some(s); } }
    });
    let turn = |a: DVec3, s: f64| Step::About(DMat3::from_quat(DQuat::from_axis_angle(a, s * deg)));
    let size = |a: Option<DVec3>, f: f64| Step::About(scaled(DVec3::ZERO, a, f).matrix3);
    help(ui, format!("{} mm, {}°, {} % à chaque clic", shown(mm, 1), shown(params::SWAP_STEP_DEG, 0), shown(params::SWAP_STEP_SIZE, 0)));
    row(ui, "Glisser", "Gauche", "Droite", Step::By(slide(-right)), Step::By(slide(right)));
    row(ui, "", "Bas", "Haut", Step::By(slide(-up)), Step::By(slide(up)));
    row(ui, "", "Loin", "Près", Step::By(slide(-near)), Step::By(slide(near)));
    row(ui, "Tourner", "Gauche", "Droite", turn(up, -1.0), turn(up, 1.0));
    row(ui, "Basculer", "Arrière", "Avant", turn(right, -1.0), turn(right, 1.0));
    row(ui, "Rouler", "Gauche", "Droite", turn(near, 1.0), turn(near, -1.0));
    for (n, a) in [("Taille", None), ("Largeur", Some(right)), ("Hauteur", Some(up)), ("Profondeur", Some(near))] { row(ui, n, "Moins", "Plus", size(a, 1.0 / k), size(a, k)); }
    if let Some(s) = go && settle(app) {
        app.now("Petit pas", |c| {
            let o = swap::donor(c).unwrap().center();
            swap::shift(c, match s { Step::By(m) => m, Step::About(m) => DAffine3::from_mat3_translation(m, o - m * o) })
        });
    }
}
#[derive(Clone, Copy)]
enum Step { By(DAffine3), About(DMat3) }

/// A part of one object given up for the other.
pub fn replace(app: &mut App, ui: &mut Panel) {
    fold(ui, "Remplacer une partie", false, |ui| {
        app.ui.more.swap.next[1] = true;
        objects(app, ui);
        help(ui, "Placez d'abord l'objet à amener (« Aligner deux objets »). Tracez ensuite où il s'arrête : le rouge est remplacé, le reste ne change pas d'un triangle.");
        line(app, ui, false, "Tracer la ligne d'arrêt", "Placez la vue, puis glissez une ligne à travers l'objet qui ne bouge pas");
        app.number(ui, "Garder la forme d'origine", percent(), |c| c.studio.swap.shape * 100.0, |c, v| c.studio.swap.shape = v / 100.0);
        app.number(ui, "Ajuster la base au col", percent(), |c| c.studio.swap.neck * 100.0, |c, v| c.studio.swap.neck = v / 100.0);
        app.number(ui, "Transition", mm(0.5, 20.0), |c| c.studio.swap.transition, |c, v| c.studio.swap.transition = v);
        app.number(ui, "Douceur du raccord", Num { min: 0.0, max: 3.0, ..part() }, |c| c.studio.swap.softness, |c, v| c.studio.swap.softness = v);
        app.number(ui, "Finesse", fine(0.05, 0.5), |c| c.studio.swap.cell, |c, v| c.studio.swap.cell = v);
        let done = swap::result(app.case());
        let ready = swap::missing(app.case()).is_none() && !matches!(app.ui.more.swap.zones[1], Some((_, Err(_)))) && app.job.is_none();
        if ui.add_enabled_ui(ready, |ui| big(ui, if done.is_some() { "Refaire avec ces réglages" } else { "Remplacer la partie rouge" })).inner.on_hover_text("Un nouvel objet. Les deux objets de départ sont cachés, jamais modifiés").clicked() {
            clear(app);
            app.selected = None;
            app.run("Remplacer une partie", Box::new(swap::make));
        }
        let Some(id) = done else { return };
        ui.separator();
        let (Some(m), Some(o)) = (swap::made(app.case(), id).cloned(), app.case().get(id)) else { return };
        let (uid, seen) = (plan::parts::base(o).uid, o.visible);
        if app.ui.more.swap.intact.is_none_or(|i| i.0 != uid) && app.session.is_none() { app.ui.more.swap.intact = Some((uid, swap::intact(app.case(), id))); }
        if let Some((_, Some((now, kept)))) = app.ui.more.swap.intact {
            let n = crate::panels::thousands(now);
            if now == kept { good(ui, format!("Le reste est identique à l'original : {n} triangles inchangés")); } else { bad(ui, format!("{} triangles du reste ont changé depuis", crate::panels::thousands(kept.saturating_sub(now)))); }
        }
        mark(ui, m.open == 0.0, if m.open == 0.0 { "Raccord fermé".into() } else { format!("{} bords ouverts au raccord", m.open) });
        if m.open_before > 0.0 { help(ui, format!("L'original avait déjà {} bords ouverts : « Réparer », au besoin.", crate::panels::thousands(m.open_before as usize))); }
        for n in &m.notes { bad(ui, n.clone()); }
        ui.horizontal_wrapped(|ui| {
            if ui.button(if seen { "Voir les objets de départ" } else { "Voir le résultat" }).clicked() { clear(app); app.now("Comparer", |c| { swap::show(c, id, !seen); Ok(()) }); if !seen { app.selected = Some(id); } }
            if ui.button("Adoucir au pinceau").on_hover_text("Le pinceau ne touche que la nouvelle partie : le reste est protégé").clicked() {
                clear(app);
                if !seen { app.now("Comparer", |c| { swap::show(c, id, true); Ok(()) }); }
                app.selected = Some(id);
                app.take_brush(kernel::sculpt::Brush::Smooth);
            }
            if ui.button("Continuer avec un autre objet").on_hover_text("Ce résultat devient l'objet qui ne bouge pas ; ce qui est fait n'est jamais recalculé").clicked() { clear(app); if app.now("Continuer avec un autre objet", swap::next).is_some() { app.selected = Some(id); app.say("Ajoutez ou choisissez l'objet suivant à amener"); } }
        });
        help(ui, "Pour l'imprimer : « Vérifier et exporter », plus bas.");
    });
}
fn percent() -> Num { Num { unit: " %", min: 0.0, max: 100.0, digits: 0, speed: 0.5 } }

pub fn prompt(app: &App) -> String {
    let c = app.case();
    let n = c.studio.swap.pairs.len() + swap::starts(c) as usize;
    if swap::starts(c) { format!("Paire {n} : cliquez un point sur {}   ·   Retour : enlever le dernier   ·   Entrée : terminer", swap::donor(c).map_or("l'objet à amener", |o| &o.name)) }
    else { format!("Paire {n} : cliquez le même endroit sur {}   ·   Retour : reprendre", swap::host(c).map_or("l'autre objet", |o| &o.name)) }
}
