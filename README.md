# RustCapture

Free, open-source Windows screen and game recorder built with Rust.

## 0.1.1 — smoother capture and redesigned interface

- Russian and English UI with language preference saved between launches.
- Redesigned recording dashboard with dark/light themes.
- Quality and FPS profiles with persistent preferences.
- WGC + MP4 uses the native Media Foundation H.264 encoder and sends Direct3D frames directly, preserving capture timestamps.
- DXGI ignores metadata-only/empty frames (zero `LastPresentTime`) before mapping the texture.
- FFmpeg raw-video fallback uses resolution/FPS-aware bitrate and encoder-specific quality options.
- Portable Windows x64 distribution still includes the separate FFmpeg LGPL executable.

## Recording recommendations

- Use **Windows Graphics Capture + MP4 + Windows Media Foundation** for the direct GPU surface path.
- Choose NVENC, AMF or Quick Sync when you want to use an FFmpeg hardware encoder for MKV or DXGI/GDI.
- The quality slider controls the encoder quality / estimated bitrate profile. Higher quality increases file size.
- 30–144 FPS is available. If your display refresh rate is 60 Hz, select 60 FPS unless you have a clear reason to record faster.

The WGC MP4 path uses the capture frame's own timestamp. It sends the Direct3D frame surface to Media Foundation rather than mapping every frame to CPU-readable BGRA memory before encoding. The FFmpeg fallback remains a separate process and uses raw BGRA frames.

## Portable build

Extract the ZIP and run `rustcapture.exe`. The archive contains:
- `rustcapture.exe`
- `ffmpeg/ffmpeg.exe`
- FFmpeg LGPLv3 and upstream build license notices
- Captura MIT attribution
- FFmpeg version/build/checksum information

No separate FFmpeg installation or PATH configuration is required for portable use.

## Requirements

- Windows 10 version 1809 or later; Windows 11 recommended.
- Compatible Direct3D 11 graphics device and current display driver.
- Hardware encoders appear only when present in the selected FFmpeg build and supported by the installed GPU driver.

## Development

~~~powershell
cargo run --release
cargo fmt --all
cargo test --all-targets
cargo build --release
~~~

For developer builds, FFmpeg is discovered beside the executable or via PATH. Override with `RUSTCAPTURE_FFMPEG`.

## Capture architecture

| Backend | Targets | Encoding path |
| --- | --- | --- |
| Windows Graphics Capture | Monitors and windows | Direct3D surface → Media Foundation H.264 for MP4; FFmpeg raw BGRA fallback |
| DXGI Desktop Duplication | Monitors | BGRA readback → FFmpeg |
| GDI fallback | Full desktop | FFmpeg gdigrab |

The native Media Foundation path is currently MP4-only. MKV, DXGI and GDI remain on FFmpeg. DXGI access loss is recovered; empty metadata-only frames are skipped.

## Third-party software and licenses

RustCapture was inspired by [Captura](https://github.com/MathewSachin/Captura), whose MIT notice is retained in `licenses/Captura.txt`.

The portable build includes FFmpeg as a separate executable process under the selected LGPLv3 build. See `licenses/FFmpeg-LGPL-3.0.txt`, `licenses/FFmpeg-BUILD-LICENSE.txt` and `licenses/FFmpeg-NOTICE.txt`. Build metadata includes the selected source reference and archive checksum.

RustCapture does not include OBS Studio GPL source code.

## License

RustCapture is distributed under the MIT License. See [LICENSE](LICENSE).
