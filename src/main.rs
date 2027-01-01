#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod capture;
mod recording;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "RustCapture",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(app::App::new()))),
    )
}
