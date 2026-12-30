//! Closed surfaces melted into one, on a grid as fine as wanted: only the blocks a surface goes through are computed.
use crate::mesh::{Mesh, Tri, closest_on_triangle};
use crate::{Progress, iso};
use glam::{DMat3, DVec3, Vec3};
use rayon::prelude::*;

/// A surface, and the side of a horizontal plane it is limited to: `(true, z)` = above z.
pub struct Part<'a> { pub mesh: &'a Mesh, pub side: Option<(bool, f64)> }

const B: usize = 8;
struct Field { size: [usize; 3], blocks: [usize; 3], index: Vec<u32>, data: Vec<[f32; B * B * B]> }
const OUT: u32 = u32::MAX;
const IN: u32 = u32::MAX - 1;

impl Field {
    /// Distances in cells, positive inside, no further than one cell; `m` in cells.
    fn new(m: &Mesh, size: [usize; 3]) -> Field {
        let blocks = size.map(|n| n.div_ceil(B));
        let block = |b: [usize; 3]| b[0] + blocks[0] * (b[1] + blocks[1] * b[2]);
        // Triangles of each block, one cell around them included.
        let mut near: Vec<(u32, u32)> = (0..m.tris.len() as u32).into_par_iter().flat_map_iter(|t| {
            let c = m.corners(t);
            let (lo, hi) = (c[0].min(c[1]).min(c[2]) - 1.0, c[0].max(c[1]).max(c[2]) + 1.0);
            let from = |v: f32, a: usize| ((v.ceil().max(0.0) as usize) / B).min(blocks[a] - 1);
            let to = |v: f32, a: usize| ((v.floor().max(0.0) as usize) / B).min(blocks[a] - 1);
            let (l, h) = ([from(lo.x, 0), from(lo.y, 1), from(lo.z, 2)], [to(hi.x, 0), to(hi.y, 1), to(hi.z, 2)]);
            let far = (B as f32 / 2.0) * 3f32.sqrt() + 1.0;
            let mut out = vec![];
            for z in l[2]..=h[2] { for y in l[1]..=h[1] { for x in l[0]..=h[0] {
                // A big triangle crosses few of the blocks of its box.
                if (h[0] - l[0] + 1) * (h[1] - l[1] + 1) * (h[2] - l[2] + 1) > 8 {
                    let q = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * B as f32 - 0.5;
                    if closest_on_triangle(q, c).distance(q) > far { continue; }
                }
                out.push((block([x, y, z]) as u32, t));
            } } }
            out
        }).collect();
        near.par_sort_unstable();
        // Where each vertical line of the grid goes in (+1) and out (-1).
        let nx = size[0];
        let mut through: Vec<(u32, f32, i32)> = (0..m.tris.len()).into_par_iter().flat_map_iter(|i| {
            let t = m.tris[i];
            let p = t.map(|v| m.verts[v as usize].as_dvec3());
            let turn = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
            let mut out = vec![];
            if turn != 0.0 {
                let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
                // The edge always taken the same way: two neighbours never both claim, nor both refuse, a line.
                let left = |a: usize, b: usize, x: f64, y: f64| {
                    let (u, v, s) = if t[a] < t[b] { (p[a], p[b], 1.0) } else { (p[b], p[a], -1.0) };
                    let d = (v.x - u.x) * (y - u.y) - (v.y - u.y) * (x - u.x);
                    (if d == 0.0 { 1e-300 } else { d }) * s * turn.signum()
                };
                for y in lo.y.ceil().max(0.0) as usize..=(hi.y.floor().max(-1.0) + 1.0) as usize { for x in lo.x.ceil().max(0.0) as usize..=(hi.x.floor().max(-1.0) + 1.0) as usize {
                    if x >= size[0] || y >= size[1] { continue; }
                    let (fx, fy) = (x as f64, y as f64);
                    let w = [left(1, 2, fx, fy), left(2, 0, fx, fy), left(0, 1, fx, fy)];
                    if w.iter().any(|w| *w <= 0.0) { continue; }
                    let z = (w[0] * p[0].z + w[1] * p[1].z + w[2] * p[2].z) / (w[0] + w[1] + w[2]);
                    out.push(((x + nx * y) as u32, z as f32, if turn < 0.0 { 1 } else { -1 }));
                } }
            }
            out
        }).collect();
        through.par_sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut start = vec![0u32; nx * size[1] + 1];
        for t in &through { start[t.0 as usize + 1] += 1; }
        for i in 0..nx * size[1] { start[i + 1] += start[i]; }
        let inside = |x: usize, y: usize, z: usize| {
            let c = x + nx * y;
            through[start[c] as usize..start[c + 1] as usize].iter().take_while(|t| t.1 < z as f32).map(|t| t.2).sum::<i32>() > 0
        };
        let groups: Vec<&[(u32, u32)]> = near.chunk_by(|a, b| a.0 == b.0).collect();
        let data: Vec<[f32; B * B * B]> = groups.par_iter().map(|g| {
            let b = g[0].0 as usize;
            let low = [b % blocks[0] * B, b / blocks[0] % blocks[1] * B, b / blocks[0] / blocks[1] * B];
            let base = Vec3::new(low[0] as f32, low[1] as f32, low[2] as f32);
            let mut d = [1.0f32; B * B * B];
            for (_, t) in g.iter() {
                let c = m.corners(*t).map(|p| p - base);
                let (lo, hi) = (c[0].min(c[1]).min(c[2]) - 1.0, c[0].max(c[1]).max(c[2]) + 1.0);
                let from = |v: f32| v.ceil().max(0.0) as usize;
                let to = |v: f32| (v.floor() + 1.0).clamp(0.0, B as f32) as usize;
                for z in from(lo.z)..to(hi.z) { for y in from(lo.y)..to(hi.y) { for x in from(lo.x)..to(hi.x) {
                    let q = Vec3::new(x as f32, y as f32, z as f32);
                    let k = x + B * (y + B * z);
                    d[k] = d[k].min(closest_on_triangle(q, c).distance_squared(q));
                } } }
            }
            for y in 0..B { for x in 0..B {
                let (gx, gy) = (low[0] + x, low[1] + y);
                if gx >= size[0] || gy >= size[1] { continue; }
                for z in 0..B { let k = x + B * (y + B * z); d[k] = d[k].sqrt() * if inside(gx, gy, low[2] + z) { 1.0 } else { -1.0 }; }
            } }
            d
        }).collect();
        let mut index = vec![OUT; blocks[0] * blocks[1] * blocks[2]];
        for (i, g) in groups.iter().enumerate() { index[g[0].0 as usize] = i as u32; }
        index.par_iter_mut().enumerate().filter(|(_, v)| **v == OUT).for_each(|(b, v)| if inside(b % blocks[0] * B, b / blocks[0] % blocks[1] * B, b / blocks[0] / blocks[1] * B) { *v = IN; });
        Field { size, blocks, index, data }
    }
    fn at(&self, i: usize, j: usize, k: usize) -> f32 {
        debug_assert!(i < self.size[0]);
        match self.index[i / B + self.blocks[0] * (j / B + self.blocks[1] * (k / B))] { OUT => -1.0, IN => 1.0, n => self.data[n as usize][i % B + B * (j % B + B * (k % B))] }
    }
}

/// Everything inside at least one of the parts, as one closed surface made of triangles of about `cell`. Parts may
/// overlap and cross themselves; each must be closed. Details smaller than `cell` are lost.
pub fn melted(parts: &[Part], cell: f64, p: &Progress) -> Result<Mesh, String> {
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for q in parts {
        let (mut l, mut h) = (q.mesh.min.as_dvec3(), q.mesh.max.as_dvec3());
        match q.side { Some((true, z)) => l.z = l.z.max(z), Some((false, z)) => h.z = h.z.min(z), None => {} }
        if l.z < h.z { (lo, hi) = (lo.min(l), hi.max(h)); }
    }
    if !(lo.x < hi.x) { return Err("aucun volume à fondre".into()); }
    // Lines of the grid never fall on the round numbers of a drawn shape.
    lo -= DVec3::new(2.3171, 2.4243, 2.3717) * cell;
    let size = ((hi - lo) / cell).to_array().map(|x| x.ceil() as usize + 3);
    if size.iter().product::<usize>() > 1_500_000_000 { return Err(format!("pièce trop grande pour une finesse de {} mm", (cell * 100.0).round() / 100.0)); }
    let mut fields = vec![];
    for q in parts {
        p.check()?;
        let m = Mesh::new(q.mesh.verts.par_iter().map(|v| ((v.as_dvec3() - lo) / cell).as_vec3()).collect(), q.mesh.tris.clone());
        fields.push((Field::new(&m, size), q.side.map(|(above, z)| (if above { 1.0 } else { -1.0 }, ((z - lo.z) / cell) as f32))));
    }
    p.check()?;
    let value = |i: usize, j: usize, k: usize| fields.iter().map(|(f, s)| { let d = f.at(i, j, k); s.map_or(d, |(way, z)| d.min(way * (k as f32 - z))) }).fold(f32::MIN, f32::max);
    Ok(iso::surface(size, value, 0.0, DMat3::from_diagonal(DVec3::splat(cell)), lo))
}

/// The holes of a surface closed by fans, whatever their size: enough for what must only tell inside from outside.
pub fn capped(m: &Mesh) -> Mesh {
    let (mut v, mut t) = (m.verts.clone(), m.tris.clone());
    for l in crate::topology::rims(&m.tris) {
        let c = v.len() as u32;
        v.push(l.iter().map(|i| m.verts[*i as usize]).sum::<Vec3>() / l.len() as f32);
        t.extend((0..l.len()).map(|i| -> Tri { [l[(i + 1) % l.len()], l[i], c] }));
    }
    // Each piece with its faces outward; a hollow inside is filled.
    let (label, n) = crate::topology::components(v.len(), &t);
    let mut volume = vec![0.0f64; n];
    let o = m.center().as_dvec3();
    for (f, l) in t.iter().zip(&label) { let [a, b, c] = f.map(|i| v[i as usize].as_dvec3() - o); volume[*l as usize] += a.dot(b.cross(c)); }
    for (f, l) in t.iter_mut().zip(&label) { if volume[*l as usize] < 0.0 { f.swap(1, 2); } }
    Mesh::new(v, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{repair, shapes, topology};
    use glam::DAffine3;

    #[test]
    fn two_balls_become_one() {
        let (a, b) = (shapes::sphere(Vec3::ZERO, 5.0, 40), shapes::sphere(Vec3::X * 6.0, 5.0, 40));
        let m = melted(&[Part { mesh: &a, side: None }, Part { mesh: &b, side: None }], 0.2, &Default::default()).unwrap();
        assert!(repair::is_closed(&m.tris) && topology::components(m.verts.len(), &m.tris).1 == 1);
        let exact = crate::solid::boolean(&a, &b, &DAffine3::IDENTITY, crate::solid::Op::Union).unwrap();
        assert!((m.volume() / exact.volume - 1.0).abs() < 0.004, "{} {}", m.volume(), exact.volume);
        let far = m.verts.iter().map(|v| exact.mesh.nearest(*v).distance).fold(0.0, f32::max);
        assert!(far < 0.1, "{far}");
        // The same shapes in one mesh that crosses itself.
        let both = melted(&[Part { mesh: &Mesh::joined([&a, &b]), side: None }], 0.2, &Default::default()).unwrap();
        assert!((both.volume() / m.volume() - 1.0).abs() < 1e-3);
        // Cut flat, at the height asked.
        let half = melted(&[Part { mesh: &a, side: Some((true, 1.03)) }], 0.2, &Default::default()).unwrap();
        assert!(repair::is_closed(&half.tris) && (half.min.z - 1.03).abs() < 1e-3, "{}", half.min.z);
        let cap = std::f64::consts::PI * 3.97f64.powi(2) * (15.0 - 3.97) / 3.0;
        assert!((half.volume() / cap - 1.0).abs() < 0.02, "{} {cap}", half.volume());
    }

    #[test]
    fn holes_and_turned_faces() {
        let a = shapes::sphere(Vec3::ZERO, 5.0, 40);
        let open = a.part(|t| a.corners(t)[0].z < 4.5).0;
        let m = capped(&open);
        assert!(repair::is_closed(&m.tris) && !repair::is_closed(&open.tris));
        let wrong = Mesh::new(a.verts.clone(), a.tris.iter().map(|t| [t[0], t[2], t[1]]).collect());
        assert!((capped(&wrong).volume() - a.volume()).abs() < 1e-6 && a.volume() > 0.0);
    }
}
