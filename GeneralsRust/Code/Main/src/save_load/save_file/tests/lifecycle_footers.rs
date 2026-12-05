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
        typed,
        crate::save_load::snapshot::BodyRulesSnapshot::Receiving {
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
    assert_eq!(typed[0].object_id, id);
    assert_eq!(typed_order, [id]);
    assert_eq!((typed_layers[0].object_id, typed_layers[0].layer), (id, 3));
    assert_eq!(typed_geometry[0].object_id, id);
    assert_eq!(typed_repair[0].last_repair.0, 900);
    assert_eq!(typed_repair[0].health_per_frame_bits, 0.25f32.to_bits());
    assert_eq!(typed_transport_exit[0].frame_exit_not_busy, 88);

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
    assert_eq!(id, typed_transport_exit[0].object_id);
    assert_eq!(id, typed_weapon_leech[0].object_id);
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed decode"
    );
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
    assert_eq!(typed[0].object_id, warehouse);
    assert_eq!(typed[0].last_health_bits, 200.0f32.to_bits());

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
    source.host_objects_mut().replace_power_plant_rods(
        plant,
        Some(generals_sim::object::PowerPlantRods {
            extended: true,
            done_frame: 120,
        }),
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .power_plant_rods
        .clone()
        .expect("typed PPRD continuation must be captured");
    let rows = &typed;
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
    let rods = restored
        .host_objects()
        .power_plant_rods(plant)
        .expect("restored rods continuation");
    assert!(rods.extended);
    assert_eq!(rods.done_frame, 120);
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
    let rows = &typed;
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
        object.production_doors.phases = [1, 0, 0, 0];
        object.production_doors.phase_end_frames = [140, 0, 0, 0];
        object.production_doors.hold_opens[0] = true;
        object.construction_complete_clear_frame = 90;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .production_doors
        .clone()
        .expect("typed PDRP continuation must be captured");
    let rows = &typed;
    assert_eq!(rows[0].object_id, factory);
    assert_eq!(rows[0].doors.phases, [1, 0, 0, 0]);
    assert_eq!(rows[0].doors.phase_end_frames, [140, 0, 0, 0]);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.production_doors.as_ref(),
        Some(&typed),
        "typed PDRP state must survive compressed archive encoding"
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
    assert_eq!(object.production_doors.phases, [1, 0, 0, 0]);
    assert_eq!(object.production_doors.phase_end_frames, [140, 0, 0, 0]);
    assert!(object.production_doors.hold_opens[0]);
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
        object.detector.next_scan_frame = 42;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let rows = snapshot
        .lifecycle_records
        .stealth_detector
        .as_ref()
        .expect("typed SDEN continuation must be captured");
    assert_eq!(rows[0].object_id, detector);
    assert_eq!(rows[0].detection_range_bits, 500.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.stealth_detector.as_ref(),
        Some(rows),
        "typed SDEN state must survive compressed archive encoding"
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
    assert!(object.detector.enabled);
    assert_eq!(object.detector.range, 500.0);
    assert_eq!(object.detector.rate_frames, 15);
    assert_eq!(object.detector.next_scan_frame, 42);
}

#[test]
fn versioned_archive_roundtrip_restores_turret_aim_from_object_runtime() {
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
    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(encode_versioned_archive(&archive), encoded);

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
    let rows = &typed;
    assert_eq!(rows[0].object_id, grant);
    assert_eq!(rows[0].pulse_phase_bits, 1.25f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.stealth_grant.as_ref(),
        Some(&typed),
        "typed STLG state must survive compressed archive encoding"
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
    let payload = snapshot
        .lifecycle_records
        .helix_napalm
        .as_ref()
        .expect("typed FSGM continuation must be captured");
    assert_eq!(payload.active.len(), 1);
    assert_eq!(payload.active[0].position_bits[0], 120.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.helix_napalm.as_ref(),
        Some(payload),
        "typed FSGM state must survive compressed archive encoding"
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
    let payload = snapshot
        .lifecycle_records
        .firewall
        .as_ref()
        .expect("typed FWAL continuation must be captured");
    assert_eq!(payload.active.len(), 1);
    assert_eq!(payload.active[0].target_position_bits[0], 80.0f32.to_bits());
    assert!(!payload.active[0].segments.is_empty());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.firewall.as_ref(),
        Some(payload),
        "typed FWAL state must survive compressed archive encoding"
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
    let payload = snapshot
        .lifecycle_records
        .angry_mob
        .as_ref()
        .expect("typed AMOB continuation must be captured");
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
        Some(payload),
        "typed AMOB state must survive compressed archive encoding"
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
    let payload = snapshot
        .lifecycle_records
        .inferno_fire
        .as_ref()
        .expect("typed INFR continuation must be captured");
    assert_eq!(payload.zones.len(), 1);
    assert_eq!(payload.zones[0].source_object, ObjectId(7));
    assert_eq!(payload.zones[0].damage_per_tick_bits, 7.5f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.inferno_fire.as_ref(),
        Some(payload),
        "typed INFR state must survive compressed archive encoding"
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
    let payload = snapshot
        .lifecycle_records
        .gps_scrambler
        .as_ref()
        .expect("typed GPSG continuation must be captured");
    assert_eq!(payload.activations.len(), 1);
    assert_eq!(payload.activations[0].radius_bits, 50.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_records.gps_scrambler.as_ref(),
        Some(payload),
        "typed GPSG state must survive compressed archive encoding"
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
fn versioned_archive_roundtrip_restores_exact_original_garrison_team() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "Garrison owner", true));
    let mut template = ThingTemplate::new("GarrisonArchive");
    template.add_kind_of(KindOf::Structure).set_health(1000.0);
    source.templates.insert(template.name.clone(), template);
    let object_id = source
        .create_object_for_player("GarrisonArchive", 1, Vec3::ZERO)
        .unwrap();
    let object = source.host_object_mut(object_id).unwrap();
    let team_id = object.team_instance_id.unwrap();
    let team_name = object.team_instance_name.clone();
    let building = object.building_data.as_mut().unwrap();
    building.original_team_instance_id = Some(team_id);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let rows = snapshot.lifecycle_footers.garrison_team_identity.as_ref().unwrap();
    assert_eq!(
        rows.as_slice(),
        [crate::save_load::snapshot::ObjectGarrisonOriginalTeamSnapshot {
            object_id,
            team_instance_id: team_id,
        }]
    );

    let bytes = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&bytes);
    assert_eq!(archive.snapshot.lifecycle_footers.garrison_team_identity.as_ref(), Some(rows));
    assert_eq!(encode_versioned_archive(&archive), bytes);

    let mut receiver = GameLogic::new();
    receiver.templates = source.templates.clone();
    builder.restore_from_snapshot(&archive.snapshot, &mut receiver).unwrap();
    let restored = receiver.host_object(object_id).unwrap().building_data.as_ref().unwrap();
    assert_eq!(restored.original_team_instance_id, Some(team_id));
    let restored_name = receiver.team_factory.with_read_without_flushing(|factory| {
        let team = factory.instances().find_by_id(team_id).unwrap();
        let name = team.read().unwrap().get_name().to_owned();
        name
    }).unwrap();
    assert_eq!(restored_name, team_name);

    let mut corrupt = archive.snapshot;
    corrupt.lifecycle_footers.garrison_team_identity.as_mut().unwrap()[0].team_instance_id = u32::MAX;
    receiver.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&corrupt, &mut receiver).is_err());
    assert_eq!(receiver.get_current_frame(), 77);
    assert_eq!(
        receiver.host_object(object_id).unwrap().building_data.as_ref().unwrap().original_team_instance_id,
        Some(team_id)
    );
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

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.lifecycle_footers, typed,
        "typed schema-66 footer state must survive compressed archive encoding"
    );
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
