# Traffic Challenge

**Can your planner get everyone through a bottleneck in real time?** Route tanks, cars and pedestrians through a changing road network. A Rust simulator owns motion, collisions and scoring. Your solver sees the same snapshot as every other entrant and chooses one velocity per actor, 30 times a second.

Version **0.3** runs offline after setup. It needs no game, assets, GPU, account or server. Start with six quick courses, compare four reference policies on 23 standard courses, then measure the cost of scaling to 100,000 actors.

## See a run

Use stable Rust with Cargo, Python 3.10+ and Git. This release was tested with rustc 1.99.1. The first build downloads locked dependencies. The native preview skips the WebAssembly runtime.

```sh
cargo run --release --locked -- gate --replay gate.replay.html
```

Open the HTML file locally. Select an actor to see its route, filter by formation, or jump to a stall. Heatmaps show where actors spent time and where traffic slowed. The chart keeps timing and overlaps for every tick. Positions are sampled at up to 10 Hz, capped at 1.2 million recorded poses. Event bookmarks identify the exact tick and the displayed sample.

## Run the competition judge

```sh
rustup target add wasm32-unknown-unknown
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py build runs/hybrid.wasm --baseline hybrid
python3 scripts/bench.py judge runs/starter.wasm runs/hybrid.wasm --suite quick --out runs/quick.json
```

Open **runs/quick.html**. The report shows scores, time budgets, weakest formations, layout sensitivity, the quality versus time frontier and low-scoring cases to replay. Raw case outcomes and timings are in the adjacent JSON. The first judge build compiles Wasmtime and can take several minutes.

Try the two planners side by side. Open the starter replay, choose **Compare replay** and select the hybrid file. Both runs need the same course, seed and actor order.

```sh
cargo run --release --locked --features judge -- parking --seed 137 --wasm runs/starter.wasm --replay runs/starter.replay.html
cargo run --release --locked --features judge -- parking --seed 137 --wasm runs/hybrid.wasm --replay runs/hybrid.replay.html
```

On this layout the starter drives into the dividers. The hybrid planner traces each bay back to an open aisle and fills the far end first. Compare the time it spends waiting with the number of cars that actually park.

## Pick a workload

| Command after the module names | Default evaluation | What it measures |
|---|---|---|
| `--suite quick` | 6 cases | Open ground, gate, intersection, dispatch, collapse and warehouse |
| `--suite standard` or omit | 23 courses × 2 seeds × 2 actor orders | Main score over 92 cases per solver |
| `--suite extreme` | 7 cases, 100 to 100,000 pedestrians | Population cost at fixed density on open ground |
| `--scene marathon` | 10 simulated minutes | Sustained warehouse throughput and long stalls |
| `--scene NAME` | 1 case | Diagnose a particular behavior |

Generate a fresh pack with `python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2`. Pass `--pack ../private.json --repeat 3` to the judge to check unseen layouts, actor order sensitivity and deterministic outcomes. A pack overrides the default seeds and orders. Keep it outside all contestant copies. The [protocol](PROTOCOL.md) explains blind evaluations, paired intervals, exact scoring and the Wasm interface.

### Reference results

```sh
python3 scripts/bench.py build runs/direct.wasm --baseline direct
python3 scripts/bench.py build runs/flow.wasm --baseline flow
python3 scripts/bench.py judge runs/starter.wasm runs/direct.wasm runs/flow.wasm runs/hybrid.wasm --reference starter.wasm --out runs/reference.json
python3 scripts/bench.py judge runs/direct.wasm runs/hybrid.wasm --suite extreme --repeat 2 --out runs/scaling.json
```

| Policy | Strategy | Standard score | Settled |
|---|---|---:|---:|
| Starter | Reserve lanes, schedule convoys and steer locally | 57.41 | 10,218 / 18,248 |
| Direct | Aim at the post and brake | 23.69 | 10,568 / 18,248 |
| Flow | Follow one reverse breadth-first field per formation | 42.31 | 8,780 / 18,248 |
| Hybrid | Choose between reservations, crowd flow, crossing phases and parking approaches | 65.31 | 11,546 / 18,248 |

These are development measurements on Apple silicon. Courses have equal weight. Pooled arrivals give more influence to crowded maps. Neither the public seeds nor one machine establish a universal ranking. Performance limits apply to the slowest case. Use the same runner for every entry in a match.

### Run independent coding agents

From a clean judge checkout, create a new repository per attempt. No private packs, build outputs or results are copied.

```sh
python3 scripts/bench.py split ../agent-a ../agent-b ../agent-c
```

Give each agent the same environment, time and spend budget. A sample prompt follows. Give each attempt a different module filename.

> Read AGENTS.md. Improve the planner on unseen layouts and order permutations. Preserve easy-course performance, keep every formation moving and meet the tick budget. Inspect the first failure in a replay. Add a regression test. Work only in src/solver.rs and src/solver/. Build with python3 scripts/bench.py build runs/agent-a.wasm. Report the gains, cost and worst regression.

```sh
python3 scripts/bench.py judge runs/starter.wasm ../agent-a/runs/agent-a.wasm ../agent-b/runs/agent-b.wasm ../agent-c/runs/agent-c.wasm --out runs/match.json
```

For outside submissions accept **compiled .wasm only**. Run the [isolated judge](isolation/README.md) on a disposable runner using trusted sources. Keep the same judge and workload throughout a round. The [coding agent track](PROTOCOL.md#coding-agent-track) records multiple attempts, including misses and overspending.

## Standard courses

| Course | Movers | Challenge |
|---|---:|---|
| open | 20 | Maintain formation and brake at the posts |
| gate | 24 | Share a single tank-width opening |
| through | 32 | Pass 25 parked vehicles without displacing them |
| intersection | 36 | Phase perpendicular streams with different turning speeds |
| warehouse | 89 | Navigate staggered shelves |
| chicane | 16 | Line up for three offset passes |
| bypass | 72 | Choose a route around an island |
| merge | 50 | Converge on a narrow shared road |
| evacuation | 432 | Swap destinations through two banks of exits |
| redirect | 25 | Replace the order during approach |
| thousand | 1,000 | Allocate five crossings of differing capacity |
| legion | 2,000 | Double the frontage and demand |
| dispatch | 48 | Keep returning to the opposite bay for fresh work |
| collapse | 30 | Divert when the main bridge closes |
| manhattan | 64 | Cross a grid of 25 city blocks |
| emergency | 61 | Admit a late priority car into opposing traffic |
| reversal | 36 | Change direction with alternating demand and ramp closures |
| escort | 19 | Keep guards within range of their lead tank |
| gridlock | 24 | Unwind four queues already at the junction |
| parking | 24 | Turn out of an aisle into individual bays |
| rush | 180 | Absorb three waves sharing a single passage |
| construction | 40 | Replan around a temporary diversion and reopening |
| deadline | 240 | Choose between a short queueing route and a longer walk |

## Implement a solver

Replace [src/solver.rs](src/solver.rs) and its submodules. Implement `Default` and keep the method signature.

```rust
pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command])
```

A fresh solver starts at tick zero. Actor indices remain stable within a case. Write desired velocities in world units per second. Commands start at zero, which requests braking. No goal means a bystander or a group awaiting release. Leave them in place. Check for new goals every tick and invalidate cached paths when `grid.revision` changes. Read `grid.objective` for priorities, escort range, deadlines and shuttle work. The planner receives no seed or future event list.

Time advances at 30 Hz with 10-unit cells. Heading is radians from +X, with +Y down. Vehicles pivot and accelerate along their heading. Pedestrians accelerate in any direction. [Physics](src/physics.rs) sweeps hulls against terrain and resolves simultaneous contacts in two passes. Plan for unresolved overlap and the cost of pushing neighbors.

| Actor | Nominal hull | Speed | Acceleration | Turn rate in rad/s |
|---|---|---:|---:|---:|
| Tank | 32 × 20 | 48 | 55 | 1.65 |
| Car | 24 × 16 | 72 | 95 | 2.4 |
| Infantry | Disc of radius 2.5 | 38 | 160 | 7 |

Use `grid.half(kind)`, `grid.speed(kind)`, `grid.accel(kind)` and `grid.turn_rate(kind)` for the current layout. Grip affects braking and steering. Read [the protocol](PROTOCOL.md#scoring) before trading smoothness for arrivals.

## Verify and share

```sh
cargo fmt --all -- --check
cargo clippy --release --all-features --all-targets --locked -- -D warnings
cargo clippy --release --lib --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --release --all-features --locked
python3 -m unittest discover -s scripts
python3 -m unittest isolation.test_run
python3 scripts/bench.py report runs/reference.json --out runs/standings.html
```

After running the reference, scaling and parking commands above, package a public example site from a clean release checkout. A new output directory keeps different releases separate.

```sh
git archive --prefix=TrafficChallenge/ -o ../TrafficChallenge-0.3.zip HEAD
python3 scripts/publish.py runs ../TrafficChallenge-site-0.3 --zip ../TrafficChallenge-0.3.zip
```

Open `index.html` locally or serve the directory as static files. Only use public development data here. Keep organizer reports and packs private until the competition closes.
