# Capture pipeline — 0.1.0

## Architecture

~~~text
egui application
    |
    +-- Windows Graphics Capture
    |      +-- D3D11-backed capture session
    |      +-- monitor or window target
    |
    +-- DXGI Desktop Duplication
    |      +-- monitor output
    |      +-- access-loss recovery
    |
    +-- GDI compatibility fallback
           +-- full desktop capture

WGC / DXGI
    -> BGRA staging buffer
    -> latest-frame slot (one frame; newer frames replace older ones)
    -> fixed-FPS output scheduler
    -> FFmpeg stdin (rawvideo)
    -> H.264 encoder
    -> MP4 / MKV
~~~

## Resource and timing rules

- Capture runs off the egui UI thread.
- WGC stores only the latest captured frame; it does not enqueue every frame.
- DXGI waits for new output frames with a bounded timeout and repeats the last frame at the configured output cadence.
- Both native paths send BGRA frames with an exact width × height × 4 byte count.
- Output is padded to even dimensions before H.264 4:2:0 encoding.
- FFmpeg stderr is drained on a dedicated reader thread and the last diagnostics are retained for error reporting.
- Stop requests run on the capture worker; FFmpeg stdin is closed (or sent q for GDI) before the process is joined.
- A DXGI access-loss event recreates the duplication interface. A resolution change ends the current session because an FFmpeg raw-video input cannot change dimensions mid-stream.

## Known limitations

- Frame readback is CPU-readable staging, not zero-copy GPU texture sharing with NVENC/AMF/QSV.
- WGC and DXGI monitor/window access must be verified on real Windows hardware; CI validates compilation and unit tests only.
- Hardware-encoder enumeration is based on the installed FFmpeg build. Actual initialization still depends on the active driver/device.
- Audio, replay buffer, hotkeys, screenshots, custom regions and packaged installer are not part of this milestone.
