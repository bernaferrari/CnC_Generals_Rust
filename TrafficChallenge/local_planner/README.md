# Local steering comparison

The two runners compare an unpublished local Rust library with the existing controllers. They build in temporary directories. Ordinary game builds have no dependency on the kit. The game and referee still own physics and scoring. Neither supplies steering to the kit candidate.

## Independent referee

Run from the game repository root with trusted sibling checkouts. The native runner writes CSV and accepts course names and a seed.

```sh
python3 TrafficChallenge/local_planner/run.py compare --kit ../rts-motion-kit --challenge ../TrafficChallenge
python3 TrafficChallenge/local_planner/run.py compare --check gate thousand legion
SEED=13 python3 TrafficChallenge/local_planner/run.py compare thousand legion
KIT_ONLY=1 SEED=42 python3 TrafficChallenge/local_planner/run.py compare thousand legion
```

The default CSV has three rows per course. Starter and Flow are controls. The `kit` row never calls either solver. The older Flow blends remain optional via `INCLUDE_LEGACY=1`.

For a single opening between clear banks, `passage::Crossing` aligns the convoy, stages the opposing bank and switches direction once the exit clears. For a perforated divider, `corridor::Router` assigns contiguous lanes to separated groups and keeps followers in the same file. The kit estimates departure delays for perpendicular groups. A convoy can reach the exit after slower pedestrians cross it. Same-bank walkers follow the waypoint directly on these clear banks. `fleet::Fleet` supplies local traffic avoidance for the other movers. The consumer applies braking limits, stops at the assigned post and permits reversing for nearby vehicle posts. A changed order invalidates the delay schedule. A new grid revision invalidates the router.

These policies cover regular point-to-point movement on open ground and isolated straight dividers. They assume a single ground layer and clear approaches. They have no general maze routing or special mission logic. No course names or seeds enter the steering policy.

`--check` runs the real local referee. All 24 orders must settle without wall contact or recorded overlaps across 1,024 gate variants. On the centered gate, score, jam time and turning must beat Starter. Both large crossings must beat Starter on arrivals and score with no final overlap or wall tick on seeds 0, 13 and 42. Other checks exercise roster changes and route invalidation. Timing remains a separate measurement because host load varies. Native timings do not measure Wasm judge cost.

## Game

```sh
python3 TrafficChallenge/local_planner/run.py game --check --kit ../rts-motion-kit men army gate thousand-return-clear thousand horde legion
python3 TrafficChallenge/local_planner/run.py game thousand-return thousand-return-clear thousand-outbound thousand-staggered thousand
```

The runner needs local retail data and space for an optimized build. It exports the committed GeneralsRust tree and prints the revision. It builds and runs the unmodified control before adding the kit to that temporary copy. Hook checks stop the build if the expected source changes.

The candidate replaces both Enhanced planning paths. It bypasses the batch search, serial search, doorway steering, infantry flow and post-step yield controller. It keeps the game's issued orders, formation assignments, pathfinder, acceleration, collision sweeps and arrival tests. Classic has no kit step. In Enhanced, one snapshot includes movers, parked vehicles and infantry. A reversed, redirected or waiting unit can be visible without receiving an obsolete course. If a waypoint changes after planning, the unit follows its new route until the next snapshot. The kit never calls the native steering search.

Crowded orders can begin inside terrain. Rejecting every proposed velocity whose endpoint still touched that tile stranded vehicles there. The candidate relies on the actual swept hull for terrain contact and uses the occupancy grid to identify isolated openings. The kit supplies heading and speed. A fixed lead of one and a half cells reduces weaving as vehicles approach an exact fit. Infantry use the ordinary fleet planner so a waiting foot soldier cannot hold the entire vehicle queue. The host already brakes on approach, so the adapter preserves the final heading within a hull length of the post.

Focused tests check lateral advice, speed caps, stopping, final approaches, Classic rules and stale routes. The optional game regression check compares misses, remaining motion and final overlap counts in every scenario. When the control finishes all orders it also compares last settling time and turning. Any regression fails the check after reporting both runs. Inspect the individual reports for transient overlaps, route waits and tick costs. On POSIX the runner prints the child process CPU time, including startup, map loading and reporting. Tick timings cover simulation only.

The comparison is experimental. On game revision `0db156e882` with kit `d949ad6`, the kit reduced misses, final overlaps and process CPU on all three large mixed crossings. The strict game check still fails. More units were moving at the end of two crossings, and the gate and clear return took longer. The isolated return also missed more posts. Three steering tests in the wider game suite expect behavior that the adapter omits during a direct steering call or a prepared yield request. They cover a neutral walker deadlock, stopping at a final post and committing a request to move aside. Run the wider suite before considering a change to normal gameplay.

The translated return control keeps the group size and relative order but starts on clearer terrain. Outbound and return controls separate the two streams. The staggered version delays the return order. These are diagnostic runs. The full mixed cases retain simultaneous orders and their original deadlines.

## Provenance

The initial standalone benchmark revision daa6812 has byte-identical physics and solver files to the earlier TrafficChallenge directory at game commit 0b376c71d1. The standalone project's MIT license was added at 99cdcce. That lineage alone establishes neither independent authorship nor copying from the original engine. Use it as an external referee. These consumers keep game source, retail maps, captures and the benchmark's implementation out of the independent library.
