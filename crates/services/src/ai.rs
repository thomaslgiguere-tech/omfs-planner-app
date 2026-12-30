//! The segmentation programs (Python, separate): found on this computer, run in the background, one at a time. Their
//! results are written next to the CBCT, under the names the add-on and Segmentator use, so nothing is computed twice.
use plan::json::Json;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

pub const PROBABILITIES: &str = "_probabilites.nrrd";
/// Ours: written beside the log at each run, it uses the environment and the network of the program folder.
const SEGMENTER: &str = include_str!("../../../ia/segmenter.py");
/// In the header of the files it makes.
const MARK: &str = "omfs_segmenter";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Work { Segmentation, /// Threshold in HU; none: found in the image.
    Mandible(Option<f64>) }
impl Work {
    pub fn label(self) -> &'static str { match self { Work::Segmentation => "Segmentation", Work::Mandible(_) => "Mandibule ajustée au CBCT" } }
    fn suffix(self) -> &'static str { match self { Work::Segmentation => PROBABILITIES, Work::Mandible(_) => "" } }
}

/// Where the programs are: chosen by the user, else the usual places.
pub fn folder() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let chosen = crate::system::settings().get("segmentation").text().map(PathBuf::from);
    chosen.into_iter().chain([home.join("Projects/omfs-planner/segmentation")]).find(|f| f.join("segment.py").is_file())
}
fn python(folder: &Path) -> Option<PathBuf> { [".venv/bin/python", ".venv/Scripts/python.exe"].iter().map(|p| folder.join(p)).find(|p| p.is_file()) }

/// Why this cannot run here, or None.
pub fn problem(w: Work) -> Option<String> {
    let Some(f) = folder() else { return Some("Programme de segmentation introuvable".into()) };
    if python(&f).is_none() { return Some("L'environnement de segmentation n'est pas installé".into()); }
    let models = match w { Work::Segmentation => "model/Dataset111_453CT", Work::Mandible(_) => return None };
    (!f.join(models).is_dir()).then(|| format!("{} : modèle non installé", w.label()))
}

/// A result beside this CBCT: named after the file, or after the folder of a series.
pub fn beside(cbct: &Path, suffix: &str) -> PathBuf {
    let name = cbct.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let low = name.to_lowercase();
    if let Some(e) = [".nii.gz", ".nrrd", ".nii", ".mha", ".mhd"].iter().find(|e| low.ends_with(**e)) && !cbct.is_dir() { return cbct.with_file_name(format!("{}{suffix}", &name[..name.len() - e.len()])); }
    let folder = if cbct.is_dir() { cbct } else { cbct.parent().unwrap_or(cbct) };
    folder.with_file_name(format!("{}{suffix}", folder.file_name().unwrap_or_default().to_string_lossy()))
}
/// What an earlier program made of this scan is worth less: `Some(true)` when it was given the slices lying down (saved
/// as sagittal or coronal ones), `Some(false)` when only the teeth gain. None: made by ours.
pub fn outdated(map: &Path) -> Option<bool> {
    use std::io::Read;
    let mut b = vec![];
    std::fs::File::open(map).ok()?.take(4096).read_to_end(&mut b).ok()?;
    let text = String::from_utf8_lossy(&b);
    let head = text.split("\n\n").next().unwrap_or_default();
    if head.contains(MARK) { return None; }
    let dirs = head.lines().find_map(|l| l.strip_prefix("space directions:")).unwrap_or_default();
    let last: Vec<f64> = dirs.rsplit('(').next().unwrap_or_default().trim_end().trim_end_matches(')').split(',').filter_map(|n| n.trim().parse::<f64>().ok()).map(f64::abs).collect();
    Some(last.len() == 3 && (last[2] < last[0] || last[2] < last[1]))
}
/// The same for a result already there: the series may be a few folders down from the one that was chosen.
pub fn found(cbct: &Path, suffix: &str) -> Option<PathBuf> { cbct.ancestors().take(3).map(|c| beside(c, suffix)).find(|p| p.is_file()) }

pub struct Run { pub work: Work, child: Option<Child>, coming: Receiver<Result<Child, String>>, log: PathBuf, pub started: Instant, result: PathBuf, folder: Option<PathBuf>, said: String, pub fraction: Option<f32>, pub left: Option<f64> }
pub enum End { Ready(PathBuf, String), Failed(String) }

/// Made and written away from the window: they weigh a gigabyte. The maps, and the image they are drawn on unless it is
/// a file of its own.
pub type Voxels = Box<dyn FnOnce() -> Result<(Vec<u8>, Option<Vec<u8>>), String> + Send>;

/// `cbct`: none for a mandible whose image comes with its voxels.
pub fn start(w: Work, cbct: Option<&Path>, voxels: Option<Voxels>) -> Result<Run, String> {
    if let Some(e) = problem(w) { return Err(e); }
    let f = folder().unwrap();
    // Files of its own, erased at the end.
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let own = std::env::temp_dir().join(format!("omfs-ia-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
    let log = own.join("journal.txt");
    let image = own.join("cbct.nrrd");
    let cbct = cbct.unwrap_or(&image);
    let result = if let Work::Mandible(_) = w { own.join("mandibule.nrrd") } else { beside(cbct, w.suffix()) };
    let out = result.parent().unwrap_or(Path::new("."));
    let mut c = crate::system::program(python(&f).unwrap());
    let ours = own.join("segmenter.py");
    if w == Work::Segmentation { std::fs::write(&ours, SEGMENTER).map_err(|e| e.to_string())?; }
    c.arg(match w { Work::Segmentation => ours, Work::Mandible(_) => f.join("mandible_hu.py") });
    match w {
        Work::Segmentation => { c.arg("--progres").arg("--sortie").arg(out).arg(cbct); }
        Work::Mandible(hu) => {
            let given = own.join("ia.nrrd");
            c.arg(cbct).arg(&given).arg("--sortie").arg(&result);
            if let Some(h) = hu { c.arg("--seuil").arg(h.to_string()); }
        }
    }
    let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    c.current_dir(&f).env("PYTHONPATH", &f).env("PYTHONDONTWRITEBYTECODE", "1").env("PYTHONUNBUFFERED", "1").stdin(Stdio::null()).stderr(file.try_clone().map_err(|e| e.to_string())?).stdout(file);
    let (tx, coming) = channel();
    let given = own.join("ia.nrrd");
    std::thread::spawn(move || {
        let ready = voxels.map_or(Ok(()), |v| v().and_then(|(maps, gray)| std::fs::write(given, maps).and_then(|_| gray.map_or(Ok(()), |g| std::fs::write(image, g))).map_err(|e| e.to_string())));
        // Stopped meanwhile: nobody listens any more, the program is not left alone.
        if let Err(mut e) = tx.send(ready.and_then(|_| c.spawn().map_err(|e| e.to_string()))) { if let Ok(c) = &mut e.0 { let _ = c.kill(); let _ = c.wait(); } }
    });
    Ok(Run { work: w, child: None, coming, log, started: Instant::now(), result, folder: Some(own), said: String::new(), fraction: None, left: None })
}

impl Run {
    /// Its last line, without the time and the progress bars.
    pub fn said(&self) -> &str { &self.said }
    fn read(&mut self) {
        let Ok(b) = std::fs::read(&self.log) else { return };
        let text = String::from_utf8_lossy(&b[b.len().saturating_sub(20000)..]).replace('\r', "\n");
        for l in text.lines().rev().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some((_, j)) = l.split_once("PROGRES ") {
                if let Ok(j) = Json::parse(j) { (self.fraction, self.left) = (j.get("fraction").num().map(|f| f as f32), j.get("restant_s").num()); break; }
            }
        }
        if let Some(l) = text.lines().rev().map(str::trim).find(|l| l.starts_with('[') && l.contains("] ")) { self.said = l.split_once("] ").unwrap().1.to_string(); }
    }
    /// None while it runs.
    pub fn poll(&mut self) -> Option<End> {
        if self.child.is_none() { match self.coming.try_recv() { Ok(Ok(c)) => self.child = Some(c), Ok(Err(e)) => return Some(End::Failed(e)), Err(TryRecvError::Empty) => return None, Err(_) => return Some(End::Failed("le programme n'a pas démarré".into())) } }
        self.read();
        let status = self.child.as_mut()?.try_wait().ok()??;
        if status.success() && self.result.is_file() { let last = std::fs::read_to_string(&self.log).ok().and_then(|t| t.trim().lines().last().map(str::to_string)).unwrap_or_default(); return Some(End::Ready(self.result.clone(), last)); }
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        Some(End::Failed(text.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.contains("it/s]")).unwrap_or("le programme s'est arrêté").to_string()))
    }
    pub fn stop(&mut self) { if let Some(c) = &mut self.child { let _ = c.kill(); let _ = c.wait(); } }
}
/// Closing the application stops what it started: a half-made result is never left behind (it is written at the end).
impl Drop for Run { fn drop(&mut self) { self.stop(); if let Some(f) = &self.folder { let _ = std::fs::remove_dir_all(f); } } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_maps_are_told_apart() {
        let f = std::env::temp_dir().join(format!("omfs-ai-map-{}.nrrd", std::process::id()));
        for (dirs, mark, is) in [("none (0.3,0,0) (0,0.3,0) (0,0,0.3)", "", Some(false)), ("none (0,0.36,0.07) (0,0.07,-0.36) (-0.6,0,0)", "", Some(true)), ("none (0,0.36,0.07) (0,0.07,-0.36) (-0.6,0,0)", "omfs_segmenter:=2\n", None)] {
            std::fs::write(&f, format!("NRRD0005\ntype: uint8\nspace directions: {dirs}\nencoding: gzip\n{mark}\n\u{1}\u{2}")).unwrap();
            assert_eq!(outdated(&f), is, "{dirs}");
        }
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn names_beside_the_cbct() {
        assert_eq!(beside(Path::new("/x/cas/tete.nii.gz"), PROBABILITIES), Path::new("/x/cas/tete_probabilites.nrrd"));
        assert_eq!(beside(Path::new("/x/cas/serie/1.dcm"), PROBABILITIES), Path::new("/x/cas/serie_probabilites.nrrd"));
        let d = std::env::temp_dir().join(format!("omfs-ai-{}", std::process::id()));
        std::fs::create_dir_all(d.join("CBCT/a/b")).unwrap();
        std::fs::write(d.join("CBCT_probabilites.nrrd"), "x").unwrap();
        assert_eq!(found(&d.join("CBCT/a/b"), PROBABILITIES), Some(d.join("CBCT_probabilites.nrrd")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
