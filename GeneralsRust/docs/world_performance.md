# Measuring world delivery on Mac

A world step counts once, on its first visible draw. Interpolation, redraws of the same tick, and offscreen GPU work do not count. A tick jump records the missing steps separately. During play, Control + Shift + P toggles a twice-per-second view of the worker, rendering and active simulation work.

## Choosing world detail

In the GPUI display options, **World detail** sets the cost of terrain, particles, lighting and edges.
**World resolution** scales the 3D image independently of the GPUI controls, pointer and tactical camera.
Individual display choices override a preset. Pick **Preset** on a row to let it follow world detail again.
Existing frame limits are preserved. New profiles default to 60 FPS with a 30 Hz simulation.

| Preset | Automatic world resolution | Ground cover | Edges and lighting |
| --- | --- | --- | --- |
| Light | 75% | Painted grass, 256 px ground layers | FXAA, mist, no ambient occlusion or bloom |
| Balanced | 85% at 1440p and above, native below | Up to 150,000 blades | Temporal smoothing, 8 depth samples, half-resolution bloom and cached clouds |
| High | Native | Up to 300,000 blades | Temporal smoothing, 12 depth samples, wider bloom and sun shafts |

Scaling keeps the short side at least 720 pixels unless the window is smaller.
Automatic Light and Balanced also limit the portable GPUI transfer to 1080 pixels on the short side.
An explicit percentage overrides the transfer cap. The portable compositor still reads the image back.
Legacy camera controls retain the chosen text, captions, team contrast, health bars, cursor, motion and shake settings.

## Reproduce a run

Run from GeneralsRust with the game data installed. The sampler uses a private profile and defaults to Balanced at native resolution for repeatability. For the shipping scale, pass `--world-scale 0`. Fixed percentages are 70, 75, 85 and 100. The fixed 4K crowd option requires 100.

```sh
cargo +1.100.0 build --locked --profile play -p generals_main --bin generals --features gpui-menu,network
python3 scripts/benchmark_world.py --fresh-30 --gpu-timings > /tmp/world-before.jsonl
```

After rebuilding the change, repeat the same workload and compare gameplay checkpoints.

```sh
python3 scripts/benchmark_world.py --fresh-30 --gpu-timings --verify-against /tmp/world-before.jsonl > /tmp/world-after.jsonl
```

Use `--scene march --scene chain` to isolate a problem. Use the whole suite before accepting a change. A speed gate can fail after writing all the JSON lines. Preserve the failing data. A digest mismatch stops the comparison because the two runs may be doing different work.

For a direct comparison, run the same march twice at different settings.

```sh
python3 scripts/sample_world_presentation.py --workload march --quality light --world-scale 75 --gpu-timings --end-tick 180
python3 scripts/sample_world_presentation.py --workload march --quality high --world-scale 100 --gpu-timings --end-tick 180
```

## Run a battle without opening a window

For a long unattended run, build the optional host and select one or more crowd fixtures. The host creates a GPUI test window in memory, enters the map with a private profile and uses the regular simulation worker, frame deadlines and WGPU world renderer. It requires a GPU and installed game data. GPUI computes layout and handles events. The native compositor and the copy to a portable desktop window are absent.

```sh
cargo +1.100.0 build --locked --profile play -p generals_main --bin generals --features virtual-host
python3 scripts/benchmark_world.py --virtual-host --scene march --scene chain --check-scene-clock > /tmp/virtual-world.jsonl
```

Compare `gpu_output_fps` for offscreen submissions and `worker_step_p99_ms_upper` for simulation stalls. Add `--gpu-timings` to measure pass intervals on supported hardware. Missing or invalid timestamp pairs fail that run because a partial span would understate GPU cost. For a paired run, supply `--baseline` with another executable built with the same feature. The sampler requires the virtual host to identify itself and rejects any surface present. Visible FPS stays zero. Use a separate desktop run for visible delivery, display latency and the 120 FPS target. The older `--offscreen-comparison` flag by itself still starts a desktop application.

On Apple GPUs, the renderer resolves timestamps in a later frame after WGPU signals completion. Each report keeps the sampled frame ID. A run that stops immediately after a sample may end before its readback arrives. To check the last timestamp, run the same fixture twice with the same build and map data. The second command checks gameplay checkpoints and rejects an empty sample window, gaps through the last reported frame and incomplete GPU spans. Check `gpu_timestamp_window.frames_since_report` for the outstanding tail and `gpu_pass_intervals.span.samples` for the measured count.

```sh
python3 scripts/benchmark_world.py --virtual-host --scene march --check-scene-clock > /tmp/march.jsonl
python3 scripts/benchmark_world.py --virtual-host --scene march --check-scene-clock --gpu-timings --verify-against /tmp/march.jsonl > /tmp/march-timed.jsonl
```

## Reading the results

`deadline_rewinds` counts times the scheduler started another interval while the renderer still had the previous simulation tick. Compare the published pose (`tick + blend`) across draws to detect backward motion. The scene clock check rejects a decreasing pose within a world, even if the tick counter alone looks correct. A desktop trace is still needed to check display order.

The inspector shows the wait for world ownership on the last pointer press and the time from press to the next completed render call. Physical display latency also depends on submission and the compositor.
The sampler separates `prior_submit_wait_ms`, `acquire_ms` and `command_record_ms` from worker queueing, encoder finish, queue submission and surface presentation. A background submission keeps its own frame ID. Compare the GPU span with the individual passes and avoid adding overlapping timings.

| Question | Evidence |
| --- | --- |
| Did each tick reach the screen? | Compare `fresh_surface_steps` with the tick span and check `skipped_surface_steps` and `occlusion_fps` are both zero. |
| How fast was delivery? | `fresh_surface_hz` uses external wall time. `surface_timestamp_hz` uses the interval between the first and last distinct surface draws recorded by the host. Neither measures physical panel scanout. |
| Was the worker late? | Look at `worker_step_p99_ms_upper` and `worker_steps_over_25ms`. Sampled logic and pose times separate simulation from preparing the visible changes. |
| Did rendering stall? | Read `surface_gaps`, then the affected `median_by_logic_second` rows. A long frame start can include waiting for a drawable. GPU pass intervals overlap on Metal. Compare the span instead of adding them. |
| Did gameplay change? | The eight crowd scenarios supply six checkpoints each. The stationary and moving camera cases separately exercise presentation order and the HUD. Checkpoints do not establish image equality. |

The normal simulation clock is capped at 30 Hz. Even a run showing every tick can fall just under 30 in a short window. The gate requires both clocks to reach 30 Hz using unrounded measurements. To distinguish limited capacity from clock jitter, repeat with `--headroom` and the same reference. This separate stress mode offers 32 steps per wall second while each simulation step still advances game time by 1/30 second. Report stress and normal results separately.

`--realtime` also enforces 60 visible FPS, worker p99 at most 25 ms, and no surface gap over 50 ms. Run the benchmark tests with `python3 -m unittest discover -s scripts -p test_sample_world_presentation.py`.

Use `python3 scripts/benchmark_world.py --fps-120` for the separate 120 FPS target. The sampler requests a 144 FPS cap to leave room for timing jitter. Every visible 4K candidate run must average at least 120 surface presents per second and have a median GPU span of at most 1000/120 ms. This includes the 30 Hz fresh-world, worker and stall checks from `--realtime`. Review the reported p95 and p99 separately for spikes. A passing average does not guarantee every frame met the budget or that the display scanned out at 120 Hz.

Check `surface_fps_source` when comparing builds. With `first_draw`, the host saves present and gap counters at the first draw of each tick. Both `fps` and `surface_gaps` include the final draw even when it arrives after the worker finishes that tick. Earlier binaries use the polling interval (`poll`) and cannot qualify as the 120 FPS candidate. The worker interval still determines `worker_window_fps`, `gpu_output_fps` and the renderer frame IDs used to select GPU timestamps. Duplicate frame reports and missing pass timestamps invalidate the GPU sample.

## Locating a late tick

The inspector shows time spent moving, acquiring targets and fighting, resolving impacts, updating the spatial index and updating sight. Its late-tick line keeps the costliest of the last 16 overruns within 150 simulation ticks. Use `sampled_worker_peaks` in the JSON lines to inspect the slowest sampled worker tick in each second. The work counters include target scans, visibility rows visited, contact pairs, the busiest contact source, heat transmission checks and merged emissions. Sampling can miss a brief spike. The worker histogram counts every step.

`ticks` names the worker interval. `surface_ticks` names the separately observed first draws, including a delayed last draw. Check both before attributing a mismatch to the renderer. The host records skipped ticks independently. Missing a poll can change the measured interval even if the renderer skipped nothing. An occluded test is invalid for visible delivery.

## Watching the computer play itself

The scenes above contain no real opponent, so they cannot show a slow or idle computer player. `match_lab` plays whole skirmishes between computer players without a window, three pairings at once, and prints one row per player per minute: cash, buildings, units, losses and milliseconds per tick.

```sh
cargo +1.100.0 run --locked --profile play -p generals_main --bin match_lab --features gpui-menu,network -- 12
```

The arguments are minutes, seeds and map. Set `LAB_PLANS=1` to also see what each base is waiting for and every large deposit. Healthy matches keep cash low, keep building units, lose some of them, and end. Savings that only climb mean the opponent has stalled.

## Longer measurements

Run the five workloads below twice in the same process for 20 minutes of simulated play. The seed and starting orders repeat. The game resets the world between matches and compares checksums at one-second intervals. This exercises both sustained activity and resetting the renderer between maps. The intensity of each battle changes naturally as units die.

```sh
python3 scripts/benchmark_world.py --soak-minutes 2 --repeats 2 --require-all-ticks \
  --scene idle --scene march --scene battle --scene chain --scene shore-strike \
  --max-rss-growth-mib 256 > /tmp/world-soak.jsonl
```

`--require-all-ticks` checks the visible 4K interval, skipped ticks and checkpoint coverage independently of rate. `--fresh-30` adds the two rate thresholds. Soaks sample resident memory every five seconds. The growth estimate compares the medians of the first and last six readings after a 15-second warmup, shortening both windows equally for short runs. The 256 MiB alert applies per match. Retain the samples to compare across restarts. Process RSS excludes some GPU allocations.

The Visible world delivery workflow runs only on main when the repository variable `WORLD_DELIVERY_MAC` is `enabled`. Use a dedicated, unlocked Apple silicon runner labeled `world-delivery` with a visible 4K backing surface, retail content available to the game outside the checkout, Rust and Python installed. Keep other GPU workloads off the desktop. The nightly and manual jobs retain normal, capacity and soak reports for 30 days, including partial results on failures. Standard CI runs the scheduler, visibility, save continuation and sampler checks without a desktop.

## Live checkpoint and reload

Run `python3 scripts/check_world_autosave.py --minutes 5` with the play build above.
The probe uses a fresh temporary profile, follows a unit, waits five simulated minutes,
and lets play advance beyond the first automatic checkpoint. It loads that file,
checks that the clock rewound, then moves a unit in the restored match.
The default one-minute interval exercises the same path for a shorter run.
