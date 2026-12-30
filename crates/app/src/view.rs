//! The 3D view and the three slices: every mouse and keyboard gesture (Blender's), and the drawing.
use crate::app::{App, Section, Zone};
use crate::camera::{Axis, Camera};
use crate::gpu::{Draw, FEATURES, Frame, Line, Look, NO_CLIP, Target};
use crate::grab::{Grab, Grabbed, Kind, words};
use crate::tools::{self, Hit, Spot, Tool};
use crate::workshop::Pick;
use eframe::egui::{self, Align2, Color32, Event, FontId, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton as B, Pos2, Rect, Sense, Stroke, TouchPhase, pos2, vec2};
use eframe::egui_wgpu::wgpu;
use kernel::glam::{Affine3A, DAffine3, DQuat, Mat4, Quat, Vec2, Vec3};
use kernel::sculpt::{Brush, Reach};
use kernel::volume::Plane;
use plan::case::{Id, Object, Role};
use plan::movement::{self, Preset};
use std::time::Instant;

const CLICK_MOVE: f32 = 4.0; // points: farther, a click is a drag
/// Closer than this to the condyle (mm) the hand would have no lever.
const HOLD: f32 = 10.0;
const HANDLE: f32 = 90.0; // points: length of the arrows
const TRACKPAD_PER_SLICE: f32 = 6.0;
const COLORS: [Color32; 3] = [Color32::from_rgb(235, 80, 80), Color32::from_rgb(110, 200, 80), Color32::from_rgb(85, 140, 250)];
/// Handle axes of an ordinary object: patient's left, anterior, superior.
const AXES: [Vec3; 3] = [Vec3::X, Vec3::NEG_Y, Vec3::Z];

/// Blender's radial control for a strength, in points: outer circle = 0, inner = 1.
const DIAL: (f32, f32) = (35.0, 200.0);

/// F or Shift + F: the mouse sets the size or the strength around a fixed centre.
pub struct Dial { centre: Vec2, before: f32, strength: bool }

/// mm: a slice shows the landmarks this close to it.
const SLICE_MARK: f32 = 1.0;

#[derive(Clone)]
pub enum Drag {
    Press { from: Vec2, shift: bool },
    Orbit { from: Vec2, start: Camera },
    Pan,
    Dolly,
    Handle,
    /// A placed point sliding on the surfaces.
    Spot(Spot),
    Cross(usize),
    /// A landmark sliding in a slice.
    SliceMark(usize, &'static str),
    Window,
    Scroll(usize, f32),
    SlicePan(usize),
    /// `left`: distance still to travel before the next dab, in points.
    /// `held`: the place Grab took hold of.
    Stroke { brush: Brush, invert: bool, radius: f32, last: Vec2, left: f32, held: Option<Vec3> },
    /// A loop drawn around a zone, a line drawn across a part.
    Lasso(Vec<Vec2>),
    Line(Vec2),
}

/// One view in the place of all four.
#[derive(Default)]
pub struct Full {
    pub pane: Option<usize>,
    /// What its zoom was multiplied by, to show the same thing larger. 0: not done yet.
    pub by: f32,
    /// The press under way: where, whether it ends a double click, the crosshair and the chosen object before the first one.
    down: Option<(Vec2, bool, (Vec3, Option<Id>))>,
    last: Option<(Instant, Vec2, (Vec3, Option<Id>))>,
}
pub const DOUBLE_CLICK: u128 = 450; // ms

/// What can be moved by hand now: whom, pivot, axes, and whether it may slide.
struct Movable { id: Id, pivot: Vec3, axes: [Vec3; 3], slides: bool }

fn v(p: Pos2) -> Vec2 { Vec2::new(p.x, p.y) }
fn size_of(r: Rect) -> Vec2 { Vec2::new(r.width(), r.height()) }
fn pose(o: &Object) -> Affine3A { Affine3A::from_mat4(o.pose.as_affine3().into()) }

impl App {
    pub fn view_size(&self) -> Vec2 { self.panes[3].rect.map_or(Vec2::splat(500.0), size_of) }

    /// Centre and radius of everything drawn.
    pub fn bounds(&self) -> (Vec3, f32) {
        if self.ui.more.print.open { return crate::print::bounds(self); }
        let mut b = (Vec3::MAX, Vec3::MIN);
        for o in self.case().objects.iter().filter(|o| o.visible && !o.mesh.is_empty()) {
            for k in 0..8 {
                let p = o.world(Vec3::new([o.mesh.min.x, o.mesh.max.x][k & 1], [o.mesh.min.y, o.mesh.max.y][k >> 1 & 1], [o.mesh.min.z, o.mesh.max.z][k >> 2])).as_vec3();
                b = (b.0.min(p), b.1.max(p));
            }
        }
        if b.0.x > b.1.x { match &self.case().scan { Some(v) => for p in v.corners() { b = (b.0.min(p), b.1.max(p)); }, None => return (Vec3::ZERO, 100.0) } }
        ((b.0 + b.1) / 2.0, ((b.1 - b.0).length() / 2.0).max(1.0))
    }

    /// First visible surface along a ray, among the objects kept.
    pub fn pick_where(&self, (o, d): (Vec3, Vec3), keep: impl Fn(&Object) -> bool) -> Option<Hit> {
        let clip = self.decor.clip;
        self.shown().objects.iter().filter(|x| x.visible && !x.mesh.is_empty() && keep(x)).filter_map(|x| {
            let inv = x.pose.inverse();
            let (lo, ld) = (inv.transform_point3(o.as_dvec3()).as_vec3(), inv.transform_vector3(d.as_dvec3()).as_vec3());
            // What the section hides cannot be clicked.
            let (t, tri) = if clip == NO_CLIP { x.mesh.hit(lo, ld)? } else {
                x.mesh.crossings(lo, ld).into_iter().filter(|(t, _)| { let p = o + d * *t; clip.iter().all(|c| p.dot(c.truncate()) <= c.w) }).min_by(|a, b| a.0.total_cmp(&b.0))?
            };
            let at = (o + d * t).as_dvec3();
            let normal = x.pose.transform_vector3(x.mesh.face_normal(tri).as_dvec3()).normalize_or_zero();
            Some((t, Hit { object: x.id, at, normal: if normal.dot(d.as_dvec3()) > 0.0 { -normal } else { normal }, view: d.as_dvec3(), tri }))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }
    /// On the bone a cut goes through; for a BSSO, on its own side only: a click in front of one ramus lands on the other.
    pub fn pick_cut(&self, ray: (Vec3, Vec3), k: plan::ortho::Kind) -> Option<Hit> {
        let b = plan::ortho::bone_for(self.case(), k)?;
        if !k.split() { return self.pick_where(ray, |o| o.id == b.id); }
        let left = self.case().axes()[0] * if k == plan::ortho::Kind::BssoL { 1.0 } else { -1.0 };
        let inv = b.pose.inverse();
        let (o, d) = (inv.transform_point3(ray.0.as_dvec3()).as_vec3(), inv.transform_vector3(ray.1.as_dvec3()).as_vec3());
        let at = |t: f32| (ray.0 + ray.1 * t).as_dvec3();
        let (t, tri) = b.mesh.crossings(o, d).into_iter().filter(|c| (at(c.0) - b.center()).dot(left) > 0.0).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let normal = b.pose.transform_vector3(b.mesh.face_normal(tri).as_dvec3()).normalize_or_zero();
        Some(Hit { object: b.id, at: at(t), normal: if normal.dot(ray.1.as_dvec3()) > 0.0 { -normal } else { normal }, view: ray.1.as_dvec3(), tri })
    }
    pub fn pick(&self, p: Vec2) -> Option<Hit> { self.pick_where(self.cam.ray(p, self.view_size()), |_| true) }

    // --- Sculpting

    /// The brush can start here: the sculpted object is the first surface under the mouse.
    fn stroke_at(&mut self, p: Vec2, m: Modifiers) -> Option<Drag> {
        let brush = self.brush?;
        let id = self.session.as_ref()?.id;
        let ray = self.cam.ray(p, self.view_size());
        let (t, _) = self.sculpt_hit(ray, false)?;
        if let Some(h) = self.pick_where(ray, |o| o.id != id && o.color[3] > 0.99) && ((h.at.as_vec3() - ray.0).dot(ray.1)) < t { return None; }
        let brush = if m.shift && self.session.as_ref()?.paint.is_none() { Brush::Smooth } else { brush };
        let mut s = Drag::Stroke { brush, invert: m.ctrl && !matches!(brush, Brush::Smooth | Brush::Grab), radius: self.brush_mm(ray.0 + ray.1 * t), last: p, left: 0.0, held: None };
        self.stroke_to(&mut s, p);
        Some(s)
    }

    fn sculpt_hit(&self, (o, d): (Vec3, Vec3), at_start: bool) -> Option<(f32, u32)> {
        let s = self.session.as_ref()?;
        let inv = pose(self.case().get(s.id)?).inverse();
        s.sculpt.hit(inv.transform_point3(o), inv.transform_vector3(d), at_start)
    }

    fn brush_mm(&self, at: Vec3) -> f32 {
        let depth = if self.cam.ortho { 1.0 } else { (self.cam.eye() - at).dot(self.cam.back()) / self.cam.dist };
        self.brush_radius * self.cam.mm_per_pixel(self.view_size()) * depth
    }

    /// The brush a click would use now.
    pub fn active_brush(&self) -> Option<Brush> {
        if let Some(Drag::Stroke { brush, .. }) = self.drag { return Some(brush); }
        self.brush.map(|b| if self.mods.shift && self.resize.is_none() && self.session.as_ref().is_some_and(|s| s.paint.is_none()) { Brush::Smooth } else { b })
    }

    /// Find the region the brush would touch, exactly as a dab does, and show it on the surface.
    fn aim(&mut self) {
        let before = self.zone.take();
        if let (Some(brush), Some(r)) = (self.active_brush().filter(|b| *b != Brush::Mask || self.ui.more.shop.pick == Pick::Brush), self.panes[3].rect) {
            let p = self.resize.as_ref().map_or(self.pointer - v(r.min), |d| d.centre);
            let size = size_of(r);
            let ray = self.cam.ray(p, size);
            let stroke = if let Some(Drag::Stroke { radius, .. }) = self.drag { Some(radius) } else { None };
            let free = stroke.is_some() || (self.drag.is_none() && p.cmpge(Vec2::ZERO).all() && p.cmplt(size).all());
            let at_start = stroke.is_some() && !brush.follows();
            if free && let Some((t, tri)) = self.sculpt_hit(ray, at_start) {
                let radius = stroke.unwrap_or_else(|| self.brush_mm(ray.0 + ray.1 * t));
                let inv = pose(self.case().get(self.session.as_ref().unwrap().id).unwrap()).inverse();
                let centre = inv.transform_point3(ray.0 + ray.1 * t);
                self.zone = Some(Zone { centre, radius });
                if self.surface_reach {
                    let s = self.session.as_mut().unwrap();
                    let runs = s.sculpt.show(Some((centre, tri, radius)), at_start);
                    self.gpu.update_zone(&s.gpu, &s.sculpt, &runs);
                }
            }
        }
        if before.is_some() && self.zone.is_none() && let Some(s) = &mut self.session {
            let runs = s.sculpt.show(None, false);
            self.gpu.update_zone(&s.gpu, &s.sculpt, &runs);
        }
    }

    fn look(&self, id: Id) -> Look {
        let mut l = Look { mode: [0.0, 0.0, self.show.wire as u8 as f32, 0.0], ..Default::default() };
        if let Some(p) = self.session.as_ref().filter(|s| s.id == id).and_then(|s| s.paint) { l.paint = p.color(); }
        if let (Some(z), Some(b)) = (self.zone.filter(|_| self.session.as_ref().is_some_and(|s| s.id == id)), self.active_brush()) {
            let [r, g, bl] = match b { Brush::Smooth => [0.25, 0.60, 1.0], Brush::Inflate => [1.0, 0.42, 0.20], Brush::Mask => [0.15, 0.15, 0.20], Brush::Flatten => [0.95, 0.85, 0.25], Brush::Clay => [0.35, 0.85, 0.40], Brush::Grab => [0.75, 0.45, 1.0] };
            l.ball = z.centre.extend(z.radius).into();
            l.tint = [r, g, bl, self.strength[b as usize]];
            if l.paint[3] > 0.0 { l.tint = [l.paint[0], l.paint[1], l.paint[2], 0.5]; }
            (l.mode[0], l.mode[1]) = (if self.surface_reach { 2.0 } else { 1.0 }, b.hardness());
        }
        l
    }

    /// Dabs at regular steps along the mouse path, each one on the surface.
    fn stroke_to(&mut self, s: &mut Drag, p: Vec2) {
        let Drag::Stroke { brush, invert, radius, last, left, held } = s else { return };
        let size = self.view_size();
        let step = (2.0 * self.brush_radius * brush.spacing()).max(0.5);
        let strength = self.strength[*brush as usize];
        if *brush == Brush::Grab {
            let ray = self.cam.ray(p, size);
            let Some(inv) = self.session.as_ref().and_then(|s| self.case().get(s.id)).map(|o| pose(o).inverse()) else { return };
            if let Some(from) = *held {
                // The surface follows the mouse in the plane of the screen, at its own depth.
                let n = self.cam.back();
                let to = ray.0 + ray.1 * ((from - ray.0).dot(n) / ray.1.dot(n));
                self.session.as_mut().unwrap().sculpt.pull(inv.transform_vector3(to - from));
            } else if let Some((t, tri)) = self.sculpt_hit(ray, true) {
                let at = ray.0 + ray.1 * t;
                *held = Some(at);
                let q = inv.transform_point3(at);
                self.session.as_mut().unwrap().sculpt.dab(Brush::Grab, if self.surface_reach { Reach::Surface(q, tri) } else { Reach::Ball(q) }, *radius, strength, 1.0, false);
            }
            *last = p;
            if let Some(s) = &mut self.session { s.epoch += 1; }
            self.redraw();
            return;
        }
        let (way, length) = (p - *last, (p - *last).length());
        let mut at = *left;
        while at <= length {
            let q = if length > 0.0 { *last + way * (at / length) } else { p };
            let (o, d) = self.cam.ray(q, size);
            let Some(id) = self.session.as_ref().map(|s| s.id) else { return };
            let Some(inv) = self.case().get(id).map(|o| pose(o).inverse()) else { return };
            let (o, d) = (inv.transform_point3(o), inv.transform_vector3(d));
            let sculpt = &mut self.session.as_mut().unwrap().sculpt;
            // Blender aims Inflate and Mask at the surface as it was when the stroke began, Smooth at the present one.
            if let Some((t, tri)) = sculpt.hit(o, d, !brush.follows()) { sculpt.dab(*brush, if self.surface_reach { Reach::Surface(o + d * t, tri) } else { Reach::Ball(o + d * t) }, *radius, strength, brush.overlap(), *invert); }
            at += step;
        }
        *left = at - length;
        *last = p;
        if let Some(s) = &mut self.session { s.epoch += 1; }
        self.redraw();
    }

    // --- Slices

    fn slice_scale(&self, k: usize) -> f32 {
        if self.zoom[k] > 0.0 { return self.zoom[k]; }
        let (Some(vol), Some(r)) = (&self.case().scan, self.panes[k].rect) else { return 0.3 };
        let (right, up) = Plane::ALL[k].axes();
        let extent = |d| { let (a, b) = vol.range(d); b - a };
        (extent(right) / r.width()).max(extent(up) / r.height())
    }

    /// World point at the centre of a slice view, at the slice's depth.
    fn slice_center(&self, k: usize) -> Vec3 {
        let c = self.case().scan.as_ref().map_or(self.cursor, |v| v.corners().iter().sum::<Vec3>() / 8.0);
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

    /// Landmarks this slice passes by, while they are shown: which, and where on the pane.
    fn slice_marks(&self, k: usize) -> impl Iterator<Item = (&'static str, bool, Vec2)> + '_ {
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        let on = self.marks_shown();
        self.case().landmarks.iter().filter(move |(_, l)| on && (l.at.as_vec3() - self.cursor).dot(n).abs() <= SLICE_MARK)
            .filter_map(move |(id, l)| Some((plan::landmarks::kind(id)?.id, l.ai, self.slice_pixel(k, l.at.as_vec3()))))
    }
    fn mark_at(&self, k: usize, p: Vec2) -> Option<&'static str> { self.slice_marks(k).map(|(id, _, q)| (q.distance(p), id)).filter(|x| x.0 < 9.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1) }

    pub fn slice_pixel(&self, k: usize, w: Vec3) -> Vec2 {
        let (right, up) = Plane::ALL[k].axes();
        let d = w - self.slice_center(k);
        size_of(self.panes[k].rect.unwrap()) / 2.0 + Vec2::new(d.dot(right), -d.dot(up)) / self.slice_scale(k)
    }

    pub fn step_slice(&mut self, k: usize, n: i32) {
        let to = self.case().scan.as_ref().map(|vol| vol.stepped(Plane::ALL[k], self.cursor, n));
        if let Some(p) = to { self.cursor = p; self.redraw(); }
    }

    pub fn set_cursor(&mut self, p: Vec3) {
        self.cursor = self.case().scan.as_ref().map_or(p, |v| v.clamped(p));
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
        if let Some(s) = &mut self.session { let runs = s.sculpt.flush(); self.gpu.update(&s.gpu, &s.sculpt, &runs); }
        if k == 3 { self.aim(); self.refresh_decor(); self.load(); }
        let mut target = self.panes[k].target.take().unwrap();
        if k == 3 { self.draw_3d(&mut target); } else { self.draw_slice(k, &mut target); }
        self.panes[k].target = Some(target);
    }

    pub fn slice_quad(&self, k: usize) -> Option<[Vec3; 4]> {
        let vol = self.case().scan.as_ref()?;
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        let ((a, b), (c, d)) = (vol.range(right), vol.range(up));
        let at = |x: f32, y: f32| right * x + up * y + n * self.cursor.dot(n);
        Some([at(a, c), at(b, c), at(b, d), at(a, d)])
    }

    /// Every visible surface on the graphics card.
    fn load(&mut self) {
        // What was made here has sharp edges, unlike anatomy.
        let s = &self.shown().studio;
        let made = |id| s.forms.iter().any(|f| f.object == id) || s.straps.iter().any(|f| f.object == id) || s.wraps.iter().any(|f| f.object == id);
        let need: Vec<_> = self.shown().objects.iter().filter(|o| o.visible).map(|o| (o.mesh.0.clone(), Some(o.zones.0.clone()).filter(|z| z.len() == o.mesh.verts.len()), (matches!(o.role, Role::Segment | Role::Guide | Role::Splint | Role::Model | Role::Screw | Role::Part) || o.role == Role::Other && (o.part.is_some() || made(o.id))) && o.mesh.tris.len() < 2_000_000))
            .chain(self.decor.meshes.iter().map(|m| (m.mesh.clone(), None, false))).collect();
        for (m, zones, crisp) in need {
            let key = (m.uid, zones.as_ref().map_or(0, |z| std::sync::Arc::as_ptr(z) as usize));
            let frame = self.frame;
            self.meshes.entry(key).or_insert_with(|| ({ let z = zones.as_ref().map(|z| &z[..]); if crisp { self.gpu.upload_crisp(&m, z) } else { self.gpu.upload(&m, z) } }, frame)).1 = frame;
        }
    }

    pub fn draw_3d(&self, target: &mut Target) {
        let key = |o: &Object| (o.mesh.uid, if o.zones.0.len() == o.mesh.verts.len() { std::sync::Arc::as_ptr(&o.zones.0) as usize } else { 0 });
        // Wholly see-through is not drawn at all: it would still hide what is behind it.
        let mut meshes: Vec<(f32, Draw)> = self.shown().objects.iter().filter(|o| o.visible && !o.mesh.is_empty() && self.decor.faded.get(&o.id) != Some(&0.0)).filter_map(|o| {
            let mesh = match &self.session { Some(s) if s.id == o.id => &s.gpu, _ => &self.meshes.get(&key(o))?.0 };
            let lift = if self.selected == Some(o.id) { 0.18 } else { 0.0 };
            let mut color = [0, 1, 2].map(|k| o.color[k] + (1.0 - o.color[k]) * lift).to_vec();
            color.push(o.color[3] * self.decor.faded.get(&o.id).copied().unwrap_or(1.0));
            Some(((o.mesh.max - o.mesh.min).length(), Draw { mesh, pose: self.decor.poses.get(&o.id).map_or_else(|| pose(o), |p| Affine3A::from_mat4(p.as_affine3().into())), color: color.try_into().unwrap(), look: self.look(o.id) }))
        }).collect();
        for m in &self.decor.meshes {
            if let Some(g) = self.meshes.get(&(m.mesh.uid, 0)) {
                meshes.push(((m.mesh.max - m.mesh.min).length() * m.pose.x_axis.length(), Draw { mesh: &g.0, pose: m.pose, color: m.color, look: Look { mode: [0.0, 0.0, 0.0, m.flat as u8 as f32], ..Default::default() } }));
            }
        }
        meshes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let meshes: Vec<Draw> = meshes.into_iter().map(|m| m.1).collect();
        let quads: Vec<_> = (0..3).filter(|k| self.show.planes_3d[*k] && !self.ui.more.print.open).filter_map(|k| self.slice_quad(k)).collect();
        let mut bounds = self.bounds();
        let extra = self.decor.meshes.iter().filter(|m| !m.mesh.is_empty()).map(|m| m.pose.transform_point3(m.mesh.center()).distance(bounds.0) + (m.mesh.max - m.mesh.min).length() / 2.0 * m.pose.x_axis.length());
        bounds.1 = extra.fold(bounds.1, f32::max);
        for q in &quads { bounds.1 = q.iter().fold(bounds.1, |r, c| r.max(c.distance(bounds.0))); }
        bounds.1 += 5.0;
        self.gpu.draw(target, &Frame {
            view_proj: self.cam.view_proj(self.view_size(), bounds), axes: [self.cam.rot * Vec3::X, self.cam.rot * Vec3::Y, self.cam.back()],
            meshes: &meshes, quads: &quads, deep_lines: &self.decor.deep, lines: &self.decor.lines, line_width: 2.0 * target.size[0] as f32 / self.view_size().x, clip: self.decor.clip, window: self.window, background: [0.17, 0.18, 0.20],
        });
    }

    /// The 3D view alone, at the size asked for.
    pub fn picture_3d(&mut self, size: [u32; 2]) -> Vec<u8> {
        self.refresh_decor();
        self.load();
        let mut t = self.gpu.target(size);
        self.draw_3d(&mut t);
        let raw = self.gpu.pixels(&t);
        crate::gpu::png(size, &raw)
    }

    fn draw_slice(&mut self, k: usize, target: &mut Target) {
        let (right, up) = Plane::ALL[k].axes();
        let n = right.cross(up);
        let depth = self.cursor.dot(n);
        let epoch = self.session.as_ref().map_or(0, |s| s.epoch + 1);
        if self.contours[k].0 != Some((depth, self.editor.version, epoch)) {
            let mut lines = Vec::new();
            for o in self.case().objects.iter().filter(|o| o.visible && !o.mesh.is_empty()) {
                let shade = |c: [f32; 4]| { let c = c.map(|c| (c * 255.0) as u8); [c[0], c[1], c[2], 255] };
                // The plane in the object's own coordinates.
                let local = o.pose.inverse().transform_vector3(n.as_dvec3());
                let d = (depth as f64 - o.pose.translation.dot(n.as_dvec3())) as f32;
                let m = pose(o);
                // The canal keeps its two colours here too.
                let canal = plan::canal::of(self.case(), o).filter(|k| !k.sure() && self.session.as_ref().is_none_or(|s| s.id != o.id));
                if let Some(k) = canal {
                    for (part, c) in [(&k.read, o.color), (&k.guessed, plan::params::CANAL_GUESSED)] { lines.extend(part.section(local.as_vec3(), d).into_iter().map(|[a, b]| Line { a: m.transform_point3(a), b: m.transform_point3(b), color: shade(c) })); }
                    continue;
                }
                let cut = match &self.session { Some(s) if s.id == o.id => kernel::mesh::section(&s.sculpt.pos, &s.sculpt.tris, local.as_vec3(), d), _ => o.mesh.section(local.as_vec3(), d) };
                lines.extend(cut.into_iter().map(|[a, b]| Line { a: m.transform_point3(a), b: m.transform_point3(b), color: shade(o.color) }));
            }
            self.contours[k] = (Some((depth, self.editor.version, epoch)), lines);
        }
        let size = size_of(self.panes[k].rect.unwrap());
        let half = size * self.slice_scale(k) / 2.0;
        let c = self.slice_center(k);
        let view = Mat4::from_cols(right.extend(0.0), up.extend(0.0), n.extend(0.0), c.extend(1.0)).inverse();
        let quad = self.slice_quad(k);
        self.gpu.draw(target, &Frame {
            view_proj: kernel::glam::camera::rh::proj::directx::orthographic(-half.x, half.x, -half.y, half.y, -500.0, 500.0) * view, axes: [right, up, n], meshes: &[],
            quads: quad.as_slice(), deep_lines: &[], lines: &self.contours[k].1, line_width: 1.4 * target.size[0] as f32 / size.x, clip: NO_CLIP, window: self.window, background: [0.0; 3],
        });
    }

    // --- Handles

    /// The movement being set in the open panel, or the chosen object when its handles are asked for. Nothing else has handles.
    fn movable(&self) -> Option<Movable> {
        if self.brush.is_some() || self.tool != Tool::None { return None; }
        if self.ui.more.print.open { let o = self.shown().at(self.selected)?; return Some(Movable { id: o.id, pivot: o.pose.translation.as_vec3(), axes: AXES, slides: true }); }
        let preset = match self.active { Section::GenioMove => Some(Preset::Genio), Section::Lefort => Some(Preset::Lefort), _ => None };
        // The proximal segment one has chosen comes before the panel's own segment.
        let turning = self.show.handles || matches!(self.active, Section::Condyle | Section::Ortho) || preset.is_some();
        let chosen = self.object().filter(|o| turning && o.movement.as_ref().is_some_and(|m| m.preset.proximal() || self.show.handles));
        let segment = chosen.or_else(|| preset.and_then(|p| movement::segment(self.case(), p)));
        if let Some(o) = segment.filter(|o| o.visible) && let Some(m) = &o.movement {
            if m.locked || movement::no_condyle(o).is_some() { return None; }
            let axes = movement::axes(self.case(), m)?;
            let pivot = movement::world(self.case(), m).transform_point3(m.pivot).as_vec3();
            return Some(Movable { id: o.id, pivot, axes: [axes.x_axis, -axes.y_axis, axes.z_axis].map(|a| a.as_vec3()), slides: !m.preset.proximal() });
        }
        let upper = self.ui.more.bite.adjust && self.active == Section::Occlusion && !self.case().occlusion.split();
        if upper && let Some(o) = self.case().at(self.case().occlusion.upper).filter(|o| o.visible) { return Some(Movable { id: o.id, pivot: o.center().as_vec3(), axes: AXES, slides: true }); }
        if let Some((k, p)) = crate::swaps::held(self) {
            let on = if k { plan::swap::donor(self.case()) } else { plan::swap::host(self.case()) }?;
            return Some(Movable { id: on.id, pivot: p.translation.as_vec3(), axes: [p.matrix3.x_axis, p.matrix3.y_axis, p.matrix3.z_axis].map(|a| a.as_vec3()), slides: true });
        }
        if !self.show.handles { return None; }
        let o = self.object().filter(|o| !o.locked && o.visible && o.movement.is_none())?;
        Some(Movable { id: o.id, pivot: o.center().as_vec3(), axes: AXES, slides: true })
    }

    /// Condyles already marked, on a mandible separated by an earlier version: nothing to ask.
    fn ready_condyles(&mut self) {
        if self.job.is_none() && self.object().is_some_and(|o| movement::no_condyle(o).is_some()) && self.case().ortho.axis.is_none() && plan::condyle::problem(self.case()).is_none() { self.now("Préparer la rotation", |c| { plan::condyle::ready(c); Ok(()) }); }
    }

    /// A proximal segment was just chosen: how to turn it, from any panel.
    pub fn say_how_it_turns(&mut self) {
        self.ready_condyles();
        let Some(o) = self.object().filter(|o| o.movement.as_ref().is_some_and(|m| m.preset.proximal())) else { return };
        let t = if o.movement.as_ref().is_some_and(|m| m.locked) { format!("{} : son mouvement est verrouillé (Rotation condylienne)", o.name) }
            else if movement::no_condyle(o).is_some() { format!("{} : {}", o.name, plan::condyle::problem(self.case()).unwrap_or_default()) }
            else { format!("{} : glissez l'os, ou un anneau, pour le tourner autour de son condyle", o.name) };
        self.say(t);
    }

    /// (index 0-2 arrow, 3-5 ring; polyline in points)
    fn handles(&self) -> Vec<(usize, Vec<Vec2>)> {
        let Some(h) = self.movable() else { return vec![] };
        let (size, pivot) = (self.view_size(), h.pivot);
        let Some(c) = self.cam.project(pivot, size) else { return vec![] };
        let depth = if self.cam.ortho { 1.0 } else { (self.cam.eye() - pivot).dot(self.cam.back()) / self.cam.dist };
        let l = HANDLE * self.cam.mm_per_pixel(size) * depth;
        let mut out = Vec::new();
        for (i, a) in h.axes.iter().enumerate() {
            if h.slides && !(i == 2 && self.ui.more.print.open) && a.dot(self.cam.back()).abs() < 0.97 && let Some(p) = self.cam.project(pivot + *a * l, size) { out.push((i, vec![c, p])); }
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


    /// The segment that turns about its condyle, its rings shown: any place of it is a handle.
    fn held_bone(&self, p: Vec2) -> Option<Vec3> {
        let m = self.movable().filter(|m| !m.slides)?;
        self.pick_where(self.cam.ray(p, self.view_size()), movement::can_be_chosen).filter(|h| h.object == m.id).map(|h| h.at.as_vec3()).filter(|h| h.distance(m.pivot) > HOLD)
    }

    fn start_grab(&mut self, kind: Kind, modal: bool, p: Vec2) {
        self.ready_condyles();
        // From the keyboard: the panel's segment first, else the chosen object.
        let target = self.movable().map(|m| (m.id, m.pivot, m.slides)).or_else(|| self.object().map(|o| (o.id, o.movement.as_ref().map_or(o.center(), |m| movement::world(self.case(), m).transform_point3(m.pivot)).as_vec3(), !o.movement.as_ref().is_some_and(|m| m.preset.proximal()))));
        let Some((id, pivot, slides)) = target else { self.warn("Choisissez d'abord un objet"); return };
        if self.job.is_some() { return; }
        if self.ui.more.print.open {
            // Its height is that of its supports.
            let Some(o) = self.shown().get(id) else { return };
            self.grab = Some(Grab::new(Grabbed::Object(id), o.pose, pivot, kind, modal, p));
            return;
        }
        if let Some((k, plane)) = crate::swaps::held(self) {
            if matches!(kind, Kind::Size(_)) { return; }
            self.grab = Some(Grab::new(Grabbed::Limit(k), plane, pivot, kind, modal, p));
            return;
        }
        let o = self.case().get(id).unwrap();
        let name = o.name.clone();
        if o.movement.as_ref().is_some_and(|m| m.locked) { self.warn(format!("Le mouvement de {name} est verrouillé")); return; }
        if o.locked && o.movement.is_none() && !(self.ui.more.bite.adjust && self.active == Section::Occlusion && self.case().occlusion.upper == Some(id)) { self.warn(format!("{name} est verrouillé : ouvrez son cadenas pour le déplacer")); return; }
        if movement::no_condyle(o).is_some() { let t = plan::condyle::problem(self.case()).unwrap_or_default(); self.warn(t); return; }
        if let Some((_, lead)) = tools::carried_by(self.case(), id) { self.warn(format!("{name} suit {lead} : bougez {lead}")); return; }
        let start = if o.movement.is_some() { movement::current(o) } else { o.pose };
        // G on a segment that cannot slide: it follows the hand by turning.
        let kind = if !slides && matches!(kind, Kind::Move(_)) { Kind::Swing(self.held_bone(p).unwrap_or(o.center().as_vec3())) } else { kind };
        self.end_sculpt();
        self.grab = Some(Grab::new(Grabbed::Object(id), start, pivot, kind, modal, p));
    }

    fn grab_axes(&self) -> [Vec3; 3] {
        let m = self.grab.as_ref().and_then(|g| self.shown().get(g.object()?)).and_then(|o| o.movement.as_ref()).and_then(|m| movement::axes(self.case(), m));
        // As in Blender the keys X, Y, Z follow the patient's own directions: left, back, up.
        m.map_or([Vec3::X, Vec3::Y, Vec3::Z], |a| [a.x_axis, a.y_axis, a.z_axis].map(|a| a.as_vec3()))
    }

    fn apply_grab(&mut self, steps: bool) {
        let Some(g) = &self.grab else { return };
        let (q, t) = g.movement(&self.cam, self.view_size(), steps);
        if matches!(g.kind, Kind::Size(_)) { return self.redraw(); }
        let (what, start, c) = (g.what, g.start, g.pivot.as_dvec3());
        let q = DQuat::from_xyzw(q.x as f64, q.y as f64, q.z as f64, q.w as f64).normalize();
        let to = DAffine3::from_translation(t.as_dvec3() + c) * DAffine3::from_quat(q) * DAffine3::from_translation(-c) * start;
        let id = match what { Grabbed::Object(id) => id, Grabbed::Limit(k) => return self.slide("Ajuster la ligne", |c| plan::swap::set_plane(c, k, to)) };
        if self.ui.more.print.open { return crate::print::place(self, id, to); }
        let seating = self.active == Section::Occlusion;
        self.slide("Déplacer", |case| {
            if seating { plan::occlusion::hold_start(case, id); }
            if case.get(id).is_some_and(|o| o.movement.is_some()) { movement::set_world(case, id, to); }
            else if let Some(o) = case.get_mut(id) { o.pose = to; tools::moved_by_hand(case, id); }
        });
    }

    fn end_grab(&mut self, keep: bool) {
        if keep && matches!(self.grab, Some(Grab { kind: Kind::Size(_), .. })) { crate::swaps::resized(self); }
        if self.grab.take().is_none() { return; }
        if keep { self.editor.release(); } else { self.editor.abandon(); }
        self.redraw();
    }

    // --- Mouse and keyboard

    fn pane_at(&self, p: Pos2) -> Option<usize> { self.panes.iter().position(|q| q.rect.is_some_and(|r| r.contains(p))) }
    /// Nothing of the interface lies over this point.
    fn bare(&self, p: Pos2) -> bool { self.ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background) }

    /// The placed point under the mouse, of those the open panel lets move.
    pub fn spot_at(&self, p: Vec2) -> Option<Spot> {
        let size = self.view_size();
        self.decor.spots.iter().filter(|s| s.moves).filter_map(|s| {
            let d = self.cam.project(s.at.as_vec3(), size)?.distance(p);
            let r = s.radius / self.cam.mm_per_pixel(size);
            (d < r.max(6.0) + 3.0).then_some((d, s.what.clone()))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }

    pub fn events(&mut self, ctx: &egui::Context) {
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        if self.brush.is_some() && (mods != self.mods || !events.is_empty()) { self.panes[3].dirty = true; }
        self.mods = mods;
        let typing = ctx.egui_wants_keyboard_input();
        for e in events {
            match e {
                Event::PointerButton { pos, button, pressed: true, modifiers } => if self.bare(pos) { self.press(pos, button, modifiers) },
                Event::PointerButton { button, pressed: false, .. } => self.release(button),
                Event::PointerMoved(p) => self.motion(v(p), mods),
                Event::MouseWheel { unit, delta, phase, source, modifiers } => if self.bare(self.pointer.to_array().into()) { self.wheel(unit, v(delta.to_pos2()), phase, source, modifiers) },
                Event::Zoom(f) => if self.bare(self.pointer.to_array().into()) { match self.pane_at(self.pointer.to_array().into()) {
                    Some(3) => { self.anim = None; self.cam = self.cam.zoomed(f); self.panes[3].dirty = true; }
                    Some(k) => self.zoom_slice(k, f),
                    None => {}
                } },
                Event::Text(t) => if let Some(g) = &mut self.grab {
                    g.typed.extend(t.chars().filter(|c| c.is_ascii_digit() || ".,-".contains(*c)));
                    self.apply_grab(mods.ctrl);
                },
                Event::Key { key, pressed: true, modifiers, .. } if !typing => self.key(key, modifiers),
                Event::ModifiersChanged(m) => if self.grab.is_some() { self.apply_grab(m.ctrl); },
                _ => {}
            }
        }
    }

    pub fn see_all(&mut self) { let to = self.anim.map_or(self.cam, |a| a.1).framed(self.bounds(), self.view_size()); self.go(to); }
    fn four_views(&self) -> bool { self.show.slices && self.case().scan.is_some() && !self.ui.more.print.open }
    /// This view in the place of all, or all as they were.
    pub fn enlarge(&mut self, k: usize) {
        if let Some(was) = self.full.pane.take() {
            if was < 3 && self.full.by > 0.0 { self.zoom[was] /= self.full.by; }
        } else if self.four_views() { (self.full.pane, self.full.by) = (Some(k), 0.0); }
        self.redraw();
    }

    pub fn press(&mut self, pos: Pos2, button: B, m: Modifiers) {
        let Some(k) = self.pane_at(pos) else { return };
        self.pointer = v(pos);
        let last = self.full.last.take();
        self.full.down = None;
        // With a tool or a brush in hand every click is one of its own.
        if button == B::Primary && self.tool == Tool::None && self.brush.is_none() && self.grab.is_none() && self.four_views() {
            let first = last.filter(|l| l.0.elapsed().as_millis() < DOUBLE_CLICK && l.1.distance(v(pos)) < 6.0).map(|l| l.2);
            self.full.down = Some((v(pos), first.is_some(), first.unwrap_or((self.cursor, self.selected))));
        }
        self.notes.retain(|n| !n.bad);
        self.panes[3].dirty = true;
        let p = v(pos) - v(self.panes[k].rect.unwrap().min);
        if self.grab.as_ref().is_some_and(|g| g.modal) && button != B::Middle {
            self.end_grab(button == B::Primary);
            return;
        }
        if self.resize.is_some() { self.end_resize(button == B::Primary); return; }
        if k == 3 {
            self.anim = None;
            let pick = self.ui.more.shop.pick;
            if button == B::Primary && self.brush == Some(Brush::Mask) && !m.shift && pick != Pick::Brush {
                self.drag = Some(if pick == Pick::Lasso { Drag::Lasso(vec![p]) } else { Drag::Press { from: p, shift: false } });
                return;
            }
            if button == B::Primary && matches!(self.tool, Tool::Trim | Tool::Wrap(_) | Tool::Divide(_)) { self.drag = Some(Drag::Line(p)); return; }
            if button == B::Primary && let Some(s) = self.stroke_at(p, m) { self.drag = Some(s); return; }
            self.drag = match button {
                B::Primary => match self.handle_at(p) {
                    Some(h) => {
                        let a = self.movable().unwrap().axes[h % 3];
                        self.start_grab(if h < 3 { Kind::Move(Some(a)) } else { Kind::Turn(Some(a)) }, false, p);
                        Some(Drag::Handle)
                    }
                    None => match self.spot_at(p) {
                        Some(s) if self.job.is_none() => { self.ui.more.shop.pressed = p; Some(Drag::Spot(s)) }
                        None if self.held_bone(p).is_some() => { self.start_grab(Kind::Swing(self.held_bone(p).unwrap()), false, p); Some(Drag::Handle) }
                        _ => Some(Drag::Press { from: p, shift: m.shift }),
                    },
                },
                B::Middle if m.shift => Some(Drag::Pan),
                B::Middle if m.ctrl => Some(Drag::Dolly),
                B::Middle => Some(Drag::Orbit { from: p, start: self.cam }),
                _ => None,
            };
        } else {
            if button == B::Primary && self.tool.takes_slices() { let at = self.slice_point(k, p); tools::click_slice(self, k, at); return; }
            self.drag = match (button, &self.drag) {
                (B::Primary, Some(Drag::Window)) | (B::Secondary, Some(Drag::Cross(_))) => Some(Drag::Scroll(k, 0.0)),
                (B::Primary, _) if self.mark_at(k, p).is_some() && self.job.is_none() => self.mark_at(k, p).map(|m| Drag::SliceMark(k, m)),
                (B::Primary, _) => { self.set_cursor(self.slice_point(k, p)); Some(Drag::Cross(k)) }
                (B::Secondary, _) => Some(Drag::Window),
                (B::Middle, _) => Some(Drag::SlicePan(k)),
                _ => None,
            };
        }
    }

    pub fn release(&mut self, button: B) {
        self.let_go(button);
        if button == B::Primary && let Some((at, second, before)) = self.full.down.take() && self.pointer.distance(at) < CLICK_MOVE {
            if !second { self.full.last = Some((Instant::now(), at, before)); }
            // The two clicks were for the view: the crosshair and the choice are given back.
            else if let Some(k) = self.pane_at(at.to_array().into()) { (self.cursor, self.selected) = before; self.enlarge(k); }
        }
    }
    fn let_go(&mut self, button: B) {
        if button == B::Middle || self.grab.as_ref().is_none_or(|g| !g.modal) {
            match self.drag.take() {
                Some(Drag::Handle) => self.end_grab(true),
                Some(Drag::Stroke { .. }) => {
                    if let Some(s) = &mut self.session { let step = s.sculpt.finish(); if !step.is_empty() { s.undo.push(step); s.redo.clear(); } }
                    self.redraw();
                }
                Some(Drag::Lasso(l)) => crate::workshop::lasso(self, &l, !self.mods.ctrl),
                Some(Drag::Line(from)) => { let to = self.pointer - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min)); if let Tool::Wrap(id) = self.tool { crate::wraps::along(self, id, from, to); } else if let Tool::Divide(k) = self.tool { crate::swaps::along(self, k, from, to); } else { crate::workshop::cut_along(self, from, to); } }
                Some(d @ (Drag::Spot(_) | Drag::SliceMark(..))) => {
                    let still = (self.pointer - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min))).distance(self.ui.more.shop.pressed) < CLICK_MOVE;
                    crate::straps::let_go(self, &d, still);
                    self.editor.release();
                    let p = self.pointer - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min));
                    // Its first point clicked, the outline is done.
                    if matches!(d, Drag::Spot(Spot::Outline(0))) && self.tool == Tool::Outline && p.distance(self.ui.more.shop.pressed) < CLICK_MOVE && crate::workshop::outlined(self) { tools::finish(self); }
                    self.redraw();
                }
                Some(Drag::Press { from, shift }) => {
                    if self.brush == Some(Brush::Mask) && self.ui.more.shop.pick == Pick::Facet {
                        let ray = self.cam.ray(from, self.view_size());
                        if let Some((_, tri)) = self.sculpt_hit(ray, false) { crate::workshop::mask_face(self, tri, !self.mods.ctrl); }
                    }
                    else if self.tool == Tool::Cuts { crate::bite::click_cut(self, from); }
                    else if let Tool::Saw(id) = self.tool { crate::pieces::click(self, id, from); }
                    else if crate::workshop::free(&self.tool) { crate::workshop::click_free(self, from); }
                    else if self.tool != Tool::None {
                        // A near miss, such as the gap between two incisors, takes the surface beside it.
                        let near = || [4.0, 8.0].into_iter().find_map(|r| (0..8).find_map(|k| tools::aim(self, from + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4) * r)));
                        if let Some(h) = tools::aim(self, from).or_else(near) { tools::click(self, h); } else if self.tool.needs_surface() { self.warn("Cliquez sur une surface visible"); }
                    } else if self.brush.is_none() {
                        // Like Blender: what is locked lets the click through. In the free workshop any object may be worked on (on a copy).
                        let hit = self.pick_where(self.cam.ray(from, self.view_size()), |o| movement::can_be_chosen(o) || self.active == Section::Create).map(|h| h.object);
                        if !(shift && hit.is_none()) { let new = self.selected != hit; self.selected = hit; if new { crate::panels::follow(self); self.say_how_it_turns(); } }
                    }
                    self.redraw();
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
        if self.tool == Tool::Cuts && self.drag.is_none() { crate::bite::hover(self, p); }
        if let Tool::Saw(id) = self.tool && self.drag.is_none() { crate::pieces::hover(self, id, p); }
        if crate::workshop::free(&self.tool) && self.drag.is_none() { crate::workshop::hover(self, p); }
        if self.tool != Tool::None || !self.decor.spots.is_empty() || crate::thick::on(self) { self.panes[3].dirty = true; }
        if let Some(Drag::Press { from, shift }) = self.drag && (p - from).length() > CLICK_MOVE {
            self.drag = Some(if shift { Drag::Pan } else { Drag::Orbit { from, start: self.cam } });
        }
        match self.drag.clone() {
            Some(Drag::Orbit { from, start }) => { self.cam = start.orbit(from, p, size); self.panes[3].dirty = true; }
            Some(Drag::Pan) => { self.cam = self.cam.panned(delta, size); self.panes[3].dirty = true; }
            Some(Drag::Dolly) => { self.cam = self.cam.zoomed((-delta.y * 0.006).exp()); self.panes[3].dirty = true; }
            Some(Drag::Cross(k)) => { let q = at - v(self.panes[k].rect.unwrap().min); self.set_cursor(self.slice_point(k, q)); }
            Some(Drag::SliceMark(k, id)) => { let at = self.slice_point(k, at - v(self.panes[k].rect.unwrap().min)); tools::slide_mark(self, id, at); }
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
            Some(Drag::Lasso(mut l)) => { if l.last().is_none_or(|q| q.distance(p) > 3.0) { l.push(p); self.drag = Some(Drag::Lasso(l)); } self.ctx.request_repaint(); }
            Some(Drag::Line(_)) => self.ctx.request_repaint(),
            Some(Drag::Spot(s)) => if let Some(h) = tools::aim_for(self, &s, p) { tools::move_spot(self, &s, h); },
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
            if self.grab.is_some() { self.end_grab(false); } else { self.undo(m.shift); }
            return;
        }
        let axes = self.grab_axes();
        let slides = !self.grab.as_ref().and_then(|g| self.shown().get(g.object()?)).is_some_and(|o| o.movement.as_ref().is_some_and(|m| m.preset.proximal())) || self.ui.more.print.open;
        if let Some(g) = &mut self.grab {
            let axis = |g: &mut Grab, a| { let k = match g.kind { Kind::Move(_) => Kind::Move(Some(a)), Kind::Size(_) => Kind::Size(Some(a)), _ => Kind::Turn(Some(a)) }; g.restart(k); };
            match key {
                Key::X => axis(g, axes[0]),
                Key::Y => axis(g, axes[1]),
                Key::Z => axis(g, axes[2]),
                Key::G if !slides => return,
                Key::G => g.restart(Kind::Move(None)),
                Key::S if self.active == Section::Create && g.object().is_some() => g.restart(Kind::Size(None)),
                Key::R => g.restart(Kind::Turn(None)),
                Key::Backspace => { g.typed.pop(); }
                Key::Enter => return self.end_grab(true),
                Key::Escape => return self.end_grab(false),
                _ => return,
            }
            return self.apply_grab(m.ctrl);
        }
        if matches!(self.drag, Some(Drag::Stroke { .. })) || self.pane_at(self.pointer.to_array().into()).is_none() && !matches!(key, Key::S | Key::O | Key::Escape) { return; }
        if key == Key::Space && m.ctrl { if let Some(k) = self.pane_at(self.pointer.to_array().into()) { self.enlarge(k); } return; }
        // Not on what one does not see.
        if self.panes[3].rect.is_none() && matches!(key, Key::G | Key::R | Key::X | Key::Delete | Key::H | Key::Slash) { return; }
        let size = self.view_size();
        let p = self.pointer - self.panes[3].rect.map_or(Vec2::ZERO, |r| v(r.min));
        if self.brush.is_some() {
            match key {
                Key::Escape | Key::Enter if self.resize.is_some() => return self.end_resize(key == Key::Enter),
                Key::Escape => return self.stop_brush(),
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
        if self.tool != Tool::None {
            match key {
                Key::Escape => return tools::stop(self),
                Key::Enter => return tools::finish(self),
                Key::Backspace => return tools::back(self),
                _ => {}
            }
        }
        match key {
            Key::S if m.command => return self.save(m.shift),
            Key::O if m.command => return crate::panels::ask_files(self),
            Key::W => { self.show.wire = !self.show.wire; self.panes[3].dirty = true; return; }
            _ if self.ui.more.print.open && matches!(key, Key::H | Key::Slash) => return,
            Key::X | Key::Delete if self.ui.more.print.open => return crate::print::remove(self),
            Key::H if m.alt => { self.isolated = None; self.now("Tout montrer", |c| { for o in &mut c.objects { o.visible = true; } Ok(()) }); return; }
            Key::H => {
                let Some(id) = self.selected else { return };
                let others = m.shift;
                self.now(if others { "Cacher les autres" } else { "Cacher" }, |c| { for o in &mut c.objects { if (o.id == id) != others { o.visible = false; } } Ok(()) });
                return;
            }
            Key::Slash => return self.isolate(),
            Key::X | Key::Delete => return crate::panels::delete_selected(self),
            Key::Escape => { self.selected = None; self.show.handles = false; self.redraw(); return; }
            _ => {}
        }
        let base = self.anim.map_or(self.cam, |a| a.1);
        let turn = |x: f32, y: f32| base.turned(Quat::from_rotation_y(y.to_radians()) * Quat::from_rotation_x(x.to_radians()));
        let other = m.ctrl || m.command;
        let to = match key {
            Key::Num1 => self.facing(base, if other { Axis::Back } else { Axis::Front }),
            Key::Num3 => self.facing(base, if other { Axis::Left } else { Axis::Right }),
            Key::Num7 => self.facing(base, if other { Axis::Bottom } else { Axis::Top }),
            Key::Num9 => base.turned(Quat::from_rotation_y(std::f32::consts::PI)),
            Key::Num4 => turn(0.0, -15.0),
            Key::Num6 => turn(0.0, 15.0),
            Key::Num8 => turn(-15.0, 0.0),
            Key::Num2 => turn(15.0, 0.0),
            Key::Num5 => { self.cam.ortho = !self.cam.ortho; self.cam.auto_ortho = false; self.anim = None; self.panes[3].dirty = true; return; }
            Key::Home => base.framed(self.bounds(), size),
            Key::Period => {
                let Some(o) = self.shown().at(self.selected) else { return };
                base.framed((o.center().as_vec3(), (o.mesh.max - o.mesh.min).length() / 2.0), size)
            }
            Key::C => {
                Camera { center: self.pick(p).map_or_else(|| self.cam.at_center_depth(p, size), |h| h.at.as_vec3()), ..base }
            }
            Key::G => return self.start_grab(Kind::Move(None), true, p),
            Key::R => return self.start_grab(Kind::Turn(None), true, p),
            Key::S if self.tool == Tool::None && self.brush.is_none() => { if crate::swaps::held(self).is_none() && crate::swaps::can_size(self) { self.start_grab(Kind::Size(None), true, p); } return; }
            _ => return,
        };
        self.go(to);
    }

    /// Blender's axis views, turned with the patient's frame once it is built.
    /// A posterior stop is placed from its own side.
    pub fn see_stop(&mut self) { if let Tool::Stop(s) = self.tool { let to = self.facing(self.anim.map_or(self.cam, |a| a.1), if s == 0 { Axis::Left } else { Axis::Right }); self.go(to); } }

    pub fn facing(&self, base: Camera, axis: Axis) -> Camera {
        let mut c = base.axis(axis);
        if let Some(f) = self.shown().frame { c.rot = (Quat::from_mat3(&f.matrix3.as_mat3()) * c.rot).normalize(); }
        c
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
        let mouse = self.pointer - v(r.min);
        for (id, ai, q) in self.slice_marks(k) {
            let at = r.min + egui::Vec2::from(q.to_array());
            let hot = q.distance(mouse) < 9.0;
            let color = if ai { Color32::from_rgb(255, 115, 0) } else { Color32::from_rgb(70, 230, 90) };
            paint.circle_stroke(at, 4.5, Stroke::new(3.5, Color32::from_black_alpha(160)));
            paint.circle_stroke(at, 4.5, Stroke::new(1.8, color));
            if hot || self.ui.names { text(at + vec2(8.0, 0.0), Align2::LEFT_CENTER, plan::landmarks::name(id).into(), color); }
        }
        if let Tool::Landmark(id) = self.tool && self.pane_at(self.pointer.to_array().into()) == Some(k) { text(r.min + egui::Vec2::from(mouse.to_array()) + vec2(12.0, 12.0), Align2::LEFT_TOP, plan::landmarks::name(id).into(), Color32::from_rgb(255, 235, 120)); }
        let l = plane.letters();
        for (at, a, s) in [(r.left_center() + vec2(5.0, 0.0), Align2::LEFT_CENTER, l[0]), (r.right_center() - vec2(5.0, 0.0), Align2::RIGHT_CENTER, l[1]), (r.center_bottom() - vec2(0.0, 4.0), Align2::CENTER_BOTTOM, l[2]), (r.center_top() + vec2(0.0, 4.0), Align2::CENTER_TOP, l[3])] { text(at, a, s.into(), Color32::from_rgb(255, 210, 90)); }
        if let Some(vol) = &self.case().scan {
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
        crate::snapshot::draw(self, &paint, r);
        if self.snap.to.is_some() {
            // A picture: what was measured and named, no helper.
            self.labels(&paint, r);
            return;
        }
        if self.grab.is_none() && self.drag.is_none() && ui.rect_contains_pointer(r) && self.held_bone(self.pointer - v(r.min)).is_some() { ui.ctx().set_cursor_icon(eframe::egui::CursorIcon::Grab); }
        let hot = if self.grab.is_none() { self.handle_at(self.pointer - v(r.min)) } else { None };
        if self.grab.as_ref().is_none_or(|g| !g.modal) {
            for (i, line) in self.handles() {
                let c = if hot == Some(i) { Color32::from_rgb(255, 235, 120) } else { COLORS[i % 3] };
                let points: Vec<_> = line.iter().map(|p| at(*p)).collect();
                if i < 3 { paint.arrow(points[0], points[1] - points[0], Stroke::new(3.0, c)); } else { paint.add(egui::Shape::line(points, Stroke::new(2.5, c))); }
            }
        }
        let line = Stroke::new(1.5, Color32::from_rgb(255, 235, 120));
        match &self.drag {
            Some(Drag::Lasso(l)) => { let mut l: Vec<Pos2> = l.iter().map(|p| at(*p)).collect(); if let Some(f) = l.first().copied() { l.push(f); } paint.add(egui::Shape::line(l, line)); }
            Some(Drag::Line(a)) => { paint.line_segment([at(*a), at(self.pointer - v(r.min))], line); }
            _ => {}
        }
        if let Some(b) = self.brush.filter(|b| *b != Brush::Mask || self.ui.more.shop.pick == Pick::Brush) {
            let color = match b { Brush::Smooth => Color32::from_rgb(120, 200, 255), Brush::Inflate => Color32::from_rgb(255, 150, 110), Brush::Mask => Color32::from_gray(230), Brush::Flatten => Color32::from_rgb(240, 220, 90), Brush::Clay => Color32::from_rgb(120, 225, 130), Brush::Grab => Color32::from_rgb(200, 150, 255) };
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
            let (q, t) = g.movement(&self.cam, self.view_size(), self.mods.ctrl);
            let to = g.pivot + t;
            let angle = q.to_axis_angle().1.to_degrees();
            if let Kind::Swing(h) = g.kind && let (Some(a), Some(b)) = (self.cam.project(g.pivot, self.view_size()), self.cam.project(g.pivot + q * (h - g.pivot), self.view_size())) {
                paint.line_segment([at(a), at(b)], Stroke::new(1.5, Color32::from_rgb(255, 235, 120)));
                paint.circle_filled(at(b), 5.0, Color32::from_rgb(255, 235, 120));
                ui.ctx().set_cursor_icon(eframe::egui::CursorIcon::Grabbing);
            }
            let text = if let Kind::Size(_) = g.kind { format!("{:.0} %", g.factor(&self.cam, self.view_size(), self.mods.ctrl) * 100.0) } else if !matches!(g.kind, Kind::Move(_)) { format!("{angle:.1}°").replace('.', ",") } else { words(t) };
            if let Some(c) = self.cam.project(to, self.view_size()) {
                paint.text(at(c) + vec2(14.0, -HANDLE - 12.0), Align2::LEFT_BOTTOM, if g.typed.is_empty() { text } else { format!("{text}   [{}]", g.typed) }, FontId::proportional(17.0), Color32::from_rgb(255, 235, 120));
            }
        }
        let name = if self.cam.ortho { "Orthographique" } else { "Perspective" };
        paint.text(r.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, name, FontId::proportional(13.0), Color32::LIGHT_GRAY);
        // Names beside the points the open panel shows.
        for s in &self.decor.spots {
            if s.label.is_empty() { continue; }
            if let Some(p) = self.cam.project(s.at.as_vec3(), self.view_size()) { text(&paint, at(p) + vec2(8.0, -2.0), Align2::LEFT_CENTER, &s.label, 12.0, Color32::from_rgb(255, 240, 200)); }
        }
        let mouse = self.pointer - v(r.min);
        if self.tool == Tool::None && self.drag.is_none() && let Some(s) = self.spot_at(mouse) && let Some(name) = tools::spot_name(self, &s) {
            text(&paint, at(mouse) + vec2(14.0, 16.0), Align2::LEFT_TOP, &format!("{name} : glisser pour déplacer"), 13.0, Color32::from_rgb(255, 235, 120));
        }
        if let Some(t) = tools::prompt(self) {
            let g = ui.painter().layout(t, FontId::proportional(15.0), Color32::WHITE, r.width() - 60.0);
            let b = Rect::from_center_size(pos2(r.center().x, r.top() + 22.0 + g.size().y / 2.0), g.size() + vec2(24.0, 12.0));
            paint.rect_filled(b, 6.0, Color32::from_rgba_unmultiplied(30, 70, 120, 235));
            paint.galley(b.min + vec2(12.0, 6.0), g, Color32::WHITE);
        }
        self.labels(&paint, r);
    }

    /// Beside their points, from top to bottom; one that would cover another goes just below it.
    fn labels(&self, paint: &egui::Painter, r: Rect) {
        let mut l: Vec<(Pos2, &str, Color32)> = self.decor.labels.iter().filter_map(|l| Some((r.min + egui::Vec2::from(self.cam.project(l.0.as_vec3(), self.view_size())?.to_array()) + vec2(6.0, -6.0), l.1.as_str(), l.2))).collect();
        l.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
        let mut taken: Vec<Rect> = vec![];
        for (mut p, t, c) in l {
            let size = paint.layout_no_wrap(t.into(), FontId::proportional(13.0), c).size();
            let place = |p: Pos2| Rect::from_min_size(pos2(p.x, p.y - size.y), size);
            for _ in 0..12 { let Some(k) = taken.iter().filter(|k| k.shrink(1.0).intersects(place(p))).map(|k| k.max.y).reduce(f32::max) else { break }; p.y = k + size.y; }
            taken.push(place(p));
            text(paint, p, Align2::LEFT_BOTTOM, t, 13.0, c);
        }
    }

    /// Show only the chosen object, then everything as it was.
    pub fn isolate(&mut self) {
        if let Some(before) = self.isolated.take() {
            self.now("Tout revoir", |c| { for (id, seen) in before { if let Some(o) = c.get_mut(id) { o.visible = seen; } } Ok(()) });
        } else if let Some(id) = self.selected {
            self.isolated = Some(self.case().objects.iter().map(|o| (o.id, o.visible)).collect());
            self.now("Isoler", |c| { for o in &mut c.objects { o.visible = o.id == id; } Ok(()) });
        }
    }

    pub fn can_wire(&self) -> bool { self.state.device.features().contains(FEATURES) }

    /// The views, in what the panels leave.
    pub fn central(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let slices = self.four_views();
            if !slices && self.full.pane.is_some() { self.enlarge(3); }
            let (w, h, gap) = (if slices { (all.width() * 0.27).round() } else { 0.0 }, all.height() / 3.0, 2.0);
            let mut rects: [Option<Rect>; 4] = std::array::from_fn(|k| (slices).then(|| Rect::from_min_size(all.min + vec2(0.0, h * k as f32), vec2(w - gap, h - gap))));
            rects[3] = Some(Rect::from_min_max(all.min + vec2(w, 0.0), all.max));
            if let Some(f) = self.full.pane {
                if self.full.by == 0.0 {
                    self.full.by = rects[f].map_or(1.0, |r| (r.width() / all.width()).max(r.height() / all.height()));
                    if f < 3 { self.zoom[f] *= self.full.by; }
                }
                rects = std::array::from_fn(|k| (k == f).then_some(all));
            }
            for (k, r) in rects.into_iter().enumerate() {
                if self.panes[k].rect != r { self.panes[k].rect = r; self.panes[k].dirty = true; }
                let Some(r) = r else { continue };
                self.draw(k, ui.ctx().pixels_per_point());
                ui.allocate_rect(r, Sense::hover());
                if let Some(id) = self.panes[k].id { ui.painter().image(id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                if k < 3 { self.overlay_slice(ui, k); }
            }
            if self.panes[3].rect.is_some() { self.overlay_3d(ui); }
        });
    }
}

pub fn text(paint: &egui::Painter, at: Pos2, a: Align2, s: &str, size: f32, c: Color32) {
    let s = &crate::more::comma(s.into());
    paint.text(at + vec2(1.0, 1.0), a, s, FontId::proportional(size), Color32::BLACK);
    paint.text(at, a, s, FontId::proportional(size), c);
}
