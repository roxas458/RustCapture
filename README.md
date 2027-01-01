# RustCapture

RustCapture is a free, open-source Windows screen and game recorder written in Rust. The project is in active **0.1.0** development.

## 0.1.0 capabilities

- Native Windows Graphics Capture (WGC) for monitor and window targets.
- DXGI Desktop Duplication for monitor capture.
- GDI desktop capture as a compatibility fallback.
- Direct3D 11-backed capture through the Windows capture backend.
- BGRA frame pipeline with latest-frame buffering.
- MP4 and MKV output.
- H.264 encoder discovery: Media Foundation, NVIDIA NVENC, AMD AMF, Intel Quick Sync and libx264 when the selected FFmpeg build provides it.
- Configurable capture rate from 1 to 144 FPS.
- Portable Windows x64 distribution with FFmpeg included.

## Portable Windows build

The portable ZIP contains:
- rustcapture.exe
- ffmpeg/ffmpeg.exe
- FFmpeg LGPL license and build information
- Captura MIT attribution notice

Extract the ZIP and run rustcapture.exe. FFmpeg is discovered automatically from the adjacent `ffmpeg` folder. No separate FFmpeg installation or PATH configuration is required.

The bundled FFmpeg is a separate executable process, not statically linked into RustCapture. The portable package uses the FFmpeg 9.1 Windows x64 LGPL static build. Build version, archive SHA-256, FFmpeg source reference and configure flags are recorded in `FFmpeg-BUILD-INFO.txt`.

## Development

For `cargo run` development builds, the application searches for:
1. `ffmpeg/ffmpeg.exe` beside the running executable.
2. `ffmpeg.exe` beside the running executable.
3. FFmpeg on PATH.

You can override the executable with the `RUSTCAPTURE_FFMPEG` environment variable.

~~~powershell
cargo run --release
~~~

## Capture backend notes

| Backend | Targets | Notes |
| --- | --- | --- |
| Windows Graphics Capture | Monitors and windows | Preferred native capture API on supported Windows versions. |
| DXGI Desktop Duplication | Monitors | Direct monitor duplication; access-loss events are recreated. |
| GDI fallback | Full desktop | Compatibility path, not the preferred high-performance backend. |

The native pipeline currently performs a CPU-readable BGRA staging/readback before passing frames to FFmpeg. It is not yet a zero-copy GPU encoder pipeline. Audio capture, microphone mixing, replay buffer, screenshots, region selection, hotkeys and installer packaging remain planned work.

## Third-party software

RustCapture was inspired by [Captura](https://github.com/MathewSachin/Captura), whose MIT notice is retained in `licenses/Captura.txt`.

The portable Windows package includes the separately executed FFmpeg program. FFmpeg is licensed under LGPL 2.1 or later for this selected build. See `licenses/FFmpeg-LGPL-2.1.txt` and `licenses/FFmpeg-NOTICE.txt`. The precise build configuration and source reference are included in `FFmpeg-BUILD-INFO.txt`. RustCapture does not include OBS Studio GPL source code.

## License

RustCapture is distributed under the MIT License. See `LICENSE`.
