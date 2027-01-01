# RustCapture

RustCapture is a free, open-source Windows screen and game recorder written in Rust. The project is in active **0.1.0** development.

## Current 0.1.0 capabilities

- Native Windows Graphics Capture (WGC) for monitor and window targets.
- DXGI Desktop Duplication for monitor capture.
- GDI desktop capture as a compatibility fallback.
- Direct3D 11-backed capture through the Windows capture backend.
- Frame pacing with a latest-frame buffer, so slow encoding does not create an unbounded frame queue.
- MP4 and MKV output through FFmpeg.
- H.264 encoder detection for libx264, NVIDIA NVENC, AMD AMF and Intel Quick Sync.
- Configurable capture rate from 1 to 144 FPS.
- Windows x64 release build through GitHub Actions.

The WGC and DXGI paths use BGRA frames and stream them to FFmpeg through a bounded, single-latest-frame pipeline. DXGI access is recreated after a display access-loss event. If the resolution changes during a recording, the current recording is stopped with an explicit message rather than silently mixing frame sizes.

## Requirements

- Windows 10 version 1809 or later for Windows Graphics Capture; Windows 11 is recommended.
- FFmpeg available as ffmpeg.exe on PATH.
- An FFmpeg build containing the encoder you select. Hardware encoders also require compatible GPU hardware and drivers.

The application checks the installed FFmpeg encoder list. This confirms that an encoder is present in the FFmpeg build; it does not guarantee that the hardware driver will initialize successfully.

## Run from source

~~~powershell
cargo run --release
~~~

Choose the capture API, target, FPS, encoder and a new output filename, then start recording. Existing output files are not overwritten.

## Capture backend notes

| Backend | Targets | Notes |
| --- | --- | --- |
| Windows Graphics Capture | Monitors and windows | Preferred native capture API on supported Windows versions. |
| DXGI Desktop Duplication | Monitors | Direct monitor duplication; session is recreated after access loss. |
| GDI fallback | Full desktop | Compatibility path, not the preferred high-performance backend. |

The initial native pipeline performs a CPU-readable BGRA staging/readback before sending frames to FFmpeg. It is not a zero-copy GPU encoder pipeline yet. Audio capture, microphone mixing, replay buffer, screenshots, region selection, hotkeys and installer packaging remain planned work.

## Captura attribution

The project was inspired by the architecture and feature set of [Captura](https://github.com/MathewSachin/Captura). Its MIT license notice is retained in [licenses/Captura.txt](licenses/Captura.txt). RustCapture does not copy OBS Studio GPL source code.

## License

RustCapture is distributed under the MIT License. See [LICENSE](LICENSE).
