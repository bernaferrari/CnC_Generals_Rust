# Lone Eagle performance baseline

## Active headless simulation CPU on 2026-12-05

The retail release at `27e0d9518` ran `headless_skirmish_bench 600 180 1`
three times on an Apple M2 Max. Each run warmed up for 180 ticks and then
advanced one world by 600 unpaced logic ticks. The worker thread CPU clock
measures simulation work. Asset loading, warmup, CRC, presentation and
frame-limiter sleep are outside this measurement.

| Run | Prelaunch CPU idle | Wall ms/tick | Worker CPU ms/tick |
| --- | ---: | ---: | ---: |
| 1 | 79.53% | 0.445 | 0.441 |
| 2 | 82.45% | 0.439 | 0.439 |
| 3 | 85.70% | 0.438 | 0.437 |

Median worker CPU time was **0.439 ms/tick**. All three runs advanced
frames 181–781 and produced partial CRC `3122e874`. The paced application
wall-clock series below measures the running application's tick cadence.

## Headless release repeats on 2026-12-04

The `7599d0b5a` retail release ran Lone Eagle three times on an Apple M2 Max
with 12 logical CPUs. Each run used a fresh profile and measured wall-clock
time after entering the match and settling for 30 logic ticks. The last
prelaunch CPU sample was 79.64%, 88.88%, and 79.30% idle, respectively.

| Run | Boot to InGame | Logic ticks | Host updates | ms/tick |
| --- | ---: | ---: | ---: | ---: |
| 1 | 17.22 s | 300 | 282 | 32.981 |
| 2 | 12.86 s | 301 | 285 | 33.205 |
| 3 | 13.35 s | 301 | 287 | 33.425 |

The median was **33.205 ms/tick**. The display was asleep at the initial check
and the session was locked at each launch. This series covers headless timing.
The windowed measurements below are from earlier runs.

Set `LONE_EAGLE_BENCH_MODE=headless` or `LONE_EAGLE_BENCH_MODE=windowed` to
run a single mode. Unset the variable or use `both` for the two-mode run.
Use `LONE_EAGLE_BENCH_OUTPUT_DIR` to write each capture to its own directory.

## Release run on 2026-12-04

Retail Lone Eagle used the `daa602596` release executable carried by
`1d899d1be`. The Mac had 82.14% and 83.62% CPU idle in the two samples before
launch. The display was awake and unlocked. A background link job was active
during the windowed run. Values are wall-clock averages from one run per mode.

| Mode | Boot to InGame | Logic ticks | Surface presents | ms/tick | ms/frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windowed 1280 × 720 | 17.42 s | 300 | 311 | 34.767 | 33.537 |
| Headless | 13.58 s | 300 | — | 32.922 | — |

All 311 rendered windowed frames presented to the display. The windowed
present stage averaged 1.606 ms, including 1.104 ms in the forward stage.

## Release run on 2026-12-03

Retail Lone Eagle at `5e1db250d`, built in a detached worktree with Cargo's
release profile. The Mac arm64 host had 12 logical CPUs and 83.76% CPU idle just
before launch. These are wall-clock averages from one run per mode.

| Mode | Boot to InGame | Logic ticks | Surface presents | ms/tick | ms/frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windowed 1280 × 720 | 14.47 s | 300 | 315 | 35.389 | 33.704 |
| Headless | 10.95 s | 301 | — | 33.287 | 35.280 |

All 315 windowed frames presented to the surface. Average windowed present-stage
time was 1.474 ms, including 0.929 ms in the forward stage. The headless frame
count (284) measures host updates. The release retail save/load gate also passed
save, reload, and a post-load order on the same executable.

## Reference revision 812bba6f1

The December 6 paired `lone_eagle_bench` run used the pinned release binaries
at `812bba6f18e799c67fbf8f9f2674a062cf98fc69` on an Apple M2 Max. The display
was unlocked and the two CPU idle samples before launch were 80.0% and 83.7%.
These are wall-clock averages from one settled run per mode.

| Mode | Boot to InGame | Logic ticks | Surface presents | ms/tick | ms/frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windowed 1280 × 720 | 15.99 s | 301 | 309 | 33.629 | 32.759 |
| Headless | 11.72 s | 302 | — | 32.037 | — |

All 309 rendered windowed frames presented to the display (30.53 FPS).
The windowed present stage averaged 1.130 ms, including 0.732 ms for the
forward stage. Headless ms/tick includes the 30 Hz frame pacer.

An earlier run of this release averaged **32.765 ms/frame windowed** and
**30.798 ms/tick headless** on the Mac. Each number is the average of one
run. The other Generals process remained running.

On December 5, a separate 300-tick headless run averaged
**33.300 ms/tick** and reached InGame in **13.24 s**. The four two-second CPU
idle samples before launch were 79.33%, 81.84%, 81.13%, and 83.55%. No other
Generals or compiler process was running at launch. The display was locked,
so the run used the headless-only benchmark driver with the pinned
`812bba6f1` release executable. The tick average includes the 30 Hz frame
pacer.

## Earlier Mac arm64 runs

## After-fix bench status (2026-11-03, America/Sao_Paulo)

Machine load during attempts: **~34–68** (other worktree cargo builds). Harness run with `nice -n 15`. **No quiet-window InGame median yet** — release windowed run stalled for 10+ minutes after `Preserving N host player(s)` in asset path resolve (`opendir`/`stat`). Mitigations landed on `main` before the next rerun:

| Commit | Change |
| --- | --- |
| `db9a0d841` | TextureManager instance TGA decode cache; parallel tile warm; ThingFactory INFO→debug; sync stage timers |
| `4024f4596` | One NameKey lock per map dict + finer sync stages |
| `835c384a0` | One ObjectsList walk for bridges+roads |
| `e57bc9210` | macOS: skip case-fold `read_dir` walk on negative asset lookups |

### Partial release numbers (noisy load; do not treat as quiet medians)

| Metric | Value | Source |
| --- | ---: | --- |
| ShellMapMD Fast legacy sync (release) | **~15.1 s** | stderr stage log (before+after ObjectsList unify) |
| Lone Eagle Fast legacy sync (release) | **~116 s** | stderr before ObjectsList unify; stages ~13 s × ObjectsList walks + polygons ~26 s + sides write ~25 s |
| Lone Eagle settings parse (release) | **~14 s** | stderr |
| Lone Eagle heightmap re-parse after sync | **~13 s** | stderr (duplicate of sync heightmap) |
| Boot-to-InGame (release windowed) | **not reached** | stalled in spawn/hydrate after preserve |
| debug/release ms/tick, ms/frame medians | **pending** | need 3× InGame measure after `e57bc9210` rebuild |

ShellMap after ObjectsList unify still ~15 s total (bridges+roads share one walk; polygons/sides remain). Lone Eagle should drop ~one ObjectsList walk (~13 s) once remeasured.




## After ObjectsList NameKey + settings one-walk (`d9ff2da2b`, 2026-11-03 America/Sao_Paulo)

Quiet-machine **CPU-only** parse (`lone_eagle_parse_bench`, debug) — no GameLogic install:

| Stage | Time | Notes |
| --- | ---: | --- |
| load/decompress | ~0.016 s | EAR RefPack → ~2.2 MB |
| heightmap | ~0.000 s | |
| blend tiles | ~0.016 s | |
| ObjectsList bundle | ~0.016 s | wp=192 bridges=4 roads=112 |
| polygons | ~0.000 s | n=12 |
| sides parse | ~0.000 s | 14/14 |
| settings (placements) | ~0.019 s | 984 objects, one walk |
| **CPU total** | **~0.066 s** | was multi-minute under load avg 34–68 |

Root cause of the reported ~13 s ObjectsList / ~14 s settings was algorithmic + lock traffic, not map size:
- settings walked ObjectsList **3×** (placements + starts + camera) and rebuilt `HashMap<String,String>` via `NameKeyGenerator::key_to_name` per property
- sync bundle re-parsed each object twice (waypoint dict + stub)
- `parse_world_bounds` could re-materialize full HeightMapData

Fixes in `d9ff2da2b`: one NameKey resolve per walk, typed Dict lookups, one settings ObjectsList walk, dimensions-only heightmap for bounds.

**Still open for boot-to-InGame &lt; 10 s:** sync *install* (scripts admit + sides write + terrain `new_map`), full settings with Map.ini CREATE_OVERRIDES when companions exist, asset hydrate after preserve. Next: release `lone_eagle_bench` with `RUST_LOG=info` stage lines + script-list take (no deep clone).

## Before / after (windowed 1280x720, runtime host)

| Build | ms/tick | ms/frame (present_ms) | Notes |
| --- | ---: | ---: | --- |
| debug before | ~ (bench wall) | **~273–577** | Status samples during InGame; `present_forward_ms` ≈ 193–511 |
| debug after screenshot fix | *pending quiet-machine rerun* | *pending* | Capture interval 0 during bench; non-blocking PNG worker |
| release / release-with-debug | *not rerun* | *not rerun* | Disk pressure; deferred until debug is honest |

Prior `lone_eagle_bench` numbers that quoted ~577 ms/frame were **dominated by diagnostic PNG readback**, not by W3D draw.

## Profile evidence (`/usr/bin/sample`, InGame, before fix)

Main-thread Call graph under `ForwardPass::render` (~3241 samples):

| Samples | Share of ForwardPass | Symbol / path | C++ equivalent |
| ---: | ---: | --- | --- |
| ~2896 | **~89%** | `Engine::end_render` → `process_pending_screenshots` → `flush_pending_screenshot_readbacks` → `write_screenshot_png` | **None** — C++ W3D does not PNG-encode the backbuffer every present |
| ~35 | ~1% | `native_terrain_pass::record` / chunk visibility | `W3DTerrain` draw; C++ keeps GPU buffers, no per-frame mesh rebuild in steady state |
| (rest) | | wgpu encode / draws | DX8/W3D submit |

Root cause: runtime-host `gpui_frame` requested a capture every **40 ms** in interactive states, and `flush_pending_screenshot_readbacks` called `device.poll(wait_indefinitely)` then **synchronously** PNG-encoded 1280×720 on the present thread. That cost was attributed to `present_forward_ms`.

## Fixes landed on `origin/main`

1. **`Unseal: ww3d-engine — perf: non-blocking screenshot finalize`** (`b46793d15`)
   - Hot-path flush only `try_recv` + non-blocking `Poll`
   - RGBA convert + PNG encode on a `ww3d-screenshot` worker
   - Diagnostic host interactive interval **40 → 500 ms**
   - `lone_eagle_bench` uses `-gpui_capture_interval_ms=0`, one `request_capture` after the timed window
2. **`perf: Arc facility-name cache + O(objects) player census`** (`b67530f45`)
   - `build_facility_template_names` returns `Arc<HashSet<_>>` (no HashSet clone per access)
   - `owned_host_player_census` single pass over objects (was O(players × objects))
3. **`fidelity: retail terrain TGA candidates + on-screen PNG gates`** (`1d4f1d719`)
   - Always try `Art/Terrain/{class}.tga` (base `Terrain.big`)
   - Warn if `Terrain.big` missing
   - `present_frame_gate` samples on-screen minimap + terrain-view variance

## Next hotspots (not yet fixed)

Observed on a Loading-phase sample after the screenshot fix (load avg ~33, disk contention from other worktrees):

| Rank | Symptom | Likely path | C++ avoidance |
| ---: | --- | --- | --- |
| 1 | Boot / first present still multi-second | `image::codecs::tga::TgaDecoder` during terrain hydrate | Decode once, cache tile bitmaps (`TerrainTextureClass`) |
| 2 | ShellMap legacy sync ~100 s | `world_players` fast legacy runtime sync | Cached side/script tables; no full re-parse every boot under load |
| 3 | INFO spam | `ThingFactory loaded 1 object templates` × thousands | C++ is quiet; gate behind debug flag |
| 4 | Audio always-on | `kira` / `rodio` reverb/mixer | Disable/mix cheaper when `-noaudio` / headless |
| 5 | KindOf HashMap scans | `live_kind_of_cpp_mask` / host kind facts | Bitmasks / cached kind sets like C++ `KINDOF` |
| 6 | Draw-pose HashMap churn | `installed_draw_pose` / `NativeDrawOwnerId` | Stable handles; C++ drawables are pointer-stable |
| 7 | `GameWorldShadow::refresh_mapped_from_host` | per-frame observation rebuild | Dirty flags / partition notifications |
| 8 | `collect_extra_blend_tile_positions` | blend tile gather | Cache until heightmap dirty |
| 9 | Status PNG gates themselves | smoke harness | Already off during bench measure |
| 10 | First-frame pipeline/shader warm | wgpu/Metal | Accept once; do not count as steady-state |

## How to re-measure (quiet machine)

```bash
cd GeneralsRust
export LONE_EAGLE_BENCH_TICKS=120 LONE_EAGLE_BENCH_FRAMES=120 LONE_EAGLE_BENCH_TIMEOUT_SECS=900
./target/debug/lone_eagle_bench
# optional: /usr/bin/sample <generals-pid> 20 -file /tmp/generals_sample.txt
# release later: cargo build -p generals_main --bin generals --bin lone_eagle_bench --release -j 4
```

Confirm `write_screenshot_png` is **absent** from InGame Call graph after the fix.

## Hashes

```
git log origin/main -3 --oneline
e55e78c40 perf: stash Lone Eagle heightmap by move, clone samples once for terrain
7abbf16ba perf: take ScriptList for sides write; document Lone Eagle CPU parse
d9ff2da2b perf: ObjectsList NameKey lookups + one settings walk; defer UpgradeCenter init
```

Release CPU parse (`lone_eagle_parse_bench`, 2026-11-03 America/Sao_Paulo, load ~5): total **~0.01–0.02 s** (settings ~5–10 ms). Full InGame median still pending: `main` currently fails `cargo build --release` on AnimatedSoundMgr API (WWVegas ownership migration; Common call sites not yet updated).
