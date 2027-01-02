use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

/// hq-ykcav: crusher combiners merge fence↔clear so crushers cross fence-divided pockets.
#[test]
fn crusher_zones_join_fence_divided_banks() {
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
    assert!(
        !g.quick_path_exists_for(from, to, SURFACE_GROUND),
        "non-crusher must see two zones across a fence line"
    );
    assert!(
        g.quick_path_exists_for_crusher(from, to, SURFACE_GROUND, true),
        "crusher combiners must join fence↔clear banks"
    );
    assert_ne!(
        g.path_zone(GridPos::new(1, 4)),
        g.path_zone(GridPos::new(6, 4)),
        "raw path_zones stay split; only crusher effective zone merges"
    );
}

/// hq-dypfr: adjustToPossibleDestination walks off an impassable seed.
#[test]
fn adjust_to_possible_destination_spirals_off_obstacle() {
    let mut g = open_grid(16, 16);
    g.set_cell_type(GridPos::new(8, 8), PathfindCellType::Obstacle);
    g.rebuild_path_zones();
    let start = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = g.grid_to_world(
        GridPos::new(8, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        super::super::adjust_fixture(&g,
            start,
            &mut dest,
            SURFACE_GROUND,
            false,
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "must find a same-zone possible cell near the blocked seed"
    );
    let snapped = g.world_to_grid(dest);
    assert_ne!(snapped, GridPos::new(8, 8), "must leave the obstacle cell");
    assert_eq!(
        g.cell_type(snapped),
        PathfindCellType::Clear,
        "snapped dest must be Clear"
    );
}

/// hq-ykcav: crusher findPath crosses a fence line the zone pre-gate used to refuse.
#[test]
fn find_path_crusher_crosses_fence_line() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    for y in 0..16 {
        sys.grid.set_cell_obstacle(GridPos::new(8, y), true, false);
    }
    sys.grid.rebuild_path_zones();
    let mut objects = HostObjectStore::new();
    let mut t = ThingTemplate::new("Overlord");
    t.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(t, ObjectId(1), Team::China);
    tank.set_position(Vec3::new(20.0, 0.0, 80.0));
    tank.motion.collision.crusher_level = 3;
    tank.display.selection_radius = 8.0;
    tank.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(tank.id, tank);
    let path = sys.find_path_ex_surfaces(
        Vec3::new(20.0, 0.0, 80.0),
        Vec3::new(140.0, 0.0, 80.0),
        PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, true),
    );
    assert!(
        path.is_some(),
        "crusher must path across a fence-divided pocket"
    );
}

/// hq-w1rig: createAWall rasters mobile vehicles that classify_object_footprint skips.
#[test]
fn create_wall_from_object_stamps_mobile_vehicle() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut tmpl = ThingTemplate::new("CivilianTrainEngine");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut train = Object::new(tmpl, ObjectId(7), Team::USA);
    train.set_position(Vec3::new(80.0, 0.0, 80.0));
    train.display.selection_radius = 15.0;
    assert!(
        sys.grid
            .classify_object_footprint(
                &train,
                false,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
            .is_none(),
        "regular classify must still skip mobile vehicles"
    );
    sys.create_wall_from_object(&train);
    let cell = sys.grid.world_to_grid(train.get_position());
    assert!(
        sys.grid.is_static_blocked(cell),
        "createAWall must stamp a locomotive footprint"
    );
    sys.remove_wall_from_object(&train);
    assert!(
        !sys.grid.is_static_blocked(cell),
        "removeWall must undo the locomotive stamp"
    );
}

/// hq-00tq6 / hq-m8gg7: leftover computeQuickPath two-node leftover-installed.
#[test]
fn leftover_compute_quick_path_nodes_are_start_and_dest() {
    let start = Vec3::new(10.0, 3.0, 20.0);
    let dest = Vec3::new(50.0, 8.0, 40.0);
    let path = PathfindingSystem::leftover_compute_quick_path_nodes(start, dest);
    assert_eq!(path.len(), 2);
    assert_eq!(path[0], Vec3::new(10.0, 8.0, 20.0));
    assert_eq!(path[1], dest);
}

#[test]
fn leftover_off_map_start_gate_matches_leftover_ai_path() {
    // AIUpdate.cpp:1663–1671 tests both points against the maximum
    // authored boundary. Exercise the same predicate as the live grid,
    // using an owned reset terrain instead of resetting the active match.
    let mut terrain = gamelogic::terrain::TerrainLogic::default();
    terrain.map_state_mut().reset();
    let extent = terrain.geometry().maximum_pathfind_extent();
    let dest = Vec3::new(-50.0, -25.0, 9.0);
    for start in [Vec3::new(-100.0, -100.0, 5.0), Vec3::new(0.0, 0.0, 5.0)] {
        assert!(generals_sim::pathfinding::off_map_quick_path(&extent, start, dest));
    }
    let sys = PathfindingSystem::new(200.0, 200.0);
    assert!(
        sys.leftover_should_force_direct_path_for_off_map_start(
            Vec3::new(-100.0, 5.0, -100.0),
            Vec3::new(-50.0, 9.0, -25.0),
            &PathfindingGround::Flat(0.0)
        ),
        "off-map start+dest leftover-installs computeQuickPath on live world bounds"
    );
    assert!(
        !sys.leftover_should_force_direct_path_for_off_map_start(
            Vec3::new(10.0, 5.0, 10.0),
            Vec3::new(-50.0, 9.0, -25.0),
            &PathfindingGround::Flat(0.0)
        ),
        "on-map start does not leftover-install off-map computeQuickPath"
    );
}

#[test]
fn leftover_line_passable_non_final_gate_skips_final_goal() {
    let sys = PathfindingSystem::new(200.0, 200.0);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let dest = Vec3::new(80.0, 0.0, 10.0);
    assert!(
        !sys.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            true,
            start,
            dest,
            SURFACE_GROUND,
            None,
        )
    );
    assert!(
        sys.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            start,
            dest,
            SURFACE_GROUND,
            None,
        )
    );
    // Live host world is often origin-centered; leftover the_ai grid is 0..N.
    let centered = PathfindingSystem::new_with_origin(Vec3::new(-256.0, 0.0, -256.0), 512.0, 512.0);
    assert!(
        centered.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            Vec3::new(-100.0, 0.0, -100.0),
            Vec3::new(-50.0, 0.0, -50.0),
            SURFACE_GROUND,
            None,
        ),
        "non-final line-passable must leftover-install onto live cells, not leftover the_ai"
    );
    let mut walled = PathfindingSystem::new(200.0, 200.0);
    for y in 0..20 {
        walled
            .grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    assert!(
        !walled.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(180.0, 0.0, 10.0),
            SURFACE_GROUND,
            None,
        ),
        "blocked leftover isLinePassable must not leftover-install computeQuickPath"
    );
}
