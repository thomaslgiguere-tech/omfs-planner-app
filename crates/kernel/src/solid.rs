//! The only door to the Boolean engine (Manifold). Every operation closes small defects of a copy, checks its result
//! and says why it fails; it never silently does nothing.
use crate::mesh::{Mesh, Tri};
use crate::repair;
use glam::{DAffine3, DVec3};
use manifold3d::{Manifold, OpType};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op { Union, Difference, Intersection }

/// Result of a Boolean, in the coordinates of its first mesh.
pub struct Cut {
    pub mesh: Mesh,
    /// Flat patches added to close the sources, to be shown: they are not measured anatomy.
    pub patches: Mesh,
    pub pieces: usize,
    pub volume: f64,
}

/// The engine failed its own check on this computer: every cut is refused.
static WRONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A mesh ready for Booleans.
#[derive(Clone)]
pub struct Solid { m: Manifold, patches: Vec<[glam::Vec3; 3]> }

pub fn solid(m: &Mesh, pose: &DAffine3) -> Result<Solid, String> {
    if WRONG.load(std::sync::atomic::Ordering::Relaxed) { return Err("le moteur de coupe se trompe sur cet ordinateur : coupe refusée".into()); }
    let (tris, from) = if repair::is_closed(&m.tris) { (None, 0) } else { let r = repair::close(&m.verts, &m.tris)?; (Some(r.tris), r.patches_from) };
    let patches = tris.as_ref().map_or(vec![], |t| t[from..].iter().map(|t| t.map(|i| pose.transform_point3(m.verts[i as usize].as_dvec3()).as_vec3())).collect());
    let tris = tris.as_ref().unwrap_or(&m.tris);
    let flat: Vec<f64> = m.verts.iter().flat_map(|p| pose.transform_point3(p.as_dvec3()).to_array()).collect();
    let mirrored = pose.matrix3.determinant() < 0.0;
    let ids: Vec<u64> = tris.iter().flat_map(|t| if mirrored { [t[0], t[2], t[1]] } else { *t }).map(|i| i as u64).collect();
    let s = Manifold::from_mesh_f64(&flat, 3, &ids).map_err(|e| format!("surface refusée par le moteur de coupe ({e:?})"))?;
    s.status().map_err(|e| format!("surface refusée par le moteur de coupe ({e:?})"))?;
    if s.volume() <= 0.0 { return Err("surface vide ou retournée".into()); }
    Ok(Solid { m: s, patches })
}

/// Pieces of one mesh that overlap each other (tubes simply put together) become one solid.
pub fn united(m: &Mesh) -> Result<Solid, String> {
    let parts = crate::topology::pieces(m);
    if parts.len() < 2 { return solid(m, &DAffine3::IDENTITY); }
    let all: Vec<Solid> = parts.iter().map(|p| solid(p, &DAffine3::IDENTITY)).collect::<Result<_, _>>()?;
    Ok(Solid::union_all(&all))
}

impl Solid {
    pub fn volume(&self) -> f64 { self.m.volume() }
    pub fn is_empty(&self) -> bool { self.m.is_empty() }

    pub fn union_all(all: &[Solid]) -> Solid {
        let m: Vec<Manifold> = all.iter().map(|s| s.m.clone()).collect();
        Solid { m: Manifold::batch_boolean(&m, OpType::Add), patches: all.iter().flat_map(|s| s.patches.clone()).collect() }
    }

    pub fn apply(&self, op: Op, other: &Solid) -> Result<Solid, String> {
        let m = match op { Op::Union => self.m.union(&other.m), Op::Difference => self.m.difference(&other.m), Op::Intersection => self.m.intersection(&other.m) };
        m.status().map_err(|e| format!("échec du moteur de coupe ({e:?})"))?;
        let (a, b, v) = (self.volume(), other.volume(), m.volume());
        let slack = 1e-6 * (a + b) + 1e-6;
        let (low, high) = match op { Op::Union => (a.max(b), a + b), Op::Difference => (a - b, a), Op::Intersection => (0.0, a.min(b)) };
        if v < low - slack || v > high + slack { return Err(format!("volume impossible après la coupe : {v:.1} mm³, attendu entre {:.1} et {:.1}", low.max(0.0), high)); }
        Ok(Solid { m, patches: self.patches.iter().chain(&other.patches).copied().collect() })
    }

    /// Slivers left along the seams of a union melted, the surface moved by no more than `tolerance`: rounded to the
    /// file's precision, they would cross one another.
    pub fn tidy(&self, tolerance: f64) -> Solid { Solid { m: self.m.simplify(tolerance), patches: self.patches.clone() } }

    /// Its separate pieces.
    pub fn pieces(&self) -> Vec<Solid> { self.m.decompose().into_iter().map(|m| Solid { m, patches: vec![] }).collect() }

    /// Everything on the side n points to, of the plane n . p = d.
    pub fn half(&self, n: DVec3, d: f64) -> Solid { Solid { m: self.m.trim_by_plane(n.to_array(), d), patches: self.patches.clone() } }

    pub fn mesh(&self) -> Mesh {
        let (v, n, t) = self.m.to_mesh_f64();
        Mesh::new(v.chunks_exact(n).map(|p| DVec3::new(p[0], p[1], p[2]).as_vec3()).collect(), t.chunks_exact(3).map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).collect())
    }

    pub fn finish(&self) -> Result<Cut, String> {
        let mesh = self.mesh();
        if !mesh.is_empty() && !repair::is_closed(&mesh.tris) { return Err("le résultat n'est pas fermé".into()); }
        let corners: Vec<_> = self.patches.iter().flatten().copied().collect();
        Ok(Cut { patches: Mesh::from_corners(&corners).unwrap_or_else(|_| Mesh::new(vec![], vec![])), pieces: self.m.decompose().len(), volume: self.m.volume(), mesh })
    }
}

/// a (op) b, b being placed by `b_in_a` in a's coordinates.
pub fn boolean(a: &Mesh, b: &Mesh, b_in_a: &DAffine3, op: Op) -> Result<Cut, String> {
    solid(a, &DAffine3::IDENTITY)?.apply(op, &solid(b, b_in_a)?)?.finish()
}

/// The solid pieces of at least `smallest` mm³, as one solid: crumbs and inner cavities left out.
pub fn sound(m: &Mesh, smallest: f64) -> Result<Solid, String> {
    let closed = if repair::is_closed(&m.tris) { None } else { Some(Mesh::new(m.verts.clone(), repair::close(&m.verts, &m.tris)?.tris)) };
    let parts: Vec<Mesh> = crate::topology::pieces(closed.as_ref().unwrap_or(m)).into_iter().filter(|p| p.volume() >= smallest).collect();
    if parts.is_empty() { return Err("aucun volume utilisable".into()); }
    Ok(Solid::union_all(&parts.iter().map(|p| solid(p, &DAffine3::IDENTITY)).collect::<Result<Vec<_>, _>>()?))
}

/// What lies between two solids less than `gap` apart, going a little into both so that a union holds.
pub fn between(a: &Mesh, b: &Mesh, gap: f64, cell: f64) -> Result<Option<Mesh>, String> {
    // The field goes on this far under both surfaces: stopping on them would leave the free edge in steps of the grid.
    let under = 2.0 * cell;
    let far = gap + under + cell;
    let grow = DVec3::splat(far + cell);
    let (lo, hi) = (a.min.max(b.min).as_dvec3() - grow, a.max.min(b.max).as_dvec3() + grow);
    if lo.cmpge(hi).any() { return Ok(None); }
    a.bvh();
    b.bvh();
    // Whole blocks too far from one of them are not looked at.
    const BLOCK: f64 = 2.0;
    let size = ((hi - lo) / BLOCK).ceil().as_ivec3() + 1;
    let reach = (far + BLOCK * 3f64.sqrt() / 2.0) as f32;
    let near: Vec<bool> = { use rayon::prelude::*; (0..size.x * size.y * size.z).into_par_iter().map(|k| {
        let c = (lo + (glam::ivec3(k % size.x, k / size.x % size.y, k / size.x / size.y).as_dvec3() + 0.5) * BLOCK).as_vec3();
        // Deep inside one of them the surface is far, and it does not count as far from it.
        let close = |m: &Mesh| m.nearest_within(c, reach).is_some();
        close(a) && close(b)
    }).collect() };
    let out = -far;
    let value = |x: f64, y: f64, z: f64| {
        let p = DVec3::new(x, y, z);
        let i = ((p - lo) / BLOCK).floor().as_ivec3();
        if i.cmplt(glam::IVec3::ZERO).any() || i.cmpge(size).any() || !near[(i.x + size.x * (i.y + size.y * i.z)) as usize] { return out; }
        let p = p.as_vec3();
        let way = |m: &Mesh| match m.nearest_within(p, far as f32) { Some(_) => (m.signed_distance(p) as f64).max(-under), None => if m.signed_distance(p) < 0.0 { -under } else { far } };
        let d = way(a);
        if d >= gap + under { return out.max(gap - d); }
        (gap - d - way(b)).max(out)
    };
    let s = Manifold::from_sdf(value, (lo.to_array(), hi.to_array()), cell, 0.0, -1.0);
    s.status().map_err(|e| format!("remplissage impossible ({e:?})"))?;
    if s.is_empty() || s.volume() <= 0.0 { return Ok(None); }
    let m = Solid { m: s, patches: vec![] }.mesh();
    Ok(Some(m))
}

/// How far two surfaces are from each other, and where: a point of `a`, the nearest of `b`. Two solids that go into one
/// another have to be told apart from two that do not by their common volume.
pub fn apart(a: &Mesh, b: &Mesh) -> (f64, DVec3, DVec3) {
    use rayon::prelude::*;
    a.bvh();
    b.bvh();
    // Coarse shapes come nearest along an edge: its middle counts too.
    let tries = |m: &Mesh| -> Vec<glam::Vec3> {
        let mut l = m.verts.clone();
        if m.tris.len() < 20_000 { l.extend(m.tris.iter().flat_map(|t| (0..3).map(|k| (m.verts[t[k] as usize] + m.verts[t[(k + 1) % 3] as usize]) / 2.0))); }
        l
    };
    let best = |from: &Mesh, to: &Mesh| -> Vec<(f32, glam::Vec3)> {
        let mut l: Vec<(f32, glam::Vec3)> = tries(from).into_par_iter().map(|p| { let n = to.nearest(p); (n.distance, n.point) }).collect();
        let k = l.len().min(16);
        if k > 0 && k < l.len() { l.select_nth_unstable_by(k - 1, |a, b| a.0.total_cmp(&b.0)); }
        l.truncate(k);
        l
    };
    let on_b = best(a, b).into_iter().map(|x| x.1);
    let back: Vec<glam::Vec3> = best(b, a).into_iter().map(|x| b.nearest(x.1).point).collect();
    // From one surface to the other and back, until the two points stay.
    on_b.chain(back).map(|mut q| {
        let mut p = a.nearest(q).point;
        for _ in 0..40 { let next = b.nearest(p).point; if next.distance(q) < 1e-6 { break; } q = next; p = a.nearest(q).point; }
        (p.as_dvec3().distance(q.as_dvec3()), p.as_dvec3(), q.as_dvec3())
    }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f64::MAX, DVec3::ZERO, DVec3::ZERO))
}

/// Fewer triangles, the surface moved by no more than `tolerance`.
pub fn lighter(m: &Mesh, tolerance: f64) -> Result<Mesh, String> {
    let s = solid(m, &DAffine3::IDENTITY)?;
    let out = Solid { m: s.m.simplify(tolerance), patches: vec![] };
    if out.is_empty() { return Err("il ne resterait rien".into()); }
    Ok(out.finish()?.mesh)
}

/// The same solid made of even triangles, closed whatever the state of the source (folds, pieces inside one another).
/// Details smaller than `cell` are lost.
pub fn remeshed(m: &Mesh, cell: f64) -> Result<Mesh, String> {
    m.bvh();
    m.normals();
    let grow = DVec3::splat(cell * 3.0);
    let (lo, hi) = (m.min.as_dvec3() - grow, m.max.as_dvec3() + grow);
    let n = ((hi - lo) / cell).to_array().iter().product::<f64>();
    if n > 6e7 { return Err(format!("pièce trop grande pour un maillage de {cell} mm")); }
    // Inside = more surfaces left than entered, seen from three sides: folds do not fool it.
    let inside = |p: glam::Vec3| [glam::Vec3::new(0.31, 0.17, 0.93), glam::Vec3::new(-0.83, 0.41, 0.37), glam::Vec3::new(0.21, -0.91, -0.35)].iter()
        .filter(|d| m.crossings(p, d.normalize()).iter().filter(|c| c.0 > 0.0).map(|(_, t)| if m.cross(*t).dot(**d) > 0.0 { 1 } else { -1 }).sum::<i32>() > 0).count() >= 2;
    let s = Manifold::from_sdf(|x, y, z| { let p = DVec3::new(x, y, z).as_vec3(); let d = m.nearest(p).distance as f64; if inside(p) { d } else { -d } }, (lo.to_array(), hi.to_array()), cell, 0.0, -1.0);
    s.status().map_err(|e| format!("maillage refait impossible ({e:?})"))?;
    // Slivers of the grid melted, then crumbs and hidden bubbles left by the folds taken out.
    let out = Solid { m: s.simplify(cell * REMESH_TOLERANCE), patches: vec![] };
    if out.is_empty() { return Err("il ne resterait rien".into()); }
    let whole = out.finish()?.mesh;
    let all = crate::topology::pieces(&whole);
    if all.len() < 2 { return Ok(whole); }
    let most = all.iter().map(|m| m.volume()).fold(0.0, f64::max);
    let mut kept = Mesh::new(vec![], vec![]);
    for m in all.iter().filter(|m| m.volume() > most * 0.01) { let n = kept.verts.len() as u32; kept = Mesh::new([&kept.verts[..], &m.verts[..]].concat(), kept.tris.iter().copied().chain(m.tris.iter().map(|t| t.map(|i| i + n))).collect()); }
    Ok(kept)
}
/// How far simplifying may move the surface, as a part of the cell.
const REMESH_TOLERANCE: f64 = 0.03;

/// Flat polygons (outer counter-clockwise, holes clockwise) to triangles, numbered over all points in order.
pub fn triangulate(polygons: &[Vec<[f64; 2]>]) -> Vec<Tri> { manifold3d::triangulate_polygons(polygons, -1.0).unwrap_or_default() }

/// Clean outlines of a shape drawn in 2D: letters, imprints. Positive winding is inside.
pub fn outline_union(polygons: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> { manifold3d::CrossSection::from_polygons(polygons).to_polygons() }

/// Inside = crossed an odd number of times, whatever way the loops turn: outer edges and holes come out sorted.
pub fn outline_even(polygons: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> { even(polygons).to_polygons() }
fn even(p: &[Vec<[f64; 2]>]) -> manifold3d::CrossSection { manifold3d::CrossSection::from_polygons_with_fill_rule(p, manifold3d::FillRule::EvenOdd) }

/// What two outlines have in common.
pub fn outline_common(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> { even(a).intersection(&even(b)).to_polygons() }

/// Outline moved outwards (or inwards, negative) with round corners.
pub fn outline_offset(polygons: &[Vec<[f64; 2]>], by: f64) -> Vec<Vec<[f64; 2]>> {
    manifold3d::CrossSection::from_polygons(polygons).offset(by, manifold3d::JoinType::Round, 2.0, 48).to_polygons()
}

/// Cuts whose volume is known exactly: sines near 0, 90, 180 degrees, a cone, a turned drill. Run at every start:
/// if one is wrong, nothing may be cut on this computer. The names of the wrong ones.
pub fn self_check() -> Vec<String> {
    let area = |r: f64, n: f64| 0.5 * n * r * r * (std::f64::consts::TAU / n).sin();
    let block = Manifold::cube(20.0, 20.0, 10.0, true);
    let drill = Manifold::cylinder(30.0, 3.0, 3.0, 64, true);
    let turned = Manifold::cube(10.0, 40.0, 20.0, true).difference(&drill.rotate(90.0, 0.0, 0.0).rotate(0.0, 0.0, 90.0));
    let wrong: Vec<String> = [
        ("foret", drill.volume(), area(3.0, 64.0) * 30.0),
        ("bloc percé", block.difference(&drill).volume(), 4000.0 - area(3.0, 64.0) * 10.0),
        ("partie commune", block.intersection(&drill).volume(), area(3.0, 64.0) * 10.0),
        ("cône", Manifold::cylinder(12.0, 4.0, 0.0, 32, false).volume(), area(4.0, 32.0) * 4.0),
        ("bloc percé de côté", turned.volume(), 8000.0 - area(3.0, 64.0) * 10.0),
    ].into_iter().filter(|(_, got, want)| (got - want).abs() > 1e-3).map(|(n, got, want)| format!("{n} : {got:.3} au lieu de {want:.3} mm³")).collect();
    WRONG.store(!wrong.is_empty(), std::sync::atomic::Ordering::Relaxed);
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::*;
    use glam::Vec3;

    #[test]
    fn known_volumes_and_messages() {
        assert!(self_check().is_empty());
        let a = slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::splat(10.0));
        let b = cylinder(Vec3::ZERO, Vec3::Z, 2.0, 30.0);
        let side = DAffine3::from_translation(DVec3::new(2.0, 0.0, 0.0));
        let hole = 32.0 * 4.0 * (std::f64::consts::TAU / 64.0).sin() * 10.0;
        for (op, v) in [(Op::Difference, 1000.0 - hole), (Op::Intersection, hole), (Op::Union, 1000.0 + 2.0 * hole)] {
            let c = boolean(&a, &b, &side, op).unwrap();
            assert!((c.volume - v).abs() < 1e-3 && (c.mesh.volume() - v).abs() < 1e-3 && c.pieces == 1, "{op:?} {}", c.volume);
        }
        let (open, _) = a.part(|t| t < 2);
        assert!(boolean(&open, &b, &side, Op::Union).err().unwrap().contains("surface ouverte"));
    }

    #[test]
    fn overlapping_tubes_are_united() {
        let (a, b) = (cylinder(Vec3::ZERO, Vec3::Z, 3.0, 20.0), cylinder(Vec3::new(0.7, 0.0, 0.0), Vec3::Y, 3.0, 20.0));
        let one = united(&Mesh::joined([&a, &b])).unwrap().finish().unwrap();
        let direct = boolean(&a, &b, &DAffine3::IDENTITY, Op::Union).unwrap();
        assert!((one.volume / direct.volume - 1.0).abs() < 1e-9 && one.pieces == 1);
        assert_eq!(crate::crossing::count(&one.mesh), 0);
    }
}
