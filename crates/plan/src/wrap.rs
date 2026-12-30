//! A smooth shell around an object, open at a limit drawn by hand, that goes on where the object has a hole or stops
//! short. What it lies on nowhere is an invention: always told apart, never to be taken for measured anatomy.
use crate::case::{Case, Id, Role};
use crate::params::*;
use crate::splint::fr;
use crate::{parts, record};
use kernel::glam::DVec3;
use kernel::wrap::{self, Rules};
use kernel::{Mesh, Progress};

record! {
    pub struct Wrap {
        pub object: Id = 0,
        /// The object it goes around, and the limit in that object's own coordinates: the side `normal` points to is covered.
        pub of: Id = 0, pub at: DVec3 = DVec3::ZERO, pub normal: DVec3 = DVec3::Z,
        /// mm, the limit moved towards the covered side (negative: the shell goes further down).
        pub shift: f64 = 0.0,
        pub gap: f64 = WRAP_GAP, pub thickness: f64 = GUIDE_THICKNESS, pub smooth: f64 = WRAP_SMOOTH,
        pub over_cuts: bool = true,
        /// Its surface as it was made; 0 for a copy, which is no longer made again but keeps what it invents.
        pub print: Id = 0,
        /// A copy seen in a mirror.
        pub flipped: bool = false,
    }
}
impl Wrap {
    /// The same limit, the other side covered.
    pub fn turned(&self) -> Wrap { Wrap { normal: -self.normal, shift: -self.shift, ..self.clone() } }
}

/// Its recipe, as long as nothing else changed its shape.
pub fn get(case: &Case, id: Id) -> Option<&Wrap> {
    let w = case.studio.wraps.iter().find(|w| w.object == id)?;
    (case.get(w.of).is_some() && parts::base(case.get(id)?).print() as Id == w.print).then_some(w)
}
/// A copy of a shell invents as much as the shell.
pub fn copied(case: &mut Case, from: Id, to: Id, flipped: bool) {
    let Some(w) = case.studio.wraps.iter().find(|w| w.object == from).cloned() else { return };
    case.studio.wraps.push(Wrap { object: to, print: 0, flipped: w.flipped != flipped, ..w });
}

/// Around `of`, on the side of the plane where `normal` points (of the patient).
pub fn start(case: &Case, of: Id, at: DVec3, normal: DVec3) -> Result<Wrap, String> {
    let inv = case.get(of).ok_or("Choisissez l'objet à envelopper")?.pose.inverse();
    let normal = inv.transform_vector3(normal).try_normalize().ok_or("Limite absente")?;
    Ok(Wrap { object: 0, of, at: inv.transform_point3(at), normal, shift: 0.0, print: 0, ..case.studio.wrap.clone() })
}

/// Made, or made again after a change.
pub fn make(case: &mut Case, mut w: Wrap, p: &Progress) -> Result<String, String> {
    let o = case.get(w.of).ok_or("L'objet enveloppé n'est plus là")?;
    p.say("Enveloppe");
    let limit = Some((w.normal, w.normal.dot(w.at) + w.shift));
    let mesh = wrap::around(&o.mesh, &Rules { limit, gap: w.gap, thickness: w.thickness, smooth: w.smooth, over_cuts: w.over_cuts }, p)?;
    let new = invented(&mesh, &o.mesh, &w);
    let part = (0..mesh.tris.len()).filter(|t| new[*t]).map(|t| mesh.cross(t as u32).length() as f64 / 2.0).sum::<f64>() / mesh.area();
    let (pose, name) = (o.pose, format!("Enveloppe de {}", o.name));
    w.print = mesh.print() as Id;
    if w.object == 0 {
        let o = case.add(&name, Role::Other, mesh);
        (o.pose, o.color) = (pose, WRAP_COLOR);
        w.object = o.id;
    } else {
        case.get_mut(w.object).ok_or("Enveloppe introuvable")?.pose = pose;
        parts::set_base(case, w.object, mesh)?;
    }
    case.guide.target = Some(w.object);
    case.studio.wrap = Wrap { object: 0, of: 0, print: 0, ..w.clone() };
    match case.studio.wraps.iter_mut().find(|x| x.object == w.object) { Some(x) => *x = w, None => case.studio.wraps.push(w) }
    Ok(if part > 0.01 { format!("Enveloppe faite. En violet : {} % de surface inventée, là où l'objet n'a rien de mesuré", fr(part * 100.0, 0)) } else { "Enveloppe faite : elle suit l'objet partout".into() })
}

fn invented(shell: &Mesh, of: &Mesh, w: &Wrap) -> Vec<bool> { wrap::invented(shell, of, w.gap + w.thickness + WRAP_INVENTED) }
/// The part of a shell, as it is now, that lies on nothing measured.
pub fn new_part(case: &Case, w: &Wrap) -> Option<Mesh> {
    let (o, of) = (case.get(w.object)?, &case.get(w.of)?.mesh);
    let turned = w.flipped.then(|| crate::studio::flipped(of));
    let base = parts::base(o);
    let new = invented(base, turned.as_ref().unwrap_or(of), w);
    if parts::steps(o).is_empty() { return Some(base.part(|t| new[t as usize]).0); }
    // What was united to the shell since is not part of it: only its own surface counts.
    base.bvh();
    let m = &o.mesh;
    use rayon::prelude::*;
    let on: Vec<bool> = (0..m.tris.len() as u32).into_par_iter().map(|t| { let c = m.corners(t); base.nearest_where((c[0] + c[1] + c[2]) / 3.0, 0.05, |k| new[k as usize]).is_some() }).collect();
    Some(m.part(|t| on[t as usize]).0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::{DAffine3, Vec3};
    use kernel::shapes;

    #[test]
    fn made_changed_and_turned() {
        let mut c = Case::default();
        // A ball of 120 mm cut flat at the top, moved and turned.
        let m = kernel::solid::solid(&shapes::sphere(Vec3::ZERO, 60.0, 50), &DAffine3::IDENTITY).unwrap().half(DVec3::NEG_Z, -45.0).finish().unwrap().mesh;
        let o = c.add("Tête", Role::Other, m);
        o.pose = DAffine3::from_translation(DVec3::new(10.0, 20.0, -5.0)) * DAffine3::from_rotation_y(0.3);
        let (id, pose, before) = (o.id, o.pose, o.mesh.print());
        let w = start(&c, id, pose.transform_point3(DVec3::ZERO), pose.transform_vector3(DVec3::Z)).unwrap();
        let said = make(&mut c, w, &Default::default()).unwrap();
        assert!(said.contains("violet"), "{said}");
        let cap = c.studio.wraps[0].object;
        let k = parts::check(c.get(cap).unwrap(), &Default::default()).unwrap();
        assert!(k.open == 0 && k.pieces == 1 && k.crossings == 0 && c.get(id).unwrap().mesh.print() == before && c.get(id).unwrap().visible);
        let top = c.get(cap).unwrap().mesh.max.z as f64;
        assert!((top - 60.0 - WRAP_GAP - GUIDE_THICKNESS).abs() < 2.0, "{top}");
        // Thicker, then the other side, where all is measured.
        let w = Wrap { thickness: 5.0, ..get(&c, cap).unwrap().clone() };
        make(&mut c, w, &Default::default()).unwrap();
        assert!(c.get(cap).unwrap().mesh.max.z as f64 > top + 1.8 && c.studio.wraps.len() == 1 && c.studio.wrap.thickness == 5.0);
        let w = get(&c, cap).unwrap().turned();
        let said = make(&mut c, w, &Default::default()).unwrap();
        assert!(said.contains("suit l'objet partout") && c.get(cap).unwrap().mesh.max.z < 0.01, "{said}");
        // Turned back, then copied and mirrored: what is invented stays known, on the copies too.
        let w = get(&c, cap).unwrap().turned();
        make(&mut c, w, &Default::default()).unwrap();
        let area = |c: &Case, id: Id| c.studio.wraps.iter().find(|w| w.object == id).and_then(|w| new_part(c, w)).map_or(0.0, |m| m.area());
        let all = area(&c, cap);
        let far = crate::studio::mirror(&mut c, cap, (DVec3::X * 100.0, DVec3::X)).unwrap().0;
        let copy = crate::guide::copy(&mut c, far).unwrap();
        assert!(all > 1000.0 && (area(&c, far) / all - 1.0).abs() < 0.01 && (area(&c, copy) / all - 1.0).abs() < 0.01 && get(&c, copy).is_none(), "{all} {} {}", area(&c, far), area(&c, copy));
        // A thick rod united to it is not an invented surface.
        let at = c.get(cap).unwrap().pose.transform_point3(DVec3::X * 63.0 + DVec3::Z * 5.0);
        let rod = crate::studio::add_form(&mut c, crate::studio::Shaped::Cylinder, at, DVec3::X);
        crate::studio::combine(&mut c, cap, &[rod], crate::studio::Blend::Union, &Default::default()).unwrap();
        assert!((area(&c, cap) / all - 1.0).abs() < 0.01, "{} {all}", area(&c, cap));
        // Kept in the file; gone with its object.
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        assert!(get(&r, cap).is_some());
        for i in [cap, far, copy] { c.remove(i); }
        assert!(c.studio.wraps.is_empty());
    }
}
