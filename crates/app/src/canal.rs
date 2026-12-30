//! The nerve canal in two colours: read in the CBCT, or guessed by the AI.
use crate::app::App;
use crate::decor::{Decor, Extra};
use crate::widgets::*;
use eframe::egui::Ui as Panel;
use kernel::glam::Affine3A;
use plan::{Object, canal, params};

/// After everything else: it follows what the other tools fade or move.
pub fn decor(app: &App, d: &mut Decor) {
    let case = app.case();
    for o in case.of_role(plan::Role::Nerve).filter(|o| o.visible && app.session.as_ref().is_none_or(|s| s.id != o.id)) {
        let fade = d.faded.get(&o.id).copied().unwrap_or(1.0);
        if fade == 0.0 { continue; }
        let Some(k) = canal::of(case, o).filter(|k| !k.sure()) else { continue };
        let at = d.poses.get(&o.id).copied().unwrap_or(o.pose);
        let pose = Affine3A::from_mat4(at.as_affine3().into());
        for (m, c) in [(&k.read, o.color), (&k.guessed, params::CANAL_GUESSED)] {
            if !m.is_empty() { d.meshes.push(Extra { mesh: m.clone(), pose, color: [c[0], c[1], c[2], o.color[3] * fade], flat: false }); }
        }
        d.faded.insert(o.id, 0.0);
    }
}

/// What the two colours mean, and how much of each.
pub fn legend(app: &App, ui: &mut Panel, o: &Object) {
    let Some(k) = canal::of(app.case(), o) else { return };
    ui.horizontal(|ui| {
        dot(ui, o.color); help(ui, "visible sur le scan");
        dot(ui, params::CANAL_GUESSED); help(ui, "deviné par l'IA");
    }).response.on_hover_text("Visible : une paroi entoure le canal sur le scan. Deviné : le scan ne la montre pas, la position peut être bonne ou non. À vérifier sur les coupes dans les deux cas");
    for t in canal::said(&k) { help(ui, t); }
}
