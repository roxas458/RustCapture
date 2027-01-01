use crate::{
    capture::{
        self, CaptureBackend, CaptureEvent, CaptureRequest, CaptureSession, CaptureTarget,
        MonitorInfo, WindowInfo,
    },
    recording::available_video_encoders,
};
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

pub struct App {
    fps: u32,
    output: String,
    encoder: String,
    encoders: Vec<String>,
    backend: CaptureBackend,
    target_is_window: bool,
    monitor_index: usize,
    window_index: usize,
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
    session: Option<CaptureSession>,
    stopping: bool,
    status: String,
    size_label: String,
}

impl App {
    pub fn new() -> Self {
        let (encoders, encoder_status) = match available_video_encoders() {
            Ok(encoders) => (encoders, "FFmpeg and supported encoders detected".to_string()),
            Err(error) => (Vec::new(), format!("FFmpeg check: {error}")),
        };
        let mut app = Self {
            fps: 60,
            output: "recording.mkv".into(),
            encoder: encoders
                .iter()
                .find(|encoder| encoder.as_str() == "h264_mf")
                .or_else(|| encoders.iter().find(|encoder| encoder.as_str() == "libx264"))
                .or_else(|| encoders.first())
                .cloned()
                .unwrap_or_default(),
            encoders,
            backend: CaptureBackend::WindowsGraphicsCapture,
            target_is_window: false,
            monitor_index: 0,
            window_index: 0,
            monitors: Vec::new(),
            windows: Vec::new(),
            session: None,
            stopping: false,
            status: encoder_status,
            size_label: "No capture target selected".into(),
        };
        app.refresh_targets();
        app
    }

    fn refresh_targets(&mut self) {
        match capture::enumerate_monitors() {
            Ok(monitors) => {
                self.monitors = monitors;
                self.monitor_index = self.monitor_index.min(self.monitors.len().saturating_sub(1));
            }
            Err(error) => self.status = format!("Monitor enumeration failed: {error}"),
        }
        match capture::enumerate_windows() {
            Ok(windows) => {
                self.windows = windows;
                self.window_index = self.window_index.min(self.windows.len().saturating_sub(1));
            }
            Err(error) => self.status = format!("Window enumeration failed: {error}"),
        }
    }

    fn selected_target(&self) -> CaptureTarget {
        if self.target_is_window && self.backend == CaptureBackend::WindowsGraphicsCapture {
            CaptureTarget::Window(self.window_index)
        } else {
            CaptureTarget::Monitor(self.monitor_index)
        }
    }

    fn start_recording(&mut self) {
        let request = CaptureRequest {
            backend: self.backend,
            target: self.selected_target(),
            output: PathBuf::from(self.output.trim()),
            fps: self.fps,
            encoder: self.encoder.clone(),
        };
        match capture::start_capture(request) {
            Ok(session) => {
                self.session = Some(session);
                self.stopping = false;
                self.size_label = "Initializing capture device…".into();
                self.status = "Starting capture…".into();
            }
            Err(error) => self.status = error,
        }
    }

    fn poll_recording(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        if let Some(session) = self.session.as_ref() {
            for event in session.drain_events() {
                match event {
                    CaptureEvent::Started { width, height } => {
                        self.size_label = match (width, height) {
                            (Some(width), Some(height)) => format!("{width} × {height}"),
                            _ => "Desktop size detected by FFmpeg".into(),
                        };
                        self.status = "Recording".into();
                    }
                    CaptureEvent::Finished(message) => {
                        self.status = message;
                        self.stopping = false;
                        finished = true;
                    }
                    CaptureEvent::Failed(error) => {
                        self.status = format!("Recording failed: {error}");
                        self.stopping = false;
                        finished = true;
                    }
                }
            }
            if session.is_finished() {
                finished = true;
            }
        }
        if finished {
            if let Some(mut session) = self.session.take() {
                session.join();
            }
        } else if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_recording(ctx);
        let recording = self.session.is_some();
        let mut start_clicked = false;
        let mut stop_clicked = false;
        let mut refresh_clicked = false;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("RustCapture");
            ui.label("Native Windows screen and game recording");
            ui.add_space(8.0);

            egui::Grid::new("capture_settings")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Capture API");
                    ui.add_enabled_ui(!recording, |ui| {
                        egui::ComboBox::from_id_salt("capture_backend")
                            .selected_text(self.backend.label())
                            .show_ui(ui, |ui| {
                                for backend in CaptureBackend::ALL {
                                    ui.selectable_value(&mut self.backend, backend, backend.label());
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Capture target");
                    ui.add_enabled_ui(!recording, |ui| {
                        if self.backend == CaptureBackend::WindowsGraphicsCapture {
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut self.target_is_window, false, "Monitor");
                                ui.selectable_value(&mut self.target_is_window, true, "Window");
                            });
                        } else {
                            ui.label("Monitor");
                        }
                    });
                    ui.end_row();

                    ui.label("Device");
                    ui.add_enabled_ui(!recording, |ui| {
                        if self.target_is_window && self.backend == CaptureBackend::WindowsGraphicsCapture {
                            let selected = self.windows.get(self.window_index)
                                .map(|window| window.title.as_str())
                                .unwrap_or("No capturable windows");
                            egui::ComboBox::from_id_salt("window_target")
                                .selected_text(selected)
                                .show_ui(ui, |ui| {
                                    for window in &self.windows {
                                        ui.selectable_value(
                                            &mut self.window_index,
                                            window.index,
                                            format!("{} ({} × {})", window.title, window.width, window.height),
                                        );
                                    }
                                });
                        } else {
                            let selected = self.monitors.get(self.monitor_index)
                                .map(|monitor| format!(
                                    "{} ({} × {}, {} Hz)",
                                    monitor.name, monitor.width, monitor.height, monitor.refresh_rate
                                ))
                                .unwrap_or_else(|| "No monitors found".into());
                            egui::ComboBox::from_id_salt("monitor_target")
                                .selected_text(selected)
                                .show_ui(ui, |ui| {
                                    for monitor in &self.monitors {
                                        ui.selectable_value(
                                            &mut self.monitor_index,
                                            monitor.index,
                                            format!("{} ({} × {}, {} Hz)", monitor.name, monitor.width, monitor.height, monitor.refresh_rate),
                                        );
                                    }
                                });
                        }
                    });
                    ui.end_row();

                    ui.label("Frame rate");
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.add(egui::Slider::new(&mut self.fps, 1..=144).suffix(" FPS"));
                    });
                    ui.end_row();

                    ui.label("Video encoder");
                    ui.add_enabled_ui(!recording, |ui| {
                        egui::ComboBox::from_id_salt("video_encoder")
                            .selected_text(if self.encoder.is_empty() {
                                "No compatible H.264 encoder"
                            } else {
                                &self.encoder
                            })
                            .show_ui(ui, |ui| {
                                for encoder in &self.encoders {
                                    ui.selectable_value(&mut self.encoder, encoder.clone(), encoder);
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Output file");
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.text_edit_singleline(&mut self.output);
                    });
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!recording, egui::Button::new("Refresh displays and windows")).clicked() {
                    refresh_clicked = true;
                }

                if !recording {
                    start_clicked = ui
                        .add_enabled(!self.encoder.is_empty(), egui::Button::new("Start recording"))
                        .clicked();
                } else {
                    stop_clicked = ui.add_enabled(!self.stopping, egui::Button::new("Stop recording")).clicked();
                }
            });

            ui.separator();
            ui.label(format!("Status: {}", self.status));
            ui.label(format!("Capture size: {}", self.size_label));
            ui.add_space(4.0);
            ui.small(match self.backend {
                CaptureBackend::WindowsGraphicsCapture =>
                    "WGC uses the Windows capture pipeline and D3D11. Select a display or an individual window.",
                CaptureBackend::DxgiDesktopDuplication =>
                    "DXGI captures a display output. Access is recreated after display-mode changes; a changed resolution requires a new recording.",
                CaptureBackend::GdiFallback =>
                    "Compatibility mode: FFmpeg GDI captures the entire desktop. WGC or DXGI is recommended.",
            });
            ui.small("Video only in 0.1.0. Audio, replay buffer, region selection and zero-copy encoding are not included yet.");
        });

        if refresh_clicked {
            self.refresh_targets();
        }
        if start_clicked {
            self.start_recording();
        }
        if stop_clicked {
            if let Some(session) = &self.session {
                session.request_stop();
                self.stopping = true;
                self.status = "Finalizing recording…".into();
            }
        }
    }
}
