//! The mandible of the plan, wherever it comes from (the AI, a file), redrawn from the CBCT: it says which bone is
//! mandible, the gray values say where its surface is. Near the teeth it stays as it was. The calculation is the add-on's
//! (`mandible_hu.py`, separate program); here is what goes in, and what is done with the result.
use crate::case::{Case, Id, Object, Role, Shape};
use crate::params::*;
use crate::record;
use crate::seg::{self, MANDIBLE, MAXILLA, Piece, Seg};
use kernel::glam::{DAffine3, DVec3};
use kernel::iso::{self, Map};
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress};

record! {
    pub struct Fit {
        pub object: Id = 0,
        /// Before; and as it was made, to know whether it was changed since.
        pub before: Shape = Shape::default(),
        pub made: Shape = Shape::default(),
        /// Bones that gave a piece back, as they were.
        pub others: Vec<(Id, Shape)> = vec![],
        pub hu: f64 = 0.0,
        pub said: String = String::new(),
        /// Guides made on the bone as it was before.
        pub guides: Vec<Id> = vec![],
    }
}
impl Fit { pub fn shapes(&self) -> impl Iterator<Item = &Shape> { [&self.before, &self.made].into_iter().chain(self.others.iter().map(|o| &o.1)) } }

/// The one still in place: neither sculpted nor replaced since.
pub fn current(case: &Case) -> Option<&Fit> { case.fit.as_ref().filter(|f| case.get(f.object).is_some_and(|o| o.mesh == f.made)) }
pub fn bone(case: &Case) -> Option<&Object> { crate::ortho::bone(case, false) }
pub fn forget(case: &mut Case, id: Id) {
    if case.fit.as_ref().is_some_and(|f| f.object == id) { case.fit = None; }
    if let Some(f) = &mut case.fit { f.guides.retain(|g| *g != id); f.others.retain(|o| o.0 != id); }
}

/// What the program is given: the plan's bones drawn on the CBCT's grid, around the mandible only.
pub struct Given { pub maps: Vec<u8>, pub gray: Vec<u8> }
/// The surface it starts from. Computed again with another threshold: the one from before the first time.
pub fn start(case: &Case) -> Option<(Id, Shape)> { let o = bone(case)?; Some((o.id, current(case).filter(|f| f.object == o.id).map_or(o.mesh.clone(), |f| f.before.clone()))) }

fn is_mandible(name: &str) -> bool { let n = name.to_lowercase(); n.contains("mandib") || n.contains("lower_skull") }

pub fn problem(case: &Case) -> Option<&'static str> {
    if case.scan.is_none() { return Some("Importez d'abord le CBCT de ce patient"); }
    if bone(case).is_none() { return Some("Importez d'abord la mandibule (un os dont le nom contient « mandib »)"); }
    None
}
/// Lower teeth apart from the bone: without them, nothing protects the crowns.
pub fn has_teeth(case: &Case) -> bool { case.of_role(Role::Teeth).any(|o| !o.mesh.is_empty()) }

pub fn given(case: &Case) -> Result<Given, String> {
    let (seg, low, size) = drawn(case)?;
    let scan = case.scan.as_ref().unwrap();
    Ok(Given { maps: seg::write(&seg)?, gray: kernel::volume::write_nrrd(scan, low, size) })
}

/// Every bone where the CBCT shows it: a movement of the plan does not count.
fn drawn(case: &Case) -> Result<(Seg, [usize; 3], [usize; 3]), String> {
    if let Some(e) = problem(case) { return Err(e.into()); }
    let (scan, (id, mandible)) = (case.scan.as_ref().unwrap(), start(case).unwrap());
    let (dirs, origin) = (scan.dirs.as_dmat3(), scan.origin.as_dvec3());
    let back = dirs.inverse();
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for v in &mandible.verts { let p = back * (v.as_dvec3() - origin); (lo, hi) = (lo.min(p), hi.max(p)); }
    let end = DVec3::from(scan.size.map(|n| n as f64 - 1.0));
    // A few voxels: a surface may end on the border of the image.
    if lo.min_element() < -3.0 || (hi - end).max_element() > 3.0 { return Err("La mandibule dépasse du CBCT : est-ce le bon CBCT ?".into()); }
    let (mut low, mut size) = ([0; 3], [0; 3]);
    for a in 0..3 {
        let m = VOL_FUSION_MARGIN / dirs.col(a).length();
        low[a] = (lo[a] - m).floor().max(0.0) as usize;
        size[a] = ((hi[a] + m).ceil() as usize + 1).min(scan.size[a]) - low[a];
    }
    let corner = origin + dirs * DVec3::from(low.map(|x| x as f64));
    // Copies and pieces of the mandible itself are not another bone.
    // Bones one at a time: where two overlap, crossings would cancel out.
    let mut skull = vec![0u8; size.iter().product()];
    for o in case.of_role(Role::Bone).filter(|o| o.id != id && o.of.is_none() && !is_mandible(&o.name)) {
        let mesh = current(case).and_then(|f| f.others.iter().find(|x| x.0 == o.id)).map_or(&o.mesh, |x| &x.1);
        add(&mut skull, size, &Map::within(mesh, size, dirs, corner));
    }
    let (mut teeth, mut nerve) = (vec![0u8; skull.len()], vec![0u8; skull.len()]);
    for (to, role) in [(&mut teeth, Role::Teeth), (&mut nerve, Role::Nerve)] { for o in case.of_role(role) { add(to, size, &Map::within(&o.mesh, size, dirs, corner)); } }
    let maps = vec![Map::of(size, |c| skull[c]), Map::within(&mandible, size, dirs, corner), Map::empty(), Map::of(size, |c| teeth[c]), Map::of(size, |c| nerve[c])];
    Ok((Seg::of_maps(maps, size, dirs, corner), low, size))
}
fn add(to: &mut [u8], size: [usize; 3], m: &Map) {
    for k in 0..m.size[2] { for j in 0..m.size[1] { for i in 0..m.size[0] {
        let c = m.low[0] + i + size[0] * (m.low[1] + j + size[1] * (m.low[2] + k));
        to[c] = to[c].max(m.data[i + m.size[0] * (j + m.size[1] * k)]);
    } } }
}

/// The program's result takes the place of the bone. What was cut from it is cut again, with its movements.
pub fn take(case: &mut Case, sent: (Id, Shape), new: &Seg, hu: f64, p: &Progress) -> Result<String, String> {
    if start(case).as_ref() != Some(&sent) { return Err("La mandibule a changé pendant le calcul : relancez-le".into()); }
    let (id, before) = sent;
    p.say("Surface de la mandibule");
    let (mesh, _) = new.surface(MANDIBLE, &Piece { smooth: VOL_SMOOTH_BONE as f64, ..Default::default() });
    if mesh.is_empty() { return Err("Rien au-dessus de ce seuil : baissez-le".into()); }
    let (mean, p95) = moved(&before, &mesh);
    p.check()?;
    let mut others = current(case).map_or(vec![], |f| f.others.clone());
    for (i, m) in others.drain(..) { if let Some(o) = case.get_mut(i) { o.mesh = m; } }
    let mut said = format!("Bord de l'os déplacé de {mean:.2} mm en moyenne, 95 % sous {p95:.1} mm");
    if let Some(piece) = taken(case, new)? {
        p.say("Morceau repris au crâne");
        let mut given = 0.0;
        let tool = solid::solid(&piece, &DAffine3::IDENTITY)?;
        for o in case.objects.iter_mut().filter(|o| o.role == Role::Bone && o.id != id && o.of.is_none() && !is_mandible(&o.name)) {
            if o.mesh.max.cmplt(piece.min).any() || o.mesh.min.cmpgt(piece.max).any() { continue; }
            let cut = solid::solid(&o.mesh, &DAffine3::IDENTITY)?.apply(Op::Difference, &tool)?.finish()?;
            given += o.mesh.volume() - cut.volume;
            others.push((o.id, std::mem::replace(&mut o.mesh, cut.mesh.into())));
            o.zones = Default::default();
        }
        if !others.is_empty() { said += &format!(" ; {:.1} cm³ repris au crâne", given / 1000.0); }
    }
    let guides = case.of_role(Role::Guide).map(|o| o.id).collect();
    let made = Shape::from(mesh);
    replace(case, id, made.clone(), p)?;
    case.fit = Some(Fit { object: id, before, made, others, hu, said: said.clone(), guides });
    Ok(format!("Mandibule ajustée au CBCT. {said}"))
}

/// The bone from before the first adjustment.
pub fn back(case: &mut Case, p: &Progress) -> Result<String, String> {
    let f = current(case).ok_or("La mandibule a été modifiée depuis : utilisez Annuler")?.clone();
    for (i, m) in f.others { if let Some(o) = case.get_mut(i) { (o.mesh, o.zones) = (m, Default::default()); } }
    replace(case, f.object, f.before, p)?;
    case.fit = None;
    Ok("Mandibule d'avant l'ajustement".into())
}

fn replace(case: &mut Case, id: Id, mesh: Shape, p: &Progress) -> Result<(), String> {
    let chin = crate::genio::segment(case).is_some() && !crate::genio::stale(case) && case.genio.source == Some(id);
    let split = !crate::ortho::pieces(case, id).is_empty();
    let seen = case.get(id).is_some_and(|o| o.visible);
    let o = case.get_mut(id).ok_or("Mandibule introuvable")?;
    (o.mesh, o.zones, o.part) = (mesh, Default::default(), None);
    let again = |e: String| format!("La mandibule ajustée ne se recoupe pas ({e}). Rien n'a changé");
    if split { crate::ortho::separate(case, false, p).map_err(again)?; }
    if chin { let shown = case.genio.visible; crate::genio::apply(case, p).map_err(again)?; case.genio.visible = shown; }
    if let Some(o) = case.get_mut(id) { o.visible = seen; }
    Ok(())
}

/// How far the outside of the bone went: mean and 95th percentile (mm), from the former surface to the new one. The walls
/// of the marrow, which face each other, do not count: they are filled.
fn moved(before: &Mesh, now: &Mesh) -> (f64, f64) {
    use rayon::prelude::*;
    let normals = before.normals();
    let mut d: Vec<f64> = (0..before.verts.len()).into_par_iter().step_by((before.verts.len() / 40_000).max(1)).filter_map(|i| {
        let (v, n) = (before.verts[i], normals[i]);
        before.hit(v + n * 0.05, n).is_none().then(|| now.nearest(v).distance as f64)
    }).collect();
    if d.is_empty() { return (0.0, 0.0); }
    d.sort_by(f64::total_cmp);
    (d.iter().sum::<f64>() / d.len() as f64, d[d.len() * 95 / 100])
}

/// Bone the skull had and must give back, if there is enough of it.
fn taken(case: &Case, new: &Seg) -> Result<Option<Mesh>, String> {
    let (was, ..) = drawn(case)?;
    let (Some((a, size, dirs, origin)), Some((b, other, ..))) = (was.map(MAXILLA), new.map(MAXILLA)) else { return Ok(None) };
    if size != other { return Err("La mandibule calculée n'a pas la même grille".into()); }
    let gone = Map::of(size, |c| { let p = [c % size[0], c / size[0] % size[1], c / size[0] / size[1]]; if a.get(p) > 127 && b.get(p) <= 127 { 255 } else { 0 } });
    if gone.data.is_empty() { return Ok(None); }
    if iso::cleaned(&gone.surface(127.5, dirs, origin), VOL_FUSION_TAKEN * 1000.0, true).1.is_empty() { return Ok(None); }
    // Wider than the bone, but never into what the skull keeps: no peel is left around the cut.
    let wide = Map::of(size, |c| {
        let p = [c % size[0], c / size[0] % size[1], c / size[0] / size[1]];
        let near = || (0..125).any(|n| { let q: [usize; 3] = std::array::from_fn(|a| (p[a] + [n % 5, n / 5 % 5, n / 25][a]).wrapping_sub(2)); gone.get(q) > 0 });
        if b.get(p) <= 127 && near() { 255 } else { 0 }
    });
    let m = iso::cleaned(&wide.surface(127.5, dirs, origin), VOL_FUSION_TAKEN * 1000.0, true).0;
    Ok(Some(kernel::topology::smooth(&m, VOL_SMOOTH_FACTOR as f32 / 2.0, VOL_SMOOTH_LABELS, |_| 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::case::{Editor, Scan};
    use kernel::glam::{Mat3, Vec3};
    use kernel::shapes::{slab, sphere};
    use kernel::volume::Volume;
    use std::sync::Arc;

    fn block(low: [f64; 3], high: [f64; 3]) -> Mesh {
        let (a, b) = (DVec3::from(low), DVec3::from(high));
        slab((a + b) / 2.0, [DVec3::X, DVec3::Y, DVec3::Z], b - a)
    }
    /// A mandible under a skull that holds the top of its ramus, one tooth, a canal, on an empty image.
    fn jaw() -> Case {
        let mut c = Case::default();
        let n = [160, 90, 170];
        c.scan = Some(Scan(Arc::new(Volume::new(vec![0; n.iter().product()], n, Mat3::from_diagonal(Vec3::splat(0.5)), Vec3::new(-10.0, 4.0, 2.0)))));
        c.add("Mandibule", Role::Bone, block([8.1, 10.1, 10.1], [50.1, 20.1, 32.1]));
        c.add("Maxillaire", Role::Bone, block([40.1, 10.1, 32.1], [50.1, 20.1, 66.1]));
        c.add("Dents du bas", Role::Teeth, block([14.1, 13.1, 26.1], [19.1, 18.1, 40.1]));
        c.add("Canal mandibulaire", Role::Nerve, block([12.1, 14.1, 12.1], [48.1, 16.1, 14.1]));
        c
    }
    /// What the program would answer: a ramus given back, the mandible 1 mm thicker below.
    fn answer(c: &Case) -> Seg {
        let (was, _, size) = drawn(c).unwrap();
        let (_, _, dirs, origin) = was.map(0).unwrap();
        let on = |m: Mesh| Map::within(&m, size, dirs, origin);
        let bone = Mesh::joined([&block([8.1, 10.1, 9.1], [50.1, 20.1, 50.1])]);
        Seg::of_maps(vec![on(block([40.1, 10.1, 50.1], [50.1, 20.1, 66.1])), on(bone), Map::empty(), Map::empty(), Map::empty()], size, dirs, origin)
    }

    #[test]
    fn drawn_on_the_grid_and_found_again() {
        let (dirs, origin) = (kernel::glam::DMat3::from_diagonal(DVec3::new(0.3, 0.3, 0.4)), DVec3::new(-15.0, -15.0, -15.0));
        let ball = sphere(Vec3::ZERO, 9.0, 40);
        // A hole: the rows of the other two axes decide.
        let open = Mesh::new(ball.verts.clone(), ball.tris.iter().enumerate().filter(|(i, _)| !(100..108).contains(i)).map(|x| *x.1).collect());
        for (m, limit) in [(&ball, 0.06), (&open, 0.25)] {
            let again = Map::within(m, [100, 100, 75], dirs, origin).surface(127.5, dirs, origin);
            assert!(kernel::repair::is_closed(&again.tris));
            let far = again.verts.iter().map(|v| (v.length() - 9.0).abs()).fold(0.0, f32::max);
            assert!(far < limit, "{far}");
        }
    }

    #[test]
    fn what_the_program_is_given() {
        let c = jaw();
        let g = given(&c).unwrap();
        let (maps, gray) = (seg::read(&g.maps).unwrap(), kernel::volume::read_nrrd(&g.gray).unwrap());
        let (m, size, dirs, origin) = maps.map(MANDIBLE).unwrap();
        assert_eq!((gray.size, gray.dirs.as_dmat3()), (size, dirs));
        assert!((gray.origin.as_dvec3() - origin).length() < 1e-5);
        // On the voxels of the image, and 25 mm around where it has them.
        let shift = (origin - DVec3::new(-10.0, 4.0, 2.0)) / 0.5;
        assert!((shift - shift.round()).length() < 1e-5);
        assert!((m.surface(127.5, dirs, origin).volume() / 9240.0 - 1.0).abs() < 0.01);
        let on = |k: usize, p: [f64; 3]| { let q = dirs.inverse() * (DVec3::from(p) - origin); maps.map(k).unwrap().0.get(q.round().to_array().map(|x| x as usize)) };
        assert_eq!((on(0, [45.0, 15.0, 50.0]), on(1, [45.0, 15.0, 50.0]), on(3, [16.0, 15.0, 35.0]), on(4, [30.0, 15.0, 13.1])), (255, 0, 255, 255));
    }

    #[test]
    fn adjusted_taken_back_and_saved() {
        let p = Progress::default();
        let mut e = Editor::new(jaw());
        let (sent, new) = (start(&e.case).unwrap(), answer(&e.case));
        let skull = e.case.named("Maxillaire").unwrap().mesh.clone();
        let said = e.edit("Ajuster", |c| take(c, sent.clone(), &new, 370.0, &p)).unwrap();
        assert!(said.contains("repris au crâne"), "{said}");
        let volume = |c: &Case, n: &str| c.named(n).unwrap().mesh.volume();
        assert!((volume(&e.case, "Mandibule") / (42.0 * 10.0 * 41.0) - 1.0).abs() < 0.02);
        // 18 mm of ramus left the skull.
        assert!((volume(&e.case, "Maxillaire") / 1600.0 - 1.0).abs() < 0.03, "{}", volume(&e.case, "Maxillaire"));
        // Another threshold starts from the first one, skull included.
        assert_eq!(start(&e.case), Some(sent.clone()));
        assert_eq!(given(&e.case).unwrap().maps, given(&jaw_of(&e, &sent.1, &skull)).unwrap().maps);
        let opened = crate::file::from_bytes(&crate::file::to_bytes(&e.case, &p).unwrap()).unwrap();
        assert_eq!(current(&opened).unwrap().before.tris, sent.1.tris);
        e.edit("Avant", |c| back(c, &p)).unwrap();
        assert!(e.case.named("Mandibule").unwrap().mesh == sent.1 && e.case.named("Maxillaire").unwrap().mesh == skull && e.case.fit.is_none());
        e.undo();
        assert!(current(&e.case).is_some());
        // Sculpted since: it is the surgeon's own, never thrown away.
        e.edit("Sculpter", |c| { c.objects[0].mesh = block([8.0, 10.0, 10.0], [50.0, 20.0, 40.0]).into(); Ok(()) }).unwrap();
        assert!(current(&e.case).is_none() && back(&mut e.case.clone(), &p).is_err() && start(&e.case).unwrap().1 != sent.1);
        assert!(take(&mut e.case.clone(), sent, &new, 370.0, &p).unwrap_err().contains("a changé"));
    }
    fn jaw_of(e: &Editor, mandible: &Shape, skull: &Shape) -> Case {
        let mut c = e.case.clone();
        c.fit = None;
        for (n, m) in [("Mandibule", mandible), ("Maxillaire", skull)] { let id = c.named(n).unwrap().id; c.get_mut(id).unwrap().mesh = m.clone(); }
        c
    }

    #[test]
    fn a_cut_already_made_is_made_again_with_its_movement() {
        let p = Progress::default();
        let mut c = jaw();
        for (k, q) in [("PO_R", [-60.0, 100.0, 60.0]), ("PO_L", [60.0, 100.0, 60.0]), ("OR_R", [-30.0, 0.0, 60.0]), ("OR_L", [30.0, 0.0, 60.0]), ("N", [0.0, 0.0, 90.0]), ("BA", [0.0, 100.0, 55.0]),
            ("MF_R", [15.0, 10.0, 25.0]), ("MF_L", [40.0, 10.0, 25.0]), ("POG", [28.0, 10.0, 15.0]), ("ME", [28.0, 12.0, 10.0])] { crate::landmarks::place(&mut c, k, q.into(), None).unwrap(); }
        crate::frame::build(&mut c).unwrap();
        crate::genio::plan(&mut c).unwrap();
        c.genio.source = c.named("Mandibule").map(|o| o.id);
        crate::genio::apply(&mut c, &p).unwrap();
        let id = crate::genio::segment(&c).unwrap().id;
        c.get_mut(id).unwrap().movement.as_mut().unwrap().shift = [0.0, 4.0, 0.0];
        crate::movement::apply(&mut c, id);
        let (pose, volume) = (c.get(id).unwrap().pose, c.get(id).unwrap().mesh.volume());
        let (sent, new) = (start(&c).unwrap(), answer(&c));
        take(&mut c, sent, &new, 370.0, &p).unwrap();
        let s = c.get(id).unwrap();
        assert!(!crate::genio::stale(&c) && s.pose == pose && s.mesh.volume() > volume + 100.0, "{} {volume}", s.mesh.volume());
        back(&mut c, &p).unwrap();
        assert!((c.get(id).unwrap().mesh.volume() - volume).abs() < 0.01 && !crate::genio::stale(&c));
    }

    #[test]
    fn another_image_is_refused() {
        let mut c = jaw();
        assert!(problem(&c).is_none());
        c.objects[0].mesh = block([200.0, 10.0, 10.0], [240.0, 20.0, 30.0]).into();
        assert!(given(&c).err().unwrap().contains("bon CBCT"));
        c.scan = None;
        assert!(given(&c).err().unwrap().contains("CBCT"));
    }
}
