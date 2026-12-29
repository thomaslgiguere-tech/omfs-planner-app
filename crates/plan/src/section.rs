//! Section plane: outlines of the objects on it, their filled cut, and where two of them overlap.
use crate::case::{Case, Id, Object, Role};
use crate::{choices, params, record};
use kernel::glam::{DAffine3, DMat3, DVec3, Vec3};
use kernel::{Mesh, solid};
use std::collections::HashMap;

choices! { pub enum Plane { Axial = "Axiale", Coronal = "Coronale", Sagittal = "Sagittale", Object = "Objet" } }

record! {
    /// How one looks at the case: not part of the plan.
    pub struct Section {
        pub on: bool = false,
        pub plane: Plane = Plane::Axial,
        pub object: Option<Id> = None,
        pub use_frame: bool = true,
        pub offset: f64 = 0.0,
        pub thickness: f64 = params::SECTION_THICKNESS,
        pub slab_only: bool = false,
        pub show_plane: bool = true,
        pub contours: bool = true,
        pub caps: bool = false,
        pub overlap: bool = true,
        pub flip: bool = false,
    }
}

fn frame(case: &Case, s: &Section) -> DAffine3 { case.frame.filter(|_| s.use_frame).unwrap_or(DAffine3::IDENTITY) }

/// Z = normal, X and Y in the plane, translation = a point of it. Offsets: up, anterior, patient's left.
pub fn matrix(case: &Case, s: &Section) -> Option<DAffine3> {
    let base = match s.plane {
        Plane::Object => { let p = case.at(s.object)?.pose; let c = case.at(s.object)?.center(); DAffine3::from_mat3_translation(p.matrix3, c) }
        k => frame(case, s) * DAffine3::from_mat3(match k {
            Plane::Axial => DMat3::IDENTITY,
            Plane::Coronal => DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y),
            _ => DMat3::from_cols(DVec3::Y, DVec3::Z, DVec3::X),
        }),
    };
    Some(DAffine3::from_translation(base.matrix3.z_axis * s.offset) * base)
}

/// Screen right, screen up, towards the viewer: axial from the feet, coronal from the front, sagittal from the right.
pub fn view(case: &Case, s: &Section) -> Option<DMat3> {
    let m = match s.plane {
        Plane::Object => matrix(case, s)?.matrix3,
        k => frame(case, s).matrix3 * match k {
            Plane::Axial => DMat3::from_cols(DVec3::X, DVec3::NEG_Y, DVec3::NEG_Z),
            Plane::Coronal => DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y),
            _ => DMat3::from_cols(DVec3::NEG_Y, DVec3::Z, DVec3::NEG_X),
        },
    };
    Some(if s.flip { m * DMat3::from_rotation_y(std::f64::consts::PI) } else { m })
}

/// Lines and closed loops of one object on the plane, in the plane's own coordinates.
pub struct Outline { pub lines: Vec<[[f64; 2]; 2]>, pub loops: Vec<Vec<[f64; 2]>>, pub open: bool }

pub fn outline(o: &Object, plane: &DAffine3) -> Outline {
    let m = plane.inverse() * o.pose; // object -> plane: the cut is z = 0
    let n = m.matrix3.transpose() * DVec3::Z;
    let lines: Vec<[[f64; 2]; 2]> = o.mesh.section(n.as_vec3(), -m.translation.z as f32).into_iter()
        .map(|l| l.map(|p| { let q = m.transform_point3(p.as_dvec3()); [q.x, q.y] })).filter(|[a, b]| a != b).collect();
    // Chain end to end. Neighbouring triangles give the same point on their shared edge, up to the last digit.
    let key = |p: [f64; 2]| ((p[0] * 2e4).round() as i64, (p[1] * 2e4).round() as i64);
    let mut from: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (i, l) in lines.iter().enumerate() { for e in 0..2 { from.entry(key(l[e])).or_default().push((i, e)); } }
    let mut used = vec![false; lines.len()];
    let (mut loops, mut open) = (vec![], false);
    for i in 0..lines.len() {
        if used[i] || key(lines[i][0]) == key(lines[i][1]) { continue; }
        used[i] = true;
        let (first, mut at, mut path) = (key(lines[i][0]), lines[i][1], vec![lines[i][0]]);
        while key(at) != first {
            path.push(at);
            let next = from.get(&key(at)).and_then(|l| l.iter().find(|(j, e)| !used[*j] && key(lines[*j][1 - e]) != key(at)).copied());
            let Some((j, e)) = next else { path.clear(); open = true; break };
            used[j] = true;
            at = lines[j][1 - e];
        }
        if path.len() > 2 { loops.push(path); }
    }
    Outline { lines, loops, open }
}

pub fn area(loops: &[Vec<[f64; 2]>]) -> f64 {
    loops.iter().map(|l| (0..l.len()).map(|i| { let (a, b) = (l[i], l[(i + 1) % l.len()]); (a[0] * b[1] - a[1] * b[0]) / 2.0 }).sum::<f64>()).sum::<f64>().abs()
}

/// Filled outline, laid on the plane.
pub fn filled(loops: &[Vec<[f64; 2]>], plane: &DAffine3) -> Mesh {
    let clean = solid::outline_even(loops);
    let v: Vec<Vec3> = clean.iter().flatten().map(|p| plane.transform_point3(DVec3::new(p[0], p[1], 0.0)).as_vec3()).collect();
    Mesh::new(v, solid::triangulate(&clean))
}

pub struct Overlap { pub a: String, pub b: String, pub area: f64, pub mesh: Mesh }

pub fn overlaps(all: &[(&Object, Outline)], plane: &DAffine3) -> Vec<Overlap> {
    let mut out = vec![];
    for (i, (a, x)) in all.iter().enumerate() {
        for (b, y) in &all[i + 1..] {
            // A segment and the bone it was cut from always overlap: nothing to learn.
            if x.loops.is_empty() || y.loops.is_empty() || a.of == Some(b.id) || b.of == Some(a.id) { continue; }
            let common = solid::outline_common(&x.loops, &y.loops);
            let s = area(&common);
            if s > 0.01 { out.push(Overlap { a: a.name.clone(), b: b.name.clone(), area: s, mesh: filled(&common, plane) }); }
        }
    }
    out
}

pub fn shown(case: &Case) -> impl Iterator<Item = &Object> { case.objects.iter().filter(|o| o.visible && !o.mesh.is_empty() && o.role != Role::Analysis) }

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::shapes::cylinder;

    #[test]
    fn a_tube_and_its_neighbour() {
        let mut c = Case::default();
        c.add("A", Role::Bone, cylinder(Vec3::ZERO, Vec3::Z, 5.0, 20.0));
        c.add("B", Role::Segment, cylinder(Vec3::ZERO, Vec3::Z, 5.0, 20.0)).pose = DAffine3::from_translation(DVec3::new(9.0, 0.0, 3.0));
        let s = Section { on: true, offset: 1.5, ..Default::default() };
        let m = matrix(&c, &s).unwrap();
        let all: Vec<_> = shown(&c).map(|o| (o, outline(o, &m))).collect();
        assert!(all.iter().all(|x| x.1.loops.len() == 1 && !x.1.open));
        let full = std::f64::consts::PI * 25.0;
        assert!((area(&all[0].1.loops) - full).abs() < 0.5 && (filled(&all[1].1.loops, &m).area() - full).abs() < 0.5);
        let o = overlaps(&all, &m);
        assert!(o.len() == 1 && o[0].area > 1.0 && o[0].area < 6.0, "{}", o[0].area);
        // Coronal: + is anterior.
        let m = matrix(&c, &Section { plane: Plane::Coronal, offset: 4.0, ..s }).unwrap();
        assert!((m.translation - DVec3::new(0.0, -4.0, 0.0)).length() < 1e-12);
    }
}
