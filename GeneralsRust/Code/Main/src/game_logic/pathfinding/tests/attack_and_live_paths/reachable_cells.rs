use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

/// hq-gd0jd: live grid_to_world samples deck / terrain Y, not 0.
#[test]
fn grid_to_world_uses_deck_height() {
    let mut g = open_grid(16, 16);
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let deck = GridPos::new(5, 5);
    let world = g.grid_to_world(
        deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        world.y > 10.0,
        "deck cell must emit layer height, got Y={}",
        world.y
    );
    let layered = g.grid_to_world_on_layer(
        deck,
        g.layer_for_destination(
            Vec3::new(world.x, 20.0, world.z),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        ),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (layered.y - 20.0).abs() < 2.0 || layered.y > 10.0,
        "on-layer deck Y should track the span, got {}",
        layered.y
    );
}

/// hq-ajphf: findClosestPath accepts an occupied goal when canPathThroughUnits.
#[test]
fn find_closest_path_accepts_occupied_goal_when_can_path_through_units() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let goal = GridPos::new(12, 5);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = sys.grid.grid_to_world(
        goal,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    let mut objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    sphere(&mut inf_t, 1.0);
    let mut seeker = Object::new(inf_t.clone(), ObjectId(1), Team::USA);
    seeker.set_position(from);
    seeker.owner_player_id = Some(0);
    seeker.display.selection_radius = 1.0;
    seeker.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    seeker.motion.collision.can_path_through_units = false;
    objects.admit(seeker.id, seeker);

    let mut parked = Object::new(inf_t, ObjectId(2), Team::USA);
    parked.set_position(to);
    parked.owner_player_id = Some(0);
    parked.display.selection_radius = 1.0;
    stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);

    sys.grid.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    sys.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
    sys.apply_seeker_human_flag(objects.read());

    let without = sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.2,
            PathQuery::new(objects.read(), ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("closest without tunnel").coords();
    let without_cell = sys.grid.world_to_grid(*without.last().unwrap());
    assert_ne!(
        without_cell, goal,
        "without canPathThroughUnits must walk to a nearby empty cell, end={without_cell:?}"
    );

    objects
        .get_mut(&ObjectId(1))
        .unwrap()
        .motion.collision.can_path_through_units = true;
    sys.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
    assert!(
        sys.seeker_can_path_through_units,
        "bind must copy leftover canPathThroughUnits"
    );
    let with = sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.2,
            PathQuery::new(objects.read(), ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("closest with tunnel").coords();
    let with_cell = sys.grid.world_to_grid(*with.last().unwrap());
    assert_eq!(
        with_cell, goal,
        "canPathThroughUnits must accept the occupied goal, end={with_cell:?}"
    );
}

/// hq-7tj9x: closest path around a blocked factory does not walk through it.
#[test]
fn find_closest_path_does_not_cut_through_building() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..12 {
        sys.grid
            .set_cell_type(GridPos::new(8, y), PathfindCellType::Impassable);
    }
    let goal = GridPos::new(12, 5);
    sys.grid.set_cell_type(goal, PathfindCellType::Impassable);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = sys.grid.grid_to_world(
        goal,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.2,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("closest path").coords();
    let crosses = path
        .iter()
        .any(|p| sys.grid.cell_type(sys.grid.world_to_grid(*p)) == PathfindCellType::Impassable);
    assert!(
        !crosses,
        "closest crate rebuild must not stand on Impassable, path={path:?}"
    );
}

#[test]
fn find_closest_path_penalizes_flat_cliff_and_obstacle_cells_like_cpp() {
    use crate::game_logic::pathfinding::PathfindingGround;

    // 1) Flat cliff surcharge (+7*COST_DIAGONAL = +98): a cliff-capable mover
    // on flat terrain prefers a 1-row clear detour (+20..+28) over crossing a
    // flat cliff cell (+98).
    let mut cliff_sys = PathfindingSystem::new(120.0, 120.0);
    cliff_sys
        .grid
        .set_cell_type(GridPos::new(4, 4), PathfindCellType::Cliff);
    let from = cliff_sys
        .grid
        .grid_to_world(GridPos::new(2, 4), &PathfindingGround::Flat(0.0));
    let to = cliff_sys
        .grid
        .grid_to_world(GridPos::new(6, 4), &PathfindingGround::Flat(0.0));
    let cliff_path = cliff_sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND | SURFACE_CLIFF, false),
            true,
            0.0,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &PathfindingGround::Flat(0.0)),
        )
        .expect("cliff-capable closest path")
        .coords();
    assert!(
        !cliff_path
            .iter()
            .any(|p| cliff_sys.grid.world_to_grid(*p) == GridPos::new(4, 4)),
        "flat cliff +98 surcharge must make A* detour around (4,4), path={cliff_path:?}"
    );

    // 2) Obstacle surcharge (+100*COST_ORTHOGONAL = +1000): an air-capable mover
    // (for which CELL_OBSTACLE is valid) detours around a single obstacle cell
    // rather than paying +1000.
    let mut obs_sys = PathfindingSystem::new(120.0, 120.0);
    obs_sys
        .grid
        .set_cell_type(GridPos::new(4, 4), PathfindCellType::Obstacle);
    let obs_path = obs_sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_AIR, false),
            true,
            0.0,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &PathfindingGround::Flat(0.0)),
        )
        .expect("air mover closest path")
        .coords();
    assert!(
        !obs_path
            .iter()
            .any(|p| obs_sys.grid.world_to_grid(*p) == GridPos::new(4, 4)),
        "obstacle +1000 surcharge must make A* detour around (4,4), path={obs_path:?}"
    );
}

#[test]
fn find_closest_path_does_not_stop_at_4000_expansions() {
    use crate::game_logic::pathfinding::PathfindingGround;

    // Build a serpentine corridor of >4,200 cells whose distance to the goal
    // stays well within C++'s 2x screen-distance prune (`distSqr <= 4*closest`),
    // so only an artificial expansion cap (the removed MAX_EXPAND=4000) could
    // stop the search before reaching the goal.
    let mut sys = PathfindingSystem::new(2300.0, 1000.0);
    // Vertical walls at even columns x = 2, 4, ..., 88 (44 walls -> 45 strips
    // of height 96 -> ~4,360 corridor cells before breaking out toward goal).
    let mut wall_x = 2;
    let mut gap_bottom = true;
    while wall_x <= 88 {
        let gap_y = if gap_bottom { sys.grid.height - 2 } else { 1 };
        for y in 0..sys.grid.height {
            if y != gap_y {
                sys.grid
                    .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
            }
        }
        wall_x += 2;
        gap_bottom = !gap_bottom;
    }
    // Keep top/bottom borders closed inside the corridor box x <= 88.
    for x in 0..=88 {
        sys.grid
            .set_cell_type(GridPos::new(x, 0), PathfindCellType::Impassable);
        sys.grid.set_cell_type(
            GridPos::new(x, sys.grid.height - 1),
            PathfindCellType::Impassable,
        );
    }
    let start_cell = GridPos::new(1, 1);
    let goal_cell = GridPos::new(220, 50);
    let from = sys
        .grid
        .grid_to_world(start_cell, &PathfindingGround::Flat(0.0));
    let to = sys
        .grid
        .grid_to_world(goal_cell, &PathfindingGround::Flat(0.0));
    let path = sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.0,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &PathfindingGround::Flat(0.0)),
        )
        .expect("serpentine path > 4000 expansions must still reach goal")
        .coords();
    let end_cell = sys.grid.world_to_grid(*path.last().expect("end"));
    assert_eq!(
        end_cell, goal_cell,
        "findClosestPath must continue past 4000 popped cells until the open list reaches the goal"
    );
}

/// hq-hy7cu: closest search hops onto a deck cell via checkChangeLayers.
#[test]
fn find_closest_path_hops_connect_layer_onto_deck() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let deck = GridPos::new(5, 5);
    let world = sys.grid.grid_to_world(
        deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let on_deck = Vec3::new(world.x, 20.0, world.z);
    let layer = sys.grid.layer_for_destination(
        on_deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        layer,
        PathfindLayerEnum::Ground,
        "deck click must pick the span"
    );
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys
        .find_closest_path(
            from,
            on_deck,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.2,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("closest onto deck").coords();
    let end = *path.last().expect("end");
    let end_layer = sys.grid.layer_for_destination(
        Vec3::new(end.x, end.y.max(20.0), end.z),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        end_layer != PathfindLayerEnum::Ground || end.y > 5.0,
        "closest dest should be the deck cell, end={end:?} layer={end_layer:?}"
    );
}

/// hq-cg5on: snapClosestGoalPosition offsets off an occupied pad cell.
#[test]
fn snap_closest_goal_avoids_fixed_occupant() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 1.0);
    let mut parked = Object::new(tmpl, ObjectId(7), Team::USA);
    let pad = sys.grid.grid_to_world(
        GridPos::new(8, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    parked.set_position(pad);
    parked.owner_player_id = Some(0);
    parked.display.selection_radius = 1.0;
    stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);
    sys.grid.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    sys.seeker_id = Some(ObjectId(8));
    sys.seeker_player = Some(0);
    let snapped = sys.snap_closest_goal_position(
        pad,
        SURFACE_GROUND,
        false,
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let snapped_cell = sys.grid.world_to_grid(snapped);
    assert_ne!(
        snapped_cell,
        GridPos::new(8, 8),
        "snap must leave the occupied pad, got {snapped:?}"
    );
    let d = (snapped_cell.x - 8).abs() + (snapped_cell.y - 8).abs();
    assert!(d <= 2, "snap should stay in the 3×3, cell={snapped_cell:?}");
}

/// Batch C2: find_closest_path charges the C++ cell budget.
#[test]
fn find_closest_path_notes_cells_allocated() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let goal = sys.grid.grid_to_world(
        GridPos::new(15, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let _ = sys.find_closest_path(
        from,
        goal,
        Traversal::new(SURFACE_GROUND, false),
        true,
        0.2,
        PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
    );
    assert!(
        sys.cumulative_cells_allocated() > 0,
        "C++ cleanOpenAndClosedLists must charge closest-path cells"
    );
}
