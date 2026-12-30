//! From the plate to the printer's file. Two free programs do the hard work: PrusaSlicer makes the supports and the
//! layers, UVtools writes the Elegoo .goo and looks for what floats.
//!   shown:    coarse pixels, with and without supports -> the supports alone, as a light surface (about 2 s)
//!   exported: the printer's own pixels -> .goo -> its settings and its unsupported islands checked
use crate::zip::{self, Zip};
use kernel::glam::{DMat3, DVec2, DVec3, Vec3};
use kernel::{Mesh, iso};
use plan::json::Json;
use plan::params::*;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

// --- Profiles: data, never constants in the code

#[derive(Clone, PartialEq, Debug)]
pub struct Profile { pub key: String, pub data: Json, pub own: bool }
impl Profile {
    pub fn name(&self) -> &str { self.data.get("name").text().unwrap_or(&self.key) }
    pub fn favourite(&self) -> bool { *self.data.get("favourite") == Json::Bool(true) }
    /// A number of the profile, or of its Elegoo part (0: absent).
    pub fn get(&self, k: &str) -> f64 { self.data.get(k).num().or(self.data.get("elegoo").get(k).num()).unwrap_or(0.0) }
    fn elegoo(&self) -> &[(String, Json)] { if let Json::Obj(l) = self.data.get("elegoo") { l } else { &[] } }
    /// Plate and height, mm.
    pub fn size(&self) -> DVec3 { DVec3::new(self.get("width"), self.get("height"), self.get("z")) }
    pub fn pixel(&self) -> f64 { self.get("width") / self.get("pixels_x").max(1.0) }
    pub fn set(&mut self, k: &str, v: f64) {
        let Json::Obj(l) = &mut self.data else { return };
        if let Some(x) = l.iter_mut().find(|x| x.0 == k) { x.1 = Json::Num(v); return; }
        let Some((_, Json::Obj(e))) = l.iter_mut().find(|x| x.0 == "elegoo") else { return };
        // The first layers are lifted like the others.
        let twin = format!("Bottom{k}");
        for x in e.iter_mut().filter(|x| x.0 == k || x.0 == twin && (k.starts_with("Lift") || k.starts_with("Retract"))) { x.1 = Json::Num(v); }
        if !e.iter().any(|x| x.0 == k) { e.push((k.into(), Json::Num(v))); }
    }
    pub fn note(&mut self, k: &str, v: Json) { if let Json::Obj(l) = &mut self.data { l.retain(|x| x.0 != k); l.push((k.into(), v)); } }
}
const SHIPPED: [(&str, &str, &str); 3] = [
    ("imprimantes", "elegoo_mars_4_ultra", include_str!("../profils/elegoo_mars_4_ultra.json")),
    ("resines", "elegoo_abs_like_v3_translucent", include_str!("../profils/elegoo_abs_like_v3_translucent.json")),
    ("resines", "elegoo_8k_standard_vanilla_50um", include_str!("../profils/elegoo_8k_standard_vanilla_50um.json")),
];
fn own(kind: &str) -> PathBuf { crate::system::settings_folder().join(kind) }
fn profiles(kind: &str) -> Vec<Profile> {
    let mut out: Vec<Profile> = SHIPPED.iter().filter(|s| s.0 == kind).map(|s| Profile { key: s.1.into(), data: Json::parse(s.2).unwrap(), own: false }).collect();
    // The surgeon's own win over one of the same name.
    let mut files: Vec<PathBuf> = std::fs::read_dir(own(kind)).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    for f in files {
        let Some(data) = std::fs::read_to_string(&f).ok().and_then(|t| Json::parse(&t).ok()) else { continue };
        let key = f.file_stem().unwrap().to_string_lossy().into_owned();
        out.retain(|p| p.key != key);
        out.push(Profile { key, data, own: true });
    }
    out
}
pub fn printers() -> Vec<Profile> { profiles("imprimantes") }
pub fn resins() -> Vec<Profile> { let mut l = profiles("resines"); l.sort_by_key(|p| !p.favourite()); l }
pub fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| match c { 'é' | 'è' | 'ê' => 'e', 'à' | 'â' => 'a', 'ç' => 'c', c if c.is_ascii_alphanumeric() => c, _ => ' ' }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join("_");
    if s.is_empty() { "piece".into() } else { s }
}
/// In this computer's settings; its name gives its file. A favourite takes the place of the one before.
pub fn save_resin(p: &Profile) -> Result<String, String> {
    let folder = own("resines");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let write = |p: &Profile, key: &str| std::fs::write(folder.join(format!("{key}.json")), p.data.pretty()).map_err(|e| e.to_string());
    let key = slug(p.name());
    if p.favourite() { for mut o in resins().into_iter().filter(|o| o.favourite() && o.key != key) { o.note("favourite", Json::Bool(false)); write(&o, &o.key.clone())?; } }
    write(p, &key)?;
    Ok(key)
}

// --- Programs

pub const SLICER: &str = "PrusaSlicer";
pub const UVTOOLS: &str = "UVtools";
/// The path set in the settings, else the usual places.
pub fn tool(name: &str) -> Result<PathBuf, String> {
    let set = crate::system::settings().get(name).text().map(PathBuf::from);
    let usual: &[&str] = match (name, cfg!(windows)) {
        (SLICER, false) => &["/Applications/PrusaSlicer.app/Contents/MacOS/PrusaSlicer", "/Applications/Original Prusa Drivers/PrusaSlicer.app/Contents/MacOS/PrusaSlicer"],
        (SLICER, true) => &["C:\\Program Files\\Prusa3D\\PrusaSlicer\\prusa-slicer-console.exe"],
        (_, false) => &["/Applications/UVtools.app/Contents/MacOS/UVtoolsCmd"],
        (_, true) => &["C:\\Program Files\\UVtools\\UVtoolsCmd.exe"],
    };
    set.into_iter().chain(usual.iter().map(PathBuf::from)).find(|p| p.is_file()).ok_or_else(|| format!("{name} introuvable : à installer ({})", if name == SLICER { "prusa3d.com/prusaslicer" } else { "github.com/sn4k3/UVtools/releases" }))
}

pub type Halt = Arc<AtomicBool>;
const STOPPED: &str = "arrêté";

/// Files of a run, erased with it.
struct Work(PathBuf);
impl Work { fn new() -> Result<Work, String> { static N: AtomicUsize = AtomicUsize::new(0); let p = std::env::temp_dir().join(format!("omfs-impression-{}-{}", std::process::id(), N.fetch_add(1, Relaxed))); std::fs::create_dir_all(&p).map_err(|e| e.to_string())?; Ok(Work(p)) } }
impl Drop for Work { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn run(program: &Path, args: &[&str], log: &Path, halt: &Halt) -> Result<String, String> {
    let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let mut c = Command::new(program).args(args).stdin(Stdio::null()).stderr(out.try_clone().map_err(|e| e.to_string())?).stdout(out).spawn().map_err(|e| format!("{name} : {e}"))?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = c.try_wait().map_err(|e| e.to_string())? { break s; }
        let late = start.elapsed().as_secs_f64() > PRINT_TOOL_TIMEOUT;
        if halt.load(Relaxed) || late { let _ = c.kill(); let _ = c.wait(); return Err(if late { format!("{name} ne répond pas") } else { STOPPED.into() }); }
        std::thread::sleep(Duration::from_millis(25));
    };
    let text = String::from_utf8_lossy(&std::fs::read(log).unwrap_or_default()).into_owned();
    if status.success() { return Ok(text); }
    let l: Vec<&str> = text.lines().filter(|l| !l.contains("Voronoi") && !l.trim().is_empty()).collect();
    Err(format!("{name} a échoué : {}", l[l.len().saturating_sub(3)..].join(" | ")))
}

// --- What is given to the slicer

/// A part turned as on the plate, any origin; `at`: the middle of its turned box, from the plate's centre.
#[derive(Clone)]
pub struct Part { pub mesh: Arc<Mesh>, pub blocker: Option<Arc<Mesh>>, pub at: DVec2, pub bare: bool }

fn model(parts: &[Part], bed: DVec3) -> Vec<u8> {
    use std::fmt::Write;
    let mut m = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:slic3rpe=\"http://schemas.slic3r.org/3mf/2017/06\">\n <metadata name=\"slic3rpe:Version3mf\">1</metadata>\n <resources>\n");
    let mut config = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut items = String::new();
    for (k, p) in parts.iter().enumerate() {
        let n = k + 1;
        let c = p.mesh.center();
        let _ = write!(m, "  <object id=\"{n}\" type=\"model\">\n   <mesh>\n    <vertices>\n");
        let volumes: Vec<(&str, &Mesh)> = [("ModelPart", &*p.mesh)].into_iter().chain(p.blocker.iter().map(|b| ("SupportBlocker", &**b))).collect();
        for (_, v) in &volumes { for q in &v.verts { let q = *q - c; let _ = writeln!(m, "     <vertex x=\"{:.5}\" y=\"{:.5}\" z=\"{:.5}\"/>", q.x, q.y, q.z); } }
        m += "    </vertices>\n    <triangles>\n";
        let _ = write!(config, " <object id=\"{n}\" instances_count=\"1\">\n  <metadata type=\"object\" key=\"name\" value=\"part{n}\"/>\n");
        if p.bare { config += "  <metadata type=\"object\" key=\"supports_enable\" value=\"0\"/>\n  <metadata type=\"object\" key=\"pad_enable\" value=\"0\"/>\n"; }
        let (mut first, mut tri) = (0, 0);
        for (kind, v) in &volumes {
            for t in &v.tris { let _ = writeln!(m, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0] + first, t[1] + first, t[2] + first); }
            let _ = write!(config, "  <volume firstid=\"{tri}\" lastid=\"{}\">\n   <metadata type=\"volume\" key=\"volume_type\" value=\"{kind}\"/>\n   <metadata type=\"volume\" key=\"matrix\" value=\"1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1\"/>\n  </volume>\n", tri + v.tris.len() - 1);
            first += v.verts.len() as u32;
            tri += v.tris.len();
        }
        m += "    </triangles>\n   </mesh>\n  </object>\n";
        config += " </object>\n";
        let _ = writeln!(items, "  <item objectid=\"{n}\" transform=\"1 0 0 0 1 0 0 0 1 {:.5} {:.5} {:.5}\" printable=\"1\"/>", p.at.x + bed.x / 2.0, p.at.y + bed.y / 2.0, (p.mesh.max.z - p.mesh.min.z) / 2.0);
    }
    m += " </resources>\n <build>\n"; m += &items; m += " </build>\n</model>";
    config += "</config>";
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel-1\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    zip::write(&[("[Content_Types].xml", types.into()), ("_rels/.rels", rels.into()), ("3D/3dmodel.model", m.into_bytes()), ("Metadata/Slic3r_PE_model.config", config.into_bytes())])
}

#[derive(Clone, PartialEq, Debug)]
pub struct Supports { pub on: bool, pub pad: bool, pub lift: f64, pub density: f64, pub tip: f64 }

fn config(p: &Profile, r: &Profile, s: &Supports, coarse: bool) -> String {
    let b = p.size();
    let px = if coarse { [b.x, b.y].map(|w| (w / PRINT_PREVIEW_PIXEL).round().max(1.0)) } else { [p.get("pixels_x"), p.get("pixels_y")] };
    let mirror = |k: &str| (*p.data.get(k) == Json::Bool(true)) as u8;
    // What only Elegoo knows travels in the printer's notes, which UVtools reads.
    let notes: Vec<String> = ["FILEFORMAT_GOO".to_string(), String::new(), "START_CUSTOM_VALUES".into()].into_iter().chain(r.elegoo().iter().map(|(k, v)| format!("{k}_{}", v.num().unwrap_or(0.0)))).chain(["END_CUSTOM_VALUES".into()]).collect();
    let on = s.on as u8;
    let rows: Vec<(&str, String)> = vec![
        ("printer_technology", "SLA".into()), ("printer_settings_id", p.data.get("machine_name").text().unwrap_or("").into()),
        ("display_pixels_x", px[0].to_string()), ("display_pixels_y", px[1].to_string()), ("display_width", b.x.to_string()), ("display_height", b.y.to_string()),
        ("display_orientation", "landscape".into()), ("display_mirror_x", mirror("mirror_x").to_string()), ("display_mirror_y", mirror("mirror_y").to_string()),
        ("max_print_height", b.z.to_string()), ("bed_shape", format!("0x0,{0}x0,{0}x{1},0x{1}", b.x, b.y)), ("printer_notes", notes.join("\\n")),
        ("layer_height", r.get("layer_height").to_string()), ("exposure_time", r.get("exposure_time").to_string()), ("initial_exposure_time", r.get("bottom_exposure_time").to_string()),
        ("faded_layers", r.get("bottom_layers").to_string()), ("material_ow_faded_layers", r.get("bottom_layers").to_string()),
        ("supports_enable", on.to_string()), ("pad_enable", ((s.on && s.pad) as u8).to_string()), ("support_object_elevation", s.lift.to_string()),
        // Each also has a value per material, which wins when left as it is.
        ("support_points_density_relative", s.density.round().to_string()), ("material_ow_support_points_density_relative", s.density.round().to_string()),
        ("support_head_front_diameter", s.tip.to_string()), ("material_ow_support_head_front_diameter", s.tip.to_string()),
        ("support_head_penetration", PRINT_SUPPORT_PENETRATION.to_string()), ("material_ow_support_head_penetration", PRINT_SUPPORT_PENETRATION.to_string()),
    ];
    rows.into_iter().map(|(k, v)| format!("{k} = {v}\n")).collect()
}

fn slice(parts: &[Part], bed: DVec3, config: &str, folder: &Path, name: &str, slicer: &Path, halt: &Halt) -> Result<(PathBuf, String), String> {
    let f = |e: &str| folder.join(format!("{name}.{e}"));
    std::fs::write(f("ini"), config).and_then(|_| std::fs::write(f("3mf"), model(parts, bed))).map_err(|e| e.to_string())?;
    let s = |p: PathBuf| p.to_string_lossy().into_owned();
    let (ini, out, given) = (s(f("ini")), s(f("sl1")), s(f("3mf")));
    let log = run(slicer, &["--load", &ini, "--dont-arrange", "--loglevel", "2", "--export-sla", "-o", &out, &given], &f("txt"), halt)?;
    if !f("sl1").is_file() { return Err("PrusaSlicer n'a rien écrit : la pièce est-elle hors du plateau ?".into()); }
    Ok((f("sl1"), log))
}

// --- Layers

/// Layers merged by groups, from the top of the part down, as grids growing with the bed's X and Y.
struct Stack { size: [usize; 2], groups: Vec<Vec<bool>>, layers: usize, height: f64, step: usize, pixel: f64, resin: f64 }

fn stack(file: &Path) -> Result<Stack, String> {
    let z = Zip::open(std::fs::read(file).map_err(|e| e.to_string())?)?;
    let mut names: Vec<&str> = z.files.iter().map(|f| f.0.as_str()).filter(|n| n.ends_with(".png") && !n.contains("thumbnail")).collect();
    names.sort();
    names.reverse();
    let read = |n: &str| -> Result<std::collections::HashMap<String, String>, String> { Ok(String::from_utf8_lossy(&z.read(n)?).lines().filter_map(|l| l.split_once(" = ")).map(|(a, b)| (a.into(), b.into())).collect()) };
    let (ini, job) = (read("prusaslicer.ini")?, read("config.ini")?);
    let n = |k: &str| ini.get(k).and_then(|v| v.parse::<f64>().ok()).ok_or_else(|| format!("{k} absent du fichier de PrusaSlicer"));
    let (pixel, height) = (n("display_width")? / n("display_pixels_x")?, n("layer_height")?);
    let flip = [n("display_mirror_x").unwrap_or(0.0) != 0.0, n("display_mirror_y").unwrap_or(0.0) == 0.0];
    let size = [n("display_pixels_x")? as usize, n("display_pixels_y")? as usize];
    // Voxels about as high as they are wide.
    let step = ((pixel / height).round() as usize).max(1);
    let groups = names.par_chunks(step).map(|l| {
        let mut out = vec![false; size[0] * size[1]];
        for n in l {
            let mut d = png::Decoder::new(std::io::Cursor::new(z.read(n)?));
            d.set_transformations(png::Transformations::normalize_to_color8());
            let mut r = d.read_info().map_err(|e| e.to_string())?;
            let mut b = vec![0; r.output_buffer_size().ok_or("image trop grande")?];
            let i = r.next_frame(&mut b).map_err(|e| e.to_string())?;
            if [i.width as usize, i.height as usize] != size { return Err("couche d'une autre taille".to_string()); }
            let s = i.color_type.samples();
            for y in 0..size[1] { let row = if flip[1] { size[1] - 1 - y } else { y } * size[0]; for x in 0..size[0] { if b[(y * size[0] + x) * s] > 127 { out[row + if flip[0] { size[0] - 1 - x } else { x }] = true; } } }
        }
        Ok(out)
    }).collect::<Result<Vec<_>, String>>()?;
    Ok(Stack { size, groups, layers: names.len(), height, step, pixel, resin: job.get("usedMaterial").and_then(|v| v.parse().ok()).unwrap_or(0.0) })
}

/// The supports of one part, alone: their surface around the middle of the part's turned box, z = 0 on the plate.
pub struct Made { pub mesh: Option<Arc<Mesh>>, pub lift: f64, pub resin: f64, pub layers: usize, pub warnings: Vec<String> }

pub fn supports(part: &Part, printer: &Profile, resin: &Profile, s: &Supports, halt: &Halt) -> Result<Made, String> {
    let slicer = tool(SLICER)?;
    let work = Work::new()?;
    let (with, bare) = (config(printer, resin, s, true), config(printer, resin, &Supports { on: false, ..s.clone() }, true));
    let bed = printer.size();
    let alone = Part { at: DVec2::ZERO, ..part.clone() };
    // The two side by side: what is there only with supports is the supports.
    let (a, b) = std::thread::scope(|t| {
        let a = t.spawn(|| slice(std::slice::from_ref(&alone), bed, &with, &work.0, "avec", &slicer, halt));
        let b = slice(&[Part { blocker: None, ..alone.clone() }], bed, &bare, &work.0, "sans", &slicer, halt);
        (a.join().unwrap_or(Err("calcul interrompu".into())), b)
    });
    let ((a, log), (b, _)) = (a?, b?);
    let (full, only) = (stack(&a)?, stack(&b)?);
    if halt.load(Relaxed) { return Err(STOPPED.into()); }
    let [w, h] = full.size;
    let part_at = |k: usize, i: usize| only.groups.get(k).is_some_and(|g| g[i]);
    // The part grown by one voxel, so that none of its skin is left.
    let left: Vec<Vec<bool>> = full.groups.par_iter().enumerate().map(|(k, g)| (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        g[i] && !(part_at(k, i) || k > 0 && part_at(k - 1, i) || part_at(k + 1, i) || x > 0 && part_at(k, i - 1) || x + 1 < w && part_at(k, i + 1) || y > 0 && part_at(k, i - w) || y + 1 < h && part_at(k, i + w))
    }).collect()).collect();
    let (lo, hi) = left.par_iter().enumerate().flat_map_iter(|(k, g)| g.iter().enumerate().filter(|v| *v.1).map(move |(i, _)| [i % w, i / w, k]))
        .fold(|| ([usize::MAX; 3], [0; 3]), |(a, b), p| (std::array::from_fn(|i| p[i].min(a[i])), std::array::from_fn(|i| p[i].max(b[i])))).reduce(|| ([usize::MAX; 3], [0; 3]), |a, b| (std::array::from_fn(|i| a.0[i].min(b.0[i])), std::array::from_fn(|i| a.1[i].max(b.1[i]))));
    let mut warnings = vec![];
    let thick = full.step as f64 * full.height;
    let mesh = (lo[0] != usize::MAX).then(|| {
        let top = full.layers as f64 * full.height;
        let origin = DVec3::new((lo[0] as f64 + 0.5) * full.pixel - bed.x / 2.0, (lo[1] as f64 + 0.5) * full.pixel - bed.y / 2.0, top - (hi[2] as f64 + 0.5) * thick);
        let m = iso::surface([hi[0] - lo[0] + 1, hi[1] - lo[1] + 1, hi[2] - lo[2] + 1], |x, y, z| left[hi[2] - z][(y + lo[1]) * w + x + lo[0]] as u8 as f32, 0.5, DMat3::from_diagonal(DVec3::new(full.pixel, full.pixel, thick)), origin);
        // The lowest group may go past the plate by a part of itself.
        Arc::new(Mesh::new(m.verts.iter().map(|v| Vec3::new(v.x, v.y, v.z.max(0.0))).collect(), m.tris.clone()))
    });
    if s.on && mesh.is_none() { warnings.push("Aucun support dans cette orientation".into()); }
    if log.contains("No pad can be generated") { warnings.push("Socle impossible dans cette orientation".into()); }
    Ok(Made { mesh, lift: full.layers.saturating_sub(only.layers) as f64 * full.height, resin: full.resin, layers: full.layers, warnings })
}

// --- The printer's file

pub struct Exported { pub layers: usize, pub resin: f64, pub time: f64, pub problems: Vec<String> }

/// The file is kept only if its settings are the profile's and nothing floats.
pub fn export(parts: &[Part], printer: &Profile, resin: &Profile, s: &Supports, to: &Path, halt: &Halt) -> Result<Exported, String> {
    let (slicer, uvtools) = (tool(SLICER)?, tool(UVTOOLS)?);
    let work = Work::new()?;
    let (sl1, log) = slice(parts, printer.size(), &config(printer, resin, s, false), &work.0, "plateau", &slicer, halt)?;
    let goo = work.0.join("plateau.goo");
    let (a, b, l) = (sl1.to_string_lossy().into_owned(), goo.to_string_lossy().into_owned(), work.0.join("uvtools.txt"));
    run(&uvtools, &["convert", &a, "goo", &b, "-v", &printer.get("goo_version").to_string()], &l, halt)?;
    light_off(&goo, resin)?;
    let text = run(&uvtools, &["print-properties", &b], &l, halt)?;
    let mut found = std::collections::HashMap::new();
    for (k, v) in text.lines().filter_map(|l| l.split_once(": ")) { found.entry(k.to_string()).or_insert(v.trim().to_string()); }
    let n = |k: &str| found.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let mut problems = vec![];
    let wanted = [("Version", "goo_version"), ("ResolutionX", "pixels_x"), ("ResolutionY", "pixels_y"), ("DisplayWidth", "width"), ("DisplayHeight", "height"), ("MachineZ", "z"), ("MachineName", "machine_name")].map(|(a, b)| (a.to_string(), printer.data.get(b).clone())).into_iter()
        .chain([("LayerHeight", "layer_height"), ("BottomLayerCount", "bottom_layers"), ("BottomExposureTime", "bottom_exposure_time"), ("ExposureTime", "exposure_time")].map(|(a, b)| (a.to_string(), resin.data.get(b).clone()))).chain(resin.elegoo().iter().cloned());
    for (k, v) in wanted {
        let got = found.get(&k);
        let same = match (&v, got) { (Json::Num(v), Some(g)) => g.parse::<f64>().is_ok_and(|g| (g - v).abs() < 1e-6), (Json::Str(v), Some(g)) => v == g, _ => false };
        if !same { problems.push(format!("Réglage {k} : attendu {}, écrit {}", v.write(), got.map_or("rien", |g| g))); }
    }
    let l = islands(&run(&uvtools, &["print-issues", &b, "--islands", "--group-islands"], &l, halt)?, printer.pixel(), resin.get("layer_height"));
    if let Some((first, size)) = l.first() { problems.push(format!("{} zone(s) sans appui (la première à la couche {first}, {size}) : ajoutez des supports ou tournez la pièce", l.len())); }
    if log.contains("No pad can be generated") { problems.push("Socle impossible : une pièce n'a aucun support".into()); }
    if problems.is_empty() { std::fs::copy(&goo, to).map_err(|e| e.to_string())?; }
    Ok(Exported { layers: n("LayerCount") as usize, resin: n("Volume") / 1000.0, time: n("PrintTime"), problems })
}

/// UVtools sets the light-off delay back to 0 as soon as one wait is not 0, though the .goo holds both (Lychee
/// writes both): the profile's delay is put back in the header, nothing else moves. Another header is left as it is,
/// and the check of the settings then says so.
fn light_off(goo: &Path, resin: &Profile) -> Result<(), String> {
    use std::io::{Read, Seek, SeekFrom, Write};
    // Layer height, exposure (big-endian f32), delay mode (a byte), then the delay.
    const AT: u64 = 195332;
    let e = |e: std::io::Error| e.to_string();
    let mut f = std::fs::File::options().read(true).write(true).open(goo).map_err(e)?;
    let mut h = [0; 9];
    f.seek(SeekFrom::Start(AT)).map_err(e)?;
    if f.read_exact(&mut h).is_err() { return Ok(()); }
    let bytes = |k: &str| (resin.get(k) as f32).to_be_bytes();
    if h[..4] != bytes("layer_height") || h[4..8] != bytes("exposure_time") || h[8] > 1 { return Ok(()); }
    f.seek(SeekFrom::Start(AT + 9)).map_err(e)?;
    f.write_all(&bytes("LightOffDelay")).map_err(e)
}

/// Those large enough to matter: a pixel or two is only the drawing of the edges.
fn islands(text: &str, pixel: f64, layer: f64) -> Vec<(usize, String)> {
    text.lines().filter(|l| l.starts_with("Island")).filter_map(|l| {
        let f: Vec<&str> = l.split(',').map(str::trim).collect();
        let first = f.get(1)?.split(['-', ' ']).next()?.parse().ok()?;
        f.iter().find_map(|s| {
            let area = pixel * pixel;
            if let Some(v) = s.strip_suffix("px²") { let a = v.trim().parse::<f64>().ok()? * area; return (a >= PRINT_ISLAND_MIN_AREA).then(|| (first, format!("{a:.2} mm²"))); }
            let v = s.strip_suffix("px³")?.trim().parse::<f64>().ok()? * area * layer;
            (v >= PRINT_ISLAND_MIN_AREA * layer * PRINT_ISLAND_MIN_LAYERS as f64).then(|| (first, format!("{v:.2} mm³")))
        })
    }).collect()
}

/// Before the export: exposures, waits and the travel of each layer, s.
pub fn print_time(layers: f64, r: &Profile) -> f64 {
    let travel = |p: &str| {
        let g = |k: &str| r.get(&format!("{p}{k}"));
        let v = |k: &str| { let v = g(k); if v == 0.0 { 60.0 } else { v.max(1.0) } };
        let (a, b, c) = (g("LiftHeight"), g("LiftHeight2"), g("RetractHeight2"));
        60.0 * (a / v("LiftSpeed") + b / v("LiftSpeed2") + (a + b - c) / v("RetractSpeed") + c / v("RetractSpeed2"))
    };
    let waits = |p: &str| ["WaitTimeBeforeCure", "WaitTimeAfterCure", "WaitTimeAfterLift", "LightOffDelay"].iter().map(|k| r.get(&format!("{p}{k}"))).sum::<f64>();
    let first = layers.min(r.get("bottom_layers"));
    first * (r.get("bottom_exposure_time") + waits("Bottom") + travel("Bottom")) + (layers - first) * (r.get("exposure_time") + waits("") + travel(""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plan::{Case, plate};

    #[test]
    fn profiles_and_their_text() {
        let (p, r) = (printers().remove(0), resins().remove(0));
        assert!(r.favourite() && (p.pixel() - 0.018).abs() < 1e-9);
        let s = Supports { on: true, pad: false, lift: 5.0, density: 100.0, tip: 0.4 };
        let c = config(&p, &r, &s, true);
        for l in ["display_pixels_x = 1065", "display_pixels_y = 540", "display_mirror_x = 1", "layer_height = 0.03", "pad_enable = 0", "support_head_front_diameter = 0.4", "\\nLiftSpeed2_180\\n"] { assert!(c.contains(l), "{l}\n{c}"); }
        let mut e = r.clone();
        e.set("LiftHeight", 5.0); e.set("exposure_time", 3.0);
        assert_eq!((e.get("BottomLiftHeight"), e.get("LiftHeight"), e.get("exposure_time")), (5.0, 5.0, 3.0));
        assert_eq!(slug("Résine d'essai 50 µm"), "resine_d_essai_50_m");
        // 6 × (40 + 2 + lift) + 94 × (2.5 + 1 + lift), lift = 3/60 + 4/180 + 4/180 + 3/60 min
        assert!((print_time(100.0, &r) - (6.0 * 42.0 + 94.0 * 3.5 + 100.0 * 8.0 * 60.0 / 55.3846)).abs() < 5.0, "{}", print_time(100.0, &r));
        let i = "Island, 12-40, (1, 2), 5000px³\nIsland, 7, (1, 2), 100px²\nIsland, 90, x, 4000px²\nTouching";
        assert_eq!(islands(i, 0.018, 0.03).iter().map(|x| x.0).collect::<Vec<_>>(), [90]);
    }

    #[test]
    fn light_off_delay_put_back() {
        let r = resins().into_iter().find(|r| r.key == "elegoo_8k_standard_vanilla_50um").unwrap();
        let f = std::env::temp_dir().join(format!("omfs-delai-{}.goo", std::process::id()));
        let mut b = vec![7u8; 195400];
        b[195332..195336].copy_from_slice(&(r.get("layer_height") as f32).to_be_bytes());
        b[195336..195340].copy_from_slice(&(r.get("exposure_time") as f32).to_be_bytes());
        b[195340] = 1;
        std::fs::write(&f, &b).unwrap();
        light_off(&f, &r).unwrap();
        b[195341..195345].copy_from_slice(&(r.get("LightOffDelay") as f32).to_be_bytes());
        assert_eq!(std::fs::read(&f).unwrap(), b);
        // Another header: untouched.
        b[195340] = 9;
        std::fs::write(&f, &b).unwrap();
        light_off(&f, &r).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b);
        std::fs::remove_file(f).unwrap();
    }

    /// With the two programs of this computer: cargo test -p services -- --ignored
    #[test]
    #[ignore]
    fn the_test_piece_to_a_goo() {
        let mut c = Case::default();
        let id = plate::add_test(&mut c).unwrap();
        let q = plate::piece(&c, id).unwrap();
        let turn = c.plate.parts[0].turn;
        let part = Part { mesh: Arc::new(q.mesh.moved(&turn)), blocker: q.blocker.as_ref().map(|b| Arc::new(b.moved(&turn))), at: DVec2::ZERO, bare: false };
        let p = printers().remove(0);
        let shipped = |k: &str| Profile { key: k.into(), data: Json::parse(SHIPPED.iter().find(|s| s.1 == k).unwrap().2).unwrap(), own: false };
        let r = shipped("elegoo_abs_like_v3_translucent");
        let s = Supports { on: true, pad: false, lift: 5.0, density: 100.0, tip: 0.4 };
        let t = Instant::now();
        let m = supports(&part, &p, &r, &s, &Default::default()).unwrap();
        let mesh = m.mesh.unwrap();
        // For the comparison with the add-on (blender_impression.py).
        if let Some(f) = std::env::var_os("OMFS_SORTIE").map(PathBuf::from) {
            for (n, m) in [("piece", &part.mesh), ("bloqueur", part.blocker.as_ref().unwrap()), ("supports", &mesh)] { std::fs::write(f.join(format!("{n}.stl")), kernel::mesh::write_stl(m)).unwrap(); }
            std::fs::write(f.join("reglages.ini"), config(&p, &r, &s, false)).unwrap();
        }
        println!("supports {:.1} s, {} triangles, soulèvement {:.2}, {:.2} ml, {} couches, {:?} {:?} {:?}", t.elapsed().as_secs_f64(), mesh.tris.len(), m.lift, m.resin, m.layers, m.warnings, mesh.min, mesh.max);
        assert!((m.lift - 5.0).abs() < 0.3 && mesh.min.z.abs() < 0.2);
        let low = plate::extent(&q, &turn).0;
        let foot = plate::outline([mesh.min, mesh.max].iter().flat_map(|a| [mesh.min, mesh.max].map(|b| DVec2::new(a.x as f64, b.y as f64))).chain(part.mesh.verts.iter().map(|v| v.truncate().as_dvec2() - part.mesh.center().truncate().as_dvec2())).collect(), 2.0);
        let raft = Arc::new(plate::raft(&foot, 1.2, 1.0).unwrap());
        assert!(low.z < 0.0);
        let at = raft.center().truncate().as_dvec2();
        let to = std::env::temp_dir().join("omfs-essai.goo");
        let t = Instant::now();
        let again = [part.clone(), Part { mesh: raft.clone(), blocker: None, at, bare: true }];
        let e = export(&[part, Part { mesh: raft, blocker: None, at, bare: true }], &p, &r, &s, &to, &Default::default()).unwrap();
        println!("goo {:.1} s, {} couches, {:.2} ml, {:.0} s, {:?}", t.elapsed().as_secs_f64(), e.layers, e.resin, e.time, e.problems);
        assert!(e.problems.is_empty());
        println!("estimé {:.0} s", print_time(e.layers as f64, &r));
        // A resin with waits and a light-off delay: UVtools alone loses the delay.
        let v = shipped("elegoo_8k_standard_vanilla_50um");
        assert!(v.get("WaitTimeAfterLift") > 0.0 && v.get("LightOffDelay") > 0.0);
        let e = export(&again, &p, &v, &s, &to, &Default::default()).unwrap();
        assert!(e.problems.is_empty(), "{:?}", e.problems);
        std::fs::remove_file(to).unwrap();
    }
}
