#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod capture;
mod recording;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("RustCapture")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([840.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "RustCapture",
        options,
        Box::new(|_| Ok(Box::new(app::App::new()))),
    )
}
