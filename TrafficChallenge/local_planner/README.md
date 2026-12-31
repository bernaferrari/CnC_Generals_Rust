# Local steering comparison

The two runners compare an unpublished local Rust library with the existing controllers. They build in temporary directories. Ordinary game builds have no dependency on the kit. Both comparisons use the host's scoring and collision checks. The candidate combines the kit with consumer policies in this directory. Neither comparison asks the control solver for a steering decision.

## Independent referee

Run from the game repository root with trusted sibling checkouts. The native runner writes CSV and accepts course names and a seed.

```sh
python3 TrafficChallenge/local_planner/run.py compare --kit ../rts-motion-kit --challenge ../TrafficChallenge
python3 TrafficChallenge/local_planner/run.py compare --check gate thousand legion
python3 TrafficChallenge/local_planner/run.py compare all
SEED=13 python3 TrafficChallenge/local_planner/run.py compare thousand legion
KIT_ONLY=1 SEED=42 python3 TrafficChallenge/local_planner/run.py compare thousand legion
```

The default comparison runs five courses. Pass `all` to run the referee’s full standard roster, including field missions. The default CSV has three rows per course. Starter and Flow are controls. The `kit` row never calls either solver. The older Flow blends remain optional via `INCLUDE_LEGACY=1`.

On clear, firm, straight approaches, `straight::March` checks the swept lanes once per order. It requires stationary, aligned formations and at most one type of mover per axis. The faster stream has priority. Speed limits on the other axis leave room to stop until the last crossing vehicle is observed past the conflict area. After setup the planner scans the roster twice per tick without allocating. A change in goals, roster, terrain revision or lateral alignment invalidates the schedule. This consumer shortcut handles the open road and intersection without invoking the kit's fleet planner.

For a single opening between clear banks, `passage::Crossing` aligns the convoy, stages the opposing bank and switches direction once the exit clears. For a perforated divider, `corridor::Router` assigns contiguous lanes to separated groups and keeps followers in the same file. The kit estimates departure delays for perpendicular groups. A convoy can reach the exit after slower pedestrians cross it. Same-bank walkers follow the waypoint directly on these clear banks. `fleet::Fleet` supplies local traffic avoidance for the other movers. The consumer applies braking limits, stops at the assigned post and permits reversing for nearby vehicle posts. A changed order invalidates the delay schedule. A new grid revision invalidates the router.

When an active unit spends a second below 15% of its intended speed, the adapter can try a detour around static obstacles. The adapter budgets two searches per tick and one attempt per actor per order. Each search uses eight-connected A* with a penalty for narrow cells, then removes unnecessary bends. The search reuses its heap and tile arrays. Changing orders or grid revision clears the cached paths. Groups over 512 stay on shared guidance. The detour uses a single ground plane and estimates clearance from half width. Tight corners can still stop a long vehicle. There is no special mission logic. No course names or seeds enter the steering policy.

`--check` runs the real local referee. All 24 orders must settle without wall contact or recorded overlaps across 1,024 gate variants. On the centered gate, score, jam time and turning must beat Starter. Both large crossings must beat Starter on arrivals and score with no final overlap or wall tick on seeds 0, 13 and 42. The open road and intersection must finish without overlap, wall contact, significant turning or queuing across 128 seeds each. Other checks exercise delayed exits, roster changes and route invalidation. Timing remains a separate measurement because host load varies. Native timings do not measure Wasm judge cost.

## Game

```sh
python3 TrafficChallenge/local_planner/run.py game --check --kit ../rts-motion-kit
python3 TrafficChallenge/local_planner/run.py game thousand-return thousand-return-clear thousand-outbound thousand-staggered thousand
```

Without course names, the runner checks all 14 ordinary orders, four diagnostic controls and three mass crossings. It needs local retail data and space for an optimized build. It exports the committed GeneralsRust tree and prints the revision. It builds and runs the unmodified control before adding the kit to that temporary copy. Hook checks stop the build if the expected source changes.

The experiment replaces both Enhanced steering paths and disables the game's doorway steering, infantry flow and post-step yield controller. It retains issued orders, formation assignments, route finding, hull sweeps, combat and scoring. Classic receives no kit commands. Each world owns its own controller. The snapshot includes stationary units and skips issuing commands to vehicles in reverse or waiting for a path. Ordinary advice expires when the route lead changes. Gate commands track the final destination across intermediate waypoint changes. Parking requires a matching assigned post. The adapter forwards pending stops directly because the removed yield pass used to deliver them.

### Gate clearance

The grid leaves a two-cell opening for a two-cell-wide vehicle. Even a small off-center approach can leave the front of a turning hull pinned against the lip. A heading alone also lets the wheels on different surfaces pull the vehicle off line. The controller probes for a short straight divider with clear banks, queues compatible vehicles, holds the opposing stream off the exit and points nearby pedestrians through the center.

For a nearly aligned approach the adapter also suppresses split-grip yaw and corrects lateral velocity before the sweep. The correction is limited to half the vehicle's speed and the resulting velocity is capped at its march speed. The game still checks the swept hull. This is a change to the chassis inputs beyond the earlier velocity-only interface. The benchmark measures the combined controller and adapter.

### Vehicle recovery and contacts

Some orders start inside blocked terrain. Rejecting every steering suggestion whose endpoint is blocked can prevent a vehicle from ever getting out. Fleet advice is checked by the host sweep. Columns with many blocked starts use a higher minimum speed for nonzero requests and can stop after a stall close to the assigned post. Short convoys defer escape turns, while opposing direct vehicle orders take passing arcs. For large mixed groups the adapter follows the pedestrian route directly and retains walkers as obstacles in the vehicle snapshot. Small groups separate hostile pedestrians from the avoidance layer only when every active driver may ram them under the game's own rules.

The focused tests cover both gate orientations, removed walls, speed limits, final approaches, Classic rules and stale routes. `--check` compares missed arrivals, remaining motion and final overlap counts in every scenario. When the control finishes all orders it also compares last settling time and turning. Incomplete reports and regressions are errors. The runner collects failures across courses. Check transient overlaps, route waits and tick costs separately. The process CPU time on POSIX includes startup, data loading and reporting. Tick timings cover simulation only.

The translated return control keeps the group size and relative order but starts on clearer terrain. Outbound and return controls separate the two streams. The staggered version delays the return order. These are diagnostic runs. The full mixed cases retain simultaneous orders and their original deadlines.

## Measured limits

With kit `d949ad6` and the game at `a9c064436a`, the candidate finished all 24 gate orders in 16.7 seconds versus 19.4 for the control. Temporary overlap rose from 2.5 to 11.8 pair-seconds. In the simultaneous 1,000, 1,200 and 2,000 unit crossings it cut total misses from 2,149 to 1,714 and final overlapping pairs from 388 to 279. More units remained in motion at the two smaller sizes. The relative check passed 11 of 21 courses. The clear return took 24.4 seconds versus 13.5 for the control. Both controllers missed the game's absolute movement budget on `through`.

On the standalone referee at `e576502`, the candidate scored higher than Starter on all five default courses for seeds 0, 1, 8, 13 and 42. On the full 30-course roster at seed 27 it scored higher on 13 courses. The broader roster includes missions with obstacles, special orders and loading constraints. Keep the comparison experimental.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
