//! Encoding controls for the Rust functional onDie latch; not C++ wire fields.
use crate::game_logic::host_slow_death::HostSlowDeathData;
use crate::game_logic::{GameLogic, KindOf, ObjectId, Player, Team, ThingTemplate};
use crate::save_load::snapshot::SnapshotBuilder;
use glam::Vec3;

fn admit_death_start_fixture_objects(logic: &mut GameLogic) {
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "death-start-fixtures.ini".to_owned(),
                r#"Object TechOilDerrick
  KindOf = STRUCTURE
  Body = ActiveBody OilBody
    MaxHealth = 500
    InitialHealth = 500
  End
  Behavior = KeepObjectDie ModuleTag_Keep
  End
End
Object LatchInactive
  KindOf = STRUCTURE
  Body = ActiveBody LatchBody
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#
                .to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
}

fn fixture() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Latch owner", true));
    admit_death_start_fixture_objects(&mut source);
    let kept = source
        .create_object("TechOilDerrick", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let inactive = source
        .create_object("LatchInactive", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let phase_only = source
        .create_object("LatchInactive", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    // Exercise the existing actual KeepObject death-start dispatch. The other
    // two rows are encoding controls: phase/HP must never infer the latch.
    let _ = source.mark_object_for_destruction(kept, None);
    let kept_object = source.host_object(kept).unwrap();
    assert!(kept_object.status.on_die_started);
    assert!(kept_object.status.keep_as_rubble && !kept_object.status.destroyed);
    assert!(kept_object.life.slow_death.is_none());
    let object = source.host_object_mut(phase_only).unwrap();
    let mut death = HostSlowDeathData::default();
    death.phase = crate::game_logic::host_slow_death::HostSlowDeathPhase::WaitingToSink;
    object.life.slow_death = Some(Box::new(death));
    object.active_body_ledger.health.current = 0.0;
    assert!(!object.status.on_die_started);
    assert!(!source.host_object(inactive).unwrap().status.on_die_started);
    (source, kept, inactive, phase_only)
}

#[test]
fn saved_death_start_is_independent_of_dead_health_and_slow_death_phase() {
    let (source, kept, inactive, phase_only) = fixture();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    admit_death_start_fixture_objects(&mut restored);
    restored.definitions.templates = source.definitions.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "Latch owner", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(
        restored.host_object(kept).unwrap().status.on_die_started,
        "restored actual KeepObject must retain the functional callback latch"
    );
    assert!(
        !restored
            .host_object(inactive)
            .unwrap()
            .status
            .on_die_started
    );
    assert!(
        !restored
            .host_object(phase_only)
            .unwrap()
            .status
            .on_die_started,
        "death phase and dead HP cannot invent a callback latch"
    );
    assert_eq!(
        restored
            .host_object(phase_only)
            .unwrap()
            .life.slow_death
            .as_ref()
            .unwrap()
            .phase,
        crate::game_logic::host_slow_death::HostSlowDeathPhase::WaitingToSink
    );
    assert!(source.host_object(kept).unwrap().status.on_die_started);
}

#[test]
fn saved_false_death_start_overwrites_an_equal_id_receiving_world() {
    let (source, kept, inactive, phase_only) = fixture();
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut restored, receiving_kept, receiving_inactive, receiving_phase_only) = fixture();
    assert_eq!(
        (kept, inactive, phase_only),
        (receiving_kept, receiving_inactive, receiving_phase_only)
    );
    // Set stale values to check the encoded false rows are applied explicitly.
    restored
        .host_object_mut(inactive)
        .unwrap()
        .status
        .on_die_started = true;
    restored
        .host_object_mut(phase_only)
        .unwrap()
        .status
        .on_die_started = true;
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(restored.host_object(kept).unwrap().status.on_die_started);
    assert!(
        !restored
            .host_object(inactive)
            .unwrap()
            .status
            .on_die_started
    );
    assert!(
        !restored
            .host_object(phase_only)
            .unwrap()
            .status
            .on_die_started
    );
}

#[test]
fn malformed_owned_slow_death_fails_before_mutating_receiver() {
    let (source, _, _, phase_only) = fixture();
    let (mut receiver, _, _, receiver_id) = fixture();
    assert_eq!(phase_only, receiver_id);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot
        .objects
        .get_mut(&phase_only)
        .unwrap()
        .lifecycle
        .behaviors
        .slow_death
        .as_mut()
        .unwrap()
        .sink_offset = f32::NAN;

    receiver
        .host_object_mut(receiver_id)
        .unwrap()
        .status
        .off_map = true;
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let error = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap_err();
    assert!(
        error.to_string().contains("SlowDeath runtime scalar"),
        "{error}"
    );
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap_err();
    assert!(
        error.to_string().contains("SlowDeath runtime scalar"),
        "{error}"
    );
    assert!(receiver.host_object(receiver_id).unwrap().status.off_map);
}
