//! Gray CBCT volume in patient coordinates (LPS mm), kept as read. Same conventions as the add-on's slice_core.py.
use glam::{DMat3, DVec3, Mat3, Vec3};
use std::io::Read;

pub struct Volume {
    pub data: Vec<i16>, // i fastest, then j, k
    pub size: [usize; 3],
    pub dirs: Mat3, // column a = step of voxel axis a, in mm
    pub origin: Vec3,
    pub inv: Mat3,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plane { Axial, Sagittal, Coronal }

impl Plane {
    pub const ALL: [Plane; 3] = [Plane::Axial, Plane::Sagittal, Plane::Coronal];
    pub fn name(self) -> &'static str { ["Axiale", "Sagittale", "Coronale"][self as usize] }
    /// (right, up) of the screen, radiological convention.
    pub fn axes(self) -> (Vec3, Vec3) {
        match self {
            Plane::Axial => (Vec3::X, Vec3::NEG_Y),
            Plane::Coronal => (Vec3::X, Vec3::Z),
            Plane::Sagittal => (Vec3::Y, Vec3::Z),
        }
    }
    /// Direction of the next slice: superior, left, anterior.
    pub fn scroll(self) -> Vec3 {
        match self { Plane::Axial => Vec3::Z, Plane::Sagittal => Vec3::X, Plane::Coronal => Vec3::NEG_Y }
    }
    /// Letters at the left, right, bottom, top of the screen.
    pub fn letters(self) -> [&'static str; 4] {
        match self { Plane::Axial => ["D", "G", "P", "A"], Plane::Sagittal => ["A", "P", "I", "S"], Plane::Coronal => ["D", "G", "I", "S"] }
    }
}

impl Volume {
    pub fn new(data: Vec<i16>, size: [usize; 3], dirs: Mat3, origin: Vec3) -> Self {
        Self { data, size, dirs, origin, inv: dirs.inverse() }
    }

    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|c| {
            let ijk = Vec3::from(std::array::from_fn::<f32, 3, _>(|a| if c >> a & 1 == 1 { self.size[a] as f32 - 1.0 } else { 0.0 }));
            self.dirs * ijk + self.origin
        })
    }

    pub fn range(&self, dir: Vec3) -> (f32, f32) {
        self.corners().iter().fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c.dot(dir)), b.max(c.dot(dir))))
    }

    /// mm between two slices: spacing of the voxel axis closest to the scroll direction.
    pub fn step(&self, plane: Plane) -> f32 {
        let s = plane.scroll();
        (0..3).map(|a| self.dirs.col(a)).max_by(|a, b| a.normalize().dot(s).abs().total_cmp(&b.normalize().dot(s).abs())).unwrap().length()
    }

    /// `p` moved by whole slices, on the voxel grid, kept inside.
    pub fn stepped(&self, plane: Plane, p: Vec3, steps: i32) -> Vec3 {
        let (dir, step, (first, last)) = (plane.scroll(), self.step(plane), self.range(plane.scroll()));
        let index = ((p.dot(dir) - first) / step).round() + steps as f32;
        p + dir * ((first + index * step).clamp(first, last) - p.dot(dir))
    }

    /// (slice number from 1, count)
    pub fn index(&self, plane: Plane, p: Vec3) -> (i32, i32) {
        let (step, (first, last)) = (self.step(plane), self.range(plane.scroll()));
        (((p.dot(plane.scroll()) - first) / step).round() as i32 + 1, ((last - first) / step).round() as i32 + 1)
    }

    pub fn clamped(&self, p: Vec3) -> Vec3 {
        let max = Vec3::from(self.size.map(|s| s as f32 - 1.0));
        let ijk = self.inv * (p - self.origin);
        let kept = ijk.clamp(Vec3::ZERO, max);
        if kept.distance(ijk) < 1e-3 { p } else { self.dirs * kept + self.origin } // inside: exactly the same point
    }

    pub fn sample(&self, p: Vec3) -> Option<f32> {
        let v = self.inv * (p - self.origin);
        let max = Vec3::from(self.size.map(|s| s as f32 - 1.0));
        if v.cmplt(Vec3::splat(-0.5)).any() || v.cmpgt(max + 0.5).any() { return None; }
        let v = v.clamp(Vec3::ZERO, max);
        let b = v.floor();
        let f = v - b;
        let at = |d: [usize; 3]| {
            let i: [usize; 3] = std::array::from_fn(|a| (b[a] as usize + d[a]).min(self.size[a] - 1));
            self.data[i[0] + self.size[0] * (i[1] + self.size[1] * i[2])] as f32
        };
        let mut out = 0.0;
        for c in 0..8 {
            let d = [c & 1, c >> 1 & 1, c >> 2 & 1];
            out += (0..3).map(|a| if d[a] == 1 { f[a] } else { 1.0 - f[a] }).product::<f32>() * at(d);
        }
        Some(out)
    }

    /// (window, level) from the 1 and 99.5 percentiles.
    pub fn auto_window(&self) -> (f32, f32) {
        let mut s: Vec<i16> = self.data.iter().step_by((self.data.len() / 2_000_000).max(1)).copied().collect();
        s.sort_unstable();
        let q = |f: f64| s[((s.len() - 1) as f64 * f) as usize] as f32;
        let (lo, hi) = (q(0.01), q(0.995));
        ((hi - lo).max(1.0), (hi + lo) / 2.0)
    }
}

/// An NRRD file in patient axes: 3 dimensions, or 4 with several maps (which vary fastest).
pub struct Nrrd { pub maps: Option<usize>, pub size: [usize; 3], pub dirs: Mat3, pub origin: Vec3, pub kind: String, pub body: Vec<u8> }

pub fn open_nrrd(raw: &[u8]) -> Result<Nrrd, String> {
    let end = raw.windows(2).take(65536).position(|w| w == b"\n\n").filter(|_| raw.starts_with(b"NRRD")).ok_or("pas un fichier NRRD")?;
    let text = String::from_utf8_lossy(&raw[..end]).to_string();
    let field = |k: &str| text.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.trim().eq_ignore_ascii_case(k)).map(|(_, v)| v.trim_start_matches('=').trim().to_string()));
    let sizes: Vec<usize> = field("sizes").ok_or("NRRD sans dimensions")?.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    let (maps, size) = match sizes[..] { [a, b, c] => (None, [a, b, c]), [m, a, b, c] => (Some(m), [a, b, c]), _ => return Err("volume 3D attendu".into()) };
    let nums = |s: &str| s.split(|c: char| "(), ".contains(c)).filter_map(|x| x.parse::<f32>().ok()).filter(|x| x.is_finite()).collect::<Vec<_>>();
    let d = nums(&field("space directions").ok_or("NRRD sans orientation")?);
    if d.len() != 9 { return Err("orientation NRRD non prise en charge".into()); }
    let mut dirs = Mat3::from_cols_slice(&d);
    let o = nums(&field("space origin").unwrap_or("(0,0,0)".into()));
    if o.len() != 3 { return Err("origine NRRD non prise en charge".into()); }
    let mut origin = Vec3::from_slice(&o);
    match field("space").unwrap_or("left-posterior-superior".into()).to_lowercase().as_str() {
        "left-posterior-superior" | "lps" => {}
        "right-anterior-superior" | "ras" => {
            let f = Vec3::new(-1.0, -1.0, 1.0);
            (dirs, origin) = (Mat3::from_diagonal(f) * dirs, origin * f);
        }
        s => return Err(format!("espace NRRD non pris en charge : {s}")),
    }
    let mut body = Vec::new();
    match field("encoding").unwrap_or("raw".into()).as_str() {
        "gzip" | "gz" => { flate2::read::MultiGzDecoder::new(&raw[end + 2..]).read_to_end(&mut body).map_err(|e| e.to_string())?; }
        "raw" => body.extend_from_slice(&raw[end + 2..]),
        e => return Err(format!("encodage NRRD non pris en charge : {e}")),
    }
    if field("endian").is_some_and(|e| e != "little") { return Err("NRRD gros-boutiste non pris en charge".into()); }
    let kind = match field("type").unwrap_or_default().as_str() { "uint8" | "uchar" | "unsigned char" | "uint8_t" => "uint8", "short" | "int16" | "signed short" | "short int" | "int16_t" => "int16", "ushort" | "uint16" | "unsigned short" | "uint16_t" => "uint16", k => return Err(format!("type NRRD non pris en charge : {k}")) };
    let n = size.iter().product::<usize>() * maps.unwrap_or(1) * if kind == "uint8" { 1 } else { 2 };
    if body.len() < n { return Err("NRRD tronqué".into()); }
    body.truncate(n);
    Ok(Nrrd { maps, size, dirs, origin, kind: kind.into(), body })
}

/// Head of a raw NRRD: `kind` "int16", or "uint8" with several maps, which vary fastest.
pub fn nrrd_head(maps: Option<usize>, size: [usize; 3], dirs: DMat3, origin: DVec3) -> Vec<u8> {
    let v = |v: DVec3| format!("({},{},{})", v.x, v.y, v.z);
    let (kind, dims, first, none, list) = match maps { Some(n) => ("uint8", 4, format!("{n} "), "none ", "list "), None => ("int16", 3, String::new(), "", "") };
    let endian = if maps.is_none() { "endian: little\n" } else { "" };
    format!("NRRD0005\ntype: {kind}\ndimension: {dims}\nspace: left-posterior-superior\nsizes: {first}{} {} {}\nspace directions: {none}{} {} {}\nkinds: {list}domain domain domain\n{endian}encoding: raw\nspace origin: {}\n\n", size[0], size[1], size[2], v(dirs.x_axis), v(dirs.y_axis), v(dirs.z_axis), v(origin)).into_bytes()
}

/// A box of the image as a file.
pub fn write_nrrd(v: &Volume, low: [usize; 3], size: [usize; 3]) -> Vec<u8> {
    let dirs = v.dirs.as_dmat3();
    let mut out = nrrd_head(None, size, dirs, v.origin.as_dvec3() + dirs * DVec3::new(low[0] as f64, low[1] as f64, low[2] as f64));
    for k in 0..size[2] { for j in 0..size[1] {
        let from = low[0] + v.size[0] * (low[1] + j + v.size[1] * (low[2] + k));
        out.extend(v.data[from..from + size[0]].iter().flat_map(|x| x.to_le_bytes()));
    } }
    out
}

pub fn read_nrrd(raw: &[u8]) -> Result<Volume, String> {
    let f = open_nrrd(raw)?;
    if f.maps.is_some() { return Err("volume 3D en niveaux de gris attendu".into()); }
    let b = &f.body;
    let data = match f.kind.as_str() {
        "int16" => b.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect(),
        "uint16" => b.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]).min(32767) as i16).collect(),
        _ => b.iter().map(|b| *b as i16).collect(),
    };
    Ok(Volume::new(data, f.size, f.dirs, f.origin))
}

/// Volume matching mesh::bumpy_ball: 1000 inside, 0 outside, a linear ramp one voxel wide across the surface.
pub fn synthetic(center: Vec3, n: usize, spacing: f32) -> Volume {
    use rayon::prelude::*;
    let origin = center - Vec3::splat((n as f32 - 1.0) / 2.0 * spacing);
    let data = (0..n * n * n).into_par_iter().map(|c| {
        let p = Vec3::new((c % n) as f32, (c / n % n) as f32, (c / n / n) as f32) * spacing + origin - center;
        let depth = crate::shapes::bump(p.normalize_or(Vec3::X)) - p.length();
        ((depth / spacing + 0.5).clamp(0.0, 1.0) * 1000.0) as i16
    }).collect();
    Volume::new(data, [n; 3], Mat3::from_diagonal(Vec3::splat(spacing)), origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> Volume {
        let (n, dirs) = ([20, 30, 25], Mat3::from_diagonal(Vec3::new(0.3, 0.4, 0.5)));
        let data = (0..n.iter().product::<usize>()).map(|c| (10 * (c % 20) + 7 * (c / 20 % 30) + 3 * (c / 600)) as i16).collect();
        Volume::new(data, n, dirs, Vec3::new(5.0, -3.0, 12.0))
    }

    #[test]
    fn sampling_is_exact_on_a_ramp() {
        let v = ramp();
        let ijk = Vec3::new(4.25, 11.5, 20.75);
        let got = v.sample(v.dirs * ijk + v.origin).unwrap();
        assert!((got - ijk.dot(Vec3::new(10.0, 7.0, 3.0))).abs() < 1e-2);
        assert!(v.sample(Vec3::ZERO).is_none());
    }

    #[test]
    fn stepping_stays_on_the_grid() {
        let v = ramp();
        for (plane, count) in [(Plane::Axial, 25), (Plane::Sagittal, 20), (Plane::Coronal, 30)] {
            let c = v.stepped(plane, v.clamped(Vec3::ZERO), -1000);
            assert_eq!(v.index(plane, c), (1, count));
            assert_eq!(v.index(plane, v.stepped(plane, c, 7)).0, 8);
            assert_eq!(v.index(plane, v.stepped(plane, c, 1000)).0, count);
        }
    }

    #[test]
    fn nrrd_ras_is_flipped() {
        let head = b"NRRD0005\ntype: int16\ndimension: 3\nspace: right-anterior-superior\nsizes: 2 2 2\nspace directions: (1,0,0) (0,1,0) (0,0,2)\nendian: little\nencoding: raw\nspace origin: (5,6,7)\n\n";
        let mut raw = head.to_vec();
        for v in 0..8i16 { raw.extend(v.to_le_bytes()); }
        let v = read_nrrd(&raw).unwrap();
        assert_eq!(v.sample(Vec3::new(-6.0, -6.0, 7.0)), Some(1.0)); // voxel (1, 0, 0)
        assert_eq!(v.sample(Vec3::new(-5.0, -6.0, 9.0)), Some(4.0)); // voxel (0, 0, 1)
    }

    /// The mesh contour lies where the image goes from bone to air (criterion 4: half a voxel).
    #[test]
    fn contour_matches_the_image() {
        let c = Vec3::new(90.0, 80.0, 75.0);
        let (v, m) = (synthetic(c, 240, 0.3), crate::shapes::bumpy_ball(c, 200));
        let mut worst = 0.0f32;
        for plane in Plane::ALL {
            let n = plane.scroll();
            for s in m.section(n, c.dot(n) + 6.0) {
                let p = (s[0] + s[1]) / 2.0;
                let out = (p - c).normalize();
                // distance along the radius to the half-way gray value
                let edge = (-40..=40).map(|k| k as f32 * 0.02).min_by(|a, b| {
                    let e = |t: &f32| (v.sample(p + out * *t).unwrap() - 500.0).abs();
                    e(a).total_cmp(&e(b))
                }).unwrap();
                worst = worst.max(edge.abs());
            }
        }
        println!("pire écart contour-image {worst} mm");
        assert!(worst <= 0.15);
    }
}
