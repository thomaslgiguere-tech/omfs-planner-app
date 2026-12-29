//! Crowns of the scan (precise) given to the CBCT teeth (coarse). Two steps: the crown vertices of the teeth go onto
//! the scan's surface, a thin band below follows, the roots never move; then, on the crown proper, the scan's own
//! triangles replace the teeth's, joined by a seam. Everything is in the coordinates of the teeth.
use crate::params::*;
use crate::registration::{Fitted, summary};
use kernel::cloud::Cloud;
use kernel::glam::{DAffine3, Vec3};
use kernel::mesh::Tri;
use kernel::topology::{Lists, neighbours};
use kernel::{Mesh, Progress};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

pub struct Fusion { pub mesh: Mesh, pub crowns: Vec<f32>, pub exact: usize, pub note: String, pub fit: Fitted, pub max: f64 }

fn same_side() -> f32 { (FUSE_MAX_ANGLE as f32).to_radians().cos() }

/// Selection grown then shrunk: small holes and notches disappear, the outer edge stays.
pub fn close_mask(mask: &mut Vec<bool>, around: &Lists, rings: usize) {
    for grow in [true, false] {
        for _ in 0..rings {
            *mask = (0..mask.len()).into_par_iter().map(|i| { let l = around.of(i as u32); if grow { mask[i] || l.iter().any(|k| mask[*k as usize]) } else { mask[i] && l.iter().all(|k| mask[*k as usize]) } }).collect();
        }
    }
}

fn median(mut d: Vec<f32>) -> f32 { if d.is_empty() { return 0.0; } let k = d.len() / 2; *d.select_nth_unstable_by(k, f32::total_cmp).1 }

/// Scan vertices that are crown: the selection, completed by what lies on the CBCT teeth facing the same way.
pub fn crown_mask(scan: &Mesh, chosen: &[f32], teeth: &Mesh) -> Vec<bool> {
    teeth.bvh();
    let n = scan.normals();
    let near: Vec<Option<f32>> = scan.verts.par_iter().zip(n).map(|(p, n)| teeth.nearest_within(*p, FUSE_CROWN_REACH as f32).map(|x| n.normalize_or_zero().dot(teeth.face_normal(x.tri)))).collect();
    let sign = if median(near.iter().flatten().copied().collect()) < 0.0 { -1.0 } else { 1.0 };
    let mut mask: Vec<bool> = near.iter().enumerate().map(|(i, d)| chosen.get(i).is_some_and(|w| *w > 0.5) || d.is_some_and(|d| d * sign > same_side())).collect();
    close_mask(&mut mask, &neighbours(scan.verts.len(), &scan.tris), FUSE_CROWN_CLOSE);
    mask
}

fn edges(t: &Tri) -> [(u32, u32); 3] { [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] }
fn key(e: (u32, u32)) -> (u32, u32) { (e.0.min(e.1), e.0.max(e.1)) }
/// Edges used once.
fn border(tris: impl Iterator<Item = Tri>) -> HashSet<(u32, u32)> {
    let mut n: HashMap<(u32, u32), u32> = HashMap::new();
    for t in tris { for e in edges(&t) { *n.entry(key(e)).or_default() += 1; } }
    n.into_iter().filter(|x| x.1 == 1).map(|x| x.0).collect()
}
fn cloud(m: &[Vec3], ids: impl Iterator<Item = u32>) -> Cloud { let mut l: Vec<u32> = ids.collect(); l.sort_unstable(); l.dedup(); Cloud::new(l.into_iter().map(|i| m[i as usize]).collect()) }

struct Crown {
    /// The scan's crown triangles.
    surface: Mesh,
    /// Edge of that patch, the scan's own holes included.
    rim: Cloud,
    /// The gum line only.
    gum: Cloud,
    /// Points of the crown proper, away from the edge.
    points: Vec<Vec3>,
    /// Triangles of the scan that are crown.
    tris: Vec<bool>,
}

fn crown_of(scan: &Mesh, mask: &[bool]) -> Crown {
    let tris: Vec<bool> = scan.tris.iter().map(|t| t.iter().all(|v| mask[*v as usize])).collect();
    let rim = border(scan.tris.iter().zip(&tris).filter(|x| *x.1).map(|x| *x.0));
    let holes = border(scan.tris.iter().copied());
    let edge = cloud(&scan.verts, rim.iter().flat_map(|e| [e.0, e.1]));
    let gum = cloud(&scan.verts, rim.iter().filter(|e| !holes.contains(e)).flat_map(|e| [e.0, e.1]));
    let points = scan.verts.iter().zip(mask).filter(|x| *x.1 && edge.distance(*x.0) > FUSE_REPORT_MARGIN as f32).map(|x| *x.0).collect();
    Crown { surface: scan.part(|t| tris[t as usize]).0, rim: edge, gum, points, tris }
}

/// Nearest point of the scan's crowns for each vertex that is a crown vertex, none for the others.
fn targets(m: &Mesh, c: &Crown) -> Vec<Option<Vec3>> {
    c.surface.bvh();
    let n = m.normals();
    let near: Vec<Option<(Vec3, f32)>> = m.verts.par_iter().zip(n).map(|(p, n)| c.surface.nearest_within(*p, FUSE_SNAP_MAX as f32).map(|x| (x.point, n.normalize_or_zero().dot(c.surface.face_normal(x.tri))))).collect();
    let sign = if median(near.iter().flatten().map(|x| x.1).collect()) < 0.0 { -1.0 } else { 1.0 };
    near.into_par_iter().map(|x| x.filter(|(p, d)| d * sign > same_side() && c.rim.distance(*p) > FUSE_BORDER_GAP as f32).map(|x| x.0)).collect()
}

fn onto(p: Vec3, s: &Mesh) -> Vec3 { s.nearest_within(p, FUSE_SNAP_MAX as f32).map_or(p, |n| n.point) }

/// Even out the triangles without leaving the scan's surface.
fn relax(v: &mut [Vec3], crown: &[u32], around: &Lists, s: &Mesh) {
    for _ in 0..FUSE_RELAX_PASSES {
        let new: Vec<Vec3> = crown.par_iter().map(|i| {
            let p = v[*i as usize];
            let l = around.of(*i);
            let n = s.nearest_within(p, FUSE_SNAP_MAX as f32).map_or(Vec3::ZERO, |n| s.face_normal(n.tri));
            let d = l.iter().map(|k| v[*k as usize]).sum::<Vec3>() / l.len().max(1) as f32 - p;
            onto(p + 0.5 * (d - n * d.dot(n)), s)
        }).collect();
        for (i, p) in crown.iter().zip(new) { v[*i as usize] = p; }
    }
}

/// Step one: crowns laid on the scan.
fn project(teeth: &Mesh, c: &Crown, p: &Progress) -> Result<(Mesh, Vec<bool>), String> {
    let crown: Vec<bool> = targets(teeth, c).iter().map(Option::is_some).collect();
    let is = |i: u32| crown.get(i as usize).copied().unwrap_or(true); // points added are inside the crown
    let m = kernel::topology::halve(teeth, FUSE_MAX_EDGE as f32, FUSE_SUBDIVIDE_PASSES, |a, b| is(a) && is(b));
    let to = targets(&m, c);
    let ids: Vec<u32> = (0..m.verts.len() as u32).filter(|i| to[*i as usize].is_some()).collect();
    if ids.is_empty() { return Err("Aucune couronne en face de l'empreinte".into()); }
    let around = neighbours(m.verts.len(), &m.tris);
    let mut v = m.verts.clone();
    for i in &ids { v[*i as usize] = to[*i as usize].unwrap(); }
    relax(&mut v, &ids, &around, &c.surface);
    // Grooves narrower than the CBCT could see: each scan point pulls the vertex nearest to it.
    for k in 0..FUSE_GROOVE_PASSES {
        p.check()?;
        p.set(0.2 + 0.4 * k as f32 / FUSE_GROOVE_PASSES as f32);
        let cloud = Cloud::new(ids.iter().map(|i| v[*i as usize]).collect());
        let owner: Vec<Option<(u32, f32)>> = c.points.par_iter().map(|s| cloud.nearest(*s, FUSE_SNAP_MAX as f32)).collect();
        let mut pull = vec![(Vec3::ZERO, 0u32); ids.len()];
        for (s, o) in c.points.iter().zip(owner) { if let Some((i, _)) = o { pull[i as usize].0 += *s; pull[i as usize].1 += 1; } }
        let new: Vec<Vec3> = ids.par_iter().zip(&pull).map(|(i, (s, n))| { let q = v[*i as usize]; onto(if *n > 0 { 0.5 * q + 0.5 * *s / *n as f32 } else { q }, &c.surface) }).collect();
        for (i, q) in ids.iter().zip(new) { v[*i as usize] = q; }
        relax(&mut v, &ids, &around, &c.surface);
    }
    // The band just below follows; the roots stay exactly where they were.
    let mut d: Vec<Vec3> = v.iter().zip(&m.verts).map(|(a, b)| *a - *b).collect();
    let cloud = Cloud::new(ids.iter().map(|i| m.verts[*i as usize]).collect());
    let band: Vec<u32> = (0..m.verts.len() as u32).into_par_iter().filter(|i| to[*i as usize].is_none() && cloud.nearest(m.verts[*i as usize], FUSE_BLEND as f32).is_some()).collect();
    for _ in 0..80 {
        let new: Vec<Vec3> = band.par_iter().map(|i| { let l = around.of(*i); l.iter().map(|k| d[*k as usize]).sum::<Vec3>() / l.len().max(1) as f32 }).collect();
        for (i, x) in band.iter().zip(new) { d[*i as usize] = x; }
    }
    for i in &band { v[*i as usize] = m.verts[*i as usize] + d[*i as usize]; }
    Ok((Mesh::new(v, m.tris.clone()), to.iter().map(Option::is_some).collect()))
}

// --- Step two: the scan's own triangles

/// Pieces of the kept triangles, joined by their edges.
fn groups(tris: &[Tri], keep: &[bool]) -> Vec<Vec<u32>> {
    let mut by: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() { if keep[i] { for e in edges(t) { by.entry(key(e)).or_default().push(i as u32); } } }
    let mut seen: Vec<bool> = keep.iter().map(|k| !k).collect();
    let mut out = vec![];
    for i in 0..tris.len() {
        if seen[i] { continue; }
        seen[i] = true;
        let mut g = vec![i as u32];
        let mut k = 0;
        while k < g.len() { for e in edges(&tris[g[k] as usize]) { for f in &by[&key(e)] { if !std::mem::replace(&mut seen[*f as usize], true) { g.push(*f); } } } k += 1; }
        out.push(g);
    }
    out
}

/// Peel the kept triangles until their border is made of simple loops.
fn clean(tris: &[Tri], keep: &mut [bool]) {
    for _ in 0..50 {
        let mut n: HashMap<(u32, u32), u32> = HashMap::new();
        for (i, t) in tris.iter().enumerate() { if keep[i] { for e in edges(t) { *n.entry(key(e)).or_default() += 1; } } }
        let mut degree: HashMap<u32, u32> = HashMap::new();
        for (e, c) in &n { if *c == 1 { *degree.entry(e.0).or_default() += 1; *degree.entry(e.1).or_default() += 1; } }
        let drop: Vec<usize> = (0..tris.len()).filter(|i| keep[*i] && { let c = edges(&tris[*i]).map(|e| n[&key(e)]); c.iter().filter(|c| **c == 1).count() >= 2 || c.contains(&3) || tris[*i].iter().any(|v| degree.get(v).is_some_and(|d| *d > 2)) }).collect();
        if drop.is_empty() { return; }
        for i in drop { keep[i] = false; }
    }
}

/// Border of a set of triangles as loops, walked with the hole on the left. None if it is not made of simple loops.
fn loops(tris: impl Iterator<Item = Tri>, only: impl Fn((u32, u32)) -> bool) -> Option<Vec<Vec<u32>>> {
    let mut n: HashMap<(u32, u32), (u32, (u32, u32))> = HashMap::new();
    for t in tris { for e in edges(&t) { let x = n.entry(key(e)).or_insert((0, e)); x.0 += 1; } }
    let mut next: HashMap<u32, u32> = HashMap::new();
    for (k, (c, (a, b))) in n { if c == 1 && only(k) && next.insert(b, a).is_some() { return None; } }
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    for s in starts {
        if seen.contains(&s) { continue; }
        let (mut l, mut v) = (vec![], s);
        while seen.insert(v) { l.push(v); v = *next.get(&v)?; }
        if v != s { return None; }
        out.push(l);
    }
    Some(out)
}

/// Triangles between two loops that run the same way.
fn zipper(a: &[u32], b: &[u32], pos: &[Vec3]) -> Vec<Tri> {
    let d = |i: u32, j: u32| pos[i as usize].distance(pos[j as usize]);
    let (na, nb) = (a.len(), b.len());
    let start = (0..nb).min_by(|x, y| d(b[*x], a[0]).total_cmp(&d(b[*y], a[0]))).unwrap();
    let b = |k: usize| b[(start + k) % nb];
    let (mut i, mut k, mut out) = (0, 0, vec![]);
    while i < na || k < nb {
        let (a0, a1, b0, b1) = (a[i % na], a[(i + 1) % na], b(k), b(k + 1));
        if k >= nb || (i < na && d(a1, b0) <= d(a0, b1)) { out.push([a0, a1, b0]); i += 1; } else { out.push([a0, b1, b0]); k += 1; }
    }
    out
}

struct Holes { keep: Vec<bool>, pairs: Vec<(Vec<u32>, Vec<u32>)>, fans: Vec<(Vec<u32>, bool)>, drop: Vec<u32>, grow: Vec<u32> }

fn holes(teeth: &Mesh, scan: &Mesh, zone: &Mesh, zone_tris: &[Tri], force: &[bool]) -> Result<Holes, String> {
    let z = loops(zone_tris.iter().copied(), |_| true).filter(|l| !l.is_empty()).ok_or("bord de la zone de l'empreinte non simple")?;
    let rim = cloud(&scan.verts, z.iter().flatten().copied());
    zone.bvh();
    let n = teeth.normals();
    let under: Vec<bool> = teeth.verts.par_iter().zip(n).map(|(p, n)| zone.nearest_within(*p, (FUSE_EXACT_GAP * 2.0) as f32).is_some_and(|x| n.normalize_or_zero().dot(zone.face_normal(x.tri)) > same_side() && (x.distance <= FUSE_EXACT_TOL as f32 || rim.distance(*p) <= FUSE_EXACT_GAP as f32))).collect();
    let mut keep: Vec<bool> = teeth.tris.iter().enumerate().map(|(i, t)| !force[i] && !t.iter().any(|v| under[*v as usize])).collect();
    clean(&teeth.tris, &mut keep);
    for g in groups(&teeth.tris, &keep) { if g.len() < FUSE_EXACT_MIN_FACES { for i in g { keep[i as usize] = false; } } }
    let gone: HashSet<(u32, u32)> = teeth.tris.iter().zip(&keep).filter(|x| !x.1).flat_map(|x| edges(x.0).map(key)).collect();
    let t = loops(teeth.tris.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0), |e| gone.contains(&e)).ok_or("bord du trou des dents non simple")?;
    let clouds: Vec<Cloud> = t.iter().map(|l| Cloud::new(l.iter().map(|v| teeth.verts[*v as usize]).collect())).collect();
    // Each border of the zone goes with the hole nearest to it.
    let (mut claims, mut alone): (HashMap<usize, Vec<usize>>, Vec<usize>) = (HashMap::new(), vec![]);
    for (k, l) in z.iter().enumerate() {
        let some: Vec<Vec3> = l.iter().step_by((l.len() / 40).max(1)).map(|v| scan.verts[*v as usize]).collect();
        let best = clouds.iter().enumerate().map(|(i, c)| (some.iter().map(|p| c.distance(*p)).sum::<f32>() / some.len() as f32, i)).min_by(|a, b| a.0.total_cmp(&b.0));
        match best { Some((d, i)) if d as f64 <= FUSE_EXACT_PAIR => claims.entry(i).or_default().push(k), _ => alone.push(k) }
    }
    let mut h = Holes { keep, pairs: vec![], fans: vec![], drop: vec![], grow: vec![] };
    let mut claimed: Vec<usize> = claims.keys().copied().collect();
    claimed.sort_unstable();
    for i in &claimed {
        let l = claims.get_mut(i).unwrap();
        l.sort_by_key(|k| std::cmp::Reverse(z[*k].len()));
        h.pairs.push((t[*i].clone(), z[l[0]].clone()));
        alone.extend(&l[1..]);
    }
    // The outer border of each piece of the zone: its longest loop.
    let mut owner: HashMap<u32, usize> = HashMap::new();
    for (k, g) in groups(zone_tris, &vec![true; zone_tris.len()]).iter().enumerate() { for i in g { for v in zone_tris[*i as usize] { owner.insert(v, k); } } }
    let mut outer: HashMap<usize, (f32, usize)> = HashMap::new();
    for (k, l) in z.iter().enumerate() {
        let length: f32 = (0..l.len()).map(|i| scan.verts[l[i] as usize].distance(scan.verts[l[(i + 1) % l.len()] as usize])).sum();
        let x = outer.entry(owner[&l[0]]).or_insert((length, k));
        if length > x.0 { *x = (length, k); }
    }
    for k in alone { if z[k].len() <= FUSE_EXACT_SMALL_HOLE || !outer.values().any(|x| x.1 == k) { h.fans.push((z[k].clone(), true)); } else { h.drop.push(z[k][0]); } }
    for (i, l) in t.iter().enumerate() { if !claims.contains_key(&i) { if l.len() > FUSE_EXACT_SMALL_HOLE { h.grow.extend(l); } else { h.fans.push((l.clone(), false)); } } }
    Ok(h)
}

fn transplant(teeth: &Mesh, crown: &[bool], scan: &Mesh, c: &Crown, margin: f64, p: &Progress) -> Result<(Mesh, Vec<f32>, usize), String> {
    teeth.bvh();
    let ok: Vec<bool> = scan.verts.par_iter().map(|v| teeth.nearest_within(*v, FUSE_EXACT_TOL as f32).is_some() && c.gum.distance(*v) > margin as f32).collect();
    let facing: Vec<Option<f32>> = (0..scan.tris.len() as u32).into_par_iter().map(|i| {
        if !c.tris[i as usize] || !scan.tris[i as usize].iter().all(|v| ok[*v as usize]) { return None; }
        let q = scan.corners(i).iter().sum::<Vec3>() / 3.0;
        Some(teeth.nearest_within(q, 2.0 * FUSE_EXACT_TOL as f32).map_or(0.0, |n| teeth.face_normal(n.tri).dot(scan.face_normal(i))))
    }).collect();
    let flip = median(facing.iter().flatten().copied().collect()) < 0.0;
    let mut zone: Vec<bool> = facing.iter().map(|d| d.is_some_and(|d| if flip { -d } else { d } >= same_side())).collect();
    // What the zone surrounds belongs to it.
    let mut out = groups(&scan.tris, &zone.iter().map(|z| !z).collect::<Vec<_>>());
    out.sort_by_key(|g| std::cmp::Reverse(g.len()));
    for g in out.iter().skip(1) { for i in g { zone[*i as usize] = true; } }
    clean(&scan.tris, &mut zone);
    for g in groups(&scan.tris, &zone) { if g.len() < FUSE_EXACT_MIN_FACES { for i in g { zone[i as usize] = false; } } }
    let mut force = vec![false; teeth.tris.len()];
    let (z_tris, h) = 'found: {
        for k in 0..FUSE_EXACT_RETRIES {
            p.check()?;
            p.set(0.65 + 0.3 * k as f32 / FUSE_EXACT_RETRIES as f32);
            if !zone.iter().any(|z| *z) { return Err("aucune zone de couronne à greffer".into()); }
            let z_tris: Vec<Tri> = scan.tris.iter().zip(&zone).filter(|x| *x.1).map(|x| if flip { [x.0[2], x.0[1], x.0[0]] } else { *x.0 }).collect();
            let surface = Mesh::new(scan.verts.clone(), z_tris.clone());
            let h = holes(teeth, scan, &surface, &z_tris, &force)?;
                if h.drop.is_empty() && h.grow.is_empty() { break 'found (z_tris, h); }
            if !h.grow.is_empty() {
                let mut ring = vec![false; teeth.verts.len()];
                for v in &h.grow { ring[*v as usize] = true; }
                for _ in 0..2 { let touched: Vec<u32> = teeth.tris.iter().filter(|t| t.iter().any(|v| ring[*v as usize])).flatten().copied().collect(); for v in touched { ring[v as usize] = true; } }
                for (f, t) in force.iter_mut().zip(&teeth.tris) { *f |= t.iter().any(|v| ring[*v as usize]); }
            }
            let drop: HashSet<u32> = h.drop.into_iter().collect();
            for g in groups(&scan.tris, &zone) { if g.iter().any(|i| scan.tris[*i as usize].iter().any(|v| drop.contains(v))) { for i in g { zone[i as usize] = false; } } }
        }
        return Err("bords impossibles à joindre".into());
    };
    let n = teeth.verts.len() as u32;
    let mut pos: Vec<Vec3> = teeth.verts.iter().chain(&scan.verts).copied().collect();
    let mut tris: Vec<Tri> = teeth.tris.iter().zip(&h.keep).filter(|x| *x.1).map(|x| *x.0).collect();
    tris.extend(z_tris.iter().map(|t| t.map(|v| v + n)));
    for (t, z) in &h.pairs { let z: Vec<u32> = z.iter().rev().map(|v| v + n).collect(); tris.extend(zipper(t, &z, &pos)); }
    for (l, on_scan) in &h.fans {
        let l: Vec<u32> = l.iter().map(|v| if *on_scan { v + n } else { *v }).collect();
        let c = pos.len() as u32;
        pos.push(l.iter().map(|v| pos[*v as usize]).sum::<Vec3>() / l.len() as f32);
        for i in 0..l.len() { tris.push([c, l[i], l[(i + 1) % l.len()]]); }
    }
    let all = Mesh::new(pos, tris);
    let (m, from) = all.part(|_| true);
    let is = from.iter().map(|v| if *v < n { crown[*v as usize] } else { true } as u8 as f32).collect();
    Ok((m, is, z_tris.len()))
}

pub fn fuse(scan: &Mesh, chosen: &[f32], to_teeth: &DAffine3, teeth: &Mesh, p: &Progress) -> Result<Fusion, String> {
    p.say("Couronnes de l'empreinte");
    let scan = scan.moved(to_teeth);
    // The seam cannot always be closed where it falls between two teeth: then it is tried again without the crowns
    // chosen for the registration (they take some gum), then a little farther from the gum.
    let (mut first, mut found, mut note) = (None, None, "non demandée".to_string());
    'tries: for (with, margins) in [(true, &FUSE_EXACT_MARGINS[..1]), (false, &FUSE_EXACT_MARGINS[..])] {
        let c = crown_of(&scan, &crown_mask(&scan, if with { chosen } else { &[] }, teeth));
        p.set(0.2);
        let (laid, crown) = match project(teeth, &c, p) { Err(e) if first.is_none() => return Err(e), Err(_) => break, Ok(x) => x };
        for margin in margins.iter().filter(|_| FUSE_EXACT) {
            p.say("Greffe des triangles de l'empreinte");
            match transplant(&laid, &crown, &scan, &c, *margin, p) {
                Ok((m, is, n)) if kernel::repair::is_closed(&m.tris) || !kernel::repair::is_closed(&teeth.tris) => { found = Some((m, is, n, c)); break 'tries; }
                Ok(_) => note = "greffe non fermée".into(),
                Err(e) => { p.check()?; note = e; }
            }
        }
        if first.is_none() { first = Some((laid, crown.iter().map(|c| *c as u8 as f32).collect::<Vec<f32>>(), 0, c)); }
    }
    if found.is_some() { note.clear(); }
    let (mesh, crowns, exact, c) = found.or(first).ok_or("Aucune couronne en face de l'empreinte")?;
    mesh.bvh();
    let mut d: Vec<f64> = c.points.par_iter().filter_map(|s| mesh.nearest_within(*s, 2.0 * FUSE_SNAP_MAX as f32).map(|n| n.distance as f64)).collect();
    d.sort_by(f64::total_cmp);
    Ok(Fusion { fit: summary(&d, 0), max: d.last().copied().unwrap_or(0.0), mesh, crowns, exact, note })
}
