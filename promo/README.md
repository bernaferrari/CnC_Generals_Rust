# Zero Hour in Rust

[Watch the one-minute trailer](Zero-Hour-Rust-60s.mp4) · [Cover](Cover.jpg)

The game was fiction. Why does it still feel so real?

The trailer pairs events from 2002 and 2003 with headlines from 2026. The headlines are editorial summaries written for this cut. The repeated U.S.–China line is intentional. The globe uses [Natural Earth shaded relief](https://www.naturalearthdata.com/downloads/50m-raster-data/50m-natural-earth-1/) and [land outlines derived from country polygons](https://www.naturalearthdata.com/downloads/50m-cultural-vectors/50m-admin-0-countries-2/). Each label identifies a country or region. The arc between Washington and Beijing represents diplomatic ties. The two cities stand for their governments, regardless of where the leaders met. The game scenes use still captures of the Rust menu and Lone Eagle. The score is original.

## Editorial sources

- The opening follows [Israel’s January 2002 letter to the UN](https://www.un.org/unispal/document/auto-insert-178291/) reporting that Hamas claimed responsibility for the attack.
- The two summits draw on the [White House announcement of the October 2002 meeting](https://georgewbush-whitehouse.archives.gov/news/releases/2002/08/20020802-3.html), the [Congressional Research Service account of the talks](https://www.everycrsreport.com/reports/RL30341.html) and [AP reporting on the 2026 meeting](https://apnews.com/article/1b294e807f6d707c04d60dd84d83a0ab).
- The [March 2003 invasion of Iraq](https://www.un.org/sexualviolenceinconflict/wp-content/uploads/2019/06/report/option-for-justice-a-handbook-for-designing-accountability-mechanisms-for-grave-crimes/options-for-justice-20180918.pdf#page=629) preceded the [September release of Zero Hour](https://www.gamespot.com/articles/candc-generals-zero-hour-ships/1100-6075702/).
- The 2026 sequence draws on the [UN Secretary-General’s February 28 account of U.S. and Israeli strikes on Iran](https://www.un.org/sg/en/content/sg/statements/2026-02-28/statement-the-secretary-general-iran) and [AP coverage of the Gaza ceasefire](https://apnews.com/article/6fdedcb3fc6103b5af10481cda63fd8b).

## Render on macOS

Run from this directory with FFmpeg on PATH and the macOS Georgia Bold, Impact and Menlo fonts installed.

```sh
python3 -m venv /tmp/zero-hour-promo
source /tmp/zero-hour-promo/bin/activate
python -m pip install numpy scipy pillow opencv-python-headless
python score.py
python render.py
ffmpeg -y -i Zero-Hour-Rust-60s-master.mp4 -c:v libx264 -preset fast -crf 21 -pix_fmt yuv420p -c:a copy -movflags +faststart Zero-Hour-Rust-60s.mp4
```

The scripts render the one-minute cut. The local master is 1920 × 1080 at 30 fps. Run `python render.py proof` for a contact sheet at `/tmp/cncproof2.jpg`.
