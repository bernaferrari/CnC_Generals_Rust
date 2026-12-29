# Traffic Challenge

**Can a coding agent improve a real-time traffic planner without leaving a convoy behind?**

Route tanks, cars and infantry through shared bottlenecks. A small Rust interface controls every actor. A separate judge owns the physics, orders, scoring and resource limits. Compare compiled WebAssembly submissions on identical courses, inspect the weakest formation and replay failures frame by frame.

Version **0.2** is a standalone benchmark preview. The courses are synthetic. You need no game, assets, GPU, account or server.

## Quick start

Use current stable Rust, Cargo, Python 3.10+ and Git. Development used rustc 1.99.1. The first build downloads the locked dependencies. Building the judge also compiles Wasmtime.

```sh
rustup target add wasm32-unknown-unknown
cargo test --release --locked
cargo run --release --locked -- gate --replay gate.replay.html
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm --scene gate --out runs/gate.json
```

Open `gate.replay.html` directly in a browser to inspect the local run. Open `runs/gate.html` for the compiled solver's scorecard. Native runs are convenient for development. Use Wasm for comparisons, as floating-point behavior may differ.

## Reproduce the public comparison

```sh
python3 scripts/bench.py build runs/direct.wasm --baseline direct
python3 scripts/bench.py build runs/flow.wasm --baseline flow
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm runs/direct.wasm runs/flow.wasm --out runs/results.json
```

The public pack evaluates each planner on **12 courses × 2 layout seeds × 2 actor orders**. The command produces an offline HTML comparison and a JSON report containing each case, formation counts, module and judge hashes, build environment and timings. The console ranks qualifying entries first. A failed submission is recorded and judging continues.

| Reference policy | How it works | Public score | Orders settled |
|---|---|---:|---:|
| Starter | Lane reservations, convoy scheduling and local steering | 61.56 | 8,267 / 15,184 |
| Flow | A shared breadth-first distance field per formation | 40.23 | 6,345 / 15,184 |
| Direct | Aim straight at the post and brake near it | 36.50 | 10,049 / 15,184 |

These are reference observations on Apple silicon. Scores weight each course equally. Pooled arrivals give the largest courses much more influence. Look at both and check the least successful formation. The starter is deliberately beatable.

## Run coding agents independently

Keep a clean judge copy. Create one new working directory per agent.

```sh
python3 scripts/bench.py split ../agent-a ../agent-b ../agent-c
```

Open one coding session per directory. For a fair comparison give them the same prompt, time limit, tool access and starting revision. Replace the output filename for each agent.

> Read AGENTS.md and README.md. Improve the solver on unseen layouts and actor orders. Preserve smooth travel on easy courses, avoid starving any formation and meet the real-time budget. Diagnose failures with replays, include regression tests and explain the cost of your changes. Work only in src/solver.rs and src/solver/. Build your final module with python3 scripts/bench.py build runs/agent-a.wasm. Report all regressions.

From the clean judge folder, compare the submitted modules with the starter.

```sh
python3 scripts/bench.py judge runs/starter.wasm ../agent-a/runs/agent-a.wasm ../agent-b/runs/agent-b.wasm ../agent-c/runs/agent-c.wasm --out runs/match.json
```

For a public competition accept **compiled .wasm files only**. Use your own clean judge. Do not build untrusted checkouts. Follow [the evaluation protocol](PROTOCOL.md) for held-out packs, repeatability checks, resource limits and the coding agent track.

## Inspect a failure

```sh
cargo run --locked --release --features judge -- legion --wasm runs/starter.wasm --seed 137 --order 1 --replay legion.replay.html
```

The viewer is self-contained. Drag to pan, scroll to zoom and use the arrow keys to step. Enable posts to see destinations. Trails help locate the first unnecessary turn. The viewer samples every third tick while the judge measures every tick.

## Courses

| Course | Moving units | Challenge |
|---|---:|---|
| open | 20 | Maintain formation and stop without unnecessary turns |
| gate | 24 | Share one tank-width opening between opposing convoys and pedestrians |
| through | 32 | Pass 25 parked vehicles without displacing them |
| intersection | 36 | Four-way conflict with mixed turning speeds |
| warehouse | 89 | Navigate staggered rows of shelving |
| chicane | 16 | Plan through three offset passes |
| bypass | 72 | Split opposing traffic around a central island |
| merge | 50 | Converge on a shared narrow road |
| evacuation | 432 | Exchange destinations through two banks of exits |
| redirect | 25 | Adapt to a replacement order during approach |
| thousand | 1,000 | Balance five crossings with different capacities |
| legion | 2,000 | Handle twice the frontage and traffic |

An additional `--scene stress` test moves 10,000 pedestrians across open ground. It measures scaling separately from the 12-course score. Some tasks, including open and through, are fixed controls under rotations, reflections and permutations. Other families change geometry or order timing.

## Implement a solver

Edit [src/solver.rs](src/solver.rs) and its submodules. Preserve `Solver: Default` and this method.

```rust
pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command])
```

The judge starts a fresh instance at tick zero. Indices are stable within a case. Each call receives an immutable snapshot and zeroed commands. Set each desired velocity in world units per second. Zero requests braking. A bystander has no goal and should stay near its starting position. Goals can change during a run. The planner receives no future orders or seed.

The grid uses 10-unit cells. Time advances at 30 Hz. Heading uses radians from +X with +Y downward. Vehicles accelerate along their heading and pivot. Infantry accelerate in any direction. Terrain sweeps, rotation tests and two simultaneous contact correction passes are in [src/physics.rs](src/physics.rs). The solver must anticipate congestion because residual overlaps can persist.

| Actor | Hull | Speed | Acceleration | Turn rate in rad/s |
|---|---|---:|---:|---:|
| Tank | 32 × 20 | 48 | 55 | 1.65 |
| Car | 24 × 16 | 72 | 95 | 2.4 |
| Infantry | Disc of radius 2.5 | 38 | 160 | 7 |

## Verify the benchmark

```sh
cargo fmt --all -- --check
cargo clippy --release --all-features --all-targets --locked -- -D warnings
cargo clippy --release --lib --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --release --features judge --locked
python3 -m unittest discover -s scripts
```
