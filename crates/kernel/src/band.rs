//! A band or a tube laid on a surface along a line: a solid of its own, closed, its underside a little way into the
//! surface. Computed as a distance, so that tight turns and hollows never fold it over itself.
use crate::glam::{DMat3, DVec3, Vec2, Vec3};
use crate::{Mesh, iso, topology};

/// A place of the line: where, the way out of the surface, and how much the surface is really there (0: the band
/// goes over a hole, 1: it lies on it).
#[derive(Clone, Copy, Debug)]
pub struct Place { pub at: Vec3, pub up: Vec3, pub on: f32 }

/// Round: a tube of diameter `width`. Else a band, its two upper edges rounded by `edge`. `sink`: how far under the surface it starts (mm).
#[derive(Clone, Copy, Debug)]
pub struct Shape { pub round: bool, pub width: f32, pub thickness: f32, pub edge: f32, pub sink: f32 }

impl Shape {
    fn half(&self) -> f32 { self.width / 2.0 }
    fn top(&self) -> f32 { if self.round { self.width - self.sink } else { self.thickness } }
    /// Positive inside the section of a band, `side` away from the line and `high` above the surface.
    fn depth(&self, side: f32, high: f32) -> f32 {
        let r = self.edge.clamp(0.0, self.half().min(self.thickness + self.sink) * 0.98);
        let q = Vec2::new(side - (self.half() - r), high - (self.thickness - r));
        let round = q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r;
        -round.max(-self.sink - high)
    }
}

/// Blocks of the grid that the band may touch (cells on a side).
const BLOCK: usize = 8;

/// `m`: the surface; `line`: at most a few tenths of a millimetre between two places; the last joins the first when `closed`.
pub fn laid(m: &Mesh, line: &[Place], closed: bool, s: &Shape, cell: f32) -> Result<Mesh, String> {
    if line.len() < 2 { return Err("Il faut au moins deux points".into()); }
    // A tube is what is around its own middle, which runs above the surface.
    let raised: Vec<Place> = if s.round { line.iter().map(|p| Place { at: p.at + p.up * (s.half() - s.sink), ..*p }).collect() } else { vec![] };
    let line = if s.round { &raised[..] } else { line };
    m.bvh();
    m.normals();
    // Places nearer than the grid can tell are left out.
    let mut thin = vec![line[0]];
    for p in &line[1..line.len() - 1] { if p.at.distance(thin.last().unwrap().at) > 1.5 * cell || (p.on < 1.0) != (thin.last().unwrap().on < 1.0) { thin.push(*p); } }
    thin.push(line[line.len() - 1]);
    let line = &thin[..];
    let n = line.len();
    let legs = if closed { n } else { n - 1 };
    // From the line to the furthest corner of the band, and the cells around it.
    let tall = s.top().max(s.sink) + 2.0 * cell;
    let far = if s.round { s.half() } else { s.half().hypot(s.top().max(s.sink)) } + 2.0 * cell;
    let (lo, hi) = line.iter().fold((Vec3::MAX, Vec3::MIN), |b, p| (b.0.min(p.at), b.1.max(p.at)));
    // On a curved surface the band stands further out than the line does.
    let (lo, hi) = (lo - far * 1.15, hi + far * 1.15);
    let size = ((hi - lo) / cell).ceil().as_uvec3().to_array().map(|x| x as usize + 1);
    if size.iter().product::<usize>() > 400_000_000 { return Err("Sangle trop grande".into()); }
    let blocks = size.map(|x| x.div_ceil(BLOCK));
    let wide = BLOCK as f32 * cell;
    let mut near: Vec<Vec<u32>> = vec![vec![]; blocks.iter().product()];
    let reach = far * 1.15 + wide * 0.87;
    for k in 0..legs {
        let (a, b) = (line[k].at, line[(k + 1) % n].at);
        let c = (a + b) / 2.0;
        let r = reach + a.distance(b) / 2.0;
        let (i, j) = (((c - r - lo) / wide).floor().max(Vec3::ZERO).as_uvec3().to_array(), ((c + r - lo) / wide).floor().max(Vec3::ZERO).as_uvec3().to_array());
        for z in i[2] as usize..=(j[2] as usize).min(blocks[2] - 1) { for y in i[1] as usize..=(j[1] as usize).min(blocks[1] - 1) { for x in i[0] as usize..=(j[0] as usize).min(blocks[0] - 1) {
            let mid = lo + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * wide;
            if mid.distance(c) < r { near[x + blocks[0] * (y + blocks[1] * z)].push(k as u32); }
        } } }
    }
    // The nearest place of the line, between two of its places.
    let nearest = |p: Vec3, l: &[u32]| -> (Vec3, u32, f32) {
        let mut best = (Vec3::ZERO, 0, 0.0, f32::MAX);
        for k in l {
            let (a, b) = (line[*k as usize].at, line[(*k as usize + 1) % n].at);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0);
            let q = a.lerp(b, t);
            let d = q.distance_squared(p);
            if d < best.3 { best = (q, *k, t, d); }
        }
        (best.0, best.1, best.2)
    };
    let out = -far;
    let value = |i: usize, j: usize, k: usize| -> f32 {
        let l = &near[i / BLOCK + blocks[0] * (j / BLOCK + blocks[1] * (k / BLOCK))];
        if l.is_empty() { return out; }
        let p = lo + Vec3::new(i as f32, j as f32, k as f32) * cell;
        let (q, leg, t) = nearest(p, l);
        if q.distance(p) > far * 1.15 { return out; }
        let (a, b) = (line[leg as usize], line[(leg as usize + 1) % n]);
        let up = a.up.lerp(b.up, t).normalize_or(a.up);
        if s.round { return s.half() - q.distance(p); }
        let on = a.on + (b.on - a.on) * t;
        let over = |side: Vec3, high: f32| s.depth(side.distance(nearest(side, l).0), high);
        let bridge = || { let high = (p - q).dot(up); over(p - up * high, high) };
        if on < 0.01 { return bridge(); }
        // The side of the surface the line is on: not the other face of a thin wall, nor a canal inside a bone.
        let lies = match m.nearest_where(p, tall, |t| m.face_normal(t).dot(up) > 0.1) {
            Some(f) => { let high = if m.outward(&f).dot(p - f.point) < 0.0 { -f.distance } else { f.distance }; over(f.point, high) }
            None => out,
        };
        if on > 0.99 { lies } else { lies * on + bridge() * (1.0 - on) }
    };
    let whole = iso::surface(size, value, 0.0, DMat3::from_diagonal(DVec3::splat(cell as f64)), lo.as_dvec3());
    if whole.is_empty() { return Err("La sangle est trop fine".into()); }
    // Crumbs where the surface is broken.
    let all = topology::pieces(&whole);
    if all.len() < 2 { return Ok(whole); }
    let most = all.iter().map(|m| m.volume()).fold(0.0, f64::max);
    Ok(Mesh::joined(all.iter().filter(|m| m.volume() > most * 0.02)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{repair::open_edges, shapes};

    const FLAT: Shape = Shape { round: false, width: 10.0, thickness: 3.0, edge: 1.0, sink: 0.5 };
    fn ring(r: f32, high: f32, on: f32) -> Vec<Place> {
        let n = (r * 6.3 / 0.4) as usize;
        (0..n).map(|k| { let a = k as f32 / n as f32 * std::f32::consts::TAU; let u = Vec3::new(a.cos(), a.sin(), 0.0); Place { at: u * high, up: u, on } }).collect()
    }

    #[test]
    fn around_a_ball() {
        let ball = shapes::sphere(Vec3::ZERO, 40.0, 80);
        for s in [FLAT, Shape { round: true, width: 6.0, ..FLAT }, Shape { edge: 0.0, ..FLAT }] {
            let b = laid(&ball, &ring(40.0, 40.0, 1.0), true, &s, 0.4).unwrap();
            assert!(open_edges(&b.tris).is_empty() && topology::components(b.verts.len(), &b.tris).1 == 1);
            let r: Vec<f32> = b.verts.iter().map(|v| v.length()).collect();
            let (low, high) = r.iter().fold((f32::MAX, 0f32), |a, r| (a.0.min(*r), a.1.max(*r)));
            assert!((low - 39.5).abs() < 0.08 && (high - 40.0 - s.top()).abs() < 0.08, "{low} {high}");
            // As wide as asked, seen from the side.
            let wide = b.max.z - b.min.z;
            assert!((wide - s.width * if s.round { 1.0 } else { 1.05 }).abs() < 0.35, "{wide}");
            let area = if s.round { 9.0 * std::f64::consts::PI } else { 35.0 - 2.0 * (s.edge as f64).powi(2) * (1.0 - std::f64::consts::FRAC_PI_4) };
            let middle = if s.round { 42.5 } else { 41.3 };
            assert!((b.volume() / (area * middle * std::f64::consts::TAU) - 1.0).abs() < 0.04, "{} {}", b.volume(), area * middle * std::f64::consts::TAU);
        }
    }

    #[test]
    fn a_thin_wall_and_a_hole() {
        // A plate of 2 mm: nothing on its other face.
        let plate = shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(80.0, 40.0, 2.0));
        let line = |on: &dyn Fn(f32) -> f32| -> Vec<Place> { (0..=100).map(|k| { let x = k as f32 * 0.4 - 20.0; Place { at: Vec3::new(x, 0.0, 1.0), up: Vec3::Z, on: on(x) } }).collect() };
        let b = laid(&plate, &line(&|_| 1.0), false, &FLAT, 0.4).unwrap();
        assert!(open_edges(&b.tris).is_empty() && (b.min.z - 0.5).abs() < 0.05 && (b.max.z - 4.0).abs() < 0.05, "{} {}", b.min, b.max);
        // Its ends are round, half a width past the last points.
        assert!((b.max.x - 25.0).abs() < 0.1 && (b.max.y - 5.0).abs() < 0.1);
        // The surface missing in the middle: the band goes on over it, at the same height.
        let holed = plate.part(|t| t % 2 == 0).0;
        assert!(!holed.is_empty());
        let b = laid(&holed, &line(&|x| if x.abs() < 40.0 { 0.0 } else { 1.0 }), false, &FLAT, 0.4).unwrap();
        assert!(open_edges(&b.tris).is_empty() && topology::components(b.verts.len(), &b.tris).1 == 1 && (b.max.z - 4.0).abs() < 0.05);
    }

    #[test]
    fn a_tight_turn_does_not_fold() {
        let plate = shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(80.0, 80.0, 6.0));
        // Turning over 2 mm, much less than half its width.
        let line: Vec<Place> = (0..60).map(|k| Vec3::new(k as f32 * 0.4 - 24.0, 0.0, 3.0)).chain((0..60).map(|k| Vec3::new(0.0, k as f32 * 0.4, 3.0))).map(|at| Place { at, up: Vec3::Z, on: 1.0 }).collect();
        let b = laid(&plate, &line, false, &FLAT, 0.4).unwrap();
        assert!(open_edges(&b.tris).is_empty() && topology::components(b.verts.len(), &b.tris).1 == 1);
        assert!(crate::crossing::count(&b) == 0);
    }
}
