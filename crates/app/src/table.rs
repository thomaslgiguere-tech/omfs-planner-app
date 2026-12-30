//! The window of the movements over the view: taken anywhere it follows the hand, a corner makes it larger or smaller.
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Ui as Panel, Vec2, pos2, vec2};
use plan::json::{Data, Json};

const MARGIN: f32 = 14.0;
const SIZES: std::ops::RangeInclusive<f32> = 0.6..=3.0;
/// Points, how near a corner the hand takes it.
const CORNER: f32 = 14.0;
const CORNERS: [Align2; 4] = [Align2::LEFT_TOP, Align2::RIGHT_TOP, Align2::LEFT_BOTTOM, Align2::RIGHT_BOTTOM];

/// Held by one of its corners, at some distance of the same corner of the view: it stays put when the view changes size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place { corner: usize, off: Vec2, pub size: f32, grab: Option<Grab> }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab { Whole(Vec2), Corner { from: f32, size: f32 } }

impl Default for Place { fn default() -> Self { Place { corner: 3, off: Vec2::splat(-MARGIN), size: 1.0, grab: None } } }

fn point(r: Rect, corner: usize) -> Pos2 { CORNERS[corner].pos_in_rect(&r) }

impl Place {
    /// Where it was left, the last time.
    pub fn kept() -> Self {
        let Ok([c, x, y, size]) = <[f32; 4]>::load(services::system::settings().get("tableau")) else { return Self::default() };
        if ![x, y, size].iter().all(|v| v.is_finite()) || !(0.0..4.0).contains(&c) { return Self::default(); }
        Place { corner: c as usize, off: vec2(x, y), size: size.clamp(*SIZES.start(), *SIZES.end()), grab: None }
    }
    fn keep(&self) -> Result<(), String> { services::system::remember("tableau", Json::Arr([self.corner as f32, self.off.x, self.off.y, self.size].iter().map(|v| v.save()).collect())) }

    /// Held by that corner of where it is now.
    fn hold(&mut self, view: Rect, now: Rect, corner: usize) { self.corner = corner; self.off = point(now, corner) - point(view, corner); }
    fn at(&self, view: Rect) -> Pos2 { point(view, self.corner) + self.off }
    /// By the corner nearest to one of the view's: when its content grows, it grows towards the middle.
    fn settle(&mut self, view: Rect, now: Rect) {
        let c = now.center() - view.center();
        self.hold(view, now, (c.x > 0.0) as usize + 2 * (c.y > 0.0) as usize);
    }
}

/// Shows it and follows the hand. True: something went wrong while keeping its place.
pub fn show(ctx: &egui::Context, view: Rect, place: &mut Place, content: impl FnOnce(&mut Panel, f32)) -> Result<bool, String> {
    let k = place.size;
    let id = Id::unique("tableau");
    let r = egui::Area::new(id).fixed_pos(place.at(view)).pivot(CORNERS[place.corner]).constrain_to(view).sense(Sense::click_and_drag()).show(ctx, |ui| {
        let s = ui.style_mut();
        for f in s.text_styles.values_mut() { f.size *= k; }
        s.spacing.item_spacing *= k;
        s.spacing.interact_size *= k;
        s.spacing.button_padding *= k;
        // The hand takes the window, not its text.
        s.interaction.selectable_labels = false;
        egui::Frame::NONE.fill(Color32::from_rgb(18, 20, 26)).corner_radius(6.0).inner_margin(10.0 * k).show(ui, |ui| content(ui, k));
    }).response;
    let now = r.rect;
    let hand = ctx.pointer_latest_pos().unwrap_or(now.center());
    // Where the button went down: a drag is only known a few points later.
    let took = ctx.input(|i| i.pointer.press_origin()).unwrap_or(hand);
    let mut over = r.contains_pointer() || place.grab.is_some();
    let mut done = false;
    // Corners first: they are above the window itself.
    egui::Area::new(id.with("coins")).fixed_pos(now.min).order(egui::Order::Foreground).constrain(false).show(ctx, |ui| for c in 0..4 {
        let at = point(now, c);
        let a = ui.interact(Rect::from_center_size(at, Vec2::splat(2.0 * CORNER)).intersect(view), id.with(("coin", c)), Sense::drag());
        let fixed = 3 - c;
        if a.drag_started() { place.hold(view, now, fixed); place.grab = Some(Grab::Corner { from: took.distance(point(now, fixed)).max(1.0), size: k }); }
        if a.dragged() && let Some(Grab::Corner { from, size }) = place.grab {
            // No larger than what the view can hold, on that side.
            let room = view.size() / (now.size() / k).max(Vec2::splat(1.0));
            place.size = (size * hand.distance(point(now, fixed)) / from).clamp(*SIZES.start(), SIZES.end().min(room.x.min(room.y)).max(*SIZES.start()));
        }
        if a.hovered() || a.dragged() {
            over = true;
            ctx.set_cursor_icon(if c == 0 || c == 3 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw });
            let (x, y) = (vec2(if c % 2 == 0 { 12.0 } else { -12.0 }, 0.0), vec2(0.0, if c < 2 { 12.0 } else { -12.0 }));
            let l = egui::Stroke::new(2.0, Color32::from_rgb(120, 170, 230));
            for d in [x, y] { ctx.layer_painter(ui.layer_id()).line_segment([at, at + d], l); }
        }
        done |= a.drag_stopped();
    });
    if r.double_clicked() { *place = Place::default(); done = true; }
    if r.drag_started() { place.hold(view, now, 0); place.grab = Some(Grab::Whole(took - now.min)); }
    if r.dragged() && let Some(Grab::Whole(by)) = place.grab {
        let room = (view.max - now.size()).max(view.min);
        let to = (hand - by).clamp(view.min, pos2(room.x, room.y));
        place.off = to - point(view, place.corner);
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint();
    }
    done |= r.drag_stopped();
    if done {
        let held = place.grab.take().is_some();
        // The last step of the hand is not drawn yet: what is kept follows it.
        if held { let to = Rect::from_min_size(corner_min(place, view, now.size() * place.size / k), now.size() * place.size / k); place.settle(view, to); }
        ctx.request_repaint();
        place.keep()?;
    }
    Ok(over)
}

fn corner_min(p: &Place, view: Rect, size: Vec2) -> Pos2 { CORNERS[p.corner].anchor_size(p.at(view), size).min }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_where_it_was_left() {
        let view = Rect::from_min_size(pos2(10.0, 20.0), vec2(1000.0, 800.0));
        let mut p = Place::default();
        let size = vec2(300.0, 120.0);
        assert_eq!(corner_min(&p, view, size), pos2(1010.0 - 14.0 - 300.0, 820.0 - 14.0 - 120.0));
        for (x, y, corner) in [(30.0, 40.0, 0), (600.0, 50.0, 1), (40.0, 600.0, 2), (650.0, 650.0, 3)] {
            let now = Rect::from_min_size(pos2(x, y), size);
            p.settle(view, now);
            assert_eq!((p.corner, corner_min(&p, view, size)), (corner, now.min));
            // A larger view: at the same distance of its own corner.
            let wide = Rect::from_min_size(view.min, view.size() + vec2(200.0, 100.0));
            let by = vec2(if corner % 2 == 1 { 200.0 } else { 0.0 }, if corner > 1 { 100.0 } else { 0.0 });
            assert_eq!(corner_min(&p, wide, size), now.min + by);
        }
    }
}
