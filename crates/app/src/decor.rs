//! What is drawn around the objects: points, cutting planes, sections, labels. Only what the open panel needs.
use crate::app::{App, Section};
use crate::gpu::{Line, NO_CLIP};
use crate::tools::{Spot, Tool};
use eframe::egui::Color32;
use kernel::Mesh;
use kernel::glam::{Affine3A, DAffine3, DVec3, Vec2, Vec3, Vec4};
use plan::case::Id;
use plan::movement::{self, Preset};
use plan::ortho::{self, Kind};
use plan::{analysis, ceph, frame, genio, params, section};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

pub struct Extra { pub mesh: Arc<Mesh>, pub pose: Affine3A, pub color: [f32; 4], pub flat: bool }
pub struct Mark { pub what: Spot, pub at: DVec3, pub radius: f32, pub color: [f32; 4], pub label: String, pub moves: bool }

/// The cut with the point under the mouse: its surface, once there is one.
type Formed = Option<(Arc<ortho::Sheet>, Arc<Mesh>)>;
#[derive(Default)]
pub struct Cache { forming: Option<((u64, ortho::Cut), Formed)>, version: u64, sheets: Vec<(Kind, Arc<ortho::Sheet>, Arc<Mesh>)>, section: Option<(u64, section::Section, Arc<Cut2>)>, map: Option<(u64, (Id, Id), Result<Arc<analysis::Map>, String>)>, bands: Option<(u64, (f64, f64), Vec<Arc<Mesh>>)>, meshes: HashMap<String, (u64, Arc<Mesh>)> }
/// The section of the case, computed once per place.
pub struct Cut2 { pub lines: Vec<Line>, pub caps: Vec<(Arc<Mesh>, [f32; 4])>, pub overlaps: Vec<(String, String, f64, Arc<Mesh>)> }

pub struct Decor {
    pub meshes: Vec<Extra>,
    pub deep: Vec<Line>,
    pub lines: Vec<Line>,
    pub spots: Vec<Mark>,
    pub labels: Vec<(DVec3, String, Color32)>,
    /// Objects made see-through for the time being.
    pub faded: HashMap<Id, f32>,
    /// Objects shown elsewhere than where they are, while a movement is played.
    pub poses: HashMap<Id, DAffine3>,
    pub clip: [Vec4; 2],
    pub cache: Cache,
}
impl Default for Decor { fn default() -> Self { Self { meshes: vec![], deep: vec![], lines: vec![], spots: vec![], labels: vec![], faded: HashMap::new(), poses: HashMap::new(), clip: NO_CLIP, cache: Cache::default() } } }

static BALL: LazyLock<Arc<Mesh>> = LazyLock::new(|| Arc::new(kernel::shapes::sphere(Vec3::ZERO, 1.0, 10)));
pub const GREEN: [f32; 4] = params::POINT_BALL_COLOUR;
const ORANGE: [f32; 4] = [1.0, 0.55, 0.1, 1.0];
/// Points where a BSSO comes out, on the lower border.
const DEEP_ORANGE: [f32; 4] = [0.8, 0.25, 0.05, 1.0];
const BLUE: [f32; 4] = [0.25, 0.5, 1.0, 1.0];
pub const YELLOW: [f32; 4] = params::MEASURE_COLOUR;

pub fn rgba(c: [f32; 4]) -> [u8; 4] { c.map(|c| (c * 255.0) as u8) }
fn quad(m: &DAffine3, half: f64) -> Mesh {
    let p = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| m.transform_point3(DVec3::new(x * half, y * half, 0.0)).as_vec3());
    Mesh::new(p.to_vec(), vec![[0, 1, 2], [0, 2, 3]])
}

impl Decor {
    fn clear(&mut self) { self.meshes.clear(); self.deep.clear(); self.lines.clear(); self.spots.clear(); self.labels.clear(); self.faded.clear(); self.poses.clear(); self.clip = NO_CLIP; }
    pub fn show(&mut self, mesh: Arc<Mesh>, color: [f32; 4], flat: bool) { self.meshes.push(Extra { mesh, pose: Affine3A::IDENTITY, color, flat }); }
    pub fn ball(&mut self, at: DVec3, radius: f32, color: [f32; 4]) { self.meshes.push(Extra { mesh: BALL.clone(), pose: Affine3A::from_scale_rotation_translation(Vec3::splat(radius), Default::default(), at.as_vec3()), color, flat: false }); }
    pub fn spot(&mut self, what: Spot, at: DVec3, radius: f32, color: [f32; 4], label: String, moves: bool) { self.ball(at, radius, color); self.spots.push(Mark { what, at, radius, color, label, moves }); }
    pub fn path(&mut self, p: &[DVec3], color: [f32; 4], over: bool) {
        let l = if over { &mut self.lines } else { &mut self.deep };
        l.extend(p.windows(2).map(|w| Line { a: w[0].as_vec3(), b: w[1].as_vec3(), color: rgba(color) }));
    }
    fn entry_and_exit(&mut self, s: &ortho::Sheet) { for (l, c) in s.lines.iter().zip([ORANGE, DEEP_ORANGE]) { self.path(l, c, true); } }
    fn plane(&mut self, m: &DAffine3, half: f64, color: [f32; 4], name: &str, version: u64) {
        let mesh = self.cache.meshes.entry(name.into()).or_insert_with(|| (0, Arc::new(quad(m, half))));
        if mesh.0 != version { *mesh = (version, Arc::new(quad(m, half))); }
        let mesh = mesh.1.clone();
        let c: Vec<DVec3> = [0, 1, 2, 3, 0].iter().map(|k| mesh.verts[*k].as_dvec3()).collect();
        self.show(mesh, color, true);
        self.path(&c, [color[0], color[1], color[2], 0.9], false);
    }
}

impl App {
    /// The three surfaces of cut being drawn, recomputed when the case changes.
    fn sheets(&self, d: &mut Decor) {
        let c = &self.editor.case;
        if d.cache.version != self.editor.version {
            d.cache.version = self.editor.version;
            d.cache.sheets = c.ortho.cuts.iter().filter_map(|k| { let s = ortho::sheet(c, k)?; let m = ortho::surface(&s); Some((k.kind, Arc::new(s), Arc::new(m))) }).collect();
        }
    }
    /// The cut being drawn as a click under the mouse would make it. Its kind, when there is something to show.
    fn cut_forming(&self, d: &mut Decor) -> Option<Kind> {
        let Tool::Cut(k) = self.tool else { return None };
        let r = self.panes[3].rect.filter(|r| r.contains(self.pointer.to_array().into()))?;
        if self.drag.is_some() { return None; }
        let h = crate::tools::aim(self, self.pointer - Vec2::new(r.min.x, r.min.y))?;
        let mut c = ortho::cut(&self.editor.case, k)?.clone();
        ortho::add(&mut c, h.at, h.view);
        let key = (self.editor.version, c.clone());
        if d.cache.forming.as_ref().is_none_or(|f| f.0 != key) {
            let s = ortho::sheet_only(&self.editor.case, &c).map(|s| { let m = Arc::new(ortho::surface(&s)); (Arc::new(s), m) });
            d.cache.forming = Some((key, s));
        }
        let made = d.cache.forming.as_ref().and_then(|f| f.1.clone());
        let mut dot = if c.points.is_empty() { BLUE } else { ORANGE };
        if let Some((s, m)) = made {
            if s.lower.last() == Some(&true) { dot = DEEP_ORANGE; }
            d.show(m, [1.0, 0.35, 0.3, 0.3], true);
            d.entry_and_exit(&s);
        }
        if c.vertical.len() == 2 { d.path(&c.vertical, BLUE, true); }
        if c.points.len() > 1 && !k.split() { d.path(&ortho::smooth_line(&c.points, 12), ORANGE, true); }
        d.ball(h.at, 0.7, dot);
        Some(k)
    }
    pub fn sheet(&self, k: Kind) -> Option<&ortho::Sheet> { self.decor.cache.sheets.iter().find(|s| s.0 == k).map(|s| &*s.1) }

    pub fn section_now(&self) -> Option<&Cut2> { self.decor.cache.section.as_ref().filter(|_| self.ui.section.on).map(|s| &*s.2) }
    pub fn map_now(&self) -> Option<&Result<Arc<analysis::Map>, String>> { self.decor.cache.map.as_ref().filter(|_| self.ui.map.is_some()).map(|m| &m.2) }

    /// Only while they are being placed or read.
    pub fn marks_shown(&self) -> bool { self.show.landmarks || matches!(self.active, Section::Landmarks | Section::Frame) || matches!(self.tool, Tool::Landmark(_)) }
    pub fn refresh_decor(&mut self) {
        let mut d = std::mem::take(&mut self.decor);
        d.clear();
        if self.ui.more.print.open { crate::print::decor(self, &mut d); self.decor = d; return; }
        let version = self.editor.version;
        let case = &self.editor.case;
        let s = self.active;
        // --- Landmarks: only while they are being placed or read.
        if self.marks_shown() {
            // One of a former list (an old case) is kept in the file, not shown.
            for (id, l) in case.landmarks.iter().filter(|l| plan::landmarks::kind(l.0).is_some()) {
                let color = if l.ai { params::LANDMARK_AI_COLOUR } else { GREEN };
                let label = if self.ui.names { plan::landmarks::name(id).to_string() } else { String::new() };
                d.spot(Spot::Landmark(id.clone()), l.at, 1.1, color, label, matches!(s, Section::Landmarks | Section::Frame));
            }
        }
        if let Tool::Landmark(id) = &self.tool && plan::landmarks::under_mandible(id) {
            for o in case.of_role(plan::Role::Bone) { d.faded.insert(o.id, 0.3); }
        }
        if (s == Section::Frame || self.ui.planes_always) && self.ui.planes && let Some(f) = case.frame {
            use kernel::glam::DMat3;
            let half = frame::PLANE_SIZE / 2.0;
            for (name, m, c) in [("Frankfort", DMat3::IDENTITY, [0.3, 0.6, 1.0, 0.16]), ("Médiosagittal", DMat3::from_cols(DVec3::Y, DVec3::Z, DVec3::X), [1.0, 0.35, 0.35, 0.16]), ("Coronal", DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y), [0.4, 0.85, 0.4, 0.16])] {
                d.plane(&(f * DAffine3::from_mat3(m)), half, c, name, version);
            }
        }
        // --- Genioplasty being planned.
        if s == Section::Genio && case.genio.planned && case.genio.visible {
            if let Some(at) = genio::anchor(case) {
                let p: Vec<DVec3> = genio::outline(&case.genio).into_iter().map(|p| at.transform_point3(p)).collect();
                let key = d.cache.meshes.get("genio").filter(|m| m.0 == version).map(|m| m.1.clone()).unwrap_or_else(|| {
                    let mut t = vec![];
                    for i in 1..p.len() as u32 - 1 { t.push([0, i, i + 1]); }
                    let v = if p.len() > 4 { let mid = (p[4] + p[3]) / 2.0; let mut v: Vec<Vec3> = p.iter().map(|p| p.as_vec3()).collect(); v.push(mid.as_vec3()); let n = p.len() as u32; t = (0..n).map(|i| [n, i, (i + 1) % n]).collect(); v } else { p.iter().map(|p| p.as_vec3()).collect() };
                    Arc::new(Mesh::new(v, t))
                });
                d.cache.meshes.insert("genio".into(), (version, key.clone()));
                d.show(key, [1.0, 0.4, 0.3, 0.35], true);
                let mut loop_ = p.clone(); loop_.push(p[0]);
                d.path(&loop_, [1.0, 0.4, 0.3, 1.0], false);
            }
            for (p, _) in genio::stars(case) { d.ball(p, 1.0, [1.0, 0.9, 0.1, 1.0]); }
            for k in ["MF_R", "MF_L"] { if let Some(l) = case.landmarks.get(k) { d.spot(Spot::Landmark(k.into()), l.at, 1.1, GREEN, String::new(), true); } }
            if case.genio.see_through && let Some(id) = case.genio.source { d.faded.insert(id, params::CUT_BONE_ALPHA as f32); }
        }
        // --- The chin where it was, and the mandible a little see-through, while it is moved or screws are placed.
        if matches!(s, Section::Genio | Section::GenioMove) && let Some((o, was)) = genio::ghost(case) {
            // A hair towards the eye: the whole mandible has its own chin at that very place.
            let pose = Affine3A::from_translation(self.cam.back() * 0.3) * Affine3A::from_mat4(was.as_affine3().into());
            d.meshes.push(Extra { mesh: o.mesh.0.clone(), pose, color: [o.color[0], o.color[1], o.color[2], params::CHIN_GHOST_ALPHA as f32], flat: false });
        }
        let screwing = matches!(self.tool, Tool::Screw(_)) || matches!(self.drag, Some(crate::view::Drag::Spot(Spot::Screw(..))));
        let chin = movement::segment(case, Preset::Genio);
        if case.genio.see_through && (screwing || s == Section::GenioMove && chin.is_some_and(|o| o.movement.as_ref().is_some_and(|m| !m.locked))) {
            let bone = case.at(case.genio.source).or_else(|| ortho::bone(case, false));
            for o in bone.into_iter().chain(chin.filter(|_| screwing)) { d.faded.insert(o.id, params::MOVE_BONE_ALPHA as f32); }
        }
        // --- Orthognathic cuts being drawn.
        if s == Section::Ortho && case.ortho.cuts_visible {
            self.sheets(&mut d);
            // The cut in hand with one more point, under the mouse: it takes the place of the drawn one.
            let next = self.cut_forming(&mut d);
            let sheets: Vec<_> = d.cache.sheets.iter().filter(|s| next != Some(s.0)).map(|s| s.2.clone()).collect();
            for m in sheets { d.show(m, [1.0, 0.35, 0.3, 0.45], true); }
            // One cut in hand: the others would catch its clicks.
            for c in case.ortho.cuts.iter().filter(|c| !matches!(self.tool, Tool::Cut(k) if k != c.kind)) {
                for (i, p) in c.vertical.iter().enumerate() { d.spot(Spot::Vertical(c.kind, i), *p, 1.0, BLUE, String::new(), true); }
                let lower = d.cache.sheets.iter().find(|s| s.0 == c.kind).map_or(vec![], |s| s.1.lower.clone());
                for (i, p) in c.points.iter().enumerate() { d.spot(Spot::Point(c.kind, i), *p, 1.0, if lower.get(i) == Some(&true) { DEEP_ORANGE } else { ORANGE }, String::new(), true); }
                for (i, p) in c.stops.iter().enumerate() { if let Some(p) = p { d.spot(Spot::Stop(i), *p, 1.4, BLUE, String::new(), true); } }
                if next == Some(c.kind) { continue; }
                if let Some(s) = d.cache.sheets.iter().find(|s| s.0 == c.kind).map(|s| s.1.clone()) { d.entry_and_exit(&s); }
                if c.points.len() > 1 && !c.kind.split() { let l = ortho::smooth_line(&c.points, 12); d.path(&l, ORANGE, true); }
                if c.vertical.len() == 2 { d.path(&c.vertical, BLUE, true); }
            }
            // The ramus stands in front of the pterygomaxillary junction.
            if let Tool::Stop(_) = self.tool { let b = ortho::bone_for(case, Kind::Lefort).map(|b| b.id); for o in &case.objects { if Some(o.id) != b { d.faded.insert(o.id, 0.0); } } }
            if let Tool::Cut(k) = self.tool && k.split() && let Some(b) = ortho::bone_for(case, k) { d.faded.insert(b.id, 0.75); }
        }
        // --- Movements: where the followed points were and are. Nothing once the movement is locked.
        let presets: &[Preset] = match s { Section::GenioMove => &[Preset::Genio], Section::Lefort => &[Preset::Lefort, Preset::Bsso], Section::Condyle => &[Preset::ProxR, Preset::ProxL], _ => &[] };
        for o in presets.iter().filter_map(|p| movement::segment(case, *p)) {
            let Some(m) = o.movement.as_ref().filter(|m| !m.locked && o.visible) else { continue };
            for (name, was, to) in movement::tracked(case, o) {
                d.ball(to, 0.9, GREEN);
                if to.distance(was) > 0.05 { d.ball(was, 0.6, [0.8, 0.8, 0.8, 1.0]); d.path(&[was, to], YELLOW, true); }
                if m.labels && let Some(f) = case.frame { d.labels.push((to, format!("{name} : {}", movement::short_words(frame::clinical(&f.matrix3, to - was))), Color32::from_rgb(255, 240, 200))); }
            }
        }
        if s == Section::Lefort && case.ortho.show_plane && movement::segment(case, Preset::Lefort).is_some_and(|o| o.movement.as_ref().is_some_and(|m| !m.locked)) {
            let p = ceph::positions(case);
            if let (Some(a), Some(b), Some(c)) = (p.get("UI"), p.get("CUSP_R"), p.get("CUSP_L")) {
                let (a, b, c) = (a[1], b[1], c[1]);
                let x = (c - b).normalize_or_zero();
                let n = x.cross((b + c) / 2.0 - a).normalize_or_zero();
                let m = DAffine3::from_mat3_translation(kernel::glam::DMat3::from_cols(x, n.cross(x), n), (a + b + c) / 3.0);
                let o = params::OCCLUSAL_PLANE_COLOUR;
                d.plane(&m, 32.0, [o[0], o[1], o[2], 0.2], "occlusal", version);
            }
        }
        if s == Section::Condyle && case.ortho.show_axis && let Some([r, l]) = case.ortho.axis {
            let out = (l - r).normalize_or_zero() * 15.0;
            d.path(&[r - out, l + out], params::HINGE_AXIS_COLOUR, true);
            for p in [r, l] { d.ball(p, 1.2, params::HINGE_AXIS_COLOUR); }
        }
        if s == Section::Ceph {
            for (k, p) in ceph::positions(case) { d.ball(p[1], 1.0, GREEN); if p[0].distance(p[1]) > 0.05 { d.path(&p, YELLOW, true); } d.labels.push((p[1], plan::landmarks::name(k).into(), Color32::from_rgb(200, 235, 200))); }
        }
        // --- Section and analyses: asked for by their own switch, whatever the panel.
        self.section_decor(&mut d);
        if s == Section::Analysis || matches!(self.tool, Tool::Measure(_)) || self.ui.measures_always {
            for (i, m) in case.measures.iter().enumerate() {
                for (end, p) in [(false, m.a), (true, m.b)] { d.spot(Spot::Measure(i, end), p, 0.6, YELLOW, String::new(), true); }
                d.path(&[m.a, m.b], YELLOW, true);
                d.labels.push(((m.a + m.b) / 2.0, format!("{:.2} mm", m.a.distance(m.b)).replace('.', ","), Color32::from_rgb(255, 225, 70)));
            }
            if let Tool::Measure(Some(a)) = self.tool {
                d.ball(a, 0.6, YELLOW);
                let p = self.pointer - self.panes[3].rect.map_or(Default::default(), |r| kernel::glam::Vec2::new(r.min.x, r.min.y));
                if let Some(h) = self.pick(p) { d.path(&[a, h.at], YELLOW, true); d.labels.push(((a + h.at) / 2.0, format!("{:.2} mm", a.distance(h.at)).replace('.', ","), Color32::from_rgb(255, 225, 70))); }
            }
        }
        self.map_decor(&mut d);
        crate::more::decor(self, &mut d);
        self.decor = d;
    }

    fn section_decor(&self, d: &mut Decor) {
        let (case, u) = (&self.editor.case, &self.ui.section);
        if !u.on { return; }
        let Some(m) = section::matrix(case, u) else { return };
        let n = m.matrix3.z_axis;
        let depth = n.dot(m.translation);
        if u.slab_only {
            let half = u.thickness / 2.0;
            d.clip = [n.extend(depth + half).as_vec4(), (-n).extend(half - depth).as_vec4()];
        }
        if d.cache.section.as_ref().is_none_or(|c| c.0 != self.editor.version || c.1 != *u) {
            let all: Vec<_> = section::shown(case).map(|o| (o, section::outline(o, &m))).collect();
            let at = |p: [f64; 2]| m.transform_point3(DVec3::new(p[0], p[1], 0.0)).as_vec3();
            let mut c = Cut2 { lines: vec![], caps: vec![], overlaps: vec![] };
            for (o, cut) in &all {
                if u.contours { c.lines.extend(cut.lines.iter().map(|[a, b]| Line { a: at(*a), b: at(*b), color: rgba([o.color[0], o.color[1], o.color[2], 1.0]) })); }
                if u.caps && !cut.loops.is_empty() { c.caps.push((Arc::new(section::filled(&cut.loops, &m)), [o.color[0] * 0.8, o.color[1] * 0.8, o.color[2] * 0.8, 1.0])); }
            }
            if u.overlap { c.overlaps = section::overlaps(&all, &m).into_iter().map(|o| (o.a, o.b, o.area, Arc::new(o.mesh))).collect(); }
            d.cache.section = Some((self.editor.version, u.clone(), Arc::new(c)));
        }
        let c = d.cache.section.as_ref().unwrap().2.clone();
        if u.slab_only { for (m, k) in &c.caps { d.show(m.clone(), *k, true); } }
        for o in &c.overlaps { d.show(o.3.clone(), [1.0, 0.1, 0.1, 0.95], true); }
        if u.slab_only { d.deep.extend(c.lines.iter().copied()); } else { d.lines.extend(c.lines.iter().copied()); }
        if u.show_plane {
            let (centre, r) = self.bounds();
            let centre = centre.as_dvec3();
            let on = centre - n * (n.dot(centre) - depth);
            let p = DAffine3::from_mat3_translation(m.matrix3, on);
            let half = (r as f64).max(params::SECTION_PLANE_SIZE / 2.0);
            let facing = self.cam.back().as_dvec3().dot(n).abs() > 0.98;
            let key = d.cache.section.as_ref().map_or(0, |s| Arc::as_ptr(&s.2) as u64);
            if !facing { d.plane(&p, half, [0.2, 0.85, 1.0, 0.08], "section", key); }
        }
    }

    fn map_decor(&self, d: &mut Decor) {
        let Some((a, b)) = self.ui.map else { return };
        let (red, yellow) = self.ui.bands;
        if d.cache.map.as_ref().is_none_or(|m| m.0 != self.editor.version || m.1 != (a, b)) {
            d.cache.map = Some((self.editor.version, (a, b), analysis::distances(self.case(), a, b).map(Arc::new)));
            d.cache.bands = None;
        }
        let Some((_, _, Ok(map))) = &d.cache.map else { return };
        let (map, Some(o)) = (map.clone(), self.case().get(a)) else { return };
        if d.cache.bands.as_ref().is_none_or(|b| b.1 != (red, yellow)) {
            d.cache.bands = Some((0, (red, yellow), analysis::bands(&o.mesh, &map.distances, red as f32, yellow as f32).into_iter().map(Arc::new).collect()));
        }
        let pose = Affine3A::from_mat4(o.pose.as_affine3().into());
        for (m, c) in d.cache.bands.as_ref().unwrap().2.clone().into_iter().zip(analysis::BANDS) { d.meshes.push(Extra { mesh: m, pose, color: c, flat: false }); }
        d.faded.insert(a, 0.0); // the coloured surface stands in for it
        if self.ui.closest {
            let (dist, p, q) = map.closest;
            d.path(&[p, q], [1.0, 0.2, 1.0, 1.0], true);
            for p in [p, q] { d.ball(p, 0.5, [1.0, 0.2, 1.0, 1.0]); }
            d.labels.push((q, format!("{dist:.2} mm").replace('.', ","), Color32::from_rgb(255, 130, 255)));
        }
    }
}
