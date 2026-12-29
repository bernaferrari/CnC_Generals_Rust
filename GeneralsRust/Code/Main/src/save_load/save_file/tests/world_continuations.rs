//! Typed lifecycle records in the named save archive.

use super::*;

#[test]
fn versioned_archive_roundtrip_preserves_body_rules() {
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
    let typed = snapshot.body_rules;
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
        archive.snapshot.body_rules,
        typed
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
    template.body.body_kind = Some(crate::game_logic::thing::BodyKind::Highlander);
    template.docking.repair_dock_frames_for_full_heal = Some(2.5);
    source.definitions.templates.insert("BodyArchive".into(), template);
    let id = source
        .create_object("BodyArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().motion.pathfind_layer = 3;
    source
        .host_object_mut(id)
        .unwrap()
        .restore_repair_dock_state(2.5, Some(crate::game_logic::ObjectId(900)), 0.25);
    source.host_object_mut(id).unwrap().transit.passengers.frame_exit_not_busy = 88;
    source
        .host_object_mut(id)
        .unwrap()
        .armament.firing.leech_range_active_secondary = true;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let object = &snapshot.objects[&id];
    let body_kind = object.lifecycle.body_kind;
    let shape = object.lifecycle.geometry_shape.expect("saved Object shape");
    let typed_order = &snapshot.lifecycle_records.object_order;
    let typed_repair = object.lifecycle.repair_dock.expect("saved RepairDock");
    let typed_weapon_leech = object.leech_range_active;
    assert_eq!(typed_order, &[id]);
    assert_eq!(typed_repair.last_repair, Some(crate::game_logic::ObjectId(900)));
    assert_eq!(typed_repair.health_per_frame_bits, 0.25f32.to_bits());
    assert_eq!(typed_weapon_leech, [false, true, false]);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    let restored_object = &archive.snapshot.objects[&id];
    assert_eq!(restored_object.lifecycle.body_kind, body_kind);
    assert_eq!(restored_object.lifecycle.geometry_shape, Some(shape));
    assert_eq!(restored_object.lifecycle.current_layer, Some(3));
    assert_eq!(restored_object.lifecycle.frame_exit_not_busy, 88);
    assert_eq!(
        &archive.snapshot.lifecycle_records.object_order,
        typed_order,
        "typed OLST state must survive compressed archive encoding"
    );
    assert_eq!(
        restored_object.lifecycle.repair_dock,
        Some(typed_repair),
        "the owning Object must retain its repair cache through compression"
    );
    assert_eq!(
        restored_object.leech_range_active,
        typed_weapon_leech,
        "the owning Object must retain its weapon leech state through compression"
    );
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
        generals_sim::resource_gathering::WarehouseCripplingState::new(200.0, 100, 130),
    )]);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .warehouse_crippling
        .clone()
        .expect("typed WHCR continuation must be captured");
    assert_eq!(typed[0].0, warehouse);
    assert_eq!(typed[0].1.last_health.to_bits(), 200.0f32.to_bits());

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
    assert_eq!(states[0].1.deadlines.healing_suppressed_until_frame, 100);
    assert_eq!(states[0].1.deadlines.next_healing_frame, 130);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_cleanup_hazard_record() {
    let mut source = GameLogic::new();
    source.special_ops.tactical_powers.cleanup_areas.set_cleanup_area_parameters(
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
    let orders = restored.special_ops.tactical_powers.cleanup_areas.orders();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].caster_id, ObjectId(7));
    assert_eq!(orders[0].location, glam::Vec3::new(120.0, 0.0, 40.0));
    assert_eq!(orders[0].move_range, 300.0);
    assert_eq!(orders[0].next_shot_frame, 88);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_power_plant_rods_record() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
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
    let typed = snapshot.objects[&plant]
        .power_plant_rods
        .expect("power_plant_rods continuation must be captured");
    assert!(typed.extended);
    assert_eq!(typed.done_frame, 120);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.objects[&plant].power_plant_rods,
        Some(typed),
        "power_plant_rods state must survive compressed archive encoding"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed PPRD decode"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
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
    source.definitions.templates.insert(
        "RebuildHoleArchive".to_string(),
        ThingTemplate::new("RebuildHoleArchive"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let hole = source
        .create_object("RebuildHoleArchive", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(hole).unwrap();
        object.life.rebuild_hole.present = true;
        object.life.rebuild_hole.template_name = Some("GLABarracks".to_string());
        object.life.rebuild_hole.ready_frame = 780;
        object.life.rebuild_hole.spawner_id = Some(ObjectId(11));
        object.life.rebuild_hole.worker_id = Some(ObjectId(22));
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.objects[&hole]
        .rebuild_hole
        .clone()
        .expect("rebuild_hole continuation must be captured");
    assert_eq!(typed.template_name.as_deref(), Some("GLABarracks"));
    assert_eq!(typed.ready_frame, 780);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.objects[&hole].rebuild_hole.as_ref(),
        Some(&typed),
        "rebuild_hole state must survive compressed archive encoding"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed RHBH decode"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::GLA, "GLA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(hole).unwrap();
    assert!(object.life.rebuild_hole.present);
    assert_eq!(
        object.life.rebuild_hole.template_name.as_deref(),
        Some("GLABarracks")
    );
    assert_eq!(object.life.rebuild_hole.ready_frame, 780);
    assert_eq!(object.life.rebuild_hole.spawner_id, Some(ObjectId(11)));
    assert_eq!(object.life.rebuild_hole.worker_id, Some(ObjectId(22)));
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_production_door_record() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "ProductionDoorArchive".to_string(),
        ThingTemplate::new("ProductionDoorArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let factory = source
        .create_object("ProductionDoorArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(factory).unwrap();
        object.work.production.production_doors.phases = [1, 0, 0, 0];
        object.work.production.production_doors.phase_end_frames = [140, 0, 0, 0];
        object.work.production.production_doors.hold_opens[0] = true;
        object.work.construction.complete_clear_frame = 90;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.objects[&factory].production_door.unwrap();
    assert_eq!(typed.doors.phases, [1, 0, 0, 0]);
    assert_eq!(typed.doors.phase_end_frames, [140, 0, 0, 0]);

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.objects[&factory].production_door,
        Some(typed),
        "production-door state must survive compressed archive encoding"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after production-door decode"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(factory).unwrap();
    assert_eq!(object.work.production.production_doors.phases, [1, 0, 0, 0]);
    assert_eq!(object.work.production.production_doors.phase_end_frames, [140, 0, 0, 0]);
    assert!(object.work.production.production_doors.hold_opens[0]);
    assert_eq!(object.work.construction.complete_clear_frame, 90);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_stealth_detector_record() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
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
        object.sensors.detector.next_scan_frame = 42;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.objects[&detector].stealth_detector.unwrap();
    assert_eq!(typed.range.to_bits(), 500.0f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.objects[&detector].stealth_detector,
        Some(typed),
        "stealth-detector state must survive compressed archive encoding"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after stealth-detector decode"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(detector).unwrap();
    assert!(object.sensors.detector.enabled);
    assert_eq!(object.sensors.detector.range, 500.0);
    assert_eq!(object.sensors.detector.rate_frames, 15);
    assert_eq!(object.sensors.detector.next_scan_frame, 42);
}

#[test]
fn versioned_archive_roundtrip_restores_turret_aim_from_object_runtime() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "TurretArchive".to_string(),
        ThingTemplate::new("TurretArchive"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let turret = source
        .create_object("TurretArchive", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(turret).unwrap();
        object.turrets.turret_ai.turret_enabled = true;
        object.turrets.turret_ai.turret_angle_deg = 45.0;
        object.turrets.turret_ai.turret_pitch_deg = 8.0;
        object.turrets.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
        object.turrets.turret_ai.turret_target_id = Some(crate::game_logic::ObjectId(9));
        object.turrets.turret_ai.turret_holding = true;
        object.turrets.turret_ai.turret_hold_until_frame = 240;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(encode_versioned_archive(&archive), encoded);

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(turret).unwrap();
    assert_eq!(object.turrets.turret_ai.turret_angle_deg, 45.0);
    assert_eq!(object.turrets.turret_ai.turret_pitch_deg, 8.0);
    assert_eq!(
        object.turrets.turret_ai.turret_substate,
        crate::game_logic::object::TurretSubState::Aim
    );
    assert_eq!(
        object.turrets.turret_ai.turret_target_id,
        Some(crate::game_logic::ObjectId(9))
    );
    assert!(object.turrets.turret_ai.turret_holding);
    assert_eq!(object.turrets.turret_ai.turret_hold_until_frame, 240);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_stealth_grant_record() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "GrantArchive".to_string(),
        ThingTemplate::new("GrantArchive"),
    );
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let grant = source
        .create_object("GrantArchive", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let object = source.host_object_mut(grant).unwrap();
        object.sensors.concealment.innate_stealth = true;
        object.sensors.stealth_update.enabled = true;
        object.sensors.concealment.stealth_update_awake = true;
        object.sensors.stealth_update.frames_granted = 42;
        object.sensors.stealth_update.allowed_frame = 17;
        object.sensors.stealth_update.detection_expires_frame = 103;
        object.sensors.stealth_update.next_black_market_check_frame = 777;
        object.sensors.stealth_update.pulse_phase_rate = 0.2;
        object.sensors.stealth_update.pulse_phase = 1.25;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot.objects[&grant].stealth;
    assert_eq!(typed.runtime.pulse_phase.to_bits(), 1.25f32.to_bits());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(
        archive.snapshot.objects[&grant].stealth,
        typed,
        "typed stealth state must survive compressed archive encoding"
    );
    assert_eq!(
        encode_versioned_archive(&archive),
        encoded,
        "compressed archive must re-encode to exact bits after typed stealth decode"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::GLA, "GLA", true));
    builder
        .restore_from_snapshot(&archive.snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(grant).unwrap();
    assert!(object.sensors.concealment.innate_stealth);
    assert!(object.sensors.stealth_update.enabled);
    assert!(object.sensors.concealment.stealth_update_awake);
    assert_eq!(object.sensors.stealth_update.frames_granted, 42);
    assert_eq!(object.sensors.stealth_update.allowed_frame, 17);
    assert_eq!(object.sensors.stealth_update.detection_expires_frame, 103);
    assert_eq!(object.sensors.stealth_update.next_black_market_check_frame, 0);
    assert_eq!(object.sensors.stealth_update.pulse_phase_rate, 0.2);
    assert_eq!(object.sensors.stealth_update.pulse_phase, 1.25);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_helix_napalm_record() {
    let mut source = GameLogic::new();
    source.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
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
    assert_eq!(restored.weapons.bombs.helix_napalm.active_count(), 1);
    assert_eq!(
        restored.weapons.bombs.helix_napalm.active_zones()[0].position.x.to_bits(),
        120.0f32.to_bits()
    );
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_firewall_record() {
    let mut source = GameLogic::new();
    source.weapons.bombs.fire_walls.activate(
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
    assert_eq!(restored.weapons.bombs.fire_walls.active_count(), 1);
    let wall = &restored.weapons.bombs.fire_walls.active_walls()[0];
    assert_eq!(wall.target_position.x.to_bits(), 80.0f32.to_bits());
    assert_eq!(wall.expires_frame, 125);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_angry_mob_record() {
    let mut source = GameLogic::new();
    source.special_ops.unit_abilities.angry_mobs.sync_mobs(
        &[(ObjectId(7), Team::GLA, Vec3::new(40.0, 0.0, 12.0), 1)],
        30,
    );
    {
        let mob = &mut source.special_ops.unit_abilities.angry_mobs.active_mobs_mut()[0];
        mob.next_tick_frame = 42;
        mob.total_damage_applied = 17.0;
        mob.damage_applications = 2;
    }
    source.special_ops.unit_abilities.angry_mobs.members_spawned = 5;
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
    assert_eq!(restored.special_ops.unit_abilities.angry_mobs.active_count(), 1);
    let mob = &restored.special_ops.unit_abilities.angry_mobs.active_mobs()[0];
    assert_eq!(mob.object_id, ObjectId(7));
    assert_eq!(mob.next_tick_frame, 42);
    assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_inferno_fire_record() {
    let mut source = GameLogic::new();
    source.weapons.bombs.inferno_fire_zones.spawn_zone(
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
    assert_eq!(restored.weapons.bombs.inferno_fire_zones.active_count(), 1);
    let zone = &restored.weapons.bombs.inferno_fire_zones.active_zones()[0];
    assert_eq!(zone.source_object, ObjectId(7));
    assert!(zone.upgraded);
    assert_eq!(zone.damage_per_tick, 7.5);
}

#[test]
fn versioned_archive_roundtrip_preserves_typed_gps_scrambler_record() {
    let mut source = GameLogic::new();
    let id = source.special_ops.tactical_powers.gps_scramblers.alloc_id();
    source.special_ops.tactical_powers.gps_scramblers.record_activation(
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
    assert_eq!(restored.special_ops.tactical_powers.gps_scramblers.activations().len(), 1);
    assert_eq!(restored.special_ops.tactical_powers.gps_scramblers.activations()[0].grants, 3);
}

#[test]
fn versioned_archive_roundtrip_restores_exact_original_garrison_team() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "Garrison owner", true));
    let mut template = ThingTemplate::new("GarrisonArchive");
    template.add_kind_of(KindOf::Structure).set_health(1000.0);
    source.definitions.templates.insert(template.name.clone(), template);
    let object_id = source
        .create_object_for_player("GarrisonArchive", 1, Vec3::ZERO)
        .unwrap();
    let object = source.host_object_mut(object_id).unwrap();
    let team_id = object.identity.team_instance_id.unwrap();
    let team_name = object.identity.team_instance_name.clone();
    let building = object.work.building_data.as_mut().unwrap();
    building.original_team_instance_id = Some(team_id);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    use crate::save_load::snapshot::ObjectTypeSnapshot;
    let saved_team = |world: &WorldSnapshot| {
        let ObjectTypeSnapshot::Building(building) = &world.objects[&object_id].object_type else {
            panic!("garrison must be captured on its building");
        };
        building.original_garrison_team_id
    };
    assert_eq!(saved_team(&snapshot), Some(team_id));

    let bytes = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&bytes);
    assert_eq!(saved_team(&archive.snapshot), Some(team_id));
    assert_eq!(encode_versioned_archive(&archive), bytes);

    let mut receiver = GameLogic::new();
    receiver.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&archive.snapshot, &mut receiver).unwrap();
    let restored = receiver.host_object(object_id).unwrap().work.building_data.as_ref().unwrap();
    assert_eq!(restored.original_team_instance_id, Some(team_id));
    let restored_name = receiver.team_factory.with_read_without_flushing(|factory| {
        let team = factory.instances().find_by_id(team_id).unwrap();
        let name = team.read().unwrap().get_name().to_owned();
        name
    }).unwrap();
    assert_eq!(restored_name, team_name);

    let mut corrupt = archive.snapshot;
    let ObjectTypeSnapshot::Building(building) =
        &mut corrupt.objects.get_mut(&object_id).unwrap().object_type
    else {
        panic!("expected saved building");
    };
    building.original_garrison_team_id = Some(u32::MAX);
    receiver.set_current_frame(77);
    assert!(builder.restore_from_snapshot(&corrupt, &mut receiver).is_err());
    assert_eq!(receiver.get_current_frame(), 77);
    assert_eq!(
        receiver.host_object(object_id).unwrap().work.building_data.as_ref().unwrap().original_team_instance_id,
        Some(team_id)
    );
}

#[test]
fn versioned_archive_restores_academy_counters_to_the_correct_player() {
    use game_engine::common::system::kind_of::KindOfMask;

    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "First", true));
    source.add_player(Player::new(2, Team::China, "Second", false));
    source
        .get_player_mut(2)
        .unwrap()
        .academy_stats
        .record_production_at(KindOfMask::FS_SUPPLY_CENTER.bits(), false, 9000);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.world_runtime.side_scripts.is_some());

    let encoded = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let archive = decode_versioned_archive(&encoded);
    assert_eq!(archive.snapshot.player_team, snapshot.player_team);
    assert_eq!(
        archive.snapshot.world_runtime.side_scripts,
        snapshot.world_runtime.side_scripts,
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&archive.snapshot, &mut receiving)
        .unwrap();
    assert!(!receiving.get_player(1).unwrap().academy_stats.had_a_supply_center());
    assert!(receiving.get_player(2).unwrap().academy_stats.had_a_supply_center());
    for id in [1, 2] {
        assert_eq!(
            receiving.get_player(id).unwrap().academy_stats,
            source.get_player(id).unwrap().academy_stats.snapshot(),
        );
    }

    let mut bad = archive.snapshot;
    bad.players.push(bad.players[0].clone());
    let prior = receiving.get_player(2).unwrap().academy_stats.snapshot();
    assert!(builder.restore_from_snapshot(&bad, &mut receiving).is_err());
    assert_eq!(receiving.get_player(2).unwrap().academy_stats, prior);
}

#[test]
fn malformed_world_records_are_rejected_before_restore() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "Owner", true));
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    for corrupt in [
        |bad: &mut WorldSnapshot| bad.players.push(bad.players[0].clone()),
        |bad: &mut WorldSnapshot| {
            bad.a10_flight.as_mut().unwrap().lighting.time_of_day = u8::MAX;
        },
        |bad: &mut WorldSnapshot| {
            bad.player_team.players.as_mut().unwrap().host_starting_cash_source = None;
        },
    ] {
        let mut bad = builder.create_world_snapshot(&source).unwrap();
        corrupt(&mut bad);
        assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&bad).is_err());
    }
}
