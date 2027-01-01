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

On more complex terrain with at least five separate obstructions along a row or column, vehicles request routes on departure. Elsewhere the controller tries a detour after a second below 15% speed. It budgets two searches per tick and one attempt per actor per order. Eight-connected A* penalizes narrow cells and removes unnecessary bends. The search reuses its heap and tile arrays and caches clearance costs while the vehicle footprint stays the same. Changing orders or grid revision clears paths and costs. Groups over 512 stay on shared guidance. The detour uses a single ground plane and estimates clearance from half width. After two seconds stalled against a wall, an individually routed vehicle checks rear clearance and backs straight up for at most a second or 60% of its length. This leaves room to rotate. A new order or map revision cancels the maneuver. Coordinated formations keep their turn assignments. No course names or seeds enter the steering policy.

`--check` runs the real local referee. All 24 orders must settle without wall contact or recorded overlaps across 1,024 gate variants. On the centered gate, score, jam time and turning must beat Starter. Both large crossings must beat Starter on arrivals and score with no final overlap or wall tick on seeds 0, 13 and 42. The open road and intersection must finish without overlap, wall contact, significant turning or queuing across 128 seeds each. Other checks exercise delayed releases, redirection, clearance cache invalidation, opposing traffic around an island, parking and staggered openings. Timing remains a separate measurement because host load varies. Native timings do not measure Wasm judge cost.

## Game

```sh
python3 TrafficChallenge/local_planner/run.py game --check --kit ../rts-motion-kit
python3 TrafficChallenge/local_planner/run.py game thousand-return thousand-return-clear thousand-outbound thousand-staggered thousand
```

Without course names, the runner checks all 14 ordinary orders, four diagnostic controls and three mass crossings. It needs local retail data and space for an optimized build. It exports the committed GeneralsRust tree and prints the revision. It builds and runs the unmodified control before adding the kit to that temporary copy. Hook checks stop the build if the expected source changes.

The experiment replaces both Enhanced steering paths and disables the game's doorway steering, infantry flow and post-step yield controller. It retains issued orders, formation assignments, route finding, hull sweeps, combat and scoring. Classic receives no kit commands. Each world owns its own controller. The snapshot includes stationary units and skips issuing commands to vehicles in reverse or waiting for a path. Ordinary advice expires when the route lead changes. Gate commands track the final destination across intermediate waypoint changes. Parking requires a matching assigned post. The adapter forwards pending stops directly because the removed yield pass used to deliver them.

### Gate clearance

The grid leaves a two-cell opening for a two-cell-wide vehicle. Even a small off-center approach can leave the front of a turning hull pinned against the lip. A heading alone also lets the wheels on different surfaces pull the vehicle off line. The controller probes for a short straight divider with clear banks, queues compatible vehicles, holds the opposing stream off the exit and points nearby pedestrians through the center. With at most two queued vehicles and no pedestrians near the opening, the waiting driver uses the nearer shoulder. A longer lookahead brings that driver back onto the centerline without a sharp turn.

For a nearly aligned approach the adapter also suppresses split-grip yaw and corrects lateral velocity before the sweep. The correction is limited to half the vehicle's speed and the resulting velocity is capped at its march speed. The game still checks the swept hull. This is a change to the chassis inputs beyond the earlier velocity-only interface. The benchmark measures the combined controller and adapter.

### Vehicle recovery and contacts

Some orders start inside blocked terrain. Rejecting every steering suggestion whose endpoint is blocked can prevent a vehicle from ever getting out. Fleet advice is checked by the host sweep. Columns with many blocked starts use a higher minimum speed for nonzero requests and can stop after a stall close to the assigned post. When a route still points sharply away from a nearby post, the controller can favor the post once the center line clears the terrain. It checks up to 64 grid cells and keeps the existing route if the check runs out of budget. This correction applies between one and six hull lengths from the post and excludes gate maneuvers. The host still checks the full swept hull. Short convoys defer escape turns and use a shorter following time. Vehicles with opposing direct orders take passing arcs. Each driver leaves the arc five vehicle lengths from its own post so it can approach without crossing the neighboring ranks. If most local vehicles are parked, the controller looks farther ahead to steer around them.

Large columns with nearly parallel orders use a common heading on the long approach. The initial direction combines three parts common heading with one part individual route. During a sharp turn the current hull direction contributes 45% of the request, so the front of the column can start turning without repeatedly stopping the vehicles behind it. Individual steering takes over within five half-lengths of each post. As the column opens up, vehicles still on intermediate legs blend 40% of the direction to their post into the waypoint direction between one and three hull lengths out. This blend cannot trigger parking. The controller skips the neighbor search when every moving unit is following the column. A changed order invalidates the group decision. This helps formation travel on clear ground. It does not solve unreachable posts or replace terrain routing.

Above 256 bodies the game adapter follows pedestrian routes directly. It clears walker intent only in the fleet input, preserving walker position, dimensions and velocity for vehicle avoidance. This saves a neighbor search per moving pedestrian and changes how vehicles predict their motion. When all active orders are on foot, the controller skips building a neighbor grid. When no walkers are moving, it passes the existing snapshot directly to the fleet. Each world owns its buffers. For large groups a nonzero cruising request retains at least 45% of march speed. After three stalled frames this falls to 15%. Zero requests remain stops. Small groups separate hostile pedestrians from the avoidance layer only when every active driver may ram them under the game's own rules. A short parallel column driving directly through these targets keeps its common heading until it clears the group or reaches the final approach.

The focused tests cover blocked corners, changes to assigned posts, turning into a column, both gate orientations, removed walls, speed limits, final approaches, column redirects, passing clearance, nearby crush targets, braking after stalls, pedestrian visibility in large groups, Classic rules and stale routes. `--check` compares missed arrivals, remaining motion and final overlap counts in every scenario. When the control finishes all orders it also compares last settling time and turning. Incomplete reports and regressions are errors. The runner collects failures across courses. The summary counts a run as improved if at least one checked value falls and none rise. A tie means all checked values match. A single increase counts as a regression. Check transient overlaps, route waits and tick costs separately. The process CPU time on POSIX includes startup, data loading and reporting. Tick timings cover simulation only.

The translated return control keeps the group size and relative order but starts on clearer terrain. Outbound and return controls separate the two streams. The staggered version delays the return order. These are diagnostic runs. The full mixed cases retain simultaneous orders and their original deadlines.

## Measured limits

The optimized game comparisons use the same export at `a9c064436a` and local kit `d949ad6`. The previous consumer was `a1c554e105`. Against the engine, the new consumer improved at least one checked metric with no regressions on 20 courses. The lone vehicle tied on all checks. The previous consumer passed 19 of 21 comparisons. The new one also passed the separate time and movement budgets on all 14 ordinary courses. The engine exceeded the movement budget on `through`.

| Game measurement | Engine | Previous consumer | New consumer |
|---|---:|---:|---:|
| Last arrival, opposing columns | 8.0 s | 7.8 s | 7.8 s |
| Last arrival, mixed gate | 19.4 s | 16.5 s | 16.5 s |
| Temporary contact, mixed gate | 2.5 pair-s | 9.0 pair-s | 9.0 pair-s |
| Average turn, two-vehicle gate | 187° | 165° | 165° |
| Last arrival, translated return | 13.5 s | 14.6 s | 13.1 s |
| Temporary contact, translated return | 5.2 pair-s | 8.4 pair-s | 5.7 pair-s |
| Missed orders, rough return | 66 | 65 | 65 |
| Still moving, rough return | 67 | 70 | 67 |
| Temporary contact, rough return | 104.2 pair-s | 296.7 pair-s | 296.0 pair-s |
| Missed orders across simultaneous crossings | 2,149 | 1,680 | 1,680 |
| Overlapping pairs at cutoff | 388 | 266 | 266 |
| Moving at cutoff | 1,669 | 1,582 | 1,582 |

The last three rows combine the simultaneous 1,000, 1,200 and 2,000 unit crossings. Their controller path is unchanged. Those three sizes still miss 360, 478 and 842 orders respectively. Transient contact, enemy counts, CPU cost and tick latency are outside the relative movement checks. Both returns informed the tuning. Changing how sharply the vehicles turn can change the order in which they reach a queue, so the timing gains need verification on other maps.

Two optimized runs of the three simultaneous crossings took 90.09 and 89.17 process CPU seconds for the engine versus 56.98 and 48.75 for the kit. That saves 36.7% and 45.3% respectively. CPU savings did not ensure a 30 Hz update. With a test build running, the kit's 2,000-unit p95 tick was 149.84 ms. After that build finished it was 35.00 ms, still above the 33.33 ms budget. Engine p95 was 44.57 and 97.27 ms. Other processes were active throughout, so these timings give a range on one machine.

On the standalone referee at `e576502`, the 30 courses have 4,952 orders in total. The table below is the earlier standalone comparison between `2d6fc79173` and `a1c554e105`. The latter added the wall recovery maneuver. The game changes above leave that separate solver unchanged.

| Seed | Previous arrivals | New arrivals | Higher score than Starter | Higher score than both references |
|---|---:|---:|---:|---:|
| 0 | 3,906 | 3,913 | 21/30 | 20/30 |
| 27 | 3,814 | 3,839 | 19/30 | 19/30 |
| 57 | 3,554 | 3,572 | 22/30 | 21/30 |

Across seeds 100–115 on eight courses, arrivals rose from 6,148 to 6,229 of 7,344. These seeds informed recovery tuning. Reversal improved from 552 to 573 of 576 and Manhattan from 448 to 494 of 1,024. Neither course recorded wall ticks or final overlaps. Backing up sometimes delayed other drivers. For example, emergency on seed 27 fell from 54 to 46 arrivals. A separate check on seeds 116–131 covered the same eight courses plus warehouse, dispatch, emergency, construction, gridlock and withdrawal. Arrivals rose from 9,996 to 10,219 out of 12,688. The new controller finished without final overlaps, down from 62. Neither version recorded a wall tick. Manhattan fell from 470 to 450 despite the improvement on the earlier seeds. The 1,000- and 2,000-unit referee courses use shared lanes and some seeds still end with overlapping pairs.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
