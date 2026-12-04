//! Encoding controls for the Rust functional onDie latch; not C++ wire fields.
use super::*;
use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
use crate::save_load::snapshot::SnapshotBuilder;
use glam::Vec3;

fn fixture() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Latch owner", true));
    let mut oil = ThingTemplate::new("TechOilDerrick");
    oil.set_health(500.0).add_kind_of(KindOf::Structure);
    source.templates.insert("TechOilDerrick".into(), oil);
    source
        .templates
        .insert("LatchInactive".into(), ThingTemplate::new("LatchInactive"));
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
    source.mark_object_for_destruction(kept, None);
    let kept_object = source.host_object(kept).unwrap();
    assert!(kept_object.status.on_die_started);
    assert!(kept_object.status.keep_as_rubble && !kept_object.status.destroyed);
    assert!(kept_object.slow_death.is_none());
    let object = source.host_object_mut(phase_only).unwrap();
    let mut death = HostSlowDeathData::default();
    death.phase = crate::game_logic::host_slow_death::HostSlowDeathPhase::WaitingToSink;
    object.slow_death = Some(death);
    object.health.current = 0.0;
    assert!(!object.status.on_die_started);
    assert!(!source.host_object(inactive).unwrap().status.on_die_started);
    (source, kept, inactive, phase_only)
}

#[test]
fn oxfr_death_start_exact_bool_survives_snapshot_builder_for_keepobject_and_inactive() {
    let (source, kept, inactive, phase_only) = fixture();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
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
            .slow_death
            .as_ref()
            .unwrap()
            .phase,
        crate::game_logic::host_slow_death::HostSlowDeathPhase::WaitingToSink
    );
    assert!(source.host_object(kept).unwrap().status.on_die_started);
}

#[test]
fn oxfr_death_start_records_follow_existing_module_vectors_in_sorted_order() {
    let (source, kept, inactive, phase_only) = fixture();
    let record = capture_record(&source).unwrap();
    let decoded = &record;
    let records: Vec<_> = decoded
        .death_start
        .iter()
        .map(|entry| (entry.object_id, entry.on_die_started))
        .collect();
    assert_eq!(
        records,
        vec![(kept.0, true), (inactive.0, false), (phase_only.0, false)]
    );
    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    restored.add_player(Player::new(0, Team::USA, "Latch owner", true));
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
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
    apply(&mut restored, record).unwrap();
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
