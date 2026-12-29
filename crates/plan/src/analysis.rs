//! Common volume of two objects, and distance map from one surface to another. Nothing here changes an object.
use crate::case::{Case, Id, Role};
use crate::params;
use kernel::glam::DVec3;
use kernel::solid::{self, Op};
use kernel::{Mesh, Progress};
use rayon::prelude::*;

pub const INTERSECTION: &str = "Intersection";

/// The common volume as a red object, and its size. Nothing in common: no object.
pub fn intersection(case: &mut Case, a: Id, b: Id, p: &Progress) -> Result<String, String> {
    if a == b { return Err("Choisissez deux objets différents".into()); }
    let (x, y) = (case.need(Some(a), "l'objet A")?, case.need(Some(b), "l'objet B")?);
    p.say("Volume commun");
    let cut = solid::boolean(&x.mesh, &y.mesh, &(x.pose.inverse() * y.pose), Op::Intersection).map_err(|e| format!("{} et {} : {e}", x.name, y.name))?;
    let (name, pose) = (format!("{} ∩ {}", x.name, y.name), x.pose);
    case.remove_made(INTERSECTION);
    if cut.mesh.is_empty() { return Ok("Aucun volume commun".into()); }
    let o = case.put(INTERSECTION, &name, Role::Analysis, cut.mesh);
    (o.pose, o.locked) = (pose, true);
    Ok(format!("Volume commun : {:.1} mm³", cut.volume))
}

/// Signed distance from every vertex of the source to the target (negative: inside it).
pub struct Map { pub distances: Vec<f32>, pub closest: (f32, DVec3, DVec3) }

pub fn distances(case: &Case, source: Id, target: Id) -> Result<Map, String> {
    if source == target { return Err("Choisissez deux objets différents".into()); }
    let (s, t) = (case.need(Some(source), "la source")?, case.need(Some(target), "la cible")?);
    if s.mesh.is_empty() || t.mesh.is_empty() { return Err("Objet vide".into()); }
    let m = t.pose.inverse() * s.pose;
    t.mesh.bvh(); // before the parallel loop
    t.mesh.normals();
    let at = |v: &kernel::glam::Vec3| m.transform_point3(v.as_dvec3()).as_vec3();
    let distances: Vec<f32> = s.mesh.verts.par_iter().map(|v| t.mesh.signed_distance(at(v))).collect();
    let k = (0..distances.len()).min_by(|a, b| distances[*a].total_cmp(&distances[*b])).unwrap();
    let near = t.mesh.nearest(at(&s.mesh.verts[k]));
    Ok(Map { closest: (distances[k], s.world(s.mesh.verts[k]), t.world(near.point)), distances })
}

/// The source in three surfaces: too close, near, clear. A triangle takes the colour of its closest vertex.
pub fn bands(source: &Mesh, d: &[f32], red: f32, yellow: f32) -> [Mesh; 3] {
    let least = |t: u32| source.tris[t as usize].iter().map(|v| d[*v as usize]).fold(f32::MAX, f32::min);
    [source.part(|t| least(t) < red).0, source.part(|t| (red..yellow).contains(&least(t))).0, source.part(|t| least(t) >= yellow).0]
}
pub const BANDS: [[f32; 4]; 3] = [[0.90, 0.10, 0.10, 1.0], [0.95, 0.85, 0.10, 1.0], [0.20, 0.75, 0.25, 1.0]];

pub fn legend(red: f64, yellow: f64) -> [String; 3] { [format!("moins de {red} mm, ou à l'intérieur"), format!("{red} à {yellow} mm"), format!("{yellow} mm et plus")] }
pub const DEFAULTS: (f64, f64) = (params::DIST_RED, params::DIST_YELLOW);

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::{DAffine3, Vec3};
    use kernel::shapes::sphere;

    #[test]
    fn two_balls() {
        let mut c = Case::default();
        let a = c.add("A", Role::Guide, sphere(Vec3::ZERO, 10.0, 40)).id;
        let b = c.add("B", Role::Bone, sphere(Vec3::ZERO, 5.0, 40)).id;
        c.get_mut(b).unwrap().pose = DAffine3::from_translation(DVec3::new(18.0, 0.0, 0.0));
        let m = distances(&c, a, b).unwrap();
        assert!((m.closest.0 - 3.0).abs() < 0.05 && (m.closest.1.x - 10.0).abs() < 0.05 && (m.closest.2.x - 13.0).abs() < 0.05);
        let bands = bands(&c.get(a).unwrap().mesh, &m.distances, 3.5, 6.0);
        assert!(bands.iter().all(|b| !b.is_empty()) && bands.iter().map(|b| b.tris.len()).sum::<usize>() == c.get(a).unwrap().mesh.tris.len());
        assert_eq!(intersection(&mut c, a, b, &Progress::default()).unwrap(), "Aucun volume commun");
        c.get_mut(b).unwrap().pose = DAffine3::IDENTITY;
        let said = intersection(&mut c, a, b, &Progress::default()).unwrap();
        assert!(said.contains("52") && c.made_by(INTERSECTION).is_some(), "{said}"); // 4/3 pi 5^3 = 523.6
    }
}
