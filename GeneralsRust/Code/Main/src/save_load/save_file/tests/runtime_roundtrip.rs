use super::*;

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
        source.definitions.templates.insert(name.into(), ThingTemplate::new(name));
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
    source.special_ops.countermeasures.restore_state(jet, flares);
    source.special_ops.countermeasures.restore_pending_flare_spawns(vec![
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
    receiving.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded.snapshot, &mut receiving).unwrap();
    let loaded_flares = receiving.special_ops.countermeasures.get(jet).expect("restored flares");
    assert_eq!(loaded_flares.available, 12);
    assert_eq!(loaded_flares.active, 4);
    assert_eq!(loaded_flares.reaction_frame, 44);
    assert!(loaded_flares.reaction_armed);
    assert_eq!(receiving.special_ops.countermeasures.pending_flare_spawns().len(), 1);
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
    source.economy.infrastructure.bridge_behavior.register_span(
        span,
        Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42),
        Vec3::new(16.0, 0.0, -4.0),
        Vec3::new(-16.0, 0.0, 4.0),
        Vec3::new(16.0, 0.0, 4.0),
    );
    source.economy.infrastructure.bridge_behavior.bind_towers(
        span,
        [ObjectId(21), ObjectId(22), ObjectId(23), ObjectId(24)],
    );
    assert!(source.economy.infrastructure.bridge_behavior.create_scaffolding(span));
    if let Some(live) = source.economy.infrastructure.bridge_behavior.span_mut(span) {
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
    let restored = receiving.economy.infrastructure.bridge_behavior.span(span).expect("restored span");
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
    assert_eq!(receiving.economy.infrastructure.bridge_behavior.span_id_for(ObjectId(21)), Some(span));
}

#[test]
fn tmai_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    for name in ["ArchiveTmaiRanger", "ArchiveTmaiDepot"] {
        source.definitions.templates.insert(name.into(), ThingTemplate::new(name));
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
        object.motion.navigation.final_position = FinalPosition::new(
            Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42),
            true,
        );
        object.motion.blocking.ignored_obstacle_id = Some(depot);
        object.motion.navigation.path_extra_distance = 1.0e-42;
        object.motion.locomotor.group_speed_factor = -0.0;
        object.motion.locomotor.locomotor_goal_type = crate::game_logic::LocoGoalType::Angle;
        object.motion.locomotor.locomotor_goal_angle = f32::MIN_POSITIVE;
        object.motion.locomotor.desired_speed = 1.0e-42;
        object.motion.collision.can_path_through_units = true;
        object.motion.navigation.is_final_goal = true;
        object.motion.navigation.pathfind_goal_cell = (3, 4);
        object.motion.navigation.pathfind_cur_cell = (8, 9);
        object.motion.navigation.pathfind_goal_layer = 3;
        object.motion.navigation.pathfind_goal_on_ground = false;
        object.motion.navigation.pending_quick_path_goal = true;
        object.set_movement_goal_object(Some(depot));
        object.motion.navigation.path_goal_position = Some(Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42));
        object.motion.navigation.path_timestamp = 555;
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
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving.host_object(ranger).expect("restored ranger");
    assert!(restored.motion.navigation.final_position.is_pending());
    assert_eq!(restored.motion.navigation.final_position.target().x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.motion.navigation.final_position.target().y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.motion.navigation.final_position.target().z.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.motion.blocking.ignored_obstacle_id, Some(depot));
    assert_eq!(restored.motion.navigation.path_extra_distance.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.motion.locomotor.group_speed_factor.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored.motion.locomotor.locomotor_goal_angle.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(restored.motion.locomotor.desired_speed.to_bits(), 1.0e-42f32.to_bits());
    assert!(restored.motion.collision.can_path_through_units);
    assert!(restored.motion.navigation.is_final_goal);
    assert_eq!(restored.motion.navigation.pathfind_goal_cell, (3, 4));
    assert_eq!(restored.motion.navigation.pathfind_cur_cell, (8, 9));
    assert_eq!(restored.motion.navigation.pathfind_goal_layer, 3);
    assert!(!restored.motion.navigation.pathfind_goal_on_ground);
    assert!(restored.motion.navigation.pending_quick_path_goal);
    assert_eq!(restored.movement_goal_object(), Some(depot));
    let goal = restored.motion.navigation.path_goal_position.expect("path goal");
    assert_eq!(goal.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(goal.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(goal.z.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(restored.motion.navigation.path_timestamp, 555);
}

#[test]
fn battle_bus_archive_preserves_exact_bits() {
    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("ArchiveOxfrBus".into(), ThingTemplate::new("ArchiveOxfrBus"));
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let bus = source
        .create_object("ArchiveOxfrBus", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("bus");
    {
        let object = source.host_object_mut(bus).expect("bus");
        object.armament.upgrades.armor_set_second_life = true;
        let mut body = crate::game_logic::host_battle_bus::HostBattleBusBodyData::default();
        body.throw_vz = -0.0;
        body.ground_check_frame = 77;
        object.condition.damage.battle_bus_body = Some(body);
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
        .definitions.templates
        .insert("ArchiveOxfrBus".into(), ThingTemplate::new("ArchiveOxfrBus"));
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut restored)
        .unwrap();
    let body = restored
        .host_object(bus)
        .expect("restored bus")
        .condition.damage.battle_bus_body
        .as_ref()
        .expect("restored battle-bus body");
    assert_eq!(body.throw_vz.to_bits(), (-0.0f32).to_bits());
    assert_eq!(body.ground_check_frame, 77);
}

#[test]
fn oxob_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "ArchiveOxobInfantry".into(),
        ThingTemplate::new("ArchiveOxobInfantry"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let object_id = source
        .create_object("ArchiveOxobInfantry", Team::USA, Vec3::new(4.0, 0.0, 6.0))
        .expect("object");
    {
        let object = source.host_object_mut(object_id).expect("object");
        object.sensors.vision.vision_range = -0.0;
        object.sensors.vision.shroud_range = f32::MIN_POSITIVE;
        object.armament.firing.pre_attack_ready_at = 1.0e-42;
        object.display.appearance.cheer_timer = -0.0;
        object.display.appearance.health_box_offset = [-0.0, f32::MIN_POSITIVE, 1.0e-42];
        object.motion.locomotor.braking = -0.0;
        object.motion.locomotor.loco_preferred_height_damping = f32::MIN_POSITIVE;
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
    restored.definitions.templates.insert(
        "ArchiveOxobInfantry".into(),
        ThingTemplate::new("ArchiveOxobInfantry"),
    );
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut restored)
        .unwrap();
    let restored_object = restored.host_object(object_id).expect("restored object");
    assert_eq!(restored_object.sensors.vision.vision_range.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.sensors.vision.shroud_range.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        restored_object.armament.firing.pre_attack_ready_at.to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(restored_object.display.appearance.cheer_timer.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored_object.display.appearance.health_box_offset[0].to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.display.appearance.health_box_offset[1].to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(
        restored_object.display.appearance.health_box_offset[2].to_bits(),
        1.0e-42f32.to_bits()
    );
    assert_eq!(restored_object.motion.locomotor.braking.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_object.motion.locomotor.loco_preferred_height_damping.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
}

#[test]
fn laser_beam_archive_restores_deadlines_and_expires_only_the_receiving_objects() {
    use crate::game_logic::{Player, ThingTemplate};
    use generals_sim::combat::laser_beam::LaserBeamKind;

    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "USA", true));
    source.definitions.templates.insert(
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
    receiving.definitions.templates = source.definitions.templates.clone();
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
        assert_eq!(receiving.host_object(id).unwrap().work.producer_id, Some(producer));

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
