# Capture pipeline — 0.1.2

## WGC + MP4 — native Direct3D encoding

~~~text
Windows Graphics Capture
    -> Direct3D 11 frame surface
    -> VideoEncoder::send_frame(frame)
    -> Media Foundation H.264
    -> MP4 container
~~~

The native path passes each capture frame surface directly to the Windows Media Foundation encoder. It does not map every frame to a CPU-readable staging buffer. The encoder receives the capture frame's own timestamp rather than inventing a fixed schedule at the outer capture loop.

When the encoder finishes, RustCapture invokes FFmpeg in stream-copy mode: the H.264 stream is not re-encoded. The remux lets FFmpeg select the codec-correct video sample entry and moves the moov index to the start with +faststart, and writes to a temporary file. The temporary MP4 is decoded to the framemd5 muxer; finalization requires at least one decoded video frame. Only after validation does RustCapture replace the original recording. On failure, the original is retained and the UI reports that finalization/verification did not succeed.

Windows Graphics Capture only delivers frames according to compositor/capture updates. A minimum update interval is an OS-side throttle, not a promise of constant FPS. The recorded file therefore follows source timestamps instead of repeating the last CPU snapshot on every timer tick.

## DXGI / FFmpeg fallback

~~~text
DXGI Desktop Duplication
    -> reject frames with LastPresentTime == 0
    -> BGRA staging/readback
    -> FFmpeg stdin
    -> H.264 encoder with capture-size-aware bitrate
    -> MP4 / MKV
~~~

DXGI may return metadata-only frames, especially at session start. These frames have an undefined image texture and are skipped before calling `frame.buffer()`.

The FFmpeg fallback uses encoder-specific quality controls:
- x264: veryfast + zerolatency + CRF
- NVENC: P5, VBR/CQ, spatial and temporal AQ
- AMF: quality mode, CQP
- Quick Sync: medium preset, global quality, look-ahead disabled

The target bitrate is estimated from width × height × FPS and the quality setting; it is bounded so that high-resolution captures do not use the low default bitrate that was visible in the supplied test recording.

## Threading and resource rules

- Capture and encoding work remain off the egui UI thread.
- WGC MP4 surfaces are queued into the Media Foundation encoder without CPU pixel readback.
- The WGC handler finalizes the encoder when the capture worker closes.
- Native MP4 output is losslessly remuxed and decode-validated before a success event is emitted.
- Temporary remux files and backups are kept in the output directory so replacement can be rolled back if the new file cannot be installed.
- FFmpeg stderr is drained on a dedicated reader thread.
- DXGI uses bounded acquire timeouts and recreates after access loss.
- DXGI only reads the texture after a real desktop present.
- The FFmpeg BGRA pipe validates the exact width × height × 4 input size.
- Stop closes/finalizes the selected encoder before the worker reports completion.

## Known limitations

- WGC's native Media Foundation route is MP4-only for this release.
- DXGI/GDI still use CPU-readable BGRA staging and FFmpeg.
- Real-hardware performance, encoder support and frame pacing must be verified on each Windows/GPU/driver combination.
- MP4 validation proves the file's video stream decodes; it cannot repair a broken Windows Media Player installation or its server process.
- System audio, microphone mixing, replay buffer, hotkeys, custom regions and installer packaging remain separate work.
