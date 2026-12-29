//! OMFS Planner: the window. Everything it does to the case goes through the `plan` crate.
#![cfg_attr(windows, windows_subsystem = "windows")] // no black console on Windows
mod app;
mod begin;
mod bite;
mod print;
mod recover;
mod snapshot;
mod splints;
mod camera;
mod decor;
mod gpu;
mod grab;
mod models;
mod more;
mod panels;
mod remote;
mod tools;
mod view;
mod widgets;
mod workshop;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let files: Vec<std::path::PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(Into::into).collect();
    let size = if args.iter().any(|a| a == "--petit") { [1500.0, 900.0] } else { [1800.0, 1050.0] };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("OMFS Planner").with_inner_size(size).with_min_inner_size([1000.0, 600.0]).with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    // The Mac's ready-made menu quits at once, without asking: Cmd+Q comes to us instead (recover.rs).
    #[cfg(target_os = "macos")]
    { options.event_loop_builder = Some(Box::new(|b| { use winit::platform::macos::EventLoopBuilderExtMacOS; b.with_default_menu(false); })); }
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = std::sync::Arc::new(|a| eframe::egui_wgpu::wgpu::DeviceDescriptor { required_features: gpu::features(a), required_limits: gpu::limits(), ..Default::default() });
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    options.wgpu_options.surface.desired_maximum_frame_latency = Some(1);
    eframe::run_native("omfs-planner", options, Box::new(|cc| {
        let mut a = app::App::new(cc, files);
        a.look_for_lost_work();
        // Tests: the local server from the start, with a known key, and scripted gestures.
        if let Some(i) = args.iter().position(|a| a == "--essai") {
            a.remote.gestures = true;
            a.serve(args.get(i + 1).and_then(|p| p.strip_prefix("--port=")).and_then(|p| p.parse().ok()).unwrap_or(0), args.get(i + 2).and_then(|k| k.strip_prefix("--cle=")).map(Into::into));
        }
        Ok(Box::new(a))
    }))
}
