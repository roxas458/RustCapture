use std::{
    collections::VecDeque,
    env,
    ffi::OsStr,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

pub const NATIVE_MEDIA_FOUNDATION: &str = "windows-mf";
const SUPPORTED_FFMPEG_ENCODERS: [&str; 5] = [
    "h264_nvenc",
    "h264_amf",
    "h264_qsv",
    "h264_mf",
    "libx264",
];
const STDERR_TAIL_BYTES: usize = 16 * 1024;
const FFMPEG_OVERRIDE_ENV: &str = "RUSTCAPTURE_FFMPEG";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputMode {
    RawBgra,
    GdiDesktop,
}

/// FFmpeg is the portable compatibility encoder for DXGI/GDI and MKV output.
/// The recommended WGC + MP4 path uses Media Foundation with Direct3D surfaces.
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
        quality: u8,
    ) -> io::Result<Self> {
        validate_output(path, fps, encoder)?;
        if width == 0 || height == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Capture size cannot be zero"));
        }
        if encoder == NATIVE_MEDIA_FOUNDATION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The native Media Foundation encoder consumes WGC Direct3D surfaces and cannot be used with the FFmpeg raw-video pipe.",
            ));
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
        ]);
        append_video_encoder_options(&mut command, encoder, width, height, fps, quality)?;
        add_container_options(&mut command, path);
        command.arg(path);
        Self::spawn(command, InputMode::RawBgra)
    }

    pub fn start_gdi(path: &Path, fps: u32, encoder: &str, quality: u8) -> io::Result<Self> {
        validate_output(path, fps, encoder)?;
        if encoder == NATIVE_MEDIA_FOUNDATION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The native Media Foundation encoder is only available for Windows Graphics Capture.",
            ));
        }

        let mut command = ffmpeg_base();
        command.args([
            "-f", "gdigrab",
            "-framerate", &fps.to_string(),
            "-i", "desktop",
            "-an",
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
        ]);
        append_video_encoder_options(&mut command, encoder, 1920, 1080, fps, quality)?;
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

        let mut child = command.spawn().map_err(ffmpeg_spawn_error)?;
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

pub fn estimate_bitrate(width: u32, height: u32, fps: u32, quality: u8) -> u32 {
    let quality = quality.clamp(14, 28) as u64;
    let pixels_per_second = width as u64 * height as u64 * fps as u64;
    (pixels_per_second.saturating_mul(22) / (10 * quality)).clamp(6_000_000, 80_000_000) as u32
}

fn append_video_encoder_options(
    command: &mut Command,
    encoder: &str,
    width: u32,
    height: u32,
    fps: u32,
    quality: u8,
) -> io::Result<()> {
    let quality = quality.clamp(14, 28);
    let bitrate = estimate_bitrate(width, height, fps, quality);
    let bitrate_text = bitrate.to_string();
    let maxrate_text = bitrate.saturating_mul(3).checked_div(2).unwrap_or(bitrate).to_string();
    let bufsize_text = bitrate.saturating_mul(3).to_string();
    let quality_text = quality.to_string();
    let gop_text = fps.saturating_mul(2).to_string();

    command.args(["-c:v", encoder, "-g", &gop_text, "-pix_fmt", "yuv420p"]);
    match encoder {
        "libx264" => {
            command.args([
                "-preset", "veryfast",
                "-tune", "zerolatency",
                "-crf", &quality_text,
                "-threads", "0",
            ]);
        }
        "h264_nvenc" => {
            command.args([
                "-preset", "p5",
                "-tune", "hq",
                "-rc", "vbr",
                "-cq", &quality_text,
                "-b:v", "0",
                "-spatial_aq", "1",
                "-temporal_aq", "1",
            ]);
        }
        "h264_amf" => {
            command.args([
                "-quality", "quality",
                "-rc", "cqp",
                "-qp_i", &quality_text,
                "-qp_p", &quality_text,
            ]);
        }
        "h264_qsv" => {
            command.args([
                "-preset", "medium",
                "-global_quality", &quality_text,
                "-look_ahead", "0",
            ]);
        }
        "h264_mf" => {
            command.args([
                "-b:v", &bitrate_text,
                "-maxrate", &maxrate_text,
                "-bufsize", &bufsize_text,
            ]);
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Unsupported FFmpeg H.264 encoder: {encoder}"),
            ));
        }
    }
    Ok(())
}

fn bundled_ffmpeg_path(executable_directory: &Path) -> PathBuf {
    executable_directory.join("ffmpeg").join("ffmpeg.exe")
}

fn resolve_ffmpeg_executable() -> PathBuf {
    if let Some(override_path) = env::var_os(FFMPEG_OVERRIDE_ENV) {
        return PathBuf::from(override_path);
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(executable_directory) = current_exe.parent() {
            let bundled = bundled_ffmpeg_path(executable_directory);
            if bundled.is_file() {
                return bundled;
            }

            let sibling = executable_directory.join("ffmpeg.exe");
            if sibling.is_file() {
                return sibling;
            }
        }
    }

    if cfg!(windows) {
        PathBuf::from("ffmpeg.exe")
    } else {
        PathBuf::from("ffmpeg")
    }
}

/// Repackages a Media Foundation MP4 without re-encoding, validates that at
/// least one video frame decodes, and atomically replaces the original file.
/// This normalizes the MP4 sample entry/index for broad player compatibility.
pub fn finalize_mp4(path: &Path) -> io::Result<()> {
    if !path.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "The MP4 recording file was not created"));
    }
    let metadata = fs::metadata(path)?;
    if metadata.len() < 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The MP4 recording is unexpectedly small"));
    }

    let parent = path.parent().filter(|value| !value.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let token = format!("{}-{nonce}", std::process::id());
    let temporary = parent.join(format!(".{file_name}.{token}.tmp.mp4"));
    let backup = parent.join(format!(".{file_name}.{token}.backup"));

    let mut remux = Command::new(resolve_ffmpeg_executable());
    remux.args([
        "-hide_banner", "-loglevel", "error", "-nostats", "-y",
        "-i",
    ]);
    remux.arg(path).args([
        "-map", "0:v:0",
        "-an",
        "-c:v", "copy",
        "-tag:v", "avc1",
        "-brand", "mp42",
        "-movflags", "+faststart",
    ]);
    remux.arg(&temporary);
    hide_console(&mut remux);

    let remux_output = remux.output().map_err(ffmpeg_spawn_error)?;
    if !remux_output.status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "FFmpeg could not normalize the MP4 container: {}",
                String::from_utf8_lossy(&remux_output.stderr).trim()
            ),
        ));
    }

    if !temporary.is_file() || fs::metadata(&temporary)?.len() < 1024 {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::new(io::ErrorKind::InvalidData, "MP4 normalization produced an empty file"));
    }

    let mut verify = Command::new(resolve_ffmpeg_executable());
    verify.args([
        "-hide_banner", "-loglevel", "error", "-xerror",
        "-i",
    ]);
    verify.arg(&temporary).args(["-map", "0:v:0", "-f", "framemd5", "-"]);
    hide_console(&mut verify);

    let verify_output = verify.output().map_err(ffmpeg_spawn_error)?;
    if !verify_output.status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "The saved MP4 failed its video decode check: {}",
                String::from_utf8_lossy(&verify_output.stderr).trim()
            ),
        ));
    }
    let has_decoded_frame = String::from_utf8_lossy(&verify_output.stdout)
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    if !has_decoded_frame {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The MP4 contains no decodable video frames"));
    }

    if let Err(error) = fs::rename(path, &backup) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::rename(&backup, path);
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    let _ = fs::remove_file(&backup);
    Ok(())
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}

fn ffmpeg_spawn_error(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::NotFound {
        io::Error::new(
            io::ErrorKind::NotFound,
            "FFmpeg was not found. The portable release must keep ffmpeg/ffmpeg.exe beside rustcapture.exe. For development, install FFmpeg on PATH or set RUSTCAPTURE_FFMPEG to its executable path.",
        )
    } else {
        error
    }
}

fn ffmpeg_base() -> Command {
    let mut command = Command::new(resolve_ffmpeg_executable());
    command.args(["-hide_banner", "-loglevel", "warning", "-nostats", "-n"]);
    command
}

fn add_container_options(command: &mut Command, path: &Path) {
    if path.extension().and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("mp4")) {
        command.args(["-movflags", "+faststart"]);
    }
}

pub fn validate_output(path: &Path, fps: u32, encoder: &str) -> io::Result<()> {
    if !(1..=144).contains(&fps) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "FPS must be between 1 and 144"));
    }
    if !SUPPORTED_FFMPEG_ENCODERS.contains(&encoder) && encoder != NATIVE_MEDIA_FOUNDATION {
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

/// Media Foundation runs independently of FFmpeg on Windows. The remaining choices
/// are encoder names discovered in the app's selected FFmpeg executable.
pub fn available_video_encoders() -> io::Result<Vec<String>> {
    let mut available = Vec::new();
    #[cfg(windows)]
    available.push(NATIVE_MEDIA_FOUNDATION.to_string());

    match Command::new(resolve_ffmpeg_executable())
        .args(["-hide_banner", "-encoders"])
        .output()
    {
        Ok(output) if output.status.success() => {
            let listing = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            available.extend(parse_supported_encoders(&listing));
        }
        Ok(output) => {
            if available.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::Other,
                    format!("FFmpeg encoder query failed: {}", String::from_utf8_lossy(&output.stderr)),
                ));
            }
        }
        Err(error) => {
            if available.is_empty() {
                return Err(ffmpeg_spawn_error(error));
            }
        }
    }

    available.dedup();
    if available.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No supported Windows Media Foundation or FFmpeg H.264 encoder was found",
        ));
    }
    Ok(available)
}

fn parse_supported_encoders(listing: &str) -> Vec<String> {
    SUPPORTED_FFMPEG_ENCODERS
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
            " V..... libx264 H.264 / AVC encoder\n",
            " V..... h264_nvenc NVIDIA NVENC H.264 encoder\n",
            " V..... vendor_codec description mentions h264_amf but is not AMF\n",
            " V..... h264_qsv Intel Quick Sync Video\n",
            " V..... h264_mf Media Foundation H.264 encoder\n",
        );
        assert_eq!(
            parse_supported_encoders(listing),
            vec![
                "h264_nvenc".to_string(),
                "h264_qsv".to_string(),
                "h264_mf".to_string(),
                "libx264".to_string(),
            ]
        );
    }

    #[test]
    fn bitrate_scales_with_capture_size_and_frame_rate() {
        let full_hd = estimate_bitrate(1920, 1080, 60, 18);
        let four_k = estimate_bitrate(3840, 2160, 60, 18);
        assert!(four_k > full_hd);
        assert!((8_000_000..=24_000_000).contains(&full_hd));
    }

    #[test]
    fn mp4_finalization_remuxes_and_validates_when_ffmpeg_is_available() {
        let ffmpeg = resolve_ffmpeg_executable();
        let available = Command::new(&ffmpeg).arg("-version").output();
        let Ok(available) = available else {
            return;
        };
        if !available.status.success() {
            return;
        }

        let path = std::env::temp_dir().join(format!(
            "rustcapture-finalize-{}.mp4",
            std::process::id()
        ));
        let generated = Command::new(&ffmpeg)
            .args([
                "-hide_banner", "-loglevel", "error", "-y",
                "-f", "lavfi", "-i", "color=c=blue:s=160x90:r=15",
                "-t", "1", "-c:v", "mpeg4", "-pix_fmt", "yuv420p",
            ])
            .arg(&path)
            .output()
            .expect("FFmpeg should generate a synthetic MP4");
        assert!(
            generated.status.success(),
            "Synthetic MP4 generation failed: {}",
            String::from_utf8_lossy(&generated.stderr)
        );

        finalize_mp4(&path).expect("The synthetic MP4 should be normalized and validated");
        assert!(path.is_file());
        assert!(std::fs::metadata(&path).unwrap().len() > 1024);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn bundled_executable_is_resolved_relative_to_the_application() {
        let app_dir = Path::new("C:/Apps/RustCapture");
        assert_eq!(
            bundled_ffmpeg_path(app_dir),
            app_dir.join("ffmpeg").join("ffmpeg.exe")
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
