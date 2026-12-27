//! Large group orders retain one place per unit in the receiving match.
use generals_main::game_logic::ObjectId;
use generals_main::game_logic::pathfinding::{PathfindingSystem, PendingHostPath};
use glam::Vec3;

fn request(id: u32) -> PendingHostPath {
    PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::ZERO,
        destination: Vec3::new(id as f32, 0.0, 0.0),
        waypoints: Vec::new(),
        follow_path_appends: Vec::new(),
        aircraft: false,
        surfaces: 1,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
    }
}

#[test]
fn orders_beyond_the_old_ring_capacity_do_not_evict_waiters_or_touch_peers() {
    let mut owner = PathfindingSystem::new(100.0, 100.0);
    let mut peer = PathfindingSystem::new(100.0, 100.0);
    assert!(peer.queue_path(request(1)));
    for id in 1..=1200 {
        assert!(owner.queue_path(request(id)));
    }
    assert!(owner.queue_path(request(512)));
    assert_eq!(owner.pending_path_count(), 1200);
    assert_eq!(owner.pop_pending_path().unwrap().unit_id, ObjectId(1));
    assert!(owner.queue_path(request(1)));
    let ids: Vec<_> = owner
        .take_pending_paths()
        .into_iter()
        .map(|r| r.unit_id.0)
        .collect();
    assert_eq!(ids, (2..=1200).chain([1]).collect::<Vec<_>>());
    assert_eq!(peer.pending_path_count(), 1);
    assert_eq!(peer.pop_pending_path().unwrap().unit_id, ObjectId(1));
}
