use super::*;

use crate::game_logic::{Team, ThingTemplate};
use crate::save_load::snapshot::SnapshotBuilder;

fn owner(frames: f32) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("RepairCacheOwner");
    template.docking.repair_dock_frames_for_full_heal = Some(frames);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object("RepairCacheOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    (world, id)
}
#[test]
fn repair_cache_roundtrip_preserves_zero_rate_fractional_duration_and_peer() {
    let (mut source, id) = owner(2.5);
    source
        .objects
        .get_mut(&id)
        .unwrap()
        .restore_repair_dock_state(2.5, Some(ObjectId(900)), 0.0);
    let (peer, peer_id) = owner(7.0);
    assert_eq!(id, peer_id);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let object = &restored.objects[&id];
    assert_eq!(
        object.thing().template.docking.repair_dock_frames_for_full_heal,
        Some(2.5)
    );
    assert_eq!(object.work.docking.repair.last_repair, Some(ObjectId(900)));
    assert_eq!(
        object.work.docking.repair.health_per_frame.to_bits(),
        0.0f32.to_bits()
    );
    assert_eq!(
        peer.objects[&id]
            .thing()
            .template
            .docking.repair_dock_frames_for_full_heal,
        Some(7.0)
    );
    assert_eq!(peer.objects[&id].work.docking.repair.last_repair, None);
}

#[test]
fn repair_cache_raw_float_values_and_historical_ids_survive() {
    for (frames, rate) in [
        (0.0, f32::INFINITY),
        (0.0, f32::from_bits(0x7fc01234)),
        (-2.0, -4.0),
    ] {
        let (mut world, id) = owner(frames);
        world
            .objects
            .get_mut(&id)
            .unwrap()
            .restore_repair_dock_state(frames, Some(ObjectId(u32::MAX)), rate);
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();
        let object = &restored.objects[&id];
        assert_eq!(
            object.work.docking.repair.last_repair,
            Some(ObjectId(u32::MAX))
        );
        assert_eq!(
            object.work.docking.repair.health_per_frame.to_bits(),
            rate.to_bits()
        );
        assert_eq!(
            object
                .thing()
                .template
                .docking.repair_dock_frames_for_full_heal
                .unwrap()
                .to_bits(),
            frames.to_bits()
        );
    }
}

#[test]
fn repair_cache_missing_on_receiving_dock_is_transactional() {
    let (source, id) = owner(3.0);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot.objects.get_mut(&id).unwrap().lifecycle.repair_dock = None;

    let (mut receiver, same_id) = owner(3.0);
    receiver
        .objects
        .get_mut(&same_id)
        .unwrap()
        .restore_repair_dock_state(3.0, Some(ObjectId(42)), 9.0);
    receiver.timing.frame = 77;
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("missing receiving RepairDock owner")
    );
    assert_eq!(receiver.timing.frame, 77);
    assert_eq!(
        receiver.objects[&same_id].work.docking.repair.last_repair,
        Some(ObjectId(42))
    );
    assert_eq!(
        receiver.objects[&same_id]
            .work.docking.repair
            .health_per_frame,
        9.0
    );
}

#[test]
fn repair_cache_receiving_definition_mismatch_is_transactional() {
    let (source, _) = owner(3.0);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let (mut receiver, id) = owner(4.0);
    receiver.timing.frame = 91;
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .is_err()
    );
    assert_eq!(receiver.timing.frame, 91);
    assert_eq!(
        receiver.objects[&id]
            .thing()
            .template
            .docking.repair_dock_frames_for_full_heal,
        Some(4.0)
    );
}

#[test]
fn repair_cache_save_load_continues_real_docked_action_without_recomputing_rate() {
    use crate::game_logic::{AIState, Player};
    let mut parser = crate::assets::IniParser::new();
    let source_text = "Object SavedRepairDock\n KindOf = VEHICLE REPAIR_PAD\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 20\n End\n Behavior = RepairDockUpdate RepairTag\n TimeForFullHeal = 100\n End\nEnd\nObject SavedRepairPatient\n KindOf = VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 20\n End\n Behavior = AIUpdateInterface PatientAI\n End\nEnd\n";
    parser
        .parse_ini_content(source_text, "saved-repair-dock.ini")
        .unwrap();
    let template = GameLogic::build_template_from_object_definition(
        "SavedRepairDock",
        parser.get_definition("SavedRepairDock").unwrap(),
        None,
    );
    assert_eq!(template.docking.repair_dock_frames_for_full_heal, Some(3.0));
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "SavedRepairOwner", true));
    source
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "saved-repair-dock.ini".into(),
                source_text.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    let dock = source
        .create_object_for_player("SavedRepairDock", 1, glam::Vec3::ZERO)
        .unwrap();
    // C++ only an AIUpdateInterface owner can be in a dock-seeking AI state.
    let master = source
        .create_object_for_player("SavedRepairPatient", 1, glam::Vec3::ZERO)
        .unwrap();
    let frame = source.timing.frame;
    {
        let object = source.objects.get_mut(&master).unwrap();
        object.targeting.target = Some(dock);
        object.set_ai_state(
            AIState::SeekingRepair,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    source.objects.get_mut(&dock).unwrap().work.docking.active_docker = Some(master);
    source.timing.frame = 10;
    source.update_support_states_for_test(&[master], 1.0 / 30.0);
    assert!(source.objects[&master].active_body_ledger.health.current > 20.0);
    assert!(source.objects[&master].active_body_ledger.health.current < 100.0);
    let rate = source.objects[&dock].work.docking.repair.health_per_frame;
    assert_eq!(source.objects[&dock].work.docking.repair.last_repair, Some(master));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "SavedRepairOwner", true));
    // GameLogic::xfer resolves Object TOC names through loaded ThingFactory
    // definitions. Supply the same immutable receiving content as C++.
    restored
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "saved-repair-dock.ini".into(),
                source_text.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        restored.objects[&dock]
            .work.docking.repair.health_per_frame
            .to_bits(),
        rate.to_bits()
    );
    for frame in 11..=15 {
        source.timing.frame = frame;
        restored.timing.frame = frame;
        source.update_support_states_for_test(&[master], 1.0 / 30.0);
        restored.update_support_states_for_test(&[master], 1.0 / 30.0);
        let original = &source.objects[&master];
        let resumed = &restored.objects[&master];
        if frame == 12 {
            // Original f32 additions leave the third pulse one ULP below max.
            assert_eq!(original.active_body_ledger.health.current.to_bits(), 100.0_f32.to_bits() - 1);
            assert_eq!(original.ai_state(), AIState::SeekingRepair);
            assert_eq!(source.objects[&dock].work.docking.repair.last_repair, Some(master));
        } else if frame == 13 {
            assert_eq!(original.active_body_ledger.health.current, 100.0);
            assert_eq!(original.ai_state(), AIState::SeekingRepair);
            assert_eq!(source.objects[&dock].work.docking.repair.last_repair, Some(master));
        } else if frame == 14 {
            assert_eq!(source.objects[&dock].work.docking.repair.last_repair, None);
        }
        assert_eq!(
            resumed.active_body_ledger.health.current.to_bits(),
            original.active_body_ledger.health.current.to_bits()
        );
        assert_eq!(
            resumed.active_body_ledger.previous_health.to_bits(),
            original.active_body_ledger.previous_health.to_bits()
        );
        assert_eq!(resumed.condition.damage.last_damage_source, original.condition.damage.last_damage_source);
        assert_eq!(
            resumed.active_body_ledger.last_healing_timestamp,
            original.active_body_ledger.last_healing_timestamp
        );
        assert_eq!(resumed.ai_state(), original.ai_state());
        assert_eq!(
            restored.objects[&dock].work.docking.repair.last_repair,
            source.objects[&dock].work.docking.repair.last_repair
        );
        assert_eq!(
            restored.objects[&dock]
                .work.docking.repair.health_per_frame
                .to_bits(),
            source.objects[&dock].work.docking.repair.health_per_frame.to_bits()
        );
    }
}

#[test]
fn repair_cache_saved_definition_rebinds_factory_for_future_creations() {
    let (mut source, id) = owner(2.5);
    source
        .objects
        .get_mut(&id)
        .unwrap()
        .restore_repair_dock_state(2.5, Some(ObjectId(90)), 4.0);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut receiver = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded, &mut receiver)
        .unwrap();
    assert_eq!(
        receiver.definitions.templates["RepairCacheOwner"].docking.repair_dock_frames_for_full_heal,
        Some(2.5)
    );
    let created = receiver
        .create_object("RepairCacheOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(
        receiver.objects[&created]
            .thing()
            .template
            .docking.repair_dock_frames_for_full_heal,
        Some(2.5)
    );
    assert_eq!(receiver.objects[&created].work.docking.repair.last_repair, None);
    assert_eq!(receiver.objects[&created].work.docking.repair.health_per_frame, 0.0);
    assert_eq!(
        receiver.objects[&id].work.docking.repair.last_repair,
        Some(ObjectId(90))
    );
}

#[test]
fn repair_cache_rejects_inconsistent_saved_template_without_receiving_catalog() {
    let (mut source, first) = owner(3.0);
    let second = source
        .create_object("RepairCacheOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let record = snapshot.objects[&first].lifecycle.repair_dock.unwrap();
    snapshot
        .objects
        .get_mut(&second)
        .unwrap()
        .lifecycle
        .repair_dock = Some(RepairDockSnapshot {
        frames_bits: 4.0f32.to_bits(),
        ..record
    });
    let mut receiver = GameLogic::new();
    receiver.timing.frame = 81;
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .is_err()
    );
    assert_eq!(receiver.timing.frame, 81);
    assert!(receiver.objects.registered_is_empty());
    assert!(receiver.definitions.templates.is_empty());
}

#[test]
fn malformed_typed_repair_dock_rejects_before_receiver_mutation() {
    let (source, id) = owner(3.0);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .repair_dock
        .as_mut()
        .unwrap()
        .frames_bits = f32::NAN.to_bits();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    assert!(super::super::decode_bincode_world_snapshot(&bytes).is_err());

    let (mut receiver, same_id) = owner(3.0);
    receiver
        .objects
        .get_mut(&same_id)
        .unwrap()
        .restore_repair_dock_state(3.0, Some(ObjectId(42)), 9.0);
    receiver.timing.frame = 77;
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap_err();
    assert!(
        error.to_string().contains("nonfinite authored duration"),
        "{error}"
    );
    assert_eq!(receiver.timing.frame, 77);
    assert_eq!(
        receiver.objects[&same_id].work.docking.repair.last_repair,
        Some(ObjectId(42))
    );
}
