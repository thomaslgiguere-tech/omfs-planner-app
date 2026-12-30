//! The free workshop: every tool at hand from the start, on any object. What comes from the patient is copied at the
//! first change, without having to think of it.
use plan::params::CMD;
use crate::app::{App, Section};
use crate::decor::{Decor, Extra};
use crate::more::{comma, plan_button};
use crate::tools::Tool;
use crate::widgets::*;
use crate::workshop::{self, fold, tool};
use eframe::egui::{RichText, ScrollArea, Ui as Panel};
use kernel::glam::{Affine3A, DVec3, Vec3};
use plan::case::{Case, Id, Object, Role};
use plan::splint::fr;
use plan::studio::{self, Blend, Meet, Shaped};
use plan::{guide, model, parts};

#[derive(Default)]
pub struct Ui {
    /// The objects to unite with the part, or to take from it.
    pub with: Vec<Id>,
    /// Open edges and pieces of the mesh shown.
    state: Option<(u64, (usize, usize))>,
    /// The object seen in a mirror, while its plane is being placed.
    flipped: Option<(u64, std::sync::Arc<kernel::Mesh>)>,
}

const CHOSEN: [f32; 4] = [1.0, 0.55, 0.15, 1.0];

/// The object under the tools: the selected one, else the last one worked on.
pub fn chosen(app: &App) -> Option<Id> { let c = app.case(); c.at(app.selected).or_else(|| c.at(c.guide.target).filter(|o| o.visible)).map(|o| o.id) }

/// The object ready to be changed. In the free workshop, what comes from the patient is copied, and with `melt` the
/// pieces united to it become part of its surface. Elsewhere: the object as it is.
pub fn mine(app: &mut App, id: Id, melt: bool) -> Option<Id> {
    if app.active != Section::Create { return Some(id); }
    let o = app.case().get(id)?;
    let (own, melt, turn, name) = (studio::own(app.case(), o), melt && studio::layered(o), studio::wrong_way(o), o.name.clone());
    if own && !melt && !turn && o.visible { app.selected = Some(id); return Some(id); }
    let new = app.now(if own && melt { "Fondre les pièces unies" } else if own { "Remettre à l'endroit" } else { "Copie modifiable" }, |c| { let id = studio::ready(c, id)?; if melt { studio::melt(c, id)?; } c.guide.target = Some(id); Ok(id) })?;
    app.selected = Some(new);
    if !own { app.say(format!("{name} vient du patient ou du plan : vous travaillez sur une copie, l'original est caché et intact")); }
    else if melt { app.say(format!("Pièces unies et coupes fondues dans la surface ({CMD}+Z pour les ravoir séparées)")); }
    else if turn { app.say("Ce fichier avait ses faces à l'envers : elles sont remises à l'endroit"); }
    Some(new)
}

pub fn decor(app: &App, d: &mut Decor) {
    if app.active != Section::Create { return; }
    draw_mirror(app, d);
    for o in app.ui.more.studio.with.iter().filter_map(|i| app.case().get(*i)).filter(|o| o.visible) {
        d.faded.insert(o.id, 0.0);
        d.meshes.push(Extra { mesh: o.mesh.0.clone(), pose: Affine3A::from_mat4(o.pose.as_affine3().into()), color: CHOSEN, flat: false });
    }
}

// --- The mirror

pub fn before_frame(app: &mut App) {
    let Tool::Mirror(id, _) = &app.tool else { app.ui.more.studio.flipped = None; return };
    let Some(m) = app.case().get(*id).map(|o| o.mesh.clone()) else { app.tool = Tool::None; return };
    if app.ui.more.studio.flipped.as_ref().is_none_or(|f| f.0 != m.uid) { app.ui.more.studio.flipped = Some((m.uid, std::sync::Arc::new(studio::flipped(&m)))); }
}
fn mirrored(app: &mut App, id: Id, plane: Option<studio::Mirror>) {
    app.stop_brush();
    let Some((new, said)) = app.now("Miroir", |c| { let p = plane.or_else(|| studio::median(c)).ok_or("Le plan médian du patient n'est pas défini")?; studio::mirror(c, id, p) }) else { return };
    app.tool = Tool::None;
    app.selected = Some(new);
    app.say(said);
}
pub fn click_mirror(app: &mut App, h: crate::tools::Hit) {
    let Tool::Mirror(id, mut l) = app.tool.clone() else { return };
    l.push(h.at);
    if l.len() < 3 { app.tool = Tool::Mirror(id, l); return; }
    match studio::through([l[0], l[1], l[2]]) { Ok(p) => mirrored(app, id, Some(p)), Err(e) => app.warn(e) }
}
/// The points of the plane, and the object on the other side as soon as the mouse shows the third.
fn draw_mirror(app: &App, d: &mut Decor) {
    let Tool::Mirror(id, l) = &app.tool else { return };
    let gold = [1.0, 0.85, 0.2, 1.0];
    for p in l { d.ball(*p, 0.8, gold); }
    let Some(r) = app.panes[3].rect.filter(|r| app.drag.is_none() && r.contains(app.pointer.to_array().into())) else { return };
    let Some(h) = crate::tools::aim(app, app.pointer - kernel::glam::Vec2::new(r.min.x, r.min.y)) else { return };
    if let Some(a) = l.last() { d.path(&[*a, h.at], gold, true); }
    if l.len() < 2 { return; }
    let (Ok(p), Some(o), Some((_, m))) = (studio::through([l[0], l[1], h.at]), app.case().get(*id), &app.ui.more.studio.flipped) else { return };
    d.path(&[l[0], h.at], gold, true);
    d.path(&[l[0], l[1]], gold, true);
    d.meshes.push(Extra { mesh: m.clone(), pose: Affine3A::from_mat4(studio::across(&o.pose, p).as_affine3().into()), color: [0.3, 0.75, 1.0, 0.6], flat: false });
}

pub fn add_with(app: &mut App, id: Id) { let l = &mut app.ui.more.studio.with; if l.contains(&id) { l.retain(|x| *x != id); } else { l.push(id); } app.redraw(); }

/// A shape was put down: it can be moved and sized at once.
pub fn placed(app: &mut App, k: Shaped, at: DVec3, normal: DVec3) {
    if let Some(id) = app.now(k.label(), |c| Ok(studio::add_form(c, k, at, normal))) { app.tool = Tool::None; app.selected = Some(id); app.show.handles = true; }
}

pub fn panel(app: &mut App, ui: &mut Panel) {
    let at = chosen(app);
    let keep = |o: &Object| o.role != Role::Analysis && (o.visible || Some(o.id) == at);
    if let Some(v) = choose_object(ui, app.case(), "Objet", at, None, keep) {
        app.stop_brush();
        app.tool = Tool::None;
        app.selected = v;
        if v.is_none() { app.now("Aucun objet", |c| { c.guide.target = None; Ok(()) }); }
        app.redraw();
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(app.job.is_none(), plan_button("Ajouter un STL…")).on_hover_text("N'importe quel STL. On peut aussi le glisser dans la fenêtre").clicked() { crate::panels::ask_files(app); }
        let Some(id) = at else { return };
        if ui.add_enabled(app.job.is_none(), plan_button("Séparer les pièces")).on_hover_text("Un STL qui contient plusieurs objets : chacun devient un objet à part, avec sa couleur, même ceux cachés à l'intérieur. L'original est caché et intact").clicked() {
            app.stop_brush();
            app.tool = Tool::None;
            app.show.handles = false;
            app.run("Séparer les pièces", Box::new(move |c, p| studio::split(c, id, p)));
        }
        if ui.button("Copier").on_hover_text("Une copie libre ; l'original est caché").clicked() { app.stop_brush(); if let Some(n) = app.now("Copier", |c| guide::copy(c, id)) { app.selected = Some(n); } }
        let known = studio::median(app.case()).is_some();
        if known && ui.button("Miroir").on_hover_text("La même pièce de l'autre côté du plan médian du patient. L'original ne bouge pas").clicked() { mirrored(app, id, None); }
        let placing = matches!(app.tool, Tool::Mirror(..));
        if toggle(ui, placing, if known { "Miroir par 3 points" } else { "Miroir" }).on_hover_text("Trois clics donnent le plan ; la pièce apparaît de l'autre côté avant le dernier. L'original ne bouge pas").clicked() {
            app.stop_brush();
            app.show.handles = false;
            app.tool = if placing { Tool::None } else { Tool::Mirror(id, vec![]) };
            app.redraw();
        }
        let on = app.show.handles && app.selected == Some(id) && app.case().get(id).is_some_and(|o| !o.locked);
        if toggle(ui, on, "Déplacer").on_hover_text("Flèches et anneaux. Au clavier : G et R").clicked() {
            app.stop_brush();
            app.tool = Tool::None;
            if on { app.show.handles = false; } else if mine(app, id, false).is_some() { app.show.handles = true; }
            app.redraw();
        }
    });
    let Some(id) = at else {
        help(ui, "Cliquez un objet dans la vue, ajoutez un STL ou placez une forme : tous les outils s'appliquent ensuite.");
        fold(ui, "Formes et socle", true, |ui| forms(app, ui, None));
        crate::swaps::align(app, ui);
        crate::swaps::replace(app, ui);
        return;
    };
    let own = app.case().get(id).is_some_and(|o| studio::own(app.case(), o));
    if !own { help(ui, "Il vient du patient ou du plan : une copie se fait d'elle-même au premier changement, l'original reste intact."); }
    let problem = app.case().guide.problem.clone();
    for p in problem.lines() { bad(ui, p); }
    crate::straps::panel(app, ui);
    crate::wraps::panel(app, ui);
    crate::swaps::align(app, ui);
    fold(ui, "Unir et soustraire", true, |ui| unite(app, ui, id));
    crate::swaps::replace(app, ui);
    fold(ui, "Couper", false, |ui| workshop::trims(app, ui, id, true));
    fold(ui, "Pinceaux et polissage", false, |ui| workshop::brushes(app, ui, id));
    fold(ui, "Zone choisie", false, |ui| zone(app, ui, id));
    fold(ui, "Formes et socle", false, |ui| forms(app, ui, Some(id)));
    fold(ui, "Trous, tubes et sangle", false, |ui| {
        workshop::holes(app, ui, id);
        ui.separator();
        workshop::bars(app, ui, id);
        ui.separator();
        if toggle(ui, matches!(app.tool, Tool::Strap(_)), "Sangle").on_hover_text("Une bande ou un tube qui suit la surface d'un point à l'autre. Un objet à part, à unir ensuite").clicked() { crate::straps::take(app); }
    });
    fold(ui, "Texte sur la pièce", false, |ui| if own { crate::splints::writing(app, ui, id); } else { on_a_copy(app, ui, id); });
    fold(ui, "Nettoyer le maillage", false, |ui| clean(app, ui, id));
    fold(ui, "Vis, manchons et pins", false, |ui| if own { workshop::screws(app, ui); ui.separator(); workshop::drills(app, ui, id); ui.separator(); workshop::pin(app, ui, id); } else { on_a_copy(app, ui, id); });
    boxed(ui, "Vérifier et exporter", |ui| crate::splints::finish(app, ui, id));
}

fn on_a_copy(app: &mut App, ui: &mut Panel, id: Id) { if ui.button("Travailler sur une copie").on_hover_text("L'original est caché et reste intact").clicked() { mine(app, id, false); } }

fn unite(app: &mut App, ui: &mut Panel, id: Id) {
    app.ui.more.studio.with.retain(|w| *w != id && app.editor.case.get(*w).is_some_and(|o| o.visible));
    // What one made or just added comes first, the patient's anatomy after.
    let mut l: Vec<(bool, Id, String)> = app.case().objects.iter().filter(|o| o.visible && o.id != id && !o.mesh.is_empty() && o.role != Role::Analysis).map(|o| (!studio::own(app.case(), o), o.id, o.name.clone())).collect();
    l.sort_by_key(|x| (x.0, std::cmp::Reverse(x.1)));
    if l.is_empty() { help(ui, "Il faut un deuxième objet visible : ajoutez un STL ou une forme."); } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Avec").strong());
            if toggle(ui, app.tool == Tool::With, "Choisir dans la vue").clicked() { app.stop_brush(); app.tool = if app.tool == Tool::With { Tool::None } else { Tool::With }; app.redraw(); }
        });
        ScrollArea::vertical().id_salt("avec").max_height(150.0).min_scrolled_height(150.0).show(ui, |ui| for (_, w, name) in l {
            let mut on = app.ui.more.studio.with.contains(&w);
            if ui.checkbox(&mut on, name).changed() { add_with(app, w); }
        });
        let with = app.ui.more.studio.with.clone();
        let ready = !with.is_empty() && app.job.is_none();
        let go = |app: &mut App, how: Blend| {
            app.stop_brush();
            app.tool = Tool::None;
            app.show.handles = false;
            let with = std::mem::take(&mut app.ui.more.studio.with);
            app.run(how.label(), Box::new(move |c, p| studio::combine(c, id, &with, how, p)));
        };
        if ui.add_enabled_ui(ready, |ui| big(ui, "Unir")).inner.on_hover_text("Un seul volume. Les autres objets sont cachés, jamais modifiés").clicked() { go(app, Blend::Union); }
        ui.add_enabled_ui(ready, |ui| ui.horizontal(|ui| {
            if ui.button("Soustraire").on_hover_text("Enlève de la pièce tout ce que les objets choisis occupent").clicked() { go(app, Blend::Subtract); }
            if ui.button("Garder le commun").on_hover_text("Un nouvel objet : seulement là où ils se chevauchent").clicked() { go(app, Blend::Common); }
        }));
        ui.label("Si les pièces ne se touchent pas tout à fait");
        app.choice(ui, "Pièces qui ne se touchent pas", &[(Meet::Fill, "Combler"), (Meet::Bring, "Rapprocher"), (Meet::Plain, "Laisser")], |c| c.studio.meet, |c, v| c.studio.meet = v);
        help(ui, match app.case().studio.meet { Meet::Fill => "Rien ne bouge : les fentes entre les deux sont remplies.", Meet::Bring => "La pièce ajoutée glisse au plus court jusqu'au contact.", Meet::Plain => "Union simple : une fente reste une fente." });
        if app.case().studio.meet != Meet::Plain { app.number(ui, "Fente fermée jusqu'à", fine(0.1, 5.0), |c| c.studio.reach, |c, v| c.studio.reach = v); }
    }
    let Some(o) = app.case().get(id) else { return };
    let steps: Vec<(u32, String, f64)> = parts::steps(o).iter().filter(|s| studio::from(s).is_some()).map(|s| (s.id, s.name.clone(), s.effect)).collect();
    if !steps.is_empty() { ui.separator(); }
    for (s, name, v) in steps {
        ui.push_id(("uni", s), |ui| ui.horizontal(|ui| {
            ui.add(eframe::egui::Label::new(name).truncate()).on_hover_text(format!("{} mm³", fr(v, 1)));
            if cross(ui).on_hover_text("La reprendre : l'objet redevient séparé").clicked() { app.now("Reprendre une pièce", |c| studio::take_back(c, id, s)); }
        }));
    }
    if app.case().get(id).is_some_and(studio::layered) && ui.button("Fondre dans la pièce").on_hover_text("Unions et coupes ne sont plus modifiables, mais les pinceaux atteignent les joints. Se fait tout seul en prenant un pinceau").clicked() { mine(app, id, true); }
}

fn zone(app: &mut App, ui: &mut Panel, id: Id) {
    workshop::area(app, ui, id);
    let ready = app.job.is_none() && (!guide::area_of(app.case(), id).0.is_empty() || app.painting(id, crate::app::Paint::Area));
    ui.separator();
    app.number(ui, "Distance", mm(0.1, 20.0), |c| c.studio.push, |c, v| c.studio.push = v);
    ui.add_enabled_ui(ready, |ui| ui.horizontal(|ui| for (t, sign, tip) in [("Pousser", 1.0, "La zone monte de cette distance, droit hors de la surface"), ("Creuser", -1.0, "La zone descend de cette distance dans la pièce")] {
        if ui.button(t).on_hover_text(tip).clicked() { app.stop_brush(); app.tell(t, |c| studio::push(c, id, sign * c.studio.push)); }
    }));
    ui.separator();
    app.number(ui, "Jeu", fine(0.0, 5.0), |c| c.studio.gap, |c, v| c.studio.gap = v);
    app.number(ui, "Épaisseur", mm(0.5, 10.0), |c| c.studio.thickness, |c, v| c.studio.thickness = v);
    if ui.add_enabled(ready, plan_button("Coque sur la zone")).on_hover_text("Un nouvel objet posé sur la zone, comme un guide. La pièce ne change pas").clicked() {
        app.stop_brush();
        if let Some(n) = app.now("Coque sur la zone", |c| studio::shell(c, id, c.studio.gap, c.studio.thickness)) { app.selected = Some(n); app.say("Coque créée : elle est maintenant l'objet choisi"); }
    }
    ui.separator();
    if ui.add_enabled_ui(app.job.is_none(), |ui| toggle(ui, matches!(app.tool, Tool::Wrap(_)), "Enveloppe autour de l'objet")).inner.on_hover_text("Sans rien peindre : une coque lisse autour de tout l'objet, jusqu'à une ligne que vous tracez. Elle continue là où il a un trou ou s'arrête trop tôt ; cette partie inventée reste en violet").clicked() { crate::wraps::take(app, id); }
}

fn forms(app: &mut App, ui: &mut Panel, id: Option<Id>) {
    ui.horizontal(|ui| for k in Shaped::ALL { tool(app, ui, k.label(), "Un clic pour le placer, puis tapez ses dimensions", Tool::Form(*k)); });
    let Some(id) = id else { return };
    let (cam, name) = (app.cam, app.case().get(id).map_or(String::new(), |o| o.name.clone()));
    if ui.button("Socle sous la pièce").on_hover_text("Un bloc plat sous la pièce, tel que vous la voyez : le bas de l'écran est le bas du socle. Unissez-le ensuite").clicked() {
        app.stop_brush();
        let (down, side) = (-(cam.rot * Vec3::Y).as_dvec3(), (cam.rot * Vec3::X).as_dvec3());
        if app.now("Socle", |c| { let s = studio::stand(c, id, down, side)?; c.guide.target = Some(id); Ok(s) }).map(|s| app.ui.more.studio.with = vec![s]).is_some() { app.selected = Some(id); app.say(format!("Socle placé sous {name} : cliquez « Unir » pour les joindre")); }
    }
    // The stand waiting to be united keeps its sizes at hand.
    let with = app.ui.more.studio.with.clone();
    for f in std::iter::once(id).chain(with) { sizes(app, ui, f); }
}
fn sizes(app: &mut App, ui: &mut Panel, id: Id) {
    let Some(k) = studio::form(app.case(), id).map(|f| f.kind) else { return };
    ui.label(RichText::new(app.case().get(id).map_or(String::new(), |o| o.name.clone())).strong());
    let l: &[&str] = match k { Shaped::Cylinder => &["Diamètre", "Longueur"], Shaped::Block => &["Largeur", "Profondeur", "Hauteur"], Shaped::Ball => &["Diamètre"] };
    ui.push_id(("forme", id), |ui| for (i, name) in l.iter().enumerate() { app.number(ui, name, fine(0.1, 300.0), move |c: &Case| studio::form(c, id).map_or(0.0, |f| f.size[i]), move |c, v| { let _ = studio::resize(c, id, i, v); }); });
    if k != Shaped::Ball { let least = studio::form(app.case(), id).map_or(0.0, |f| if k == Shaped::Block { f.size.min_element() } else { f.size.x.min(f.size.y) }); ui.push_id(("arrondi", id), |ui| app.number(ui, "Arrondi des bords", fine(0.0, least / 2.0), move |c: &Case| studio::form(c, id).map_or(0.0, |f| f.edge), move |c, v| { let _ = studio::soften(c, id, v); })); }
}

fn clean(app: &mut App, ui: &mut Panel, id: Id) {
    let Some(o) = app.case().get(id) else { return };
    let (uid, tris) = (parts::base(o).0.uid, parts::base(o).tris.len());
    if app.ui.more.studio.state.is_none_or(|s| s.0 != uid) { app.ui.more.studio.state = Some((uid, studio::state(o))); }
    let (open, pieces) = app.ui.more.studio.state.unwrap().1;
    help(ui, format!("{} triangles", crate::panels::thousands(tris)));
    mark(ui, open == 0, if open == 0 { "Surface fermée".into() } else { format!("{} bords ouverts", crate::panels::thousands(open)) });
    if pieces > 1 { help(ui, format!("{} morceaux. Plusieurs objets dans ce fichier ? « Séparer les pièces », en haut, avant de réparer", crate::panels::thousands(pieces))); }
    let free = app.job.is_none();
    let run = |app: &mut App, name: &str, f: fn(&mut Case, Id, &kernel::Progress) -> Result<String, String>| { app.stop_brush(); if let Some(id) = mine(app, id, true) { app.run(name, Box::new(move |c, p| f(c, id, p))); } };
    ui.add_enabled_ui(free, |ui| ui.horizontal_wrapped(|ui| {
        if ui.button("Réparer").on_hover_text("Ferme les petits trous, enlève les miettes et les bulles").clicked() { run(app, "Réparer", |c, id, _| studio::mend(c, id)); }
    }));
    if open > 0 && ui.add_enabled(free, plan_button("Fermer sur un socle")).on_hover_text("Pour une empreinte : parois droites et base plate, sans bouger un seul point de sa surface").clicked() { app.stop_brush(); app.run("Modèle sur socle", Box::new(move |c, p| model::make(c, id, p))); }
    app.number(ui, "Finesse", fine(0.1, 1.0), |c| c.guide.cell, |c, v| c.guide.cell = v);
    if ui.add_enabled(free, plan_button("Refaire le maillage")).on_hover_text("Tout en petits triangles égaux, toujours fermé. Pour une surface qui se croise").clicked() { run(app, "Refaire le maillage", guide::remesh); }
    app.number(ui, "Écart permis", fine(0.005, 0.5), |c| c.studio.lighten, |c, v| c.studio.lighten = v);
    if ui.add_enabled(free, plan_button("Alléger")).on_hover_text(comma("Moins de triangles ; la surface ne bouge pas de plus que l'écart permis".into())).clicked() { run(app, "Alléger", |c, id, _| studio::lighten(c, id, c.studio.lighten)); }
}
