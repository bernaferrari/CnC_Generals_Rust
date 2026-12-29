# Traffic Challenge

**Can your planner get everyone through a bottleneck in real time?** Route tanks, cars and pedestrians through a changing road network. A Rust simulator owns motion, collisions and scoring. Your solver sees the same snapshot as every other entrant and chooses one velocity per controlled actor, 30 times a second.

Version **0.5** runs offline after setup. It needs no game, assets, GPU, account or server. Start with six quick courses, compare four reference policies on 30 standard courses, then measure the cost of scaling to 100,000 actors.

[Read the blind pilot](PILOT.md) to see how three coding agents performed when the roads and objectives changed. Version 0.5 adds 28 courses, new movement penalties and Wasm ABI 4. Rebuild solver sources for this release. Keep scores separate from the frozen [0.4 reference](https://github.com/bernaferrari/CnC_Generals_Rust/tree/786e737d4d/TrafficChallenge).

**Start with the player experience.** Compare [control quality](CONTROL.md), [battlefield orders](BATTLEFIELD.md), [group orders and logistics](LOGISTICS.md), [scaling and endurance](PERFORMANCE.md) or a [recorded game case](TRACES.md). The standard 30-course layout remains the common comparison. Harder tasks have separate standings so that a good highway result cannot hide a broken factory.

## Play in the browser

Open the release site's `index.html` and choose **Try live demo**. Playground runs the benchmark's Rust movement code, four built-in planners and per-unit arrival and stall checks in WebAssembly at 30 Hz. Canvas 2D shows the latest positions, trails and orders. The site includes the module and runs offline.

Start with **Mixed armor**. Six light tanks (22×14, 68 units/s) catch a column of four heavy tanks (44×28, 30 units/s) while six medium tanks (32×20, 48 units/s) approach from the other side. The upper gap is 20 units wide. Heavy tanks need the 90-unit lower road. Compare Starter and Direct to see how they handle the two crossings. These are synthetic profiles with different acceleration and turn limits. All three use the same tracked movement, reversing and hull collision rules.

Select a numbered squad and click or tap to translate its formation. The whole formation must fit on clear ground. On a focused map, use arrows to aim, Enter to issue the order and Space to pause. A new order gives you another full course interval. Switching planners or courses resets the simulation. The clock pauses offscreen.

Playground includes five standard courses and all five armor courses at seed zero. Try **Back out** with Direct and switch on **Reverse squad 1** to free the heavy tanks. The switch changes the gear for the selected squad. The planner keeps steering. A new map order replaces that squad’s pending orders. Restart restores the original orders and gears.

Drag the timeline to pause and inspect a turn. Arrow keys on the slider move one tick at a time. Rewinding restores orders and reverse gear at that instant. Play continues with the recorded commands. Issuing a new order or changing gear after rewinding replaces the later commands.

The published leaderboard and recordings preserve the original 0.5 measurements. The current Starter in the playground and source archive accounts for rotated corners, extra vehicle clearance and opposing lanes. Rebuild each entry and judge them together for a fresh comparison.

Browser runs are unranked. The browser also runs the physics in Wasm, while the official judge runs physics natively. Small numerical differences can change crowd outcomes. Use the judge for competition and the replay lab for exact recorded results.

## See a run

Use stable Rust with Cargo, Python 3.10+ and Git. This release was tested with rustc 1.99.1. The first build downloads locked dependencies. The native preview skips the WebAssembly runtime.

```sh
mkdir -p runs
cargo run --release --locked -- gate --replay runs/gate.replay.html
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

## How to interpret a run

Actor permutations hold geometry fixed. Order sensitivity includes changes in the simulator, including boarding tie-breaks and floating-point contact accumulation, as well as the planner’s own tie-breaks. Compare planners under exactly the same permutations. Test several layouts before drawing conclusions from a close result.

The vehicle model makes some RTS simplifications. Cars can pivot in place. Vehicle collisions split the position correction evenly between vehicles, including different tank classes. Infantry yield to vehicles. These rules favor predictable traffic over rigid-body fidelity.

## Pick a workload

| Command after the module names | Default evaluation | What it measures |
|---|---|---|
| `--suite quick` | 6 cases | Open ground, gate, intersection, dispatch, collapse and warehouse |
| `--suite standard` or omit | 30 courses × 2 seeds × 2 actor orders | Main score over 120 cases per solver |
| `--suite armor` | 5 courses | Different hull sizes, passing, reversing, regrouping and yielding |
| `--suite tactics` | 5 courses | Live formation orders and changes of direction, scored separately |
| `--suite control` | 6 courses | Order interruptions, rapid clicks, yielding, kiting, formation changes and fallback |
| `--suite dynamics` | 5 courses | Artillery, reinforcements, wrecks, production and changing grip |
| `--suite battlefield` | 11 courses | Control and dynamics together |
| `--suite groups` | 3 courses | Assign a hundred units to positions around one click |
| `--suite logistics` | 5 courses | Supply, repair, boarding, tunnel capacity and separate road decks |
| `--suite scale` | 8 courses | Sleeping units, route reuse, sparse changes, bursts and churn |
| `--suite endurance` | 2 courses | Ten and thirty simulated minutes |
| `--suite field` | 7 courses | Orders under changing conditions, also in standard |
| `--scene surge` | 50,000 pedestrians | Opposed flows and constrained crossings at scale |
| `--suite extreme` | 7 cases, 100 to 100,000 pedestrians | Population cost at fixed density on open ground |
| `--scene marathon` | 10 simulated minutes | Sustained warehouse throughput and long stalls |
| `--scene NAME` | 1 case | Diagnose a particular behavior |

Generate a fresh pack with `python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2`. Pass `--pack ../private.json --repeat 3` to the judge to check unseen layouts, actor order sensitivity and deterministic outcomes. A pack overrides the default seeds and orders. Keep it outside all contestant copies. The [protocol](PROTOCOL.md) explains blind evaluations, paired intervals, exact scoring and the Wasm interface.

### Reference results

```sh
python3 scripts/bench.py build runs/direct.wasm --baseline direct
python3 scripts/bench.py build runs/flow.wasm --baseline flow
python3 scripts/bench.py judge runs/starter.wasm runs/direct.wasm runs/flow.wasm runs/hybrid.wasm --reference starter.wasm --out runs/reference.json
python3 scripts/bench.py judge runs/direct.wasm runs/hybrid.wasm --suite extreme --repeat 3 --out runs/scaling.json
```

| Policy | Strategy | Standard score | Settled |
|---|---|---:|---:|
| Starter | Reserve lanes, schedule convoys and steer locally | 45.95 | 11,623 / 19,808 |
| Direct | Aim at the post and brake | 18.77 | 11,662 / 19,808 |
| Flow | Follow one reverse breadth-first field per formation | 25.66 | 9,999 / 19,808 |
| Hybrid | Choose between reservations, crowd flow, crossing phases and parking approaches | 49.58 | 12,945 / 19,808 |

These are quality scores measured during development on a shared Apple silicon machine. The timing column in the generated report determines eligibility for that run. Courses have equal weight. Pooled arrivals give more influence to crowded maps. Neither the public seeds nor one machine establish a universal ranking. Performance limits apply to the slowest case. Use the same runner for every entry in a match.

### Run independent coding agents

From a clean judge checkout, create a new repository per attempt. No private packs, build outputs or results are copied.

```sh
python3 scripts/bench.py split --blind ../agent-a ../agent-b ../agent-c
```

With `--blind`, each repository includes the starter, 23 practice courses and the full planner interface. The organizer keeps the field, tactics, battlefield, groups, logistics, scale and endurance generators and three alternative policies. Omit the flag for an open round. Only use fresh, isolated workspaces for a blind round. Removing files cannot prevent a contestant from reading a shared parent directory or fetching the public release.

Give each agent the same environment, time and spend budget. A sample prompt follows. Give each attempt a different module filename.

> Read AGENTS.md. Improve the planner on unseen layouts and order permutations. Preserve easy-course performance, keep every formation moving and meet the tick budget. Inspect the first failure in a replay. Add a regression test. Work only in src/solver.rs and src/solver/. Build with python3 scripts/bench.py build runs/agent-a.wasm. Report the gains, cost and worst regression.

```sh
python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2
python3 scripts/bench.py judge runs/starter.wasm ../agent-a/runs/agent-a.wasm ../agent-b/runs/agent-b.wasm ../agent-c/runs/agent-c.wasm --pack ../private.json --repeat 3 --out runs/match.json
```

For an agent trial, record the published seed pack commitment as `pack_sha256` in the attempt ledger. Keep the pack itself private until judging ends. The trial report distinguishes blind practice, public runs and custom packs from committed evaluations. Use fresh layouts and at least three repeats when comparing planners. The quick run is for iteration.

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
| manhattan | 64 | Deliver to interior posts and cross a grid of 25 city blocks |
| emergency | 61 | Admit a late priority car into opposing traffic |
| reversal | 36 | Change direction with alternating demand and ramp closures |
| escort | 19 | Keep guards within range of their lead tank |
| gridlock | 24 | Unwind four queues already at the junction |
| parking | 24 | Turn out of an aisle into individual bays |
| rush | 180 | Absorb three waves sharing a single passage |
| construction | 40 | Replan around a temporary diversion and reopening |
| deadline | 240 | Choose between a short queueing route and a longer walk |

### Field courses

| Course | Controlled movers | Challenge |
|---|---:|---|
| airdrop | 25 | Keep 13 troops within 75 units of the supply drop for six continuous seconds, then extract |
| withdrawal | 72 | Advance a mixed column and reverse direction when orders change |
| relief | 20 | Bring two waves through to a position held by 40 stationary troops |
| causeway | 109 | Weigh a narrow firm road against a muddy ford with opposing traffic |
| crossfire | 60 | Trade exposure on the short route for two narrow safe flanks |
| civilian | 56 | Cross the route of 16 independently driven cars without stranding them |
| motorpool | 48 | Deploy from three yards through offset gates of varying width |

These are synthetic situations. Exposure costs points, and all units keep moving under the same collision rules. There is no simulated weapon fire. Inspect `airdrop` and `crossfire` replays for the pickup circle and exposure overlay.

### Armor

This suite has its own score. The 30 standard courses and their weights stay unchanged. Rebuild older modules to include the [armor class support marker](PROTOCOL.md#wasm-interface-for-other-languages). The referee uses the same motion, collision and control penalties as standard runs.

| Course | Movers | What to watch |
|---|---:|---|
| mixed-armor | 16 | Light tanks can take a 20-unit shortcut. Heavy tanks must share the wider crossing. |
| passing | 15 | Priority scouts catch a slow column. Pass in the parallel lane and merge against oncoming traffic. |
| backout | 9 | Three heavy tanks face into bays too narrow to turn around. Scouts cross behind them. |
| regroup | 16 | A split platoon receives intermediate posts for 16 seconds. Earn order credit before the next push. |
| right-of-way | 19 | Heavy reinforcements receive priority orders after four to six seconds. Limit their delay without stranding either column. |

```sh
python3 scripts/bench.py build runs/entry.wasm
python3 scripts/bench.py judge runs/entry.wasm --suite armor --repeat 2 --out runs/armor.json
cargo run --release --locked -- backout --replay runs/backout.html
```

To compare planners across layouts, add a seed pack with several orders as described under **Pick a workload**. Blind practice copies include the class definitions and guest adapter. The organizer retains these courses.

### Tactical orders

Run `python3 scripts/bench.py judge runs/starter.wasm runs/hybrid.wasm --suite tactics --out runs/orders.json`. The orders report separates responses to changing commands from final arrivals. Replays show each intermediate order and the credit earned on each leg. These five courses are a separate test of control under changing orders.

| Course | Controlled movers | Decision |
|---|---:|---|
| screen | 24 | Track moving formation posts as the anchor changes direction and 16 neutral cars cross |
| waypoints | 24 | Reach two successive orders on opposite sides of a switchback road |
| scatter | 64 | Disperse into four groups, then regroup through two breaks in cover |
| peel | 24 | Redirect only the two outer squads to the flanks while the middle squad keeps going |
| hull-down | 12 | Advance into tight firing bays, back out under orders, then advance again |

## Implement a solver

Replace [src/solver.rs](src/solver.rs) and its submodules. Implement `Default` and keep the method signature.

```rust
pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command])
```

A fresh solver starts at tick zero. Actor indices remain stable within a case. Skip vacant slots with `!agent.active()`. Use the current goal, any shared rally radius and the live facility to choose a destination. Write desired velocities in world units per second. Commands start at zero, which requests braking. A tank can set `commands[id].reverse = true` to back toward its desired velocity at up to 60% of local top speed. Use the same world-space velocity convention in either gear. Cars and infantry ignore the flag. A unit without a goal may be a bystander or awaiting release. Bystanders can make room, but moving them incurs a drift penalty. Check for new goals every tick and invalidate cached paths when `grid.revision` changes. Read `grid.objective` for priorities, escort range, deadlines, shuttle work, pickup conditions and the independent group. The judge drives that group. The planner receives no seed or future event list.

Time advances at 30 Hz with 10-unit cells. Heading is radians from +X, with +Y down. Vehicles pivot and accelerate along their heading. Pedestrians accelerate in any direction. [Physics](src/physics.rs) sweeps hulls against terrain and resolves simultaneous contacts in two passes. Plan for unresolved overlap and the cost of pushing neighbors.

| Actor | Nominal hull | Speed | Acceleration | Turn rate in rad/s |
|---|---|---:|---:|---:|
| Tank | 32 × 20 | 48 | 55 | 1.65 |
| Car | 24 × 16 | 72 | 95 | 2.4 |
| Infantry | Disc of radius 2.5 | 38 | 160 | 7 |

Use `grid.half(kind)`, `grid.speed(kind)`, `grid.accel(kind)` and `grid.turn_rate(kind)` for the current layout. Use `grid.limits(kind, position)` for local speed, acceleration and turn rate. Grip affects braking and steering. Check `grid.ground_at(position)` for mud, exposure and closing roads. Read [the protocol](PROTOCOL.md#scoring) before trading smoothness for arrivals.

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

Use the same judge and solver binaries across the nine core reports. The optional armor series has its own judge and solver hashes. After running the reference, scaling, tactical orders and parking commands above, package a public example site from a clean release checkout. A new output directory keeps different releases separate.

The reference Hybrid module exceeds the 64 MiB Wasm limit on the load suite. The judge returns a nonzero status and saves the disqualification alongside Starter. Check the failure before continuing with the replay commands. The publisher accepts a memory disqualification in a performance suite only when at least one planner completed it. It removes the local backtrace and gives the failed planner no score.

Building the site requires Node.js 24, npm and the Rust target installed by `rustup target add wasm32-unknown-unknown`. The publisher type-checks the React and TypeScript code, compiles Tailwind CSS, and renders the page with public results. The site uses shadcn/ui with Base UI primitives. Shared controls live in `web/src/components/ui`. Running the benchmark and opening a published site or replay require no Node.js installation.

```sh
npm ci --prefix web
for suite in control dynamics groups logistics endurance; do
  python3 scripts/bench.py judge runs/starter.wasm runs/hybrid.wasm --suite "$suite" --out "runs/$suite.json"
done
# A partial round exits nonzero. Keep the JSON for inspection.
python3 scripts/bench.py judge runs/starter.wasm runs/hybrid.wasm --suite scale --out runs/scale.json
for scene in screen scatter artillery transport; do
  cargo run --release --locked --features judge -- "$scene" --wasm runs/starter.wasm --replay "runs/$scene.replay.html"
done
for scene in intersection airdrop crossfire; do
  cargo run --release --locked --features judge -- "$scene" --seed 137 --wasm runs/starter.wasm --replay "runs/$scene.replay.html"
done
git archive --prefix=TrafficChallenge/ -o ../TrafficChallenge-0.5.zip HEAD
python3 scripts/publish.py runs ../TrafficChallenge-site-0.5 --zip ../TrafficChallenge-0.5.zip
```

Open `index.html` locally or serve the directory as static files. The playground runs unranked simulations in WebAssembly. Choose **Compare** for two synchronized runs with the original orders. Each time shows the first tick of the current uninterrupted all-settled state, including the half-second hold. New orders or movement can invalidate it. Zoom with + and −, drag to pan, and press 0 to fit the map. In solo mode, select a squad, then tap the map or use the arrow keys and Enter.

The link button copies the course and planners or the selected replay pair. Live links start a new run from the original orders. Share a hosted URL across machines. Local file links refer to the path on your computer.

To include the separate armor results, pass `--armor runs/armor-series` to the publisher. That directory must contain `comparison.json` for all five armor courses, all four planners, seeds 0, 9, 194, 683, 724, 8085, 98310 and 263455, and actor orders 0 and 1. Include all 20 seed-zero, order-zero recordings under `replays/<course>-<planner>.html`. The publisher checks each outcome against the report and builds offline comparisons only for matching initial scenes.

Only use public development data here. Keep organizer reports and packs private until the competition closes.
