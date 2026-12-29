# Record a movement case from the Rust game

Use this track to turn a movement problem into a repeatable input for competing planners. The recorder runs in the source game's headless movement lab, with its retail definitions, map, collision grid and group command executor. Only the recorder requires that installation. Keep captured inputs and derived replays local unless you have permission to distribute the map data.

From the game repository, run the following commands with new output names.

```sh
mkdir -p TrafficChallenge/runs
cd GeneralsRust
cargo run -p generals_main --bin traffic_lab -- --capture army ../TrafficChallenge/runs/army.json
cd ../TrafficChallenge
cargo run --release --locked -- --trace runs/army.json --replay runs/army.replay.html
python3 scripts/bench.py build runs/starter.wasm
cargo run --release --locked --features judge -- --trace runs/army.json --wasm runs/starter.wasm --json
```

Try `one` for calibration, `army` for a mixed 140-unit group, `join` for arrivals among bystanders, or `swap` for opposing orders. The recorder also accepts the lab's named mass crossings. Keep the input identical for every comparison. Record its hash with the module and judge hashes. Imported runs have a fixed orientation and actor order and stay separate from public rankings. The HTML viewer supports side-by-side comparison of two planners on the same capture.

## What crosses the boundary

The versioned JSON envelope uses `schema = "traffic-trace-1"`, `hz = 30`, tick count, grid dimensions, world units per cell, initial solid cell indices and a numeric map of units. Each unit supplies kind, squad, initial position and velocity, heading in radians, half-extents, speed, acceleration, turn rate, spawn tick, optional removal tick and a list of tick/point orders. Coordinates are game X/Z relative to the pathfinding origin. The recorder negates the game's yaw for the judge's positive-angle convention. The planner sees orders only when dispatched. Terrain changes use triples of tick, blocked flag and row-major indices. Surface triples use Firm, Mud or Exposed instead of a flag.

The importer validates the 30 Hz rate, coordinates, event bounds, per-unit order sequence, map bounds, dimensions, profile consistency and initial wall clearance. It supports up to 10,000 actors, 54,000 ticks, 1,024 cells per axis, one initial movement profile per class and a 32 MiB local input. Actors with differing releases or lifetimes get distinct cohorts. A retirement drops the actor from the final arrival denominator.

The lab records its designated participants and their issued formation posts, including reassignments. Ground and obstacle changes are sampled at 2 Hz. Fire, gas and fallout become exposure, while wet or icy terrain becomes low grip. The judge re-simulates motion with its own physics and scores final goals and movement quality. Combat, economy, the game's internal steering and exact intermediate trajectories are outside this format. Replay comparison answers how two planners handled the same inputs. It does not establish engine parity.
