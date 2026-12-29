use super::*;
use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
use generals_sim::object::BodyDamageType as State;
use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};
fn world(damaged: f32, really: f32) -> GameLogic {
    let mut world = GameLogic::new();
    let ini = format!(
        "Object FlightSource\nKindOf = STRUCTURE\nBody = ActiveBody BodyTag\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nEnd\nObject {}\nKindOf = VEHICLE AIRCRAFT\nBody = ActiveBody BodyTag\nMaxHealth = 600\nInitialHealth = 600\nEnd\nEnd\nObject {}\nKindOf = PROJECTILE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n",
        crate::game_logic::special_power_strikes::A10_TRANSPORT,
        crate::game_logic::special_power_strikes::A10_PAYLOAD_TEMPLATE,
    );
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "body-rules-snapshot.ini".into(),
                ini,
            )])
            .unwrap(),
        )
        .unwrap();
    world.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Owner",
        true,
    ));
    world.admit_body_damage_baseline(BodyDamagePolicy::Receiving(
        BodyDamageRules::from_thresholds(damaged, really).unwrap(),
    ));
    world
}
#[test]
fn movement_penalty_damage_state_survives_map_overlays_and_save() {
    let mut source = world(0.8, 0.4);
    source
        .admit_body_damage_companion_sources(&[
            "GameData\nMovementPenaltyDamageState = DAMAGED\nEnd\n".into(),
            "GameData\nUnitDamagedThreshold = 0.85\nEnd\n".into(),
        ])
        .unwrap();
    let id = source
        .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
        .unwrap();
    source.objects.get_mut(&id).unwrap().internal_change_health(-1250.0);
    let verify = |world: &mut GameLogic| {
        let obj = world.objects.get_mut(&id).unwrap();
        assert_eq!(obj.active_body_ledger.body_damage_state, State::Damaged);
        obj.movement.max_speed = 20.0;
        obj.movement.max_speed_damaged = 0.0;
        obj.movement.turn_rate = 10.0;
        obj.movement.turn_rate_damaged = 4.0;
        obj.movement.acceleration = 5.0;
        obj.movement.acceleration_damaged = 2.0;
        assert_eq!(obj.effective_max_speed(), 0.0);
        assert_eq!(obj.effective_turn_rate(), 4.0);
        assert_eq!(obj.effective_acceleration(), 2.0);
    };
    verify(&mut source);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let wire = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&wire).unwrap();
    let mut receiving = world(0.8, 0.4);
    builder.restore_from_snapshot(&decoded, &mut receiving).unwrap();
    verify(&mut receiving);
    receiving.reset();
    assert_eq!(receiving.body_damage_policy(), receiving.body_damage_baseline());
}

#[test]
fn encoded_body_rules_restore_before_receiving_objects_and_reset_to_receiver_content() {
    let mut source = world(0.8, 0.4);
    let id = source
        .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
        .unwrap();
    source
        .objects
        .get_mut(&id)
        .unwrap()
        .internal_change_health(-1250.0);
    assert_eq!(source.objects[&id].active_body_ledger.body_damage_state, State::Damaged);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(matches!(snapshot.body_rules, BodyRulesSnapshot::Receiving { .. }));
    let wire = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&wire).unwrap();
    let mut receiving = world(0.5, 0.2);
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    assert_eq!(receiving.body_damage_policy(), source.body_damage_policy());
    receiving
        .objects
        .get_mut(&id)
        .unwrap()
        .internal_change_health(0.0);
    assert_eq!(receiving.objects[&id].active_body_ledger.body_damage_state, State::Damaged);
    assert_eq!(
        receiving.body_damage_baseline(),
        BodyDamagePolicy::Receiving(BodyDamageRules::from_thresholds(0.5, 0.2).unwrap())
    );
    receiving.reset();
    assert_eq!(
        receiving.body_damage_policy(),
        receiving.body_damage_baseline()
    );
}
#[test]
fn malformed_body_rules_fail_full_restore_before_old_actor_frame_or_policy_changes() {
    let mut source = world(0.8, 0.4);
    source
        .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
        .unwrap();
    let builder = SnapshotBuilder::new();
    let mut receiving = world(0.5, 0.2);
    let old = receiving
        .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
        .unwrap();
    receiving.set_current_frame(77);
    let token = receiving.objects[&old].display.visual_draw_identity_token.clone();
    let policy = receiving.body_damage_policy();
    let invalid_rules = [
        BodyRulesSnapshot::Receiving {
            damaged_bits: f32::NAN.to_bits(),
            really_damaged_bits: 0.4f32.to_bits(),
        },
        BodyRulesSnapshot::Receiving {
            damaged_bits: 0.8f32.to_bits(),
            really_damaged_bits: f32::INFINITY.to_bits(),
        },
    ];
    for rules in invalid_rules {
        let mut bad = builder.create_world_snapshot(&source).unwrap();
        bad.body_rules = rules;
        let wire = generals_save::codec::encode(&bad).unwrap();
        assert!(decode_bincode_world_snapshot(&wire).is_err());
        assert!(builder.restore_from_snapshot(&bad, &mut receiving).is_err());
        assert_eq!(receiving.get_current_frame(), 77);
        assert_eq!(receiving.body_damage_policy(), policy);
        assert!(std::sync::Arc::ptr_eq(
            &token,
            &receiving.objects[&old].display.visual_draw_identity_token
        ));
        assert_eq!(receiving.objects[&old].active_body_ledger.health.current, 5000.0);
    }
}
#[test]
fn current_encoded_save_restores_queued_a10_deliveries() {
    let mut source = world(0.8, 0.4);
    let source_id = source
        .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
        .unwrap();
    source
        .queue_special_power_strike(
            &crate::command_system::SpecialPowerType::Airstrike,
            source_id,
            glam::Vec3::new(400.0, 0.0, 500.0),
        )
        .unwrap();
    assert!(
        !source.special_ops.deliveries.a10_strike.deliveries.is_empty(),
        "actual queued A10 delivery, not empty registry compatibility"
    );
    assert!(source.special_ops.deliveries.a10_strike.transports_spawned > 0);
    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let mut receiving = world(0.5, 0.2);
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    let original = &source.special_ops.deliveries.a10_strike;
    let restored = &receiving.special_ops.deliveries.a10_strike;
    assert_eq!(restored.transports_spawned, original.transports_spawned);
    assert_eq!(restored.missiles_scheduled, original.missiles_scheduled);
    assert_eq!(restored.next_delivery_id, original.next_delivery_id);
    assert_eq!(restored.transport_bindings, original.transport_bindings);
    assert_eq!(restored.deliveries.len(), original.deliveries.len());
    for (id, row) in &original.deliveries {
        let got = restored
            .deliveries
            .get(id)
            .expect("saved delivery survives encoded restore");
        assert_eq!(got.source_object, row.source_object);
        assert_eq!(got.strike_id, row.strike_id);
        assert_eq!(got.active_transports, row.active_transports);
        assert_eq!(got.payload_attempts_consumed, row.payload_attempts_consumed);
        assert_eq!(got.launch_complete, row.launch_complete);
        assert_eq!(got.completed, row.completed);
    }
}
#[test]
fn authored_thresholds_round_trip_without_changing_bits() {
    let scalar = f32::from_le_bytes(*b"BDRF");
    assert!(scalar.is_finite());
    let source = world(scalar, 0.4);
    let footer = capture(&source);
    let bytes = generals_save::codec::encode(&footer).unwrap();
    let decoded: BodyRulesSnapshot =
        generals_save::codec::decode_exact(&bytes).unwrap();
    assert_eq!(decoded, footer);
    assert_eq!(
        decode_policy(&decoded).unwrap(),
        source.body_damage_policy(),
    );
}
