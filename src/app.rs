use crate::{
    capture::{
        self, CaptureBackend, CaptureEvent, CaptureRequest, CaptureSession, CaptureTarget,
        MonitorInfo, WindowInfo,
    },
    recording::{available_video_encoders, NATIVE_MEDIA_FOUNDATION},
};
use eframe::egui;
use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Language {
    Russian,
    English,
}

impl Language {
    fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("en") {
            Self::English
        } else {
            Self::Russian
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Russian => "ru",
            Self::English => "en",
        }
    }
}

fn tr(language: Language, ru: &'static str, en: &'static str) -> &'static str {
    match language {
        Language::Russian => ru,
        Language::English => en,
    }
}

fn preferences_path() -> PathBuf {
    let root = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    root.join("RustCapture").join("settings.ini")
}

fn load_preferences() -> (Language, bool, u32, u8, String) {
    let defaults = (Language::Russian, true, 60, 85, "recording.mp4".to_string());
    let Ok(contents) = fs::read_to_string(preferences_path()) else {
        return defaults;
    };

    let mut language = defaults.0;
    let mut dark = defaults.1;
    let mut fps = defaults.2;
    let mut quality = defaults.3;
    let mut output = defaults.4;

    for line in contents.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "language" => language = Language::parse(value.trim()),
            "theme" => dark = value.trim() != "light",
            "fps" => fps = value.trim().parse::<u32>().ok().filter(|v| (30..=144).contains(v)).unwrap_or(60),
            "quality" => quality = value.trim().parse::<u8>().ok().filter(|v| (50..=100).contains(v)).unwrap_or(85),
            "output" if !value.trim().is_empty() => output = value.trim().to_string(),
            _ => {}
        }
    }
    (language, dark, fps, quality, output)
}

fn save_preferences(language: Language, dark: bool, fps: u32, quality: u8, output: &str) {
    let path = preferences_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let safe_output = output.replace('\r', " ").replace('\n', " ");
    let body = format!(
        "language={}\ntheme={}\nfps={}\nquality={}\noutput={}\n",
        language.code(),
        if dark { "dark" } else { "light" },
        fps,
        quality,
        safe_output
    );
    let _ = fs::write(path, body);
}

fn install_system_font(ctx: &egui::Context) {
    let windows_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let fonts_dir = windows_dir.join("Fonts");
    let candidates = ["segoeui.ttf", "arial.ttf", "tahoma.ttf", "calibri.ttf"];

    let selected = candidates.iter().find_map(|file| {
        fs::read(fonts_dir.join(file))
            .ok()
            .map(|bytes| ((*file).to_string(), bytes))
    });

    let Some((font_name, font_bytes)) = selected else {
        return;
    };

    let mut definitions = egui::FontDefinitions::default();
    definitions.font_data.insert(
        font_name.clone(),
        Arc::new(egui::FontData::from_owned(font_bytes)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        definitions.families.entry(family).or_default().insert(0, font_name.clone());
    }
    ctx.set_fonts(definitions);
}

fn draw_status_indicator(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, color);
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(12.0, 10.0);
    style.spacing.button_padding = egui::vec2(15.0, 10.0);
    style.spacing.interact_size = egui::vec2(38.0, 38.0);
    style.spacing.indent = 22.0;

    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    if dark {
        visuals.panel_fill = egui::Color32::from_rgb(12, 17, 26);
        visuals.window_fill = egui::Color32::from_rgb(20, 27, 39);
        visuals.extreme_bg_color = egui::Color32::from_rgb(8, 12, 19);
        visuals.faint_bg_color = egui::Color32::from_rgb(24, 33, 47);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(20, 29, 42);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(31, 43, 60);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(43, 61, 84);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(34, 122, 214);
        visuals.selection.bg_fill = egui::Color32::from_rgb(33, 112, 195);
        visuals.hyperlink_color = egui::Color32::from_rgb(117, 190, 255);
    } else {
        visuals.panel_fill = egui::Color32::from_rgb(239, 244, 250);
        visuals.window_fill = egui::Color32::from_rgb(250, 252, 255);
        visuals.extreme_bg_color = egui::Color32::WHITE;
        visuals.faint_bg_color = egui::Color32::from_rgb(230, 237, 247);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(247, 250, 254);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(229, 237, 247);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(214, 228, 245);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(38, 119, 210);
        visuals.selection.bg_fill = egui::Color32::from_rgb(60, 137, 218);
        visuals.hyperlink_color = egui::Color32::from_rgb(18, 91, 174);
    }

    style.visuals = visuals;
    ctx.set_style(style);
}

pub struct App {
    fps: u32,
    quality: u8,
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
    language: Language,
    dark_theme: bool,
    fonts_installed: bool,
}

impl App {
    pub fn new() -> Self {
        let (language, dark_theme, fps, quality, output) = load_preferences();
        let encoders = available_video_encoders().unwrap_or_default();
        let encoder = encoders
            .iter()
            .find(|value| value.as_str() == NATIVE_MEDIA_FOUNDATION)
            .or_else(|| encoders.iter().find(|value| value.as_str() == "h264_nvenc"))
            .or_else(|| encoders.iter().find(|value| value.as_str() == "h264_amf"))
            .or_else(|| encoders.iter().find(|value| value.as_str() == "h264_qsv"))
            .or_else(|| encoders.iter().find(|value| value.as_str() == "libx264"))
            .or_else(|| encoders.first())
            .cloned()
            .unwrap_or_default();

        let mut app = Self {
            fps,
            quality,
            output,
            encoder,
            encoders,
            backend: CaptureBackend::WindowsGraphicsCapture,
            target_is_window: false,
            monitor_index: 0,
            window_index: 0,
            monitors: Vec::new(),
            windows: Vec::new(),
            session: None,
            stopping: false,
            status: String::new(),
            size_label: String::new(),
            language,
            dark_theme,
            fonts_installed: false,
        };
        app.status = tr(language, "Готово к записи", "Ready to record").to_string();
        app.size_label = tr(language, "Источник не выбран", "No capture target selected").to_string();
        app.refresh_targets();
        app
    }

    fn save_preferences(&self) {
        save_preferences(self.language, self.dark_theme, self.fps, self.quality, &self.output);
    }

    fn encoder_quality(&self) -> u8 {
        // UI uses the intuitive 50–100 scale; lower codec quantizer is higher quality.
        28 - ((self.quality.saturating_sub(50) as u16 * 14) / 50) as u8
    }

    fn refresh_targets(&mut self) {
        match capture::enumerate_monitors() {
            Ok(monitors) => {
                self.monitors = monitors;
                self.monitor_index = self.monitor_index.min(self.monitors.len().saturating_sub(1));
            }
            Err(error) => {
                self.status = format!(
                    "{}: {error}",
                    tr(self.language, "Не удалось получить список мониторов", "Could not enumerate monitors")
                );
            }
        }
        match capture::enumerate_windows() {
            Ok(windows) => {
                self.windows = windows;
                self.window_index = self.window_index.min(self.windows.len().saturating_sub(1));
            }
            Err(error) => {
                self.status = format!(
                    "{}: {error}",
                    tr(self.language, "Не удалось получить список окон", "Could not enumerate windows")
                );
            }
        }
    }

    fn selected_target(&self) -> CaptureTarget {
        if self.target_is_window && self.backend == CaptureBackend::WindowsGraphicsCapture {
            CaptureTarget::Window(self.window_index)
        } else {
            CaptureTarget::Monitor(self.monitor_index)
        }
    }

    fn ensure_compatible_encoder(&mut self) -> bool {
        let output_is_mp4 = PathBuf::from(self.output.trim())
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("mp4"));
        let native_is_compatible = self.encoder == NATIVE_MEDIA_FOUNDATION
            && self.backend == CaptureBackend::WindowsGraphicsCapture
            && output_is_mp4;

        if native_is_compatible || self.encoder != NATIVE_MEDIA_FOUNDATION {
            return true;
        }

        if let Some(fallback) = self.encoders.iter().find(|value| value.as_str() != NATIVE_MEDIA_FOUNDATION) {
            self.encoder = fallback.clone();
            true
        } else {
            self.status = tr(
                self.language,
                "Для MKV и DXGI/GDI нужен FFmpeg-кодировщик. Выбери MP4 + Windows Graphics Capture.",
                "MKV and DXGI/GDI require an FFmpeg encoder. Choose MP4 with Windows Graphics Capture.",
            ).to_string();
            false
        }
    }

    fn start_recording(&mut self) {
        if !self.ensure_compatible_encoder() {
            return;
        }

        let request = CaptureRequest {
            backend: self.backend,
            target: self.selected_target(),
            output: PathBuf::from(self.output.trim()),
            fps: self.fps,
            quality: self.encoder_quality(),
            encoder: self.encoder.clone(),
        };
        match capture::start_capture(request) {
            Ok(session) => {
                self.session = Some(session);
                self.stopping = false;
                self.size_label = tr(self.language, "Подготовка устройства захвата…", "Preparing capture device…").into();
                self.status = tr(self.language, "Запуск записи…", "Starting recording…").into();
            }
            Err(error) => {
                self.status = format!("{}: {error}", tr(self.language, "Не удалось начать запись", "Could not start recording"));
            }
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
                            _ => tr(self.language, "Размер рабочего стола определён FFmpeg", "Desktop size detected by FFmpeg").into(),
                        };
                        self.status = tr(self.language, "Идёт запись", "Recording").into();
                    }
                    CaptureEvent::Finished(_) => {
                        self.status = tr(self.language, "Запись успешно сохранена", "Recording saved successfully").into();
                        self.stopping = false;
                        finished = true;
                    }
                    CaptureEvent::Failed(error) => {
                        self.status = format!("{}: {error}", tr(self.language, "Ошибка записи", "Recording failed"));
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

    fn encoder_label(&self) -> &'static str {
        match self.encoder.as_str() {
            "windows-mf" => tr(self.language, "Windows Media Foundation (GPU)", "Windows Media Foundation (GPU)"),
            "h264_nvenc" => "NVIDIA NVENC H.264",
            "h264_amf" => "AMD AMF H.264",
            "h264_qsv" => "Intel Quick Sync H.264",
            "h264_mf" => "FFmpeg Media Foundation H.264",
            "libx264" => "x264 (CPU)",
            _ => tr(self.language, "Кодировщик не выбран", "No encoder selected"),
        }
    }

    fn backend_label(&self, backend: CaptureBackend) -> &'static str {
        match backend {
            CaptureBackend::WindowsGraphicsCapture => tr(self.language, "Windows Graphics Capture", "Windows Graphics Capture"),
            CaptureBackend::DxgiDesktopDuplication => tr(self.language, "DXGI Desktop Duplication", "DXGI Desktop Duplication"),
            CaptureBackend::GdiFallback => tr(self.language, "Совместимость GDI", "GDI compatibility"),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_recording(ctx);
        if !self.fonts_installed {
            install_system_font(ctx);
            self.fonts_installed = true;
        }
        apply_theme(ctx, self.dark_theme);

        let was_language = self.language;
        let was_theme = self.dark_theme;
        let was_fps = self.fps;
        let was_quality = self.quality;
        let was_output = self.output.clone();

        let recording = self.session.is_some();
        let mut start_clicked = false;
        let mut stop_clicked = false;
        let mut refresh_clicked = false;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("RustCapture").size(30.0).strong());
                    ui.label(egui::RichText::new(tr(
                        self.language,
                        "Профессиональная запись экрана и игр",
                        "Native Windows screen and game recorder",
                    )).color(ui.visuals().weak_text_color()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr(
                        self.language,
                        if self.dark_theme { "Светлая тема" } else { "Тёмная тема" },
                        if self.dark_theme { "Light theme" } else { "Dark theme" },
                    )).on_hover_text(tr(self.language, "Переключить оформление", "Switch appearance")).clicked() {
                        self.dark_theme = !self.dark_theme;
                    }
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(match self.language {
                            Language::Russian => "Русский",
                            Language::English => "English",
                        })
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.language, Language::Russian, "Русский");
                            ui.selectable_value(&mut self.language, Language::English, "English");
                        });
                });
            });
            ui.add_space(16.0);

            ui.horizontal(|ui| {
                let badge_color = if recording {
                    egui::Color32::from_rgb(235, 82, 91)
                } else {
                    egui::Color32::from_rgb(64, 174, 123)
                };
                draw_status_indicator(ui, badge_color);
                ui.label(egui::RichText::new(&self.status).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!(
                        "{} · {} FPS",
                        tr(self.language, "Выходной режим", "Output mode"),
                        self.fps
                    ));
                });
            });

            ui.add_space(14.0);
            ui.columns(2, |columns| {
                columns[0].group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.heading(tr(self.language, "Источник захвата", "Capture source"));
                    ui.label(egui::RichText::new(tr(
                        self.language,
                        "Выбери технологию и то, что нужно записать.",
                        "Choose the capture API and the target to record.",
                    )).color(ui.visuals().weak_text_color()));
                    ui.add_space(8.0);

                    ui.label(tr(self.language, "Технология захвата", "Capture API"));
                    ui.add_enabled_ui(!recording, |ui| {
                        egui::ComboBox::from_id_salt("capture_backend")
                            .selected_text(self.backend_label(self.backend))
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for backend in CaptureBackend::ALL {
                                    let label = self.backend_label(backend);
                                    ui.selectable_value(&mut self.backend, backend, label);
                                }
                            });
                    });

                    ui.add_space(8.0);
                    ui.label(tr(self.language, "Тип источника", "Capture target"));
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.target_is_window,
                                false,
                                tr(self.language, "Монитор", "Monitor"),
                            );
                            if self.backend == CaptureBackend::WindowsGraphicsCapture {
                                ui.selectable_value(
                                    &mut self.target_is_window,
                                    true,
                                    tr(self.language, "Окно", "Window"),
                                );
                            }
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(tr(self.language, "Устройство", "Device"));
                    ui.add_enabled_ui(!recording, |ui| {
                        if self.target_is_window && self.backend == CaptureBackend::WindowsGraphicsCapture {
                            let selected = self.windows.get(self.window_index)
                                .map(|window| format!("{} ({} × {})", window.title, window.width, window.height))
                                .unwrap_or_else(|| tr(self.language, "Окна не найдены", "No windows found").into());
                            egui::ComboBox::from_id_salt("window_target")
                                .selected_text(selected)
                                .width(ui.available_width())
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
                                .unwrap_or_else(|| tr(self.language, "Мониторы не найдены", "No monitors found").into());
                            egui::ComboBox::from_id_salt("monitor_target")
                                .selected_text(selected)
                                .width(ui.available_width())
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

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.weak(tr(self.language, "Целевой FPS", "Target FPS"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{} FPS", self.fps)).strong());
                        });
                    });
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.add(egui::Slider::new(&mut self.fps, 30..=144).show_value(false));
                    });
                });

                columns[1].group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.heading(tr(self.language, "Качество и кодирование", "Quality & encoding"));
                    ui.label(egui::RichText::new(tr(
                        self.language,
                        "Настрой параметры изображения и кодировщик.",
                        "Tune image quality and the video encoder.",
                    )).color(ui.visuals().weak_text_color()));
                    ui.add_space(8.0);

                    ui.label(tr(self.language, "Видеокодировщик", "Video encoder"));
                    ui.add_enabled_ui(!recording, |ui| {
                        egui::ComboBox::from_id_salt("video_encoder")
                            .selected_text(self.encoder_label())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for encoder in &self.encoders {
                                    let label = match encoder.as_str() {
                                        "windows-mf" => "Windows Media Foundation (GPU)",
                                        "h264_nvenc" => "NVIDIA NVENC H.264",
                                        "h264_amf" => "AMD AMF H.264",
                                        "h264_qsv" => "Intel Quick Sync H.264",
                                        "h264_mf" => "FFmpeg Media Foundation H.264",
                                        "libx264" => "x264 (CPU)",
                                        _ => encoder,
                                    };
                                    ui.selectable_value(&mut self.encoder, encoder.clone(), label);
                                }
                            });
                    });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.weak(tr(self.language, "Качество изображения", "Image quality"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{}%", self.quality)).strong());
                        });
                    });
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.add(egui::Slider::new(&mut self.quality, 50..=100).show_value(false));
                    });
                    ui.weak(tr(
                        self.language,
                        "Чем выше качество, тем больше размер файла.",
                        "Higher quality produces larger files.",
                    ));

                    ui.add_space(8.0);
                    let estimated = match self.quality {
                        95..=100 => tr(self.language, "Максимальное", "Maximum"),
                        85..=94 => tr(self.language, "Очень высокое", "Very high"),
                        70..=84 => tr(self.language, "Высокое", "High"),
                        60..=69 => tr(self.language, "Сбалансированное", "Balanced"),
                        _ => tr(self.language, "Экономия места", "Space saving"),
                    };
                    ui.horizontal(|ui| {
                        ui.weak(tr(self.language, "Профиль", "Profile"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.colored_label(egui::Color32::from_rgb(70, 165, 230), estimated);
                        });
                    });
                });
            });

            ui.add_space(14.0);
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.heading(tr(self.language, "Файл записи", "Recording file"));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(tr(self.language, "Путь", "Output path"));
                    ui.add_enabled_ui(!recording, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.output).desired_width(f32::INFINITY));
                    });
                });
                ui.weak(tr(
                    self.language,
                    "Поддерживаются MP4 и MKV. WGC + MP4 использует прямую передачу Direct3D в Media Foundation.",
                    "MP4 and MKV are supported. WGC + MP4 uses a direct Direct3D-to-Media Foundation path.",
                ));
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!recording, egui::Button::new(tr(
                    self.language,
                    "Обновить устройства",
                    "Refresh devices",
                ))).clicked() {
                    refresh_clicked = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if recording {
                        stop_clicked = ui.add_enabled(
                            !self.stopping,
                            egui::Button::new(egui::RichText::new(tr(self.language, "Остановить запись", "Stop recording")).strong()),
                        ).clicked();
                    } else {
                        start_clicked = ui.add_enabled(
                            !self.encoder.is_empty(),
                            egui::Button::new(egui::RichText::new(tr(self.language, "Начать запись", "Start recording")).strong())
                                .min_size(egui::vec2(190.0, 46.0)),
                        ).clicked();
                    }
                });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.weak(tr(self.language, "Состояние", "Status"));
                ui.label(egui::RichText::new(&self.status).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!(
                        "{}: {}",
                        tr(self.language, "Разрешение", "Resolution"),
                        self.size_label
                    ));
                });
            });
            ui.add_space(4.0);
            ui.small(tr(
                self.language,
                "Совет: для наилучшей плавности используй Windows Graphics Capture, MP4 и аппаратный H.264-кодировщик.",
                "Tip: for the smoothest recording, use Windows Graphics Capture, MP4 and a hardware H.264 encoder.",
            ));
        });

        if was_language != self.language
            || was_theme != self.dark_theme
            || was_fps != self.fps
            || was_quality != self.quality
            || was_output != self.output
        {
            self.save_preferences();
        }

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
                self.status = tr(self.language, "Сохранение и завершение файла…", "Finalizing recording…").into();
            }
        }
    }
}
