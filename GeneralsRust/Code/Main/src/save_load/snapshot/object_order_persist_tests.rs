use super::*;

use crate::game_logic::{Player, Team, ThingTemplate};
use crate::save_load::SnapshotBuilder;
use glam::Vec3;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    let mut template = ThingTemplate::new("SavedListUnit");
    template.set_health(100.0);
    world.templates.insert(template.name.clone(), template);
    for id in [700, 9, 300] {
        world.set_next_object_id_for_restore(ObjectId(id));
        world
            .create_object_for_player("SavedListUnit", 0, Vec3::ZERO)
            .unwrap();
    }
    world
}

#[test]
fn snapshot_admits_records_in_saved_list_order_like_original_xfer() {
    let source = world();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(
        source.objects.ordered_ids(),
        &[ObjectId(300), ObjectId(9), ObjectId(700)]
    );
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    restored.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    // C++ writes head→next, then newObject/registerObject prepends every
    // loaded record. No later loadPostProcess reverses that original list.
    assert_eq!(
        restored.objects.ordered_ids(),
        &[ObjectId(700), ObjectId(9), ObjectId(300)]
    );
    restored.set_next_object_id_for_restore(ObjectId(80));
    restored
        .create_object_for_player("SavedListUnit", 0, Vec3::ZERO)
        .unwrap();
    assert_eq!(restored.objects.ordered_ids()[0], ObjectId(80));
    assert_eq!(source.objects.ordered_ids()[0], ObjectId(300));
}

#[test]
fn snapshot_restores_wrapped_object_cursor_and_skips_live_ids() {
    let mut source = world();
    let builder = SnapshotBuilder::new();
    for (cursor, expected) in [(0, 1), (9, 10)] {
        source.set_next_object_id_for_restore(ObjectId(cursor));
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = snapshot.to_bytes().unwrap();
        let decoded = super::super::WorldSnapshot::from_bytes(&bytes).unwrap();
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
        restored.templates = source.templates.clone();
        builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
        assert_eq!(restored.next_object_id_for_snapshot(), ObjectId(cursor));
        let id = restored.create_object_for_player("SavedListUnit", 0, Vec3::ZERO).unwrap();
        assert_eq!(id, ObjectId(expected));
    }
}

#[test]
fn restored_team_roster_follows_object_admission_even_after_a_member_rejoined() {
    let source = world();
    let team_id = source.host_default_team_id(0).expect("source Team");
    let source_team = source
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    {
        let mut team = source_team.write().unwrap();
        // Leaving and rejoining changes Team order independently of the
        // global Object list. Reversing the saved Team rows would also fail.
        team.remove_member(9);
        team.add_member(9);
        assert_eq!(team.get_members(), &[9, 300, 700]);
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    restored.templates = source.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();

    let restored_team = restored
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    // Object.cpp:853 prepends at setOrRestoreTeam. Team.cpp:2679–2724
    // only checks the incoming IDs and performs no later reorder.
    assert_eq!(restored_team.read().unwrap().get_members(), &[700, 9, 300]);
    assert_eq!(source_team.read().unwrap().get_members(), &[9, 300, 700]);
}

#[test]
fn invalid_typed_team_members_leave_receiving_roster_unchanged() {
    let builder = SnapshotBuilder::new();
    let source = world();
    let mut receiving = world();
    receiving.set_current_frame(713);
    let team_id = receiving.host_default_team_id(0).unwrap();
    let team = receiving
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    let before = team.read().unwrap().get_members().to_vec();

    for invalid_member in [444, before[1]] {
        let mut invalid = builder.create_world_snapshot(&source).unwrap();
        let roster = invalid
            .lifecycle_footers
            .player_team_chunks
            .as_mut()
            .unwrap()
            .teams
            .as_mut()
            .unwrap()
            .teams
            .iter_mut()
            .find(|team| team.team_id == team_id)
            .unwrap();
        roster.members[0] = invalid_member;

        let error = builder
            .restore_from_snapshot(&invalid, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("Invalid or duplicate saved member"));
        assert_eq!(receiving.frame, 713);
        assert_eq!(team.read().unwrap().get_members(), before);
    }
}

#[test]
fn typed_order_requires_exact_roster_coverage() {
    let world = world();
    let snapshot = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    for ids in [
        vec![700, 9],
        vec![700, 9, 9],
        vec![700, 9, 0],
        vec![700, 9, 444],
    ] {
        let ids: Vec<_> = ids.into_iter().map(ObjectId).collect();
        assert!(validate(&ids, &snapshot.objects).is_err());
    }
    let ids = [ObjectId(300), ObjectId(9), ObjectId(700)];
    validate(&ids, &snapshot.objects).unwrap();
}

#[test]
fn invalid_order_is_rejected_before_mutating_receiving_world() {
    let source = world();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot.lifecycle_records.object_order.clear();
    assert!(snapshot.to_bytes().is_err());
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decode_error = super::super::decode_bincode_world_snapshot(&bytes).unwrap_err();
    assert!(decode_error.to_string().contains("Object list order"));
    let mut receiving = world();
    receiving.set_current_frame(713);
    let before = receiving.objects.ordered_ids().to_vec();
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .is_err()
    );
    assert_eq!(receiving.frame, 713);
    assert_eq!(receiving.objects.ordered_ids(), before);
}
