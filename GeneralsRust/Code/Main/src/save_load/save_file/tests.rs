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

use super::*;
use crate::game_logic::{
    HackerDisableChannelPhase, HackerDisableChannelState, KindOf, ObjectId, Player,
    SupplyTruckState, Team, ThingTemplate,
};
use crate::save_load::snapshot::CollectorRuntimeSnapshot;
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
    encode_versioned_save_archive(&SaveArchiveRef {
        version: archive.version,
        save_info: &archive.save_info,
        pristine_map_name: archive.pristine_map_name.as_deref(),
        snapshot: &archive.snapshot,
        campaign_state: archive.campaign_state.as_ref(),
        map_admission_intent: archive.map_admission_intent,
        saved_game_mode: archive.saved_game_mode,
        game_client_archive: archive.game_client_archive.as_ref(),
        terrain_visual_archive: archive.terrain_visual_archive.as_ref(),
        ghost_object_archive: archive.snapshot.w3d_ghost_archive.as_ref(),
        particle_system_archive: archive.snapshot.particle_system_archive.as_ref(),
        map: archive.map.as_ref(),
    })
    .expect("encode mutated versioned test archive")
}

fn encode_snapshot_archive(snapshot: &WorldSnapshot, save_info: &SaveGameInfo) -> Vec<u8> {
    encode_versioned_save_archive(&SaveArchiveRef {
        version: VERSIONED_SAVE_ARCHIVE_VERSION,
        save_info,
        pristine_map_name: save_info.pristine_map_name.as_deref(),
        snapshot,
        campaign_state: Some(&game_engine::System::CampaignManagerXferState::default()),
        map_admission_intent: MapAdmissionIntent::Authored,
        saved_game_mode: Some(SAVED_GAME_MODE_SINGLE_PLAYER),
        game_client_archive: None,
        terrain_visual_archive: None,
        ghost_object_archive: snapshot.w3d_ghost_archive.as_ref(),
        particle_system_archive: snapshot.particle_system_archive.as_ref(),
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
            let version = std::thread::Builder::new()
                .stack_size(768 * 1024)
                .spawn(move || decode_versioned_save_archive(&bytes).unwrap().snapshot.version)
                .expect("spawn constrained archive decoder")
                .join()
                .expect("decode on constrained stack");
            assert_eq!(version, WORLD_SNAPSHOT_BINCODE_VERSION);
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

#[test]
fn save_list_sorts_new_and_legacy_envelopes_by_date() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let snapshot = WorldSnapshot::default();
    let mut info = fixture_save_info();
    info.pristine_map_name = Some("Maps/Example/Example.map".into());
    let legacy_payload =
        generals_save::decompress_payload(&encode_snapshot_archive(&snapshot, &info)).unwrap();
    let compressed = zstd::bulk::compress(&legacy_payload, generals_save::ZSTD_LEVEL).unwrap();
    let legacy = generals_save::frame_compressed(legacy_payload.len(), &compressed);
    std::fs::write(manager.get_save_path("older"), legacy).unwrap();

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
fn previous_archive_version_is_rejected_before_decoding_its_body() {
    let encoded = generals_save::encode(&6_u32).unwrap();
    assert!(matches!(
        decode_versioned_save_archive(&encoded),
        Err(SaveLoadError::VersionMismatch { expected: 7, actual: 6 })
    ));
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
fn versioned_archive_roundtrip_preserves_typed_body_rules_footer() {
    let source_rules =
        crate::game_logic::body_damage_rules::BodyDamageRules::from_thresholds(0.8, 0.4).unwrap();
    let receiver_rules =
        crate::game_logic::body_damage_rules::BodyDamageRules::from_thresholds(0.5, 0.2).unwrap();
    let mut source = GameLogic::new();
    source.admit_body_damage_baseline(
        crate::game_logic::body_damage_rules::BodyDamagePolicy::Receiving(source_rules),
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_footers
        .body_rules
        .clone()
        .expect("typed BDRF continuation must be captured");
    assert!(matches!(
        typed.payload,
        crate::save_load::snapshot::BodyRulesPayloadSnapshot::Receiving {
            damaged_bits,
            really_damaged_bits,
        } if damaged_bits == 0.8f32.to_bits() && really_damaged_bits == 0.4f32.to_bits()
    ));

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_footers.body_rules.as_ref(),
        Some(&typed),
        "typed BDRF state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"BDRF"),
        "schema-67 lifecycle tail must not contain a legacy BDRF frame"
    );

    let mut receiving = GameLogic::new();
    receiving.admit_body_damage_baseline(
        crate::game_logic::body_damage_rules::BodyDamagePolicy::Receiving(receiver_rules),
    );
    builder
        .restore_from_snapshot(&archive.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.body_damage_policy(), source.body_damage_policy());
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_lifecycle_records_exact_bits() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("BodyArchive");
    template.body_kind = Some(crate::game_logic::thing::BodyKind::Highlander);
    template.repair_dock_frames_for_full_heal = Some(2.5);
    source.templates.insert("BodyArchive".into(), template);
    let id = source
        .create_object("BodyArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().pathfind_layer = 3;
    source
        .host_object_mut(id)
        .unwrap()
        .restore_repair_dock_state(2.5, Some(crate::game_logic::ObjectId(900)), 0.25);
    source.host_object_mut(id).unwrap().frame_exit_not_busy = 88;
    source
        .host_object_mut(id)
        .unwrap()
        .leech_range_active_secondary = true;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .body_kinds
        .clone()
        .expect("typed BDKD continuation must be captured");
    let typed_order = snapshot
        .lifecycle_records
        .object_order
        .clone()
        .expect("typed OLST continuation must be captured");
    let typed_layers = snapshot
        .lifecycle_records
        .object_layers
        .clone()
        .expect("typed OLYR continuation must be captured");
    let typed_geometry = snapshot
        .lifecycle_records
        .geometry_shapes
        .clone()
        .expect("typed GMSH continuation must be captured");
    let typed_repair = snapshot
        .lifecycle_records
        .repair_dock
        .clone()
        .expect("typed RDCK continuation must be captured");
    let typed_transport_exit = snapshot
        .lifecycle_records
        .transport_exit
        .clone()
        .expect("typed TXEB continuation must be captured");
    let typed_weapon_leech = snapshot
        .lifecycle_records
        .weapon_leech
        .clone()
        .expect("typed WLCH continuation must be captured");
    assert!(matches!(
        typed.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::BodyKinds(_)
    ));
    assert!(matches!(
        typed_order.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::ObjectOrder(_)
    ));
    assert!(matches!(
        typed_layers.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::ObjectLayers(_)
    ));
    assert!(matches!(
        typed_geometry.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::GeometryShapes(_)
    ));
    assert!(matches!(
        typed_repair.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::RepairDocks(_)
    ));
    assert!(matches!(
        typed_transport_exit.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::TransportExits(_)
    ));
    assert!(matches!(
        typed_weapon_leech.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::WeaponLeeches(_)
    ));

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.body_kinds.as_ref(),
        Some(&typed),
        "typed BDKD state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.object_order.as_ref(),
        Some(&typed_order),
        "typed OLST state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.object_layers.as_ref(),
        Some(&typed_layers),
        "typed OLYR state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.geometry_shapes.as_ref(),
        Some(&typed_geometry),
        "typed GMSH state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.repair_dock.as_ref(),
        Some(&typed_repair),
        "typed RDCK state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.transport_exit.as_ref(),
        Some(&typed_transport_exit),
        "typed TXEB state must survive compressed archive encoding"
    );
    assert_eq!(
        archive.snapshot.lifecycle_records.weapon_leech.as_ref(),
        Some(&typed_weapon_leech),
        "typed WLCH state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"BDKD"
                || window == b"OLST"
                || window == b"OLYR"
                || window == b"GMSH"
                || window == b"RDCK"
                || window == b"TXEB"
                || window == b"WLCH"),
        "schema-71 lifecycle tail must not contain legacy typed record frames"
    );
    assert_eq!(id.0, typed_object_id(&typed));
    assert_eq!(id, typed_order_id(&typed_order));
    assert_eq!(id, typed_layer_id(&typed_layers));
    assert_eq!(id, typed_transport_exit_id(&typed_transport_exit));
    assert_eq!(id, typed_weapon_leech_id(&typed_weapon_leech));
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed decode"
    );
}

fn typed_object_id(record: &crate::save_load::snapshot::LifecycleRecordSnapshot) -> u32 {
    let crate::save_load::snapshot::LifecycleRecordPayload::BodyKinds(rows) = &record.payload
    else {
        panic!("typed BDKD payload expected");
    };
    rows[0].object_id.0
}

fn typed_order_id(
    record: &crate::save_load::snapshot::LifecycleRecordSnapshot,
) -> crate::game_logic::ObjectId {
    let crate::save_load::snapshot::LifecycleRecordPayload::ObjectOrder(order) = &record.payload
    else {
        panic!("typed OLST payload expected");
    };
    order[0]
}

fn typed_layer_id(
    record: &crate::save_load::snapshot::LifecycleRecordSnapshot,
) -> crate::game_logic::ObjectId {
    let crate::save_load::snapshot::LifecycleRecordPayload::ObjectLayers(rows) = &record.payload
    else {
        panic!("typed OLYR payload expected");
    };
    rows[0].object_id
}

fn typed_transport_exit_id(
    record: &crate::save_load::snapshot::LifecycleRecordSnapshot,
) -> crate::game_logic::ObjectId {
    let crate::save_load::snapshot::LifecycleRecordPayload::TransportExits(rows) = &record.payload
    else {
        panic!("typed TXEB payload expected");
    };
    rows[0].object_id
}

fn typed_weapon_leech_id(
    record: &crate::save_load::snapshot::LifecycleRecordSnapshot,
) -> crate::game_logic::ObjectId {
    let crate::save_load::snapshot::LifecycleRecordPayload::WeaponLeeches(rows) = &record.payload
    else {
        panic!("typed WLCH payload expected");
    };
    rows[0].object_id
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_warehouse_crippling_record() {
    let warehouse = ObjectId(7);
    let mut source = GameLogic::new();
    source.restore_warehouse_crippling_states(vec![(
        warehouse,
        crate::game_logic::host_supply_gather::WarehouseCripplingState {
            last_health: 200.0,
            healing_suppressed_until_frame: 100,
            next_healing_frame: 130,
        },
    )]);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .warehouse_crippling
        .clone()
        .expect("typed WHCR continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::WarehouseCrippling(rows) =
        &typed.payload
    else {
        panic!("typed WHCR payload expected");
    };
    assert_eq!(rows[0].object_id, warehouse);
    assert_eq!(rows[0].last_health_bits, 200.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive
            .snapshot
            .lifecycle_records
            .warehouse_crippling
            .as_ref(),
        Some(&typed),
        "typed WHCR state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"WHCR"),
        "schema-72 lifecycle tail must not contain a legacy WHCR frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed WHCR decode"
    );

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let states = restored.snapshot_warehouse_crippling_states();
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].0, warehouse);
    assert_eq!(states[0].1.last_health.to_bits(), 200.0f32.to_bits());
    assert_eq!(states[0].1.healing_suppressed_until_frame, 100);
    assert_eq!(states[0].1.next_healing_frame, 130);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_cleanup_hazard_record() {
    let mut source = GameLogic::new();
    source.cleanup_areas.set_cleanup_area_parameters(
        crate::game_logic::host_cleanup_area::HostCleanupAreaOrder {
            caster_id: ObjectId(7),
            player_id: 1,
            location: glam::Vec3::new(120.0, 0.0, 40.0),
            move_range: 300.0,
            next_shot_frame: 88,
        },
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.lifecycle_records.cleanup_hazard.clone().unwrap();
    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.cleanup_hazard.as_ref(),
        Some(&typed)
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"CLHA")
    );
    assert_eq!(encode_versioned_archive(&archive), encoded);
    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let orders = restored.cleanup_areas.orders();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].caster_id, ObjectId(7));
    assert_eq!(orders[0].location, glam::Vec3::new(120.0, 0.0, 40.0));
    assert_eq!(orders[0].move_range, 300.0);
    assert_eq!(orders[0].next_shot_frame, 88);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_power_plant_rods_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "PowerPlantArchive".to_string(),
        ThingTemplate::new("PowerPlantArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let plant = source
        .create_object("PowerPlantArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(plant).unwrap();
        object.power_plant_rods_extended = true;
        object.power_plant_rods_done_frame = 120;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .power_plant_rods
        .clone()
        .expect("typed PPRD continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::PowerPlantRods(rows) = &typed.payload
    else {
        panic!("typed PPRD payload expected");
    };
    assert_eq!(rows[0].object_id, plant);
    assert!(rows[0].rods_extended);
    assert_eq!(rows[0].done_frame, 120);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.power_plant_rods.as_ref(),
        Some(&typed),
        "typed PPRD state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"PPRD"),
        "schema-73 lifecycle tail must not contain a legacy PPRD frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed PPRD decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(plant).unwrap();
    assert!(object.power_plant_rods_extended);
    assert_eq!(object.power_plant_rods_done_frame, 120);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_rebuild_hole_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "RebuildHoleArchive".to_string(),
        ThingTemplate::new("RebuildHoleArchive"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let hole = source
        .create_object("RebuildHoleArchive", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(hole).unwrap();
        object.is_rebuild_hole = true;
        object.rebuild_template_name = Some("GLABarracks".to_string());
        object.rebuild_ready_frame = 780;
        object.rebuild_spawner_id = Some(ObjectId(11));
        object.rebuild_worker_id = Some(ObjectId(22));
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .rebuild_holes
        .clone()
        .expect("typed RHBH continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::RebuildHoles(rows) = &typed.payload
    else {
        panic!("typed RHBH payload expected");
    };
    assert_eq!(rows[0].object_id, hole);
    assert_eq!(
        rows[0].rebuild_template_name.as_deref(),
        Some("GLABarracks")
    );
    assert_eq!(rows[0].rebuild_ready_frame, 780);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.rebuild_holes.as_ref(),
        Some(&typed),
        "typed RHBH state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"RHBH"),
        "schema-73 lifecycle tail must not contain a legacy RHBH frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed RHBH decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::GLA, "GLA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(hole).unwrap();
    assert!(object.is_rebuild_hole);
    assert_eq!(object.rebuild_template_name.as_deref(), Some("GLABarracks"));
    assert_eq!(object.rebuild_ready_frame, 780);
    assert_eq!(object.rebuild_spawner_id, Some(ObjectId(11)));
    assert_eq!(object.rebuild_worker_id, Some(ObjectId(22)));
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_production_door_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "ProductionDoorArchive".to_string(),
        ThingTemplate::new("ProductionDoorArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let factory = source
        .create_object("ProductionDoorArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(factory).unwrap();
        object.production_door_phases = [1, 0, 0, 0];
        object.production_door_phase_end_frames = [140, 0, 0, 0];
        object.production_door_hold_open = true;
        object.construction_complete_clear_frame = 90;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .production_doors
        .clone()
        .expect("typed PDRP continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::ProductionDoors(rows) = &typed.payload
    else {
        panic!("typed PDRP payload expected");
    };
    assert_eq!(rows[0].object_id, factory);
    assert_eq!(rows[0].phases, [1, 0, 0, 0]);
    assert_eq!(rows[0].phase_end_frames, [140, 0, 0, 0]);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.production_doors.as_ref(),
        Some(&typed),
        "typed PDRP state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"PDRP"),
        "schema-74 lifecycle tail must not contain a legacy PDRP frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed PDRP decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(factory).unwrap();
    assert_eq!(object.production_door_phases, [1, 0, 0, 0]);
    assert_eq!(object.production_door_phase_end_frames, [140, 0, 0, 0]);
    assert!(object.production_door_hold_open);
    assert_eq!(object.construction_complete_clear_frame, 90);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_stealth_detector_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "DetectorArchive".to_string(),
        ThingTemplate::new("DetectorArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let detector = source
        .create_object("DetectorArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(detector).unwrap();
        object.set_detector_state(true, 500.0, 15);
        object.next_detection_scan_frame = 42;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .stealth_detector
        .clone()
        .expect("typed SDEN continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::StealthDetectors(rows) = &typed.payload
    else {
        panic!("typed SDEN payload expected");
    };
    assert_eq!(rows[0].object_id, detector);
    assert_eq!(rows[0].detection_range_bits, 500.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.stealth_detector.as_ref(),
        Some(&typed),
        "typed SDEN state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"SDEN"),
        "schema-74 lifecycle tail must not contain a legacy SDEN frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed SDEN decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(detector).unwrap();
    assert!(object.is_detector);
    assert_eq!(object.detection_range, 500.0);
    assert_eq!(object.detection_rate_frames, 15);
    assert_eq!(object.next_detection_scan_frame, 42);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_turret_aim_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "TurretArchive".to_string(),
        ThingTemplate::new("TurretArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let turret = source
        .create_object("TurretArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(turret).unwrap();
        object.turret_ai.turret_enabled = true;
        object.turret_ai.turret_angle_deg = 45.0;
        object.turret_ai.turret_pitch_deg = 8.0;
        object.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
        object.turret_ai.turret_target_id = Some(crate::game_logic::ObjectId(9));
        object.turret_ai.turret_holding = true;
        object.turret_ai.turret_hold_until_frame = 240;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .turret_aim
        .clone()
        .expect("typed TRAI continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::TurretAims(rows) = &typed.payload
    else {
        panic!("typed TRAI payload expected");
    };
    assert_eq!(rows[0].object_id, turret);
    assert_eq!(rows[0].turret_angle_deg_bits, 45.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.turret_aim.as_ref(),
        Some(&typed),
        "typed TRAI state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"TRAI"),
        "schema-75 lifecycle tail must not contain a legacy TRAI frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed TRAI decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(turret).unwrap();
    assert_eq!(object.turret_ai.turret_angle_deg, 45.0);
    assert_eq!(object.turret_ai.turret_pitch_deg, 8.0);
    assert_eq!(
        object.turret_ai.turret_substate,
        crate::game_logic::object::TurretSubState::Aim
    );
    assert_eq!(
        object.turret_ai.turret_target_id,
        Some(crate::game_logic::ObjectId(9))
    );
    assert!(object.turret_ai.turret_holding);
    assert_eq!(object.turret_ai.turret_hold_until_frame, 240);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_stealth_grant_record() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "GrantArchive".to_string(),
        ThingTemplate::new("GrantArchive"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let grant = source
        .create_object("GrantArchive", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(grant).unwrap();
        object.innate_stealth = true;
        object.stealth_update_enabled = true;
        object.stealth_update_awake = true;
        object.stealth_frames_granted = 42;
        object.camo_opacity_pulse_phase_rate = 0.2;
        object.camo_opacity_pulse_phase = 1.25;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .stealth_grant
        .clone()
        .expect("typed STLG continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::StealthGrants(rows) = &typed.payload
    else {
        panic!("typed STLG payload expected");
    };
    assert_eq!(rows[0].object_id, grant);
    assert_eq!(rows[0].pulse_phase_bits, 1.25f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.stealth_grant.as_ref(),
        Some(&typed),
        "typed STLG state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"STLG"),
        "schema-75 lifecycle tail must not contain a legacy STLG frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed STLG decode"
    );

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::GLA, "GLA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(grant).unwrap();
    assert!(object.innate_stealth);
    assert!(object.stealth_update_enabled);
    assert!(object.stealth_update_awake);
    assert_eq!(object.stealth_frames_granted, 42);
    assert_eq!(object.camo_opacity_pulse_phase_rate, 0.2);
    assert_eq!(object.camo_opacity_pulse_phase, 1.25);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_helix_napalm_record() {
    let mut source = GameLogic::new();
    source.helix_napalm.record_drop_and_spawn_firestorm(
        ObjectId(7),
        Team::China,
        Vec3::new(120.0, 0.0, 40.0),
        30,
        false,
        2,
        150.0,
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .helix_napalm
        .clone()
        .expect("typed FSGM continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::HelixNapalm(payload) = &typed.payload
    else {
        panic!("typed FSGM payload expected");
    };
    assert_eq!(payload.active.len(), 1);
    assert_eq!(payload.active[0].position_bits[0], 120.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.helix_napalm.as_ref(),
        Some(&typed),
        "typed FSGM state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"FSGM"),
        "schema-80 lifecycle tail must not contain a legacy FSGM frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed FSGM decode"
    );

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.helix_napalm.active_count(), 1);
    assert_eq!(
        restored.helix_napalm.active_zones()[0].position.x.to_bits(),
        120.0f32.to_bits()
    );
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_firewall_record() {
    let mut source = GameLogic::new();
    source.fire_walls.activate(
        ObjectId(1),
        Team::China,
        Vec3::ZERO,
        Vec3::new(80.0, 0.0, 0.0),
        5,
        false,
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .firewall
        .clone()
        .expect("typed FWAL continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::FireWalls(payload) = &typed.payload
    else {
        panic!("typed FWAL payload expected");
    };
    assert_eq!(payload.active.len(), 1);
    assert_eq!(payload.active[0].target_position_bits[0], 80.0f32.to_bits());
    assert!(!payload.active[0].segments.is_empty());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.firewall.as_ref(),
        Some(&typed),
        "typed FWAL state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"FWAL"),
        "schema-79 lifecycle tail must not contain a legacy FWAL frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed FWAL decode"
    );

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.fire_walls.active_count(), 1);
    let wall = &restored.fire_walls.active_walls()[0];
    assert_eq!(wall.target_position.x.to_bits(), 80.0f32.to_bits());
    assert_eq!(wall.expires_frame, 125);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_angry_mob_record() {
    let mut source = GameLogic::new();
    source.angry_mobs.sync_mobs(
        &[(ObjectId(7), Team::GLA, Vec3::new(40.0, 0.0, 12.0), 1)],
        30,
    );
    {
        let mob = &mut source.angry_mobs.active_mobs_mut()[0];
        mob.next_tick_frame = 42;
        mob.total_damage_applied = 17.0;
        mob.damage_applications = 2;
    }
    source.angry_mobs.members_spawned = 5;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .angry_mob
        .clone()
        .expect("typed AMOB continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::AngryMobs(payload) = &typed.payload
    else {
        panic!("typed AMOB payload expected");
    };
    assert_eq!(payload.active.len(), 1);
    assert_eq!(payload.active[0].position_bits[0], 40.0f32.to_bits());
    assert_eq!(
        payload.active[0].total_damage_applied_bits,
        17.0f32.to_bits()
    );

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.angry_mob.as_ref(),
        Some(&typed),
        "typed AMOB state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"AMOB"),
        "schema-78 lifecycle tail must not contain a legacy AMOB frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed AMOB decode"
    );

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.angry_mobs.active_count(), 1);
    let mob = &restored.angry_mobs.active_mobs()[0];
    assert_eq!(mob.object_id, ObjectId(7));
    assert_eq!(mob.next_tick_frame, 42);
    assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_inferno_fire_record() {
    let mut source = GameLogic::new();
    source.inferno_fire_zones.spawn_zone(
        ObjectId(7),
        Team::China,
        Vec3::new(40.0, 0.0, 12.0),
        10,
        true,
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .inferno_fire
        .clone()
        .expect("typed INFR continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::InfernoFires(payload) = &typed.payload
    else {
        panic!("typed INFR payload expected");
    };
    assert_eq!(payload.zones.len(), 1);
    assert_eq!(payload.zones[0].source_object, ObjectId(7));
    assert_eq!(payload.zones[0].damage_per_tick_bits, 7.5f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.inferno_fire.as_ref(),
        Some(&typed),
        "typed INFR state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"INFR"),
        "schema-76 lifecycle tail must not contain a legacy INFR frame"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed INFR decode"
    );

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.inferno_fire_zones.active_count(), 1);
    let zone = &restored.inferno_fire_zones.active_zones()[0];
    assert_eq!(zone.source_object, ObjectId(7));
    assert!(zone.upgraded);
    assert_eq!(zone.damage_per_tick, 7.5);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_gps_scrambler_record() {
    let mut source = GameLogic::new();
    let id = source.gps_scramblers.alloc_id();
    source.gps_scramblers.record_activation(
        crate::game_logic::host_gps_scrambler::HostGpsScrambler {
            id,
            player_id: 1,
            location: Vec3::new(80.0, 0.0, 20.0),
            radius: 50.0,
            activate_frame: 40,
            caster_id: Some(ObjectId(5)),
            grants: 3,
            grow_index: 3,
            growing: true,
            marker_id: Some(ObjectId(9)),
        },
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .gps_scrambler
        .clone()
        .expect("typed GPSG continuation must be captured");
    let crate::save_load::snapshot::LifecycleRecordPayload::GpsScramblers(payload) = &typed.payload
    else {
        panic!("typed GPSG payload expected");
    };
    assert_eq!(payload.activations.len(), 1);
    assert_eq!(payload.activations[0].radius_bits, 50.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.gps_scrambler.as_ref(),
        Some(&typed),
        "typed GPSG state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"GPSG"),
        "schema-77 lifecycle tail must not contain a legacy GPSG frame"
    );
    assert_eq!(encode_versioned_archive(&archive), encoded);

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.gps_scramblers.activations().len(), 1);
    assert_eq!(restored.gps_scramblers.activations()[0].grants, 3);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_garrison_team_identity_footer() {
    let source = GameLogic::new();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_footers
        .garrison_team_identity
        .clone()
        .expect("typed GOTS continuation must be captured");

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive
            .snapshot
            .lifecycle_footers
            .garrison_team_identity
            .as_ref(),
        Some(&typed),
        "typed GOTS state must survive compressed archive encoding"
    );
    assert!(
        !archive
            .snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"GOTS"),
        "schema-65 lifecycle tail must not contain a legacy GOTS frame"
    );
    assert_eq!(encode_versioned_archive(&archive), encoded);
}

#[test]
fn versioned_archive_roundtrip_preserves_schema66_typed_lifecycle_footers() {
    let source = GameLogic::new();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.lifecycle_footers.clone();
    for (name, present) in [
        ("APRO", typed.player_academy.is_some()),
        ("CPAT", typed.combat_particle_attachments.is_some()),
        ("CPAD", typed.construction_completion.is_some()),
        ("SLSR", typed.side_script_lists.is_some()),
        ("PTSC", typed.player_team_chunks.is_some()),
    ] {
        assert!(present, "typed {name} continuation must be captured");
    }
    assert!(
        snapshot.lifecycle_tail.is_empty(),
        "schema-66 capture must drain every positional lifecycle footer"
    );

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_footers, typed,
        "typed schema-66 footer state must survive compressed archive encoding"
    );
    for tag in [
        b"NMLF", b"APRO", b"CPAT", b"CPAD", b"SLSR", b"PTSC", b"SINI",
    ] {
        assert!(
            !archive
                .snapshot
                .lifecycle_tail
                .windows(4)
                .any(|window| window == tag),
            "schema-66 lifecycle tail must not contain a legacy {} frame",
            std::str::from_utf8(tag).unwrap()
        );
    }
}

#[test]
fn malformed_typed_footer_rows_are_rejected_before_restore() {
    let source = GameLogic::new();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let make_snapshot = || builder.create_world_snapshot(&source).unwrap();
    // Malformed typed bodies are rejected by snapshot validation before any
    // restore phase can mutate a receiver.
    for corrupt in [
        |bad: &mut WorldSnapshot| {
            let players = &mut bad.lifecycle_footers
                .player_academy
                .as_mut()
                .unwrap()
                .players;
            let stats = game_engine::common::rts::academy_stats::AcademyStats::new();
            players.extend([(1, stats.clone()), (1, stats)]);
        },
        |bad: &mut WorldSnapshot| {
            let rows = &mut bad.lifecycle_footers
                .combat_particle_attachments
                .as_mut()
                .unwrap()
                .rows;
            rows.push(crate::save_load::snapshot::CombatParticleAttachmentRow {
                particle_id: 0,
                owner: crate::game_logic::ObjectId(1),
                offset_bits: [0; 3],
                lifetime: None,
                rotation_bits: 0,
            });
        },
        |bad: &mut WorldSnapshot| {
            let rows = &mut bad.lifecycle_footers
                .construction_completion
                .as_mut()
                .unwrap()
                .rows;
            let row = crate::save_load::snapshot::ConstructionCompletionRow {
                object_id: crate::game_logic::ObjectId(1),
                power_admitted: true,
                sold: false,
                reconstructing: false,
            };
            rows.extend([row.clone(), row]);
        },
        |bad: &mut WorldSnapshot| {
            bad.lifecycle_footers
                .player_team_chunks
                .as_mut()
                .unwrap()
                .players
                .as_mut()
                .unwrap()
                .host_starting_cash_source = None;
        },
    ] {
        let mut bad = make_snapshot();
        corrupt(&mut bad);
        assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&bad).is_err());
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
    source.carpet_bomb_flight_reg.pending_drops.push(
        crate::game_logic::host_carpet_bomb_flight::PendingCarpetBombDrop {
            drop_frame: 80,
            target: Vec3::new(120.0, 0.0, 40.0),
            source_id: 7,
            faction: Team::USA,
            bomb_index: 4,
            transport_id: 11,
        },
    );
    source.carpet_bomb_flight_reg.transports_spawned = 1;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.carpet_bomb.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"CBPD"),
        "typed-only current emission must drain CBPD from lifecycle_tail"
    );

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
    let drops = &receiving.carpet_bomb_flight_reg.pending_drops;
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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"NMSD"),
        "typed-only current emission must drain NMSD from lifecycle_tail"
    );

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
    assert!(snapshot.lifecycle_records.subdual.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"SUBD"),
        "typed-only current emission must drain SUBD from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.subdual,
        snapshot.lifecycle_records.subdual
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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"OCLT"),
        "typed-only current emission must drain OCLT from lifecycle_tail"
    );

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
fn player_general_name_archive_round_trip_uses_typed_pgnm_without_legacy_frame() {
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
    assert!(snapshot.lifecycle_records.player_general_names.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"PGNM"),
        "typed-only current emission must drain PGNM from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.player_general_names,
        snapshot.lifecycle_records.player_general_names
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
fn point_defense_archive_round_trip_uses_typed_pdls_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.templates.insert(
        "PointDefenseOwner".into(),
        crate::game_logic::ThingTemplate::new("PointDefenseOwner"),
    );
    source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("PointDefenseOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().point_defense_states =
        vec![crate::game_logic::host_point_defense::PointDefenseState {
            target: Some(ObjectId(99)),
            in_range: true,
            next_scan: 4,
            next_shot: 17,
        }];
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.point_defense.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"PDLS")
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.point_defense,
        snapshot.lifecycle_records.point_defense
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
    let states = &receiving.host_object(id).unwrap().point_defense_states;
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].next_scan, 4);
    assert_eq!(states[0].next_shot, 17);
    assert_eq!(states[0].target, Some(ObjectId(99)));
    assert!(states[0].in_range);
}

#[test]
fn money_crate_archive_round_trip_uses_typed_mcrt_without_legacy_frame() {
    let mut source = GameLogic::new();
    source
        .host_money_crates
        .register_supply_drop_crate(ObjectId(42));
    source
        .host_money_crates
        .register_salvage_crate(ObjectId(43), 50);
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
            crate_id: ObjectId(42),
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
            crate_id: ObjectId(42),
            picker_id: ObjectId(7),
        },
    );
    source.host_money_crates.record_above_terrain_unit_reject();
    source.host_money_crates.record_forbidden_kindof_reject();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.money_crates.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"MCRT")
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.money_crates,
        snapshot.lifecycle_records.money_crates
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.host_money_crates.crate_count(), 2);
    assert_eq!(receiving.host_money_crates.pickups, 2);
    assert_eq!(receiving.host_money_crates.cash_total, 300);
    assert_eq!(
        receiving
            .host_money_crates
            .get(ObjectId(43))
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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"DSCR")
    );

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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"BPPL")
    );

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
    let mut queue = crate::game_logic::host_supply_gather::HostDockApproachQueue::new(2);
    queue.number_approach_position_bones = 1;
    queue.waiting_bones = vec![Vec3::new(1.5, -2.25, 4.0)];
    queue.owners = vec![Some(ObjectId(7)), None];
    queue.reached = vec![true, false];
    queue.wait_started.insert(ObjectId(7), 44);
    source.restore_host_dock_approach_queues(vec![(dock_id, queue)]);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.dock_queues.is_some());
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"DCKQ")
    );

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
            bunker.building_data = Some(crate::game_logic::buildings::BuildingData::new(
                crate::game_logic::buildings::BuildingType::Bunker,
            ));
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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"GFPT")
    );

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
fn pjst_adps_odis_archive_round_trip_uses_typed_records_without_legacy_frames() {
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
        object.chinook_ai = Some(chinook);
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
    assert!(snapshot.lifecycle_records.original_disabled.is_some());
    assert!(snapshot.lifecycle_records.jet_ai.is_some());
    assert!(snapshot.lifecycle_records.chinook_ai.is_some());
    assert!(snapshot.lifecycle_records.hacker_income.is_some());
    assert!(
        !snapshot.lifecycle_tail.windows(4).any(|window| {
            window == b"PJST"
                || window == b"ADPS"
                || window == b"ODIS"
                || window == b"JTAI"
                || window == b"CHNK"
                || window == b"HKIN"
        }),
        "typed-only current emission must drain typed lifecycle tags from lifecycle_tail"
    );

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
        decoded.snapshot.lifecycle_records.original_disabled,
        snapshot.lifecycle_records.original_disabled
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
    drop(object);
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
fn cprj_pcoi_nlfc_archive_round_trip_uses_typed_records_without_legacy_frames() {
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
                die_frame: 90,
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
    assert!(snapshot.lifecycle_records.combat_projectile.is_some());
    assert!(snapshot.lifecycle_records.partition_continuation.is_some());
    assert!(snapshot.lifecycle_records.native_lifecycle.is_some());
    let crate::save_load::snapshot::LifecycleRecordPayload::CombatProjectiles(cprj) = &snapshot
        .lifecycle_records
        .combat_projectile
        .as_ref()
        .unwrap()
        .payload
    else {
        panic!("CPRJ must emit typed state")
    };
    assert_eq!(cprj.arena.projectiles.len(), 1);
    assert_eq!(
        cprj.arena.projectiles[0].position_bits[0],
        (-0.0f32).to_bits()
    );
    let crate::save_load::snapshot::LifecycleRecordPayload::NativeLifecycle(nlfc) = &snapshot
        .lifecycle_records
        .native_lifecycle
        .as_ref()
        .unwrap()
        .payload
    else {
        panic!("NLFC must emit typed state")
    };
    assert_eq!(nlfc.records.len(), 1);
    assert!(
        !snapshot.lifecycle_tail.windows(4).any(|window| {
            window == b"CPRJ" || window == b"PCOI" || window == b"NLFC"
        }),
        "typed-only current emission must drain typed lifecycle tags from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.combat_projectile,
        snapshot.lifecycle_records.combat_projectile
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.partition_continuation,
        snapshot.lifecycle_records.partition_continuation
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.native_lifecycle,
        snapshot.lifecycle_records.native_lifecycle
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
            die_frame: 90,
            active: true,
        }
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
fn ndie_spcd_archive_round_trip_uses_typed_records_without_legacy_frames() {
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
            .any(|row| row.id == removal_id && !row.after_death)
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
        object.pause_special_power_countdown(&SpecialPowerType::SpySatellite, true);
        object.pause_special_power_countdown(&SpecialPowerType::SpySatellite, true);
        object.authored_public_timer_registered.insert(3);
        object.authored_public_timer_hidden_by_science.insert(3);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let crate::save_load::snapshot::LifecycleRecordPayload::NativeDies(ndie) = &snapshot
        .lifecycle_records
        .native_die
        .as_ref()
        .expect("typed NDIE record")
        .payload
    else {
        panic!("NDIE must emit typed state")
    };
    assert!(ndie.records.iter().any(|row| row.object_id == slow_id.0));
    let slow_row = ndie
        .slow_deaths
        .as_ref()
        .expect("NDIE slow-death table")
        .iter()
        .find(|row| row.object_id == slow_id.0)
        .expect("seeded slow-death row");
    let helicopter = slow_row
        .helicopter
        .expect("schema-103/v5 helicopter outer state")
        .expect("seeded helicopter state");
    assert_eq!(helicopter.forward_angle_bits, (-0.0f32).to_bits());
    assert_eq!(helicopter.forward_speed_bits, f32::MIN_POSITIVE.to_bits());
    assert_eq!(helicopter.self_spin_bits, 0x3f80_0001);
    assert!(
        ndie.removals
            .as_ref()
            .expect("NDIE removal table")
            .iter()
            .any(|row| row.object_id == removal_id && !row.after_death)
    );

    let crate::save_load::snapshot::LifecycleRecordPayload::SpecialPowerCooldowns(spcd) = &snapshot
        .lifecycle_records
        .special_power_cooldowns
        .as_ref()
        .expect("typed SPCD record")
        .payload
    else {
        panic!("SPCD must emit typed state")
    };
    macro_rules! timer_bits {
        ($rows:expr, $owner:expr, $name:expr) => {
            $rows
                .iter()
                .find(|row| row.owner_id == $owner)
                .and_then(|row| row.timers.iter().find(|timer| timer.name == $name))
                .expect("seeded SPCD timer")
                .value_bits
        };
    }
    assert_eq!(
        timer_bits!(&spcd.player_timers, 0, "ParticleCannon"),
        77.5f32.to_bits()
    );
    assert_eq!(
        timer_bits!(&spcd.object_timers, power_id.0, "SpySatellite"),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        timer_bits!(
            spcd.object_pauses.as_ref().unwrap(),
            power_id.0,
            "SpySatellite"
        ),
        2.0f32.to_bits()
    );
    assert_eq!(
        timer_bits!(
            spcd.authored_player_timers.as_ref().unwrap(),
            0,
            "specialpowerparticlecannon"
        ),
        (-0.0f32).to_bits()
    );
    assert_eq!(
        timer_bits!(
            spcd.authored_object_timers.as_ref().unwrap(),
            power_id.0,
            "3"
        ),
        12.5f32.to_bits()
    );
    assert_eq!(
        timer_bits!(
            spcd.authored_object_pauses.as_ref().unwrap(),
            power_id.0,
            "3"
        ),
        2.0f32.to_bits()
    );
    assert_eq!(
        timer_bits!(
            spcd.public_timer_registrations.as_ref().unwrap(),
            power_id.0,
            "3"
        ),
        1.0f32.to_bits()
    );
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| { window == b"NDIE" || window == b"SPCD" }),
        "typed-only current emission must drain typed lifecycle tags from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.native_die,
        snapshot.lifecycle_records.native_die
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.special_power_cooldowns,
        snapshot.lifecycle_records.special_power_cooldowns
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
            .any(|row| row.id == removal_id && !row.after_death)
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
            .special_power_cooldowns
            .get(&SpecialPowerType::SpySatellite)
            .map(|value| value.to_bits()),
        Some(f32::MIN_POSITIVE.to_bits())
    );
    assert_eq!(
        power
            .special_power_paused
            .get(&SpecialPowerType::SpySatellite),
        Some(&2)
    );
    assert_eq!(
        power
            .authored_special_power_timers
            .get(&3)
            .map(|(remaining, paused)| { (remaining.to_bits(), *paused) }),
        Some((12.5f32.to_bits(), 2))
    );
    assert!(power.authored_public_timer_registered.contains(&3));
    assert!(power.authored_public_timer_hidden_by_science.contains(&3));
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
    source.restore_booby_traps(registry, 3);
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
    let crate::save_load::snapshot::LifecycleRecordPayload::BoobyTraps(btry) = &typed.payload
    else {
        panic!("BTRY must emit typed state")
    };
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
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"BTRY"),
        "typed-only current emission must drain BTRY from lifecycle_tail"
    );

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
    let restored = receiving.booby_trap_residual();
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
fn wsfl_archive_round_trip_uses_typed_record_without_legacy_frame() {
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
        technical.rider_change_weapon_set = Some("WEAPON_RIDER2".into());
        technical.rider_change_active_slot = Some(2);
        technical.rider_change_model_condition_mask = 0x77;
        technical.rider_change_object_status_mask = 0x55;
        technical.rider_change_locomotor_set = Some("RiderLocomotorSet".into());
        technical.rider_change_locomotor_name = Some("RiderLocomotor".into());
        technical.combat_cycle_rider = 2;
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .weapon_sets
        .clone()
        .expect("typed WSFL record");
    let crate::save_load::snapshot::LifecycleRecordPayload::WeaponSets(wsfl) = &typed.payload
    else {
        panic!("WSFL must emit typed state")
    };
    let row = wsfl
        .objects
        .iter()
        .find(|row| row.object_id == technical_id)
        .expect("seeded WSFL row");
    assert_eq!(row.weapon_condition_flags, 0x9e9);
    assert_eq!(row.drawable_model_conditions, 0x1234);
    assert_eq!(row.armor_crate_upgrade, 1);
    assert!(row.armor_set_player_upgrade);
    assert!(row.weapon_bonus_veteran);
    assert!(!row.weapon_bonus_elite);
    assert!(row.weapon_bonus_hero);
    assert!(row.weapon_bonus_player_upgrade);
    assert_eq!(row.rider_change_weapon_set.as_deref(), Some("WEAPON_RIDER2"));
    assert_eq!(row.rider_change_active_slot, Some(2));
    assert_eq!(row.rider_change_model_condition_mask, 0x77);
    assert_eq!(row.rider_change_object_status_mask, 0x55);
    assert_eq!(
        row.rider_change_locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        row.rider_change_locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(row.combat_cycle_rider, 2);
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"WSFL"),
        "typed-only current emission must drain WSFL from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.weapon_sets,
        snapshot.lifecycle_records.weapon_sets
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed WSFL decode"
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
        restored.rider_change_weapon_set.as_deref(),
        Some("WEAPON_RIDER2")
    );
    assert_eq!(restored.rider_change_active_slot, Some(2));
    assert_eq!(restored.rider_change_model_condition_mask, 0x77);
    assert_eq!(restored.rider_change_object_status_mask, 0x55);
    assert_eq!(
        restored.rider_change_locomotor_set.as_deref(),
        Some("RiderLocomotorSet")
    );
    assert_eq!(
        restored.rider_change_locomotor_name.as_deref(),
        Some("RiderLocomotor")
    );
    assert_eq!(restored.combat_cycle_rider, 2);
    assert!(
        restored
            .applied_upgrades
            .contains("ARMORSET_CRATEUPGRADE_ONE")
    );
}

#[test]
fn sabl_archive_round_trip_uses_typed_record_without_legacy_frame() {
    use crate::game_logic::host_hero_abilities::{
        LeftoverSaChannel, LeftoverSaKind, LeftoverSaPhase,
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
    source.hero_abilities_mut().set_leftover_channel(
        burton_id,
        LeftoverSaChannel {
            target_id: barracks_id,
            kind: LeftoverSaKind::PlantTimed,
            phase: LeftoverSaPhase::Unpacking,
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
        hijacker.hijacker_was_airborne = true;
        hijacker.hijacker_eject_pos = Some(Vec3::new(-0.0, f32::MIN_POSITIVE, 6.0));
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .ability_hijack
        .clone()
        .expect("typed SABL record");
    let crate::save_load::snapshot::LifecycleRecordPayload::AbilityHijacks(sabl) = &typed.payload
    else {
        panic!("SABL must emit typed state")
    };
    let ranger_row = sabl
        .abilities
        .iter()
        .find(|row| row.object_id == ranger_id)
        .expect("seeded ranger SABL row");
    assert_eq!(
        ranger_row.capture.expect("capture row").remaining_seconds_bits,
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(ranger_row.capture_flash_phase_bits, (-0.0f32).to_bits());
    assert!(ranger_row.using_ability);
    let burton_row = sabl
        .abilities
        .iter()
        .find(|row| row.object_id == burton_id)
        .expect("seeded burton SABL row");
    assert_eq!(
        burton_row.charge_plant_unpack_remaining_seconds_bits,
        Some(1.0e-42f32.to_bits())
    );
    assert_eq!(burton_row.pending_plant_kind, Some(0));
    assert_eq!(burton_row.pending_plant_target_id, barracks_id.0);
    let leftover = burton_row.leftover.expect("leftover plant row");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, LeftoverSaKind::PlantTimed);
    assert_eq!(leftover.phase, LeftoverSaPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds_bits, 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);
    let hijack_row = sabl
        .hijackers
        .iter()
        .find(|row| row.object_id == hijacker_id)
        .expect("seeded hijacker SABL row");
    assert_eq!(hijack_row.hijack_vehicle_id, vehicle_id.0);
    assert!(hijack_row.hijacker_in_vehicle);
    assert!(hijack_row.hijacker_update_active);
    assert!(hijack_row.hijacker_was_airborne);
    assert_eq!(
        hijack_row.hijacker_eject_pos_bits,
        Some([
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
            6.0f32.to_bits(),
        ])
    );
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"SABL"),
        "typed-only current emission must drain SABL from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.ability_hijack,
        snapshot.lifecycle_records.ability_hijack
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed SABL decode"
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
        .leftover_channel(burton_id)
        .copied()
        .expect("restored leftover channel");
    assert_eq!(leftover.target_id, barracks_id);
    assert_eq!(leftover.kind, LeftoverSaKind::PlantTimed);
    assert_eq!(leftover.phase, LeftoverSaPhase::Unpacking);
    assert_eq!(leftover.remaining_seconds.to_bits(), 2.5f32.to_bits());
    assert!(leftover.unstealthed);
    assert_eq!(leftover.special_object_id, Some(charge_id));
    assert!(leftover.do_disable_fx_particles);

    let hijacker = receiving
        .host_object(hijacker_id)
        .expect("restored hijacker");
    assert_eq!(hijacker.hijack_vehicle_id, Some(vehicle_id));
    assert!(hijacker.hijacker_in_vehicle);
    assert!(hijacker.hijacker_update_active);
    assert!(hijacker.hijacker_was_airborne);
    let eject = hijacker.hijacker_eject_pos.expect("restored eject position");
    assert_eq!(eject.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(eject.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(eject.z.to_bits(), 6.0f32.to_bits());
    assert!(hijacker.status.masked && hijacker.drawable_hidden);
    assert!(
        receiving
            .host_object(vehicle_id)
            .expect("restored tank")
            .status
            .hijacked
    );
}


#[test]
fn dpls_archive_round_trip_uses_typed_record_without_legacy_frame() {
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{HostParadropKind, PARADROP_RESIDUAL_TEMPLATE};
    use crate::game_logic::host_sneak_attack::{
        GLA_SNEAK_TUNNEL_TEMPLATE, HostSneakAttackKind, PendingSneakShockwave,
    };

    let mut source = GameLogic::new();
    let paradrop_id = source.host_paradrops.queue(
        HostParadropKind::AmericaParadrop,
        ObjectId(9),
        Team::USA,
        Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42f32),
        10,
        PARADROP_RESIDUAL_TEMPLATE,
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
    let crate::save_load::snapshot::LifecycleRecordPayload::DeliverPayloads(dpls) = &typed.payload
    else {
        panic!("DPLS must emit typed state")
    };
    assert_eq!(dpls.paradrop_missions.len(), 1);
    assert_eq!(dpls.paradrop_missions[0].id, paradrop_id);
    assert_eq!(
        dpls.paradrop_missions[0].target_position_bits,
        [
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
        ]
    );
    assert_eq!(dpls.leaflet_missions.len(), 1);
    assert_eq!(dpls.leaflet_missions[0].id, leaflet_id);
    assert_eq!(
        dpls.leaflet_missions[0].target_position_bits,
        [
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(dpls.sneak_missions.len(), 1);
    assert_eq!(dpls.sneak_missions[0].id, sneak_id);
    assert_eq!(
        dpls.sneak_missions[0].target_position_bits,
        [
            f32::MIN_POSITIVE.to_bits(),
            1.0e-42f32.to_bits(),
            (-0.0f32).to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_missions[0].placement_angle_bits,
        (-0.0f32).to_bits()
    );
    assert_eq!(
        dpls.sneak_missions[0].shockwave_damage_total_bits,
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(dpls.sneak_pending_shockwaves.len(), 1);
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].target_position_bits,
        [
            (-0.0f32).to_bits(),
            1.0e-42f32.to_bits(),
            f32::MIN_POSITIVE.to_bits(),
        ]
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].damage_bits,
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        dpls.sneak_pending_shockwaves[0].radius_bits,
        1.0e-42f32.to_bits()
    );
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"DPLS"),
        "typed-only current emission must drain DPLS from lifecycle_tail"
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
fn msrt_sckp_archive_round_trip_uses_typed_records_without_legacy_frames() {
    use crate::game_logic::host_checkpoint_update::{
        CheckpointDoorAnim, HostCheckpointUpdateData,
    };
    use crate::game_logic::host_countermeasures::{
        HostCountermeasuresState, PendingCountermeasureFlareSpawn,
    };
    use crate::game_logic::host_enemy_near::HostEnemyNearData;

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
    let mut flares = HostCountermeasuresState::full_load();
    flares.available = 12;
    flares.active = 4;
    flares.reaction_frame = 44;
    flares.reaction_armed = true;
    source.countermeasures.restore_state(jet, flares);
    source.countermeasures.restore_pending_flare_spawns(vec![
        PendingCountermeasureFlareSpawn { aircraft_id: jet, frame: 40, volley_index: 1 },
    ]);
    {
        let object = source.host_object_mut(gate).expect("gate");
        let mut data = object.checkpoint_update.clone().unwrap_or_else(HostCheckpointUpdateData::default);
        data.ally_near = true;
        data.scan_delay = 17;
        data.open = true;
        data.door_anim = CheckpointDoorAnim::Opening;
        data.max_minor_radius = -0.0;
        data.path_radius = 1.0e-42;
        data.vision_range = f32::MIN_POSITIVE;
        object.checkpoint_update = Some(data);
    }
    {
        let object = source.host_object_mut(wall).expect("wall");
        let mut data = object.enemy_near.clone().unwrap_or_else(HostEnemyNearData::default);
        data.enemy_near = true;
        data.model_enemy_near = true;
        data.scan_delay = 11;
        data.vision_range = -0.0;
        object.enemy_near = Some(data);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.lifecycle_records.module_runtimes.clone().expect("typed MSRT record");
    let crate::save_load::snapshot::LifecycleRecordPayload::ModuleRuntimes(msrt) = &typed.payload else {
        panic!("MSRT must emit typed state")
    };
    let checkpoint = msrt.checkpoints.iter().find(|row| row.object_id == gate).expect("checkpoint row");
    assert_eq!(checkpoint.max_minor_radius_bits, (-0.0f32).to_bits());
    assert_eq!(checkpoint.path_radius_bits, 1.0e-42f32.to_bits());
    assert_eq!(checkpoint.vision_range_bits, f32::MIN_POSITIVE.to_bits());
    let typed = snapshot.lifecycle_records.score_keeper.clone().expect("typed SCKP record");
    let crate::save_load::snapshot::LifecycleRecordPayload::ScoreKeepers(sckp) = &typed.payload else {
        panic!("SCKP must emit typed state")
    };
    assert_eq!(sckp.players.len(), 1);
    assert_eq!(sckp.players[0].money_earned, 500);
    assert_eq!(sckp.players[0].units_destroyed, 2);
    for tag in [b"MSRT", b"SCKP"] {
        assert!(
            !snapshot.lifecycle_tail.windows(4).any(|window| window == tag),
            "typed-only current emission must drain {tag:?} from lifecycle_tail"
        );
    }

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(decoded.snapshot.lifecycle_records.module_runtimes, snapshot.lifecycle_records.module_runtimes);
    assert_eq!(decoded.snapshot.lifecycle_records.score_keeper, snapshot.lifecycle_records.score_keeper);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed MSRT/SCKP decode"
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
    let checkpoint = receiving.host_object(gate).expect("gate").checkpoint_update.as_ref().expect("checkpoint");
    assert_eq!(checkpoint.max_minor_radius.to_bits(), (-0.0f32).to_bits());
    assert_eq!(checkpoint.path_radius.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(checkpoint.vision_range.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(checkpoint.door_anim, CheckpointDoorAnim::Opening);
    let enemy = receiving.host_object(wall).expect("wall").enemy_near.as_ref().expect("enemy near");
    assert!(enemy.enemy_near);
    assert_eq!(enemy.vision_range.to_bits(), (-0.0f32).to_bits());
    let player = receiving.get_player(0).expect("player");
    assert_eq!(player.statistics.money_earned(), 500);
    assert_eq!(player.statistics.resources_spent(), 125);
    assert_eq!(player.statistics.units_destroyed(), 2);
    assert_eq!(player.statistics.units_destroyed_self(), 1);
}

#[test]
fn named_chunk_save_info_derives_cpp_display_label_from_description() {
    let source = GameLogic::new();
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .expect("snapshot");
    let mut info = fixture_save_info();
    info.display_name = "Authored row label that C++ never saved".into();
    info.description = "Player-entered save description".into();
    let archive = encode_snapshot_archive(&snapshot, &info);
    let parsed = parse_named_chunk_save_info(&archive).expect("parse save info");
    assert_eq!(parsed.display_name, "Player-entered save description");

    info.description.clear();
    info.map_name = "Maps/Naval/NavalExample.map".into();
    let archive = encode_snapshot_archive(&snapshot, &info);
    let parsed = parse_named_chunk_save_info(&archive).expect("parse fallback save info");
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
    let crate::save_load::snapshot::LifecycleRecordPayload::BridgeBehavior(brbh) = &typed.payload else {
        panic!("BRBH must emit typed state")
    };
    assert_eq!(brbh.registry.spans.len(), 1);
    let row = &brbh.registry.spans[0].span;
    assert_eq!(row.from_left_bits[0], (-0.0f32).to_bits());
    assert_eq!(row.from_left_bits[1], f32::MIN_POSITIVE.to_bits());
    assert_eq!(row.from_left_bits[2], 1.0e-42f32.to_bits());
    assert_eq!(row.scaffold_anims[0].rise_to_bits[0], 1.0e-42f32.to_bits());
    assert_eq!(row.scaffold_anims[0].rise_to_bits[1], (-0.0f32).to_bits());
    assert_eq!(row.scaffold_anims[0].vertical_speed_bits, (-0.0f32).to_bits());
    assert!(
        !snapshot.lifecycle_tail.windows(4).any(|window| window == b"BRBH"),
        "typed-only current emission must drain BRBH from lifecycle_tail"
    );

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
        object.do_final_position = true;
        object.final_position = Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42);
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
    let crate::save_load::snapshot::LifecycleRecordPayload::AiTeams(
        crate::save_load::snapshot::AiTeamRecordSnapshot::V19(tmai),
    ) = &typed.payload
    else {
        panic!("TMAI must emit typed v19 state")
    };
    let v11 = &tmai
        .previous
        .previous
        .previous
        .previous
        .previous
        .previous
        .previous;
    let order = v11
        .ai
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
    let movement = v11
        .movement_runtime
        .iter()
        .find(|row| row.receiver == ranger.0)
        .expect("movement row");
    assert_eq!(movement.goal_object, Some(depot.0));
    assert_eq!(movement.path_goal_position.unwrap()[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(movement.path_timestamp, 555);
    assert_eq!(tmai.position_cells[0].cell, (8, 9));
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"TMAI"),
        "typed-only current emission must drain TMAI from lifecycle_tail"
    );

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
    assert!(restored.do_final_position);
    assert_eq!(restored.final_position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.final_position.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.final_position.z.to_bits(), 1.0e-42f32.to_bits());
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
fn oxfr_archive_round_trip_uses_typed_record_without_legacy_frame() {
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
    let typed = snapshot
        .lifecycle_records
        .object_module_xfer
        .clone()
        .expect("typed OXFR record");
    assert_eq!(typed.version, 13);
    assert!(matches!(
        typed.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::ObjectModuleXfer(
            crate::save_load::snapshot::ObjectModuleXferRecordSnapshot::V13(_)
        )
    ));
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"OXFR"),
        "typed-only current emission must drain OXFR from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.object_module_xfer,
        snapshot.lifecycle_records.object_module_xfer
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed OXFR decode"
    );

    let mut restored = GameLogic::new();
    restored
        .templates
        .insert("ArchiveOxfrBus".into(), ThingTemplate::new("ArchiveOxfrBus"));
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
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
    let typed = snapshot
        .lifecycle_records
        .object_xfer
        .clone()
        .expect("typed OXOB record");
    assert_eq!(typed.version, 28);
    assert!(matches!(
        typed.payload,
        crate::save_load::snapshot::LifecycleRecordPayload::ObjectXfer(
            crate::save_load::snapshot::ObjectXferRecordSnapshot::V28(_)
        )
    ));
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|window| window == b"OXOB"),
        "typed-only current emission must drain OXOB from lifecycle_tail"
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.object_xfer,
        snapshot.lifecycle_records.object_xfer
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed OXOB decode"
    );

    let mut restored = GameLogic::new();
    restored.templates.insert(
        "ArchiveOxobInfantry".into(),
        ThingTemplate::new("ArchiveOxobInfantry"),
    );
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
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
