//! A printed part: the shape it starts from, then what is added to it and taken from it. The list can be changed at any
//! time, in any order: the part is made again, always in the same order, so that a hole is never filled by what is added
//! after it.
use crate::case::{Case, Id, Object, Role, Shape};
use crate::json::Json;
use crate::params::*;
use crate::text::{self, Text};
use crate::{choices, record};
use kernel::glam::{DAffine3, DVec3};
use kernel::solid::{self, Op as Do, Solid};
use kernel::{Mesh, Progress};

choices! {
    /// In the order they are done.
    pub enum Kind { Plane = "Coupe par un plan", Join = "Ajout", Text = "Texte", Cut = "Découpe", Edge = "Bord de coupe", Hole = "Trou" }
}

record! {
    pub struct Step {
        pub id: u32 = 0,
        pub name: String = String::new(),
        pub kind: Kind = Kind::Join,
        /// Added to the part, else taken from it.
        pub add: bool = true,
        pub on: bool = true,
        /// In the part's own coordinates.
        pub mesh: Shape = Shape::default(),
        pub text: Option<Text> = None,
        /// Points kept by the tool that made it, to change it later (the part's coordinates).
        pub points: Vec<DVec3> = vec![],
        /// What it came from (a screw, a pin): done again when that moves.
        pub source: String = String::new(),
        /// Volume it added or removed the last time, mm³.
        pub effect: f64 = 0.0,
        pub note: Json = Json::Null,
    }
}
record! { pub struct Part { pub base: Shape = Shape::default(), pub steps: Vec<Step> = vec![], pub next: u32 = 1 } }
record! {
    /// The Text panel: the next text, and the part chosen for it.
    pub struct Writing { pub next: Text = Default::default(), pub part: Option<Id> = None }
}

/// May text, holes or joined pieces go on it? Never on the patient's anatomy as imported: a copy is made for that.
pub fn can_carry(o: &Object) -> bool { !o.locked && !matches!(o.role, Role::Analysis | Role::Screw) }

/// The object becomes a part: its present shape is the start.
pub fn part_of(o: &mut Object) -> &mut Part {
    if o.part.is_none() { o.part = Some(Part { base: o.mesh.clone(), ..Default::default() }); }
    o.part.as_mut().unwrap()
}
pub fn steps(o: &Object) -> &[Step] { o.part.as_ref().map_or(&[], |p| &p.steps) }

/// The shape before anything is added or taken.
pub fn base(o: &Object) -> &Shape { o.part.as_ref().map_or(&o.mesh, |p| &p.base) }

/// What is added, without the bone. A tube driven deep comes out in the marrow or behind the bone: only what holds
/// to the part stays (or, off the part, the biggest piece).
fn outside(tool: Solid, bone: &Solid, part: &Solid) -> Result<Solid, String> {
    let left = tool.apply(Do::Difference, bone)?;
    let l = left.pieces();
    if l.len() < 2 { return Ok(left); }
    let mut held = vec![];
    for p in &l { if p.apply(Do::Intersection, part)?.volume() > 1e-6 { held.push(p.clone()); } }
    if held.is_empty() { held.extend(l.into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume()))); }
    Ok(Solid::union_all(&held))
}

/// `clear`: the patient's bone, which nothing added may enter; the fitting face stays as it was taken.
fn done(from: Solid, l: &mut [Step], kinds: &[Kind], surface: &Option<Mesh>, clear: Option<&Solid>) -> Result<Solid, String> {
    let mut s = from.clone();
    for k in kinds {
        for x in l.iter_mut().filter(|x| x.kind == *k && x.on) {
            if let (Some(t), Some(m)) = (&x.text, surface) { x.mesh = text::cutter(m, t).map_err(|e| format!("{} : {e}", x.name))?.mesh.into(); }
            let before = s.volume();
            let tool = solid::solid(&x.mesh, &DAffine3::IDENTITY).map_err(|e| format!("{} : {e}", x.name))?;
            let tool = match clear { Some(c) if x.add => outside(tool, c, &from).map_err(|e| format!("{} : {e}", x.name))?, _ => tool };
            s = s.apply(if x.add { Do::Union } else { Do::Difference }, &tool).map_err(|e| format!("{} : {e}", x.name))?;
            x.effect = s.volume() - before;
        }
    }
    Ok(s)
}

/// The part made again from its start and its steps.
pub fn made(part: &Part, clear: Option<&Shape>) -> Result<(Shape, Vec<Step>), String> {
    let mut l = part.steps.clone();
    if !l.iter().any(|s| s.on) { return Ok((part.base.clone(), l)); }
    let clear = clear.filter(|_| l.iter().any(|s| s.on && s.add)).map(|m| solid::solid(m, &DAffine3::IDENTITY)).transpose()?;
    let clear = clear.as_ref();
    let s = done(solid::solid(&part.base, &DAffine3::IDENTITY)?, &mut l, &[Kind::Plane, Kind::Join], &None, clear)?;
    // The letters lie on the part as it is before them.
    let surface = l.iter().any(|x| x.on && x.kind == Kind::Text).then(|| s.mesh());
    let s = done(s, &mut l, &[Kind::Text, Kind::Cut, Kind::Edge, Kind::Hole], &surface, clear)?;
    if s.volume() < 1e-6 { return Err("il ne resterait rien de la pièce".into()); }
    // Whole objects united: their seams are cleaned. The guide's own steps stay as they were compared with the add-on.
    let s = if l.iter().any(|x| x.on && x.kind == Kind::Join && !x.source.starts_with(crate::guide::OWN)) { s.tidy(JOIN_TIDY) } else { s };
    let mesh = s.finish()?.mesh;
    Ok((swept(&mesh).unwrap_or(mesh).into(), l))
}

/// Where two surfaces nearly coincide, a Boolean leaves loose slivers without volume, too small to be printed: they
/// would count as pieces of their own.
fn swept(m: &Mesh) -> Option<Mesh> {
    let (ids, n) = kernel::topology::components(m.verts.len(), &m.tris);
    if n < 2 { return None; }
    let mut volume = vec![0.0f64; n];
    for (t, k) in ids.iter().enumerate() { let [a, b, c] = m.corners(t as u32).map(|p| (p - m.min).as_dvec3()); volume[*k as usize] += a.dot(b.cross(c)) / 6.0; }
    let keep: Vec<bool> = volume.iter().map(|v| v.abs() > PART_DUST_VOLUME).collect();
    (keep.contains(&true) && keep.contains(&false)).then(|| m.part(|t| keep[ids[t as usize] as usize]).0)
}

pub fn refresh(case: &mut Case, id: Id) -> Result<(), String> {
    let clear = crate::guide::clear(case, id).cloned();
    let Some(o) = case.get_mut(id) else { return Err("Pièce introuvable".into()) };
    if let Some(p) = &mut o.part {
        let (mesh, l) = made(p, clear.as_ref())?;
        p.steps = l;
        o.mesh = mesh;
    }
    Ok(())
}

/// A new start under the same steps.
pub fn set_base(case: &mut Case, id: Id, base: impl Into<Shape>) -> Result<(), String> {
    let o = case.get_mut(id).ok_or("Pièce introuvable")?;
    let base: Shape = base.into();
    if base.verts.len() != self::base(o).verts.len() { o.zones = Default::default(); }
    match &mut o.part { Some(p) => p.base = base, None => { o.mesh = base; return Ok(()); } }
    refresh(case, id)
}

/// Add a step (its number); the part is made again.
pub fn add(case: &mut Case, id: Id, mut step: Step) -> Result<u32, String> {
    let o = case.get_mut(id).ok_or("Pièce introuvable")?;
    if !can_carry(o) { return Err(format!("« {} » est protégé : faites-en d'abord une copie ou une pièce", o.name)); }
    let p = part_of(o);
    step.id = p.next;
    p.next += 1;
    if step.name.is_empty() { step.name = format!("{} {}", step.kind.label(), step.id); }
    let k = step.id;
    p.steps.push(step);
    refresh(case, id)?;
    Ok(k)
}
/// A solid given in the patient's coordinates.
pub fn placed(o: &Object, m: &Mesh) -> Shape { m.moved(&o.pose.inverse()).into() }

pub fn change(case: &mut Case, id: Id, step: u32, f: impl FnOnce(&mut Step)) -> Result<(), String> {
    let s = case.get_mut(id).and_then(|o| o.part.as_mut()).and_then(|p| p.steps.iter_mut().find(|s| s.id == step)).ok_or("Étape introuvable")?;
    f(s);
    refresh(case, id)
}
pub fn remove(case: &mut Case, id: Id, step: u32) -> Result<(), String> {
    let o = case.get_mut(id).ok_or("Pièce introuvable")?;
    if let Some(p) = &mut o.part { p.steps.retain(|s| s.id != step); }
    refresh(case, id)
}
/// What this did or did not do is said, never left silent.
pub fn idle(s: &Step) -> bool { s.on && s.effect.abs() < 1e-3 }

/// The present shape becomes the start: the steps can no longer be changed.
pub fn settle(case: &mut Case, id: Id) { if let Some(o) = case.get_mut(id) { o.part = None; } }

// --- Text

/// Two points clicked on the part (patient coordinates), and the direction out of it between them.
pub fn write(case: &mut Case, id: Id, a: DVec3, b: DVec3, normal: DVec3, t: &Text) -> Result<String, String> {
    if t.text.trim().is_empty() { return Err("Écrivez d'abord le texte".into()); }
    let o = case.get(id).ok_or("Pièce introuvable")?;
    let to = o.pose.inverse();
    let t = Text { start: to.transform_point3(a), end: to.transform_point3(b), normal: to.transform_vector3(normal).normalize_or_zero(), ..t.clone() };
    let name = format!("Texte : {}", t.text);
    add(case, id, Step { name, kind: Kind::Text, add: t.raised, text: Some(t), ..Default::default() })?;
    Ok("Texte placé".into())
}
pub fn rewrite(case: &mut Case, id: Id, step: u32, t: Text) -> Result<(), String> {
    if t.text.trim().is_empty() { return Err("Écrivez d'abord le texte".into()); }
    change(case, id, step, |s| { (s.name, s.add, s.text) = (format!("Texte : {}", t.text), t.raised, Some(t)); })
}

// --- Is it ready to print?

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextCheck { pub name: String, pub letters: f64, pub wall: Option<f64>, pub missed: usize }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check { pub open: usize, pub crossings: usize, pub volume: f64, pub pieces: usize, pub thinnest: Option<f64>, pub texts: Vec<TextCheck>, pub idle: Vec<String> }
impl Check {
    pub fn text_ok(t: &TextCheck) -> bool { t.wall.is_none_or(|w| w >= PRINT_MIN_WALL) && t.letters >= TEXT_MIN_HEIGHT - 1e-6 }
    pub fn ready(&self) -> bool { self.open == 0 && self.volume > 0.0 && self.crossings == 0 && self.pieces == 1 && self.idle.is_empty() && self.texts.iter().all(Self::text_ok) }
}

pub fn check(o: &Object, p: &Progress) -> Result<Check, String> {
    p.say("Vérification de la pièce");
    let m = &o.mesh;
    let open = kernel::repair::open_edges(&m.tris).len();
    p.set(0.3);
    p.check()?;
    let crossings = kernel::crossing::count(m);
    p.set(0.8);
    p.check()?;
    let pieces = kernel::topology::components(m.verts.len(), &m.tris).1;
    let mut texts = vec![];
    if let Some(part) = &o.part && part.steps.iter().any(|s| s.on && s.kind == Kind::Text) {
        let mut l = part.steps.clone();
        let surface = done(solid::solid(&part.base, &DAffine3::IDENTITY)?, &mut l, &[Kind::Plane, Kind::Join], &None, None)?.mesh();
        for s in part.steps.iter().filter(|s| s.on) {
            if let Some(t) = &s.text { let c = text::cutter(&surface, t)?; texts.push(TextCheck { name: s.name.clone(), letters: c.letters, wall: text::wall_under(&surface, t, &c), missed: c.missed }); }
        }
    }
    Ok(Check { open, crossings, volume: m.volume(), pieces, thinnest: None, texts, idle: steps(o).iter().filter(|s| idle(s)).map(|s| s.name.clone()).collect() })
}

/// STL in the patient's own coordinates.
pub fn stl(o: &Object) -> Vec<u8> { kernel::mesh::write_stl(&o.placed()) }

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::shapes;

    fn block() -> (Case, Id) {
        let mut c = Case::default();
        let m = shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(40.0, 20.0, 10.0));
        let id = c.add("Bloc", Role::Guide, m).id;
        (c, id)
    }
    fn rod(at: DVec3, r: f64) -> Shape { shapes::cone(at - DVec3::Z * 20.0, at + DVec3::Z * 20.0, r, r, 64).into() }

    #[test]
    fn holes_win_whatever_the_order() {
        let (mut c, id) = block();
        let hole = add(&mut c, id, Step { name: "Trou".into(), kind: Kind::Hole, add: false, mesh: rod(DVec3::ZERO, 2.0), ..Default::default() }).unwrap();
        let one = c.get(id).unwrap().mesh.volume();
        // A block added over the hole does not fill it.
        let over = shapes::slab(DVec3::Z * 7.0, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::splat(10.0));
        add(&mut c, id, Step { mesh: over.into(), ..Default::default() }).unwrap();
        let disc = 32.0 * 4.0 * (std::f64::consts::TAU / 64.0).sin();
        let v = c.get(id).unwrap().mesh.volume();
        assert!((one - (8000.0 - 10.0 * disc)).abs() < 0.01 && (v - (8000.0 + 700.0 - 17.0 * disc)).abs() < 0.01, "{one} {v}");
        // Written, moved to another start, undone: the rest stays.
        write(&mut c, id, DVec3::new(-15.0, -7.0, 5.0), DVec3::new(15.0, -7.0, 5.0), DVec3::Z, &Text { text: "HAUT".into(), ..Default::default() }).unwrap();
        let o = c.get(id).unwrap();
        let k = check(o, &Default::default()).unwrap();
        assert!(k.open == 0 && k.pieces == 1 && k.crossings == 0 && k.texts.len() == 1 && (k.texts[0].wall.unwrap() - 9.5).abs() < 0.01 && k.ready(), "{k:?}");
        let bigger = shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(40.0, 20.0, 12.0));
        set_base(&mut c, id, bigger).unwrap();
        assert!(steps(c.get(id).unwrap()).iter().all(|s| !idle(s)));
        remove(&mut c, id, hole).unwrap();
        let far = add(&mut c, id, Step { kind: Kind::Hole, add: false, mesh: rod(DVec3::X * 90.0, 2.0), ..Default::default() }).unwrap();
        assert!(idle(steps(c.get(id).unwrap()).iter().find(|s| s.id == far).unwrap()));
        // In the file with everything needed to change it again.
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        let (a, b) = (c.get(id).unwrap(), r.get(id).unwrap());
        assert!(a.part.as_ref().unwrap().steps.len() == b.part.as_ref().unwrap().steps.len() && a.mesh.verts == b.mesh.verts);
        c.get_mut(id).unwrap().locked = true;
        assert!(add(&mut c, id, Step::default()).unwrap_err().contains("protégé"));
    }
}
