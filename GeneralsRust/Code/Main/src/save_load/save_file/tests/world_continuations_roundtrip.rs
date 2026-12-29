use super::*;

#[test]
fn dynamic_shroud_archive_round_trip_uses_typed_dscr_without_legacy_frame() {
    let mut source = GameLogic::new();
    source
        .special_ops.recon.radar_scans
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
    source.special_ops.recon.spy_satellites.record_activation(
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
        .special_ops.recon.spy_drones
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
    assert_eq!(receiving.special_ops.recon.radar_scans.active_count(), 1);
    let scan = &receiving.special_ops.recon.radar_scans.active_scans()[0];
    assert_eq!(scan.activate_frame, 50);
    assert_eq!(scan.expires_frame, 350);
    assert_eq!(scan.last_applied_radius.to_bits(), 150.0f32.to_bits());
    assert_eq!(receiving.special_ops.recon.spy_satellites.active_count(), 1);
    assert_eq!(
        receiving.special_ops.recon.spy_satellites.active_scans()[0]
            .last_applied_radius
            .to_bits(),
        250.0f32.to_bits()
    );
    let drone = receiving.special_ops.recon.spy_drones.last().unwrap();
    assert_eq!(drone.grow_index, 7);
    assert!(drone.growing);
    assert_eq!(drone.spawned_id, Some(ObjectId(8)));
}

#[test]
fn battle_plan_archive_round_trip_uses_typed_bppl_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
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
        tank.armament.bonuses.battle_plan_bombardment = true;
        tank.armament.upgrades.battle_plan_sight_scalar_applied = 1.25;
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
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(
        receiving.battle_plans().active_plan_for_player(0),
        Some(crate::game_logic::host_strategy_center::HostBattlePlan::Bombardment)
    );
    let tank = receiving.host_object(tank_id).expect("restored tank");
    assert!(tank.armament.bonuses.battle_plan_bombardment);
    assert_eq!(
        tank.armament.upgrades.battle_plan_sight_scalar_applied.to_bits(),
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
        .definitions.templates
        .insert("ArchiveBunker".to_string(), bunker_template);
    let mut ranger_template = ThingTemplate::new("ArchiveRanger");
    ranger_template.add_kind_of(KindOf::Infantry);
    source
        .definitions.templates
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
        if bunker.work.building_data.is_none() {
            bunker.work.building_data = Some(Box::new(crate::game_logic::buildings::BuildingData::new(
                crate::game_logic::buildings::BuildingType::Bunker,
            )));
        }
        let bd = bunker.work.building_data.as_mut().expect("building data");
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
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let bunker = receiving.host_object(bunker_id).expect("restored bunker");
    let bd = bunker
        .work.building_data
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
    source.definitions.templates.insert(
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
        object.aircraft.jet_ai.return_to_base_frame = 77;
        object.aircraft.jet_ai.targeted_by.push(object_id);
        object.aircraft.jet_ai.takeoff_max_lift = -0.0;
        object.aircraft.jet_ai.engines_stopped = true;
        let mut chinook = generals_sim::chinook::ChinookAi::new_combat([1.0, 2.0, 30.0]);
        chinook.flight_status = generals_sim::chinook::ChinookFlightStatus::DoingCombatDrop;
        chinook.state = generals_sim::chinook::ChinookAiState::DoCombatDrop;
        chinook.preferred_height = -0.0;
        chinook.combat_drop_target = Some(object_id.0);
        object.aircraft.chinook_ai = Some(Box::new(chinook));
        object.transit.passengers.is_combat_chinook_transport = true;
    }
    source.economy.income.hacker_income.start_hacking(object_id, 10, 3, 7);
    source.economy.income.oil_derricks.set_next_deposit(object_id, 0);
    source.economy.income.oil_derricks.try_deposit(object_id, 0, 3570, 0, 0);
    assert_eq!(source.economy.income.oil_derricks.try_capture_bonus(object_id, 1000), 1000);
    source.economy.income.black_markets.set_next_deposit(object_id, 48);
    source.weapons.weapon_fire.projectile_streams.add_projectile(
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
    receiving.definitions.templates = source.definitions.templates.clone();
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
        receiving.economy.income.oil_derricks.peek_next_deposit(object_id),
        Some(3570)
    );
    assert!(receiving.economy.income.oil_derricks.has_capture_bonus_awarded(object_id));
    let _ = object;
    assert_eq!(receiving.economy.income.oil_derricks.try_capture_bonus(object_id, 1000), 0);
    assert_eq!(
        receiving.economy.income.black_markets.peek_next_deposit(object_id),
        Some(48)
    );
    let streams = receiving.weapons.weapon_fire.projectile_streams.snapshot();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].0.shooter, object_id);
    assert_eq!(streams[0].1.stream_name, "LifecycleArchiveStream");
    assert_eq!(streams[0].1.target_id, Some(object_id));
    let object = receiving.host_object(object_id).expect("restored object");
    assert_eq!(object.aircraft.jet_ai.return_to_base_frame, 77);
    assert_eq!(object.aircraft.jet_ai.targeted_by, vec![object_id]);
    assert_eq!(
        object.aircraft.jet_ai.takeoff_max_lift.to_bits(),
        (-0.0f32).to_bits()
    );
    assert!(object.aircraft.jet_ai.engines_stopped);
    let chinook = object.aircraft.chinook_ai.as_ref().expect("restored ChinookAI");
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
    assert!(object.transit.passengers.is_combat_chinook_transport);
    assert!(receiving.economy.income.hacker_income.is_hacking(object_id));
    assert_eq!(
        receiving.economy.income.hacker_income.peek_next_deposit(object_id),
        Some(21)
    );
    assert_eq!(
        receiving.economy.income.hacker_income.pack_phase(object_id),
        Some(crate::game_logic::host_hacker_income::HackerInternetPhase::Unpacking)
    );
}
