use generals_sim::weapon::WeaponSetType;
use generals_main::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
use generals_main::save_load::snapshot::{LifecycleRecordPayload, SnapshotBuilder, WorldSnapshot};
use glam::Vec3;

fn world() -> (GameLogic, ObjectId) {
    let mut logic = GameLogic::new();
    logic.templates.insert(
        "GLATechnical".to_string(),
        ThingTemplate::new("GLATechnical"),
    );
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let id = logic
        .create_object("GLATechnical", Team::GLA, Vec3::new(12.0, 0.0, 8.0))
        .expect("technical");
    (logic, id)
}

fn typed_wsfl_row_count(snapshot: &WorldSnapshot) -> usize {
    let record = snapshot
        .lifecycle_records
        .weapon_sets
        .as_ref()
        .expect("typed WSFL continuation");
    assert_eq!(record.version, 4);
    match &record.payload {
        LifecycleRecordPayload::WeaponSets(payload) => payload.objects.len(),
        other => panic!("WSFL typed payload has wrong representation: {other:?}"),
    }
}

fn receiving_world() -> (GameLogic, ObjectId) {
    world()
}

#[test]
fn weapon_set_flags_round_trip_in_a_real_snapshot() {
    let (mut source, source_id) = world();
    let technical = source.host_object_mut(source_id).unwrap();
    technical.apply_salvage_weapon_upgrade(0);
    technical.set_weapon_condition_at_frame(WeaponSetType::PlayerUpgrade as u8, true, 0);
    let expected_flags = technical.weapon_condition_flags();
    // The same four bytes that used to be a positional WSFL tag remain valid
    // object residual data in OXOB; typed lifecycle state must keep them inert.
    technical.safe_occlusion_frame = u32::from_le_bytes(*b"WSFL");
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    assert_eq!(typed_wsfl_row_count(&snapshot), 1);
    assert!(
        !snapshot
            .lifecycle_tail
            .windows(4)
            .any(|bytes| bytes == b"WSFL"),
        "typed current emission must not retain positional WSFL"
    );

    let (mut restored, _) = receiving_world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore snapshot");
    let loaded = restored.host_object(source_id).expect("restored technical");
    assert_eq!(loaded.weapon_crate_upgrade(), 1);
    assert_eq!(loaded.safe_occlusion_frame, u32::from_le_bytes(*b"WSFL"));
    assert_eq!(loaded.weapon_condition_flags(), expected_flags);
}

#[test]
fn malformed_or_duplicate_wsfl_rows_are_rejected_before_receiving_world_mutation() {
    for malformed_kind in ["duplicate", "invalid_owner"] {
        let (mut source, source_id) = world();
        source
            .host_object_mut(source_id)
            .unwrap()
            .apply_salvage_weapon_upgrade(0);
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let record = snapshot.lifecycle_records.weapon_sets.as_mut().unwrap();
        let LifecycleRecordPayload::WeaponSets(payload) = &mut record.payload else {
            panic!("expected typed weapon sets");
        };
        if malformed_kind == "duplicate" {
            payload.objects.push(payload.objects[0].clone());
        } else {
            payload.objects[0].object_id = ObjectId(0);
        }

        let (mut receiving, receiving_id) = receiving_world();
        let object_count = receiving.host_objects().registered_keys().count();
        let before_upgrade = receiving
            .host_object(receiving_id)
            .unwrap()
            .weapon_crate_upgrade();
        assert!(
            builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .is_err()
        );
        assert_eq!(
            receiving.host_objects().registered_keys().count(),
            object_count,
            "invalid WSFL framing must be rejected before replacing receiving objects"
        );
        assert_eq!(
            receiving
                .host_object(receiving_id)
                .unwrap()
                .weapon_crate_upgrade(),
            before_upgrade
        );
    }
}
