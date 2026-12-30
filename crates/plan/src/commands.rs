//! Every action by name, for an assistant or a script: the same functions as the buttons of the window.
use crate::case::{Action, Case, Id, Landmark, Measure, Object, Role};
use crate::json::{Data, Json};
use crate::ortho::Kind;
use crate::{guide, pins, intermediate, parts, splint, analysis, ceph, condyle, frame, genio, landmarks, movement, occlusion, ortho, registration, segments};
use kernel::Progress;
use kernel::glam::DVec3;

pub struct Command { pub name: &'static str, pub label: &'static str, pub args: &'static str, pub run: fn(&mut Case, &Progress, &Args) -> Result<String, String> }

pub struct Args(pub Json);
impl Args {
    pub fn text(&self, k: &str) -> Result<&str, String> { self.0.get(k).text().ok_or_else(|| format!("« {k} » : texte attendu")) }
    pub fn num(&self, k: &str) -> Result<f64, String> { self.0.get(k).num().ok_or_else(|| format!("« {k} » : nombre attendu")) }
    pub fn flag(&self, k: &str) -> bool { *self.0.get(k) == Json::Bool(true) }
    pub fn get<T: Data>(&self, k: &str) -> Result<T, String> { T::load(self.0.get(k)).map_err(|e| format!("« {k} » : {e}")) }
    pub fn point(&self, k: &str) -> Result<DVec3, String> { self.get(k) }
    /// An object, by name or number.
    pub fn object(&self, c: &Case, k: &str) -> Result<Id, String> {
        let j = self.0.get(k);
        j.num().and_then(|n| c.get(n as Id)).or_else(|| c.named(j.text()?)).map(|o| o.id).ok_or_else(|| format!("« {k} » : objet introuvable ({})", j.write()))
    }
}

fn kind(a: &Args) -> Result<Kind, String> { a.get("kind") }
fn segment(c: &Case, a: &Args) -> Result<Id, String> {
    let id = a.object(c, "object")?;
    if c.get(id).unwrap().movement.is_none() { return Err("Cet objet n'est pas un segment".into()); }
    Ok(id)
}

macro_rules! commands { ($($n:literal $l:literal $h:literal $f:expr;)*) => { &[$(Command { name: $n, label: $l, args: $h, run: $f }),*] } }

pub static ALL: &[Command] = commands! {
    "set" "Régler" "path (ex. genio.below), value" |c, _, a| set(c, a.text("path")?, a.0.get("value").clone());
    "object_set" "Modifier un objet" "object, et au choix : name, role, visible, locked, color" |c, _, a| {
        let id = a.object(c, "object")?;
        if let Some(n) = a.0.get("name").text() { let n = c.free_name(n); c.get_mut(id).unwrap().name = n; }
        if a.0.get("role") != &Json::Null { let r: Role = a.get("role")?; let o = c.get_mut(id).unwrap(); (o.role, o.color, o.locked) = (r, r.color(), r.locked()); }
        let o = c.get_mut(id).unwrap();
        if let Json::Bool(b) = a.0.get("visible") { o.visible = *b; }
        if let Json::Bool(b) = a.0.get("locked") { o.locked = *b; }
        if a.0.get("color") != &Json::Null { o.color = a.get("color")?; }
        Ok(String::new())
    };
    "show_only" "Ne montrer que" "objects (noms ou numéros)" |c, _, a| {
        let ids: Vec<Id> = a.0.get("objects").list().iter().filter_map(|j| Args(Json::obj([("o", j.clone())])).object(c, "o").ok()).collect();
        for o in &mut c.objects { o.visible = ids.contains(&o.id); }
        Ok(String::new())
    };
    "object_delete" "Supprimer" "object" |c, _, a| { let id = a.object(c, "object")?; if c.get(id).unwrap().locked { return Err("Objet verrouillé".into()); } c.remove(id); Ok("Supprimé".into()) };
    "object_move" "Déplacer un objet" "object, by [x,y,z] en mm (repère du patient)" |c, _, a| {
        let id = a.object(c, "object")?;
        let by = a.point("by")?;
        let o = c.get_mut(id).unwrap();
        if o.locked || o.movement.is_some() { return Err("Objet verrouillé ou segment : utilisez « movement »".into()); }
        o.pose.translation += by;
        Ok(String::new())
    };
    "landmark" "Placer un repère" "id, at [x,y,z], on (objet, facultatif)" |c, _, a| { let on = a.object(c, "on").ok(); let id = a.text("id")?; landmarks::kind(id).ok_or("Repère inconnu")?; landmarks::place(c, id, a.point("at")?, on)?; Ok(format!("{} placé", landmarks::name(id))) };
    "landmark_delete" "Effacer un repère" "id" |c, _, a| { c.landmarks.remove(a.text("id")?); Ok(String::new()) };
    "frame" "Construire le référentiel" "" |c, _, _| frame::build(c);
    "measure" "Mesurer" "a [x,y,z], b [x,y,z]" |c, _, a| { let m = Measure { a: a.point("a")?, b: a.point("b")? }; let d = m.a.distance(m.b); c.measures.push(m); Ok(format!("{d:.2} mm")) };
    "measures_delete" "Effacer les mesures" "" |c, _, _| { c.measures.clear(); Ok(String::new()) };
    "pair" "Paire de points" "object (empreinte), scan [x,y,z], teeth [x,y,z] : le même point sur l'empreinte et sur les dents du CBCT" |c, _, a| { let id = a.object(c, "object")?; if !registration::starts(c, id) { return Err("Une paire est commencée".into()); } registration::click(c, id, a.point("scan")?)?; registration::click(c, id, a.point("teeth")?)?; Ok(String::new()) };
    "pairs_clear" "Effacer les paires" "object" |c, _, a| { let id = a.object(c, "object")?; registration::of_mut(c, id).pairs.clear(); Ok(String::new()) };
    "register_points" "Superposer par points" "object" |c, _, a| { let id = a.object(c, "object")?; registration::align(c, id) };
    "register_crowns" "Proposer les couronnes" "object" |c, _, a| { let id = a.object(c, "object")?; registration::suggest(c, id) };
    "register_refine" "Affiner la superposition" "object" |c, p, a| { let id = a.object(c, "object")?; registration::refine(c, id, p) };
    "register_freeze" "Canner la position dentaire" "object, on" |c, _, a| { let id = a.object(c, "object")?; if a.flag("on") { registration::freeze(c, id) } else { registration::unfreeze(c, id); Ok(String::new()) } };
    "crowns_fuse" "Couronnes de l'empreinte sur les dents" "object (empreinte)" |c, p, a| { let id = a.object(c, "object")?; registration::fuse(c, id, p) };
    "crowns_restore" "Dents du CBCT d'origine" "object (dents)" |c, _, a| { let id = a.object(c, "object")?; registration::restore(c, id)?; Ok(String::new()) };
    "genio_plan" "Placer le trait de génioplastie" "" |c, _, _| genio::plan(c);
    "genio_cut" "Couper le menton" "" |c, p, _| genio::apply(c, p);
    "movement" "Déplacer un segment" "object, shift [gauche,avant,haut] mm, turn [pitch,roll,yaw] °" |c, _, a| {
        let id = segment(c, a)?;
        let m = c.get_mut(id).unwrap().movement.as_mut().unwrap();
        if m.locked { return Err("Mouvement verrouillé".into()); }
        if a.0.get("shift") != &Json::Null { m.shift = a.get("shift")?; }
        if a.0.get("turn") != &Json::Null { m.turn = a.get("turn")?; }
        movement::apply(c, id);
        Ok(String::new())
    };
    "movement_lock" "Verrouiller un mouvement" "object, locked" |c, _, a| { let id = segment(c, a)?; c.get_mut(id).unwrap().movement.as_mut().unwrap().locked = a.flag("locked"); Ok(String::new()) };
    "movement_pivot" "Changer le pivot" "object, pivot" |c, _, a| { let id = segment(c, a)?; movement::set_pivot(c, id, a.text("pivot")?)?; Ok(String::new()) };
    "movement_axes" "Axes du mouvement" "object, on_cut" |c, _, a| { let id = segment(c, a)?; movement::set_axes(c, id, a.flag("on_cut")); Ok(String::new()) };
    "movement_reset" "Retour préop" "object" |c, _, a| { let id = segment(c, a)?; movement::back_to_preop(c, id); Ok(String::new()) };
    "follow" "Attacher à un segment" "object (segment), who" |c, _, a| { let (id, who) = (segment(c, a)?, a.object(c, "who")?); movement::follow(c, id, who)?; Ok(String::new()) };
    "unfollow" "Détacher d'un segment" "object (segment), who" |c, _, a| { let (id, who) = (segment(c, a)?, a.object(c, "who")?); movement::unfollow(c, id, who); Ok(String::new()) };
    "cut_begin" "Commencer un trait" "kind (Lefort, BssoR, BssoL), view [x,y,z] (direction du regard)" |c, _, a| { ortho::begin(c, kind(a)?, a.point("view")?)?; Ok(String::new()) };
    "cut_point" "Point d'un trait" "kind, at, view" |c, _, a| { ortho::click(c, kind(a)?, a.point("at")?, a.point("view")?)?; Ok(String::new()) };
    "cut_stop" "Stop postérieur du Le Fort" "side (0 droite, 1 gauche), at" |c, _, a| { let (s, at) = (a.num("side")? as usize, a.point("at")?); let l = c.ortho.cuts.iter_mut().find(|c| c.kind == Kind::Lefort).ok_or("Tracez d'abord le Le Fort")?; *l.stops.get_mut(s).ok_or("side : 0 ou 1")? = Some(at); Ok(String::new()) };
    "separate" "Séparer les segments" "upper (vrai : maxillaire)" |c, p, a| ortho::separate(c, a.flag("upper"), p);
    "rejoin" "Recoller les segments" "object (os d'origine)" |c, _, a| { let id = a.object(c, "object")?; ortho::rejoin(c, id); Ok(String::new()) };
    "occlusion_block" "Mandibule en occlusion" "on" |c, _, a| condyle::put_in_occlusion(c, a.flag("on"));
    "hinge_axis" "Axe des condyles" "" |c, _, _| condyle::take_axis(c);
    "opening" "Ouverture" "angle °" |c, _, a| { condyle::set_opening(c, a.num("angle")?); Ok(String::new()) };
    "occlusion_arches" "Arcades de l'occlusion" "upper, lower" |c, _, a| { let (u, l) = (a.object(c, "upper")?, a.object(c, "lower")?); occlusion::set_arch(c, true, Some(u)); occlusion::set_arch(c, false, Some(l)); Ok(String::new()) };
    "occlusion_prepare" "Isoler et nettoyer les arcades" "" |c, _, _| occlusion::prepare(c);
    "occlusion_rest" "Réafficher le reste" "" |c, _, _| { occlusion::show_rest(c); Ok(String::new()) };
    "occlusion_borders" "Bords d'origine" "" |c, _, _| { occlusion::restore_borders(c); Ok(String::new()) };
    "occlusion_flip" "Retourner et placer au-dessus" "" |c, _, _| { occlusion::flip_above(c)?; Ok(String::new()) };
    "spring" "Ressort" "key (CR, CL, ML, R6, L6 ou un numéro), upper [x,y,z], lower [x,y,z]" |c, _, a| { let k = a.text("key")?; c.occlusion.springs.retain(|s| s.key != k); occlusion::click(c, k, a.point("upper")?)?; occlusion::click(c, k, a.point("lower")?)?; Ok(String::new()) };
    "spring_molar" "Ressort d'une molaire, à partir de ses deux repères" "key (R6 ou L6)" |c, _, a| occlusion::molar(c, a.text("key")?).map(|_| String::new());
    "spring_delete" "Supprimer un ressort" "key" |c, _, a| { let k = a.text("key")?; c.occlusion.springs.retain(|s| s.key != k); Ok(String::new()) };
    "seat" "Asseoir l'occlusion" "from_here" |c, p, a| occlusion::seat(c, a.flag("from_here"), &mut vec![], p);
    "seat_start" "Position de départ" "" |c, _, _| { occlusion::back_to_start(c); Ok(String::new()) };
    "overlap" "Chevauchement" "" |c, _, _| { let o = occlusion::overlap(c).ok_or("Choisissez les deux empreintes")?; Ok(format!("Antérieur {:.2} mm, postérieur {:.2} mm ; contact droit {:.0}, avant {:.0}, gauche {:.0} mm²{}", o.deepest[0], o.deepest[1], o.areas[0], o.areas[1], o.areas[2], o.incisors.map_or(String::new(), |[h, v]| format!(" ; surplomb horizontal {h:.1} mm, vertical {v:.1} mm")))) };
    "teeth_cuts" "Traits entre les dents" "choose (numéros à cocher ou décocher, de 0, depuis la droite du patient)" |c, _, a| {
        let s = segments::setup(c)?;
        for k in a.0.get("choose").list().iter().filter_map(|j| j.num()) { segments::toggle(c, s.cuts.get(k as usize).ok_or("numéro de trait inconnu")?.s)?; }
        Ok(s.cuts.iter().enumerate().map(|(i, k)| format!("{i} : {:.1} mm{}{}", k.s, if k.central { ", entre les centrales" } else { "" }, if c.occlusion.cuts.contains(&k.s) { ", choisi" } else { "" })).collect::<Vec<_>>().join(" ; "))
    };
    "arch_split" "Séparer les segments" "" |c, _, _| segments::split(c);
    "arch_join" "Recoller les segments" "" |c, _, _| { segments::unsplit(c); Ok(String::new()) };
    "segment_seat" "Asseoir un segment" "object, curve" |c, p, a| { let id = a.object(c, "object")?; segments::seat(c, id, a.flag("curve"), p) };
    "segment_back" "Segment à sa position de départ" "object" |c, _, a| { let id = a.object(c, "object")?; segments::back(c, id); Ok(String::new()) };
    "cuts_to_bone" "Reporter les traits sur l'os" "" |c, p, _| segments::carry(c, p);
    "occlusion_validate" "Valider l'occlusion" "" |c, _, _| occlusion::validate(c);
    "intermediate_enter" "Préparer le splint intermédiaire" "" |c, _, _| intermediate::enter(c);
    "intermediate_leave" "Retour au plan" "" |c, _, _| { intermediate::leave(c); Ok(String::new()) };
    "intermediate_close" "Fermer au premier contact" "" |c, _, _| intermediate::close(c);
    "intermediate_measure" "Mesurer l'écart" "" |c, _, _| Ok(intermediate::measure(c));
    "splint_arches" "Arcades de la gouttière" "upper, lower ou cap" |c, _, a| {
        if a.0.get("upper") != &Json::Null { c.splint.upper = Some(a.object(c, "upper")?); }
        if a.0.get("lower") != &Json::Null { c.splint.lower = Some(a.object(c, "lower")?); }
        if a.0.get("cap") != &Json::Null { c.splint.cap = Some(a.object(c, "cap")?); }
        Ok(String::new())
    };
    "splint_point" "Point de couverture" "object (arcade), at [x,y,z]" |c, _, a| { let id = a.object(c, "object")?; splint::cover_at(c, a.point("at")?, id, None)?; Ok(String::new()) };
    "splint_points_clear" "Effacer les points de couverture" "" |c, _, _| { c.splint.cover.clear(); Ok(String::new()) };
    "splint_build" "Construire le bloc" "" |c, p, _| splint::build(c, p);
    "splint_solid" "Solidifier" "" |c, p, _| splint::solidify(c, p);
    "wire_hole" "Trou pour fil" "object, at [x,y,z]" |c, _, a| { let id = a.object(c, "object")?; splint::wire_hole(c, id, a.point("at")?) };
    "splint_relief" "Alléger pour l'ouverture" "object" |c, p, a| { let id = a.object(c, "object")?; splint::relieve(c, id, p) };
    "guide_zone" "Peindre la zone du guide" "object (os, ou pièce si area), at [x,y,z], radius mm, off (effacer), area (vrai : la zone à modifier d'une pièce)" |c, _, a| {
        let (id, at, r) = (a.object(c, "object")?, a.point("at")?, a.num("radius")?);
        let o = c.get(id).unwrap();
        let (m, area) = (parts::base(o).clone(), a.flag("area"));
        let mut z = if area { guide::area_of(c, id) } else { guide::zone(c, id) }.0.to_vec();
        z.resize(m.verts.len(), 0.0);
        for (z, p) in z.iter_mut().zip(&m.verts) { if o.world(*p).distance(at) < r { *z = if a.flag("off") { 0.0 } else { 1.0 }; } }
        let z = crate::case::Zones(z.into());
        if area { guide::set_area(c, id, z); } else { c.guide.source = Some(id); guide::set_zone(c, id, z); }
        Ok(String::new())
    };
    "guide_zone_change" "Modifier la zone du guide" "how (Grow, Shrink, Smooth, Invert, Clear)" |c, _, a| { let id = guide::source(c).ok_or("Choisissez l'os")?; let z = guide::changed(&c.get(id).unwrap().mesh, &guide::zone(c, id), a.get("how")?); guide::set_zone(c, id, z); Ok(String::new()) };
    "guide_outline" "Point du contour du guide" "object (os), at [x,y,z] (près de la courbe : inséré là), clear (effacer d'abord)" |c, _, a| { let id = a.object(c, "object")?; if a.flag("clear") { c.guide.outline.clear(); } crate::outline::add(c, id, a.point("at")?)?; Ok(String::new()) };
    "guide_extract" "Extraire le guide" "" |c, p, _| guide::extract(c, p);
    "guide_shell" "Jeu et épaisseur du guide" "object, gap mm, thickness mm, smooth (passes)" |c, _, a| { let id = a.object(c, "object")?; let (g, t, n) = (a.num("gap").ok(), a.num("thickness").ok(), a.num("smooth").ok()); guide::reshape(c, id, |s| { if let Some(g) = g { s.gap = g; } if let Some(t) = t { s.thickness = t; } if let Some(n) = n { s.smooth = n as usize; } })?; Ok(String::new()) };
    "guide_remesh" "Refaire le maillage" "object" |c, p, a| { let id = a.object(c, "object")?; guide::remesh(c, id, p) };
    "guide_edge" "Bord au trait d'ostéotomie" "object, keep (above, below ou none)" |c, _, a| { let id = a.object(c, "object")?; guide::set_edge(c, id, match a.text("keep")? { "above" => Some(true), "below" => Some(false), _ => None })?; Ok(String::new()) };
    "guide_trim" "Couper par un plan" "object, a [x,y,z], b [x,y,z], view [x,y,z]" |c, _, a| { let id = a.object(c, "object")?; guide::add_trim(c, id, a.point("a")?, a.point("b")?, a.point("view")?) };
    "guide_follow" "Appliquer le mouvement au guide" "object (segment), guide, off (retour préop)" |c, _, a| { let g = a.object(c, "guide")?; if a.flag("off") { movement::guide_back(c, g); } else { let id = segment(c, a)?; movement::guide_follows(c, id, g)?; } Ok(String::new()) };
    "screw" "Ajouter une vis" "a (entrée) [x,y,z], b (sortie) [x,y,z]" |c, _, a| guide::add_screw(c, a.point("a")?, a.point("b")?);
    "sleeve" "Ajouter un manchon" "object, screw, along mm (négatif : hors de l'os) ; réglages dans guide.next_sleeve" |c, _, a| { let (id, v) = (a.object(c, "object")?, a.object(c, "screw")?); guide::add_sleeve(c, id, v, a.num("along")?) };
    "fixation_hole" "Trou de fixation" "object, at, normal" |c, _, a| { let id = a.object(c, "object")?; guide::add_fixation(c, id, a.point("at")?, a.point("normal")?) };
    "irrigation_hole" "Trou d'irrigation" "object, a, b" |c, _, a| { let id = a.object(c, "object")?; guide::add_irrigation(c, id, a.point("a")?, a.point("b")?) };
    "reinforce" "Renforcer entre deux points" "object, a, na (normale), b, nb" |c, _, a| { let id = a.object(c, "object")?; guide::add_bar(c, id, (a.point("a")?, a.point("na")?), (a.point("b")?, a.point("nb")?)) };
    "soft_bind" "Lier les tissus mous" "" |c, p, _| crate::soft::bind(c, p);
    "soft_unbind" "Délier les tissus mous" "" |c, _, _| { crate::soft::unbind(c); Ok(String::new()) };
    "plate_add" "Mettre une pièce sur le plateau" "object" |c, _, a| { let id = a.object(c, "object")?; crate::plate::add(c, &[id])?; Ok(String::new()) };
    "plate_test" "Mettre la pièce test sur le plateau" "" |c, _, _| { crate::plate::add_test(c)?; Ok(String::new()) };
    "plate_remove" "Retirer une pièce du plateau" "object" |c, _, a| { let id = a.object(c, "object")?; c.plate.parts.retain(|p| p.object != id); Ok(String::new()) };
    "plate_tilt" "Incliner une pièce du plateau" "object, angle (degrés), sideways, over (appui vers le bas)" |c, _, a| { let id = a.object(c, "object")?; crate::plate::tilt(c, id, a.num("angle")?, a.flag("sideways"), a.flag("over"))?; Ok(String::new()) };
    "model_make" "Créer le modèle" "object (scan), height mm, palate, bar, flip" |c, p, a| {
        let id = a.object(c, "object")?;
        crate::model::set(c, id, |d| { if let Ok(h) = a.num("height") { d.height = h; } for (k, v) in [("palate", &mut d.palate), ("bar", &mut d.bar), ("flip", &mut d.flip)] { if *a.0.get(k) != Json::Null { *v = a.flag(k); } } });
        crate::model::make(c, id, p)
    };
    "model_adopt" "Utiliser un objet comme empreinte" "object" |c, _, a| { let id = a.object(c, "object")?; crate::model::adopt(c, id) };
    "model_cuts" "Traits sur le modèle du haut" "object (scan), choose (numéros à cocher ou décocher, de 0, depuis la droite du patient), free (points [x,y,z] par où passer)" |c, _, a| {
        use crate::pieces::{self, Mark};
        let id = a.object(c, "object")?;
        let r = pieces::read(c, id)?;
        for k in a.0.get("choose").list().iter().filter_map(|j| j.num()) {
            let l = r.shown(&crate::model::of(c, id).cuts);
            let k = l.get(k as usize).ok_or("numéro de trait inconnu")?;
            pieces::toggle(c, id, Mark { s: k.s, free: k.free })?;
        }
        for p in a.0.get("free").list() {
            let q = r.frame.flat2(c.get(id).unwrap().pose.inverse().transform_point3(kernel::glam::DVec3::load(p)?));
            let s = r.place(q, &crate::model::of(c, id).cuts).ok_or("Trop loin de l'arcade, ou trop près d'un trait choisi")?;
            pieces::toggle(c, id, Mark { s, free: true })?;
        }
        let l = crate::model::of(c, id).cuts;
        Ok(r.shown(&l).iter().enumerate().map(|(i, k)| format!("{i} : {:.1} mm{}{}", k.s - r.mid, if k.free { ", libre" } else { "" }, if pieces::picked(&l, k) { ", choisi" } else { "" })).collect::<Vec<_>>().join(" ; "))
    };
    "model_split" "Séparer les segments du modèle" "object (scan)" |c, p, a| { let id = a.object(c, "object")?; crate::pieces::split(c, id, p) };
    "model_join" "Annuler la séparation du modèle" "object (scan)" |c, _, a| { let id = a.object(c, "object")?; crate::pieces::unsplit(c, id); Ok(String::new()) };
    "model_merge" "Fusionner dents + os" "" |c, p, _| crate::model::merge(c, p);
    "bite_check" "Vérifier l'occlusion (STL Bite)" "" |c, p, _| crate::model::check_bite(c, p);
    "model_pin" "Femelle sur le modèle du bas" "at" |c, _, a| { let (l, u) = crate::model::pin_models(c); let (l, u) = (l.ok_or("Créez d'abord le modèle du bas")?, u.ok_or("Créez d'abord le modèle du haut")?); let up = crate::model::floor(c, l).ok_or("Modèle introuvable")?.1; let s = pins::draft_model(c, l, u, a.point("at")?, up)?; pins::add(c, s) };
    "pin" "Ajouter une pin femelle" "object (guide), at, normal" |c, _, a| { let id = a.object(c, "object")?; let f = pins::foot_at(c, id, a.point("at")?, a.point("normal")?).ok_or("Il faut le trait d'ostéotomie")?; let s = pins::draft(c, id, f)?; pins::add(c, s) };
    "pin_slide" "Glisser une pin" "n, at, model" |c, _, a| { pins::slide(c, a.num("n")? as u32, a.flag("model"), a.point("at")?); Ok(String::new()) };
    "pin_arm" "Bras depuis la chape" "n, object (chape), at, normal, model" |c, _, a| { let id = a.object(c, "object")?; pins::set_arm(c, a.num("n")? as u32, a.flag("model"), id, a.point("at")?, a.point("normal")?) };
    "pin_rest" "Appui osseux" "object (os), at" |c, _, a| { let id = a.object(c, "object")?; pins::set_rest(c, id, a.point("at")?) };
    "guide_remove" "Retirer un élément du guide" "what (Screw, Sleeve, Hole, Trim, Bar, Edge, Pin, ModelPin), n" |c, _, a| { guide::remove(c, a.get("what")?, a.num("n")? as u32); Ok(String::new()) };
    "mask_change" "Modifier le masque" "object, how (Grow, Shrink, Smooth, Invert, Clear)" |c, _, a| { let id = a.object(c, "object")?; let o = c.get_mut(id).unwrap(); o.zones = guide::changed(parts::base(o), &o.zones, a.get("how")?); Ok(String::new()) };
    "mask_intrados" "Protéger l'intrados" "object" |c, _, a| { let id = a.object(c, "object")?; let z = guide::intrados(c, id).ok_or("Aucune surface près d'un os, de dents ou d'un scan")?; c.get_mut(id).unwrap().zones = z; Ok(String::new()) };
    "patch" "Modifier la zone peinte d'une pièce" "object, how (Erase, Densify, Smooth, Separate)" |c, _, a| { let id = a.object(c, "object")?; guide::patch(c, id, a.get("how")?) };
    "combine" "Unir, soustraire ou garder le commun" "object, with (noms ou numéros), how (Union, Subtract, Common) ; réglages dans studio (meet, reach)" |c, p, a| {
        let id = a.object(c, "object")?;
        let with = a.0.get("with").list().iter().map(|j| Args(Json::obj([("with", j.clone())])).object(c, "with")).collect::<Result<Vec<_>, _>>()?;
        crate::studio::combine(c, id, &with, a.get("how")?, p)
    };
    "take_back" "Reprendre une pièce unie" "object, step" |c, _, a| { let id = a.object(c, "object")?; crate::studio::take_back(c, id, a.num("step")? as u32)?; Ok(String::new()) };
    "melt" "Fondre les étapes dans la pièce" "object" |c, _, a| { let id = a.object(c, "object")?; crate::studio::melt(c, id) };
    "form" "Ajouter une forme" "kind (Cylinder, Block, Ball), at, normal" |c, _, a| { crate::studio::add_form(c, a.get("kind")?, a.point("at")?, a.point("normal")?); Ok(String::new()) };
    "mirror" "Miroir" "object, a, b, c [x,y,z] (trois points du plan ; absents : plan médian du cas)" |c, _, a| {
        let id = a.object(c, "object")?;
        let plane = if *a.0.get("a") != Json::Null { crate::studio::through([a.point("a")?, a.point("b")?, a.point("c")?])? } else { crate::studio::median(c).ok_or("Le référentiel du patient n'est pas construit : donnez trois points du plan (a, b, c)")? };
        crate::studio::mirror(c, id, plane).map(|r| r.1)
    };
    "wrap" "Enveloppe" "object (l'objet à envelopper, ou une enveloppe à modifier), at, normal [x,y,z] (limite ; normal vers le côté couvert), shift, gap, thickness, smooth (mm), over_cuts, turn (autre côté)" |c, p, a| {
        let id = a.object(c, "object")?;
        let mut w = match crate::wrap::get(c, id) { Some(w) => w.clone(), None => crate::wrap::start(c, id, a.point("at")?, a.point("normal")?)? };
        for (k, v) in [("shift", &mut w.shift), ("gap", &mut w.gap), ("thickness", &mut w.thickness), ("smooth", &mut w.smooth)] { if let Ok(x) = a.num(k) { *v = x; } }
        if *a.0.get("over_cuts") != Json::Null { w.over_cuts = a.flag("over_cuts"); }
        if a.flag("turn") { w = w.turned(); }
        crate::wrap::make(c, w, p)
    };
    "form_edge" "Arrondi des bords" "object (cylindre ou bloc), edge (mm)" |c, _, a| { let id = a.object(c, "object")?; crate::studio::soften(c, id, a.num("edge")?).map(|_| String::new()) };
    "strap" "Sangle" "object (la pièce : nouvelle sangle ; une sangle : la modifier), points [[x,y,z], …], closed, round, width, thickness, edge (mm)" |c, _, a| {
        let id = a.object(c, "object")?;
        let points = a.0.get("points").list().iter().map(DVec3::load).collect::<Result<Vec<_>, _>>()?;
        let sizes = |s: &mut crate::strap::Strap| {
            for (k, v) in [("width", &mut s.width), ("thickness", &mut s.thickness), ("edge", &mut s.edge)] { if let Ok(x) = a.num(k) { *v = x; } }
            for (k, v) in [("round", &mut s.round), ("closed", &mut s.closed)] { if *a.0.get(k) != Json::Null { *v = a.flag(k); } }
        };
        if crate::strap::get(c, id).is_none() { sizes(&mut c.studio.strap); c.studio.strap.closed = false; return crate::strap::along(c, id, &points, a.flag("closed")).map(|i| format!("Sangle créée : objet {i}")); }
        let inv = c.get(crate::strap::get(c, id).unwrap().on).unwrap().pose.inverse();
        crate::strap::change(c, id, |s| { sizes(s); if !points.is_empty() { s.points = points.iter().map(|p| inv.transform_point3(*p)).collect(); } }).map(|_| String::new())
    };
    "swap_objects" "Choisir les deux objets" "host (ne bouge pas), donor (à amener), beside (vrai : le poser à côté)" |c, _, a| {
        let (h, d) = (a.object(c, "host")?, a.object(c, "donor")?);
        crate::swap::set_host(c, Some(h));
        crate::swap::set_donor(c, Some(d));
        if a.flag("beside") { crate::swap::beside(c)?; }
        Ok(String::new())
    };
    "swap_align" "Aligner par points" "moves, stays [[x,y,z], …] (mêmes endroits sur l'objet à amener et sur l'autre, coordonnées du patient ; absents : les points déjà placés), size (adapter aussi la taille)" |c, _, a| {
        let l = |k: &str| a.0.get(k).list().iter().map(DVec3::load).collect::<Result<Vec<_>, _>>();
        let (m, s) = (l("moves")?, l("stays")?);
        if m.len() != s.len() { return Err("moves et stays : autant de points".into()); }
        if !m.is_empty() { c.studio.swap.pairs.clear(); for (p, q) in m.into_iter().zip(s) { crate::swap::click(c, p)?; crate::swap::click(c, q)?; } }
        if *a.0.get("size") != Json::Null { c.studio.swap.size = a.flag("size"); }
        crate::swap::align(c)
    };
    "swap_line" "Tracer une ligne" "kept (vrai : partie à garder de l'objet amené ; faux : partie à remplacer de l'autre), at, normal [x,y,z], turn (autre côté)" |c, _, a| {
        let k = a.flag("kept");
        if *a.0.get("at") != Json::Null { crate::swap::draw(c, k, a.point("at")?, a.point("normal")?)?; }
        if a.flag("turn") { crate::swap::turn(c, k); }
        crate::swap::zone(c, k).ok_or("Tracez d'abord la ligne")?.map(|m| format!("{:.0} mm² choisis", m.area()))
    };
    "swap_keep" "Garder la partie verte" "" |c, _, _| crate::swap::cut(c);
    "swap_make" "Remplacer une partie" "réglages dans studio.swap (transition, neck, shape, softness, cell)" |c, p, _| crate::swap::make(c, p);
    "swap_next" "Continuer avec un autre objet" "" |c, _, _| crate::swap::next(c).map(|_| String::new());
    "stand" "Socle sous une pièce" "object, down [x,y,z], side [x,y,z]" |c, _, a| { let id = a.object(c, "object")?; crate::studio::stand(c, id, a.point("down")?, a.point("side")?)?; Ok(String::new()) };
    "other_half" "Garder aussi l'autre moitié" "object, n (coupe)" |c, _, a| { let id = a.object(c, "object")?; crate::studio::other_half(c, id, a.num("n")? as u32).map(|_| String::new()) };
    "zone_push" "Pousser la zone peinte" "object, by (mm, négatif : creuser)" |c, _, a| { let id = a.object(c, "object")?; crate::studio::push(c, id, a.num("by")?) };
    "zone_shell" "Coque depuis la zone peinte" "object, gap, thickness" |c, _, a| { let id = a.object(c, "object")?; crate::studio::shell(c, id, a.num("gap")?, a.num("thickness")?).map(|_| String::new()) };
    "mend" "Réparer le maillage" "object" |c, _, a| { let id = a.object(c, "object")?; crate::studio::mend(c, id) };
    "teeth_split" "Une dent à la fois" "object" |c, p, a| { let id = a.object(c, "object")?; crate::teeth::split(c, id, p) };
    "teeth_join" "Arcade en une pièce" "object" |c, _, a| { let id = a.object(c, "object")?; crate::teeth::join(c, id) };
    "split_pieces" "Séparer les pièces" "object" |c, p, a| { let id = a.object(c, "object")?; crate::studio::split(c, id, p) };
    "lighten" "Alléger le maillage" "object, by (mm)" |c, _, a| { let id = a.object(c, "object")?; crate::studio::lighten(c, id, a.num("by")?) };
    "copy" "Copie modifiable" "object" |c, _, a| { let id = a.object(c, "object")?; guide::copy(c, id)?; Ok(String::new()) };
    "text" "Écrire sur une pièce" "object, a [x,y,z], b [x,y,z], normal [x,y,z] ; réglages dans writing.next" |c, _, a| { let id = a.object(c, "object")?; let t = c.writing.next.clone(); parts::write(c, id, a.point("a")?, a.point("b")?, a.point("normal")?, &t) };
    "part_step_delete" "Retirer une étape d'une pièce" "object, step" |c, _, a| { let id = a.object(c, "object")?; parts::remove(c, id, a.num("step")? as u32)?; Ok(String::new()) };
    "part_check" "Vérifier une pièce" "object" |c, p, a| { let id = a.object(c, "object")?; let k = parts::check(c.get(id).unwrap(), p)?; Ok(format!("{} : {} arêtes ouvertes, {} triangles qui se croisent, {} morceau(x), {:.1} mm³, {} texte(s){}", if k.ready() { "Prêt à imprimer" } else { "À corriger" }, k.open, k.crossings, k.pieces, k.volume, k.texts.len(), k.texts.iter().filter(|t| !parts::Check::text_ok(t)).map(|t| format!(" ; {} : lettres de {:.1} mm, {:.2} mm de matière dessous", t.name, t.letters, t.wall.unwrap_or(0.0))).collect::<String>())) };
    "canal" "Canal lu ou deviné" "object (le canal) : ne change rien, dit sur combien de mm le CBCT le montre" |c, _, a| crate::canal::report(c, a.object(c, "object")?) ;
    "thickness" "Carte d'épaisseur" "object, min (mm une fois imprimé ; 1,0 si absent), scale (1 = grandeur réelle) : ne change rien, dit les endroits trop minces" |c, p, a| {
        let r = crate::thickness::Rule::default();
        let or = |k: &str, d: f64| if a.0.get(k) == &Json::Null { Ok(d) } else { a.num(k) };
        crate::thickness::report(c, a.object(c, "object")?, crate::thickness::Rule { min: or("min", r.min)?, scale: or("scale", r.scale)? }, p)
    };
    "intersection" "Volume commun" "a, b" |c, p, a| { let (x, y) = (a.object(c, "a")?, a.object(c, "b")?); analysis::intersection(c, x, y, p) };
};

pub fn find(name: &str) -> Option<&'static Command> { ALL.iter().find(|c| c.name == name) }

/// The command ready to run like any other action, with its French label.
pub fn action(name: &str, args: Json) -> Result<(&'static str, Action), String> {
    let c = find(name).ok_or_else(|| format!("Commande inconnue : {name}"))?;
    Ok((c.label, Box::new(move |case, p| (c.run)(case, p, &Args(args)))))
}

/// Settings of the plan, by path.
fn set(c: &mut Case, path: &str, value: Json) -> Result<String, String> {
    fn put(j: &mut Json, path: &[&str], value: Json) -> Result<(), String> {
        let Some((k, rest)) = path.split_first() else { *j = value; return Ok(()) };
        let next = match j {
            Json::Obj(l) => l.iter_mut().find(|(n, _)| n == k).map(|x| &mut x.1),
            Json::Arr(l) => k.parse::<usize>().ok().and_then(|i| l.get_mut(i)),
            _ => None,
        };
        put(next.ok_or_else(|| format!("Réglage inconnu : {k}"))?, rest, value)
    }
    let parts: Vec<&str> = path.split('.').collect();
    let (head, rest) = parts.split_first().ok_or("path vide")?;
    macro_rules! part { ($($f:ident),*) => { match *head { $(stringify!($f) => { let mut j = c.$f.save(); put(&mut j, rest, value)?; c.$f = Data::load(&j)?; })* _ => return Err(format!("Partie inconnue : {head}")) } } }
    // Surfaces are written as numbers: found again here.
    crate::case::SHAPES.set(c.occlusion.shapes().into_iter().chain(c.splint.shapes()).chain(c.guide.shapes()).map(|s| (s.0.uid, s.clone())).collect());
    let out = (|| { part!(genio, ortho, occlusion, intermediate, splint, guide, model, writing, plate, studio, name); Ok(()) })();
    crate::case::SHAPES.take();
    out?;
    Ok(String::new())
}

fn marked(o: &Object) -> Json {
    let m = &o.mesh;
    let mut l = vec![("id", o.id.save()), ("name", o.name.save()), ("role", o.role.save()), ("visible", o.visible.save()), ("locked", o.locked.save()), ("triangles", m.tris.len().save()), ("pose", o.pose.save()), ("center", o.center().save()), ("size", (m.max - m.min).save())];
    if !o.made_by.is_empty() { l.push(("made_by", o.made_by.save())); }
    if o.pose != Default::default() { l.push(("pose", o.pose.save())); }
    if let Some(m) = &o.movement { l.push(("movement", m.save())); }
    if o.note != Json::Null { l.push(("note", o.note.clone())); }
    Json::Obj(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// The case in words and numbers: never its surfaces nor its images.
pub fn state(c: &Case) -> Json {
    let angles = if c.frame.is_some() { Json::Arr(ceph::angles(c).iter().map(|r| Json::obj([("label", Json::str(r.label)), ("before", r.before.save()), ("after", r.after.save())])).collect()) } else { Json::Null };
    let mut l = vec![
        ("objects", Json::Arr(c.objects.iter().map(marked).collect())),
        ("scan", c.scan.as_ref().map_or(Json::Null, |s| Json::obj([("size", s.size.save())]))),
        ("landmarks", Json::Obj(c.landmarks.iter().map(|(k, l): (&String, &Landmark)| (k.clone(), l.save())).collect())),
        ("registrations", Json::Arr(c.registrations.iter().map(|r| Json::obj([("scan", r.scan.save()), ("pairs", r.pairs.save()), ("crown_points", registration::count(&r.crowns).save()), ("points_rms", r.points_rms.save()), ("fit", r.fit.save()), ("frozen", r.frozen.save())])).collect())), ("fused", Json::Arr(c.fused.iter().map(|f| Json::obj([("teeth", f.teeth.save()), ("exact", f.exact.save()), ("note", f.note.save()), ("mean", f.mean.save()), ("p95", f.p95.save()), ("max", f.max.save())])).collect())), ("frame", c.frame.save()), ("measures", c.measures.save()), ("genio", c.genio.save()), ("ortho", c.ortho.save()), ("occlusion", c.occlusion.save()), ("splint", c.splint.save()), ("guide", c.guide.save()), ("model", c.model.save()), ("cephalometry", angles),
    ];
    if !c.plate.parts.is_empty() { l.push(("plate", c.plate.save())); }
    if c.genio.planned { l.push(("genio_safety", Json::Arr(genio::safety(c).into_iter().map(|(n, d, m)| Json::obj([("what", n.save()), ("mm", d.save()), ("margin", m.save())])).collect()))); }
    Json::Obj(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;

    fn run(e: &mut Editor, name: &str, args: &str) -> Result<String, String> {
        let (label, act) = action(name, Json::parse(args).unwrap())?;
        e.edit(label, |c| act(c, &Default::default()))
    }

    #[test]
    fn a_genioplasty_by_name_only() {
        let mut e = Editor::new(genio::tests::chin_case());
        run(&mut e, "genio_plan", "{}").unwrap();
        run(&mut e, "set", r#"{"path":"genio.below","value":6}"#).unwrap();
        assert!(run(&mut e, "set", r#"{"path":"genio.nothing","value":6}"#).is_err());
        run(&mut e, "genio_cut", "{}").unwrap();
        run(&mut e, "movement", r#"{"object":"Mandibule segment","shift":[0,4,1]}"#).unwrap();
        let s = state(&e.case);
        assert_eq!(s.get("genio").get("below").num(), Some(6.0));
        assert_eq!(s.get("objects").list()[1].get("movement").get("shift").list()[1].num(), Some(4.0));
        assert!(run(&mut e, "movement", r#"{"object":"Mandibule"}"#).unwrap_err().contains("segment"));
        assert_eq!(e.undo().as_deref(), Some("Déplacer un segment"));
        let mut names: Vec<_> = ALL.iter().map(|c| c.name).collect();
        names.sort(); names.dedup();
        assert_eq!(names.len(), ALL.len());
    }
}
