//! Actual ScriptEngine effects and terrain phases on the driving Main owner.
use super::*;
use crate::game_logic::pathfinding::GridPos;
use generals_sim::pathfinding::PathfindCellType;
use game_engine::common::ascii_string::AsciiString;
use glam::IVec3 as ICoord3D;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};
use gamelogic::scripting::engine::ScriptEngine;
use generals_sim::scripting::world::ScriptWaterRequest;
use gamelogic::terrain::TerrainDynamicWaterSnapshotEntry;

fn owner_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(200.0, 200.0, 10.0);
    world.battle.terrain = Some(crate::game_logic::terrain::TerrainData::flat(
        glam::Vec3::ZERO,
        glam::Vec3::new(200.0, 0.0, 200.0),
    ));
    let mut map = game_engine::map_data::MapData::new();
    map.width = 20;
    map.height = 20;
    map.heightmap = vec![0; 400];
    let mut water = game_engine::polygon_trigger::PolygonTrigger::new(7, "Lake".into(), Vec::new());
    water.set_water_area(true);
    for (x, y) in [(0, 0), (80, 0), (80, 80), (0, 80)] {
        water.add_point(ICoord3D::new(x, y, 0));
    }
    map.polygon_triggers.push(water);
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);
    world.add_player(Player::new(1, Team::USA, "WaterOwner", false));
    let mut template = ThingTemplate::new("WaterBody");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("WaterBody", 1, glam::Vec3::new(20.0, 0.0, 20.0))
        .unwrap();
    (world, id)
}

fn action(height: f32) -> ScriptAction {
    let mut action = ScriptAction::new(ScriptActionType::WaterChangeHeight);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::TriggerArea,
            "Lake".into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_real(ParameterType::Real, height))
        .unwrap();
    action
}

struct ObserveActions<'a> {
    actual: HostScriptExecutionDriver<'a>,
    id: ObjectId,
    observations: Vec<(PathfindCellType, f32)>,
}
impl ScriptExecutionDriver for ObserveActions<'_> {
    fn water(&mut self, request: ScriptWaterRequest<'_>) -> Option<generals_sim::GameLogicResult<()>> {
        self.actual.water(request)
    }
    fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
        self.actual.after_action()?;
        let world = &self.actual.world;
        self.observations.push((
            world.pathfinding_system.grid.cell_type(GridPos::new(2, 2)),
            world.host_object(self.id).unwrap().active_body_ledger.health.current,
        ));
        Ok(())
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn script_water_classifies_and_damages_before_next_action_with_foreign_ai_held() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "script_water_classifies_and_damages_before_next_action_with_foreign_ai_held",
        || {
            let (mut first, id) = owner_world();
            let (second, other_id) = owner_world();
            assert_eq!(id, other_id);
            let foreign_object = std::sync::Arc::new(std::sync::RwLock::new(
                gamelogic::object::Object::new_for_xfer_load(id.0, 150.0),
            ));
            gamelogic::object::registry::OBJECT_REGISTRY.register_object(id.0, &foreign_object);
            let foreign_body = foreign_object.read().unwrap().get_body_module().unwrap();
            let foreign_health = foreign_body.lock().unwrap().get_health();
            let engine = ScriptEngine::new_in_published_world().unwrap();
            let foreign = gamelogic::ai::the_ai();
            let _foreign_held = foreign.write().unwrap();
            let mut actions = action(5.0);
            actions.next_action = Some(Box::new(action(0.0)));
            let mut observer = ObserveActions {
                actual: HostScriptExecutionDriver::new(&mut first),
                id,
                observations: Vec::new(),
            };
            engine.friend_execute_action_with_driver(
                &actions,
                None,
                generals_sim::scripting::context::ScriptContext::at_frame(0),
                &mut observer,
            );
            assert_eq!(observer.observations.len(), 2);
            assert_eq!(
                observer.observations[0].0,
                PathfindCellType::Water,
                "classification completes during the raising action"
            );
            assert!(
                observer.observations[0].1 <= 0.0,
                "DAMAGE_WATER completes before the next action"
            );
            assert_eq!(
                observer.observations[1].0,
                PathfindCellType::Clear,
                "lowering is also immediately visible"
            );
            assert_eq!(
                foreign_body.lock().unwrap().get_health(),
                foreign_health,
                "same-ID Core body is never the water receiver"
            );
            assert_eq!(second.host_object(id).unwrap().active_body_ledger.health.current, 100.0);
            assert!(
                !second
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_underwater(20.0, 20.0, None, None)
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn dynamic_water_uses_owned_frame_fractional_duration_and_terminal_damage() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "dynamic_water_uses_owned_frame_fractional_duration_and_terminal_damage",
        || {
            let (mut world, id) = owner_world();
            world
                .apply_owned_script_water(ScriptWaterRequest::OverTime {
                    name: "Lake",
                    height: 2.0,
                    seconds: 0.05,
                    damage: 10.0,
                })
                .unwrap();
            assert_eq!(
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .dynamic_water_count(),
                1
            );
            world.timing.frame = 1;
            world.update_owned_water().unwrap();
            assert_eq!(
                world.host_object(id).unwrap().active_body_ledger.health.current,
                100.0,
                "frame1 intermediate transition does not damage"
            );
            let handle = world.services.world_services.terrain().clone();
            {
                let terrain = handle.read().unwrap();
                assert_eq!(
                    terrain
                        .get_water_handle_by_name(&"Lake".into())
                        .unwrap()
                        .get_current_height(),
                    1.0,
                    "actual polygon Z truncates the 1.333 float accumulator"
                );
                assert_eq!(
                    terrain.dynamic_water_count(),
                    1,
                    "0.05 seconds is 1.5 frames, not truncated to one"
                );
            }
            world.timing.frame = 2;
            world.update_owned_water().unwrap();
            assert_eq!(
                world.host_object(id).unwrap().active_body_ledger.health.current,
                90.0,
                "terminal transition damages even outside the thirty-frame cadence"
            );
            assert_eq!(handle.read().unwrap().dynamic_water_count(), 0);
            // A zero-duration request schedules infinity and completes at the next
            // owned terrain phase, not in the script action.
            world
                .apply_owned_script_water(ScriptWaterRequest::OverTime {
                    name: "Lake",
                    height: 4.0,
                    seconds: 0.0,
                    damage: 5.0,
                })
                .unwrap();
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
            assert_eq!(handle.read().unwrap().dynamic_water_count(), 1);
            world.timing.frame = 3;
            world.update_owned_water().unwrap();
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 85.0);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn grid_water_constructor_reset_and_queries_are_instance_owned() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "grid_water_constructor_reset_and_queries_are_instance_owned",
        || {
            let (first, id) = owner_world();
            let handle = first.services.world_services.terrain().clone();
            {
                let mut terrain = handle.write().unwrap();
                let grid = terrain.regions_mut().water_grid_state_mut();
                grid.enabled = true;
                grid.resolution = (8.0, 8.0, 10.0);
                grid.set_height(12.0);
            }
            let (second, other_id) = owner_world();
            assert_eq!(id, other_id);
            assert!(handle.read().unwrap().is_underwater(20.0, 20.0, None, None));
            assert!(
                !second
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_underwater(20.0, 20.0, None, None)
            );
            second.services.world_services.terrain().write().unwrap().reset();
            assert_eq!(
                handle
                    .read()
                    .unwrap()
                    .regions().water_grid_state()
                    .height_at(20.0, 20.0),
                Some(12.0)
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn water_admission_failure_preserves_existing_transition_and_continuation() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "water_admission_failure_preserves_existing_transition_and_continuation",
        || {
            let (mut world, id) = owner_world();
            world
                .apply_owned_script_water(ScriptWaterRequest::OverTime {
                    name: "Lake",
                    height: 6.0,
                    seconds: 0.1,
                    damage: 10.0,
                })
                .unwrap();
            world.timing.frame = 1;
            world.update_owned_water().unwrap();
            let handle = world.services.world_services.terrain().clone();
            let saved = handle.read().unwrap().snapshot_dynamic_water_entries();
            let mut malformed = saved.clone();
            malformed[0].current_height = 100.0;
            malformed.push(TerrainDynamicWaterSnapshotEntry {
                trigger_id: 999,
                water_name: AsciiString::new(),
                change_per_frame: 1.0,
                target_height: 7.0,
                damage_amount: 10.0,
                current_height: 2.0,
            });
            assert!(
                handle
                    .write()
                    .unwrap()
                    .restore_dynamic_water_entries(malformed)
                    .is_err()
            );
            let retained = handle.read().unwrap().snapshot_dynamic_water_entries();
            assert_eq!(retained.len(), saved.len());
            assert_eq!(retained[0].current_height, saved[0].current_height);
            let (mut restored, restored_id) = owner_world();
            {
                let mut terrain = restored.services.world_services.terrain().write().unwrap();
                terrain
                    .mutate_named_water_height(&"Lake".into(), saved[0].current_height, 0.0, false)
                    .unwrap();
                terrain.restore_dynamic_water_entries(saved).unwrap();
            }
            for frame in [2, 3] {
                world.timing.frame = frame;
                restored.timing.frame = frame;
                world.update_owned_water().unwrap();
                restored.update_owned_water().unwrap();
                assert_eq!(
                    world.host_object(id).unwrap().active_body_ledger.health.current,
                    restored.host_object(restored_id).unwrap().active_body_ledger.health.current
                );
            }
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn water_mesh_archive_admits_only_the_validated_owner_and_preserves_cpp_fields() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "water_mesh_archive_admits_only_the_validated_owner_and_preserves_cpp_fields",
        || {
            let (first, _) = owner_world();
            let (mut second, _) = owner_world();
            let first_handle = first.services.world_services.terrain().clone();
            let second_handle = second.services.world_services.terrain().clone();
            {
                let mut terrain = first_handle.write().unwrap();
                let grid = terrain.regions_mut().water_grid_state_mut();
                grid.enabled = true;
                grid.resolution = (2.0, 2.0, 10.0);
                grid.height_deltas_mut().insert((1, 1), 3.5);
                grid.mesh_motion.insert(
                    (1, 1),
                    generals_sim::terrain::WaterGridMeshMotion {
                        velocity: 2.25,
                        status: 7,
                        preferred_height: 9,
                    },
                );
            }
            {
                let mut receiving = second_handle.write().unwrap();
                let grid = receiving.regions_mut().water_grid_state_mut();
                // The original wire enabled flag is validated against the
                // receiving map, never used to reconfigure a disabled owner.
                grid.enabled = true;
                grid.resolution = (2.0, 2.0, 10.0);
            }
            let archive = crate::save_load::snapshot::capture_receiving_terrain_visual_archive(
                &first,
                None,
                None,
                Vec::new(),
            )
            .unwrap();
            let before = second_handle.read().unwrap().regions().water_grid_state().clone();
            let mut invalid = archive.clone();
            invalid.water_cells.push(invalid.water_cells[0]);
            assert!(
                crate::save_load::snapshot::prepare_receiving_terrain_visual(&second, Some(&invalid))
                    .is_err()
            );
            assert_eq!(second_handle.read().unwrap().regions().water_grid_state(), &before);
            let prepared = crate::save_load::snapshot::prepare_receiving_terrain_visual(
                &second,
                Some(&archive),
            )
            .unwrap()
            .unwrap();
            crate::save_load::snapshot::admit_receiving_terrain_visual(&mut second, &prepared)
                .unwrap();
            let second = second_handle.read().unwrap();
            assert_eq!(second.regions().water_grid_state().height_deltas[&(1, 1)], 3.5);
            let motion = second.regions().water_grid_state().mesh_motion[&(1, 1)];
            assert_eq!(
                (motion.velocity, motion.status, motion.preferred_height),
                (2.25, 7, 9)
            );
            assert_eq!(
                first_handle
                    .read()
                    .unwrap()
                    .regions().water_grid_state()
                    .height_deltas[&(1, 1)],
                3.5
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn script_water_damage_uses_original_diagonal_range_and_no_projectile_skip() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "script_water_damage_uses_original_diagonal_range_and_no_projectile_skip",
        || {
            let (mut world, inside) = owner_world();
            let mut other =
                game_engine::polygon_trigger::PolygonTrigger::new(8, "OtherLake".into(), Vec::new());
            other.set_water_area(true);
            for (x, y) in [(80, 80), (200, 80), (200, 200), (80, 200)] {
                other.add_point(ICoord3D::new(x, y, 10));
            }
            world
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .add_trigger_area(other);
            let near = world
                .create_object_for_player("WaterBody", 1, glam::Vec3::new(90.0, 0.0, 90.0))
                .unwrap();
            let far = world
                .create_object_for_player("WaterBody", 1, glam::Vec3::new(190.0, 0.0, 190.0))
                .unwrap();
            let mut projectile = ThingTemplate::new("WaterProjectileBody");
            projectile.add_kind_of(KindOf::Projectile).set_health(100.0);
            world.definitions.templates.insert(projectile.name.clone(), projectile);
            let projectile = world
                .create_object_for_player(
                    "WaterProjectileBody",
                    1,
                    glam::Vec3::new(30.0, 0.0, 30.0),
                )
                .unwrap();
            let engine = ScriptEngine::new_in_published_world().unwrap();
            engine.friend_execute_action_with_driver(
                &action(5.0),
                None,
                generals_sim::scripting::context::ScriptContext::at_frame(0),
                &mut HostScriptExecutionDriver::new(&mut world),
            );
            assert!(world.host_object(inside).unwrap().active_body_ledger.health.current <= 0.0);
            assert!(
                world.host_object(near).unwrap().active_body_ledger.health.current <= 0.0,
                "CPP scans the full diagonal radius and checks any water, not just the edited polygon AABB"
            );
            assert_eq!(
                world.host_object(far).unwrap().active_body_ledger.health.current,
                100.0,
                "another lake outside the edited table's range is untouched"
            );
            assert!(
                world.host_object(projectile).unwrap().active_body_ledger.health.current <= 0.0,
                "CPP TerrainLogic never exempts a projectile with a damageable body"
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn polygon_water_height_survives_mid_transition_and_completed_world_saves() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "polygon_water_height_survives_mid_transition_and_completed_world_saves",
        || {
            use crate::save_load::{WorldSnapshot, snapshot::SnapshotBuilder};

            fn lake_height(world: &GameLogic) -> f32 {
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .regions()
                    .water_height_at_location(20.0, 20.0)
                    .unwrap()
            }

            let (mut source, _) = owner_world();
            let (peer, _) = owner_world();
            source
                .apply_owned_script_water(ScriptWaterRequest::OverTime {
                    name: "Lake",
                    height: 18.0,
                    seconds: 0.1,
                    damage: 0.0,
                })
                .unwrap();
            let builder = SnapshotBuilder::new();
            for (frame, expected, pending) in [(1, 6.0, 1), (3, 18.0, 0)] {
                for tick in source.timing.frame + 1..=frame {
                    source.timing.frame = tick;
                    source.update_owned_water().unwrap();
                }
                assert_eq!(lake_height(&source), expected);
                let obstacle = GridPos::new(10, 10);
                source.pathfinding_system.grid.set_blocked(obstacle, true);
                let snapshot = builder.create_world_snapshot(&source).unwrap();
                assert_eq!(snapshot.world_runtime.water_updates.len(), pending);
                let saved = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
                let (mut receiving, _) = owner_world();
                assert_eq!(lake_height(&receiving), 0.0);
                builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
                assert_eq!(lake_height(&receiving), expected);
                assert_eq!(
                    receiving.pathfinding_system.grid.cell_type(GridPos::new(2, 2)),
                    PathfindCellType::Water,
                );
                assert!(receiving.pathfinding_system.grid.is_static_blocked(obstacle));
                assert_eq!(lake_height(&peer), 0.0);
                receiving.timing.frame = frame + 1;
                receiving.update_owned_water().unwrap();
                assert_eq!(lake_height(&receiving), if pending == 0 { 18.0 } else { 12.0 });
            }
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_snapshot_restore_rejects_unresolved_water_trigger_without_touching_running_owner() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_snapshot_restore_rejects_unresolved_water_trigger_without_touching_running_owner",
        || {
            let (running, id) = owner_world();
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let mut saved = builder.create_world_snapshot(&running).unwrap();
            saved.world_runtime.water_updates.push(
                crate::save_load::snapshot::world_runtime_persist::WaterUpdatePersist {
                    trigger_id: 999,
                    water_name: "Lake".into(),
                    change_per_frame: 1.0,
                    target_height: 9.0,
                    damage_amount: 10.0,
                    current_height: 3.0,
                },
            );
            let (mut candidate, other_id) = owner_world();
            assert_eq!(id, other_id);
            assert!(
                builder
                    .restore_from_snapshot(&saved, &mut candidate)
                    .is_err(),
                "CPP TerrainLogic::xfer throws on an unresolved water handle"
            );
            assert_eq!(running.host_object(id).unwrap().active_body_ledger.health.current, 100.0);
            let terrain = running.services.world_services.terrain().read().unwrap();
            assert_eq!(terrain.dynamic_water_count(), 0);
            assert!(!terrain.is_underwater(20.0, 20.0, None, None));
        },
    );
}

#[test]
fn owned_terrain_queries_ignore_foreign_waypoints_heights_and_bridge_snapshots() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "owned_terrain_queries_ignore_foreign_waypoints_heights_and_bridge_snapshots",
        || {
            let (mut first, _) = owner_world();
            let (mut second, _) = owner_world();
            for (world, raw, x, deck, name) in [
                (&mut first, 16, 20.0, 35.0, "FirstBridge"),
                (&mut second, 48, 40.0, 55.0, "SecondBridge"),
            ] {
                let mut map = game_engine::map_data::MapData::new();
                map.width = 20;
                map.height = 20;
                map.heightmap = vec![raw; 400];
                map.waypoints
                    .push(game_engine::map_data::MapWaypoint {
                        id: 1,
                        name: "Player_1_Rally".into(),
                        location: glam::Vec3::new(x, 20.0, 0.0),
                        path_label1: String::new(),
                        path_label2: String::new(),
                        path_label3: String::new(),
                        bi_directional: false,
                    });
                map.bridges.push(game_engine::map_data::BridgeData {
                    // Map bridge admission needs the original four deck corners
                    // in from-left/from-right/to-right/to-left order.
                    polygon: [(10.0, 30.0), (10.0, 10.0), (30.0, 10.0), (30.0, 30.0)]
                        .into_iter()
                        .map(|(x, y)| game_engine::common::system::geometry::Coord2D::new(x, y))
                        .collect(),
                    height: deck,
                    from: glam::Vec3::new(10.0, 20.0, deck),
                    to: glam::Vec3::new(30.0, 20.0, deck),
                    width: 20.0,
                    template_name: name.into(),
                    properties: Default::default(),
                });
                let handle = world.services.world_services.terrain().clone();
                let mut terrain = handle.write().unwrap();
                world.admit_map_bridge_geometry(&mut terrain, map).unwrap();
                assert!(
                    terrain
                        .find_bridge_at(&glam::Vec3::new(20.0, 20.0, deck))
                        .is_some(),
                    "authored corners must admit an actual deck before querying ownership"
                );
            }
            let active = second.services.world_services.clone();
            gamelogic::system::engine_stores::with_world_services(&active, || {
                assert_eq!(
                    first.named_waypoint_host_pos("Player_1_Rally"),
                    Some(glam::Vec3::new(20.0, 10.0, 20.0))
                );
                assert_eq!(
                    first.player_rally_spawn_pos(0),
                    Some(glam::Vec3::new(20.0, 10.0, 20.0))
                );
                assert_eq!(
                    second.player_rally_spawn_pos(0),
                    Some(glam::Vec3::new(40.0, 30.0, 20.0))
                );
                assert_eq!(
                    first.terrain_height_at(glam::Vec3::new(20.0, 0.0, 20.0)),
                    Some(35.0)
                );
                assert_eq!(
                    second.terrain_height_at(glam::Vec3::new(20.0, 0.0, 20.0)),
                    Some(55.0)
                );
                let bridges = first.terrain_bridge_segments_snapshot();
                assert_eq!(bridges.len(), 1);
                assert_eq!(bridges[0].0.y, 35.0);
                assert_eq!(bridges[0].3, "FirstBridge");
                assert!(first.named_waypoint_host_pos("Missing").is_none());
            });
        },
    );
}

#[test]
fn owned_grid_water_queries_and_detached_terrain_construction_ignore_active_world() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "owned_grid_water_queries_and_detached_terrain_construction_ignore_active_world",
        || {
            let (first, _) = owner_world();
            let (second, _) = owner_world();
            for (world, base, delta) in [(&first, 2.0, 9.0), (&second, 30.0, 7.0)] {
                let mut terrain = world.services.world_services.terrain().write().unwrap();
                let grid = terrain.regions_mut().water_grid_state_mut();
                grid.enabled = true;
                grid.set_resolution(20.0, 20.0, 10.0);
                grid.set_height(base);
                grid.height_deltas_mut().insert((2, 2), delta);
            }
            let active = second.services.world_services.clone();
            gamelogic::system::engine_stores::with_world_services(&active, || {
                let detached = crate::game_logic::terrain::TerrainData::flat(
                    glam::Vec3::ZERO,
                    glam::Vec3::new(200.0, 0.0, 200.0),
                );
                let candidate = GameLogic::new();
                assert!(
                    std::sync::Arc::ptr_eq(
                        &gamelogic::terrain::get_terrain_logic(),
                        active.terrain()
                    ),
                    "constructors never select their own terrain"
                );
                let position = glam::Vec3::new(20.0, 0.0, 20.0);
                assert!(
                    !detached.is_underwater_at_world(position),
                    "detached flat terrain is dry even while foreign water is active"
                );
                assert!(!candidate.is_underwater_at(position));
                assert!(first.is_underwater_at(position));
                assert_eq!(first.water_surface_at(position), Some(11.0));
                assert_eq!(first.surface_ht_at(position), Some(11.0));
                let outside = glam::Vec3::new(195.0, 0.0, 195.0);
                assert!(!first.is_underwater_at(outside));
                assert_eq!(first.water_surface_at(outside), None);
                assert_eq!(second.water_surface_at(position), Some(37.0));
                second.services.world_services.terrain().write().unwrap().reset();
                assert_eq!(first.water_surface_at(position), Some(11.0));
            });
        },
    );
}
