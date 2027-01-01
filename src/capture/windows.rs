use super::{
    CaptureBackend, CaptureEvent, CaptureRequest, CaptureSession, CaptureTarget, MonitorInfo, WindowInfo,
};
use crate::recording::{available_video_encoders, estimate_bitrate, Recorder, NATIVE_MEDIA_FOUNDATION};
use std::{
    error::Error,
    io,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType},
    dxgi_duplication_api::{DxgiDuplicationApi, DxgiDuplicationFormat, Error as DxgiError},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
        UnsupportedOptionPolicy,
    },
    window::Window,
};

type CaptureError = Box<dyn Error + Send + Sync>;

pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>, String> {
    Monitor::enumerate()
        .map_err(|error| error.to_string())
        .map(|monitors| {
            monitors
                .into_iter()
                .enumerate()
                .filter_map(|(index, monitor)| {
                    Some(MonitorInfo {
                        index,
                        name: monitor.name().ok().filter(|name| !name.is_empty())
                            .unwrap_or_else(|| format!("Display {}", index + 1)),
                        width: monitor.width().ok()?,
                        height: monitor.height().ok()?,
                        refresh_rate: monitor.refresh_rate().unwrap_or(0),
                    })
                })
                .collect()
        })
}

fn capturable_windows() -> Result<Vec<(Window, WindowInfo)>, String> {
    let windows = Window::enumerate().map_err(|error| error.to_string())?;
    Ok(windows
        .into_iter()
        .filter(|window| window.is_valid())
        .filter_map(|window| {
            let title = window.title().ok()?;
            if title.trim().is_empty() || title == "RustCapture" {
                return None;
            }
            let width = window.width().ok()?;
            let height = window.height().ok()?;
            if width <= 0 || height <= 0 {
                return None;
            }
            Some((
                window,
                WindowInfo {
                    index: 0,
                    title,
                    width: width as u32,
                    height: height as u32,
                },
            ))
        })
        .enumerate()
        .map(|(index, (window, mut info))| {
            info.index = index;
            (window, info)
        })
        .collect())
}

pub fn enumerate_windows() -> Result<Vec<WindowInfo>, String> {
    capturable_windows().map(|windows| windows.into_iter().map(|(_, info)| info).collect())
}

pub fn start_capture(request: CaptureRequest) -> Result<CaptureSession, String> {
    if !(1..=144).contains(&request.fps) {
        return Err("FPS must be between 1 and 144".into());
    }
    if !matches!(
        request.output.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("mp4" | "mkv")
    ) {
        return Err("Choose an MP4 or MKV output file".into());
    }
    if request.output.exists() {
        return Err("Output file already exists. Choose a new filename".into());
    }
    let parent = request.output.parent().filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err("The selected output folder does not exist".into());
    }
    if !available_video_encoders().map_err(|error| error.to_string())?.contains(&request.encoder) {
        return Err(format!("Encoder {} is not available on this system", request.encoder));
    }
    let extension = request.output.extension().and_then(|value| value.to_str()).unwrap_or_default();
    if request.encoder == NATIVE_MEDIA_FOUNDATION
        && (request.backend != CaptureBackend::WindowsGraphicsCapture || !extension.eq_ignore_ascii_case("mp4"))
    {
        return Err("The native Direct3D / Media Foundation encoder is available for WGC recordings in MP4 format. Choose an FFmpeg encoder for MKV or DXGI/GDI.".into());
    }

    if request.backend == CaptureBackend::DxgiDesktopDuplication
        && !matches!(request.target, CaptureTarget::Monitor(_))
    {
        return Err("DXGI Desktop Duplication captures monitors, not individual windows".into());
    }

    let (stop_sender, stop_receiver) = mpsc::channel();
    let (event_sender, event_receiver) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("rustcapture-session".into())
        .spawn(move || {
            let result = match request.backend {
                CaptureBackend::WindowsGraphicsCapture => run_wgc(request, stop_receiver, &event_sender),
                CaptureBackend::DxgiDesktopDuplication => run_dxgi(request, stop_receiver, &event_sender),
                CaptureBackend::GdiFallback => run_gdi(request, stop_receiver, &event_sender),
            };
            match result {
                Ok(()) => {
                    let _ = event_sender.send(CaptureEvent::Finished("Recording finalized successfully".into()));
                }
                Err(error) => {
                    let _ = event_sender.send(CaptureEvent::Failed(error));
                }
            }
        })
        .map_err(|error| error.to_string())?;

    Ok(CaptureSession::new(stop_sender, event_receiver, worker))
}

struct WgcFlags {
    latest_frame: Arc<Mutex<Vec<u8>>>,
    frame_ready: Arc<AtomicBool>,
}

struct WgcNativeFlags {
    output: std::path::PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    quality: u8,
    finish_error: Arc<Mutex<Option<String>>>,
}

struct WgcNativeHandler {
    encoder: Option<VideoEncoder>,
    finish_error: Arc<Mutex<Option<String>>>,
}

impl GraphicsCaptureApiHandler for WgcNativeHandler {
    type Flags = WgcNativeFlags;
    type Error = CaptureError;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let flags = context.flags;
        let video = VideoSettingsBuilder::new(flags.width, flags.height)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(estimate_bitrate(flags.width, flags.height, flags.fps, flags.quality))
            .frame_rate(flags.fps);
        let encoder = VideoEncoder::new(
            video,
            AudioSettingsBuilder::default().disabled(true),
            ContainerSettingsBuilder::default(),
            &flags.output,
        )?;
        Ok(Self {
            encoder: Some(encoder),
            finish_error: flags.finish_error,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let encoder = self.encoder.as_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "Media Foundation encoder is already finalized")
        })?;
        encoder.send_frame(frame)?;
        Ok(())
    }
}

impl Drop for WgcNativeHandler {
    fn drop(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            if let Err(error) = encoder.finish() {
                if let Ok(mut slot) = self.finish_error.lock() {
                    *slot = Some(format!("Media Foundation finalization failed: {error}"));
                }
            }
        }
    }
}


struct WgcHandler {
    latest_frame: Arc<Mutex<Vec<u8>>>,
    frame_ready: Arc<AtomicBool>,
    scratch: Vec<u8>,
}

impl GraphicsCaptureApiHandler for WgcHandler {
    type Flags = WgcFlags;
    type Error = CaptureError;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            latest_frame: context.flags.latest_frame,
            frame_ready: context.flags.frame_ready,
            scratch: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let buffer = frame.buffer()?;
        let pixels = buffer.as_nopadding_buffer(&mut self.scratch);
        let mut latest = self.latest_frame.lock().map_err(|_| {
            io::Error::new(io::ErrorKind::Other, "WGC latest-frame buffer lock was poisoned")
        })?;
        if latest.len() != pixels.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The captured window changed size. Stop and start recording again",
            )
            .into());
        }
        latest.copy_from_slice(pixels);
        self.frame_ready.store(true, Ordering::Release);
        Ok(())
    }
}

fn run_wgc_native(
    request: CaptureRequest,
    item: GraphicsCaptureItemType,
    width: u32,
    height: u32,
    stop_receiver: Receiver<()>,
    events: &Sender<CaptureEvent>,
) -> Result<(), String> {
    let output_path = request.output.clone();
    let finish_error = Arc::new(Mutex::new(None));
    let settings = Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Custom(Duration::from_secs_f64(1.0 / request.fps as f64)),
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        WgcNativeFlags {
            output: request.output,
            width,
            height,
            fps: request.fps,
            quality: request.quality,
            finish_error: Arc::clone(&finish_error),
        },
    )
    .unsupported_option_policy(UnsupportedOptionPolicy::Skip);

    let mut control = Some(
        WgcNativeHandler::start_free_threaded(settings).map_err(|error| error.to_string())?
    );
    let _ = events.send(CaptureEvent::Started {
        width: Some(width),
        height: Some(height),
    });

    let mut capture_error = None;
    loop {
        if control.as_ref().is_some_and(|capture| capture.is_finished()) {
            if let Some(capture) = control.take() {
                if let Err(error) = capture.wait() {
                    capture_error = Some(format!("Windows Graphics Capture stopped: {error}"));
                }
            }
            break;
        }

        match stop_receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(capture) = control.take() {
                    if let Err(error) = capture.stop() {
                        capture_error = Some(format!("Could not stop WGC session: {error}"));
                    }
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    drop(control);
    if let Some(error) = capture_error {
        return Err(error);
    }
    if let Some(error) = finish_error.lock().map_err(|_| "Media Foundation error lock was poisoned".to_string())?.take() {
        return Err(error);
    }
    crate::recording::finalize_mp4(&output_path).map_err(|error| {
        format!(
            "MP4 was recorded but failed its compatibility/decoding check. The original file was kept at '{}': {error}",
            output_path.display()
        )
    })?;
    Ok(())
}

fn run_wgc(
    request: CaptureRequest,
    stop_receiver: Receiver<()>,
    events: &Sender<CaptureEvent>,
) -> Result<(), String> {
    let (item, width, height) = match request.target {
        CaptureTarget::Monitor(index) => {
            let monitor = Monitor::from_index(index + 1).map_err(|error| error.to_string())?;
            let width = monitor.width().map_err(|error| error.to_string())?;
            let height = monitor.height().map_err(|error| error.to_string())?;
            let item: GraphicsCaptureItemType = monitor.try_into()
                .map_err(|_| "Could not create a Windows Graphics Capture monitor item".to_string())?;
            (item, width, height)
        }
        CaptureTarget::Window(index) => {
            let (window, info) = capturable_windows()?
                .into_iter()
                .find(|(_, info)| info.index == index)
                .ok_or_else(|| "The selected window is no longer available".to_string())?;
            let item: GraphicsCaptureItemType = window.try_into()
                .map_err(|_| "Could not create a Windows Graphics Capture window item".to_string())?;
            (item, info.width, info.height)
        }
    };

    if request.encoder == NATIVE_MEDIA_FOUNDATION {
        return run_wgc_native(request, item, width, height, stop_receiver, events);
    }

    let mut recorder = Some(
        Recorder::start_raw(
            &request.output, width, height, request.fps, &request.encoder, request.quality,
        )
        .map_err(|error| error.to_string())?
    );
    let latest_frame = Arc::new(Mutex::new(vec![0_u8; width as usize * height as usize * 4]));
    let frame_ready = Arc::new(AtomicBool::new(false));
    let settings = Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        WgcFlags {
            latest_frame: Arc::clone(&latest_frame),
            frame_ready: Arc::clone(&frame_ready),
        },
    )
    .unsupported_option_policy(UnsupportedOptionPolicy::Skip);

    let mut control = Some(
        WgcHandler::start_free_threaded(settings).map_err(|error| error.to_string())?
    );
    let _ = events.send(CaptureEvent::Started {
        width: Some(width),
        height: Some(height),
    });

    let interval = Duration::from_secs_f64(1.0 / request.fps as f64);
    let mut next_frame = Instant::now();
    let mut snapshot = vec![0_u8; width as usize * height as usize * 4];
    let mut capture_error = None;

    loop {
        if control.as_ref().is_some_and(|capture| capture.is_finished()) {
            if let Some(capture) = control.take() {
                if let Err(error) = capture.wait() {
                    capture_error = Some(format!("Windows Graphics Capture stopped: {error}"));
                }
            }
            break;
        }

        match stop_receiver.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(capture) = control.take() {
                    if let Err(error) = capture.stop() {
                        capture_error = Some(format!("Could not stop WGC session: {error}"));
                    }
                }
                break;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }

        let now = Instant::now();
        if frame_ready.load(Ordering::Acquire) && now >= next_frame {
            {
                let latest = latest_frame.lock().map_err(|_| "WGC frame lock was poisoned".to_string())?;
                snapshot.copy_from_slice(&latest);
            }
            if let Err(error) = write_scheduled_frame(&mut recorder, &snapshot, width, height) {
                capture_error = Some(error);
                if let Some(capture) = control.take() {
                    let _ = capture.stop();
                }
                break;
            }
            next_frame += interval;
            if next_frame <= now {
                next_frame = now + interval;
            }
        }

        let wait = next_frame.saturating_duration_since(Instant::now()).min(Duration::from_millis(10));
        match stop_receiver.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(capture) = control.take() {
                    if let Err(error) = capture.stop() {
                        capture_error = Some(format!("Could not stop WGC session: {error}"));
                    }
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    let finish_result = recorder
        .take()
        .ok_or_else(|| "Recording pipeline was already closed".to_string())?
        .finish()
        .map_err(|error| error.to_string());
    if let Some(error) = capture_error {
        return Err(error);
    }
    finish_result.map(|_| ())
}

fn write_scheduled_frame(
    recorder: &mut Option<Recorder>,
    pixels: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    recorder
        .as_mut()
        .ok_or_else(|| "Recording pipeline is already closed".to_string())?
        .write_frame(pixels, width, height)
        .map_err(|error| error.to_string())
}

fn run_dxgi(
    request: CaptureRequest,
    stop_receiver: Receiver<()>,
    events: &Sender<CaptureEvent>,
) -> Result<(), String> {
    let CaptureTarget::Monitor(index) = request.target else {
        return Err("DXGI Desktop Duplication requires a monitor target".into());
    };
    let monitor = Monitor::from_index(index + 1).map_err(|error| error.to_string())?;
    let mut duplication = DxgiDuplicationApi::new_options(monitor, &[DxgiDuplicationFormat::Bgra8])
        .map_err(|error| error.to_string())?;
    let width = duplication.width();
    let height = duplication.height();
    let mut recorder = Recorder::start_raw(
        &request.output, width, height, request.fps, &request.encoder, request.quality,
    ).map_err(|error| error.to_string())?;
    let _ = events.send(CaptureEvent::Started {
        width: Some(width),
        height: Some(height),
    });

    let interval = Duration::from_secs_f64(1.0 / request.fps as f64);
    let mut next_frame = Instant::now();
    let mut latest = vec![0_u8; width as usize * height as usize * 4];
    let mut scratch = Vec::new();
    let mut frame_ready = false;

    loop {
        match stop_receiver.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => break,
            Err(mpsc::TryRecvError::Empty) => {}
        }

        let timeout = next_frame
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(10));
        let timeout_ms = timeout.as_millis().clamp(1, 10) as u32;
        match duplication.acquire_next_frame(timeout_ms) {
            Ok(mut frame) => {
                if frame.width() != width || frame.height() != height {
                    return Err("Monitor resolution changed. Restart the recording to apply the new size".into());
                }
                // DXGI may initially return metadata-only frames whose texture contents
                // are undefined. Never map or encode these empty presents.
                if unsafe { frame.frame_info().LastPresentTime.QuadPart != 0 } {
                    let buffer = frame.buffer().map_err(|error| error.to_string())?;
                    let pixels = buffer.as_nopadding_buffer(&mut scratch);
                    if pixels.len() != latest.len() {
                        return Err("DXGI returned a frame with an unexpected pixel buffer size".into());
                    }
                    latest.copy_from_slice(pixels);
                    frame_ready = true;
                }
            }
            Err(DxgiError::Timeout) => {}
            Err(DxgiError::AccessLost) => {
                duplication = duplication.recreate().map_err(|error| {
                    format!("DXGI duplication could not be recreated after display change: {error}")
                })?;
                if duplication.width() != width || duplication.height() != height {
                    return Err("Monitor resolution changed. Restart the recording to apply the new size".into());
                }
            }
            Err(error) => return Err(format!("DXGI capture failed: {error}")),
        }

        let now = Instant::now();
        if frame_ready && now >= next_frame {
            recorder.write_frame(&latest, width, height)
                .map_err(|error| error.to_string())?;
            next_frame += interval;
            if next_frame <= now {
                next_frame = now + interval;
            }
        }
    }

    recorder.finish().map_err(|error| error.to_string())?;
    Ok(())
}

fn run_gdi(
    request: CaptureRequest,
    stop_receiver: Receiver<()>,
    events: &Sender<CaptureEvent>,
) -> Result<(), String> {
    if !matches!(request.target, CaptureTarget::Monitor(_)) {
        return Err("GDI fallback records the full desktop; choose a monitor target".into());
    }
    let mut recorder = Recorder::start_gdi(&request.output, request.fps, &request.encoder, request.quality)
        .map_err(|error| error.to_string())?;
    let _ = events.send(CaptureEvent::Started {
        width: None,
        height: None,
    });

    loop {
        if recorder.try_wait().map_err(|error| error.to_string())?.is_some() {
            return recorder.finish().map(|_| ()).map_err(|error| error.to_string());
        }
        match stop_receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    recorder.finish().map_err(|error| error.to_string())?;
    Ok(())
}
