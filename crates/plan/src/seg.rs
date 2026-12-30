//! A segmentation being checked: its surfaces are ordinary objects of the plan, made again when a threshold changes or
//! when a badly labelled piece is given to its real owner. The voxels stay in memory only, never in the case's file.
use crate::case::{Case, Id, Role, Scan, Shape};
use crate::json::{Data, Json};
use crate::params::*;
use crate::{record, teeth};
use kernel::glam::{DMat3, DVec3};
use kernel::iso::{self, Map};
use kernel::volume::open_nrrd;
use kernel::{Mesh, Progress};
use rayon::prelude::*;
use std::sync::Arc;

/// (name, role, colour while it is being checked: a wrong label must show, pieces expected)
pub const STRUCTURES: [(&str, Role, [f32; 4], Option<usize>); 5] = [
    ("Maxillaire", Role::Bone, [0.89, 0.87, 0.56, 1.0], Some(1)),
    ("Mandibule", Role::Bone, [0.83, 0.63, 0.90, 1.0], Some(1)),
    ("Dents du haut", Role::Teeth, [0.86, 0.58, 0.40, 1.0], None),
    ("Dents du bas", Role::Teeth, [0.55, 0.75, 0.95, 1.0], None),
    ("Canal mandibulaire", Role::Nerve, [0.85, 0.40, 0.31, 1.0], Some(2)),
];
pub const MAXILLA: usize = 0;
pub const MANDIBLE: usize = 1;
pub const UPPER_TEETH: usize = 2;
const GRAY: &str = "Seuil HU";
const MADE_BY: &str = "Segmentation";

record! {
    pub struct Piece {
        pub object: Id = 0,
        /// %, or HU for the gray values.
        pub level: f64 = VOL_THRESHOLD,
        pub least: f64 = VOL_MIN_PIECE,
        pub pockets: bool = true,
        pub smooth: f64 = 0.0,
        /// mm³ of each piece shown, largest first.
        pub volumes: Vec<f64> = vec![],
        /// The settings it was made for.
        pub made: Option<[f64; 4]> = None,
    }
}
impl Piece { fn asked(&self) -> [f64; 4] { [self.level, self.least, self.pockets as u8 as f64, self.smooth] } }

#[derive(Clone)]
enum Voxels { Maps { maps: Vec<Arc<Map>>, whole: [usize; 3], dirs: DMat3, origin: DVec3, labels: bool }, Gray(Scan) }

#[derive(Clone)]
pub struct Seg { voxels: Voxels, pub pieces: Vec<Piece>, /// HU used for the mandible drawn again from the CBCT, and what was said.
    pub mandible: Option<(f64, String)>,
    /// The AI's maxilla and mandible, while nothing else was corrected since.
    ai: Option<[Arc<Map>; 2]> }
impl PartialEq for Seg {
    fn eq(&self, o: &Self) -> bool {
        self.pieces == o.pieces && self.mandible == o.mandible && self.same_voxels(o)
    }
}
impl std::fmt::Debug for Seg { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Seg({:?})", self.pieces) } }
impl Data for Seg { fn save(&self) -> Json { Json::Null } fn load(_: &Json) -> Result<Self, String> { Err("segmentation".into()) } }

impl Seg {
    pub fn gray(&self) -> bool { matches!(self.voxels, Voxels::Gray(_)) }
    pub fn probabilities(&self) -> bool { matches!(self.voxels, Voxels::Maps { labels: false, .. }) }
    pub fn can_go_back(&self) -> bool { self.ai.is_some() }
    pub fn same_voxels(&self, o: &Self) -> bool { match (&self.voxels, &o.voxels) { (Voxels::Maps { maps: a, .. }, Voxels::Maps { maps: b, .. }) => a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b)), (Voxels::Gray(a), Voxels::Gray(b)) => a == b, _ => false } }
    pub fn name(&self, k: usize) -> &'static str { if self.gray() { GRAY } else { STRUCTURES[k].0 } }
    pub fn index(&self, object: Id) -> Option<usize> { self.pieces.iter().position(|p| p.object == object) }
    /// More pieces than such a bone has.
    pub fn doubtful(&self, k: usize) -> bool { !self.gray() && STRUCTURES[k].3.is_some_and(|n| self.pieces[k].volumes.len() > n) }

    /// Structures drawn on a grid, in the order of `STRUCTURES`.
    pub(crate) fn of_maps(maps: Vec<Map>, whole: [usize; 3], dirs: DMat3, origin: DVec3) -> Seg { Seg { voxels: Voxels::Maps { maps: maps.into_iter().map(Arc::new).collect(), whole, dirs, origin, labels: false }, pieces: vec![], mandible: None, ai: None } }
    pub(crate) fn map(&self, k: usize) -> Option<(&Map, [usize; 3], DMat3, DVec3)> { match &self.voxels { Voxels::Maps { maps, whole, dirs, origin, .. } => Some((&maps[k], *whole, *dirs, *origin)), _ => None } }

    /// One structure as it is drawn with its own settings, and the volume of its pieces (cm³).
    pub fn drawn(&self, k: usize) -> (Mesh, Vec<f64>) { self.surface(k, &self.pieces[k]) }
    pub(crate) fn surface(&self, k: usize, p: &Piece) -> (Mesh, Vec<f64>) {
        let raw = match &self.voxels {
            Voxels::Maps { maps, dirs, origin, .. } => return Self::skin(&maps[k], *dirs, *origin, p),
            Voxels::Gray(s) => iso::surface(s.size, |i, j, k| s.data[i + s.size[0] * (j + s.size[1] * k)] as f32, p.level as f32, s.dirs.as_dmat3(), s.origin.as_dvec3()),
        };
        Self::finished(raw, p)
    }
    /// A map as it is drawn with the settings of a structure.
    pub(crate) fn skin(map: &Map, dirs: DMat3, origin: DVec3, p: &Piece) -> (Mesh, Vec<f64>) { Self::finished(map.surface((p.level * 2.55) as f32, dirs, origin), p) }
    fn finished(raw: Mesh, p: &Piece) -> (Mesh, Vec<f64>) {
        let (m, volumes) = iso::cleaned(&raw, p.least, p.pockets);
        (if p.smooth >= 1.0 { kernel::topology::smooth(&m, VOL_SMOOTH_FACTOR as f32 / 2.0, p.smooth as usize, |_| 1.0) } else { m }, volumes)
    }
}

/// A file of probabilities (one map per structure) or of labels (1 to 5).
pub fn read(raw: &[u8]) -> Result<Seg, String> {
    let f = open_nrrd(raw)?;
    if f.kind != "uint8" { return Err("Ce fichier n'est pas une segmentation : il contient une image en niveaux de gris".into()); }
    if let Some(n) = f.maps && n != 5 { return Err(format!("{n} structures dans le fichier : attendu 5")); }
    let labels = f.maps.is_none();
    if labels && let Some(m) = f.body.par_iter().max().filter(|m| !(1..=5).contains(*m)) { return Err(format!("Étiquette {m} inconnue : attendu 1 à 5")); }
    let maps = (0..5).map(|k| Arc::new(if labels { Map::of(f.size, |c| if f.body[c] == k as u8 + 1 { 255 } else { 0 }) } else { Map::of(f.size, |c| f.body[5 * c + k]) })).collect();
    let pieces = STRUCTURES.iter().zip(VOL_THRESHOLDS).map(|(s, level)| Piece {
        level,
        // The canal is thin: every piece of it counts.
        least: if s.1 == Role::Nerve { 0.0 } else { VOL_MIN_PIECE },
        smooth: if s.1 == Role::Bone { VOL_SMOOTH_BONE as f64 } else if s.1 == Role::Teeth { VOL_SMOOTH_TEETH as f64 } else if labels { VOL_SMOOTH_LABELS as f64 } else { 0.0 }, ..Default::default()
    }).collect();
    Ok(Seg { voxels: Voxels::Maps { maps, whole: f.size, dirs: f.dirs.as_dmat3(), origin: f.origin.as_dvec3(), labels }, pieces, mandible: None, ai: None })
}

/// The CBCT's own gray values: one solid, no labels.
pub fn from_gray(case: &Case) -> Result<Seg, String> {
    let s = case.scan.clone().ok_or("Importez d'abord le CBCT")?;
    let top = *s.data.par_iter().max().unwrap_or(&0) as f64;
    // An uncalibrated CBCT still opens on a dense solid.
    let level = if top > VOL_HU_THRESHOLD { VOL_HU_THRESHOLD } else { let mut v: Vec<i16> = s.data.iter().step_by((s.data.len() / 1_000_000).max(1)).copied().collect(); v.sort_unstable(); v[v.len() * 95 / 100] as f64 };
    Ok(Seg { voxels: Voxels::Gray(s), pieces: vec![Piece { level, smooth: VOL_HU_SMOOTH as f64, ..Default::default() }], mandible: None, ai: None })
}

/// Its surfaces become objects of the plan (those of an earlier segmentation are replaced).
pub fn open(case: &mut Case, mut seg: Seg, p: &Progress) -> Result<String, String> {
    p.say("Surfaces");
    let n = seg.pieces.len();
    for k in 0..n {
        p.check()?;
        p.set(k as f32 / n as f32);
        let (m, volumes) = seg.surface(k, &seg.pieces[k]);
        let (name, role, color) = if seg.gray() { (GRAY, Role::Bone, STRUCTURES[0].2) } else { let s = STRUCTURES[k]; (s.0, s.1, s.2) };
        let by = format!("{MADE_BY} : {name}");
        if m.is_empty() { if let Some(id) = case.made_by(&by).map(|o| o.id) { case.remove(id); } }
        let o = case.put(&by, name, role, Shape::from(m));
        (o.color, o.locked) = (color, true);
        let id = o.id;
        teeth::clear(case, id);
        let s = &mut seg.pieces[k];
        (s.object, s.volumes, s.made) = (id, volumes, Some(s.asked()));
    }
    let said = format!("Segmentation ouverte : {} structures", seg.pieces.iter().filter(|p| !p.volumes.is_empty()).count());
    case.seg = Some(seg);
    Ok(said)
}

/// The structures whose settings changed since their surface was made.
pub fn stale(case: &Case) -> Vec<usize> { case.seg.iter().flat_map(|s| s.pieces.iter().enumerate()).filter(|(_, p)| p.made != Some(p.asked())).map(|x| x.0).collect() }

pub fn rebuild(case: &mut Case, which: &[usize]) -> Result<(), String> {
    let mut seg = case.seg.take().ok_or("Ouvrez d'abord une segmentation")?;
    for k in which {
        let (m, volumes) = seg.surface(*k, &seg.pieces[*k]);
        let s = &mut seg.pieces[*k];
        (s.volumes, s.made) = (volumes, Some(s.asked()));
        let id = s.object;
        if let Some(o) = case.get_mut(id) { (o.mesh, o.zones) = (m.into(), Default::default()); }
        // Its teeth, when it was shared, follow.
        if teeth::of(case, id).next().is_some() && teeth::split_in(case, &seg, id, &Progress::default()).is_err() { teeth::join(case, id)?; }
    }
    case.seg = Some(seg);
    Ok(())
}

/// The piece under a click goes to another structure (None: it disappears).
pub fn give(case: &mut Case, object: Id, at: DVec3, to: Option<usize>) -> Result<String, String> {
    let arch = teeth::arch(case, object);
    let seg = case.seg.as_mut().ok_or("Ouvrez d'abord une segmentation")?;
    let k = seg.index(arch).ok_or("Cliquez une structure de la segmentation")?;
    if to == Some(k) { return Err(format!("Ce morceau est déjà « {} »", seg.name(k))); }
    let level = (seg.pieces[k].made.map_or(seg.pieces[k].level, |m| m[0]) * 2.55) as f32;
    let Voxels::Maps { maps, dirs, origin, .. } = &mut seg.voxels else { return Err("Un seul solide ici : rien à réattribuer".into()) };
    let ijk = dirs.inverse() * (at - *origin);
    let (from, other, count) = maps[k].give(to.map_or(&Map::empty(), |t| &maps[t]), ijk, VOL_PICK_RADIUS, level).ok_or("Rien sous le clic")?;
    let volume = count as f64 * dirs.determinant().abs() / 1000.0;
    maps[k] = Arc::new(from);
    seg.ai = None;
    if let Some(t) = to { maps[t] = Arc::new(other); }
    let changed: Vec<usize> = [Some(k), to].into_iter().flatten().collect();
    rebuild(case, &changed)?;
    Ok(match to { Some(t) => format!("Morceau de {volume:.2} cm³ donné à « {} »", STRUCTURES[t].0), None => format!("Morceau de {volume:.2} cm³ supprimé") })
}

/// The maps as a file, for the program that draws the mandible again from the CBCT.
pub fn write(seg: &Seg) -> Result<Vec<u8>, String> {
    let Voxels::Maps { maps, whole, dirs, origin, labels: false } = &seg.voxels else { return Err("Il faut le fichier de probabilités, pas les étiquettes".into()) };
    let mut out = kernel::volume::nrrd_head(Some(5), *whole, *dirs, *origin);
    // Computed again with another threshold, it starts from the AI's mandible.
    let maps: Vec<&Map> = maps.iter().enumerate().map(|(k, m)| match &seg.ai { Some(a) if k < 2 => &*a[k], _ => &**m }).collect();
    let maps = &maps;
    out.par_extend((0..whole[2]).into_par_iter().flat_map_iter(|k| (0..whole[1]).flat_map(move |j| (0..whole[0]).flat_map(move |i| maps.iter().map(move |m| m.get([i, j, k]))))));
    Ok(out)
}
/// The mandible (and what it took back from the maxilla) come from another file; the rest does not change.
pub fn take_mandible(case: &mut Case, other: &Seg, hu: f64, said: String) -> Result<String, String> {
    let seg = case.seg.as_mut().ok_or("La segmentation a été fermée")?;
    let (Voxels::Maps { maps, whole, .. }, Voxels::Maps { maps: new, whole: size, .. }) = (&mut seg.voxels, &other.voxels) else { return Err("segmentation inattendue".into()) };
    if whole != size { return Err("La mandibule calculée n'a pas la même grille".into()); }
    if seg.ai.is_none() { seg.ai = Some([maps[MAXILLA].clone(), maps[MANDIBLE].clone()]); }
    for k in [MAXILLA, MANDIBLE] { maps[k] = new[k].clone(); }
    seg.mandible = Some((hu, said.clone()));
    rebuild(case, &[MAXILLA, MANDIBLE])?;
    Ok(said)
}

pub fn back_to_ai(case: &mut Case) -> Result<(), String> {
    let seg = case.seg.as_mut().ok_or("La segmentation a été fermée")?;
    if let (Some(a), Voxels::Maps { maps, .. }) = (seg.ai.take(), &mut seg.voxels) { let [x, y] = a; (maps[MAXILLA], maps[MANDIBLE]) = (x, y); }
    seg.mandible = None;
    rebuild(case, &[MAXILLA, MANDIBLE])
}

/// Checked: the surfaces stay, the voxels leave the memory. A structure hidden here is left out, as in the add-on.
pub fn finish(case: &mut Case) -> Result<String, String> {
    let seg = case.seg.take().ok_or("Ouvrez d'abord une segmentation")?;
    let mut kept = vec![];
    for p in &seg.pieces {
        // An arch shared tooth by tooth is hidden, and stays.
        let seen = teeth::seen(case, p.object);
        if !seen { teeth::clear(case, p.object); }
        match case.get_mut(p.object) {
            Some(o) if seen && !o.mesh.is_empty() => { o.color = o.role.color(); kept.push(o.name.clone()); }
            Some(_) => case.remove(p.object),
            None => {}
        }
    }
    if kept.is_empty() { return Err("Aucune structure visible à garder".into()); }
    Ok(format!("Gardé : {}", kept.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two bones, and a bit of the mandible labelled maxilla.
    fn file(labels: bool) -> Vec<u8> {
        let n = 40usize;
        let ball = |c: [f64; 3], r: f64, p: [usize; 3]| ((r - DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64).distance(DVec3::from(c))) * 80.0 + 127.5).clamp(0.0, 255.0) as u8;
        let mut body = vec![];
        for c in 0..n * n * n {
            let p = [c % n, c / n % n, c / n / n];
            let (up, low, stray) = (ball([20.0, 20.0, 30.0], 7.0, p), ball([20.0, 20.0, 8.0], 6.0, p), ball([34.0, 20.0, 8.0], 4.0, p));
            if labels { body.push(if up.max(stray) > 127 { 1 } else if low > 127 { 2 } else { 0 }) } else { body.extend([up.max(stray), low, 0, 0, 0]); }
        }
        let mut f = format!("NRRD0004\ntype: uint8\ndimension: {}\nspace: left-posterior-superior\nsizes: {}40 40 40\nspace directions: {}(0.5,0,0) (0,0.5,0) (0,0,0.5)\nencoding: raw\nspace origin: (1,2,3)\n\n", if labels { 3 } else { 4 }, if labels { "" } else { "5 " }, if labels { "" } else { "none " }).into_bytes();
        f.extend(body);
        f
    }

    #[test]
    fn a_piece_goes_to_its_owner() {
        for labels in [false, true] {
            let mut c = Case::default();
            let mut s = read(&file(labels)).unwrap();
            // The surgeon's own defaults (2026-12-29); this test counts pieces at half.
            assert_eq!(s.pieces.iter().map(|p| p.level).collect::<Vec<_>>(), [20.0, 43.0, 40.0, 40.0, 50.0]);
            assert_eq!(s.pieces.iter().map(|p| p.smooth).collect::<Vec<_>>(), [17.0, 17.0, 10.0, 10.0, if labels { 8.0 } else { 0.0 }]);
            for p in &mut s.pieces { p.level = 50.0; }
            open(&mut c, s, &Progress::default()).unwrap();
            let seg = c.seg.as_ref().unwrap();
            let (up, low) = (seg.pieces[0].object, seg.pieces[1].object);
            // The stray piece (33 mm³) is under the 60 mm³ of a crumb.
            assert_eq!((seg.pieces[0].volumes.len(), seg.pieces[1].volumes.len()), (1, 1));
            assert!((c.get(up).unwrap().center() - DVec3::new(11.0, 12.0, 18.0)).length() < 0.1);
            c.seg.as_mut().unwrap().pieces[0].least = 5.0;
            assert_eq!(stale(&c), [0]);
            rebuild(&mut c, &[0]).unwrap();
            assert!(stale(&c).is_empty() && c.seg.as_ref().unwrap().doubtful(0));
            let at = DVec3::new(18.0 + 2.0, 12.0, 7.0);
            assert!(give(&mut c, up, at, Some(0)).unwrap_err().contains("déjà"));
            let said = give(&mut c, up, at, Some(1)).unwrap();
            assert!(said.contains("0.03 cm³ donné à « Mandibule »"), "{said}");
            assert_eq!(c.seg.as_ref().unwrap().pieces[0].volumes.len(), 1);
            c.seg.as_mut().unwrap().pieces[1].least = 5.0;
            rebuild(&mut c, &[1]).unwrap();
            assert_eq!(c.seg.as_ref().unwrap().pieces[1].volumes.len(), 2);
            c.get_mut(up).unwrap().visible = false;
            assert_eq!(finish(&mut c).unwrap(), "Gardé : Mandibule");
            assert!(c.seg.is_none() && c.get(up).is_none() && c.get(low).unwrap().locked);
        }
    }

    #[test]
    fn written_and_read_back() {
        let s = read(&file(false)).unwrap();
        let r = read(&write(&s).unwrap()).unwrap();
        let (Voxels::Maps { maps: a, .. }, Voxels::Maps { maps: b, dirs, .. }) = (&s.voxels, &r.voxels) else { panic!() };
        assert!(a.iter().zip(b).all(|(a, b)| a.data == b.data && a.low == b.low) && dirs.x_axis.x == 0.5);
        assert!(read(b"NRRD0004\ntype: int16\nsizes: 1 1 1\nspace directions: (1,0,0) (0,1,0) (0,0,1)\n\nab").is_err());
    }
}
