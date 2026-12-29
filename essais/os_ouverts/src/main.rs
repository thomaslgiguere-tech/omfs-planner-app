//! Throwaway trial 1b: Manifold on real segmented bones. See LISEZMOI.md.
//! `os_ouverts couper <case folder> <temp folder>`, then blender_exact.py, then `os_ouverts comparer <temp folder>`.
#[cfg(test)]
#[path = "../../vue_3d/src/camera.rs"]
#[allow(dead_code)]
mod camera; // used by mesh.rs's own tests
mod crossing;
#[path = "../../vue_3d/src/mesh.rs"]
#[allow(dead_code)]
mod mesh;
mod repair;

use glam::{DVec3, Vec3};
use manifold3d::Manifold;
use mesh::Mesh;
use parry3d::query::PointQuery;
use rayon::prelude::*;
use std::{fs, path::{Path, PathBuf}, time::Instant};

type Solid = (Vec<DVec3>, Vec<[u32; 3]>);

// --- Files for Blender (outside the repository)

fn save(dir: &Path, name: &str, v: &[DVec3], t: &[[u32; 3]]) {
    fs::write(dir.join(format!("{name}.v")), v.iter().flat_map(|p| p.to_array()).flat_map(f64::to_le_bytes).collect::<Vec<u8>>()).unwrap();
    fs::write(dir.join(format!("{name}.t")), t.iter().flatten().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}

fn load(dir: &Path, name: &str) -> Option<Solid> {
    let v: Vec<f64> = fs::read(dir.join(format!("{name}.v"))).ok()?.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect();
    let t: Vec<u32> = fs::read(dir.join(format!("{name}.t"))).ok()?.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
    Some((v.chunks_exact(3).map(DVec3::from_slice).collect(), t.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect()))
}

// --- Solids

fn solid(v: &[DVec3], t: &[[u32; 3]]) -> Result<Manifold, String> {
    let flat: Vec<f64> = v.iter().flat_map(|p| p.to_array()).collect();
    let m = Manifold::from_mesh_f64(&flat, 3, &t.iter().flatten().map(|i| *i as u64).collect::<Vec<_>>()).map_err(|e| format!("{e:?}"))?;
    m.status().map_err(|e| format!("{e:?}"))?;
    Ok(m)
}

fn mesh_of(m: &Manifold) -> Solid {
    let (v, n, t) = m.to_mesh_f64();
    (v.chunks_exact(n).map(|p| DVec3::new(p[0], p[1], p[2])).collect(), t.chunks_exact(3).map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).collect())
}

fn wide(v: &[Vec3]) -> Vec<DVec3> { v.iter().map(|p| p.as_dvec3()).collect() }
fn narrow((v, t): &Solid) -> Mesh { Mesh::new(v.iter().map(|p| p.as_vec3()).collect(), t.clone()).unwrap() }

/// Same prism as osteotomy.py: outline seen from above, plane tilted by the profile angle, vertical walls.
fn prism(center: DVec3, (x, front, back): (f64, f64, f64), tilt: f64, depth: f64) -> Solid {
    let slope = tilt.to_radians().tan();
    let top = [(-x, front), (x, front), (x, back), (-x, back)].map(|(x, y)| center + DVec3::new(x, y, -y * slope));
    let v: Vec<_> = top.into_iter().chain(top.map(|p| p - DVec3::Z * depth)).collect();
    let mut t = vec![[0, 1, 2], [0, 2, 3], [7, 6, 5], [7, 5, 4]];
    for i in 0..4u32 { let j = (i + 1) % 4; t.extend([[i, 4 + i, 4 + j], [i, 4 + j, j]]); }
    (v, t)
}

fn volume((v, t): &Solid) -> f64 { t.iter().map(|t| { let [a, b, c] = t.map(|i| v[i as usize]); a.dot(b.cross(c)) }).sum::<f64>() / 6.0 }

/// Written as single-precision STL then read again: still closed?
fn closed_after_stl(s: &Solid) -> usize {
    let corners: Vec<Vec3> = s.1.iter().flatten().map(|i| s.0[*i as usize].as_vec3()).collect();
    repair::open_edges(Mesh::from_corners(&corners).unwrap().tris()).len()
}

/// Largest distance from a's surface (vertices and triangle centres) to b, away from `patches`; and how many points were skipped.
fn gap(a: &Mesh, b: &Mesh, patches: Option<&Mesh>) -> (f32, usize) {
    let centres = a.tris().par_iter().map(|t| t.iter().map(|i| a.verts()[*i as usize]).sum::<Vec3>() / 3.0);
    a.verts().par_iter().copied().chain(centres).map(|p| {
        if patches.is_some_and(|q| q.bvh.distance_to_local_point(p, false) < 0.5) { return (0.0, 1); }
        (b.bvh.project_local_point(p, false).point.distance(p), 0)
    }).reduce(|| (0.0, 0), |x, y| (x.0.max(y.0), x.1 + y.1))
}

struct Cut { result: Solid, patches: Option<Mesh>, seconds: f32 }

/// Close a copy, then keep what is inside the cutter.
fn cut(name: &str, v: &[Vec3], t: &[[u32; 3]], cutter: &Solid) -> Result<Cut, String> {
    let start = Instant::now();
    let r = repair::close(v, t)?;
    let closed = start.elapsed().as_secs_f32();
    let bone = solid(&wide(v), &r.tris)?;
    let m = bone.intersection(&solid(&cutter.0, &cutter.1)?);
    m.status().map_err(|e| format!("{e:?}"))?;
    let result = mesh_of(&m);
    let seconds = start.elapsed().as_secs_f32();
    println!("{name} : {} bouchon(s), le plus grand {:.1} mm de tour, {} doublon(s) ; {} triangles, {} morceaux, volume {:.2} mm3 ; bords libres {}, après STL {} ; {seconds:.2} s (réparation {closed:.2})",
        r.holes.len(), r.holes.iter().fold(0.0f32, |a, b| a.max(*b)), r.doubles, result.1.len(), m.decompose().len(), m.volume(), repair::open_edges(&result.1).len(), closed_after_stl(&result));
    let added = r.tris[r.patches_from..].to_vec();
    Ok(Cut { result, patches: (!added.is_empty()).then(|| Mesh::new(v.to_vec(), added).unwrap()), seconds })
}

fn find(dir: &Path, end: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect::<Vec<_>>().into_iter().find_map(|p| {
        if p.is_dir() { find(&p, end) } else { p.file_name()?.to_str()?.to_lowercase().ends_with(end).then_some(p) }
    })
}

fn open(dir: &Path, end: &str) -> Mesh { mesh::read_stl(&fs::read(find(dir, end).unwrap_or_else(|| panic!("{end}"))).unwrap()).unwrap() }

/// Triangles within `radius` of a surface point, reached from it without leaving the disc.
fn pierce(m: &Mesh, t: &mut Vec<[u32; 3]>, at: Vec3, radius: f32) {
    let inside = |i: u32| m.verts()[i as usize].distance(at) < radius;
    let candidates: Vec<usize> = (0..t.len()).filter(|k| t[*k].iter().all(|i| inside(*i))).collect();
    let seed = candidates.iter().copied().min_by(|a, b| { let d = |k: usize| m.verts()[t[k][0] as usize].distance(at); d(*a).total_cmp(&d(*b)) }).unwrap();
    let mut reached: std::collections::HashSet<u32> = t[seed].into_iter().collect();
    let mut gone = std::collections::HashSet::from([seed]);
    loop {
        let before = gone.len();
        for &k in &candidates { if !gone.contains(&k) && t[k].iter().any(|i| reached.contains(i)) { gone.insert(k); reached.extend(t[k]); } }
        if gone.len() == before { break; }
    }
    let mut k = 0;
    t.retain(|_| { k += 1; !gone.contains(&(k - 1)) });
}

fn couper(case: &Path, tmp: &Path) {
    let ((jaw, canal), (maxilla, (base, scan))) = rayon::join(|| (open(case, "mandible.stl"), open(case, "canal.stl")), || (open(case, "maxilla.stl"), (open(case, "base_crane.stl"), open(case, "lowerscanstl.stl"))));

    // The mental foramina are about where each canal ends in front.
    let mid = (canal.min.x + canal.max.x) / 2.0;
    let front = |left: bool| canal.verts().iter().filter(|p| (p.x > mid) == left).copied().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap().as_dvec3();
    let foramina = (front(true) + front(false)) / 2.0 - DVec3::Z * 5.0;
    let (straight, tilted) = (prism(foramina, (80.0, -60.0, 30.0), 0.0, 100.0), prism(foramina, (80.0, -60.0, 30.0), 12.0, 100.0));
    let level = |z: f32| prism(DVec3::new(90.0, 90.0, z as f64), (200.0, -200.0, 200.0), 0.0, 200.0);
    let open_at = repair::open_edges(base.tris())[0].0;
    let cases = [("genio", &jaw, straight), ("genio_12deg", &jaw, tilted.clone()), ("maxillaire", &maxilla, level(maxilla.min.z + 20.013)),
        ("base_crane", &base, level(base.verts()[open_at as usize].z + 0.013))];
    for (name, m, cutter) in &cases {
        save(tmp, &format!("{name}_A"), &wide(m.verts()), m.tris());
        save(tmp, &format!("{name}_B"), &cutter.0, &cutter.1);
        match cut(name, m.verts(), m.tris(), cutter) {
            Ok(c) => {
                save(tmp, &format!("{name}_R"), &c.result.0, &c.result.1);
                if let Some(p) = c.patches { save(tmp, &format!("{name}_P"), &wide(p.verts()), p.tris()); }
                if name.starts_with("genio") { println!("  critère 7 : {}", if c.seconds < 1.0 { "réussi" } else { "ÉCHEC" }); }
            }
            Err(e) => println!("{name} : REFUSÉ, {e}"),
        }
    }

    println!("\nMandibule percée exprès, comparée à la mandibule intacte :");
    let whole = narrow(&cut("intacte", jaw.verts(), jaw.tris(), &tilted).unwrap().result);
    let chin = |z: f32| { let o = Vec3::new(foramina.x as f32, jaw.min.y - 10.0, z); o + Vec3::Y * jaw.hit(o, Vec3::Y).expect("menton") };
    let at_cut = { // on the front surface, exactly at the height of the tilted plane
        let mut p = chin(foramina.z as f32);
        for _ in 0..30 { p = chin((foramina.z - (p.y as f64 - foramina.y) * 12f64.to_radians().tan()) as f32); }
        p
    };
    let mut small = jaw.tris().to_vec();
    let low: Vec<usize> = (0..small.len()).filter(|k| jaw.verts()[small[*k][0] as usize].z < foramina.z as f32).collect();
    let picked: std::collections::HashSet<usize> = (0..200).map(|k| low[k * low.len() / 200]).collect();
    let mut k = 0;
    small.retain(|_| { k += 1; !picked.contains(&(k - 1)) });
    let mut large = jaw.tris().to_vec();
    pierce(&jaw, &mut large, chin(jaw.min.z + 8.0), 2.5);
    let mut crossed = jaw.tris().to_vec();
    pierce(&jaw, &mut crossed, at_cut, 2.5);
    for (name, t) in [("200 petits trous", small), ("trou de 5 mm au menton", large), ("trou de 5 mm traversé par la coupe", crossed)] {
        println!("  {} arêtes libres au départ", repair::open_edges(&t).len());
        match cut(name, jaw.verts(), &t, &tilted) {
            Ok(c) => {
                let r = narrow(&c.result);
                let (a, b) = (gap(&r, &whole, c.patches.as_ref()), gap(&whole, &r, c.patches.as_ref()));
                println!("  hors bouchons : {:.6} et {:.6} mm ({} points près d'un bouchon) ; avec les bouchons : {:.3} mm", a.0, b.0, a.1 + b.1, gap(&whole, &r, None).0);
            }
            Err(e) => println!("  REFUSÉ : {e}"),
        }
    }
    println!("\nScan intra-oral : {}", match repair::close(scan.verts(), scan.tris()) { Ok(_) => "ACCEPTÉ (erreur)".into(), Err(e) => format!("refusé, {e}") });
    for (name, m) in [("mandibule", &jaw), ("maxillaire", &maxilla), ("base du crâne", &base)] {
        let t = Instant::now();
        println!("{name} : {} triangles qui se croisent ({:.2} s)", crossing::count(m), t.elapsed().as_secs_f32());
    }

    println!("\n20 trous de vis de suite dans le vrai segment :");
    let t = Instant::now();
    let segment = solid(&cut("segment", jaw.verts(), jaw.tris(), &tilted).unwrap().result.0, &load(tmp, "genio_12deg_R").unwrap().1).unwrap();
    let (lo, hi) = (whole.min, whole.max);
    let drills: Vec<Manifold> = (0..20).map(|k| {
        let f = (k as f64 + 0.5) / 20.0;
        Manifold::cylinder(120.0, 1.2, 1.2, 32, true).rotate(90.0, 0.0, (f - 0.5) * 40.0)
            .translate(lo.x as f64 + (hi.x - lo.x) as f64 * f, (lo.y + hi.y) as f64 / 2.0, lo.z as f64 + 3.0 + (k % 4) as f64 * 1.7)
    }).collect();
    let mut one_by_one = segment.clone();
    let mut worst = 0.0f32;
    for d in &drills { let s = Instant::now(); one_by_one = one_by_one.difference(d); let _ = one_by_one.num_tri(); worst = worst.max(s.elapsed().as_secs_f32()); }
    let at_once = segment.difference(&Manifold::batch_union(&drills));
    println!("volume un à un {:.4}, d'un seul coup {:.4} ; bords libres {} ; pire trou {:.3} s ; total {:.2} s", one_by_one.volume(), at_once.volume(), repair::open_edges(&mesh_of(&one_by_one).1).len(), worst, t.elapsed().as_secs_f32());
}

fn comparer(tmp: &Path) {
    for name in ["genio", "genio_12deg", "maxillaire", "base_crane"] {
        let (Some(r), Some(e)) = (load(tmp, &format!("{name}_R")), load(tmp, &format!("{name}_E"))) else { println!("{name} : résultat manquant"); continue };
        let patches = load(tmp, &format!("{name}_P")).map(|p| narrow(&p));
        let (a, b) = (narrow(&r), narrow(&e));
        let (x, y) = (gap(&a, &b, patches.as_ref()), gap(&b, &a, patches.as_ref()));
        let (va, vb) = (volume(&r), volume(&e));
        println!("{name} : écart {:.6} et {:.6} mm ; volume {va:.3} contre {vb:.3} ({:.5} %) ; bords libres : nous {}, Exact {} ; {} points ignorés près des bouchons",
            x.0, y.0, (va / vb - 1.0) * 100.0, repair::open_edges(&r.1).len(), repair::open_edges(&e.1).len(), x.1 + y.1);
    }
}

/// 20 Booleans in a row with a volume known from formulas, faces exactly touching included.
#[cfg(test)]
fn guide() -> (Manifold, f64) {
    let disc = |r: f64, n: f64| n / 2.0 * r * r * (std::f64::consts::TAU / n).sin();
    let mut g = Manifold::cube(80.0, 30.0, 3.0, false);
    let mut expected: f64 = 80.0 * 30.0 * 3.0;
    for k in 0..8 {
        let (x, y) = (8.0 + 9.0 * k as f64, if k % 2 == 0 { 9.0 } else { 21.0 });
        g = g.union(&Manifold::cylinder(5.0, 3.75, 3.75, 64, false).translate(x, y, 3.0)); // sits exactly on the plate
        g = g.difference(&Manifold::cylinder(10.0, 2.0, 2.0, 64, false).translate(x, y, -1.0));
        expected += disc(3.75, 64.0) * 5.0 - disc(2.0, 64.0) * 8.0;
    }
    for k in 0..4 {
        g = g.difference(&Manifold::cylinder(3.0, 1.0, 1.0, 32, false).translate(3.0 + 20.0 * k as f64, 15.0, 0.0)); // ends flush on both faces
        expected -= disc(1.0, 32.0) * 3.0;
    }
    (g, expected)
}

fn main() {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(Into::into).collect();
    match args.first().and_then(|a| a.to_str()) {
        Some("couper") => couper(&args[1], &args[2]),
        Some("comparer") => comparer(&args[1]),
        _ => println!("os_ouverts couper <cas> <dossier temporaire> | comparer <dossier temporaire>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_booleans_in_a_row() {
        let (g, expected) = guide();
        assert!((g.volume() / expected - 1.0).abs() < 1e-4, "{} / {expected}", g.volume());
        assert_eq!(g.decompose().len(), 1);
        assert!(repair::open_edges(&mesh_of(&g).1).is_empty());
        assert_eq!(closed_after_stl(&mesh_of(&g)), 0);
    }

    /// Two overlapping tubes in one mesh: detected, then separated and united.
    #[test]
    fn overlapping_pieces_are_united() {
        let (a, b) = (Manifold::cylinder(20.0, 3.0, 3.0, 48, true), Manifold::cylinder(20.0, 3.0, 3.0, 48, true).rotate(90.0, 0.0, 0.0).translate(0.7, 0.0, 0.0));
        let (mut v, mut t) = mesh_of(&a);
        let (w, u) = mesh_of(&b);
        let n = v.len() as u32;
        v.extend(w);
        t.extend(u.iter().map(|t| t.map(|i| i + n)));
        assert!(crossing::count(&narrow(&(v.clone(), t.clone()))) > 0);
        let one = Manifold::batch_union(&solid(&v, &t).unwrap().decompose());
        assert!((one.volume() / a.union(&b).volume() - 1.0).abs() < 1e-9);
        assert_eq!(crossing::count(&narrow(&mesh_of(&one))), 0);
    }

    /// One tube folded through itself: a union cannot sort it out, so it must be detected and refused.
    #[test]
    fn a_piece_folded_on_itself_is_detected() {
        let (n, m) = (80, 24);
        let path = |s: f64| { let a = s * 1.5 * std::f64::consts::TAU; DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.02 * s) };
        let mut v = Vec::new();
        for i in 0..=n {
            let s = i as f64 / n as f64;
            let out = DVec3::new(path(s).x, path(s).y, 0.0).normalize();
            for j in 0..m { let a = j as f64 / m as f64 * std::f64::consts::TAU; v.push(path(s) + (out * a.cos() + DVec3::Z * a.sin()) * (2.0 + 0.5 * s)); }
        }
        let mut t: Vec<[u32; 3]> = Vec::new();
        let at = |i: usize, j: usize| (i * m + j % m) as u32;
        for i in 0..n { for j in 0..m { t.extend([[at(i, j), at(i, j + 1), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i + 1, j)]]); } }
        for j in 1..m - 1 { t.push([at(0, 0), at(0, j + 1), at(0, j)]); t.push([at(n, 0), at(n, j), at(n, j + 1)]); }
        assert!(repair::open_edges(&t).is_empty());
        assert!(crossing::count(&narrow(&(v, t))) > 0);
        assert_eq!(crossing::count(&mesh::bumpy_ball(Vec3::ZERO, 40)), 0);
    }
}
