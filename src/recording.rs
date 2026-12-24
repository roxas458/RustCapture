use std::{io::{self, Write}, path::Path, process::{Child, Command, Stdio}};

pub struct Recorder(Child);

impl Recorder {
    pub fn start(path: &Path, fps: u32, encoder: &str) -> io::Result<Self> {
        if !(1..=144).contains(&fps) || !matches!(encoder, "libx264" | "h264_nvenc" | "h264_amf" | "h264_qsv") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid recording settings"));
        }
        if !matches!(path.extension().and_then(|s| s.to_str()), Some("mp4" | "mkv")) || path.exists() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Choose a new MP4 or MKV file"));
        }
        let mut cmd = Command::new("ffmpeg");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.args(["-n", "-f", "gdigrab", "-framerate", &fps.to_string(), "-i", "desktop",
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", encoder, "-pix_fmt", "yuv420p"])
            .arg(path).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        Ok(Self(cmd.spawn()?))
    }

    pub fn poll(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        self.0.try_wait()
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(mut input) = self.0.stdin.take() {
            input.write_all(b"q\n")?;
        }
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.stop();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_fps() {
        assert!(Recorder::start(Path::new("test.mp4"), 0, "libx264").is_err());
    }
    #[test]
    fn rejects_invalid_extension() {
        assert!(Recorder::start(Path::new("test.txt"), 30, "libx264").is_err());
    }
}
