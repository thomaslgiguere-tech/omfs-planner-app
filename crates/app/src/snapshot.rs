//! The 3D view as a picture, with what one needs to read it: section, position, scale.
use crate::app::App;
use crate::more::comma;
use crate::view::text;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, vec2};
use std::path::PathBuf;

/// The view without its helpers for a few frames, then the picture.
#[derive(Default)]
pub struct Snap { pub to: Option<PathBuf>, wait: u8 }

const NICE: [f32; 8] = [0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];
const BAR: f32 = 120.0;

/// Round length (mm) whose bar is close to 120 points on the screen.
fn bar(mm_per_point: f32) -> f32 { NICE.into_iter().min_by(|a, b| ((a / mm_per_point) - BAR).abs().total_cmp(&((b / mm_per_point) - BAR).abs())).unwrap() }

fn caption(app: &App) -> Vec<String> {
    let s = &app.ui.section;
    if !s.on { return vec![]; }
    use plan::section::Plane;
    let name = match s.plane {
        Plane::Object => format!("Plan de {}", app.case().at(s.object).map_or("l'objet", |o| &o.name)),
        p => format!("{} ({})", p.label(), if s.use_frame && app.case().frame.is_some() { "référentiel" } else { "axes de l'appareil" }),
    };
    vec![name, comma(format!("Position {:+.1} mm   Épaisseur {:.1} mm", s.offset, s.thickness))]
}

/// In the corner: always in a picture, and while the section is shown.
pub fn draw(app: &App, paint: &egui::Painter, r: Rect) {
    let taking = app.snap.to.is_some();
    if !(taking || app.ui.section.on) { return; }
    let mut at = r.left_bottom() + vec2(18.0, -16.0);
    if app.cam.ortho {
        let mm = app.cam.mm_per_pixel(app.view_size());
        let n = bar(mm);
        let end = at + vec2(n / mm, 0.0);
        for (w, c) in [(5.0, Color32::BLACK), (3.0, Color32::WHITE)] { for l in [[at, end], [at + vec2(0.0, 3.0), at - vec2(0.0, 7.0)], [end + vec2(0.0, 3.0), end - vec2(0.0, 7.0)]] { paint.line_segment(l, Stroke::new(w, c)); } }
        text(paint, end + vec2(8.0, 0.0), Align2::LEFT_CENTER, &comma(format!("{n} mm")), 15.0, Color32::WHITE);
        at.y -= 16.0;
    } else if app.ui.section.on { text(paint, at, Align2::LEFT_BOTTOM, "Perspective : pas d'échelle", 14.0, Color32::WHITE); at.y -= 20.0; }
    for l in caption(app).iter().rev() { text(paint, at, Align2::LEFT_BOTTOM, l, 15.0, Color32::WHITE); at.y -= 20.0; }
}

fn name(app: &App) -> String {
    let s = &app.ui.section;
    if !s.on { return "vue.png".into(); }
    comma(format!("coupe {} {:+.1} mm.png", s.plane.label().to_lowercase(), s.offset))
}

impl App {
    pub fn snapshot(&mut self) { let n = name(self); self.choose("Enregistrer l'image", services::system::Ask::Save(n), &[], |a, f| { let mut p = f[0].clone(); if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("png")) { let mut n = p.into_os_string(); n.push(".png"); p = n.into(); } a.snapshot_to(p); }); }
    pub fn snapshot_to(&mut self, to: PathBuf) { if self.full.pane.is_some_and(|k| k < 3) { self.enlarge(3); } self.snap = Snap { to: Some(to), wait: 4 }; self.redraw(); }

    /// Once per frame.
    pub fn take_snapshot(&mut self) {
        if self.snap.to.is_none() { return; }
        self.ctx.request_repaint();
        if self.snap.wait > 1 { self.snap.wait -= 1; return; }
        if self.snap.wait == 0 { return; }
        self.snap.wait = 0;
        let to = self.snap.to.clone().unwrap();
        let k = self.ctx.pixels_per_point();
        let (Some(r), tx) = (self.panes[3].rect, self.chosen.0.clone()) else { return };
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |i| {
            let p = |p: Pos2| [(p.x * k).round() as usize, (p.y * k).round() as usize];
            let ([x0, y0], [x1, y1]) = (p(r.min), p(r.max));
            let [w, h] = i.resolution();
            let (x1, y1) = (x1.min(w), y1.min(h));
            let raw: Vec<u8> = (y0..y1).flat_map(|y| i.pixels()[y * w + x0..y * w + x1].iter().flat_map(|c| c.to_array())).collect();
            let done = std::fs::write(&to, crate::gpu::png([(x1 - x0) as u32, (y1 - y0) as u32], &raw)).map(|_| to.file_name().unwrap_or_default().to_string_lossy().into_owned()).map_err(|e| e.to_string());
            let _ = tx.send((Box::new(move |a: &mut App, _| { a.snap.to = None; match done { Ok(n) => a.say(format!("Image enregistrée : {n}")), Err(e) => a.warn(format!("Image non enregistrée : {e}")) } a.redraw(); }), vec![]));
        })));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_round_scale() { assert_eq!([0.02, 0.1, 0.17, 0.5].map(super::bar), [2.0, 10.0, 20.0, 50.0]); }
}
