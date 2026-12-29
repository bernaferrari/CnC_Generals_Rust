use crate::game_logic::host_strategy_center::{
    STRATEGY_CENTER_STEALTH_DETECTION_RANGE, STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
};
use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
use glam::Vec3;

#[test]
fn snapshot_round_trips_strategy_center_detector() {
    let mut source = GameLogic::new();
    let mut center = ThingTemplate::new("AmericaStrategyCenter");
    center.add_kind_of(KindOf::Structure);
    source
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), center);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            Vec3::new(12.0, 0.0, 8.0),
        )
        .expect("strategy center");
    {
        let object = source.host_object_mut(id).expect("center obj");
        object.set_detector_state(
            true,
            STRATEGY_CENTER_STEALTH_DETECTION_RANGE,
            STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
        );
        object.sensors.detector.next_scan_frame = 42;
    }

    let builder = super::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    assert!(
        snapshot.objects[&id].stealth_detector.is_some(),
        "stealth detector continuation must be captured"
    );

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");

    let loaded = restored.host_object(id).expect("restored center");
    assert!(
        loaded.sensors.detector.enabled,
        "S&D detector must stay armed after load"
    );
    assert!((loaded.sensors.detector.range - STRATEGY_CENTER_STEALTH_DETECTION_RANGE).abs() < 1e-4);
    assert_eq!(
        loaded.sensors.detector.rate_frames,
        STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES
    );
    assert_eq!(loaded.sensors.detector.next_scan_frame, 42);
}

#[test]
fn malformed_typed_stealth_detector_rejects_before_receiver_mutation() {
    let mut source = GameLogic::new();
    let mut center = ThingTemplate::new("AmericaStrategyCenter");
    center.add_kind_of(KindOf::Structure);
    source
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), center);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    source
        .host_object_mut(id)
        .unwrap()
        .set_detector_state(true, 500.0, 15);
    source.host_object_mut(id).unwrap().sensors.detector.next_scan_frame = 42;
    let builder = super::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let saved = snapshot
        .objects
        .get_mut(&id)
        .unwrap()
        .stealth_detector
        .as_mut()
        .unwrap();
    saved.range = f32::NAN;

    let mut receiving = GameLogic::new();
    receiving.definitions.templates = source.definitions.templates.clone();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    let receiving_id = receiving
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    receiving
        .host_object_mut(receiving_id)
        .unwrap()
        .set_detector_state(true, 250.0, 9);
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap_err();
    assert!(
        error.to_string().contains("invalid stealth-detector range"),
        "{error}"
    );
    assert_eq!(
        receiving.host_object(receiving_id).unwrap().sensors.detector.range,
        250.0
    );
    assert_eq!(
        receiving
            .host_object(receiving_id)
            .unwrap()
            .sensors.detector
            .rate_frames,
        9
    );
}
