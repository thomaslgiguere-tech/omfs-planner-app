//! Files in: whatever is dropped on the window or chosen, in one step that can be undone.
use kernel::{Mesh, Progress};
use plan::case::{Action, Case, Role, Scan};
use plan::json::Json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn ext(p: &Path) -> String { p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
fn stem(p: &Path) -> String { p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() }
fn is_mesh(p: &Path) -> bool { ["stl", "obj", "ply"].contains(&ext(p).as_str()) }
fn hidden(p: &Path) -> bool { p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) }

/// Every file of the folders, in name order.
fn files_of(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>, depth: u32) {
        if hidden(p) || depth > 8 { return; }
        if !p.is_dir() { out.push(p.into()); return; }
        let mut l: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        l.sort();
        for x in l { walk(&x, out, depth + 1); }
    }
    let mut out = vec![];
    for p in paths { walk(p, &mut out, 0); }
    out
}

pub fn mesh(path: &Path) -> Result<Mesh, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    kernel::mesh::read(&path.file_name().unwrap_or_default().to_string_lossy(), &b).map_err(|e| format!("{} : {e}", stem(path)))
}

/// French name and role for the usual names (ours, Segmentator's); else the file's own name.
fn naming(path: &Path) -> (String, Role) {
    let name = stem(path);
    let low = name.to_lowercase().replace([' ', '-', '.'], "_");
    let end = |l: &[&str]| l.iter().any(|w| low == *w || low.ends_with(&format!("_{w}")));
    let role = Role::of_file(&path.file_name().unwrap_or_default().to_string_lossy());
    let known: &[(&[&str], &str, Role)] = &[
        (&["base_crane"], "Base du crâne", Role::Bone), (&["mandible", "mandibule", "lower_skull"], "Mandibule", Role::Bone),
        (&["maxilla", "maxillaire"], "Maxillaire", Role::Bone), (&["upper_skull", "skull", "crane"], "Crâne", Role::Bone),
        (&["upper_teeth", "maxillary_teeth", "dents_haut"], "Dents du haut", Role::Teeth), (&["lower_teeth", "mandibular_teeth", "dents_bas"], "Dents du bas", Role::Teeth),
        (&["mandibular_canal", "canal_mandibulaire"], "Canal mandibulaire", Role::Nerve), (&["skin", "peau"], "Peau", Role::Skin),
        (&["airway", "voies_aeriennes"], "Voies aériennes", Role::Airway), (&["vertebres", "vertebrae"], "Vertèbres", Role::Other),
    ];
    if let Some(k) = known.iter().find(|k| end(k.0)) { return (k.1.into(), k.2); }
    if role == Role::Scan {
        let has = |l: &[&str]| l.iter().any(|w| low.contains(w));
        if has(&["upper", "haut", "maxil"]) { return ("Empreinte du haut".into(), role); }
        if has(&["lower", "bas", "mandib"]) { return ("Empreinte du bas".into(), role); }
    }
    (name, role)
}

/// Put in the case; what would hide the bones starts hidden.
fn put(case: &mut Case, path: &Path, m: Mesh) {
    let (name, role) = naming(path);
    let o = case.add(&name, role, m);
    if name == "Vertèbres" { o.locked = true; }
    if matches!(role, Role::Skin | Role::Airway) || name == "Vertèbres" { o.visible = false; }
    let id = Some(o.id);
    if role == Role::Scan {
        let slot = if name.contains("haut") { &mut case.occlusion.upper } else { &mut case.occlusion.lower };
        if slot.is_none() && name.starts_with("Empreinte du") { *slot = id; }
    }
}

/// Images of a CBCT, one file per slice; and volumes in one file.
fn images(files: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) { files.iter().filter(|f| !is_mesh(f) && !["zip", "omfs", "json", "blend", "blend1", "txt", "csv", "pdf", "png", "jpg"].contains(&ext(f).as_str())).cloned().partition(|f| ext(f) != "nrrd") }
fn is_series(l: &[PathBuf]) -> bool { l.len() >= 10 || l.iter().any(|f| ["dcm", "dicom"].contains(&ext(f).as_str())) }
fn is_segmentation(f: &Path) -> bool { let s = stem(f).to_lowercase(); s.ends_with(".seg") || s.ends_with("_probabilites") }

/// Where the CBCT among these files is, for the programs that read it themselves: a file, or the folder of a series.
pub fn cbct(paths: &[PathBuf]) -> Option<PathBuf> {
    let (series, nrrd) = images(&files_of(paths));
    if !is_series(&series) { return nrrd.into_iter().find(|f| !is_segmentation(f)); }
    let first = series[0].parent()?;
    first.ancestors().find(|a| series.iter().all(|f| f.starts_with(a))).map(Path::to_path_buf)
}

/// The CBCT among these files. Segmentations and probability maps are not images.
fn volume(files: &[PathBuf], p: &Progress) -> Option<Result<kernel::volume::Volume, String>> {
    let (rest, nrrd) = images(files);
    if is_series(&rest) { return Some(crate::dicom::read(&rest, p)); }
    let f = nrrd.iter().find(|f| !is_segmentation(f))?;
    p.say("Lecture du CBCT");
    Some(std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| kernel::volume::read_nrrd(&b)))
}

/// Surfaces, CBCT (DICOM or NRRD) and landmarks found in these files and folders.
pub fn everything(paths: Vec<PathBuf>) -> Action {
    Box::new(move |case: &mut Case, p: &Progress| {
        let files = files_of(&paths);
        let (meshes, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| is_mesh(f));
        let mut said = vec![];
        let mut problems = vec![];
        for (k, f) in meshes.iter().enumerate() {
            p.check()?;
            p.say(format!("Lecture de {}", stem(f)));
            p.set(k as f32 / meshes.len() as f32);
            match mesh(f) { Ok(m) => put(case, f, m), Err(e) => problems.push(e) }
        }
        if !meshes.is_empty() { said.push(format!("{} surface(s)", meshes.len() - problems.len())); }
        match volume(&others, p) {
            Some(Ok(v)) => { said.push(format!("CBCT de {} × {} × {}", v.size[0], v.size[1], v.size[2])); case.scan = Some(Scan(Arc::new(v))); }
            Some(Err(e)) => problems.push(format!("CBCT : {e}")),
            None => {}
        }
        // The same bones as surfaces win: they were already checked.
        if let Some(f) = others.iter().find(|f| ext(f) == "nrrd" && is_segmentation(f)) {
            let bones = meshes.iter().any(|m| matches!(naming(m).1, Role::Bone));
            if bones { problems.push("segmentation laissée de côté, les os sont déjà là en STL (Nouveau cas pour l'ouvrir)".into()); }
            else { p.say("Lecture de la segmentation"); match std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| plan::seg::read(&b)).and_then(|s| plan::seg::open(case, s, p)) { Ok(_) => said.push("segmentation à vérifier".into()), Err(e) => problems.push(e) } }
        }
        // A backup left beside the landmarks, or the notes of another tool, are not landmarks.
        let json: Vec<_> = others.iter().filter(|f| ext(f) == "json" && !stem(f).contains(".avant") && !stem(f).ends_with("_anatomie_ia")).collect();
        for f in json {
            let marks = std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|t| Json::parse(&t)).and_then(|j| plan::landmarks::import(case, &j));
            match marks { Ok(n) => said.push(format!("{n} repères")), Err(e) => problems.push(format!("{} : {e}", stem(f))) }
        }
        p.check()?;
        if said.is_empty() { return Err(if problems.is_empty() { "Rien à importer : ni surface, ni CBCT, ni repères".into() } else { problems.join(" · ") }); }
        let mut text = format!("Importé : {}", said.join(", "));
        if !problems.is_empty() { text += &format!(" · Pas lu : {}", problems.join(" · ")); }
        Ok(text)
    })
}

/// Landmarks found by the AI, and a word if they do not sit on this bone.
pub fn landmarks(path: PathBuf) -> Action {
    Box::new(move |case: &mut Case, p: &Progress| {
        p.say("Lecture des repères");
        let j = Json::parse(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?)?;
        let n = plan::landmarks::import(case, &j)?;
        let mut far: Vec<f64> = case.landmarks.values().filter(|l| l.ai).filter_map(|l| case.objects.iter().filter(|o| matches!(o.role, Role::Bone | Role::Teeth | Role::Segment) && !o.mesh.is_empty()).map(|o| o.nearest(l.at).0.distance(l.at)).min_by(f64::total_cmp)).collect();
        far.sort_by(f64::total_cmp);
        let middle = far.get(far.len() / 2).copied().unwrap_or(0.0);
        Ok(if middle > plan::params::CASE_LANDMARKS_FAR { format!("{n} repères placés, mais à {middle:.0} mm de l'os : fichier d'un autre patient ?") } else { format!("{n} repères placés, en orange : à vérifier") })
    })
}

/// One optical scan put in a given place (upper or lower arch).
pub fn arch(path: PathBuf, upper: bool) -> Action {
    Box::new(move |case: &mut Case, p: &Progress| {
        p.say("Lecture de l'empreinte");
        let m = mesh(&path)?;
        let id = case.add(if upper { "Empreinte du haut" } else { "Empreinte du bas" }, Role::Scan, m).id;
        if upper { case.occlusion.upper = Some(id) } else { case.occlusion.lower = Some(id) }
        Ok("Empreinte importée".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_roles() {
        for (f, n, r) in [("AXIAL - 1_base_crane.stl", "Base du crâne", Role::Bone), ("Mandibular canal.stl", "Canal mandibulaire", Role::Nerve), ("x_voies_aeriennes.stl", "Voies aériennes", Role::Airway),
            ("LowerScanSTL.stl", "Empreinte du bas", Role::Scan), ("Upper scan STL.stl", "Empreinte du haut", Role::Scan), ("Lower Teeth.stl", "Dents du bas", Role::Teeth), ("Plaque.stl", "Plaque", Role::Other)] {
            assert_eq!(naming(Path::new(f)), (n.to_string(), r), "{f}");
        }
    }

    #[test]
    fn a_folder_in_one_step() {
        let d = std::env::temp_dir().join(format!("omfs-import-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let ball = kernel::shapes::sphere(kernel::glam::Vec3::ZERO, 5.0, 8);
        for n in ["Mandible.stl", "sub/upper scan.stl", "x_peau.stl"] { std::fs::write(d.join(n), kernel::mesh::write_stl(&ball)).unwrap(); }
        std::fs::write(d.join("broken.stl"), "nothing").unwrap();
        let mut c = Case::default();
        let said = everything(vec![d.clone()])(&mut c, &Progress::default()).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(said.contains("3 surface(s)") && said.contains("Pas lu"), "{said}");
        assert_eq!(c.occlusion.upper, c.named("Empreinte du haut").map(|o| o.id));
        assert!(!c.named("Peau").unwrap().visible && c.named("Mandibule").unwrap().locked);
    }
}
