//! The case file (.omfs): an ordinary zip holding the plan as readable text, the surfaces and the radiographs.
//! Written beside the old one, then put in its place: a crash never leaves half a file.
use crate::case::{Case, Handed, SCAN, SHAPES, Scan, Shape};
use crate::json::{Data, Json};
use kernel::glam::{Mat3, Vec3};
use kernel::volume::Volume;
use kernel::{Mesh, Progress};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::Path;

pub const FORMAT: u32 = 1;

// --- Zip, only what is needed

pub fn zip(files: Vec<(String, Vec<u8>)>, p: &Progress) -> Result<Vec<u8>, String> { zipped(files, true, p) }
fn zipped(files: Vec<(String, Vec<u8>)>, smaller: bool, p: &Progress) -> Result<Vec<u8>, String> {
    let n = files.len() as f32;
    let done = std::sync::atomic::AtomicU32::new(0);
    let packed: Vec<(String, u32, usize, Vec<u8>)> = files.into_par_iter().map(|(name, data)| {
        p.check()?;
        let (crc, size) = (crc32fast::hash(&data), data.len());
        let out = if smaller {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            z.write_all(&data).and_then(|_| z.try_finish()).map_err(|e| e.to_string())?;
            z.finish().map_err(|e| e.to_string())?
        } else { data };
        p.set(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f32 / n);
        Ok((name, crc, size, out))
    }).collect::<Result<_, String>>()?;
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, crc, size, data) in &packed {
        if out.len() + data.len() + *size > u32::MAX as usize { return Err("cas trop gros pour un seul fichier (4 Go)".into()); }
        let mut common = vec![20, 0, 0, 8, if smaller { 8 } else { 0 }, 0, 0, 0, 0x21, 0x5A]; // version, UTF-8 names, deflate or as it is, fixed date
        for x in [*crc, data.len() as u32, *size as u32] { common.extend(x.to_le_bytes()); }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(&common);
        index.extend([0; 10]);
        index.extend((out.len() as u32).to_le_bytes());
        index.extend(name.bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.bytes());
        out.extend(data);
    }
    let at = out.len() as u32;
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 { out.extend((packed.len() as u16).to_le_bytes()); }
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    Ok(out)
}

pub fn unzip(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || "fichier abîmé".to_string();
    let u16_ = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize).ok_or_else(bad);
    let u32_ = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize).ok_or_else(bad);
    let end = (0..=b.len().saturating_sub(22).min(66000)).map(|k| b.len().saturating_sub(22) - k).find(|o| b[*o..].starts_with(b"PK\x05\x06")).ok_or("ce n'est pas un cas OMFS Planner")?;
    let (count, mut at) = (u16_(end + 10)?, u32_(end + 16)?);
    let mut list = vec![];
    for _ in 0..count {
        if b.get(at..at + 4) != Some(b"PK\x01\x02") { return Err(bad()); }
        let (method, crc, packed, size, n, x, c, head) = (u16_(at + 10)?, u32_(at + 16)?, u32_(at + 20)?, u32_(at + 24)?, u16_(at + 28)?, u16_(at + 30)?, u16_(at + 32)?, u32_(at + 42)?);
        let name = String::from_utf8_lossy(b.get(at + 46..at + 46 + n).ok_or_else(bad)?).to_string();
        let from = head + 30 + u16_(head + 26)? + u16_(head + 28)?;
        list.push((name, method, crc as u32, size, b.get(from..from + packed).ok_or_else(bad)?));
        at += 46 + n + x + c;
    }
    list.into_par_iter().map(|(name, method, crc, size, data)| {
        let mut out = Vec::new();
        match method {
            0 => out.extend(data),
            8 => { flate2::read::DeflateDecoder::new(data).take(size as u64 + 1).read_to_end(&mut out).map_err(|_| bad())?; }
            _ => return Err(bad()),
        }
        if out.len() != size || crc32fast::hash(&out) != crc { return Err(format!("{name} : contenu abîmé")); }
        Ok((name, out))
    }).collect()
}

// --- Surfaces and radiographs

fn put<T: Copy>(out: &mut Vec<u8>, l: &[T], f: impl Fn(T) -> [u8; 4]) { out.reserve(4 * l.len()); for x in l { out.extend(f(*x)); } }

fn pack_mesh(m: &Mesh) -> Vec<u8> {
    let mut out = vec![];
    put(&mut out, &[m.verts.len() as u32, m.tris.len() as u32], u32::to_le_bytes);
    for v in &m.verts { put(&mut out, &v.to_array(), f32::to_le_bytes); }
    for t in &m.tris { put(&mut out, t, u32::to_le_bytes); }
    out
}
fn words(b: &[u8]) -> impl Iterator<Item = [u8; 4]> + '_ { b.chunks_exact(4).map(|c| c.try_into().unwrap()) }
fn unpack_mesh(b: &[u8]) -> Option<Mesh> {
    let h: Vec<usize> = words(b.get(..8)?).map(|w| u32::from_le_bytes(w) as usize).collect();
    if b.len() != 8 + 12 * (h[0] + h[1]) { return None; }
    let f: Vec<f32> = words(&b[8..8 + 12 * h[0]]).map(f32::from_le_bytes).collect();
    let t: Vec<u32> = words(&b[8 + 12 * h[0]..]).map(u32::from_le_bytes).collect();
    if t.iter().any(|i| *i as usize >= h[0]) { return None; }
    Some(Mesh::new(f.chunks_exact(3).map(Vec3::from_slice).collect(), t.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect()))
}
fn pack_scan(v: &Volume) -> Vec<u8> {
    let mut out = vec![];
    put(&mut out, &v.size, |x| (x as u32).to_le_bytes());
    put(&mut out, &v.dirs.to_cols_array(), f32::to_le_bytes);
    put(&mut out, &v.origin.to_array(), f32::to_le_bytes);
    out.extend(v.data.iter().flat_map(|x| x.to_le_bytes()));
    out
}
fn unpack_scan(b: &[u8]) -> Option<Volume> {
    let size: Vec<usize> = words(b.get(..12)?).map(|w| u32::from_le_bytes(w) as usize).collect();
    let f: Vec<f32> = words(b.get(12..60)?).map(f32::from_le_bytes).collect();
    if b.len() != 60 + 2 * size.iter().product::<usize>() { return None; }
    let data = b[60..].par_chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect();
    Some(Volume::new(data, [size[0], size[1], size[2]], Mat3::from_cols_slice(&f[..9]), Vec3::from_slice(&f[9..])))
}

// --- The case

pub fn to_bytes(case: &Case, p: &Progress) -> Result<Vec<u8>, String> { bytes(case, &[], &[], true, p) }

type Step = (String, Case);
/// `undo` and `redo`: only for `hand_over`. A surface is written once, however many steps share it.
fn bytes(case: &Case, undo: &[Step], redo: &[Step], smaller: bool, p: &Progress) -> Result<Vec<u8>, String> {
    p.say("Préparation du fichier");
    let plan = Json::obj([("format", Json::Num(FORMAT as f64)), ("application", Json::str(concat!("OMFS Planner ", env!("CARGO_PKG_VERSION")))), ("unites", Json::str("mm, degrés, axes LPS")), ("cas", case.save())]);
    let mut files = vec![("plan.json".to_string(), plan.pretty().into_bytes())];
    if !smaller {
        let steps = |l: &[Step]| Json::Arr(l.iter().map(|(t, c)| Json::Arr(vec![t.save(), c.save()])).collect());
        files.push(("historique.json".into(), Json::obj([("avant", steps(undo)), ("apres", steps(redo))]).write().into_bytes()));
    }
    let mut done = std::collections::BTreeSet::new();
    for case in std::iter::once(case).chain(undo.iter().chain(redo).map(|s| &s.1)) {
        for o in &case.objects { if done.insert(o.mesh.0.uid) { files.push((format!("surfaces/{}.bin", o.mesh.0.uid), pack_mesh(&o.mesh))); } }
        let parts = case.objects.iter().filter_map(|o| o.part.as_ref()).flat_map(|p| std::iter::once(&p.base).chain(p.steps.iter().map(|s| &s.mesh)));
        for m in case.occlusion.shapes().into_iter().chain(parts).chain(case.splint.shapes()).chain(case.guide.shapes()).chain(case.fused.iter().map(|f| &f.original)).chain(case.fit.iter().flat_map(|f| f.shapes())) { if done.insert(m.0.uid) { files.push((format!("surfaces/{}.bin", m.0.uid), pack_mesh(m))); } }
    }
    if let Some(s) = &case.scan { files.push(("radiographies.bin".into(), pack_scan(s))); }
    p.say("Écriture");
    zipped(files, smaller, p)
}

pub fn from_bytes(b: &[u8]) -> Result<Case, String> { read(b).map(|h| h.case) }
fn read(b: &[u8]) -> Result<Handed, String> {
    let files = unzip(b)?;
    let plan = files.iter().find(|f| f.0 == "plan.json").ok_or("ce n'est pas un cas OMFS Planner")?;
    let j = Json::parse(std::str::from_utf8(&plan.1).map_err(|_| "plan illisible")?)?;
    let v = u32::load(j.get("format")).map_err(|_| "ce n'est pas un cas OMFS Planner")?;
    if v > FORMAT { return Err("Ce cas a été enregistré par une version plus récente de l'application".into()); }
    let shapes = files.par_iter().filter_map(|(n, b)| Some((n.strip_prefix("surfaces/")?.strip_suffix(".bin")?.parse::<u64>().ok()?, b)))
        .map(|(k, b)| Ok((k, Shape::from(unpack_mesh(b).ok_or("surface abîmée")?)))).collect::<Result<_, String>>()?;
    let scan = files.iter().find(|f| f.0 == "radiographies.bin").map(|f| unpack_scan(&f.1).ok_or("radiographies abîmées")).transpose()?.map(|v| Scan(v.into()));
    SHAPES.set(shapes);
    SCAN.set(scan);
    let whole = || {
        let past = files.iter().find(|f| f.0 == "historique.json").map(|f| Json::parse(std::str::from_utf8(&f.1).map_err(|_| "historique illisible")?)).transpose()?.unwrap_or_default();
        Ok(Handed { case: Data::load(j.get("cas"))?, undo: Data::load(past.get("avant"))?, redo: Data::load(past.get("apres"))? })
    };
    let out = whole();
    SHAPES.take();
    SCAN.take();
    out
}

/// The case and its last steps, for another copy of the application to go on with: made to be read back fast.
/// An ordinary case file otherwise, only bigger.
pub fn hand_over(h: &Handed, path: &Path, p: &Progress) -> Result<(), String> {
    // One CBCT per file: the steps from before it was imported stay behind.
    let near = |l: &[Step]| { let n = l.iter().rev().take(crate::params::STEPS_HANDED_OVER).take_while(|s| s.1.scan == h.case.scan && s.1.seg.is_none()).count(); l[l.len() - n..].to_vec() };
    let (undo, redo) = (near(&h.undo), near(&h.redo));
    let all = bytes(&h.case, &undo, &redo, false, p).or_else(|e| { p.check()?; if undo.is_empty() && redo.is_empty() { Err(e) } else { bytes(&h.case, &[], &[], false, p) } })?;
    put_in_place(&all, path)
}
pub fn take_over(path: &Path) -> Result<Handed, String> { read(&std::fs::read(path).map_err(|e| e.to_string())?) }

pub fn save(case: &Case, path: &Path, p: &Progress) -> Result<(), String> { put_in_place(&to_bytes(case, p)?, path) }
fn put_in_place(bytes: &[u8], path: &Path) -> Result<(), String> {
    let beside = path.with_extension("omfs-en-cours");
    let mut f = std::fs::File::create(&beside).map_err(|e| e.to_string())?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&beside, path).map_err(|e| e.to_string())
}
pub fn open(path: &Path) -> Result<Case, String> { from_bytes(&std::fs::read(path).map_err(|e| e.to_string())?) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ortho::tests::{cut_both, ortho_case};

    #[test]
    fn everything_comes_back() {
        let mut c = ortho_case();
        cut_both(&mut c);
        c.scan = Some(Scan(kernel::volume::synthetic(Vec3::ZERO, 20, 0.5).into()));
        c.objects[0].zones = crate::case::Zones(std::sync::Arc::new(vec![0.0, 0.0, 1.0, 0.25]));
        let b = to_bytes(&c, &Default::default()).unwrap();
        let r = from_bytes(&b).unwrap();
        assert_eq!(r.objects.len(), c.objects.len());
        for (a, b) in c.objects.iter().zip(&r.objects) {
            assert!(a.mesh.verts == b.mesh.verts && a.mesh.tris == b.mesh.tris && a.movement == b.movement && a.pose == b.pose && a.zones == b.zones);
        }
        assert!(r.landmarks == c.landmarks && r.ortho == c.ortho && r.frame == c.frame);
        assert!(r.scan.unwrap().data == c.scan.as_ref().unwrap().data);
        let mut broken = b.clone();
        let k = broken.len() / 2;
        broken[k] ^= 0xFF;
        assert!(from_bytes(&broken).is_err() && from_bytes(&b[..k]).is_err() && from_bytes(b"").is_err());
    }

    #[test]
    fn the_history_goes_along_and_still_shares_its_surfaces() {
        use crate::case::{Editor, Role};
        let mut e = Editor::default();
        let ball = |r| kernel::shapes::bumpy_ball(Vec3::splat(r), 4);
        e.edit("Avant le CBCT", |c| Ok(c.add("Os", Role::Bone, ball(0.0)).id)).unwrap();
        e.edit("CBCT", |c| { c.scan = Some(Scan(kernel::volume::synthetic(Vec3::ZERO, 20, 0.5).into())); Ok(()) }).unwrap();
        e.edit("Guide", |c| Ok(c.add("Guide", Role::Guide, ball(9.0)).id)).unwrap();
        e.edit("Couleur", |c| { c.objects[1].color[0] = 0.25; Ok(()) }).unwrap();
        e.edit("De trop", |c| { c.objects.clear(); Ok(()) }).unwrap();
        e.undo();
        let f = std::env::temp_dir().join(format!("omfs-relais-{}.omfs", std::process::id()));
        hand_over(&e.handed(), &f, &Default::default()).unwrap();
        let mut r = Editor::resumed(take_over(&f).unwrap());
        assert_eq!(open(&f).unwrap().objects.len(), 2, "an ordinary case file too");
        std::fs::remove_file(&f).unwrap();
        assert_eq!(r.case.objects[1].color[0], 0.25);
        assert_eq!(r.redo().as_deref(), Some("De trop"));
        r.undo();
        let shown = r.case.objects[1].mesh.uid;
        assert_eq!(r.undo().as_deref(), Some("Couleur"));
        assert_eq!((r.case.objects[1].mesh.uid, r.case.scan.is_some()), (shown, true));
        assert_eq!(r.undo().as_deref(), Some("Guide"));
        assert_eq!(r.case.objects.len(), 1);
        assert!(r.undo().is_none(), "from before the CBCT: left behind");
    }

    #[test]
    fn newer_file_refused_and_readable_by_unzip() {
        let f = zip(vec![("plan.json".into(), br#"{"format": 99}"#.to_vec())], &Default::default()).unwrap();
        assert!(from_bytes(&f).unwrap_err().contains("plus récente"));
        let dir = std::env::temp_dir().join("omfs-zip-test.zip");
        std::fs::write(&dir, &f).unwrap();
        if let Ok(o) = std::process::Command::new("unzip").arg("-t").arg(&dir).output() { assert!(o.status.success()); }
        std::fs::remove_file(dir).unwrap();
    }
}
