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
        /// Its surface as it was made.
        pub print: Id = 0,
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
/// The object a shell goes around, even once the shell was changed by hand.
pub fn source(case: &Case, id: Id) -> Option<&Wrap> { case.studio.wraps.iter().find(|w| w.object == id && case.get(w.of).is_some()) }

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

/// The triangles of the shell that lie on nothing measured.
pub fn invented(shell: &Mesh, of: &Mesh, w: &Wrap) -> Vec<bool> { wrap::invented(shell, of, w.gap + w.thickness + WRAP_INVENTED) }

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
        // Kept in the file; gone with its object.
        let r = crate::file::from_bytes(&crate::file::to_bytes(&c, &Default::default()).unwrap()).unwrap();
        assert!(get(&r, cap).is_some());
        c.remove(cap);
        assert!(c.studio.wraps.is_empty());
    }
}
