use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, Sender},
    thread::JoinHandle,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureBackend {
    WindowsGraphicsCapture,
    DxgiDesktopDuplication,
    GdiFallback,
}

impl CaptureBackend {
    pub const ALL: [Self; 3] = [
        Self::WindowsGraphicsCapture,
        Self::DxgiDesktopDuplication,
        Self::GdiFallback,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsGraphicsCapture => "Windows Graphics Capture",
            Self::DxgiDesktopDuplication => "DXGI Desktop Duplication",
            Self::GdiFallback => "GDI compatibility fallback",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureTarget {
    Monitor(usize),
    Window(usize),
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub index: usize,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct CaptureRequest {
    pub backend: CaptureBackend,
    pub target: CaptureTarget,
    pub output: PathBuf,
    pub fps: u32,
    pub quality: u8,
    pub encoder: String,
}

#[derive(Debug)]
pub enum CaptureEvent {
    Started { width: Option<u32>, height: Option<u32> },
    Finished(String),
    Failed(String),
}

pub struct CaptureSession {
    stop_sender: Sender<()>,
    event_receiver: Receiver<CaptureEvent>,
    worker: Option<JoinHandle<()>>,
}

impl CaptureSession {
    pub(super) fn new(
        stop_sender: Sender<()>,
        event_receiver: Receiver<CaptureEvent>,
        worker: JoinHandle<()>,
    ) -> Self {
        Self {
            stop_sender,
            event_receiver,
            worker: Some(worker),
        }
    }

    pub fn request_stop(&self) {
        let _ = self.stop_sender.send(());
    }

    pub fn drain_events(&self) -> Vec<CaptureEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.event_receiver.try_recv() {
            events.push(event);
        }
        events
    }

    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn join(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        let _ = self.stop_sender.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{enumerate_monitors, enumerate_windows, start_capture};

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>, String> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
pub fn enumerate_windows() -> Result<Vec<WindowInfo>, String> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
pub fn start_capture(_request: CaptureRequest) -> Result<CaptureSession, String> {
    Err("Native capture is available only on Windows".into())
}
