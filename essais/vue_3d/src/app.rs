//! The window: one large 3D view, three slices, the list of objects; every mouse and keyboard gesture.
use crate::camera::{Axis, Camera};
use crate::gpu::{Frame, Gpu, GpuMesh, Line, Look, Target};
use crate::grab::{Grab, Kind, words};
use crate::sculpt::{Brush, Reach};
use crate::scene::{Loaded, Loader, Scene, moved};
use crate::volume::Plane;
use eframe::egui::{self, Align2, Color32, Event, FontId, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton as B, Pos2, Rect, Sense, Stroke, TouchPhase, pos2, vec2};
use eframe::egui_wgpu::{RenderState, wgpu};
use glam::{Affine3A, Mat4, Quat, Vec2, Vec3};
use std::time::Instant;

const CLICK_MOVE: f32 = 4.0; // points: farther, a click is a drag
const HANDLE: f32 = 90.0; // points: length of the arrows
const TRACKPAD_PER_SLICE: f32 = 6.0;
const SMOOTH: f32 = 0.2; // s, Blender's smooth view
/// Handle axes: patient's left, anterior, superior (same colours as the add-on).
const AXES: [(Vec3, Color32); 3] = [(Vec3::X, Color32::from_rgb(235, 80, 80)), (Vec3::NEG_Y, Color32::from_rgb(110, 200, 80)), (Vec3::Z, Color32::from_rgb(85, 140, 250))];

/// Blender's radial control for a strength, in points: outer circle = 0, inner = 1.
const DIAL: (f32, f32) = (35.0, 200.0);

/// F or Shift + F: the mouse sets the size or the strength around a fixed centre.
struct Dial { centre: Vec2, before: f32, strength: bool }

/// Region under the mouse.
#[derive(Clone, Copy)]
pub struct Zone { pub object: usize, pub centre: Vec3, pub radius: f32 }

pub enum Mode { Hand, Script(String), Measure }

#[derive(Default)]
pub struct Pane { target: Option<Target>, id: Option<egui::TextureId>, pub rect: Option<Rect>, dirty: bool }

#[derive(Clone, Copy)]
pub enum Drag {
    Press { from: Vec2, shift: bool },
    Orbit { from: Vec2, start: Camera },
    Pan,
    Dolly,
    Handle,
    Cross(usize),
    Window,
    Scroll(usize, f32),
    SlicePan(usize),
    /// `left`: distance still to travel before the next dab, in points.
    Stroke { object: usize, brush: Brush, invert: bool, radius: f32, last: Vec2, left: f32 },
}

pub struct App {
    state: RenderState,
    gpu: Gpu,
    pub scene: Scene,
    gpu_meshes: Vec<GpuMesh>,
    pub loader: Loader,
    pub cam: Camera,
    anim: Option<(Camera, Camera, Instant)>,
    pub panes: [Pane; 4], // axial, sagittal, coronal, 3D
    pub cursor: Vec3,
    pub window: (f32, f32),
    zoom: [f32; 3], // mm per point, 0 = fitted
    pan: [Vec2; 3],
    contours: [(Option<(f32, u64)>, Vec<Line>); 3],
    epoch: u64,
    pub selected: Option<usize>,
    pub grab: Option<Grab>,
    drag: Option<Drag>,
    pointer: Vec2,
    wheel_rest: f32,
    ended: Option<Instant>,
    coasting: bool,
    pub brush: Option<Brush>,
    /// On screen, in points: like Blender, the size does not follow the zoom.
    pub brush_radius: f32,
    pub strength: [f32; 3], // smooth, inflate, mask
    resize: Option<Dial>,
    /// Region measured along the surface (Meshmixer) rather than in a ball (Blender).
    pub surface: bool,
    pub wire: bool,
    pub zone: Option<Zone>,
    mods: Modifiers,
    pub last_brush_ms: f32,
    slices_in_3d: bool,
    spin: bool,
    framed: bool,
    notes: Vec<String>,
    pub last_contour_ms: f32,
    /// Cutting engine: checked in the background at start.
    cut: std::sync::mpsc::Receiver<bool>,
    cut_ok: Option<bool>,
    card: String,
    started: bool,
    pub mode: Mode,
    pub script: crate::essai::Script,
}

fn v(p: Pos2) -> Vec2 { Vec2::new(p.x, p.y) }
fn size_of(r: Rect) -> Vec2 { Vec2::new(r.width(), r.height()) }

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<std::path::PathBuf>, mode: Mode) -> Self {
        let state = cc.wgpu_render_state.clone().expect("wgpu");
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let info = state.adapter.get_info();
        let card = format!("{} ({:?})", info.name, info.backend);
        let (tx, cut) = std::sync::mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || { let _ = tx.send(cut_works()); ctx.request_repaint(); });
        let mut loader = Loader::new();
        if files.is_empty() { loader.synthetic(354); } // 1.5 million triangles
        for f in files { let ctx = cc.egui_ctx.clone(); loader.open(f, move || ctx.request_repaint()); }
        Self {
            gpu: Gpu::new(state.device.clone(), state.queue.clone()), state, scene: Scene::default(), gpu_meshes: vec![], loader,
            cam: Camera::new(), anim: None, panes: Default::default(), cursor: Vec3::ZERO, window: (4000.0, 1000.0), zoom: [0.0; 3], pan: [Vec2::ZERO; 3],
            contours: Default::default(), epoch: 0, selected: None, grab: None, drag: None, pointer: Vec2::ZERO, wheel_rest: 0.0, ended: None, coasting: false,
            brush: None, brush_radius: 25.0, strength: [Brush::Smooth, Brush::Inflate, Brush::Mask].map(Brush::strength), resize: None, surface: false, wire: false, zone: None, mods: Modifiers::NONE, last_brush_ms: 0.0,
            slices_in_3d: false, spin: false, framed: false, notes: vec![], last_contour_ms: 0.0, cut, cut_ok: None, card, started: false, mode, script: Default::default(),
        }
    }

    pub fn redraw(&mut self) { self.panes.iter_mut().for_each(|p| p.dirty = true); }
    fn changed(&mut self) { self.epoch += 1; self.redraw(); }
    pub fn view_size(&self) -> Vec2 { self.panes[3].rect.map_or(Vec2::splat(500.0), size_of) }

    pub fn go(&mut self, to: Camera) { self.anim = Some((self.cam, to, Instant::now())); }

    fn receive(&mut self) {
        while let Ok(l) = self.loader.rx.try_recv() {
            match l {
                Loaded::Object(o) => { self.gpu_meshes.push(self.gpu.upload(&o.mesh)); self.scene.objects.push(*o); self.changed(); }
                Loaded::Copy(o, from) => {
                    self.gpu_meshes.push(self.gpu.upload_sculpt(o.sculpt.as_ref().unwrap()));
                    self.scene.objects.push(*o);
                    self.scene.objects[from].visible = false;
                    self.selected = Some(self.scene.objects.len() - 1);
                    self.changed();
                }
                Loaded::Volume(vol) => {
                    self.gpu.set_volume(&vol);
                    self.window = vol.auto_window();
                    self.scene.volume = Some(*vol);
                    self.changed();
                }
                Loaded::Note(n) => self.notes.push(n),
                Loaded::Done => {
                    self.loader.pending -= 1;
                    if self.loader.pending == 0 && !self.framed {
                        self.framed = true;
                        // The first view looks at the locked anatomy: scans may still lie in their own coordinates.
                        self.cursor = self.scene.volume.as_ref().map_or(self.anatomy().0, |v| v.clamped(self.anatomy().0));
                        self.cam = self.cam.framed(self.anatomy(), self.view_size());
                    }
                    self.changed();
                }
            }
        }
    }

    fn anatomy(&self) -> (Vec3, f32) {
        let mut b = (Vec3::MAX, Vec3::MIN);
        for o in self.scene.objects.iter().filter(|o| o.visible && o.locked) { b = (b.0.min(o.mesh.min), b.1.max(o.mesh.max)); }
        if b.0.x > b.1.x { return self.scene.bounds(); }
        ((b.0 + b.1) / 2.0, (b.1 - b.0).length() / 2.0)
    }

    // --- Sculpting

    /// Send what the brush (or undo) changed to the graphics card.
    pub fn sync(&mut self) {
        for (o, g) in self.scene.objects.iter_mut().zip(&self.gpu_meshes) {
            if let Some(s) = &mut o.sculpt { let runs = s.flush(); self.gpu.update(g, s, &runs); }
        }
    }

    pub fn copy_selected(&mut self, ctx: &egui::Context) {
        let Some(i) = self.selected else { self.notes = vec!["Choisissez d'abord un objet".into()]; return };
        let c = ctx.clone();
        self.loader.copy(i, &self.scene.objects[i], move || c.request_repaint());
    }

    fn set_masks(&mut self, f: impl Fn(f32) -> f32) {
        let Some(i) = self.selected.filter(|i| self.scene.objects[*i].sculpt.is_some()) else { return };
        self.scene.objects[i].sculpt.as_mut().unwrap().set_masks(f);
        self.scene.commit_stroke(i);
        self.redraw();
    }

    /// The brush can start here: the sculpted copy is the first surface under the mouse.
    fn stroke_at(&mut self, p: Vec2, m: Modifiers) -> Option<Drag> {
        let brush = self.brush?;
        let size = self.view_size();
        let (o, d) = self.cam.ray(p, size);
        let (object, at) = self.scene.pick(o, d)?;
        if self.scene.objects[object].sculpt.is_none() {
            self.notes = vec![format!("{} n'est pas une copie : on ne sculpte jamais l'original", self.scene.objects[object].name)];
            return None;
        }
        self.selected = Some(object);
        let brush = if m.shift { Brush::Smooth } else { brush };
        let mut s = Drag::Stroke { object, brush, invert: m.ctrl && brush != Brush::Smooth, radius: self.brush_mm(at), last: p, left: 0.0 };
        self.stroke_to(&mut s, p);
        Some(s)
    }

    fn brush_mm(&self, at: Vec3) -> f32 {
        let depth = if self.cam.ortho { 1.0 } else { (self.cam.eye() - at).dot(self.cam.back()) / self.cam.dist };
        self.brush_radius * self.cam.mm_per_pixel(self.view_size()) * depth
    }

    /// The brush a click would use now.
    pub fn active(&self) -> Option<Brush> {
        if let Some(Drag::Stroke { brush, .. }) = self.drag { return Some(brush); }
        self.brush.map(|b| if self.mods.shift && self.resize.is_none() { Brush::Smooth } else { b })
    }

    /// Find the region the brush would touch, exactly as a dab does, and show it on the surface.
    fn aim(&mut self) {
        let before = self.zone.take();
        if let (Some(brush), Some(r)) = (self.active(), self.panes[3].rect) {
            let p = self.resize.as_ref().map_or(self.pointer - v(r.min), |d| d.centre);
            let size = size_of(r);
            let (o, d) = self.cam.ray(p, size);
            let stroke = if let Some(Drag::Stroke { object, radius, .. }) = self.drag { Some((object, radius)) } else { None };
            let free = stroke.is_some() || (self.drag.is_none() && p.cmpge(Vec2::ZERO).all() && p.cmplt(size).all());
            let object = stroke.map(|s| s.0).or_else(|| self.scene.pick(o, d).map(|h| h.0)).filter(|i| free && self.scene.objects[*i].sculpt.is_some());
            if let Some(object) = object {
                let at_start = stroke.is_some() && brush != Brush::Smooth;
                let inv = self.scene.objects[object].pose.inverse();
                let (lo, ld) = (inv.transform_point3(o), inv.transform_vector3(d));
                if let Some((t, tri)) = self.scene.objects[object].sculpt.as_ref().unwrap().hit(lo, ld, at_start) {
                    let radius = stroke.map_or_else(|| self.brush_mm(o + d * t), |s| s.1);
                    let centre = lo + ld * t;
                    self.zone = Some(Zone { object, centre, radius });
                    if self.surface {
                        let s = self.scene.objects[object].sculpt.as_mut().unwrap();
                        let runs = s.show(Some((centre, tri, radius)), at_start);
                        self.gpu.update_zone(&self.gpu_meshes[object], s, &runs);
                    }
                }
            }
        }
        if let Some(z) = before.filter(|z| self.zone.is_none_or(|n| n.object != z.object)) {
            let s = self.scene.objects[z.object].sculpt.as_mut().unwrap();
            let runs = s.show(None, false);
            self.gpu.update_zone(&self.gpu_meshes[z.object], s, &runs);
        }
    }

    fn look(&self, i: usize) -> Look {
        let mut l = Look { mode: [0.0, 0.0, self.wire as u8 as f32, 0.0], ..Default::default() };
        if let (Some(z), Some(b)) = (self.zone.filter(|z| z.object == i), self.active()) {
            let [r, g, bl] = match b { Brush::Smooth => [0.25, 0.60, 1.0], Brush::Inflate => [1.0, 0.42, 0.20], Brush::Mask => [0.15, 0.15, 0.20] };
            l.ball = z.centre.extend(z.radius).into();
            l.tint = [r, g, bl, self.strength[b as usize]];
            (l.mode[0], l.mode[1]) = (if self.surface { 2.0 } else { 1.0 }, b.hardness());
        }
        l
    }

    /// Dabs at regular steps along the mouse path, each one on the surface.
    fn stroke_to(&mut self, s: &mut Drag, p: Vec2) {
        let Drag::Stroke { object, brush, invert, radius, last, left } = s else { return };
        let start = Instant::now();
        let size = self.view_size();
        let step = (2.0 * self.brush_radius * brush.spacing()).max(0.5);
        let strength = self.strength[*brush as usize];
        let (way, length) = (p - *last, (p - *last).length());
        let mut at = *left;
        while at <= length {
            let q = if length > 0.0 { *last + way * (at / length) } else { p };
            let (o, d) = self.cam.ray(q, size);
            let obj = &mut self.scene.objects[*object];
            let inv = obj.pose.inverse();
            let (o, d) = (inv.transform_point3(o), inv.transform_vector3(d));
            let sculpt = obj.sculpt.as_mut().unwrap();
            // Blender aims Inflate and Mask at the surface as it was when the stroke began, Smooth at the present one.
            if let Some((t, tri)) = sculpt.hit(o, d, *brush != Brush::Smooth) { sculpt.dab(*brush, if self.surface { Reach::Surface(o + d * t, tri) } else { Reach::Ball(o + d * t) }, *radius, strength, brush.overlap(), *invert); }
            at += step;
        }
        *left = at - length;
        *last = p;
        self.last_brush_ms = start.elapsed().as_secs_f32() * 1000.0;
        self.changed();
    }

    // --- Slices

    fn slice_scale(&self, k: usize) -> f32 {
        if self.zoom[k] > 0.0 { return self.zoom[k]; }
        let (Some(vol), Some(r)) = (&self.scene.volume, self.panes[k].rect) else { return 0.3 };
        let (right, up) = Plane::ALL[k].axes();
        let extent = |d| { let (a, b) = vol.range(d); b - a };
        (extent(right) / r.width()).max(extent(up) / r.height())
    }

    /// World point at the centre of a slice view, at the slice's depth.
    fn slice_center(&self, k: usize) -> Vec3 {
        let c = self.scene.volume.as_ref().map_or(self.cursor, |v| v.corners().iter().sum::<Vec3>() / 8.0);
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        c + n * (self.cursor - c).dot(n) + right * self.pan[k].x + up * self.pan[k].y
    }

    pub fn slice_point(&self, k: usize, p: Vec2) -> Vec3 {
        let (right, up) = Plane::ALL[k].axes();
        let d = (p - size_of(self.panes[k].rect.unwrap()) / 2.0) * self.slice_scale(k);
        let p = self.slice_center(k) + right * d.x - up * d.y;
        let n = right.cross(up);
        p - n * p.dot(n) + n * self.cursor.dot(n) // stay exactly on the slice
    }

    pub fn slice_pixel(&self, k: usize, w: Vec3) -> Vec2 {
        let (right, up) = Plane::ALL[k].axes();
        let d = w - self.slice_center(k);
        size_of(self.panes[k].rect.unwrap()) / 2.0 + Vec2::new(d.dot(right), -d.dot(up)) / self.slice_scale(k)
    }

    pub fn step_slice(&mut self, k: usize, n: i32) {
        if let Some(vol) = &self.scene.volume { self.cursor = vol.stepped(Plane::ALL[k], self.cursor, n); self.redraw(); }
    }

    fn set_cursor(&mut self, p: Vec3) {
        self.cursor = self.scene.volume.as_ref().map_or(p, |v| v.clamped(p));
        self.redraw();
    }

    // --- Drawing

    fn draw(&mut self, k: usize, points_to_pixels: f32) {
        let Some(r) = self.panes[k].rect else { return };
        let size = [(r.width() * points_to_pixels).round() as u32, (r.height() * points_to_pixels).round() as u32].map(|s| s.clamp(16, 8192));
        if self.panes[k].target.as_ref().is_none_or(|t| t.size != size) {
            let t = self.gpu.target(size);
            let mut renderer = self.state.renderer.write();
            match self.panes[k].id {
                Some(id) => renderer.update_egui_texture_from_wgpu_texture(&self.state.device, &t.view, wgpu::FilterMode::Nearest, id),
                None => self.panes[k].id = Some(renderer.register_native_texture(&self.state.device, &t.view, wgpu::FilterMode::Nearest)),
            }
            self.panes[k].target = Some(t);
            self.panes[k].dirty = true;
        }
        if !std::mem::take(&mut self.panes[k].dirty) { return; }
        self.sync();
        if k == 3 { self.aim(); }
        let mut target = self.panes[k].target.take().unwrap();
        if k == 3 { self.draw_3d(&mut target); } else { self.draw_slice(k, &mut target); }
        self.panes[k].target = Some(target);
    }

    fn slice_quad(&self, k: usize) -> Option<[Vec3; 4]> {
        let vol = self.scene.volume.as_ref()?;
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        let ((a, b), (c, d)) = (vol.range(right), vol.range(up));
        let at = |x: f32, y: f32| right * x + up * y + n * self.cursor.dot(n);
        Some([at(a, c), at(b, c), at(b, d), at(a, d)])
    }

    pub fn draw_3d(&self, target: &mut Target) {
        let meshes: Vec<_> = self.scene.objects.iter().zip(&self.gpu_meshes).enumerate().filter(|(_, (o, _))| o.visible).map(|(i, (o, g))| {
            let lift = if self.selected == Some(i) { 0.18 } else { 0.0 };
            (g, o.pose, o.color.map(|c| c + (1.0 - c) * lift), self.look(i))
        }).collect();
        let quads: Vec<_> = if self.slices_in_3d { (0..3).filter_map(|k| self.slice_quad(k)).collect() } else { vec![] };
        let mut bounds = self.scene.bounds();
        if !quads.is_empty() { let v = self.scene.volume.as_ref().unwrap().corners(); bounds.1 = v.iter().fold(bounds.1, |r, c| r.max(c.distance(bounds.0))); }
        bounds.1 += 5.0;
        self.gpu.draw(target, &Frame {
            view_proj: self.cam.view_proj(self.view_size(), bounds), axes: [self.cam.rot * Vec3::X, self.cam.rot * Vec3::Y, self.cam.back()],
            meshes: &meshes, quads: &quads, lines: &[], line_width: 1.0, window: self.window, background: [0.17, 0.18, 0.20],
        });
    }

    fn draw_slice(&mut self, k: usize, target: &mut Target) {
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        let depth = self.cursor.dot(n);
        if self.contours[k].0 != Some((depth, self.epoch)) {
            let t = Instant::now();
            let mut lines = Vec::new();
            for o in self.scene.objects.iter().filter(|o| o.visible) {
                let c = o.color.map(|c| (c * 255.0) as u8);
                lines.extend(o.section(n, depth).into_iter().map(|[a, b]| Line { a, b, color: [c[0], c[1], c[2], 255] }));
            }
            self.contours[k] = (Some((depth, self.epoch)), lines);
            self.last_contour_ms = t.elapsed().as_secs_f32() * 1000.0;
        }
        let size = size_of(self.panes[k].rect.unwrap());
        let half = size * self.slice_scale(k) / 2.0;
        let c = self.slice_center(k);
        let view = Mat4::from_cols(right.extend(0.0), up.extend(0.0), n.extend(0.0), c.extend(1.0)).inverse();
        let quad = self.slice_quad(k);
        self.gpu.draw(target, &Frame {
            view_proj: glam::camera::rh::proj::directx::orthographic(-half.x, half.x, -half.y, half.y, -500.0, 500.0) * view, axes: [right, up, n], meshes: &[],
            quads: quad.as_slice(), lines: &self.contours[k].1, line_width: 1.4 * target.size[0] as f32 / size.x, window: self.window, background: [0.0; 3],
        });
    }

    // --- Handles

    /// (index 0-2 arrow, 3-5 ring; polyline in points)
    fn handles(&self) -> Vec<(usize, Vec<Vec2>)> {
        let Some(o) = self.selected.map(|i| &self.scene.objects[i]).filter(|o| !o.locked && o.visible && self.brush.is_none()) else { return vec![] };
        let (size, pivot) = (self.view_size(), o.pivot());
        let Some(c) = self.cam.project(pivot, size) else { return vec![] };
        let depth = if self.cam.ortho { 1.0 } else { (self.cam.eye() - pivot).dot(self.cam.back()) / self.cam.dist };
        let l = HANDLE * self.cam.mm_per_pixel(size) * depth;
        let mut out = Vec::new();
        for (i, (a, _)) in AXES.iter().enumerate() {
            if a.dot(self.cam.back()).abs() < 0.97 && let Some(p) = self.cam.project(pivot + *a * l, size) { out.push((i, vec![c, p])); }
            let (u, w) = a.any_orthonormal_pair();
            let at = |t: f32| (u * t.cos() + w * t.sin()) * l * 0.72;
            // Front half only, so the far side does not confuse the hand.
            let ring: Vec<_> = (0..=96).map(|t| at(t as f32 / 96.0 * std::f32::consts::TAU)).collect();
            let full = a.dot(self.cam.back()).abs() > 0.97;
            for run in ring.split(|d| !full && d.dot(self.cam.back()) < -0.02 * l) {
                if run.len() > 1 { out.push((3 + i, run.iter().filter_map(|d| self.cam.project(pivot + *d, size)).collect())); }
            }
        }
        out
    }

    fn handle_at(&self, p: Vec2) -> Option<usize> {
        self.handles().iter().flat_map(|(i, line)| line.windows(2).map(move |s| {
            let (d, w) = (s[1] - s[0], p - s[0]);
            (*i, (w - d * (w.dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)).length())
        })).filter(|(_, d)| *d < 8.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    fn start_grab(&mut self, kind: Kind, modal: bool, p: Vec2) {
        let Some(i) = self.selected else { self.notes = vec!["Choisissez d'abord un objet".into()]; return };
        let o = &self.scene.objects[i];
        if o.locked { self.notes = vec![format!("{} est verrouillé : ouvrez son cadenas pour le déplacer", o.name)]; return; }
        self.grab = Some(Grab::new(i, o.pose, o.pivot(), kind, modal, p));
    }

    fn apply_grab(&mut self, steps: bool) {
        let Some(g) = &self.grab else { return };
        let (q, t) = g.movement(&self.cam, self.view_size(), steps);
        self.scene.objects[g.object].pose = if q == Quat::IDENTITY && t == Vec3::ZERO { g.start } else { moved(g.start, g.pivot, q, t) };
        self.changed();
    }

    fn end_grab(&mut self, keep: bool) {
        let Some(g) = self.grab.take() else { return };
        if keep { self.scene.commit(g.object, g.start); } else { self.scene.objects[g.object].pose = g.start; }
        self.changed();
    }

    // --- Mouse and keyboard

    fn pane_at(&self, p: Pos2) -> Option<usize> { self.panes.iter().position(|q| q.rect.is_some_and(|r| r.contains(p))) }

    fn events(&mut self, ctx: &egui::Context) {
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        if self.brush.is_some() && (mods != self.mods || !events.is_empty()) { self.panes[3].dirty = true; }
        self.mods = mods;
        for e in events {
            match e {
                Event::PointerButton { pos, button, pressed: true, modifiers } => self.press(pos, button, modifiers),
                Event::PointerButton { button, pressed: false, .. } => self.release(button),
                Event::PointerMoved(p) => self.motion(v(p), mods),
                Event::MouseWheel { unit, delta, phase, source, modifiers } => self.wheel(unit, v(delta.to_pos2()), phase, source, modifiers),
                Event::Zoom(f) => match self.pane_at(self.pointer.to_array().into()) {
                    Some(3) => { self.anim = None; self.cam = self.cam.zoomed(f); self.panes[3].dirty = true; }
                    Some(k) => self.zoom_slice(k, f),
                    None => {}
                },
                Event::Text(t) => if let Some(g) = &mut self.grab {
                    g.typed.extend(t.chars().filter(|c| c.is_ascii_digit() || ".,-".contains(*c)));
                    self.apply_grab(mods.ctrl);
                },
                Event::Key { key, pressed: true, modifiers, .. } => self.key(key, modifiers),
                Event::ModifiersChanged(m) => if self.grab.is_some() { self.apply_grab(m.ctrl); },
                _ => {}
            }
        }
    }

    pub fn press(&mut self, pos: Pos2, button: B, m: Modifiers) {
        let Some(k) = self.pane_at(pos) else { return };
        self.pointer = v(pos);
        self.notes.clear();
        let p = v(pos) - v(self.panes[k].rect.unwrap().min);
        if self.grab.as_ref().is_some_and(|g| g.modal) && button != B::Middle {
            self.end_grab(button == B::Primary);
            return;
        }
        if self.resize.is_some() { self.end_resize(button == B::Primary); return; }
        if k == 3 {
            self.anim = None;
            if button == B::Primary && let Some(s) = self.stroke_at(p, m) { self.drag = Some(s); return; }
            self.drag = match button {
                B::Primary => match self.handle_at(p) {
                    Some(h) => {
                        let a = AXES[h % 3].0;
                        self.start_grab(if h < 3 { Kind::Move(Some(a)) } else { Kind::Turn(Some(a)) }, false, p);
                        Some(Drag::Handle)
                    }
                    None => Some(Drag::Press { from: p, shift: m.shift }),
                },
                B::Middle if m.shift => Some(Drag::Pan),
                B::Middle if m.ctrl => Some(Drag::Dolly),
                B::Middle => Some(Drag::Orbit { from: p, start: self.cam }),
                _ => None,
            };
        } else {
            self.drag = match (button, &self.drag) {
                (B::Primary, Some(Drag::Window)) | (B::Secondary, Some(Drag::Cross(_))) => Some(Drag::Scroll(k, 0.0)),
                (B::Primary, _) => { self.set_cursor(self.slice_point(k, p)); Some(Drag::Cross(k)) }
                (B::Secondary, _) => Some(Drag::Window),
                (B::Middle, _) => Some(Drag::SlicePan(k)),
                _ => None,
            };
        }
    }

    pub fn release(&mut self, button: B) {
        if button == B::Middle || self.grab.as_ref().is_none_or(|g| !g.modal) {
            match self.drag.take() {
                Some(Drag::Handle) => self.end_grab(true),
                Some(Drag::Stroke { object, .. }) => { self.scene.commit_stroke(object); self.redraw(); }
                Some(Drag::Press { from, shift }) => {
                    let (o, d) = self.cam.ray(from, self.view_size());
                    let hit = self.scene.pick(o, d).map(|h| h.0);
                    if !(shift && hit.is_none()) { self.selected = hit; }
                    self.panes[3].dirty = true;
                }
                _ => {}
            }
        }
    }

    pub fn motion(&mut self, at: Vec2, m: Modifiers) {
        let delta = at - std::mem::replace(&mut self.pointer, at);
        let size = self.view_size();
        let p = at - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min));
        if let (Some(d), Some(b)) = (&self.resize, self.brush) {
            let r = p.distance(d.centre);
            if d.strength { self.strength[b as usize] = (1.0 - (r - DIAL.0) / (DIAL.1 - DIAL.0)).clamp(0.0, 1.0); } else { self.brush_radius = r.clamp(3.0, 400.0); }
            return;
        }
        if let Some(Drag::Press { from, shift }) = self.drag && (p - from).length() > CLICK_MOVE {
            self.drag = Some(if shift { Drag::Pan } else { Drag::Orbit { from, start: self.cam } });
        }
        match self.drag {
            Some(Drag::Orbit { from, start }) => { self.cam = start.orbit(from, p, size); self.panes[3].dirty = true; }
            Some(Drag::Pan) => { self.cam = self.cam.panned(delta, size); self.panes[3].dirty = true; }
            Some(Drag::Dolly) => { self.cam = self.cam.zoomed((-delta.y * 0.006).exp()); self.panes[3].dirty = true; }
            Some(Drag::Cross(k)) => { let q = at - v(self.panes[k].rect.unwrap().min); self.set_cursor(self.slice_point(k, q)); }
            Some(Drag::Window) => {
                let s = self.window.0.max(50.0) / 300.0;
                self.window = ((self.window.0 + delta.x * s).max(1.0), self.window.1 + delta.y * s);
                self.redraw();
            }
            Some(Drag::Scroll(k, rest)) => {
                let rest = rest - delta.y / 3.0;
                if rest.trunc() != 0.0 { self.step_slice(k, rest.trunc() as i32); }
                self.drag = Some(Drag::Scroll(k, rest.fract()));
            }
            Some(Drag::SlicePan(k)) => { self.pan[k] += Vec2::new(-delta.x, delta.y) * self.slice_scale(k); self.panes[k].dirty = true; }
            Some(Drag::Handle) | None => if let Some(g) = &mut self.grab {
                g.drag(&self.cam, size, p, m.shift);
                self.apply_grab(m.ctrl);
            },
            Some(Drag::Press { .. }) => {}
            Some(mut s @ Drag::Stroke { .. }) => { self.stroke_to(&mut s, p); self.drag = Some(s); }
        }
    }

    fn zoom_slice(&mut self, k: usize, f: f32) { self.zoom[k] = (self.slice_scale(k) / f).clamp(0.01, 2.0); self.panes[k].dirty = true; }

    fn wheel(&mut self, unit: MouseWheelUnit, delta: Vec2, phase: TouchPhase, source: MouseWheelSource, m: Modifiers) {
        // After the fingers leave the trackpad, macOS keeps sending a dying movement: Blender ignores it, so do we.
        match phase {
            TouchPhase::Start => self.coasting = delta != Vec2::ZERO && self.ended.is_some_and(|t| t.elapsed().as_millis() < 60),
            TouchPhase::End | TouchPhase::Cancel => { self.ended = Some(Instant::now()); self.wheel_rest = 0.0; }
            _ => {}
        }
        if self.coasting || delta == Vec2::ZERO { return; }
        let Some(k) = self.pane_at(self.pointer.to_array().into()) else { return };
        let fingers = source == MouseWheelSource::Trackpad || (source == MouseWheelSource::Unknown && unit == MouseWheelUnit::Point);
        let notches = if unit == MouseWheelUnit::Point { delta.y / 40.0 } else { delta.y };
        if k == 3 {
            self.anim = None;
            let (size, p) = (self.view_size(), self.pointer - v(self.panes[3].rect.unwrap().min));
            self.cam = match (fingers, m) {
                (true, m) if m.ctrl || m.command => self.cam.zoomed((delta.y * 0.01).exp()),
                (true, m) if m.shift => self.cam.panned(delta, size),
                (true, _) => self.cam.orbit(p, p + delta, size),
                (false, _) => self.cam.zoomed(1.2f32.powf(notches)),
            };
            self.panes[3].dirty = true;
        } else if m.ctrl || m.command {
            self.zoom_slice(k, if fingers { (delta.y * 0.01).exp() } else { 1.2f32.powf(notches) });
        } else {
            self.wheel_rest += if fingers { delta.y / TRACKPAD_PER_SLICE } else if notches.abs() < 1.0 { notches.signum() } else { notches };
            let n = self.wheel_rest.trunc();
            self.wheel_rest -= n;
            if n != 0.0 { self.step_slice(k, n as i32); }
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) {
        if key == Key::Z && (m.command || m.ctrl) {
            if self.grab.is_some() { self.end_grab(false); } else { self.scene.undo(m.shift); self.changed(); }
            return;
        }
        if let Some(g) = &mut self.grab {
            let axis = |g: &mut Grab, a| { let k = if matches!(g.kind, Kind::Move(_)) { Kind::Move(Some(a)) } else { Kind::Turn(Some(a)) }; g.restart(k); };
            match key {
                Key::X => axis(g, Vec3::X),
                Key::Y => axis(g, Vec3::Y),
                Key::Z => axis(g, Vec3::Z),
                Key::G => g.restart(Kind::Move(None)),
                Key::R => g.restart(Kind::Turn(None)),
                Key::Backspace => { g.typed.pop(); }
                Key::Enter => return self.end_grab(true),
                Key::Escape => return self.end_grab(false),
                _ => return,
            }
            return self.apply_grab(m.ctrl);
        }
        if matches!(self.drag, Some(Drag::Stroke { .. })) { return; }
        let size = self.view_size();
        let p = self.pointer - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min));
        if self.brush.is_some() {
            match key {
                Key::Escape | Key::Enter if self.resize.is_some() => return self.end_resize(key == Key::Enter),
                Key::Escape => { self.brush = None; return; }
                // The circle appears with its edge under the mouse, like Blender: pull to enlarge.
                Key::F if m.shift => {
                    // Like Blender: towards the centre = stronger.
                    let s = self.strength[self.brush.unwrap() as usize];
                    self.resize = Some(Dial { centre: p - Vec2::X * (DIAL.0 + (1.0 - s) * (DIAL.1 - DIAL.0)), before: s, strength: true });
                    return;
                }
                Key::F => { self.resize = Some(Dial { centre: p - Vec2::X * self.brush_radius, before: self.brush_radius, strength: false }); return; }
                Key::OpenBracket => { self.brush_radius = (self.brush_radius / 1.15).max(3.0); return; }
                Key::CloseBracket => { self.brush_radius = (self.brush_radius * 1.15).min(400.0); return; }
                Key::M if m.alt => return self.set_masks(|_| 0.0),
                Key::I if m.ctrl || m.command => return self.set_masks(|m| 1.0 - m),
                Key::G | Key::R => return,
                _ => {}
            }
        }
        if key == Key::W { self.wire = !self.wire; self.panes[3].dirty = true; return; }
        let base = self.anim.map_or(self.cam, |a| a.1);
        let turn = |x: f32, y: f32| base.turned(Quat::from_rotation_y(y.to_radians()) * Quat::from_rotation_x(x.to_radians()));
        let other = m.ctrl || m.command;
        let to = match key {
            Key::Num1 => base.axis(if other { Axis::Back } else { Axis::Front }),
            Key::Num3 => base.axis(if other { Axis::Left } else { Axis::Right }),
            Key::Num7 => base.axis(if other { Axis::Bottom } else { Axis::Top }),
            Key::Num9 => base.turned(Quat::from_rotation_y(std::f32::consts::PI)),
            Key::Num4 => turn(0.0, -15.0),
            Key::Num6 => turn(0.0, 15.0),
            Key::Num8 => turn(-15.0, 0.0),
            Key::Num2 => turn(15.0, 0.0),
            Key::Num5 => { self.cam.ortho = !self.cam.ortho; self.cam.auto_ortho = false; self.anim = None; self.panes[3].dirty = true; return; }
            Key::Home => base.framed(self.scene.bounds(), size),
            Key::Period => {
                let Some(o) = self.selected.map(|i| &self.scene.objects[i]) else { return };
                base.framed((o.pivot(), (o.mesh.max - o.mesh.min).length() / 2.0), size)
            }
            Key::C => {
                let (o, d) = self.cam.ray(p, size);
                Camera { center: self.scene.pick(o, d).map_or_else(|| self.cam.at_center_depth(p, size), |h| h.1), ..base }
            }
            Key::G => return self.start_grab(Kind::Move(None), true, p),
            Key::R => return self.start_grab(Kind::Turn(None), true, p),
            _ => return,
        };
        self.go(to);
    }

    fn end_resize(&mut self, keep: bool) {
        let (Some(d), Some(b)) = (self.resize.take(), self.brush) else { return };
        if !keep { if d.strength { self.strength[b as usize] = d.before; } else { self.brush_radius = d.before; } }
        self.panes[3].dirty = true;
    }

    // --- Overlays

    fn overlay_slice(&self, ui: &egui::Ui, k: usize) {
        let r = self.panes[k].rect.unwrap();
        let paint = ui.painter().with_clip_rect(r);
        let plane = Plane::ALL[k];
        let text = |at: Pos2, a: Align2, s: String, c: Color32| { paint.text(at + vec2(1.0, 1.0), a, &s, FontId::proportional(12.0), Color32::BLACK); paint.text(at, a, s, FontId::proportional(12.0), c); };
        let c = r.min + egui::Vec2::from(self.slice_pixel(k, self.cursor).to_array());
        let line = Stroke::new(1.0, Color32::from_rgba_unmultiplied(80, 200, 255, 130));
        for (a, b) in [(pos2(r.left(), c.y), pos2(c.x - 9.0, c.y)), (pos2(c.x + 9.0, c.y), pos2(r.right(), c.y)), (pos2(c.x, r.top()), pos2(c.x, c.y - 9.0)), (pos2(c.x, c.y + 9.0), pos2(c.x, r.bottom()))] { paint.line_segment([a, b], line); }
        let l = plane.letters();
        for (at, a, s) in [(r.left_center() + vec2(5.0, 0.0), Align2::LEFT_CENTER, l[0]), (r.right_center() - vec2(5.0, 0.0), Align2::RIGHT_CENTER, l[1]), (r.center_bottom() - vec2(0.0, 4.0), Align2::CENTER_BOTTOM, l[2]), (r.center_top() + vec2(0.0, 4.0), Align2::CENTER_TOP, l[3])] { text(at, a, s.into(), Color32::from_rgb(255, 210, 90)); }
        if let Some(vol) = &self.scene.volume {
            let (i, n) = vol.index(plane, self.cursor);
            text(r.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, format!("{}  {i} / {n}", plane.name()), Color32::WHITE);
            if self.pane_at(self.pointer.to_array().into()) == Some(k) && let Some(g) = vol.sample(self.slice_point(k, self.pointer - v(r.min))) {
                text(r.left_bottom() + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, format!("gris {g:.0}   F {:.0} / N {:.0}", self.window.0, self.window.1), Color32::LIGHT_GRAY);
            }
        } else { text(r.center(), Align2::CENTER_CENTER, "Pas de CBCT".into(), Color32::GRAY); }
    }

    fn overlay_3d(&self, ui: &egui::Ui) {
        let r = self.panes[3].rect.unwrap();
        let paint = ui.painter().with_clip_rect(r);
        let at = |p: Vec2| r.min + egui::Vec2::from(p.to_array());
        let hot = if self.grab.is_none() { self.handle_at(self.pointer - v(r.min)) } else { None };
        if self.grab.as_ref().is_none_or(|g| !g.modal) {
            for (i, line) in self.handles() {
                let c = if hot == Some(i) { Color32::from_rgb(255, 235, 120) } else { AXES[i % 3].1 };
                let points: Vec<_> = line.iter().map(|p| at(*p)).collect();
                if i < 3 { paint.arrow(points[0], points[1] - points[0], Stroke::new(3.0, c)); } else { paint.add(egui::Shape::line(points, Stroke::new(2.5, c))); }
            }
        }
        if let Some(b) = self.brush {
            let color = match b { Brush::Smooth => Color32::from_rgb(120, 200, 255), Brush::Inflate => Color32::from_rgb(255, 150, 110), Brush::Mask => Color32::from_gray(230) };
            let label = |c: Pos2, t: String| { paint.text(c + vec2(1.0, 1.0), Align2::CENTER_CENTER, &t, FontId::proportional(17.0), Color32::BLACK); paint.text(c, Align2::CENTER_CENTER, t, FontId::proportional(17.0), Color32::WHITE); };
            if let Some(d) = &self.resize {
                let c = at(d.centre);
                if d.strength {
                    let s = self.strength[b as usize];
                    paint.circle_filled(c, DIAL.1, Color32::from_black_alpha(70));
                    paint.circle_filled(c, DIAL.0 + (1.0 - s) * (DIAL.1 - DIAL.0), color.gamma_multiply(0.15 + 0.6 * s));
                    for r in [DIAL.0, DIAL.1] { paint.circle_stroke(c, r, Stroke::new(1.0, Color32::from_white_alpha(120))); }
                    label(c, format!("Force {s:.2}").replace('.', ","));
                } else {
                    paint.circle_stroke(c, self.brush_radius, Stroke::new(1.5, color));
                    label(c, format!("{:.1} mm", 2.0 * self.zone.map_or(self.brush_radius * self.cam.mm_per_pixel(self.view_size()), |z| z.radius)).replace('.', ","));
                }
            } else {
                // On the copy the region itself is drawn on the surface; elsewhere, a plain thin circle.
                let c = self.pointer - v(r.min);
                if self.zone.is_some() { paint.circle_filled(at(c), 2.0, Color32::WHITE); }
                else if self.drag.is_none() && Rect::from_min_size(Pos2::ZERO, r.size()).contains(pos2(c.x, c.y)) { paint.circle_stroke(at(c), self.brush_radius, Stroke::new(1.0, Color32::from_gray(130))); }
            }
        }
        if let Some(g) = &self.grab {
            let o = &self.scene.objects[g.object];
            let (q, _) = g.movement(&self.cam, self.view_size(), false);
            let angle = q.to_axis_angle().1.to_degrees();
            let text = if matches!(g.kind, Kind::Turn(_)) { format!("{angle:.1}°").replace('.', ",") } else { words(o.pivot() - g.pivot) };
            if let Some(c) = self.cam.project(o.pivot(), self.view_size()) {
                paint.text(at(c) + vec2(14.0, -HANDLE - 12.0), Align2::LEFT_BOTTOM, if g.typed.is_empty() { text } else { format!("{text}   [{}]", g.typed) }, FontId::proportional(17.0), Color32::from_rgb(255, 235, 120));
            }
        }
        let name = if self.cam.ortho { "Orthographique" } else { "Perspective" };
        paint.text(r.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, name, FontId::proportional(13.0), Color32::LIGHT_GRAY);
        for (i, n) in self.notes.iter().rev().take(6).enumerate() {
            paint.text(r.center_top() + vec2(0.0, 8.0 + 20.0 * i as f32), Align2::CENTER_TOP, n, FontId::proportional(15.0), Color32::from_rgb(255, 170, 90));
        }
        if self.loader.pending > 0 { paint.text(r.center(), Align2::CENTER_CENTER, "Lecture du cas…", FontId::proportional(20.0), Color32::WHITE); }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        ui.heading("Objets");
        let mut dirty = false;
        for i in 0..self.scene.objects.len() {
            let chosen = self.selected == Some(i);
            let o = &mut self.scene.objects[i];
            ui.horizontal(|ui| {
                dirty |= ui.checkbox(&mut o.visible, "").on_hover_text("Montrer ou cacher").changed();
                let c = o.color.map(|c| (c * 255.0) as u8);
                if padlock(ui, o.locked).clicked() { o.locked = !o.locked; dirty = true; }
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 5.0, Color32::from_rgb(c[0], c[1], c[2]));
                if ui.add(egui::Button::selectable(chosen, &o.name).truncate()).on_hover_text(&o.name).clicked() { self.selected = Some(i); dirty = true; }
            });
        }
        ui.separator();
        ui.heading("Sculpture");
        if ui.button("Copier pour sculpter").on_hover_text("Fait une copie libre de l'objet choisi et cache l'original, qui reste intact").clicked() { let c = ui.ctx().clone(); self.copy_selected(&c); }
        if self.selected.is_some_and(|i| self.scene.objects[i].sculpt.is_some()) {
            ui.horizontal(|ui| for (name, b, help) in [("Lisser", Brush::Smooth, "Adoucit la surface"), ("Gonfler", Brush::Inflate, "Pousse la surface vers l'extérieur ; Ctrl : dégonfle"), ("Masque", Brush::Mask, "Protège ce qui est peint, en foncé ; Ctrl : efface")] {
                if ui.selectable_label(self.brush == Some(b), name).on_hover_text(help).clicked() { self.brush = if self.brush == Some(b) { None } else { Some(b) }; }
            });
            if let Some(b) = self.brush {
                let mm = 2.0 * self.brush_radius * self.cam.mm_per_pixel(self.view_size());
                ui.add(egui::Slider::new(&mut self.brush_radius, 3.0..=400.0).logarithmic(true).show_value(false).text(format!("Taille : {mm:.1} mm").replace('.', ",")));
                ui.add(egui::Slider::new(&mut self.strength[b as usize], 0.0..=1.0).fixed_decimals(2).text("Force"));
                ui.horizontal(|ui| {
                    ui.label("Zone");
                    dirty |= ui.selectable_value(&mut self.surface, false, "Sphère").on_hover_text("Comme Blender : tout ce qui est dans la boule, l'autre face d'une paroi mince comprise").changed();
                    dirty |= ui.selectable_value(&mut self.surface, true, "Surface").on_hover_text("Comme Meshmixer : suit la surface sous la souris, sans traverser une paroi mince").changed();
                });
            }
            ui.horizontal(|ui| {
                if ui.button("Effacer le masque").clicked() { self.set_masks(|_| 0.0); }
                if ui.button("Inverser").clicked() { self.set_masks(|m| 1.0 - m); }
            });
        }
        ui.separator();
        if self.state.device.features().contains(crate::gpu::FEATURES) {
            dirty |= ui.checkbox(&mut self.wire, "Montrer le maillage (W)").on_hover_text("Arêtes des triangles, et sommets quand on s'approche").changed();
        } else { ui.label("Maillage : non offert par cette carte graphique"); }
        dirty |= ui.checkbox(&mut self.slices_in_3d, "Coupes dans la vue 3D").changed();
        ui.checkbox(&mut self.spin, "Tourner sans arrêt (fluidité)");
        ui.separator();
        ui.horizontal(|ui| for (name, axis) in [("Face", Axis::Front), ("Profil D", Axis::Left), ("Profil G", Axis::Right)] { if ui.button(name).clicked() { self.go(self.cam.axis(axis)); } });
        ui.horizontal(|ui| for (name, axis) in [("Sous-mentale", Axis::Bottom), ("Vertex", Axis::Top)] { if ui.button(name).clicked() { self.go(self.cam.axis(axis)); } });
        ui.horizontal(|ui| {
            if ui.button("Annuler").clicked() { self.scene.undo(false); dirty = true; }
            if ui.button("Refaire").clicked() { self.scene.undo(true); dirty = true; }
        });
        ui.separator();
        let n: usize = self.scene.objects.iter().filter(|o| o.visible).map(|o| o.mesh.tris().len()).sum();
        ui.label(format!("{:.2} millions de triangles", n as f32 / 1e6).replace('.', ","));
        if self.wire && let Some(o) = self.selected.map(|i| &self.scene.objects[i]) {
            let k = |n: usize| format!("{:.0} 000", (n as f32 / 1000.0).round());
            ui.label(format!("{} : {} sommets, {} faces", o.name, k(o.mesh.verts().len()), k(o.mesh.tris().len())));
        }
        ui.label(format!("{:.0} images/s   contours {:.1} ms", 1.0 / ui.input(|i| i.stable_dt).max(1e-3), self.last_contour_ms).replace('.', ","));
        if self.brush.is_some() { ui.label(format!("pinceau {:.1} ms", self.last_brush_ms).replace('.', ",")); }
        ui.label(match self.cut_ok { None => "Moteur de coupe : essai en cours", Some(true) => "Moteur de coupe : prêt", Some(false) => "Moteur de coupe : ERREUR, ne pas s'y fier" });
        ui.label(&self.card);
        if dirty { self.changed(); }
    }
}

/// A few cuts whose volume is known exactly: sines near 0, 90, 180 degrees, a cone, a turned drill.
fn cut_works() -> bool {
    use manifold3d::Manifold;
    let area = |r: f64, n: f64| 0.5 * n * r * r * (std::f64::consts::TAU / n).sin();
    let block = Manifold::cube(20.0, 20.0, 10.0, true);
    let drill = Manifold::cylinder(30.0, 3.0, 3.0, 64, true);
    let turned = Manifold::cube(10.0, 40.0, 20.0, true).difference(&drill.rotate(90.0, 0.0, 0.0).rotate(0.0, 0.0, 90.0));
    let cases = [
        ("foret", drill.volume(), area(3.0, 64.0) * 30.0),
        ("percé", block.difference(&drill).volume(), 4000.0 - area(3.0, 64.0) * 10.0),
        ("commun", block.intersection(&drill).volume(), area(3.0, 64.0) * 10.0),
        ("cône", Manifold::cylinder(12.0, 4.0, 0.0, 32, false).volume(), area(4.0, 32.0) * 4.0),
        ("percé de côté", turned.volume(), 8000.0 - area(3.0, 64.0) * 10.0),
    ];
    let mut ok = true;
    for (name, got, want) in cases { if (got - want).abs() > 1e-3 { ok = false; crate::report(&format!("COUPE FAUSSE, {name} : {got} au lieu de {want}")); } }
    ok
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) { crate::essai::inject(self, ctx, raw); }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive();
        if let Ok(ok) = self.cut.try_recv() { self.cut_ok = Some(ok); }
        if !self.started && !self.scene.objects.is_empty() && self.cut_ok.is_some() {
            self.started = true;
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
            crate::report(&format!("prêt {ms} ; coupe juste : {} ; {}", self.cut_ok.unwrap(), self.card));
        }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let c = ctx.clone();
            self.loader.open(f.path().into(), move || c.request_repaint());
        }
        self.events(&ctx);
        if let Some((a, b, t)) = self.anim {
            let k = t.elapsed().as_secs_f32() / SMOOTH;
            self.cam = Camera::mix(&a, &b, k);
            if k >= 1.0 { self.anim = None; }
            self.panes[3].dirty = true;
            ctx.request_repaint();
        }
        if self.spin {
            self.cam = self.cam.turned(Quat::from_rotation_y(-0.012));
            self.panes[3].dirty = true;
            ctx.request_repaint();
        }

        egui::Panel::bottom("aide").show(ui, |ui| {
            let slice = self.pane_at(self.pointer.to_array().into()).is_some_and(|k| k < 3);
            ui.label(if self.grab.is_some() { "X Y Z : axe   ·   chiffres : valeur exacte   ·   Shift : précis   ·   Ctrl : par crans   ·   clic ou Entrée : accepter   ·   Échap : annuler" }
                else if self.brush.is_some() && !slice { "Glisser sur la copie : sculpter   ·   Shift : lisser   ·   Ctrl : inverser   ·   F : taille   ·   Shift + F : force   ·   W : maillage   ·   Cmd+Z : annuler   ·   deux doigts ou bouton du milieu : tourner   ·   Échap : ranger le pinceau" }
                else if slice { "Molette ou deux doigts : coupe suivante   ·   glisser : viseur   ·   glisser à droite : contraste   ·   gauche + droite : défiler   ·   Ctrl + molette : zoom   ·   bouton du milieu : déplacer" }
                else { "Glisser : tourner   ·   Shift + glisser : déplacer la vue   ·   molette ou pincer : zoom   ·   C : centrer   ·   1 3 7 : vues   ·   5 : perspective   ·   clic : choisir   ·   G R : bouger, tourner l'objet" });
        });
        egui::Panel::right("objets").exact_size(250.0).show(ui, |ui| self.list(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let (w, h, gap) = ((all.width() * 0.27).round(), all.height() / 3.0, 2.0);
            let mut rects: [Rect; 4] = std::array::from_fn(|k| Rect::from_min_size(all.min + vec2(0.0, h * k as f32), vec2(w - gap, h - gap)));
            rects[3] = Rect::from_min_max(all.min + vec2(w, 0.0), all.max);
            for (k, r) in rects.into_iter().enumerate() {
                if self.panes[k].rect != Some(r) { self.panes[k].rect = Some(r); self.panes[k].dirty = true; }
                self.draw(k, ctx.pixels_per_point());
                ui.allocate_rect(r, Sense::hover());
                if let Some(id) = self.panes[k].id { ui.painter().image(id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                if k < 3 { self.overlay_slice(ui, k); }
            }
            self.overlay_3d(ui);
        });
        crate::essai::after(self, &ctx);
    }
}

fn padlock(ui: &mut egui::Ui, locked: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::click());
    let color = if locked { Color32::from_gray(190) } else { Color32::from_rgb(120, 220, 120) };
    let body = Rect::from_center_size(r.center() + vec2(0.0, 3.0), vec2(11.0, 8.0));
    ui.painter().rect_filled(body, 1.5, color);
    let (l, t) = (body.left() + 2.0, body.top());
    let right = if locked { t } else { t - 3.5 }; // open shackle
    let shackle = vec![pos2(l, t), pos2(l, t - 4.0), pos2(l + 1.5, t - 6.0), pos2(l + 5.5, t - 6.0), pos2(l + 7.0, t - 4.0), pos2(l + 7.0, right)];
    ui.painter().add(egui::Shape::line(shackle, Stroke::new(1.6, color)));
    response.on_hover_text(if locked { "Verrouillé : ne bouge pas. Cliquer pour ouvrir" } else { "Peut bouger. Cliquer pour verrouiller" })
}

pub fn untouched(a: Affine3A) -> bool { a == Affine3A::IDENTITY }
