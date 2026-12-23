# Render regression checks

On a macOS development machine with FFmpeg and ffprobe on PATH, run from the workspace root.

```sh
cargo test --locked -p emotion-render golden_ -- --nocapture
```

The test uses two frozen legacy JSON documents under `src/media_tests`, validates them,
writes and reopens them in a temporary folder, renders the preview and exports a real MP4.
The v1 fixture covers a full 50-frame 25 fps project. The v2 fixture exports frames
9 through 51 inclusive at 30 fps. A generated tone must coincide with the cue on frames
30 through 44 of the source within 12 ms at both ends. Every frame in both preview and
decoded MP4 is checked independently against the expected pixels of a moving bar and cue.
A one-frame displacement changes the mean RGB level by 5.31, above the tolerance of 3.
Checks also cover decoded frame count, resolution, frame rate and video stream duration.
The synthetic documents cover legacy defaults, not all historical customer projects.

## Comparing speed

Copy a known-good result to another file on the same machine before changing code.
Use matching build profiles, power settings and system load.

```sh
cp out/verification/render.json out/render-baseline.json
EMOTION_RENDER_BASELINE="$PWD/out/render-baseline.json" cargo test --locked -p emotion-render golden_ -- --nocapture
```

The test warns if preview p95 frame time or total export time rises more than 10%.
These short runs are sensitive to scheduler noise. Repeat the run before treating
the warning as a regression. No timing warning is produced without an explicit baseline.
The metrics describe a 480 by 270 test workload, not real-time playback at full resolution.
Do not overwrite the fixtures to accept unexpected render changes.
