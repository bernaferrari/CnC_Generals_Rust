# Zero Hour in Rust

[Watch the 21-second teaser](Zero-Hour-Rust-share.mp4) · [Cover](Cover.jpg)

The teaser uses still captures of the Rust menu and Lone Eagle, animated typography, a projected point cloud and an original synthesized score. The camera moves and point cloud are editorial effects. The source excerpts come from GameEngine.cpp and run_loop.rs in this checkout.

## Render on macOS

Run from this directory with FFmpeg on PATH and the macOS Impact and Menlo fonts installed.

```sh
python3 -m venv /tmp/zero-hour-promo
source /tmp/zero-hour-promo/bin/activate
python -m pip install numpy scipy pillow opencv-python-headless
python score.py
python render.py
ffmpeg -y -i Zero-Hour-Rust.mp4 -c:v libx264 -preset medium -crf 21 -pix_fmt yuv420p -c:a copy -movflags +faststart Zero-Hour-Rust-share.mp4
```

The local master is 1920 × 1080 at 30 fps. Run `python render.py proof` for a contact sheet at `/tmp/cncproof.jpg`.
