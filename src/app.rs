use crate::recording::Recorder;
use eframe::egui;
use std::{path::Path, time::Duration};

pub struct App {
    fps: u32,
    output: String,
    encoder: String,
    recorder: Option<Recorder>,
    stopping: bool,
    status: String,
}

impl Default for App {
    fn default() -> Self {
        Self { fps: 60, output: "recording.mkv".into(), encoder: "libx264".into(),
            recorder: None, stopping: false, status: "Ready".into() }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(recorder) = &mut self.recorder {
            match recorder.poll() {
                Ok(Some(exit)) => {
                    self.status = if exit.success() { "Recording saved".into() } else { format!("FFmpeg failed: {exit}") };
                    self.recorder = None;
                    self.stopping = false;
                }
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(e) => self.status = e.to_string(),
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("RustCapture 0.1.0");
            ui.label("Desktop recording");
            ui.add_enabled_ui(self.recorder.is_none(), |ui| {
                ui.add(egui::Slider::new(&mut self.fps, 1..=144).text("FPS"));
                ui.label("Output file (MP4 / MKV)");
                ui.text_edit_singleline(&mut self.output);
                egui::ComboBox::from_label("Encoder").selected_text(&self.encoder).show_ui(ui, |ui| {
                    for codec in ["libx264", "h264_nvenc", "h264_amf", "h264_qsv"] {
                        ui.selectable_value(&mut self.encoder, codec.into(), codec);
                    }
                });
            });
            if self.recorder.is_none() {
                if ui.button("Start recording").clicked() {
                    match Recorder::start(Path::new(&self.output), self.fps, &self.encoder) {
                        Ok(r) => { self.recorder = Some(r); self.status = "FFmpeg started".into(); }
                        Err(e) => self.status = e.to_string(),
                    }
                }
            } else if ui.add_enabled(!self.stopping, egui::Button::new("Stop recording")).clicked() {
                if let Some(r) = &mut self.recorder {
                    match r.stop() {
                        Ok(()) => { self.stopping = true; self.status = "Finalizing...".into(); }
                        Err(e) => self.status = e.to_string(),
                    }
                }
            }
            ui.label(&self.status);
        });
    }
}
