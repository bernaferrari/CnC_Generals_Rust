//! Typed lifecycle records in the named save archive.

use super::*;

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
