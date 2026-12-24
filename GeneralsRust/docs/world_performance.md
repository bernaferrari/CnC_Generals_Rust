# Measuring world delivery on Mac

A world step counts once, on its first visible draw. Interpolation, redraws of the same tick, and offscreen GPU work do not count. A tick jump records the missing steps separately. During play, Control + Shift + P toggles a twice-per-second view of the worker, rendering and active simulation work.

## Reproduce a run

Run from GeneralsRust with the game data installed. Keep the game window visible and let builds finish first. Save results outside the repository. Each invocation boots once and resets the world between scenes.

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
