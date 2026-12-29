//! Small pieces of the panels, all looking the same.
use crate::app::App;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, pos2, vec2};
use plan::case::{Case, Id, Object};

pub const GOOD: Color32 = Color32::from_rgb(125, 210, 130);
pub const BAD: Color32 = Color32::from_rgb(255, 150, 90);
pub const DIM: Color32 = Color32::from_gray(155);

pub fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.spacing.button_padding = vec2(7.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.interaction.tooltip_delay = 0.4;
    });
}

pub fn help(ui: &mut Ui, t: impl Into<String>) { ui.label(RichText::new(comma(t.into())).size(11.5).color(DIM)); }
pub fn good(ui: &mut Ui, t: impl Into<String>) { mark(ui, true, t); }
pub fn bad(ui: &mut Ui, t: impl Into<String>) { mark(ui, false, t); }
use crate::more::comma;
/// A drawn tick or warning: the font has no reliable signs.
pub fn mark(ui: &mut Ui, ok: bool, t: impl Into<String>) {
    ui.horizontal_wrapped(|ui| { sign(ui, Some(ok)); ui.label(RichText::new(comma(t.into())).color(if ok { ui.visuals().text_color() } else { BAD })); });
}
/// Done, wrong, or not yet.
pub fn sign(ui: &mut Ui, ok: Option<bool>) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
    let c = r.center();
    let p = ui.painter();
    match ok {
        Some(true) => { p.add(egui::Shape::line(vec![c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5), c + vec2(4.5, -4.0)], Stroke::new(2.0, GOOD))); }
        Some(false) => {
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -5.5), c + vec2(6.0, 5.0), c + vec2(-6.0, 5.0)], Color32::TRANSPARENT, Stroke::new(1.5, BAD)));
            p.line_segment([c + vec2(0.0, -2.0), c + vec2(0.0, 1.5)], Stroke::new(1.5, BAD));
            p.circle_filled(c + vec2(0.0, 3.3), 0.9, BAD);
        }
        None => { p.circle_stroke(c, 4.0, Stroke::new(1.2, DIM)); }
    }
}

/// The main thing to do here.
pub fn big(ui: &mut Ui, t: &str) -> egui::Response {
    let w = ui.available_width();
    ui.add_sized([w, 30.0], egui::Button::new(RichText::new(t).strong().color(Color32::WHITE)).fill(Color32::from_rgb(48, 98, 160)))
}
pub fn wide(ui: &mut Ui, t: impl Into<String>) -> egui::Response { let w = ui.available_width(); ui.add_sized([w, 24.0], egui::Button::new(t.into())) }
/// A button that stays pressed.
pub fn toggle(ui: &mut Ui, on: bool, t: impl Into<String>) -> egui::Response { ui.add(egui::Button::new(t.into()).selected(on)) }
pub fn cross(ui: &mut Ui) -> egui::Response {
    let (r, a) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let (c, k) = (r.center(), if a.hovered() { BAD } else { DIM });
    for s in [-1.0, 1.0] { ui.painter().line_segment([c + vec2(-3.5, -3.5 * s), c + vec2(3.5, 3.5 * s)], Stroke::new(1.6, k)); }
    a
}
pub fn eye(ui: &mut Ui, on: bool) -> egui::Response {
    let (r, a) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click());
    let (c, k) = (r.center(), if on { Color32::from_gray(215) } else { Color32::from_gray(90) });
    let arc = |s: f32| (0..=12).map(|i| { let t = i as f32 / 12.0; pos2(c.x - 7.0 + 14.0 * t, c.y - s * 4.5 * (t * std::f32::consts::PI).sin()) }).collect::<Vec<_>>();
    ui.painter().add(egui::Shape::line(arc(1.0), Stroke::new(1.4, k)));
    ui.painter().add(egui::Shape::line(arc(-1.0), Stroke::new(1.4, k)));
    if on { ui.painter().circle_filled(c, 2.2, k); } else { ui.painter().line_segment([c + vec2(-6.0, 5.0), c + vec2(6.0, -5.0)], Stroke::new(1.4, k)); }
    a.on_hover_text(if on { "Visible. Cliquer pour cacher" } else { "Caché. Cliquer pour montrer" })
}
pub fn padlock(ui: &mut Ui, locked: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::click());
    let color = if locked { Color32::from_gray(150) } else { GOOD };
    let body = egui::Rect::from_center_size(r.center() + vec2(0.0, 3.0), vec2(11.0, 8.0));
    ui.painter().rect_filled(body, 1.5, color);
    let (l, t) = (body.left() + 2.0, body.top());
    let right = if locked { t } else { t - 3.5 }; // open shackle
    ui.painter().add(egui::Shape::line(vec![pos2(l, t), pos2(l, t - 4.0), pos2(l + 1.5, t - 6.0), pos2(l + 5.5, t - 6.0), pos2(l + 7.0, t - 4.0), pos2(l + 7.0, right)], Stroke::new(1.6, color)));
    response.on_hover_text(if locked { "Verrouillé : ni clic, ni déplacement. Cliquer pour ouvrir" } else { "Libre. Cliquer pour verrouiller" })
}
pub fn dot(ui: &mut Ui, c: [f32; 4]) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    let c = c.map(|c| (c * 255.0) as u8);
    ui.painter().circle_filled(r.center(), 5.0, Color32::from_rgb(c[0], c[1], c[2]));
}

/// A box with a title, like Blender's.
pub fn boxed<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE.fill(Color32::from_gray(38)).corner_radius(5.0).inner_margin(7.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() { ui.label(RichText::new(title).strong()); }
        body(ui)
    }).inner
}

/// How a number is written: its unit, decimals, step of the mouse.
#[derive(Clone, Copy)]
pub struct Num { pub unit: &'static str, pub min: f64, pub max: f64, pub digits: usize, pub speed: f64 }
pub const fn mm(min: f64, max: f64) -> Num { Num { unit: " mm", min, max, digits: 1, speed: 0.05 } }
/// Whole numbers of something.
pub const fn unit(min: f64, max: f64, unit: &'static str) -> Num { Num { unit, min, max, digits: 0, speed: (max - min) / 400.0 } }
pub const fn fine(min: f64, max: f64) -> Num { Num { unit: " mm", min, max, digits: 2, speed: 0.01 } }
pub const fn deg(min: f64, max: f64) -> Num { Num { unit: "°", min, max, digits: 1, speed: 0.1 } }
pub const fn count(min: f64, max: f64) -> Num { Num { unit: "", min, max, digits: 0, speed: 0.1 } }
pub const fn part() -> Num { Num { unit: "", min: 0.0, max: 1.0, digits: 2, speed: 0.005 } }

/// With a comma, and never « -0,0 ».
pub fn shown(v: f64, digits: usize) -> String {
    let t = format!("{v:.digits$}").replace('.', ",");
    if t.starts_with('-') && t.chars().all(|c| "-0,".contains(c)) { t[1..].into() } else { t }
}

/// Name on the left, number on the right: drag it, or click and type. Returns the new value while it changes.
pub fn number(ui: &mut Ui, label: &str, value: f64, n: Num) -> (Option<f64>, bool) {
    let mut v = value;
    let mut out = (None, false);
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(label).truncate()).on_hover_text(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui.add_sized([92.0, 22.0], egui::DragValue::new(&mut v).range(n.min..=n.max).suffix(n.unit).fixed_decimals(n.digits).speed(n.speed)
                .custom_parser(|s| s.replace(',', ".").trim_end_matches(|c: char| c.is_alphabetic() || c == '°' || c == ' ').trim().parse().ok())
                .custom_formatter(move |v, _| shown(v, n.digits)));
            if r.changed() && v != value { out.0 = Some(v); }
            out.1 = r.drag_stopped() || r.lost_focus();
        });
    });
    out
}

impl App {
    /// A number of the case: a whole drag is one step.
    pub fn number(&mut self, ui: &mut Ui, label: &str, n: Num, get: impl Fn(&Case) -> f64, set: impl FnOnce(&mut Case, f64)) -> bool {
        let (new, over) = number(ui, label, get(self.case()), n);
        if let Some(v) = new { self.slide(label, |c| set(c, v)); }
        if over { self.editor.release(); }
        new.is_some()
    }

    pub fn tick(&mut self, ui: &mut Ui, label: &str, tip: &str, get: impl Fn(&Case) -> bool, set: impl FnOnce(&mut Case, bool)) -> bool {
        let mut on = get(self.case());
        let r = ui.checkbox(&mut on, label);
        let changed = if tip.is_empty() { r } else { r.on_hover_text(tip) }.changed();
        if changed { self.now(label, |c| { set(c, on); Ok(()) }); }
        changed
    }

    /// Choose among several words.
    pub fn choice<T: Copy + PartialEq>(&mut self, ui: &mut Ui, label: &str, all: &[(T, &str)], get: impl Fn(&Case) -> T, set: impl FnOnce(&mut Case, T)) {
        let now = get(self.case());
        let mut new = None;
        ui.horizontal_wrapped(|ui| for (v, name) in all { if ui.selectable_label(now == *v, *name).clicked() && now != *v { new = Some(*v); } });
        if let Some(v) = new { self.now(label, |c| { set(c, v); Ok(()) }); }
    }

    /// Which object plays this part. `found`: the one used when nothing is chosen.
    pub fn object_of(&mut self, ui: &mut Ui, label: &str, found: Option<Id>, keep: impl Fn(&Object) -> bool, get: impl Fn(&Case) -> Option<Id>, set: impl FnOnce(&mut Case, Option<Id>)) {
        let now = get(self.case());
        let new = choose_object(ui, self.case(), label, now, found, keep);
        if let Some(v) = new { self.now(label, |c| { set(c, v); Ok(()) }); }
    }
}

pub fn choose_object(ui: &mut Ui, case: &Case, label: &str, now: Option<Id>, found: Option<Id>, keep: impl Fn(&Object) -> bool) -> Option<Option<Id>> {
    let mut new = None;
    let name = |id: Option<Id>| case.at(id).map(|o| o.name.clone());
    ui.horizontal(|ui| {
        if !label.is_empty() { ui.label(label); }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let shown = name(now).unwrap_or_else(|| name(found).map_or("choisir…".into(), |n| format!("{n} (trouvé)")));
            egui::ComboBox::from_id_salt((label, "objet")).width((ui.available_width() - 4.0).min(210.0)).selected_text(shown).truncate().show_ui(ui, |ui| {
                if ui.selectable_label(now.is_none(), if found.is_some() { "Automatique" } else { "Aucun" }).clicked() { new = Some(None); }
                for o in case.objects.iter().filter(|o| keep(o)) { if ui.selectable_label(now == Some(o.id), &o.name).clicked() { new = Some(Some(o.id)); } }
            });
        });
    });
    new.filter(|n| *n != now)
}

/// Which folds inside the panels are open, and those to open again after a refresh.
#[derive(Clone, Default)]
pub struct Folds { pub now: std::collections::BTreeMap<String, bool>, pub wanted: std::collections::BTreeMap<String, bool> }
impl Folds {
    pub fn with<T>(ctx: &egui::Context, f: impl FnOnce(&mut Folds) -> T) -> T { ctx.data_mut(|d| f(d.get_temp_mut_or_default(egui::Id::unique("plis")))) }
}
/// Every fold goes through here, to come back as it was.
pub fn folding<T>(ui: &mut egui::Ui, key: &str, head: egui::CollapsingHeader, show: impl FnOnce(egui::CollapsingHeader, &mut egui::Ui) -> egui::CollapsingResponse<T>) {
    let wanted = Folds::with(ui.ctx(), |f| f.wanted.remove(key));
    let r = show(if wanted.is_some() { head.open(wanted) } else { head }, ui);
    let open = wanted.unwrap_or(r.openness > 0.5);
    Folds::with(ui.ctx(), |f| if f.now.get(key) != Some(&open) { f.now.insert(key.into(), open); });
}
