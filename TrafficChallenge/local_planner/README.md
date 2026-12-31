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

For a deep straight passage with room for one lane per vehicle group, `tunnel::Tunnel` sorts groups by lateral position and reserves their lanes before dispatch. Each group starts its own clock when its orders arrive. A rank nearer the entrance goes first. Estimated time to the merge offsets each departure, so a distant car may start before the preceding car reaches the lane. Once the cars are moving, the controller scans them once per tick. A redirect, a different vehicle class or group, or a changed grid invalidates the schedule. This is a consumer policy. The single-file scheduler still handles narrow gates.

For parallel vehicle orders crossing an island or a sequence of walls, `bends::assign` plans approach and exit points before the front rank reaches the obstacle. It keeps lateral order, assigns opposing columns to opposite sides of an island and leaves perforated dividers to the lane router. This shortcut handles up to 128 vehicles. It relies on straight banks and does not predict turning clearance around arbitrary shapes.

On more complex terrain with at least five separate obstructions along a row or column, vehicles request routes on departure. Elsewhere the controller tries a detour after a second below 15% speed. It budgets two searches per tick and one attempt per actor per order. Eight-connected A* penalizes narrow cells and removes unnecessary bends. The search reuses its heap and tile arrays and caches clearance costs while the vehicle footprint stays the same. Changing orders or grid revision clears paths and costs. Groups over 512 stay on shared guidance. The detour uses a single ground plane and estimates clearance from half width. Tight corners can still stop a long vehicle. No course names or seeds enter the steering policy.

`--check` runs the real local referee. All 24 orders must settle without wall contact or recorded overlaps across 1,024 gate variants. On the centered gate, score, jam time and turning must beat Starter. Both large crossings must beat Starter on arrivals and score with no final overlap or wall tick on seeds 0, 13 and 42. The open road and intersection must finish without overlap, wall contact, significant turning or queuing across 128 seeds each. Other checks exercise delayed releases, redirection, clearance cache invalidation, opposing traffic around an island, parking and staggered openings. Timing remains a separate measurement because host load varies. Native timings do not measure Wasm judge cost.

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

Some orders start inside blocked terrain. Rejecting every steering suggestion whose endpoint is blocked can prevent a vehicle from ever getting out. Fleet advice is checked by the host sweep. Columns with many blocked starts use a higher minimum speed for nonzero requests and can stop after a stall close to the assigned post. Short convoys defer escape turns and use a shorter following time. Opposing direct vehicle orders take passing arcs. If most local vehicles are parked, the controller looks farther ahead to steer around them.

Large columns with nearly parallel orders use a common heading on the long approach. Each member retains a quarter of its own route direction and resumes individual steering within five half-lengths of the assigned post. The controller skips the neighbor search when every moving unit is following the column. A changed order invalidates the group decision. This helps formation travel on clear ground. It does not solve unreachable posts or replace terrain routing.

Above 256 bodies the game adapter follows pedestrian routes directly. It clears walker intent only in the fleet input, preserving walker position, dimensions and velocity for vehicle avoidance. This saves a neighbor search per moving pedestrian and changes how vehicles predict their motion. The adapter reuses snapshot buffers owned by each world. Small groups separate hostile pedestrians from the avoidance layer only when every active driver may ram them under the game's own rules.

The focused tests cover both gate orientations, removed walls, speed limits, final approaches, column redirects, pedestrian visibility in large groups, Classic rules and stale routes. `--check` compares missed arrivals, remaining motion and final overlap counts in every scenario. When the control finishes all orders it also compares last settling time and turning. Incomplete reports and regressions are errors. The runner collects failures across courses. Check transient overlaps, route waits and tick costs separately. The process CPU time on POSIX includes startup, data loading and reporting. Tick timings cover simulation only.

The translated return control keeps the group size and relative order but starts on clearer terrain. Outbound and return controls separate the two streams. The staggered version delays the return order. These are diagnostic runs. The full mixed cases retain simultaneous orders and their original deadlines.

## Measured limits

With kit `d949ad6` and the game at `a9c064436a`, the candidate passed the absolute movement and tick budget on all 14 ordinary scenarios. The control exceeded the deadline on `through`. In the separate relative check, the candidate matched or improved every checked metric on 15 of 21 scenarios, up from 11 with consumer `98bdda08fe`. These checks leave transient contact and CPU cost for separate review.

| Game measurement | Engine | Previous consumer | New consumer |
|---|---:|---:|---:|
| Last arrival, short convoy | 6.6 s | 7.6 s | 6.5 s |
| Last arrival, gate | 19.4 s | 16.7 s | 16.5 s |
| Temporary contact, gate | 2.5 pair-s | 11.8 pair-s | 9.0 pair-s |
| Last arrival, translated return | 13.5 s | 24.4 s | 14.6 s |
| Missed orders across simultaneous crossings | 2,149 | 1,714 | 1,690 |
| Overlapping pairs at cutoff | 388 | 279 | 242 |
| Moving at cutoff | 1,669 | 1,639 | 1,613 |

The last three rows combine the 1,000, 1,200 and 2,000 unit crossings. Every size still misses orders. In the largest crossing the previous consumer missed 850 orders and the new one missed 860. The engine missed 1,107. The relative failures were slower finishes on `swap`, `break` and `thousand-return-clear`, extra turning on `duel`, and three additional movers each on `thousand-return` and `horde`. A passing relative check does not imply that a mass crossing meets the game's absolute budget.

On the standalone referee at `e576502`, all 30 courses together have 4,952 orders. The following comparisons use the same local kit. The previous consumer was `98bdda08fe`. Seeds 0 and 27 informed the routing changes. Seed 57 was held out.

| Seed | Previous arrivals | New arrivals | Higher score than Starter | Higher score than both references |
|---|---:|---:|---:|---:|
| 0 | 3,641 | 3,906 | 19/30 | 18/30 |
| 27 | 3,553 | 3,814 | 17/30 | 17/30 |
| 57 | 3,333 | 3,554 | 22/30 | 21/30 |

Across seeds 100–115 on eight affected courses, arrivals rose from 2,028 to 6,148 of 7,344. The largest gain came from sending groups through a wide tunnel in parallel. Reversal lost seven arrivals across those seeds. The 1,000- and 2,000-unit referee courses use the existing corridor router. Their movement results were unchanged and some seeds still end with overlapping pairs. Keep the comparison experimental.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
