//! Panels of the second half of the workflow: occlusion, splints, models, guides, printing.
use crate::app::App;
use crate::decor::Decor;
use crate::widgets::help;
use eframe::egui::Ui as Panel;
use plan::case::Id;

#[derive(Default)]
pub struct Ui {}

pub fn decor(_app: &App, _d: &mut Decor) {}
pub fn panels(_app: &mut App, _ui: &mut Panel) {}
pub fn registration(_app: &mut App, ui: &mut Panel) { help(ui, "Pas encore construit"); }
pub fn new_case(_app: &mut App, _ui: &mut Panel) {}
pub fn soft(_app: &mut App, _ui: &mut Panel) {}
pub fn guide_follows(_app: &mut App, _ui: &mut Panel, _segment: Id) {}
