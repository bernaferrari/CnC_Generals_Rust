# How units interact with the environment

A new vehicle should need a locomotor, a physical footprint and material data. It should inherit soil disturbance, air displacement and water wakes. A unit script should not schedule those effects.

## Choosing the rules

Interactive physics is always active. Heat a river with a flame weapon and fly through the rising vapor to feel turbulence. A boat wake can extinguish a fire on the bank, and dense spray can screen a target. These interactions use the units’ existing stats and abilities. Particle detail and surface motion settings control presentation only.

The [named archive format](../Code/GameEngine/Save/src/lib.rs) stores suspended soot, tree heat, directional scorch, branch loss, ignition, airborne embers, moving pressure fronts, airborne parcels, surface water losses, material transport, ground cells and material carried by bodies. The reader checks the archive family and version before decoding. The original movement rules are available only to comparison tests.

## Which system moves a body

Every axis of `Movement.velocity` uses map units per second, including vertical speed, knockback, coasting, scripted deliveries and crash skids. Read live velocity through [Object::physical_velocity](../Code/Main/src/game_logic/physical_profile.rs). During rigid contact the solver owns the latest velocity. `set_physical_velocity` updates both views and wakes a moving body. Speed is derived directly from the live velocity.

The simulation runs at 30 Hz. `velocity_per_tick()` gives the displacement for one tick. Use `set_velocity_per_tick()` at a boundary that receives an authored step, such as a [payload release](../Code/Main/src/game_logic/world_objects/host_ops_writeback/payload.rs). A helicopter moving east at 90 units per second and climbing at 30 publishes (90, 30, 0) and steps by (3, 1, 0). A motor that already moved horizontally leaves only the vertical step for the contact pass. Continuous gravity, braking and acceleration rates use distance per second squared. The authored locomotor uses `gravity_per_tick_squared()` and `lift_per_tick_squared()` to compute a single step. `pending_velocity_change` and `previous_velocity_change()` hold velocity changes in units per second.

A locomotor may specify braking with either sign. [Braking](../Code/GameEngine/Sim/src/object/locomotor_motion.rs) uses its magnitude, limited by the chassis. The difference between desired and current forward speed determines which way to push. This also works in reverse. Project the world velocity onto the nose before applying the limit so that a turn cannot convert sideways motion into extra engine power.

Releasing the brake leaves a driver one translation for the tick. A tank redirected across the map inherits its velocity without taking a last step toward the old stop. A wall projects the solver’s live velocity onto its tangent. Drag on soft ground is capped after applying terrain and grip so a sliding chunk cannot accelerate backwards. Snapping to the ground clears vertical speed, and removing a bridge wakes resting wrecks without adding a push.

[Save restoration](../Code/Main/src/save_load/snapshot/object_runtime.rs) uses one v1 representation for every controller. The world stores the exact horizontal movement tick separately from the locomotor flags. Saving during contact takes velocity from the solver. Conflicting copies or a speed that would overflow a squared-distance calculation fail validation before the running game changes. The same check covers rigid body spin and dimensions, crash impact poses, and every path node, including those skipped by a shortcut. A missing queue is invalid. An empty queue means there are no orders waiting.

| Situation | Who advances it | What the other systems may do |
| --- | --- | --- |
| A blast throws a soldier onto a bridge | [Shock](../Code/Main/src/game_logic/world_tick/shock.rs) adds the impulse. Normal motion applies gravity and sweeps the step. [Landing](../Code/Main/src/game_logic/object/physics_landing/contact.rs) decides contact, rebound and recovery. | Stun suppresses steering. It has no separate movement clock. Held passengers stay with the carrier and an anchored building can take damage without accumulating motion. |
| A vehicle turns beside a building | The [locomotor](../Code/Main/src/game_logic/object/physics/locomotor.rs) checks the translation around the axle before publishing the turn. | The [march](../Code/Main/src/game_logic/world_tick/movement_support/march.rs) checks the forward step. A [deflection](../Code/Main/src/game_logic/world_tick/motion_sweep.rs) must also clear the grid before other drivers see the new path. |
| A vehicle brushes a rock | The locomotor moves the vehicle. [WorldContacts](../Code/Main/src/game_logic/world_tick/world_contacts.rs) commits contact corrections after gathering all pairs. | [PhysicalProfile::couple](../Code/GameEngine/Sim/src/material.rs) transfers closing speed along the contact normal. Sideways speed survives. Spacing adjustments alone never give a vehicle momentum. |
| An aircraft touches down | Jets and helicopters enter [the same crash handler](../Code/Main/src/game_logic/crash_skid.rs). The normal motion sweep owns translation. | The skid slows the wreck once per tick and remembers each victim through save and load. A wall can end a skid. Breakup pieces inherit a share of the speed. |
| A wreck tips or rolls | A [rigid body](../Code/Main/src/game_logic/world_tick/loose_bodies.rs) integrates its box and rotation. Simpler props roll along the slope. | A hit can wake a resting body. Its host velocity mirrors the rigid body. Cover and intervening floors reduce or block the blast before the fuel and motion checks. |

Local blasts gather unique IDs from occupied cells and include pending movers. Narrow checks still decide exposure and damage. Fire, pressure and aircraft wash use the same principle. Small workloads scan directly, and larger ones filter out distant sources before evaluating their influence. These filters retain source order so the simulation reproduces the same sums on reload.

### Steering and collision

[Steering](../Code/Main/src/game_logic/world_tick/crowd.rs) predicts fifteen directions in groups of four. A dense infantry column can use the local flow of walkers. A driver only checks for a narrow passage when a crossing pedestrian might require braking. A blocked soldier can try a short swept step, including on a scripted route. A reserved queue position still takes priority.

In a tight crossing, a vehicle traveling below two map units per second can give up extra steering space after five ticks without progress. After ten ticks it can try a short step at one fifth of its normal pace. The full hull still has to clear terrain and other bodies. Vehicles with a waiting bay, a queue position, doorway guidance or an active yield cannot use that step. This local recovery leaves the route retry timer alone.

A stationary driver can see a clear route after turning and still catch the nose on a wall during the first step. After ten ticks without progress the driver checks that step with the current heading as well as the planned one. A dozer may leave its assigned construction pad, but a neighboring wall still blocks it. A walker detours around a parked column only after stalling. Committing to a long detour at the first tight gap made walkers circle their goal.

The [movement pass](../Code/Main/src/game_logic/world_tick/movement_support.rs) samples support, prepares the controller, advances the route and commits contact and follow-up orders. A pivot or stun can consume a tick before any route advances. Both an arrival detected by projection and an arrival after travel use [the same task transition](../Code/Main/src/game_logic/world_tick/movement_support/arrival.rs). The projection branch still owes the body its altitude and contact pass.

A vehicle parked below a bridge can share its map coordinates with a vehicle above. Parking searches use the pathfinding layer as part of the cell key. A crowd on the bridge cannot fill the ground vehicle’s neighbor list or block a courtesy step underneath.

Sim builds a [frozen cell index](../Code/GameEngine/Sim/src/spatial_index/frozen.rs) for one movement survey. It computes each body’s cell once and stores row numbers in survey order. Dense areas use contiguous ranges and sparse areas use hashed cells. [Steering](../Code/Main/src/game_logic/world_tick/crowd/bins.rs) and [passage reservations](../Code/Main/src/game_logic/world_tick/doorways.rs) use those rows to read bodies and headings from the same tick. The rows expire with the survey. Only prediction rotates a 64-body window in an overloaded cell. Real impacts still visit every possible obstacle. Before testing individual headings, the steering pass checks whether the other body can reach the mover’s expanding travel radius at any point in the prediction interval.

Only eligible drivers search for passages. At 48 eligible drivers the search can run in parallel. Discoveries always take effect in survey order. A tick with no drivers still ages remembered passages and guides pedestrians at the openings.

Steering skips a cell only when the entire cell is behind the search plane or outside the search radius. A rotating window wraps into at most two contiguous slices. Two long vehicles can skip all four pairs of end discs for a group of directions when their enclosing circles cannot meet on any of those headings. The per-heading tests decide close calls, including tangencies.

[Travel](../Code/Main/src/game_logic/world_tick/motion_sweep.rs) tests the proposed step and any slide with one footprint. It caches blockers for slow movers within a pass. It also records each committed segment so that later movers can test for contact at the same fraction of the tick. A step longer than a body width must still see friendly traffic. A crowded cell can skip whole groups whose bounds miss the path, but it cannot sample away a possible collision.

The [heightmap reader](../Code/GameEngine/Map/src/heightmap.rs) checks the sample count and each boundary before pathfinding allocates cells. A map can contain up to 16,777,216 height samples. The first playable rectangle must fit on that terrain. If a later rectangle is invalid, its index stays reserved so a script cannot switch to a different rectangle by accident. A failed switch leaves the current boundary, shroud and objects in place.

[Ground orders](../Code/Main/src/game_logic/world_tick/street_traffic.rs) can preserve a click inside the accepted cell. The approach must clear the grid and the footprint must fit. The search can still choose another cell beside a blocked destination. During arrival the final swept position becomes the parking position.

[Appending a waypoint](../Code/Main/src/game_logic/game_logic/navigation/attack_and_waypoints.rs) pins the old destination, even if the click landed exactly on a grid cell center. Steering may skip an ordinary bend when the path beyond it is clear. It keeps the approach to a requested stop until the unit is within one cell. Otherwise advancing to a short return leg can put the vehicle past the stop before it gets there.

A long hull can reach a low bridge before its center reaches the ramp. The nose may overlap a ground cell blocked by the underside only when the route approaches that bridge through a clear entrance. The center still has to qualify for the deck. A destroyed bridge and a sideways approach keep their normal collision rules.

A wide vehicle can still cover part of the map after its center crosses an edge. [Occupancy](../Code/Main/src/game_logic/pathfinding/grid_routing/occupancy.rs) clips the same rectangle when reserving and releasing a position or destination. Only the pair `(-1, -1)` means unset. Releasing the old order leaves any later occupant in place. For a footprint with an even number of cells, the saved anchor is a corner. Rebuilding that goal at the center would shift the landing site by one cell on each axis.

The [factory exit](../Code/Main/src/ai/destination_clearance.rs) checks the lane once. An idle ally on that floor can yield. An enemy, a unit crossing on another floor or a driver following an active order keeps its destination.

[Vehicle contact with infantry](../Code/Main/src/game_logic/run_over.rs) checks every pedestrian in cells swept by the hull. Only advance warnings may sample crowded cells. Each hit slows the vehicle against its current horizontal speed, so a long row of contacts cannot push it below its momentum floor or speed up a slow vehicle.

When parked vehicles overlap, [parking clearance](../Code/Main/src/game_logic/elbow_room.rs) spreads through displaced neighbors. A pileup cannot give an otherwise quiet pair at another base a move order. An accepted Stop also releases that unit’s pending rally into an unfinished tunnel.

## How effects combine

[Shells in flight](../Code/GameEngine/Sim/src/combat/projectile_snapshot.rs) keep the sampled trajectory, next sample index and launcher bonuses. A save halfway across a bridge resumes at that point. Loading consumes no movement or hit callbacks. The test `midflight_shell_resumes_at_the_same_position_and_hits_on_the_same_tick` compares every remaining tick against the uninterrupted shot.

[Direct gunfire](../Code/Main/src/game_logic/gunnery.rs) uses rifle accuracy only for eligible single-target rounds. Launching a projectile or setting either damage radius gives the weapon its own impact point. The target handles its impact effect and sound cooldown even if a tracer has already been drawn.

A shell crosses a street. Before the first damage callback the game measures cover along each path. A building can shield a unit behind it even when the same hit destroys the building. The crater and the debris affect later hits. Damage to the supports determines which way a facade falls. Its first collapse transition opens the navigation footprint and resolves a crush against bodies on that side. Restoring rubble never replays the crush.

A burning wreck releases fuel once. A slick can flow downhill, ride the current, ignite from a hot surface or plume, and heat water. Dense fragments sink and buoyant pieces move with the current. Crests reflect from the bank and leave water on shore. Spray can put out a tree. Smoke, gas and steam can screen a shot near the ground. A low aircraft can disturb the slick or fly into the vapor it helped create.

A broken dam can spill a finite volume. Authored wave guides also inject runoff along the advancing front. Rain collects in depressions. Porous ground absorbs water and snow can melt only once per cell. Runoff changes grip, carries dissolved contaminants and can conduct a pulse between nearby metal contacts. Cleanup removes contamination from the affected cells. A deck separates its occupants from effects below.

Heat arriving from one side darkens that side of a tree first. Opposing hot plumes cancel the bias. A strong gust can strip the exposed boughs while the root holds. The surviving branches and flame anchor follow the same hinge through a fall. Burned logs stay in their tree slots and leave the motion queue at rest.

A hot surface can give up part of its ember supply to the wind. Airborne embers can cross a road, strike a wall, drown or kindle dry fuel. They share the transport budget with waves and debris. At most eight launch per sampling pass, and small fragments and sparks stop entering once the pool is half full.

Buildings record actual health loss before death callbacks. A damaged face sheds material as it crosses 15%, 35% and 60% of total health in cumulative losses. Adjacent failures pull the collapse diagonally. Balanced support loss lets it settle vertically. Soil exposure and char come from the same saved ground cells as craters, rubble and consumed vegetation. Smoke and suspended sediment clear with the surface simulation.

## From a physical contact to a visible surface

A moving chassis presses dry soil down. Pressure depends on supported mass, contact size, speed and porosity. A dry rut can sleep between contacts. Rain wakes depressions, fills them and gradually loosens saturated soil. A vehicle entering shallow water transfers horizontal momentum, stirs sediment and carries some water and dirt onto the next surface. A direct overrun can still crush a wreck. A glancing hit can push it aside through the same contact solver used for other loose objects.

[Terrain](../Code/GameEngine/GameClient/src/shaders/terrain.wgsl) and [roads](../Code/GameEngine/GameClient/src/shaders/road.wgsl) read the same ground samples. Each sample carries heat, moisture, disturbance and scorch. Wear thins the grass at a dirt boundary. Mud collects in wet depressions, and hot black patches cool into uneven ash. Water uses the disturbance channel for broken surface reflections and foam. Bridges bind neutral ground so the water below cannot stain the deck. Roads reuse the terrain buffer and their existing draw pass.

Fire transfers some of its ground smoke to rising air. Soot and vapor share a velocity and contribute to opacity, but only vapor can return as rain. The air step tests a moving parcel against building hulls and probes individual axes when blocked. A wall can separate two plumes even inside one bin. Nearby hot parcels entrain each other through open space, with up to twelve earlier neighbors considered per parcel. Powered wash dilutes the smoke it crosses.

A failing building leans toward its weakened support as health falls below 65%. Repairs reduce that lean. Falling pieces retain a shared forward impulse with opposing lateral motion. A tree leaves a jagged socket fixed at the root. Its descending crown can strike water and release both spray and a moving crest. Fast crests sample the middle of their stride and refine a shoreline crossing locally. Very narrow features can still fall between probes.

## Beam impacts and changing routes

Weapon delivery and armor class are independent. The USA Laser Crusader uses an armor-piercing damage table. Its accepted beam deposits heat at the resolved hit, using the same exposed surface, finite water and vapor budget as a flame weapon. Only the impact contributes energy. The visible beam, its lifetime, designators and targeting locks contribute none. A laser with an explosive payload still delivers its authored blast. Steam can obscure the next shot, and a low aircraft encounters the resulting air motion.

An ordinary move considers exposure when the route is built. During travel the host staggers checks by object ID over nine ticks. Each check looks up to 120 units along the current leg. A costly crossing can use one of two spare searches per tick under the existing pathfinding budget. A replacement must reach the same corner, reduce exposure by more than 12 cost units and fit within 1.55 times the direct distance plus 12 units. The remainder of the route stays intact. The unit continues on its old route if a search fails or the budget runs out. Selection changes have no effect. Exact paths and attack approaches are excluded from this mid-move check. A hazard is a cost and never makes an ordered destination impassable. Elevated decks do not inherit exposure from the ground beneath.

Bodies take up and shed finite films of water, fuel, mud and contaminants through [contact](../Code/GameEngine/Sim/src/environment/landscape/contact.rs). A moving hull can carry burning fuel into water. Wet snow can freeze a local film, passing loads fracture it, and heat thaws it. Ice changes grip on traversable ground. It does not turn a permanent river into a road. Contact stress accumulates and relaxes. Heavy traffic can finish a damaged bridge. Supported loose objects respond to local grade and grip. Crushed hulls retire through the existing death owner.

The surface solver reuses per-match buffers and indexes occupied cells in eight-by-eight tiles. It samples one support per visited cell and tests each shared edge at most once per step. Directional fronts reflect from blocked edges. Exposed material carries smoke and embers with the wind, including nearby rotor wash. Burning consumes local fuel and depends on ventilation. These are bounded local approximations. The simulation does not solve a full 3D fluid volume or a structural stress mesh.

## What a near miss does

A weapon's damage and target masks still decide who takes the hit. A separate question is how the air moves around the impact. [Atmosphere](../Code/GameEngine/Sim/src/environment/atmosphere.rs) carries the outgoing pressure crest and a weaker return flow, even in clear air. An explosion can rock a helicopter above a street without stunning the pilot, switching targets or adding damage. A jet pushed across its heading banks as its lateral velocity changes. Both effects settle through the normal flight controller and attitude springs. Ground clearance fades the response near landing.

The front samples 3D distance, cover, terrain and intervening spans. It reaches past the larger of the explosion and authored shock radii. Its extent is capped at 560 map units. A nuclear pulse follows the existing neutron timing through its core, then continues outward. A front stores only the launch and propagation data. Up to 64 travel at once, favoring the strongest remaining pulses under saturation. Receivers sum the vectors before limiting the result. Two blasts on opposite sides can cancel the sideways kick while still lifting material. Airborne parcels and flying bodies read that same field. Outside the excavation radius it also drives exposed smoke and floating material on the surface clock.

On a dry bank the impact lifts loose dust that briefly affects sight. On saturated soil it stirs silt into the runoff. A hit can fracture a frozen film. Spray that cools over exposed ground returns part of its lost moisture to that patch, scrubs smoke and deposits airborne toxins into the water. An intact upper floor intercepts settling drops. The surface renderer uses the front direction and local material for spray and dust. A material cue is queued once per impact at the receiving surface through the existing world audio system.

A driver approaching a slick samples the current leg out to braking distance plus one surface cell, capped at six cells. Available grip and distance set a speed limit through ordinary steering. A vehicle escaping heat or chemical exposure bypasses this extra limit. The search grid rejects paths outside the hazard bounds from exposure sampling, while normal obstacle checks still run.

## What falls into a street

A building with a collapse animation releases its material on the first transition into the sinking phase. Instant deaths use the same [impact code](../Code/Main/src/game_logic/landscape.rs) at destruction. The height and footprint set the fall speed and displaced air. A directional fall stops at the next solid wall. Without a direction the building settles on its own foundation. Both cases send one front into the atmosphere. Only a directional facade sweeps for the existing crush hits.

The [surface transport pool](../Code/GameEngine/Sim/src/environment/transport.rs) carries six descending portions of the facade per collapse, subject to the same 384-patch limit as slicks and water crests. Gravity acts on each portion every 0.1 seconds. A straight collapse has no sideways launch impulse. A leaning facade retains a little momentum along its fall. Dust follows the air, while coarse material stays near the impact. Only the settled footprint and the authored destruction effects are drawn on land. Pieces stop on the near side of a wall. Landings add to the real surface height and cover. Water landings stir the current, then the ordinary floating and sinking rules take over. The authored object creation lists, damage, sound and phase timing still run. These small fragments have no extra damage rolls.

At six units of exposed rubble, a ground cell closes to traffic. The pathfinder and chassis sweeps read the same derived bit map. The underlying road, static obstacles, river and elevated bridge cells keep their classifications. A blast can excavate the pile and remove that temporary restriction. The original building footprint still follows the game's ordinary rubble surface rules. Only a change to the set of blocking piles invalidates the cached terrain for this interaction. Restore rebuilds the map from saved piles, while flying pieces retain their material, velocity and altitude.

Run the native town strike on a map with a civilian building at least 12 units tall. The camera follows the selected site and the ordinary missile drives the destruction.

```sh
python3 scripts/sample_world_presentation.py --binary target/play/generals --town-strike --no-vsync --end-tick 192 --repeats 2 --verify-digest
```

## Simulation ownership and limits

[GameLogic](../Code/Main/src/game_logic/landscape.rs) owns the match state, accepts typed impacts and applies exposure through the usual armor, damage and force paths. The 30 Hz host advances [surface cells](../Code/GameEngine/Sim/src/environment/landscape.rs) every third tick and samples bodies every sixth tick. A cell spans 16 map units. Transfers are accumulated before any destination advances, so traversal order cannot move a pulse twice. Solid edges reflect pressure and block liquid flow. [Transport](../Code/GameEngine/Sim/src/environment/transport.rs) uses the same waterline, wind, material, temperature and contact tests. The match budgets are 1,536 ground cells and 384 moving patches. Quiet terrain can be reclaimed at capacity. Saturated regions can truncate further spread.

This is a shallow surface model. Map rivers supply a reference waterline. The local evaporation budget recovers over time and flood water is finite. Craters and rubble modify local support for water, cover and traction. They do not rebuild the entire terrain mesh or route graph. The existing bank breach and collapse paths handle actual map and navigation changes. The game derives spill properties from chassis, material and oil storage names. Dam recognition also uses a template name fallback.

The renderer receives a read-only projection of the match. Fog gates the draw, including reflections. Camera motion, missed draws and particle settings cannot create another spill. The presentation field still handles transient tracks, ground shading and particle appearance. The audio pass samples one listener pose for up to 96 positional cues per update. Only non-looping world sound effects receive the travel delay and cover filtering.

## Where a change belongs

| Question | Owner and interface |
| --- | --- |
| Can these bodies meet, and what blocks travel? | Main game logic in [contact_policy.rs](../Code/Main/src/game_logic/world_tick/contact_policy.rs), [contact_geometry.rs](../Code/Main/src/game_logic/world_tick/contact_geometry.rs) and [motion_sweep.rs](../Code/Main/src/game_logic/world_tick/motion_sweep.rs). Use the moving footprint and the first admissible hit. |
| Which body moves after contact? | [WorldContacts](../Code/Main/src/game_logic/world_tick/world_contacts.rs) accumulates passive changes before committing. Keep gameplay consequences on the world tick. |
| What motion reaches the surroundings? | [Motion::resolve](../Code/GameEngine/Sim/src/surface_motion.rs) maps a physical coupling and frozen motion to an optional interaction. It knows nothing about unit IDs, templates, cameras or shaders. |
| Is the source observable? | [PresentationFrame::interaction](../Code/Main/src/presentation_frame/terrain_motion.rs) uses frozen aircraft eligibility and applies visibility before producing pressure or wakes. Exclude fogged, hidden, contained, destroyed and stealthed sources before recording any visible history. A camera frustum is only a draw filter. |
| What remains after it passes? | [WorldEnvironment::observe](../Code/Main/src/presentation_frame/environment.rs) admits elapsed logic time and calls Interaction::deposit. [EnvironmentField](../Code/GameEngine/Sim/src/environment.rs) owns the local heat, moisture, disturbance and scorch response. |
| How do smoke and wind combine? | [ParticleRenderFrame::apply_environment](../Code/GameEngine/GameClient/src/effects/particle_airflow.rs) samples heat after lateral motion. Temperature and rotor pressure produce one vertical displacement, checked against the world before use. |
| What can change where a unit goes? | [GroundSurface and ContactSurface](../Code/Main/src/game_logic/ground_surface.rs) combine the map material, rain and the local water, ice or mud film. Wheel grip, footing, drag and rebound use the saved simulation. An elevated deck isolates traffic from the film below. |
| How does remembered ground change dust and smoke? | Enhanced only. [particle_ground_memory.rs](../Code/GameEngine/GameClient/src/effects/particle_ground_memory.rs) scales impact dust by `EnvSample::dust_release` (wet binds, churn and scorch loosen), lets rain wash dust and smoke out early, and draws the low cloud of each collapse that [CollapseDustTracker](../Code/Main/src/cnc_game_engine/collapse_dust.rs) recorded when the structure began to sink. |
| What is this body, physically? | [Object::physical_profile](../Code/Main/src/game_logic/physical_profile.rs) derives material, mass, velocity, moisture, heat, integrity, mobility and support. [PhysicalProfile](../Code/GameEngine/Sim/src/material.rs) provides `couple` for exchanging velocity and `strike` for impact energy, damage and breakage. |
| What happens when bodies collide? | Enhanced only, in [physical_consequences.rs](../Code/Main/src/game_logic/physical_consequences.rs): crash damage requires vertical overlap, an exposed victim outside a transport and a clear path through floors. Ground contacts use closing speed and mass to divide displacement; an intact building between a blast and a body soaks most of the damage and shock (`blast_exposure`); a toppled tree or pole stays lying where it fell and traffic passes over it. Classic keeps authored OCLs, open blasts and the topple kill. |
| How do buildings come down? | The difference in health lost on opposite faces gives the fall direction. A net imbalance below 40% of total loss produces a vertical collapse. Only structures without a damage history use the last attacker as a fallback. When sinking begins, [release_collapsing_footprint](../Code/Main/src/game_logic/world_objects/destroy_list_bounty.rs) replaces the footprint with rubble and restores that obstruction on load. The same direction drives lean, dust and debris. Wreckage warms the ground for 30 seconds. |
| What knocks a tree down? | Enhanced [area damage](../Code/Main/src/game_logic/combat/queued_area.rs) compares the stronger of tapered blast damage and authored shock against exposed material resistance. A tree falls away from the detonation using the same motion as a crusher hit. Team damage filters do not shield passive foliage. [Optimized map trees](../Code/GameEngine/GameClient/src/terrain/tree_buffer.rs) use bucket queries and crown size to estimate trunk bulk. They remain terrain records without gameplay IDs. Ordinary tree objects retain their existing saved fall state. |
| Does a shockwave move plants beyond the damage radius? | [Moving pressure fronts](../Code/GameEngine/Sim/src/environment/atmosphere.rs) reach crowns, aircraft and airborne material on the same logic clock. Velocity decreases with distance beyond the core. Each crown samples the combined wind after walls and terrain attenuate each front. Taller crowns have more leverage. Light gusts bend terrain foliage. At equal size, flexible brush takes twice the wind speed to flatten as a rigid trunk takes to fall. Brush folds without bouncing or dealing trunk damage. A tree already falling cannot receive a second launch. |
| Can a falling tree hit something? | Enhanced [trunk contacts](../Code/Main/src/game_logic/falling_tree.rs) sweep the hinge arc once per logic tick for both object and terrain trees. Reach, tip speed, lateral offset and material resistance govern crushing damage or a secondary fall starting next tick. Separate floors and solid cover shield targets. Rebounds are visual. The [structure hull](../Code/Main/src/game_logic/world_tick/contact_geometry.rs) limits both the visible lean and the damaging arc at the first wall or roof. Supported trunks recheck every eight ticks, staggered by tree, so a collapse can release them. Flexible branches can overlap the hull. |
| How does a tree catch fire? | The [surface exchange](../Code/Main/src/game_logic/landscape.rs) samples hot air at the trunk and crown, tests walls and accounts for water, vapor and rain. Object trees keep their authored fire behavior. Terrain trees use the [same heat thresholds](../Code/GameEngine/Sim/src/environment/landscape/contact.rs) and store heat, ignition and charring alongside the hinge pose. Every third logic frame, the tree partition selects hot regions and retains cooling trees. Each tree receives one dose per step. Combustion returns heat, smoke and embers after all receivers have sampled the field. A fallen crown can ignite or cool in a different cell from its roots. |
| How are crowns built? | At mesh admission the [crown builder](../Code/GameEngine/GameClient/src/terrain/tree_buffer/crown.rs) bends separate leaf clusters, splits flat sheets around a raised hub and samples the stem to attach up to four tapered limbs. Enhanced views share this geometry across instances. The renderer reserves every visible source mesh before allocating extra vertices or indices. If capacity runs low the remaining trees use their source geometry. Scorch changes color first. Only damage beyond the simulation’s singe ceiling curls the foliage inward and opens gaps in the canopy. |
| What changes when the tree lands? | The [mesh pose](../Code/GameEngine/GameClient/src/terrain/tree_buffer/pose_atlas_and_lighting.rs) folds the branches lengthwise along the trunk and keeps their tips above the ground. Fire follows the same hinge every logic tick. The three-tick heat exchange shrinks its footprint as fuel burns away. The [surface particle batch](../Code/GameEngine/GameClient/src/effects/particle_ground_memory.rs) projects a low flame base and two uneven tongues along the wood, sharing a single plume. Quenching the tree ends the glow even if the amount of char stays unchanged. Charring stays attached to the bark and leaves through changes of pose. |
| How are trees lit? | Enhanced terrain trees blend authored normals toward the crown envelope during mesh upload. The [tree shader](../Code/GameEngine/GameClient/src/shaders/tree.wgsl) uses root-relative height, leaf transparency and ground contact to shade the existing atlas. Snow and bark keep their neutral edge color. |
| How do simultaneous blasts combine? | [Overlap](../Code/GameEngine/Sim/src/environment/blast.rs) deposits and samples four nodes per surface impact or eight per airborne impact. Each source retains `1/(1+0.63n)` of its coverage for weighted neighbor count `n`, excluding itself. Plumes and shards use distance in 3D and phase. Ground marks use distance on the same receiver, so a deck and the shore below it never share a crater budget. Damage remains independent. |
| How big is a blast's debris? | Enhanced only. Grains, shards and the entrained column scale with the emitter's authored burst (`burst_energy`: a dozen pieces is unity, clamped 0.6..1.6); loose sand and powder throw the tallest columns. A hot burst landing in water rings the surface, steel breaks into hot flakes and masonry into pale chunks, and a blast on grass singes past its crater. |
| Does the field depend on frame rate? | Enhanced accounts for travel, heat, collapse and aircraft air once per completed logic tick. `enhanced_ground_memory_is_identical_at_every_display_rate` compares 20, 30, 60 and 144 FPS. Scorch marks still arrive in presentation batches, so overlap between successive impacts can depend on presentation cadence. |
| Who reads the moving air? | One `SurfaceAirflow` per frame from live and remembered rotor and wing sources. Smoke, flames, mist and spray drift by it ([particle_airflow.rs](../Code/GameEngine/GameClient/src/effects/particle_airflow.rs)); trees and water read the same grid in `tree.wgsl` and `water_swell.wgsl`; dust lifts from its sources; buildings block it through `airflow_clear`. See `a_rotor_over_a_burning_hull_bends_smoke_and_flame_then_settles`. |
| How do aircraft fly and crash? | Enhanced only. [flight_attitude.rs](../Code/GameEngine/GameClient/src/physics_visual/flight_attitude.rs) tilts a rotor craft toward the acceleration it needs (nose down to speed up, a flare to stop, a bank into a turn) and rolls a jet by yaw rate times speed, pitching with its climb. Exact critically damped springs advance once per logic tick ([flight_attitude_host.rs](../Code/Main/src/presentation_frame/flight_attitude_host.rs)), so every display rate shows the same pose; a rotor under another disc buffets in its downwash from the shared airflow sources. A wreck that touches down at speed skids on ([crash_skid.rs](../Code/Main/src/game_logic/crash_skid.rs)): friction slows it, each body it ploughs through takes one `PhysicalProfile::strike`, the state is saved with the object, a closed-form slew and rock tumble it, and the completed tick feeds a churned, scorched furrow into ground memory. Classic keeps the retail Drawable spring and authored crash. On impact the authored hit-ground debris carries on with the slide, fanning out to both sides, and metal hulls throw sparks, skin flakes and clods of the struck ground ([particle_crash_breakup.rs](../Code/GameEngine/GameClient/src/effects/particle_crash_breakup.rs)). Under a hovering rotor, grass lies flat with gust rings and water rings outward. |
| How do vehicles ride and slide? | Every mode rests wheels and tracks on a four-point contact plane with support lift (`body_with_support` in [physics_visual_host.rs](../Code/Main/src/presentation_frame/physics_visual_host.rs)). Enhanced adds load transfer ([physics_visual_enhanced.rs](../Code/Main/src/presentation_frame/physics_visual_enhanced.rs)): the hull squats when accelerating, dips when braking and leans out of turns, sprung once per logic tick. In the simulation, Enhanced ground past a grip-scaled slip onset holds with kinetic friction below static, so hulls drift on sand, snow, mud and rain; tyre braking falls with the square of grip while tracks keep their bite ([ground_surface.rs](../Code/Main/src/game_logic/ground_surface.rs) `sliding_bite`, `braking_bite`). This is stateless, and paving and Classic keep authored friction. Groups order their columns by the authored `GroupMovementPriority`. Enhanced tread marks press darker and wider under heavier vehicles on softer ground. When one side runs on softer ground than the other (`Object::side_grip`, left and right only, read from the saved surface), the hull yaws toward the soft side and loses some drive, but still reaches its goal. Sliding or skidding contacts throw dust, mud, powder or spray to match the ground ([particle_slide_spray.rs](../Code/GameEngine/GameClient/src/effects/particle_slide_spray.rs)). |
| Does the ground change shape? | Enhanced and render only. [relief.rs](../Code/GameEngine/Sim/src/environment/relief.rs) keeps a 5-unit grid of crater bowls (soft ground dents most, repeat hits deepen with a cap, rebuilt from scorch after a load) and wheel and track ruts that fade with a 10-minute half-life. [ground_relief.wgsl](../Code/GameEngine/GameClient/src/shaders/ground_relief.wgsl) sinks the terrain mesh up to 2 units and relights the bowl; rims are shading only, so decals and roads stay on top. Pathing, heights and the CRC never read it. Enhanced tile transitions let the brighter art features lead the blend and add broad macro tone to break up tiling; Classic remains pixel-exact. Units, wrecks, debris and trees that rest on the ground are drawn down into the same sink (`GroundRelief::sink_at` matches the shader bit for bit; [relief_grounding.rs](../Code/Main/src/presentation_frame/relief_grounding.rs)). Structures, aircraft and anything on a bridge deck keep their logic height. |
| How does water look and float things? | Enhanced only. [water_shore.wgsl](../Code/GameEngine/GameClient/src/terrain/shaders/water_shore.wgsl) tints by depth (clear shallows, deep blue-green), adds a foam band at the waterline that the swell, wakes, rotor wash and blast churn stir, and refracts the shallow column with bed caustics. FloatUpdate hulls and floating wrecks pitch, roll and heave on the drawn swell and on nearby churn ([water_buoyancy.rs](../Code/GameEngine/GameClient/src/terrain/water_buoyancy.rs)). A dying hull or a floating wreck with a scheduled removal bobs for three seconds, then floods for twelve: it lists toward bow or stern, goes under and rests below the surface (never below the bed), while bubbles boil over it and rings widen from it. The clock counts logic frames and compresses so the settle finishes before the authored lifetime ends ([sinking_hulls.rs](../Code/Main/src/presentation_frame/sinking_hulls.rs)). This is render-side; the simulation and Classic are unchanged. |
| What does heat do to snow? | [EnvironmentField](../Code/GameEngine/Sim/src/environment.rs) melts hot snow cells to slush and wets blast craters in snow, so the ground darkens, throws soil-like clumps instead of powder and holds deeper tracks. |
| Does each map have its own character? | Yes, from its own ground and no per-map script: [Climate](../Code/GameEngine/Sim/src/environment.rs) reads the installed materials (sand and bare soil arid; grass, foliage, snow and water humid). An arid map dries splashes and soaked craters up to 1.4 times faster in dry weather and carries a breeze up to 1.2 times stiffer; a humid one is the reverse. Under rain the field keeps the world's water balance. |

## Pausing, saving and issuing orders

A command already accepted by the world can still be waiting for the next logic tick. The [snapshot queue](../Code/Main/src/save_load/snapshot/pending_commands.rs) restores these commands in order without dispatching them during load. A missing actor drops out of a group. A live actor now under another player's control invalidates the whole order, just as it would during uninterrupted play. Selecting a foreign unit for inspection remains valid. Every v1 archive includes the queue, even when it is empty.

[Attack dispatch](../Code/Main/src/command_executor/attack.rs) checks the current relationship to the target before forwarding a normal attack to passengers or subordinate units. A target captured while the command waits in the queue is safe from that order. An explicit force attack remains available.

The [keyboard handler](../Code/Main/src/cnc_game_engine/input/events.rs) tracks the physical press that started each held action. Releasing one of two Shift keys keeps the other active. Changing modifiers while panning or remapping a key cannot make the release trigger a different order. Opening chat or losing focus clears the held actions. Both window hosts discard unfinished pan, rotation and selection drags on capture loss. A delayed release cannot turn into a tap or a double-click. F1 and Ctrl+F1 reach camera slot one in a match.

[Control groups](../Code/Main/src/game_logic/world_objects/hotkey_squads.rs) preserve first selection order. Repeating Shift-add cannot buy two units from the same factory. Recalling a group drops a captured unit and skips temporarily masked members. A deliberate empty assignment clears the group. If every new member was lost before the assignment executed, the previous group survives. In a match with two players of the same faction, an object with only a faction and no controller cannot receive orders from either player.

The [command policy](../Code/Main/src/command_executor/task.rs) tells the planner which orders supersede existing work. When a hijacker and a rifleman share a route, ordering a hijack replaces only the hijacker’s route. A Shift move issued afterward waits until the ability finishes. Changing stance leaves the route intact. A new Stop, move or attack retires a previous area or squad attack so its next search cannot reclaim the unit.

The planner and executor share [ability checks](../Code/Main/src/game_logic/world_objects/object_queries/ability_approach.rs). A rifleman needs a pilot weapon to snipe a vehicle. The shot uses the weapon’s current range, including a change during the approach. Timed and remote demolition require the matching kit. A repeated Hack Internet order leaves an active hacker’s queue intact. Single-caster powers such as capture choose the first eligible unit in selection order.

The [saved command limits](../Code/Main/src/save_load/snapshot/command_data.rs) apply to accepted commands and future Shift orders. A 20-unit route with 50 waypoints requires 1,000 waypoint copies. The budget counts this work before replacing the live world.

Construction has three sources of information. The world holds an admitted construction command, the local plan holds later Shift orders, and the [building schedule](../Code/Main/src/cnc_game_engine/gpui_single_host/build_plans/blueprint.rs) holds production for a future factory. On load, a queued site stays with its assigned builder. If that builder died before the site was issued, the planner tries a nearby replacement and otherwise returns the site to the blueprint. Only its future production jobs stay on the schedule. The idle-builder counter and cycle keys exclude both committed and locally planned jobs.

[Infantry](../Code/Main/src/game_logic/fieldcraft.rs) remember the parent attack-move destination while running out of fire or gas and while taking cover. A temporary path to a target never replaces that destination. The detour and original destination survive saving during the retreat.

When a computer player reviews its army, a team being raised or waiting to launch keeps its assigned units. Defenders and the drop party reserve their members before scouting, attacks and searches. A squad on attack-move still counts as fighting while its weapons are engaged, so the AI can reassess the fight when reinforcements arrive. An empty drop site releases the remaining escorts together. A restored player reassesses the enemy before dispatching another group. When a reinforcement request expires, its receiving squad stays active. A disbanded team may return only members it still controls. Aircraft try visible targets in score order and begin their strike cooldown once a plane accepts the attack.

## Adding a vehicle

Start with the existing category, locomotor and oriented collision geometry. An ordinary road vehicle uses `VEHICLE` and `FOUR_WHEELS`, `MOTORCYCLE` or `TREADS`. [Object::road_chassis](../Code/Main/src/game_logic/physical_profile.rs) admits these appearances to shared steering and contact. The vehicle needs no junction callbacks. The route owner chooses the destination, [street traffic](../Code/Main/src/game_logic/world_tick/street_traffic.rs) limits speed and heading, and the swept collision pass checks the actual step.

[GroundRole](../Code/Main/src/game_logic/world_tick/contact_policy.rs) distinguishes a physical footprint from an active controller. A disabled truck still blocks a walking soldier. A reversing truck still sweeps for soldiers even though it does not steer into a passing lane. Slow mixed pairs use the same contact checks on elevated routes, with traffic on separate path layers allowed to pass. Passive overlap corrections on an elevated route require a clear navigation cell and live support from the same layer at commit. A missing or destroyed span cancels the correction. Falling bodies and correcting walkers query the same live surface geometry. Rigid wreckage samples support on each substep, including the edge of a bridge. Only corners touching the surface contribute to the material response.

Aircraft use `can_divert` for both predictive avoidance and queued separation. A pilot starting a controlled approach between detection and commit keeps the approach. Flight controllers still choose their destination and own their pad exemptions. Projectile impacts use `projectile_pair` for swept and endpoint contact in Enhanced. They share the moving-body index and relative sweep, while weapon masks and arming still decide detonation. A bridge can be a weapon target even when its deck supports a driver.

After route refresh, Enhanced records one approach per eligible ground mover with a route. The movement pass owns this list and sorts by X and object ID. Each query searches just the strip ahead. Both sides see the same initial headings and hulls. Drivers in close quarters recheck the live pose and route before passing or joining a queue. Live checks still decide whether a pair may collide or crush, and the final sweep uses committed movement. A new accepted route cancels the old move-aside timer while preserving pending contact requests.

At a crossing, road vehicles and pedestrians project both hulls onto the other lane. They yield for overlapping arrival windows on the same floor. A mover inside goes first, then the nearest approach, then the higher object ID on a tie. Infantry formations still use separation with each other. Only drivers use the shoulder or follow a queue. Flight checks use three-dimensional sweeps through the proposed diversion or climb and its exit, including predicted motion of other aircraft.

Enable the `world::traffic` trace target for the yielding pair, room, speed cap and route target. Run `shared_crossing_replays_after_save` to check contact, arrival and exact motion after reload. The ignored `dense_traffic_tick_cost` probe times 384 drivers in 24 parallel lanes, with starts and goals inside the centered 800-unit map. It requires each driver to advance more than ten units in 210 ticks.

Aircraft use [Object::aircraft_coupling](../Code/Main/src/game_logic/physical_profile.rs). Fire transfer reads that decision from the live object. Surface memory and rendered pressure use the same decision at their respective tick boundaries. A downed aircraft retains its visual pose while losing powered airflow. A sliding wreck reads friction from its saved support and leaves a cooling trace in visible ground memory. Terrain wear is cosmetic and never feeds back into authoritative motion.

## Worked example: a vehicle crossing a wet bank

Both the completed tick and the receiving frame map the vehicle to Hull. Measure contact from the locomotor’s ride height while retaining the model position for pressure. A hover vehicle riding four units above the water can leave a wake without widening the contact tolerance for every other mover. Horizontal speed controls the size of its displacement. Vertical suspension movement alone produces none. Live pressure stays at the hull. Residual pressure follows the trailing edge only in water, with direction taken from travel so reversing works. The same travel interaction deposits disturbance and moisture. The next dust sample sees the wet patch even after the hull leaves. Cap loose material before applying moisture so even heavily disturbed sand responds to spray. Water cools a hot patch, and heat dries it over time. A walker uses Foot and leaves a smaller disturbance without a hull wake.

The adapter converts typed pressure to the signed radius expected by the existing GPU path. Keep that encoding out of movement code. When adding a new mover, reuse an existing coupling whenever its physical response is the same. Add a coupling only for a genuinely different interaction. Extend the shared resolver and test the absence of the effect as well as its presence.

## State and time

Motion uses Y-up coordinates, world units per second, and clearance relative to support. Particle data uses Z-up. Convert axes at the adapter. The simulation advances at 30 Hz. Queries may repeat during a render frame. Only the field owner deposits once per observed tick. Scene and mirror reads must never deposit or draw random numbers.

GameLogic owns collisions, ignition and authoritative rainfall. Local presentation memory is rebuilt from visible observations and is not saved as authoritative simulation state. A hidden mover must not reveal itself through a wake. If an effect changes traction, movement or damage, derive it in the simulation from world facts, include persistence and deterministic continuation there, and publish a read-only result. Never feed visible effects back into gameplay.

## Which surface receives an interaction?

The [grid](../Code/Main/src/game_logic/pathfinding/grid_flight.rs) finds the support below the body and the closest intact overhead face in one traversal. Water must be above the floor and below that ceiling. Particles and the [motion adapter](../Code/Main/src/presentation_frame/surface_contact.rs) share this rule. A boat can disturb a river below a crossing. Traffic on the dry upper level leaves the river alone. Rotor spray also checks the receiving cells for cover.

After the first presentation initializes materials, the native Enhanced host observes visible foot and hull travel on completed logic ticks. TravelHistory keeps two sets of positions and integrates short segments in object ID order. A missing observation, changed support layer, observer switch or teleport breaks the path. Repeated draws do not repeat a deposit. The presentation path remains available for clients without tick observations. A new world clears history even when the map size and frame number match.

## Overlapping fires and sheltered water

Two fires at the same horizontal coordinates can heat different floors. Resolve the support at the source height, then use its `Receiver` for the entire deposit. A moving unit, a point light and a new scorch all use the same support query. Smoke samples the supporting floor at its current height and checks the path to it. A cold upper floor therefore blocks buoyancy from the lower one. Impact dust and collapse clouds retain height through the renderer adapter. A plume can still travel around the edge through clear air.

The ground raster holds outdoor materials, including water. Other layers allocate sparse cells for heat, disturbance and char. Their current material is stone, matching particle contact on an elevated solid. Those cells expire independently and never dirty the outdoor GPU texture. This does not project a scorch decal onto an elevated mesh or simulate indoor ventilation.

Gameplay ignition uses [fire spread](../Code/Main/src/game_logic/world_combat/fire_spread.rs). Enhanced checks the open segment between eligible bodies against intact finite surfaces and solid buildings before ranking candidates within a search ring by airflow, moisture and residual heat. The saved flame damage budget supplies heat until its expiration. This changes target preference without adding a timer or random draw. The source and recipient cannot shelter themselves. A destroyed span ceases to screen the path. Classic keeps the original nearest-eligible search. The gameplay query shares geometry with particle flight and reads no heat texture or camera state.

A wake belongs to the water. An opaque floor can hide it from a camera above. Crossing into shadow can change its contrast. Neither should erase it. Compare the same instant from above, from the side and after the boat emerges. A dry vehicle passing overhead should contribute no water disturbance.

## Cost and ownership

A dry tick visits outdoor cells changed by a deposit or still cooling, drying, settling or fading. The active index is independent of GPU dirty rectangles. Repeated deposits schedule the cell once. Precipitation and inherited wetness can affect untouched cells and use the full scan. The regression `sparse_decay_matches_full_scan_after_rain_and_repeated_writes` compares every cell on every step. Do not short-circuit weather because the camera sees a quiet patch.

Only presentation reads this cosmetic raster. A falling body reaching the floor, a nearby unit taking damage and a cloud appearing are separate observations. If gameplay needs a new consequence, start with the simulation contact and preserve actor identity through the existing ordered commit. Verify health, replay and save continuation before adding feedback. A renderer callback must never apply damage, change path occupancy or grant visibility.

## Contact and surface history

The native world epoch owns floor memory. Only layers with deposits allocate cell maps. A completed Enhanced tick checks each occupied layer against the live support geometry, even between draws. A missing or broken surface loses its cells. A different owner or changed corners invalidate a reused slot. A replacement with identical owner and geometry needs an observed retirement to distinguish it. The shared wall layer retires as a whole when its pieces change. These fingerprints are presentation-local and never serialized.

Enhanced checks each receiving cell against support, finite floors and visible solid hulls. A gap between separate walls passes heat, blast and spray along clear paths. The emitting structure is excluded from its own fire and collapse checks. This is straight-line transmission at 16-unit resolution. Sampling can blur an edge within a cell. A window painted on a solid box has no opening, and the outdoor height map still sets the lowest support.

A loose stone uses the same swept correction for a shove and for travel after release. Accepted displacement drives its rotation and velocity. Slope, surface friction and moisture determine the next step. A rejected sweep stops motion. Only supported bodies roll. The correction stops at drops beyond its ground tolerance.

The native terrain adapter records each impact before decal deduplication or eviction. A completed Enhanced tick exchanges that batch with the world, including when a command resumes. Once the view has initialized, the field consumes one batch per tick alongside travel, heat, collapse and airflow. Multiple shells can hit the same crater. Display refreshes cannot replay their energy. Initial adoption treats old marks as cold char. Classic retains its mark cursor.

## Scenario suite and measured cost

[world_scenarios.rs](../Code/Main/src/game_logic/world_tests/world_scenarios.rs) runs short Enhanced interactions. Each one saves the whole world partway through, using `SnapshotBuilder`, `generals_save::codec::encode` and a decode. The save is restored into a fresh world, and both worlds then advance in lock step. After every tick the test compares a fingerprint of every body: position, velocity, health, topple, collapse and fire state, the frame and the logic random stream.

- A hall is struck from the west and saved while it sinks. The test checks that it slumps east, that its footprint was already released as rubble, and that both copies finish the collapse.
- A crusher topples a tree and the save happens partway through the fall. Both trunks must end lying flat and still alive.
- A stand of pines is saved while burning, then runs another 8 seconds. The source tree must keep losing health, and embers must reach a neighbour in both worlds.
- A helicopter wreck is saved in mid-air. After the reload, both worlds must crush the tank and the soldier beneath it and leave the far tank untouched.

The fire fingerprint ignores `burning_sound_active`. `FlammableUpdate::xfer` does not save the loop's audio handle, so that flag is a playback receipt and is not saved.

The vertical-collapse scenario compares the complete landscape, atmosphere and local navigation every tick for 120 ticks after restoring fragments in flight. The companion test `world_scenarios_collapse_rubble_cells_survive_reload` checks navigation immediately after reload and 240 frames later. The transient grid is rebuilt from saved `nav_released` state by `restamp_collapse_rubble_after_load`.

`world_scenarios_crowded_enhanced_tick_cost` is an ignored measurement. Its scene is a flat 640-unit map with N movers crossing it, six burning stands of four pines and one collapsing hall. A `WorldEnvironment` observes every completed tick, the way the native host does. From GeneralsRust, run three trials at each size and compare the medians.

```sh
python3 scripts/benchmark_traffic.py
```

The [runner](../scripts/benchmark_traffic.py) builds the Main test executable with both Main and Sim at optimization level 2. It prints the binary path to standard error. Copy that binary before rebuilding a change. To compare with the saved build, run the following command.

```sh
python3 scripts/benchmark_traffic.py --baseline /tmp/old-main-tests --units 400 1024 --ticks 300
```

Each line of JSON describes one crowd size. The runner alternates build order, reports the median of each timing statistic, adds up the ticks that exceeded 33.33 ms across all trials and rejects different progress counts or digests within a build. Older builds may omit some counts. Use `--binary` to reuse an existing test executable.

Check opening congestion and the two-minute crossing separately. Require progress toward the requested positions as well as a limit on stalled orders. Add `--max-p95-ms` with the desired tick budget when comparing runs on the same machine. The limits check only the current build and the command still emits all JSON rows on a regression.

```sh
python3 scripts/benchmark_traffic.py --units 1024 --ticks 300 --min-progressed 1020 --max-stalled 16
python3 scripts/benchmark_traffic.py --units 1024 --ticks 3600 --min-near-goal 800 --max-stalled 20
```

To inspect individual routes on a single run, invoke the test binary from `Code/Main`.

```sh
RUST_MIN_STACK=16777216 WORLD_SCENARIO_UNITS=1024 WORLD_SCENARIO_TICKS=1500 WORLD_SCENARIO_TRACE=1 \
  /path/to/main-tests --ignored --nocapture --test-threads=1 world_scenarios_crowded_enhanced_tick_cost
```

The crowd mirrors its starting positions through the center of the map. These neutral movers exercise steering and contact. They cannot reserve passages. Use `parallel_probes_preserve_known_and_new_queues_in_survey_order` to compare reservations by owned drivers across the parallel threshold.

Displacement alone counts circling as movement. A second measurement counts units that have closed at least five map units or ended within five of the requested spot. The stall count measures movers with an active target that have stayed within six horizontal units of an anchor for at least 90 consecutive ticks at the end of the run. It resets when the target disappears or the mover leaves that radius. Older binaries reported steering patience, which can carry across movement. The runner labels that value `patience_ge_90` and excludes it from the stall gate. Set `WORLD_SCENARIO_TRACE` to print those stalls and individual cases of insufficient progress. Compare digests between identical runs. Changes to steering or landing rules can intentionally change the final positions.

Use `--baseline /path/to/previous --require-same-result` for optimizations that should keep gameplay identical. This compares the final state digest and all route counts before accepting the timings. On POSIX, `process_cpu_ms_per_tick` divides the entire benchmark process’s CPU time by the number of ticks, including startup, worker threads and frame construction. Use the elapsed logic tick percentiles to check the 30 Hz budget.

Set `WORLD_SCENARIO_RULES=classic` to compare the same scene with the default Enhanced fixture, and `WORLD_SCENARIO_TICKS` to change the length (default 300). The synthetic map now has matching terrain, navigation and simulation bounds from 0 to 640. It uses a 40-unit partition cell by default. Set `WORLD_SCENARIO_CELL_SIZE=1` for an extreme visibility grid. Each run retains the full checksum at the native cadence.

The two sweep visitors in [PartitionManager](../Code/Main/src/game_logic/partition_manager.rs) share a live index. Local boxes read cell lists. Wider boxes scan sorted body bounds and check partial overlaps against actual occupied cells, since rotated hulls can leave empty corners. Only callers requiring distinct IDs in order pay for sorting local results.

Run `cargo test --locked -p generals_main --lib scattered_army_local_blast_matches_exhaustive_candidates -- --nocapture` to compare local queries with a full scan. In the 1,024-wreck fixture, 128 blasts examined 1,127 candidates out of 131,072 possible checks and returned the same hits. This measures how much work the query avoids. Frame time also includes motion, callbacks, AI and rendering.

The visibility checksum still visits every cell every 100 ticks. One flag per 64 cells lets untouched blocks read the default counters from cache. Any unrestricted edit invalidates all flags. Restore derives them from the native counters, including changes invisible in the rendered fog. They are local optimization data and never enter the save or checksum.

### Opening congestion and longer crossings

On the M2 Max, the first steering revision (`59a8ed67cb`) was compared with `6257c2e09a` using the same 19 local edits in each build. Both used optimization level 2 for Main and Sim. The values below count the 1,024 units at each checkpoint. A unit can still be stuck at 50 seconds and arrive before two minutes.

| Time | Within five units before | Within five units after | Stalled before | Stalled after |
| --- | ---: | ---: | ---: | ---: |
| 10 seconds | 13 | 17 | 40 | 10 |
| 50 seconds | 513 | 449 | 20 | 24 |
| 120 seconds | 830 | 898 | 13 | 15 |

All 1,024 units made at least five units of progress or reached their goal by ten seconds, up from 1,023. The faster opening came with a slower middle. Some movers still waited behind parked vehicles. All 384 drivers moved in the parallel lane check.

In five alternating runs of 300 ticks, the median mean and p95 logic times at 400 units went from 7.80 and 18.31 ms to 6.14 and 14.57 ms. At 1,024 units they went from 13.81 and 19.79 ms to 15.66 and 26.13 ms. Other builds ran concurrently. The updated 1,024-unit p95 was 35.76 ms in a separate three-run comparison. The progress counts and digests repeated exactly across both batches. Measure again on an idle machine before drawing conclusions about frame rate.

### Earlier traffic progress with hull checks and local steering

This run compares the starting build at `b68f79ba21` with `20d026f110` on an Apple M2 Max using Rust 1.99.1. Both builds include the same local gameplay changes present before the comparison. The scenario uses the 40-unit cells above. Each row measures the state at that instant. The same unit can be stalled in one row and moving in the next.

| 1,024 movers | Within five units before | Within five units after | Stalled before | Stalled after |
| --- | ---: | ---: | ---: | ---: |
| 10 seconds | 15 | 13 | 34 | 40 |
| 50 seconds | 523 | 513 | 31 | 20 |
| 120 seconds | 799 | 830 | 46 | 13 |

At ten seconds the new build had six more stalled movers. At two minutes, 31 more movers were near their goal and 33 fewer were stalled. Of the 1,024 movers, 1,022 made at least five units of progress or got within five units of their destination. That still leaves 194 outside the arrival radius. The separate intersection test moved all 384 vehicles. The two-minute state digest was `678ee388d9abd360`.

Each build ran first three times and second three times at each size. The table gives the median of each statistic over six 300-tick trials and the total count of late ticks. Frame construction runs outside the simulation timer. These CPU measurements exclude GPU rendering.

| Movers | Build | Mean tick | Tick p95 | Tick p99 | Mean frame build | Ticks over 33.33 ms |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 400 | Before | 3.719 ms | 7.947 ms | 16.742 ms | 0.393 ms | 2 / 1,800 |
| 400 | After | 3.623 ms | 5.705 ms | 16.765 ms | 0.431 ms | 6 / 1,800 |
| 1,024 | Before | 15.030 ms | 23.182 ms | 28.309 ms | 1.396 ms | 25 / 1,800 |
| 1,024 | After | 12.711 ms | 19.543 ms | 27.625 ms | 1.330 ms | 24 / 1,800 |

The timing spread was large on this shared machine. In a separate three-trial run the 1,024-unit mean changed from 10.21 to 9.87 ms and p95 rose from 13.12 to 13.60 ms. At 400 units the six-trial run spent more time building frames and missed the tick budget four more times. Use the arrival and stall counts to check behavior across machines. The two-minute run repeated with two worker threads gave the same digest and passed both progress thresholds.

### Earlier traffic measurements after unifying motion and parking

These measurements compare the simulation before this pass (`146f653485`, with route counters added) and after (`a399aec477`). Both used an Apple M2 Max, Rust 1.99.1, the test profile above, a 40-unit partition and one test thread. Each row summarizes three 300-tick runs. Observations of the world, construction of the presentation frame and drawing on the GPU are outside the logic timer. These timings include the effect of the new paths taken by the units.

| Movers | Build | Mean tick | Tick p95 | Tick p99 | Mean frame build | Ticks over 33.33 ms | State digest |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 400 | Before | 3.810 ms | 4.643 ms | 5.939 ms | 0.352 ms | 0 / 900 | `0a5d3db4a596466f` |
| 400 | After | 3.069 ms | 3.605 ms | 3.889 ms | 0.342 ms | 0 / 900 | `fa3e3e9ecccf9942` |
| 1,024 | Before | 10.736 ms | 12.652 ms | 13.267 ms | 0.963 ms | 0 / 900 | `d16d4064812d9249` |
| 1,024 | After | 8.855 ms | 10.863 ms | 11.329 ms | 0.931 ms | 0 / 900 | `66358732dc7b488b` |

All three repeats of each build and size produced the same digest. All 1,024 movers ended closer to the click after 300 ticks. Of those, 1,023 either gained five units or finished within five units of the click. At that moment 34 were stalled. This distinction matters because several units can make early progress and then jam at a crossing.

The longer runs show how many orders finish near their intended spot. The neutral movers have no player formation assignments. The scenario measures their distance to the requested point, even when they have stopped.

| Elapsed at 30 Hz | Within five units before | Within five units after | Stalled after |
| --- | ---: | ---: | ---: |
| 10 seconds | 7 | 15 | 34 |
| 50 seconds | 102 | 523 | 31 |
| 120 seconds | 139 | 799 | 46 |

The final 120-second digest was `4b5ebf3bca23025d`. Some walkers still wait behind parked hulls in this formation. Stalls are counted at the end of each run, so different movers can contribute at different times. The separate `dense_traffic_tick_cost` intersection moved all 384 vehicles on both builds. Its p95 tick fell from 4.39 to 3.90 ms.

### Earlier runs with only Sim optimized

With only `generals-sim` optimized at level 2, all 400 movers advanced in each 300-tick run. Initial routing is timed separately. The new mixed contact rules changed the state digests. Both digests matched before and after the partition lookup and matrix checksum optimizations with those rules held fixed.

| Cell width | Initial routes | Logic p95 | Worst tick | Over 33.33 ms | Final digest |
| --- | ---: | ---: | ---: | ---: | --- |
| 40 | 32.99 ms | 22.55 ms | 27.63 ms | 0 | `5694971fdcd7f902` |
| 1 | 33.47 ms | 25.50 ms | 30.53 ms | 0 | `9b275a0e7bb7d6c6` |
| 1 repeat | 33.38 ms | 25.72 ms | 31.14 ms | 0 | `9b275a0e7bb7d6c6` |

A 1,200-tick repeat with one-unit cells covered 12 checksum cycles with zero overruns, p95 23.67 ms and a 31.21 ms peak at tick 99. Final digest was `a3cdc63bfba5d7c3`. The separate convoy probe moved 384 of 384 drivers with a 12.55 ms p95 and 16.02 ms maximum. These CPU probes exclude rendering and do not measure input latency.

### Measuring window pacing

Run `python3 scripts/sample_world_presentation.py --binary target/debug/generals --lone-eagle --limit 120 --pan --seconds 8` with the game window visible. This sends a continuous right drag through the debug GPUI input path. Use `--drive` instead of `--pan` to track a moving unit. Check `render_size` for native 3840×2160. Repeat with `--no-vsync` to request unsynchronized output and verify the actual swap mode in the log. The platform can decline the request.

The runtime counts intervals over 9, 12, 17, 25, 50 and 100 ms between consecutive successful surface presents. Thresholds overlap. `fps` counts surface presents, `occlusion_fps` counts fallback textures and `gpu_output_fps` counts both. An occluded frame resets the interval. The over-budget sample count compares host pipeline duration with 1000 ms divided by the requested rate. Forward rendering includes waiting for a drawable. These host timings cannot measure GPU execution, monitor scanout or physical mouse latency. Initial route timing in the logic probe is separate from the tick budget.


### Before mixed walking-speed contacts

The corrected fixture produced these CPU timings for 400 movers over 300 ticks. The second build used `cargo --config 'profile.test.package.generals-sim.opt-level=2' test` to isolate simulation optimization. Host code stayed unoptimized. The budget is 33.33 ms per logic tick and excludes presentation.

| Test build | Cell width | Initial routes | Logic p95 | Worst tick | Over budget | Final digest |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Default | 40 | 68.26 ms | 30.48 ms | 35.57 ms | 1 | `cc4aa076e1468d10` |
| Optimized simulation | 40 | 34.79 ms | 27.20 ms | 28.81 ms | 0 | `cc4aa076e1468d10` |
| Default | 1 | 68.03 ms | 30.72 ms | 64.87 ms | 5 | `9ad01b1d3f954c19` |
| Optimized simulation | 1 | 33.31 ms | 28.22 ms | 34.89 ms | 3 | `9ad01b1d3f954c19` |

The one-unit stress grid still shows the cost of checksumming all sixteen player lanes every 100 ticks. The two grid sizes have different spatial membership and must be compared separately. On the old grid layout, caching ground line checks within each A* search and removing redundant obstacle probes reduced the initial batch from 7.72 s to 4.82 s with unchanged digest `e1cbc1b60369773b`. The remaining difference in planning time comes largely from putting goals inside the navigation grid.

### Historical benchmark configuration

The following measurements predate the corrected fixture. Its path grid ran from −256 to 256 while destinations extended to 580. Its unconfigured partition used one-unit cells. Compare digests and timings only within the same fixture and rule set.

These numbers come from an Apple M2 Max (12 cores, 32 GB) using the workspace dev profile (opt-level 2, not release or LTO) and a single test thread. Other builds ran in parallel, so treat them as relative.

The test also prints a `state digest`, a hash of every body's fingerprint at the end of the run. A performance change must leave it unchanged for both rule sets.

| Scene | Logic tick mean (worst) | `observe_travel_tick` | Frame build | `observe` per frame |
| --- | --- | --- | --- | --- |
| 200 units, Classic | 8.1 ms (90 ms) | 0.0002 ms (inactive) | — | — |
| 200 units, Enhanced | 11.0 ms (91 ms) | 0.32–0.36 ms | 2.6 ms | 0.05 ms |
| 400 units, Classic | 14.4 ms (98 ms) | 0.0002 ms (inactive) | — | — |
| 400 units, Enhanced | 21.5 ms (110 ms) | 0.44–0.47 ms | 4.6–5.0 ms | 0.09–0.10 ms |

The presentation columns come from the earlier run; the look-ahead change does not touch them. Enhanced used to cost 42–45 ms at 200 units and 120 ms at 400 (Classic 8 and 15.6 ms), with the same digests. Almost all of that went to the road look-ahead in `street_traffic.rs`. Each driver checks a box up to 200 units long. That scene used one-unit cells because it omitted `PartitionCellSize`. So each query scanned every occupied cell, more than 4,000 of them. It also visited each peer once for every cell that peer covered, about 1,200 visits for 225 objects. `visit_distinct_sweep_candidates` now visits each object once. It skips any partition module whose cell rectangle lies outside the box.

That still left the look-ahead at about a quarter of the Enhanced tick at 400 units (12.2 and 25.3 ms before the next change). Most of it went to iterating the partition's hash map and sorting every registered ID once per driver. `PartitionManager` now keeps each module's cell rectangle in a vector sorted by ID. Every place that changes a module's cells updates it, and a restore rebuilds it. A wide query walks that vector in order, so it needs no hash iteration, sort or allocation. The vector is derived from live membership and is never saved, so a module that moved earlier in the tick is found where it is registered now, as before. `driver()` also tests the locomotor before the kind-of lookups, so infantry candidates fail cheaply. The look-ahead is now about 12% of the Enhanced tick, almost all of it the per-candidate checks. The digests did not change. Enhanced costs about 1.35 to 1.5 times Classic.

The earlier presentation field cost under 0.5 ms per tick. At 16-unit cells this map's field is 40×40 cells, about 28 KiB (18 B per cell, counting material and schedule flag), plus sparse maps for any upper floors. The grid grows with the map's area. This headless measurement excludes GPU presentation.

A later unoptimized test run with obstacle screening and sparse route records moved all 400 units over 300 ticks with the same digest (`c0efbc81ed8064a7`). Initial routing took 7.66 s. Logic averaged 23.15 ms, with 27.12 ms at p95 and 61.45 ms at p99. Five ticks exceeded the 33.33 ms budget, including all three periodic checksum ticks. Checking where effects can travel raised the field update to 1.24 ms per tick. These measurements describe one run on the development machine.

After folding the fixed player lanes directly in the fog checksum, the same unoptimized scenario moved all 400 units and retained the same digest. Initial routing took 7.60 s. Logic averaged 21.86 ms, with 25.65 ms at p95 and 28.02 ms at p99. Only the three checksum ticks exceeded budget (38.2–40.3 ms). The p99 excludes those three samples. The checksum still reads the full grid in simulation order. These are CPU timings from a test build and exclude GPU presentation.

### Visibility and contact

Enhanced presentation can initialize a neutral, undamaged map structure from its native mesh while it is outside sight. The per-viewer scene retains that exterior until observation resumes. Hidden demolition must preserve the last image at the old location. The rendering decision never grants sight or a target. Check by approaching a village, moving away, destroying a house out of view and returning. Enemy construction and mobile units must stay hidden until discovered.

For trees, inspect a diagonal impact in the snow and move the camera across the crown during the fall. The root stays in place and the shadow should follow the trunk. Enhanced rebound is limited by angular acceleration and loses energy on each contact. Classic retains its original rotation and bounce.

Run the [world interaction gate](../scripts/check_world_interactions.py) from GeneralsRust. Its filters require at least one passing test per named group. See [world integration](world-integration.md) for asset requirements, comparison scenarios and performance capture. Beads cnc-y3f4 holds current evidence.
