//! « Imprimer »: the plate takes the place of the patient in the view until one comes back to the plan.
use crate::app::{App, Section};
use crate::camera::Camera;
use crate::decor::{Decor, Extra};
use crate::more::{comma, plan_button};
use crate::widgets::*;
use eframe::egui::{self, Color32, Ui as Panel};
use kernel::Mesh;
use kernel::glam::{Affine3A, DAffine3, DVec2, DVec3, Quat, Vec3};
use plan::Case;
use plan::case::{Id, Object};
use plan::json::Json;
use plan::params::*;
use plan::plate::{self, Base};
use services::print::{self, Exported, Halt, Made, Profile, Supports};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::{Duration, Instant};

const SUPPORT: [f32; 4] = [0.45, 0.55, 0.75, 1.0];
const TEAL: [f32; 4] = [0.0, 0.75, 0.70, 0.45];
const RAFT: [f32; 4] = [0.35, 0.42, 0.55, 1.0];
const PLATE: [f32; 4] = [0.16, 0.16, 0.18, 1.0];
const RED: [f32; 4] = [0.95, 0.15, 0.15, 1.0];

struct Running { id: Id, key: String, halt: Halt, rx: Receiver<Result<Made, String>> }
struct Exporting { halt: Halt, rx: Receiver<Result<Exported, String>>, to: PathBuf, record: Json, started: Instant }
/// What a part occupies once turned, and where it is shown.
#[derive(Clone)]
struct Spot { id: Id, name: String, low: DVec3, high: DVec3, middle: DVec2, pose: DAffine3, key: String, outside: bool }

#[derive(Default)]
pub struct Ui {
    pub open: bool,
    /// The parts where they are on the plate: what the view shows and clicks instead of the patient.
    pub scene: Case,
    picks: BTreeSet<Id>,
    printers: Vec<Profile>,
    resins: Vec<Profile>,
    /// Supports, and what they were made for.
    made: HashMap<Id, (String, Result<Made, String>)>,
    asked: BTreeSet<Id>,
    seen: HashMap<Id, (String, Instant)>,
    running: Option<Running>,
    spots: Vec<Spot>,
    raft: Option<Arc<Mesh>>,
    raft_out: bool,
    foot: f64,
    changes: u64,
    kept: Option<(u64, u64)>,
    solid: HashMap<u64, bool>,
    plate: Option<(DVec3, Arc<Mesh>)>,
    exporting: Option<Exporting>,
    last: Option<Result<(String, Exported), String>>,
    edited: Option<Profile>,
    before: Option<(Camera, Option<Id>)>,
}

impl App {
    /// What the 3D view shows and clicks: the patient, or the plate.
    pub fn shown(&self) -> &Case { if self.ui.more.print.open { &self.ui.more.print.scene } else { self.case() } }
}

fn printer(app: &App) -> Option<&Profile> { let u = &app.ui.more.print; u.printers.iter().find(|p| p.key == app.case().plate.printer).or(u.printers.first()) }
fn resin(app: &App) -> Option<&Profile> { let u = &app.ui.more.print; u.resins.iter().find(|p| p.key == app.case().plate.resin).or(u.resins.first()) }
fn wanted(app: &App) -> Supports { let p = &app.case().plate; Supports { on: p.supports, pad: p.base == Base::Pad, lift: p.lift, density: p.density, tip: p.tip } }
fn on_raft(app: &App) -> bool { app.case().plate.supports && app.case().plate.base == Base::Raft }

impl Ui { pub fn running(&self) -> bool { self.running.is_some() || self.exporting.is_some() } }

pub fn open(app: &mut App) {
    app.stop_brush();
    app.tool = crate::tools::Tool::None;
    let u = &mut app.ui.more.print;
    (u.printers, u.resins) = (print::printers(), print::resins());
    if !u.open { u.before = Some((app.cam, app.selected)); }
    u.open = true;
    u.kept = None;
    app.selected = app.case().plate.parts.first().filter(|_| app.case().plate.parts.len() == 1).map(|p| p.object);
    app.enter(Section::Print);
    look(app);
    app.redraw();
}
/// From the front, a little above, like standing at the printer.
fn look(app: &mut App) {
    let w = printer(app).map_or(150.0, |p| p.size().x) as f32;
    let rot = Quat::from_rotation_z(18f32.to_radians()) * Quat::from_rotation_x(62f32.to_radians());
    app.go(Camera { rot, center: Vec3::new(0.0, 0.0, 10.0), dist: w * 0.95, ortho: false, auto_ortho: false });
}
pub fn close(app: &mut App) {
    let u = &mut app.ui.more.print;
    if !std::mem::take(&mut u.open) { return; }
    if let Some(r) = u.running.take() { r.halt.store(true, Relaxed); }
    if let Some((cam, sel)) = u.before.take() { app.cam = cam; app.anim = None; app.selected = sel.filter(|s| app.case().get(*s).is_some()); }
    app.redraw();
}

/// Once per frame: supports follow, heights, the raft, what leaves the plate.
pub fn before_frame(app: &mut App) {
    if let Some(e) = &app.ui.more.print.exporting {
        app.ctx.request_repaint_after(Duration::from_millis(200));
        if let Ok(r) = e.rx.try_recv() {
            let e = app.ui.more.print.exporting.take().unwrap();
            match &r {
                Ok(x) if x.problems.is_empty() => {
                    // What was printed and how, beside the file.
                    let mut j = e.record;
                    if let Json::Obj(l) = &mut j { l.extend([("couches".to_string(), Json::Num(x.layers as f64)), ("resine_ml".into(), Json::Num((x.resin * 100.0).round() / 100.0)), ("duree_s".into(), Json::Num(x.time.round()))]); }
                    let _ = std::fs::write(e.to.with_extension("json"), j.pretty());
                    app.say(format!("Exporté : {}", e.to.file_name().unwrap_or_default().to_string_lossy()));
                }
                Ok(x) => app.warn(format!("Fichier non gardé : {}", x.problems.join(" · "))),
                Err(t) => app.warn(t.clone()),
            }
            app.ui.more.print.last = Some(r.map(|x| (e.to.file_name().unwrap_or_default().to_string_lossy().into_owned(), x)));
        }
    }
    if !app.ui.more.print.open { return; }
    if let Some(r) = &app.ui.more.print.running {
        app.ctx.request_repaint_after(Duration::from_millis(100));
        if let Ok(m) = r.rx.try_recv() {
            let u = &mut app.ui.more.print;
            let r = u.running.take().unwrap();
            u.made.insert(r.id, (r.key, m));
            u.changes += 1;
        }
    }
    follow(app);
    // The next part to give to the slicer: asked for, or still for a moment.
    let free = app.grab.is_none() && !app.ctx.input(|i| i.pointer.any_down());
    let u = &app.ui.more.print;
    let p = &app.case().plate;
    if !p.supports { return; }
    let stale: Vec<Spot> = u.spots.iter().filter(|s| u.made.get(&s.id).is_none_or(|m| m.0 != s.key)).cloned().collect();
    if let Some(r) = &u.running && !u.spots.iter().any(|s| s.id == r.id && s.key == r.key) {
        // Turned again: that run is for a place it has left.
        r.halt.store(true, Relaxed);
        let id = r.id;
        app.ui.more.print.running = None;
        app.ui.more.print.asked.insert(id);
        return;
    }
    if u.running.is_some() || !free { return; }
    let ready = |s: &&Spot| u.asked.contains(&s.id) || p.live && u.seen.get(&s.id).is_some_and(|k| k.1.elapsed().as_secs_f64() > PRINT_UPDATE_DELAY);
    let Some(next) = stale.iter().find(ready).cloned() else { if p.live && !stale.is_empty() { app.ctx.request_repaint_after(Duration::from_millis(150)); } return };
    app.ui.more.print.asked.remove(&next.id);
    let (Some(part), Some(pr), Some(re)) = (given(app, &next), printer(app).cloned(), resin(app).cloned()) else { return };
    let (s, halt, (tx, rx), ctx) = (wanted(app), Halt::default(), channel(), app.ctx.clone());
    let h = halt.clone();
    std::thread::spawn(move || { let r = std::panic::catch_unwind(|| print::supports(&part, &pr, &re, &s, &h)).unwrap_or(Err("calcul interrompu".into())); let _ = tx.send(r); ctx.request_repaint(); });
    app.ui.more.print.running = Some(Running { id: next.id, key: next.key, halt, rx });
    app.redraw();
}

/// The part as the slicer wants it.
fn given(app: &App, s: &Spot) -> Option<print::Part> {
    let q = plate::piece(app.case(), s.id)?;
    let turn = DAffine3::from_mat3(s.pose.matrix3);
    Some(print::Part { mesh: Arc::new(q.mesh.moved(&turn)), blocker: q.blocker.as_ref().map(|b| Arc::new(b.moved(&turn))), at: s.pose.translation.truncate() + s.middle, bare: false })
}

/// The scene from the plan, when either changed.
fn follow(app: &mut App) {
    let key = (app.editor.version, app.ui.more.print.changes);
    if app.ui.more.print.kept == Some(key) { return; }
    let bed = printer(app).map_or(DVec3::splat(100.0), |p| p.size());
    let case = app.case();
    let (p, s) = (&case.plate, wanted(app));
    let (a, b) = (printer(app).map_or("", |p| &p.key), resin(app).map_or(String::new(), |r| format!("{} {}", r.key, r.get("layer_height"))));
    let (mut spots, mut scene) = (vec![], Case::default());
    let mut points: Vec<DVec2> = vec![];
    let made = &app.ui.more.print.made;
    // The preview is drawn by voxels: one of play.
    let (lo, hi) = (DVec3::new(-bed.x / 2.0, -bed.y / 2.0, -PRINT_PREVIEW_PIXEL), DVec3::new(bed.x / 2.0, bed.y / 2.0, bed.z));
    let mut high = 0.0f64;
    for part in &p.parts {
        let (Some(o), Some(q)) = (case.get(part.object), plate::piece(case, part.object)) else { continue };
        let (low, top) = plate::extent(&q, &part.turn);
        let turned: Vec<i64> = part.turn.matrix3.to_cols_array().iter().map(|v| (v * 1e4).round() as i64).collect();
        let key = format!("{turned:?} {} {s:?} {a} {b}", q.mesh.uid);
        let supports = made.get(&o.id).filter(|m| m.0 == key && s.on).and_then(|m| m.1.as_ref().ok());
        let height = supports.map_or(plate::waiting_height(p), |m| m.lift);
        let pose = plate::pose(part, low, height);
        let at = pose.translation;
        let middle = ((low + top) / 2.0).truncate();
        let mut boxes = vec![(at + low, at + top)];
        points.extend(plate::hull(q.mesh.verts.iter().map(|v| (at + part.turn.transform_vector3(v.as_dvec3())).truncate()).collect()));
        if let Some(m) = supports.and_then(|m| m.mesh.as_ref()) {
            let c = (at.truncate() + middle).extend(0.0);
            let (a, b) = (c + m.min.as_dvec3(), c + m.max.as_dvec3());
            boxes.push((a, b));
            points.extend([DVec2::new(a.x, a.y), DVec2::new(b.x, a.y), DVec2::new(b.x, b.y), DVec2::new(a.x, b.y)]);
        }
        let outside = boxes.iter().any(|(a, b)| a.cmplt(lo).any() || b.cmpgt(hi).any());
        high = boxes.iter().fold(high, |h, b| h.max(b.1.z));
        scene.objects.push(Object { id: o.id, name: o.name.clone(), role: o.role, mesh: q.mesh.clone(), pose, visible: true, locked: false, color: if outside { RED } else { let c = o.role.color(); [c[0], c[1], c[2], 1.0] }, ..Default::default() });
        spots.push(Spot { id: o.id, name: o.name.clone(), low, high: top, middle, pose, key, outside });
    }
    let raft = on_raft(app).then(|| plate::outline(points, p.margin)).filter(|f| f.len() > 2);
    let area = raft.as_ref().map_or(0.0, |f| (0..f.len()).map(|i| f[i].perp_dot(f[(i + 1) % f.len()])).sum::<f64>().abs() / 2.0);
    let raft = raft.and_then(|f| plate::raft(&f, p.thickness, p.lip)).map(Arc::new);
    let foot = area * p.thickness / 1000.0;
    let now = Instant::now();
    let u = &mut app.ui.more.print;
    for s in &spots { if u.seen.get(&s.id).is_none_or(|k| k.0 != s.key) { u.seen.insert(s.id, (s.key.clone(), now)); } }
    u.asked.retain(|a| spots.iter().any(|s| s.id == *a));
    u.made.retain(|a, _| spots.iter().any(|s| s.id == *a));
    u.raft_out = raft.as_ref().is_some_and(|r| r.min.as_dvec3().cmplt(lo).any() || r.max.as_dvec3().cmpgt(hi).any());
    (u.spots, u.scene, u.raft, u.foot, u.kept) = (spots, scene, raft, foot, Some(key));
    if u.plate.as_ref().is_none_or(|p| p.0 != bed) { u.plate = Some((bed, Arc::new(kernel::shapes::slab(DVec3::new(0.0, 0.0, -1.01), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(bed.x, bed.y, 2.0))))); }
    app.redraw();
}

pub fn bounds(app: &App) -> (Vec3, f32) { let b = app.ui.more.print.plate.as_ref().map_or(DVec3::splat(100.0), |p| p.0); (Vec3::new(0.0, 0.0, 15.0), (b.truncate().length() / 2.0) as f32 + 10.0) }

pub fn decor(app: &App, d: &mut Decor) {
    let u = &app.ui.more.print;
    let Some((b, m)) = &u.plate else { return };
    let mut show = |mesh: &Arc<Mesh>, pose: Affine3A, color, flat| d.meshes.push(Extra { mesh: mesh.clone(), pose, color, flat });
    show(m, Affine3A::IDENTITY, PLATE, false);
    if let Some(r) = &u.raft { show(r, Affine3A::IDENTITY, if u.raft_out { RED } else { RAFT }, false); }
    for s in &u.spots {
        if let Some(b) = plate::piece(app.case(), s.id).and_then(|q| q.blocker.clone()) { show(&b.0, Affine3A::from_mat4(s.pose.as_affine3().into()), TEAL, true); }
        if let Some((k, Ok(m))) = u.made.get(&s.id) && *k == s.key && app.case().plate.supports && let Some(m) = &m.mesh { let c = (s.pose.translation.truncate() + s.middle).as_vec2(); show(m, Affine3A::from_translation(c.extend(0.0)), if s.outside { RED } else { SUPPORT }, false); }
    }
    // What the printer can reach.
    let c = |x: f64, y: f64, z: f64| DVec3::new(x * b.x / 2.0, y * b.y / 2.0, z * b.z);
    let blue = [0.45, 0.6, 0.8, 0.6];
    for z in [0.0, 1.0] { d.path(&[c(-1.0, -1.0, z), c(1.0, -1.0, z), c(1.0, 1.0, z), c(-1.0, 1.0, z), c(-1.0, -1.0, z)], blue, false); }
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] { d.path(&[c(x, y, 0.0), c(x, y, 1.0)], blue, false); }
    d.labels.push((c(0.0, -1.0, 0.0) - DVec3::Y * 8.0, "Avant".into(), Color32::LIGHT_GRAY));
}

fn estimate(app: &App) -> Option<(usize, f64, f64, DVec3)> {
    let (u, r) = (&app.ui.more.print, resin(app)?);
    let (mut lo, mut hi, mut ml) = (DVec3::MAX, DVec3::MIN, 0.0);
    for s in &u.spots {
        let at = s.pose.translation;
        (lo, hi) = (lo.min(at + s.low), hi.max(at + s.high));
        match u.made.get(&s.id).filter(|m| m.0 == s.key && app.case().plate.supports).and_then(|m| m.1.as_ref().ok()) {
            Some(m) => { ml += m.resin; if let Some(q) = &m.mesh { let c = (at.truncate() + s.middle).extend(0.0); (lo, hi) = (lo.min(c + q.min.as_dvec3()), hi.max(c + q.max.as_dvec3())); } }
            None => ml += app.case().get(s.id).map_or(0.0, |o| o.mesh.volume().abs() / 1000.0),
        }
    }
    if u.spots.is_empty() { return None; }
    if u.raft.is_some() { ml += u.foot; }
    let n = (hi.z / r.get("layer_height").max(0.001)).ceil();
    Some((n as usize, print::print_time(n, r), ml, DVec3::new(hi.x - lo.x, hi.y - lo.y, hi.z)))
}

fn checks(app: &mut App) -> Vec<(bool, String)> {
    let ids: Vec<Id> = app.ui.more.print.spots.iter().map(|s| s.id).collect();
    for id in ids { if let Some(m) = app.case().get(id).map(|o| o.mesh.clone()) { app.ui.more.print.solid.entry(m.uid).or_insert_with(|| kernel::repair::open_edges(&m.tris).is_empty()); } }
    let u = &app.ui.more.print;
    let mut out = vec![(!u.spots.is_empty(), "Au moins une pièce sur le plateau".to_string())];
    if u.spots.is_empty() { return out; }
    let names = |f: &dyn Fn(&Spot) -> bool| u.spots.iter().filter(|s| f(s)).map(|s| s.name.clone()).collect::<Vec<_>>().join(", ");
    let mut row = |bad: String, good: &str, wrong: &str| out.push((bad.is_empty(), if bad.is_empty() { good.into() } else { format!("{wrong} : {bad}") }));
    row(names(&|s| app.case().get(s.id).is_some_and(|o| u.solid.get(&o.mesh.uid) == Some(&false))), "Pièces fermées", "Pièce ouverte");
    let mut far = names(&|s| s.outside);
    if u.raft_out { far += if far.is_empty() { "radeau" } else { ", radeau" }; }
    row(far, "Dans le volume d'impression", "Hors du volume");
    if app.case().plate.supports {
        let failed = names(&|s| u.made.get(&s.id).is_some_and(|m| m.0 == s.key && m.1.as_ref().map_or(true, |m| !m.warnings.is_empty())));
        if failed.is_empty() { row(names(&|s| u.made.get(&s.id).is_none_or(|m| m.0 != s.key)), "Supports à jour", "Supports à recalculer"); } else { row(failed, "", "Supports en erreur"); }
    }
    let missing: Vec<String> = [print::SLICER, print::UVTOOLS].iter().filter_map(|t| print::tool(t).err()).collect();
    out.push((missing.is_empty(), if missing.is_empty() { "PrusaSlicer et UVtools trouvés".into() } else { missing.join(" · ") }));
    out
}

/// Case, parts and resin: never a patient's name.
fn file_name(app: &App) -> String {
    let parts: String = app.ui.more.print.spots.iter().map(|s| print::slug(&s.name)).collect::<Vec<_>>().join("_").chars().take(60).collect();
    format!("{}_{parts}_{}.goo", app.case().plate.name.trim(), resin(app).map_or(String::new(), |r| print::slug(r.name())))
}

pub fn export(app: &mut App, to: PathBuf) -> Result<(), String> {
    follow(app);
    if app.ui.more.print.exporting.is_some() { return Err("Un export est déjà en cours".into()); }
    let red: Vec<String> = checks(app).into_iter().filter(|c| !c.0).map(|c| c.1).collect();
    if !red.is_empty() { return Err(format!("Export refusé : {}", red.join(" · "))); }
    let (pr, re, s) = (printer(app).cloned().ok_or("Aucune imprimante")?, resin(app).cloned().ok_or("Aucune résine")?, wanted(app));
    let u = &app.ui.more.print;
    let mut parts: Vec<print::Part> = u.spots.iter().filter_map(|s| given(app, s)).collect();
    if let Some(r) = &u.raft { parts.push(print::Part { mesh: r.clone(), blocker: None, at: r.center().truncate().as_dvec2(), bare: true }); }
    let p = &app.case().plate;
    let num = |v: f64| Json::Num((v * 1000.0).round() / 1000.0);
    let record = Json::obj([
        ("cas", Json::str(&p.name)), ("imprimante", Json::str(pr.name())), ("resine", re.data.clone()),
        ("supports", Json::obj([("actifs", Json::Bool(s.on)), ("densite", num(s.density)), ("pointe_mm", num(s.tip)), ("soulevement_mm", num(s.lift)), ("base", Json::str(p.base.label())), ("radeau_mm", Json::Arr([p.thickness, p.margin, p.lip].map(num).to_vec()))])),
        ("pieces", Json::Arr(u.spots.iter().map(|s| Json::obj([("nom", Json::str(&s.name)), ("position_mm", Json::Arr(s.pose.translation.to_array().map(num).to_vec())), ("rotation_deg", Json::Arr(angles(&s.pose).map(num).to_vec()))])).collect())),
    ]);
    let (halt, (tx, rx), ctx) = (Halt::default(), channel(), app.ctx.clone());
    let (h, file) = (halt.clone(), to.clone());
    std::thread::spawn(move || { let r = std::panic::catch_unwind(|| print::export(&parts, &pr, &re, &s, &file, &h)).unwrap_or(Err("calcul interrompu".into())); let _ = tx.send(r); ctx.request_repaint(); });
    app.ui.more.print.last = None;
    app.ui.more.print.exporting = Some(Exporting { halt, rx, to, record, started: Instant::now() });
    Ok(())
}

/// Blender's angles, in degrees.
fn angles(m: &DAffine3) -> [f64; 3] { let (z, y, x) = kernel::glam::DQuat::from_mat3(&m.matrix3).to_euler(kernel::glam::EulerRot::ZYX); [x, y, z].map(f64::to_degrees) }
fn turned(a: [f64; 3]) -> DAffine3 { let [x, y, z] = a.map(f64::to_radians); DAffine3::from_quat(kernel::glam::DQuat::from_euler(kernel::glam::EulerRot::ZYX, z, y, x)) }

/// Dragged or turned in the view: the height stays that of the supports.
pub fn place(app: &mut App, id: Id, to: DAffine3) { app.slide("Déplacer sur le plateau", |c| if let Ok(p) = plate::part_mut(c, id) { p.at = [to.translation.x, to.translation.y]; p.turn = DAffine3::from_quat(kernel::glam::DQuat::from_mat3(&to.matrix3).normalize()); }); }
pub fn remove(app: &mut App) { if let Some(id) = app.selected { app.now("Retirer du plateau", |c| { c.plate.parts.retain(|p| p.object != id); Ok(()) }); app.selected = None; } }

fn arrange(app: &mut App) {
    follow(app);
    let u = &app.ui.more.print;
    let boxes: HashMap<Id, (DVec2, DVec2)> = u.spots.iter().filter_map(|s| { let m = u.made.get(&s.id).filter(|m| m.0 == s.key)?.1.as_ref().ok()?.mesh.as_ref()?; Some((s.id, (s.middle + m.min.truncate().as_dvec2(), s.middle + m.max.truncate().as_dvec2()))) }).collect();
    let w = printer(app).map_or(150.0, |p| p.size().x);
    app.now("Disposer", |c| { plate::arrange(c, &boxes, w); Ok(()) });
}
pub fn prepare(app: &mut App, ids: Vec<Id>) {
    if app.now("Préparer l'impression", |c| plate::add(c, &ids)).is_none() { return; }
    open(app);
    arrange(app);
}
fn test_piece(app: &mut App) { if app.now("Ajouter la pièce test", plate::add_test).is_some() { open(app); arrange(app); } }

/// In the plan: which parts to print.
pub fn pick(app: &mut App, ui: &mut Panel) {
    let list: Vec<(Id, String, [f32; 4])> = app.case().objects.iter().filter(|o| plate::printable(o) && o.made_by != plate::TEST).map(|o| (o.id, o.name.clone(), o.color)).collect();
    if list.is_empty() { help(ui, "Rien à imprimer encore : un guide, un splint, un modèle ou une copie apparaîtra ici."); }
    else { help(ui, "Cochez les pièces. Elles sont montrées sur le plateau de l'imprimante ; le plan ne change pas."); }
    let mut chosen = vec![];
    for (id, name, c) in list {
        let mut on = app.ui.more.print.picks.contains(&id);
        ui.horizontal(|ui| { if ui.checkbox(&mut on, "").changed() { if on { app.ui.more.print.picks.insert(id); } else { app.ui.more.print.picks.remove(&id); } } dot(ui, c); ui.label(name); });
        if on { chosen.push(id); }
    }
    if ui.add_enabled_ui(!chosen.is_empty() && app.job.is_none(), |ui| big(ui, "Préparer l'impression")).inner.clicked() { prepare(app, chosen); }
    if !app.case().plate.parts.is_empty() && wide(ui, "Ouvrir le plateau").clicked() { open(app); }
    if wide(ui, "Pièce test").on_hover_text("Une seule petite impression valide le sens (coin coupé et R), l'échelle (30 × 20 mm, marches de 1 à 2,5 mm), l'alésage de la douille, le trou de vis et les supports").clicked() { test_piece(app); }
}

fn profile(ui: &mut Panel, name: &str, l: &[Profile], now: Option<&Profile>) -> Option<String> {
    let mut new = None;
    egui::ComboBox::from_id_salt(name).width(ui.available_width() - 8.0).truncate().selected_text(now.map_or("aucun profil".into(), |p| p.name().to_string())).show_ui(ui, |ui| for p in l {
        if ui.selectable_label(now.is_some_and(|n| n.key == p.key), if p.favourite() { format!("{} (favorite)", p.name()) } else { p.name().into() }).clicked() { new = Some(p.key.clone()); }
    });
    new
}
fn minutes(s: f64) -> String { let m = (s / 60.0).round() as u64; if m >= 60 { format!("{} h {:02}", m / 60, m % 60) } else { format!("{m} min") } }

/// While the plate is shown, the only panels.
pub fn panels(app: &mut App, ui: &mut Panel) {
    ui.add_space(4.0);
    if big(ui, "Retour à la planification").on_hover_text("Le plateau reste tel quel").clicked() { return close(app); }
    boxed(ui, "Plateau", |ui| {
        if let Some(k) = profile(ui, "imprimante", &app.ui.more.print.printers, printer(app)) { app.now("Choisir l'imprimante", |c| { c.plate.printer = k; Ok(()) }); }
        if let Some(p) = printer(app) { let b = p.size(); help(ui, comma(format!("{} × {} × {} mm · pixel de {:.0} µm", b.x, b.y, b.z, p.pixel() * 1000.0))); }
        let spots = app.ui.more.print.spots.clone();
        for s in &spots {
            ui.horizontal(|ui| {
                let u = &app.ui.more.print;
                let run = u.running.as_ref().is_some_and(|r| r.id == s.id);
                let m = u.made.get(&s.id).filter(|m| m.0 == s.key);
                if run { ui.spinner(); } else { sign(ui, if s.outside { Some(false) } else { match m { _ if !app.case().plate.supports => Some(true), Some((_, Ok(m))) => Some(m.warnings.is_empty()), Some(_) => Some(false), None => None } }); }
                if ui.selectable_label(app.selected == Some(s.id), &s.name).clicked() { app.selected = Some(s.id); app.redraw(); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if cross(ui).on_hover_text("Retirer du plateau").clicked() { app.selected = Some(s.id); remove(app); });
            });
            if s.outside { bad(ui, "Hors du volume d'impression"); }
        }
        if spots.is_empty() { help(ui, "Plateau vide."); }
        ui.horizontal(|ui| {
            if ui.button("Disposer").on_hover_text("Côte à côte, au centre ; les rotations ne changent pas").clicked() { arrange(app); }
            if ui.button("Pièce test").clicked() { test_piece(app); }
            if ui.button("Cadrer").clicked() { look(app); }
        });
    });
    let chosen = app.ui.more.print.spots.iter().find(|s| app.selected == Some(s.id)).cloned();
    boxed(ui, "Position et orientation", |ui| {
        let Some(s) = chosen else { help(ui, "Cliquez une pièce. G : déplacer. R : tourner. Les flèches et les anneaux font la même chose."); return };
        ui.strong(&s.name);
        help(ui, "Appui vers le haut, incliné de :");
        let mut tilt = None;
        ui.horizontal(|ui| for a in PRINT_TILTS { if ui.button(format!("{a:.0}°")).clicked() { tilt = Some((a, false, false)); } });
        ui.horizontal(|ui| {
            if ui.button("De côté 30°").clicked() { tilt = Some((30.0, true, false)); }
            if ui.button("Retourner").on_hover_text("Appui vers le bas").clicked() { tilt = Some((30.0, false, true)); }
        });
        if let Some((a, side, over)) = tilt { app.now("Incliner", |c| plate::tilt(c, s.id, a, side, over)); }
        let now = |c: &Case| c.plate.parts.iter().find(|p| p.object == s.id).cloned().unwrap_or_default();
        for (k, t) in ["Position X", "Position Y"].into_iter().enumerate() { app.number(ui, t, mm(-500.0, 500.0), |c| now(c).at[k], |c, v| if let Ok(p) = plate::part_mut(c, s.id) { p.at[k] = v; }); }
        for (k, t) in ["Rotation X", "Rotation Y", "Rotation Z"].into_iter().enumerate() { app.number(ui, t, deg(-360.0, 360.0), |c| angles(&now(c).turn)[k], |c, v| if let Ok(p) = plate::part_mut(c, s.id) { let mut a = angles(&p.turn); a[k] = v; p.turn = turned(a); }); }
        help(ui, "La hauteur se règle seule.");
    });
    boxed(ui, "Supports et base", |ui| {
        ui.horizontal(|ui| {
            app.tick(ui, "Supports", "Par PrusaSlicer. La surface d'appui n'en reçoit jamais", |c| c.plate.supports, |c, v| c.plate.supports = v);
            if app.case().plate.supports { app.tick(ui, "Automatiques", "Recalculés dès qu'une pièce a fini de bouger", |c| c.plate.live, |c, v| c.plate.live = v); }
        });
        if !app.case().plate.supports { return; }
        app.number(ui, "Densité", unit(30.0, 300.0, " %"), |c| c.plate.density, |c, v| c.plate.density = v);
        app.number(ui, "Pointe", fine(0.1, 1.5), |c| c.plate.tip, |c, v| c.plate.tip = v);
        app.number(ui, "Soulèvement", mm(1.0, 30.0), |c| c.plate.lift, |c, v| c.plate.lift = v);
        app.choice(ui, "Base", &[(Base::Raft, "Radeau"), (Base::Pad, "Socle par pièce"), (Base::Bare, "Aucune")], |c| c.plate.base, |c, v| c.plate.base = v);
        if app.case().plate.base == Base::Raft {
            app.number(ui, "Épaisseur", mm(0.3, 5.0), |c| c.plate.thickness, |c, v| c.plate.thickness = v);
            app.number(ui, "Marge", mm(0.0, 15.0), |c| c.plate.margin, |c, v| c.plate.margin = v);
            app.number(ui, "Biseau", mm(0.0, 3.0), |c| c.plate.lip, |c, v| c.plate.lip = v);
        }
        let u = &app.ui.more.print;
        let stale: Vec<Id> = u.spots.iter().filter(|s| u.made.get(&s.id).is_none_or(|m| m.0 != s.key)).map(|s| s.id).collect();
        let mut said = vec![];
        for s in &u.spots { match u.made.get(&s.id).filter(|m| m.0 == s.key) { Some((_, Err(e))) => said.push(format!("{} : {e}", s.name)), Some((_, Ok(m))) => said.extend(m.warnings.iter().map(|w| format!("{} : {w}", s.name))), None => {} } }
        for t in said { bad(ui, t); }
        if u.running.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label("Supports en calcul…"); }); }
        else if !stale.is_empty() && !app.case().plate.live { if big(ui, "Calculer les supports").clicked() { app.ui.more.print.asked.extend(stale); } }
        ui.horizontal_wrapped(|ui| for (c, t) in [(TEAL, "appui, sans support"), (SUPPORT, "supports"), (RED, "hors du volume")] { dot(ui, c); help(ui, t); });
    });
    boxed(ui, "Résine", |ui| resin_panel(app, ui));
    boxed(ui, "Vérifications et export", |ui| {
        if let Some((n, t, ml, s)) = estimate(app) {
            ui.label(comma(format!("{n} couches · {} · {ml:.1} ml", minutes(t))));
            help(ui, format!("Encombrement : {:.0} × {:.0} × {:.0} mm", s.x, s.y, s.z));
        }
        let l = checks(app);
        for (ok, t) in &l { mark(ui, *ok, t); }
        ui.horizontal(|ui| {
            ui.label("Identifiant du cas");
            let mut t = app.case().plate.name.clone();
            if ui.add(egui::TextEdit::singleline(&mut t).desired_width(120.0)).on_hover_text("Dans le nom du fichier. Jamais le nom du patient").changed() { let t: String = t.chars().filter(|c| c.is_alphanumeric() || "-_ ".contains(*c)).collect(); app.slide("Nommer l'impression", |c| c.plate.name = t); app.editor.release(); }
        });
        if let Some(e) = &app.ui.more.print.exporting {
            ui.horizontal(|ui| { ui.spinner(); ui.label(format!("Découpe et écriture du .goo… {} s", e.started.elapsed().as_secs())); });
            if ui.button("Arrêter").clicked() { e.halt.store(true, Relaxed); }
        } else if ui.add_enabled_ui(l.iter().all(|c| c.0), |ui| big(ui, "Exporter .goo")).inner.on_hover_text("Découpe à la résolution de l'imprimante, puis vérifie le fichier ; il n'est gardé que si tout est vert").clicked() {
            let n = file_name(app);
            app.choose("Enregistrer le fichier d'impression", services::system::Ask::Save(n), &[], |a, f| { let mut p = f[0].clone(); if p.extension().is_none_or(|e| e != "goo") { let mut n = p.into_os_string(); n.push(".goo"); p = n.into(); } if let Err(e) = export(a, p) { a.warn(e); } });
        }
        match &app.ui.more.print.last {
            Some(Ok((name, x))) if x.problems.is_empty() => { good(ui, format!("Vérifié : {name}")); help(ui, comma(format!("{} couches · {} · {:.1} ml", x.layers, minutes(x.time), x.resin))); }
            Some(Ok((_, x))) => { bad(ui, "Dernier export : fichier non gardé"); for p in &x.problems { help(ui, p); } }
            Some(Err(e)) => bad(ui, format!("Dernier export : {e}")),
            None => {}
        }
        for t in [print::SLICER, print::UVTOOLS] { if print::tool(t).is_err() && ui.button(format!("Où est {t} ?")).clicked() { app.choose(&format!("Programme {t}"), services::system::Ask::Files, &[], move |a, f| {
            // On a Mac, an application is a folder: its program is inside.
            let inside = f[0].join(if t == print::SLICER { "Contents/MacOS/PrusaSlicer" } else { "Contents/MacOS/UVtoolsCmd" });
            let p = if inside.is_file() { inside } else { f[0].clone() };
            if let Err(e) = services::system::remember(t, Json::str(p.to_string_lossy())) { a.warn(e); }
        }); } }
    });
    ui.add_space(20.0);
}

const FIELDS: [(&str, &str); 15] = [
    ("layer_height", "Hauteur de couche (mm)"), ("bottom_layers", "Couches de base"), ("bottom_exposure_time", "Exposition de base (s)"), ("exposure_time", "Exposition (s)"),
    ("TransitionLayerCount", "Couches de transition"), ("LightOffDelay", "Délai lumière éteinte (s)"), ("BottomWaitTimeBeforeCure", "Attente avant expo., base (s)"), ("WaitTimeBeforeCure", "Attente avant expo. (s)"),
    ("LiftHeight", "Soulèvement 1 (mm)"), ("LiftSpeed", "Vitesse 1 (mm/min)"), ("LiftHeight2", "Soulèvement 2 (mm)"), ("LiftSpeed2", "Vitesse 2 (mm/min)"),
    ("RetractSpeed", "Descente 1 (mm/min)"), ("RetractHeight2", "Descente 2 (mm)"), ("RetractSpeed2", "Vitesse descente 2 (mm/min)"),
];

fn resin_panel(app: &mut App, ui: &mut Panel) {
    if let Some(mut p) = app.ui.more.print.edited.take() {
        let mut name = p.name().to_string();
        let mut best = p.favourite();
        ui.horizontal(|ui| { ui.label("Nom"); if ui.text_edit_singleline(&mut name).changed() { p.note("name", Json::str(&name)); } });
        if ui.checkbox(&mut best, "Favorite (choisie par défaut)").changed() { p.note("favourite", Json::Bool(best)); }
        for (k, t) in FIELDS { let whole = k.ends_with("ayers") || k.ends_with("Count"); if let (Some(v), _) = number(ui, t, p.get(k), Num { unit: "", min: 0.0, max: 1000.0, digits: if whole { 0 } else { 3 }, speed: if whole { 0.05 } else { 0.01 } }) { p.set(k, if whole { v.round() } else { (v * 1000.0).round() / 1000.0 }); } }
        help(ui, "Valeurs de la fiche du fabricant ou de votre trancheur. Un autre nom crée une nouvelle résine.");
        let (mut save, mut stop) = (false, false);
        ui.horizontal(|ui| { save = ui.add(plan_button("Enregistrer la résine")).clicked(); stop = ui.button("Annuler").clicked(); });
        if save {
            match print::save_resin(&p) { Ok(k) => { app.ui.more.print.resins = print::resins(); app.now("Choisir la résine", |c| { c.plate.resin = k; Ok(()) }); app.ui.more.print.changes += 1; } Err(e) => app.warn(e) }
        } else if !stop { app.ui.more.print.edited = Some(p); }
        return;
    }
    if let Some(k) = profile(ui, "resine", &app.ui.more.print.resins, resin(app)) { app.now("Choisir la résine", |c| { c.plate.resin = k; Ok(()) }); }
    let Some(r) = resin(app).cloned() else { return bad(ui, "Aucun profil de résine") };
    let g = |k| r.get(k);
    help(ui, comma(format!("Couche {} mm · exposition {} s · base {} × {} s", g("layer_height"), g("exposure_time"), g("bottom_layers"), g("bottom_exposure_time"))));
    ui.collapsing("Détails", |ui| {
        for t in [format!("Couches de transition : {}", g("TransitionLayerCount")), format!("Soulèvement : {} + {} mm", g("LiftHeight"), g("LiftHeight2")), format!("Montée : {} puis {} mm/min", g("LiftSpeed"), g("LiftSpeed2")), format!("Descente : {} puis {} mm/min", g("RetractSpeed"), g("RetractSpeed2")), format!("Délai lumière éteinte : {} s", g("LightOffDelay")), format!("Attente avant exposition : {} s (base {} s)", g("WaitTimeBeforeCure"), g("BottomWaitTimeBeforeCure")), r.data.get("source").text().unwrap_or("").to_string()] { help(ui, comma(t)); }
    });
    if ui.button("Modifier ou nouvelle résine…").clicked() { app.ui.more.print.edited = Some(r); }
}
