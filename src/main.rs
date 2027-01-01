#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod capture;
mod recording;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("RustCapture")
            .with_inner_size([1180.0, 820.0])
            .with_min_inner_size([900.0, 660.0]),
        ..Default::default()
    };

    eframe::run_native(
        "RustCapture",
        options,
        Box::new(|_| Ok(Box::new(app::App::new()))),
    )
}
