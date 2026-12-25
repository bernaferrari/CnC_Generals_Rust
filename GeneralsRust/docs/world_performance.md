# Measuring world delivery on Mac

A world step counts once, on its first visible draw. Interpolation, redraws of the same tick, and offscreen GPU work do not count. A tick jump records the missing steps separately. During play, Control + Shift + P toggles a twice-per-second view of the worker, rendering and active simulation work.

## Reproduce a run

Run from GeneralsRust with the game data installed. The default surface preset is Wild (3). The delivery gates compare the requested preset with the live terrain flags. Use `--surface 2` to reproduce older Ultra runs. Keep the preset fixed when comparing performance. Keep the game window visible and let builds finish first. Save results outside the repository. Each invocation boots once and resets the world between scenes.

```sh
cargo +1.100.0 build --locked --profile play -p generals_main --bin generals --features gpui-menu,network
python3 scripts/benchmark_world.py --fresh-30 --gpu-timings > /tmp/world-before.jsonl
```

After rebuilding the change, repeat the same workload and compare gameplay checkpoints.

```sh
python3 scripts/benchmark_world.py --fresh-30 --gpu-timings --verify-against /tmp/world-before.jsonl > /tmp/world-after.jsonl
```

Use `--scene march --scene chain` to isolate a problem. Use the whole suite before accepting a change. A speed gate can fail after writing all the JSON lines. Preserve the failing data. A digest mismatch stops the comparison because the two runs may be doing different work.

## Reading the results

| Question | Evidence |
| --- | --- |
| Did each tick reach the screen? | Compare `fresh_surface_steps` with the tick span and check `skipped_surface_steps` and `occlusion_fps` are both zero. |
| How fast was delivery? | `fresh_surface_hz` uses external wall time. `surface_timestamp_hz` uses the interval between the first and last distinct surface draws recorded by the host. Neither measures physical panel scanout. |
| Was the worker late? | Look at `worker_step_p99_ms_upper` and `worker_steps_over_25ms`. Sampled logic and pose times separate simulation from preparing the visible changes. |
| Did rendering stall? | Read `surface_gaps`, then the affected `median_by_logic_second` rows. A long frame start can include waiting for a drawable. GPU pass intervals overlap on Metal. Compare the span instead of adding them. |
| Did gameplay change? | The eight crowd scenarios supply six checkpoints each. The stationary and moving camera cases separately exercise presentation order and the HUD. Checkpoints do not establish image equality. |

The normal simulation clock is capped at 30 Hz. Even a run showing every tick can fall just under 30 in a short window. The gate requires both clocks to reach 30 Hz using unrounded measurements. To distinguish limited capacity from clock jitter, repeat with `--headroom` and the same reference. This separate stress mode offers 32 steps per wall second while each simulation step still advances game time by 1/30 second. Report stress and normal results separately.

`--realtime` also enforces 60 visible FPS, worker p99 at most 25 ms, and no surface gap over 50 ms. Run the benchmark tests with `python3 -m unittest discover -s scripts -p test_sample_world_presentation.py`.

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
