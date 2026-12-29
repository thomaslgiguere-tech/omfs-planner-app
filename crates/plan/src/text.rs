//! Text engraved in a printed part, or raised on it. Two points on the surface say where it starts and ends; the letters
//! fit between them, follow the curve of the surface, and read from the outside.
use crate::params::*;
use crate::record;
use kernel::glam::DVec3;
use kernel::{Mesh, solid};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

record! {
    /// Points and direction in the part's own coordinates.
    pub struct Text {
        pub text: String = String::new(),
        pub start: DVec3 = DVec3::ZERO,
        pub end: DVec3 = DVec3::X,
        pub normal: DVec3 = DVec3::Z,
        /// Letters never taller than this.
        pub height: f64 = TEXT_HEIGHT,
        pub depth: f64 = TEXT_DEPTH,
        pub raised: bool = false,
    }
}

type Flat = Vec<Vec<[f64; 2]>>;
/// Rays towards the surface start this far outside it.
const REACH: f64 = 5.0;
/// Stroke added all around the letters (the font is light), in letter sizes.
const BOLD: f64 = 0.022;

struct Pen { out: Flat, x: f64 }
impl Pen {
    fn last(&self) -> [f64; 2] { *self.out.last().and_then(|l| l.last()).unwrap_or(&[0.0; 2]) }
    fn push(&mut self, p: [f64; 2]) { if let Some(l) = self.out.last_mut() { l.push(p); } }
}
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) { let x0 = self.x; self.out.push(vec![[x as f64 + x0, y as f64]]); }
    fn line_to(&mut self, x: f32, y: f32) { let x0 = self.x; self.push([x as f64 + x0, y as f64]); }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, x0) = (self.last(), self.x);
        let (c, b) = ([cx as f64 + x0, cy as f64], [x as f64 + x0, y as f64]);
        for k in 1..=8 { let t = k as f64 / 8.0; let u = 1.0 - t; self.push([0, 1].map(|i| u * u * a[i] + 2.0 * u * t * c[i] + t * t * b[i])); }
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (p, x0) = (self.last(), self.x);
        let (a, b, q) = ([ax as f64 + x0, ay as f64], [bx as f64 + x0, by as f64], [x as f64 + x0, y as f64]);
        for k in 1..=10 { let t = k as f64 / 10.0; let u = 1.0 - t; self.push([0, 1].map(|i| u * u * u * p[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * q[i])); }
    }
    fn close(&mut self) {}
}

/// The letters, 1 unit font size, centred on the origin; and the width and height they take.
fn letters(text: &str) -> (Flat, [f64; 2]) {
    let font = FontRef::new(epaint_default_fonts::UBUNTU_LIGHT).expect("police livrée avec l'application");
    let (map, shapes, wide) = (font.charmap(), font.outline_glyphs(), font.glyph_metrics(Size::new(1.0), LocationRef::default()));
    let mut pen = Pen { out: vec![], x: 0.0 };
    for c in text.chars() {
        let Some(g) = map.map(c) else { continue };
        if let Some(s) = shapes.get(g) { let _ = s.draw(DrawSettings::unhinted(Size::new(1.0), LocationRef::default()), &mut pen); }
        pen.x += wide.advance_width(g).unwrap_or(0.5) as f64;
    }
    pen.out.retain(|l| l.len() > 2);
    if pen.out.is_empty() { return (vec![], [0.0; 2]); }
    // TrueType outlines turn clockwise: mirrored in the union's eyes, so sorted by crossings instead.
    let mut l = solid::outline_offset(&solid::outline_even(&pen.out), BOLD);
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in l.iter().flatten() { for i in 0..2 { low[i] = low[i].min(p[i]); high[i] = high[i].max(p[i]); } }
    for p in l.iter_mut().flatten() { for i in 0..2 { p[i] -= (low[i] + high[i]) / 2.0; } }
    (l, [high[0] - low[0], high[1] - low[1]])
}

/// First place met by a ray, else the nearest one: (point, normal, met).
/// Letters `size` high standing on a flat place, `thick` mm.
pub fn raised(text: &str, size: f64, at: DVec3, thick: f64) -> Mesh {
    let l: Flat = letters(text).0.into_iter().map(|l| l.into_iter().map(|p| [p[0] * size, p[1] * size]).collect()).collect();
    let l = kernel::solid::outline_even(&l);
    let caps = kernel::solid::triangulate(&l);
    let n = l.iter().map(Vec::len).sum::<usize>() as u32;
    let v = |z: f64| l.iter().flatten().map(move |p| (at + DVec3::new(p[0], p[1], z)).as_vec3()).collect::<Vec<_>>();
    let mut t: Vec<[u32; 3]> = caps.iter().map(|t| t.map(|i| i + n)).collect();
    t.extend(caps.iter().map(|t| [t[0], t[2], t[1]]));
    let mut first = 0;
    for l in &l { let k = l.len() as u32; for i in 0..k { let (a, b) = (first + i, first + (i + 1) % k); t.extend([[a, b, b + n], [a, b + n, a + n]]); } first += k; }
    Mesh::new([v(0.0), v(thick)].concat(), t)
}

fn onto(m: &Mesh, p: DVec3, n: DVec3) -> (DVec3, DVec3, bool) {
    if let Some((t, k)) = m.hit((p + n * REACH).as_vec3(), -n.as_vec3()) && (t as f64) < 2.0 * REACH { return (p + n * (REACH - t as f64), m.face_normal(k).as_dvec3(), true); }
    let q = m.nearest(p.as_vec3());
    (q.point.as_dvec3(), m.face_normal(q.tri).as_dvec3(), false)
}

pub struct Cutter { pub mesh: Mesh, /// Height of the letters, mm.
    pub letters: f64, /// Points of the letters outside the surface.
    pub missed: usize, /// Bottom of the letters, to measure what is left under them.
    pub bottom: Vec<DVec3> }

/// The closed solid to subtract or add.
pub fn cutter(surface: &Mesh, t: &Text) -> Result<Cutter, String> {
    let (flat, size) = letters(&t.text);
    if flat.is_empty() { return Err("Écrivez d'abord le texte".into()); }
    let z = t.normal.normalize_or_zero();
    if t.start.distance(t.end) < 1.0 { return Err("Les deux points du texte sont trop proches".into()); }
    // The line drawn on the surface from one point to the other.
    const N: usize = 64;
    let on: Vec<(DVec3, DVec3)> = (0..N).map(|k| { let (p, n, _) = onto(surface, t.start.lerp(t.end, k as f64 / (N - 1) as f64), z); (p, n) }).collect();
    let normals: Vec<DVec3> = (0..N as i32).map(|k| (-3..=3).map(|j| on[(k + j).clamp(0, N as i32 - 1) as usize].1).sum::<DVec3>().normalize_or(z)).collect();
    let mut arc = vec![0.0];
    for w in on.windows(2) { arc.push(arc[arc.len() - 1] + w[0].0.distance(w[1].0)); }
    let length = arc[N - 1];
    let scale = (length / size[0]).min(t.height / size[1]);
    // Long edges are cut: the walls follow the surface too.
    let step = (0.5 / scale).max(1e-3);
    let flat: Flat = flat.iter().map(|l| (0..l.len()).flat_map(|i| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let n = ((a[0] - b[0]).hypot(a[1] - b[1]) / step).ceil().max(1.0) as usize;
        (0..n).map(move |k| { let t = k as f64 / n as f64; [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] })
    }).collect()).collect();
    let faces = solid::triangulate(&flat);
    if faces.is_empty() { return Err("Lettres illisibles".into()); }
    let (mut top, mut low, mut missed) = (vec![], vec![], 0);
    let (up, down) = if t.raised { (t.depth, TEXT_OVERLAP) } else { (TEXT_OVERLAP, t.depth) };
    for [u, v] in flat.iter().flatten().map(|p| p.map(|x| x * scale)) {
        let at = (length / 2.0 + u).clamp(0.0, length);
        let i = arc.partition_point(|a| *a < at).clamp(1, N - 1);
        let k = ((at - arc[i - 1]) / (arc[i] - arc[i - 1]).max(1e-12)).clamp(0.0, 1.0);
        let n = normals[i - 1].lerp(normals[i], k).normalize_or(z);
        let along = (on[i].0 - on[i - 1].0).reject_from(n).normalize_or((t.end - t.start).normalize());
        let (p, _, met) = onto(surface, on[i - 1].0.lerp(on[i].0, k) + n.cross(along) * v, n);
        missed += !met as usize;
        top.push(p + n * up);
        low.push(p - n * down);
    }
    let n = top.len() as u32;
    let mut tris: Vec<[u32; 3]> = faces.iter().flat_map(|f| [*f, [f[0] + n, f[2] + n, f[1] + n]]).collect();
    let mut from = 0;
    for l in &flat {
        let k = l.len() as u32;
        for i in 0..k { let (a, b) = (from + i, from + (i + 1) % k); tris.extend([[b, a, a + n], [b, a + n, b + n]]); }
        from += k;
    }
    let mesh = Mesh::new(top.iter().chain(&low).map(|p| p.as_vec3()).collect(), tris);
    Ok(Cutter { mesh, letters: size[1] * scale, missed, bottom: low })
}

/// Thinnest material left under engraved letters.
pub fn wall_under(surface: &Mesh, t: &Text, c: &Cutter) -> Option<f64> {
    if t.raised { return None; }
    let d = -t.normal.normalize_or_zero().as_vec3();
    c.bottom.iter().filter_map(|p| surface.hit(p.as_vec3(), d).map(|h| h.0 as f64)).filter(|h| *h < 20.0).reduce(f64::min)
}

#[cfg(test)]
fn area(l: &Flat) -> f64 { l.iter().map(|l| (0..l.len()).map(|i| { let (a, b) = (l[i], l[(i + 1) % l.len()]); (a[0] * b[1] - b[0] * a[1]) / 2.0 }).sum::<f64>()).sum() }

#[cfg(test)]
fn closed(m: &Mesh) -> bool { let mut e = std::collections::HashMap::new(); for t in &m.tris { for k in 0..3 { *e.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1; } } e.iter().all(|((a, b), n)| *n == 1 && e.get(&(*b, *a)) == Some(&1)) }

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::{DAffine3, dvec3};
    use kernel::solid::{Op, boolean};

    #[test]
    fn letters_on_a_curved_part() {
        let (o, _) = letters("O");
        assert!(o.len() == 2 && area(&o) > 0.0, "{} {}", o.len(), area(&o));
        let part = kernel::shapes::cylinder(DVec3::ZERO.as_vec3(), DVec3::Z.as_vec3(), 15.0, 30.0);
        let at = |a: f64| dvec3(15.0 * a.cos(), 15.0 * a.sin(), 0.0);
        let mut t = Text { text: "ÉTAGE 48 g".into(), start: at(-0.6), end: at(0.6), normal: DVec3::X, ..Default::default() };
        let c = cutter(&part, &t).unwrap();
        assert!(closed(&c.mesh) && c.mesh.volume() > 0.0 && c.missed == 0, "{} {}", c.mesh.volume(), c.missed);
        assert!(c.letters <= 3.0 + 1e-9 && c.letters > 1.5, "{}", c.letters);
        // Dug along the curve: half a millimetre deep everywhere, the wall left is the rest of the cylinder.
        let cut = boolean(&part, &c.mesh, &DAffine3::IDENTITY, Op::Difference).unwrap();
        let lost = part.volume() - cut.volume;
        assert!(lost > 2.0 && lost < c.mesh.volume() * 0.7, "{lost} {}", c.mesh.volume());
        let deepest = c.bottom.iter().map(|p| 15.0 - p.truncate().length()).fold(0.0, f64::max);
        assert!((deepest - 0.5).abs() < 0.05, "{deepest}");
        assert!(wall_under(&part, &t, &c).is_none_or(|w| w > 10.0));
        // The first letter is where one clicked first: seen from outside with +Z up, +Y is on the right.
        let left = c.mesh.verts.iter().map(|v| v.y).fold(f32::MAX, f32::min);
        assert!(left < -6.0);
        t.raised = true;
        let r = boolean(&part, &cutter(&part, &t).unwrap().mesh, &DAffine3::IDENTITY, Op::Union).unwrap();
        assert!(r.volume > part.volume() + 2.0);
        assert!(cutter(&part, &Text { text: "  ".into(), ..t }).is_err());
    }
}
