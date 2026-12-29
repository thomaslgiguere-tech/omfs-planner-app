//! Checks: scripted gestures through the real window, frame timings, drawing without a window.
use crate::app::{App, Mode, untouched};
use crate::camera::{Axis, Camera};
use crate::gpu::{Frame, Gpu, save_png};
use crate::sculpt::{Brush, Reach, Sculpt};
use eframe::egui::{self, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton as B, Pos2, TouchPhase, pos2, vec2};
use glam::{Quat, Vec2, Vec3};
use std::time::Instant;

#[derive(Default)]
pub struct Script { step: usize, wait: usize, cam: Option<Camera>, cursor: Vec3, times: Vec<f32>, last: Option<Instant>, start: Option<Instant>, failures: usize, pos: Vec<Vec3>, first: Vec<Vec3>, radius: f32, strength: f32 }

fn button(pos: Pos2, button: B, pressed: bool, modifiers: Modifiers) -> Event { Event::PointerButton { pos, button, pressed, modifiers } }
fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }).into()
}
fn drag(a: Pos2, b: Pos2, k: B, m: Modifiers) -> Vec<Event> {
    let mut e = vec![Event::ModifiersChanged(m), Event::PointerMoved(a), button(a, k, true, m)];
    e.extend((1..=10).map(|i| Event::PointerMoved(a + (b - a) * (i as f32 / 10.0))));
    e.extend([button(b, k, false, m), Event::ModifiersChanged(Modifiers::NONE)]);
    e
}
fn wheel(p: Pos2, dy: f32, source: MouseWheelSource, modifiers: Modifiers) -> Vec<Event> {
    let unit = if source == MouseWheelSource::Trackpad { MouseWheelUnit::Point } else { MouseWheelUnit::Line };
    vec![Event::PointerMoved(p), Event::MouseWheel { unit, delta: vec2(0.0, dy), phase: TouchPhase::Move, source, modifiers }]
}

type Check = fn(&App, &Script) -> bool;

/// (name, events, what must be true afterwards)
fn steps(a: &App, k: usize) -> Option<(&'static str, Vec<Event>, Check)> {
    let (r, n) = (a.panes[3].rect.unwrap(), Modifiers::NONE);
    let c = r.center();
    let object = a.scene.objects.iter().position(|o| !o.locked)?;
    let on_screen = |w: Vec3| { let p = a.cam.project(w, a.view_size()).unwrap(); r.min + vec2(p.x, p.y) };
    let ax = a.panes[0].rect.unwrap();
    Some(match k {
        0 => ("glisser tourne", drag(c, c + vec2(160.0, -60.0), B::Primary, n), |a, s| a.cam.rot != s.cam.unwrap().rot && a.cam.center == s.cam.unwrap().center),
        1 => ("Shift + glisser déplace la vue", drag(c, c + vec2(40.0, 30.0), B::Primary, Modifiers::SHIFT), |a, s| a.cam.rot == s.cam.unwrap().rot && a.cam.center != s.cam.unwrap().center),
        2 => ("bouton du milieu tourne", drag(c, c + vec2(-90.0, 20.0), B::Middle, n), |a, s| a.cam.rot != s.cam.unwrap().rot),
        3 => ("Ctrl + milieu zoome", drag(c, c + vec2(0.0, -50.0), B::Middle, Modifiers::CTRL), |a, s| a.cam.dist < s.cam.unwrap().dist),
        4 => ("molette zoome", wheel(c, -1.0, MouseWheelSource::Wheel, n), |a, s| (a.cam.dist / s.cam.unwrap().dist - 1.2).abs() < 1e-3),
        5 => ("deux doigts tournent", wheel(c, 40.0, MouseWheelSource::Trackpad, n), |a, s| a.cam.rot != s.cam.unwrap().rot && a.cam.dist == s.cam.unwrap().dist),
        6 => ("Shift + deux doigts déplacent", wheel(c, 40.0, MouseWheelSource::Trackpad, Modifiers::SHIFT), |a, s| a.cam.center != s.cam.unwrap().center && a.cam.rot == s.cam.unwrap().rot),
        7 => ("pincer zoome", vec![Event::PointerMoved(c), Event::Zoom(1.25)], |a, s| (s.cam.unwrap().dist / a.cam.dist - 1.25).abs() < 1e-3),
        8 => ("5 : perspective", key(Key::Num5, n), |a, _| !a.cam.ortho),
        9 => ("3 : profil gauche, orthographique", key(Key::Num3, n), |a, _| a.cam.rot == Axis::Right.rotation() && a.cam.ortho),
        10 => ("tourner redonne la perspective", drag(c, c + vec2(30.0, 10.0), B::Primary, n), |a, _| !a.cam.ortho),
        11 => ("Ctrl + 7 : par-dessous", key(Key::Num7, Modifiers::CTRL), |a, _| a.cam.rot == Axis::Bottom.rotation()),
        12 => ("1 : face", key(Key::Num1, n), |a, _| a.cam.rot == Axis::Front.rotation()),
        13 => ("Début : tout cadrer", key(Key::Home, n), |a, _| a.cam.center.distance(a.scene.bounds().0) < 1e-3),
        14 => { let p = on_screen(a.scene.objects[object].pivot()); ("clic choisit l'objet", vec![Event::PointerMoved(p), button(p, B::Primary, true, n), button(p, B::Primary, false, n)], |a, _| a.selected.is_some_and(|i| !a.scene.objects[i].locked)) }
        15 => ("C centre sur le point cliqué", key(Key::C, n), |a, s| a.cam.center != s.cam.unwrap().center && a.scene.pick(a.cam.center + Vec3::NEG_Y * 0.05, Vec3::Y).is_some_and(|h| h.1.distance(a.cam.center) < 0.01)),
        16 => { let mut e = key(Key::G, n); e.extend(key(Key::Z, n)); e.extend("-12,5".chars().map(|c| Event::Text(c.into()))); e.extend(key(Key::Enter, n));
            ("G Z -12,5 : valeur exacte", e, |a, _| { let o = &a.scene.objects[a.selected.unwrap()]; o.pose.translation.distance(Vec3::new(0.0, 0.0, -12.5).into()) < 1e-4 }) }
        17 => ("Cmd+Z : position d'origine exacte", key(Key::Z, Modifiers::COMMAND), |a, _| untouched(a.scene.objects[a.selected.unwrap()].pose)),
        18 => { let mut e = key(Key::R, n); e.extend(key(Key::X, n)); e.extend("30".chars().map(|c| Event::Text(c.into()))); e.extend(key(Key::Enter, n));
            ("R X 30 : angle exact", e, |a, _| { let m = a.scene.objects[a.selected.unwrap()].pose.matrix3; Quat::from_mat3a(&m).angle_between(Quat::from_rotation_x(30f32.to_radians())) < 1e-3 }) }
        19 => { let mut e = key(Key::G, n); e.push(Event::PointerMoved(c)); e.extend(key(Key::Escape, n));
            ("Échap annule le geste", e, |a, _| a.grab.is_none() && a.scene.objects[a.selected.unwrap()].pose.translation.length() < 200.0) }
        20 => ("Cmd+Z encore", key(Key::Z, Modifiers::COMMAND), |a, _| untouched(a.scene.objects[a.selected.unwrap()].pose)),
        21 => { let o = a.scene.objects[a.selected.unwrap()].pivot(); let up = a.cam.mm_per_pixel(a.view_size());
            ("poignée bleue : vers le haut seulement", drag(on_screen(o + Vec3::Z * up * 80.0), on_screen(o + Vec3::Z * up * 140.0), B::Primary, n), |a, _| { let t = a.scene.objects[a.selected.unwrap()].pose.translation; t.z > 1.0 && t.x == 0.0 && t.y == 0.0 }) }
        22 => ("Cmd+Z après la poignée", key(Key::Z, Modifiers::COMMAND), |a, _| untouched(a.scene.objects[a.selected.unwrap()].pose)),
        23 => ("molette : coupe suivante", wheel(ax.center(), 1.0, MouseWheelSource::Wheel, n), |a, s| { let d = a.cursor - s.cursor; d.z > 0.01 && d.z < 0.61 && d.x == 0.0 }),
        24 => ("clic dans une coupe : viseur", drag(ax.center() + vec2(20.0, 10.0), ax.center() + vec2(20.0, 10.0), B::Primary, n), |a, s| a.cursor.x != s.cursor.x && a.cursor.z == s.cursor.z),
        25 => ("glisser à droite : contraste", drag(ax.center(), ax.center() + vec2(15.0, 0.0), B::Secondary, n), |a, s| a.cursor == s.cursor),
        k => return sculpt_steps(a, k - 26),
    })
}

fn copy(a: &App) -> Option<&crate::sculpt::Sculpt> { a.selected.and_then(|i| a.scene.objects[i].sculpt.as_deref()) }

/// Screen point nearest to the middle of the 3D view where the copy is the first surface.
fn on_copy(a: &App) -> Option<Pos2> {
    let r = a.panes[3].rect.unwrap();
    let mut all: Vec<Pos2> = (1..40).flat_map(|i| (1..30).map(move |j| pos2(r.left() + r.width() * i as f32 / 40.0, r.top() + r.height() * j as f32 / 30.0))).collect();
    all.sort_by(|p, q| p.distance(r.center()).total_cmp(&q.distance(r.center())));
    all.into_iter().find(|p| { let (o, d) = a.cam.ray(Vec2::new(p.x - r.left(), p.y - r.top()), a.view_size()); a.scene.pick(o, d).is_some_and(|h| Some(h.0) == a.selected) })
}

fn sculpt_steps(a: &App, k: usize) -> Option<(&'static str, Vec<Event>, Check)> {
    let n = Modifiers::NONE;
    let corner = a.panes[3].rect.unwrap().min + vec2(30.0, 60.0);
    let p = if k > 1 { on_copy(a).unwrap_or(corner) } else { corner };
    let q = p + vec2(12.0, 8.0);
    Some(match k {
        0 => ("copier pour sculpter", vec![], |a, _| copy(a).is_some() && a.scene.objects.iter().filter(|o| !o.visible).count() >= 1),
        1 => ("point : cadrer la copie", key(Key::Period, n), |a, _| on_copy(a).is_some()),
        2 => ("Gonfler : la surface bouge, pas la vue", drag(p, q, B::Primary, n), |a, s| copy(a).unwrap().pos != s.pos && a.cam.rot == s.cam.unwrap().rot),
        3 => ("Cmd+Z : surface d'origine exacte", key(Key::Z, Modifiers::COMMAND), |a, s| copy(a).unwrap().pos == s.first),
        4 => ("Cmd+Maj+Z : refaire", key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT), |a, s| copy(a).unwrap().pos != s.first),
        5 => ("Cmd+Z encore", key(Key::Z, Modifiers::COMMAND), |a, s| copy(a).unwrap().pos == s.first),
        6 => ("Masque : protège sans bouger", drag(p - vec2(30.0, 0.0), p + vec2(60.0, 8.0), B::Primary, n), |a, s| copy(a).unwrap().pos == s.pos && copy(a).unwrap().mask.iter().any(|m| *m > 0.99)),
        7 => ("Gonfler sur le masque : rien de masqué ne bouge", drag(p - vec2(0.0, 70.0), p + vec2(0.0, 70.0), B::Primary, n), |a, s| { let c = copy(a).unwrap(); let far = |low: f32| c.pos.iter().zip(&s.pos).zip(&c.mask).filter(|(_, m)| **m >= low).map(|((a, b), _)| a.distance(*b)).fold(0.0, f32::max); far(0.0) > 0.0 && far(0.99) < 0.02 * far(0.0) }),
        8 => ("Alt+M : masque effacé", key(Key::M, Modifiers::ALT), |a, _| copy(a).unwrap().mask.iter().all(|m| *m == 0.0)),
        9 => ("Shift + glisser : lisser", drag(p, q, B::Primary, Modifiers::SHIFT), |a, s| copy(a).unwrap().pos != s.pos && a.cam.center == s.cam.unwrap().center),
        10 => { let mut e = vec![Event::PointerMoved(p)]; e.extend(key(Key::F, n)); e.extend([Event::PointerMoved(p + vec2(30.0, 0.0)), button(p, B::Primary, true, n), button(p, B::Primary, false, n)]);
            ("F : agrandir le pinceau", e, |a, s| (a.brush_radius - s.radius - 30.0).abs() < 0.01 && copy(a).unwrap().pos == s.pos) }
        11 => ("à côté de l'objet, glisser tourne la vue", drag(corner, corner + vec2(40.0, 30.0), B::Primary, n), |a, s| a.cam.rot != s.cam.unwrap().rot && copy(a).unwrap().pos == s.pos),
        12 => { let mut e = vec![Event::PointerMoved(p)]; e.extend(key(Key::F, Modifiers::SHIFT)); e.push(Event::PointerMoved(p - vec2(50.0, 0.0)));
            ("Shift + F : vers le centre, plus fort", e, |a, s| (a.strength[Brush::Inflate as usize] - s.strength - 50.0 / 165.0).abs() < 0.006) }
        13 => ("clic : garder l'intensité, sans sculpter", vec![button(p, B::Primary, true, n), button(p, B::Primary, false, n)], |a, s| a.strength[Brush::Inflate as usize] == s.strength && copy(a).unwrap().pos == s.pos),
        14 => { let mut e = vec![Event::PointerMoved(p)]; e.extend(key(Key::F, Modifiers::SHIFT)); e.push(Event::PointerMoved(p + vec2(60.0, 0.0))); e.extend(key(Key::Escape, n));
            ("Shift + F puis Échap : intensité d'avant", e, |a, s| a.strength[Brush::Inflate as usize] == s.strength && a.brush.is_some()) }
        15 => { let mut e = vec![Event::PointerMoved(p)]; e.extend(key(Key::W, n)); e.push(Event::Zoom(6.0)); ("W : maillage visible, zone sous la souris", e, |a, _| a.wire && a.zone.is_some()) }
        16 => ("zone Surface : ce qui est coloré = ce qui bouge", drag(p, p, B::Primary, n), |a, s| { let c = copy(a).unwrap(); c.pos != s.pos && c.zone.iter().any(|z| *z < 1.0) }),
        17 => ("Échap range le pinceau", key(Key::Escape, n), |a, _| a.brush.is_none()),
        _ => return None,
    })
}

fn largest(a: &App) -> Option<usize> { (0..a.scene.objects.len()).filter(|i| a.scene.objects[*i].visible && a.scene.objects[*i].locked).max_by_key(|i| a.scene.objects[*i].mesh.tris().len()) }

pub fn inject(a: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !matches!(a.mode, Mode::Script(_)) { return; }
    raw.events.clear();
    if a.loader.pending > 0 || a.panes[3].rect.is_none() { return; }
    let mut s = std::mem::take(&mut a.script);
    if s.wait > 0 { if s.wait > 1 || s.start.is_none_or(|t| t.elapsed().as_millis() > 330) { s.wait -= 1; } }
    else {
        if s.step > 0 && let Some((name, _, check)) = steps(a, s.step - 1) {
            let ok = check(a, &s);
            s.failures += !ok as usize;
            println!("{} {name}", if ok { "ok    " } else { "ÉCHEC " });
        }
 // what the coming step needs
        match s.step {
            26 => { a.selected = largest(a); a.copy_selected(ctx); }
            28 | 33 => a.brush = Some(Brush::Inflate),
            32 => a.brush = Some(Brush::Mask),
            _ => {}
        }
        s.cam = Some(a.cam);
        s.radius = a.brush_radius;
        s.strength = a.strength[Brush::Inflate as usize];
        if s.step == 42 { a.surface = true; }
        s.pos = copy(a).map_or(vec![], |c| c.pos.clone());
        if s.step == 28 { s.first = s.pos.clone(); }
        s.cursor = a.cursor;
        if let Some((_, events, _)) = steps(a, s.step) { raw.events.extend(events); }
        s.step += 1;
        s.wait = 4; // a few images, and more than the 0.2 s smooth view
        s.start = Some(Instant::now());
    }
    a.script = s;
}

pub fn after(a: &mut App, ctx: &egui::Context) {
    match &a.mode {
        Mode::Hand => {}
        Mode::Script(folder) => {
            let folder = folder.clone();
            let done = a.script.step > 26 + 18 + 1;
            if [1, 22, 34, 39, 42, 43].contains(&a.script.step) && a.script.wait == 2 {
                let path = format!("{folder}/fenetre_{}.png", a.script.step);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                    let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                    save_png(&path, [image.resolution()[0] as u32, image.resolution()[1] as u32], &bytes);
                })));
            }
            if done { println!("{} échec(s)", a.script.failures); std::process::exit((a.script.failures > 0) as i32); }
            ctx.request_repaint();
        }
        Mode::Measure => {
            ctx.request_repaint();
            if a.loader.pending > 0 { return; }
            let now = Instant::now();
            let t = now.duration_since(*a.script.start.get_or_insert(now)).as_secs_f32();
            if let Some(last) = a.script.last.replace(now) && t > 1.0 { a.script.times.push(now.duration_since(last).as_secs_f32() * 1000.0); }
            let phase = a.script.step;
            match phase {
                0 => { a.cam = a.cam.turned(Quat::from_rotation_y(-0.02)); a.redraw(); } // all four views each frame
                1 => a.step_slice(a.script.times.len() % 3, if a.script.times.len() / 60 % 2 == 0 { 1 } else { -1 }),
                2 => { a.selected = largest(a); a.copy_selected(ctx); }
                _ => {
                    // A quick hand: 30 points per image, strokes of 40 images, 10 mm brush.
                    let k = a.script.wait % 40;
                    if a.script.wait == 0 {
                        a.brush = Some(if phase == 3 { Brush::Inflate } else { Brush::Smooth });
                        let i = a.selected.unwrap();
                        let o = &a.scene.objects[i];
                        a.cam = a.cam.framed((o.pivot(), (o.mesh.max - o.mesh.min).length() / 2.0), a.view_size());
                        a.brush_radius = 5.0 / a.cam.mm_per_pixel(a.view_size());
                    }
                    let c = on_copy(a).unwrap_or(a.panes[3].rect.unwrap().center());
                    let p = c + vec2(((k as f32 * 30.0 + 60.0) % 240.0 - 120.0).abs() - 60.0, k as f32);
                    if k == 0 { a.press(p, B::Primary, Modifiers::NONE); } else if k == 39 { a.release(B::Primary); } else { a.motion(Vec2::new(p.x, p.y), Modifiers::NONE); }
                    if k > 0 && k < 39 { a.script.radius = a.script.radius.max(a.last_brush_ms); }
                    a.script.wait += 1;
                }
            }
            if t > 5.0 || phase == 2 {
                if phase != 2 { report(["rotation, quatre vues redessinées", "défilement des coupes avec contours", "", "Gonfler 10 mm", "Lisser 10 mm"][phase], &mut a.script.times); }
                if phase > 2 { println!("  calcul du pinceau par image, pire cas : {:.1} ms", a.script.radius); a.release(B::Primary); }
                a.script = Script { step: phase + 1, ..Default::default() };
                if phase == 4 { std::process::exit(0); }
            }
        }
    }
}

fn report(name: &str, t: &mut [f32]) {
    t.sort_by(f32::total_cmp);
    let q = |f: f32| t[((t.len() - 1) as f32 * f) as usize];
    println!("{name} : {} images, médiane {:.1} ms, 99 % sous {:.1} ms, pire {:.1} ms", t.len(), q(0.5), q(0.99), q(1.0));
}

/// Without a window: how long the graphics card really needs, plus one image to look at.
pub fn bench(folder: &str, files: Vec<std::path::PathBuf>) {
    let mut loader = crate::scene::Loader::new();
    let t = Instant::now();
    if files.is_empty() { loader.synthetic(354); }
    for f in files { loader.open(f, || {}); }
    let mut objects = Vec::new();
    while loader.pending > 0 {
        match loader.rx.recv().unwrap() { crate::scene::Loaded::Object(o) => objects.push(*o), crate::scene::Loaded::Done => loader.pending -= 1, _ => {} }
    }
    println!("lecture complète {:.2} s", t.elapsed().as_secs_f32());
    let gpu = Gpu::headless();
    let shown: Vec<_> = objects.iter().filter(|o| o.visible && o.locked).collect();
    println!("{} triangles visibles", shown.iter().map(|o| o.mesh.tris().len()).sum::<usize>());
    let up: Vec<_> = shown.iter().map(|o| gpu.upload(&o.mesh)).collect();
    let meshes: Vec<_> = shown.iter().zip(&up).map(|(o, g)| (g, o.pose, o.color, Default::default())).collect();
    let (lo, hi) = shown.iter().fold((Vec3::MAX, Vec3::MIN), |b, o| (b.0.min(o.mesh.min), b.1.max(o.mesh.max)));
    let scene = ((lo + hi) / 2.0, (hi - lo).length() / 2.0);
    let px = [2800u32, 1900];
    let size = Vec2::new(px[0] as f32, px[1] as f32);
    let mut target = gpu.target(px);
    let mut cam = Camera { ortho: false, ..Camera::new() }.framed(scene, size);
    let mut times = Vec::new();
    for _ in 0..150 {
        cam = cam.turned(Quat::from_rotation_y(-0.04));
        let t = Instant::now();
        gpu.draw(&mut target, &Frame { view_proj: cam.view_proj(size, scene), axes: [cam.rot * Vec3::X, cam.rot * Vec3::Y, cam.back()], meshes: &meshes, quads: &[], lines: &[], line_width: 1.0, window: (1.0, 0.0), background: [0.17, 0.18, 0.2] });
        gpu.wait();
        times.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    report(&format!("dessin seul en {} x {}", px[0], px[1]), &mut times);
    let mut times = Vec::new();
    for k in 0..90 {
        let t = Instant::now();
        let z = lo.z + (hi.z - lo.z) * (k as f32 + 0.5) / 90.0;
        std::hint::black_box(shown.iter().map(|o| o.section(Vec3::Z, z).len()).sum::<usize>());
        times.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    report("contour d'une coupe", &mut times);
    save_png(&format!("{folder}/banc.png"), px, &gpu.pixels(&target));

    // The wireframe seen from afar and close: time and image.
    let wire = crate::gpu::Look { mode: [0.0, 0.0, 1.0, 0.0], ..Default::default() };
    let wired: Vec<_> = shown.iter().zip(&up).map(|(o, g)| (g, o.pose, o.color, wire)).collect();
    for (name, zoom) in [("loin", 1.0), ("pres", 14.0)] {
        let near = Camera { ortho: true, ..Camera::new() }.framed(scene, size).zoomed(zoom);
        let mut times = Vec::new();
        for _ in 0..60 {
            let t = Instant::now();
            gpu.draw(&mut target, &Frame { view_proj: near.view_proj(size, scene), axes: [near.rot * Vec3::X, near.rot * Vec3::Y, near.back()], meshes: &wired, quads: &[], lines: &[], line_width: 1.0, window: (1.0, 0.0), background: [0.17, 0.18, 0.2] });
            gpu.wait();
            times.push(t.elapsed().as_secs_f32() * 1000.0);
        }
        report(&format!("maillage vu de {name}"), &mut times);
        save_png(&format!("{folder}/maillage_{name}.png"), px, &gpu.pixels(&target));
    }

    // From the hand's movement to the finished image, on the largest object.
    let big = objects.iter().max_by_key(|o| o.mesh.tris().len()).unwrap();
    let t = Instant::now();
    let mut s = Sculpt::new(big.mesh.verts(), big.mesh.tris());
    println!("copie à sculpter : {:.2} s, {} triangles", t.elapsed().as_secs_f32(), s.tris.len());
    let g = gpu.upload_sculpt(&s);
    let bounds = ((big.mesh.min + big.mesh.max) / 2.0, (big.mesh.max - big.mesh.min).length() / 2.0);
    let cam = Camera { ortho: true, ..Camera::new() }.framed(bounds, size);
    for (diameter, brush, surface) in [(10.0, Brush::Inflate, false), (10.0, Brush::Smooth, false), (20.0, Brush::Smooth, false), (10.0, Brush::Inflate, true), (10.0, Brush::Smooth, true), (20.0, Brush::Smooth, true)] {
        let (mut times, mut undo, mut touched) = (Vec::new(), Vec::new(), 0);
        for stroke in 0..5 {
            for k in 0..30 {
                let t = Instant::now();
                for d in 0..4 { // four dabs per image
                    let p = bounds.0 + Vec3::new((k * 4 + d) as f32 * 0.25 - 15.0, 0.0, stroke as f32 * 3.0 - 6.0);
                    let o = Vec3::new(p.x, big.mesh.min.y - 10.0, p.z);
                    if let Some((h, tri)) = s.hit(o, Vec3::Y, brush != Brush::Smooth) { let p = o + Vec3::Y * h; s.dab(brush, if surface { Reach::Surface(p, tri) } else { Reach::Ball(p) }, diameter / 2.0, brush.strength(), brush.overlap(), false); }
                }
                let runs = s.flush();
                gpu.update(&g, &s, &runs);
                gpu.draw(&mut target, &Frame { view_proj: cam.view_proj(size, bounds), axes: [cam.rot * Vec3::X, cam.rot * Vec3::Y, cam.back()], meshes: &[(&g, big.pose, big.color, Default::default())], quads: &[], lines: &[], line_width: 1.0, window: (1.0, 0.0), background: [0.17, 0.18, 0.2] });
                gpu.wait();
                times.push(t.elapsed().as_secs_f32() * 1000.0);
            }
            let step = s.finish();
            touched = touched.max(step.len());
            let t = Instant::now();
            s.swap(&step);
            let runs = s.flush();
            gpu.update(&g, &s, &runs);
            gpu.wait();
            undo.push(t.elapsed().as_secs_f32() * 1000.0);
        }
        report(&format!("{brush:?} {diameter} mm, zone {}, geste à image, {touched} points par trait", if surface { "surface" } else { "sphère" }), &mut times);
        report("  annuler un trait", &mut undo);
    }
}

/// Strokes made by Blender (blender_pinceaux.py) against the same strokes here.
pub fn compare_brushes(folder: &str) {
    let floats = |f: String| -> Vec<f32> { std::fs::read(f).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect() };
    let points = |f: String| -> Vec<Vec3> { floats(f).chunks_exact(3).map(Vec3::from_slice).collect() };
    let verts = points(format!("{folder}/v.bin"));
    let tris: Vec<[u32; 3]> = std::fs::read(format!("{folder}/t.bin")).unwrap().chunks_exact(12).map(|t| [0, 4, 8].map(|k| u32::from_le_bytes(t[k..k + 4].try_into().unwrap()))).collect();
    let mm = floats(format!("{folder}/mm.bin"))[0];
    let line = |step: f32, y: f32, half: f32| -> Vec<Vec2> { (0..=(2.0 * half / step) as usize).map(|i| Vec2::new(-half + step * i as f32, y)).collect() };
    let one = vec![Vec2::new(20.0, 10.0)];
    let cases = [("inflate1", Brush::Inflate, false, one.clone(), 1.0), ("deflate1", Brush::Inflate, true, one.clone(), 1.0), ("mask1", Brush::Mask, false, one.clone(), 1.0), ("inflate_mask", Brush::Inflate, false, one, 1.0),
        ("inflate_line", Brush::Inflate, false, line(4.0, 10.0, 60.0), 1.0), ("smooth_line", Brush::Smooth, false, line(4.0, 10.0, 60.0), 1.0), ("mask_line", Brush::Mask, false, line(4.0, 10.0, 60.0), 1.0)];
    for (name, brush, invert, path, overlap) in cases {
        let mut s = Sculpt::new(&verts, &tris);
        if name == "inflate_mask" { for i in 0..s.pos.len() { s.mask[i] = (s.pos[i].x / 10.0).clamp(0.0, 1.0); } }
        for p in path {
            let o = Vec3::new(p.x * mm, -100.0, p.y * mm);
            let t = s.hit(o, Vec3::Y, brush != Brush::Smooth).unwrap().0;
            s.dab(brush, Reach::Ball(o + Vec3::Y * t), 50.0 * mm, brush.strength(), overlap, invert);
        }
        let (theirs, mask) = (points(format!("{folder}/{name}.co")), floats(format!("{folder}/{name}.mask")));
        let gap = (0..s.pos.len()).map(|i| s.pos[i].distance(theirs[s.order[i] as usize])).fold(0.0f32, f32::max);
        let gap_mask = (0..s.pos.len()).map(|i| (s.mask[i] - mask[s.order[i] as usize]).abs()).fold(0.0f32, f32::max);
        let moved = theirs.iter().zip(&verts).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
        println!("{} {name} : déplacement {moved:.3} mm, écart {gap:.5} mm, masque {gap_mask:.4}", if gap < 0.01 && gap_mask < 0.01 { "ok   " } else { "ÉCHEC" });
    }
}
