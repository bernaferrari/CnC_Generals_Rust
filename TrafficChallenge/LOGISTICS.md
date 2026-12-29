# Group orders and base traffic

Run `python3 scripts/bench.py judge runs/starter.wasm --suite groups` for destination assignment or use `--suite logistics` for service traffic. Each produces a separate result. Pass a course name to the Rust executable to create a replay. The post, the pickup point and the place a vehicle can safely stop are often different.

## One click, many vehicles

In **rally**, 12 tanks, 16 cars and 72 infantry receive one click. The planner owns assignment. A unit must stop for half a second within `grid.objective.rally_radius` of the shared center. It can stop anywhere inside the circle. Ordinary hull collision, displacement, speed, arrival stability and weakest formation rules still apply. **Occupied-rally** puts six parked tanks at the center. **Split-front** adds two routes with different capacities. The 10,000-unit **shared-front** performance case uses the same objective. No rally radius means individual posts with normal tolerances.

## Service and transit

`grid.objective.facility` exposes the facility kind, entry and exit points, radius, dwell in ticks and capacity. All points use world coordinates. A stop requires speed at most two world units per second. The referee admits vehicles after movement and delivers the next assignment on the following planning tick. A successful visit requires uninterrupted dwell. A displaced vehicle loses its partial service. Waiting in service has a zero velocity request enforced by the referee. A vehicle awaiting admission can still steer.

| Course | What the planner must do |
|---|---|
| Supply | Dispatch 12 trucks between a pickup and a drop-off. Each has one service position and needs one second per visit. Every truck must complete two round trips of work (pickup, delivery, pickup, delivery) and park at its assigned final post. |
| Repair | Queue eight tanks at one repair position, two seconds per tank. Leave a clear exit so the next tank can begin service. |
| Transport | Bring a car (group 0) within 45% of the boarding radius and hold for a second. Group 1 infantry within the boarding radius of the stopped car board automatically. Six seats require two loads for 12 infantry. At the other stop hold for a second to unload into clear positions. Clear the exit, then collect the remaining squad. |
| Tunnel | Choose between a long surface detour and a two-place, one-way shortcut. Stop inside the entrance to enter. After two seconds the first traveler that fits can leave. A blocked exit holds the traveler and consumes capacity. A vehicle can take this link once. |
| Overpass | Cross on separate road decks. Group zero follows the axis from entry to exit, the other group travels on the perpendicular road. The entry is the crossing center and the vector length gives the road half-width. Query `grid.solid_for(group,x,y)` for the rails. Vehicles on the same deck still collide. |

For supply, repair and transport the score is multiplied by the fraction of required visits or disembarkations completed. Service never counts as final parking. A passenger cannot complete the trip on foot. During transit the actor keeps its slot, loses its hull and cannot receive orders. Travel inside a tunnel or transport does not accumulate artificial speed, distance or collision displacement. There is no automatic reward for choosing the tunnel over the surface route.

The [referee](src/evaluation/transit.rs) owns these transitions. The [tests](tests/logistics.rs) exercise boarding, missed service, blocked exits, alternate map orientations, collision layers and region arrival. Service is abstract. The benchmark has no economic inventory or damage model.
