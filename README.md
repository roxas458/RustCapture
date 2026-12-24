# RustCapture

MIT-licensed Rust screen recorder. Experimental 0.1.0 development build.

## Run
Install Rust and an FFmpeg build with gdigrab and the selected encoder on PATH.
Run cargo run --release. Select a new output file and explicitly start recording.

Current backend: FFmpeg Windows GDI desktop capture, video only. WGC, DXGI,
WASAPI, replay, screenshots and hardware validation remain pending.
Hardware encoder availability depends on the FFmpeg build and driver.
No FFmpeg binary is bundled.

Inspired by [Captura](https://github.com/MathewSachin/Captura).
Original Captura license is retained in licenses/Captura.txt.
No OBS source is included.
