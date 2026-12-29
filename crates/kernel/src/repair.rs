//! Closing a copy of a nearly closed mesh. Nothing existing moves; only patches are added.
use glam::Vec3;
use std::collections::HashMap;

pub const MAX_PERIMETER: f32 = 20.0; // mm: a longer rim is not a defect, it is an open surface

pub struct Repaired {
    pub tris: Vec<[u32; 3]>,
    /// Added triangles start here.
    pub patches_from: usize,
    pub holes: Vec<f32>, // perimeter of each closed hole, mm
    pub doubles: usize,  // pairs of identical triangles facing each other, removed
}

/// Directed edges that no neighbour answers. Empty = closed (each edge is used as often in both directions).
pub fn open_edges(tris: &[[u32; 3]]) -> Vec<(u32, u32)> {
    let mut count: HashMap<(u32, u32), i32> = HashMap::with_capacity(tris.len() * 3 / 2);
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if a < b { *count.entry((a, b)).or_default() += 1; } else { *count.entry((b, a)).or_default() -= 1; }
        }
    }
    let mut out = Vec::new();
    for ((a, b), n) in count { for _ in 0..n.abs() { out.push(if n > 0 { (a, b) } else { (b, a) }); } }
    out.sort_unstable();
    out
}

pub fn is_closed(tris: &[[u32; 3]]) -> bool {
    use rayon::prelude::*;
    // Every directed edge must be answered as often as it is used.
    let key = |a: u32, b: u32| (a.min(b) as u64) << 32 | a.max(b) as u64;
    let mut e: Vec<(u64, bool)> = tris.par_iter().flat_map_iter(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].map(|(a, b)| (key(a, b), a < b))).collect();
    e.par_sort_unstable();
    e.chunk_by(|a, b| a.0 == b.0).all(|c| 2 * c.iter().filter(|x| x.1).count() == c.len())
}

pub fn close(v: &[Vec3], tris: &[[u32; 3]]) -> Result<Repaired, String> {
    // Two identical triangles facing opposite ways enclose nothing: remove both.
    let turned = |t: [u32; 3]| { let k = (0..3).min_by_key(|k| t[*k]).unwrap(); [t[k], t[(k + 1) % 3], t[(k + 2) % 3]] };
    let mut seen: HashMap<[u32; 3], Vec<usize>> = HashMap::with_capacity(tris.len());
    let mut keep = vec![true; tris.len()];
    let mut doubles = 0;
    for (i, t) in tris.iter().enumerate() {
        if let Some(j) = seen.get_mut(&turned([t[0], t[2], t[1]])).and_then(|l| l.pop()) {
            keep[i] = false;
            keep[j] = false;
            doubles += 1;
        } else { seen.entry(turned(*t)).or_default().push(i); }
    }
    let mut out: Vec<_> = tris.iter().zip(&keep).filter(|(_, k)| **k).map(|(t, _)| *t).collect();
    let patches_from = out.len();

    // Unanswered edges always form loops: walk them backwards to get the missing side.
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for (a, b) in open_edges(&out) { next.entry(b).or_default().push(a); }
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut holes = Vec::new();
    for s in starts {
        while next.get(&s).is_some_and(|l| !l.is_empty()) {
            let mut path = vec![s];
            loop {
                let n = next.get_mut(path.last().unwrap()).and_then(|l| l.pop()).ok_or("bord non bouclé")?;
                if let Some(k) = path.iter().position(|p| *p == n) {
                    let ring = path.split_off(k);
                    path.push(n);
                    let length: f32 = (0..ring.len()).map(|i| v[ring[i] as usize].distance(v[ring[(i + 1) % ring.len()] as usize])).sum();
                    if length > MAX_PERIMETER { return Err(format!("trou de {length:.0} mm de tour ({} arêtes) : surface ouverte, pas un défaut", ring.len())); }
                    fill(v, &ring, &mut out);
                    holes.push(length);
                    if path.len() == 1 { break; }
                } else { path.push(n); }
            }
        }
    }
    Ok(Repaired { tris: out, patches_from, holes, doubles })
}

/// Least-area triangulation of a ring (small rings only: cubic time).
pub(crate) fn fill(v: &[Vec3], ring: &[u32], out: &mut Vec<[u32; 3]>) {
    let n = ring.len();
    if n < 3 { return; } // two edges back to back: they already answer each other
    let p = |i: usize| v[ring[i] as usize];
    let mut best = vec![(0.0f32, 0usize); n * n];
    for gap in 2..n {
        for i in 0..n - gap {
            let k = i + gap;
            best[i * n + k] = (i + 1..k).map(|j| (best[i * n + j].0 + best[j * n + k].0 + (p(j) - p(i)).cross(p(k) - p(i)).length(), j)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        }
    }
    let mut todo = vec![(0, n - 1)];
    while let Some((i, k)) = todo.pop() {
        if k < i + 2 { continue; }
        let j = best[i * n + k].1;
        out.push([ring[i], ring[j], ring[k]]);
        todo.extend([(i, j), (j, k)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::bumpy_ball;

    #[test]
    fn closed_stays_the_same_and_holes_are_closed() {
        let m = bumpy_ball(Vec3::ZERO, 30);
        let r = close(&m.verts, &m.tris).unwrap();
        assert_eq!((r.tris.len(), r.holes.len(), r.doubles), (m.tris.len(), 0, 0));
        // Two separate triangles missing, then two holes touching by one vertex.
        let a = m.tris[100];
        let b = m.tris.iter().position(|t| *t != a && t.iter().filter(|i| a.contains(i)).count() == 1).unwrap();
        let holed: Vec<_> = m.tris.iter().enumerate().filter(|(i, _)| ![100, b, 5000].contains(i)).map(|(_, t)| *t).collect();
        let r = close(&m.verts, &holed).unwrap();
        assert!(open_edges(&r.tris).is_empty());
        assert_eq!((r.tris.len(), r.holes.len()), (m.tris.len(), 3));
        // The patches put back exactly the missing triangles, same way round.
        let volume = |t: &[[u32; 3]]| t.iter().map(|t| { let [a, b, c] = t.map(|i| m.verts[i as usize].as_dvec3()); a.dot(b.cross(c)) }).sum::<f64>();
        assert!((volume(&r.tris) - volume(&m.tris)).abs() < 1e-6 * volume(&m.tris));
    }

    #[test]
    fn face_to_face_doubles_are_removed() {
        let m = bumpy_ball(Vec3::ZERO, 10);
        let mut t = m.tris.clone();
        t.extend([[0, 1, 2], [2, 1, 0]]);
        let r = close(&m.verts, &t).unwrap();
        assert_eq!((r.tris.len(), r.doubles), (m.tris.len(), 1));
    }

    #[test]
    fn a_wide_rim_is_refused() {
        let m = bumpy_ball(Vec3::ZERO, 30);
        let half: Vec<_> = m.tris.iter().filter(|t| t.iter().all(|i| m.verts[*i as usize].z > 0.0)).copied().collect();
        assert!(close(&m.verts, &half).is_err());
    }
}
