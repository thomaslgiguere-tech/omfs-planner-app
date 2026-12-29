//! Throwaway trials 1a, 1c, 1d: a 3D window with three CBCT slices, answering the hand like Blender. See LISEZMOI.md.
#![cfg_attr(windows, windows_subsystem = "windows")] // no black console on Windows
mod app;
mod camera;
mod essai;
mod gpu;
mod grab;
mod mesh;
#[cfg(any(windows, test))]
mod remquo;
mod scene;
mod sculpt;
mod volume;

use eframe::egui;

/// Windows shows no messages from a double-clicked program: keep them in a file beside it.
pub fn report(line: &str) {
    println!("{line}");
    #[cfg(windows)]
    if let Some(folder) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("rapport.txt")) { let _ = writeln!(f, "{line}"); }
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    std::panic::set_hook(Box::new(|p| report(&format!("ERREUR {p}"))));
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    report(&format!("départ {ms}"));
    #[cfg(windows)]
    report(&format!("remquo(0) de Windows : {:?} (0 si correct)", remquo::system_answer()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let files: Vec<_> = args.iter().enumerate()
        .filter(|(i, a)| !a.starts_with("--") && !(*i > 0 && ["--essai", "--banc", "--pinceaux"].contains(&args[i - 1].as_str())))
        .map(|(_, a)| a.into()).collect();
    if let Some(folder) = value("--banc") { essai::bench(&folder, files); return Ok(()); }
    if let Some(folder) = value("--pinceaux") { essai::compare_brushes(&folder); return Ok(()); }
    let mode = if let Some(folder) = value("--essai") { app::Mode::Script(folder) } else if args.iter().any(|a| a == "--mesure") { app::Mode::Measure } else { app::Mode::Hand };

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("OMFS Planner (essai)").with_inner_size([1800.0, 980.0]).with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = std::sync::Arc::new(|a| eframe::egui_wgpu::wgpu::DeviceDescriptor { required_features: gpu::features(a), required_limits: gpu::limits(), ..Default::default() });
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    options.wgpu_options.surface.desired_maximum_frame_latency = Some(1);
    eframe::run_native("vue_3d", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, files, mode)))))
        .inspect_err(|e| report(&format!("ERREUR {e}")))
}
