use super::*;
use super::open_set::{SearchVisit, SearchVisits};
use super::passability::ObstacleIgnore;

#[test]
fn obstacle_removal_uses_the_resolved_layer_and_owner() {
    let mut finder = AStarPathfinder::new(8, 8);
    let coord = GridCoord::new(2, 2);
    finder.set_cell_obstacle_id(coord, 11, false, false);
    finder.set_cell_type_on_layer(coord, PathfindLayerEnum::Top, PathfindCellType::Clear);
    finder.set_cell_obstacle_id_on_layer(coord, PathfindLayerEnum::Top, 22, false, false);

    assert!(!finder.clear_cell_obstacle_id_on_layer(coord, PathfindLayerEnum::Top, 11));
    assert!(finder.clear_cell_obstacle_id_on_layer(coord, PathfindLayerEnum::Top, 22));
    assert_eq!(finder.get_cell_obstacle_id(coord), Some(11));
    assert!(finder.clear_cell_obstacle_id(coord, 11));

    let fallback = GridCoord::new(3, 3);
    finder.set_cell_obstacle_id(fallback, 33, false, false);
    assert!(finder.clear_cell_obstacle_id_on_layer(fallback, PathfindLayerEnum::Top, 33));
    assert_eq!(finder.get_cell_obstacle_id(fallback), None);
}

#[test]
fn ordinary_search_does_not_detour_around_water_for_an_invented_cost() {
    use super::cell::SURFACE_WATER;
    let mut finder = AStarPathfinder::new(15, 5);
    for x in 2..=12 {
        finder.set_cell_type(GridCoord::new(x, 2), PathfindCellType::Water);
    }
    let start = GridCoord::new(1, 2);
    let goal = GridCoord::new(13, 2);
    let (path, _) = finder
        .find_path_ex6(
            start,
            goal,
            SURFACE_GROUND | SURFACE_WATER,
            false,
            2000,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
        )
        .expect("water-capable unit should reach the goal");
    let expected: Vec<_> = (1..=13).map(|x| GridCoord::new(x, 2)).collect();
    assert_eq!(
        path, expected,
        "the shorter straight route should not get a water surcharge"
    );
}

#[test]
fn cpp_cell_cost_does_not_weight_water_or_rubble() {
    use super::cell::{SURFACE_RUBBLE, SURFACE_WATER};
    use std::collections::HashMap;
    let mut finder = AStarPathfinder::new(5, 5);
    let from = GridCoord::new(1, 1);
    let orthogonal = GridCoord::new(2, 1);
    let diagonal = GridCoord::new(2, 2);
    let layer = PathfindLayerEnum::Ground;
    let surfaces = SURFACE_GROUND | SURFACE_WATER | SURFACE_RUBBLE;
    let mut parents = HashMap::new();
    for terrain in [
        PathfindCellType::Clear,
        PathfindCellType::Water,
        PathfindCellType::Rubble,
    ] {
        finder.set_cell_type(orthogonal, terrain);
        finder.set_cell_type(diagonal, terrain);
        for crusher in [false, true] {
            assert_eq!(
                finder.movement_cost_with_ignore(
                    from, orthogonal, layer, surfaces, crusher, None, &parents
                ),
                COST_ORTHOGONAL
            );
            assert_eq!(
                finder.movement_cost_with_ignore(
                    from, diagonal, layer, surfaces, crusher, None, &parents
                ),
                COST_DIAGONAL
            );
        }
    }
    finder.set_cell_type(orthogonal, PathfindCellType::Clear);
    finder.set_pinched(orthogonal, true);
    assert_eq!(
        finder.movement_cost_with_ignore(from, orthogonal, layer, surfaces, false, None, &parents),
        COST_ORTHOGONAL + COST_DIAGONAL
    );
    finder.set_pinched(orthogonal, false);
    parents.insert((from, layer), (GridCoord::new(0, 1), layer));
    assert_eq!(
        finder.movement_cost_with_ignore(
            from,
            GridCoord::new(1, 2),
            layer,
            surfaces,
            false,
            None,
            &parents
        ),
        COST_ORTHOGONAL + 8
    );
}

#[test]
fn resolved_layer_follows_cpp_ground_fallback() {
    let mut finder = AStarPathfinder::new(4, 4);
    let cell = GridCoord::new(2, 2);
    let bridge = PathfindLayerEnum::Top;
    finder.set_pinched(cell, true);
    assert_eq!(
        finder.resolved_layer_at(cell, bridge),
        Some(PathfindLayerEnum::Ground)
    );
    finder.set_cell_type_on_layer(cell, bridge, PathfindCellType::Clear);
    assert_eq!(finder.resolved_layer_at(cell, bridge), Some(bridge));
    assert_eq!(finder.is_pinched_on_layer(cell, bridge), Some(false));
    finder.set_cell_type_on_layer(cell, bridge, PathfindCellType::Impassable);
    assert_eq!(
        finder.resolved_layer_at(cell, bridge),
        Some(PathfindLayerEnum::Ground)
    );
    assert_eq!(
        finder.is_pinched_on_layer(cell, PathfindLayerEnum::Ground),
        Some(true)
    );
    assert_eq!(finder.resolved_layer_at(GridCoord::new(5, 2), bridge), None);
}

#[test]
fn test_grid_coord_conversion() {
    let world_pos = Coord3D::new(15.0, 25.0, 0.0);
    let grid = GridCoord::from_world(&world_pos);
    assert_eq!(grid.x, 1);
    assert_eq!(grid.y, 2);

    let world_back = grid.to_world(0.0);
    assert!((world_back.x - 15.0).abs() < 1.0);
    assert!((world_back.y - 25.0).abs() < 1.0);
    assert_eq!(world_back.z, 0.0);
}

#[test]
fn test_manhattan_distance() {
    let a = GridCoord::new(0, 0);
    let b = GridCoord::new(3, 4);
    assert_eq!(a.manhattan_distance(&b), 70); // (3+4) * 10
}

#[test]
fn test_diagonal_distance() {
    let a = GridCoord::new(0, 0);
    let b = GridCoord::new(3, 4);
    // Should be more accurate than Manhattan
    let dist = a.diagonal_distance(&b);
    assert!(dist > 0 && dist <= a.manhattan_distance(&b));
}

#[test]
fn test_simple_pathfinding() {
    let pathfinder = AStarPathfinder::new(10, 10);

    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(5, 5);

    let path = pathfinder
        .find_path(start, goal, 0xFFFFFFFF, false, 1000, false, None)
        .map(|(p, _)| p);
    assert!(path.is_some());

    let path = path.unwrap();
    assert_eq!(path[0], start);
    assert_eq!(path[path.len() - 1], goal);
}

#[test]
fn cliff_cost_uses_explicit_ground_heights() {
    let mut pathfinder = AStarPathfinder::new(5, 3);
    for x in 1..4 {
        pathfinder.set_cell_type(GridCoord::new(x, 1), PathfindCellType::Cliff);
    }
    let start = GridCoord::new(0, 1);
    let goal = GridCoord::new(4, 1);
    let flat_height = |_cell: GridCoord| 0.0;
    let steep_height = |cell: GridCoord| cell.x as f32 * PATHFIND_CELL_SIZE_F;

    let flat = pathfinder
        .find_path_ex_with_ground_height(
            start,
            goal,
            SURFACE_GROUND | SURFACE_CLIFF,
            false,
            1000,
            false,
            None,
            None,
            Some(&flat_height),
        )
        .expect("flat cliff route");
    let steep = pathfinder
        .find_path_ex_with_ground_height(
            start,
            goal,
            SURFACE_GROUND | SURFACE_CLIFF,
            false,
            1000,
            false,
            None,
            None,
            Some(&steep_height),
        )
        .expect("steep cliff route");

    assert!(flat.0.iter().any(|cell| cell.y != 1));
    assert!(steep.0.iter().all(|cell| cell.y == 1));
}

#[test]
fn test_pathfinding_with_obstacles() {
    let mut pathfinder = AStarPathfinder::new(10, 10);

    // Create a wall
    for y in 1..9 {
        pathfinder.set_cell_type(GridCoord::new(5, y), PathfindCellType::Obstacle);
    }

    let start = GridCoord::new(0, 5);
    let goal = GridCoord::new(9, 5);

    // Should find path around the wall
    let path = pathfinder
        .find_path(start, goal, 0x01, false, 1000, false, None)
        .map(|(p, _)| p);
    assert!(path.is_some());

    let path = path.unwrap();
    assert_eq!(path.first().copied(), Some(start));
    assert_eq!(path.last().copied(), Some(goal));
    // C++ one-open-orthogonal squeeze lets the path cut the wall end at (5,9)/(5,0).
    // Chebyshev around that gap can match the 10-cell straight-line hop count.
    assert!(
        path.iter().any(|c| c.x == 5 && (c.y == 0 || c.y == 9)),
        "ground path must detour through the wall gap, got {:?}",
        path
    );
    assert!(
        path.iter()
            .all(|c| { pathfinder.get_cell_type(*c) != Some(PathfindCellType::Obstacle) }),
        "ground path must not step on the obstacle column: {:?}",
        path
    );
}

#[test]
fn test_no_path_exists() {
    let mut pathfinder = AStarPathfinder::new(10, 10);

    // Create a complete barrier
    for y in 0..10 {
        pathfinder.set_cell_type(GridCoord::new(5, y), PathfindCellType::Impassable);
    }

    let start = GridCoord::new(0, 5);
    let goal = GridCoord::new(9, 5);

    let path = pathfinder
        .find_path(start, goal, 0x01, false, 1000, false, None)
        .map(|(p, _)| p);
    assert!(path.is_none());
}

#[test]
fn test_crusher_pathfinding() {
    // C++ validMovementPosition: crushers only enter isObstacleFence cells.
    let mut pathfinder = AStarPathfinder::new(10, 10);
    let obstacle = GridCoord::new(5, 5);
    pathfinder.set_cell_obstacle_id(obstacle, 7, false, false);

    let start = GridCoord::new(0, 5);
    let goal = GridCoord::new(9, 5);

    // Solid building: both crushers and non-crushers path around.
    let path_normal = pathfinder
        .find_path(start, goal, SURFACE_GROUND, false, 1000, false, None)
        .map(|(p, _)| p);
    assert!(path_normal.is_some());
    let path_crusher = pathfinder
        .find_path(start, goal, SURFACE_GROUND, true, 1000, false, None)
        .map(|(p, _)| p);
    assert!(path_crusher.is_some());
    assert_eq!(path_crusher.unwrap().len(), path_normal.unwrap().len());
    assert!(!pathfinder.is_passable(obstacle, SURFACE_GROUND, true));
}

#[test]
fn crusher_find_path_only_crosses_fence_obstacles_like_cpp() {
    // Tiny grid, full-height wall so the only route is through x=4.
    // C++ AIPathfind.cpp:4840-4842 + 6316-6318.
    let mut pf = AStarPathfinder::new(9, 5);
    for y in 0..5 {
        pf.set_cell_obstacle_id(GridCoord::new(4, y), 1, false, false);
    }
    let start = GridCoord::new(0, 2);
    let goal = GridCoord::new(8, 2);

    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, true, 2000, false, None)
            .is_none(),
        "crusher must not path through solid CELL_OBSTACLE buildings"
    );
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
            .is_none()
    );
    assert!(!pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, true));

    for y in 0..5 {
        pf.set_cell_obstacle_id(GridCoord::new(4, y), 2, true, false);
    }
    assert!(
        pf.is_obstacle_fence(GridCoord::new(4, 2)),
        "wall must be stamped as fence"
    );
    assert!(
        !pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, false),
        "non-crusher still blocked by fence"
    );
    assert!(
        pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, true),
        "crusher may enter fence cells"
    );
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
            .is_none(),
        "non-crusher must not path through a fence wall"
    );
    let (path, iters) = pf
        .find_path(start, goal, SURFACE_GROUND, true, 2000, false, None)
        .expect("crusher must path through a fence wall");
    assert!(iters >= 1);
    assert_eq!(path.first().copied(), Some(start));
    assert_eq!(path.last().copied(), Some(goal));
    assert!(
        path.iter().any(|c| c.x == 4),
        "crusher path must cross fence column: {:?}",
        path
    );
}

#[test]
fn diagonal_squeeze_one_orthogonal_open_allows_path() {
    // C++ examineNeighboringCells AIPathfind.cpp:6181-6185:
    // skip diagonal only if BOTH adjacent neighborFlags are false.
    // 2x2 crack: S X / . G — one ortho open, A* prefers S→G (cost 14).
    let mut pf = AStarPathfinder::new(2, 2);
    pf.set_cell_type(GridCoord::new(1, 0), PathfindCellType::Impassable);
    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(1, 1);
    let (path, iters) = pf
        .find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            200,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
        )
        .expect("diagonal crack must be usable when one orthogonal is open");
    assert!(iters >= 1);
    assert_eq!(
        path,
        vec![start, goal],
        "expected direct diagonal: {:?}",
        path
    );
}

#[test]
fn diagonal_squeeze_both_orthogonals_blocked_no_path() {
    // Disable C++ line-to-goal seeding to isolate examineNeighboringCells:
    // both orthogonals blocked → neighborFlags both false → no diagonal.
    let mut pf = AStarPathfinder::new(2, 2);
    pf.set_cell_type(GridCoord::new(1, 0), PathfindCellType::Impassable);
    pf.set_cell_type(GridCoord::new(0, 1), PathfindCellType::Impassable);
    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(1, 1);
    assert!(
        pf.find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            200,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
        )
        .is_none(),
        "must not squeeze a diagonal when both orthogonals are blocked"
    );
}

#[test]
fn line_seed_stops_at_blocked_diagonal_intermediate_cell() {
    // Original iterateCellsAlongLine visits (0,1) before (1,1); the seed
    // callback aborts on that impassable intermediate cell.
    let mut pf = AStarPathfinder::new(2, 2);
    pf.set_cell_type(GridCoord::new(1, 0), PathfindCellType::Impassable);
    pf.set_cell_type(GridCoord::new(0, 1), PathfindCellType::Impassable);
    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(1, 1);
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 200, false, None)
            .is_none(),
        "line seed and ordinary neighbors must not cross the blocked corner"
    );
}

#[test]
fn air_paths_over_solid_obstacle_ground_does_not() {
    // C++ validLocomotorSurfacesForCellType(CELL_OBSTACLE) = AIR.
    // Full-height solid building wall: ground cannot go around.
    let mut pf = AStarPathfinder::new(9, 5);
    for y in 0..5 {
        pf.set_cell_obstacle_id(GridCoord::new(4, y), 1, false, false);
    }
    let start = GridCoord::new(0, 2);
    let goal = GridCoord::new(8, 2);

    assert!(
        !pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, false),
        "ground blocked by solid building"
    );
    assert!(
        !pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, true),
        "ground crusher still blocked by non-fence building"
    );
    assert!(
        pf.is_passable(GridCoord::new(4, 2), SURFACE_AIR, false),
        "AIR locomotor must enter CELL_OBSTACLE"
    );
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
            .is_none(),
        "ground unit must not path through a solid building wall"
    );
    let (path, iters) = pf
        .find_path(start, goal, SURFACE_AIR, false, 2000, false, None)
        .expect("AIR locomotor must path over solid building obstacle");
    assert!(iters >= 1);
    assert_eq!(path.first().copied(), Some(start));
    assert_eq!(path.last().copied(), Some(goal));
    assert!(
        path.iter().any(|c| c.x == 4),
        "AIR path must cross obstacle column: {:?}",
        path
    );
}

#[test]
fn air_paths_over_impassable_cells_ground_does_not() {
    // C++ validLocomotorSurfacesForCellType(CELL_IMPASSABLE) = AIR.
    let mut pf = AStarPathfinder::new(9, 5);
    for y in 0..5 {
        pf.set_cell_type(GridCoord::new(4, y), PathfindCellType::Impassable);
    }
    let start = GridCoord::new(0, 2);
    let goal = GridCoord::new(8, 2);
    assert!(!pf.is_passable(GridCoord::new(4, 2), SURFACE_GROUND, false));
    assert!(pf.is_passable(GridCoord::new(4, 2), SURFACE_AIR, false));
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
            .is_none()
    );
    let (path, _) = pf
        .find_path(start, goal, SURFACE_AIR, false, 2000, false, None)
        .expect("AIR locomotor must path over CELL_IMPASSABLE");
    assert!(path.iter().any(|c| c.x == 4), "AIR path: {:?}", path);
}

#[test]
fn test_ignore_obstacle_allows_pass_through() {
    let mut pathfinder = AStarPathfinder::new(10, 10);
    let obstacle = GridCoord::new(5, 5);
    pathfinder.set_cell_type(obstacle, PathfindCellType::Obstacle);

    let mut ignore = HashSet::new();
    ignore.insert(obstacle);

    assert!(!pathfinder.is_passable_with_ignore(obstacle, 0x01, false, None));
    assert!(pathfinder.is_passable_with_ignore(obstacle, 0x01, false, Some(&ignore)));
}

#[test]
fn zone_impassable_adds_cost_penalty() {
    let mut pf = AStarPathfinder::new(30, 30);
    let a = GridCoord::new(2, 2);
    let (path1, cells1) = pf
        .find_path(
            a,
            GridCoord::new(25, 2),
            SURFACE_GROUND,
            false,
            8000,
            false,
            None,
        )
        .expect("path");
    assert!(path1.len() > 1);
    assert!(cells1 >= 1);
    pf.set_zone_passable(GridCoord::new(25, 2), false);
    assert!(!pf.is_zone_passable(GridCoord::new(25, 2)));
    assert!(pf.is_zone_passable(a));
    let (path2, cells2) = pf
        .find_path(
            a,
            GridCoord::new(25, 2),
            SURFACE_GROUND,
            false,
            8000,
            false,
            None,
        )
        .expect("path with zone penalty");
    assert!(path2.len() > 1);
    assert!(cells2 >= 1);
    assert!(!pf.clip_is_zone_passable(-1, 0));
    assert!(!pf.clip_is_zone_passable(0, 1000));
}

#[test]
fn hierarchical_zone_prune_marks_corridor() {
    let mut pf = AStarPathfinder::new(80, 80);
    let start = GridCoord::new(2, 2);
    let goal = GridCoord::new(75, 2);
    assert!(pf.apply_hierarchical_zone_prune(start, goal, SURFACE_GROUND, false, &[]));
    assert!(pf.is_zone_passable(start));
    assert!(pf.is_zone_passable(goal));
    assert!(pf.is_zone_passable(GridCoord::new(40, 2)));
    assert!(
        !pf.is_zone_passable(GridCoord::new(40, 70)),
        "off-corridor block must stay pruned"
    );
    let (path, _n) = pf
        .find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
        .expect("corridor A* must still reach the far cell");
    assert!(path.len() > 2);
    assert_eq!(*path.last().unwrap(), goal);
}

#[test]
fn hierarchical_zone_prune_jumps_bridge_over_water() {
    let mut pf = AStarPathfinder::new(40, 20);
    for y in 0..20 {
        pf.set_cell_type(GridCoord::new(20, y), PathfindCellType::Water);
    }
    let start = GridCoord::new(2, 10);
    let goal = GridCoord::new(35, 10);
    let near = GridCoord::new(19, 10);
    let far = GridCoord::new(21, 10);
    // C++ bridges stamp connect layers on both banks; the hierarchical zone
    // combiner links the bank zones through the layer zone, which is what
    // lets the zone1/zone2 gate pass (AIPathfind.cpp:2647-2653, 7526-7535).
    pf.set_cell_connect_layer(near, PathfindLayerEnum::Bridge1);
    pf.set_cell_connect_layer(far, PathfindLayerEnum::Bridge1);
    assert!(
        pf.apply_hierarchical_zone_prune(start, goal, SURFACE_GROUND, false, &[(near, far)]),
        "bridge jump must join river banks"
    );
    assert!(pf.is_zone_passable(start));
    assert!(pf.is_zone_passable(goal));
    // Without any bridge connect data the water wall splits the zones and the
    // hierarchical search must fail, falling back to all-passable.
    let mut unbridged = AStarPathfinder::new(40, 20);
    for y in 0..20 {
        unbridged.set_cell_type(GridCoord::new(20, y), PathfindCellType::Water);
    }
    assert!(
        !unbridged.apply_hierarchical_zone_prune(start, goal, SURFACE_GROUND, false, &[]),
        "no jump → hierarchical fail → all passable"
    );
    assert!(unbridged.is_zone_passable(GridCoord::new(2, 2)));
    assert!(unbridged.is_zone_passable(GridCoord::new(35, 18)));
}

#[test]
fn hierarchical_bridge_index_tracks_reclassification_layer_changes_and_reset() {
    let mut pf = AStarPathfinder::new(41, 23);
    let start = GridCoord::new(2, 10);
    let goal = GridCoord::new(35, 10);
    let near = GridCoord::new(19, 10);
    let far = GridCoord::new(21, 10);
    let wall_off_east = |pf: &mut AStarPathfinder| {
        for y in 0..23 {
            pf.set_cell_type(GridCoord::new(20, y), PathfindCellType::Water);
        }
    };
    let reaches_goal = |pf: &mut AStarPathfinder| {
        pf.apply_hierarchical_zone_prune(start, goal, SURFACE_GROUND, false, &[])
    };

    wall_off_east(&mut pf);
    pf.set_cell_connect_layer(near, PathfindLayerEnum::Top);
    pf.set_cell_connect_layer(far, PathfindLayerEnum::Top);
    assert!(reaches_goal(&mut pf));
    assert!(!pf.is_zone_passable(GridCoord::new(40, 22)));

    pf.set_cell_connect_layer(far, PathfindLayerEnum::Bridge1);
    assert!(!reaches_goal(&mut pf));
    pf.set_cell_connect_layer(near, PathfindLayerEnum::Bridge1);
    assert!(reaches_goal(&mut pf));

    pf.reclassify_cell_on_layer(near, PathfindLayerEnum::Ground, PathfindCellType::Clear);
    assert!(!reaches_goal(&mut pf));
    pf.set_cell_connect_layer(near, PathfindLayerEnum::Bridge1);
    assert!(reaches_goal(&mut pf));

    pf.reset();
    wall_off_east(&mut pf);
    pf.set_cell_connect_layer(near, PathfindLayerEnum::Bridge1);
    assert!(!reaches_goal(&mut pf));
}

#[test]
fn examine_cells_line_seed_half_ortho_cost() {
    let mut pf = AStarPathfinder::new(20, 20);
    for x in 0..20 {
        for y in 0..20 {
            pf.set_cell_type(GridCoord::new(x, y), PathfindCellType::Clear);
        }
    }
    let start = GridCoord::new(2, 2);
    let goal = GridCoord::new(10, 2);
    let path = pf
        .find_path_ex4(
            start, goal, 0xFFFF, false, 5000, false, None, None, false, None, None, None, true,
        )
        .expect("path");
    assert!(path.0.len() >= 2);
    assert_eq!(*path.0.first().unwrap(), start);
    assert_eq!(*path.0.last().unwrap(), goal);
    assert!(
        path.0.iter().all(|c| c.y == 2),
        "line seed should prefer straight y=2: {:?}",
        path.0
    );
}

#[test]
fn tunneling_invalid_step_allows_obstacle_with_surcharge() {
    // C++: start inside obstacle (tunneling), exit to clear goal beyond wall.
    // Tunneling clears on first valid non-pinched cell — so start must be obstacle.
    let mut pf = AStarPathfinder::new(12, 12);
    for x in 0..12 {
        for y in 0..12 {
            pf.set_cell_type(GridCoord::new(x, y), PathfindCellType::Clear);
        }
    }
    // Solid obstacle blob containing start at (3,5); goal outside at (8,5).
    for x in 2..=5 {
        for y in 3..=7 {
            pf.set_cell_type(GridCoord::new(x, y), PathfindCellType::Obstacle);
        }
    }
    let start = GridCoord::new(3, 5);
    let goal = GridCoord::new(8, 5);
    // force_passable allows start/goal validation for obstacle start.
    // Ground-only: 0xFFFF includes AIR, which can overfly CELL_OBSTACLE.
    let force = |c: GridCoord| c == start;
    assert!(
        pf.find_path_ex5(
            start,
            goal,
            SURFACE_GROUND,
            false,
            5000,
            false,
            None,
            None,
            false,
            None,
            Some(&force as &dyn Fn(GridCoord) -> bool),
            None,
            false,
            false,
            None,
        )
        .is_none()
    );
    let path = pf
        .find_path_ex5(
            start,
            goal,
            SURFACE_GROUND,
            false,
            5000,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            true,
            None,
        )
        .expect("CPP tunneling leaves an actual obstacle start without force-passable override");
    assert_eq!(*path.0.first().unwrap(), start);
    assert_eq!(*path.0.last().unwrap(), goal);
}

fn tunnel_route(
    pf: &AStarPathfinder,
    start: GridCoord,
    goal: GridCoord,
    cell_allowed: &dyn Fn(GridCoord) -> bool,
) -> Option<(Vec<GridCoord>, usize)> {
    pf.find_path_with_start_layer(
        start, goal, PathfindLayerEnum::Ground, PathfindLayerEnum::Ground,
        SURFACE_GROUND, false, 50, false, None, None, false, None, None, None,
        false, true, Some(cell_allowed), None,
    )
}

#[test]
fn tunneling_expands_through_consecutive_occupancy_rejections() {
    // AIPathfind.cpp:6241-6249: enemyFixed/invalid footprints do not clear
    // m_isTunneling, but tunneling still expands through them. If the first
    // rejected footprint wrongly cleared tunneling, the second one is dropped.
    let mut pf = AStarPathfinder::new(10, 8);
    let start = GridCoord::new(3, 3);
    let occupied1 = GridCoord::new(4, 3);
    let occupied2 = GridCoord::new(5, 3);
    let exit = GridCoord::new(6, 3);
    pf.set_cell_type(start, PathfindCellType::Obstacle);
    let extra = |cell: GridCoord, _layer: PathfindLayerEnum| {
        if cell == occupied1 || cell == occupied2 {
            OCCUPANCY_REJECT_COST
        } else {
            0
        }
    };
    let allowed = |cell| [start, occupied1, occupied2, exit].contains(&cell);

    let (path, _) = pf
        .find_path_ex5(
            start,
            exit,
            SURFACE_GROUND,
            false,
            100,
            false,
            None,
            Some(&extra as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
            false,
            None,
            None,
            None,
            false,
            true,
            Some(&allowed as &dyn Fn(GridCoord) -> bool),
        )
        .expect("tunneling must cross consecutive invalid footprints");
    assert_eq!(path, [start, occupied1, occupied2, exit]);
}

#[test]
fn tunnel_surcharge_keeps_the_invalid_branch_behind_the_exit() {
    // AIPathfind.cpp:6259 charges an invalid tunnel step 10 extra orthogonal steps.
    let mut pf = AStarPathfinder::new(12, 12);
    let start = GridCoord::new(3, 3);
    let invalid_branch = GridCoord::new(3, 2);
    let pinched = GridCoord::new(4, 3);
    let exit = GridCoord::new(5, 3);
    pf.set_cell_type(start, PathfindCellType::Obstacle);
    pf.set_cell_type(invalid_branch, PathfindCellType::Impassable);
    pf.set_cell_type(pinched, PathfindCellType::Clear);
    pf.set_cell_type(exit, PathfindCellType::Clear);
    pf.set_pinched(pinched, true);

    let allowed = |cell| [start, invalid_branch, pinched, exit].contains(&cell);
    let (path, examined) = tunnel_route(&pf, start, exit, &allowed).expect("tunnel exit");
    assert_eq!(path, [start, pinched, exit]);
    assert_eq!(examined, 3, "the invalid branch must not take an expansion");
}

#[test]
fn tunnel_survives_a_pinched_cell_and_stops_at_the_open_exit() {
    // AIPathfind.cpp:6247 clears tunneling at the first valid non-pinched cell.
    let mut pf = AStarPathfinder::new(12, 12);
    let start = GridCoord::new(3, 3);
    let pinched = GridCoord::new(4, 3);
    let gap = GridCoord::new(5, 3);
    let exit = GridCoord::new(6, 3);
    let after_exit = GridCoord::new(8, 3);
    pf.set_cell_type(start, PathfindCellType::Obstacle);
    pf.set_cell_type(pinched, PathfindCellType::Clear);
    pf.set_pinched(pinched, true);
    pf.set_cell_type(gap, PathfindCellType::Water);
    pf.set_cell_type(exit, PathfindCellType::Clear);
    pf.set_cell_type(GridCoord::new(7, 3), PathfindCellType::Water);
    pf.set_cell_type(after_exit, PathfindCellType::Clear);

    let allowed = |cell: GridCoord| cell.y == 3 && (3..=8).contains(&cell.x);
    let (path, _) = tunnel_route(&pf, start, exit, &allowed).expect("tunnel through the pinched cell");
    assert_eq!(path, [start, pinched, gap, exit]);
    assert!(tunnel_route(&pf, start, after_exit, &allowed).is_none());
}

#[test]
fn examine_neighbors_on_list_never_reopens_or_recosts() {
    // C++ examineNeighboringCells AIPathfind.cpp:6167-6180:
    // if (getOpen() || getClosed()) continue; — never update g, never reopen.
    // extra_cost is applied only after that skip, so each cell is recosted once.
    let pf = AStarPathfinder::new(5, 5);
    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(4, 4);
    let counts = std::cell::RefCell::new(HashMap::<GridCoord, u32>::new());
    let extra = |c: GridCoord, _layer: PathfindLayerEnum| {
        *counts.borrow_mut().entry(c).or_insert(0) += 1;
        0u32
    };
    let (path, iters) = pf
        .find_path_ex(
            start,
            goal,
            SURFACE_GROUND,
            false,
            2000,
            false,
            None,
            Some(&extra as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
        )
        .expect("open 5x5 must path");
    assert!(iters >= 1);
    assert_eq!(path.first().copied(), Some(start));
    assert_eq!(path.last().copied(), Some(goal));
    let counts = counts.into_inner();
    assert!(
        counts.len() > 1,
        "extra_cost must run on neighbor expansion"
    );
    for (c, n) in counts.iter() {
        assert_eq!(
            *n, 1,
            "cell {:?} recosted {} times; onList must skip before cost update",
            c, n
        );
    }
    // First-visit parent is kept: straight-ish first expansion from start
    // claims (1,0) via ortho; a later cheaper reopen would not replace it.
    assert!(
        path.contains(&GridCoord::new(1, 0))
            || path.contains(&GridCoord::new(0, 1))
            || path.contains(&GridCoord::new(1, 1)),
        "first-visit neighbors from start stay on the reconstructed path: {:?}",
        path
    );
}

#[test]
fn cpp_open_list_equal_total_cost_nodes_pop_in_neighbor_insertion_order() {
    // CPP AIPathfind.cpp:6125-6129 visits right before down. Its sorted list
    // inserts after existing equal total costs, so these equal-cost entries
    // must pop in enqueue order even though coordinates sort the other way.
    let right = GridCoord::new(2, 1);
    let down = GridCoord::new(1, 2);
    let mut open = OpenSet::new();
    for coord in [right, down] {
        open.push(AStarNode {
            coord,
            layer: PathfindLayerEnum::Ground,
            g_score: 10,
            f_score: 20,
            enqueue_order: 0,
        });
    }

    assert_eq!(open.pop_live(|_| true).map(|node| node.coord), Some(right));
    assert_eq!(open.pop_live(|_| true).map(|node| node.coord), Some(down));
}

#[test]
fn cpp_open_list_sequence_rebases_without_changing_fifo_order() {
    let mut open = OpenSet::new();
    let a = GridCoord::new(1, 0);
    let b = GridCoord::new(0, 1);
    let c = GridCoord::new(2, 0);
    let node = |coord| AStarNode {
        coord,
        layer: PathfindLayerEnum::Ground,
        g_score: 1,
        f_score: 10,
        enqueue_order: 0,
    };
    open.push(node(a));
    open.push(node(b));
    open.next_enqueue_order = u64::MAX;
    open.push(node(c));

    assert_eq!(open.pop_live(|_| true).map(|node| node.coord), Some(a));
    assert_eq!(open.pop_live(|_| true).map(|node| node.coord), Some(b));
    assert_eq!(open.pop_live(|_| true).map(|node| node.coord), Some(c));
}

#[test]
fn cpp_open_list_cheaper_line_seed_reinserts_after_peer_and_skips_stale_entry() {
    // CPP AIPathfind.cpp:6063-6088 decreases an open cell's cost by removing
    // and reinserting that same cell. When the new total ties an existing
    // peer, stable insertion places the peer first; the old heap generation
    // must not produce a second expansion.
    let pathfinder = AStarPathfinder::new(5, 3);
    let parent = GridCoord::new(1, 1);
    let target = GridCoord::new(2, 1);
    let goal = GridCoord::new(3, 1);
    let peer = GridCoord::new(2, 2);
    let target_key = (target, PathfindLayerEnum::Ground);
    let peer_key = (peer, PathfindLayerEnum::Ground);
    let mut open = OpenSet::new();
    let mut visits = SearchVisits::default();
    visits.insert(target_key, SearchVisit::open(20, None, true));
    visits.insert(peer_key, SearchVisit::open(10, None, false));

    // Existing target has total 30. The line callback improves it to g=5,
    // h=10, total 15, equal to the peer already waiting at total 15.
    open.push(AStarNode {
        coord: target,
        layer: PathfindLayerEnum::Ground,
        g_score: 20,
        f_score: 30,
        enqueue_order: 0,
    });
    open.push(AStarNode {
        coord: peer,
        layer: PathfindLayerEnum::Ground,
        g_score: 10,
        f_score: 15,
        enqueue_order: 0,
    });

    let only_target_on_line = |cell, _layer| cell != goal;
    pathfinder.examine_cells_toward_goal_with_policy(
        parent,
        PathfindLayerEnum::Ground,
        0,
        goal,
        SURFACE_GROUND,
        false,
        ObstacleIgnore::Cells(None),
        None,
        Some(&only_target_on_line),
        None,
        &mut open,
        &mut visits,
    );

    assert_eq!(visits[&target_key].g_score, 5);
    assert!(!visits[&target_key].blocked_by_ally);
    assert_eq!(open.len(), 3, "old and replacement heap entries coexist");
    let mut expanded = Vec::new();
    while let Some(node) = open.pop_live(|node| {
        let key = (node.coord, node.layer);
        visits.get(&key).is_some_and(|visit| visit.accepts(node))
    }) {
        let key = (node.coord, node.layer);
        visits.get_mut(&key).unwrap().closed = true;
        expanded.push(node.coord);
    }
    assert_eq!(expanded, vec![peer, target]);
}

#[test]
fn dozer_hack_obstacle_and_no_diagonal_squeeze() {
    // C++ AIPathfind.cpp:6207-6226:
    // dozerHack lets dozers step on non-enemy CELL_OBSTACLE;
    // neighborFlags is NOT set, so diagonals cannot squeeze through.
    let mut pf = AStarPathfinder::new(2, 2);
    let start = GridCoord::new(0, 0);
    let goal = GridCoord::new(1, 1);
    let dozer_cell = GridCoord::new(1, 0);
    pf.set_cell_type(dozer_cell, PathfindCellType::Obstacle);
    pf.set_cell_type(GridCoord::new(0, 1), PathfindCellType::Impassable);

    assert!(
        pf.find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            200,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
        )
        .is_none(),
        "find_path_ex6 with dozer_obstacle_ok=None matches non-dozer"
    );

    let ok = |c: GridCoord| c == dozer_cell;
    let (path, _) = pf
        .find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            200,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            Some(&ok as &dyn Fn(GridCoord) -> bool),
        )
        .expect("dozer_obstacle_ok must allow stepping on CELL_OBSTACLE");
    assert_eq!(
        path,
        vec![start, dozer_cell, goal],
        "dozer must step on the obstacle; must not diagonal-squeeze (neighborFlags false): {:?}",
        path
    );

    // Callback true on Impassable still must NOT dozerHack (C++ requires CELL_OBSTACLE).
    let always = |_c: GridCoord| true;
    let (path2, _) = pf
        .find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            200,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            Some(&always as &dyn Fn(GridCoord) -> bool),
        )
        .expect("dozer still paths via the obstacle cell");
    assert_eq!(path2, vec![start, dozer_cell, goal]);
    assert!(
        !pf.is_passable(GridCoord::new(0, 1), SURFACE_GROUND, false),
        "Impassable cell is not a dozerHack target"
    );
}

#[test]
fn check_change_layers_enqueues_same_xy_at_parent_cost() {
    // A populated Top cell is a distinct target returned from getCell.
    let mut pf = AStarPathfinder::new(4, 4);
    let start = GridCoord::new(1, 1);
    pf.set_cell_type_on_layer(start, PathfindLayerEnum::Top, PathfindCellType::Clear);
    pf.set_cell_connect_layer(start, PathfindLayerEnum::Top);

    let mut open_set = OpenSet::new();
    let mut visits = SearchVisits::default();
    let ground = (start, PathfindLayerEnum::Ground);
    visits.insert(ground, SearchVisit {
        closed: true,
        ..SearchVisit::open(40, None, false)
    });
    let enqueued = pf.check_change_layers(
        start,
        PathfindLayerEnum::Ground,
        40,
        99,
        &mut open_set,
        &mut visits,
    );
    assert!(
        enqueued,
        "checkChangeLayers must enqueue same-xy connect layer"
    );
    let key = (start, PathfindLayerEnum::Top);
    assert!(!visits[&key].closed);
    assert_eq!(visits[&key].g_score, 40);
    let node = open_set
        .pop_live(|_| true)
        .expect("layered node on open set");
    assert_eq!(node.coord, start);
    assert_eq!(node.layer, PathfindLayerEnum::Top);
    assert_eq!(node.g_score, 40);
    assert_eq!(node.f_score, 99);
    assert_eq!(visits[&key].parent, Some(ground));

    // Already on open: do not re-enqueue.
    assert!(
        !pf.check_change_layers(
            start,
            PathfindLayerEnum::Ground,
            40,
            99,
            &mut open_set,
            &mut visits,
        ),
        "already on open list must not re-enqueue"
    );

    // find_path still succeeds; extra same-xy expand is not a silent no-op.
    let goal = GridCoord::new(3, 1);
    let (path_layered, _) = pf
        .find_path(start, goal, SURFACE_GROUND, false, 500, false, None)
        .expect("path with connect_layer must succeed");
    assert_eq!(path_layered.first().copied(), Some(start));
    assert_eq!(path_layered.last().copied(), Some(goal));

    pf.set_cell_connect_layer(start, PathfindLayerEnum::Invalid);
    assert_eq!(
        pf.connect_layer_transition_coord(start),
        None,
        "invalid connect layer has no transition coord"
    );
    pf.set_cell_connect_layer(start, PathfindLayerEnum::Top);
    assert_eq!(
        pf.connect_layer_transition_coord(start),
        Some(start),
        "public GridCoord API stays same-xy"
    );
}

#[test]
fn check_change_layers_missing_top_falls_back_to_closed_ground() {
    // C++ Pathfinder::getCell(Top,x,y) falls back to m_map when the Top cell
    // is absent; checkChangeLayers therefore sees its closed Ground parent.
    let mut pf = AStarPathfinder::new(4, 4);
    let start = GridCoord::new(1, 1);
    pf.set_cell_connect_layer(start, PathfindLayerEnum::Top);

    let mut open_set = OpenSet::new();
    let mut visits = SearchVisits::default();
    let ground = (start, PathfindLayerEnum::Ground);
    visits.insert(ground, SearchVisit {
        closed: true,
        ..SearchVisit::open(40, None, false)
    });
    assert!(!pf.check_change_layers(
        start,
        PathfindLayerEnum::Ground,
        40,
        99,
        &mut open_set,
        &mut visits,
    ));
    assert!(open_set.is_empty());
    assert_eq!(visits.len(), 1);
    assert!(visits[&ground].closed);
}

#[test]
fn ground_impassable_does_not_block_top_when_top_is_clear_and_vice_versa() {
    // Independent per-layer grids: C++ m_map vs m_layers[LAYER_TOP].
    let mut pf = AStarPathfinder::new(9, 5);
    let wall_x = 4;
    // Populate the complete elevated grid so this test exercises genuine Top
    // cells rather than C++ getCell's ground fallback at unwritten slots.
    for x in 0..9 {
        for y in 0..5 {
            pf.set_cell_type_on_layer(
                GridCoord::new(x, y),
                PathfindLayerEnum::Top,
                PathfindCellType::Clear,
            );
        }
    }
    for y in 0..5 {
        let c = GridCoord::new(wall_x, y);
        pf.set_cell_type(c, PathfindCellType::Impassable);
    }
    let blocked = GridCoord::new(wall_x, 2);
    assert_eq!(
        pf.get_cell_type(blocked),
        Some(PathfindCellType::Impassable)
    );
    assert_eq!(
        pf.get_cell_type_on_layer(blocked, PathfindLayerEnum::Top),
        Some(PathfindCellType::Clear)
    );
    assert!(!pf.is_passable(blocked, SURFACE_GROUND, false));
    assert!(pf.is_passable_on_layer(blocked, PathfindLayerEnum::Top, SURFACE_GROUND, false));

    let start = GridCoord::new(0, 2);
    let goal = GridCoord::new(8, 2);
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
            .is_none(),
        "ground Impassable wall must block LAYER_GROUND search"
    );
    let (top_path, _) = pf
        .find_path_on_layer(
            start,
            goal,
            PathfindLayerEnum::Top,
            SURFACE_GROUND,
            false,
            2000,
            false,
            None,
        )
        .expect("Top Clear cells must ignore ground Impassable");
    assert!(
        top_path.iter().any(|c| c.x == wall_x),
        "Top path must cross the ground wall: {:?}",
        top_path
    );

    // Vice versa: Top Impassable/Obstacle does not block Ground Clear.
    let mut pf2 = AStarPathfinder::new(9, 5);
    for y in 0..5 {
        let c = GridCoord::new(wall_x, y);
        pf2.set_cell_type(c, PathfindCellType::Clear);
        pf2.set_cell_type_on_layer(c, PathfindLayerEnum::Top, PathfindCellType::Impassable);
    }
    assert_eq!(pf2.get_cell_type(blocked), Some(PathfindCellType::Clear));
    assert_eq!(
        pf2.get_cell_type_on_layer(blocked, PathfindLayerEnum::Top),
        Some(PathfindCellType::Impassable)
    );
    assert!(pf2.is_passable(blocked, SURFACE_GROUND, false));
    let (ground_path, _) = pf2
        .find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
        .expect("ground Clear must ignore Top Impassable");
    assert!(
        ground_path.iter().any(|c| c.x == wall_x),
        "ground path must cross the Top-only wall: {:?}",
        ground_path
    );
}

#[test]
fn top_obstacle_blocks_top_search_not_ground() {
    let mut pf = AStarPathfinder::new(9, 5);
    let mid = GridCoord::new(4, 2);
    for x in 0..9 {
        for y in 0..5 {
            pf.set_cell_type_on_layer(
                GridCoord::new(x, y),
                PathfindLayerEnum::Top,
                PathfindCellType::Clear,
            );
        }
    }
    pf.set_cell_type(mid, PathfindCellType::Clear);
    pf.set_cell_type_on_layer(mid, PathfindLayerEnum::Top, PathfindCellType::Obstacle);

    assert_eq!(pf.get_cell_type(mid), Some(PathfindCellType::Clear));
    assert_eq!(
        pf.get_cell_type_on_layer(mid, PathfindLayerEnum::Top),
        Some(PathfindCellType::Obstacle)
    );
    assert!(pf.is_passable(mid, SURFACE_GROUND, false));
    assert!(!pf.is_passable_on_layer(mid, PathfindLayerEnum::Top, SURFACE_GROUND, false));

    let start = GridCoord::new(0, 2);
    let goal = GridCoord::new(8, 2);
    let (ground_path, _) = pf
        .find_path(start, goal, SURFACE_GROUND, false, 2000, false, None)
        .expect("ground Clear at mid remains walkable");
    assert!(
        ground_path.contains(&mid),
        "ground path may step Clear mid: {:?}",
        ground_path
    );

    let (top_path, _) = pf
        .find_path_on_layer(
            start,
            goal,
            PathfindLayerEnum::Top,
            SURFACE_GROUND,
            false,
            2000,
            false,
            None,
        )
        .expect("Top search can go around a single Obstacle");
    assert!(
        !top_path.contains(&mid),
        "Top path must not step Top Obstacle: {:?}",
        top_path
    );
    assert_eq!(top_path.first().copied(), Some(start));
    assert_eq!(top_path.last().copied(), Some(goal));
}

#[test]
fn reset_clears_layer_grids() {
    let mut pf = AStarPathfinder::new(4, 4);
    let c = GridCoord::new(2, 2);
    pf.set_cell_type(c, PathfindCellType::Water);
    pf.set_cell_type_on_layer(c, PathfindLayerEnum::Top, PathfindCellType::Obstacle);
    pf.set_pinched_on_layer(c, PathfindLayerEnum::Top, true);
    assert_eq!(
        pf.get_cell_type_on_layer(c, PathfindLayerEnum::Top),
        Some(PathfindCellType::Obstacle)
    );
    pf.reset();
    assert_eq!(pf.get_cell_type(c), Some(PathfindCellType::Clear));
    assert_eq!(
        pf.get_cell_type_on_layer(c, PathfindLayerEnum::Top),
        None,
        "reset() must drop elevated layer grids"
    );
    assert_eq!(pf.is_pinched_on_layer(c, PathfindLayerEnum::Top), None);
}

#[test]
fn missing_elevated_cell_falls_back_to_ground_like_cpp_get_cell() {
    // C++ Pathfinder::getCell(layer, x, y) (AIPathfind.h:899-917):
    //   if layer > GROUND, try m_layers[layer].getCell; if NULL, return &m_map[x][y].
    // PathfindLayer::getCell also returns NULL for CELL_IMPASSABLE (cpp:3636-3638).
    //
    // Public get_cell_type_on_layer reports the *stored* elevated type (None if
    // missing) so callers can distinguish "no Top cell" from "Top == ground".
    // Search / is_passable_on_layer use get_cell_on_layer → ground fallback.
    let mut pf = AStarPathfinder::new(5, 3);
    let c = GridCoord::new(2, 1);
    pf.set_cell_type(c, PathfindCellType::Impassable);

    assert_eq!(
        pf.get_cell_type_on_layer(c, PathfindLayerEnum::Top),
        None,
        "no Top slot written → stored type is None"
    );
    assert!(
        !pf.is_passable_on_layer(c, PathfindLayerEnum::Top, SURFACE_GROUND, false),
        "C++ getCell fallback: missing Top cell uses ground Impassable"
    );

    let start = GridCoord::new(0, 1);
    let goal = GridCoord::new(4, 1);
    // A full-height ground Impassable wall blocks ordinary ground search and,
    // while the elevated slots are absent, a requested-Top search as well.
    for y in 0..3 {
        pf.set_cell_type(GridCoord::new(2, y), PathfindCellType::Impassable);
    }
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 500, false, None)
            .is_none()
    );
    assert!(
        pf.find_path_on_layer(
            start,
            goal,
            PathfindLayerEnum::Top,
            SURFACE_GROUND,
            false,
            500,
            false,
            None,
        )
        .is_none(),
        "missing Top cells fall back to ground Impassable wall"
    );

    // Writing Top Clear at the wall does not by itself let a ground-fallback
    // search enter the layer. C++ expands neighbors with
    // getCell(parentCell->getLayer(), x, y): the start resolved to Ground, so
    // its expansion is a ground expansion and these Top cells are invisible.
    for y in 0..3 {
        pf.set_cell_type_on_layer(
            GridCoord::new(2, y),
            PathfindLayerEnum::Top,
            PathfindCellType::Clear,
        );
    }
    assert_eq!(
        pf.get_cell_type_on_layer(c, PathfindLayerEnum::Top),
        Some(PathfindCellType::Clear)
    );
    assert!(
        pf.find_path_on_layer(
            start,
            goal,
            PathfindLayerEnum::Top,
            SURFACE_GROUND,
            false,
            500,
            false,
            None,
        )
        .is_none(),
        "ground-fallback node must not phantom-enter unconnected Top cells"
    );

    // A real C++ layer transition requires both the ground connect-layer stamp
    // and an existing elevated cell at that same x,y for checkChangeLayers.
    let entry = GridCoord::new(1, 1);
    pf.set_cell_connect_layer(entry, PathfindLayerEnum::Top);
    pf.set_cell_type_on_layer(entry, PathfindLayerEnum::Top, PathfindCellType::Clear);
    assert!(
        pf.find_path_on_layer(
            start,
            goal,
            PathfindLayerEnum::Top,
            SURFACE_GROUND,
            false,
            500,
            false,
            None,
        )
        .is_some(),
        "stamped connection enters Top, crosses the layer, then exits by fallback"
    );
    assert!(
        pf.find_path(start, goal, SURFACE_GROUND, false, 500, false, None)
            .is_some(),
        "an ordinary ground search may use the stamped layer connection"
    );

    // C++ PathfindLayer::getCell: CELL_IMPASSABLE on the layer is treated as
    // NULL, so getCell falls back to ground (still Impassable here).
    pf.set_cell_type_on_layer(c, PathfindLayerEnum::Top, PathfindCellType::Impassable);
    assert_eq!(
        pf.get_cell_type_on_layer(c, PathfindLayerEnum::Top),
        Some(PathfindCellType::Impassable),
        "stored type remains Impassable"
    );
    assert!(
        !pf.is_passable_on_layer(c, PathfindLayerEnum::Top, SURFACE_GROUND, false),
        "Impassable Top cell → getCell NULL → fall back to ground Impassable"
    );
}

// ============================================================================
// PERMANENT DIFFERENTIAL FIXTURE — C++ sorted-open-list semantics
// ============================================================================
//
// Reference (original Zero Hour source, in this repo):
//   GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// * AIPathfind.cpp:1487  PathfindCell::putOnSortedOpenList() — the open list is
//   a singly-linked list kept sorted by insertion. The walk at 1499-1506 breaks
//   at the FIRST cell whose m_totalCost is STRICTLY greater (1503:
//   `if (c->m_info->m_totalCost > m_info->m_totalCost) break;`) and inserts
//   just before it (1511) or appends at the end (1525). Consequence: a new
//   entry lands AFTER every existing entry of equal total cost — pure FIFO
//   among equal f. m_totalCost is the ONLY key: no g_score, no coordinates.
// * AIPathfind.cpp:6589-6593 — the search pops the list HEAD (min total cost).
// * AIPathfind.cpp:6063-6088 (examineCellsCallback, the Bresenham line seed) —
//   the ONLY place a cell can be re-costed: 6067 skips unless the new
//   costSoFar is strictly cheaper, then 6081/6085 remove the cell from the
//   closed/open lists and 6088 re-inserts it with putOnSortedOpenList — so a
//   cheaper re-discovery is placed at the BACK of its new equal-cost band
//   (it loses FIFO seniority), and the OLD list entry is gone (no double
//   expansion).
// * AIPathfind.cpp:6167-6181 (examineNeighboringCells, the 8-neighbour pass) —
//   `if (onList) continue;`: an open/closed cell is never re-costed there.
//   The 6319-6354 "cheaper re-discovery" block behind it is unreachable dead
//   code in this path.
//
// Rust under test (this crate, src/lib.rs):
// * AStarNode::cmp (lib.rs:210-219): min f_score, then min enqueue_order —
//   the OpenSet monotone enqueue counter reproduces insert-after-equal FIFO.
// * examine_cells_toward_goal (lib.rs:1636-1661): strictly-cheaper check,
//   closed-set reopen, fresh generation push (old generation filtered by
//   OpenSet::pop_live's is_live g-check).
// * Main loop (lib.rs:1330-1336): onList neighbours skipped, matching 6167-6181.
//
// The tests below pin both policies. Each failing assertion names the C++ line
// it defends; none of them may be relaxed to make a change pass.
// ============================================================================

#[test]
fn cpp_equal_cost_tie_break_fifo_selects_right_corridor_end_to_end() {
    // END-TO-END pin of AIPathfind.cpp:1503 (insert-after-equal) through the
    // public search, with the line seed disabled so only the 8-neighbour pass
    // (delta order: right, down, left, up, dr, dl, ul, ur — AIPathfind.cpp
    // 6131-6139, mirrored by GridCoord::neighbors) enqueues cells.
    //
    // Map (5x3, # = Impassable, S = start (2,0), G = goal (2,2)):
    //   y=0:  .  .  S  .  .
    //   y=1:  .  #  #  #  .
    //   y=2:  .  .  G  .  .
    // Two mirror-image routes around the wall — over the left (x=0) or the
    // right (x=4) column — cost exactly the same (g=64 to the goal once the
    // C++ turn penalties of AIPathfind.cpp:1691-1736 are counted: 45°=+4,
    // 90°=+8, 135°=+16). Which route wins is decided SOLELY by the open list
    // tie-break.
    //
    // HAND SIMULATION (C++ policy; g = parent g + 10|14 + turn; f = g + h,
    // h = costToGoal AIPathfind.cpp:1654-1679 = 10*max(dx,dy)+5*min(dx,dy);
    // list shown head→tail as [cell:f]):
    //  seed  S(2,0) g=0 f=20.                       list=[S:20]
    //  pop S  → (3,0):35, (1,0):35 (i=0 before i=2).
    //                list=[3,0:35, 1,0:35]                      <- tie #1 (35)
    //  pop (3,0) g=10 → (4,0):50 (straight), (4,1):53 (diag +45° turn).
    //  pop (1,0) g=10 → (0,0):50, (0,1):53.
    //                list=[4,0:50, 0,0:50, 4,1:53, 0,1:53]      <- tie #2 (50/53)
    //  pop (4,0), pop (0,0) — nothing new (FIFO put right column first).
    //  pop (4,1) g=28 → (4,2):62 (45°), (3,2):60 (90°).
    //  pop (0,1) g=28 → (0,2):62 (45°), (1,2):60 (90°).
    //                list=[3,2:60, 1,2:60, 4,2:62, 0,2:62]      <- tie #3 (60/62)
    //  pop (3,2) g=50 → inserts GOAL (2,2) at g=50+10+4(45°)=64, parent (3,2).
    //  pop (1,2) g=50 → goal already open → skipped (6167-6181): the goal KEEPS
    //        parent (3,2). A coordinate-sorted tie-break would have popped
    //        (1,2) (x=1) before (3,2) (x=3) and returned the MIRROR path
    //        [(2,0),(1,0),(0,1),(1,2),(2,2)] with 11 expansions instead of 12.
    //  pop (4,2), pop (0,2), pop GOAL → done, 12 expansions total.
    let mut pf = AStarPathfinder::new(5, 3);
    for x in 0..5 {
        for y in 0..3 {
            pf.set_cell_type(GridCoord::new(x, y), PathfindCellType::Clear);
        }
    }
    for x in 1..=3 {
        pf.set_cell_type(GridCoord::new(x, 1), PathfindCellType::Impassable);
    }
    let start = GridCoord::new(2, 0);
    let goal = GridCoord::new(2, 2);

    let (path, iterations) = pf
        .find_path_ex6(
            start,
            goal,
            SURFACE_GROUND,
            false,
            500,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false, // seed_line_to_goal = false: isolate the 8-neighbour pass
            false,
            None,
            None,
        )
        .expect("symmetric corridors must path");

    // Pins AIPathfind.cpp:1503: the right corridor is expanded first because
    // (3,0) was enqueued before (1,0) (delta i=0 before i=2) and FIFO keeps
    // that order through every subsequent equal-cost band.
    assert_eq!(
        path,
        vec![
            GridCoord::new(2, 0),
            GridCoord::new(3, 0),
            GridCoord::new(4, 1),
            GridCoord::new(3, 2),
            GridCoord::new(2, 2),
        ],
        "C++ insert-after-equal must route through the FIRST-enqueued (right) corridor"
    );
    // Expansion-count pin of the same policy: 12 pops including the goal
    // (see hand simulation). A g/coordinate-sorted tie-break finishes in 11.
    assert_eq!(
        iterations, 12,
        "expansion count is part of the pinned C++ pop order"
    );
}

#[test]
fn cpp_open_list_compares_total_cost_only_not_g_or_coords() {
    // Comparator purity pin of AIPathfind.cpp:1503. Equal f, DIFFERENT g and
    // coordinates, enqueued in this order:
    //   A: coord (9,9) g=50 f=10   (first)
    //   B: coord (0,0) g=1  f=10   (second)
    //   C: coord (5,5) g=3  f=9    (third)
    // C++ sorts by m_totalCost alone, so C (strictly cheapest) pops first and
    // the f=10 band pops in INSERTION order A then B. The historical divergence
    // suspicion — "breaks equal costs using g_score and coordinates" — would
    // pop B (g=1, x=0) before A. It must not.
    let mut open = OpenSet::new();
    open.push(AStarNode {
        coord: GridCoord::new(9, 9),
        layer: PathfindLayerEnum::Ground,
        g_score: 50,
        f_score: 10,
        enqueue_order: 0,
    });
    open.push(AStarNode {
        coord: GridCoord::new(0, 0),
        layer: PathfindLayerEnum::Ground,
        g_score: 1,
        f_score: 10,
        enqueue_order: 0,
    });
    open.push(AStarNode {
        coord: GridCoord::new(5, 5),
        layer: PathfindLayerEnum::Ground,
        g_score: 3,
        f_score: 9,
        enqueue_order: 0,
    });

    assert_eq!(
        open.pop_live(|_| true).map(|n| n.coord),
        Some(GridCoord::new(5, 5)),
        "total cost dominates everything (C++ 1499-1506)"
    );
    assert_eq!(
        open.pop_live(|_| true).map(|n| n.coord),
        Some(GridCoord::new(9, 9)),
        "equal f pops in insertion order — g_score is NOT a tie-break (C++ 1503)"
    );
    assert_eq!(
        open.pop_live(|_| true).map(|n| n.coord),
        Some(GridCoord::new(0, 0)),
        "equal f pops in insertion order — coordinates are NOT a tie-break (C++ 1503)"
    );
    assert!(open.pop_live(|_| true).is_none());
}

#[test]
fn cpp_cheaper_rediscovery_reinserts_after_older_peer_and_before_later_peer() {
    // Pin of the REPOSITION policy — AIPathfind.cpp:6063-6088: a strictly
    // cheaper line-seed re-discovery of an already-open cell REMOVES the old
    // entry (6085-6086) and re-inserts it (6088), which places it AFTER peers
    // already waiting at the new total cost and BEFORE peers enqueued later.
    // The old entry must never expand (it no longer exists in C++; in Rust it
    // survives in the heap as a stale generation filtered by pop_live).
    //
    // Setup: line from parent (1,1) toward goal (3,1) charges 5/cell
    // (0.5*COST_ORTHOGONAL, AIPathfind.cpp:6044). Off-line peers sit at
    // (2,2) and (2,0), all ending at f=15.
    //   t=0: target (2,1) open at g=20 f=30            (stale generation)
    //   t=1: peer_before (2,2) open at g=15 f=15
    //   t=2: line decreases target → g=5, f=15, parent (1,1)  [reinsertion]
    //   t=3: peer_after (2,0) enqueued at g=15 f=15
    // C++ pop order: peer_before, target, peer_after — then the stale target
    // entry would not exist at all; Rust must filter it (single expansion).
    let pf = AStarPathfinder::new(5, 3);
    let parent = GridCoord::new(1, 1);
    let goal = GridCoord::new(3, 1);
    let target = GridCoord::new(2, 1);
    let peer_before = GridCoord::new(2, 2);
    let peer_after = GridCoord::new(2, 0);
    let layer = PathfindLayerEnum::Ground;
    let target_key = (target, layer);
    let peer_before_key = (peer_before, layer);
    let peer_after_key = (peer_after, layer);

    let mut open = OpenSet::new();
    let mut visits = SearchVisits::default();
    visits.insert(target_key, SearchVisit::open(20, None, false));
    visits.insert(peer_before_key, SearchVisit::open(15, None, false));

    open.push(AStarNode {
        coord: target,
        layer,
        g_score: 20,
        f_score: 30,
        enqueue_order: 0,
    });
    open.push(AStarNode {
        coord: peer_before,
        layer,
        g_score: 15,
        f_score: 15,
        enqueue_order: 0,
    });

    // Line walk stops before the goal so it only re-costs the target.
    let stop_before_goal = |cell: GridCoord, _layer: PathfindLayerEnum| cell != goal;
    pf.examine_cells_toward_goal_with_policy(
        parent,
        layer,
        0,
        goal,
        SURFACE_GROUND,
        false,
        ObstacleIgnore::Cells(None),
        None,
        Some(&stop_before_goal),
        None,
        &mut open,
        &mut visits,
    );

    // Decrease took effect (C++ 6071-6075 setCostSoFar/setParentCell/setTotalCost).
    assert_eq!(visits[&target_key].g_score, 5, "g must drop to 0+5");
    assert_eq!(
        visits[&target_key].parent,
        Some((parent, layer)),
        "re-discovery must re-parent the cell (C++ 6073 setParentCell)"
    );
    // 3 heap generations coexist: stale target (t=0), peer_before (t=1),
    // re-inserted target (t=2) — the C++ list would hold only the latter two.
    assert_eq!(
        open.len(),
        3,
        "old generation stays in the heap until filtered"
    );

    // peer_after is enqueued only AFTER the reinsertion — exactly the C++ order.
    // (The search always pairs a push with open-membership bookkeeping; mirror
    // that here so pop_live's is_live filter accepts the node.)
    visits.insert(peer_after_key, SearchVisit::open(15, None, false));
    open.push(AStarNode {
        coord: peer_after,
        layer,
        g_score: 15,
        f_score: 15,
        enqueue_order: 0,
    });

    let mut expanded = Vec::new();
    while let Some(node) = open.pop_live(|node| {
        let key = (node.coord, node.layer);
        visits.get(&key).is_some_and(|visit| visit.accepts(node))
    }) {
        let key = (node.coord, node.layer);
        visits.get_mut(&key).unwrap().closed = true;
        expanded.push(node.coord);
    }

    // Pins C++ 6085-6088: remove-then-reinsert demotes the cell behind
    // older equal-cost peers but ahead of later ones; 6081 + 6085 mean the
    // stale generation expands nothing.
    assert_eq!(
        expanded,
        vec![peer_before, target, peer_after],
        "reinsertion must lose FIFO seniority (after older peer, before later peer), \
         and the stale generation must not double-expand"
    );
}

#[test]
fn line_seed_passes_the_resolved_previous_layer_to_occupancy() {
    let mut pf = AStarPathfinder::new(6, 3);
    let parent = GridCoord::new(1, 1);
    let goal = GridCoord::new(4, 1);
    for x in [1, 2] {
        pf.set_cell_type_on_layer(
            GridCoord::new(x, 1),
            PathfindLayerEnum::Top,
            PathfindCellType::Clear,
        );
    }
    let seen = std::cell::RefCell::new(Vec::new());
    let observe = |cell: GridCoord, from_layer: PathfindLayerEnum| {
        seen.borrow_mut().push((cell, from_layer));
        true
    };
    let mut open = OpenSet::new();
    let mut visits = SearchVisits::default();
    pf.examine_cells_toward_goal_with_policy(
        parent,
        PathfindLayerEnum::Top,
        0,
        goal,
        SURFACE_GROUND,
        false,
        ObstacleIgnore::Cells(None),
        None,
        Some(&observe),
        None,
        &mut open,
        &mut visits,
    );
    assert_eq!(
        *seen.borrow(),
        vec![
            (GridCoord::new(2, 1), PathfindLayerEnum::Top),
            (GridCoord::new(3, 1), PathfindLayerEnum::Top),
            (GridCoord::new(4, 1), PathfindLayerEnum::Ground),
        ]
    );
    assert!(visits.contains_key(&(GridCoord::new(3, 1), PathfindLayerEnum::Ground)));
}

#[test]
fn obstacle_owner_policy_reads_each_resolved_cell_and_layer() {
    use super::passability::ObstacleIgnore;
    let cell = GridCoord::new(2, 1);
    let mut world = AStarPathfinder::new(5, 3);
    let mut peer = AStarPathfinder::new(5, 3);
    world.set_cell_obstacle_id(cell, 41, false, false);
    world.set_cell_obstacle_id_on_layer(cell, PathfindLayerEnum::Top, 42, false, false);
    peer.set_cell_obstacle_id(cell, 42, false, false);
    let pass = |finder: &AStarPathfinder, layer, owner| {
        finder.is_passable_on_layer_with_policy(
            cell,
            layer,
            SURFACE_GROUND,
            false,
            ObstacleIgnore::Owner(owner),
        )
    };
    assert!(pass(&world, PathfindLayerEnum::Ground, Some(41)));
    assert!(!pass(&world, PathfindLayerEnum::Top, Some(41)));
    assert!(pass(&world, PathfindLayerEnum::Top, Some(42)));
    assert!(!pass(&world, PathfindLayerEnum::Ground, Some(0)));
    assert!(!pass(&peer, PathfindLayerEnum::Ground, Some(41)));
    let search = |finder: &AStarPathfinder, owner| {
        finder.find_path_ex6_with_obstacle_owner(
            GridCoord::new(1, 1),
            cell,
            SURFACE_GROUND,
            false,
            100,
            false,
            owner,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
            None,
        )
    };
    assert!(search(&world, Some(41)).is_some());
    assert!(search(&world, Some(42)).is_none());
    assert!(search(&peer, Some(41)).is_none());
    assert!(search(&world, Some(41)).is_some());
}

#[test]
fn search_reports_accepted_ally_blockers_and_cliff_cells() {
    let mut finder = AStarPathfinder::new(4, 1);
    let blocked = GridCoord::new(1, 0);
    let cliff = GridCoord::new(2, 0);
    finder.set_cell_type(cliff, PathfindCellType::Cliff);
    let observe = |coord, _layer| coord == blocked;
    let (path, _) = finder
        .find_path_with_start_layer_and_layers(
            GridCoord::new(0, 0),
            GridCoord::new(3, 0),
            PathfindLayerEnum::Ground,
            PathfindLayerEnum::Ground,
            SURFACE_GROUND | SURFACE_CLIFF,
            false,
            100,
            false,
            None,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
            Some(&observe),
        )
        .unwrap();
    assert_eq!(
        path.iter().map(|node| (node.coord, node.blocked_by_ally, node.is_cliff)).collect::<Vec<_>>(),
        vec![
            (GridCoord::new(0, 0), false, false),
            (blocked, true, false),
            (cliff, false, true),
            (GridCoord::new(3, 0), false, false),
        ]
    );
}

#[test]
fn line_seed_nodes_do_not_query_or_inherit_ally_blockers() {
    let finder = AStarPathfinder::new(4, 1);
    let observe = |_, _| -> bool { panic!("line-seeded cells are not neighbor expansions") };
    let (path, _) = finder
        .find_path_with_start_layer_and_layers(
            GridCoord::new(0, 0), GridCoord::new(3, 0),
            PathfindLayerEnum::Ground, PathfindLayerEnum::Ground,
            SURFACE_GROUND, false, 100, false, None, None, false, None, None, None,
            true, false, None, None, Some(&observe),
        )
        .unwrap();
    assert_eq!(path.len(), 4);
    assert!(path.iter().all(|node| !node.blocked_by_ally));
}

#[test]
fn layer_transition_does_not_inherit_ally_blocker() {
    let mut finder = AStarPathfinder::new(3, 1);
    let transition = GridCoord::new(1, 0);
    finder.set_cell_type_on_layer(transition, PathfindLayerEnum::Top, PathfindCellType::Clear);
    finder.set_cell_connect_layer(transition, PathfindLayerEnum::Top);
    let observe = |coord, _| coord == transition;
    let (path, _) = finder
        .find_path_with_start_layer_and_layers(
            GridCoord::new(0, 0), transition,
            PathfindLayerEnum::Ground, PathfindLayerEnum::Top,
            SURFACE_GROUND, false, 100, false, None, None, false, None, None, None,
            false, false, None, None, Some(&observe),
        )
        .unwrap();
    assert_eq!(
        path.iter().map(|node| (node.coord, node.layer, node.blocked_by_ally)).collect::<Vec<_>>(),
        vec![
            (GridCoord::new(0, 0), PathfindLayerEnum::Ground, false),
            (transition, PathfindLayerEnum::Ground, true),
            (transition, PathfindLayerEnum::Top, false),
        ]
    );
}

#[test]
fn exact_search_charges_exhaustion_but_skips_provably_blocked_destinations() {
    let finder = AStarPathfinder::new(5, 1);
    let goal = GridCoord::new(4, 0);
    let search = |blocked, partial, seed| {
        let cost = |pos, _| if pos == blocked { OCCUPANCY_REJECT_COST } else { 0 };
        finder.find_path_with_start_layer_and_layers_counted(
            GridCoord::new(0, 0), goal, PathfindLayerEnum::Ground, PathfindLayerEnum::Ground,
            SURFACE_GROUND, false, 100, partial, None, Some(&cost), false, None, None,
            None, seed, false, None, None, None,
        )
    };
    assert_eq!(search(goal, false, false).unwrap_err(), 0);
    assert_eq!(search(GridCoord::new(2, 0), false, false).unwrap_err(), 2);
    let (partial, _) = search(goal, true, false).unwrap();
    assert_eq!(partial.last().unwrap().coord, GridCoord::new(3, 0));
    // A line seed can admit a cell independently of ordinary neighbor costs.
    let (seeded, _) = search(goal, false, true).unwrap();
    assert_eq!(seeded.last().unwrap().coord, goal);
}

#[test]
fn translated_crowd_lanes_do_not_expand_neighbors_on_open_ground() {
    let finder = AStarPathfinder::new(64, 64);
    let ground = PathfindLayerEnum::Ground;
    let expanded = std::cell::Cell::new(0);
    let cost = |_, _| {
        expanded.set(expanded.get() + 1);
        0
    };
    for x in 0..32 {
        for y in 0..32 {
            let start = GridCoord::new(x, y);
            let goal = GridCoord::new(x + 17, y + 3);
            let (path, charge) = finder.find_path_with_start_layer_and_layers_counted(
                start, goal, ground, ground, SURFACE_GROUND, false, 100, false, None,
                Some(&cost), false, None, None, None, true, false, None, None, None,
            ).unwrap();
            assert_eq!(charge, 2);
            assert_eq!(path.first().unwrap().coord, start);
            assert_eq!(path.last().unwrap().coord, goal);
            assert_eq!(path.len(), 21);
        }
    }
    assert_eq!(expanded.get(), 0);
}

#[test]
fn occupied_goal_rejects_immediately_when_bridge_is_distant() {
    // With a layer existing only far from the goal, the occupied-goal
    // early-out must still fire: C++ ground pathing cannot step onto that
    // distant layer, so flooding the whole map is wasted work.
    let mut pf = AStarPathfinder::new(20, 20);
    pf.set_cell_type_on_layer(GridCoord::new(18, 18), PathfindLayerEnum::Top, PathfindCellType::Clear);
    let start = GridCoord::new(2, 2);
    let goal = GridCoord::new(8, 8);
    let extra = |cell: GridCoord, _layer: PathfindLayerEnum| {
        if cell == goal { OCCUPANCY_REJECT_COST } else { 0 }
    };
    let result = pf.find_path_with_start_layer_and_layers_policy(
        start,
        goal,
        PathfindLayerEnum::Ground,
        PathfindLayerEnum::Ground,
        SURFACE_GROUND,
        false,
        100,
        false,
        ObstacleIgnore::Cells(None),
        Some(&extra as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
        false,
        None,
        None,
        None,
        false,
        false,
        None,
        None,
        None,
    );
    assert_eq!(result, Err(0), "distant bridge must not defeat the occupied-goal early-out");
}

#[test]
fn occupied_goal_near_elevated_layer_still_searches() {
    // A bridge cell adjacent to the goal can legitimately receive the path,
    // so the early-out must not fire and the search must examine cells.
    let mut pf = AStarPathfinder::new(20, 20);
    pf.set_cell_type_on_layer(GridCoord::new(8, 9), PathfindLayerEnum::Top, PathfindCellType::Clear);
    let start = GridCoord::new(2, 2);
    let goal = GridCoord::new(8, 8);
    let extra = |cell: GridCoord, _layer: PathfindLayerEnum| {
        if cell == goal { OCCUPANCY_REJECT_COST } else { 0 }
    };
    let result = pf.find_path_with_start_layer_and_layers_policy(
        start,
        goal,
        PathfindLayerEnum::Ground,
        PathfindLayerEnum::Ground,
        SURFACE_GROUND,
        false,
        100,
        false,
        ObstacleIgnore::Cells(None),
        Some(&extra as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
        false,
        None,
        None,
        None,
        false,
        false,
        None,
        None,
        None,
    );
    assert!(
        !matches!(result, Err(0)),
        "layer adjacent to the goal must disable the zero-work rejection"
    );
}
