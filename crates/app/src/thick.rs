//! The thickness map of a piece, under « Vérifier et exporter »: only while it is asked for, only while its panel is open.
use crate::app::App;
use crate::decor::{Decor, Extra};
use crate::widgets::*;
use eframe::egui::{Color32, Ui as Panel};
use kernel::glam::{Affine3A, Mat3, Quat, Vec2, Vec3};
use kernel::thickness::{Map, Zone};
use kernel::{Mesh, Progress};
use plan::case::Id;
use plan::params;
use plan::thickness::{self, Rule};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

/// Zones with a button; the others are only counted.
const BUTTONS: usize = 12;
const KEPT_AS: &str = "epaisseur_min";

struct Ready { map: Arc<Map>, parts: Vec<(Arc<Mesh>, [f32; 4])>, zones: Vec<Zone>, said: String }
type Key = (u64, Rule);
struct Work { key: Key, progress: Arc<Progress>, rx: Receiver<Result<Ready, String>>, since: Instant }

#[derive(Default)]
pub struct Ui {
    /// The piece looked at.
    on: Option<Id>,
    /// Its panel was drawn in this frame.
    here: bool,
    seen: bool,
    rule: Option<Rule>,
    work: Option<Work>,
    done: Option<(Key, Result<Ready, String>)>,
    /// The zone one went to.
    at: Option<usize>,
}
impl Ui {
    fn rule(&mut self) -> Rule {
        *self.rule.get_or_insert_with(|| {
            let d = Rule::default();
            Rule { min: services::system::settings().get(KEPT_AS).num().filter(|v| (0.1..=10.0).contains(v)).unwrap_or(d.min), ..d }
        })
    }
    fn stop(&mut self) { if let Some(w) = self.work.take() { w.progress.stop(); } }
    fn ready(&self) -> Option<&Ready> { self.done.as_ref()?.1.as_ref().ok() }
}

/// The piece shown in colours now: not while it is being sculpted, the colours would lie.
fn shown(app: &App) -> Option<(Id, &Ready)> {
    let u = &app.ui.more.thick;
    let id = u.on.filter(|_| u.here || u.seen)?;
    let o = app.case().get(id).filter(|o| o.visible)?;
    let r = u.ready()?;
    (u.done.as_ref()?.0.0 == o.mesh.uid && app.session.as_ref().is_none_or(|s| s.id != id)).then_some((id, r))
}
pub fn on(app: &App) -> bool { app.ui.more.thick.on.is_some() && shown(app).is_some() }

pub fn before_frame(app: &mut App) {
    let here = std::mem::take(&mut app.ui.more.thick.here);
    if here != app.ui.more.thick.seen { app.ui.more.thick.seen = here; app.redraw(); }
    let Some(id) = app.ui.more.thick.on else { return };
    let Some((mesh, color)) = app.case().get(id).map(|o| (o.mesh.0.clone(), o.color)) else { app.ui.more.thick.stop(); app.ui.more.thick.on = None; return };
    // Nothing is worked out for a panel that is closed.
    if !here { app.ui.more.thick.stop(); return; }
    let held = app.ctx.input(|i| i.pointer.any_down()) || app.session.as_ref().is_some_and(|s| s.id == id);
    let u = &mut app.ui.more.thick;
    let key = (mesh.uid, u.rule());
    if let Some(w) = &u.work {
        if let Ok(r) = w.rx.try_recv() {
            let k = u.work.take().unwrap().key;
            if k == key || !r.is_err() { u.done = Some((k, r)); u.at = None; }
            app.redraw();
        } else if w.key != key { u.stop(); }
    }
    let u = &mut app.ui.more.thick;
    if held || u.work.is_some() || u.done.as_ref().is_some_and(|d| d.0 == key) { return; }
    let (tx, rx) = channel();
    let progress = Arc::new(Progress::default());
    // Another limit on the same surface: nothing to measure again.
    let known = u.done.as_ref().filter(|d| d.0.0 == mesh.uid).and_then(|d| d.1.as_ref().ok()).map(|r| r.map.clone());
    let (p, ctx) = (progress.clone(), app.ctx.clone());
    std::thread::spawn(move || {
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let map = match known { Some(m) => m, None => Arc::new(thickness::measure(&mesh, &p)?) };
            p.check()?;
            map.mesh.bvh();
            let l = thickness::paint(&map, key.1, color);
            Ok(Ready { parts: l.parts.into_iter().map(|(m, c)| (Arc::new(m), c)).collect(), zones: l.zones, said: l.said, map })
        })).unwrap_or_else(|_| Err("Erreur inattendue dans le calcul d'épaisseur".into()));
        let _ = tx.send(out);
        ctx.request_repaint();
    });
    u.work = Some(Work { key, progress, rx, since: Instant::now() });
}

pub fn decor(app: &App, d: &mut Decor) {
    let Some((id, r)) = shown(app) else { return };
    let o = app.case().get(id).unwrap();
    let fade = d.faded.get(&id).copied().unwrap_or(1.0);
    let pose = Affine3A::from_mat4(o.pose.as_affine3().into());
    for (m, c) in &r.parts { d.meshes.push(Extra { mesh: m.clone(), pose, color: [c[0], c[1], c[2], c[3] * fade], flat: false }); }
    d.faded.insert(id, 0.0); // the coloured surface stands in for it
    let rule = app.ui.more.thick.done.as_ref().unwrap().0.1;
    let label = |w: f32| format!("{} mm", shown_mm(rule.printed(w)));
    if let Some(z) = app.ui.more.thick.at.and_then(|i| r.zones.get(i)) { d.labels.push((o.world(z.at), if z.open { label(z.least) } else { format!("{} (caché)", label(z.least)) }, Color32::from_rgb(255, 235, 120))); }
    // Under the mouse, when nothing else is being done.
    let Some(rect) = app.panes[3].rect.filter(|_| app.drag.is_none()) else { return };
    let p = app.pointer - Vec2::new(rect.min.x, rect.min.y);
    if p.cmplt(Vec2::ZERO).any() || p.cmpge(app.view_size()).any() { return; }
    let Some(h) = app.pick(p).filter(|h| h.object == id) else { return };
    let t = thickness::at(&r.map, o.pose.inverse().transform_point3(h.at).as_vec3()).map_or_else(|| "épais".to_string(), label);
    d.labels.push((h.at, t, Color32::WHITE));
}
fn shown_mm(v: f64) -> String { crate::widgets::shown(v, 2) }

/// To one of the thin places, seen from its side.
fn go(app: &mut App, i: usize) {
    let Some((id, r)) = shown(app) else { return };
    let (Some(z), Some(o)) = (r.zones.get(i), app.case().get(id)) else { return };
    let (at, back) = (o.world(z.at).as_vec3(), o.pose.transform_vector3(z.normal.as_dvec3()).as_vec3().normalize());
    let radius = ((z.area.sqrt() as f32) * 1.5).clamp(12.0, 60.0);
    let up = if back.z.abs() > 0.95 { Vec3::NEG_Y } else { Vec3::Z };
    let x = up.cross(back).normalize();
    let mut to = app.cam.framed((at, radius), app.view_size());
    to.rot = Quat::from_mat3(&Mat3::from_cols(x, back.cross(x), back)).normalize();
    let hidden = !z.open;
    app.go(to);
    app.ui.more.thick.at = Some(i);
    if hidden { app.say("Cet endroit est à l'intérieur ou derrière la pièce : « Coupe et analyses » le découvre"); }
}

pub fn panel(app: &mut App, ui: &mut Panel, id: Id) {
    let on = app.ui.more.thick.on == Some(id);
    if toggle(ui, on, "Carte d'épaisseur").on_hover_text("La pièce se colore en rouge là où elle est trop mince. Rien n'est modifié").clicked() {
        app.ui.more.thick.stop();
        app.ui.more.thick.on = (!on).then_some(id);
        app.ui.more.thick.at = None;
        app.redraw();
    }
    if app.ui.more.thick.on != Some(id) { return; }
    app.ui.more.thick.here = true;
    let before = app.ui.more.thick.rule();
    let mut r = before;
    let (min, over) = number(ui, "Épaisseur minimale", r.min, fine(0.1, 10.0));
    if let Some(v) = min { r.min = v; }
    if let (Some(v), _) = number(ui, "Échelle d'impression", r.scale * 100.0, unit(10.0, 300.0, " %")) { r.scale = v / 100.0; }
    if r != before { app.ui.more.thick.rule = Some(r); app.ctx.request_repaint(); }
    if over && let Err(e) = services::system::remember(KEPT_AS, plan::json::Json::Num(r.min)) { app.warn(format!("Réglage non gardé : {e}")); }

    let busy = app.ui.more.thick.work.as_ref().map(|w| (w.progress.get(), w.since.elapsed().as_secs_f32()));
    if let Some((k, _)) = busy.filter(|b| b.1 > 0.3) {
        ui.horizontal(|ui| {
            help(ui, format!("Mesure… {} %", (k * 100.0) as u32));
            if ui.small_button("Arrêter").clicked() { app.ui.more.thick.stop(); app.ui.more.thick.on = None; }
        });
        app.ctx.request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let uid = app.case().get(id).map(|o| o.mesh.uid);
    let u = &app.ui.more.thick;
    match &u.done {
        Some((k, Err(e))) if Some(k.0) == uid => { let e = e.clone(); bad(ui, e); return; }
        Some((k, Ok(_))) if Some(k.0) == uid => {}
        _ => { if app.session.is_some() { help(ui, "La carte revient quand le pinceau est posé."); } return; }
    }
    let ready = u.ready().unwrap();
    let (said, l, at) = (ready.said.clone(), ready.zones.iter().map(|z| r.printed(z.least)).collect::<Vec<_>>(), u.at);
    mark(ui, l.is_empty(), said);
    ui.horizontal(|ui| {
        dot(ui, params::THICK_RED); help(ui, format!("moins de {} mm", shown_mm(r.min)));
        dot(ui, [0.95, 0.85, 0.25, 1.0]); help(ui, format!("jusqu'à {} mm", shown_mm(2.0 * r.min)));
    });
    if !l.is_empty() {
        ui.horizontal_wrapped(|ui| for (i, w) in l.iter().take(BUTTONS).enumerate() {
            if toggle(ui, at == Some(i), format!("{} mm", shown_mm(*w))).on_hover_text("Aller à cet endroit").clicked() { go(app, i); }
        });
        if l.len() > BUTTONS { help(ui, format!("Les {BUTTONS} plus minces ; {} autres en rouge.", l.len() - BUTTONS)); }
    }
    help(ui, "Une arête vive n'est pas comptée comme mince ; un bord en lame l'est.");
}
