//! Real archive pairing with a foreign ambient terrain adversary.
use super::*;
fn world(raw: u8, enabled: bool) -> GameLogic {
    let owner = GameLogic::new();
    {
        let mut terrain = owner.services.world_services.terrain().write().unwrap();
        terrain
            .map_state_mut().admit_geometry({
                let mut map = game_engine::map_data::MapData::new();
                map.width = 2;
                map.height = 2;
                map.heightmap = vec![raw; 4];
                map
            })
            .unwrap();
        terrain.regions_mut().water_grid_state_mut().enabled = enabled;
    }
    owner
}
#[test]
fn terrain_archives_use_receiving_capture_and_survive_interleaved_decode_and_direct_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "terrain_archives_use_receiving_capture_and_survive_interleaved_decode_and_direct_restore",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path());
            manager.init().unwrap();
            let a = world(40, true);
            let b = world(90, false);
            {
                let handle = gamelogic::system::engine_stores::active_services().terrain().clone();
                let mut foreign = handle.write().unwrap();
                foreign.map_state_mut().reset();
                foreign
                    .height_map_mut().admit(2, 2, 0, vec![200; 4])
                    .unwrap();
                foreign.regions_mut().water_grid_state_mut().enabled = false;
            }
            manager
                .save_game("terrain_a", &a, &fixture_save_info())
                .unwrap();
            manager
                .save_game("terrain_b", &b, &fixture_save_info())
                .unwrap();
            let decoded_a = manager.load_game_snapshot("terrain_a").unwrap();
            let decoded_b = manager.load_game_snapshot("terrain_b").unwrap();
            let prepared_a =
                prepare_receiving_terrain_visual(&a, decoded_a.terrain_visual_archive.as_ref())
                    .unwrap()
                    .unwrap();
            let prepared_b =
                prepare_receiving_terrain_visual(&b, decoded_b.terrain_visual_archive.as_ref())
                    .unwrap()
                    .unwrap();
            use crate::save_load::snapshot::TerrainHeightSnapshot;
            assert!(matches!(decoded_a.snapshot.terrain.heights, TerrainHeightSnapshot::Raw(ref grid) if grid.samples == [40; 4]));
            assert!(matches!(decoded_b.snapshot.terrain.heights, TerrainHeightSnapshot::Raw(ref grid) if grid.samples == [90; 4]));
            assert!(prepared_a.grid().enabled);
            assert!(!prepared_b.grid().enabled);
            assert_eq!(prepared_a.scorches(), None);
            assert_eq!(prepared_b.scorches(), None);
            let mut receiving_a = world(1, true);
            let mut receiving_b = world(2, false);
            // Snapshot-only APIs have explicit absence; decode B cannot donate its
            // TerrainVisual to the subsequent restore of A.
            manager
                .restore_game_snapshot(&decoded_a.snapshot, &mut receiving_a)
                .unwrap();
            assert_eq!(
                receiving_a
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[40; 4]
            );
            manager
                .restore_game_snapshot(&decoded_b.snapshot, &mut receiving_b)
                .unwrap();
            assert_eq!(
                receiving_b
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[90; 4]
            );
            admit_receiving_terrain_visual(&mut receiving_b, &prepared_b).unwrap();
            admit_receiving_terrain_visual(&mut receiving_a, &prepared_a).unwrap();
            assert_eq!(
                receiving_a
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[40; 4]
            );
            assert!(
                receiving_a
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .regions().water_grid_state()
                    .enabled
            );
            assert_eq!(
                receiving_b
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[90; 4]
            );
            assert!(
                !receiving_b
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .regions().water_grid_state()
                    .enabled
            );
            assert_eq!(
                gamelogic::system::engine_stores::active_services().terrain().clone()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[200; 4]
            );
        },
    );
}

#[test]
fn prepared_terrain_candidate_changes_no_native_scorches_until_explicit_commit() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "prepared_terrain_candidate_changes_no_native_scorches_until_explicit_commit",
        || {
            use game_client::terrain::{TreeRandom, scorch_mesh::ScorchMark};
            use game_client::terrain::terrain_visual::TerrainVisualImpl;

            struct NoTreeDraws;
            impl TreeRandom for NoTreeDraws {
                fn int_range(&mut self, _: i32, _: i32) -> i32 {
                    panic!("empty tree archive drew an integer");
                }
                fn real_range(&mut self, _: f32, _: f32) -> f32 {
                    panic!("empty tree archive drew a real");
                }
            }

            let mut visual = TerrainVisualImpl::new();
            visual.add_scorch([700., 800., 9.], 18., 1);
            let before = visual.scorch_marks().to_vec();
            assert_eq!(before.len(), 1);
            let source = world(40, true);
            let receiving = world(90, true);
            let mark = ScorchMark {
                location: [10., 20., 3.],
                radius: 5.,
                scorch_type: 2,
            };
            let archive = capture_receiving_terrain_visual_archive(
                &source,
                None,
                Some(&[mark]),
                Vec::new(),
            )
            .unwrap();
            let mut invalid = archive.clone();
            invalid.water_cells.push(
                generals_game_domain::terrain::WaterGridCellSnapshot {
                    x: 99,
                    y: 99,
                    height_delta: 1.0,
                    velocity: 0.0,
                    status: 0,
                    preferred_height: 0,
                },
            );
            assert!(prepare_receiving_terrain_visual(&receiving, Some(&invalid)).is_err());
            assert_eq!(visual.scorch_marks(), before);
            assert_eq!(
                receiving
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[90; 4]
            );
            let prepared = prepare_receiving_terrain_visual(&receiving, Some(&archive))
                .unwrap()
                .unwrap();
            assert_eq!(
                visual.scorch_marks(),
                before,
                "successful candidate decode is also effect-free"
            );
            visual.apply_saved_terrain_visual(&prepared, &mut NoTreeDraws);
            assert_eq!(visual.scorch_marks(), [mark]);
            let no_native = capture_receiving_terrain_visual_archive(&source, None, None, Vec::new())
                .unwrap();
            let prepared = prepare_receiving_terrain_visual(&receiving, Some(&no_native))
                .unwrap()
                .unwrap();
            visual.apply_saved_terrain_visual(&prepared, &mut NoTreeDraws);
            assert_eq!(
                visual.scorch_marks(),
                [mark],
                "omitting scorches preserves the receiving overlay"
            );
        },
    );
}

fn file_backed_world(path: &std::path::Path, raw: u8) -> GameLogic {
    file_backed_world_with_ini(path, raw, None)
}

fn file_backed_world_with_ini(path: &std::path::Path, raw: u8, ini: Option<&str>) -> GameLogic {
    let mut map = game_engine::common::system::DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [4, 4, 0, 16] {
        map.write_int(value);
    }
    for _ in 0..16 {
        map.write_byte(raw);
    }
    map.close_data_chunk();
    map.open_data_chunk("SidesList", 2);
    map.write_int(0);
    map.write_int(0);
    map.close_data_chunk();
    std::fs::write(path, map.into_ckmp_bytes()).unwrap();
    let mut owner = GameLogic::new();
    owner.admit_object_ini_sources(ini.into_iter().map(|source| ("map_intent.ini".into(), source.into()))).unwrap();
    owner.start_new_game_for_restore(crate::game_logic::GameMode::SinglePlayer).unwrap();
    assert!(owner.load_map(path.to_str().unwrap()));
    owner
}
#[test]
fn archive_map_intent_is_owned_and_missing_authored_map_preserves_same_id_worlds() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "archive_map_intent_is_owned_and_missing_authored_map_preserves_same_id_worlds",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path().join("saves"));
            manager.init().unwrap();
            let map_path = directory.path().join("unavailable.map");
            let ini = "Object MapIntentOwner\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n";
            let mut authored = file_backed_world_with_ini(&map_path, 40, Some(ini));
            let mut receiver = world(90, true);
            receiver.admit_object_ini_sources([("map_intent.ini".into(), ini.into())]).unwrap();
            authored.set_next_object_id_for_restore(ObjectId(100000));
            receiver.set_next_object_id_for_restore(ObjectId(100000));
            let authored_id = authored.create_object("MapIntentOwner", Team::GLA, Vec3::ZERO).unwrap();
            let receiver_id = receiver.create_object("MapIntentOwner", Team::GLA, Vec3::ZERO).unwrap();
            assert_eq!(authored_id, receiver_id);
            let mut info = fixture_save_info();
            info.map_name = map_path.to_string_lossy().into_owned();
            let mapless = world(17, false);
            manager.save_game("mapless", &mapless, &info).unwrap();
            manager.save_game("missing", &authored, &info).unwrap();
            let slot = manager.get_save_path("missing");
            let playable = std::fs::read(&slot).unwrap();
            std::fs::remove_file(&map_path).unwrap();
            assert!(manager.save_game("missing", &authored, &info).is_err());
            assert_eq!(std::fs::read(&slot).unwrap(), playable);
            // An externally damaged archive can still lack an authored map.
            // Its admission must fail without replacing the live receiver.
            rewrite_versioned_save_archive(&slot, |archive| {
                archive.map.as_mut().unwrap().map_bytes.clear();
            });
            assert_eq!(manager.load_game_snapshot("mapless").unwrap().map_admission_intent, MapAdmissionIntent::Mapless);
            assert_eq!(manager.load_game_snapshot("missing").unwrap().map_admission_intent, MapAdmissionIntent::Authored);
            assert!(manager.load_game("missing", &mut receiver).is_err());
            assert!(receiver.host_object(receiver_id).is_some());
            assert!(authored.host_object(authored_id).is_some());
            assert_eq!(receiver.services.world_services.terrain().read().unwrap().logic_height_map_bytes(), &[90; 4]);
            assert_eq!(authored.services.world_services.terrain().read().unwrap().logic_height_map_bytes(), &[40; 16]);
            let mut mapless_receiver = GameLogic::new();
            mapless_receiver.admit_object_ini_sources(std::iter::empty()).unwrap();
            manager.load_game("mapless", &mut mapless_receiver).unwrap();
            assert_eq!(mapless_receiver.services.world_services.terrain().read().unwrap().logic_height_map_bytes(), &[17; 4]);
            assert!(receiver.host_object(receiver_id).is_some());
            assert!(authored.host_object(authored_id).is_some());
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn rejected_and_parallel_same_name_maps_cannot_change_the_next_save() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "rejected_and_parallel_same_name_maps_cannot_change_the_next_save",
        || {
            let root = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(root.path().join("saves"));
            let info = fixture_save_info();
            let save_map = |manager: &mut SaveFileManager, slot, height| {
                let folder = root.path().join(slot);
                std::fs::create_dir(&folder).unwrap();
                let path = folder.join("Same.map");
                let world = file_backed_world(&path, height);
                manager.save_game(slot, &world, &info).unwrap();
                std::fs::read(path).unwrap()
            };
            let first = save_map(&mut manager, "first", 40);
            let second = save_map(&mut manager, "second", 90);
            let mut running = GameLogic::new();
            running
                .admit_object_ini_sources(std::iter::empty())
                .unwrap();
            let restored = manager.load_game("first", &mut running).unwrap();
            let live_path = Path::new(&restored.map_name);
            assert_eq!(std::fs::read(live_path).unwrap(), first);

            // Decoding and extracting the candidate map succeeds. The later
            // audio validation rejects the candidate before it can be installed.
            let broken = manager.get_save_path("broken");
            std::fs::copy(manager.get_save_path("second"), &broken).unwrap();
            rewrite_versioned_save_archive(&broken, |archive| {
                archive.snapshot.audio_policy.policy.volumes.sound = f32::NAN;
            });
            assert!(manager.load_game("broken", &mut running).is_err());
            assert_eq!(running.get_current_map_name(), restored.map_name);
            assert_eq!(std::fs::read(live_path).unwrap(), first);

            let peer = manager.load_game_snapshot("second").unwrap();
            let peer_path = Path::new(&peer.save_info.map_name);
            assert_ne!(live_path, peer_path);
            assert_eq!(std::fs::read(peer_path).unwrap(), second);
            manager.save_game("again", &running, &info).unwrap();
            let resaved = SaveFileManager::read_archive(&manager.get_save_path("again")).unwrap();
            assert_eq!(resaved.map.unwrap().map_bytes, first);
            assert_eq!(std::fs::read(peer_path).unwrap(), second);
        },
    );
}

#[test]
fn direct_archive_load_stages_actual_saved_map_for_fresh_and_foreign_receivers() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "direct_archive_load_stages_actual_saved_map_for_fresh_and_foreign_receivers",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path());
            manager.init().unwrap();
            let source = file_backed_world(&directory.path().join("receiving_a.map"), 40);
            let mut info = fixture_save_info();
            info.map_name = source.get_current_map_name().to_owned();
            manager.save_game("actual_terrain", &source, &info).unwrap();
            let mut fresh = GameLogic::new();
            fresh.admit_object_ini_sources(std::iter::empty()).unwrap();
            let (_, terrain) = manager
                .load_game_with_terrain_visual("actual_terrain", &mut fresh)
                .unwrap();
            assert!(terrain.is_some());
            assert_eq!(
                fresh
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[40; 16]
            );
            let mut foreign = file_backed_world(&directory.path().join("receiving_b.map"), 90);
            foreign
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .regions_mut().water_grid_state_mut()
                .enabled = true;
            manager.load_game("actual_terrain", &mut foreign).unwrap();
            assert_eq!(
                foreign
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .logic_height_map_bytes(),
                &[40; 16]
            );
            assert!(
                !foreign
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .regions().water_grid_state()
                    .enabled
            );
        },
    );
}

#[test]
fn direct_archive_bad_terrain_companion_preserves_running_foreign_world() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "direct_archive_bad_terrain_companion_preserves_running_foreign_world",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path());
            manager.init().unwrap();
            let source = file_backed_world(&directory.path().join("source.map"), 40);
            let mut info = fixture_save_info();
            info.map_name = source.get_current_map_name().to_owned();
            let snapshot = SnapshotBuilder::new()
                .create_world_snapshot(&source)
                .unwrap();
            let mut archive =
                capture_receiving_terrain_visual_archive(&source, None, None, Vec::new()).unwrap();
            archive.water_cells.push(
                generals_game_domain::terrain::WaterGridCellSnapshot {
                    x: 0,
                    y: 0,
                    height_delta: 1.0,
                    velocity: 0.0,
                    status: 0,
                    preferred_height: 0,
                },
            );
            let map_source = SaveMapSource::capture(&source, &mut info).unwrap();
            manager
                .save_to_file(
                    &manager.get_save_path("invalid_tail"),
                    &snapshot,
                    &info,
                    None,
                    Some(&archive),
                    None,
                    SAVED_GAME_MODE_SINGLE_PLAYER,
                    &game_engine::System::CampaignManagerXferState::default(),
                    map_source,
                )
                .unwrap();
            let mut running = file_backed_world(&directory.path().join("foreign.map"), 90);
            running
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .regions_mut().water_grid_state_mut()
                .enabled = true;
            let map = running.get_current_map_name().to_owned();
            let revision = running
                .services.world_services
                .terrain()
                .read()
                .unwrap()
                .height_revision();
            game_client::terrain::terrain_visual::init_terrain_visual().unwrap();
            {
                let mut visual =
                    game_client::terrain::terrain_visual::get_terrain_visual().unwrap();
                visual.as_mut().unwrap().enable_water_grid(true);
            }
            let scorch_marks = || {
                let mut visual =
                    game_client::terrain::terrain_visual::get_terrain_visual().unwrap();
                visual.as_mut().unwrap().scorches_mut().marks().to_vec()
            };
            let native = scorch_marks();
            let error = manager
                .load_game("invalid_tail", &mut running)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("water grid"),
                "unexpected invalid-tail error: {error}"
            );
            assert_eq!(running.get_current_map_name(), map);
            let terrain = running.services.world_services.terrain().read().unwrap();
            assert_eq!(terrain.logic_height_map_bytes(), &[90; 16]);
            assert_eq!(terrain.height_revision(), revision);
            assert!(terrain.regions().water_grid_state().enabled);
            assert_eq!(scorch_marks(), native);
            assert!(
                game_client::terrain::terrain_visual::get_terrain_visual()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .water_grid_enabled(),
                "failed candidate map configuration cannot disable the running native water"
            );
        },
    );
}

#[path = "terrain_mapless.rs"]
mod mapless;
