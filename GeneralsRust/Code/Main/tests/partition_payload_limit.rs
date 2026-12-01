use generals_main::game_logic::GameLogic;
use generals_main::save_load::SnapshotBuilder;

#[path = "common/save_migration.rs"]
mod save_migration;

#[test]
fn oversized_partition_frame_is_rejected_before_reading_its_body() {
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&GameLogic::new()).unwrap();
    assert!(
        !snapshot.lifecycle_tail.windows(4).any(|tag| tag == b"PCOI"),
        "typed current emission must not retain positional PCOI"
    );
    save_migration::detach_lifecycle_records(&mut snapshot);
    let range = save_migration::record_range(&snapshot, b"PCOI");
    let offset = range.start;
    snapshot.lifecycle_tail[offset + 8..offset + 12]
        .copy_from_slice(&(512u32 * 1024 * 1024 + 1).to_le_bytes());
    let mut receiver = GameLogic::new();
    let mut peer = GameLogic::new();
    receiver.update();
    peer.update();
    peer.update();
    let receiver_frame = receiver.get_frame();
    let peer_frame = peer.get_frame();
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("lifecycle record payload truncated"),
        "{error}"
    );
    assert_eq!(receiver.get_frame(), receiver_frame);
    assert_eq!(peer.get_frame(), peer_frame);
}
