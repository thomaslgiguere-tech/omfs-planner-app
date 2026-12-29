//! What differs between Mac and Windows: choosing files, showing a folder.
use plan::json::Json;
use std::path::PathBuf;
use std::process::Command;

pub enum Ask { Files, Folder, Save(String) }

/// The computer's own file window. Waits for the answer: call it from a thread. Empty: cancelled.
#[cfg(target_os = "macos")]
pub fn choose(title: &str, ask: Ask, kinds: &[&str]) -> Vec<PathBuf> {
    let q = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let types = if kinds.is_empty() { String::new() } else { format!(" of type {{{}}}", kinds.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ")) };
    let script = match ask {
        Ask::Files => format!("set l to choose file with prompt {}{types} with multiple selections allowed\nset t to \"\"\nrepeat with f in l\nset t to t & POSIX path of f & linefeed\nend repeat\nt", q(title)),
        Ask::Folder => format!("POSIX path of (choose folder with prompt {})", q(title)),
        Ask::Save(name) => format!("POSIX path of (choose file name with prompt {} default name {})", q(title), q(&name)),
    };
    let out = Command::new("osascript").args(["-e", "activate", "-e", &script]).output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect()
}

#[cfg(not(target_os = "macos"))]
pub fn choose(title: &str, ask: Ask, kinds: &[&str]) -> Vec<PathBuf> {
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let filter = if kinds.is_empty() { String::new() } else { format!("$d.Filter={};", q(&format!("Fichiers|{}", kinds.iter().map(|k| format!("*.{k}")).collect::<Vec<_>>().join(";")))) };
    let script = match ask {
        Ask::Files => format!("$d=New-Object System.Windows.Forms.OpenFileDialog;$d.Title={};$d.Multiselect=$true;{filter}if($d.ShowDialog() -eq 'OK'){{$d.FileNames}}", q(title)),
        Ask::Folder => format!("$d=New-Object System.Windows.Forms.FolderBrowserDialog;$d.Description={};if($d.ShowDialog() -eq 'OK'){{$d.SelectedPath}}", q(title)),
        Ask::Save(name) => format!("$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title={};$d.FileName={};{filter}if($d.ShowDialog() -eq 'OK'){{$d.FileName}}", q(title), q(&name)),
    };
    let all = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8;Add-Type -AssemblyName System.Windows.Forms;{script}");
    let Ok(out) = Command::new("powershell").args(["-NoProfile", "-STA", "-Command", &all]).output() else { return vec![] };
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).map(|l| PathBuf::from(l.trim())).collect()
}

/// Where this computer keeps the application's own settings: never anything about a patient (the copy of unsaved work
/// is in a folder beside it, see recover.rs).
fn settings_file() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("OMFS_REGLAGES") { return p.into(); } // tests
    let home = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from).unwrap_or_default();
    let base = if cfg!(target_os = "macos") { home("HOME").join("Library/Application Support") } else if cfg!(windows) { home("APPDATA") } else { home("HOME").join(".config") };
    base.join("OMFS Planner").join("reglages.json")
}
pub fn settings_folder() -> std::path::PathBuf { settings_file().parent().map(Into::into).unwrap_or_default() }
pub fn settings() -> Json { std::fs::read_to_string(settings_file()).ok().and_then(|t| Json::parse(&t).ok()).unwrap_or(Json::Obj(vec![])) }
pub fn remember(key: &str, value: Json) -> Result<(), String> {
    let Json::Obj(mut l) = settings() else { return Err("fichier de réglages illisible".into()) };
    l.retain(|x| x.0 != key);
    l.push((key.into(), value));
    let f = settings_file();
    std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, Json::Obj(l).pretty())).map_err(|e| e.to_string())
}
