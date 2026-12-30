//! The free workshop: any object cut, united, hollowed, cleaned, in any order. What comes from the patient is copied first.
//! Two pieces that do not quite touch are made to: the space between them is filled, or one is brought against the other.
use crate::case::{Case, Id, Object, Role, Zones};
use crate::guide::{self, LEVEL};
use crate::params::*;
use crate::parts::{self, Kind, Part, Step};
use crate::splint::fr;
use crate::strap::Strap;
use crate::wrap::Wrap;
use crate::{choices, record};
use kernel::glam::{DAffine3, DMat3, DQuat, DVec3};
use kernel::solid::{self, Op, Solid};
use kernel::{Mesh, Progress, shapes, topology};

choices! { pub enum Blend { Union = "Unir", Subtract = "Soustraire", Common = "Garder le commun" } }
choices! {
    /// Two pieces with a space between them.
    pub enum Meet { Fill = "Combler l'espace", Bring = "Rapprocher la pièce", Plain = "Ne rien changer" }
}
choices! { pub enum Shaped { Cylinder = "Cylindre", Block = "Bloc", Ball = "Sphère" } }
record! {
    /// A simple shape whose sizes can still be typed. Cylinder: diameter, length. Ball: diameter.
    pub struct Form { pub object: Id = 0, pub kind: Shaped = Shaped::Cylinder, pub size: DVec3 = DVec3::ONE, /** mm, its edges. */ pub edge: f64 = 0.0 }
}
record! {
    pub struct Studio {
        pub meet: Meet = Meet::Fill,
        /// Spaces up to this wide are closed (mm).
        pub reach: f64 = JOIN_GAP,
        pub forms: Vec<Form> = vec![],
        pub push: f64 = ZONE_PUSH, pub gap: f64 = GUIDE_CLEARANCE, pub thickness: f64 = GUIDE_THICKNESS,
        pub lighten: f64 = LIGHTEN_TOLERANCE,
        /// The straps laid on parts, and the sizes of the next one.
        pub straps: Vec<Strap> = vec![],
        pub strap: Strap = Strap::default(),
        /// The shells around objects, and the settings of the next one.
        pub wraps: Vec<Wrap> = vec![],
        pub wrap: Wrap = Wrap::default(),
        /// Two objects aligned, and a part of one replaced by the other.
        pub swap: crate::swap::Swap = Default::default(),
    }
}

/// Source of a step made from another object.
const FROM: &str = "objet ";
pub fn from(s: &Step) -> Option<Id> { s.source.strip_prefix(FROM)?.parse().ok() }

/// May its shape be changed as it is? What comes from the patient or belongs to the plan is copied first.
pub fn own(case: &Case, o: &Object) -> bool { guide::is_part(case, o) && o.role != Role::Scan }
/// A file written with its faces the wrong way round encloses a negative volume.
pub(crate) fn righted(m: &Mesh) -> Option<Mesh> { (m.volume() < 0.0 && kernel::repair::open_edges(&m.tris).len() * 50 < m.tris.len()).then(|| Mesh::new(m.verts.clone(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect())) }

pub fn wrong_way(o: &Object) -> bool { righted(parts::base(o)).is_some() }

/// The object itself, or its free copy.
pub fn ready(case: &mut Case, id: Id) -> Result<Id, String> {
    let id = if own(case, case.get(id).ok_or("Objet introuvable")?) { case.get_mut(id).unwrap().visible = true; id } else { guide::copy(case, id)? };
    if let Some(m) = righted(parts::base(case.get(id).unwrap())) { parts::set_base(case, id, m)?; }
    Ok(id)
}

/// Moved, turned or stretched, all given in the patient's coordinates. A pose only moves and turns: a change of size goes
/// into the surface. Answers what was done to it, in the object's coordinates.
pub fn stretch(case: &mut Case, id: Id, m: DAffine3) -> Result<DAffine3, String> {
    let pose = case.get(id).ok_or("Objet introuvable")?.pose;
    let q = DQuat::from_mat3(&m.matrix3).normalize();
    if m.matrix3.abs_diff_eq(DMat3::from_quat(q), 1e-9) { case.get_mut(id).unwrap().pose = m * pose; return Ok(DAffine3::IDENTITY); }
    if layered(case.get(id).unwrap()) { melt(case, id)?; }
    // One size for all directions: turned as asked; otherwise stretched where it stands.
    let s = m.matrix3.determinant().cbrt();
    let whole = s > 0.0 && (m.matrix3 * m.matrix3.transpose()).abs_diff_eq(DMat3::from_diagonal(DVec3::splat(s * s)), 1e-9 * s * s);
    let new = if whole { m * pose * DAffine3::from_scale(DVec3::splat(1.0 / s)) } else { pose };
    let bake = new.inverse() * m * pose;
    let mesh = parts::base(case.get(id).unwrap()).moved(&bake);
    case.get_mut(id).unwrap().pose = new;
    parts::set_base(case, id, mesh)?;
    // Its recipe no longer tells its shape.
    case.studio.forms.retain(|f| f.object != id);
    case.studio.straps.retain(|s| s.object != id);
    Ok(bake)
}

// --- Several objects in one

/// A solid usable in Booleans. The patient's surfaces come with crumbs and inner voids: they are left out.
fn sturdy(o: &Object) -> Result<Solid, String> {
    let m = o.placed();
    let m = righted(&m).unwrap_or(m);
    let s = if o.role.locked() { solid::sound(&m, TOOTH_BONE_MIN_PIECE) } else { solid::solid(&m, &DAffine3::IDENTITY) };
    s.map_err(|e| format!("« {} » : {e}. Il faut un volume fermé (Nettoyer le maillage, ou un modèle sur socle pour une empreinte)", o.name))
}

/// The part before its holes and texts: what is united to it must not leave a bubble where a hole is taken back later.
fn uncut(case: &Case, id: Id) -> Result<Solid, String> {
    let o = case.get(id).unwrap();
    let Some(p) = o.part.as_ref().filter(|p| p.steps.iter().any(|s| !matches!(s.kind, Kind::Plane | Kind::Join))) else { return sturdy(o) };
    let steps = p.steps.iter().filter(|s| matches!(s.kind, Kind::Plane | Kind::Join)).cloned().collect();
    let mesh = parts::made(&Part { base: p.base.clone(), steps, next: p.next }, guide::clear(case, id))?.0;
    sturdy(&Object { mesh, name: o.name.clone(), role: o.role, pose: o.pose, ..Default::default() })
}

struct Joined { tool: Solid, said: String }

/// What is added to `a` so that `b` belongs to it.
fn joined(a: &Solid, b: &Solid, names: [&str; 2], meet: Meet, reach: f64, p: &Progress) -> Result<Joined, String> {
    let (ma, mb) = (a.mesh(), b.mesh());
    let into = a.apply(Op::Intersection, b)?.volume() > 1e-6;
    let (d, on_a, on_b) = if into { (0.0, DVec3::ZERO, DVec3::ZERO) } else { solid::apart(&ma, &mb) };
    p.check()?;
    if d > reach && meet != Meet::Plain { return Err(format!("« {} » est à {} mm de « {} » : plus que l'espace à fermer ({} mm). Déplacez-la, ou augmentez l'espace", names[1], fr(d, 2), names[0], fr(reach, 1))); }
    Ok(match meet {
        Meet::Plain => Joined { tool: b.clone(), said: if d > 1e-3 { format!("espace de {} mm laissé", fr(d, 2)) } else { String::new() } },
        Meet::Bring if into => Joined { tool: b.clone(), said: String::new() },
        Meet::Bring => {
            // Along the shortest way; two faces already flush go straight into one another.
            let way = (on_a - on_b).try_normalize().filter(|_| d > 1e-4).unwrap_or_else(|| { let n = ma.nearest(on_b.as_vec3()); -ma.outward(&n).as_dvec3() });
            let by = way * (d + JOIN_BITE);
            Joined { tool: solid::solid(&mb, &DAffine3::from_translation(by))?, said: format!("rapprochée de {} mm", fr(by.length(), 2)) }
        }
        Meet::Fill => {
            let cell = (reach / 5.0).clamp(JOIN_VOXEL_MIN, JOIN_VOXEL);
            match solid::between(&ma, &mb, reach, cell)? {
                Some(f) => {
                    let all = Solid::union_all(&[b.clone(), solid::sound(&f, cell.powi(3))?]);
                    Joined { tool: all, said: if d > 1e-3 { format!("espace de {} mm comblé", fr(d, 2)) } else { "fentes comblées".into() } }
                }
                None => Joined { tool: b.clone(), said: String::new() },
            }
        }
    })
}

/// `with` united to the part, taken from it, or what they have in common. The other objects are hidden, never changed.
pub fn combine(case: &mut Case, id: Id, with: &[Id], how: Blend, p: &Progress) -> Result<String, String> {
    let mut with: Vec<Id> = with.iter().copied().filter(|w| *w != id && case.get(*w).is_some()).collect();
    with.sort_unstable();
    with.dedup();
    if with.is_empty() { return Err("Choisissez au moins un autre objet".into()); }
    let whole = case.get(id).ok_or("Choisissez la pièce")?.name.clone();
    let solids: Vec<(Id, String, Solid)> = with.iter().map(|w| { let o = case.get(*w).unwrap(); Ok((*w, o.name.clone(), sturdy(o)?)) }).collect::<Result<_, String>>()?;
    p.check()?;
    if how == Blend::Common {
        p.say("Volume commun");
        let mut s = sturdy(case.get(id).unwrap())?;
        for x in &solids { s = s.apply(Op::Intersection, &x.2)?; }
        if s.volume() < 1e-6 { return Err("Ces objets n'ont rien en commun".into()); }
        let (mesh, color) = (s.finish()?.mesh, case.get(id).unwrap().color);
        for i in with.iter().chain([&id]) { case.get_mut(*i).unwrap().visible = false; }
        let o = case.add(&format!("{whole} (commun)"), Role::Other, mesh);
        o.color = color;
        let (new, v) = (o.id, o.mesh.volume());
        case.guide.target = Some(new);
        return Ok(format!("Volume commun : {} mm³", fr(v, 1)));
    }
    let part = ready(case, id)?;
    let mut said = vec![];
    // A strap already goes into the part it lies on: there is nothing to fill.
    let (meet, reach) = (case.studio.meet, case.studio.reach);
    let pieces = |c: &Case| { let m = &c.get(part).unwrap().mesh; topology::components(m.verts.len(), &m.tris).1 };
    let start = pieces(case);
    let mut left = solids;
    let total = left.len();
    while !left.is_empty() {
        p.say(if how == Blend::Union { "Union" } else { "Soustraction" });
        p.set((total - left.len()) as f32 / total as f32);
        p.check()?;
        let now = uncut(case, part)?;
        // The nearest first: a piece may hold to the part only through another.
        let k = if how == Blend::Union && left.len() > 1 {
            let m = now.mesh();
            (0..left.len()).map(|k| (solid::apart(&m, &left[k].2.mesh()).0, k)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
        } else { 0 };
        let (w, name, s) = left.remove(k);
        let (tool, how_said, kind) = if how == Blend::Union { let meet = if crate::strap::get(case, w).is_some() { Meet::Plain } else { meet }; let j = joined(&now, &s, [&whole, &name], meet, reach, p)?; (j.tool, j.said, Kind::Join) } else { (s, String::new(), Kind::Cut) };
        let mesh = parts::placed(case.get(part).unwrap(), &tool.finish()?.mesh);
        let add = how == Blend::Union;
        let step = parts::add(case, part, Step { name: format!("{} : {name}", if add { "Union" } else { "Moins" }), kind, add, mesh, source: format!("{FROM}{w}"), ..Default::default() })?;
        let done = parts::steps(case.get(part).unwrap()).iter().find(|s| s.id == step).unwrap();
        if parts::idle(done) { return Err(if add { format!("« {name} » est déjà tout entière dans la pièce : l'union ne change rien") } else { format!("« {name} » ne touche pas la pièce : rien à enlever") }); }
        case.get_mut(w).unwrap().visible = false;
        said.push(if how_said.is_empty() { name } else { format!("{name} ({how_said})") });
    }
    case.guide.target = Some(part);
    let n = pieces(case);
    let end = if n > start { format!("   ·   attention : {n} morceaux séparés") } else if n == 1 { "   ·   un seul morceau".into() } else { String::new() };
    Ok(format!("{} : {}{end}", if how == Blend::Union { "Unis" } else { "Enlevé" }, said.join(", ")))
}

/// The step goes, and the object it came from is shown again.
pub fn take_back(case: &mut Case, id: Id, step: u32) -> Result<Option<Id>, String> {
    let from = case.get(id).and_then(|o| parts::steps(o).iter().find(|s| s.id == step)).and_then(from);
    parts::remove(case, id, step)?;
    if let Some(o) = from.and_then(|i| case.get_mut(i)) { o.visible = true; }
    Ok(from)
}

fn melts(s: &Step) -> bool { s.kind == Kind::Plane || s.kind == Kind::Join && !s.source.starts_with(guide::OWN) }
/// Pieces united and plane cuts are still separate steps: brushes and zones would work under them.
pub fn layered(o: &Object) -> bool { parts::steps(o).iter().any(melts) }

/// Pieces united and plane cuts become the part itself, so that brushes reach the seams. Holes, sleeves and texts stay
/// adjustable: they come after in any case.
pub fn melt(case: &mut Case, id: Id) -> Result<String, String> {
    let o = case.get(id).ok_or("Pièce introuvable")?;
    let Some(part) = o.part.clone().filter(|_| layered(o)) else { return Ok(String::new()) };
    let (gone, stay): (Vec<Step>, Vec<Step>) = part.steps.into_iter().partition(melts);
    let base = parts::made(&Part { base: part.base, steps: gone, next: part.next }, guide::clear(case, id))?.0;
    case.guide.trims.retain(|t| t.part != id);
    guide::by_hand(case, id);
    let o = case.get_mut(id).unwrap();
    o.zones = Zones::default();
    o.part = Some(Part { base, steps: stay, next: part.next });
    if case.guide.area_on == Some(id) { guide::set_area(case, id, Zones::default()); }
    parts::refresh(case, id)?;
    // Without a step left, the shape is the start itself.
    let o = case.get_mut(id).unwrap();
    if o.part.as_ref().is_some_and(|p| p.steps.is_empty()) { parts::settle(case, id); }
    Ok("Étapes fondues dans la pièce".into())
}

/// The side a plane cut took away, as an object of its own.
pub fn other_half(case: &mut Case, id: Id, n: u32) -> Result<Id, String> {
    let t = case.guide.trims.iter().find(|t| t.n == n && t.part == id).cloned().ok_or("Coupe introuvable")?;
    let o = case.get(id).ok_or("Pièce introuvable")?.clone();
    let mut part = o.part.clone().ok_or("Pièce introuvable")?;
    let source = format!("{} coupe {n}", guide::OWN);
    let s = part.steps.iter_mut().find(|s| s.source == source).ok_or("Coupe introuvable")?;
    s.mesh = guide::behind(&guide::Trim { normal: -t.normal, shift: -t.shift, ..t }).into();
    let mesh = parts::made(&part, guide::clear(case, id))?.0;
    let new = case.add(&format!("{} (autre moitié)", o.name), o.role, mesh);
    (new.pose, new.color) = (o.pose, o.color);
    Ok(new.id)
}

// --- The other side

/// A plane to see an object in: a point of it and its direction.
pub type Mirror = (DVec3, DVec3);
/// The median plane of the case, once it has its clinical frame.
pub fn median(case: &Case) -> Option<Mirror> { case.frame.map(|f| (f.translation, f.matrix3.x_axis)) }
pub fn through(p: [DVec3; 3]) -> Result<Mirror, String> {
    let n = (p[1] - p[0]).cross(p[2] - p[0]);
    // Points nearly on one line would let the plane turn around it.
    let long = p[0].distance(p[1]).max(p[1].distance(p[2])).max(p[2].distance(p[0]));
    if long < 1.0 || n.length() / long < 1.0 { return Err("Ces trois points sont presque alignés : écartez-les".into()); }
    Ok((p[0], n.normalize()))
}
const FLIP: DAffine3 = DAffine3 { matrix3: DMat3::from_diagonal(DVec3::new(-1.0, 1.0, 1.0)), translation: DVec3::ZERO };
/// The same surface seen in a mirror, its faces still turned outwards, in its own coordinates.
pub fn flipped(m: &Mesh) -> Mesh { Mesh::new(m.verts.iter().map(|v| kernel::glam::Vec3::new(-v.x, v.y, v.z)).collect(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect()) }
/// Where that surface goes to be on the other side: a plain movement, nothing is inverted in it.
pub fn across(pose: &DAffine3, (at, n): Mirror) -> DAffine3 {
    let turn = DMat3::from_cols(DVec3::X - 2.0 * n.x * n, DVec3::Y - 2.0 * n.y * n, DVec3::Z - 2.0 * n.z * n);
    DAffine3 { matrix3: turn, translation: 2.0 * at.dot(n) * n } * *pose * FLIP
}
/// The part made again on the other side. The original does not move.
pub fn mirror(case: &mut Case, id: Id, plane: Mirror) -> Result<(Id, String), String> {
    let o = case.get(id).ok_or("Choisissez l'objet")?.clone();
    let role = if guide::is_part(case, &o) && o.role != Role::Scan { o.role } else { Role::Other };
    // Letters would read backwards.
    let written = parts::steps(&o).iter().any(|s| s.kind == Kind::Text && s.on);
    let mesh = match &o.part {
        Some(p) if written => flipped(&parts::made(&Part { base: p.base.clone(), steps: p.steps.iter().filter(|s| s.kind != Kind::Text).cloned().collect(), next: p.next }, guide::clear(case, id))?.0),
        _ => flipped(&o.mesh),
    };
    // A simple shape is its own mirror image: its sizes can still be typed.
    let form = form(case, id).filter(|_| parts::steps(&o).is_empty()).cloned();
    let mesh: crate::case::Shape = if form.is_some() { o.mesh.clone() } else { mesh.into() };
    let new = case.add(&format!("{} (miroir)", o.name), role, mesh);
    (new.pose, new.color) = (across(&o.pose, plane), o.color);
    let new = new.id;
    if let Some(f) = form { case.studio.forms.push(Form { object: new, ..f }); }
    crate::wrap::copied(case, id, new, true);
    case.guide.target = Some(new);
    Ok((new, if written { "Refaite de l'autre côté, sans son texte, qui serait à l'envers".into() } else { "Refaite de l'autre côté ; l'original n'a pas bougé".into() }))
}

// --- Simple shapes

fn drawn(kind: Shaped, s: DVec3, edge: f64) -> Mesh {
    match kind {
        Shaped::Cylinder if edge > 0.0 => shapes::rounded_cylinder(s.x / 2.0, s.y, edge, 96),
        Shaped::Block if edge > 0.0 => shapes::rounded_box(s, edge),
        Shaped::Cylinder => shapes::cone(-DVec3::Z * s.y / 2.0, DVec3::Z * s.y / 2.0, s.x / 2.0, s.x / 2.0, 96),
        Shaped::Block => shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], s),
        Shaped::Ball => shapes::sphere(kernel::glam::Vec3::ZERO, s.x as f32 / 2.0, 24),
    }
}
pub fn usual(kind: Shaped) -> DVec3 {
    match kind { Shaped::Cylinder => DVec3::new(FORM_CYLINDER[0], FORM_CYLINDER[1], 0.0), Shaped::Block => DVec3::from_array(FORM_BLOCK), Shaped::Ball => DVec3::splat(FORM_BALL) }
}
/// The shape as it would be placed there, its axis along `normal`.
pub fn place(at: DVec3, normal: DVec3) -> DAffine3 {
    let n = normal.try_normalize().unwrap_or(DVec3::Z);
    let (u, v) = shapes::upright(n);
    DAffine3::from_mat3_translation(DMat3::from_cols(u, v, n), at)
}
pub fn preview(kind: Shaped, at: DVec3, normal: DVec3) -> Mesh { drawn(kind, usual(kind), 0.0).moved(&place(at, normal)) }

pub fn add_form(case: &mut Case, kind: Shaped, at: DVec3, normal: DVec3) -> Id { shaped(case, kind.label(), kind, usual(kind), place(at, normal)) }
fn shaped(case: &mut Case, name: &str, kind: Shaped, size: DVec3, pose: DAffine3) -> Id {
    let o = case.add(name, Role::Other, drawn(kind, size, 0.0));
    (o.pose, o.color) = (pose, [0.55, 0.70, 0.95, 1.0]);
    let id = o.id;
    case.studio.forms.push(Form { object: id, kind, size, edge: 0.0 });
    case.guide.target = Some(id);
    id
}
/// Its sizes, as long as nothing else changed its shape.
pub fn form(case: &Case, id: Id) -> Option<&Form> {
    let f = case.studio.forms.iter().find(|f| f.object == id)?;
    (parts::base(case.get(id)?).verts == drawn(f.kind, f.size, f.edge).verts).then_some(f)
}
pub fn resize(case: &mut Case, id: Id, axis: usize, to: f64) -> Result<(), String> { reshape(case, id, |f| f.size[axis] = to.max(0.1)) }
pub fn soften(case: &mut Case, id: Id, edge: f64) -> Result<(), String> { reshape(case, id, |f| f.edge = edge.max(0.0)) }
fn reshape(case: &mut Case, id: Id, change: impl FnOnce(&mut Form)) -> Result<(), String> {
    let Some(mut f) = form(case, id).cloned() else { return Err("Cette forme a été modifiée : ses dimensions ne se tapent plus".into()) };
    change(&mut f);
    let m = drawn(f.kind, f.size, f.edge);
    *case.studio.forms.iter_mut().find(|x| x.object == id).unwrap() = f;
    parts::set_base(case, id, m)
}

/// A flat block under a part, which sinks a little into it: `down` is the way it will stand, `side` along the block.
pub fn stand(case: &mut Case, id: Id, down: DVec3, side: DVec3) -> Result<Id, String> {
    let o = case.get(id).ok_or("Choisissez la pièce")?;
    let up = -down.try_normalize().ok_or("Direction du socle absente")?;
    let x = (side - up * side.dot(up)).try_normalize().unwrap_or_else(|| up.any_orthonormal_vector());
    let axes = DMat3::from_cols(x, up.cross(x), up);
    let (lo, hi) = o.mesh.verts.iter().map(|v| axes.transpose() * o.world(*v)).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
    let size = DVec3::new(hi.x - lo.x + 2.0 * STAND_MARGIN, hi.y - lo.y + 2.0 * STAND_MARGIN, STAND_HEIGHT);
    let at = axes * DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z + STAND_SINK - STAND_HEIGHT / 2.0);
    let name = format!("Socle de {}", o.name);
    Ok(shaped(case, &name, Shaped::Block, size, DAffine3::from_mat3_translation(axes, at)))
}

// --- A painted zone

fn painted(case: &Case, id: Id) -> Result<Mesh, String> {
    let (m, z) = (parts::base(case.get(id).ok_or("Pièce introuvable")?), guide::area_of(case, id));
    if z.0.len() != m.verts.len() { return Err("Peignez d'abord la zone".into()); }
    let sheet = m.part(|t| m.tris[t as usize].iter().all(|i| z.0[*i as usize] > LEVEL)).0;
    if sheet.is_empty() { return Err("La zone est trop petite".into()); }
    Ok(sheet)
}

/// The zone raised by so many millimetres along the surface's own direction, or hollowed when negative.
pub fn push(case: &mut Case, id: Id, by: f64) -> Result<String, String> {
    if by.abs() < 0.01 { return Err("Choisissez une distance".into()); }
    let sheet = painted(case, id)?;
    const HOLD: f64 = 0.2;
    let tool = if by > 0.0 { topology::shell(&sheet, -HOLD as f32, (by + HOLD) as f32, 0) } else { topology::shell(&sheet, by as f32, (HOLD - by) as f32, 0) };
    let from = solid::solid(parts::base(case.get(id).unwrap()), &DAffine3::IDENTITY)?;
    let new = from.apply(if by > 0.0 { Op::Union } else { Op::Difference }, &solid::solid(&tool, &DAffine3::IDENTITY)?)?.finish()?.mesh;
    parts::set_base(case, id, new)?;
    guide::by_hand(case, id);
    guide::set_area(case, id, Zones::default());
    Ok(if by > 0.0 { format!("Zone poussée de {} mm", fr(by, 1)) } else { format!("Zone creusée de {} mm", fr(-by, 1)) })
}

/// A shell lying on the zone, as an object of its own.
pub fn shell(case: &mut Case, id: Id, gap: f64, thickness: f64) -> Result<Id, String> {
    let sheet = painted(case, id)?;
    let o = case.get(id).unwrap();
    let (name, pose) = (format!("Coque sur {}", o.name), o.pose);
    let new = case.add(&name, Role::Guide, topology::shell(&sheet, gap as f32, thickness.max(0.2) as f32, GUIDE_SMOOTH));
    new.pose = pose;
    let new = new.id;
    case.guide.target = Some(new);
    Ok(new)
}

// --- Its mesh

/// (open edges, separate pieces)
pub fn state(o: &Object) -> (usize, usize) { let m = parts::base(o); (kernel::repair::open_edges(&m.tris).len(), topology::components(m.verts.len(), &m.tris).1) }

/// Small holes closed, crumbs and inner bubbles out.
pub fn mend(case: &mut Case, id: Id) -> Result<String, String> {
    let o = case.get(id).ok_or("Pièce introuvable")?;
    let was = state(o);
    let turned = righted(parts::base(o));
    let solids = topology::pieces(parts::base(o)).iter().filter(|m| m.volume() >= CRUMB_VOLUME).count();
    let m = solid::sound(turned.as_ref().unwrap_or(parts::base(o)), CRUMB_VOLUME).map_err(|e| format!("Réparation impossible : {e}"))?.finish()?.mesh;
    parts::set_base(case, id, m)?;
    guide::by_hand(case, id);
    let now = state(case.get(id).unwrap());
    if solids > now.1 { return Ok(format!("Réparé, mais {solids} pièces n'en font plus que {} : pour les garder, {CMD}+Z puis « Séparer les pièces »", now.1)); }
    Ok(format!("Réparé : {} bords ouverts fermés, {} miettes enlevées", was.0, was.1.saturating_sub(now.1)))
}

/// One file holding a whole scene: every solid in it becomes an object of its own, biggest first, even those inside
/// another. The object itself is hidden and stays as it was. Inner voids go with the solid around them. A copy already
/// melted into one piece: its original is taken instead.
pub fn split(case: &mut Case, id: Id, p: &Progress) -> Result<String, String> {
    p.say("Recherche des pièces");
    let o = case.get(id).ok_or("Objet introuvable")?;
    let (mut from, mut found) = (id, pieces(&o.mesh, p)?);
    if found.0.len() < 2 && let Some(source) = case.at(o.of).filter(|s| s.id != id) {
        let l = pieces(&source.mesh, p)?;
        if l.0.len() > 1 { (from, found) = (source.id, l); }
    }
    let (l, crumbs) = found;
    if l.len() < 2 { return Err("Cet objet est d'une seule pièce".into()); }
    let o = case.get(from).unwrap();
    let (name, pose, role) = (o.name.clone(), o.pose, if o.role.locked() || o.role == Role::Scan { Role::Other } else { o.role });
    let (n, mut first) = (l.len(), None);
    for (k, m) in l.into_iter().enumerate() {
        let o = case.add(&format!("{name} · {}", k + 1), role, m);
        (o.pose, o.color, o.locked) = (pose, SPLIT_COLORS[k % SPLIT_COLORS.len()], false);
        first = first.or(Some(o.id));
    }
    let mut said = format!("{n} pièces séparées ; l'original est caché et intact");
    if from != id { said = format!("{n} pièces séparées depuis « {name} » : la copie, elle, n'en avait plus qu'une. Les deux sont cachées"); }
    if let Some(m) = crumbs {
        let o = case.add(&format!("{name} · miettes"), role, m);
        (o.pose, o.visible) = (pose, false);
        said += ". Les miettes sont ensemble, cachées";
    }
    for i in [id, from] { case.get_mut(i).unwrap().visible = false; }
    case.guide.target = first;
    Ok(said)
}

/// The solids of a mesh, biggest first, and all that is too small to be one.
fn pieces(m: &Mesh, p: &Progress) -> Result<(Vec<Mesh>, Option<Mesh>), String> {
    let turned = righted(m);
    let size = |m: &Mesh| (m.max - m.min).length() as f64;
    let (l, mut crumbs): (Vec<Mesh>, Vec<Mesh>) = topology::solid_pieces(turned.as_ref().unwrap_or(m)).into_iter().partition(|m| size(m) >= SPLIT_CRUMB && m.tris.len() > 3);
    p.check()?;
    // Faces turned inwards: a void when a solid holds it, a solid written the wrong way round otherwise.
    let (voids, mut l): (Vec<Mesh>, Vec<Mesh>) = l.into_iter().partition(|m| m.volume() < 0.0 && kernel::repair::is_closed(&m.tris));
    l.sort_by(|a, b| a.volume().total_cmp(&b.volume()));
    let mut inside: Vec<Vec<Mesh>> = l.iter().map(|_| vec![]).collect();
    let small = std::mem::take(&mut crumbs);
    for v in voids.into_iter().chain(small) {
        p.check()?;
        let void = v.volume() < 0.0 && kernel::repair::is_closed(&v.tris);
        let holder = if void { l.iter().position(|s| holds(s, &v)) } else { None };
        match holder {
            Some(k) => inside[k].push(v),
            None if void && size(&v) >= SPLIT_CRUMB => { l.push(righted(&v).unwrap_or(v)); inside.push(vec![]); }
            None => crumbs.push(v),
        }
    }
    let mut l: Vec<Mesh> = l.into_iter().zip(inside).map(|(s, i)| if i.is_empty() { s } else { Mesh::joined(std::iter::once(&s).chain(&i)) }).collect();
    l.sort_by(|a, b| size(b).total_cmp(&size(a)));
    if l.len() > SPLIT_MOST { crumbs.extend(l.split_off(SPLIT_MOST)); }
    let crumbs = (!crumbs.is_empty()).then(|| Mesh::joined(crumbs.iter()));
    Ok((l, crumbs))
}

/// `v` lies in the matter of `s`, going by most of a few of its points.
fn holds(s: &Mesh, v: &Mesh) -> bool {
    if v.min.cmplt(s.min).any() || v.max.cmpgt(s.max).any() { return false; }
    let step = (v.verts.len() / 5).max(1);
    let l: Vec<bool> = v.verts.iter().step_by(step).map(|p| s.signed_distance(*p) < 0.0).collect();
    l.iter().filter(|x| **x).count() * 2 > l.len()
}

pub fn lighten(case: &mut Case, id: Id, by: f64) -> Result<String, String> {
    let m = parts::base(case.get(id).ok_or("Pièce introuvable")?);
    let (was, new) = (m.tris.len(), solid::lighter(m, by)?);
    let now = new.tris.len();
    parts::set_base(case, id, new)?;
    guide::by_hand(case, id);
    Ok(format!("Allégé : {was} triangles, puis {now}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use kernel::glam::Vec3;
    use std::sync::Arc;

    fn block(c: &mut Case, name: &str, at: DVec3, size: DVec3) -> Id { c.add(name, Role::Other, shapes::slab(at, [DVec3::X, DVec3::Y, DVec3::Z], size)).id }
    fn volume(c: &Case, id: Id) -> f64 { c.get(id).unwrap().mesh.volume() }
    fn whole(c: &Case, id: Id) -> bool { let k = parts::check(c.get(id).unwrap(), &Default::default()).unwrap(); k.open == 0 && k.pieces == 1 && k.crossings == 0 }

    #[test]
    fn the_way_between_two_shapes() {
        let ball = |x: f32| shapes::sphere(Vec3::new(x, 0.0, 0.0), 5.0, 24);
        let (d, a, b) = solid::apart(&ball(0.0), &ball(10.7));
        assert!((d - 0.7).abs() < 0.02 && (b - a).normalize().dot(DVec3::X) > 0.99, "{d} {a} {b}");
        // Two bars that cross without touching: nearest along their edges, not at a corner.
        let bar = |z: f64, s: DVec3| shapes::slab(DVec3::Z * z, [DVec3::X, DVec3::Y, DVec3::Z], s);
        let d = solid::apart(&bar(0.0, DVec3::new(40.0, 2.0, 2.0)), &bar(2.3, DVec3::new(2.0, 40.0, 2.0))).0;
        assert!((d - 0.3).abs() < 1e-5, "{d}");
    }

    #[test]
    fn two_pieces_that_do_not_quite_touch() {
        let mut c = Case::default();
        let a = block(&mut c, "A", DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0));
        let b = block(&mut c, "B", DVec3::Z * 10.4, DVec3::new(10.0, 10.0, 10.0));
        let p = Progress::default();
        // Left as they are: said, in two pieces.
        let mut plain = c.clone();
        plain.studio.meet = Meet::Plain;
        let said = combine(&mut plain, a, &[b], Blend::Union, &p).unwrap();
        assert!(said.contains("0,40 mm laissé") && said.contains("2 morceaux"), "{said}");
        // Filled: one piece, nothing moved, and only the space between the two is added (with its small rounded edge).
        let said = combine(&mut c, a, &[b], Blend::Union, &p).unwrap();
        assert!(said.contains("0,40 mm comblé") && said.contains("un seul morceau") && whole(&c, a), "{said}");
        let more = volume(&c, a) - 5000.0;
        // 40 mm³ between the faces, and a bead of 0.49 mm² along the 40 mm around them.
        assert!((59.0..62.0).contains(&more), "{more}");
        let m = c.get(a).unwrap().mesh.clone();
        assert!(!c.get(b).unwrap().visible && (m.max.z - 15.4).abs() < 1e-4 && (m.min.z + 5.0).abs() < 1e-4 && (m.max.x - 10.0).abs() < 1e-4);
        // Taken back: as before.
        let step = parts::steps(c.get(a).unwrap())[0].id;
        assert_eq!(take_back(&mut c, a, step).unwrap(), Some(b));
        assert!((volume(&c, a) - 4000.0).abs() < 1e-6 && c.get(b).unwrap().visible);
        // Brought against it: B itself does not move, only what is added.
        c.studio.meet = Meet::Bring;
        let said = combine(&mut c, a, &[b], Blend::Union, &p).unwrap();
        assert!(said.contains("rapprochée de 0,45 mm") && whole(&c, a), "{said}");
        assert!((c.get(a).unwrap().mesh.max.z as f64 - (15.4 - 0.45)).abs() < 1e-3 && (c.get(b).unwrap().placed().max.z - 15.4).abs() < 1e-4);
        // Too far to be a small gap: refused, with the distance.
        let far = block(&mut c, "C", DVec3::X * 40.0, DVec3::splat(10.0));
        assert!(combine(&mut c, a, &[far], Blend::Union, &p).unwrap_err().contains("25,00 mm"));
        assert!(combine(&mut c, a, &[far], Blend::Subtract, &p).unwrap_err().contains("ne touche pas"));
    }

    #[test]
    fn a_tilted_contact_leaves_no_slit() {
        let mut c = Case::default();
        let a = block(&mut c, "A", DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0));
        let b = block(&mut c, "B", DVec3::ZERO, DVec3::new(20.0, 10.0, 10.0));
        // It touches by one edge, and gapes by 0.7 mm at the other end.
        c.get_mut(b).unwrap().pose = DAffine3::from_translation(DVec3::Z * 10.3) * DAffine3::from_rotation_y(0.7f64.atan2(20.0));
        combine(&mut c, a, &[b], Blend::Union, &Default::default()).unwrap();
        assert!(whole(&c, a));
        // Seen from the side, nothing is left open between the two.
        let m = &c.get(a).unwrap().mesh;
        for x in [-8.0f32, -4.0, 0.0, 4.0, 8.0] { assert_eq!(m.crossings(Vec3::new(x, 0.3, -20.0), Vec3::Z).len(), 2, "{x}"); }
    }

    #[test]
    fn a_chain_of_pieces_and_a_hole_that_wins() {
        let mut c = Case::default();
        let a = block(&mut c, "A", DVec3::ZERO, DVec3::splat(10.0));
        let far = block(&mut c, "Loin", DVec3::X * 20.4, DVec3::splat(10.0));
        let near = block(&mut c, "Près", DVec3::X * 10.2, DVec3::splat(10.0));
        // Whatever the order they were chosen in, the one in the middle goes first.
        combine(&mut c, a, &[far, near], Blend::Union, &Default::default()).unwrap();
        assert!(whole(&c, a));
        let rod = add_form(&mut c, Shaped::Cylinder, DVec3::ZERO, DVec3::X);
        resize(&mut c, rod, 1, 80.0).unwrap();
        combine(&mut c, a, &[rod], Blend::Subtract, &Default::default()).unwrap();
        let through = |c: &Case| c.get(a).unwrap().mesh.crossings(Vec3::new(-30.0, 0.1, 0.1), Vec3::X).is_empty();
        assert!(through(&c));
        // United afterwards, a block does not fill the hole; melted, the hole can still be taken back.
        let late = block(&mut c, "Tard", DVec3::X * 30.5, DVec3::splat(10.0));
        combine(&mut c, a, &[late], Blend::Union, &Default::default()).unwrap();
        assert!(through(&c) && whole(&c, a));
        let was = volume(&c, a);
        melt(&mut c, a).unwrap();
        assert!((volume(&c, a) - was).abs() < 1e-3 && !layered(c.get(a).unwrap()) && parts::steps(c.get(a).unwrap()).len() == 1 && through(&c));
        let k = parts::steps(c.get(a).unwrap())[0].id;
        assert_eq!(take_back(&mut c, a, k).unwrap(), Some(rod));
        assert!(!through(&c) && whole(&c, a), "{} {:?}", through(&c), parts::check(c.get(a).unwrap(), &Default::default()));
    }

    #[test]
    fn what_comes_from_the_patient_stays() {
        let mut e = Editor::default();
        let (bone, plate) = e.edit("", |c| { let b = c.add("Mandibule", Role::Bone, shapes::bumpy_ball(Vec3::ZERO, 24)).id; Ok((b, block(c, "Plaque", DVec3::X * 32.0, DVec3::splat(10.0)))) }).unwrap();
        let before = e.case.get(bone).unwrap().mesh.print();
        e.edit("", |c| combine(c, bone, &[plate], Blend::Subtract, &Default::default())).unwrap();
        let (b, copy) = (e.case.get(bone).unwrap(), e.case.objects.iter().find(|o| o.of == Some(bone)).unwrap());
        assert!(b.mesh.print() == before && !b.visible && copy.visible && copy.mesh.volume() < b.mesh.volume());
        // And as a tool, the bone is not changed either.
        let id = copy.id;
        e.edit("", |c| { c.get_mut(plate).unwrap().visible = true; combine(c, plate, &[bone], Blend::Common, &Default::default()) }).unwrap();
        assert!(e.case.get(bone).unwrap().mesh.print() == before && e.case.get(id).is_some());
        assert!(e.case.objects.last().unwrap().name.contains("commun"));
    }

    #[test]
    fn both_halves_of_a_cut() {
        let mut e = Editor::default();
        let a = e.edit("", |c| Ok(block(c, "A", DVec3::ZERO, DVec3::new(30.0, 10.0, 10.0)))).unwrap();
        e.edit("", |c| guide::add_trim(c, a, DVec3::new(5.0, 0.0, -20.0), DVec3::new(5.0, 0.0, 20.0), DVec3::Y)).unwrap();
        let n = e.case.guide.trims[0].n;
        let b = e.edit("", |c| other_half(c, a, n)).unwrap();
        assert!((volume(&e.case, a) - 2000.0).abs() < 1e-3 && (volume(&e.case, b) - 1000.0).abs() < 1e-3);
        // Melted, the cut no longer moves but the shape stays, also after the next change.
        e.edit("", |c| melt(c, a)).unwrap();
        e.edit("", |c| { c.get_mut(b).unwrap().visible = false; Ok(()) }).unwrap();
        assert!((volume(&e.case, a) - 2000.0).abs() < 1e-3 && e.case.guide.trims.is_empty() && e.case.get(a).unwrap().part.is_none());
    }

    #[test]
    fn a_stand_a_zone_and_a_mesh_to_clean() {
        let mut c = Case::default();
        let ball = c.add("Boule", Role::Other, shapes::sphere(Vec3::ZERO, 10.0, 30)).id;
        let s = stand(&mut c, ball, -DVec3::Z, DVec3::X).unwrap();
        let b = c.get(s).unwrap().placed();
        assert!((b.max.z + 8.5).abs() < 0.01 && (b.min.z + 13.5).abs() < 0.01 && (b.max.x - 13.0).abs() < 0.1, "{:?} {:?}", b.min, b.max);
        combine(&mut c, ball, &[s], Blend::Union, &Default::default()).unwrap();
        assert!(whole(&c, ball));
        // The top face of a fine block, raised then hollowed.
        let m = topology::subdivide(&shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::splat(20.0)), 1.5, |_| true);
        let id = c.add("Bloc", Role::Other, m).id;
        for (by, more) in [(2.0, 200.0), (-2.0, -200.0)] {
            let m = parts::base(c.get(id).unwrap()).clone();
            let z: Vec<f32> = m.verts.iter().map(|v| if v.z > 9.99 && v.x.abs() < 5.01 && v.y.abs() < 5.01 { 1.0 } else { 0.0 }).collect();
            guide::set_area(&mut c, id, Zones(Arc::new(z)));
            let mut d = c.clone();
            push(&mut d, id, by).unwrap();
            let got = volume(&d, id) - 8000.0;
            assert!((got / more - 1.0).abs() < 0.35 && got * more > 0.0 && whole(&d, id), "{by} : {got}");
        }
        let k = shell(&mut c, id, 0.1, 2.0).unwrap();
        assert!(whole(&c, k) && (c.get(k).unwrap().mesh.min.z - 10.1).abs() < 0.01);
        // Files with their faces the wrong way round are turned back.
        let wrong = |c: &mut Case, name: &str, x: f32| { let m = shapes::sphere(Vec3::X * x, 10.0, 16); c.add(name, Role::Other, Mesh::new(m.verts.clone(), m.tris.iter().map(|t| [t[1], t[0], t[2]]).collect())).id };
        let (a, b) = (wrong(&mut c, "Envers 1", 0.0), wrong(&mut c, "Envers 2", 15.0));
        combine(&mut c, a, &[b], Blend::Union, &Default::default()).unwrap();
        assert!(whole(&c, a) && volume(&c, a) > 6000.0, "{} {:?}", volume(&c, a), parts::check(c.get(a).unwrap(), &Default::default()));
        // A hole, a crumb, a second piece.
        let m = shapes::sphere(Vec3::ZERO, 10.0, 30);
        let holed = Mesh::new(m.verts.clone(), m.tris[1..].to_vec());
        let dirty = Mesh::joined([&holed, &shapes::sphere(Vec3::X * 30.0, 0.3, 4), &shapes::sphere(Vec3::X * 60.0, 5.0, 12)]);
        let id = c.add("Sale", Role::Other, dirty).id;
        assert_eq!(state(c.get(id).unwrap()), (3, 3));
        mend(&mut c, id).unwrap();
        assert_eq!(state(c.get(id).unwrap()), (0, 2));
        split(&mut c, id, &Default::default()).unwrap();
        assert!(!c.get(id).unwrap().visible && whole(&c, c.named("Sale · 1").unwrap().id) && c.named("Sale · 2").is_some() && c.named("Sale · 3").is_none());
        let id = c.named("Sale · 1").unwrap().id;
        let was = parts::base(c.get(id).unwrap()).clone();
        lighten(&mut c, id, 0.05).unwrap();
        let now = parts::base(c.get(id).unwrap());
        assert!(now.tris.len() < was.tris.len() * 3 / 4 && now.verts.iter().all(|v| was.nearest(*v).distance < 0.06) && whole(&c, id), "{} {}", was.tris.len(), now.tris.len());
    }

    #[test]
    fn a_whole_scene_in_one_file_is_taken_apart() {
        let mut c = Case::default();
        let slab = |at: Vec3, s: f64| shapes::slab(at.as_dvec3(), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::splat(s));
        let inward = |m: Mesh| Mesh::new(m.verts.clone(), m.tris.iter().map(|t| [t[0], t[2], t[1]]).collect());
        // A big block with a void, a block inside its matter, two blocks sharing a face, two sharing an edge, a crumb.
        let l = [slab(Vec3::ZERO, 40.0), inward(slab(Vec3::X * 10.0, 6.0)), slab(Vec3::X * -10.0, 8.0),
            slab(Vec3::X * 100.0, 10.0), slab(Vec3::X * 110.0, 10.0), slab(Vec3::new(0.0, 100.0, 0.0), 12.0), slab(Vec3::new(12.0, 112.0, 0.0), 12.0), slab(Vec3::Y * -90.0, 0.4)];
        let corners: Vec<Vec3> = l.iter().flat_map(|m| (0..m.tris.len() as u32).flat_map(|t| m.corners(t))).collect();
        // As read from an STL: the points the blocks have in common are merged.
        let id = c.add("Peau", Role::Skin, Mesh::from_corners(&corners).unwrap()).id;
        assert!(topology::pieces(&c.get(id).unwrap().mesh).len() < l.len());
        let whole_volume = volume(&c, id);
        split(&mut c, id, &Default::default()).unwrap();
        let got: Vec<&Object> = c.objects.iter().filter(|o| o.id != id && o.visible).collect();
        let mut v: Vec<f64> = got.iter().map(|o| o.mesh.volume().round()).collect();
        v.sort_by(f64::total_cmp);
        assert_eq!(v, [512.0, 1000.0, 1000.0, 1728.0, 1728.0, 64000.0 - 216.0]);
        assert!(got.iter().all(|o| kernel::repair::is_closed(&o.mesh.tris) && o.role == Role::Other && !o.locked));
        assert!((c.objects.iter().filter(|o| o.id != id).map(|o| o.mesh.volume()).sum::<f64>() - whole_volume).abs() < 0.01, "nothing is lost");
        assert!(!c.get(id).unwrap().visible && c.named("Peau · miettes").is_some_and(|o| !o.visible));

        // A copy that a repair melted into one piece: the original is taken apart.
        let mut c = Case::default();
        let id = c.add("Scène", Role::Skin, Mesh::from_corners(&corners[..108]).unwrap()).id;
        let copy = guide::copy(&mut c, id).unwrap();
        assert!(mend(&mut c, copy).unwrap().contains("Séparer les pièces"));
        split(&mut c, copy, &Default::default()).unwrap();
        assert!(c.objects.iter().filter(|o| o.visible).count() == 2 && !c.get(copy).unwrap().visible);
        let one = c.named("Scène · 2").unwrap().id;
        assert!(split(&mut c, one, &Default::default()).is_err());
    }

    #[test]
    fn made_again_on_the_other_side() {
        let mut c = Case::default();
        // A shape without any symmetry, turned and away from the plane.
        let a = block(&mut c, "Pièce", DVec3::ZERO, DVec3::new(20.0, 10.0, 6.0));
        let b = block(&mut c, "Coin", DVec3::new(9.0, 4.0, 5.0), DVec3::new(4.0, 3.0, 8.0));
        combine(&mut c, a, &[b], Blend::Union, &Default::default()).unwrap();
        c.get_mut(a).unwrap().pose = DAffine3::from_translation(DVec3::new(30.0, 5.0, -8.0)) * DAffine3::from_rotation_z(0.3) * DAffine3::from_rotation_x(0.5);
        let before = c.get(a).unwrap().placed();
        let plane = through([DVec3::new(2.0, 0.0, 0.0), DVec3::new(4.0, 30.0, 0.0), DVec3::new(2.0, 0.0, 30.0)]).unwrap();
        let (m, _) = mirror(&mut c, a, plane).unwrap();
        let (o, now) = (c.get(m).unwrap(), c.get(m).unwrap().placed());
        // A plain movement, the same volume, faces outwards, and each point opposite the one it comes from.
        assert!((o.pose.matrix3.determinant() - 1.0).abs() < 1e-9 && (now.volume() / before.volume() - 1.0).abs() < 1e-6 && whole(&c, m));
        for (p, q) in before.verts.iter().zip(&now.verts) {
            let (p, q) = (p.as_dvec3(), q.as_dvec3());
            assert!((p - 2.0 * (p - plane.0).dot(plane.1) * plane.1).distance(q) < 1e-4);
        }
        assert!(c.get(a).unwrap().placed().verts == before.verts && c.get(a).unwrap().visible);
        // Twice: back where it was.
        let (n, _) = mirror(&mut c, m, plane).unwrap();
        assert!(c.get(n).unwrap().placed().verts.iter().zip(&before.verts).all(|(p, q)| p.distance(*q) < 1e-3));
        // A simple shape keeps its sizes.
        let f = add_form(&mut c, Shaped::Cylinder, DVec3::X * 20.0, DVec3::new(1.0, 1.0, 0.0));
        let (g, _) = mirror(&mut c, f, plane).unwrap();
        assert!(form(&c, g).is_some() && resize(&mut c, g, 1, 30.0).is_ok());
        assert!(through([DVec3::ZERO, DVec3::X * 10.0, DVec3::X * 20.0]).is_err() && median(&c).is_none());
    }

    #[test]
    fn sizes_are_typed_until_the_shape_is_changed() {
        let mut c = Case::default();
        let id = add_form(&mut c, Shaped::Cylinder, DVec3::ZERO, DVec3::Y);
        resize(&mut c, id, 0, 8.0).unwrap();
        assert!((volume(&c, id) / (16.0 * std::f64::consts::PI * 20.0) - 1.0).abs() < 0.002);
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        assert_eq!(form(&r, id).unwrap().size.x, 8.0);
        // Its edges rounded: a little less of it, the same sizes; none: exactly as before.
        let (m, v) = (c.get(id).unwrap().mesh.clone(), volume(&c, id));
        soften(&mut c, id, 1.5).unwrap();
        assert!(whole(&c, id) && volume(&c, id) < v - 5.0 && volume(&c, id) > v * 0.95 && c.get(id).unwrap().mesh.max == m.max && form(&c, id).unwrap().edge == 1.5);
        soften(&mut c, id, 0.0).unwrap();
        assert!(c.get(id).unwrap().mesh.verts == m.verts);
        let m = parts::base(c.get(id).unwrap()).clone();
        parts::set_base(&mut c, id, topology::halve(&m, 0.0, 1, |_, _| true)).unwrap();
        assert!(form(&c, id).is_none() && resize(&mut c, id, 0, 3.0).is_err());
        // Gone with its object.
        c.remove(id);
        assert!(c.studio.forms.is_empty());
    }
}
