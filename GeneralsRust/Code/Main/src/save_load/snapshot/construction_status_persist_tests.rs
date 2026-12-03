//! CPAD status is independent of BuildAssistant sale queues and peer worlds.
use super::*;
use crate::game_logic::{Player, Team, ThingTemplate};
use glam::Vec3;

fn world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "CPAD", true));
    world
        .templates
        .insert("StatusUnit".into(), ThingTemplate::new("StatusUnit"));
    let first = world
        .create_object_for_player("StatusUnit", 0, Vec3::ZERO)
        .unwrap();
    let second = world
        .create_object_for_player("StatusUnit", 0, Vec3::X)
        .unwrap();
    (world, first, second)
}
fn state(world: &GameLogic) -> Vec<(u32, bool, bool, bool)> {
    let mut values: Vec<_> = world
        .host_objects()
        .registered_values()
        .map(|o| {
            (
                o.id.0,
                o.construction_power_admitted,
                o.status.sold,
                o.status.reconstructing,
            )
        })
        .collect();
    values.sort_unstable_by_key(|row| row.0);
    values
}
#[test]
fn flags_restore_without_sale_queue_or_peer_mutation() {
    let (mut source, id, control) = world();
    let (mut receiving, peer_id, peer_control) = world();
    let (peer, _, _) = world();
    assert_eq!((id, control), (peer_id, peer_control));
    let peer_before = state(&peer);
    {
        let object = source.host_object_mut(id).unwrap();
        object.construction_power_admitted = true;
        object.status.sold = true;
        object.status.reconstructing = true;
    }
    // No sale command or sell_list admission: only canonical Object flags.
    receiving.host_object_mut(control).unwrap().status.sold = true;
    let mut saved = crate::save_load::WorldSnapshot::default();
    saved.lifecycle_footers.construction_completion = Some(capture(&source));
    let bytes = generals_save::encode(&saved).unwrap();
    let decoded = generals_save::decode(&bytes).unwrap();
    apply_from_snapshot(&decoded, &mut receiving).unwrap();
    assert_eq!(state(&receiving), state(&source));
    assert_eq!(state(&peer), peer_before);
    assert_eq!(
        receiving
            .script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        0
    );
}
#[test]
fn absent_completion_record_only_clears_admission() {
    let (mut receiving, id, control) = world();
    receiving.host_object_mut(id).unwrap().status.sold = true;
    let other = receiving.host_object_mut(control).unwrap();
    other.status.reconstructing = true;
    other.construction_power_admitted = true;
    let mut snapshot = crate::save_load::WorldSnapshot::default();
    snapshot.lifecycle_footers.construction_completion = None;
    apply_from_snapshot(&snapshot, &mut receiving).unwrap();
    assert_eq!(
        state(&receiving),
        vec![(id.0, false, true, false), (control.0, false, false, true)],
    );
}

#[test]
fn malformed_typed_rows_leave_every_receiving_flag_unchanged() {
    let (mut receiving, id, control) = world();
    receiving.host_object_mut(control).unwrap().construction_power_admitted = true;
    receiving.host_object_mut(control).unwrap().status.sold = true;
    receiving.host_object_mut(id).unwrap().status.reconstructing = true;
    let before = state(&receiving);
    let row = |object_id| ConstructionCompletionRow {
        object_id,
        power_admitted: true,
        sold: true,
        reconstructing: true,
    };
    for rows in [
        vec![row(id), row(id)],
        vec![row(control), row(id)],
        vec![row(id), row(ObjectId(u32::MAX))],
    ] {
        let mut snapshot = crate::save_load::WorldSnapshot::default();
        snapshot.lifecycle_footers.construction_completion =
            Some(ConstructionCompletionFooterSnapshot { rows });
        assert!(apply_from_snapshot(&snapshot, &mut receiving).is_err());
        assert_eq!(state(&receiving), before);
    }
}

#[test]
fn direct_world_xfer_restores_owned_status_without_sale_queue_or_peer_callbacks() {
    use crate::save_load::{Snapshot, SnapshotBuilder, WorldSnapshot, XferLoad, XferSave};
    use std::io::Cursor;

    let (mut source, id, control) = world();
    let (mut receiving, receiving_id, receiving_control) = world();
    let (peer, peer_id, peer_control) = world();
    assert_eq!((id, control), (receiving_id, receiving_control));
    assert_eq!((id, control), (peer_id, peer_control));
    source.set_current_frame(73);
    receiving.set_current_frame(119);
    for (world, frame) in [(&source, 69), (&receiving, 117), (&peer, 41)] {
        world
            .script_interpreter()
            .unwrap()
            .set_object_count_changed_frame(frame);
    }
    {
        let object = source.host_object_mut(id).unwrap();
        object.construction_power_admitted = true;
        object.status.sold = true;
        object.status.reconstructing = true;
    }
    // Deliberately no sale command: BuildAssistant's queue is not authority
    // for Object's independently saved SOLD/reconstructing continuation.
    {
        let object = receiving.host_object_mut(control).unwrap();
        object.construction_power_admitted = true;
        object.status.sold = true;
        object.status.reconstructing = true;
    }
    let source_before = state(&source);
    let peer_before = state(&peer);
    let peer_frame = peer.get_current_frame();
    let peer_callback_frame = peer
        .script_interpreter()
        .unwrap()
        .object_count_changed_frame();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut encoded = Cursor::new(Vec::new());
    snapshot.xfer(&mut XferSave::new(&mut encoded)).unwrap();
    let mut decoded = WorldSnapshot::default();
    decoded
        .xfer(&mut XferLoad::new(Cursor::new(encoded.into_inner())))
        .unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    assert_eq!(receiving.get_current_frame(), 73);
    assert_eq!(state(&receiving), source_before);
    assert_eq!(state(&source), source_before);
    assert_eq!(state(&peer), peer_before);
    assert_eq!(peer.get_current_frame(), peer_frame);
    assert_eq!(
        peer.script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        peer_callback_frame
    );
    assert_eq!(
        receiving
            .script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        0
    );
    assert_eq!(
        source
            .script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        69
    );
}
