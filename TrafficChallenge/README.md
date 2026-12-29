# Traffic Challenge

Can you move 2,000 units through five crossings of unequal width without gridlock, spinning or pushing other units through walls?

This standalone Rust project isolates coordinated routing and steering. It includes a working planner, a fixed physics simulator, five synthetic courses, a scoring tool and an offline replay viewer. It needs no game checkout, maps, renderer or game data. The scenarios model the movement problem in isolation. A winner still needs validation against the full game's maps, orders and simulation.

## Run it

Use current stable Rust with Cargo. The comparison tool also uses Python 3 and Git. The first build may download the dependencies pinned in Cargo.lock.

```sh
cargo test --release --locked
cargo run --release --locked -- all
cargo run --release --locked -- gate --replay gate.replay.html
cargo run --release --locked -- thousand --seed 12 --json
```

Open the HTML file directly in a browser. Play, step, scrub, drag or zoom to find where the first queue forms. Toggle posts to see assigned destinations and trails to spot repeated turns. The viewer samples every third tick. The referee measures every tick.

## Run several agents independently

Keep one clean copy as judge. From that directory create one **new** directory per agent. Skip this step if you already have the agent directories.

```sh
python3 scripts/arena.py split ../TrafficChallenge-Agents/agent-a ../TrafficChallenge-Agents/agent-b ../TrafficChallenge-Agents/agent-c
```

Open a separate coding session in each directory. Each has its own Git history, a common starting point and no configured remote. Give each agent the following prompt.

> Read README.md and AGENTS.md. Improve the routing and steering solver in this checkout. Work independently. Improve the two large crossings while preserving full arrivals on the small seed-0 courses. Measure queues, final overlaps, excess turns, parked drift and p95 tick time. Use replays to identify the first failure, test your fix on other seeds, and report before and after results including regressions. Only change src/solver.rs and files under src/solver/. Leave a runnable implementation and regression tests.

For distinct experiments, give one agent time-based lane reservations, another shared cost fields with congestion feedback, and another local steering with a deterministic right-of-way rule. All may replace the starter planner.

Run this in the **judge** directory when the agents finish. It reads each working tree, including uncommitted solver edits.

```sh
python3 scripts/arena.py compare ../TrafficChallenge-Agents/* --seeds 0,1,12,23 --out runs/scores.json
```

For a quick check add `--scene gate`. The default runs all courses on seeds 0 and 1. To include the judge's baseline as a contestant, add `.` before the agent paths and put the JSON file outside all the checkouts, for example `--out ../comparison.json`.

The tool snapshots all submissions before running any. It overlays only `src/solver.rs` and the optional `src/solver/` directory onto the judge's fixed sources, then runs separate locked release builds sequentially. An invalid submission, crash or timeout is reported alongside successful results and gives the comparison a nonzero exit status. The default limit is 120 seconds per seed, excluding compilation. Set `--timeout 240` for a slower machine. **Run trusted submissions only.** Temporary build directories do not sandbox native code.

## What the planner controls

Implement `Solver: Default` in [src/solver.rs](src/solver.rs) with this method.

```rust
pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command])
```

A fresh solver sees tick zero first. It receives one read-only snapshot per tick. The slice index is an actor's stable ID for that run. `group` identifies a formation. A goal belongs to its actor. A bystander with `goal == None` may yield but should return to its original position. Commands start at zero every tick. Write a finite desired velocity to `commands[id].velocity`. Zero requests braking. The referee clamps speed and integrates movement at 30 Hz.

All distances use world units, time uses seconds and heading uses radians from +X. The viewer draws +Y downward. Terrain cells are 10 units square. `Grid::solid` includes the map boundary. See [src/lib.rs](src/lib.rs) for the exact types and [src/physics.rs](src/physics.rs) for collision rules.

| Unit | Hull | Speed | Acceleration | Turn rate in rad/s |
|---|---|---:|---:|---:|
| Tank | 32 × 20 | 48 | 55 | 1.65 |
| Car | 24 × 16 | 72 | 95 | 2.4 |
| Infantry | Disc of radius 2.5 | 38 | 160 | 7.0 |

Vehicles drive forward along their heading and can pivot. Infantry accelerate in any direction. The simulator checks swept movement and hull rotation against terrain, then applies up to two simultaneous contact corrections. Residual contacts are possible in dense crowds. The planner must anticipate them.

## Courses and starting results

These are reference results from a release build on seed 0. They are useful for checking a new checkout. Floating-point behavior can differ across platforms.

| Course | Seconds | Situation | Settled | Final overlaps | Score |
|---|---:|---|---:|---:|---:|
| open | 20 | A formation with a clear route | 20/20 | 0 | 99.33 |
| gate | 40 | Opposing tanks and infantry share a one-tank opening | 24/24 | 0 | 86.35 |
| through | 30 | Tanks and infantry navigate 25 parked tanks | 32/32 | 0 | 97.67 |
| thousand | 50 | 335 tanks, 250 cars and 415 infantry cross paths | 820/1,000 | 107 | 62.43 |
| legion | 60 | Twice the units and twice the frontage | 939/2,000 | 571 | 37.43 |

Seed 0 uses the authored actor order. Other seeds deterministically shuffle IDs. The low three bits select the orientation, including reflections and transposition. Seeds 0–7, 8–15 and 16–23 select three gate locations and three distributions of crossing width. The geometry repeats every 24 seeds. Open and through only change orientation and order. Reserve some seeds for final evaluation.

For a small reproducible failure, try `cargo run --release --locked -- gate --seed 23 --replay blocked.replay.html`. The starter settled 22/24 on this variant in the reference run. Watch where the last two units stop.

The starter plan estimates directional lane demand once, schedules one-way convoys at a single gate and uses a spatial grid to steer locally. It assumes parallel obstacle strips. Its main weakness is that reservations can outlive their usefulness as a queue forms. Try the same algorithm with shuffled IDs before assuming a gain generalizes.

## Reading the results

- A unit must finish inside its assigned tolerance for at least 15 consecutive ticks. Both measured displacement per second and reported speed must stay at or below 2. Tolerances are 5 for infantry and 10 for vehicles. Passing through a goal earns no arrival.
- The table reports final arrivals, how many began their final stop by 20 seconds, and the last arrival time when everyone settles. A jam is a half-second window with net motion below 10% of top speed away from the goal.
- An overlap is a unique pair still penetrating by more than 0.5 after contact resolution. JSON includes cumulative pair-seconds as well as the final count. A wall violation zeros the course score.
- [The referee](src/evaluation.rs) weights final arrivals at 85% and progress at 15%, then deducts for late stops, jams, extra distance, turns, overlap and disturbing parked units. Each course and seed contributes equally to the mean. Inspect individual results so an improvement on one course does not hide a regression on another.
- Timing is separate from score. The table shows p95 planner time and p95 full simulation time in milliseconds. The latter includes planning, command checks and physics. It excludes scoring and recording. JSON also has means and peaks. Compare release builds on the same quiet machine. At 30 Hz the entire game would have 33.3 ms per tick, only part of which can go to traffic.
