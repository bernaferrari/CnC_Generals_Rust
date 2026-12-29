use gamelogic::ai::pathfind_complete::{PathRequest, PathfindingSystem, SURFACE_GROUND};
use generals_sim::pathfinding::{GridCoord, PathfindCellType};

#[test]
fn repeated_search_observes_current_world_without_affecting_peer() {
    let mut world = PathfindingSystem::new(16, 16);
    let mut peer = PathfindingSystem::new(16, 16);
    world.new_map();
    peer.new_map();
    let request = PathRequest::new(
        GridCoord::new(2, 2).to_world(0.0),
        GridCoord::new(10, 2).to_world(0.0),
        SURFACE_GROUND,
    );
    assert!(world.find_path(request).is_some());
    assert!(peer.find_path(request).is_some());
    world.set_cell_type(&request.to, PathfindCellType::Impassable);
    assert!(
        world.find_path(request).is_none(),
        "changed destination must be checked again"
    );
    assert!(
        peer.find_path(request).is_some(),
        "peer grid must not change"
    );
    world.set_cell_type(&request.to, PathfindCellType::Clear);
    assert!(
        world.find_path(request).is_some(),
        "restored destination must be searched again"
    );
}

#[test]
fn partial_routes_stop_at_the_barrier_and_new_maps_clear_it() {
    let mut grid = PathfindingSystem::new(8, 5);
    grid.new_map();
    for y in 0..5 {
        grid.set_cell_type(
            &GridCoord::new(4, y).to_world(0.0),
            PathfindCellType::Impassable,
        );
    }
    let mut request = PathRequest::new(
        GridCoord::new(1, 2).to_world(0.0),
        GridCoord::new(6, 2).to_world(0.0),
        SURFACE_GROUND,
    );
    assert!(grid.find_path(request).is_none());
    request.allow_partial = true;
    let partial = grid.find_path(request).unwrap();
    assert_eq!(partial.first().unwrap().coord, GridCoord::new(1, 2));
    assert_eq!(partial.last().unwrap().coord, GridCoord::new(3, 2));
    grid.new_map();
    let restored = grid.find_path(request).unwrap();
    assert_eq!(restored.last().unwrap().coord, GridCoord::new(6, 2));
}

#[test]
fn a_queue_batch_deduplicates_and_defers_retries() {
    let mut grid = PathfindingSystem::new(4, 4);
    grid.new_map();
    for id in [7, 7, 4, 9] {
        assert!(grid.queue_for_path(id));
    }
    let mut seen = Vec::new();
    let mut run = |max| {
        grid.process_queue_with_owner(max, |id, grid| {
            seen.push(id);
            if id == 7 {
                grid.queue_for_path(id);
            }
            Ok(true)
        })
        .unwrap()
    };
    assert_eq!(run(1), 1);
    assert_eq!(run(10), 3);
    assert_eq!(seen, [7, 4, 9, 7]);
    grid.new_map();
    assert_eq!(
        grid.process_queue_with_owner(1, |_, _| unreachable!())
            .unwrap(),
        0
    );
}
