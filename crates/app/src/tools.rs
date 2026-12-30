//! What a click on a surface does, tool by tool, and the placed points that slide under the mouse.
use crate::app::{App, Section};
use kernel::glam::{DVec3, Vec2};
use plan::case::{Case, Id, Measure, Role};
use plan::ortho::Kind;
use plan::{landmarks, occlusion, ortho, registration};

#[derive(Clone, Copy, Debug)]
pub struct Hit { pub object: Id, pub at: DVec3, pub normal: DVec3, pub view: DVec3, pub tri: u32 }

#[derive(Clone, PartialEq, Debug)]
pub enum Tool {
    None,
    Landmark(&'static str),
    Measure(Option<DVec3>),
    Cut(Kind),
    Stop(usize),
    /// Pairs of points of a scan and its CBCT teeth.
    Pair(Id),
    /// Two points an occlusal spring brings together, by its name.
    Spring(String),
    /// A badly labelled piece of a segmentation.
    Piece,
    /// Cuts between the teeth, chosen on their lines.
    Cuts,
    /// Cuts of a printed model (its scan), chosen or placed freely from above.
    Saw(Id),
    /// How far the splint covers the teeth; the cap's line; holes for the wire.
    Cover,
    Curve,
    Wire,
    /// A text on a part: its first click, then its second.
    Text(Id, Option<(DVec3, DVec3)>),
    /// The guide workshop. A screw: in, then out. A sleeve slides along a screw under the mouse.
    Screw(Option<DVec3>),
    Sleeve,
    /// Points around the zone of a guide.
    Outline,
    Fixation,
    Irrigation(Option<DVec3>),
    Trim,
    Bar(Option<(DVec3, DVec3)>),
    /// A pin's receiving part: the guide clicked, then it follows the mouse in the plane of the cut.
    Female(Option<Id>),
    /// `true`: between the printed models.
    Arm(bool),
    Rest,
    /// The free workshop: the objects to unite with the part; a simple shape about to be placed.
    With,
    Form(plan::studio::Shaped),
    /// A strap laid along points: the part and the first point, until there is a second.
    Strap(Option<(Id, DVec3)>),
    /// Three points of the plane an object is mirrored in.
    Mirror(Id, Vec<DVec3>),
    /// The lower limit of the shell around an object, drawn as a line.
    Wrap(Id),
    /// Pairs of points of two objects to align.
    Match,
    /// A line across one of them: the part kept (`true`), or the part replaced.
    Divide(bool),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Spot { Cover(usize), Curve(usize), Outline(usize), Strap(usize), Spring(usize, bool), Pair(Id, usize, bool), Match(usize, bool), Landmark(String), Vertical(Kind, usize), Point(Kind, usize), Stop(usize), Measure(usize, bool), Screw(usize, bool), Sleeve(u32), Pin(u32, bool) }

impl Tool {
    pub fn takes_slices(&self) -> bool { matches!(self, Tool::Landmark(_)) }
    pub fn needs_surface(&self) -> bool { !matches!(self, Tool::Sleeve | Tool::Trim | Tool::Female(Some(_)) | Tool::Form(_) | Tool::Wrap(_) | Tool::Divide(_)) }
    pub fn workshop(&self) -> bool { matches!(self, Tool::Screw(_) | Tool::Sleeve | Tool::Fixation | Tool::Irrigation(_) | Tool::Trim | Tool::Bar(_) | Tool::Female(_) | Tool::Arm(_) | Tool::Rest) }
}

/// The surface a click means for the tool in hand.
pub fn aim(app: &App, p: Vec2) -> Option<Hit> {
    let ray = app.cam.ray(p, app.view_size());
    match &app.tool {
        // Root apices are inside the bone: the click goes through it.
        Tool::Landmark(id) if landmarks::under_mandible(id) => app.pick_where(ray, |o| o.role == Role::Teeth).or_else(|| app.pick(p)),
        Tool::Cut(k) => app.pick_cut(ray, *k),
        Tool::Stop(_) => { let id = ortho::bone_for(app.case(), Kind::Lefort)?.id; app.pick_where(ray, |o| o.id == id) }
        Tool::Pair(scan) => { let id = if registration::starts(app.case(), *scan) { *scan } else { registration::partners(app.case(), *scan).0? }; app.pick_where(ray, |o| o.id == id) }
        Tool::Spring(key) => { let o = &app.case().occlusion; let id = if occlusion::starts(app.case(), key) { o.upper? } else { o.lower? }; app.pick_where(ray, |x| x.id == id) }
        Tool::Cover | Tool::Curve => app.pick_where(ray, |o| crate::splints::can_aim(app, o.id)),
        Tool::Wire => { let id = plan::splint::current(app.case(), app.selected)?.id; app.pick_where(ray, |o| o.id == id) }
        Tool::Text(id, _) => app.pick_where(ray, |o| o.id == *id),
        Tool::Piece => app.pick_where(ray, |o| app.case().seg.as_ref().is_some_and(|s| s.index(o.id).is_some())),
        Tool::Outline => crate::workshop::aim_bone(app, p),
        Tool::Strap(_) => crate::straps::aim(app, p),
        Tool::Match => crate::swaps::aim(app, p),
        Tool::With => { let id = crate::studio::chosen(app); app.pick_where(ray, |o| Some(o.id) != id) }
        t if t.workshop() => crate::workshop::aim(app, p),
        _ => app.pick(p),
    }
}

pub fn aim_for(app: &App, s: &Spot, p: Vec2) -> Option<Hit> {
    let ray = app.cam.ray(p, app.view_size());
    match s {
        Spot::Landmark(id) if landmarks::under_mandible(id) => app.pick_where(ray, |o| o.role == Role::Teeth).or_else(|| app.pick(p)),
        Spot::Vertical(k, _) | Spot::Point(k, _) => app.pick_cut(ray, *k),
        Spot::Stop(_) => { let id = ortho::bone_for(app.case(), Kind::Lefort)?.id; app.pick_where(ray, |o| o.id == id) }
        Spot::Spring(_, upper) => { let o = &app.case().occlusion; let id = if *upper { o.upper? } else { o.lower? }; app.pick_where(ray, |x| x.id == id) }
        Spot::Pair(scan, _, teeth) => { let id = if *teeth { registration::partners(app.case(), *scan).0? } else { *scan }; app.pick_where(ray, |o| o.id == id) }
        Spot::Outline(_) => crate::workshop::aim_bone(app, p),
        Spot::Strap(_) => crate::straps::aim(app, p),
        Spot::Match(_, moves) => crate::swaps::aim_end(app, *moves, p),
        Spot::Cover(_) | Spot::Curve(_) => app.pick_where(ray, |o| crate::splints::can_aim(app, o.id)),
        Spot::Screw(..) | Spot::Sleeve(_) | Spot::Pin(..) => crate::workshop::aim_spot(app, s, p),
        _ => app.pick(p),
    }
}

pub fn click(app: &mut App, h: Hit) {
    match app.tool.clone() {
        Tool::None | Tool::Cuts | Tool::Saw(_) | Tool::Form(_) | Tool::Wrap(_) | Tool::Divide(_) => {}
        Tool::Match => { app.now("Point d'alignement", |c| plan::swap::click(c, h.at)); }
        Tool::With => crate::studio::add_with(app, h.object),
        Tool::Strap(_) => crate::straps::click(app, h),
        Tool::Mirror(..) => crate::studio::click_mirror(app, h),
        Tool::Outline => { app.now("Point du contour", |c| plan::outline::add(c, h.object, h.at)); }
        Tool::Piece => crate::begin::click(app, h.object, h.at),
        Tool::Screw(_) | Tool::Sleeve | Tool::Fixation | Tool::Irrigation(_) | Tool::Trim | Tool::Bar(_) | Tool::Female(_) | Tool::Arm(_) | Tool::Rest => crate::workshop::click(app, h),
        Tool::Cover | Tool::Curve | Tool::Wire | Tool::Text(..) => crate::splints::click(app, h),
        Tool::Spring(key) => if app.now("Ressort", |c| occlusion::click(c, &key, h.at)).is_some() && occlusion::starts(app.case(), &key) {
            // This one is whole: the next named one still missing, or done.
            app.tool = occlusion::NAMED.iter().skip_while(|n| n.0 != key).skip(1).find(|n| app.case().occlusion.springs.iter().all(|s| s.key != n.0)).map_or(Tool::None, |n| Tool::Spring(n.0.into()));
            if key == "R6" && app.case().occlusion.springs.iter().all(|s| s.key != "L6") { app.tool = Tool::Spring("L6".into()); }
            if key.parse::<u32>().is_ok() { app.tool = Tool::Spring(occlusion::free_key(app.case())); }
        },
        Tool::Landmark(id) => place(app, id, h.at, Some(h.object)),
        Tool::Measure(None) => app.tool = Tool::Measure(Some(h.at)),
        Tool::Measure(Some(a)) => { app.now("Mesurer", |c| { c.measures.push(Measure { a, b: h.at }); Ok(()) }); app.tool = Tool::Measure(None); }
        Tool::Cut(k) => { app.now("Point de coupe", |c| ortho::click(c, k, h.at, h.view)); }
        Tool::Pair(scan) => { app.now("Point de superposition", |c| registration::click(c, scan, h.at)); }
        Tool::Stop(side) => {
            app.now("Stop postérieur", |c| { let l = c.ortho.cuts.iter_mut().find(|c| c.kind == Kind::Lefort).ok_or("Tracez d'abord le Le Fort")?; l.stops[side] = Some(h.at); Ok(()) });
            app.tool = if side == 0 && ortho::cut(app.case(), Kind::Lefort).is_some_and(|c| c.stops[1].is_none()) { Tool::Stop(1) } else { Tool::None };
            app.see_stop();
        }
    }
    app.redraw();
}

fn place(app: &mut App, id: &'static str, at: DVec3, on: Option<Id>) {
    // From the condyles' panel: the two condyles, and nothing else after them.
    let next = if app.active == Section::Condyle { ["HA_R", "HA_L"].into_iter().find(|k| *k != id && app.case().mark(k).is_none()) } else { landmarks::next_missing(app.case(), id) };
    if app.now(&format!("Repère : {}", landmarks::name(id)), |c| { landmarks::place(c, id, at, on)?; plan::condyle::ready(c); Ok(()) }).is_some() { app.tool = next.map_or(Tool::None, Tool::Landmark); }
}

pub fn click_slice(app: &mut App, _plane: usize, at: kernel::glam::Vec3) {
    app.set_cursor(at);
    if let Tool::Landmark(id) = app.tool.clone() { place(app, id, at.as_dvec3(), None); }
}

/// Dragged inside a slice: it stays on that slice, no longer on a surface, and the two other slices follow.
pub fn slide_mark(app: &mut App, id: &'static str, at: kernel::glam::Vec3) { app.slide("Déplacer un point", move |c| { let _ = landmarks::place(c, id, at.as_dvec3(), None); }); app.set_cursor(at); app.redraw(); }

pub fn stop(app: &mut App) {
    if crate::workshop::back(app) { return app.redraw(); }
    app.tool = match app.tool { Tool::Measure(Some(_)) => Tool::Measure(None), _ => Tool::None };
    app.redraw();
}
pub fn finish(app: &mut App) {
    // The Le Fort's line drawn: its stops come next.
    let stops = app.tool == Tool::Cut(Kind::Lefort) && ortho::cut(app.case(), Kind::Lefort).is_some_and(|c| c.points.len() >= 2 && c.stops[0].is_none());
    app.tool = if stops { Tool::Stop(0) } else { Tool::None };
    app.see_stop();
    app.redraw();
}
pub fn back(app: &mut App) {
    if crate::workshop::back(app) { return app.redraw(); }
    match app.tool.clone() {
        Tool::Cut(k) => { app.now("Retirer un point", |c| { ortho::unclick(c, k); Ok(()) }); }
        Tool::Measure(Some(_)) => app.tool = Tool::Measure(None),
        Tool::Pair(id) => { app.now("Retirer un point", |c| { let r = registration::of_mut(c, id); if let Some(p) = r.pairs.last_mut() { if p.teeth.take().is_none() { r.pairs.pop(); } } Ok(()) }); }
        Tool::Spring(key) => { app.now("Retirer un point", |c| { let s = &mut c.occlusion.springs; if s.iter().any(|p| p.key == key && p.lower.is_none()) { s.retain(|p| p.key != key); } Ok(()) }); }
        Tool::Text(id, Some(_)) => app.tool = Tool::Text(id, None),
        Tool::Strap(_) => crate::straps::back(app),
        Tool::Match => { app.now("Retirer un point", |c| { plan::swap::unclick(c); Ok(()) }); }
        Tool::Mirror(id, l) if !l.is_empty() => app.tool = Tool::Mirror(id, l[..l.len() - 1].to_vec()),
        _ => app.undo(false),
    }
    app.redraw();
}

pub fn prompt(app: &App) -> Option<String> {
    let c = app.case();
    Some(match &app.tool {
        Tool::None => return None,
        t if t.workshop() => return crate::workshop::prompt(app),
        Tool::Piece => { let to = app.ui.more.begin.target.map_or("il disparaîtra".into(), |k| format!("il ira à « {} »", plan::seg::STRUCTURES[k].0)); format!("Cliquez le morceau mal étiqueté : {to}   ·   Échap : terminer") }
        Tool::Cover => "Points de couverture : cliquez jusqu'où la gouttière descend, sur les deux arcades   ·   Retour : enlever le dernier   ·   Entrée : terminer".into(),
        Tool::Curve => "Courbe d'arcade : cliquez les cuspides d'un bout à l'autre   ·   Retour : enlever le dernier   ·   Entrée : terminer".into(),
        Tool::Outline => crate::workshop::outline_prompt(app),
        Tool::Strap(_) => crate::straps::prompt(app),
        Tool::Wrap(_) => "Enveloppe : placez la vue, puis glissez une ligne là où elle doit s'arrêter. Le haut de l'écran est couvert   ·   Échap : arrêter".into(),
        Tool::Match => crate::swaps::prompt(app),
        Tool::Divide(true) => "Partie à garder : placez la vue, puis glissez une ligne à travers l'objet à amener. Le vert sera gardé   ·   Échap : arrêter".into(),
        Tool::Divide(false) => "Ligne d'arrêt : placez la vue, puis glissez une ligne à travers l'objet qui ne bouge pas. Le rouge sera remplacé   ·   Échap : arrêter".into(),
        Tool::Mirror(_, l) => format!("Miroir : cliquez le {} point du plan, n'importe où sur le patient ou les pièces   ·   Retour : reprendre   ·   Échap : arrêter", ["premier", "deuxième", "troisième"][l.len().min(2)]),
        Tool::With => "Cliquez les objets à unir ou à soustraire (orange : choisi ; un autre clic l'enlève)   ·   Entrée ou Échap : terminer".into(),
        Tool::Form(k) => format!("{} : cliquez où le placer, sur une surface ou dans le vide   ·   Échap : annuler", k.label()),
        Tool::Wire => "Trous pour fil : cliquez dans le débord vers la joue   ·   Retour : enlever le dernier   ·   Échap : terminer".into(),
        Tool::Text(_, None) => "Texte : cliquez où il commence   ·   Échap : terminer".into(),
        Tool::Text(_, Some(_)) => "Texte : cliquez où il finit   ·   Retour : reprendre".into(),
        Tool::Cuts => "Cliquez les traits à faire entre les dents (orange : choisi)   ·   Entrée ou Échap : terminer".into(),
        Tool::Saw(_) => crate::pieces::prompt(app),
        Tool::Spring(key) => { let first = occlusion::starts(c, key); let t = match (key.as_str(), first) { ("ML", true) => "entre les deux centrales du haut", ("ML", false) => "entre les deux centrales du bas", ("CR" | "CL", true) => "la pointe de la canine du haut", ("CR" | "CL", false) => "l'embrasure canine-prémolaire du bas", ("R6", true) => "la cuspide mésio-vestibulaire de la 16", ("R6", false) => "la fosse mésio-buccale de la 46", ("L6", true) => "la cuspide mésio-vestibulaire de la 26", ("L6", false) => "la fosse mésio-buccale de la 36", (_, true) => "un point de l'arcade du haut", _ => "le point du bas qu'il doit rejoindre" }; format!("{} : cliquez {t}   ·   Échap : terminer", occlusion::label(key)) }
        Tool::Landmark(id) => format!("{} — {}\nCliquez sur la surface, ou dans une coupe à gauche (molette : défiler)   ·   Échap : terminer", landmarks::name(id), landmarks::kind(id)?.help),
        Tool::Measure(None) => "Mesurer : cliquez le premier point   ·   Échap : terminer".into(),
        Tool::Measure(Some(_)) => "Mesurer : cliquez le deuxième point   ·   Échap : reprendre".into(),
        Tool::Cut(k) if k.split() && ortho::cut(c, *k).is_some_and(|c| c.vertical.len() < 2) => format!("{} : cliquez {} sur la corticale vestibulaire   ·   Échap : arrêter", k.label(), if ortho::cut(c, *k).unwrap().vertical.is_empty() { "le haut du trait vertical" } else { "le bas du trait vertical" }),
        Tool::Cut(k) if k.split() => format!("{} : points orange en haut, vers l'arrière ; puis, vu d'en dessous, sur le bord inférieur   ·   Retour : enlever le dernier   ·   Entrée : terminer", k.label()),
        Tool::Cut(k) => format!("{} : cliquez les points de la coupe, de face   ·   Retour : enlever le dernier   ·   Entrée : terminer", k.label()),
        Tool::Pair(id) => { let n = registration::of(c, *id).pairs.len(); if registration::starts(c, *id) { format!("Paire {} : cliquez un point sur {}   ·   Retour : enlever le dernier   ·   Échap : terminer", n + 1, c.get(*id)?.name) } else { format!("Paire {n} : cliquez le même point sur {}", c.at(registration::partners(c, *id).0)?.name) } }
        t @ (Tool::Screw(_) | Tool::Sleeve | Tool::Fixation | Tool::Irrigation(_) | Tool::Trim | Tool::Bar(_) | Tool::Female(_) | Tool::Arm(_) | Tool::Rest) => format!("{t:?}"),
        Tool::Stop(s) => format!("Stop postérieur {} : cliquez la jonction ptérygo-maxillaire   ·   Échap : plus tard", ["droit", "gauche"][*s]),
    })
}

pub fn spot_name(app: &App, s: &Spot) -> Option<String> {
    let c = app.case();
    Some(match s {
        Spot::Landmark(id) => format!("{}{}", landmarks::name(id), if c.landmarks.get(id)?.ai { " (IA, à vérifier)" } else { "" }),
        Spot::Vertical(_, i) => ["Haut du trait vertical", "Bas du trait vertical"].get(*i)?.to_string(),
        Spot::Point(k, i) => match app.sheet(*k).filter(|s| !s.lines.is_empty()).and_then(|s| s.lower.get(*i)) { Some(true) => "Sortie du trait (bord inférieur)", Some(false) => "Entrée du trait", None => "Point de la coupe" }.into(),
        Spot::Stop(i) => ["Stop postérieur droit", "Stop postérieur gauche"][*i].into(),
        Spot::Measure(..) => "Bout de la mesure".into(),
        Spot::Spring(i, _) => occlusion::label(&c.occlusion.springs.get(*i)?.key),
        Spot::Cover(_) => "Point de couverture".into(),
        Spot::Curve(_) => "Point de la courbe".into(),
        Spot::Outline(0) if app.tool == Tool::Outline && crate::workshop::outlined(app) => "Premier point : cliquer pour terminer le contour".into(),
        Spot::Outline(_) => "Point du contour".into(),
        Spot::Strap(i) => crate::straps::spot_name(app, *i),
        Spot::Pair(_, i, _) | Spot::Match(i, _) => format!("Paire {}", i + 1),
        Spot::Screw(..) | Spot::Sleeve(_) | Spot::Pin(..) => return crate::workshop::spot_name(c, s),
    })
}

pub fn move_spot(app: &mut App, s: &Spot, h: Hit) {
    if let Spot::Strap(i) = s { return crate::straps::move_point(app, *i, h); }
    let s = s.clone();
    app.slide("Déplacer un point", move |c| {
        let cut = |c: &mut Case, k: Kind| c.ortho.cuts.iter().position(|x| x.kind == k);
        match s {
            Spot::Strap(_) => {}
            Spot::Match(i, moves) => crate::swaps::drag(c, i, moves, h),
            Spot::Cover(_) | Spot::Curve(_) => crate::splints::drag(c, &s, h),
            Spot::Outline(i) => { let Some(q) = c.get(h.object).map(|o| o.pose.inverse().transform_point3(h.at)) else { return }; if let Some(p) = c.guide.outline.get_mut(i) { *p = q; } }
            Spot::Screw(..) | Spot::Sleeve(_) | Spot::Pin(..) => crate::workshop::drag(c, &s, h),
            Spot::Spring(i, upper) => {
                let o = &c.occlusion;
                let Some(q) = c.at(if upper { o.upper } else { o.lower }).map(|x| x.pose.inverse().transform_point3(h.at)) else { return };
                if let Some(s) = c.occlusion.springs.get_mut(i) { if upper { s.upper = q } else { s.lower = Some(q) } }
            }
            Spot::Landmark(id) => { let _ = landmarks::place(c, &id, h.at, Some(h.object)); }
            Spot::Vertical(k, i) => if let Some(n) = cut(c, k) { if let Some(p) = c.ortho.cuts[n].vertical.get_mut(i) { *p = h.at; } },
            Spot::Point(k, i) => if let Some(n) = cut(c, k) { if let Some(p) = c.ortho.cuts[n].points.get_mut(i) { *p = h.at; } },
            Spot::Pair(id, i, teeth) => { let Some(inv) = c.get(id).map(|o| o.pose.inverse()) else { return }; if let Some(p) = registration::of_mut(c, id).pairs.get_mut(i) { if teeth { p.teeth = Some(h.at); } else { p.scan = inv.transform_point3(h.at); } } }
            Spot::Stop(i) => if let Some(n) = cut(c, Kind::Lefort) { c.ortho.cuts[n].stops[i] = Some(h.at); },
            Spot::Measure(i, end) => if let Some(m) = c.measures.get_mut(i) { if end { m.b = h.at } else { m.a = h.at } },
        }
    });
}

/// The segment that carries this object, if any: it is moved through it.
pub fn carried_by(c: &Case, id: Id) -> Option<(Id, String)> {
    c.objects.iter().find(|o| o.movement.as_ref().is_some_and(|m| m.followers.iter().any(|f| f.0 == id))).map(|o| (o.id, o.name.clone()))
}

/// What must follow an ordinary object moved by hand.
pub fn moved_by_hand(_c: &mut Case, _id: Id) {}
