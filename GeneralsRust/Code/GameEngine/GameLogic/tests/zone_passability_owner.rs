use gamelogic::ai::pathfind_complete::PathfindingSystem;

fn process_one(world: &mut PathfindingSystem) -> Result<(usize, usize), String> {
    let mut calls = 0;
    let count = world.process_queue_with_owner(1, |_, _| {
        calls += 1;
        Ok(true)
    })?;
    Ok((count, calls))
}

#[test]
fn clearing_passability_does_not_request_a_zone_recalculation() -> Result<(), String> {
    let mut owner = PathfindingSystem::new(20, 20);
    let mut peer = PathfindingSystem::new(20, 20);
    owner.new_map_from_classified_cells();
    peer.new_map_from_classified_cells();

    owner.clear_zone_passable_flags();
    assert!(owner.queue_for_path(1));
    assert!(peer.queue_for_path(1));
    assert_eq!(process_one(&mut owner)?, (1, 1));
    assert_eq!(process_one(&mut peer)?, (1, 1));
    Ok(())
}
