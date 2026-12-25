//! Actual current named-chunk save routes.

mod camera_continuation;
mod camera_ownership;
mod client_candidate;
mod control_group_ownership;
#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
mod mission_checkpoint;
mod particle_candidate;
mod particle_capture_failure;
mod saved_power_first_frame;
mod script_candidate;
mod stealth_continuation;
mod terrain_candidate;
mod world_continuations;

use generals_sim::object::locomotor::FinalPosition;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use super::*;
use generals_sim::object::lifetime::LifecycleDeadline;
use crate::game_logic::{
    HackerDisableChannelPhase, HackerDisableChannelState, KindOf, ObjectId, Player,
    SupplyTruckState, Team, ThingTemplate,
};
use glam::Vec3;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture_save_info() -> SaveGameInfo {
    SaveGameInfo {
        pristine_map_name: None,
        filename: "legacy_fixture".to_string(),
        display_name: "Legacy production fixture".to_string(),
        description: "v1 bincode production payload".to_string(),
        map_name: "LegacyMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: UNIX_EPOCH,
        game_version: "test".to_string(),
        play_time: std::time::Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn challenge_checkpoint_preserves_typed_lobby_record() {
    use game_engine::System::{CampaignManagerXferState, ChallengeGameInfoXfer, ChallengeSlotXfer};

    let root = tempfile::tempdir().expect("checkpoint directory");
    let manager = SaveFileManager::with_save_directory(root.path().to_path_buf());
    let mut lobby = ChallengeGameInfoXfer {
        preorder_mask: 0x1234_5678,
        crc_interval: 77,
        in_game: true,
        game_id: -17,
        map_name: "Maps/Challenge/Challenge.map".into(),
        map_crc: 91,
        map_size: 123,
        map_mask: -2,
        seed: -3,
        superweapon_restriction: 1,
        starting_cash: 50_000,
        ..Default::default()
    };
    lobby.slots[0] = ChallengeSlotXfer {
        state: 5,
        name: "AΩ".into(),
        is_accepted: true,
        is_muted: false,
        color: 3,
        start_pos: 2,
        player_template: 6,
        team_number: -1,
        orig_color: 4,
        orig_start_pos: -1,
        orig_player_template: -1,
    };
    lobby.slots[7].name = "Peer".into();
    lobby.slots[7].is_muted = true;
    let state = CampaignManagerXferState {
        campaign: "Challenge".into(),
        campaign_label: "Generals Challenge".into(),
        mission: "ChallengeFixture".into(),
        mission_number: Some(3),
        rank_points: 40,
        difficulty: 2,
        is_challenge: true,
        challenge_info: Some(lobby),
        generals_template: 6,
    };

    let (path, saved) = manager.save_campaign_checkpoint(
        "Maps/Challenge/Challenge.map",
        "Challenge checkpoint",
        &state,
    );
    saved.expect("write the typed campaign archive");
    assert_eq!(path, manager.get_save_path("00000000"));
    let restored = manager
        .read_campaign_state("00000000")
        .expect("decode the saved campaign");
    assert_eq!(restored.campaign, state.campaign);
    assert_eq!(restored.campaign_label, state.campaign_label);
    assert_eq!(restored.mission, state.mission);
    assert_eq!(restored.mission_number, state.mission_number);
    assert_eq!(restored.rank_points, state.rank_points);
    assert_eq!(restored.difficulty, state.difficulty);
    assert!(restored.is_challenge);
    assert_eq!(restored.challenge_info, state.challenge_info);
    assert_eq!(restored.generals_template, state.generals_template);
}

fn unique_fixture_directory() -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "generalsrust-legacy-production-{}-{nonce}",
        std::process::id()
    ))
}

fn decode_versioned_archive(bytes: &[u8]) -> SaveArchive {
    decode_versioned_save_archive(bytes).expect("decode versioned test archive")
}

fn encode_versioned_archive(archive: &SaveArchive) -> Vec<u8> {
    encode_existing_save(archive).expect("encode mutated versioned test archive")
}

fn encode_snapshot_archive(snapshot: &WorldSnapshot, save_info: &SaveGameInfo) -> Vec<u8> {
    encode_versioned_save_archive(&SaveArchiveRef {
        save_info,
        snapshot,
        campaign_state: Some(&game_engine::System::CampaignManagerXferState::default()),
        map_admission_intent: MapAdmissionIntent::Authored,
        saved_game_mode: Some(SAVED_GAME_MODE_SINGLE_PLAYER),
        game_client_archive: None,
        terrain_visual_archive: None,
        particle_system_archive: None,
        map: None,
    })
    .expect("encode snapshot test archive")
}

#[cfg(target_os = "macos")]
#[test]
fn archive_decoder_fits_a_constrained_native_stack() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "archive_decoder_fits_a_constrained_native_stack",
        || {
            let bytes = encode_snapshot_archive(&WorldSnapshot::default(), &fixture_save_info());
            let frame = std::thread::Builder::new()
                .stack_size(768 * 1024)
                .spawn(move || {
                    decode_versioned_save_archive(&bytes)
                        .unwrap()
                        .snapshot
                        .frame_number
                })
                .expect("spawn constrained archive decoder")
                .join()
                .expect("decode on constrained stack");
            assert_eq!(frame, 0);
        },
    );
}

#[test]
fn save_slot_path_uses_the_saved_games_directory_and_extension() {
    let manager = SaveFileManager::new();
    let save_path = manager.get_save_path("test_save");
    assert_eq!(
        save_path.file_stem().and_then(std::ffi::OsStr::to_str),
        Some("test_save")
    );
    assert_eq!(
        save_path.extension().and_then(std::ffi::OsStr::to_str),
        Some(SAVE_EXTENSION)
    );
    assert_eq!(save_path.parent(), Some(manager.save_directory.as_path()));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn rename_updates_both_save_labels_and_keeps_the_slot_time_and_preview() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let path = manager.get_save_path("00000001");
    let info = fixture_save_info();
    let original = encode_snapshot_archive(&WorldSnapshot::default(), &info);
    std::fs::write(&path, &original).unwrap();
    let preview = crate::cnc_game_engine::save_preview::image_path(&path, info.save_date);
    let metadata = path.with_extension("preview.json");
    let payload = serde_json::to_vec(&serde_json::json!({
        "save_date": info.save_date,
        "preview": { "elapsed_seconds": 17, "mode": "Skirmish", "faction": "USA" }
    })).unwrap();
    std::fs::write(&preview, b"thumbnail").unwrap();
    std::fs::write(&metadata, &payload).unwrap();

    assert!(manager.rename_save("../00000001", "Outside").is_err());
    for invalid in [" ", "two\nlines", &"é".repeat(65)] {
        assert!(manager.rename_save("00000001", invalid).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), original);

    manager.rename_save("00000001", "  São Paulo  ").unwrap();
    let rows = manager.list_saves().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].filename, "00000001");
    assert_eq!(rows[0].save_info.description, "São Paulo");
    assert_eq!(rows[0].save_info.save_date, info.save_date);
    #[cfg(feature = "game_client")]
    assert_eq!(popup_save_load_entries(&rows)[0].description, "São Paulo");
    let mut archive = SaveFileManager::read_archive(&path).unwrap();
    assert_eq!(archive.save_info.display_name, "São Paulo");
    assert_eq!(archive.save_info.description, "São Paulo");
    archive.save_info = info;
    assert_eq!(encode_versioned_archive(&archive), original);
    assert_eq!(std::fs::read(&preview).unwrap(), b"thumbnail");
    assert_eq!(std::fs::read(&metadata).unwrap(), payload);
    let capture = crate::cnc_game_engine::save_preview::read(&path, &rows[0].save_info).unwrap();
    assert_eq!(capture.image.as_deref(), Some(preview.as_path()));
    assert_eq!(capture.elapsed_seconds, 17);

    manager.delete_existing_save("00000001").unwrap();
    assert!(!path.exists() && !preview.exists() && !metadata.exists());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn failed_rename_leaves_a_damaged_slot_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let path = manager.get_save_path("damaged");
    std::fs::write(&path, b"broken save").unwrap();
    assert!(manager.rename_save("damaged", "New title").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"broken save");
}

#[test]
fn save_list_sorts_version_zero_slots_and_ignores_slots_without_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let snapshot = WorldSnapshot::default();
    let mut info = fixture_save_info();
    info.pristine_map_name = Some("Maps/Example/Example.map".into());
    let older = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(manager.get_save_path("older"), &older).unwrap();
    let payload = generals_save::decompress_payload(&older).unwrap();
    let compressed = zstd::bulk::compress(&payload, generals_save::ZSTD_LEVEL).unwrap();
    let without_metadata = generals_save::frame_compressed(payload.len(), &compressed);
    std::fs::write(manager.get_save_path("no-metadata"), without_metadata).unwrap();
    assert!(manager.get_save_info("no-metadata").is_err());

    info.save_date += std::time::Duration::from_secs(60);
    let current = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(manager.get_save_path("newer"), current).unwrap();

    let saves = manager.list_saves().unwrap();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0].filename, "newer");
    assert_eq!(saves[1].filename, "older");
    for slot in saves {
        assert_eq!(
            slot.save_info.pristine_map_name.as_deref(),
            info.pristine_map_name.as_deref()
        );
        assert_eq!(slot.save_info.description, info.description);
    }
}

#[test]
fn oversized_slots_are_rejected_without_removing_scratch_maps() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let scratch = directory.path().join("in-use.map");
    std::fs::write(&scratch, b"current map").unwrap();
    let mut file = File::create(manager.get_save_path("oversized")).unwrap();
    file.write_all(&generals_save::frame_compressed(4, &[]))
        .unwrap();
    file.set_len(128 * 1024).unwrap();
    drop(file);

    assert!(matches!(
        manager.load_game_snapshot("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert!(matches!(
        manager.get_save_info("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert!(matches!(
        manager.read_campaign_state("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert_eq!(std::fs::read(scratch).unwrap(), b"current map");
}

#[test]
fn extensionless_map_source_round_trips_with_a_valid_scratch_name() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("Extensionless Map");
    std::fs::write(&source, b"map fixture").unwrap();
    let save_dir = directory.path().join("slots");
    let mut manager = SaveFileManager::with_save_directory(&save_dir);
    manager.init().unwrap();
    let mut info = fixture_save_info();
    info.map_name = source.to_string_lossy().into_owned();

    manager
        .save_game("candidate", &GameLogic::new(), &info)
        .unwrap();
    let stale_scratch = save_dir.join("stale.MAP");
    std::fs::write(&stale_scratch, b"previous map fixture").unwrap();
    let slot = manager.get_save_path("candidate");
    let original_slot = std::fs::read(&slot).unwrap();

    let decoded = manager.load_game_snapshot("candidate").unwrap();

    let scratch = save_dir.join("embedded.map");
    assert_eq!(Path::new(&decoded.save_info.map_name), scratch);
    assert_eq!(std::fs::read(scratch).unwrap(), b"map fixture");
    assert!(!stale_scratch.exists());
    assert_eq!(std::fs::read(slot).unwrap(), original_slot);
}

#[test]
fn archive_cannot_extract_its_map_over_another_save() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    manager
        .save_game("candidate", &GameLogic::new(), &fixture_save_info())
        .unwrap();
    let other = manager.get_save_path("other");
    std::fs::write(&other, b"existing save").unwrap();
    rewrite_versioned_save_archive(&manager.get_save_path("candidate"), |archive| {
        let map = archive.map.as_mut().unwrap();
        map.save_game_map = "Save\\other.sav".into();
        map.map_bytes = b"embedded map".to_vec();
    });

    assert!(matches!(
        manager.load_game_snapshot("candidate"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert_eq!(std::fs::read(other).unwrap(), b"existing save");
}

#[test]
fn archives_from_unknown_formats_are_refused() {
    let valid = encode_snapshot_archive(&WorldSnapshot::default(), &fixture_save_info());
    for unsupported in [0_u32, generals_save::MIN_SUPPORTED_FORMAT_VERSION - 1, generals_save::FORMAT_VERSION + 1, u32::MAX] {
        let mut wrong_version = valid.clone();
        wrong_version[8..12].copy_from_slice(&unsupported.to_le_bytes());
        assert!(matches!(
            decode_versioned_save_archive(&wrong_version),
            Err(SaveLoadError::VersionMismatch {
                expected,
                actual,
            }) if expected == generals_save::FORMAT_VERSION && actual == unsupported
        ));
    }
}

#[test]
fn default_save_directory_is_user_data_save_like_popup() {
    let host = SaveLoadManager::default_save_directory();
    let popup = crate::subsystem_manager::resolve_save_directory();
    assert_eq!(
        host, popup,
        "host SaveFileManager and Popup TheGameState must share UserData/Save"
    );
    assert_eq!(host.file_name().and_then(|s| s.to_str()), Some("Save"));
    let manager = SaveFileManager::new();
    assert_eq!(manager.save_directory(), host.as_path());
}

#[test]
fn host_save_kind_survives_listing_and_versioned_archive_decode() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    let world = GameLogic::new();
    for (filename, save_type) in [
        ("ordinary", SaveFileType::Normal),
        ("quick", SaveFileType::QuickSave),
        ("automatic", SaveFileType::AutoSave),
    ] {
        let info = SaveGameInfo {
            save_type,
            ..fixture_save_info()
        };
        manager.save_game(filename, &world, &info).unwrap();

        let data = std::fs::read(manager.get_save_path(filename)).unwrap();
        assert_eq!(
            &data[..VERSIONED_SAVE_MAGIC.len()],
            VERSIONED_SAVE_MAGIC,
            "production saves use the versioned serde container"
        );

        let reported = manager
            .list_saves()
            .unwrap()
            .into_iter()
            .find(|save| save.filename == filename)
            .unwrap();
        assert_eq!(reported.save_info.save_type, save_type);
        let loaded = manager.load_game_snapshot(filename).unwrap();
        assert_eq!(loaded.save_info.save_type, save_type);
    }
}

#[test]
fn mission_save_round_trip_does_not_restore_or_require_gameplay_cash() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mission_save_round_trip_does_not_restore_or_require_gameplay_cash",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path());
            manager.init().unwrap();
            let source = GameLogic::new();
            let mut info = fixture_save_info();
            info.save_type = SaveFileType::Mission;
            info.filename = "cash_mission".into();
            manager.save_game("cash_mission", &source, &info).unwrap();
            let bytes = std::fs::read(manager.get_save_path("cash_mission")).unwrap();
            assert_eq!(
                &bytes[..VERSIONED_SAVE_MAGIC.len()],
                VERSIONED_SAVE_MAGIC,
                "mission checkpoints use the same versioned archive container"
            );
            let mut receiving = GameLogic::new();
            let mut player = Player::new(3, Team::USA, "Existing match", true);
            player.resources.supplies = 987;
            receiving.add_player(player);
            let restored = manager.load_game("cash_mission", &mut receiving).unwrap();
            assert_eq!(restored.save_type, SaveFileType::Mission);
            assert_eq!(receiving.get_players().len(), 1);
            assert_eq!(receiving.get_player(3).unwrap().resources.supplies, 987);
        },
    );
}

#[test]
fn carpet_bomb_archive_round_trip_uses_typed_cbpd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.carpet_bomb_flight_reg.deliveries.push(
        crate::game_logic::host_carpet_bomb_flight::CarpetBombTransportDelivery::new(
            11,
            7,
            Team::USA,
            Vec3::new(120.0, 0.0, 40.0),
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::America,
            vec![101],
        ),
    );
    source.carpet_bomb_flight_reg.transports_spawned = 1;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.carpet_bomb.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.carpet_bomb,
        snapshot.lifecycle_records.carpet_bomb
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let drops = &receiving.carpet_bomb_flight_reg.deliveries;
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].transport_id, 11);
    assert_eq!(drops[0].target, Vec3::new(120.0, 0.0, 40.0));
}

#[test]
fn neutron_slow_death_archive_round_trip_uses_typed_nmsd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source
        .special_power_strikes_mut()
        .spawn_neutron_slow_death_field(
            crate::game_logic::ObjectId(4),
            Team::USA,
            Vec3::new(10.0, 0.0, 8.0),
            20,
            1,
        );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.neutron_slow_death.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.neutron_slow_death,
        snapshot.lifecycle_records.neutron_slow_death
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let fields = receiving
        .special_power_strikes()
        .neutron_slow_death_fields();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].activation_frame, 20);
    assert!(fields[0].activated);
}

#[test]
fn subdual_archive_round_trip_uses_typed_subd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "SubdualOwner".into(),
        crate::game_logic::ThingTemplate::new("SubdualOwner"),
    );
    source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().subdual_damage = 20.0;
    source.host_object_mut(id).unwrap().subdual_heal_countdown = 8;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.objects[&id].subdual.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&id].subdual,
        snapshot.objects[&id].subdual
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.templates = source.templates.clone();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let object = receiving.host_object(id).unwrap();
    assert_eq!(object.subdual_damage, 20.0);
    assert_eq!(object.subdual_heal_countdown, 8);
}

#[test]
fn supply_drop_archive_round_trip_uses_typed_oclt_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.supply_drop_zones.set_next_drop(ObjectId(7), 3630);
    source.supply_drop_zones.flights_started = 2;
    source.supply_drop_zones.cash_total = 1500;
    source.supply_drop_zones.supply_lines_boost_cash_total = 150;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.supply_drops.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.supply_drops,
        snapshot.lifecycle_records.supply_drops
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(
        receiving.supply_drop_zones.peek_next_drop(ObjectId(7)),
        Some(3630)
    );
    assert_eq!(receiving.supply_drop_zones.flights_started(), 2);
    assert_eq!(receiving.supply_drop_zones.cash_total(), 1500);
    assert_eq!(
        receiving.supply_drop_zones.supply_lines_boost_cash_total(),
        150
    );
}

#[test]
fn archive_restores_ordered_player_supply_registrations() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Supply owner", true));
    let player = source.get_player_mut(0).unwrap();
    let centers = [ObjectId(202), ObjectId(84)];
    let warehouses = [ObjectId(301), ObjectId(101)];
    for id in centers {
        player.add_supply_center(id);
    }
    for id in warehouses {
        player.add_supply_warehouse(id);
    }
    // Native construction callbacks can report a registration twice.
    player.add_supply_center(centers[0]);
    player.add_supply_warehouse(warehouses[0]);
    // The saved ordered list can already contain repeated registrations.
    player.resource_gathering.add_supply_warehouse(warehouses[0]);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let archive = encode_snapshot_archive(&saved, &fixture_save_info());
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &fixture_save_info()),
        archive
    );

    let mut peer = GameLogic::new();
    peer.add_player(Player::new(0, Team::USA, "Peer supply owner", true));
    let peer_player = peer.get_player_mut(0).unwrap();
    peer_player.add_supply_center(centers[1]);
    peer_player.add_supply_warehouse(ObjectId(404));

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "Supply owner", true));
    let player = receiving.get_player_mut(0).unwrap();
    player.add_supply_center(ObjectId(901));
    player.add_supply_warehouse(ObjectId(802));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();

    // C++ ResourceGatheringManager::xfer transfers ordered ObjectIDs. Missing
    // Objects are culled during dock lookup, so loading alone keeps the IDs.
    let restored = &receiving.get_player(0).unwrap().resource_gathering;
    assert_eq!(restored.get_supply_centers(), centers);
    assert_eq!(
        restored.get_supply_warehouses(),
        &[warehouses[0], warehouses[1], warehouses[0]]
    );
    let peer = &peer.get_player(0).unwrap().resource_gathering;
    assert_eq!(peer.get_supply_centers(), &[centers[1]]);
    assert_eq!(peer.get_supply_warehouses(), &[ObjectId(404)]);
}

#[test]
fn archive_restores_player_radar_defeat_state_and_cost_modifiers() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Radar owner", true));
    let player = source.get_player_mut(0).unwrap();
    player.radar_count = 1;
    player.disable_proof_radar_count = -1;
    player.radar_disabled = true;
    player.is_alive = false;
    assert!(player.has_radar());
    let mask = game_engine::common::system::kind_of::KindOfMask::STRUCTURE.bits();
    player.add_authored_kind_of_production_cost_change(mask, -0.25);
    player.add_authored_kind_of_production_cost_change(mask, -0.25);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let archive = encode_snapshot_archive(&saved, &fixture_save_info());
    let decoded = decode_versioned_archive(&archive);
    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "Radar owner", true));
    let old = receiving.get_player_mut(0).unwrap();
    old.radar_count = 7;
    old.disable_proof_radar_count = 5;
    old.add_authored_kind_of_production_cost_change(mask, -0.50);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();

    let restored = receiving.get_player(0).unwrap();
    assert_eq!(restored.radar_count, 1);
    assert_eq!(restored.disable_proof_radar_count, -1);
    assert!(restored.radar_disabled);
    assert!(!restored.is_alive);
    assert!(restored.has_radar());
    assert_eq!(restored.kind_of_production_cost_changes.len(), 1);
    let change = &restored.kind_of_production_cost_changes[0];
    assert_eq!(change.kind_of_bits, mask);
    assert_eq!(change.ref_count, 2);
    assert_eq!(restored.production_cost_factor_for_kindof_mask(mask), 0.75);
}

#[test]
fn player_general_name_archive_round_trip_preserves_player_owner() {
    let mut source = GameLogic::new();
    source.add_player(crate::game_logic::Player::new(
        0,
        crate::game_logic::Team::USA,
        "USA",
        true,
    ));
    source.get_player_mut(0).unwrap().general_name = "将軍".into();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(snapshot.players[0].general_name, "将軍");

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.players[0].general_name,
        snapshot.players[0].general_name
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.get_player(0).unwrap().general_name, "将軍");
}

#[test]
fn point_defense_archive_restores_exact_slots_on_its_object() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "PointDefenseOwner".into(),
        crate::game_logic::ThingTemplate::new("PointDefenseOwner"),
    );
    source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("PointDefenseOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    use generals_sim::combat::point_defense::PointDefenseState;
    let modules = vec![
        PointDefenseState {
            target: Some(ObjectId(99)),
            in_range: true,
            next_scan: 4,
            next_shot: 17,
        },
        PointDefenseState {
            next_shot: 31,
            ..Default::default()
        },
    ];
    source.objects.replace_point_defense_states(id, modules.clone());
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(snapshot.objects[&id].point_defense, modules);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&id].point_defense,
        modules
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.templates = source.templates.clone();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.objects.point_defense_states(id), modules);

    let mut modified = decoded.snapshot;
    modified.objects.get_mut(&id).unwrap().point_defense[0].target = Some(ObjectId(0));
    assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&modified).is_err());
    assert!(builder.restore_from_snapshot(&modified, &mut receiving).is_err());
    assert_eq!(receiving.objects.point_defense_states(id), modules);

    modified.objects.get_mut(&id).unwrap().point_defense.clear();
    builder.restore_from_snapshot(&modified, &mut receiving).unwrap();
    assert!(receiving.objects.point_defense_states(id).is_empty());
    assert_eq!(source.objects.point_defense_states(id), modules);
}

#[test]
fn money_crate_archive_round_trips_object_components_and_pickup_history() {
    let mut source = GameLogic::new();
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let mut picker = ThingTemplate::new("ArchiveCratePicker");
    picker.add_kind_of(KindOf::Infantry);
    source.templates.insert(picker.name.clone(), picker);
    source
        .create_object_for_player("ArchiveCratePicker", 0, Vec3::ZERO)
        .unwrap();
    let money = spawn_saved_crate(&mut source, "ArchiveMoneyCrate");
    let salvage = spawn_saved_crate(&mut source, "ArchiveSalvageCrate");
    source.host_money_crates.register_supply_drop_crate(money);
    source.host_money_crates.register_salvage_crate(salvage, 50);
    source.host_money_crates.pickups = 2;
    source.host_money_crates.cash_total = 300;
    source.host_money_crates.unit_pickups = 1;
    source.host_money_crates.building_pickups = 1;
    source.host_money_crates.supply_lines_boost_cash_total = 25;
    source.host_money_crates.record_money_pickup_anim(
        crate::game_logic::host_money_crate::HostMoneyPickUpAnim {
            template: "MoneyPickUp".into(),
            position: Vec3::new(1.0, 2.0, 3.0),
            display_time_seconds: 4.0,
            z_rise_per_second: 15.0,
            fades: true,
            spawn_frame: 9,
            crate_id: money,
            picker_id: ObjectId(7),
        },
    );
    source.host_money_crates.record_money_floating_text(
        crate::game_logic::host_money_crate::HostMoneyFloatingText {
            text: "+$250".into(),
            text_key: "GUI:AddCash".into(),
            position: Vec3::new(4.0, 5.0, 6.0),
            color_rgba: (0, 255, 0, 255),
            amount: 250,
            spawn_frame: 9,
            crate_id: money,
            picker_id: ObjectId(7),
        },
    );
    source.host_money_crates.record_above_terrain_unit_reject();
    source.host_money_crates.record_forbidden_kindof_reject();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.money_crate_pickup_history.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.money_crate_pickup_history,
        snapshot.lifecycle_records.money_crate_pickup_history
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    for id in [money, salvage] {
        assert_eq!(
            decoded.snapshot.objects[&id].money_crate.as_ref(),
            source.host_money_crates.get(id)
        );
    }

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    receiving
        .create_object_for_player("ArchiveCratePicker", 0, Vec3::ZERO)
        .unwrap();
    let replaced = spawn_saved_crate(&mut receiving, "ArchiveMoneyCrate");
    assert_eq!(replaced, money);
    receiving.host_money_crates.register_salvage_crate(replaced, 999);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.host_money_crates.crate_count(), 2);
    assert_eq!(receiving.host_money_crates.pickups, 2);
    assert_eq!(
        receiving.host_money_crates.get(money),
        source.host_money_crates.get(money)
    );
    assert_eq!(receiving.host_money_crates.cash_total, 300);
    assert_eq!(
        receiving
            .host_money_crates
            .get(salvage)
            .unwrap()
            .money_provided,
        50
    );
    assert_eq!(receiving.host_money_crates.unit_pickups, 1);
    assert_eq!(receiving.host_money_crates.building_pickups, 1);
    assert_eq!(
        receiving.host_money_crates.supply_lines_boost_cash_total,
        25
    );
    assert_eq!(
        receiving
            .host_money_crates
            .money_pickup_animation_history
            .len(),
        1
    );
    assert_eq!(
        receiving.host_money_crates.money_pickup_animation_history[0]
            .position
            .z
            .to_bits(),
        3.0f32.to_bits()
    );
    assert_eq!(receiving.host_money_crates.money_floating_texts.len(), 1);
    assert_eq!(
        receiving.host_money_crates.money_floating_texts[0].color_rgba,
        (0, 255, 0, 255)
    );
    assert_eq!(receiving.host_money_crates.above_terrain_unit_rejects, 1);
    assert_eq!(receiving.host_money_crates.forbidden_kindof_rejects, 1);

    let payout = receiving.host_money_crates.get(money).unwrap().money_provided;
    let starting_funds = receiving.get_player(0).unwrap().resources.supplies;
    receiving.update_money_crate_collides();
    assert_eq!(receiving.host_money_crates.pickups, 3);
    assert_eq!(receiving.host_money_crates.cash_total, 300 + payout);
    assert!(!receiving.host_money_crates.contains(money));
    assert!(receiving.host_money_crates.contains(salvage));
    receiving.update_money_crate_collides();
    assert_eq!(receiving.host_money_crates.cash_total, 300 + payout);
    assert_eq!(
        receiving.get_player(0).unwrap().resources.supplies,
        starting_funds + payout
    );
    assert!(source.host_money_crates.contains(money));
    assert_eq!(source.get_player(0).unwrap().resources.supplies, starting_funds);
    assert_eq!(source.host_money_crates.cash_total, 300);
}

fn spawn_saved_crate(world: &mut GameLogic, name: &str) -> ObjectId {
    use crate::game_logic::{KindOf, ThingTemplate};
    let mut template = ThingTemplate::new(name);
    template.add_kind_of(KindOf::Crate);
    world.templates.insert(name.into(), template);
    world.create_object(name, Team::Neutral, Vec3::ZERO).unwrap()
}

#[test]
fn money_crate_archive_rejects_invalid_component_before_restore() {
    let mut source = GameLogic::new();
    let id = spawn_saved_crate(&mut source, "ArchiveVeterancyCrate");
    source.host_money_crates.register_level_up_crate(id, 12.5, 1);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let state = snapshot.objects.get_mut(&id).unwrap().money_crate.as_mut().unwrap();
    state.veterancy_effect_range = f32::NAN;
    assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&snapshot).is_err());

    let mut receiving = GameLogic::new();
    let same_id = spawn_saved_crate(&mut receiving, "ArchiveVeterancyCrate");
    assert_eq!(same_id, id);
    receiving.host_money_crates.register_level_up_crate(same_id, 5.0, 2);
    assert!(builder.restore_from_snapshot(&snapshot, &mut receiving).is_err());
    let state = receiving.host_money_crates.get(same_id).unwrap();
    assert_eq!(state.veterancy_effect_range, 5.0);
    assert_eq!(state.veterancy_levels, 2);
}

#[test]
fn dynamic_shroud_archive_round_trip_uses_typed_dscr_without_legacy_frame() {
    let mut source = GameLogic::new();
    source
        .radar_scans
        .record_activation(crate::game_logic::host_radar_scan::HostRadarScan {
            id: 1,
            player_id: 1,
            player_mask: 2,
            location: Vec3::new(10.0, 0.0, 20.0),
            radius: 150.0,
            activate_frame: 50,
            expires_frame: 350,
            caster_id: Some(ObjectId(4)),
            fow_reveal_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 150.0,
        });
    source.spy_satellites.record_activation(
        crate::game_logic::host_spy_satellite::HostSpySatellite {
            id: 2,
            player_id: 1,
            player_mask: 2,
            location: Vec3::new(30.0, 0.0, 40.0),
            radius: 300.0,
            activate_frame: 60,
            expires_frame: 450,
            caster_id: Some(ObjectId(5)),
            fow_reveal_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 250.0,
        },
    );
    source
        .spy_drones
        .record_activation(crate::game_logic::host_spy_drone::HostSpyDrone {
            id: 3,
            player_id: 1,
            player_mask: 2,
            location: Vec3::new(50.0, 0.0, 60.0),
            radius: 125.0,
            activate_frame: 70,
            expires_frame: 520,
            caster_id: Some(ObjectId(6)),
            spawned_id: Some(ObjectId(8)),
            fow_reveal_ok: true,
            spawn_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            grow_index: 7,
            growing: true,
        });
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.dynamic_shroud.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.dynamic_shroud,
        snapshot.lifecycle_records.dynamic_shroud
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.radar_scans.active_count(), 1);
    let scan = &receiving.radar_scans.active_scans()[0];
    assert_eq!(scan.activate_frame, 50);
    assert_eq!(scan.expires_frame, 350);
    assert_eq!(scan.last_applied_radius.to_bits(), 150.0f32.to_bits());
    assert_eq!(receiving.spy_satellites.active_count(), 1);
    assert_eq!(
        receiving.spy_satellites.active_scans()[0]
            .last_applied_radius
            .to_bits(),
        250.0f32.to_bits()
    );
    let drone = receiving.spy_drones.last().unwrap();
    assert_eq!(drone.grow_index, 7);
    assert!(drone.growing);
    assert_eq!(drone.spawned_id, Some(ObjectId(8)));
}

#[test]
fn battle_plan_archive_round_trip_uses_typed_bppl_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "AmericaTankCrusader".to_string(),
        ThingTemplate::new("AmericaTankCrusader"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let tank_id = source
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(12.0, 0.0, 8.0))
        .expect("crusader");
    source.activate_battle_plan(
        0,
        crate::game_logic::host_strategy_center::HostBattlePlan::Bombardment,
        None,
    );
    {
        let tank = source.host_object_mut(tank_id).expect("tank");
        tank.weapon_bonus_battle_plan_bombardment = true;
        tank.battle_plan_sight_scalar_applied = 1.25;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.battle_plans.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.battle_plans,
        snapshot.lifecycle_records.battle_plans
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(
        receiving.battle_plans().active_plan_for_player(0),
        Some(crate::game_logic::host_strategy_center::HostBattlePlan::Bombardment)
    );
    let tank = receiving.host_object(tank_id).expect("restored tank");
    assert!(tank.weapon_bonus_battle_plan_bombardment);
    assert_eq!(
        tank.battle_plan_sight_scalar_applied.to_bits(),
        1.25f32.to_bits()
    );
}

#[test]
fn dock_queue_archive_round_trip_uses_typed_dckq_without_legacy_frame() {
    let mut source = GameLogic::new();
    let dock_id = ObjectId(9);
    let mut queue = generals_sim::docking::DockApproachQueue::new(2);
    queue.number_approach_position_bones = 1;
    queue.waiting_bones = vec![Vec3::new(1.5, -2.25, 4.0)];
    queue.owners = vec![Some(ObjectId(7)), None];
    queue.reached = vec![true, false];
    queue.wait_started.insert(ObjectId(7), 44);
    source.restore_host_dock_approach_queues(vec![(dock_id, queue)]);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.dock_queues.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.dock_queues,
        snapshot.lifecycle_records.dock_queues
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let queues = receiving.host_dock_approach_queue_snapshot();
    assert_eq!(queues.len(), 1);
    let (restored_dock, restored_queue) = &queues[0];
    assert_eq!(*restored_dock, dock_id);
    assert_eq!(restored_queue.owners, vec![Some(ObjectId(7)), None]);
    assert_eq!(restored_queue.reached, vec![true, false]);
    assert_eq!(restored_queue.wait_started.get(&ObjectId(7)), Some(&44));
    assert_eq!(
        restored_queue.waiting_bones[0].x.to_bits(),
        1.5f32.to_bits()
    );
    assert_eq!(
        restored_queue.waiting_bones[0].y.to_bits(),
        (-2.25f32).to_bits()
    );
}

#[test]
fn garrison_firepoint_archive_round_trip_uses_typed_gfpt_without_legacy_frame() {
    let mut source = GameLogic::new();
    let mut bunker_template = ThingTemplate::new("ArchiveBunker");
    bunker_template.add_kind_of(KindOf::Structure);
    source
        .templates
        .insert("ArchiveBunker".to_string(), bunker_template);
    let mut ranger_template = ThingTemplate::new("ArchiveRanger");
    ranger_template.add_kind_of(KindOf::Infantry);
    source
        .templates
        .insert("ArchiveRanger".to_string(), ranger_template);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let bunker_id = source
        .create_object("ArchiveBunker", Team::USA, Vec3::ZERO)
        .expect("bunker");
    let ranger_id = source
        .create_object("ArchiveRanger", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    {
        let bunker = source.host_object_mut(bunker_id).expect("bunker");
        if bunker.building_data.is_none() {
            bunker.building_data = Some(Box::new(crate::game_logic::buildings::BuildingData::new(
                crate::game_logic::buildings::BuildingType::Bunker,
            )));
        }
        let bd = bunker.building_data.as_mut().expect("building data");
        bd.garrisoned_units = vec![ranger_id];
        bd.garrison_points_initialized = true;
        bd.garrison_points_condition = 2;
        bd.garrison_point_occupant = vec![None, Some(ranger_id)];
        bd.garrison_fire_points = vec![Vec3::new(1.5, -2.25, 4.0), Vec3::new(5.0, 6.0, 7.0)];
        bd.garrison_station_points = vec![Vec3::new(8.0, 9.0, 10.0)];
        bd.garrison_guns = vec![
            crate::game_logic::buildings::GarrisonGunEffect::default(),
            crate::game_logic::buildings::GarrisonGunEffect {
                last_effect_frame: 77,
                ..Default::default()
            },
        ];
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.garrison_firepoint.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.garrison_firepoint,
        snapshot.lifecycle_records.garrison_firepoint
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let bunker = receiving.host_object(bunker_id).expect("restored bunker");
    let bd = bunker
        .building_data
        .as_ref()
        .expect("restored building data");
    assert!(bd.garrison_points_initialized);
    assert_eq!(bd.garrison_points_condition, 2);
    assert_eq!(bd.garrison_point_occupant, vec![None, Some(ranger_id)]);
    assert_eq!(bd.garrison_fire_points[0].x.to_bits(), 1.5f32.to_bits());
    assert_eq!(bd.garrison_fire_points[0].y.to_bits(), (-2.25f32).to_bits());
    assert_eq!(bd.garrison_station_points[0].z.to_bits(), 10.0f32.to_bits());
    assert_eq!(
        bd.garrison_guns.get(1).map(|gun| gun.last_effect_frame),
        Some(77)
    );
}

#[test]
fn projectile_deposit_and_object_status_records_round_trip_in_archive() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "LifecycleArchiveObject".to_string(),
        ThingTemplate::new("LifecycleArchiveObject"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let object_id = source
        .create_object("LifecycleArchiveObject", Team::USA, Vec3::ZERO)
        .expect("lifecycle archive object");
    {
        let object = source.host_object_mut(object_id).expect("object");
        object.set_awestruck_until(120, 10);
        object.set_brainwashed_until(110, 10);
        object.status.disabled_script_disabled_until_frame =
            game_engine::common::game_common::FOREVER;
        object.jet_ai.return_to_base_frame = 77;
        object.jet_ai.targeted_by.push(object_id);
        object.jet_ai.takeoff_max_lift = -0.0;
        object.jet_ai.engines_stopped = true;
        let mut chinook = generals_sim::chinook::ChinookAi::new_combat([1.0, 2.0, 30.0]);
        chinook.flight_status = generals_sim::chinook::ChinookFlightStatus::DoingCombatDrop;
        chinook.state = generals_sim::chinook::ChinookAiState::DoCombatDrop;
        chinook.preferred_height = -0.0;
        chinook.combat_drop_target = Some(object_id.0);
        object.chinook_ai = Some(Box::new(chinook));
        object.is_combat_chinook_transport = true;
    }
    source.hacker_income.start_hacking(object_id, 10, 3, 7);
    source.oil_derricks.set_next_deposit(object_id, 3570);
    assert_eq!(source.oil_derricks.try_capture_bonus(object_id, 1000), 1000);
    source.black_markets.set_next_deposit(object_id, 48);
    source.projectile_streams.add_projectile(
        object_id,
        0,
        "LifecycleArchiveStream",
        Vec3::new(10.0, 0.0, 4.0),
        Some(object_id),
        None,
        40,
    );

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.projectile_streams.is_some());
    assert!(snapshot.lifecycle_records.auto_deposits.is_some());
    assert!(snapshot.lifecycle_records.jet_ai.is_some());
    assert!(snapshot.lifecycle_records.chinook_ai.is_some());
    assert!(snapshot.lifecycle_records.hacker_income.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.projectile_streams,
        snapshot.lifecycle_records.projectile_streams
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.auto_deposits,
        snapshot.lifecycle_records.auto_deposits
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.jet_ai,
        snapshot.lifecycle_records.jet_ai
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.chinook_ai,
        snapshot.lifecycle_records.chinook_ai
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.hacker_income,
        snapshot.lifecycle_records.hacker_income
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed lifecycle decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let object = receiving.host_object(object_id).expect("restored object");
    assert!(object.status.disabled_awestruck);
    assert!(object.status.disabled_brainwashed);
    assert_eq!(object.status.disabled_awestruck_until_frame, 120);
    assert_eq!(object.status.disabled_brainwashed_until_frame, 110);
    assert_eq!(
        object.status.disabled_script_disabled_until_frame,
        game_engine::common::game_common::FOREVER
    );
    assert_eq!(
        receiving.oil_derricks.peek_next_deposit(object_id),
        Some(3570)
    );
    assert!(receiving.oil_derricks.has_capture_bonus_awarded(object_id));
    let _ = object;
    assert_eq!(receiving.oil_derricks.try_capture_bonus(object_id, 1000), 0);
    assert_eq!(
        receiving.black_markets.peek_next_deposit(object_id),
        Some(48)
    );
    let streams = receiving.projectile_streams.snapshot();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].0.shooter, object_id);
    assert_eq!(streams[0].1.stream_name, "LifecycleArchiveStream");
    assert_eq!(streams[0].1.target_id, Some(object_id));
    let object = receiving.host_object(object_id).expect("restored object");
    assert_eq!(object.jet_ai.return_to_base_frame, 77);
    assert_eq!(object.jet_ai.targeted_by, vec![object_id]);
    assert_eq!(
        object.jet_ai.takeoff_max_lift.to_bits(),
        (-0.0f32).to_bits()
    );
    assert!(object.jet_ai.engines_stopped);
    let chinook = object.chinook_ai.as_ref().expect("restored ChinookAI");
    assert_eq!(
        chinook.flight_status,
        generals_sim::chinook::ChinookFlightStatus::DoingCombatDrop
    );
    assert_eq!(
        chinook.state,
        generals_sim::chinook::ChinookAiState::DoCombatDrop
    );
    assert_eq!(chinook.preferred_height.to_bits(), (-0.0f32).to_bits());
    assert_eq!(chinook.combat_drop_target, Some(object_id.0));
    assert!(object.is_combat_chinook_transport);
    assert!(receiving.hacker_income.is_hacking(object_id));
    assert_eq!(
        receiving.hacker_income.peek_next_deposit(object_id),
        Some(21)
    );
    assert_eq!(
        receiving.hacker_income.pack_phase(object_id),
        Some(crate::game_logic::host_hacker_income::HackerInternetPhase::Unpacking)
    );
}

#[test]
fn archive_round_trip_preserves_projectile_partition_and_object_lifecycle() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("LifecycleArchiveNative");
    let definitions: Box<[_]> = vec![
        crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition {
            module_tag: Some("LifetimeUpdate".into()),
            kind: crate::game_logic::native_lifecycle_definition::NativeLifecycleKind::Lifetime(
                generals_sim::object::lifetime::LifetimeFrameRange {
                    minimum: 10,
                    maximum: 20,
                },
            ),
        },
    ]
    .into_boxed_slice();
    template.native_lifecycle_definitions = Some(definitions.clone());
    source
        .templates
        .insert("LifecycleArchiveNative".to_string(), template);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let object_id = source
        .create_object("LifecycleArchiveNative", Team::USA, Vec3::ZERO)
        .expect("native lifecycle object");
    {
        let object = source.host_object_mut(object_id).expect("object");
        object.native_lifecycle = Some(crate::game_logic::native_lifecycle::NativeLifecycleRuntime {
            definitions: definitions.clone(),
            states: vec![crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
                die_frame: LifecycleDeadline::from_frame(90),
                active: true,
            }]
            .into_boxed_slice(),
        });
        object.initial_transport_payload_created = false;
    }

    let projectile_id = source.combat_system.fire_projectile(
        Vec3::ZERO,
        Vec3::new(100.0, 0.0, 0.0),
        &crate::game_logic::Weapon::default(),
        object_id,
        None,
        100.0,
    );
    {
        let projectile = source
            .combat_system
            .projectile_mut(projectile_id)
            .expect("seeded projectile");
        projectile.position = Vec3::new(-0.0, f32::MIN_POSITIVE, 4.0);
        projectile.stream_binding = Some(
            crate::game_logic::combat::ProjectileStreamBinding {
                slot: 1,
                name: "ArchiveWeapon".into(),
            },
        );
        projectile.source_projectile_team_id = Some(0);
        projectile.collision_geometry = Some(crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Sphere,
            height: 2.0,
            major_radius: -0.0,
            minor_radius: f32::MIN_POSITIVE,
            ..Default::default()
        });
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let lifecycle = &snapshot.objects[&object_id].lifecycle;
    assert!(lifecycle.native_lifecycle.is_some());
    let cprj = &snapshot.combat_projectile.flights;
    assert_eq!(cprj.projectiles.len(), 1);
    assert_eq!(
        cprj.projectiles[0].position_bits[0],
        (-0.0f32).to_bits()
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.combat_projectile,
        snapshot.combat_projectile
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.partition_continuation,
        snapshot.lifecycle_records.partition_continuation
    );
    assert_eq!(
        decoded.snapshot.objects[&object_id].lifecycle.native_lifecycle,
        lifecycle.native_lifecycle
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed lifecycle decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let object = receiving.host_object(object_id).expect("restored object");
    let runtime = object.native_lifecycle.as_ref().expect("restored lifecycle");
    assert_eq!(runtime.states.len(), 1);
    assert!(matches!(
        runtime.states[0],
        crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
            die_frame,
            active: true,
        } if die_frame.frame() == 90
    ));
    assert!(!object.initial_transport_payload_created);
    let restored = receiving.combat_system.projectiles_snapshot();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored[0].position.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(
        restored[0].stream_binding.as_ref().map(|binding| binding.name.as_str()),
        Some("ArchiveWeapon")
    );
    assert_eq!(restored[0].source_projectile_team_id, Some(0));
    assert_eq!(
        restored[0].collision_geometry.unwrap().major_radius.to_bits(),
        (-0.0f32).to_bits()
    );
}

#[test]
fn archive_round_trip_preserves_native_die_and_special_power_owners() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;

    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "USA", true));

    let mut death_template = ThingTemplate::new("ArchiveHelicopter");
    death_template.body_kind = Some(crate::game_logic::thing::BodyKind::Active);
    death_template.set_health(100.0);
    death_template.native_die_declarations = Some(
        crate::game_logic::native_die_definition::bind(&[
            crate::assets::ini_parser::BehaviorModuleDefinition {
                class_name: "HelicopterSlowDeathBehavior".into(),
                module_tag: Some("ArchiveRotorDeath".into()),
                attributes: [("DestructionDelay".to_string(), "1000".to_string())]
                    .into_iter()
                    .collect(),
            },
        ])
        .into_boxed_slice(),
    );
    source
        .templates
        .insert("ArchiveHelicopter".to_string(), death_template);
    let slow_id = source
        .create_object("ArchiveHelicopter", Team::USA, Vec3::ZERO)
        .expect("helicopter slow-death object");
    let removal_id = source
        .create_object("ArchiveHelicopter", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("pending-removal object");

    let mut power_template = ThingTemplate::new("ArchivePower");
    power_template.set_health(100.0);
    power_template
        .special_power_modules
        .push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 3,
            module_tag: Some("ArchivePowerModule".into()),
            module_kind: crate::game_logic::SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SpecialPowerParticleCannon".into(),
            special_power_template_id: 3,
            command_power: Some(SpecialPowerType::ParticleCannon),
            reload_time_frames: 300,
            required_science: None,
            public_timer: true,
            shared_n_sync: true,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    source
        .templates
        .insert("ArchivePower".to_string(), power_template);
    let power_id = source
        .create_object("ArchivePower", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("special-power object");

    source
        .apply_owned_damage(
            slow_id,
            1000.0,
            None,
            DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
    {
        let object = source.host_object_mut(slow_id).expect("slow-death object");
        let flight = object
            .native_die_runtime
            .slow_death
            .as_mut()
            .expect("seeded slow death")
            .helicopter
            .as_mut()
            .expect("seeded helicopter continuation");
        flight.forward_angle = -0.0;
        flight.forward_speed = f32::MIN_POSITIVE;
        flight.self_spin = f32::from_bits(0x3f80_0001);
        flight.spin_towards_maximum = false;
        flight.last_spin_update = 37;
        flight.blade_frames = 91;
        flight.hit_ground = None;
        flight.retired = false;
    }
    source.destroy_object(removal_id).unwrap();
    assert!(
        source
            .pending_object_removal_snapshot()
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    if let Some(player) = source.get_player_mut(0) {
        player.reset_shared_special_power_timer(&SpecialPowerType::ParticleCannon, 77.5);
        player
            .authored_special_power_timers
            .insert("specialpowerparticlecannon".into(), -0.0);
    }
    {
        let object = source.host_object_mut(power_id).expect("power object");
        object.set_special_power_ready_seconds(&SpecialPowerType::ParticleCannon, 12.5);
        object.pause_special_power_countdown(&SpecialPowerType::ParticleCannon, true);
        object.pause_special_power_countdown(&SpecialPowerType::ParticleCannon, true);
        object.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, f32::MIN_POSITIVE);
        object.special_powers.paused.insert(SpecialPowerType::SpySatellite, 16_777_219);
        object.special_powers.authored_special_power_timers.get_mut(&3).unwrap().1 = 16_777_217;
        object.special_powers.authored_public_timer_registered.insert(3);
        object.special_powers.authored_public_timer_hidden_by_science.insert(3);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let slow = snapshot.objects[&slow_id].native_die.runtime.slow_death
        .expect("seeded slow-death continuation");
    let helicopter = slow.helicopter.expect("seeded helicopter state");
    assert_eq!(helicopter.forward_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(helicopter.forward_speed.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(helicopter.self_spin.to_bits(), 0x3f80_0001);
    assert!(
        snapshot.pending_object_removals
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    let player = snapshot.players.iter().find(|player| player.id == 0).unwrap();
    assert_eq!(
        player.shared_special_power_cooldowns[&SpecialPowerType::ParticleCannon].to_bits(),
        77.5f32.to_bits()
    );
    assert_eq!(
        player.authored_special_power_timers["specialpowerparticlecannon"].to_bits(),
        (-0.0f32).to_bits()
    );
    let behaviors = &snapshot.objects[&power_id].lifecycle.behaviors;
    let power = behaviors.special_power_cooldowns.as_ref().expect("Object power record");
    assert_eq!(
        power.per_power[&SpecialPowerType::SpySatellite].to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(power.paused[&SpecialPowerType::SpySatellite], 16_777_219);
    assert!(power.public_timer_registrations[&3]);
    let authored_timers = behaviors.authored_special_power_timers.as_ref().unwrap();
    assert_eq!(authored_timers[&3], (12.5, 16_777_217));

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed lifecycle decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored_slow = receiving
        .host_object(slow_id)
        .expect("restored slow-death object");
    let restored_flight = restored_slow
        .native_die_runtime
        .slow_death
        .expect("restored slow death")
        .helicopter
        .expect("restored helicopter continuation");
    assert_eq!(restored_flight.forward_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_flight.forward_speed.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(restored_flight.self_spin.to_bits(), 0x3f80_0001);
    assert_eq!(restored_flight.last_spin_update, 37);
    assert_eq!(restored_flight.blade_frames, 91);
    assert!(
        receiving
            .pending_object_removal_snapshot()
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    let player = receiving.get_player(0).expect("restored player");
    assert_eq!(
        player
            .shared_special_power_cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .map(|value| value.to_bits()),
        Some(77.5f32.to_bits())
    );
    assert_eq!(
        player
            .authored_special_power_timers
            .get("specialpowerparticlecannon")
            .map(|value| value.to_bits()),
        Some((-0.0f32).to_bits())
    );
    let power = receiving
        .host_object(power_id)
        .expect("restored power object");
    assert_eq!(
        power
            .special_powers.cooldowns
            .get(&SpecialPowerType::SpySatellite)
            .map(|value| value.to_bits()),
        Some(f32::MIN_POSITIVE.to_bits())
    );
    assert_eq!(
        power
            .special_powers.paused
            .get(&SpecialPowerType::SpySatellite),
        Some(&16_777_219)
    );
    assert_eq!(
        power
            .special_powers.authored_special_power_timers
            .get(&3)
            .map(|(remaining, paused)| { (remaining.to_bits(), *paused) }),
        Some((12.5f32.to_bits(), 16_777_217))
    );
    assert!(power.special_powers.authored_public_timer_registered.contains(&3));
    assert!(power.special_powers.authored_public_timer_hidden_by_science.contains(&3));
}
#[test]
fn btry_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    for name in [
        "ArchiveBoobyStructure",
        "ArchiveBoobyPlanter",
        "ArchiveBoobyCharge",
    ] {
        source
            .templates
            .insert(name.to_string(), ThingTemplate::new(name));
    }
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let structure_id = source
        .create_object("ArchiveBoobyStructure", Team::GLA, Vec3::new(40.0, 0.0, 12.0))
        .expect("booby-trapped structure");
    let planter_id = source
        .create_object("ArchiveBoobyPlanter", Team::GLA, Vec3::new(34.0, 0.0, 12.0))
        .expect("booby-trap planter");
    let charge_id = source
        .create_object("ArchiveBoobyCharge", Team::GLA, Vec3::new(40.0, 0.0, 12.0))
        .expect("booby-trap charge");

    let mut registry = crate::game_logic::host_booby_trap::HostBoobyTrapRegistry::new();
    registry.install(
        structure_id,
        planter_id,
        Team::GLA,
        30,
        8.0,
        Some(charge_id),
    );
    registry.record_upgrade_applied(1);
    registry.record_detonation(2, true, false);
    {
        let plant = registry.plant_mut(structure_id).expect("seeded plant");
        plant.geometry_radius = 1.0e-42f32;
        plant.plant_x = -0.0;
        plant.plant_z = f32::MIN_POSITIVE;
        plant.next_ping_frame = Some(41);
    }
    source.restore_booby_traps(registry.with_spawned_count(3));
    source
        .host_object_mut(structure_id)
        .expect("structure")
        .set_status_booby_trapped(true);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .booby_traps
        .clone()
        .expect("typed BTRY record");
    let btry = &typed;
    assert_eq!(btry.plants.len(), 1);
    let plant = &btry.plants[0];
    assert_eq!(plant.structure_id, structure_id);
    assert_eq!(plant.planter_id, planter_id);
    assert_eq!(plant.charge_object_id, Some(charge_id));
    assert_eq!(plant.geometry_radius_bits, 1.0e-42f32.to_bits());
    assert_eq!(plant.plant_x_bits, (-0.0f32).to_bits());
    assert_eq!(plant.plant_z_bits, f32::MIN_POSITIVE.to_bits());
    assert_eq!(plant.next_ping_frame, Some(41));
    assert_eq!(btry.last_plant_frames.len(), 1);
    assert_eq!(btry.last_plant_frames[0].planter_id, planter_id);
    assert_eq!(btry.last_plant_frames[0].plant_frame, 30);
    assert_eq!(btry.plants_total, 1);
    assert_eq!(btry.detonations_total, 1);
    assert_eq!(btry.units_hit_total, 2);
    assert_eq!(btry.capture_triggers, 1);
    assert_eq!(btry.death_triggers, 0);
    assert_eq!(btry.upgrades_applied, 1);
    assert_eq!(btry.objects_spawned, 3);
    assert_eq!(btry.trapped_ids, vec![structure_id.0]);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.booby_traps,
        snapshot.lifecycle_records.booby_traps
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed BTRY decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving.booby_trap_registry();
    let plant = restored.plant(structure_id).expect("restored plant");
    assert_eq!(plant.planter_id, planter_id);
    assert_eq!(plant.charge_object_id, Some(charge_id));
    assert_eq!(plant.geometry_radius.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(plant.plant_x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(plant.plant_z.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(plant.next_ping_frame, Some(41));
    assert_eq!(restored.plants_total, 1);
    assert_eq!(restored.detonations_total, 1);
    assert_eq!(restored.units_hit_total, 2);
    assert_eq!(restored.capture_triggers, 1);
    assert_eq!(restored.death_triggers, 0);
    assert_eq!(restored.upgrades_applied, 1);
    assert_eq!(receiving.booby_trap_objects_spawned(), 3);
    assert!(
        receiving
            .host_object(structure_id)
            .expect("restored structure")
            .status
            .booby_trapped
    );
}

#[test]
fn archive_round_trip_preserves_object_weapon_sets() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "ArchiveWeaponTechnical".to_string(),
        ThingTemplate::new("ArchiveWeaponTechnical"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let technical_id = source
        .create_object(
            "ArchiveWeaponTechnical",
            Team::GLA,
            Vec3::new(12.0, 0.0, 8.0),
        )
        .expect("technical");
    {
        let technical = source.host_object_mut(technical_id).expect("technical");
        technical.restore_weapon_condition_flags(0x9e9);
        technical.model_condition_bits = 0x1234;
        technical.armor_crate_upgrade = 1;
        technical.set_armor_set_player_upgrade(true);
        technical.weapon_bonus_veteran = true;
        technical.weapon_bonus_elite = false;
        technical.weapon_bonus_hero = true;
        technical.weapon_bonus_player_upgrade = true;
        technical.rider_change.weapon_set = Some("WEAPON_RIDER2".into());
        technical.rider_change.active_slot = Some(2);
        technical.rider_change.model_condition_mask = 0x77;
        technical.rider_change.object_status_mask = 0x55;
        technical.rider_change.locomotor_set = Some("RiderLocomotorSet".into());
        technical.rider_change.locomotor_name = Some("RiderLocomotor".into());
        technical.combat_cycle_rider = 2;
        technical.rider_change.mark_scuttled(33);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let row = &snapshot.objects[&technical_id].lifecycle.weapon_set;
    assert_eq!(row.weapon_condition_flags, 0x9e9);
    assert_eq!(row.drawable_model_conditions, 0x1234);
    assert_eq!(row.armor_crate_upgrade, 1);
    assert!(row.armor_set_player_upgrade);
    assert!(row.weapon_bonus_veteran);
    assert!(!row.weapon_bonus_elite);
    assert!(row.weapon_bonus_hero);
    assert!(row.weapon_bonus_player_upgrade);
    assert_eq!(row.rider_change.weapon_set.as_deref(), Some("WEAPON_RIDER2"));
    assert_eq!(row.rider_change.active_slot, Some(2));
    assert_eq!(row.rider_change.model_condition_mask, 0x77);
    assert_eq!(row.rider_change.object_status_mask, 0x55);
    assert_eq!(
        row.rider_change.locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        row.rider_change.locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(row.combat_cycle_rider, 2);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        &decoded.snapshot.objects[&technical_id].lifecycle.weapon_set,
        row
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after object weapon-set decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving
        .host_object(technical_id)
        .expect("restored technical");
    assert_eq!(restored.weapon_condition_flags(), 0x9e9);
    assert_eq!(restored.model_condition_bits, 0x1234);
    assert_eq!(restored.armor_crate_upgrade, 1);
    assert!(restored.armor_set_player_upgrade);
    assert!(restored.weapon_bonus_veteran);
    assert!(!restored.weapon_bonus_elite);
    assert!(restored.weapon_bonus_hero);
    assert!(restored.weapon_bonus_player_upgrade);
    assert_eq!(
        restored.rider_change.weapon_set.as_deref(),
        Some("WEAPON_RIDER2")
    );
    assert_eq!(restored.rider_change.active_slot, Some(2));
    assert_eq!(restored.rider_change.model_condition_mask, 0x77);
    assert_eq!(restored.rider_change.object_status_mask, 0x55);
    assert_eq!(
        restored.rider_change.locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        restored.rider_change.locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(restored.combat_cycle_rider, 2);
    assert!(!restored.rider_change.is_scuttled());
    assert!(
        restored
            .applied_upgrades
            .contains("ARMORSET_CRATEUPGRADE_ONE")
    );

    let mut invalid = decoded.snapshot;
    invalid.objects.get_mut(&technical_id).unwrap().lifecycle.weapon_set.armor_crate_upgrade = 3;
    receiving.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&invalid, &mut receiving).is_err());
    assert_eq!(receiving.get_current_frame(), 77);
    assert_eq!(receiving.host_object(technical_id).unwrap().armor_crate_upgrade, 1);

}

#[test]
fn archive_round_trip_preserves_object_ability_and_hijacker_state() {
    use crate::game_logic::host_hero_abilities::{
        SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase,
    };
    use crate::game_logic::{CaptureChannelPhase, CaptureChannelState};

    let fixtures = [
        crate::fixture_content::FixtureObject::new("USARanger")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker(),
        crate::fixture_content::FixtureObject::new("AmericaColonelBurton")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker(),
        crate::fixture_content::FixtureObject::new("AmericaBarracks")
            .kind_of("STRUCTURE")
            .health(1000.0),
        crate::fixture_content::FixtureObject::new("ArchiveDemoCharge")
            .kind_of("PROJECTILE MINE NO_COLLIDE")
            .health(1.0),
        crate::fixture_content::FixtureObject::new("ArchiveHijacker")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0),
        crate::fixture_content::FixtureObject::new("ArchiveTank")
            .kind_of("VEHICLE SELECTABLE")
            .health(100.0),
    ];
    let mut source = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut source, &fixtures);
    source.add_player(Player::new(0, Team::USA, "USA", true));

    let ranger_id = source
        .create_object("USARanger", Team::USA, Vec3::new(10.0, 0.0, 8.0))
        .expect("ranger");
    let burton_id = source
        .create_object("AmericaColonelBurton", Team::USA, Vec3::new(14.0, 0.0, 8.0))
        .expect("burton");
    let barracks_id = source
        .create_object("AmericaBarracks", Team::USA, Vec3::new(40.0, 0.0, 8.0))
        .expect("barracks");
    let charge_id = source
        .create_object("ArchiveDemoCharge", Team::USA, Vec3::new(41.0, 0.0, 8.0))
        .expect("demo charge");
    let hijacker_id = source
        .create_object("ArchiveHijacker", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("hijacker");
    let vehicle_id = source
        .create_object("ArchiveTank", Team::USA, Vec3::new(8.0, 0.0, 6.0))
        .expect("tank");

    {
        let frame = source.frame;
        let (ranger, audio) = source
            .host_object_and_audio_events_mut(ranger_id)
            .expect("ranger");
        ranger.capture_channel = Some(CaptureChannelState {
            phase: CaptureChannelPhase::Preparing,
            remaining_seconds: f32::MIN_POSITIVE,
        });
        ranger.capture_flash_phase = -0.0;
        ranger.set_ai_state(
            crate::game_logic::AIState::Capturing,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
        );
        ranger.set_status_using_ability(true);
        ranger.target = Some(barracks_id);
    }
    {
        let frame = source.frame;
        let (burton, audio) = source
            .host_object_and_audio_events_mut(burton_id)
            .expect("burton");
        burton.charge_plant_unpack_remaining_seconds = Some(1.0e-42f32);
        burton.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
        );
        burton.set_status_using_ability(true);
        burton.target = Some(barracks_id);
    }
    source.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: barracks_id,
        },
    );
    source.hero_abilities_mut().set_ability_channel(
        burton_id,
        SpecialAbilityChannel {
            target_id: barracks_id,
            kind: SpecialAbilityKind::PlantTimed,
            phase: SpecialAbilityPhase::Unpacking,
            remaining_seconds: 2.5,
            unstealthed: true,
            special_object_id: Some(charge_id),
            do_disable_fx_particles: true,
        },
    );

    let frame = source.frame;
    {
        let (tank, _, audio, partition) = source
            .host_object_attack_audio_partition_mut(vehicle_id)
            .expect("tank");
        tank.apply_hijacked_from_with_partition_owner(
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
            partition,
        );
    }
    {
        let (hijacker, _, audio, partition) = source
            .host_object_attack_audio_partition_mut(hijacker_id)
            .expect("hijacker");
        hijacker.begin_hijacker_in_vehicle_with_partition_owner(
            vehicle_id,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
            partition,
        );
    }
    {
        let hijacker = source.host_object_mut(hijacker_id).expect("hijacker");
        hijacker.hijacker.was_airborne = true;
        hijacker.hijacker.eject_pos = Some([-0.0, f32::MIN_POSITIVE, 6.0]);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let ranger_row = &snapshot.objects[&ranger_id].lifecycle;
    let ranger_ability = ranger_row.special_ability.expect("ranger ability");
    assert_eq!(
        ranger_row.behaviors.capture_channel.unwrap().remaining_seconds.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(ranger_ability.capture_flash_phase.to_bits(), (-0.0f32).to_bits());
    assert!(ranger_ability.using_ability);
    let burton_ability = snapshot.objects[&burton_id].lifecycle.special_ability.unwrap();
    assert_eq!(
        burton_ability.charge_plant_unpack.map(f32::to_bits),
        Some(1.0e-42f32.to_bits())
    );
    assert_eq!(
        burton_ability.pending_plant,
        Some(crate::save_load::snapshot::object_ability::PendingPlant::Timed(barracks_id)),
    );
    let leftover = burton_ability.plant_channel.expect("leftover plant channel");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, SpecialAbilityKind::PlantTimed);
    assert_eq!(leftover.phase, SpecialAbilityPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds.to_bits(), 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);
    let hijack = snapshot.objects[&hijacker_id].lifecycle.hijacker.unwrap();
    assert_eq!(hijack.vehicle_id, Some(vehicle_id));
    assert!(hijack.in_vehicle);
    assert!(hijack.update_active);
    assert!(hijack.was_airborne);
    assert_eq!(
        hijack.eject_pos.map(|pos| pos.map(f32::to_bits)),
        Some([(-0.0f32).to_bits(), f32::MIN_POSITIVE.to_bits(), 6.0f32.to_bits()]),
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&burton_id].lifecycle.special_ability,
        Some(burton_ability)
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must preserve exact ability state"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    crate::fixture_content::admit_fixture_objects(&mut receiving, &fixtures);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let ranger = receiving.host_object(ranger_id).expect("restored ranger");
    let capture = ranger.capture_channel.expect("restored capture channel");
    assert_eq!(capture.phase, CaptureChannelPhase::Preparing);
    assert_eq!(
        capture.remaining_seconds.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(ranger.capture_flash_phase.to_bits(), (-0.0f32).to_bits());
    assert!(ranger.status.using_ability);
    let burton = receiving.host_object(burton_id).expect("restored burton");
    assert_eq!(
        burton
            .charge_plant_unpack_remaining_seconds
            .map(f32::to_bits),
        Some(1.0e-42f32.to_bits())
    );
    assert_eq!(
        receiving.pending_special_ability(burton_id),
        Some(crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: barracks_id,
        })
    );
    let leftover = receiving
        .hero_abilities()
        .ability_channel(burton_id)
        .copied()
        .expect("restored leftover channel");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, SpecialAbilityKind::PlantTimed);
    assert_eq!(leftover.phase, SpecialAbilityPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds.to_bits(), 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);

    let hijacker = receiving
        .host_object(hijacker_id)
        .expect("restored hijacker");
    assert_eq!(hijacker.hijacker.vehicle_id, Some(vehicle_id));
    assert!(hijacker.hijacker.in_vehicle);
    assert!(hijacker.hijacker.update_active);
    assert!(hijacker.hijacker.was_airborne);
    let eject = hijacker.hijacker.eject_pos.expect("restored eject position");
    assert_eq!(eject[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(eject[1].to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(eject[2].to_bits(), 6.0f32.to_bits());
    assert!(hijacker.status.masked && hijacker.drawable_hidden);
    assert!(
        receiving
            .host_object(vehicle_id)
            .expect("restored tank")
            .status
            .hijacked
    );

    let mut invalid = decoded.snapshot;
    invalid.objects.get_mut(&ranger_id).unwrap().lifecycle.special_ability
        .as_mut().unwrap().capture_flash_phase = f32::NAN;
    receiving.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&invalid, &mut receiving).is_err());
    assert_eq!(receiving.get_current_frame(), 77);
    assert!(receiving.host_object(hijacker_id).unwrap().hijacker.in_vehicle);

}

#[test]
fn dpls_archive_round_trip_uses_typed_record_without_legacy_frame() {
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{HostParadropKind, PARADROP_TEMPLATE};
    use generals_sim::sneak_attack::{
        GLA_SNEAK_TUNNEL_TEMPLATE, HostSneakAttackKind, PendingSneakShockwave,
    };

    let mut source = GameLogic::new();
    let paradrop_id = source.host_paradrops.queue(
        HostParadropKind::AmericaParadrop,
        ObjectId(9),
        Team::USA,
        Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42f32),
        10,
        PARADROP_TEMPLATE,
    );
    source.host_paradrops.transports_spawned = 1;
    let leaflet_id = source.host_leaflet_drops.queue(
        HostLeafletDropKind::UsaLeafletDrop,
        ObjectId(8),
        Team::USA,
        Vec3::new(1.0e-42f32, -0.0, f32::MIN_POSITIVE),
        20,
    );
    source.host_leaflet_drops.transports_spawned = 1;
    let sneak_id = source.host_sneak_attacks.queue(
        HostSneakAttackKind::GLASneakAttack,
        ObjectId(7),
        Team::GLA,
        Vec3::new(f32::MIN_POSITIVE, 1.0e-42f32, -0.0),
        30,
        GLA_SNEAK_TUNNEL_TEMPLATE,
    );
    {
        let sneak = source
            .host_sneak_attacks
            .get_mut(sneak_id)
            .expect("seeded sneak mission");
        sneak.placement_angle = -0.0;
        sneak.shockwave_damage_total = f32::MIN_POSITIVE;
    }
    source
        .host_sneak_attacks
        .pending_shockwaves
        .push(PendingSneakShockwave {
            mission_id: sneak_id,
            source_object: ObjectId(7),
            source_team: Team::GLA,
            source_owner_player_id: None,
            target_position: Vec3::new(-0.0, 1.0e-42f32, f32::MIN_POSITIVE),
            apply_frame: 31,
            damage: f32::MIN_POSITIVE,
            radius: 1.0e-42f32,
            weapon_name: "SneakAttackShockwaveWeaponSmall".to_string(),
            pulse_index: 0,
        });

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .deliver_payloads
        .clone()
        .expect("typed DPLS record");
    let dpls = &typed;
    assert_eq!(dpls.paradrop_missions.len(), 1);
    assert_eq!(dpls.paradrop_missions[0].id, paradrop_id);
    assert_eq!(
        dpls.paradrop_missions[0].target_position.to_array().map(f32::to_bits),
        [
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
        ]
    );
    assert_eq!(dpls.leaflet_missions.len(), 1);
    assert_eq!(dpls.leaflet_missions[0].id, leaflet_id);
    assert_eq!(
        dpls.leaflet_missions[0].target_position.to_array().map(f32::to_bits),
        [
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(dpls.sneak_missions.len(), 1);
    assert_eq!(dpls.sneak_missions[0].id, sneak_id);
    assert_eq!(
        dpls.sneak_missions[0].target_position.to_array().map(f32::to_bits),
        [
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_missions[0].placement_angle.to_bits(),
        (-0.0f32).to_bits()
    );
    assert_eq!(
        dpls.sneak_missions[0].shockwave_damage_total.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(dpls.sneak_pending_shockwaves.len(), 1);
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].target_position.to_array().map(f32::to_bits),
        [
            (-0.0f32).to_bits(),
            1.0e-42f32.to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].damage.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].radius.to_bits(),
        1.0e-42f32.to_bits()
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.deliver_payloads,
        snapshot.lifecycle_records.deliver_payloads
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed DPLS decode"
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.host_paradrops.pending_count(), 1);
    let paradrop = receiving
        .host_paradrops
        .get(paradrop_id)
        .expect("restored paradrop");
    assert_eq!(paradrop.target_position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        paradrop.target_position.y.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        paradrop.target_position.z.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(receiving.host_paradrops.transports_spawned, 1);
    assert_eq!(receiving.host_leaflet_drops.pending_count(), 1);
    let leaflet = receiving
        .host_leaflet_drops
        .get(leaflet_id)
        .expect("restored leaflet");
    assert_eq!(
        leaflet.target_position.x.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(leaflet.target_position.y.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        leaflet.target_position.z.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(receiving.host_sneak_attacks.pending_count(), 1);
    let sneak = receiving
        .host_sneak_attacks
        .get(sneak_id)
        .expect("restored sneak");
    assert_eq!(sneak.placement_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        sneak.shockwave_damage_total.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    let pending = &receiving.host_sneak_attacks.pending_shockwaves;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].damage.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(pending[0].radius.to_bits(), 1.0e-42f32.to_bits());
}

#[test]
fn archive_round_trips_countermeasures_proximity_updates_and_score_keeper() {
    use crate::game_logic::host_checkpoint_update::{
        CheckpointDoorAnim, HostCheckpointUpdateData,
    };
    use generals_sim::combat::countermeasures::{
        AircraftCountermeasures, PendingCountermeasureFlareSpawn,
    };

    let mut source = GameLogic::new();
    for name in ["ArchiveJet", "ArchiveCheckpoint", "ArchiveWall"] {
        source.templates.insert(name.into(), ThingTemplate::new(name));
    }
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.add_money_earned(500);
    player.record_resources_spent(125);
    player.record_unit_destroyed();
    player.record_test_self_destroyed(false);
    source.add_player(player);
    let jet = source
        .create_object("ArchiveJet", Team::USA, Vec3::new(1.0, 2.0, 3.0))
        .expect("jet");
    let gate = source
        .create_object("ArchiveCheckpoint", Team::USA, Vec3::new(4.0, 0.0, 3.0))
        .expect("gate");
    let wall = source
        .create_object("ArchiveWall", Team::USA, Vec3::new(8.0, 0.0, 3.0))
        .expect("wall");
    let mut flares = AircraftCountermeasures::full_load();
    flares.available = 12;
    flares.active = 4;
    flares.reaction_frame = 44;
    flares.reaction_armed = true;
    source.countermeasures.restore_state(jet, flares);
    source.countermeasures.restore_pending_flare_spawns(vec![
        PendingCountermeasureFlareSpawn { aircraft_id: jet, frame: 40, volley_index: 1 },
    ]);
    {
        let data = source.host_objects_mut().proximity_updates_mut(gate).unwrap().checkpoint.as_mut().unwrap();
        data.ally_near = true;
        data.scan_delay = 17;
        data.open = true;
        data.door_anim = CheckpointDoorAnim::Opening;
        data.max_minor_radius = -0.0;
        data.path_radius = 1.0e-42;
        data.vision_range = f32::MIN_POSITIVE;
    }
    {
        let data = source.host_objects_mut().proximity_updates_mut(wall).unwrap().enemy_near.as_mut().unwrap();
        data.enemy_near = true;
        data.model_enemy_near = true;
        data.scan_delay = 11;
        data.vision_range = -0.0;
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let checkpoint = snapshot.objects[&gate]
        .lifecycle
        .proximity_updates.as_ref().unwrap().checkpoint.as_ref()
        .expect("checkpoint continuation on the gate");
    assert_eq!(checkpoint.max_minor_radius.to_bits(), (-0.0f32).to_bits());
    assert_eq!(checkpoint.path_radius.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(checkpoint.vision_range.to_bits(), f32::MIN_POSITIVE.to_bits());
    let typed = snapshot.lifecycle_records.score_keeper.clone().expect("typed SCKP record");
    let sckp = &typed;
    assert_eq!(sckp.players.len(), 1);
    assert_eq!(sckp.players[0].history.total_money_earned, 500);
    assert_eq!(sckp.players[0].history.total_units_destroyed.iter().sum::<i32>(), 2);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&jet].aircraft_countermeasures,
        snapshot.objects[&jet].aircraft_countermeasures
    );
    assert_eq!(decoded.snapshot.pending_countermeasure_flares, snapshot.pending_countermeasure_flares);
    assert_eq!(decoded.snapshot.lifecycle_records.score_keeper, snapshot.lifecycle_records.score_keeper);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after decoding the typed continuations"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder.restore_from_snapshot(&decoded.snapshot, &mut receiving).unwrap();
    let loaded_flares = receiving.countermeasures.get(jet).expect("restored flares");
    assert_eq!(loaded_flares.available, 12);
    assert_eq!(loaded_flares.active, 4);
    assert_eq!(loaded_flares.reaction_frame, 44);
    assert!(loaded_flares.reaction_armed);
    assert_eq!(receiving.countermeasures.pending_flare_spawns().len(), 1);
    let checkpoint = receiving.host_objects().proximity_updates(gate).unwrap().checkpoint.as_ref().expect("checkpoint");
    assert_eq!(checkpoint.max_minor_radius.to_bits(), (-0.0f32).to_bits());
    assert_eq!(checkpoint.path_radius.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(checkpoint.vision_range.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(checkpoint.door_anim, CheckpointDoorAnim::Opening);
    let enemy = receiving.host_objects().proximity_updates(wall).unwrap().enemy_near.as_ref().expect("enemy near");
    assert!(enemy.enemy_near);
    assert_eq!(enemy.vision_range.to_bits(), (-0.0f32).to_bits());
    let player = receiving.get_player(0).expect("player");
    assert_eq!(player.statistics.money_earned(), 500);
    assert_eq!(player.statistics.resources_spent(), 125);
    assert_eq!(player.statistics.units_destroyed(), 2);
    assert_eq!(player.statistics.units_destroyed_self(), 1);
}

#[test]
fn archive_metadata_derives_cpp_display_label_from_description() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("display-label.sav");
    let source = GameLogic::new();
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .expect("snapshot");
    let mut info = fixture_save_info();
    info.display_name = "Authored row label that C++ never saved".into();
    info.description = "Player-entered save description".into();
    let archive = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(&path, archive).unwrap();
    let parsed = SaveFileManager::get_save_info_from_path(&path).unwrap();
    assert_eq!(parsed.display_name, "Player-entered save description");

    info.description.clear();
    info.map_name = "Maps/Naval/NavalExample.map".into();
    let archive = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(&path, archive).unwrap();
    let parsed = SaveFileManager::get_save_info_from_path(&path).unwrap();
    assert_eq!(parsed.display_name, "NavalExample.map");
}

#[test]
fn brbh_archive_round_trip_uses_typed_record_without_legacy_frame() {
    use generals_sim::bridge_behavior::{HostScaffoldAnim, HostScaffoldMotion};

    let mut source = GameLogic::new();
    let span = ObjectId(20);
    source.bridge_behavior.register_span(
        span,
        Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42),
        Vec3::new(16.0, 0.0, -4.0),
        Vec3::new(-16.0, 0.0, 4.0),
        Vec3::new(16.0, 0.0, 4.0),
    );
    source.bridge_behavior.bind_towers(
        span,
        [ObjectId(21), ObjectId(22), ObjectId(23), ObjectId(24)],
    );
    assert!(source.bridge_behavior.create_scaffolding(span));
    if let Some(live) = source.bridge_behavior.span_mut(span) {
        live.death_frame = 90;
        live.scaffold_ids = vec![ObjectId(30)];
        live.scaffold_motion_frames = 12;
        live.scaffold_anims = vec![HostScaffoldAnim {
            id: ObjectId(30),
            create_pos: Vec3::new(0.0, -24.0, 0.0),
            rise_to: Vec3::new(1.0e-42, -0.0, f32::MIN_POSITIVE),
            build_pos: Vec3::new(8.0, 0.0, 0.0),
            motion: HostScaffoldMotion::Rise,
            lateral_speed: 1.0e-42,
            vertical_speed: -0.0,
            last_pos: Vec3::new(0.0, -8.0, 0.0),
        }];
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.lifecycle_records.bridge_behavior.clone().expect("typed BRBH record");
    let brbh = &typed;
    assert_eq!(brbh.registry.spans.len(), 1);
    let row = &brbh.registry.spans[0].span;
    assert_eq!(row.from_left_bits[0], (-0.0f32).to_bits());
    assert_eq!(row.from_left_bits[1], f32::MIN_POSITIVE.to_bits());
    assert_eq!(row.from_left_bits[2], 1.0e-42f32.to_bits());
    assert_eq!(row.scaffold_anims[0].rise_to_bits[0], 1.0e-42f32.to_bits());
    assert_eq!(row.scaffold_anims[0].rise_to_bits[1], (-0.0f32).to_bits());
    assert_eq!(row.scaffold_anims[0].vertical_speed_bits, (-0.0f32).to_bits());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(decoded.snapshot.lifecycle_records.bridge_behavior, snapshot.lifecycle_records.bridge_behavior);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed BRBH decode"
    );

    let mut receiving = GameLogic::new();
    builder.restore_from_snapshot(&decoded.snapshot, &mut receiving).unwrap();
    let restored = receiving.bridge_behavior.span(span).expect("restored span");
    assert_eq!(restored.from_left.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.from_left.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.from_left.z.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.death_frame, 90);
    assert_eq!(restored.scaffold_motion_frames, 12);
    assert_eq!(restored.scaffold_anims.len(), 1);
    let anim = &restored.scaffold_anims[0];
    assert_eq!(anim.rise_to.x.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(anim.rise_to.y.to_bits(), (-0.0f32).to_bits());
    assert_eq!(anim.vertical_speed.to_bits(), (-0.0f32).to_bits());
    assert_eq!(receiving.bridge_behavior.span_id_for(ObjectId(21)), Some(span));
}

#[test]
fn tmai_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    for name in ["ArchiveTmaiRanger", "ArchiveTmaiDepot"] {
        source.templates.insert(name.into(), ThingTemplate::new(name));
    }
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let ranger = source
        .create_object("ArchiveTmaiRanger", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("ranger");
    let depot = source
        .create_object("ArchiveTmaiDepot", Team::USA, Vec3::new(20.0, 0.0, 6.0))
        .expect("depot");
    {
        let object = source.host_object_mut(ranger).expect("ranger");
        object.final_position = FinalPosition::new(
            Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42),
            true,
        );
        object.ignored_obstacle_id = Some(depot);
        object.path_extra_distance = 1.0e-42;
        object.group_speed_factor = -0.0;
        object.locomotor_goal_type = crate::game_logic::LocoGoalType::Angle;
        object.locomotor_goal_angle = f32::MIN_POSITIVE;
        object.desired_speed = 1.0e-42;
        object.can_path_through_units = true;
        object.is_final_goal = true;
        object.pathfind_goal_cell = (3, 4);
        object.pathfind_cur_cell = (8, 9);
        object.pathfind_goal_layer = 3;
        object.pathfind_goal_on_ground = false;
        object.pending_quick_path_goal = true;
        object.set_movement_goal_object(Some(depot));
        object.path_goal_position = Some(Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42));
        object.path_timestamp = 555;
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .ai_teams
        .clone()
        .expect("typed TMAI record");
    let order = typed
        .orders
        .iter()
        .find(|row| row.object_id == ranger.0)
        .expect("seeded TMAI order");
    assert_eq!(order.group_speed_factor.to_bits(), (-0.0f32).to_bits());
    assert_eq!(order.final_position[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(order.final_position[1].to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(order.final_position[2].to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(order.path_extra_distance.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(order.locomotor_goal_angle.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(order.desired_speed.to_bits(), 1.0e-42f32.to_bits());
    let movement = typed
        .movement_runtime
        .iter()
        .find(|row| row.receiver == ranger.0)
        .expect("movement row");
    assert_eq!(movement.goal_object, Some(depot.0));
    assert_eq!(movement.path_goal_position.unwrap()[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(movement.path_timestamp, 555);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.ai_teams,
        snapshot.lifecycle_records.ai_teams
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed TMAI decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving.host_object(ranger).expect("restored ranger");
    assert!(restored.final_position.is_pending());
    assert_eq!(restored.final_position.target().x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.final_position.target().y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.final_position.target().z.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.ignored_obstacle_id, Some(depot));
    assert_eq!(restored.path_extra_distance.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.group_speed_factor.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.locomotor_goal_angle.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.desired_speed.to_bits(), 1.0e-42f32.to_bits());
    assert!(restored.can_path_through_units);
    assert!(restored.is_final_goal);
    assert_eq!(restored.pathfind_goal_cell, (3, 4));
    assert_eq!(restored.pathfind_cur_cell, (8, 9));
    assert_eq!(restored.pathfind_goal_layer, 3);
    assert!(!restored.pathfind_goal_on_ground);
    assert!(restored.pending_quick_path_goal);
    assert_eq!(restored.movement_goal_object(), Some(depot));
    let goal = restored.path_goal_position.expect("path goal");
    assert_eq!(goal.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(goal.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(goal.z.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.path_timestamp, 555);
}

#[test]
fn battle_bus_archive_preserves_exact_bits() {
    let mut source = GameLogic::new();
    source
        .templates
        .insert("ArchiveOxfrBus".into(), ThingTemplate::new("ArchiveOxfrBus"));
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let bus = source
        .create_object("ArchiveOxfrBus", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("bus");
    {
        let object = source.host_object_mut(bus).expect("bus");
        object.armor_set_second_life = true;
        let mut body = crate::game_logic::host_battle_bus::HostBattleBusBodyData::default();
        body.throw_vz = -0.0;
        body.ground_check_frame = 77;
        object.battle_bus_body = Some(body);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after decoding the BattleBus body"
    );

    let mut restored = GameLogic::new();
    restored
        .templates
        .insert("ArchiveOxfrBus".into(), ThingTemplate::new("ArchiveOxfrBus"));
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut restored)
        .unwrap();
    let body = restored
        .host_object(bus)
        .expect("restored bus")
        .battle_bus_body
        .as_ref()
        .expect("restored battle-bus body");
    assert_eq!(body.throw_vz.to_bits(), (-0.0f32).to_bits());
    assert_eq!(body.ground_check_frame, 77);
}

#[test]
fn oxob_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "ArchiveOxobInfantry".into(),
        ThingTemplate::new("ArchiveOxobInfantry"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let object_id = source
        .create_object("ArchiveOxobInfantry", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("object");
    {
        let object = source.host_object_mut(object_id).expect("object");
        object.vision_range = -0.0;
        object.shroud_range = f32::MIN_POSITIVE;
        object.pre_attack_ready_at = 1.0e-42;
        object.cheer_timer = -0.0;
        object.health_box_offset = [-0.0, f32::MIN_POSITIVE, 1.0e-42];
        object.braking = -0.0;
        object.loco_preferred_height_damping = f32::MIN_POSITIVE;
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after decoding the Object runtime"
    );

    let mut restored = GameLogic::new();
    restored.templates.insert(
        "ArchiveOxobInfantry".into(),
        ThingTemplate::new("ArchiveOxobInfantry"),
    );
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut restored)
        .unwrap();
    let restored_object = restored.host_object(object_id).expect("restored object");
    assert_eq!(restored_object.vision_range.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.shroud_range.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        restored_object.pre_attack_ready_at.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(restored_object.cheer_timer.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored_object.health_box_offset[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.health_box_offset[1].to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        restored_object.health_box_offset[2].to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(restored_object.braking.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.loco_preferred_height_damping.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
}

#[test]
fn laser_beam_archive_restores_deadlines_and_expires_only_the_receiving_objects() {
    use crate::game_logic::{Player, ThingTemplate};
    use generals_sim::combat::laser_beam::LaserBeamKind;

    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "USA", true));
    source.templates.insert(
        "LaserSource".into(),
        ThingTemplate::new("LaserSource").set_health(100.0).clone(),
    );
    let producer = source.create_object("LaserSource", Team::USA, Vec3::ZERO).unwrap();
    source.set_current_frame(80);
    let weapon = source
        .spawn_weapon_laser_beam_object("PointDefenseLaserBeam", producer, None, Vec3::ZERO, Vec3::X)
        .unwrap();
    let missile_defender = source
        .spawn_missile_defender_laser_beam(producer, producer, Vec3::ZERO, Vec3::X)
        .unwrap();

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let save = builder.create_world_snapshot(&source).unwrap();
    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&save, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(encode_snapshot_archive(&decoded.snapshot, &save_info), archive);
    let mut receiving = GameLogic::new();
    receiving.templates = source.templates.clone();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    builder.restore_from_snapshot(&decoded.snapshot, &mut receiving).unwrap();

    for (id, kind) in [
        (weapon, LaserBeamKind::Weapon),
        (missile_defender, LaserBeamKind::MissileDefender),
    ] {
        let lifetime = source.objects.laser_beam(id).unwrap();
        assert_eq!(lifetime.kind, kind);
        assert_eq!(decoded.snapshot.objects[&id].laser_beam, Some(lifetime));
        assert_eq!(receiving.objects.laser_beam(id), Some(lifetime));
        assert_eq!(receiving.host_object(id).unwrap().producer_id, Some(producer));

        let expire = match kind {
            LaserBeamKind::Weapon => GameLogic::update_weapon_laser_beam_objects,
            LaserBeamKind::MissileDefender => GameLogic::update_missile_defender_laser_beam_objects,
        };
        receiving.set_current_frame(u64::from(lifetime.expires_at - 1));
        expire(&mut receiving);
        assert!(receiving.host_object(id).unwrap().is_alive());
        receiving.set_current_frame(u64::from(lifetime.expires_at));
        expire(&mut receiving);
        assert!(receiving.host_object(id).is_none_or(|beam| !beam.is_alive()));
        assert_eq!(receiving.objects.laser_beam(id), None);
        assert_eq!(source.objects.laser_beam(id), Some(lifetime));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn autosave_rotation_protects_manual_overwrites_and_unreadable_files() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    let world = GameLogic::new();
    for (number, seconds) in [(1, 9), (2, 5), (3, 7)] {
        let slot = manager.next_autosave_slot(3).unwrap();
        assert_eq!(slot, format!("autosave_{number:02}"));
        let info = SaveGameInfo {
            filename: slot.clone(),
            save_type: SaveFileType::AutoSave,
            save_date: UNIX_EPOCH + std::time::Duration::from_secs(seconds),
            ..fixture_save_info()
        };
        manager.save_game(&slot, &world, &info).unwrap();
    }
    assert_eq!(manager.next_autosave_slot(3).unwrap(), "autosave_02");
    manager.save_game("autosave_02", &world, &fixture_save_info()).unwrap();
    assert_eq!(manager.next_autosave_slot(3).unwrap(), "autosave_03");
    let bad = manager.get_save_path("autosave_01");
    std::fs::write(&bad, b"protected").unwrap();
    assert_eq!(manager.next_autosave_slot(2), None);
    assert_eq!(std::fs::read(bad).unwrap(), b"protected");
    assert_eq!(manager.load_game_snapshot("autosave_02").unwrap().save_info.save_type, SaveFileType::Normal);
    assert_eq!(manager.load_game_snapshot("autosave_03").unwrap().save_info.save_type, SaveFileType::AutoSave);
}
