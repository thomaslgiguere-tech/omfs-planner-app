//! A strap: a band or a round tube that follows the surface of a part through a few points. An object of its own, made
//! again each time a point or a size changes; it starts a little inside the part, so that the two unite.
use crate::case::{Case, Id, Role};
use crate::outline::{self, NEAR};
use crate::params::*;
use crate::{parts, record};
use kernel::Mesh;
use kernel::band::{self, Place};
use kernel::glam::{DVec3, Vec3};

record! {
    pub struct Strap {
        pub object: Id = 0,
        /// The part it lies on, and its points there, in that part's own coordinates.
        pub on: Id = 0, pub points: Vec<DVec3> = vec![], pub closed: bool = false,
        pub round: bool = false,
        /// mm; round: the width is its diameter.
        pub width: f64 = STRAP_WIDTH, pub thickness: f64 = STRAP_THICKNESS, pub edge: f64 = STRAP_EDGE,
        /// Its surface as it was made: changed by something else since, its points no longer move it.
        pub print: Id = 0,
        /// Coarse, while a point or a size is under the mouse.
        pub rough: bool = false,
    }
}
/// mm between two samples of its surface, by the finest thing to show; coarser when it is long.
const CELLS: (f64, f64) = (0.25, 0.6);
/// Points of the grid along the strap: more would be slower than it is finer.
const MOST: f64 = 1.5e6;
/// mm, two points nearer than this are the same
const SAME: f64 = 1.0;

fn mark(m: &Mesh) -> Id { m.print() as Id }

/// Its recipe, as long as nothing else changed its shape.
pub fn get(case: &Case, id: Id) -> Option<&Strap> {
    let s = case.studio.straps.iter().find(|s| s.object == id)?;
    (case.get(s.on).is_some() && mark(parts::base(case.get(id)?)) == s.print).then_some(s)
}

/// The line it follows, in the part's coordinates.
fn line(m: &Mesh, s: &Strap) -> Vec<Place> {
    let (l, _, on) = outline::trace(m, &s.points, s.closed, true);
    use rayon::prelude::*;
    let up: Vec<Vec3> = l.par_iter().zip(&on).map(|(p, on)| if *on { outline::out(m, p.0) } else { p.1 }).collect();
    // Every bump would shake it: averaged over 3 mm on each side. The way from the surface to the air is gradual too.
    let (n, w) = (l.len() as i64, 8i64);
    let around = |k: usize| (k as i64 - w..=k as i64 + w).filter_map(move |i| if s.closed { Some(i.rem_euclid(n) as usize) } else { (0..n).contains(&i).then_some(i as usize) });
    (0..l.len()).map(|k| {
        let (mut u, mut o, mut c) = (Vec3::ZERO, 0.0, 0.0);
        for i in around(k) { u += up[i]; o += on[i] as u8 as f32; c += 1.0; }
        let there = around(k).filter(|i| on[*i]).count() as f32;
        Place { at: l[k].0, up: u.normalize_or(up[k]), on: if there == c { 1.0 } else if on[k] { o / c } else { 0.0 } }
    }).collect()
}
/// `quick`: under the mouse, twice as coarse.
fn drawn(m: &Mesh, s: &Strap, quick: bool) -> Result<Mesh, String> {
    let l = line(m, s);
    let long: f64 = l.windows(2).map(|w| w[0].at.distance(w[1].at) as f64).sum();
    let (w, t) = (s.width.max(0.5), if s.round { s.width.max(0.5) } else { s.thickness.max(0.3) });
    let fine = (w.min(t) / 8.0).clamp(CELLS.0, CELLS.1).max((long * w * (t + 1.0) / MOST).cbrt());
    let cell = if quick { (fine * 2.0).max((long * w * (t + 1.0) / (MOST / 24.0)).cbrt()) } else { fine };
    // Never through more than half of what it is made of.
    let sink = STRAP_SINK.min(t / 3.0);
    band::laid(m, &l, s.closed, &band::Shape { round: s.round, width: w as f32, thickness: t as f32, edge: s.edge as f32, sink: sink as f32 }, cell as f32)
}

/// Where a new point goes: between two others when the click is on the line, else at the end.
fn place(m: &Mesh, s: &Strap, at: DVec3) -> usize {
    let n = s.points.len();
    if n < 2 { return n; }
    let (l, after, _) = outline::trace(m, &s.points, s.closed, true);
    let near = l.iter().zip(&after).map(|(q, k)| (q.0.as_dvec3().distance(at), *k)).min_by(|a, b| a.0.total_cmp(&b.0));
    near.filter(|x| x.0 < NEAR.max(s.width / 4.0) && at.distance(s.points[n - 1]) > s.width / 2.0).map_or(n, |x| x.1 + 1)
}

/// The strap with one more point; none when there is already one there. `at`: a point of the patient.
fn with(case: &Case, s: &Strap, at: DVec3) -> Option<Strap> {
    let o = case.get(s.on)?;
    let at = o.pose.inverse().transform_point3(at);
    if s.points.iter().any(|p| p.distance(at) < SAME) { return None; }
    let mut s = s.clone();
    s.points.insert(place(&o.mesh, &s, at), at);
    Some(s)
}
/// Its shape with the point under the mouse, in the part's coordinates.
pub fn preview(case: &Case, s: &Strap, at: Option<DVec3>) -> Option<Mesh> {
    let s = match at { Some(at) => with(case, s, at)?, None => s.clone() };
    drawn(&case.get(s.on)?.mesh, &s, true).ok()
}

/// Made again from its recipe: a new object the first time.
fn make(case: &mut Case, mut s: Strap) -> Result<Id, String> {
    let o = case.get(s.on).ok_or("La pièce qui porte la sangle n'est plus là")?;
    let (mesh, pose, name) = (drawn(&o.mesh, &s, s.rough)?, o.pose, format!("Sangle sur {}", o.name));
    s.print = mark(&mesh);
    if s.object == 0 {
        let o = case.add(&name, Role::Other, mesh);
        (o.pose, o.color) = (pose, STRAP_COLOR);
        s.object = o.id;
    } else {
        case.get_mut(s.object).ok_or("Sangle introuvable")?.pose = pose;
        parts::set_base(case, s.object, mesh)?;
    }
    let id = s.object;
    // The next one starts with the same sizes.
    case.studio.strap = Strap { object: 0, on: 0, points: vec![], closed: false, print: 0, rough: false, ..s.clone() };
    match case.studio.straps.iter_mut().find(|x| x.object == id) { Some(x) => *x = s, None => case.studio.straps.push(s) }
    Ok(id)
}

/// A strap about to exist, from its first point (of the patient) and the sizes of the last one.
pub fn begun(case: &Case, on: Id, first: DVec3) -> Option<Strap> { Some(Strap { on, points: vec![case.get(on)?.pose.inverse().transform_point3(first)], ..case.studio.strap.clone() }) }
/// A strap through these points of the patient.
pub fn along(case: &mut Case, on: Id, points: &[DVec3], closed: bool) -> Result<Id, String> {
    let inv = case.get(on).ok_or("Choisissez la pièce")?.pose.inverse();
    if points.len() < if closed { 3 } else { 2 } { return Err(format!("Il faut au moins {} points", if closed { 3 } else { 2 })); }
    if points.windows(2).any(|w| w[0].distance(w[1]) < SAME) { return Err("Il y a déjà un point ici".into()); }
    make(case, Strap { on, points: points.iter().map(|p| inv.transform_point3(*p)).collect(), closed, ..case.studio.strap.clone() })
}
pub fn add(case: &mut Case, id: Id, at: DVec3) -> Result<(), String> {
    let s = get(case, id).ok_or(LOOSE)?;
    let s = with(case, s, at).ok_or("Il y a déjà un point ici")?;
    make(case, s).map(|_| ())
}

const LOOSE: &str = "Cette sangle a été modifiée autrement : ses points ne la bougent plus";
pub fn change(case: &mut Case, id: Id, f: impl FnOnce(&mut Strap)) -> Result<(), String> {
    let mut s = get(case, id).cloned().ok_or(LOOSE)?;
    let before = s.clone();
    f(&mut s);
    if s == before { return Ok(()); }
    if s.closed && s.points.len() < 3 { return Err("Il faut au moins 3 points pour fermer la sangle".into()); }
    make(case, s).map(|_| ())
}
/// The last gesture goes. With only one point left the strap goes too, and that point is given back.
pub fn unclick(case: &mut Case, id: Id) -> Result<Option<(Id, DVec3)>, String> {
    let s = get(case, id).ok_or(LOOSE)?;
    if s.closed { return change(case, id, |s| s.closed = false).map(|_| None); }
    if s.points.len() > 2 { return change(case, id, |s| { s.points.pop(); }).map(|_| None); }
    let left = (s.on, points(case, s)[0]);
    case.remove(id);
    Ok(Some(left))
}
/// Its points where the patient is.
pub fn points(case: &Case, s: &Strap) -> Vec<DVec3> { case.get(s.on).map_or(vec![], |o| s.points.iter().map(|p| o.pose.transform_point3(*p)).collect()) }
/// The same on top of the strap, where they are seen.
pub fn handles(case: &Case, s: &Strap) -> Vec<DVec3> {
    let high = if s.round { s.width - STRAP_SINK.min(s.width / 3.0) } else { s.thickness };
    case.get(s.on).map_or(vec![], |o| s.points.iter().map(|p| o.pose.transform_point3(*p + outline::out(&o.mesh, p.as_vec3()).as_dvec3() * high)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::{self, Blend};
    use kernel::glam::DAffine3;
    use kernel::shapes;

    /// A ball of 80 mm, moved and turned, with `n` points around its equator.
    fn ball(n: usize) -> (Case, Id, Vec<DVec3>) {
        let mut c = Case::default();
        let o = c.add("Boule", Role::Other, shapes::sphere(Vec3::ZERO, 40.0, 60));
        o.pose = DAffine3::from_translation(DVec3::new(5.0, -7.0, 20.0)) * DAffine3::from_rotation_x(0.4);
        let (id, pose) = (o.id, o.pose);
        (c, id, (0..n).map(|k| { let a = k as f64 / n as f64 * std::f64::consts::TAU; pose.transform_point3(DVec3::new(a.cos(), a.sin(), 0.0) * 40.0) }).collect())
    }
    fn whole(c: &Case, id: Id) -> bool { let k = parts::check(c.get(id).unwrap(), &Default::default()).unwrap(); k.open == 0 && k.pieces == 1 && k.crossings == 0 }

    #[test]
    fn point_after_point_then_closed_and_united() {
        let (mut c, on, p) = ball(5);
        let before = c.get(on).unwrap().mesh.print();
        assert!(preview(&c, &begun(&c, on, p[0]).unwrap(), None).is_none() && preview(&c, &begun(&c, on, p[0]).unwrap(), Some(p[1])).is_some());
        let id = along(&mut c, on, &p[..2], false).unwrap();
        assert!(add(&mut c, id, p[1]).is_err());
        for q in &p[2..] { add(&mut c, id, *q).unwrap(); }
        let open = c.get(id).unwrap().mesh.volume();
        change(&mut c, id, |s| s.closed = true).unwrap();
        let t = std::time::Instant::now();
        change(&mut c, id, |s| s.width = 12.0).unwrap();
        println!("sangle de 250 mm : {} ms, {} triangles", t.elapsed().as_millis(), c.get(id).unwrap().mesh.tris.len());
        let t = std::time::Instant::now();
        preview(&c, get(&c, id).unwrap(), None).unwrap();
        println!("aperçu : {} ms", t.elapsed().as_millis());
        change(&mut c, id, |s| s.width = 10.0).unwrap();
        let o = c.get(id).unwrap();
        assert!(o.mesh.volume() > open * 1.15 && whole(&c, id));
        // On the part everywhere: from half a millimetre inside to its thickness.
        let r: Vec<f32> = o.mesh.verts.iter().map(|v| v.length()).collect();
        assert!(r.iter().all(|r| (39.4..43.1).contains(r)));
        // United at the first try, without anything to fill; the part as it was.
        assert!(c.get(on).unwrap().mesh.print() == before);
        let said = studio::combine(&mut c, on, &[id], Blend::Union, &Default::default()).unwrap();
        assert!(said.contains("un seul morceau") && !said.contains("combl"), "{said}");
    }

    #[test]
    fn corrected_reopened_and_undone() {
        let (mut c, on, p) = ball(8);
        let id = along(&mut c, on, &p[..4], false).unwrap();
        // A click on the line goes between its two neighbours, anywhere else at the end.
        let inv = c.get(on).unwrap().pose.inverse();
        let mid = c.get(on).unwrap().pose.transform_point3((inv.transform_point3(p[1]) + inv.transform_point3(p[2])).normalize() * 40.0);
        add(&mut c, id, mid).unwrap();
        assert!(points(&c, get(&c, id).unwrap())[2].distance(mid) < 1e-9);
        add(&mut c, id, p[5]).unwrap();
        assert!(points(&c, get(&c, id).unwrap())[5].distance(p[5]) < 1e-9);
        for _ in 0..4 { assert!(unclick(&mut c, id).unwrap().is_none()); }
        let (back, first) = unclick(&mut c, id).unwrap().unwrap();
        assert!(back == on && first.distance(p[0]) < 1e-9 && c.get(id).is_none() && c.studio.straps.is_empty());
        let id = along(&mut c, on, &[first, p[3]], false).unwrap();
        // A round one, and its sizes kept for the next.
        change(&mut c, id, |s| (s.round, s.width) = (true, 5.0)).unwrap();
        assert!(whole(&c, id) && c.studio.strap.round && c.studio.strap.points.is_empty());
        // Changed by something else: its points let go of it.
        let m = shapes::sphere(Vec3::ZERO, 3.0, 8);
        parts::set_base(&mut c, id, m).unwrap();
        assert!(get(&c, id).is_none() && change(&mut c, id, |s| s.width = 4.0).is_err());
    }

    #[test]
    fn over_a_missing_piece_of_surface() {
        // The ball without its top: the strap goes over the hole, not down into it.
        let (mut c, on, _) = ball(3);
        let m = c.get(on).unwrap().mesh.0.clone();
        c.get_mut(on).unwrap().mesh = m.part(|t| m.corners(t)[0].z < 35.0).0.into();
        let pose = c.get(on).unwrap().pose;
        let p: Vec<DVec3> = [-0.9f64, -0.55, 0.55, 0.9].iter().map(|a| pose.transform_point3(DVec3::new(a.sin(), 0.0, a.cos()) * 40.0)).collect();
        let id = along(&mut c, on, &p, false).unwrap();
        assert!(whole(&c, id));
        let top = c.get(id).unwrap().mesh.max.z;
        assert!((40.0..46.0).contains(&top), "{top}");
    }
}
