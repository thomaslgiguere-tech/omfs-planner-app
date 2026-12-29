//! The ragged open border of an intraoral scan, cleaned. Kept vertices never move.
use crate::cloud::Cloud;
use crate::mesh::{Mesh, Tri};
use crate::repair::open_edges;
use crate::topology::{components, faces};
use std::collections::HashSet;

fn key(a: u32, b: u32) -> (u32, u32) { (a.min(b), a.max(b)) }

/// Removes a band (mm) along the open border, then the spikes left on it (sharper than `spike` degrees) and the
/// pieces smaller than `least` of the whole area. Returns the surface and where each vertex comes from.
pub fn clean(m: &Mesh, band: f32, spike: f32, least: f64) -> (Mesh, Vec<u32>) {
    let mut keep = vec![true; m.tris.len()];
    let rim: HashSet<u32> = open_edges(&m.tris).into_iter().flat_map(|e| [e.0, e.1]).collect();
    if !rim.is_empty() && band > 0.0 {
        let c = Cloud::new(rim.iter().map(|v| m.verts[*v as usize]).collect());
        let near: Vec<bool> = m.verts.iter().map(|v| c.nearest(*v, band).is_some()).collect();
        for (k, t) in keep.iter_mut().zip(&m.tris) { *k = !t.iter().any(|v| near[*v as usize]); }
    }
    let around = faces(m.verts.len(), &m.tris);
    for _ in 0..20 {
        let left: Vec<Tri> = m.tris.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
        let open: HashSet<(u32, u32)> = open_edges(&left).into_iter().map(|e| key(e.0, e.1)).collect();
        let mut ends = std::collections::HashMap::<u32, u32>::new();
        for e in &open { *ends.entry(e.0).or_default() += 1; *ends.entry(e.1).or_default() += 1; }
        let mut drop = HashSet::new();
        // Only the triangles on the border can be spikes.
        for v in ends.keys() { for t in around.of(*v) {
            if !keep[*t as usize] { continue; }
            let [a, b, c] = m.tris[*t as usize];
            let free = [open.contains(&key(a, b)), open.contains(&key(b, c)), open.contains(&key(c, a))];
            let sharp = |p: u32, q: u32, r: u32| { let [p, q, r] = [p, q, r].map(|i| m.verts[i as usize]); (q - p).angle_between(r - p).to_degrees() < spike };
            // Two free edges meeting in a sharp tip, three free edges, or two fans joined at one point.
            if free == [true; 3] || (free[0] && free[1] && sharp(b, a, c)) || (free[1] && free[2] && sharp(c, a, b)) || (free[2] && free[0] && sharp(a, b, c)) || ends[v] > 2 { drop.insert(*t); }
        } }
        if drop.is_empty() { break; }
        for t in drop { keep[t as usize] = false; }
    }
    let (left, from) = m.part(|t| keep[t as usize]);
    let (ids, n) = components(left.verts.len(), &left.tris);
    let mut area = vec![0.0; n];
    for (i, k) in ids.iter().enumerate() { area[*k as usize] += left.cross(i as u32).length() as f64; }
    let all: f64 = area.iter().sum();
    let (out, again) = left.part(|t| area[ids[t as usize] as usize] >= least * all);
    (out, again.into_iter().map(|i| from[i as usize]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn border_band_spikes_and_crumbs() {
        let n = 40u32;
        let v: Vec<Vec3> = (0..=n).flat_map(|i| (0..=n).map(move |j| Vec3::new(i as f32 * 0.5, j as f32 * 0.5, 0.0))).collect();
        let k = |i: u32, j: u32| i * (n + 1) + j;
        let mut t: Vec<Tri> = (0..n).flat_map(|i| (0..n).flat_map(move |j| [[k(i, j), k(i + 1, j), k(i + 1, j + 1)], [k(i, j), k(i + 1, j + 1), k(i, j + 1)]])).collect();
        let mut v = v;
        for p in [[50.0, 0.0, 0.0], [52.0, 0.0, 0.0], [50.0, 2.0, 0.0]] { v.push(p.into()); }
        let l = v.len() as u32;
        t.push([l - 3, l - 2, l - 1]);
        let m = Mesh::new(v, t);
        let (c, from) = clean(&m, 1.0, 60.0, 0.02);
        assert!(c.min.x >= 1.0 && c.max.x <= 19.0 && c.verts.len() > 900, "{:?} {:?}", c.min, c.max);
        assert!(c.verts.iter().zip(&from).all(|(p, i)| *p == m.verts[*i as usize]));
        let (same, _) = clean(&m, 0.0, 10.0, 0.0);
        assert_eq!(same.tris.len(), m.tris.len() - 1); // the lone triangle is a spike
    }
}
