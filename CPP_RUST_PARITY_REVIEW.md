# C++ / Rust behavioral parity review

Date: 2026-12-10

Eight read-only comparisons of retail C++ (`GeneralsMD/Code/GameEngine`) against the Rust port (`GeneralsRust`). Each finding below was checked against the cited lines. Network code and sealed modules were left out. Style, naming, and ownership differences are not listed.

Logic frames are 30 per second.

## Match-breaking

### Fire-time range ignores the target’s size and bridge ends

`WeaponTemplate::fireWeaponTemplate` measures one bounding-sphere distance: both radii are removed, and a bridge uses the nearer attack point (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Weapon.cpp` around 819–863).

Rust always passes a position into `is_within_attack_range` (`GeneralsRust/Code/GameEngine/GameLogic/src/weapon/weapon_instance.rs` 2194–2198). That branch in `weapon_range.rs` 44–54 measures with a target radius of `0.0`, so the victim radius and the bridge-abutment choice never run.

A large structure or a bridge that is in range in C++ is rejected here. The reject still spends the shot, which is what C++ does after a real range failure (`Weapon.cpp` 2617–2620; Rust callers then call `apply_post_fire_state`).

### A scattered shot still homes

C++ rolls a scatter radius and, when that roll is greater than 0, launches with a null victim so the projectile does not track (`Weapon.cpp` 980 and 1127–1134).

Rust keeps `victim_id` after `scatter_aim_point` and passes it into `projectile_launch_at_object_or_position` (`weapon_instance.rs` 2286–2328, `weapon_instance_combat.rs` 1370–1428). Homing weapons with `ScatterRadius` or infantry inaccuracy fly at the unit.

### Subdual recovery runs on healthy units

`SubdualDamageHelper` starts asleep until a positive subdual hit. An unsigned countdown of `0` wraps and skips the heal (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Helper/SubdualDamageHelper.cpp` 16–20 and 32–50).

Every object update calls `update_in_owner` and drops the sleep result (`GeneralsRust/Code/GameEngine/GameLogic/src/object/object_update.rs` 217–218). `saturating_sub` leaves a `0` countdown at `0`, so the helper immediately applies negative `DAMAGE_SUBDUAL_UNRESISTABLE` (`subdual_damage_helper.rs` 160–172). After the pool is empty the sleep is still ignored, so the heal keeps firing on the heal-rate timer and the next real hit starts from a negative pool.

### Inactive-body objects never run die modules

`InactiveBody` is constructed already effectively dead, and unresistable damage, including `kill`, calls `onDie` once (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Body/InactiveBody.cpp` 22–26 and 70–83).

`attempt_damage_inner` and `kill_with_type` return `AlreadyDead` before the body (`GeneralsRust/Code/GameEngine/GameLogic/src/object/object_combat.rs` 2146–2148 and 2332–2334). The die call inside `InactiveBody::attempt_damage` (`inactive_body.rs` 67–83) is not reached. Props and other inactive-body objects do not run die modules.

The same early return also skips the blast shock, spin, and flail that `Object::attemptDamage` still applies to effectively dead objects with physics.

### Disabled units still take move, attack-move, and guard

`Object::isMobile` is false for `KINDOF_IMMOBILE` or any disable (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Object.cpp` 2878–2886), and those commands return without changing state.

Rust treats “mobile” as “a locomotor is selected” (`GeneralsRust/Code/GameEngine/GameLogic/src/object/unit/ai_native_commands.rs` 407, 600, 791). EMP, hack, subdue, or hold clears the old order and starts the new one. A mobile unit with no locomotor selected is ignored.

### Stop does not idle passengers, and it does stop projectiles

`privateIdle` returns immediately for projectiles, then calls `aiIdle` on every contained object (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Update/AIUpdate.cpp` 3067–3090).

`AiCommandType::Idle` always clears and enters idle (`ai_native_commands.rs` 1322–1327). Passengers keep their previous order. A projectile given idle is halted.

### Tunnel-network guard uses the command position

C++ `privateGuardTunnelNetwork` stores only the guard mode and walks to `getGuardLocation()`, which stays at the origin until a real guard-position or guard-area command (`AIUpdate.cpp` 4048–4060; `AIStates.cpp` `AITunnelNetworkGuardState::onEnter`).

`GuardTunnelNetwork` forwards the command (`ai_native_commands.rs` 851–869). A later tunnel-guard walks to the last move goal or stays put, and the command’s pursuit mode is dropped.

### Really-damaged speed, turn, and acceleration are invented when the damaged field is 0

C++ uses the damaged template value as authored, including `0`, then caps it by the instance maximum (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Locomotor.cpp` 768–816).

At `ReallyDamaged` or `Rubble`, Rust turns a non-positive damaged field into half the healthy rate and clamps a larger damaged field down to the healthy rate (`GeneralsRust/Code/Main/src/game_logic/object/physics.rs` 1427–1490). A wrecked unit authored to stop still moves and turns at half rate. One authored to be faster when wrecked is held to the healthy rate.

### Omitted `MinTurnSpeed` lets wheels yaw at full rate

The C++ constructor leaves `m_minTurnSpeed` at a huge sentinel, so `moveTowardsPositionWheels` keeps the yaw factor near 0 (`Locomotor.cpp` constructor and 1282–1286, 1437–1444).

The Main frame step uses `wheeled_turn_factor` (`physics.rs` 525–535). A `0` minimum is replaced with `maxSpeed/4`, and the unit reaches full turn rate once it is moving. The locomotor numeric test records an omitted `MinTurnSpeed` as `0`. GameLogic’s INI bridge restores the sentinel when the Common value is `0`; this difference is the Main frame step.

### Targeting range is center distance, and exact range is included

`AI::findClosestEnemy` keeps a target only when bounding-sphere distance is strictly inside the radius (`GeneralsMD/Code/GameEngine/Source/GameLogic/Object/PartitionManager.cpp`, `distCalcProc_BoundaryAndBoundary_2D`, around 768–819; `AI.cpp` `findClosestEnemy`).

`find_objects_in_radius` admits by center XY distance and uses `<=` (`GeneralsRust/Code/GameEngine/GameLogic/src/system/game_logic_impl/partition.rs` 66–86). `find_closest_enemy_for_source` builds its candidate list from that query. A large enemy whose center is outside the radius but whose hull is inside is a C++ target and is missing here. A target sitting exactly on the radius is acquired here and rejected in C++.

### Thrust with a zero max angle still applies force

`tryToRotateVector3D` treats `|maxAngle| < 0.001` as no rotation and returns `0`. `moveTowardsPositionThrust` applies force only when the forward-speed delta or that angle is non-zero, and facing uses `getMaxTurnRate` (damaged rate, instance cap, and the ultra-accurate `×2`) (`Locomotor.cpp` 98–102, 1941–2002).

`try_to_rotate_vector3d` on `max_angle <= 0` returns the full angle between the vectors (`GeneralsRust/Code/GameEngine/GameLogic/src/locomotor/core_impl/thrust.rs` 14–26). The GameLogic thrust update then takes the force branch whenever that angle is non-zero, and the pose write uses the raw template turn rate (`move_dispatch.rs` 465–497). With default `MaxThrustAngle = 0`, a speed-matched thrust unit still takes a damping force every frame it is not already aimed at the ideal direction. `set_max_turn_rate(0)`, the really-damaged turn rate, and ultra-accurate doubling do not apply on that path. The Main thrust step in `physics.rs` does return `0` for a near-zero angle and uses `effective_turn_rate()/30`.

## Noticeable

### A scatter-table shot skips `ScatterRadius`, and a projectileless hit uses the pre-offset point

C++ consumes one scatter-table slot, then still applies `m_scatterRadius` inside `fireWeaponTemplate` (`Weapon.cpp` 2584–2610 and 954–995). Damage and the speed delay use that table-offset `victimPos` (`Weapon.cpp` 1002–1006 and 1035).

Rust forces the second roll to `0` after `take_scatter_target_pos` (`weapon_instance.rs` 2180–2188 and 2286–2288) and times projectileless damage from `flight_position`, saved before the table offset (line 2384).

### A zero-scatter shot at a structure aims at the geometry center

C++ raises the aim point with `getCenterPosition` only inside the scatter block (`Weapon.cpp` 964–966). With no scatter, the destination stays on the object position (line 952).

Rust assigns the structure center for every structure victim before the scatter test (`weapon_instance.rs` 2278–2280).

### Explosions do not shock effectively dead objects

C++ `ActiveBody::attemptDamage` returns on effectively dead, and `Object::attemptDamage` still applies tapered shock, random rotation, stun, and `MODELCONDITION_STUNNED_FLAILING` when shock amount and radius are positive (`Object.cpp` 1800–1834).

Rust returns at `object_combat.rs` 2146–2148, before the shock block. Slow-death and other zero-health objects that are still on the map do not get that blast impulse.

### Guard and move goals are clipped to a different rectangle

Player moves in C++ use `setGoalPositionClipped`: axis clamp to the playable terrain extent, inset by half a partition cell (`AIUpdate.cpp` 333–366). Guard-position leaves an in-bounds click unchanged and, only when the point is outside that extent, snaps it with `findClosestEdgePoint` (4027–4034).

Move, attack-move, and guard in Rust use `clip_goal_position` (`ai_native_commands.rs` 49–77): axis clamp to the pathfind extent, inset by half a pathfind cell (5 world units), or by aircraft preferred height. A goal of exactly `(0,0,0)` is then discarded (`state_machine_driver.rs` 296–298), so guard-at-origin keeps the previous goal.

Orders near or past the border land on a different point. An in-bounds guard click within 5 units of the pathfind edge is pulled inward.

### A paused production queue stops the build timer

Retail `ProductionUpdate::update` increments the head every logic frame unless the producer is sold, has no player, or the unit is no longer allowed (`ProductionUpdate.cpp` 641–648 and 686–687). There is no pause flag.

`BuildingData::advance_production_progress` returns immediately when `production_paused` is set (`GeneralsRust/Code/Main/src/game_logic/buildings.rs` 481–485). The comment marks this as a host extension. While that command is on, build time stops. Retail keeps counting frames.

The live queue is this `BuildingData` path (`world_tick/production.rs`), not the `ProductionUpdate` modules, which keep separate queues.

### Host fog classification is not the C++ per-team immobile test

Cell levels match: current `1` is shrouded, `0` is fogged, otherwise clear.

On a fully fogged footprint, C++ uses the viewer’s relationship to that object’s team, and `KINDOF_IMMOBILE` only (`PartitionManager.cpp` 1634–1643). A neutral immobile object stays fogged. Anything else that is not an already-seen immobile non-mine becomes shrouded.

The host vision pass ORs `KindOf::Structure` into immobile and passes player-to-player neutrality into `mix_object_shroud_from_cells` (`GeneralsRust/Code/Main/src/game_logic/world_objects/spawn_templates/vision.rs` and `partition_coi.rs`). A structure that is not `KINDOF_IMMOBILE`, or a building whose team relationship is enemy while the player relationship is still neutral, stays fogged in the host and is shrouded in C++.

Human acquire still requires `OBJECTSHROUD_CLEAR` on both sides. Computer acquire does not set the unfogged filter, so shrouded enemies are returned on both sides.

### Orient-to-object plus attach-to-object drops the matrix translation

`ParticleSystemFXNugget::reallyDoFX` copies the full object matrix, then attaches without a separate `setPosition` (`GeneralsMD/Code/GameEngine/Source/GameClient/FXList.cpp` 606–621). `ParticleSystem::setLocalTransform` stores that matrix, translation included. On update, a non-identity local matrix is concatenated with the parent, so an object transform `(R, P)` becomes translation `R*P + P`.

Rust `set_local_transform` stores a 3×3 (`GeneralsRust/Code/GameEngine/GameClient/src/effects/particle_system.rs` 891–896). `do_fx_with_services` then calls `attach_to_object` (`fxlist_integration.rs` 829–851), which places the emitter at the object position. With both flags set, retail spawns from the compounded matrix. Rust spawns at the object. Non-attached orient still matches, because `setPosition` overwrites translation on both sides.

### Grounded air locomotors that are blocked still run the full mover

`locoUpdate_moveTowardsPosition` clears the blocked flag for an air-surface locomotor only when the unit is also treated as airborne (`Locomotor.cpp` 1004–1026). Otherwise it scrubs 2D speed to the desired speed and only pivots.

`Locomotor::loco_update_move_with_access` clears `blocked` whenever the air surface bit is set (`GeneralsRust/Code/GameEngine/GameLogic/src/locomotor/core_impl/move_dispatch.rs` 197–205). The height test is not used. On the GameLogic frame update, a grounded air locomotor that is blocked still runs the full mover. The Main step does require both conditions (`movement_support.rs` 1788–1800).

### Trees and props do not sway

`Drawable::updateDrawable` runs every client update before fade (`GeneralsMD/Code/GameEngine/Source/GameClient/Drawable.cpp` 1152–1156). `SwayClientUpdate::clientUpdate` advances the breeze angle and pre-rotates that drawable’s instance matrix (`SwayClientUpdate.cpp` 77–109). `Drawable::draw` multiplies that matrix into the mesh.

The shell tick only runs `AnimatedParticleSysBoneClientUpdate` (`GeneralsRust/Code/GameEngine/GameClient/src/drawable/drawable/native_client_update.rs` 120–132), called from the drawable walk in `native_render_receiver.rs` 378–381. `SwayClientUpdateModule` is created and bound to its owner at admission (`semantic_admission.rs` 991–994). Its `client_update` (`sway_client_update.rs` 57–99) is not on that walk. The breeze never leans trees or props. The instance matrix the renderer uses stays at identity.

`SwayClientUpdateModule::client_update` writes the GameLogic drawable’s instance matrix. The mesh pose used by the shell is the receiving drawable’s own transform.

## Edge

### A range-rejected shot skips the barrel wrap

C++ resets a past-the-end barrel before `fireWeaponTemplate` and still decrements that counter when the shot is rejected (`Weapon.cpp` 2577–2620).

The out-of-range return in `weapon_instance.rs` 2200–2202 happens before `validate_fire_barrel` (2236–2243). If the rejected shot is the one that should have wrapped, the next accepted shot wraps and reloads `shots_per_barrel` again, so the rejected shot does not consume a round on barrel 0.

### A quantity batch stops the frame counter after the first exit

Every C++ production update increments `m_framesUnderConstruction` on the head, including after percent is already at least 100 and while later copies of a quantity batch are waiting on the exit (`ProductionUpdate.cpp` 686–702 and 821–853). A worse power ratio can push percent back under 100, and the counter keeps climbing until it catches up.

After `quantity_produced != 0`, `advance_production_progress` no longer increments (`buildings.rs` 488–492). If power gets worse after the first exit and the new total is above the frozen count, the rest of the batch is no longer complete and the counter never moves. Those units do not appear until power improves enough to bring the threshold back down. Retail keeps counting and finishes them.

### Outward velocity at a zero emission offset is not zero

C++ `computeParticleVelocity` for `OUTWARD` (`ParticleSys.cpp` 1413–1472): a cylinder disk that normalizes to zero stays `(0, 0)`, so velocity is `(0, 0, otherSpeed)`. Sphere, box, and a zero line direction leave a zero vector unchanged, so velocity stays `0`. No extra random draws.

Rust `compute_particle_velocity_with_random` (`GeneralsRust/Code/GameEngine/GameClient/src/effects/particle_system/generation.rs` 258–301): a zero cylinder offset returns `(speed, 0, otherSpeed)`. A zero sphere or box offset samples a unit sphere and multiplies by `speed`, consuming extra client-stream draws. A zero line uses a normalize that is NaN for a zero vector. Non-zero offsets match.

## Paths that matched on the slices that were read

- Weapon reload frame counts (`clipReloadTime / rateOfFire` and `delayBetweenShots / rateOfFire`, both floored), clip refill to `0x7fffffff` when clip size is 0, and per-victim damage (full primary inside the primary radius, otherwise full secondary).
- Armor adjustment, ordinary health clamp, damage-state thresholds, kill-pilot, garrison clear, status duration, highlander and undead pre-armor clamps, immortal 1 HP floor, hive slave redirect, and healing of a dead bridge versus a dead non-bridge.
- Attack-object command entry, in-range stop, human auto-acquire give-up, guard-retaliate exception, computer units dropping airborne aircraft unless hunting, stealth drop, and dropping a dead, deleted, team-changed, empty-neutral-garrison, ammo-empty, locked-weapon, or shot-count-exhausted target.
- Tread and wheel braking polynomials, the hover lift equation, and the ultra-accurate turn doubling inside `getMaxTurnRate`.
- FX-list spawn count, offset, ground snap, attach versus world placement when orient is off, delay, and ordinary burst lifetime.
- Shroud reveal radius inputs (`ceil(radius / cellSize)`, minimum 1) and cell status values. Human targeting drops anything that is not fully clear on both sides.
- Drawable fade, client-only expiration, and hide/remove on the live tick, including `hidden || hiddenByStealth`.

## Scope

| Comparison | C++ | Rust |
|---|---|---|
| Damage and death | `Object.cpp`, body modules, `SubdualDamageHelper.cpp` | `object_combat.rs`, `object_update.rs`, `inactive_body.rs`, `subdual_damage_helper.rs` |
| Weapon firing | `Weapon.cpp` | `weapon_instance.rs`, `weapon_instance_combat.rs`, `weapon_range.rs` |
| Locomotor | `Locomotor.cpp` | `physics.rs`, `locomotor/core_impl/` |
| AI orders | `AIUpdate.cpp`, `AIStates.cpp` | `ai_native_commands.rs`, attack and guard states |
| Drawable update | `Drawable.cpp`, `SwayClientUpdate.cpp` | `native_client_update.rs`, `native_render_receiver.rs`, `sway_client_update.rs` |
| FX and particles | `FXList.cpp`, `ParticleSys.cpp` | `fxlist_integration.rs`, `particle_system.rs`, `generation.rs` |
| Production | `ProductionUpdate.cpp` | `buildings.rs` (`BuildingData` is the live queue) |
| Shroud and partition | `PartitionManager.cpp`, `AI.cpp` | `partition.rs`, `target_acquisition.rs`, host vision pass |
