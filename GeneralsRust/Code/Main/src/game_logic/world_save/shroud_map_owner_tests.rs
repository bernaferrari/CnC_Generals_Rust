//! Actual map admission, frozen presentation and native shroud continuation.
use super::*;
use crate::fow_rendering::PresentationFowGrid;
use crate::presentation_frame::PresentationFrame;
use crate::save_load::{
    GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo, SnapshotBuilder,
};
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use generals_sim::shroud::ShroudState;

/// C++ W3DTerrainLogic::getExtent: the map extent is zero-origin and spans
/// the active heightmap boundary (41 * 10 = 410). WaypointsList carries
/// waypoint links, never world bounds.
fn map_bytes() -> Vec<u8> {
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 0, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.into_ckmp_bytes()
}

const VIEWER_ID: u32 = 14;
const ENEMY_ID: u32 = 15;

fn load(path: &Path) -> GameLogic {
    let mut world = GameLogic::new();
    // This fixture exercises retail GameData's 40-unit grid. Production now
    // receives the app rule explicitly rather than inventing it during load.
    world.admit_camera_application_movement(
        game_engine::common::ini::ini_game_data::CameraMovementRules::default()
            .overlay_ini_text("GameData\n PartitionCellSize = 40\nEnd\n")
            .unwrap(),
    );
    assert!(world.load_map(path.to_str().unwrap()));
    // Map load owns the low control identities (neutral, authored sides, and
    // the synthetic ReplayObserver). These direct fixture participants use
    // high but still valid player indices so they do not replace that roster.
    world.add_player(Player::new(VIEWER_ID, Team::USA, "Viewer", true));
    world.add_player(Player::new(ENEMY_ID, Team::China, "Enemy", false));
    world
}

fn admit_units(world: &mut GameLogic, range: f32) -> (ObjectId, ObjectId) {
    let mut looker = ThingTemplate::new("OffsetLooker");
    looker.vision.shroud_clearing_range = range;
    world.definitions.templates.insert(looker.name.clone(), looker);
    let mut enemy = ThingTemplate::new("OffsetEnemy");
    enemy.add_kind_of(KindOf::Infantry);
    enemy.vision.shroud_clearing_range = 0.0;
    world.definitions.templates.insert(enemy.name.clone(), enemy);
    let edge = world.battle.bounds.world_min + Vec3::new(20.0, 0.0, 20.0);
    (
        world
            .create_object_for_player("OffsetLooker", VIEWER_ID, edge)
            .unwrap(),
        world
            .create_object_for_player("OffsetEnemy", ENEMY_ID, edge)
            .unwrap(),
    )
}

#[test]
fn replacing_partition_grid_reestablishes_stationary_unit_vision() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "replacing_partition_grid_reestablishes_stationary_unit_vision",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("Vision.map");
            std::fs::write(&path, map_bytes()).unwrap();
            let mut world = load(&path);
            let (looker, enemy) = admit_units(&mut world, 80.0);
            // The authored heightmap's active boundary is zero-origin.
            let position = Vec3::new(200.0, 0.0, 200.0);
            world.set_fixture_object_position(looker, position);
            world.set_fixture_object_position(enemy, position);
            world.update_main_crate_vision();
            assert_eq!(
                world.services.world_services.shroud().lock().unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, enemy.0),
                Some(ObjectShroudStatus::Clear)
            );

            world.initialize_receiving_partition_grid().unwrap();
            world.update_main_crate_vision();
            assert_eq!(
                world.services.world_services.shroud().lock().unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, enemy.0),
                Some(ObjectShroudStatus::Clear),
                "a fresh partition grid must receive stationary units' looks"
            );
        },
    );
}

#[test]
fn offset_map_vision_and_frozen_grid_use_driving_map_cells() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "offset_map_vision_and_frozen_grid_use_driving_map_cells",
        || {
            let temp = tempfile::tempdir().unwrap();
            let a_path = temp.path().join("OffsetA.map");
            let b_path = temp.path().join("OffsetB.map");
            std::fs::write(&a_path, map_bytes()).unwrap();
            std::fs::write(&b_path, map_bytes()).unwrap();
            let mut a = load(&a_path);
            let mut b = load(&b_path);
            assert_eq!(a.battle.bounds.world_min, Vec3::ZERO);
            assert_eq!(b.battle.bounds.world_min, Vec3::ZERO);
            let (a_looker, a_enemy) = admit_units(&mut a, 80.0);
            let (b_looker, b_enemy) = admit_units(&mut b, 0.0);
            assert_eq!((a_looker, a_enemy), (b_looker, b_enemy));
            let foreign_partition =
                gamelogic::object::collide::partition_manager::world_partition_manager();
            let foreign = foreign_partition.write().unwrap();
            a.update_main_crate_vision();
            b.update_main_crate_vision();
            assert_eq!(
                a.services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, a_enemy.0),
                Some(ObjectShroudStatus::Clear)
            );
            assert_eq!(
                b.services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, b_enemy.0),
                Some(ObjectShroudStatus::Shrouded)
            );
            drop(foreign);
            let a_frame = PresentationFrame::try_build_from_logic(&mut a, VIEWER_ID).unwrap();
            let frozen = a_frame.fow_grid();
            assert_eq!(frozen.world_origin_xy, [0.0, 0.0]);
            // 410 / 40 = 10.25 cells.
            assert_eq!((frozen.width, frozen.height), (11, 11));
            assert_eq!(
                frozen.state_at_world_xy(20.0, 20.0),
                PresentationFowGrid::CELL_VISIBLE
            );
            assert_eq!(
                frozen.state_at_world_xy(360.0, 360.0),
                PresentationFowGrid::CELL_HIDDEN
            );
            a.set_fixture_object_position(a_looker, Vec3::new(360.0, 0.0, 360.0));
            a.update_main_crate_vision();
            a.timing.frame = 150;
            a.update_main_crate_vision();
            assert_eq!(
                a.services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, a_enemy.0),
                Some(ObjectShroudStatus::Clear)
            );
            b.timing.frame = 200;
            b.update_main_crate_vision();
            b.reset();
            drop(b);
            a.timing.frame = 151;
            a.update_main_crate_vision();
            assert_eq!(
                a.services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_host_object_shroud_status(VIEWER_ID, a_enemy.0),
                Some(ObjectShroudStatus::Shrouded)
            );
            assert_eq!(
                frozen.state_at_world_xy(20.0, 20.0),
                PresentationFowGrid::CELL_VISIBLE,
                "a completed frame remains immutable after both worlds advance/reset"
            );
        },
    );
}

#[test]
fn native_offset_map_restores_shroud_origin_and_pending_expiry() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_offset_map_restores_shroud_origin_and_pending_expiry",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("SavedOffset.map");
            let bytes = map_bytes();
            std::fs::write(&path, &bytes).unwrap();
            let mut source = load(&path);
            let center = Coord3D::new(20.0, 20.0, 0.0);
            {
                let mut shroud = source.services.world_services.shroud().lock().unwrap();
                shroud.do_shroud_reveal(&center, 80.0, 1 << VIEWER_ID);
                shroud.queue_undo_shroud_reveal(&center, 80.0, 1 << VIEWER_ID, 150, 0);
                assert_eq!(shroud.get_shroud_state(VIEWER_ID, &center), ShroudState::Visible);
            }
            let before = source
                .services.world_services
                .shroud()
                .lock()
                .unwrap()
                .snapshot_state();
            let mut saves = SaveFileManager::with_save_directory(temp.path().join("saves"));
            saves.init().unwrap();
            saves
                .save_game(
                    "offset",
                    &source,
                    &SaveGameInfo {
                        filename: "offset".into(),
                        display_name: "Offset".into(),
                        description: "owned origin".into(),
                        map_name: path.to_string_lossy().into_owned(),
                        pristine_map_name: source.scenario.map_load.map_definition_source.clone(),
                        campaign_side: None,
                        mission_number: None,
                        save_date: std::time::SystemTime::now(),
                        game_version: env!("CARGO_PKG_VERSION").into(),
                        play_time: std::time::Duration::ZERO,
                        difficulty: GameDifficulty::Medium,
                        save_type: SaveFileType::Normal,
                    },
                )
                .unwrap();
            std::fs::remove_file(&path).unwrap();
            let crate::save_load::DecodedGameSave {
                snapshot: saved,
                save_info: info,
                ..
            } = saves.load_game_snapshot("offset").unwrap();
            assert_eq!(std::fs::read(&info.map_name).unwrap(), bytes);
            let mut restored = load(Path::new(&info.map_name));
            SnapshotBuilder::new()
                .restore_from_snapshot(&saved, &mut restored)
                .unwrap();
            assert_eq!(
                restored
                    .services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .snapshot_state(),
                before
            );
            let mut invalid = restored
                .services.world_services
                .shroud()
                .lock()
                .unwrap()
                .snapshot_state();
            invalid.grid.as_mut().unwrap().cells.pop();
            assert!(
                restored
                    .services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .replace_state_owned(&invalid, 0)
                    .is_err()
            );
            for frame in [150, 151] {
                for world in [&mut source, &mut restored] {
                    let mut shroud = world.services.world_services.shroud().lock().unwrap();
                    shroud.process_pending_undo_shroud_reveals(frame);
                    assert_eq!(
                        shroud.get_shroud_state(VIEWER_ID, &center),
                        if frame == 150 {
                            ShroudState::Visible
                        } else {
                            ShroudState::Explored
                        }
                    );
                }
                assert_eq!(
                    source
                        .services.world_services
                        .shroud()
                        .lock()
                        .unwrap()
                        .snapshot_state(),
                    restored
                        .services.world_services
                        .shroud()
                        .lock()
                        .unwrap()
                        .snapshot_state()
                );
            }
            source.reset();
            assert_eq!(
                restored
                    .services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_shroud_state(VIEWER_ID, &center),
                ShroudState::Explored
            );
        },
    );
}

#[test]
fn restored_unit_look_expires_after_moving() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "restored_unit_look_expires_after_moving",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("MovingLooker.map");
            std::fs::write(&path, map_bytes()).unwrap();
            let mut source = load(&path);
            let (looker, _) = admit_units(&mut source, 80.0);
            source.update_main_crate_vision();

            let builder = SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&source).unwrap();
            let wire = generals_save::codec::encode(&saved).unwrap();
            let saved = crate::save_load::snapshot::decode_bincode_world_snapshot(&wire).unwrap();
            let mut restored = load(&path);
            admit_units(&mut restored, 80.0);
            builder.restore_from_snapshot(&saved, &mut restored).unwrap();

            let old_center = Coord3D::new(20.0, 20.0, 0.0);
            for (label, world) in [("source", &mut source), ("restored", &mut restored)] {
                assert_eq!(
                    world.services.world_services.shroud().lock().unwrap()
                        .get_shroud_state(VIEWER_ID, &old_center),
                    ShroudState::Visible,
                );
                world.update_main_crate_vision();
                world.set_fixture_object_position(looker, Vec3::new(360.0, 0.0, 360.0));
                world.update_main_crate_vision();
                world.timing.frame = 151;
                world.update_main_crate_vision();
                assert_eq!(
                    world.services.world_services.shroud().lock().unwrap()
                        .get_shroud_state(VIEWER_ID, &old_center),
                    ShroudState::Explored,
                    "{label} old position after the previous look expires",
                );
            }
        },
    );
}
