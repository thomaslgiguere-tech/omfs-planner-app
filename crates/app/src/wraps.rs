//! The shell around an object: a line drawn across it, then its settings; what it invents is shown in its own colour,
//! wherever one is in the program.
use crate::app::{App, Section};
use crate::decor::{Decor, Extra};
use crate::more::plan_button;
use crate::tools::Tool;
use crate::widgets::*;
use crate::workshop::ray;
use eframe::egui::{Color32, RichText, Ui as Panel};
use kernel::Mesh;
use kernel::glam::{Affine3A, Vec2};
use plan::case::Id;
use plan::params;
use plan::wrap::{self, Wrap};
use std::sync::Arc;

#[derive(Default)]
pub struct Ui {
    /// What is typed, until the shell is made again.
    draft: Option<Wrap>,
    /// The invented part of each shell shown: (shell, object, its surface).
    new: Vec<(u64, u64, Option<Arc<Mesh>>)>,
}

pub fn take(app: &mut App, id: Id) {
    app.stop_brush();
    app.show.handles = false;
    app.tool = if matches!(app.tool, Tool::Wrap(_)) { Tool::None } else { Tool::Wrap(id) };
    app.redraw();
}

fn run(app: &mut App, w: Wrap) { app.run("Enveloppe", Box::new(move |c, p| wrap::make(c, w, p))); }

pub fn along(app: &mut App, id: Id, from: Vec2, to: Vec2) {
    if from.distance(to) < 12.0 { return app.warn("Glissez pour tracer une ligne à travers l'objet"); }
    let (a, b, m) = (ray(app, from), ray(app, to), ray(app, (from + to) / 2.0));
    let Some(o) = app.case().get(id) else { return };
    let far = (o.center() - m.0).dot(m.1);
    let (a, b) = (a.0 + a.1 * (far / a.1.dot(m.1)), b.0 + b.1 * (far / b.1.dot(m.1)));
    let up = (app.cam.rot * kernel::glam::Vec3::Y).as_dvec3();
    let n = (b - a).cross(m.1).normalize();
    match wrap::start(app.case(), id, a, if n.dot(up) < 0.0 { -n } else { n }) {
        Ok(w) => { app.tool = Tool::None; app.ui.more.wrap.draft = None; run(app, w); }
        Err(e) => app.warn(e),
    }
}

pub fn before_frame(app: &mut App) {
    let c = &app.editor.case;
    let shown: Vec<(Id, Arc<Mesh>, Arc<Mesh>)> = c.studio.wraps.iter().filter_map(|w| { let o = c.get(w.object).filter(|o| o.visible)?; Some((w.object, o.mesh.0.clone(), c.get(w.of)?.mesh.0.clone())) }).collect();
    let known = std::mem::take(&mut app.ui.more.wrap.new);
    app.ui.more.wrap.new = shown.into_iter().map(|(id, m, of)| known.iter().find(|k| (k.0, k.1) == (m.uid, of.uid)).cloned().unwrap_or_else(|| {
        let new = wrap::invented(&m, &of, wrap::source(c, id).unwrap());
        let part = m.part(|t| new[t as usize]).0;
        // A hair in front, so that the two do not fight.
        let n = part.normals();
        let skin = (!part.is_empty()).then(|| Arc::new(Mesh::new(part.verts.iter().zip(n).map(|(v, n)| *v + *n * 0.05).collect(), part.tris.clone())));
        (m.uid, of.uid, skin)
    })).collect();
}
pub fn decor(app: &App, d: &mut Decor) {
    let c = app.case();
    for w in &c.studio.wraps {
        let Some(o) = c.get(w.object).filter(|o| o.visible) else { continue };
        let fade = d.faded.get(&o.id).copied().unwrap_or(1.0);
        let Some(m) = app.ui.more.wrap.new.iter().find(|n| n.0 == o.mesh.uid).and_then(|n| n.2.clone()).filter(|_| fade > 0.0) else { continue };
        let k = params::WRAP_INVENTED_COLOR;
        d.meshes.push(Extra { mesh: m, pose: Affine3A::from_mat4(o.pose.as_affine3().into()), color: [k[0], k[1], k[2], o.color[3] * fade], flat: false });
    }
}

/// The settings of the chosen shell.
pub fn panel(app: &mut App, ui: &mut Panel) {
    let Some(now) = app.selected.filter(|_| app.active == Section::Create).and_then(|i| wrap::get(app.case(), i)).cloned() else { app.ui.more.wrap.draft = None; return };
    let mut w = app.ui.more.wrap.draft.clone().filter(|d| d.object == now.object).unwrap_or(now.clone());
    let free = app.job.is_none();
    let mut go = false;
    boxed(ui, "Enveloppe", |ui| {
        let k = params::WRAP_INVENTED_COLOR.map(|x| (x * 255.0) as u8);
        ui.label(RichText::new("Violet : surface inventée, rien de mesuré dessous.").color(Color32::from_rgb(k[0].saturating_add(40), k[1].saturating_add(60), k[2].saturating_add(20))));
        ui.add_enabled_ui(free, |ui| {
            for (label, v, n) in [("Jeu", &mut w.gap, fine(0.0, 20.0)), ("Épaisseur", &mut w.thickness, fine(0.5, 20.0)), ("Lissage", &mut w.smooth, mm(5.0, 200.0)), ("Déplacer la limite", &mut w.shift, mm(-200.0, 200.0))] {
                let (new, over) = number(ui, label, *v, n);
                if let Some(x) = new { *v = x; }
                go |= over;
            }
            help(ui, "Lissage : plus il est grand, plus l'enveloppe passe par-dessus les creux.");
            go |= ui.checkbox(&mut w.over_cuts, "Continuer par-dessus les faces plates").on_hover_text("Là où l'examen s'arrête, la surface est coupée net : l'enveloppe continue la forme au lieu de suivre la coupe").changed();
            if ui.add(plan_button("Autre côté")).on_hover_text("Couvrir l'autre côté de la ligne").clicked() { w = w.turned(); go = true; }
        });
    });
    if go && w != now && free { run(app, w.clone()); }
    // Kept while it is typed or being made; the case has the last word after.
    app.ui.more.wrap.draft = (w != now).then_some(w);
}
