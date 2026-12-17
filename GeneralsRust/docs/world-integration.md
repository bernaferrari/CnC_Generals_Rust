# World integration acceptance checklist

Use this review sheet with Beads **cnc-y3f4**, which owns scheduling, work status and evidence. A checked box means a concrete scenario passed. Open boxes include partial implementations that still need review. The 9/10 target is a player experience goal, not a percentage derived from test counts.

See [How units interact with the environment](world-interactions.md) for ownership, contact rules and extension examples.

## How to review

Start with contacts and movement, then environmental response and destruction. Prioritize land over water. Keep Classic rendering, lightweight compatibility and 30 Hz simulation throughout. Compare each new result with the same scene, camera and time in the baseline. Record the map, build, settings, test filter and any limitation in Beads.

Run `python3 scripts/check_world_interactions.py --retail-shell --gpu` from GeneralsRust with the installation paths described in the script. The automated checks cover only part of the review. Inspect motion at normal speed and the same moments paused.

For a one-minute timing sample, build the native app with `cargo build --locked -p generals_main --bin generals --features gpui-menu,network`. Run `python3 scripts/sample_world_presentation.py --limit 60` and repeat at 120 and 144. Use `--surface 0 --particles 0` for the original settings. The tool uses a private profile. Report the returned pixel dimensions and achieved rates. A menu run cannot substitute for a crowded skirmish.

For a moving skirmish sample, append `--lone-eagle --drive --capture /tmp/lone-eagle.png` with a fresh output path. The camera follows the starting USA vehicle toward the center. Compare the reported camera targets and ticks before comparing frames. Capture starts after timing ends.

## Surface integration plan

The [contact adapter](world-interactions.md) resolves floor, ceiling and exposed water. Enhanced travel leaves traces on completed ticks. Fires, light pulses, marks, smoke and dust now distinguish vertically stacked supports. Ground updates use a sparse work list in dry weather. Elevated memory expires with its support, including removal between draws and reuse of a layer by a different owner. A map with no elevated deposits skips the identity check. Separate the review of surface memory from visual occlusion and gameplay damage.

Beads **cnc-y3f4** contains the numbered continuation plan and acceptance scenarios. Work proceeds from stable surface identity and exposure (1–8), through elapsed time, shared airflow and movement intent (9–11), into wreck and scenery contracts (12–16), then settling, feedback, replay and performance (17–21). The most useful review scene puts two fires on stacked surfaces, runs a boat underneath and moves a rotor across one open edge. Check from two cameras and repeat after a load. The weather and individual cosmetic marks may rebuild, but simulation outcomes must agree.

## Verified integration

Enhanced tree motion uses logic frames and rotates around the planted root. A Lone Eagle dozer drive showed fallen trees still present at 57 seconds after the first capture at 36 seconds. Rest time is stored in the existing sink countdown. The subsequent same-frame shadow projection, stencil reception, fog recovery and shared terrain, tree and water lighting response still need a combined visual review. Remembered building shadows use frozen box geometry and exclude small objects.

Enhanced ground traffic reads a map grid shared with the presentation field. The grid decodes the first matching base texture class using `WorldHeightMap.cpp` lines 2359–2382 and covers road segments at tile centres. Road corners and shoulders are approximate. At ground contact, wheels, treads and motorcycles use the same contact grip for acceleration, braking and lateral resistance. A square under the vehicle weights the covered materials by area. The patch is capped at one tile wide so it needs at most four samples. This approximates load transfer across a road edge without simulating individual wheels. Traffic spacing and destination approach use the same braking rate as the drive force. Top speed and navigation costs retain their authored values. Classic skips this response. Local spray and heat remain visual.

In Enhanced worlds with a material grid, explicit rain accumulates once per logic tick. Each material holds and loses water at its own rate. The simulation saves those levels in an appended terrain variant and includes them and active rain in the logic checksum. Dry saves keep the previous representation. The normal and snowy retail map settings do not generate rain. A host must set rain and change it back when it stops. Weather visibility and the legacy timing fields do not control driving.

`retail_ground_surface_keeps_beach_and_paving_in_the_saved_world` checks sand and paving on ShellMapMD and compares every saved material with the source grid. `ground_surface_survives_fresh_restore_and_rejects_malformed_cells` checks a fresh receiving world, invalid material codes, the Enhanced checksum and Classic clearing. Older raw saves have no material grid and retain their original drive response. New Enhanced saves with a material grid require a reader that understands the appended terrain variant.

After footprint blending, 759 Main and 32 Sim checks passed and Lone Eagle loaded into gameplay. Two 40-second 4K drives reached the same x/z (1005.5, 1005.6) at 59.85 and 59.69 FPS with 60 and 120 requested. A repeat after compilation still measured 60 FPS and ended at a different position after the selection changed. These snowy runs do not verify rain rendering or 120 FPS.

With surface braking and lateral grip, 40-second Lone Eagle drives at 3840 × 2160 covered ticks 60–1260. The 60 and 120 caps averaged 59.99 and 119.90 FPS with 30.00 Hz logic and 4.55 and 3.71 ms sampled p95 present time. The followed dozer stopped beside the same building. Camera XZ stayed at (1005.5, 1005.5) for the final three samples and (1005.6, 1005.7) for the final two respectively. The routes started in different places. The synthetic braking runs below compare actual vehicle poses each tick.

After enabling ground traction, 12-second Lone Eagle drives at 3840 × 2160 averaged 60.04 and 119.80 FPS (29.98 and 29.99 logic Hz). Sampled present time p95 was 4.54 and 3.72 ms. Camera travel was 359.99 units in both runs over ticks 60–420 from different starts. These runs check cruising speed. The movement fixture compares acceleration from rest.

With moisture-aware tracks, two 12-second Lone Eagle drives at 3840 × 2160 (surfaces and particles at 2) averaged 60.00 and 119.92 FPS. Sampled present time p95 was 4.33 and 3.65 ms. Between ticks 60 and 420 the camera followed the dozer for 359.93 and 359.99 units from different starts. The snow captures check tread continuity. The wet comparison uses controlled WGPU readback. Neither run measures a crowded battle.

A moving unit and a passing rotor share the same ground field. Enhanced treads read its current moisture at the centre of each track edge. Moisture affects contrast during the existing fade. The local field clears on a backward tick and picks up the world’s rainfall history immediately. Local deposits cannot change traction or extend track lifetime.

`small_contacts_keep_their_weight_between_cell_centres` checks the sum of deposited moisture and disturbance across 17 positions on uniform sand, including the centre between four samples. `only_visible_motion_deposits_ground_memory_once_per_tick` checks stealth, motion, paused presentation and a rewind. These checks cover the ground response, not individual footprint geometry.

The rotor pass ran 12 simulation checks, 65 client checks including native GPU readbacks, and 26 focused Main checks. A wider 676-check Main run preceded the final particle change. The optimized Lone Eagle save/load gate resumed gameplay. At 3840×2160 with both effects settings at 2, two 16-second menu samples starting at tick 60 averaged 59.98 FPS before adding mist and 59.97 FPS after. Sampled present time p95 was 4.38 and 4.41 ms respectively. These short capped runs do not measure sustained frame cost. The 180–450 beach captures show a subtle effect against bright surf, with small camera differences between runs. A matched moving-camera review is still needed.

The live water column determines spray pickup. Local cells remember spray and disturbance for presentation only. Ground impacts and rotor dust read the same wet ground classification. A deck can shield the ground, and a wall can block the direct path from a rotor. The 16-unit field blends adjacent samples, so very thin walls can still soften the edge of the wet area.

The road clearance pass ran 674 selected Main checks and the native Lone Eagle save/load gate. In two 12-second Lone Eagle drives at 3840×2160 with surface and particle settings at 2, the 60 and 120 caps averaged 60.00 and 119.86 FPS. Sampled present time p95 was 4.36 and 3.68 ms. The camera followed a dozer for 359.95 and 359.93 units respectively between ticks 60 and 420. Starting positions differed, so these runs check travel speed only. The paired simulation tests below compare actual positions across save/load.

The scenery pass ran 672 selected Main checks and four material tests. The optimized Lone Eagle save/load gate resumed gameplay. A separate 10-second 3840×2160 menu sample at a 60 FPS cap averaged 60.00 FPS and 29.90 logic ticks/s, with sampled present time p95 of 4.56 ms. Captures after sampling show the airborne soldier at ticks 570–600 and on the sand at 615–675. At 1650 the cliff model is still partially obscured by rocks. The vehicle contact checks do not establish mesh clearance for fixed scenery.

The surface airflow pass ran 316 Main checks, one simulation test and 66 client checks. Four opt-in Main scenarios were excluded from this run. Both the tree and water GPU tests exercise shelter. Enhanced surfaces prioritize up to 16 wing wakes and 32 nearby visible building hulls per view. The renderer uses 9,008 bytes for the terrain uniform, within the 9,020-byte reduced buffer test. The renderer budget does not change gameplay.

The aircraft pass (f53a8ad51) ran 313 Main checks, 85 client checks, one shared airflow test and six retail scenarios. Four retail checks skipped by the regular suite ran in that separate retail pass. Lone Eagle resumed in gameplay after loading a save.

| Situation | Expected consequence | Limit of the evidence |
|---|---|---|
| Low helicopter near fire | The rotor pushes fine material out and biases an eligible nearby ember transfer in the same direction. | Transfer decisions happen on the authored spread clock. The effect can miss a brief flyby. |
| Moving plane | A short wake follows the current direction and speed. Smoke and cooling particles move more than flames. | The wake uses the current velocity. A sharp turn does not preserve the old curved trail. |
| Deck above a fire | An intact deck screens the fire from overhead wash. Removing the deck restores the response. | A deck uses its own surface rather than a solid box. |
| Building between an aircraft and a fire | A solid wall blocks the aircraft’s influence on ember selection. Air can pass over its roof. Smoke drift and rotor dust use the same collision geometry. | The collision shape represents the whole building. Windows, open doorways and airflow around corners are unresolved. |
| Crowded crossing | Four approaching helicopters clear the crossing and continue after reload. Six transports also reproduce their positions after saves at tick 60 or 110. | Six-aircraft checks cover continuation. Arrival and minimum separation are asserted together only in the four-aircraft case. |
| Beach impacts | Sand residue varies with terrain position. Compare the same camera around tick 811. | The spacing of successive marks is still visible. The rim does not alter collision height. |

The simulation owns ignition eligibility and timing. It queries the local partition using current aircraft poses. Presentation reuses the airflow calculation with visible aircraft and can retain residual rotor pressure. Visual history, camera culling, graphics settings and particle counts never select a fire recipient. With Enhanced motion a slightly farther downwind candidate can win within the original eligible cell ring and radius. Classic motion skips the aircraft query and retains the original nearest candidate. Graphics settings remain independent.

The building shelter run passed 316 Main tests, 85 client tests, one shared airflow test and six retail scenarios. Lone Eagle resumed after save/load. A separate 30-second 4K menu sample at the 60 cap measured 59.56 FPS, 30.00 simulation Hz and 14.25 ms sampled p95. The beach captures show the landing sequence and impact aftermath. They do not show the angled wall test.

## Lone Eagle skirmish timing

Run `python3 scripts/sample_world_presentation.py --lone-eagle --drive --limit 60 --warmup 90 --seconds 60 --memory`. Add `--surface 0 --particles 0` for Classic graphics. Neither preset overrides simulation rules. These 3840 × 2160 samples follow the first available USA mobile unit. The routes began at different positions, so the timing difference cannot be attributed to the graphics settings.

| Graphics | FPS | Simulation Hz | Sampled p95 (ms) | Tracked camera X/Z at end |
|---|---:|---:|---:|---|
| Ultra surfaces and Enhanced particles | 60.01 | 29.99 | 4.16 | 1005.6 / 1005.7 |
| Classic surfaces and particles | 59.96 | 29.98 | 4.58 | 900.0 / 1160.5 |

The first route reached the vicinity of (1000, 1000). In the second run the vehicle stopped near the church. The selection stayed active and the tracked camera did not advance from tick 691 through 1889. An earlier run stopped in the same place. This is the pre-fix baseline. The two graphics presets alone do not establish the cause. Sampled process RSS in the first run rose from 947 to 985 MiB, peaking at 992 MiB. A minute is too short to establish memory stability.

After 34e90ff35, a 40-second 4K follow with Classic graphics and Enhanced movement started at camera X/Z (602.7, 1611.7), passed the church and reached (1005.4, 1005.5) by tick 993. It measured 59.97 FPS and 30.02 simulation Hz. The native start varies. Use the fixed retail regression below to repeat the exact failing approach.

The 87 client tests include `native_tree_decal_first_dirty_build_defers_draw_and_uses_world_aligned_uv`. It checks ground projection, reuse, sun changes and returning to Classic. At tick 285 the snow captures show a soft directional shadow attached to the trunk in Enhanced. The canopy is an approximation from scaled tree bounds. The two cameras were offset, so this is a visual review only. The native save/load gate resumed Lone Eagle in gameplay.

## Native menu timing

3840 × 2160, Ultra surfaces, Enhanced particles, starting at tick 180. No automatic frame captures. The longer sample spans more of the scene, so the rows cover different workloads.

| Requested cap | Seconds | Achieved FPS | Simulation Hz | Sampled p95 (ms) |
|---:|---:|---:|---:|---:|
| 60 | 60 | 59.69 | 30.00 | 14.09 |
| 120 | 10 | 59.98 | 29.99 | 14.60 |
| 144 | 10 | 59.44 | 29.97 | 14.94 |

The host presented around 60 FPS at every cap. Confirm display refresh, frame scheduling and GPU cost on a high-refresh setup before claiming 120 or 144 FPS.

## Baseline evidence

The supplied reference assessment reports 252 world checks, six retail scenarios, 26 flight and restoration checks and 75 particle and terrain checks. Its 8.85-second 4K sample measured 59.42 FPS with 14.38 ms p95 presentation time. These are historical observations. Repeat under sustained load before judging performance.

- [x] Opposing helicopters separate and resume their routes. See `live_host_chinooks_pass_and_resume_opposing_routes` at c6ae50954.
- [x] Occupied overhead traffic prevents unsafe escape. See `boxed_flight_yields_to_occupied_or_incoming_overhead_traffic` at c6ae50954.
- [x] Examine the lighter beach dust and shaded crater rim from fd810a3af. The depression is visual only.
- [x] In `saved_fire_resolves_both_aircraft_and_each_shelter_at_ember_time`, save an authored scene one tick before its first ember transfer. Compare restored rotor and wing contributions with each wall present and removed. Check ignition, the next wake and RNG after restoring with both walls intact and with both removed. The fire clock advances against fixed aircraft poses.
- [ ] Repeat the combined shelter test with moving aircraft in a live retail match.

## Phase 1 — Finish the unified physics foundation

Check these properties against their authoritative owners. Audit note: the
shared `Material` taxonomy and the `PhysicalProfile` unified description live
in `generals_sim::material`; `Object::physical_profile` builds the canonical
per-body description from live state, and loose-stone contact resolution now
consumes it — chassis-stone contacts conserve momentum through the inelastic
mass coupling pinned by
`loose_stones_couple_to_chassis_mass_with_conserved_momentum`. Objects still
carry no temperature continuum beyond the flame flag, and most interactions
still read piecemeal state instead of the profile.

- [ ] **Mass** — Resistance to movement
- [ ] **Momentum** — How movement continues
- [ ] **Geometry** — What physically occupies space
- [ ] **Material** — How surfaces react
- [ ] **Friction** — Sliding and stopping
- [ ] **Restitution** — Bouncing
- [ ] **Strength** — Whether something breaks
- [ ] **Mobility** — Whether something can move
- [ ] **Support** — What holds something up
- [ ] **Temperature** — Heating and cooling
- [ ] **Airflow response** — How wind influences it

```text
Player commands / AI
         ↓
Movement intentions
         ↓
Forces and environmental influences
         ↓
Predicted movement
         ↓
Collision and contact resolution
         ↓
Physical consequences
         ↓
Persistent world changes
         ↓
Animation, rendering and sound
```

- [ ] Consolidate movement exceptions and duplicated collision checks.
- [ ] Resolve simultaneous contacts involving several objects.
- [x] Check fast crossing paths at equal and different heights in both update orders. See `crossing_segments_respect_time_and_altitude_in_both_orders`.
- [ ] Improve continuous collision detection across moving objects.
- [ ] Handle narrow passages, crowded bridges and moving obstacles.
- [ ] Improve support transitions between terrain, roofs and bridges.
- [ ] Prevent overlapping, tunnelling, oscillation and artificial acceleration.
- [ ] Verify save/load during active physical interactions.

**Milestone:** A single predictable physical world, including unusual combinations of objects.

## Phase 2 — Make movement feel exceptional

### Aircraft

- [x] Predict converging paths. Tested by `crossing_segments_respect_time_and_altitude_in_both_orders`.
- [x] Prefer lateral avoidance. Tested by `narrow_pass_uses_free_side_before_climbing`.
- [x] Respect occupied altitude bands. Tested by `boxed_flight_yields_to_occupied_or_incoming_overhead_traffic`.
- [ ] Coordinate formation movement.
- [ ] Smoothly return to the intended route.
- [ ] Improve banking, acceleration and braking.
- [ ] Prevent sudden heading reversals.
- [ ] Improve helicopter hovering and sideways departure.
- [ ] Make landing areas respond to nearby moving traffic.

### Ground vehicles

- [ ] Suspension responding to individual terrain contacts.
- [x] Check acceleration pitch and suspension continuity. See `accelerating_unit_pitches_on_host_present` and `suspension_recovers_consumed_acceleration_only_across_contiguous_draws`.
- [ ] Weight transfer during braking.
- [x] Cross a mixed surface in both directions along the map axes. `ground_surface_blends_by_supported_area_on_edges_and_corners` measures the load at 33 positions on each axis on dry and wet ground and checks a quarter-paved corner.
- [x] Check world rainfall without a camera. `ground_surface_rain_uses_only_world_ticks` compares 30 and 60 Hz updates and checks Classic isolation. `fresh_view_inherits_rain_before_any_vehicle_passes` checks the first rendered sample. `uniform_rain_matches_local_water_balance_and_drains` verifies dust suppression and eventual drying.
- [x] Stop after rain in `world_stress_synthetic_surface_braking`. Give the road 600 ticks of rain with weather hidden, stop the rain, then compare wheels, treads and motorcycles against dry paving. Check earlier braking and reload during braking. Compare moisture exactly and position and velocity within 0.01 each remaining tick.
- [x] Compare drive traction on sand, snow, grass and paving. In `ground_surface_limits_drive_force_only_in_enhanced_motion`, motorcycles, wheels and treads gain speed from rest in ascending order on snow, sand, grass and concrete. Classic gives all four surfaces the same initial speed. This check covers acceleration from rest.
- [x] Compare stops on snow and paving in `world_stress_synthetic_surface_braking`. Drive a wheeled vehicle, a tracked vehicle and a motorcycle down the same straight street for 360 ticks. Each brakes earlier on snow and finishes at rest within 12 units of the routed destination. Fail if it reverses by more than 0.01 units or overshoots the endpoint by more than one unit. Save while braking and compare restored position and velocity within 0.01 on every subsequent tick.
- [x] Check sideways slip in `ground_surface_controls_side_slip_only_at_contact`. At equal lateral speed a grounded wheeled vehicle retains more drift on snow than concrete. Check identical results in the air and baseline friction on Classic snow.
- [ ] Momentum through turns.
- [x] Preserve horizontal momentum in flight and suppress midair steering. Tested by `wheeled_jump_keeps_inertia_without_airborne_steering`.
- [ ] Natural motorcycle jumps over crests.
- [x] Stop a vehicle before a tree when a structure blocks the approach. See `a_structure_stops_overrun_before_the_tree_behind_it`.
- [ ] Appropriate reactions to small obstacles.
- [ ] Better recovery when blocked.

### Infantry

- [ ] Match animation speed to actual distance travelled.
- [x] Stop the gait cycle when movement is blocked and resume it on displacement. Tested by `infantry_gait_stops_on_block_and_resumes_on_displacement`.
- [ ] Improve local crowd avoidance.
- [ ] Respect walls, cliffs and obstacles.
- [ ] Improve falling, landing and recovery.
- [ ] Prevent floating bodies and premature disappearance.
- [ ] Improve transitions between standing, walking and running.

### Frame smoothness

- [x] Verify presentation deadlines are independent of the simulation clock. See `independent_deadlines_and_blends`.
- [ ] Check interpolation at 60, 120 and 144 Hz with matching 30 Hz game outcomes. Use substeps only for contacts that require them.

**Milestone:** Watching units move should be enjoyable even without combat.

## Phase 3 — Connect the environment

- [x] Test isolated ember choices under stationary, held, high and moving aircraft, including an intact deck and its collapse. See `aircraft_bias_only_local_eligible_ember_transfers`.

Use a low helicopter crossing a burning vehicle at the shoreline as the reference scene. Repeat from outside the camera view and after reload.

- [ ] **Wind** — Smoke, flags, vegetation, dust, water
- [ ] **Heat** — Fire, smoke, illumination, cooling
- [ ] **Moisture** — Terrain appearance, dust, footprints
- [ ] **Surface material** — Traction, debris, impacts
- [ ] **Physical disturbance** — Vegetation, loose objects, particles
- [ ] **Occupancy** — Navigation, movement, collision

- [x] The rotors disturb the sand. Tested by `rotor_dust_tracks_clearance_material_shoreline_and_paused_time`.
- [x] Carry cooling particles behind a passing plane while leaving the initial flash and heavy fragments anchored. Tested by `passing_wing_carries_cooling_material_but_leaves_flash_and_fragments_in_place`.
- [x] Nearby vegetation bends. See `tree_shader_applies_cutout_shroud_darken_and_sway` for exposed and sheltered trees. Compare `water_pulses_and_downwash_are_local_and_clear_with_the_source` for water under the same aircraft cues.
- [x] Smoke moves away from the helicopter. Tested by `airflow_uses_height_and_radius_and_keeps_fresh_smoke_anchored`.
- [x] Keep an indexed wake after 129 other sources and check shelter on either side of a deck. See `wing_grid_keeps_late_sources_and_respects_intact_decks`.
- [x] Test a thin wall between a helicopter and a fire, then disable collisions. See `aircraft_bias_only_local_eligible_ember_transfers`.
- [x] Check both sides of a rotated wall and the roof before and after an encoded save, then destroy the building. See `rotated_shelter_rebuilds_from_saved_geometry_and_reopens_on_removal`.
- [x] Exclude hidden structures from particle shelter. See `receiving_terrain_motion_only_shelters_with_visible_structures`.
- [ ] Inspect smoke drifting past a building corner in a rendered match. The probe tracks particle centers, so a wide puff can still overlap the wall.
- [ ] Dust and smoke mix naturally.
- [ ] Water reacts near the shoreline.
- [x] Fire illuminates airborne particles. The heat-column glow that already lit smoke now reaches every non-emissive airborne particle, weighted by how pale and large its scattering surface is: smoke strongest, then dust fronts, spray, mineral grit and foam, while flame, sparks and fireballs stay emissive-only because adding fire light would wash out the burn. `fire_glow_reaches_airborne_particles_by_their_scattering_surface` pins the gradient through the production `apply_environment` path — every lit field shifts warm (red over green over blue) near hot ground, none scatters more than pale smoke, emissive fields are untouched — and the existing `hot_ground_lifts_and_lights_smoke_in_still_air_without_crossing_a_deck` keeps the exact smoke weight invariant. Rolling dust and solid grains enter the environment loop with zero drift response, so their inertia and trajectories are unchanged; only their illumination is new. Classic is structurally invariant because the whole environment pass is gated behind enhanced sprite preferences. Remaining limits: ground-hugging mist never reaches the billboarded airborne path, illumination follows the heat column rather than individual flame sprites, and the per-field weights are physically ordered constants rather than measured material albedos.
- [x] Check landing and deck contact for loose grit. See `descending_grit_hits_a_deck_from_above_and_passes_underneath`.
- [x] Heavy fragments remain on the ground. Delivered by the mass rule in `Keep heavy debris as persistent irregular wreckage` (3dcf5e797): Enhanced clears the retail rest-kill on `CreateDebris` fragments at mass >= 15, so vehicle hulls and building panels persist where physics leaves them while fine material disperses. See `enhanced_heavy_fragments_remain_as_irregular_persistent_wreckage`.
- [x] Fine material disperses. Tested by `rotor_center_disperses_smoke_even_without_lateral_flow`.

**Milestone:** Unexpected combinations produce believable consequences.

## Phase 4 — Redesign destruction and effects

### Explosions

- [ ] Distinct silhouettes and timing.
- [ ] More convincing internal illumination.
- [ ] Shorter, controlled flashes.
- [x] Less repetitive smoke. Audit verdict: already satisfied by the per-personality noise domains — this row needed measurement, not new machinery. Classic renders the authored cloud sprite literally unchanged for every particle — the measured pairwise difference between any two same-age puffs is exactly zero, which is the retail repetition the row complained about. Enhanced draws each plume's silhouette, curl and shading from noise domains keyed by the personality hash, so any two puffs differ across more than half of their visible content at both young and mid-life ages. The native-GPU `smoke_personalities_differ_across_most_of_their_visible_content` renders four personalities of `StructureTransitionLargeSmoke` side by side through the production prepare path and pins the gradient: Classic diversity exactly zero as the invariant baseline, Enhanced diversity above a third of the visible signal at every measured age, and byte-deterministic frames. Remaining limits: diversity is different noise instances of one statistical family — feature scale, rise and expansion behavior stay uniform across puffs (behavioral variety belongs to the movement rows), and standalone puffs are deliberately translucent, reading faint in isolation until overlapping emission builds density.- [ ] Better integration with surrounding geometry.
- [x] Material-dependent debris. What explodes now determines what flies, classified once at the artwork boundary through the shared `Material` taxonomy: vehicle debris reads as steel (blue-tempered flat flakes, hot from impacts and explosions but cold from a crush), building debris reads as masonry (pale neutral mineral chunks, hot from explosions but cold when a damaged wall sheds them), and impact grit keeps taking its material from the exact terrain surface struck. Retail reuses one dirt atlas for all of these, so the system name is the authored material evidence — the same licensing the vehicle classification already relied on. `structure_explosion_debris_becomes_masonry_fragments_and_damage_stays_cool` pins the masonry palette, chunky aspect, flash heating and Classic invariance end to end through the production prepare path; `fragment_material_covers_vehicle_and_structure_debris_without_claiming_soil` pins the boundary — mortar grit, avalanche debris and mod-replaced artwork stay unclassified. Masonry breaks chunkier than steel flakes (aspect 0.50–0.85 against 0.30–0.62) because brittle fracture is not shear. Remaining limits: retail reuses the same three structure emitters for wooden and concrete buildings, so per-building materials would need victim plumbing that does not exist; masonry dust entrainment is left to the collapse jets and authored smoke rather than invented at the fragment boundary.
- [x] Share coverage across overlapping impacts without relighting older bursts. Tested by `overlapping_impacts_share_coverage_without_relighting_old_or_distant_bursts`.
- [x] Gradual cooling and dissipation. The burst shader spent its flame in the first half of life: heat drained linearly at 2.4 per lifetime, so the orange rolled out by mid-life, and density faded uniformly across age 0.26-0.75 — the fireball died in place as a dimming blob while the stock flat sprite was still fully bright, strictly worse than Classic. Cooling is now blackbody-shaped — fast early radiation leveling into a sustained incandescent roll (`2.4 * age * (0.35 + 0.65 * age)` keeps the flame structured through mid-life and spends it in the last third) — and dissipation tears the thinning body apart along its own turbulence: late in life the cooler folds thin out first while hotter filaments linger, so the tail reads as ragged embers breaking up instead of uniform dimming, and the density fade completes before the particle dies so nothing pops at the lifetime edge. The native-GPU `explosion_fireball_cools_gradually_and_dissipates_before_dying` renders the canonical retail `Explosion` (`EXexplo03`) at six points along its authored hundred-frame life through the production prepare path and pins the curve: total light never rebrightens once the rolling phase begins, mid-life sustains at least half the rolling fireball's luminosity (the pre-fix curve held less than a quarter), the flame hue slides monotonically red-ward (1.7 young to 3.7 mid-life red dominance), the tail cools to embers, dissipation reaches zero before the particle expires, and the Classic render stays byte-stable. The flash itself is unchanged — white-hot, brief and small — so the physical total light still grows slightly as the fireball expands past it. Remaining limits: systems with authored fading envelopes (ExplosionLarge01's black-white-black color keys) darken on their own rhythm beneath this curve, the tearing uses the fireball's existing roll noise rather than new breakup detail, and the transition from dying embers into the authored smoke handoff is composition territory owned by the smoke rows.
### Ground response

- [x] **Sand** — Displaced sand, irregular depressions, settling grains. `sand_scorch_displaces_grains_into_an_irregular_depression_and_classic_is_unchanged` renders a large Enhanced strike on a native GPU: the apron has higher-frequency granular contrast than undisturbed sand, the depression is deeper than soil and its dark mass is off-centre, while Classic pixels stay identical. `beach_grit_returns_to_terrain_and_loses_energy_without_shortening_its_lifetime` covers grains rebounding, rolling and coming to rest; `loose_sediment_follows_live_grains_and_respects_surface_and_preferences` covers sand's wider, longer-lived settling dust. `wet_or_scorched_ground_changes_the_shared_impact_class` covers wet grains clumping like soil. Depressions remain presentation shading and scorch detail, not collision or navigation deformation; the finest clumps dissolve with distance to avoid aliasing.
- [x] **Grass** — Torn vegetation, exposed soil, displaced clumps. `grass_scorch_tears_vegetation_into_soil_clumps_and_classic_is_unchanged` renders a large Enhanced turf strike and a soil control on a native GPU: the wound becomes a measured mixture of surviving vegetation, exposed mineral soil and high-frequency torn transitions instead of uniformly darkened grass, while remaining distinct from the soil control and keeping Classic pixels identical. `loose_sediment_follows_live_grains_and_respects_surface_and_preferences` covers smaller airborne turf dust with larger coarse root-bound clumps. `wet_or_scorched_ground_changes_the_shared_impact_class` preserves the shared wet and heavily disturbed reclassification to soil. The torn depression and sod fragments remain presentation detail, not collision or navigation deformation; the smallest fragments dissolve with distance to avoid aliasing.
- [x] **Snow** — Light powder, compressed edges, exposed earth. `snow_scorch_compresses_powder_into_exposed_earth_and_classic_is_unchanged` renders a large Enhanced snow strike and a soil control on a native GPU: the wound exposes earth without becoming the soil control, the surrounding apron separates blue-gray compressed crust from light powder, undisturbed snow remains powder, and Classic pixels stay identical. `loose_sediment_follows_live_grains_and_respects_surface_and_preferences` covers cooler blue snow dust with smaller coarse clumps than sand. `fire_and_blasts_melt_snow_but_dry_soil` and `wet_or_scorched_ground_changes_the_shared_impact_class` preserve meltwater formation and later wet-ground reclassification. The compressed crater and scattered snow clumps remain presentation detail, not collision or navigation deformation; the finest powder dissolves with distance to avoid aliasing.
- [x] **Concrete** — Fractures, angular fragments, mineral dust. `runtime_roads_supply_spatial_concrete_impact_surface` checks paved overlay coverage through the presentation surface rasterization shared by scorch baking, impact particles and track fading. `concrete_scorch_fractures_are_actual_pixels_and_classic_is_unchanged` renders that response on a native GPU: Enhanced concrete gains high-frequency fracture contrast over rock, while Classic pixels stay identical. `concrete_is_a_distinct_impact_surface_in_the_persistent_mark` checks material packing, and the particle checks cover pale mineral dust, flattened angular grains and no ambient rotor pickup. The cracks are close-range procedural presentation, not collision damage or terrain deformation. Road corners, shoulders and curves remain approximate tile-centre coverage.
- [x] **Metal** — Brief highlights, fragments, heat discoloration. `tank_struck_sparks_keep_their_brief_directional_highlight_and_classic_is_unchanged` covers the authored five-tick EXSpark02 impact highlight, its travel direction and Classic reset. `tank_struck_metal_debris_becomes_heated_steel_fragments_and_classic_is_unchanged` checks bounded rigid shards, horizontal ricochet heat, cool blue-tempered metal, gentle-mode attenuation and Classic invariance; `incandescent_metal_counts_horizontal_ricochets` covers the metal-specific heat path. `metal_fragments_rebound_farther_than_masonry_debris` and `short_lived_grit_lands_before_the_authored_alpha_runs_out` cover shared-material contact, higher metal rebound and rigid fragment size. The native-GPU `field_shader_fades_at_edges_and_moves_inside_a_stationary_footprint` renders hot and cooled `TankStruckDebris` plus alpha-test `JetDebris`: hot fragments are brighter, cooled fragments keep a blue cast, Enhanced output is deterministic and the shards differ from the unchanged Classic dirt sprite. Metal classification is bounded to authored vehicle and hard-metal debris systems because retail particle INI has no material field. Discoloration is transient fragment emission rather than permanent object scorching, and the shards remain presentation particles rather than collision debris.
- [x] **Water** — Displacement, mist, foam, expanding disturbance. `water_impact_separates_foam_droplets_from_lingering_mist` covers coarse EXWater04 droplets, the lower longer-lived EXWater05 mist sheet and retirement of expired detail. `water_impact_expands_a_ripple_from_the_waterline` covers deterministic additive EXShockWav lanes that lift onto exposed water, expand and fade with the emission clock, scale with authored shell size and vanish after the pressure wave. The native-GPU `water_impact_ripple_expands_on_native_gpu` renders both droplet and mist populations with the retail textures and verifies that the lit ring footprint grows deterministically, while `water_impact_detail_is_bounded_by_sprite_preferences` keeps the response bounded in gentle mode and removes it entirely in Classic. `water_quenches_grains_and_drives_spray_from_the_waterline` preserves submerged-grain quenching and waterline spray. `a_blast_in_the_shallows_soaks_the_bank_instead_of_charring_it` records blast disturbance in exposed water, and the native-GPU `ground_memory_churns_both_water_paths_and_leaves_classic_unchanged` renders that memory as local churn and foam in both polygon and river water while Classic pixels stay identical. Displacement and churn remain presentation-layer water response rather than geometric or simulation water deformation; persistent detail is quantized to the shared environment cells and fades with ordinary disturbance decay.

### Building destruction

- [x] Staged structural collapse. `retail_collapse_content_emits_authored_debris_end_to_end` admits the licensed retail Object namespace and ObjectCreationList.ini with no synthetic rows: a retail `CivilianHighrise01` collapse parses the authored 500/1000 ms collapse delay, 250/800 ms burst spacing, `BigBurstFrequency = 4`, damping and shudder, completes against its authored `GeometryHeight = 81`, fires `OCL_StructureCollapseInitial` into the seven `CVGeneric_X01..X07` chunks at their authored world-space offsets with producer/team inheritance, stages repeated timed DELAY emission while sinking, and finishes through the FINAL chain. `collapse_phase_ocls_emit_staged_building_debris` covers deterministic INITIAL/BURST/DELAY/FINAL ordering without double-fire through the coupled tick/poll owner, world-aligned positional offsets and orientation inheritance; `save_restore_mid_collapse_continues_phase_ocl_debris` proves mid-collapse save/load continuity of the phase machine, its clocks and its pending synchronized creation; `structure_collapse_uses_retail_gravity_timing` pins the GameData `-64/900` logic-frame acceleration, `structure_collapse_height_comes_from_template_geometry` pins the immutable template geometry completion height, and `phase_effect_lists_retain_every_candidate_and_draw_one_game_logic_index` plus `structure_collapse_begin_draws_delay_then_fx_then_ocl` pin the C++ `doPhaseStuff` GameLogic-stream order (collapse delay, then FX candidate, then OCL candidate). `enhanced_collapse_leaves_a_cloud_that_settles_and_classic_leaves_none` keeps the settling collapse dust Enhanced-only with Classic invariant. Remaining limits, owned by the rows below: debris are authored OCL chunks rather than bone-derived fragments, dust does not yet escape through openings, and smoke does not yet respond to surviving geometry.
- [x] Debris originating from the building. `retail_structure_death_flings_authored_debris_across_the_building_volume` admits the licensed retail Object namespace and ObjectCreationList.ini with no synthetic rows: killing an `AmericaBarracks` executes its authored `CreateObjectDie` storm through `OCL_LargeStructureDebris` — exactly 39 fragments from the authored nugget counts (eight footprint-corner nuggets at Count=3, one mid-tier at 10, one top tier at 5), every fragment drawing a model from the authored `ABPwrPlant_d` small-chunk and large-panel families, every fragment inheriting the dying barracks as producer. Fragments erupt across the footprint corners and at graduated heights inside the building volume rather than from a single point, fly ballistically, bounce, rest-kill on the ground and complete the retail `GenericDebris` sink-decay lifecycle (SinkDelay 1000 ms, SinkRate 1, DestructionDelay 2000) until none remain. Civilian collapse debris is covered by the staged-collapse row: the same production pipeline emits `OCL_StructureCollapse*` chains phased through the sink. Retail itself authors faction-appropriate fragments (GLA power plants shed `UBPwrPlant_D2` parts) and survivor nuggets (`OCL_AmericanRangerDebris02` ejects live Rangers), both executed by the same path. Remaining limits, owned by refinement beyond retail parity: fragments are shared authored concrete-piece models rather than geometry derived from the source building mesh, emission points are authored offsets rather than bone positions, and fragments are transient by retail design — persistence belongs to the rubble row below.
- [x] Dust escaping through openings. `retail_collapse_vents_dust_through_openings_as_storeys_crush` admits the licensed retail Object namespace with no synthetic rows: a collapsing `CivilianHighrise01` drives the presentation dust tracker through real presentation frames, the sink-depth latch rises monotonically against the authored 81-unit geometry height — even across the completion translation reset — and the evaluated jets vent at the perimeter well up the surviving structure until the depth crushes every opening. `dust_vents_through_openings_across_the_remaining_storeys`, `crushed_storeys_stop_venting_from_low_floors_up` and `venting_strengthens_with_the_sink_not_the_clock` pin the mechanism: interior air escapes horizontally through storey bands that ride the sinking floors down, venting strengthens with fall depth rather than wall-clock age, bands crush out low-to-high exactly as the sink reaches them, and a mid-collapse save/load resumes the same progression because the progression is depth-driven. The native-GPU `collapse_dust_vents_above_the_settling_skirt_on_native_gpu` renders the retail smoke texture through an elevation camera: mid-sink dust reaches measurably higher rows than the settling skirt alone, adds its own lit mass, renders deterministically, and a fully crushed structure keeps only the skirt. `collapse_dust_is_bounded_by_sprite_preferences` closes a pre-existing leak where the collapse cloud batch — added after the preference pass — rendered even in original and gentle presentation; both now grow no cloud. Classic simulation and presentation remain structurally invariant: the tracker records nothing outside Enhanced and the evaluation is a stateless function of cloud age and sink depth with no emitters, RNG or saved state. Remaining limits: openings are procedural storey bands around the bounding-circle perimeter rather than authored window positions (retail models carry no opening metadata), and the jets share the authored `EXSmokePuff` dust language rather than a dedicated directional venting sprite.
- [x] Persistent irregular rubble. The rule is the vision's own mass line, verified against the retail authored content: fine material is authored at mass 1.2-10 (collapse chunks, small debris) and heavy structural wreckage at 15-60 (building panels at 30-40, vehicle hulls at 20-60), so `HEAVY_WRECKAGE_MASS` separates exactly the authored families. Enhanced creation of any `CreateDebris` fragment at or above the threshold clears its retail rest-kill, so heavy fragments keep their ballistic flight and bouncing but come to rest and remain as wreckage; Classic keeps the exact retail cleanup for everything. `enhanced_heavy_fragments_remain_as_irregular_persistent_wreckage` admits the licensed retail Object namespace and ObjectCreationList.ini with no synthetic rows: the `AmericaBarracks` death storm keeps all 39 mass-40 `ABPwrPlant_d` fragments resting at grade — irregularly scattered across distinct sites because each followed its real simulated trajectory, never a uniform arrangement — the field stays stable through twenty further seconds of play, a save/load round-trip preserves every fragment exactly, and the same storm in Classic still sinks away to nothing. `enhanced_fine_collapse_material_still_disperses` proves the complementary half in the same Enhanced mode: mass-1.2 retail collapse chunks disperse completely, so persistence never swallows the collapse look. Because the rule keys on mass rather than source, heavy vehicle hulls persist by the same physics — heavy fragments remain, fine material disperses, everywhere. Remaining limits: the civilian POST_COLLAPSE mesh is still the single authored flattened model shared by every building of a type (collapse chunks are authored light, so civilian sites keep no scattered pieces), wreckage accumulates for the rest of the match as inert sleeping objects, and resting fragments remain non-blocking exactly as retail authored them.
- [x] Smoke responding to surviving geometry. Enhanced replaces the collapsed structure's air obstacle with the geometry that actually survives, continuously: while the sink proceeds the obstacle is whichever is larger — the not-yet-crushed tower descending with `current_height` or the mound already forming beneath it — and after completion it is the mound alone, a bounded fraction of the authored height over the same footprint. `surviving_rubble_still_shapes_low_smoke_drift` drives a collapse frame by frame: ground-hugging drift never passes through the footprint at any point (standing tower, then descending remainder, then mound), the storey-height path opens partway through the sink exactly as the floors that blocked it crush — strictly before completion — and risen smoke clears the mound afterward, while Classic keeps the full authored phantom hull at every height as the invariant baseline. `retail_collapsed_highrise_shapes_drift_by_surviving_geometry` proves the same shaping against the licensed retail `CivilianHighrise01`: the authored 81-unit tower pancakes to a mound near 12 units that still turns storey-height drift aside in the middle of the footprint while smoke at 20 units clears well below the vanished roofline. Because the obstacle is derived per query from the serialized collapse record, model-condition bits and template geometry, save/load needs no additional state and the same shape feeds both consumers of `air_hull` unchanged — wind-driven smoke drift in presentation and ember-transfer airflow in simulation, so fire spread in Enhanced composes with the surviving geometry exactly as the drift does. Remaining limits: the mound height is a bounded fraction of authored height rather than the authored rubble mesh's measured bounds, openings and interior airflow through the surviving shell are unresolved, and the one-frame hull reshape at collapse begin trades the bounding-sphere diagonal for the authored height.
- [x] Gradual transitions into damaged and destroyed states. `retail_structure_damage_states_transition_models_gradually` admits the licensed retail Object namespace with no synthetic rows: incremental damage moves `CivilianHighrise01` through its authored condition chain (`CBHigh01` pristine, `CBHigh01_D` at the DAMAGED threshold, `CBHigh01_E` at REALLYDAMAGED) and repair returns it to the less-damaged mesh, proving the transition is gradual in both directions rather than a worst-state latch. The destroyed-state completion follows C++ `StructureCollapseUpdate.cpp:229-247`: completion clears RUBBLE and raises POST_COLLAPSE on the object bank, the owning world retires BoneFX particle production and rewrites orientation for the transform notification, and the presentation projection overrides the hit-point-derived RUBBLE bit with the completion bit. `retail_collapse_content_emits_authored_debris_end_to_end` proves the retail highrise selects its authored flattened `CBHigh01_R` rubble mesh exactly at completion and never before, and `save_restore_mid_collapse_continues_phase_ocl_debris` round-trips the event-driven bank through a post-completion save/load. Remaining limits: the POST_COLLAPSE mesh is a single authored rubble model shared across the footprint rather than irregular persistent rubble, and structure-topple completion shares the same transition with no additional staggered timing.

### Nuclear visual effect

- [ ] Review scale, cloud formation, atmospheric illumination, rolling turbulence and lingering dust.

Keep the rasterized rendering path.

**Milestone:** Every effect feels connected to its surroundings, and large battles remain readable.

## Phase 5 — Make the terrain beautiful

Terrain is visible constantly and deserves more attention than water.

- [ ] Finish stochastic texture sampling.
- [ ] Improve cliff projection.
- [ ] Remove obvious repeating features.
- [ ] Improve rock geometry and material integration.
- [ ] Add contact darkening around embedded objects.
- [ ] Improve road shoulders and railway ballast.
- [x] Make tracks respond to material and moisture. In `authored_tank_tracks_draw_in_used_order_and_fade_on_the_receiving_clock`, compare the same fading tread on asphalt, turf, sand and snow. WGPU readback changes on damp sand. Asphalt keeps its hard-surface fade over damp ground, and Classic keeps alpha 127 at half life. The original texture, strip breaks, index buffer and expiry remain unchanged.
- [ ] Blend foundations into surrounding terrain.
- [ ] Improve persistent disturbed ground.
- [ ] Investigate bounded terrain deformation with matching collision and navigation support.

- [x] Check the beach at multiple zoom levels for repeating brown marks. The marks were authored by the Enhanced overlay itself, not the source art. `beach_mixing_breaks_close_tiling_without_stamping_distant_blotches` renders the real retail TLSand01a tile as a flat beach at 60/160/640-unit spans on a native GPU and pins the repair: the zoomed-out second sample previously resolved about 3.5 mips sharper than the base tiling at every zoom, so its clump contrast ghosted through as muddy brown patches wherever the base sample blurred; the derivatives now scale by the tiling ratio so both samples share one mip regime, and the mix dissolves with footprint once the base mip average flattens on its own. The pocketed-soil dampening also no longer stains open mineral ground, since drained sand and bare dirt cannot hold random moisture patches the way vegetated soil does. Measured 32px block deviation fell from 2.9/4.6 to 1.4/1.7 at the far and gameplay spans while close-range grain stayed above 5.6 and Classic kept its flat zero. Remaining limit, owned by the stochastic-sampling row: at gameplay zoom the mix still trades a softened version of the tile grid for fine mottling rather than removing repetition outright, and the harness covers one flat uniform texture without slope, lighting or blend classes.

**Milestone:** Terrain looks convincing in a paused screenshot at any supported zoom.

## Phase 6 — Modernize materials, lighting and atmosphere

Preserve the existing models while improving how they receive light.

- [ ] Painted metal with controlled highlights.
- [ ] Matte rubber and accumulated dirt.
- [ ] Glass with subtle directional reflections.
- [ ] Weathered concrete.
- [ ] Better fabric and foliage shading.
- [ ] Softer contact shadows.
- [ ] Ambient occlusion around foundations and vehicles.
- [ ] Moving cloud shadows.
- [ ] Atmospheric perspective.
- [ ] Improved nighttime illumination.
- [ ] Fire reflected in nearby surfaces.
- [ ] Controlled exposure and bloom.

- [ ] Confirm units and orders stay readable under overlapping effects.

## Phase 7 — Water and coastal integration

- [ ] Reduce remaining repetition.
- [ ] Improve reflections around nearby objects.
- [ ] Make waves respond to underwater geometry.
- [ ] Improve shallow-water transitions.
- [ ] Better foam around individual rocks.
- [ ] Wet sand that gradually dries.
- [ ] More convincing displacement and wakes.
- [x] In `retail_shell_rotors_lift_spray_from_water_above_the_bed`, isolate aircraft over ShellMapMD, supply a sand bed and require a visible rotor above water to wet and disturb the ground field. Re-observing the same tick must leave wetness unchanged.
- [x] Verify that shelter excludes both spray and pressure, and that exposed spray reaches beyond the pressure disc. See `sheltered_cells_receive_neither_spray_nor_pressure`.
- [x] In `rotor_disc_straddling_water_and_sand_keeps_the_same_budget`, one mixed shoreline produces both mist and dust within 18 vertices, with matching reflected particles. Check water above the bed and a dry bridge using `rotor_pickup_uses_exposed_water_and_stops_at_a_dry_deck`.
- [ ] Review visible rotor spray and the animated water surface together near a bank.

## Phase 8 — Architecture and simplification

Review ownership during every phase.

```text
World
├── Motion
├── Contacts
├── Materials
├── Environment
├── Destruction
├── Persistent state
└── Presentation
    ├── Animation
    ├── Particles
    ├── Lighting
    └── Audio
```

- [ ] Remove redundant implementations.
- [ ] Consolidate physical eligibility rules.
- [ ] Replace scattered object-name checks with meaningful properties where possible.
- [ ] Keep mutable state owned by each game instance.
- [ ] Avoid unnecessary allocations and global searches.
- [ ] Split oversized modules along responsibility boundaries.
- [ ] Keep renderer-specific behavior out of gameplay decisions.
- [ ] Preserve Classic rendering and deterministic simulation.
- [ ] Maintain compatibility with the lightweight edition.

## Phase 9 — Prove everything works together

Review each case against every criterion below.

- [x] Save before four helicopters meet at equal altitude. Compare each tick after restore within 0.01 world units, enforce minimum center separation of 13.98, and require all four arrivals. See `live_host_chinooks_cross_after_restore`.
- [x] Save six converging transports at tick 60 from equal starts and at tick 110 from starts at 82, 100 and 118 units. Compare positions every tick through tick 300 within 0.01 units. See `world_stress_synthetic_ring_continues_after_a_mid_crowd_save`. Before the fix the first pair chose opposite responses at tick 103. Enhanced movement gives free-flying aircraft a stable order in both steering and physics. The save format and registration order stay unchanged.
- [x] Cross three light shuttles and three larger transports from equal and staggered heights. In both synthetic Enhanced runs, all six came within eight horizontal units of their goals. Check all 15 oriented hull pairs each tick for 600 ticks with a 0.02-unit penetration tolerance. Restore at tick 100 and require positions within 0.01 units of uninterrupted flight. See `world_stress_synthetic_mixed_air_traffic`. Both types use hover locomotion. Fixed-wing crossings need separate evidence.
- [x] Three incoming transports above a fourth at ground level choose separate landing sites. All three reach within three units of the ground. Check all four for less than 0.02 units of penetration over 480 ticks, including departure, and compare positions after a tick 30 reload within 0.01 units. See `world_stress_synthetic_crowded_landing`.
- [x] Block every nearby landing cell for 60 ticks. The transport holds within two units of its original altitude, accepts a site within 15 ticks of reopening and reaches ground level. Compare poses for 300 ticks after saving the hold. The fixture reapplies synthetic obstacles to the restored world. See `world_stress_synthetic_full_pad_holds_and_resumes`.
- [x] Check the selected landing height and clearance with aircraft above and below a bridge. Move another aircraft onto the reserved point, then remove the deck. The approaching transport chooses a clear point on the deck and subsequently targets ground. See `world_stress_synthetic_deck_landing_respects_height`. This checks destination changes, not motion through the entire descent.
- [ ] Review crowded approaches visually on a retail map, including fully occupied sites and bridge decks.
- [x] Drive the Lone Eagle dozer past the church from (594, 1601.5) toward (1000, 1000). The retail test `lone_eagle_church_route` checks every step for blocked cells and requires arrival within 12 units in 1,200 ticks. Before the fix it stalled at (899.99, 1162.63). Enhanced steering now checks the actual off-center shortcut against the same grid traversal used by movement. A glancing hit preserves velocity along the wall until a second face intervenes. Classic retains its original line test and response.
- [x] Send two tracked vehicles to swap ends of a 40-unit-wide street in Enhanced mode. In `world_stress_synthetic_opposing_street_traffic`, check oriented bodies against each other and both walls for 600 ticks. Require both to arrive within 12 units and a save at tick 122 to replay within 0.01 units at every step. The test caught a difference between impassable terrain and restored obstacle cells.
- [x] Constrict the street to 20 units for a 20-unit stretch. In `world_stress_synthetic_opposing_street_gate` and `world_stress_synthetic_opposing_street_wheels`, reverse the starting sides and verify that one driver waits outside while the other passes. Check wall clearance, body separation, both arrivals and replay after loading at tick 122 or 148 through tick 600. These are synthetic one-pair runs with room to pull over.
- [x] Keep the original `Locomotor.cpp` default for absent `MinTurnSpeed` in Classic. Verify Enhanced uses a quarter of the vehicle's maximum speed for that default and respects an authored 12-unit value. In the 30-unit/s test, the legacy 99999 default reduced full-speed turn authority to 0.03%.
- [x] Preserve downward and tangential velocity when a falling body brushes scenery repeatedly in Enhanced mode. `falling_body_keeps_vertical_and_tangential_speed_along_scenery` checks two consecutive contacts. `retail_shell_flung_infantry_keep_shadow_until_sinking` previously caught an actor still 5.7 units above ground after 120 ticks. The corrected 900-tick run counted 11 landings and no persistent shared infantry footprint. Classic retains the C++ stiffness rebound.
- [x] Keep parking corrections within the existing turn limits of `retail_shell_beach_motion`. Both tracked actors stayed still in yaw during ticks 1470–1739. The close-range steering adjustment applies only to the Enhanced menu demo.
- [x] Keep placement and building flags independent. `immobile_scenery_is_not_a_selectable_building` checks that a fixed prop retains IMMOBILE without gaining STRUCTURE, SELECTABLE or ATTACKABLE. This follows KindOf.h and the structure-only path footprint in AIPathfind.cpp. The distinction applies to both modes.
- [x] Check grounded small and medium rock clusters in ShellMapMD with `retail_shell_uses_size_for_decorative_stone_contacts`. Enhanced contacts treat a unit sphere on these props as a marker. The vehicle test `loose_stones_follow_the_contact_face_in_either_order` checks parallel, retreating and closing motion against a box in both pair orders. The marker still approximates the cluster, and this does not resolve pre-existing intersections between two static props.
- [x] Queue three vehicles against one or two approaching the same narrow opening. In `world_stress_synthetic_opposing_street_queue`, reverse the approaches and repeat with tracks and wheels. Require both lines to keep their order, the yielding line to wait until the last opposing hull clears the opening, and all drivers to arrive. Compare every pair and both walls for 600 ticks, including a save and reload while queued. The original four-vehicle run measured 1.24 units of overlap between followers and 0.43 units of replay drift.
- [x] In `world_stress_synthetic_opposing_street_no_shoulder`, send tracked and wheeled drivers through an 80-unit single-lane passage in both directions. Also block both shoulders along the entire street, require both drivers to be stationary for ticks 180–239 with a positive gap, then clear the shoulders at tick 240. Both must resume with their original orders and reach their destinations. Compare hull centers each tick after loading at 122 or 148 through tick 599 with less than 0.01 units of drift.
- [x] In `world_stress_synthetic_opposing_street_parked`, approach a parked vehicle with a half-unit gap in a one-unit step. Check that Enhanced stops at its hull and Classic retains its original movement. Reject a proposed lane inside a wall while allowing an actual chassis to leave a spawn overlap.
- [ ] Check turns, dead ends and streets too narrow for two vehicles to pass on retail maps.
- [ ] Infantry moving around damaged buildings.
- [ ] Motorcycles crossing hills.
- [ ] Large battles on snowy and sandy maps.
- [ ] Smoke interacting with helicopters and buildings.
- [ ] Debris falling onto bridges and slopes.
- [ ] Multiple simultaneous building collapses.
- [ ] Long-running skirmishes.
- [ ] Saving and loading during each interaction.

### Acceptance criteria for every scenario

- [ ] Physical correctness.
- [ ] Visual consistency.
- [ ] Animation continuity.
- [ ] Frame pacing.
- [ ] Memory growth.
- [ ] Determinism.
- [ ] Save/load continuity.
