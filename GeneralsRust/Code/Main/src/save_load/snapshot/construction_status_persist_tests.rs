//! Construction status survives a world restore independently of sale queues.
use crate::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
use crate::save_load::{SnapshotBuilder, WorldSnapshot};
use glam::Vec3;

fn world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Builder", true));
    world
        .definitions.templates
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
                o.work.construction.power_admitted,
                o.status.sold,
                o.status.reconstructing,
            )
        })
        .collect();
    values.sort_unstable_by_key(|row| row.0);
    values
}
#[test]
fn world_save_restores_owned_status_without_sale_queue_or_peer_callbacks() {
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
        object.work.construction.power_admitted = true;
        object.status.sold = true;
        object.status.reconstructing = true;
    }
    // Deliberately no sale command: BuildAssistant's queue is not authority
    // for Object's independently saved SOLD/reconstructing continuation.
    {
        let object = receiving.host_object_mut(control).unwrap();
        object.work.construction.power_admitted = true;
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
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let owner_status = &snapshot.objects[&id].status;
    assert!(owner_status.construction_power_admitted);
    assert!(owner_status.sold);
    assert!(owner_status.reconstructing);
    assert!(!snapshot.objects[&control].status.sold);
    let encoded = snapshot.to_bytes().unwrap();
    let decoded = WorldSnapshot::from_bytes(&encoded).unwrap();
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
