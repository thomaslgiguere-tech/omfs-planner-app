//! Seating of the occlusion: its panel, its clicks and what it draws over the arches.
use plan::params::CMD;
use crate::app::{App, Section};
use crate::decor::{Decor, Extra, rgba};
use crate::gpu::Line;
use crate::more::comma;
use crate::tools::{Spot, Tool};
use crate::widgets::*;
use eframe::egui::{Button, Color32, RichText, Ui as Panel};
use kernel::Mesh;
use kernel::glam::{Affine3A, DAffine3, DVec3, Vec2, Vec3};
use plan::case::{Case, Id, Role};
use plan::occlusion::{self, NAMED, Overlap};
use plan::segments::{self, Sorter};
use plan::{params, registration, seating};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Banded = Vec<(Id, Vec<(Arc<Mesh>, [f32; 4])>)>;

pub struct Ui {
    pub map: bool,
    pub ghost: bool,
    pub springs: bool,
    /// The upper arch has its handles, locked or not.
    pub adjust: bool,
    pub see_through: bool,
    overlap: Option<(Vec<u64>, Overlap, Option<Banded>)>,
    /// The chosen cuts' segments, tinted.
    tinted: Option<(usize, Vec<f64>, Vec<Arc<Mesh>>)>,
    hover: Option<usize>,
    path: Arc<Mutex<Vec<DAffine3>>>,
    play: Option<(Vec<DAffine3>, Instant)>,
}
impl Default for Ui { fn default() -> Self { Self { map: false, ghost: false, springs: true, adjust: false, see_through: false, overlap: None, tinted: None, hover: None, path: Default::default(), play: None } } }

pub fn pose(m: &DAffine3) -> Affine3A { Affine3A::from_mat4(m.as_affine3().into()) }

/// What the overlap depends on: nothing else recomputes it.
fn state(c: &Case) -> Vec<u64> {
    let o = &c.occlusion;
    let mut k = vec![o.split() as u64];
    for x in [o.upper, o.lower].into_iter().flatten().chain(o.segments.iter().map(|s| s.id)).filter_map(|i| c.get(i)) { k.extend([x.mesh.uid, x.visible as u64]); k.extend(x.pose.to_cols_array().map(f64::to_bits)); }
    for s in &o.springs { k.extend(s.upper.to_array().map(f64::to_bits)); if let Some(l) = s.lower { k.extend(l.to_array().map(f64::to_bits)); } }
    k
}

fn banded(c: &Case, o: &Overlap) -> Banded {
    o.maps.iter().filter_map(|(id, d)| {
        let m = &c.get(*id)?.mesh;
        let of: Vec<u8> = m.tris.iter().map(|t| t.iter().map(|v| occlusion::band(d[*v as usize])).min().unwrap() as u8).collect();
        Some((*id, (0..7).map(|k| (Arc::new(m.part(|t| of[t as usize] == k as u8).0), occlusion::MAP_COLOURS[k])).filter(|x| !x.0.is_empty()).collect()))
    }).collect()
}

impl App {
    /// Overlap of the arches where they are now. Not while something is being dragged: the last one stays.
    fn overlap(&mut self) {
        if self.active != Section::Occlusion || self.job.is_some() || occlusion::arches(self.case()).is_none() { return; }
        let still = self.grab.is_none() && self.drag.is_none() && self.ui.more.bite.play.is_none();
        let key = state(self.case());
        let old = self.ui.more.bite.overlap.take();
        let fresh = old.as_ref().is_some_and(|o| o.0 == key);
        let mut now = if fresh || (!still && old.is_some()) { old } else if still { occlusion::overlap(self.case()).map(|o| (key, o, None)) } else { None };
        if let Some(n) = &mut now && self.ui.more.bite.map && n.2.is_none() { n.2 = Some(banded(self.case(), &n.1)); self.panes[3].dirty = true; self.ctx.request_repaint(); }
        self.ui.more.bite.overlap = now;
        if !fresh { self.redraw(); }
    }

    pub fn seat(&mut self, from_here: bool) {
        let path = self.ui.more.bite.path.clone();
        self.tool = Tool::None;
        self.run("Asseoir l'occlusion", Box::new(move |c, p| { let mut l = vec![]; let said = occlusion::seat(c, from_here, &mut l, p)?; *path.lock().unwrap() = l; Ok(said) }));
    }

    /// The movement just calculated, played once.
    fn playback(&mut self) {
        let u = &mut self.ui.more.bite;
        let path = std::mem::take(&mut *u.path.lock().unwrap());
        if self.job.is_none() && path.len() > 1 { u.play = Some((seating::frames(&path, true), Instant::now())); } else if !path.is_empty() { *u.path.lock().unwrap() = path; }
        if u.play.as_ref().is_some_and(|p| playing(p).is_none()) { u.play = None; self.redraw(); }
        if self.ui.more.bite.play.is_some() { self.redraw(); }
    }
}

/// The pose shown now: 60 a second, never more than two seconds and a half.
fn playing((frames, at): &(Vec<DAffine3>, Instant)) -> Option<DAffine3> {
    let speed = (frames.len() as f64 / 2.5).max(params::OCC_PLAYBACK_FPS as f64);
    frames.get((at.elapsed().as_secs_f64() * speed) as usize).copied()
}

// --- In the view

/// A spring between two points: eight coils facing the eye.
fn coil(d: &mut Decor, a: DVec3, b: DVec3, eye: DVec3, c: [f32; 4]) {
    let side = (b - a).cross(eye).normalize_or_zero() * 0.8;
    let mut p = vec![a];
    for i in 1..16 { p.push(a.lerp(b, i as f64 / 16.0) + side * [0.0, 1.0, 0.0, -1.0][i % 4]); }
    p.push(b);
    d.path(&p, c, true);
}

pub fn lines(d: &mut Decor, l: &[[Vec3; 2]], m: &DAffine3, color: [f32; 4], dashed: Option<Vec3>) {
    let m = pose(m);
    for [a, b] in l {
        if let Some(c) = dashed && (((*a + *b) / 2.0).distance(c) as f64 / params::SEG_DASH) as i64 % 2 == 1 { continue; }
        d.lines.push(Line { a: m.transform_point3(*a), b: m.transform_point3(*b), color: rgba(color) });
    }
}

pub fn decor(app: &App, d: &mut Decor) {
    if app.active != Section::Occlusion { return; }
    let (case, u) = (app.case(), &app.ui.more.bite);
    let o = &case.occlusion;
    let Some((up, low)) = occlusion::arches(case) else { return };
    let cutting = app.tool == Tool::Cuts;
    let shown = u.play.as_ref().and_then(playing);
    if let Some(p) = shown { d.poses.insert(up.id, p); }
    let at = shown.unwrap_or(up.pose);
    let map = u.map && !cutting && shown.is_none();
    if (u.see_through || cutting) && !map { d.faded.insert(low.id, params::SEG_LOWER_ALPHA as f32); }
    // Placing a spring: the arch to click is opaque, the other one lets it be seen.
    if let Tool::Spring(k) = &app.tool { d.faded.insert(if occlusion::starts(case, k) { low.id } else { up.id }, params::SEG_LOWER_ALPHA as f32); }
    if map && let Some((_, _, Some(l))) = &u.overlap {
        for (id, bands) in l {
            let Some(x) = case.get(*id).filter(|x| x.visible) else { continue };
            for (m, c) in bands { d.meshes.push(Extra { mesh: m.clone(), pose: pose(&x.pose), color: *c, flat: false }); }
            d.faded.insert(*id, 0.0);
        }
    }
    if u.ghost && let Some(s) = o.start { d.meshes.push(Extra { mesh: up.mesh.0.clone(), pose: pose(&s), color: params::INTERMEDIATE_GHOST_COLOUR, flat: false }); }
    // Springs and the anterior limit, while the arch is in one piece.
    if u.springs && !map && !o.split() && !cutting {
        let eye = app.cam.back().as_dvec3();
        for (i, s) in o.springs.iter().enumerate() {
            let a = at.transform_point3(s.upper);
            d.spot(Spot::Spring(i, true), a, 0.6, [1.0, 0.45, 0.1, 1.0], String::new(), true);
            let Some(b) = s.lower.map(|q| low.pose.transform_point3(q)) else { continue };
            let l = a.distance(b);
            coil(d, a, b, eye, if l < 2.0 * params::OCC_CONTACT { [0.3, 0.9, 0.35, 1.0] } else if l < 2.0 { [1.0, 0.9, 0.2, 1.0] } else { [1.0, 0.55, 0.1, 1.0] });
            d.spot(Spot::Spring(i, false), b, 0.6, [0.2, 0.75, 1.0, 1.0], if l > 1.0 { short(&s.key).into() } else { String::new() }, true);
        }
        for ((x, p), z) in [(up, at), (low, low.pose)].into_iter().zip(occlusion::zones(case)) {
            if let Some((c, n)) = z { let l = x.mesh.section(n.as_vec3(), n.dot(c) as f32); lines(d, &l, &p, [0.95, 0.35, 0.9, 1.0], None); }
        }
    }
    // The cuts between the teeth, and the segments they would make.
    if !o.split() && (cutting || !o.cuts.is_empty()) && !map && let Some(s) = segments::ready(case) {
        let m = segments::motion(case);
        if let Some((_, k, l)) = &u.tinted && *k == o.cuts && l.len() > 1 {
            for (i, x) in l.iter().enumerate() {
                let c = params::SEG_COLOURS[i % params::SEG_COLOURS.len()];
                d.meshes.push(Extra { mesh: x.clone(), pose: pose(&m), color: [0, 1, 2].map(|k| up.color[k] * 0.55 + c[k] * 0.45).into_iter().chain([1.0]).collect::<Vec<_>>().try_into().unwrap(), flat: false });
                if !x.is_empty() { d.labels.push((m.transform_point3(x.center().as_dvec3()), format!("{}", i + 1), Color32::WHITE)); }
            }
            d.faded.insert(up.id, 0.0);
        }
        lines(d, &s.midline, &m, params::SEG_MIDLINE_COLOUR, None);
        for (i, (c, l)) in s.cuts.iter().zip(&s.lines).enumerate() {
            let chosen = o.cuts.iter().any(|x| (x - c.s).abs() < 1e-3);
            if chosen { lines(d, l, &m, params::SEG_CHOSEN_COLOUR, None) } else if cutting { let on = u.hover == Some(i); lines(d, l, &m, if on { params::SEG_HOVER_COLOUR } else { params::SEG_CANDIDATE_COLOUR }, (!on).then_some(c.point.as_vec3())) }
            if chosen && cutting && let Some(g) = c.root_gap { d.labels.push((m.transform_point3(c.point), comma(format!("{g:.1} mm entre les racines")), Color32::from_rgb(255, 210, 160))); }
        }
    }
    if o.split() { for (i, s) in o.segments.iter().enumerate() { if let Some(x) = case.get(s.id).filter(|x| x.visible) { d.labels.push((x.center(), format!("{}", i + 1), Color32::WHITE)); } } }
}
fn short(key: &str) -> &str { match key { "CR" => "Canine D", "CL" => "Canine G", "ML" => "Midline", "R6" => "16 – 46", "L6" => "26 – 36", k => k } }

/// The cut line under the mouse.
fn cut_at(app: &App, p: Vec2) -> Option<usize> {
    let s = segments::ready(app.case())?;
    let (m, size) = (pose(&segments::motion(app.case())), app.view_size());
    s.lines.iter().enumerate().filter_map(|(i, l)| {
        let d = l.iter().filter_map(|e| app.cam.project(m.transform_point3((e[0] + e[1]) / 2.0), size)).map(|q| q.distance(p)).fold(f32::MAX, f32::min);
        (d < params::SEG_HOVER_PX as f32).then_some((d, i))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}
pub fn hover(app: &mut App, p: Vec2) { let h = cut_at(app, p); if app.ui.more.bite.hover != h { app.ui.more.bite.hover = h; app.redraw(); } }
pub fn click_cut(app: &mut App, p: Vec2) {
    let Some(at) = cut_at(app, p).and_then(|i| Some(segments::ready(app.case())?.cuts[i].s)) else { return };
    app.now("Trait entre deux dents", |c| segments::toggle(c, at));
}

/// Before each frame: what the view will need.
pub fn before_frame(app: &mut App) {
    app.playback();
    app.overlap();
    if app.active == Section::Occlusion && !app.case().occlusion.split() && let Some(s) = segments::ready(app.case()) {
        let (k, cuts) = (Arc::as_ptr(&s) as usize, app.case().occlusion.cuts.clone());
        if app.ui.more.bite.tinted.as_ref().is_none_or(|t| t.0 != k || t.1 != cuts) {
            let l = if cuts.is_empty() { vec![] } else { Sorter::new(&s, &cuts).split(&s.mesh).into_iter().map(Arc::new).collect() };
            app.ui.more.bite.tinted = Some((k, cuts, l));
            app.redraw();
        }
    }
}

// --- The panel

pub fn panel(app: &mut App, ui: &mut Panel) {
    let free = app.job.is_none();
    boxed(ui, "Empreintes optiques", |ui| {
        if app.case().of_role(Role::Scan).next().is_none() { bad(ui, "Aucune empreinte : importez les STL, ou donnez-leur le rôle « Empreinte »"); }
        for upper in [true, false] {
            app.object_of(ui, if upper { "Haut" } else { "Bas" }, None, |o| o.role == Role::Scan && o.made_by != segments::MAKER, |c| if upper { c.occlusion.upper } else { c.occlusion.lower }, |c, v| occlusion::set_arch(c, upper, v));
        }
        if occlusion::arches(app.case()).is_none() { return; }
        if ui.add_enabled(free && !app.case().occlusion.split(), Button::new("Isoler et nettoyer les arcades")).on_hover_text("Les deux empreintes seules à l'écran, leurs bords irréguliers enlevés. L'original est gardé").clicked() { app.run("Préparer les arcades", Box::new(|c, _| occlusion::prepare(c))); }
        ui.horizontal(|ui| {
            if !app.case().occlusion.aside.is_empty() && ui.button("Réafficher le reste").clicked() { app.now("Réafficher le reste", |c| { occlusion::show_rest(c); Ok(()) }); }
            if !app.case().occlusion.untrimmed.is_empty() && !app.case().occlusion.split() && ui.button("Bords d'origine").clicked() { app.now("Bords d'origine", |c| { occlusion::restore_borders(c); Ok(()) }); }
        });
    });
    let Some((up, low)) = occlusion::arches(app.case()).map(|(u, l)| (u.id, l.id)) else { return };
    let split = app.case().occlusion.split();
    if !split { boxed(ui, "Préposition de l'arcade du haut", |ui| preposition(app, ui, up)); }
    boxed(ui, "Étape 1 : asseoir en un morceau", |ui| if split { good(ui, "L'arcade est en segments. « Recoller » (étape 2) pour reprendre l'assise en un morceau"); } else { seating_box(app, ui, up, low); });
    if !split { boxed(ui, "Chevauchement", |ui| overlap_box(app, ui)); }
    boxed(ui, "Étape 2 : segmentaire (au besoin)", |ui| segmental(app, ui));
    if split { boxed(ui, "Chevauchement", |ui| overlap_box(app, ui)); }
    let done = app.case().occlusion.record.is_some();
    if big(ui, if done { "Occlusion validée : revalider" } else { "Valider l'occlusion" }).on_hover_text("La place des arcades l'une par rapport à l'autre. La mandibule et les segments osseux la suivront").clicked() && app.tell("Valider l'occlusion", occlusion::validate) {
        // Locked in: its helpers leave the view.
        let u = &mut app.ui.more.bite;
        (u.map, u.springs, u.ghost, u.adjust) = (false, false, false, false);
        app.show.handles = false;
        app.tool = Tool::None;
        app.redraw();
    }
}

fn adjust(app: &mut App, up: Id) {
    let on = !app.ui.more.bite.adjust;
    app.tool = Tool::None;
    app.stop_brush();
    app.ui.more.bite.adjust = on;
    if on { app.selected = Some(up); }
    app.redraw();
}

fn preposition(app: &mut App, ui: &mut Panel, up: Id) {
    if registration::frozen(app.case(), up) { return good(ui, "Position initiale cannée sur le CBCT : pas de préposition"); }
    help(ui, "Avant l'assise. Change la position de départ de l'empreinte.");
    if ui.button("Retourner et placer au-dessus").on_hover_text("Les deux empreintes viennent du même scanneur, dents vers le haut : celle du haut est retournée").clicked() && app.now("Retourner et placer au-dessus", occlusion::flip_above).is_some() { crate::more::look_at(app, up); }
    let placing = app.case().occlusion.placing;
    if toggle(ui, placing, if placing { "Terminer l'ajustement" } else { "Ajuster à la main" }).clicked() {
        app.now("Ajuster l'arcade du haut", |c| { c.occlusion.placing = !placing; if !placing { occlusion::back_to_start(c); } Ok(()) });
        if app.ui.more.bite.adjust == placing { adjust(app, up); }
    }
    if placing { help(ui, "G : déplacer, R : tourner (X, Y, Z pour un axe), ou les poignées. Puis Terminer."); }
}

fn seating_box(app: &mut App, ui: &mut Panel, up: Id, low: Id) {
    let free = app.job.is_none();
    if !registration::frozen(app.case(), up) { bad(ui, "Arcade du haut non recalée sur le CBCT : l'assise la pose sur le bas, mais son déplacement n'est pas encore celui du maxillaire"); }
    ui.horizontal(|ui| {
        ui.label(format!("Ressorts ({} paires ou plus)", occlusion::springs_needed(app.case())));
        if eye(ui, app.ui.more.bite.springs).clicked() { app.ui.more.bite.springs ^= true; app.redraw(); }
    });
    let ends: Vec<(String, Option<f64>)> = occlusion::ends(app.case()).into_iter().map(|(k, a, b)| (k.to_string(), b.map(|b| a.distance(b)))).collect();
    let place = |app: &mut App, key: &str| {
        app.stop_brush();
        (app.ui.more.bite.springs, app.ui.more.bite.map, app.ui.more.bite.adjust) = (true, false, false);
        app.now("Montrer", |c| { for k in [up, low] { c.get_mut(k).unwrap().visible = true; } Ok(()) });
        app.tool = Tool::Spring(key.to_string());
        app.redraw();
    };
    let row = |app: &mut App, ui: &mut Panel, key: &str, len: Option<f64>| { ui.horizontal(|ui| {
        sign(ui, len.map(|_| true));
        ui.label(comma(format!("{} : {}", occlusion::label(key), len.map_or("à finir".into(), |l| format!("{l:.2} mm")))));
        if ui.small_button("Refaire").clicked() { app.now("Refaire un ressort", |c| { c.occlusion.springs.retain(|s| s.key != key); Ok(()) }); place(app, key); }
        if cross(ui).on_hover_text("Supprimer le ressort").clicked() { app.now("Supprimer un ressort", |c| { c.occlusion.springs.retain(|s| s.key != key); Ok(()) }); }
    }); };
    for (key, name) in NAMED {
        match ends.iter().find(|e| e.0 == key) {
            Some(e) => row(app, ui, key, e.1),
            None => if toggle(ui, app.tool == Tool::Spring(key.into()), format!("+ Ressort {}", name.to_lowercase())).on_hover_text(if key == "ML" { "Le milieu des incisives du haut, puis celui du bas" } else { "La pointe de la canine du haut, puis l'embrasure canine-prémolaire du bas" }).clicked() { place(app, key); },
        }
    }
    for (key, name, cusp, fossa) in occlusion::MOLARS {
        if let Some(e) = ends.iter().find(|e| e.0 == key) { row(app, ui, key, e.1); continue; }
        // Both landmarks are there, yet no spring: it was removed, or the reason is told.
        let placed = [cusp, fossa].iter().all(|m| app.case().mark(m).is_some());
        let tip = if placed { "Entre les deux points déjà placés dans Repères" } else { "La cuspide mésio-vestibulaire du haut, puis la fosse mésio-buccale du bas. Se crée tout seul quand ces deux points sont placés dans Repères" };
        if toggle(ui, app.tool == Tool::Spring(key.into()), format!("+ Ressort {}", name.to_lowercase())).on_hover_text(tip).clicked() {
            if placed { if app.now("Ressort de molaire", |c| occlusion::molar(c, key)).is_some() { app.ui.more.bite.springs = true; } } else { place(app, key); }
        }
    }
    for e in ends.iter().filter(|e| NAMED.iter().map(|n| n.0).chain(occlusion::MOLARS.map(|m| m.0)).all(|n| n != e.0)) { row(app, ui, &e.0, e.1); }
    if ui.button("+ Autre paire").on_hover_text("Un point de l'arcade du haut, puis celui du bas qu'il doit rejoindre").clicked() { let k = occlusion::free_key(app.case()); place(app, &k); }
    app.number(ui, "Poids des canines", Num { unit: " x", min: 1.0, max: 10.0, digits: 1, speed: 0.05 }, |c| c.occlusion.canine_weight, |c, v| c.occlusion.canine_weight = v);

    ui.label(RichText::new("Asseoir").strong());
    let pc = Num { unit: " %", min: 0.0, max: 100.0, digits: 0, speed: 0.5 };
    app.number(ui, "Part des ressorts", pc, |c| c.occlusion.spring_share, |c, v| c.occlusion.spring_share = v);
    app.number(ui, "Les ressorts lâchent sous", mm(0.0, 10.0), |c| c.occlusion.spring_release, |c, v| c.occlusion.spring_release = v);
    ui.label(RichText::new("Chevauchement permis").strong());
    app.number(ui, "Antérieur", fine(0.0, 1.0), |c| c.occlusion.anterior, |c, v| c.occlusion.anterior = v);
    app.number(ui, "Postérieur", fine(0.0, 1.0), |c| c.occlusion.posterior, |c, v| c.occlusion.posterior = v);
    if !occlusion::zone_ready(app.case()) { bad(ui, "Sans les deux ressorts canins, la limite postérieure s'applique à toute l'arcade"); }
    if ui.add_enabled_ui(free && app.case().occlusion.full() >= occlusion::springs_needed(app.case()), |ui| big(ui, "Asseoir l'occlusion")).inner.clicked() { app.seat(false); }
    if ui.add_enabled(free, Button::new("Reprendre d'ici")).on_hover_text("Seulement les derniers millimètres : l'arcade ferme et bascule, sans glisser. Une position ajustée à la main est gardée").clicked() { app.seat(true); }
    match occlusion::summary(app.case()) {
        None => good(ui, "Arcade du haut : position de départ"),
        Some(([x, y, z], a)) => { ui.label(comma(format!("Gauche {x:+.1}   Avant {y:+.1}   Haut {z:+.1} mm   {a:.1}°"))); }
    }
    ui.horizontal(|ui| {
        if toggle(ui, app.ui.more.bite.adjust, "Ajuster le haut (G / R)").clicked() { adjust(app, up); }
        if ui.button("Départ").on_hover_text("Revenir où l'arcade était avant l'assise").clicked() { app.now("Position de départ", |c| { occlusion::back_to_start(c); Ok(()) }); }
        if app.case().occlusion.start.is_some() && toggle(ui, app.ui.more.bite.ghost, "Fantôme").on_hover_text("La position de départ, en transparence").clicked() { app.ui.more.bite.ghost ^= true; app.redraw(); }
    });
}

fn overlap_box(app: &mut App, ui: &mut Panel) {
    let mut on = app.ui.more.bite.map;
    if ui.checkbox(&mut on, "Carte de chevauchement").changed() { app.ui.more.bite.map = on; app.redraw(); }
    if let Some((_, o, _)) = &app.ui.more.bite.overlap {
        let c = &app.case().occlusion;
        let line = |ui: &mut Panel, name: &str, v: f64, limit: f64| mark(ui, v <= limit + params::OCC_LIMIT_MARGIN, comma(format!("{name} : {v:.2} mm (permis {limit:.2})")));
        if occlusion::zone_ready(app.case()) || c.split() { line(ui, "Antérieur", o.deepest[0], c.anterior); line(ui, "Postérieur", o.deepest[1], c.posterior); } else { line(ui, "Chevauchement max", o.max(), c.posterior); }
        if o.max() > 3.0 { bad(ui, "Vérifier : normales inversées, ou arcades l'une dans l'autre ?"); }
        else if o.max() > params::OCC_OVERLAP_MAX { bad(ui, comma(format!("Au-delà de {} mm : meulage important", params::OCC_OVERLAP_MAX))); }
        else if o.max() > params::OCC_OVERLAP_RARE { bad(ui, comma(format!("Plus de {} mm : au-delà du meulage habituel", params::OCC_OVERLAP_RARE))); }
        if let Some([h, v]) = o.incisors {
            for (name, d) in [("horizontal", h), ("vertical", v)] { ui.scope(|ui| mark(ui, d > 0.0, comma(format!("Surplomb {name} : {d:.1} mm")))).response.on_hover_text("Entre les bords des incisives centrales du haut et du bas"); }
        }
        ui.label("Surface de contact (mm²)");
        ui.horizontal(|ui| for (n, a) in ["D", "Ant", "G"].iter().zip(o.areas) { sign(ui, Some(a >= params::OCC_TRIPOD_MIN_AREA)); ui.label(format!("{n} {a:.0}")); });
        if o.tripod() { good(ui, "Tripode stable"); } else { bad(ui, "Pas de tripode : contacts manquants"); }
    }
    if on { for (c, t) in occlusion::MAP_COLOURS.iter().zip(occlusion::legend()) { ui.horizontal(|ui| { dot(ui, *c); help(ui, t); }); } }
}

fn segmental(app: &mut App, ui: &mut Panel) {
    let free = app.job.is_none();
    let mut see = app.ui.more.bite.see_through;
    if ui.checkbox(&mut see, "Voir à travers l'arcade du bas").changed() { app.ui.more.bite.see_through = see; app.redraw(); }
    if !app.case().occlusion.split() {
        if occlusion::summary(app.case()).is_none() { help(ui, "Assoyez d'abord l'arcade en un morceau : les segments partiront de cette position."); }
        help(ui, "Un trait médian palatin, et un trait proposé entre chaque dent, centré entre les racines. Cliquez ceux à faire.");
        let cutting = app.tool == Tool::Cuts;
        if ui.add_enabled(free, Button::new("Choisir les traits").selected(cutting)).clicked() {
            app.stop_brush();
            app.tool = if cutting { Tool::None } else { Tool::Cuts };
            (app.ui.more.bite.map, app.ui.more.bite.adjust) = (false, false);
            if !cutting && segments::ready(app.case()).is_none() { app.run("Chercher les contacts entre les dents", Box::new(|c, _| segments::setup(c).map(|s| format!("{} traits proposés : cliquez ceux à faire", s.cuts.len())))); }
            app.redraw();
        }
        let n = app.case().occlusion.cuts.len();
        if n == 0 { return; }
        ui.horizontal(|ui| {
            let k = segments::ready(app.case()).map(|s| Sorter::new(&s, &app.case().occlusion.cuts).count());
            sign(ui, Some(true));
            ui.label(format!("{n} trait(s){}", k.map_or(String::new(), |k| format!(", {k} segments"))));
            if cross(ui).on_hover_text("Effacer les traits").clicked() { app.now("Effacer les traits", |c| { c.occlusion.cuts.clear(); Ok(()) }); }
        });
        if ui.add_enabled_ui(free, |ui| wide(ui, "Séparer les segments")).inner.on_hover_text("Sans épaisseur : rien n'est retiré. L'arcade entière est gardée").clicked() { app.tool = Tool::None; app.run("Séparer les segments", Box::new(|c, _| segments::split(c))); }
        return;
    }
    help(ui, "Placez les postérieurs d'abord : Bouger (G, R) au besoin, puis Asseoir. « Selon la courbe » : ses points de contact suivent ceux de ses voisins.");
    for (i, s) in app.case().occlusion.segments.clone().into_iter().enumerate() {
        let id = s.id;
        let Some(name) = app.case().get(id).map(|o| o.name.clone()) else { continue };
        ui.push_id(id, |ui| egui_group(ui, |ui| {
            ui.horizontal(|ui| {
                dot(ui, params::SEG_COLOURS[i % params::SEG_COLOURS.len()]);
                ui.label(format!("{name}{}", if s.anterior { " (antérieur)" } else { "" }));
                let on = app.selected == Some(id) && app.show.handles;
                if toggle(ui, on, "Bouger").clicked() { app.selected = Some(id); app.show.handles = !on; app.tool = Tool::None; app.redraw(); }
                if ui.small_button("Départ").clicked() { app.now("Segment à sa position de départ", |c| { segments::back(c, id); Ok(()) }); }
            });
            app.number(ui, "Tenue de l'angulation", Num { unit: " %", min: 0.0, max: 100.0, digits: 0, speed: 0.5 }, |c| c.occlusion.segments[i].hold, |c, v| c.occlusion.segments[i].hold = v);
            ui.horizontal(|ui| {
                if ui.add_enabled(free, Button::new("Asseoir")).clicked() { app.run("Asseoir un segment", Box::new(move |c, p| segments::seat(c, id, false, p))); }
                if ui.add_enabled(free && !s.contacts.is_empty(), Button::new("Selon la courbe")).clicked() { app.run("Asseoir selon la courbe", Box::new(move |c, p| segments::seat(c, id, true, p))); }
                if s.turned > 0.0 { help(ui, comma(format!("rotation {:.1}°", s.turned))); }
            });
        }));
    }
    if ui.button("Recoller (refaire les traits)").on_hover_text(format!("Les segments sont supprimés, les traits choisis restent. {CMD}+Z les ramène")).clicked() { app.now("Recoller les segments", |c| { segments::unsplit(c); Ok(()) }); }
    let bony = !app.case().occlusion.bony.is_empty();
    ui.horizontal(|ui| {
        if ui.add_enabled(free, Button::new(if bony { "Refaire le report sur l'os" } else { "Reporter les traits sur l'os du Le Fort" })).clicked() { app.run("Reporter les traits sur l'os", Box::new(segments::carry)); }
        if bony && cross(ui).on_hover_text("Enlever les segments osseux").clicked() { app.now("Enlever les segments osseux", |c| { segments::remove_bony(c); Ok(()) }); }
    });
}
pub fn egui_group(ui: &mut Panel, body: impl FnOnce(&mut Panel)) { eframe::egui::Frame::NONE.fill(Color32::from_gray(46)).corner_radius(4.0).inner_margin(5.0).show(ui, |ui| { ui.set_width(ui.available_width()); body(ui) }); }
