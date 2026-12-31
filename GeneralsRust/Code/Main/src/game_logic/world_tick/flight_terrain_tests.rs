//! Actual Main locomotor boundary controls; no additional process/test locks.
use super::*;
use crate::game_logic::{GameLogic, LocomotorBehaviorZ, ObjectId, Team};
use game_engine::common::ini::{INI, ini_ai_data::AIDataStore};
use std::sync::{Arc, RwLock};

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, || {
        run();
    });
}

fn world(wall: f32, raw_ground: f32) -> (GameLogic, ObjectId) {
    let draft = Arc::new(RwLock::new(AIDataStore::default()));
    let mut ini = INI::new();
    ini.set_ai_data_store_target(Arc::clone(&draft));
    ini.with_inline_source(&format!("AIData\n WallHeight = {wall}\n End\n"), |ini| {
        ini.parse_current_file()
    })
    .unwrap();
    drop(ini);
    let data = Arc::try_unwrap(draft)
        .unwrap()
        .into_inner()
        .unwrap()
        .get_active()
        .unwrap()
        .clone();
    // C++ GameEngine::init loads Locomotor.ini into the world's
    // TheLocomotorStore before any Object template references it.
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors.apply_source(
        r#"
Locomotor HqFlightOwnerHover
  Surfaces = AIR
  Speed = 30
  Acceleration = 100
  Appearance = HOVER
  ZAxisBehavior = RELATIVE_TO_HIGHEST_LAYER
  PreferredHeight = 10
  PreferredHeightDamping = 1
  Lift = 90000
End
"#,
    )
    .unwrap();
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hq_flight_owner.ini".into(),
        r#"
Object AmericaVehicleComanche
  KindOf = VEHICLE AIRCRAFT PRODUCED_AT_HELIPAD
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = PhysicsBehavior ModuleTag_Physics
    Mass = 1
    AllowBouncing = No
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL HqFlightOwnerHover
End

Object HqFlightOwnerWall
  KindOf = STRUCTURE IMMOBILE WALK_ON_TOP_OF_WALL
  Geometry = BOX
  GeometryMajorRadius = 50
  GeometryMinorRadius = 50
  GeometryHeight = 80
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
End
"#
        .into(),
    )])
    .unwrap();
    let mut world = GameLogic::new();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world.admit_receiving_module_content(content).unwrap();
    world.set_ai_definition_base(data);
    world.override_world_size(200.0, 200.0);
    let width = world.pathfinding_system.grid.width() as u32;
    let height = world.pathfinding_system.grid.height() as u32;
    assert!(world.restore_terrain_heights_from_grid(
        width,
        height,
        &vec![raw_ground; (width * height) as usize]
    ));
    assert_eq!(
        world.pathfinding_system.wall_height(),
        wall,
        "explicit authored definition admission"
    );
    world
        .pathfinding_system
        .grid
        .add_wall_piece(9982, Vec3::ZERO, 0.0, 50.0, 50.0);
    // newMap allocates the deck after addWallPiece registers the piece.
    world.pathfinding_system.grid.allocate_and_classify_wall_layer();
    let id = world
        .create_object(
            "AmericaVehicleComanche",
            Team::USA,
            Vec3::new(5.0, 60.0, 5.0),
        )
        .unwrap();
    assert_eq!(world.objects[&id].body_initial_health(), 220.0);
    assert_eq!(world.objects[&id].active_body_ledger.health.current, 220.0);
    assert!(world.objects[&id].is_alive());
    assert_eq!(
        world.objects[&id].motion.locomotor.loco_behavior_z,
        LocomotorBehaviorZ::SmoothRelativeToHighestLayer
    );
    (world, id)
}

fn step(world: &mut GameLogic, id: ObjectId) {
    world
        .update_movement_locomotor_pass(&[id], 1.0 / 30.0)
        .unwrap();
    world
        .integrate_owned_physics_motion_with_effects(&mut Default::default())
        .unwrap();
}

#[test]
fn real_locomotor_uses_same_id_world_wall_rules_while_foreign_core_ai_is_held() {
    isolated(
        "real_locomotor_uses_same_id_world_wall_rules_while_foreign_core_ai_is_held",
        || {
            let (mut first, id) = world(21.0, 3.0);
            let (mut second, second_id) = world(55.0, 7.0);
            assert_eq!(id, second_id);
            let (mut reference, reference_id) = world(21.0, 3.0);
            assert_eq!(id, reference_id);
            step(&mut reference, id);
            let foreign = gamelogic::system::engine_stores::new_for_world();
            let foreign_ai = foreign.ai();
            let held = foreign_ai.write().unwrap();
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                step(&mut second, id);
                step(&mut first, id);
                assert_eq!(
                    first.objects[&id].get_position(),
                    reference.objects[&id].get_position()
                );
                assert_eq!(
                    first.objects[&id].movement.velocity,
                    reference.objects[&id].movement.velocity
                );
                assert!(
                    first.objects[&id].get_position().y < 60.0,
                    "21+10 is below the flyer"
                );
                assert!(
                    second.objects[&id].get_position().y > 60.0,
                    "55+10 is above the flyer"
                );
            });
            drop(held);
            second.reset();
            let unrelated = GameLogic::new();
            drop(unrelated);
            step(&mut first, id);
            step(&mut reference, id);
            assert_eq!(
                first.objects[&id].get_position(),
                reference.objects[&id].get_position()
            );
        },
    );
}

#[test]
fn authored_wall_height_does_not_require_the_duplicate_core_ai_projection() {
    isolated(
        "authored_wall_height_does_not_require_the_duplicate_core_ai_projection",
        || {
            let (mut first, id) = world(21.0, 3.0);
            let (mut second, second_id) = world(55.0, 7.0);
            assert_eq!(id, second_id);
            let empty = gamelogic::system::engine_stores::new_for_world();
            assert_eq!(empty.ai().read().unwrap().get_ai_data().wall_height, 0.0);
            gamelogic::system::engine_stores::with_active_stores(&empty, || {
                step(&mut first, id);
                step(&mut second, id);
            });
            assert!(first.objects[&id].get_position().y < 60.0);
            assert!(
                second.objects[&id].get_position().y > 60.0,
                "authored 55+10 cruise height must not become Core's default zero wall"
            );
        },
    );
}

#[test]
fn live_z_resolves_post_motion_position_and_retains_current_layer_unclipped() {
    isolated(
        "live_z_resolves_post_motion_position_and_retains_current_layer_unclipped",
        || {
            let (mut world, id) = world(21.0, 3.0);
            let corners = [
                Vec3::new(30.0, 40.0, -20.0),
                Vec3::new(70.0, 40.0, -20.0),
                Vec3::new(30.0, 60.0, 20.0),
                Vec3::new(70.0, 60.0, 20.0),
            ];
            ({
                let ground_owner = world.services.world_services.terrain();
                let ground_loan = ground_owner
                    .read()
                    .unwrap_or_else(|error| error.into_inner());
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    world.scenario.map_load.map_loaded,
                    world.battle.terrain.as_ref(),
                    &world.pathfinding_system.grid,
                );
                world.pathfinding_system.grid.stamp_bridge_deck(
                    corners[0],
                    corners[1],
                    corners[2],
                    corners[3],
                    false,
                    &ground_source,
                )
            });
            let before = {
                let object = world.objects.get(&id).unwrap();
                let view = FlightTerrainView {
                    logical: None,
                    grid: &world.pathfinding_system.grid,
                    terrain: world.battle.terrain.as_ref(),
                };
                view.highest_surface(object)
            };
            assert_eq!(before, 21.);
            // A preceding source-immediate pose callback changes the receiving
            // actor and its current layer before this exact controller call.
            assert!(world.set_owned_object_position_with_effects(
                id,
                Vec3::new(50., 60., 5.),
                0,
                &mut Default::default()
            ));
            {
                let object = world.objects.get_mut(&id).unwrap();
                object.motion.pathfind_layer = 2;
                object.movement.velocity = Vec3::ZERO;
                object.motion.physics.pending_velocity_change = Vec3::ZERO;
            }
            assert!(
                world
                    .apply_owned_locomotor_z_with_effects(id, None, 0, &mut Default::default())
                    .unwrap()
            );
            let object = world.objects.get(&id).unwrap();
            assert_eq!(
                object.get_position(),
                Vec3::new(50., 60., 5.),
                "source handleBehaviorZ admits force, never Euler"
            );
            assert_eq!(object.movement.velocity, Vec3::ZERO);
            let pending = object.motion.physics.pending_velocity_change.y;
            assert!(
                pending > 150.,
                "source current bridge plane52.5 + preferred10 requires upward lift"
            );
            world
                .integrate_owned_physics_motion_with_effects(&mut Default::default())
                .unwrap();
            let object = world.objects.get(&id).unwrap();
            assert!(
                (object.get_position().y - 65.).abs() < 0.0001,
                "source delta2.5 => acceleration5 => one frame Euler"
            );
            assert!((object.movement.velocity.y - 150.).abs() < 0.0001);
            assert_eq!(
                object.motion.physics.last_velocity_change.y, pending,
                "source prevAccel precedes gravity/friction"
            );
            assert_eq!(object.motion.physics.pending_velocity_change, Vec3::ZERO);
            let grid = &world.pathfinding_system.grid;
            let view = FlightTerrainView {
                logical: None,
                grid,
                terrain: world.battle.terrain.as_ref(),
            };
            let (object, fixture_partition_object) = (
                world.objects.get_mut(&id).unwrap(),
                &mut world.partition_manager,
            );
            object.motion.pathfind_layer = 2;
            object.set_position_with_partition_owner(
                Vec3::new(90.0, 100.0, 40.0),
                0,
                &mut Default::default(),
                fixture_partition_object,
            );
            assert_eq!(
                view.highest_surface(object),
                70.0,
                "current bridge plane survives outside bounds"
            );
            object.motion.pathfind_layer = 15;
            assert_eq!(
                view.highest_surface(object),
                21.0,
                "current wall survives outside footprint"
            );
        },
    );
}

#[test]
fn native_save_restores_authored_smooth_flight_and_continues_owned_wall_lift() {
    isolated(
        "native_save_restores_authored_smooth_flight_and_continues_owned_wall_lift",
        || {
            let (mut source, id) = world(55.0, 7.0);
            step(&mut source, id);
            let dir = tempfile::TempDir::new().unwrap();
            let mut manager = crate::save_load::SaveFileManager::with_save_directory(dir.path());
            manager.init().unwrap();
            manager.quick_save(&source).unwrap();
            let crate::save_load::DecodedGameSave {
                snapshot: decoded, ..
            } = manager.load_game_snapshot("quicksave").unwrap();
            // Native runtime loads into the already authored map candidate.
            let (mut restored, restored_id) = world(55.0, 7.0);
            assert_eq!(restored_id, id);
            manager
                .restore_game_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.objects[&id].motion.locomotor.loco_behavior_z,
                source.objects[&id].motion.locomotor.loco_behavior_z
            );
            assert_eq!(restored.pathfinding_system.wall_height(), 55.0);
            for _ in 0..4 {
                step(&mut source, id);
                step(&mut restored, id);
                assert_eq!(
                    restored.objects[&id].get_position(),
                    source.objects[&id].get_position()
                );
                assert_eq!(
                    restored.objects[&id].movement.velocity,
                    source.objects[&id].movement.velocity
                );
            }
        },
    );
}

#[test]
fn authored_map_raw_height_uses_cpp_triangles_and_edges_in_each_world() {
    isolated(
        "authored_map_raw_height_uses_cpp_triangles_and_edges_in_each_world",
        || {
            let dir = tempfile::TempDir::new().unwrap();
            let mut worlds = Vec::new();
            for index in 0..2 {
                // CPP requires an interior cell: ix/iy >= 1 and <= extent-3.
                // Border 1 places world (2.5,7.5) in the authored cell (1,1).
                let factor = index as u8 + 1;
                let mut heights = [0u8; 25];
                heights[7] = 16 * factor;
                heights[11] = 32 * factor;
                heights[12] = 64 * factor;
                // Distinct edge samples prove the original single-sample
                // clipping branch rather than interpolation at the boundary.
                heights[8] = 80 * factor;
                heights[9] = 112 * factor;
                heights[5] = 48 * factor;
                let folder = dir.path().join(index.to_string());
                std::fs::create_dir(&folder).unwrap();
                let path = folder.join("Flight.map");
                let mut output = game_engine::common::system::DataChunkOutput::new();
                output.open_data_chunk("HeightMapData", 3);
                output.write_int(5);
                output.write_int(5);
                output.write_int(1);
                output.write_int(25);
                for h in heights {
                    output.write_byte(h);
                }
                output.close_data_chunk();
                std::fs::write(&path, output.into_ckmp_bytes()).unwrap();
                let (mut world, _) = world(21.0, 3.0);
                assert!(world.load_map(path.to_str().unwrap()));
                assert!(
                    world.services.world_services.terrain().read().unwrap().has_height_map(),
                    "actual map admission retains owned raw heights"
                );
                let pos = Vec3::new(2.5, 60.0, 7.5);
                let view = FlightTerrainView {
                    logical: Some(world.services.world_services.terrain().as_ref()),
                    grid: &world.pathfinding_system.grid,
                    terrain: world.battle.terrain.as_ref(),
                };
                assert!(
                    (view.raw_ground(pos, 999.0) - 20.0 * (index as f32 + 1.0)).abs() < 2.0e-5,
                    "raw map triangle, not bilinear or object deck fallback"
                );
                assert!(
                    (view.raw_ground(Vec3::new(21.0, 60.0, 2.5), 999.0)
                        - 50.0 * (index as f32 + 1.0))
                        .abs()
                        < 2.0e-5,
                    "CPP clips the outer cell to its raw sample"
                );
                assert!(
                    (view.raw_ground(Vec3::new(-21.0, 60.0, 2.5), 999.0)
                        - 30.0 * (index as f32 + 1.0))
                        .abs()
                        < 2.0e-5,
                    "CPP GetClipHeight clamps a negative index to the edge sample"
                );
                worlds.push((world, pos));
            }
            worlds[1].0.reset();
            let (first, pos) = &worlds[0];
            let view = FlightTerrainView {
                logical: Some(first.services.world_services.terrain().as_ref()),
                grid: &first.pathfinding_system.grid,
                terrain: first.battle.terrain.as_ref(),
            };
            assert!((view.raw_ground(*pos, 999.0) - 20.0).abs() < 2.0e-5);
        },
    );
}

#[cfg(feature = "game_client")]
#[test]
fn wind_uses_live_map_spans_even_when_the_grid_has_no_bridge_stamp() {
    isolated("wind_uses_live_map_spans_even_when_the_grid_has_no_bridge_stamp", || {
        use generals_sim::{object::BodyDamageType, pathfinding::PathfindLayerEnum, terrain::BridgeInfo};
        let (world, _) = world(0., 3.);
        let owner = world.services.world_services.terrain();
        let mut terrain = owner.write().unwrap();
        terrain.height_map_mut().admit(16, 16, 0, vec![0; 256]).unwrap();
        let mut deck = BridgeInfo::new();
        deck.from_left = Vec3::new(20., 20., 10.);
        deck.from_right = Vec3::new(40., 20., 10.);
        deck.to_left = Vec3::new(20., 60., 30.);
        deck.to_right = Vec3::new(40., 60., 30.);
        terrain.prepend_bridge_on_layer(deck, "Span".into(), PathfindLayerEnum::Bridge1);
        let clear = |map: &gamelogic::terrain::TerrainLogic, x| {
            world.pathfinding_system.grid.flight_layers().particle_drift_clear(
                map.geometry(), Vec3::new(x, 39., 20.), Vec3::new(x, 41., 20.),
            )
        };
        assert!(!clear(&terrain, 30.));
        assert!(clear(&terrain, 45.));
        let grid = &world.pathfinding_system.grid;
        let above = Vec3::new(30., 40., 21.);
        let below = above.with_z(3.);
        let high = above.with_z(60.);
        let up = grid.flight_layers().particle_deck_crossing(terrain.geometry(), below, high).unwrap();
        let down = grid.flight_layers().particle_deck_crossing(terrain.geometry(), high, below).unwrap();
        assert!(up.point.abs_diff_eq(above.with_z(20.), 1e-4));
        assert!(up.normal.z < 0. && down.normal.abs_diff_eq(-up.normal, 1e-5));
        assert!(grid.flight_layers().particle_deck_crossing(terrain.geometry(), below.with_x(45.), high.with_x(45.)).is_none());
        let plane = grid.particle_surface(&terrain, above);
        assert!((plane.height - 20.).abs() < 1e-4, "live deck height {}", plane.height);
        assert!(plane.normal.abs_diff_eq(Vec3::new(0., -0.5, 1.).normalize(), 1e-5));
        assert_eq!(grid.particle_surface(&terrain, above.with_z(19.)).height, 0.);
        assert_eq!(grid.particle_surface(&terrain, above.with_x(45.)).height, 0.);
        drop(terrain);
        let probe = Vec3::new(30., 21., 40.);
        assert!((world.evacuation_surface_height(probe, 0.) - 20.).abs() < 1e-4);
        let mut terrain = owner.write().unwrap();
        terrain.for_each_bridge_mut(|b| b.bridge_info_mut().cur_damage_state = BodyDamageType::Rubble);
        assert!(clear(&terrain, 30.));
        assert!(grid.flight_layers().particle_deck_crossing(terrain.geometry(), below, high).is_none());
        assert_eq!(grid.particle_surface(&terrain, above).height, 0.);
    });
}

#[cfg(feature = "game_client")]
#[test]
fn wind_crosses_only_clear_space_around_a_sloping_deck() {
    isolated("wind_crosses_only_clear_space_around_a_sloping_deck", || {
        let (mut world, _) = world(0., 3.);
        let owner = world.services.world_services.terrain();
        let terrain = owner.read().unwrap();
        let grid = &mut world.pathfinding_system.grid;
        for destroyed in [false, true, false] {
            let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(), world.scenario.map_load.map_loaded, world.battle.terrain.as_ref(), grid,
            );
            grid.stamp_bridge_deck(
                Vec3::new(-20., 10., -20.), Vec3::new(20., 10., -20.),
                Vec3::new(-20., 30., 20.), Vec3::new(20., 30., 20.),
                destroyed, &ground,
            );
            let clear = |x, z, start, end| grid.flight_layers().particle_drift_clear(
                terrain.geometry(), Vec3::new(x, start, z), Vec3::new(x, end, z),
            );
            assert_eq!(clear(5., 20., -25., 25.), destroyed);
            assert_eq!(clear(5., 20., 2., -2.), destroyed);
            assert_eq!(clear(5., 20., -2., 0.), destroyed);
            assert!(clear(5., 20., 0., 2.));
            assert!(clear(25., 20., -25., 25.));
            assert!(clear(5., 8., -25., 25.));
            assert!(clear(5., 32., -25., 25.));
            assert!(!clear(5., -10., 1., 2.));
        }
        let layer = grid.highest_layer_at_or_below(Vec3::new(5., 40., 0.), 0., true);
        grid.deactivate_bridge_layer(layer);
        assert!(grid.flight_layers().particle_drift_clear(
            terrain.geometry(), Vec3::new(5., -2., 20.), Vec3::new(5., 2., 20.),
        ));
    });
}

#[test]
fn real_same_id_bridge_lift_is_isolated_from_other_worlds_and_held_core_ai() {
    isolated(
        "real_same_id_bridge_lift_is_isolated_from_other_worlds_and_held_core_ai",
        || {
            fn bridge(world: &mut GameLogic, height: f32) {
                ({
                    let ground_owner = world.services.world_services.terrain();
                    let ground_loan = ground_owner
                        .read()
                        .unwrap_or_else(|error| error.into_inner());
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            world.scenario.map_load.map_loaded,
                            world.battle.terrain.as_ref(),
                            &world.pathfinding_system.grid,
                        );
                    world.pathfinding_system.grid.stamp_bridge_deck(
                        Vec3::new(-40.0, height, -40.0),
                        Vec3::new(40.0, height, -40.0),
                        Vec3::new(-40.0, height, 40.0),
                        Vec3::new(40.0, height, 40.0),
                        false,
                        &ground_source,
                    )
                });
            }
            let (mut first, id) = world(0.0, 3.0);
            let (mut second, second_id) = world(0.0, 7.0);
            let (mut reference, reference_id) = world(0.0, 3.0);
            assert_eq!(id, second_id);
            assert_eq!(id, reference_id);
            bridge(&mut first, 21.0);
            bridge(&mut second, 55.0);
            bridge(&mut reference, 21.0);
            let body = &first.objects[&id];
            let under = Vec3::new(5., 12., 5.);
            let below = first.fall_support(body, under, under.y);
            assert_eq!(below.0, 1, "overhead deck caught a falling body below it");
            assert!(below.1 < under.y);
            assert_eq!(first.fall_support(body, under, 35.).1, 21.);
            assert_eq!(first.fall_support(body, under.with_y(21.), 21.).1, 21.);
            #[cfg(feature = "game_client")]
            for (world, deck) in [(&first, 21.), (&second, 55.)] {
                let terrain = world.services.world_services.terrain().read().unwrap();
                let sample = |z| world.pathfinding_system.grid.particle_surface(
                    &terrain, Vec3::new(5., 5., z),
                );
                assert!(sample(12.).height < 12.);
                assert_eq!(sample(60.).height, deck);
                assert_eq!(sample(deck).normal, Vec3::Z);

                use game_client::terrain::scorch_mesh::ImpactSurface::{Sand, Stone};
                let contact = |z| world.pathfinding_system.grid.particle_contact(
                    &terrain, Vec3::new(5., 5., z),
                );
                let above = contact(deck + 1.);
                assert_eq!(above.dust_height(), None);
                assert_eq!(above.material(|| panic!("covered ground")), Stone);
                let below = contact(12.);
                assert_eq!(below.dust_height(), Some(sample(12.).height));
                assert_eq!(below.material(|| Sand), Sand);
                // At identical coordinates the low span covers the ground
                // while the high span leaves this rotor underneath it.
                assert_eq!(contact(35.).dust_height().is_some(), deck > 35.);
            }
            for world in [&first, &second, &reference] {
                assert_eq!(world.objects[&id].motion.pathfind_layer, 1);
                assert_eq!(world.pathfinding_system.wall_height(), 0.0);
            }
            step(&mut reference, id);
            let foreign = gamelogic::system::engine_stores::new_for_world();
            let held = foreign.ai().write().unwrap();
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                step(&mut second, id);
                step(&mut first, id);
                assert_eq!(
                    first.objects[&id].get_position(),
                    reference.objects[&id].get_position()
                );
                assert_eq!(
                    first.objects[&id].movement.velocity,
                    reference.objects[&id].movement.velocity
                );
                assert!(
                    first.objects[&id].get_position().y < 60.0,
                    "owned deck21+10 descends"
                );
                assert!(
                    second.objects[&id].get_position().y > 60.0,
                    "owned deck55+10 rises"
                );
                let candidate = GameLogic::new();
                assert!(Arc::ptr_eq(
                    &gamelogic::system::engine_stores::active(),
                    &foreign
                ));
                drop(candidate);
            });
            drop(held);
            second.reset();
            step(&mut first, id);
            step(&mut reference, id);
            assert_eq!(
                first.objects[&id].get_position(),
                reference.objects[&id].get_position()
            );
            assert_eq!(
                first.objects[&id].movement.velocity,
                reference.objects[&id].movement.velocity
            );
        },
    );
}

#[test]
fn real_wall_factory_preserves_zero_authored_height_and_nonzero_rules() {
    isolated(
        "real_wall_factory_preserves_zero_authored_height_and_nonzero_rules",
        || {
            for height in [0.0, 21.0] {
                let (mut world, _) = world(height, 3.0);
                let wall = world
                    .create_object("HqFlightOwnerWall", Team::USA, Vec3::ZERO)
                    .unwrap();
                assert!(
                    world.objects[&wall].is_kind_of(crate::game_logic::KindOf::WalkOnTopOfWall)
                );
                assert_eq!(
                    world.objects[&wall].thing().template.geometry.geometry_info.height,
                    80.0
                );
                assert_eq!(
                    world.pathfinding_system.wall_height(),
                    height,
                    "real factory must not replace authored zero by geometry80"
                );
            }
        },
    );
}

#[test]
fn flight_and_evacuation_ground_follow_receiving_raw_bytes_after_lowering() {
    let mut world = GameLogic::new();
    let peer = GameLogic::new();
    assert!(world.restore_terrain_heights_from_grid(4, 4, &[99.; 16]));
    let mut map = game_engine::map_data::MapData::new();
    map.width = 4;
    map.height = 4;
    map.heightmap = vec![30; 16];
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_geometry(map);
    let point = Vec3::new(10., 100., 10.);
    assert_eq!(world.evacuation_surface_height(point, -1.), 18.75);
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .set_raw_map_height_with_effects(1, 1, 8, &mut |_| {});
    let view = FlightTerrainView {
        grid: &world.pathfinding_system.grid,
        logical: Some(world.services.world_services.terrain().as_ref()),
        terrain: world.battle.terrain.as_ref(),
    };
    assert_eq!(view.raw_ground(point, -1.), 5.);
    assert_eq!(world.evacuation_surface_height(point, -1.), 5.);
    assert_eq!(peer.evacuation_surface_height(point, -1.), -1.);
}
