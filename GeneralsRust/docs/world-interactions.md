# How units interact with the environment

A new vehicle should need a locomotor, a physical footprint and material data. It should inherit soil disturbance, air displacement and water wakes. A unit script should not schedule those effects.

## Where a change belongs

| Question | Owner and interface |
| --- | --- |
| Can these bodies meet, and what blocks travel? | Main game logic in [contact_policy.rs](../Code/Main/src/game_logic/world_tick/contact_policy.rs), [contact_geometry.rs](../Code/Main/src/game_logic/world_tick/contact_geometry.rs) and [motion_sweep.rs](../Code/Main/src/game_logic/world_tick/motion_sweep.rs). Use the moving footprint and the first admissible hit. |
| Which body moves after contact? | [WorldContacts](../Code/Main/src/game_logic/world_tick/world_contacts.rs) accumulates passive changes before committing. Keep gameplay consequences on the world tick. |
| What motion reaches the surroundings? | [Motion::resolve](../Code/GameEngine/Sim/src/surface_motion.rs) maps a physical coupling and frozen motion to an optional interaction. It knows nothing about unit IDs, templates, cameras or shaders. |
| Is the source observable? | [PresentationFrame::interaction](../Code/Main/src/presentation_frame/terrain_motion.rs) translates the legacy flags and appearance. Exclude fogged, hidden, contained, destroyed and stealthed sources before recording any visible history. A camera frustum is only a draw filter. |
| What remains after it passes? | [WorldEnvironment::observe](../Code/Main/src/presentation_frame/environment.rs) admits elapsed logic time and calls Interaction::deposit. [EnvironmentField](../Code/GameEngine/Sim/src/environment.rs) owns the local heat, moisture, disturbance and scorch response. |
| How do smoke and wind combine? | [ParticleRenderFrame::apply_environment](../Code/GameEngine/GameClient/src/effects/particle_airflow.rs) samples heat after lateral motion. Temperature and rotor pressure produce one vertical displacement, checked against the world before use. |

## Worked example: a vehicle crossing a wet bank

The receiving frame maps the vehicle to Hull. Horizontal speed controls the size of its displacement. Vertical suspension movement alone produces none. Live pressure stays at the hull. Residual pressure follows the trailing edge only in water, with direction taken from travel so reversing works. The same travel interaction deposits disturbance and moisture. The next dust sample sees the wet patch even after the hull leaves. A walker uses Foot and leaves a smaller disturbance without a hull wake.

The adapter converts typed pressure to the signed radius expected by the existing GPU path. Keep that encoding out of movement code. When adding a new mover, reuse an existing coupling whenever its physical response is the same. Add a coupling only for a genuinely different interaction. Extend the shared resolver and test the absence of the effect as well as its presence.

## State and time

Motion uses Y-up coordinates, world units per second, and clearance relative to support. Particle data uses Z-up. Convert axes at the adapter. The simulation advances at 30 Hz. Queries may repeat during a render frame. Only the field owner deposits once per observed tick. Scene and mirror reads must never deposit or draw random numbers.

GameLogic owns collisions, ignition and authoritative rainfall. Local presentation memory is rebuilt from visible observations and is not saved as authoritative simulation state. A hidden mover must not reveal itself through a wake. If an effect changes traction, movement or damage, derive it in the simulation from world facts, include persistence and deterministic continuation there, and publish a read-only result. Never feed visible effects back into gameplay.

## Remaining seams

The snapshot still estimates support from terrain height and water flags. For bridge decks, shallow crossings and jumps, the next adapter should freeze the selected support layer, surface height and exposed water together. A useful comparison is the same crossing on the deck and in the river below it. Only the river passage should leave a wake. The existing [flight grid](../Code/Main/src/game_logic/pathfinding/grid_flight.rs) already resolves layered support for particles.

Local deposits sample the latest pose over bounded elapsed time. They cannot reconstruct a missed turn. For continuous tracks across skipped frames, publish swept contacts on logic ticks and consume them in order. Compare the same route with repeated, skipped and uninterrupted draws. Choose world-owned state for any persistent gameplay consequence. Keep selection, collision policy, and the Classic path independent of cosmetic quality.

Run the [world interaction gate](../scripts/check_world_interactions.py) from GeneralsRust. Its filters require at least one passing test per named group. See [world integration](world-integration.md) for asset requirements, comparison scenarios and performance capture. Beads cnc-y3f4 holds current evidence.
