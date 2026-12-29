//! CBCT from a folder of DICOM files, uncompressed. Read only, on this computer; nothing but the image and its
//! geometry is kept: no name, no number, no date.
use kernel::glam::{Mat3, Vec3};
use kernel::volume::Volume;
use kernel::Progress;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const POSITION: u32 = 0x0020_0032;
const ORIENTATION: u32 = 0x0020_0037;
const PIXELS: u32 = 0x7FE0_0010;
const KEPT: [u32; 16] = [0x0002_0010, 0x0008_0060, 0x0018_0050, 0x0018_0088, 0x0020_000E, POSITION, ORIENTATION, 0x0028_0002, 0x0028_0008, 0x0028_0010, 0x0028_0011, 0x0028_0030, 0x0028_0100, 0x0028_0103, 0x0028_1052, 0x0028_1053];

#[derive(Default)]
struct Reader<'a> { b: &'a [u8], tags: BTreeMap<u32, Vec<&'a [u8]>>, pixels: Option<std::ops::Range<usize>>, compressed: bool }

impl<'a> Reader<'a> {
    fn u16(&self, p: usize) -> Option<u32> { Some(u16::from_le_bytes(self.b.get(p..p + 2)?.try_into().ok()?) as u32) }
    fn u32(&self, p: usize) -> Option<u32> { Some(u32::from_le_bytes(self.b.get(p..p + 4)?.try_into().ok()?)) }

    /// Elements from `p` to `end`, going into sequences; returns where it stopped.
    fn walk(&mut self, mut p: usize, end: usize, explicit: bool, depth: u32) -> Option<usize> {
        if depth > 12 { return None; }
        while p + 8 <= end {
            let tag = self.u16(p)? << 16 | self.u16(p + 2)?;
            if tag == 0xFFFE_E00D || tag == 0xFFFE_E0DD { return Some(p + 8); } // end of an item, of a sequence
            let (vr, start, len) = if tag >> 16 == 0xFFFE { (*b"  ", p + 8, self.u32(p + 4)?) }
                else if explicit || tag >> 16 == 2 {
                    let vr: [u8; 2] = self.b.get(p + 4..p + 6)?.try_into().ok()?;
                    if [*b"OB", *b"OW", *b"OF", *b"OD", *b"OL", *b"OV", *b"SQ", *b"UC", *b"UR", *b"UT", *b"UN", *b"SV", *b"UV"].contains(&vr) { (vr, p + 12, self.u32(p + 8)?) } else { (vr, p + 8, self.u16(p + 6)?) }
                } else { (*b"  ", p + 8, self.u32(p + 4)?) };
            let open = len == u32::MAX;
            let stop = if open { end } else { start.checked_add(len as usize)?.min(end) };
            if tag == PIXELS && depth == 0 {
                self.compressed = open;
                self.pixels = Some(start..stop);
                return Some(end);
            }
            // The enhanced format keeps each frame's place inside sequences.
            let sequence = tag == 0xFFFE_E000 || &vr == b"SQ" || open || [0x5200_9229, 0x5200_9230, 0x0020_9113, 0x0020_9116, 0x0028_9110, 0x0028_9145].contains(&tag);
            if sequence { let at = self.walk(start, stop, explicit, depth + 1)?; p = if open { at } else { stop }; continue; }
            if KEPT.contains(&tag) { let v = &self.b[start..stop]; self.tags.entry(tag).or_default().push(v); }
            p = stop;
        }
        Some(p.min(end))
    }

    fn text(&self, tag: u32) -> Option<String> { Some(String::from_utf8_lossy(self.tags.get(&tag)?.first()?).trim_matches(['\0', ' ']).to_string()) }
    fn numbers(v: &[u8]) -> Vec<f32> { String::from_utf8_lossy(v).split('\\').filter_map(|x| x.trim_matches(['\0', ' ']).parse().ok()).collect() }
    fn first(&self, tag: u32) -> Option<Vec<f32>> { self.tags.get(&tag)?.first().map(|v| Self::numbers(v)) }
    fn short(&self, tag: u32) -> Option<u32> { let v = self.tags.get(&tag)?.first()?; Some(u16::from_le_bytes(v.get(..2)?.try_into().ok()?) as u32) }
}

struct Slice { series: String, size: [usize; 2], spacing: [f32; 2], dirs: [Vec3; 2], at: Vec3, data: Vec<i16> }

/// `None`: not a DICOM image. An error: an image, but not one we can read.
fn read_file(path: &Path) -> Option<Result<Vec<Slice>, String>> {
    let b = std::fs::read(path).ok()?;
    let start = if b.get(128..132) == Some(b"DICM") { 132 } else { return None };
    let mut r = Reader { b: &b, ..Default::default() };
    // The header (group 2) is always explicit; it says how the rest is written.
    let group = r.u32(start + 8)? as usize + start + 12;
    r.walk(start, group, true, 0)?;
    let syntax = r.text(0x0002_0010)?;
    let explicit = match syntax.as_str() { "1.2.840.10008.1.2" => false, "1.2.840.10008.1.2.1" => true, _ => return Some(Err(format!("images compressées ({syntax})"))) };
    let end = b.len();
    r.walk(group, end, explicit, 0)?;
    let pixels = r.pixels.clone()?;
    let (rows, cols) = (r.short(0x0028_0010)? as usize, r.short(0x0028_0011)? as usize);
    if r.compressed { return Some(Err("images compressées".into())); }
    if r.short(0x0028_0002).unwrap_or(1) != 1 || r.short(0x0028_0100)? != 16 { return None; }
    let frames = r.first(0x0028_0008).and_then(|v| v.first().copied()).unwrap_or(1.0).max(1.0) as usize;
    let o = r.first(ORIENTATION).filter(|o| o.len() == 6).unwrap_or_else(|| vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let dirs = [Vec3::new(o[0], o[1], o[2]).normalize_or_zero(), Vec3::new(o[3], o[4], o[5]).normalize_or_zero()];
    let normal = dirs[0].cross(dirs[1]);
    let spacing = r.first(0x0028_0030).filter(|s| s.len() == 2)?;
    let places: Vec<Vec3> = r.tags.get(&POSITION).map(|l| l.iter().map(|v| Reader::numbers(v)).filter(|v| v.len() == 3).map(|v| Vec3::new(v[0], v[1], v[2])).collect()).unwrap_or_default();
    let step = r.first(0x0018_0088).or_else(|| r.first(0x0018_0050)).and_then(|v| v.first().copied()).unwrap_or(spacing[0]);
    let one = |t| r.first(t).and_then(|v| v.first().copied());
    let (slope, add) = (one(0x0028_1053).unwrap_or(1.0), one(0x0028_1052).unwrap_or(0.0));
    let signed = r.short(0x0028_0103).unwrap_or(0) == 1;
    let count = rows * cols;
    let raw = &b[pixels];
    if count == 0 || raw.len() < count * 2 * frames { return Some(Err("fichier incomplet".into())); }
    let series = r.text(0x0020_000E).unwrap_or_default();
    Some(Ok((0..frames).map(|f| {
        let data = raw[f * count * 2..(f + 1) * count * 2].chunks_exact(2).map(|c| {
            let v = u16::from_le_bytes([c[0], c[1]]);
            ((if signed { v as i16 as f32 } else { v as f32 }) * slope + add).round().clamp(-32768.0, 32767.0) as i16
        }).collect();
        let at = if places.len() == frames { places[f] } else { places.first().copied().unwrap_or(Vec3::ZERO) + normal * step * f as f32 };
        Slice { series: series.clone(), size: [cols, rows], spacing: [spacing[1], spacing[0]], dirs, at, data }
    }).collect()))
}

/// The largest series of these files, as one volume.
pub fn read(files: &[PathBuf], p: &Progress) -> Result<Volume, String> {
    p.say("Lecture du CBCT");
    let done = std::sync::atomic::AtomicUsize::new(0);
    let all: Vec<Result<Vec<Slice>, String>> = files.par_iter().filter_map(|f| {
        if p.stopped() { return None; }
        p.set(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f32 / files.len() as f32);
        read_file(f)
    }).collect();
    p.check()?;
    let mut series: BTreeMap<(String, [usize; 2]), Vec<Slice>> = BTreeMap::new();
    let mut problem = None;
    for r in all { match r { Ok(l) => for s in l { series.entry((s.series.clone(), s.size)).or_default().push(s); }, Err(e) => problem = Some(e) } }
    let mut s = series.into_values().max_by_key(|l| l.len() * l[0].size[0] * l[0].size[1]).ok_or_else(|| problem.clone().unwrap_or_else(|| "Aucune image DICOM dans ce dossier".into()))?;
    if s.len() < 10 { return Err(problem.unwrap_or_else(|| "Trop peu de coupes DICOM pour un volume".into())); }
    let [u, v] = s[0].dirs;
    let n = u.cross(v);
    s.sort_by(|a, b| a.at.dot(n).total_cmp(&b.at.dot(n)));
    s.dedup_by(|a, b| (a.at.dot(n) - b.at.dot(n)).abs() < 1e-3);
    let (first, last) = (s[0].at, s[s.len() - 1].at);
    let step = (last - first).dot(n) / (s.len() - 1) as f32;
    if step <= 1e-3 { return Err("Coupes DICOM sans position".into()); }
    if s.windows(2).any(|w| ((w[1].at - w[0].at).dot(n) - step).abs() > 0.1 * step.max(0.1)) { return Err("Coupes manquantes ou irrégulières dans la série DICOM".into()); }
    let [w, h] = s[0].size;
    let dirs = Mat3::from_cols(u * s[0].spacing[0], v * s[0].spacing[1], (last - first) / (s.len() - 1) as f32);
    let size = [w, h, s.len()];
    let mut data = Vec::with_capacity(w * h * s.len());
    for x in s { data.extend(x.data); }
    Ok(Volume::new(data, size, dirs, first))
}

/// Written for the tests only: one slice, explicit little endian.
#[cfg(test)]
fn slice_file(k: usize, explicit: bool) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b.extend(b"DICM");
    let put = |b: &mut Vec<u8>, tag: u32, vr: &[u8; 2], v: &[u8], explicit: bool| {
        let mut v = v.to_vec();
        if v.len() % 2 == 1 { v.push(b' '); }
        b.extend(((tag >> 16) as u16).to_le_bytes()); b.extend((tag as u16).to_le_bytes());
        if !explicit { b.extend((v.len() as u32).to_le_bytes()); }
        else if vr == b"OW" { b.extend(vr); b.extend([0, 0]); b.extend((v.len() as u32).to_le_bytes()); }
        else { b.extend(vr); b.extend((v.len() as u16).to_le_bytes()); }
        b.extend(v);
    };
    let mut head = vec![];
    put(&mut head, 0x0002_0010, b"UI", if explicit { b"1.2.840.10008.1.2.1" } else { b"1.2.840.10008.1.2" }, true);
    put(&mut b, 0x0002_0000, b"UL", &(head.len() as u32).to_le_bytes(), true);
    b.extend(head);
    let mut e = |t, vr: &[u8; 2], v: &[u8]| put(&mut b, t, vr, v, explicit);
    e(0x0020_000E, b"UI", b"1.2.3");
    e(POSITION, b"DS", format!("-10\\-20\\{}", 5.0 + 0.5 * k as f32).as_bytes());
    e(ORIENTATION, b"DS", b"1\\0\\0\\0\\1\\0");
    e(0x0028_0010, b"US", &4u16.to_le_bytes());
    e(0x0028_0011, b"US", &3u16.to_le_bytes());
    e(0x0028_0030, b"DS", b"0.4\\0.3");
    e(0x0028_0100, b"US", &16u16.to_le_bytes());
    e(0x0028_0103, b"US", &0u16.to_le_bytes());
    e(0x0028_1052, b"DS", b"-1000");
    e(0x0028_1053, b"DS", b"1");
    let px: Vec<u8> = (0..12u16).flat_map(|i| (i + 100 * k as u16).to_le_bytes()).collect();
    e(PIXELS, b"OW", &px);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_series() {
        for explicit in [true, false] {
            let dir = std::env::temp_dir().join(format!("omfs_dicom_{}_{explicit}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let files: Vec<PathBuf> = (0..12).map(|k| { let f = dir.join(format!("{}", 20 - k)); std::fs::write(&f, slice_file(k, explicit)).unwrap(); f }).collect();
            let v = read(&files, &Progress::default()).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            assert_eq!(v.size, [3, 4, 12]);
            assert_eq!((v.data[0], v.data[1], v.data[12 * 3 + 5]), (-1000, -999, -1000 + 305));
            assert!((v.sample(Vec3::new(-10.0 + 0.3, -20.0 + 0.4, 5.0 + 1.0)).unwrap() - (-1000.0 + 204.0)).abs() < 0.01);
        }
    }
}
