//! A part of an object replaced by another object. What is kept is kept to the last decimal: the new object is made of
//!   1. every triangle outside the replaced zone, untouched,
//!   2. the patch: a stump of the receiver and the donor melted together, smoothed at the seam only,
//!   3. a strip of triangles between the two borders.
//! Work is done in "plane space": the drawn plane is z = 0 and the replaced side is above.
use crate::blend::{Part, capped, melted};
use crate::mesh::{Mesh, Tri};
use crate::{Progress, topology};
use glam::{DAffine3, DVec2, DVec3, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// mm above the line where the two are blended.
    pub transition: f64,
    /// 0 to 1: the donor's base slimmed to the section of the receiver; the donor given the shape of what it replaces.
    pub neck: f64, pub shape: f64,
    /// Factor on the smoothing of the seam, and the size of the new triangles (mm).
    pub softness: f64, pub cell: f64,
}

pub struct Done {
    pub mesh: Mesh,
    /// The first vertices and triangles of the mesh are the receiver's own; the triangles taken away; the new ones.
    pub same: usize, pub kept: usize, pub replaced: usize, pub new: usize,
    /// Open edges of the new part, and those the receiver already had.
    pub open: usize, pub open_before: usize,
    /// The fineness used, larger than asked for a very big part.
    pub cell: f64,
    pub notes: Vec<String>,
}

/// More triangles than this in the new part, and the cell grows.
const MOST: f64 = 1.5e6;
/// Light smoothing then melted again, several times: one strong smoothing makes spikes.
const ROUNDS: usize = 3;
/// The donor's base comes back to its own shape over this many transitions.
const NECK: f64 = 2.0;
/// mm: the border is raised until it is one clean loop.
const SEARCH: [f64; 8] = [0.0, 0.1, 0.2, 0.35, 0.5, 0.75, 1.0, 1.5];

fn smoothstep(a: f64, b: f64, x: f64) -> f64 { let t = ((x - a) / (b - a).max(1e-9)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn placed(m: &Mesh, to: &DAffine3) -> Vec<DVec3> { m.verts.par_iter().map(|v| to.transform_point3(v.as_dvec3())).collect() }
fn edges(t: Tri) -> [(u32, u32); 3] { [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] }

/// The triangles wholly above a height, in the connected part nearest the plane's origin: the line is drawn on the part
/// one means, and another one the plane also crosses is left alone.
fn above(v: &[DVec3], tris: &[Tri], height: f64) -> Vec<bool> {
    let up: Vec<bool> = tris.par_iter().map(|t| t.iter().all(|i| v[*i as usize].z > height)).collect();
    let mut shared: Vec<(u64, u32)> = tris.par_iter().enumerate().filter(|(i, _)| up[*i]).flat_map_iter(|(i, t)| edges(*t).map(|(a, b)| ((a.min(b) as u64) << 32 | a.max(b) as u64, i as u32))).collect();
    shared.par_sort_unstable();
    let mut join = topology::Joined((0..tris.len() as u32).collect());
    for w in shared.windows(2) { if w[0].0 == w[1].0 { join.join(w[0].1, w[1].1); } }
    let Some(first) = (0..tris.len()).filter(|i| up[*i]).min_by(|a, b| v[tris[*a][0] as usize].length_squared().total_cmp(&v[tris[*b][0] as usize].length_squared())) else { return up };
    let root = join.root(first as u32);
    (0..tris.len()).map(|i| up[i] && join.root(i as u32) == root).collect()
}

/// Directed edges put end to end, when they make exactly one simple loop.
fn one_loop(pairs: &[(u32, u32)]) -> Option<Vec<u32>> {
    if pairs.len() < 3 { return None; }
    let next: HashMap<u32, u32> = pairs.iter().copied().collect();
    if next.len() != pairs.len() { return None; }
    let mut out = vec![pairs[0].0];
    loop {
        let n = *next.get(out.last().unwrap())?;
        if n == out[0] { break; }
        if out.len() >= pairs.len() { return None; }
        out.push(n);
    }
    (out.len() == pairs.len()).then_some(out)
}
/// The border between a zone and the rest, walked as the kept triangles use it.
fn border(tris: &[Tri], zone: &[bool]) -> Option<Vec<u32>> {
    let inside: std::collections::HashSet<(u32, u32)> = tris.iter().zip(zone).filter(|x| *x.1).flat_map(|(t, _)| edges(*t)).map(|(a, b)| (a.min(b), a.max(b))).collect();
    let l: Vec<(u32, u32)> = tris.iter().zip(zone).filter(|x| !*x.1).flat_map(|(t, _)| edges(*t)).filter(|(a, b)| inside.contains(&(*a.min(b), *a.max(b)))).collect();
    one_loop(&l)
}

const NOTHING: &str = "Rien à remplacer de ce côté de la ligne : inversez le côté";
fn find(v: &[DVec3], tris: &[Tri]) -> Result<(Vec<bool>, Vec<u32>), String> {
    for (i, h) in SEARCH.into_iter().enumerate() {
        let zone = above(v, tris, h);
        if !zone.contains(&true) { if i == 0 { return Err(NOTHING.into()); } break; }
        if let Some(l) = border(tris, &zone) { return Ok((zone, l)); }
    }
    Err("La ligne ne fait pas un tour complet et net de l'objet (trou, ou deux branches coupées) : déplacez-la un peu".into())
}

/// The part of an object a line selects, to be shown before anything is made. `whole`: its border must be one clean
/// loop, as for a replaced part. Otherwise exactly what `keep_side` keeps.
pub fn selected(m: &Mesh, to_plane: &DAffine3, whole: bool) -> Result<Mesh, String> {
    if !whole { return keep_side(m, to_plane); }
    let zone = find(&placed(m, to_plane), &m.tris)?.0;
    if !zone.contains(&true) { return Err("Rien de ce côté de la ligne : inversez le côté".into()); }
    Ok(m.part(|t| zone[t as usize]).0)
}

/// The surface above a height, cut exactly along it. Vertices, and the triangles left.
fn clipped(v: &[DVec3], tris: &[Tri], height: f64) -> (Vec<DVec3>, Vec<Tri>) {
    let on: Vec<bool> = v.par_iter().map(|p| p.z > height).collect();
    let (mut verts, mut out) = (v.to_vec(), vec![]);
    let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
    for t in tris {
        let n = t.iter().filter(|i| on[**i as usize]).count();
        if n == 3 { out.push(*t); }
        if n == 0 || n == 3 { continue; }
        let k = (0..3).find(|k| on[t[*k] as usize] == (n == 1)).unwrap();
        let [a, b, c] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
        let mut between = |p: u32, q: u32| *cut.entry((p.min(q), p.max(q))).or_insert_with(|| {
            let (x, y) = (v[p.min(q) as usize], v[p.max(q) as usize]);
            let mut at = x.lerp(y, (height - x.z) / (y.z - x.z));
            at.z = height;
            verts.push(at);
            verts.len() as u32 - 1
        });
        let (x, y) = (between(a, b), between(a, c));
        if n == 1 { out.push([a, x, y]); } else { out.extend([[x, b, c], [x, c, y]]); }
    }
    let mut number = vec![u32::MAX; verts.len()];
    let mut used = vec![];
    for t in &mut out { for i in t { let n = &mut number[*i as usize]; if *n == u32::MAX { *n = used.len() as u32; used.push(verts[*i as usize]); } *i = *n; } }
    (used, out)
}

/// The part of an object under a line: cut flat, closed, and only the piece the line is drawn on (the shoulders of a
/// bust go with its stand). In the object's own coordinates.
pub fn keep_side(m: &Mesh, to_plane: &DAffine3) -> Result<Mesh, String> {
    let (v, t) = clipped(&placed(m, to_plane), &m.tris, 0.0);
    if t.is_empty() { return Err("Rien de ce côté de la ligne : inversez le côté".into()); }
    let (label, _) = topology::components(v.len(), &t);
    let near = label[(0..t.len()).min_by(|a, b| v[t[*a][0] as usize].length_squared().total_cmp(&v[t[*b][0] as usize].length_squared())).unwrap()];
    let mut tris: Vec<Tri> = t.into_iter().zip(&label).filter(|(_, l)| **l == near).map(|(t, _)| t).collect();
    let mut v = v;
    // The face of the cut, then the holes the object already had.
    let (flat, holes): (Vec<Vec<u32>>, Vec<Vec<u32>>) = topology::rims(&tris).into_iter().map(|mut l| { l.reverse(); l }).partition(|l| l.iter().all(|i| v[*i as usize].z.abs() < 1e-9));
    let points: Vec<u32> = flat.iter().flatten().copied().collect();
    // Seen from below, where the new face looks.
    let face = crate::solid::triangulate(&flat.iter().map(|l| l.iter().map(|i| { let p = v[*i as usize]; [p.x, -p.y] }).collect()).collect::<Vec<_>>());
    let mut closed = tris.clone();
    closed.extend(face.iter().map(|t| t.map(|i| points[i as usize])));
    let fan = |v: &mut Vec<DVec3>, tris: &mut Vec<Tri>, l: &[u32]| {
        let c = v.len() as u32;
        v.push(l.iter().map(|i| v[*i as usize]).sum::<DVec3>() / l.len() as f64);
        tris.extend((0..l.len()).map(|i| [l[i], l[(i + 1) % l.len()], c]));
    };
    for l in &holes { fan(&mut v, &mut closed, l); }
    if !crate::repair::is_closed(&closed) { for l in flat.iter().chain(&holes) { fan(&mut v, &mut tris, l); } closed = tris; }
    let back = to_plane.inverse();
    Ok(Mesh::new(v.iter().map(|p| back.transform_point3(*p).as_vec3()).collect(), closed).part(|_| true).0)
}

// --- The donor adapted

const BINS: usize = 90;
fn middle_of(s: &[[Vec3; 2]]) -> DVec2 {
    let (mut sum, mut all) = (DVec2::ZERO, 0.0);
    for [a, b] in s { let (a, b) = (a.as_dvec3().truncate(), b.as_dvec3().truncate()); let l = a.distance(b); sum += (a + b) / 2.0 * l; all += l; }
    sum / all.max(1e-9)
}
/// A value known at some of the directions around, read anywhere between them.
fn around(v: &[f64], x: f64) -> f64 { let n = v.len(); let f = x.floor(); let i = (f as i64).rem_euclid(n as i64) as usize; v[i] + (v[(i + 1) % n] - v[i]) * (x - f) }
/// Outer radius of a section in every direction around a point; nothing if it does not go round it.
fn profile(s: &[[Vec3; 2]], c: DVec2) -> Option<Vec<f64>> {
    let mut r = vec![0.0f64; BINS];
    for [a, b] in s {
        let (a, b) = (a.as_dvec3().truncate(), b.as_dvec3().truncate());
        for k in 0..9 {
            let p = a.lerp(b, k as f64 / 8.0) - c;
            let i = ((p.y.atan2(p.x) / std::f64::consts::TAU).rem_euclid(1.0) * BINS as f64) as usize % BINS;
            r[i] = r[i].max(p.length());
        }
    }
    let known: Vec<usize> = (0..BINS).filter(|i| r[*i] > 0.0).collect();
    if (known.len() as f64) < 0.8 * BINS as f64 { return None; }
    for w in 0..known.len() {
        let (a, b) = (known[w], known[(w + 1) % known.len()]);
        let gap = (b + BINS - a) % BINS;
        for k in 1..gap { r[(a + k) % BINS] = r[a] + (r[b] - r[a]) * k as f64 / gap as f64; }
    }
    Some(r)
}

/// The donor's base slimmed to the receiver's section: fully at `height` and below, not at all above `end`. Never
/// widened (the stump fills the rest). `None`: the two sections do not go round a common centre.
fn slim(donor: &Mesh, host: &Mesh, height: f64, end: f64, factor: f64) -> Option<Mesh> {
    let (h, d) = (host.section(Vec3::Z, height as f32), donor.section(Vec3::Z, height as f32));
    if h.is_empty() || d.is_empty() { return None; }
    let ends = (middle_of(&d), middle_of(&h));
    let (c, target, now) = [0.5, 0.25, 0.75, 0.0, 1.0].into_iter().find_map(|t| { let c = ends.0.lerp(ends.1, t); Some((c, profile(&h, c)?, profile(&d, c)?)) })?;
    let mut inward: Vec<f64> = target.iter().zip(&now).map(|(a, b)| (a - b).min(0.0)).collect();
    for _ in 0..4 { let v = inward.clone(); for i in 0..BINS { inward[i] = (v[(i + BINS - 1) % BINS] + 2.0 * v[i] + v[(i + 1) % BINS]) / 4.0; } }
    Some(Mesh::new(donor.verts.par_iter().map(|p| {
        let q = p.as_dvec3();
        let w = factor * (1.0 - smoothstep(height, end, q.z));
        if w <= 0.0 { return *p; }
        let flat = q.truncate() - c;
        let r = flat.length().max(1e-9);
        let turn = (flat.y.atan2(flat.x) / std::f64::consts::TAU).rem_euclid(1.0) * BINS as f64 - 0.5;
        // What sticks out of the neck is moved, not stretched.
        let to = q.truncate() + flat / r * w * around(&inward, turn) * (r / around(&now, turn)).min(1.0);
        to.extend(q.z).as_vec3()
    }).collect(), donor.tris.clone()))
}

/// The donor's overall shape brought towards that of the part it replaces, its details kept: along each direction from
/// the centre, everything is scaled by the same smooth ratio.
fn shape(donor: &Mesh, zone: &Mesh, factor: f64) -> Option<Mesh> {
    let (mut c, mut all) = (Vec3::ZERO, 0.0);
    for t in 0..zone.tris.len() as u32 { let a = zone.cross(t).length(); let [x, y, z] = zone.corners(t); c += (x + y + z) / 3.0 * a; all += a; }
    let c = c / all;
    const ROWS: usize = 24;
    const COLS: usize = 48;
    let far = 10.0 * (zone.max.max(donor.max) - zone.min.min(donor.min)).max_element();
    let (pi, tau) = (std::f64::consts::PI, std::f64::consts::TAU);
    let known: Vec<Option<f64>> = (0..ROWS * COLS).into_par_iter().map(|k| {
        let (a, b) = (((k / COLS) as f64 + 0.5) * pi / ROWS as f64, ((k % COLS) as f64 + 0.5) * tau / COLS as f64);
        let d = DVec3::new(a.sin() * b.cos(), a.sin() * b.sin(), a.cos()).as_vec3();
        // The outer surface: from far away towards the centre.
        let radius = |m: &Mesh| m.hit(c + d * far, -d).filter(|h| h.0 <= far).map(|h| (far - h.0) as f64);
        let (z, o) = (radius(zone)?, radius(donor)?);
        (o > 1e-6).then(|| (z / o).clamp(0.4, 2.5))
    }).collect();
    if (known.iter().flatten().count() as f64) < 0.4 * (ROWS * COLS) as f64 { return None; }
    let mut v: Vec<f64> = known.iter().map(|k| k.unwrap_or(1.0)).collect();
    for step in 0..12 {
        let at = |i: i64, j: i64| v[i.clamp(0, ROWS as i64 - 1) as usize * COLS + j.rem_euclid(COLS as i64) as usize];
        v = (0..ROWS * COLS).map(|k| {
            let (i, j) = ((k / COLS) as i64, (k % COLS) as i64);
            let blur = (at(i - 1, j) + at(i + 1, j) + at(i, j - 1) + at(i, j + 1) + 2.0 * at(i, j)) / 6.0;
            if step < 8 && known[k].is_some() { v[k] * 0.5 + blur * 0.5 } else { blur }
        }).collect();
    }
    let c = c.as_dvec3();
    Some(Mesh::new(donor.verts.par_iter().map(|p| {
        let d = p.as_dvec3() - c;
        let row = ((d.z / d.length().max(1e-9)).clamp(-1.0, 1.0).acos() / pi * ROWS as f64 - 0.5).clamp(0.0, ROWS as f64 - 1.001);
        let col = (d.y.atan2(d.x) / tau).rem_euclid(1.0) * COLS as f64 - 0.5;
        let i = row as usize;
        let line = |i: usize| around(&v[i * COLS..(i + 1) * COLS], col);
        let s = line(i) + (line(i + 1) - line(i)) * (row - i as f64);
        (c + d * (1.0 + factor * (s - 1.0))).as_vec3()
    }).collect(), donor.tris.clone()))
}

// --- Merged, smoothed, joined

fn biggest(m: Mesh) -> Mesh {
    let (label, n) = topology::components(m.verts.len(), &m.tris);
    if n < 2 { return m; }
    let mut count = vec![0usize; n];
    for l in &label { count[*l as usize] += 1; }
    let most = (0..n).max_by_key(|i| count[*i]).unwrap() as u32;
    m.part(|t| label[t as usize] == most).0
}

/// Each vertex drawn to the mean of its neighbours by its weight; the others do not move at all.
fn soften(m: Mesh, weight: &[f32], times: usize, p: &Progress) -> Result<Mesh, String> {
    let list: Vec<u32> = (0..m.verts.len() as u32).filter(|i| weight[*i as usize] > 0.0).collect();
    let near = topology::neighbours(m.verts.len(), &m.tris);
    let mut v = m.verts;
    for k in 0..times {
        if k % 16 == 0 { p.check()?; }
        let new: Vec<Vec3> = list.par_iter().with_min_len(2048).map(|i| { let l = near.of(*i); let q = v[*i as usize]; q.lerp(l.iter().map(|k| v[*k as usize]).sum::<Vec3>() / l.len().max(1) as f32, 0.6 * weight[*i as usize]) }).collect();
        for (i, q) in list.iter().zip(new) { v[*i as usize] = q; }
    }
    Ok(Mesh::new(v, m.tris))
}

/// Triangles between two borders, both given as the triangles beside them use them: the shortest way across, all in all.
fn zip(ring: &[(u32, DVec3)], edge: &[(u32, DVec3)]) -> Vec<Tri> {
    let r: Vec<_> = ring.iter().rev().copied().collect();
    let first = (0..edge.len()).min_by(|a, b| edge[*a].1.distance_squared(r[0].1).total_cmp(&edge[*b].1.distance_squared(r[0].1))).unwrap();
    let (n, m) = (r.len(), edge.len());
    let (r, q) = (|i: usize| r[i % n], |j: usize| edge[(first + j) % m]);
    let mut best = vec![0f32; (n + 1) * (m + 1)];
    for i in 0..=n { for j in 0..=m {
        let from = match (i, j) { (0, 0) => 0.0, (0, _) => best[j - 1], (_, 0) => best[(i - 1) * (m + 1)], _ => best[(i - 1) * (m + 1) + j].min(best[i * (m + 1) + j - 1]) };
        best[i * (m + 1) + j] = from + r(i).1.distance_squared(q(j).1) as f32;
    } }
    let (mut i, mut j, mut out) = (n, m, vec![]);
    while i + j > 0 {
        if j == 0 || i > 0 && best[(i - 1) * (m + 1) + j] <= best[i * (m + 1) + j - 1] { out.push([r(i - 1).0, r(i).0, q(j).0]); i -= 1; }
        else { out.push([q(j).0, q(j - 1).0, r(i).0]); j -= 1; }
    }
    out
}

/// The zone of `host` above the plane replaced by `donor`, in the host's coordinates. Neither is changed.
pub fn replace(host: &Mesh, host_to: &DAffine3, donor: &Mesh, donor_to: &DAffine3, r: &Rules, p: &Progress) -> Result<Done, String> {
    p.say("Zone à remplacer");
    let at = placed(host, host_to);
    let (zone, ring) = find(&at, &host.tris)?;
    let flat = Mesh::new(at.iter().map(|v| v.as_vec3()).collect(), host.tris.clone());
    let old = flat.part(|t| zone[t as usize]).0;
    let mut donor = Mesh::new(placed(donor, donor_to).iter().map(|v| v.as_vec3()).collect(), donor.tris.clone());
    let mut notes = vec![];
    // Heights, from the line up: the border kept, the border of the patch, the top of the stump.
    let t = r.transition;
    let over = ring.iter().map(|i| at[*i as usize].z).fold(f64::MIN, f64::max);
    if over > t.max(1.0) { return Err("Les triangles de l'objet sont trop grands à cet endroit : « Nettoyer le maillage », puis « Refaire le maillage »".into()); }
    let cut = over + (3.0 * r.cell).max(0.1 * t);
    if (old.max.z as f64) < cut + 0.3 * t { return Err("La ligne passe trop près du bout de l'objet : reculez-la, ou réduisez la transition".into()); }
    let top = t.max(cut + 0.5 * t).min(old.max.z as f64 - 0.05 * t);
    let middle = (cut + top) / 2.0;
    if (donor.max.z as f64) < top { return Err("L'objet à poser est du côté gardé de la ligne : inversez le côté, ou déplacez-le".into()); }
    if r.shape > 0.0 { match shape(&donor, &old, r.shape) { Some(m) => donor = m, None => notes.push("Forme d'origine non reprise : centrez mieux l'objet sur la zone".into()) } }
    if donor.min.z as f64 > middle { return Err(format!("Les deux ne se touchent pas : rapprochez l'objet d'environ {:.1} mm", donor.min.z as f64 - cut).replace('.', ",")); }
    if r.neck > 0.0 { match slim(&donor, &old, middle, middle + NECK * t, r.neck) { Some(m) => donor = m, None => notes.push("Base non ajustée : elle ne couvre pas tout le col".into()) } }
    p.set(0.05);
    let (stump, piece) = (capped(&old), capped(&donor));
    let from = (cut + middle) / 2.0;
    let area = clipped_area(&piece, from) + old.area();
    let mut cell = r.cell;
    let least = (2.0 * area / MOST).sqrt();
    if cell < least { cell = least; notes.push(format!("Grande pièce : finesse ramenée à {cell:.2} mm").replace('.', ",")); }
    let times = ((r.softness * (t / 3.0).powi(2) * 1.2 / (cell * cell)) as usize).min(1500);
    let rounds = if times > 0 { ROUNDS } else { 1 };
    let mut m = Mesh::new(vec![], vec![]);
    for k in 0..rounds {
        p.say(format!("Raccord {} / {rounds}", k + 1));
        p.set(0.05 + 0.85 * k as f32 / rounds as f32);
        m = if k == 0 { melted(&[Part { mesh: &stump, side: Some((false, top)) }, Part { mesh: &piece, side: Some((true, from)) }], cell, p)? } else { melted(&[Part { mesh: &m, side: None }], cell, p)? };
        m = biggest(m);
        if m.is_empty() { return Err("La fusion a échoué : l'objet est peut-être troué, réparez-le d'abord".into()); }
        let w: Vec<f32> = m.verts.par_iter().map(|v| { let z = v.z as f64; (smoothstep(cut - cell, cut + 0.3 * t, z) * (1.0 - smoothstep(top, top + 0.8 * t, z))) as f32 }).collect();
        // What a pass smooths goes with the square of the edges: as much, all in all, as on the even squares of the add-on.
        let (sum, n) = m.tris.iter().filter(|t| t.iter().any(|i| w[*i as usize] > 0.0)).flat_map(|t| edges(*t)).fold((0.0, 0usize), |(s, n), (a, b)| (s + m.verts[a as usize].distance_squared(m.verts[b as usize]) as f64, n + 1));
        let times = (times as f64 * 4.0 / 3.0 * cell * cell * n as f64 / sum.max(1e-12)).min(4.0 * times as f64) as usize;
        m = soften(m, &w, times, p)?;
    }
    if (m.max.z as f64) < top + 0.5 * cell { return Err("Les deux objets ne se touchent pas : rapprochez-les".into()); }
    p.check()?;
    p.say("Bord cousu");
    p.set(0.92);
    let (new, mut tris) = clipped(&m.verts.iter().map(|v| v.as_dvec3()).collect::<Vec<_>>(), &m.tris, cut);
    let edge = one_loop(&crate::repair::open_edges(&tris)).ok_or("Le bord de la nouvelle partie n'est pas net : augmentez la transition ou bougez la ligne")?;
    let (kept, number) = host.part(|t| !zone[t as usize]);
    let place: HashMap<u32, u32> = number.iter().enumerate().map(|(i, v)| (*v, i as u32)).collect();
    let base = kept.verts.len() as u32;
    for t in &mut tris { *t = t.map(|i| i + base); }
    tris.extend(zip(&ring.iter().map(|i| (place[i], at[*i as usize])).collect::<Vec<_>>(), &edge.iter().map(|i| (i + base, new[*i as usize])).collect::<Vec<_>>()));
    let back = host_to.inverse();
    let (same, n, added) = (kept.verts.len(), kept.tris.len(), tris.len());
    let mut verts = kept.verts;
    verts.extend(new.iter().map(|v| back.transform_point3(*v).as_vec3()));
    let mut all = kept.tris;
    all.extend(tris);
    let open = crate::repair::open_edges(&all).iter().filter(|(a, b)| *a >= base || *b >= base).count();
    Ok(Done { mesh: Mesh::new(verts, all), same, kept: n, replaced: zone.iter().filter(|z| **z).count(), new: added, open, open_before: crate::repair::open_edges(&host.tris).len(), cell, notes })
}
fn clipped_area(m: &Mesh, z: f64) -> f64 { (0..m.tris.len() as u32).into_par_iter().filter(|t| m.corners(*t).iter().any(|p| p.z as f64 > z)).map(|t| m.cross(t).length() as f64 / 2.0).sum() }

/// Triangles of an object that are, to the last decimal, triangles of another one.
pub fn unchanged(m: &Mesh, of: &Mesh) -> usize { same(m, of).iter().filter(|s| **s).count() }
pub fn same(m: &Mesh, of: &Mesh) -> Vec<bool> {
    let key = |c: [Vec3; 3]| { let mut k = c.map(|p| p.to_array().map(|x| (x + 0.0).to_bits())); let f = (0..3).min_by_key(|i| k[*i]).unwrap(); k.rotate_left(f); k };
    let mut all: Vec<_> = (0..of.tris.len() as u32).into_par_iter().map(|t| key(of.corners(t))).collect();
    all.par_sort_unstable();
    (0..m.tris.len() as u32).into_par_iter().map(|t| all.binary_search(&key(m.corners(t))).is_ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{repair, shapes};
    use glam::DQuat;

    pub const RULES: Rules = Rules { transition: 3.0, neck: 1.0, shape: 0.0, softness: 1.0, cell: 0.15 };

    /// A block with two pillars; the plane crosses both, its origin is on the first.
    fn host() -> Mesh {
        let pillar = |x: f64| shapes::tube(&(0..=30).map(|i| DVec3::new(x, 0.0, -2.0 + i as f64)).collect::<Vec<_>>(), |i| 5.0 + 0.3 * (i as f64 * 0.4).sin(), 48);
        let one = crate::solid::boolean(&shapes::slab(DVec3::new(15.0, 0.0, -5.0), [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(50.0, 20.0, 10.0)), &pillar(0.0), &DAffine3::IDENTITY, crate::solid::Op::Union).unwrap().mesh;
        crate::solid::boolean(&one, &pillar(30.0), &DAffine3::IDENTITY, crate::solid::Op::Union).unwrap().mesh
    }
    /// The plane at mid-height of the pillars, a little tilted, as a drawn line would be.
    fn plane() -> DAffine3 { DAffine3::from_rotation_translation(DQuat::from_rotation_x(0.12), DVec3::new(0.0, -5.0, 14.0)).inverse() }
    fn head() -> Mesh { shapes::ball(Vec3::new(1.0, 0.5, 24.0), 60, |d| 9.0 + 0.8 * (d.x * 6.0).sin() * (d.y * 5.0).cos()) }

    #[test]
    fn a_head_on_a_pillar_and_the_rest_untouched() {
        let (h, d) = (host(), head());
        let r = replace(&h, &plane(), &d, &plane(), &RULES, &Default::default()).unwrap();
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        assert!(repair::is_closed(&r.mesh.tris) && r.open == 0 && r.open_before == 0);
        assert_eq!(topology::components(r.mesh.verts.len(), &r.mesh.tris).1, 1);
        // What is kept is kept to the last bit, in the same order; the other pillar is part of it.
        assert_eq!((unchanged(&r.mesh, &h), r.kept + r.replaced), (r.kept, h.tris.len()));
        assert!(same(&r.mesh, &h)[..r.kept].iter().all(|s| *s));
        assert!(r.mesh.verts[..r.same].iter().any(|v| v.x > 25.0 && v.z > 27.0));
        // Far from the seam the donor is itself, to a part of the fineness.
        let far = r.mesh.verts[r.same..].iter().filter(|v| v.z > 27.0).map(|v| d.nearest(*v).distance).fold(0.0, f32::max);
        assert!(far < 0.08, "{far}");
        // No spike nor fold at the seam: neighbours of the new part look the same way.
        let n = r.mesh.normals();
        let sharp = r.mesh.tris[r.kept..].iter().filter(|t| (0..3).any(|k| n[t[k] as usize].dot(n[t[(k + 1) % 3] as usize]) < 0.5)).count();
        assert_eq!(sharp, 0);
        assert!(r.mesh.volume() > h.volume());
    }

    #[test]
    #[ignore] // cargo test --release -- --ignored --nocapture swap
    fn timed_at_full_fineness() {
        let d = shapes::ball(Vec3::new(1.0, 0.5, 40.0), 500, |d| 25.0 + 0.8 * (d.x * 26.0).sin() * (d.y * 25.0).cos());
        let t = std::time::Instant::now();
        let r = replace(&host(), &plane(), &d, &plane(), &Rules { cell: 0.08, ..RULES }, &Default::default()).unwrap();
        println!("{} triangles, {:.2} mm, {:?}, {:?}", r.new, r.cell, r.notes, t.elapsed());
        assert!(repair::is_closed(&r.mesh.tris));
    }

    #[test]
    fn refused_in_words() {
        let (h, d) = (host(), head());
        let say = |a: &DAffine3, b: &DAffine3| replace(&h, a, &d, b, &RULES, &Default::default()).err().unwrap();
        let up = |z: f64| DAffine3::from_translation(DVec3::Z * -z);
        assert!(say(&up(40.0), &up(40.0)).contains("Rien à remplacer"));
        assert!(say(&up(27.0), &up(27.0)).contains("trop près du bout"));
        assert!(say(&up(14.0), &up(4.0)).contains("rapprochez l'objet d'environ"));
        assert!(say(&up(14.0), &up(60.0)).contains("côté gardé"));
        // Through a hole of the pillar, no clean loop.
        let holed = h.part(|t| { let c = h.corners(t); let m = (c[0] + c[1] + c[2]) / 3.0; !(m.x.abs() < 3.0 && m.y < -4.0 && (12.0..17.0).contains(&m.z)) }).0;
        assert!(replace(&holed, &up(14.0), &d, &up(14.0), &RULES, &Default::default()).err().unwrap().contains("tour complet"));
        // A pillar made of long triangles has no place to be cut.
        let long = shapes::cone(DVec3::Z * -2.0, DVec3::Z * 28.0, 5.0, 5.0, 48);
        assert!(replace(&long, &up(14.0), &d, &up(14.0), &RULES, &Default::default()).err().unwrap().contains("Refaire le maillage"));
        let stop = Progress::default();
        stop.stop();
        assert_eq!(replace(&h, &plane(), &d, &plane(), &RULES, &stop).err().unwrap(), "Arrêté");
    }

    #[test]
    fn the_chosen_part_of_a_donor() {
        // A ball on a neck, on a wide stand: the line through the neck, the stand goes.
        let u = |a: &Mesh, b: &Mesh| crate::solid::boolean(a, b, &DAffine3::IDENTITY, crate::solid::Op::Union).unwrap().mesh;
        let bust = u(&u(&shapes::sphere(Vec3::Z * 20.0, 8.0, 40), &shapes::cone(DVec3::ZERO, DVec3::Z * 18.0, 3.0, 3.0, 48)), &shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(30.0, 20.0, 4.0)));
        // A post of the stand as high as the head is left out too.
        let bust = u(&bust, &shapes::cone(DVec3::X * 13.0, DVec3::new(13.0, 0.0, 25.0), 1.5, 1.5, 24));
        let line = DAffine3::from_translation(DVec3::new(0.0, 3.0, -8.0));
        let kept = keep_side(&bust, &line).unwrap();
        assert!(repair::is_closed(&kept.tris) && kept.volume() > 0.0);
        assert!((kept.min.z - 8.0).abs() < 1e-5 && kept.max.x < 8.1, "{} {}", kept.min.z, kept.max.x);
        let exact = crate::solid::solid(&u(&shapes::sphere(Vec3::Z * 20.0, 8.0, 40), &shapes::cone(DVec3::ZERO, DVec3::Z * 18.0, 3.0, 3.0, 48)), &DAffine3::IDENTITY).unwrap().half(DVec3::Z, 8.0).volume();
        assert!((kept.volume() / exact - 1.0).abs() < 1e-4, "{} {exact}", kept.volume());
        // What is shown is exactly what is kept; the zone to replace stops at whole triangles.
        let shown = selected(&bust, &line, false).unwrap();
        assert!(shown.verts == kept.verts && shown.tris == kept.tris);
        assert!(selected(&bust, &line, true).unwrap().min.z >= 8.0);
        // A pipe keeps its bore; a hollow that only opens under the line is filled, as in the add-on; an open one is closed.
        let tube = |end: f64| crate::solid::boolean(&shapes::cone(DVec3::ZERO, DVec3::Z * 20.0, 6.0, 6.0, 48), &shapes::cone(DVec3::Z * -1.0, DVec3::Z * end, 3.0, 3.0, 48), &DAffine3::IDENTITY, crate::solid::Op::Difference).unwrap().mesh;
        let ring = (48.0 / 2.0) * (std::f64::consts::TAU / 48.0).sin();
        for (end, area) in [(21.0, 27.0), (10.0, 36.0)] {
            let k = keep_side(&tube(end), &DAffine3::from_translation(DVec3::new(-6.0, 0.0, -5.0))).unwrap();
            assert!(repair::is_closed(&k.tris) && (k.volume() / (ring * area * 15.0) - 1.0).abs() < 1e-3, "{end} {}", k.volume());
        }
        let open = bust.part(|t| bust.corners(t)[0].z < 27.5).0;
        assert!(repair::is_closed(&keep_side(&open, &line).unwrap().tris));
        assert!(keep_side(&bust, &DAffine3::from_translation(DVec3::Z * -90.0)).is_err());
    }
}
