use std::{
    collections::VecDeque,
    ffi::OsStr,
    io::{self, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

const SUPPORTED_ENCODERS: [&str; 4] = ["libx264", "h264_nvenc", "h264_amf", "h264_qsv"];
const STDERR_TAIL_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputMode {
    RawBgra,
    GdiDesktop,
}

/// FFmpeg process used by the capture workers. Stderr is drained on a reader thread.
pub struct Recorder {
    child: Child,
    input: Option<ChildStdin>,
    mode: InputMode,
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
    stderr_reader: Option<JoinHandle<()>>,
}

impl Recorder {
    pub fn start_raw(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        encoder: &str,
    ) -> io::Result<Self> {
        validate_output(path, fps, encoder)?;
        if width == 0 || height == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Capture size cannot be zero"));
        }

        let mut command = ffmpeg_base();
        command.args([
            "-f", "rawvideo",
            "-pixel_format", "bgra",
            "-video_size", &format!("{width}x{height}"),
            "-framerate", &fps.to_string(),
            "-i", "pipe:0",
            "-an",
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v", encoder,
            "-pix_fmt", "yuv420p",
        ]);
        add_container_options(&mut command, path);
        command.arg(path);
        Self::spawn(command, InputMode::RawBgra)
    }

    pub fn start_gdi(path: &Path, fps: u32, encoder: &str) -> io::Result<Self> {
        validate_output(path, fps, encoder)?;
        let mut command = ffmpeg_base();
        command.args([
            "-f", "gdigrab",
            "-framerate", &fps.to_string(),
            "-i", "desktop",
            "-an",
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v", encoder,
            "-pix_fmt", "yuv420p",
        ]);
        add_container_options(&mut command, path);
        command.arg(path);
        Self::spawn(command, InputMode::GdiDesktop)
    }

    fn spawn(mut command: Command, mode: InputMode) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }

        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let stderr = child.stderr.take().ok_or_else(|| {
            io::Error::new(io::ErrorKind::Other, "FFmpeg stderr pipe was not created")
        })?;
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_BYTES)));
        let tail_for_reader = Arc::clone(&stderr_tail);
        let stderr_reader = thread::Builder::new()
            .name("rustcapture-ffmpeg-stderr".into())
            .spawn(move || {
                let mut reader = stderr;
                let mut chunk = [0_u8; 4096];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => {
                            if let Ok(mut tail) = tail_for_reader.lock() {
                                tail.extend(&chunk[..count]);
                                while tail.len() > STDERR_TAIL_BYTES {
                                    tail.pop_front();
                                }
                            }
                        }
                    }
                }
            })?;

        if input.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::Other, "FFmpeg stdin pipe was not created"));
        }

        Ok(Self {
            child,
            input,
            mode,
            stderr_tail,
            stderr_reader: Some(stderr_reader),
        })
    }

    pub fn write_frame(&mut self, pixels: &[u8], width: u32, height: u32) -> io::Result<()> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Frame size overflow"))?;
        if pixels.len() != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Expected {expected} BGRA bytes, received {}", pixels.len()),
            ));
        }
        let input = self.input.as_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "Recording input is already closed")
        })?;
        input.write_all(pixels)
    }

    pub fn finish(mut self) -> io::Result<ExitStatus> {
        if self.mode == InputMode::GdiDesktop {
            if let Some(input) = self.input.as_mut() {
                let _ = input.write_all(b"q\n");
            }
        }
        self.input.take();
        let status = self.child.wait()?;
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
        if !status.success() {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                format!("FFmpeg exited with {status}: {}", self.stderr_message()),
            ));
        }
        Ok(status)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    fn stderr_message(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|tail| String::from_utf8_lossy(&tail.iter().copied().collect::<Vec<_>>()).trim().to_owned())
            .unwrap_or_else(|_| "Could not read FFmpeg diagnostics".into())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            if self.mode == InputMode::GdiDesktop {
                if let Some(input) = self.input.as_mut() {
                    let _ = input.write_all(b"q\n");
                }
            }
            self.input.take();
            let _ = self.child.wait();
        }
    }
}

fn ffmpeg_base() -> Command {
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", "-loglevel", "warning", "-nostats", "-n"]);
    command
}

fn add_container_options(command: &mut Command, path: &Path) {
    if path.extension().and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("mp4")) {
        command.args(["-movflags", "+faststart"]);
    }
}

fn validate_output(path: &Path, fps: u32, encoder: &str) -> io::Result<()> {
    if !(1..=144).contains(&fps) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "FPS must be between 1 and 144"));
    }
    if !SUPPORTED_ENCODERS.contains(&encoder) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Unsupported video encoder"));
    }
    let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default().to_ascii_lowercase();
    if extension != "mp4" && extension != "mkv" {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Output must use MP4 or MKV"));
    }
    if path.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Output file already exists"));
    }
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Output folder does not exist"));
    }
    Ok(())
}

/// Lists only supported encoders reported by the installed FFmpeg build.
/// Presence does not guarantee that the current GPU driver can initialize one.
pub fn available_video_encoders() -> io::Result<Vec<String>> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::new(
            io::ErrorKind::Other,
            format!("FFmpeg encoder query failed: {}", String::from_utf8_lossy(&output.stderr)),
        ));
    }

    let listing = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let available = parse_supported_encoders(&listing);

    if available.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No supported H.264 encoder was found in the installed FFmpeg build",
        ));
    }
    Ok(available)
}

fn parse_supported_encoders(listing: &str) -> Vec<String> {
    SUPPORTED_ENCODERS
        .iter()
        .filter(|encoder| {
            listing.lines().any(|line| line.split_whitespace().nth(1) == Some(**encoder))
        })
        .map(|encoder| (*encoder).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_encoder_name_without_matching_description_text() {
        let listing = concat!(
            " V..... libx264 H.264 / AVC encoder\\n",
            " V..... h264_nvenc NVIDIA NVENC H.264 encoder\\n",
            " V..... vendor_codec description mentions h264_amf but is not AMF\\n",
            " V..... h264_qsv Intel Quick Sync Video\\n",
        );
        assert_eq!(
            parse_supported_encoders(listing),
            vec!["libx264".to_string(), "h264_nvenc".to_string(), "h264_qsv".to_string()]
        );
    }

    #[test]
    fn rejects_invalid_fps() {
        let error = validate_output(Path::new("capture.mp4"), 0, "libx264").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_unknown_encoder() {
        let error = validate_output(Path::new("capture.mp4"), 60, "fake_encoder").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_non_video_extension() {
        let error = validate_output(Path::new("capture.txt"), 60, "libx264").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_existing_output() {
        let path = std::env::temp_dir().join(format!(
            "rustcapture-existing-{}.mp4",
            std::process::id()
        ));
        std::fs::write(&path, b"existing output").unwrap();

        let error = validate_output(&path, 60, "libx264").unwrap_err();

        std::fs::remove_file(&path).unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }
}
