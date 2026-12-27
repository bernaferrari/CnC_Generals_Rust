use super::*;

/// hq-asov5: structure-aware rally zones split on water.
#[test]
fn path_zones_reject_water_dest_and_split_river() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Water);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let wet = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        !g.quick_path_exists(from, to),
        "water must split path_zones"
    );
    assert!(
        !g.quick_path_exists(from, wet),
        "ground rally must reject a water dest"
    );
    assert_ne!(g.path_zone(GridPos::new(1, 4)), 0);
    assert_ne!(
        g.path_zone(GridPos::new(1, 4)),
        g.path_zone(GridPos::new(6, 4))
    );
}

/// hq-998ki: GROUND+WATER / GROUND+CLIFF combiners join banks; dest gates stay C++.
#[test]
fn path_zones_surface_combiners_join_water_and_cliff() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Water);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let wet = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        !g.quick_path_exists(from, to),
        "GROUND-only must not share a zone across CELL_WATER"
    );
    assert!(
        g.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_WATER),
        "GROUND+WATER combiner must join opposite banks"
    );
    assert!(
        g.quick_path_exists_for(from, wet, SURFACE_GROUND | SURFACE_WATER),
        "amphibious dest on water is validMovementPosition"
    );

    let mut c = open_grid(8, 8);
    for y in 0..8 {
        c.set_cell_type(GridPos::new(4, y), PathfindCellType::Cliff);
    }
    c.rebuild_path_zones();
    let c_from = c.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let c_to = c.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cliff = c.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        !c.quick_path_exists(c_from, c_to),
        "GROUND-only must not share a zone across CELL_CLIFF"
    );
    assert!(
        c.quick_path_exists_for(c_from, c_to, SURFACE_GROUND | SURFACE_CLIFF),
        "GROUND+CLIFF combiner must join opposite banks"
    );
    assert!(
        !c.quick_path_exists_for(c_from, cliff, SURFACE_GROUND | SURFACE_CLIFF),
        "C++ rejects cliff goals even for cliff locos"
    );
}

/// hq-0r5xs: rubble is its own zone; Impassable is not uninitialized 0.
#[test]
fn path_zones_rubble_and_impassable_are_not_ground() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Rubble);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let rubble = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        g.path_zone(GridPos::new(4, 4)),
        0,
        "CELL_RUBBLE must get a real zone"
    );
    assert_ne!(
        g.path_zone(GridPos::new(1, 4)),
        g.path_zone(GridPos::new(4, 4)),
        "rubble must not merge into the Clear flood"
    );
    assert!(
        !g.quick_path_exists(from, to),
        "GROUND-only must not share a zone across CELL_RUBBLE"
    );
    assert!(
        !g.quick_path_exists(from, rubble),
        "GROUND-only must not treat rubble dest as pathable"
    );
    assert!(
        g.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_RUBBLE),
        "GROUND+RUBBLE combiner must join opposite banks"
    );
    assert!(
        g.quick_path_exists_for(from, rubble, SURFACE_GROUND | SURFACE_RUBBLE),
        "rubble dest is valid for GROUND+RUBBLE locos"
    );

    let mut imp = open_grid(8, 8);
    for y in 0..8 {
        imp.set_cell_type(GridPos::new(4, y), PathfindCellType::Impassable);
    }
    imp.rebuild_path_zones();
    let i_from = imp.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let i_to = imp.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let i_cell = imp.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        imp.path_zone(GridPos::new(4, 4)),
        0,
        "Impassable must get a real zone, not uninitialized 0"
    );
    assert!(
        !imp.quick_path_exists(i_from, i_to),
        "GROUND-only must not share a zone across Impassable"
    );
    assert!(
        !imp.quick_path_exists(i_from, i_cell),
        "Impassable dest must not false-positive via zone 0"
    );

    for ty in [
        PathfindCellType::Obstacle,
        PathfindCellType::BridgeImpassable,
    ] {
        let mut g = open_grid(8, 8);
        for y in 0..8 {
            g.set_cell_type(GridPos::new(4, y), ty);
        }
        g.rebuild_path_zones();
        let from = g.grid_to_world(
            GridPos::new(1, 4),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let to = g.grid_to_world(
            GridPos::new(6, 4),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let cell = g.grid_to_world(
            GridPos::new(4, 4),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert_ne!(
            g.path_zone(GridPos::new(4, 4)),
            0,
            "{ty:?} must get a real zone"
        );
        assert!(
            !g.quick_path_exists(from, to),
            "GROUND-only must not share a zone across {ty:?}"
        );
        assert!(
            !g.quick_path_exists(from, cell),
            "{ty:?} dest must not false-positive via zone 0"
        );
    }

    let mut sys = PathfindingSystem::new(80.0, 80.0);
    sys.grid.rebuild_path_zones();
    let s_from = sys.grid.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let s_to = sys.grid.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        sys.grid.quick_path_exists(s_from, s_to),
        "open map must path before rubble stamp"
    );
    for y in 0..8 {
        let p = sys.grid.grid_to_world(
            GridPos::new(4, y),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        sys.stamp_rubble_at_world(p, 0);
    }
    assert_eq!(
        sys.grid.cell_type(GridPos::new(4, 4)),
        PathfindCellType::Rubble
    );
    // C++ classifyObjectFootprint only marks zones dirty (frame < 2: due on
    // frame 2); processPathfindQueue then recalculates them.
    assert!(
        sys.grid.quick_path_exists(s_from, s_to),
        "rubble keeps its old zone until the scheduled recalculation"
    );
    sys.note_logic_frame(2);
    assert!(sys.calculate_zones_if_due());
    assert!(
        !sys.grid.quick_path_exists(s_from, s_to),
        "recalculated zones let rubble split GROUND"
    );
}

/// hq-ykcav: crusher combiners merge fence Obstacle with adjacent Clear.
#[test]
fn path_zones_crusher_combiner_joins_fence_banks() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_obstacle(GridPos::new(4, y), true, false);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let fence = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(g.is_obstacle_fence(GridPos::new(4, 4)));
    assert_ne!(
        g.path_zone(GridPos::new(1, 4)),
        g.path_zone(GridPos::new(6, 4)),
        "fence Obstacle must split raw path_zones"
    );
    assert!(
        !g.quick_path_exists(from, to),
        "non-crusher must not share a zone across a fence line"
    );
    assert!(
        g.quick_path_exists_for_crusher(from, to, SURFACE_GROUND, true),
        "crusher combiner must join opposite sides of a fence"
    );
    // Fence dest is validMovementPosition for crushers (cell-level crush is wired).
    assert!(
        g.quick_path_exists_for_crusher(from, fence, SURFACE_GROUND, true),
        "crusher dest on a fence cell stays same-zone"
    );
}
