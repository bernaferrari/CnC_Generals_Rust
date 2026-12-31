# Local steering comparison

Use these two consumers to evaluate an unpublished Rust planner. Supply trusted local checkouts. The game, the benchmark and the planner keep separate manifests and histories. Nothing here downloads a planner or changes the movement rules in normal builds.

## Compare against the independent referee

Run from the game repository root with the sibling checkouts shown below. The script builds an out-of-tree native executable and prints CSV. Specify course names to limit the run. The default seed is zero.

```sh
python3 TrafficChallenge/local_planner/run.py compare --kit ../rts-motion-kit --challenge ../TrafficChallenge
SEED=7 python3 TrafficChallenge/local_planner/run.py compare open gate intersection
```

The referee owns motion, collisions and scoring. Starter is the benchmark's reference planner. Flow supplies routing for both experiments. The all-unit experiment blends 35% of the steering suggestion into the requested velocity so the route can continue to turn a slow vehicle. The walker experiment changes only nonzero proposals for infantry and treats other actors as obstacles. Both preserve the route follower's final approach. This measures two integrations of local steering. It does not run the toolkit's own group routing, formation assignment, vehicle integrator or contact solver. The adapter models a single ground layer and approximates rectangular hulls by their smaller radius. Use the ordinary ground courses for this comparison.

These are native development checks. They do not provide guest memory, fuel or official Wasm judge scores. Compare outcomes first. Timing varies with host load.

## Run the game

```sh
python3 TrafficChallenge/local_planner/run.py game --kit ../rts-motion-kit men army thousand-return-clear thousand
```

The game needs the usual local retail data, Cargo build tools and space for a fresh optimized build. The script exports the committed GeneralsRust tree into a temporary directory. Uncommitted changes are excluded. The first run builds the unmodified control. The second adds the external dependency and steering adapter only inside that temporary tree. The script expects one specific hook in the committed source and fails if it moves. A focused test exercises both motion rules, verifies the consumed heading and checks that the destination remains authoritative.

The candidate asks the planner for ordinary moving ground infantry away from their final posts. The host retains the built-in predictions to handle special orders, reservations, blocked paths, stale plans and yield requests. The candidate therefore pays for both paths on large crowds. It cannot establish the cost of removing native prediction. The game still owns acceleration, collision resolution, order completion and persistence. Classic has no external planning step. Do not enable this experiment in normal builds without comparing outcomes, frame costs and save continuation.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
