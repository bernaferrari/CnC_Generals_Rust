use generals_main::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
use generals_main::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
use generals_sim::weapon::WeaponSetType;
use glam::Vec3;

fn world() -> (GameLogic, ObjectId) {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "GLATechnical".to_string(),
        ThingTemplate::new("GLATechnical"),
    );
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let id = logic
        .create_object("GLATechnical", Team::GLA, Vec3::new(12.0, 0.0, 8.0))
        .expect("technical");
    (logic, id)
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
    technical.display.appearance.safe_occlusion_frame = u32::from_le_bytes(*b"WSFL");
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let snapshot = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();

    let (mut restored, _) = world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore snapshot");
    let loaded = restored.host_object(source_id).expect("restored technical");
    assert_eq!(loaded.weapon_crate_upgrade(), 1);
    assert_eq!(loaded.display.appearance.safe_occlusion_frame, u32::from_le_bytes(*b"WSFL"));
    assert_eq!(loaded.weapon_condition_flags(), expected_flags);
}

#[test]
fn invalid_object_identity_is_rejected_before_weapon_state_can_change() {
    let (mut source, source_id) = world();
    source
        .host_object_mut(source_id)
        .unwrap()
        .apply_salvage_weapon_upgrade(0);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    snapshot.objects.get_mut(&source_id).unwrap().id = ObjectId(0);

    let (mut receiving, receiving_id) = world();
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .is_err()
    );
    assert_eq!(receiving.host_objects().registered_keys().count(), 1);
    assert_eq!(
        receiving
            .host_object(receiving_id)
            .unwrap()
            .weapon_crate_upgrade(),
        0
    );
}
