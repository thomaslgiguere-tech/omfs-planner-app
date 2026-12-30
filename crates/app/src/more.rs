//! Panels of the second half of the workflow: occlusion, splints, models, guides, printing.
use crate::app::{App, Paint, Section};
use crate::decor::Decor;
use crate::tools::{Spot, Tool};
use crate::widgets::*;
use eframe::egui::{Color32, RichText, Ui as Panel};
use kernel::Mesh;
use kernel::glam::Affine3A;
use plan::case::{Id, Role};
use plan::{params, registration};
use std::sync::Arc;

#[derive(Default)]
pub struct Ui {
    pub bite: crate::bite::Ui,
    pub splint: crate::splints::Ui,
    pub shop: crate::workshop::Ui,
    pub studio: crate::studio::Ui,
    pub strap: crate::straps::Ui,
    pub wrap: crate::wraps::Ui,
    pub swap: crate::swaps::Ui,
    pub pieces: crate::pieces::Ui,
    pub thick: crate::thick::Ui,
    pub begin: crate::begin::Ui,
    pub print: crate::print::Ui,
    /// The model whose settings changed: made again when the hand lets go.
    pub remake: Option<Id>,
    /// The skin being linked again: 1 working, 2 done.
    linking: Arc<std::sync::atomic::AtomicU8>,
    /// Scan whose distance map is shown.
    pub map: Option<Id>,
    map_kept: Option<(u64, Id, Vec<(Arc<Mesh>, [f32; 4])>)>,
}

pub fn decor(app: &App, d: &mut Decor) {
    // First: the coloured surface takes the place of the piece, and of what is drawn on it.
    crate::thick::decor(app, d);
    crate::bite::decor(app, d);
    crate::splints::decor(app, d);
    crate::workshop::decor(app, d);
    crate::studio::decor(app, d);
    crate::straps::decor(app, d);
    crate::wraps::decor(app, d);
    crate::swaps::decor(app, d);
    crate::models::decor(app, d);
    crate::pieces::decor(app, d);
    let case = app.case();
    if app.active == Section::Registration {
        for r in &case.registrations {
            // The pairs matter while one is placing or correcting them; refined, they leave the view.
            let placing = app.tool == Tool::Pair(r.scan);
            if r.frozen || (r.fit.is_some() && !placing) { continue; }
            let Some(o) = case.get(r.scan).filter(|o| o.visible) else { continue };
            for (i, p) in r.pairs.iter().enumerate() {
                let n = format!("{}", i + 1);
                d.spot(Spot::Pair(r.scan, i, false), o.pose.transform_point3(p.scan), 0.8, [1.0, 0.45, 0.1, 1.0], n.clone(), true);
                if let Some(t) = p.teeth { d.spot(Spot::Pair(r.scan, i, true), t, 0.8, [0.2, 0.75, 1.0, 1.0], n, true); }
            }
        }
        if let Some((_, id, l)) = &app.ui.more.map_kept && app.ui.more.map == Some(*id) && let Some(o) = case.get(*id).filter(|o| o.visible) {
            for (m, c) in l { d.meshes.push(crate::decor::Extra { mesh: m.clone(), pose: Affine3A::from_mat4(o.pose.as_affine3().into()), color: *c, flat: false }); }
            d.faded.insert(*id, 0.0);
        }
    }
    crate::canal::decor(app, d);
}

pub fn panels(app: &mut App, ui: &mut Panel) {
    use crate::panels::section;
    section(app, ui, Section::Occlusion, "Assise de l'occlusion", crate::bite::panel);
    section(app, ui, Section::Splint, "Splint et chape", crate::splints::splint);
    section(app, ui, Section::Model, "Création de modèle", crate::models::panel);
    section(app, ui, Section::Text, "Texte (gravure ou relief)", crate::splints::text);
    section(app, ui, Section::Guide, "Mode création (guide)", crate::workshop::panel);
    section(app, ui, Section::Create, "Mode création", crate::studio::panel);
    section(app, ui, Section::Print, "Imprimer", crate::print::pick);
}

/// Decimal commas; full stops stay.
pub fn comma(t: String) -> String {
    let b = t.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    t.char_indices().map(|(i, c)| if c == '.' && i > 0 && digit(i - 1) && digit(i + 1) { ',' } else { c }).collect()
}

pub fn registration(app: &mut App, ui: &mut Panel) {
    let scans: Vec<(Id, String)> = app.case().of_role(Role::Scan).map(|o| (o.id, o.name.clone())).collect();
    if scans.is_empty() { return help(ui, "Importez d'abord les empreintes (STL). Leur rôle doit être « Empreinte »."); }
    for (id, name) in scans { boxed(ui, &name, |ui| ui.push_id(id, |ui| one_scan(app, ui, id))); }
}

fn one_scan(app: &mut App, ui: &mut Panel, id: Id) {
    let r = registration::of(app.case(), id);
    let (teeth, bone) = registration::partners(app.case(), id);
    let free = app.job.is_none();
    if r.frozen {
        good(ui, "Position dentaire initiale cannée");
        if let Some(f) = &r.fit { help(ui, comma(format!("Écart moyen {:.2} mm, 95 % sous {:.2} mm", f.mean, f.p95))); }
        if ui.button("Décanner (refaire la superposition)").clicked() { app.now("Décanner", |c| { registration::unfreeze(c, id); Ok(()) }); }
        ui.separator();
        let fused = teeth.and_then(|t| registration::fused(app.case(), t)).cloned();
        ui.label("Couronnes précises sur les dents du CBCT");
        if wide(ui, if fused.is_some() { "Refaire" } else { "Donner les couronnes de l'empreinte aux dents" }).on_hover_text("Les couronnes deviennent celles de l'empreinte, au triangle près ; les racines ne bougent pas. L'original est gardé").clicked() { app.run("Couronnes de l'empreinte", Box::new(move |c, p| registration::fuse(c, id, p))); }
        if let (Some(f), Some(t)) = (fused, teeth) {
            help(ui, comma(format!("Écart moyen {:.3} mm, 95 % sous {:.3} mm, pire {:.2} mm", f.mean, f.p95, f.max)));
            if f.exact == 0 { bad(ui, format!("Couronnes seulement projetées : {}", f.note)); }
            ui.horizontal(|ui| {
                if ui.button("Dents du CBCT d'origine").clicked() { app.now("Dents du CBCT d'origine", |c| registration::restore(c, t)); }
                let seen = app.case().get(id).unwrap().visible;
                if toggle(ui, seen, "Empreinte").on_hover_text("Montrer ou cacher l'empreinte mise de côté").clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(id).unwrap().visible = !seen; Ok(()) }); }
            });
        }
        return;
    }
    app.object_of(ui, "Dents du CBCT", teeth, |o| o.role != Role::Analysis && o.id != id, |c| registration::of(c, id).teeth, |c, v| registration::of_mut(c, id).teeth = v);
    app.object_of(ui, "Os autour", bone, |o| o.role != Role::Analysis && o.id != id, |c| registration::of(c, id).bone, |c, v| registration::of_mut(c, id).bone = v);

    ui.label(RichText::new("1. Points communs").strong());
    let placing = app.tool == Tool::Pair(id);
    let full = r.pairs.iter().filter(|p| p.teeth.is_some()).count();
    ui.horizontal(|ui| {
        if toggle(ui, placing, "Placer des paires").on_hover_text("Un point sur l'empreinte, puis le même sur les dents du CBCT. Au moins 3, bien écartés").clicked() {
            app.stop_brush();
            app.tool = if placing { Tool::None } else { Tool::Pair(id) };
            if !placing && let Some(t) = teeth { app.now("Montrer", |c| { for k in [id, t] { c.get_mut(k).unwrap().visible = true; } Ok(()) }); }
            app.redraw();
        }
        if full >= 3 && ui.button("Superposer").clicked() { app.tool = Tool::None; app.tell("Superposer par points", |c| registration::align(c, id)); if let Some(t) = teeth { look_at(app, t); } }
    });
    ui.horizontal_wrapped(|ui| for (i, p) in r.pairs.iter().enumerate() {
        ui.label(RichText::new(format!("{}", i + 1)).color(if p.teeth.is_some() { GOOD } else { BAD }));
        if cross(ui).on_hover_text("Effacer cette paire").clicked() { app.now("Effacer une paire", |c| { registration::of_mut(c, id).pairs.remove(i); Ok(()) }); }
    });
    if let Some(e) = r.points_rms { help(ui, comma(format!("Écart aux points : {e:.2} mm"))); }

    ui.label(RichText::new("2. Couronnes utilisées").strong());
    ui.horizontal(|ui| {
        if ui.add_enabled(free, plan_button("Proposer")).on_hover_text("Ce qui touche les couronnes du CBCT ; la gencive est écartée").clicked() { app.run("Proposer les couronnes", Box::new(move |c, _| registration::suggest(c, id))); }
        if toggle(ui, app.painting(id, Paint::Crowns), "Retoucher au pinceau").on_hover_text("Glisser : ajouter. Ctrl : enlever, par exemple une restauration métallique").clicked() { app.paint(id, Paint::Crowns); }
    });
    let n = registration::count(&r.crowns);
    if n > 0 { help(ui, format!("{} points choisis", crate::panels::thousands(n))); }

    ui.label(RichText::new("3. Affiner").strong());
    if ui.add_enabled(free && n >= 100, plan_button("Affiner sur les couronnes")).clicked() { app.run("Affiner la superposition", Box::new(move |c, p| registration::refine(c, id, p))); app.ui.more.map = Some(id); }
    if let Some(f) = &r.fit {
        mark(ui, f.mean <= params::REG_WARN_ERROR && f.rms <= params::REG_WARN_ERROR, comma(format!("Moyenne {:.2} mm, RMS {:.2} mm, 95 % sous {:.2} mm", f.mean, f.rms, f.p95)));
        if f.mean.max(f.rms) > params::REG_WARN_ERROR { help(ui, comma(format!("Au-dessus de {} mm : vérifiez les points et les couronnes", params::REG_WARN_ERROR))); }
        let mut on = app.ui.more.map == Some(id);
        if ui.checkbox(&mut on, "Carte de distance").changed() { app.ui.more.map = on.then_some(id); app.redraw(); }
        if on {
            if app.ui.more.map_kept.as_ref().is_none_or(|k| k.0 != app.editor.version || k.1 != id) { app.ui.more.map_kept = registration::map(app.case(), id).map(|l| (app.editor.version, id, l.into_iter().map(|(m, c)| (Arc::new(m), c)).collect())); app.redraw(); }
            for (t, c) in [(format!("jusqu'à {} mm", params::REG_TARGET_ERROR), 2), (format!("jusqu'à {} mm", params::REG_WARN_ERROR), 1), ("au-delà".to_string(), 0)] { ui.horizontal(|ui| { dot(ui, plan::analysis::BANDS[c]); help(ui, comma(t)); }); }
        }
    }
    if ui.small_button("Remettre où elle était dans le fichier").clicked() { app.now("Position du fichier", |c| registration::reset(c, id)); }

    ui.label(RichText::new("4. Position zéro").strong());
    let ready = r.fit.is_some() || r.points_rms.is_some();
    if ui.add_enabled(ready, plan_button("Canner la position dentaire initiale")).on_hover_text("La place trouvée devient sa position zéro, pour l'occlusion et les mouvements. La forme ne change pas").clicked() { app.tool = Tool::None; app.stop_brush(); app.ui.more.map = None; app.tell("Canner la position dentaire", |c| registration::freeze(c, id)); }
}

pub fn plan_button(t: &str) -> eframe::egui::Button<'static> { eframe::egui::Button::new(RichText::new(t.to_string()).color(Color32::from_gray(230))) }

pub fn look_at(app: &mut App, id: Id) {
    let Some(o) = app.case().get(id) else { return };
    let to = app.cam.framed((o.center().as_vec3(), (o.mesh.max - o.mesh.min).length() / 2.0), app.view_size());
    app.go(to);
}


/// The skin that follows the bone: linked once, then live.
pub fn soft(app: &mut App, ui: &mut Panel) {
    use plan::soft;
    if soft::skin(app.case()).is_none() { return; }
    boxed(ui, "Tissus mous", |ui| {
        let Some(id) = soft::made(app.case()).map(|o| o.id) else {
            if ui.add_enabled(app.job.is_none(), plan_button("Lier les tissus mous")).on_hover_text("La peau suivra les segments, selon les rapports tissus mous / os de la littérature. La peau du patient ne change pas").clicked() { app.run("Lier les tissus mous", Box::new(soft::bind)); }
            return;
        };
        let own = soft::skin(app.case()).unwrap().id;
        ui.horizontal(|ui| {
            for (i, name, tip) in [(id, "Prédits", "La peau après les mouvements"), (own, "Profil préop", "La peau d'origine, en bleu clair transparent")] {
                let seen = app.case().get(i).unwrap().visible;
                if toggle(ui, seen, name).on_hover_text(tip).clicked() { app.now("Montrer ou cacher", |c| { c.get_mut(i).unwrap().visible = !seen; Ok(()) }); }
            }
            if ui.button("Vue de profil").on_hover_text("Coupe au milieu du visage : les deux profils se lisent").clicked() { profile(app); }
        });
        ui.horizontal(|ui| {
            if ui.small_button("Délier").on_hover_text("Remet la peau d'origine seule").clicked() { app.now("Délier les tissus mous", |c| { soft::unbind(c); Ok(()) }); }
            help(ui, "Estimation : à interpréter avec prudence.");
        });
    });
}
fn profile(app: &mut App) {
    use plan::section::{Plane, Section as Cut, view};
    app.ui.section = Cut { on: true, plane: Plane::Sagittal, use_frame: true, offset: 0.0, contours: true, show_plane: false, ..app.ui.section.clone() };
    let Some(r) = view(app.case(), &app.ui.section) else { return };
    let mut to = app.cam.framed(app.bounds(), app.view_size());
    (to.rot, to.ortho, to.auto_ortho) = (kernel::glam::Quat::from_mat3(&r.as_mat3()).normalize(), true, true);
    app.go(to);
}
/// The link is not in the file: found again out of the way, as soon as it is missing.
pub fn relink(app: &mut App) {
    use std::sync::atomic::Ordering::SeqCst;
    let busy = app.ui.more.linking.clone();
    if app.job.is_some() || busy.load(SeqCst) == 1 { return; }
    if busy.swap(0, SeqCst) == 2 { app.editor.soften(); app.redraw(); }
    if !plan::soft::waiting(app.case()) { return; }
    busy.store(1, SeqCst);
    let (case, ctx) = (app.case().clone(), app.ctx.clone());
    std::thread::spawn(move || { let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plan::soft::prepare(&case, &kernel::Progress::default()))); busy.store(2, SeqCst); ctx.request_repaint(); });
}

pub fn guide_follows(app: &mut App, ui: &mut Panel, segment: Id) { crate::workshop::follows(app, ui, segment); }
