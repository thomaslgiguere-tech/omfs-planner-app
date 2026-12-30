//! Triangle meshes: reading, welding, normals, rays, nearest point, plane section. Never modified once built.
use glam::{DAffine3, DVec3, Vec3};
use parry3d::bounding_volume::Aabb;
use parry3d::partitioning::{Bvh, BvhBuildStrategy};
use parry3d::query::Ray;
use rayon::prelude::*;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

pub type Tri = [u32; 3];

pub struct Mesh {
    pub verts: Vec<Vec3>,
    pub tris: Vec<Tri>,
    pub min: Vec3,
    pub max: Vec3,
    /// Different for every mesh built: the key of what is kept for it elsewhere (graphics card, caches).
    pub uid: u64,
    print: OnceLock<u64>,
    // Filled at first use, without any parallel loop inside: a waiting thread could otherwise wait for itself.
    normals: OnceLock<Vec<Vec3>>,
    bvh: OnceLock<Bvh>,
}

/// Nearest point of a surface.
#[derive(Clone, Copy, Debug)]
pub struct Near { pub point: Vec3, pub tri: u32, pub distance: f32 }

impl Mesh {
    /// The same for the same surface, also after the case is saved and opened again (`uid` is not).
    pub fn print(&self) -> u64 {
        *self.print.get_or_init(|| {
            let mix = |h: u64, x: u32| (h ^ x as u64).wrapping_mul(0x100_0000_01b3);
            let h = self.verts.iter().flat_map(|v| v.to_array()).fold(0xcbf2_9ce4_8422_2325, |h, x| mix(h, x.to_bits()));
            self.tris.iter().flatten().fold(h, |h, i| mix(h, *i))
        })
    }
    pub fn new(verts: Vec<Vec3>, tris: Vec<Tri>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (min, max) = verts.par_iter().with_min_len(65536).fold(|| (Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(*v), b.max(*v)))
            .reduce(|| (Vec3::MAX, Vec3::MIN), |x, y| (x.0.min(y.0), x.1.max(y.1)));
        Self { verts, tris, min, max, uid: NEXT.fetch_add(1, Ordering::Relaxed), print: OnceLock::new(), normals: OnceLock::new(), bvh: OnceLock::new() }
    }

    /// `corners`: three positions per triangle. Identical positions become one vertex, nothing moves.
    pub fn from_corners(corners: &[Vec3]) -> Result<Self, String> {
        if corners.len() < 3 || corners.len() > u32::MAX as usize { return Err("maillage vide ou trop grand".into()); }
        if corners.par_iter().any(|p| !p.is_finite()) { return Err("coordonnées invalides".into()); }
        let ids: Vec<Tri> = (0..corners.len() as u32 / 3).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
        let (verts, tris) = weld(corners, &ids);
        if tris.is_empty() { return Err("maillage vide".into()); }
        Ok(Self::new(verts, tris))
    }

    pub fn is_empty(&self) -> bool { self.tris.is_empty() }
    pub fn center(&self) -> Vec3 { if self.verts.is_empty() { Vec3::ZERO } else { (self.min + self.max) / 2.0 } }
    pub fn corners(&self, t: u32) -> [Vec3; 3] { self.tris[t as usize].map(|i| self.verts[i as usize]) }
    /// Area-weighted face normal, not normalised.
    pub fn cross(&self, t: u32) -> Vec3 { let [a, b, c] = self.corners(t); (b - a).cross(c - a) }
    pub fn face_normal(&self, t: u32) -> Vec3 { self.cross(t).normalize_or_zero() }

    pub fn normals(&self) -> &[Vec3] { self.normals.get_or_init(|| vertex_normals(&self.verts, &self.tris)) }

    pub fn bvh(&self) -> &Bvh {
        self.bvh.get_or_init(|| {
            let boxes: Vec<Aabb> = self.tris.iter().map(|t| {
                let [a, b, c] = t.map(|i| self.verts[i as usize]);
                Aabb::new(a.min(b).min(c), a.max(b).max(c))
            }).collect();
            Bvh::from_leaves(BvhBuildStrategy::Binned, &boxes)
        })
    }

    /// First surface met: (distance along the ray, triangle).
    pub fn hit(&self, origin: Vec3, dir: Vec3) -> Option<(f32, u32)> { self.hit_where(origin, dir, |_| true) }

    pub fn hit_where(&self, origin: Vec3, dir: Vec3, keep: impl Fn(u32) -> bool) -> Option<(f32, u32)> {
        if self.tris.is_empty() { return None; }
        self.bvh().cast_ray(&Ray::new(origin, dir), f32::MAX, |i, best| ray_triangle(origin, dir, self.corners(i)).filter(|t| *t < best && keep(i))).map(|(i, t)| (t, i))
    }

    /// Every crossing of a line, sorted: (signed distance, triangle).
    pub fn crossings(&self, origin: Vec3, dir: Vec3) -> Vec<(f32, u32)> {
        if self.tris.is_empty() { return vec![]; }
        let start = origin - dir * ((self.max - self.min).length() + origin.distance(self.center()) + 1.0);
        let ray = Ray::new(start, dir);
        let back = (origin - start).dot(dir);
        let mut out: Vec<_> = self.bvh().leaves(|n| n.cast_ray(&ray, f32::MAX) < f32::MAX)
            .filter_map(|i| ray_triangle(start, dir, self.corners(i)).map(|t| (t - back, i))).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    pub fn nearest(&self, p: Vec3) -> Near { self.nearest_within(p, f32::MAX).unwrap_or(Near { point: Vec3::ZERO, tri: 0, distance: f32::MAX }) }

    pub fn nearest_within(&self, p: Vec3, max: f32) -> Option<Near> { self.nearest_where(p, max, |_| true) }

    pub fn nearest_where(&self, p: Vec3, max: f32, keep: impl Fn(u32) -> bool) -> Option<Near> {
        if self.tris.is_empty() { return None; }
        self.bvh().find_best(max, |n, _| n.aabb().distance_to_point(p), |i, best| {
            let q = closest_on_triangle(p, self.corners(i));
            let d = q.distance(p);
            (d < best && keep(i)).then_some(Cost(d, q))
        }).map(|(tri, c)| Near { point: c.1, tri, distance: c.0 })
    }

    /// Triangles whose box touches a box.
    pub fn in_box(&self, min: Vec3, max: Vec3) -> Vec<u32> {
        if self.tris.is_empty() { return vec![]; }
        self.bvh().intersect_aabb(&Aabb::new(min, max)).collect()
    }

    /// Is the point inside (closed mesh)? Sign of the angle-weighted normal at the nearest point.
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        let n = self.nearest(p);
        if self.outward(&n).dot(p - n.point) < 0.0 { -n.distance } else { n.distance }
    }

    /// Reliable outside direction at a nearest point: of the face, the edge or the vertex it falls on.
    pub fn outward(&self, n: &Near) -> Vec3 {
        let c = self.corners(n.tri);
        let w = barycentric(n.point, c);
        let on: Vec<usize> = (0..3).filter(|k| w[*k] > 1e-4).collect();
        if on.len() == 3 { return self.cross(n.tri); }
        let t = self.tris[n.tri as usize];
        let vn = self.normals();
        on.iter().map(|k| vn[t[*k] as usize]).sum()
    }

    /// Segments where the plane n . p = d crosses the mesh. A vertex on the plane counts as above it.
    pub fn section(&self, n: Vec3, d: f32) -> Vec<[Vec3; 2]> { section(&self.verts, &self.tris, n, d) }

    pub fn moved(&self, m: &DAffine3) -> Mesh {
        let tris = if m.matrix3.determinant() < 0.0 { self.tris.iter().map(|t| [t[0], t[2], t[1]]).collect() } else { self.tris.clone() };
        Mesh::new(self.verts.par_iter().map(|p| m.transform_point3(p.as_dvec3()).as_vec3()).collect(), tris)
    }

    pub fn volume(&self) -> f64 {
        let o = self.center().as_dvec3();
        self.tris.par_iter().map(|t| { let [a, b, c] = t.map(|i| self.verts[i as usize].as_dvec3() - o); a.dot(b.cross(c)) }).sum::<f64>() / 6.0
    }

    pub fn area(&self) -> f64 { (0..self.tris.len() as u32).into_par_iter().map(|t| self.cross(t).length() as f64 / 2.0).sum() }

    /// Several meshes side by side in one (no Boolean).
    pub fn joined<'a>(parts: impl IntoIterator<Item = &'a Mesh>) -> Mesh {
        let (mut v, mut t) = (Vec::new(), Vec::new());
        for m in parts { let n = v.len() as u32; v.extend_from_slice(&m.verts); t.extend(m.tris.iter().map(|t| t.map(|i| i + n))); }
        Mesh::new(v, t)
    }

    /// The same triangles in the same order, for the eye: edges sharper than `angle` (degrees) stay sharp.
    pub fn shaded(&self, angle: f32) -> Mesh {
        let (from, normals, tris) = crate::topology::crisp(self, angle);
        let out = Mesh::new(from.iter().map(|i| self.verts[*i as usize]).collect(), tris);
        let _ = out.normals.set(normals);
        out
    }
    /// Only some triangles, lit as they were in the whole.
    pub fn part_shaded(&self, keep: impl Fn(u32) -> bool) -> Mesh {
        let n = self.normals();
        let (out, from) = self.part(keep);
        let _ = out.normals.set(from.iter().map(|i| n[*i as usize]).collect());
        out
    }

    /// Only some triangles, unused vertices dropped; also the original number of each vertex kept.
    pub fn part(&self, keep: impl Fn(u32) -> bool) -> (Mesh, Vec<u32>) {
        let mut number = vec![u32::MAX; self.verts.len()];
        let (mut verts, mut from, mut tris) = (Vec::new(), Vec::new(), Vec::new());
        for (i, t) in self.tris.iter().enumerate() {
            if !keep(i as u32) { continue; }
            tris.push(t.map(|k| {
                let n = &mut number[k as usize];
                if *n == u32::MAX { *n = verts.len() as u32; verts.push(self.verts[k as usize]); from.push(k); }
                *n
            }));
        }
        (Mesh::new(verts, tris), from)
    }
}

struct Cost(f32, Vec3);
impl parry3d::partitioning::BvhLeafCost for Cost { fn cost(&self) -> f32 { self.0 } }

trait BoxDistance { fn distance_to_point(&self, p: Vec3) -> f32; }
impl BoxDistance for Aabb { fn distance_to_point(&self, p: Vec3) -> f32 { p.clamp(self.mins, self.maxs).distance(p) } }

pub fn vertex_normals(verts: &[Vec3], tris: &[Tri]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; verts.len()];
    for t in tris {
        let p = t.map(|i| verts[i as usize]);
        let f = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        for k in 0..3 {
            let (a, b) = ((p[(k + 1) % 3] - p[k]).normalize_or_zero(), (p[(k + 2) % 3] - p[k]).normalize_or_zero());
            n[t[k] as usize] += f * a.dot(b).clamp(-1.0, 1.0).acos();
        }
    }
    n.iter_mut().for_each(|n| *n = n.normalize_or_zero());
    n
}

/// One vertex per place (bit for bit), flat triangles dropped, unused vertices dropped.
pub fn weld(verts: &[Vec3], tris: &[Tri]) -> (Vec<Vec3>, Vec<Tri>) {
    let bits = |v: f32| (v + 0.0).to_bits() as u128; // + 0.0: -0 and 0 are the same place
    let mut keys: Vec<u128> = verts.par_iter().enumerate().map(|(i, p)| bits(p.x) << 96 | bits(p.y) << 64 | bits(p.z) << 32 | i as u128).collect();
    keys.par_sort_unstable();
    let mut first = vec![0u32; verts.len()];
    let mut head = keys.first().copied().unwrap_or(0);
    for &k in &keys {
        if k >> 32 != head >> 32 { head = k; }
        first[k as u32 as usize] = head as u32;
    }
    drop(keys);
    let (mut number, mut out, mut kept) = (vec![u32::MAX; verts.len()], Vec::new(), Vec::with_capacity(tris.len()));
    for t in tris {
        let f = t.map(|i| first[i as usize]);
        if f[0] == f[1] || f[1] == f[2] || f[2] == f[0] { continue; }
        kept.push(f.map(|i| {
            if number[i as usize] == u32::MAX { number[i as usize] = out.len() as u32; out.push(verts[i as usize]); }
            number[i as usize]
        }));
    }
    (out, kept)
}

pub fn ray_triangle(o: Vec3, d: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (e, f) = (b - a, c - a);
    let p = d.cross(f);
    let det = e.dot(p);
    if det == 0.0 { return None; }
    let s = (o - a) / det;
    let u = s.dot(p);
    let q = s.cross(e);
    let v = d.dot(q);
    let t = f.dot(q);
    (u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6 && t > 0.0).then_some(t)
}

pub fn closest_on_triangle(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    // Ericson, Real-Time Collision Detection, 5.1.5.
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 { return a; }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 { return b; }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return a + ab * (d1 / (d1 - d3)); }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 { return c; }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return a + ac * (d2 / (d2 - d6)); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 { return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))); }
    let k = 1.0 / (va + vb + vc);
    a + ab * (vb * k) + ac * (vc * k)
}

pub fn barycentric(p: Vec3, [a, b, c]: [Vec3; 3]) -> [f32; 3] {
    let (u, v, w) = (b - a, c - a, p - a);
    let (uu, uv, vv, wu, wv) = (u.dot(u), u.dot(v), v.dot(v), w.dot(u), w.dot(v));
    let k = uu * vv - uv * uv;
    if k.abs() < 1e-20 { return [1.0, 0.0, 0.0]; }
    let (y, z) = ((vv * wu - uv * wv) / k, (uu * wv - uv * wu) / k);
    [1.0 - y - z, y, z]
}

pub fn section(v: &[Vec3], tris: &[Tri], n: Vec3, d: f32) -> Vec<[Vec3; 2]> {
    let side: Vec<f32> = v.par_iter().with_min_len(8192).map(|p| n.dot(*p) - d).collect();
    tris.par_chunks(16384).flat_map_iter(|chunk| {
        let mut out = Vec::new();
        for t in chunk {
            let s = t.map(|i| side[i as usize]);
            let up = s.map(|x| x >= 0.0);
            if up[0] == up[1] && up[1] == up[2] { continue; }
            let mut ends = [Vec3::ZERO; 2];
            let mut k = 0;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if up[a] != up[b] {
                    // Always from the lower number: two neighbours find exactly the same point.
                    let (a, b) = if t[a] < t[b] { (a, b) } else { (b, a) };
                    ends[k] = v[t[a] as usize].lerp(v[t[b] as usize], s[a] / (s[a] - s[b]));
                    k += 1;
                }
            }
            out.push(ends);
        }
        out
    }).collect()
}

// --- Files (raw coordinates, always)

pub fn read(name: &str, bytes: &[u8]) -> Result<Mesh, String> {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "stl" => read_stl(bytes),
        "obj" => read_obj(bytes),
        "ply" => read_ply(bytes),
        e => Err(format!("format .{e} non pris en charge (STL, OBJ ou PLY)")),
    }
}

pub fn read_stl(bytes: &[u8]) -> Result<Mesh, String> {
    if bytes.len() >= 84 {
        let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        if n > 0 && bytes.len() >= 84 + 50 * n && !(bytes.starts_with(b"solid") && bytes.len() != 84 + 50 * n && text_stl(bytes).is_some()) {
            let f = |b: &[u8], o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
            let corners: Vec<Vec3> = bytes[84..84 + 50 * n].par_chunks_exact(50)
                .flat_map_iter(|t| (0..3).map(move |c| Vec3::new(f(t, 12 + 12 * c), f(t, 16 + 12 * c), f(t, 20 + 12 * c)))).collect();
            return Mesh::from_corners(&corners);
        }
    }
    Mesh::from_corners(&text_stl(bytes).ok_or("STL illisible ou tronqué")?)
}

fn text_stl(bytes: &[u8]) -> Option<Vec<Vec3>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = Vec::new();
    for l in text.lines() {
        if let Some(r) = l.trim_start().strip_prefix("vertex") { out.push(numbers(r)?); }
    }
    (out.len() >= 3 && out.len() % 3 == 0).then_some(out)
}

fn numbers(s: &str) -> Option<Vec3> {
    let mut n = s.split_whitespace().map(|x| x.parse::<f32>());
    Some(Vec3::new(n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?))
}

fn read_obj(bytes: &[u8]) -> Result<Mesh, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "OBJ illisible")?;
    let (mut v, mut t) = (Vec::new(), Vec::new());
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("v ") { v.push(numbers(r).ok_or("OBJ : point illisible")?); }
        else if let Some(r) = l.strip_prefix("f ") {
            let f: Vec<u32> = r.split_whitespace().map(|w| {
                let i: i64 = w.split('/').next().unwrap_or("").parse().map_err(|_| "OBJ : face illisible")?;
                let i = if i < 0 { v.len() as i64 + i } else { i - 1 };
                if i < 0 || i >= v.len() as i64 { Err("OBJ : face hors du fichier") } else { Ok(i as u32) }
            }).collect::<Result<_, _>>()?;
            for k in 1..f.len().saturating_sub(1) { t.push([f[0], f[k], f[k + 1]]); }
        }
    }
    let (v, t) = weld(&v, &t);
    if t.is_empty() { Err("OBJ sans surface".into()) } else { Ok(Mesh::new(v, t)) }
}

fn read_ply(bytes: &[u8]) -> Result<Mesh, String> {
    let bad = || "PLY illisible".to_string();
    let end = bytes.windows(10).position(|w| w == b"end_header").ok_or_else(bad)?;
    let body = end + bytes[end..].iter().position(|b| *b == b'\n').ok_or_else(bad)? + 1;
    let head = String::from_utf8_lossy(&bytes[..end]).to_string();
    let format = head.lines().find_map(|l| l.strip_prefix("format ")).ok_or_else(bad)?.to_string();
    // (element, count, properties): a list property is (count type, item type).
    type Property = (String, Option<String>, String);
    let mut elements: Vec<(String, usize, Vec<Property>)> = Vec::new();
    for l in head.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["element", n, c] => elements.push((n.to_string(), c.parse().map_err(|_| bad())?, vec![])),
            ["property", "list", c, t, n] => elements.last_mut().ok_or_else(bad)?.2.push((n.to_string(), Some(c.to_string()), t.to_string())),
            ["property", t, n] => elements.last_mut().ok_or_else(bad)?.2.push((n.to_string(), None, t.to_string())),
            _ => {}
        }
    }
    let ascii = format.starts_with("ascii");
    let big = format.contains("big");
    let text = if ascii { String::from_utf8_lossy(&bytes[body..]).to_string() } else { String::new() };
    let mut words = text.split_whitespace();
    let mut at = body;
    let mut next = |t: &str| -> Option<f64> {
        if ascii { return words.next()?.parse().ok(); }
        let n = match t { "char" | "uchar" | "int8" | "uint8" => 1, "short" | "ushort" | "int16" | "uint16" => 2, "double" | "float64" => 8, _ => 4 };
        let mut b = bytes.get(at..at + n)?.to_vec();
        at += n;
        if big { b.reverse(); }
        Some(match t {
            "char" | "int8" => b[0] as i8 as f64, "uchar" | "uint8" => b[0] as f64,
            "short" | "int16" => i16::from_le_bytes([b[0], b[1]]) as f64, "ushort" | "uint16" => u16::from_le_bytes([b[0], b[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes(b.try_into().ok()?) as f64, "uint" | "uint32" => u32::from_le_bytes(b.try_into().ok()?) as f64,
            "double" | "float64" => f64::from_le_bytes(b.try_into().ok()?), _ => f32::from_le_bytes(b.try_into().ok()?) as f64,
        })
    };
    let (mut v, mut t) = (Vec::new(), Vec::new());
    for (name, count, props) in &elements {
        for _ in 0..*count {
            let mut p = [0.0f32; 3];
            for (prop, list, kind) in props {
                match list {
                    Some(c) => {
                        let n = next(c).ok_or_else(bad)? as usize;
                        let f: Vec<u32> = (0..n).map(|_| next(kind).map(|x| x as u32)).collect::<Option<_>>().ok_or_else(bad)?;
                        if name == "face" && prop.starts_with("vertex_ind") { for k in 1..f.len().saturating_sub(1) { t.push([f[0], f[k], f[k + 1]]); } }
                    }
                    None => { let x = next(kind).ok_or_else(bad)? as f32; if let Some(k) = ["x", "y", "z"].iter().position(|n| n == prop) { p[k] = x; } }
                }
            }
            if name == "vertex" { v.push(Vec3::from(p)); }
        }
    }
    if t.iter().flatten().any(|i| *i as usize >= v.len()) { return Err(bad()); }
    let (v, t) = weld(&v, &t);
    if t.is_empty() { Err("PLY sans surface".into()) } else { Ok(Mesh::new(v, t)) }
}

pub fn write_stl(m: &Mesh) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out[..12].copy_from_slice(b"OMFS Planner");
    out.extend((m.tris.len() as u32).to_le_bytes());
    out.reserve(50 * m.tris.len());
    for t in 0..m.tris.len() as u32 {
        for p in std::iter::once(m.face_normal(t)).chain(m.corners(t)) { for x in p.to_array() { out.extend(x.to_le_bytes()); } }
        out.extend([0, 0]);
    }
    out
}

pub fn affine(rows: [[f64; 4]; 3]) -> DAffine3 {
    let c = |k: usize| DVec3::new(rows[0][k], rows[1][k], rows[2][k]);
    DAffine3::from_cols(c(0), c(1), c(2), c(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{bumpy_ball, cylinder};

    #[test]
    fn welded_and_closed() {
        let m = bumpy_ball(Vec3::splat(90.0), 40);
        assert_eq!((m.tris.len(), m.verts.len()), (12 * 40 * 40, 6 * 40 * 40 + 2)); // Euler: closed, one piece
        assert!(m.verts.iter().zip(m.normals()).all(|(v, n)| (*v - 90.0).dot(*n) > 0.0));
    }

    #[test]
    fn nearest_and_signed_distance_agree_with_every_triangle() {
        let m = bumpy_ball(Vec3::ZERO, 12);
        for k in 0..300 {
            let a = k as f32;
            let p = Vec3::new((a * 1.3).sin(), (a * 0.7).cos(), (a * 2.1).sin()) * (10.0 + a * 0.15);
            let all = (0..m.tris.len() as u32).map(|t| closest_on_triangle(p, m.corners(t)).distance(p)).fold(f32::MAX, f32::min);
            assert!((m.nearest(p).distance - all).abs() < 1e-4);
            let inside = m.crossings(p, Vec3::new(0.3, 0.5, 0.81).normalize()).iter().filter(|c| c.0 > 0.0).count() % 2 == 1;
            assert_eq!(m.signed_distance(p) < 0.0, inside, "{p}");
        }
    }

    #[test]
    fn files_keep_the_coordinates() {
        let m = cylinder(Vec3::new(10.0, 20.0, 30.0), Vec3::Z, 5.0, 40.0);
        let r = read("a.STL", &write_stl(&m)).unwrap();
        assert_eq!((r.tris.len(), r.min, r.max), (m.tris.len(), m.min, m.max));
        let text = "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n1 1 0\n0 1 0\n4 0 1 2 3\n";
        assert_eq!(read("a.ply", text.as_bytes()).unwrap().area(), 1.0);
        assert_eq!(read("a.obj", b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1/1 2/1 3/1 4/1\n").unwrap().area(), 1.0);
        let ascii = b"solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid";
        assert_eq!(read("a.stl", ascii).unwrap().area(), 0.5);
    }

    #[test]
    fn section_of_a_cylinder() {
        let m = cylinder(Vec3::new(10.0, 20.0, 30.0), Vec3::Z, 5.0, 40.0);
        let cut = m.section(Vec3::Z, 33.0);
        let length: f32 = cut.iter().map(|s| s[0].distance(s[1])).sum();
        assert!((length - 64.0 * 2.0 * 5.0 * (std::f32::consts::PI / 64.0).sin()).abs() < 1e-2);
        assert!(m.section(Vec3::Z, 60.0).is_empty());
    }
}
