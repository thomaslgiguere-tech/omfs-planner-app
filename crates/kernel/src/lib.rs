//! Geometry and numbers: meshes in, meshes and numbers out. Knows neither the window nor the surgical plan.
//! Units: mm. Axes: patient LPS (+X left, +Y posterior, +Z superior).
pub mod band;
pub mod base;
pub mod basins;
pub mod blend;
pub mod canal;
pub mod cloud;
pub mod crossing;
pub mod fit;
pub mod fringe;
pub mod iso;
pub mod mesh;
pub mod remquo;
pub mod repair;
pub mod sculpt;
pub mod shapes;
pub mod solid;
pub mod swap;
pub mod thickness;
pub mod tissue;
pub mod topology;
pub mod volume;
pub mod wrap;

pub use glam;
pub use mesh::Mesh;

/// Progress and stop button of a long calculation, shared with the window.
#[derive(Default)]
pub struct Progress { done: std::sync::atomic::AtomicU32, stop: std::sync::atomic::AtomicBool, step: std::sync::Mutex<String> }

impl Progress {
    pub fn set(&self, part: f32) { self.done.store((part.clamp(0.0, 1.0) * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed); }
    pub fn get(&self) -> f32 { self.done.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0 }
    pub fn say(&self, step: impl Into<String>) { *self.step.lock().unwrap() = step.into(); }
    pub fn step(&self) -> String { self.step.lock().unwrap().clone() }
    pub fn stop(&self) { self.stop.store(true, std::sync::atomic::Ordering::Relaxed); }
    pub fn stopped(&self) -> bool { self.stop.load(std::sync::atomic::Ordering::Relaxed) }
    /// To be called now and then inside a long loop.
    pub fn check(&self) -> Result<(), String> { if self.stopped() { Err("Arrêté".into()) } else { Ok(()) } }
}
