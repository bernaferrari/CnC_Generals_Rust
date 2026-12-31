# Local steering comparison

Use these two consumers to evaluate an unpublished Rust planner. Supply trusted local checkouts. The game, the benchmark and the planner keep separate manifests and histories. Nothing here downloads a planner or changes the movement rules in normal builds.

## Compare against the independent referee

Run from the game repository root with the sibling checkouts shown below. The script builds an out-of-tree native executable and prints CSV. Specify course names to limit the run. The default seed is zero.

```sh
python3 TrafficChallenge/local_planner/run.py compare --kit ../rts-motion-kit --challenge ../TrafficChallenge
python3 TrafficChallenge/local_planner/run.py compare --check gate
SEED=7 python3 TrafficChallenge/local_planner/run.py compare open gate intersection
INCLUDE_LEGACY=1 python3 TrafficChallenge/local_planner/run.py compare gate
```

The referee owns motion, collisions and scoring. The CSV includes Starter and Flow controls and a coordinated candidate. This is an experiment with one ground layer, regular orders and static objectives. The candidate uses the kit's `rts_traffic::passage` interface.

On a straight divider with one opening and clear banks, the candidate derives the gap from the occupancy grid and runs the kit's queue. A direction field can lead a tank's center along a wall while a corner hits the entrance. The queue aligns the full formation before the entrance, stages the opposing bank away from the exit and coordinates the direction change. A map revision or a new destination invalidates the crossing. No scene names or seeds enter the steering policy.

On other maps, Starter retains vehicle routing and infantry detours. Walkers with a clear rectangle to the goal follow a braking curve and blend in a quarter of the kit's local advice. The candidate refreshes those orders within a walker's acceleration time, capped at ten ticks. Changed orders and map revisions trigger an immediate refresh. A course without a matching divider or an eligible walker measures the Starter fallback. The older Flow blends remain available with `INCLUDE_LEGACY=1`.

`--check` exercises the real referee with 1,024 gate seeds. All ordered units must stop within tolerance without wall hits or recorded overlaps. The centered case must beat Starter on score, waiting and turning. The tests also exercise invalidation and reject open terrain and multiple gaps.

These are native development checks. They do not provide guest memory, fuel or official Wasm judge scores. Compare outcomes first. Timing varies with host load.

## Run the game

```sh
python3 TrafficChallenge/local_planner/run.py game --check --kit ../rts-motion-kit men army gate thousand-return-clear thousand
```

The game needs the usual local retail data, Cargo build tools and space for a fresh optimized build. The script exports the committed GeneralsRust tree into a temporary directory. Uncommitted changes are excluded. The first run builds the unmodified control. The second adds the external dependency and steering adapter only inside that temporary tree. The script expects one specific hook in the committed source and fails if it moves. Two focused tests exercise both motion rules, the speed cap, opposite proposals and route authority. With `--check`, the runner compares misses, remaining overlaps and active moves for each course. It also compares settling time and turning when the control fully arrives and stops. A regression exits with a diagnostic after both runs. Tick cost is reported separately because load varies.

The game experiment refines existing batched Enhanced infantry predictions. Nearby movers keep their measured velocity in the prediction even when the host owns their orders. Otherwise a moving tank appears parked and walkers repeatedly change passing sides. The candidate accepts a nonzero suggestion only when it follows the route within about 2.6 degrees. The first sidestep offered by the planner is about 15 degrees. Those turns retain the native hull-aware decision. Accepted speeds never exceed the unit's march speed.

Serial decisions, explicit yield requests, reserved paths and doorway queues retain host control. Consequently the game's small gate scene exercises the existing doorway policy. Only the separate referee uses the kit's single-lane queue. The experiment pays for both planners when a batch is eligible. The game owns acceleration, collision resolution, order completion and persistence. Classic has no external planning step.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
