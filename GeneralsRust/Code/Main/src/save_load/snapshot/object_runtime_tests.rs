use super::*;
use crate::save_load::snapshot::SnapshotBuilder;

fn capture_record(world: &GameLogic) -> SaveLoadResult<WorldSnapshot> {
    SnapshotBuilder::new().create_world_snapshot(world)
}

fn restore_test_record(record: &WorldSnapshot, world: &mut GameLogic) -> SaveLoadResult<()> {
    crate::save_load::snapshot::world_codec::validate_entity_records(record)?;
    apply(record, world)
}

#[test]
fn cluster_mines_delivery_resumes_after_roundtrip() {
    use crate::game_logic::host_mines::CLUSTER_MINES_OCL_TRANSPORT;
    use crate::game_logic::host_anthrax_bomb_flight::AnthraxBombPayloadTier;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};

    let new_world = || {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "cluster-flight.ini".into(),
                "Object ChinaJetCargoPlane\nKindOf = AIRCRAFT VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject ClusterMinesBomb\nKindOf = PROJECTILE\nBody = ActiveBody BodyTag\nMaxHealth = 50\nInitialHealth = 50\nEnd\nEnd\n".into(),
            )])
            .unwrap();
        world.add_player(Player::new(1, Team::China, "owner", true));
        world
    };
    let mut source = new_world();
    let launch = Vec3::new(20., 150., 90.);
    let target = Vec3::new(180., 0., 90.);
    let plane = source
        .create_object_for_player(CLUSTER_MINES_OCL_TRANSPORT, 1, launch)
        .unwrap();
    let bounds = Vec3::splat(500.0);
    source.host_object_mut(plane).unwrap().aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
        launch, target, Vec3::ZERO, bounds, CargoPayload::ClusterMines,
    )));
    let other_cargo = [
        CargoPayload::Anthrax(AnthraxBombPayloadTier::Gamma),
        CargoPayload::DaisyCutter(DaisyFlightPayloadTier::Moab),
        CargoPayload::EmpPulse { player_id: 1, caster_id: plane.0 },
        CargoPayload::CarpetBombs,
    ].map(|payload| {
        let id = source
            .create_object_for_player(CLUSTER_MINES_OCL_TRANSPORT, 1, launch)
            .unwrap();
        source.host_object_mut(id).unwrap().aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
            launch, target, Vec3::ZERO, bounds, payload,
        )));
        (id, payload)
    });
    source.update_cluster_mines_flights().unwrap();
    let approach = source
        .host_object(plane)
        .unwrap()
        .aircraft.flights.cargo_delivery
        .as_ref()
        .unwrap();
    assert!(!approach.flight.delivery_complete());
    assert!(approach.flight.previous_distance_squared() > 0.0);

    let bytes = generals_save::codec::encode(&capture_record(&source).unwrap()).unwrap();
    let record = generals_save::codec::decode_exact(&bytes).unwrap();
    let mut restored = new_world();
    SnapshotBuilder::new()
        .restore_from_snapshot(&record, &mut restored)
        .unwrap();

    for (id, payload) in other_cargo {
        assert_eq!(restored.host_object(id).unwrap().cargo_payload(), Some(payload));
    }
    let observe = |world: &GameLogic| {
        let cargo = world.host_object(plane).unwrap();
        let flight = &cargo.aircraft.flights.cargo_delivery.as_ref().unwrap().flight;
        let bombs = world
            .host_objects()
            .registered()
            .filter(|(_, object)| object.effects.payload.cluster_mines_bomb)
            .map(|(&id, object)| (id, object.get_position(), object.movement.velocity))
            .collect::<Vec<_>>();
        (
            cargo.get_position(),
            flight.previous_distance_squared(),
            flight.delivery_complete(),
            bombs,
        )
    };
    assert_eq!(observe(&restored), observe(&source));
    for _ in 0..5 {
        source.timing.frame += 1;
        restored.timing.frame += 1;
        source.update_cluster_mines_flights().unwrap();
        restored.update_cluster_mines_flights().unwrap();
        assert_eq!(observe(&restored), observe(&source));
    }
    let (_, _, delivered, bombs) = observe(&restored);
    assert!(delivered);
    assert_eq!(bombs.len(), 1);
}

#[test]
fn wrong_runtime_owner_rejects_the_whole_roster_before_applying_body_state() {
    let mut world = GameLogic::new();
    let template = ThingTemplate::new("RuntimeOwner");
    world.definitions.templates.insert(template.name.clone(), template);
    let first = world.create_object("RuntimeOwner", Team::USA, Vec3::ZERO).unwrap();
    let second = world.create_object("RuntimeOwner", Team::USA, Vec3::X).unwrap();
    let mut snapshot = capture_record(&world).unwrap();
    let original = world.host_object(first).unwrap().status.weapon.aiming;
    snapshot.objects.get_mut(&first).unwrap().lifecycle.runtime.aiming_weapon = !original;

    let mut missing = snapshot.objects.remove(&second).unwrap();
    missing.id = ObjectId(u32::MAX - 1);
    snapshot.objects.insert(missing.id, missing);
    assert!(matches!(apply(&snapshot, &mut world), Err(SaveLoadError::Corrupted(_))));
    assert_eq!(world.host_object(first).unwrap().status.weapon.aiming, original);
}

#[test]
fn malformed_turret_state_rejects_before_replacing_receiving_objects() {
    let mut world = GameLogic::new();
    let template = crate::game_logic::ThingTemplate::new("TurretOwner");
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object("TurretOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    world
        .host_object_mut(id)
        .unwrap()
        .turrets.turret_ai
        .turret_angle_deg = 34.0;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    for missing_owner in [true, false] {
        let mut snapshot = builder.create_world_snapshot(&world).unwrap();
        let saved = snapshot.objects.get_mut(&id).unwrap();
        let expected = if missing_owner {
            saved.id = ObjectId(0);
            "roster key"
        } else {
            saved.lifecycle.runtime.turret.turret_angle_deg = f32::NAN;
            "non-finite runtime scalar"
        };
        let error = builder
            .restore_from_snapshot(&snapshot, &mut world)
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(
            world.host_object(id).unwrap().turrets.turret_ai.turret_angle_deg,
            34.0
        );
    }
}

#[test]
fn malformed_body_history_owner_preserves_receiving_history_and_pose() {
    let mut receiving = GameLogic::new();
    receiving.definitions.templates.insert(
        "BodyHistoryOwner".into(),
        crate::game_logic::ThingTemplate::new("BodyHistoryOwner"),
    );
    let id = receiving
        .create_object(
            "BodyHistoryOwner",
            crate::game_logic::Team::USA,
            glam::Vec3::new(3.0, 0.0, 9.0),
        )
        .unwrap();
    receiving.host_object_mut(id).unwrap().active_body_ledger.last_damage_info_type =
        Some(crate::game_logic::combat::DamageType::Flame);
    let matrix = receiving.host_object(id).unwrap().get_transform_matrix();
    let mut record = capture_record(&receiving).unwrap();
    record
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .runtime
        .body
        .source_id = Some(ObjectId(0));
    assert!(matches!(
        restore_test_record(&record, &mut receiving),
        Err(SaveLoadError::Corrupted(message)) if message == "invalid saved body history"
    ));
    assert_eq!(
        receiving.host_object(id).unwrap().active_body_ledger.last_damage_info_type,
        Some(crate::game_logic::combat::DamageType::Flame)
    );
    assert_eq!(
        receiving.host_object(id).unwrap().get_transform_matrix(),
        matrix
    );
}

#[test]
fn malformed_structure_matrix_rejects_before_receiving_state_changes() {
    let mut receiving = GameLogic::new();
    let mut template = crate::game_logic::ThingTemplate::new("ReceivingTopple");
    template.add_kind_of(crate::game_logic::KindOf::Structure);
    template.destruction.authored_structure_topple = true;
    receiving.definitions.templates.insert(template.name.clone(), template);
    let id = receiving
        .create_object(
            "ReceivingTopple",
            crate::game_logic::Team::USA,
            glam::Vec3::new(2.0, 0.0, 7.0),
        )
        .unwrap();
    assert!(
        receiving
            .host_object_mut(id)
            .unwrap()
            .begin_structure_topple(
                0,
                None,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                &mut game_engine::common::random_value::RandomState::default(),
            )
    );
    receiving
        .host_object_mut(id)
        .unwrap()
        .core
        .script_targetable = true;
    let before = receiving.host_object(id).unwrap().get_transform_matrix();
    let mut record = capture_record(&receiving).unwrap();
    record
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .runtime
        .structure_topple
        .as_mut()
        .unwrap()
        .matrix[0] = f32::NAN;
    assert!(matches!(
        restore_test_record(&record, &mut receiving),
        Err(SaveLoadError::Corrupted(message)) if message == "invalid saved StructureTopple state or receiving module"
    ));
    let object = receiving.host_object(id).unwrap();
    assert!(object.core.script_targetable);
    assert!(object.display.collapse.structure_topple_data.is_some());
    assert_eq!(object.get_transform_matrix(), before);
}

#[test]
fn malformed_object_payload_preserves_receiving_script_flags_and_clocks() {
    let mut receiving = GameLogic::new();
    let template = crate::game_logic::ThingTemplate::new("ReceivingScriptStatusOwner");
    receiving.definitions.templates.insert(template.name.clone(), template);
    let id = receiving
        .create_object(
            "ReceivingScriptStatusOwner",
            crate::game_logic::Team::USA,
            glam::Vec3::ZERO,
        )
        .unwrap();
    let object = receiving.host_object_mut(id).unwrap();
    object.core.script_targetable = true;
    object.status.masked = true;
    object.core.single_use_command_used = true;
    object.armament.firing.pre_attack_ready_at = 19.0;
    object.armament.firing.last_fire_frame = 223;

    let mut record = capture_record(&receiving).unwrap();
    record
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .runtime
        .controls
        .vision_range = f32::NAN;
    assert!(restore_test_record(&record, &mut receiving).is_err());
    let object = receiving.host_object(id).unwrap();
    assert!(object.core.script_targetable);
    assert!(object.status.masked);
    assert!(object.core.single_use_command_used);
    assert_eq!(object.armament.firing.pre_attack_ready_at, 19.0);
    assert_eq!(object.armament.firing.last_fire_frame, 223);
}

use crate::game_logic::object::TurretSubState;
use crate::game_logic::{Player, Team, ThingTemplate};
use glam::Vec3;

/// The AI-owning Ranger every OXOB clock round-trip receives from authored INI.
fn admit_clock_owner(world: &mut GameLogic) {
    crate::fixture_content::admit_fixture_objects(
        world,
        &[
            crate::fixture_content::FixtureObject::new("AmericaInfantryRanger")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .module("Behavior = AIUpdateInterface ActualClockOwner\nEnd"),
        ],
    );
}

#[test]
fn snapshot_round_trips_object_xfer_clocks() {
    let mut source = GameLogic::new();
    admit_clock_owner(&mut source);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 8.0),
        )
        .expect("unit");
    {
        let object = source.host_object_mut(id).expect("unit obj");
        object.status.disabled.held = true;
        object.core.single_use_command_used = true;
        object.orders.ai_attitude = -1;
        object.display.appearance.custom_indicator_color = Some(0xFFFF_0000);
        object.sensors.vision.vision_range = 220.0;
        object.sensors.vision.shroud_clearing_range = 240.0;
        object.sensors.vision.shroud_range = 80.0;
        object.armament.firing.pre_attack_ready_at = 12.5;
        object.armament.firing.pre_attack_target = Some(ObjectId(9));
        object.armament.firing.consecutive_shot_target = Some(ObjectId(9));
        object.armament.firing.max_shots_to_fire = 3;
        object.turrets.turret_ai.turret_angle_deg = 45.0;
        object.turrets.turret_ai.turret_substate = TurretSubState::Aim;
        object.turrets.turret_ai.turret_target_id = Some(ObjectId(9));
        object.sensors.stealth_update.frames_granted = 600;
        object.armament.bonuses.solo = 16;
        object.transit.passengers.exit_path_cursor = generals_sim::containment_exit::ExitPathCursor::from_saved(260);
        object.display.appearance.cheer_timer = 1.5;
        object.model_condition_bits |=
            1u128 << crate::game_logic::host_enum_table_residual::special_cheering_model_bit();
        for (state, remaining) in object.armament.firing.weapon_instances.iter_mut().zip([Some(vec![2, 0]), Some(vec![1]), None]) {
            state.restore_scatter_targets(remaining.map(generals_sim::weapon::ScatterTargets::from_remaining));
        }
        object.armament.bonuses.horde = true;
        object.armament.bonuses.enthusiastic = true;
        object.armament.bonuses.subliminal = true;
        object.display.appearance.safe_occlusion_frame = 12_345;
        object.display.appearance.health_box_offset = [12.5, -3.0, 4.25];
        object.armament.firing.last_fire_frame = 4_200;
        object.orders.is_recruitable = false;
        object.motion.collision.ignore_collisions_until_frame = 88;
    }
    source
        .unit_ai_runtime_mut(id)
        .expect("unit")
        .set_guard_scan_deadline(Some(310));
    source
        .unit_ai_runtime_mut(id)
        .expect("unit")
        .set_hunt_scan_deadline(Some(640));
    source
        .unit_ai_runtime_mut(id)
        .expect("unit")
        .set_quick_exit_deadline(Some(930));

    let builder = super::super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");

    // The loading game owns the same authored INI before the save is applied.
    let mut restored = GameLogic::new();
    admit_clock_owner(&mut restored);
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");

    let loaded = restored.host_object(id).expect("restored unit");
    assert!(loaded.status.disabled.held);
    assert!(loaded.core.single_use_command_used);
    assert_eq!(loaded.orders.ai_attitude, -1);
    assert_eq!(loaded.display.appearance.custom_indicator_color, Some(0xFFFF_0000));
    assert_eq!(loaded.sensors.vision.vision_range, 220.0);
    assert_eq!(loaded.sensors.vision.shroud_clearing_range, 240.0);
    assert_eq!(loaded.sensors.vision.shroud_range, 80.0);
    assert!((loaded.armament.firing.pre_attack_ready_at - 12.5).abs() < 1e-4);
    assert_eq!(loaded.armament.firing.pre_attack_target, Some(ObjectId(9)));
    assert_eq!(loaded.armament.firing.consecutive_shot_target, Some(ObjectId(9)));
    assert_eq!(loaded.armament.firing.max_shots_to_fire, 3);
    assert!((loaded.turrets.turret_ai.turret_angle_deg - 45.0).abs() < 1e-4);
    assert_eq!(loaded.turrets.turret_ai.turret_substate, TurretSubState::Aim);
    assert_eq!(loaded.turrets.turret_ai.turret_target_id, Some(ObjectId(9)));
    assert_eq!(loaded.sensors.stealth_update.frames_granted, 600);
    assert_eq!(loaded.armament.bonuses.solo, 16);
    assert!(
        loaded.armament.bonuses.is_receiving_difficulty_bonus,
        "m_isReceivingDifficultyBonus latch follows restored SOLO bits"
    );
    assert_eq!(loaded.transit.passengers.exit_path_cursor.saved(), 260);
    assert!((loaded.display.appearance.cheer_timer - 1.5).abs() < 1e-4);
    assert!(
        object_has_special_cheering(&loaded),
        "SPECIAL_CHEERING must survive load"
    );
    assert_eq!(
        [0, 1, 2].map(|slot| loaded.weapon_scatter_targets_remaining(slot)),
        [Some(&[2, 0][..]), Some(&[1][..]), None]
    );
    assert!(loaded.armament.bonuses.horde);
    assert!(loaded.armament.bonuses.enthusiastic);
    assert!(loaded.armament.bonuses.subliminal);
    assert_eq!(loaded.display.appearance.safe_occlusion_frame, 12_345);
    assert_eq!(loaded.display.appearance.health_box_offset, [12.5, -3.0, 4.25]);
    assert_eq!(loaded.armament.firing.last_fire_frame, 4_200);
    assert!(
        !loaded.orders.is_recruitable,
        "m_isRecruitable=false must survive load"
    );
    assert_eq!(loaded.motion.collision.ignore_collisions_until_frame, 88);
    assert_eq!(
        restored
            .unit_ai_runtime(id)
            .and_then(|runtime| runtime.guard_scan_deadline()),
        Some(310)
    );
    assert_eq!(
        restored
            .unit_ai_runtime(id)
            .and_then(|runtime| runtime.hunt_scan_deadline()),
        Some(640)
    );
    assert_eq!(
        restored
            .unit_ai_runtime(id)
            .and_then(|runtime| runtime.quick_exit_deadline()),
        Some(930),
        "quick-exit deadline must survive SnapshotBuilder/OXOB restore"
    );
}

#[test]
fn snapshot_keeps_script_selectability_after_unselectable_status_clears() {
    let mut source = GameLogic::new();
    admit_clock_owner(&mut source);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .unwrap();
    assert!(source.host_object(id).unwrap().is_selectable());
    let unit = source.host_object_mut(id).unwrap();
    unit.set_status_unselectable(true);
    unit.apply_object_panel_flag("Selectable", false);
    unit.set_status_unselectable(false);
    assert!(
        unit.is_selectable(),
        "the script compares effective selectability"
    );
    unit.apply_object_panel_flag("Selectable", false);
    unit.set_status_unselectable(true);

    let builder = super::super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    admit_clock_owner(&mut restored);
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let loaded = restored.host_object_mut(id).unwrap();
    assert!(loaded.status.unselectable);
    assert!(loaded.is_kind_of(KindOf::Selectable));
    loaded.set_status_unselectable(false);
    assert!(
        !loaded.is_selectable(),
        "a saved Selectable panel flag must survive clearing UNSELECTABLE"
    );
    loaded.set_status_unselectable(true);
    loaded.apply_object_panel_flag("Selectable", true);
    assert!(!loaded.is_selectable());
    loaded.set_status_unselectable(false);
    assert!(loaded.is_selectable());
}

#[test]
fn owned_runtime_round_trips_indicator_vision_single_use_preattack() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaInfantryRanger".to_string(),
        ThingTemplate::new("AmericaInfantryRanger"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let object = source.host_object_mut(id).expect("unit");
        object.core.single_use_command_used = true;
        object.display.appearance.custom_indicator_color = Some(0xFFFF_0000);
        object.sensors.vision.vision_range = 220.0;
        object.sensors.vision.shroud_clearing_range = 240.0;
        object.sensors.vision.shroud_range = 80.0;
        object.armament.firing.pre_attack_ready_at = 12.5;
        object.armament.firing.pre_attack_target = Some(ObjectId(9));
        object.armament.firing.consecutive_shot_target = Some(ObjectId(9));
        object.armament.firing.max_shots_to_fire = 3;
    }

    let record = capture_record(&source).expect("capture Object runtime");

    let mut dest = GameLogic::new();
    dest.definitions.templates = source.definitions.templates.clone();
    dest.add_player(Player::new(0, Team::USA, "USA", true));
    let dest_id = dest
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("dest unit");
    assert_eq!(dest_id, id);
    dest.host_object_mut(dest_id)
        .unwrap()
        .restore_base_ai_continuation(
            source
                .host_object(id)
                .unwrap()
                .capture_base_ai_continuation(),
        )
        .unwrap();
    restore_test_record(&record, &mut dest).expect("apply");

    let loaded = dest.host_object(dest_id).expect("loaded");
    assert!(loaded.core.single_use_command_used);
    assert_eq!(loaded.display.appearance.custom_indicator_color, Some(0xFFFF_0000));
    assert_eq!(loaded.sensors.vision.vision_range, 220.0);
    assert_eq!(loaded.sensors.vision.shroud_clearing_range, 240.0);
    assert_eq!(loaded.sensors.vision.shroud_range, 80.0);
    assert!((loaded.armament.firing.pre_attack_ready_at - 12.5).abs() < 1e-4);
    assert_eq!(loaded.armament.firing.pre_attack_target, Some(ObjectId(9)));
    assert_eq!(loaded.armament.firing.consecutive_shot_target, Some(ObjectId(9)));
    assert_eq!(loaded.armament.firing.max_shots_to_fire, 3);
}

#[test]
fn owned_runtime_round_trips_cheer_scatter_horde_bonus() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaInfantryRanger".to_string(),
        ThingTemplate::new("AmericaInfantryRanger"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let object = source.host_object_mut(id).expect("unit");
        object.display.appearance.cheer_timer = 2.25;
        object.model_condition_bits |=
            1u128 << crate::game_logic::host_enum_table_residual::special_cheering_model_bit();
        for (state, remaining) in object.armament.firing.weapon_instances.iter_mut().zip([Some(vec![4, 1, 0]), None, Some(vec![2])]) {
            state.restore_scatter_targets(remaining.map(generals_sim::weapon::ScatterTargets::from_remaining));
        }
        object.armament.bonuses.horde = true;
        object.armament.bonuses.enthusiastic = true;
        object.armament.bonuses.subliminal = true;
    }

    let record = capture_record(&source).expect("capture Object runtime");

    let mut dest = GameLogic::new();
    dest.definitions.templates = source.definitions.templates.clone();
    dest.add_player(Player::new(0, Team::USA, "USA", true));
    let dest_id = dest
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("dest unit");
    restore_test_record(&record, &mut dest).expect("apply");

    let loaded = dest.host_object(dest_id).expect("loaded");
    assert!((loaded.display.appearance.cheer_timer - 2.25).abs() < 1e-4);
    assert!(object_has_special_cheering(&loaded));
    assert_eq!(
        [0, 1, 2].map(|slot| loaded.weapon_scatter_targets_remaining(slot)),
        [Some(&[4, 1, 0][..]), None, Some(&[2][..])]
    );
    assert!(loaded.armament.bonuses.horde);
    assert!(loaded.armament.bonuses.enthusiastic);
    assert!(loaded.armament.bonuses.subliminal);
}

#[test]
fn owned_runtime_round_trips_safe_occlusion_frame() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaInfantryRanger".to_string(),
        ThingTemplate::new("AmericaInfantryRanger"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let object = source.host_object_mut(id).expect("unit");
        // Garrison/tunnel exit stamp (now + delay) or HUGE_FRAME leftover.
        object.display.appearance.safe_occlusion_frame = 30_090;
    }

    let record = capture_record(&source).expect("capture Object runtime");

    let mut dest = GameLogic::new();
    dest.definitions.templates = source.definitions.templates.clone();
    dest.add_player(Player::new(0, Team::USA, "USA", true));
    let dest_id = dest
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("dest unit");
    {
        let object = dest.host_object_mut(dest_id).expect("dest");
        object.display.appearance.safe_occlusion_frame = 90;
    }
    restore_test_record(&record, &mut dest).expect("apply");

    let loaded = dest.host_object(dest_id).expect("loaded");
    assert_eq!(
        loaded.display.appearance.safe_occlusion_frame, 30_090,
        "m_safeOcclusionFrame must survive load"
    );
}

#[test]
fn owned_runtime_round_trips_health_box_last_fire_recruit_ignore() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaInfantryRanger".to_string(),
        ThingTemplate::new("AmericaInfantryRanger"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let object = source.host_object_mut(id).expect("unit");
        object.display.appearance.health_box_offset = [8.0, 20.0, -1.5];
        object.armament.firing.last_fire_frame = 77;
        object.orders.is_recruitable = false;
        object.motion.collision.ignore_collisions_until_frame = 150;
        object.armament.upgrades.locomotor_upgrade = true;
        object.motion.locomotor.cur_locomotor_set = Some("SET_NORMAL_UPGRADED".to_string());
        object.motion.locomotor.braking = 40.0;
        object.motion.locomotor.max_lift = 9.5;
        object.motion.locomotor.braking_factor = 0.25;
        object.motion.navigation.close_enough_dist = Some(25.0);
        object.motion.navigation.close_enough_dist_3d = true;
        object.motion.locomotor.donut_timer = 80;
        object.motion.locomotor.loco_preferred_height = 12.0;
        object.motion.locomotor.loco_preferred_height_damping = 0.4;
        object.motion.locomotor.is_braking = true;
        object.motion.locomotor.is_climbing = true;
        object.motion.locomotor.doing_three_point_turn = true;
        object.motion.locomotor.cur_locomotor_name = Some("WorkerShoes".to_string());
        object.motion.locomotor.locomotor_surfaces = 0x11;
        object.motion.locomotor.downhill_only = true;
        object.motion.locomotor.maintain_pos_valid = true;
        object.motion.locomotor.maintain_pos = Some(glam::Vec3::new(3.0, 1.0, 4.0));
        object.motion.locomotor.wander_angle_offset = 0.7;
        object.motion.locomotor.wander_offset_increment = 0.15;
        object.motion.locomotor.wander_offset_increasing = true;
    }
    // Guard/hunt scan clocks travel in the BaseAI capsule (AIUpdateInterface::xfer),
    // not in the OXOB record; snapshot_round_trips_object_xfer_clocks covers them.

    let record = capture_record(&source).expect("capture Object runtime");

    let mut dest = GameLogic::new();
    dest.definitions.templates = source.definitions.templates.clone();
    dest.add_player(Player::new(0, Team::USA, "USA", true));
    let dest_id = dest
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("dest unit");
    {
        let object = dest.host_object_mut(dest_id).expect("dest");
        object.display.appearance.health_box_offset = [99.0, 99.0, 99.0];
        object.armament.firing.last_fire_frame = 1;
        object.orders.is_recruitable = true;
        object.motion.collision.ignore_collisions_until_frame = 3;
        object.motion.locomotor.locomotor_surfaces = 0x40;
        object.motion.locomotor.cur_locomotor_name = Some("CreateTime".to_string());
    }
    restore_test_record(&record, &mut dest).expect("apply");

    let loaded = dest.host_object(dest_id).expect("loaded");
    assert_eq!(
        loaded.display.appearance.health_box_offset,
        [8.0, 20.0, -1.5],
        "m_healthBoxOffset must survive load"
    );
    assert_eq!(
        loaded.armament.firing.last_fire_frame, 77,
        "Weapon::m_lastFireFrame must survive load"
    );
    assert!(
        !loaded.orders.is_recruitable,
        "AIUpdateInterface::m_isRecruitable=false must survive load"
    );
    assert_eq!(
        loaded.motion.collision.ignore_collisions_until_frame, 150,
        "m_ignoreCollisionsUntil must survive load"
    );
    assert!(loaded.armament.upgrades.locomotor_upgrade);
    assert_eq!(
        loaded.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_NORMAL_UPGRADED")
    );
    assert!((loaded.motion.locomotor.braking - 40.0).abs() < 0.001);
    assert!((loaded.motion.locomotor.max_lift - 9.5).abs() < 0.001);
    assert!((loaded.motion.locomotor.braking_factor - 0.25).abs() < 0.001);
    assert_eq!(loaded.motion.navigation.close_enough_dist, Some(25.0));
    assert!(loaded.motion.navigation.close_enough_dist_3d);
    assert_eq!(loaded.motion.locomotor.donut_timer, 80);
    assert!((loaded.motion.locomotor.loco_preferred_height - 12.0).abs() < 0.001);
    assert!((loaded.motion.locomotor.loco_preferred_height_damping - 0.4).abs() < 0.001);
    assert!(loaded.motion.locomotor.is_braking);
    assert!(loaded.motion.locomotor.is_climbing);
    assert!(loaded.motion.locomotor.doing_three_point_turn);
    assert_eq!(loaded.motion.locomotor.cur_locomotor_name.as_deref(), Some("WorkerShoes"));
    assert_eq!(loaded.motion.locomotor.locomotor_surfaces, 0x11);
    assert!(loaded.motion.locomotor.downhill_only);
    assert!(loaded.motion.locomotor.maintain_pos_valid);
    assert_eq!(loaded.motion.locomotor.maintain_pos, Some(glam::Vec3::new(3.0, 1.0, 4.0)));
    assert!((loaded.motion.locomotor.wander_angle_offset - 0.7).abs() < 0.001);
    assert!((loaded.motion.locomotor.wander_offset_increment - 0.15).abs() < 0.001);
    assert!(loaded.motion.locomotor.wander_offset_increasing);
}

#[test]
fn direct_object_runtime_preserves_exact_float_bits() {
    let mut object = ObjectRuntimeSnapshot::default();
    object.controls.vision_range = -0.0;
    object.locomotor.close_enough_dist = Some(f32::MIN_POSITIVE);
    object.combat.health_box_offset = [1.0e-42, -0.0, 2.5];
    object.nationalism = true;
    object.selectable = true;
    let bytes = generals_save::codec::encode(&object).unwrap();
    let decoded: ObjectRuntimeSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded.controls.vision_range.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        decoded.locomotor.close_enough_dist.unwrap().to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(decoded.combat.health_box_offset[0].to_bits(), 1.0e-42f32.to_bits());
}

#[test]
fn runtime_components_preserve_flat_keys_and_ordered_motion_tail() {
    let mut legacy = serde_json::to_value(ObjectRuntimeSnapshot::default()).unwrap();
    let fields = legacy.as_object_mut().unwrap();
    assert_eq!(fields.len(), 79);
    fields.remove("loose");
    legacy["turret_target_id"] = 531.into();
    legacy["turret_substate"] = 2.into();
    legacy["maintain_pos"] = serde_json::json!([31.5, 2.0, 0.25]);
    legacy["wander_angle_offset"] = 1.25.into();
    legacy["wander_offset_increment"] = 0.125.into();
    legacy["cur_locomotor_name"] = "Scout".into();
    legacy["valid_locomotor_surfaces"] = 5.into();
    legacy["downhill_only"] = true.into();

    let record: ObjectRuntimeSnapshot = serde_json::from_value(legacy).unwrap();
    assert_eq!(record.turret.turret_target_id, Some(ObjectId(531)));
    assert!(record.loose.is_none());
    let bytes = generals_save::codec::encode(&record).unwrap();
    let tail = generals_save::codec::encode(&(
        Some([31.5f32, 2.0, 0.25]), 1.25f32, 0.125f32, Some("Scout"), 5u32, true,
    )).unwrap();
    assert!(bytes.ends_with(&tail));

    let named = generals_save::named::encode(&record).unwrap();
    let restored: ObjectRuntimeSnapshot = generals_save::named::decode_exact(&named).unwrap();
    assert_eq!(generals_save::codec::encode(&restored).unwrap(), bytes);
}

#[test]
fn locomotor_flags_round_trip_independently_of_motion() {
    let mut object = Object::new(ThingTemplate::new("StepProbe"), ObjectId(41), Team::USA);
    for flags in 0..(1 << 12) {
        apply_loco_flags(&mut object, flags);
        assert_eq!(pack_loco_flags(&object), flags);
    }
}

#[test]
fn motion_overflow_rejects_before_replacing_the_receiving_world() {
    use crate::game_logic::crash_skid::CrashSkid;

    let mut world = GameLogic::new();
    admit_clock_owner(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let id = world
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .unwrap();
    let builder = SnapshotBuilder::new();
    let mut record = builder.create_world_snapshot(&world).unwrap();
    let original = record.objects[&id].clone();
    let survivor = Vec3::new(3., 4., 5.);
    world
        .host_object_mut(id)
        .unwrap()
        .set_physical_velocity(survivor);

    fn skid() -> CrashSkid {
        CrashSkid {
            velocity: [60., 0.],
            impact_speed: 60.,
            spin: 1.,
            impact_heading: [1., 0.],
            ..Default::default()
        }
    }
    assert!(skid().valid());

    let corruptions: &[fn(&mut ObjectSnapshot)] = &[
        |saved| saved.movement.velocity.y = -f32::MAX,
        |saved| {
            saved
                .lifecycle
                .components
                .physics
                .as_mut()
                .unwrap()
                .pending_velocity_change
                .x = f32::MAX
        },
        |saved| {
            saved
                .lifecycle
                .components
                .physics
                .as_mut()
                .unwrap()
                .last_velocity_change
                .y = 1e20
        },
        |saved| saved.lifecycle.behaviors.crash_skid = Some(CrashSkid {
            velocity: [0., f32::MAX],
            ..skid()
        }),
        |saved| saved.lifecycle.behaviors.crash_skid = Some(CrashSkid {
            impact_speed: f32::MAX,
            ..skid()
        }),
        |saved| saved.lifecycle.behaviors.crash_skid = Some(CrashSkid {
            spin: f32::NAN,
            ..skid()
        }),
        |saved| saved.lifecycle.behaviors.crash_skid = Some(CrashSkid {
            impact_at: [0., f32::MAX, 0.],
            ..skid()
        }),
        |saved| saved.lifecycle.behaviors.crash_skid = Some(CrashSkid {
            impact_heading: [0., 0.],
            ..skid()
        }),
        |saved| {
            let mut body = generals_sim::body::loose::Loose::new(Vec3::ONE);
            body.spin.x = f32::MAX;
            saved.lifecycle.runtime.loose = Some(Box::new(body));
        },
        |saved| {
            let mut body = generals_sim::body::loose::Loose::new(Vec3::ONE);
            body.half.z = f32::MAX;
            saved.lifecycle.runtime.loose = Some(Box::new(body));
        },
    ];
    for corrupt in corruptions {
        let saved = record.objects.get_mut(&id).unwrap();
        *saved = original.clone();
        corrupt(saved);
        let error = builder
            .restore_from_snapshot(&record, &mut world)
            .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("world motion")
                || message.contains("physics lifecycle")
                || message.contains("invalid saved rigid body"),
            "{error}"
        );
        assert_eq!(world.host_object(id).unwrap().physical_velocity(), survivor);
    }
}

#[test]
fn world_motion_and_exact_march_tick_survive_repeated_saves() {
    let world = || {
        let mut world = GameLogic::new();
        admit_clock_owner(&mut world);
        world.add_player(Player::new(0, Team::USA, "USA", true));
        world
    };
    let mut source = world();
    let id = source
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(10., 30., 8.))
        .unwrap();
    let actor = source.host_object_mut(id).unwrap();
    actor.motion.locomotor.horizontal_stepped_frame = Some(0);
    actor.set_physical_velocity(Vec3::new(30., -2., 15.));
    actor.motion.physics.pending_velocity_change = Vec3::new(3., 1., 0.);
    actor.motion.physics.last_velocity_change = Vec3::new(0., 2., 5.);
    source.timing.frame = 100_000;

    let builder = SnapshotBuilder::new();
    let mut record = builder.create_world_snapshot(&source).unwrap();
    for _ in 0..2 {
        let bytes = generals_save::codec::encode(&record).unwrap();
        let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
        let mut restored = world();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();
        let actor = restored.host_object_mut(id).unwrap();
        let expected = Vec3::new(30., -2., 15.);
        assert_eq!(actor.movement.velocity, expected);
        assert_eq!(actor.velocity_magnitude(), expected.length());
        assert_eq!(actor.motion.physics.pending_velocity_change, Vec3::new(3., 1., 0.));
        assert_eq!(actor.previous_velocity_change(), Vec3::new(0., 2., 5.));
        assert_eq!(actor.motion.locomotor.horizontal_stepped_frame, Some(0));
        record = builder.create_world_snapshot(&restored).unwrap();
    }
}

#[test]
fn save_uses_live_rigid_motion_and_rejects_conflicting_copies() {
    let mut world = GameLogic::new();
    admit_clock_owner(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let id = world
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut body = generals_sim::body::loose::Loose::new(Vec3::ONE);
    body.velocity = Vec3::new(3., 4., 5.);
    world.host_object_mut(id).unwrap().motion.loose = Some(Box::new(body));

    let mut record = capture_record(&world).unwrap();
    assert_eq!(record.objects[&id].movement.velocity, body.velocity);
    record.objects.get_mut(&id).unwrap().movement.velocity = Vec3::ZERO;
    let error = SnapshotBuilder::new()
        .restore_from_snapshot(&record, &mut world)
        .unwrap_err();
    assert!(error.to_string().contains("world motion"), "{error}");
    assert_eq!(
        world.host_object(id).unwrap().physical_velocity(),
        body.velocity
    );
}
