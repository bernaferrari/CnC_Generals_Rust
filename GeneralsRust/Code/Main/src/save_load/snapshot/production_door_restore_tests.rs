use crate::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
use glam::Vec3;

#[test]
fn snapshot_round_trips_war_factory_door_phase() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaWarFactory".to_string(),
        ThingTemplate::new("AmericaWarFactory"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let factory_id = source
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(20.0, 0.0, 16.0))
        .expect("factory");
    {
        let factory = source.host_object_mut(factory_id).expect("factory");
        factory.work.production.production_doors.phases = [1, 0, 0, 0];
        factory.work.production.production_doors.phase_end_frames = [140, 0, 0, 0];
        factory.work.production.production_doors.active_index = 0;
        factory.work.production.production_doors.hold_opens[0] = true;
        factory.work.construction.complete_clear_frame = 90;
    }

    let builder = super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    assert!(
        snapshot.objects[&factory_id].production_door.is_some(),
        "production_doors continuation must be captured"
    );

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let loaded = restored.host_object(factory_id).expect("restored factory");
    assert_eq!(loaded.work.production.production_doors.phases, [1, 0, 0, 0]);
    assert_eq!(loaded.work.production.production_doors.phase_end_frames, [140, 0, 0, 0]);
    assert_eq!(loaded.work.production.production_doors.active_index, 0);
    assert!(loaded.work.production.production_doors.hold_opens[0]);
    assert_eq!(loaded.work.construction.complete_clear_frame, 90);

    let mut factory = restored.host_object_mut(factory_id).expect("tick factory");
    // C++ ProductionUpdate.cpp:528 uses elapsed > DoorOpeningTime.
    // Xfer preserves the opening marker; post-load does not advance it.
    assert!(!factory.tick_production_door(140));
    assert_eq!(factory.work.production.production_doors.phases[0], 1);
    assert_eq!(factory.work.production.production_doors.phase_end_frames[0], 140);
    assert!(!factory.tick_production_door(141));
    assert_eq!(factory.work.production.production_doors.phases[0], 2);
    // The saved hold keeps WAITING_OPEN after its wait duration expires.
    assert!(!factory.tick_production_door(10_141));
    assert_eq!(factory.work.production.production_doors.phases[0], 2);
    assert!(factory.work.production.production_doors.hold_opens[0]);
}

fn world_with_factory() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.definitions.templates.insert(
        "AmericaWarFactory".to_string(),
        ThingTemplate::new("AmericaWarFactory"),
    );
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let factory = world
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(20.0, 0.0, 16.0))
        .expect("factory");
    (world, factory)
}

#[test]
fn hold_on_a_nonprimary_door_survives_typed_world_with_no_active_phase() {
    use crate::save_load::WorldSnapshot;

    let (mut source, factory) = world_with_factory();
    source
        .host_object_mut(factory)
        .unwrap()
        .work.production.production_doors
        .hold_opens[2] = true;
    let builder = super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let encoded = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&encoded).unwrap();

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let object = restored.host_object(factory).unwrap();
    assert_eq!(object.work.production.production_doors.phases, [0; 4]);
    assert_eq!(
        object.work.production.production_doors.hold_opens,
        [false, false, true, false]
    );
}

#[test]
fn malformed_typed_production_door_rejects_before_receiver_mutation() {
    let (mut source, factory) = world_with_factory();
    {
        let object = source.host_object_mut(factory).unwrap();
        object.work.production.production_doors.phases = [1, 0, 0, 0];
        object.work.production.production_doors.phase_end_frames = [140, 0, 0, 0];
        object.work.production.production_doors.hold_opens[0] = true;
        object.work.construction.complete_clear_frame = 90;
    }
    let builder = super::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let saved = snapshot
        .objects
        .get_mut(&factory)
        .unwrap()
        .production_door
        .as_mut()
        .unwrap();
    saved.doors.active_index = 4;

    let (mut receiving, receiving_factory) = world_with_factory();
    {
        let object = receiving.host_object_mut(receiving_factory).unwrap();
        object.work.production.production_doors.phases = [4, 0, 0, 0];
        object.work.production.production_doors.phase_end_frames = [300, 0, 0, 0];
        object.work.construction.complete_clear_frame = 30;
    }
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("invalid production-door active index"),
        "{error}"
    );
    let object = receiving.host_object(receiving_factory).unwrap();
    assert_eq!(object.work.production.production_doors.phases, [4, 0, 0, 0]);
    assert_eq!(object.work.production.production_doors.phase_end_frames, [300, 0, 0, 0]);
    assert_eq!(object.work.construction.complete_clear_frame, 30);
}
