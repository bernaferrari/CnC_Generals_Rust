use super::*;
use crate::game_logic::pathfinding::PathfindingSystem;
use generals_sim::pathfinding::{SURFACE_AIR, SURFACE_GROUND};

fn mover(id: ObjectId, kind: KindOf, from: Vec3, goal: Vec3) -> Object {
    let mut template = ThingTemplate::new("RepathMover");
    template.add_kind_of(kind).set_health(100.);
    let mut unit = Object::new(template, id, Team::USA);
    unit.motion.locomotor.locomotor_surfaces = if kind == KindOf::Aircraft {
        SURFACE_AIR
    } else {
        SURFACE_GROUND
    };
    unit.set_position(from);
    unit.set_status_moving(true);
    unit.motion.navigation.requested_destination = Some(goal);
    unit.motion.navigation.is_final_goal = true;
    unit.motion.navigation.path_timestamp = 3;
    unit
}

// AIUpdate.cpp:1603–1662 compares all three coordinates before replacing
// a stuck flight path. Only the ground branch clears the prior retry flag.
#[test]
fn quick_repaths_keep_air_retries_and_reuse_only_a_matching_altitude() {
    let mut world = GameLogic::new();
    world.timing.frame = 100;
    let [near, edge, ground] = [1, 2, 3].map(ObjectId);
    let from = Vec3::new(15., 7., 35.);
    let goal = Vec3::new(95., 27., 35.);
    for (id, delta) in [(near, 0.25), (edge, 0.5)] {
        let mut unit = mover(id, KindOf::Aircraft, from, goal);
        unit.movement
            .set_path_coords(vec![from, goal + delta * Vec3::Y]);
        unit.motion.blocking.is_blocked_and_stuck = true;
        unit.motion.blocking.num_frames_blocked = 8;
        unit.motion.blocking.retry_path = true;
        world.objects.insert(id, unit);
    }
    let mut walker = mover(ground, KindOf::Infantry, from.with_y(0.), goal.with_y(0.));
    walker.motion.navigation.is_final_goal = false;
    walker.motion.blocking.retry_path = true;
    world.objects.insert(ground, walker);
    world.refresh_movement_routes(&[near, ground, edge]);

    let kept = &world.objects[&near];
    assert_eq!(kept.movement.path[1], goal + 0.25 * Vec3::Y);
    assert_eq!((kept.motion.navigation.path_timestamp, kept.motion.blocking.num_frames_blocked), (3, 8));
    assert!(kept.motion.blocking.is_blocked_and_stuck && kept.motion.blocking.retry_path);
    let new = &world.objects[&edge];
    assert_eq!(new.movement.path.coords(), [from.with_y(goal.y), goal]);
    assert_eq!(new.movement.current_path_position(), Some(goal));
    assert_eq!((new.motion.navigation.path_timestamp, new.motion.blocking.num_frames_blocked), (100, 0));
    assert!(!new.motion.blocking.is_blocked_and_stuck && new.motion.blocking.retry_path);
    let walker = &world.objects[&ground];
    assert_eq!(walker.movement.target_position, Some(goal.with_y(0.)));
    assert!(!walker.motion.blocking.retry_path);
}

// AIUpdate.cpp:1697–1754 uses a closest path only when there is no
// existing path. A jammed mover with an old route waits one second.
#[test]
fn blocked_ground_repaths_scope_the_ignore_and_only_defer_an_existing_route() {
    let mut world = GameLogic::new();
    world.timing.frame = 71;
    world.pathfinding_system = PathfindingSystem::new(160., 120.);
    world.pathfinding_system.set_adjust_goal(false);
    let [allowed, closest, deferred] = [1, 2, 3].map(ObjectId);
    for (id, z) in [(allowed, 15.), (closest, 55.), (deferred, 95.)] {
        let from = Vec3::new(13., 0., z);
        let goal = Vec3::new(95., 0., z);
        let grid = &mut world.pathfinding_system.grid;
        grid.set_cell_obstacle_owned(grid.world_to_grid(goal), false, false, 9, None, None);
        let mut unit = mover(id, KindOf::Infantry, from, goal);
        unit.display.selection_radius = 1.;
        unit.motion.blocking.ignored_obstacle_id = Some(ObjectId(if id == allowed { 9 } else { 8 }));
        unit.motion.blocking.is_blocked_and_stuck = id != allowed;
        if id == deferred {
            unit.movement.set_path_coords(vec![from, goal]);
            unit.movement.target_position = Some(goal);
            unit.set_locomotor_goal_position_on_path();
            unit.motion.blocking.num_frames_blocked = 8;
            unit.motion.blocking.retry_path = true;
        }
        world.objects.insert(id, unit);
    }
    world.refresh_movement_routes(&[allowed, closest, deferred]);
    assert_eq!(world.pathfinding_system.ignore_obstacle(), None);
    let admitted = &world.objects[&allowed];
    assert_eq!(
        admitted.movement.path.last(),
        admitted.motion.navigation.requested_destination.as_ref()
    );
    assert!(!admitted.motion.blocking.retry_path);
    let prefix = &world.objects[&closest];
    assert!(prefix.motion.blocking.retry_path && prefix.status.moving && !prefix.motion.navigation.waiting_for_path);
    assert_ne!(
        prefix.movement.path.last(),
        prefix.motion.navigation.requested_destination.as_ref()
    );
    assert!(prefix.movement.current_path_position().is_some());
    let waiting = &world.objects[&deferred];
    assert_eq!(waiting.motion.blocking.ignored_obstacle_id, Some(ObjectId(8)));
    assert_eq!(waiting.motion.navigation.requested_destination, Some(Vec3::new(95., 0., 95.)));
    assert!(waiting.movement.path.is_empty() && waiting.movement.target_position.is_none());
    assert_eq!(waiting.motion.locomotor.locomotor_goal_type, LocoGoalType::None);
    assert_eq!(waiting.motion.navigation.final_position.target(), Vec3::new(15., 0., 95.));
    assert_eq!(
        (waiting.motion.navigation.path_timestamp, waiting.motion.navigation.queue_for_path_frame),
        (71, 101)
    );
    assert!(waiting.motion.navigation.waiting_for_path && !waiting.status.moving && !waiting.motion.blocking.retry_path);
}
