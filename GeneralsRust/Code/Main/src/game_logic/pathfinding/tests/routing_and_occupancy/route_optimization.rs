use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

#[test]
fn raw_cursor_validation_and_append_resume_follow_optimized_links() {
    let route = PathRoute::from_coords(vec![Vec3::ZERO, Vec3::X, Vec3::Y]);
    let mut nodes = route.nodes().to_vec();
    nodes[0].next_optimized = Some(2);
    let mut route = PathRoute::from_nodes(nodes, false).expect("valid optimized route");
    assert!(route.cursor_from_raw(Some(0), Some(1)).is_none());
    assert!(route.cursor_from_raw(Some(1), Some(2)).is_none());
    assert!(route.cursor_from_raw(None, Some(2)).is_none());
    let cursor = route.cursor_from_raw(Some(0), Some(2)).expect("reachable cursor");
    assert_eq!((cursor.previous(), cursor.current()), (Some(0), Some(2)));

    let mut exhausted = route.cursor_at_ordinal(2);
    assert_eq!((exhausted.previous(), exhausted.current()), (Some(2), None));
    route.push(Vec3::Z);
    let restored = route.cursor_from_raw(exhausted.previous(), exhausted.current());
    assert_eq!(restored, Some(exhausted));
    exhausted.advance(&route);
    assert_eq!((exhausted.previous(), exhausted.current()), (Some(2), Some(3)));

    let mut empty = PathRoute::default();
    let mut empty_cursor = empty.cursor_start();
    empty.push(Vec3::X);
    assert_eq!(empty.cursor_from_raw(None, None), Some(empty_cursor));
    empty_cursor.advance(&empty);
    assert_eq!((empty_cursor.previous(), empty_cursor.current()), (None, Some(0)));
}

#[test]
fn factory_rally_moves_a_vehicle_whose_edge_overlaps_a_neighboring_building() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut grid = open_grid(20, 20);
    let ground = PathfindingGround::Flat(3.0);
    let mut template = ThingTemplate::new("FactoryVehicle");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    sphere(&mut template, 8.0);
    let id = ObjectId(7);
    let mut vehicle = Object::new(template, id, Team::USA);
    vehicle.set_position(Vec3::new(35.0, 3.0, 35.0));
    vehicle.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    let objects = registered_path_fixture([(id, vehicle)]);
    let target = Vec3::new(80.0, 0.0, 80.0);
    let adjust = |grid: &PathfindingGrid| {
        grid.adjust_destination_for_object(&objects[&id], objects.read(), target, &ground)
    };
    assert_eq!(adjust(&grid), Some(Vec3::new(80.5, 3.0, 80.5)));
    // Cell (8,8) is clear. A two-cell vehicle also occupies (7,8), so
    // checkForAdjust must try the next cell to the right.
    grid.set_cell_type(GridPos::new(7, 8), PathfindCellType::Obstacle);
    assert_eq!(adjust(&grid), Some(Vec3::new(90.5, 3.0, 80.5)));
}

#[test]
fn ground_route_rechecks_live_occupant_relationship_in_the_same_frame() {
    use crate::game_logic::host_defection_helper::HostDefectionHelperData;
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let start = Vec3::new(15.0, 0.0, 55.0);
    let goal = Vec3::new(105.0, 0.0, 55.0);
    let occupied = Vec3::new(55.0, 0.0, 55.0);
    let ground = PathfindingGround::Flat(0.0);
    let make_session = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Mover", false));
        world.add_player(Player::new(1, Team::GLA, "Occupant", false));
        let mut mover_template = ThingTemplate::new("CorridorMover");
        mover_template.add_kind_of(KindOf::Infantry).set_health(100.0);
        sphere(&mut mover_template, 2.0);
        world.definitions.templates.insert("CorridorMover".into(), mover_template);
        let mut blocker_template = ThingTemplate::new("CorridorBlocker");
        blocker_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        sphere(&mut blocker_template, 2.0);
        world.definitions.templates.insert("CorridorBlocker".into(), blocker_template);
        let mover = world.create_object_for_player("CorridorMover", 0, start).unwrap();
        world.host_object_mut(mover).unwrap().motion.locomotor.downhill_only = true;
        let blocker = world.create_object_for_player("CorridorBlocker", 1, occupied).unwrap();
        let mut finder = PathfindingSystem::new(120.0, 110.0);
        for y in (0..11).filter(|y| *y != 5) {
            for x in 0..12 {
                finder.grid.set_cell_type(GridPos::new(x, y), PathfindCellType::Impassable);
            }
        }
        finder.grid.rebuild_path_zones();
        stamp_position(&mut finder.grid, world.host_object(blocker).unwrap());
        finder.set_adjust_goal(false);
        finder.note_logic_frame(17);
        (finder, world, mover, blocker)
    };
    let (mut finder, mut world, mover, blocker) = make_session();
    let (mut peer_finder, peer_world, peer_mover, peer_blocker) = make_session();
    assert_eq!((mover, blocker), (peer_mover, peer_blocker));
    let query = |finder: &mut PathfindingSystem, world: &GameLogic| {
        finder.find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(world.host_objects(), Some(mover), &ground),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
    };
    let reaches_goal = |route: Option<PathRoute>| {
        route.is_some_and(|route| route.nodes().last().is_some_and(|node| node.position == goal))
    };

    assert!(!reaches_goal(query(&mut finder, &world)));
    let mut defector = HostDefectionHelperData::default();
    defector.set_undetected_defector(true);
    world.host_object_mut(blocker).unwrap().abilities.interactions.defection_helper = Some(defector);

    let allied_route = query(&mut finder, &world).expect("the mover can plan past a fixed ally");
    assert!(allied_route.blocked_by_ally);
    assert!(reaches_goal(Some(allied_route)));
    assert!(!reaches_goal(query(&mut peer_finder, &peer_world)));

    world.host_object_mut(blocker).unwrap().abilities.interactions.defection_helper = None;
    assert!(!reaches_goal(query(&mut finder, &world)));
}

/// cnc-372h / AIPathfind.cpp:5038-5042: a fixed ally with no AI update is a
/// hard footprint rejection, not the ordinary fixed-ally surcharge.
#[test]
fn fixed_ally_without_ai_update_rejects_the_footprint() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    let start = Vec3::new(15.0, 0.0, 55.0);
    let goal = Vec3::new(105.0, 0.0, 55.0);
    let occupied = Vec3::new(55.0, 0.0, 55.0);
    let ground = PathfindingGround::Flat(0.0);
    let route = |blocker_has_ai: bool| {
        let mut mover_template = ThingTemplate::new("NoAiCorridorMover");
        mover_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        sphere(&mut mover_template, 2.0);
        let mut mover = Object::new(mover_template, ObjectId(1), Team::USA);
        mover.set_position(start);

        let mut blocker_template = ThingTemplate::new("NoAiCorridorBlocker");
        blocker_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        blocker_template.set_authored_ai_update_interface(Some(blocker_has_ai));
        sphere(&mut blocker_template, 2.0);
        let mut blocker = Object::new(blocker_template, ObjectId(2), Team::USA);
        blocker.set_position(occupied);

        let mut finder = PathfindingSystem::new(120.0, 110.0);
        for y in (0..11).filter(|y| *y != 5) {
            for x in 0..12 {
                finder.grid.set_cell_type(GridPos::new(x, y), PathfindCellType::Impassable);
            }
        }
        finder.grid.rebuild_path_zones();
        stamp_position(&mut finder.grid, &blocker);
        finder.set_adjust_goal(false);
        let objects = registered_path_fixture([(mover.id, mover), (blocker.id, blocker)]);
        finder.find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &ground),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
    };

    assert!(
        route(false).is_none(),
        "a fixed allied vehicle without an AI update must reject the only corridor"
    );
    let with_ai = route(true).expect("a fixed allied AI vehicle is cost-only");
    assert!(with_ai.blocked_by_ally);
}

#[test]
fn optimizer_line_stops_successfully_at_map_edge_but_checks_intermediate_cells() {
    let mut grid = open_grid(2, 2);
    let line_clear = |grid: &PathfindingGrid| {
        grid.line_passable_on_layer(
            GridPos::new(0, 0),
            GridPos::new(1, 1),
            Traversal::new(SURFACE_GROUND, false),
            false,
            PathfindLayerEnum::Ground,
        )
    };
    // iterateCellsAlongLine visits (1, 2) after the end cell; C++ treats the
    // resulting null getCell as successful termination (AIPathfind.cpp:9169).
    assert!(line_clear(&grid));
    grid.set_blocked(GridPos::new(0, 1), true);
    assert!(!line_clear(&grid), "the in-bounds diagonal intermediate must be checked");
}

/// hq-9jz4r: layer change only looks ALLOWED_STEPS=3 past the ramp.
#[test]
fn optimize_caps_bridge_layer_steps() {
    let mut g = open_grid(16, 12);
    for y in 4..=6 {
        for x in 4..12 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    g.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut raw = Vec::new();
    // Five ground cells so count at the first deck node is > ALLOWED_STEPS.
    for x in 0..=4 {
        raw.push(g.grid_to_world_on_layer(
            GridPos::new(x, 5),
            PathfindLayerEnum::Ground,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        ));
    }
    for x in 5..=12 {
        raw.push(g.grid_to_world_on_layer(
            GridPos::new(x, 5),
            PathfindLayerEnum::from_u32(g.first_bridge_layer_id().unwrap_or(2) as u32),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        ));
    }
    assert!(raw[..5].iter().all(|point| g.layer_for_destination(
        *point,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ) == PathfindLayerEnum::Ground));
    let opt = g.optimize_ground_path_ex(
        &raw,
        Traversal::new(SURFACE_GROUND, false),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        opt.len() >= 3,
        "ALLOWED_STEPS=3 must keep ramp approach, got {opt:?}"
    );
    let start_layer = g.layer_for_destination(
        opt[0],
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        start_layer,
        PathfindLayerEnum::Ground,
        "must keep a ground approach node"
    );
}

/// hq-5iup4: optimize must not cut through parked occupants; un-pinched cliff can.
#[test]
fn optimize_respects_occupancy_and_unpinched_cliff() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 1.0);
    let mut ally = Object::new(tmpl, ObjectId(4), Team::USA);
    ally.set_position(g.grid_to_world(
        GridPos::new(8, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    ally.owner_player_id = Some(0);
    stamp_position(&mut g, &ally);
    objects.admit(ally.id, ally);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    // Path::optimize checks isLinePassable for its own (player-0) object.
    let mut seeker = Object::new(ThingTemplate::new("Seeker"), ObjectId(50), Team::USA);
    seeker.owner_player_id = Some(0);
    objects.admit(seeker.id, seeker);
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    let start = g.grid_to_world(
        GridPos::new(2, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mid = g.grid_to_world(
        GridPos::new(8, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let end = g.grid_to_world(
        GridPos::new(14, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let raw = vec![start, mid, end];
    let opt = g.optimize_ground_path_ex(
        &raw,
        Traversal::new(SURFACE_GROUND, false),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        opt.len() >= 3,
        "must keep the detour around idle ally, got {opt:?}"
    );

    let mut cliff = open_grid(8, 8);
    cliff.set_cell_type(GridPos::new(4, 4), PathfindCellType::Cliff);
    let a = cliff.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let b = cliff.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let c = cliff.grid_to_world(
        GridPos::new(7, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let collapsed = cliff.optimize_ground_path_ex(
        &[a, b, c],
        Traversal::new(SURFACE_GROUND, false),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        collapsed.len() <= 2,
        "un-pinched cliff ramp must collapse, got {collapsed:?}"
    );
}

/// hq-vovla: FenceWidth>0 rasters a fence; name-only decorative props do not.
#[test]
fn fence_width_not_name_classifies_fence() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut named = ThingTemplate::new("DecorativeFenceProp");
    named.add_kind_of(KindOf::Structure);
    named.geometry.fence_width = 0.0;
    let mut prop = Object::new(named, ObjectId(1), Team::Neutral);
    prop.set_position(Vec3::new(40.0, 0.0, 40.0));
    prop.display.selection_radius = 20.0;
    objects.admit(prop.id, prop);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let named_cell = sys.grid.world_to_grid(Vec3::new(40.0, 0.0, 40.0));
    assert!(
        !sys.grid.is_obstacle_fence(named_cell),
        "name-only fence must not become a crush corridor"
    );

    let mut real = ThingTemplate::new("ChinaChainlink");
    real.geometry.fence_width = 40.0;
    real.geometry.fence_x_offset = 0.0;
    let mut fence = Object::new(real, ObjectId(2), Team::China);
    fence.set_position(Vec3::new(120.0, 0.0, 40.0));
    fence.set_orientation(0.0);
    objects.admit(fence.id, fence);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let fence_cell = sys.grid.world_to_grid(Vec3::new(120.0, 0.0, 40.0));
    assert!(
        sys.grid.is_obstacle_fence(fence_cell),
        "INI FenceWidth must classify a crushable fence strip"
    );
    assert!(sys.grid.cell_passable_for(fence_cell, SURFACE_GROUND, true));
}

/// hq-qbvcc: scaffolds classify as path obstacles at placement.
#[test]
fn under_construction_structure_blocks_path() {
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaWarFactory");
    tmpl.add_kind_of(KindOf::Structure);
    let mut factory = Object::new_under_construction(tmpl, ObjectId(4), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.display.selection_radius = 20.0;
    assert!(factory.status.under_construction);
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cell = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert!(
        sys.grid.is_static_blocked(cell),
        "C++ addObjectToPathfindMap at construct() must block unfinished buildings"
    );

    let mut logic = GameLogic::new();
    let mut place = ThingTemplate::new("TestScaffoldBarracks");
    place.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("TestScaffoldBarracks".into(), place);
    let id = logic
        .create_object_under_construction(
            "TestScaffoldBarracks",
            Team::USA,
            Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("scaffold").expect("ObjectId");
    let obj = logic.host_object(id).expect("placed");
    assert!(obj.status.under_construction);
    let placed = obj.get_position();
    let placed_cell = logic.pathfinding_system.grid.world_to_grid(placed);
    assert!(
        logic.pathfinding_system.grid.is_static_blocked(placed_cell),
        "placement must stamp the scaffold footprint immediately"
    );
}

/// hq-ah4jh: queued move must not install dest velocity before A*.
#[test]
fn queued_move_does_not_charge_before_path() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path(id, Vec3::new(80.0, 0.0, 10.0), &[]));
    let unit = logic.host_object(id).expect("unit");
    assert!(unit.motion.navigation.waiting_for_path);
    assert!(
        unit.movement.velocity.length_squared() < 1.0e-6,
        "must not charge the raw click, vel={:?}",
        unit.movement.velocity
    );
    assert!(
        unit.movement.target_position.is_none(),
        "locomotor must not integrate toward dest while waiting"
    );
}

/// hq-985ts: leftover/C++ clearCellForDiameter on the live grid.
#[test]
fn clear_cell_for_diameter_open_and_blocked() {
    let mut g = open_grid(16, 16);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2), 2);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 1), 1);
    g.set_blocked(GridPos::new(7, 8), true);
    assert_eq!(
        g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2),
        1,
        "a blocked adjacent cell reduces clearance to the clear center cell"
    );
    let (r, _) = PathfindingGrid::radius_and_center(15.0, 10.0);
    assert_eq!(r, 1);
    assert_eq!(PathfindingGrid::path_diameter_for_unit(15.0, 10.0, true), 2);
    assert_eq!(PathfindingGrid::path_diameter_for_unit(8.0, 10.0, false), 1);
}

#[test]
fn diameter_clearance_checks_center_at_zero_and_preserves_boundary_scan() {
    let mut g = open_grid(16, 16);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 0), 1);
    g.set_blocked(GridPos::new(8, 8), true);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 0), 0);

    // C++ continues scanning columns after a failed row. The off-map column
    // wins over recursively fitting the two clear cells at the right edge.
    g.set_blocked(GridPos::new(12, 5), true);
    g.set_blocked(GridPos::new(13, 6), true);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(15, 8), 2), 2);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(15, 8), 6), 0);
}

/// C++ internalFindPath checks each neighbor cell, not a full-radius stencil.
#[test]
fn internal_astar_routes_infantry_and_vehicle_through_single_cell_opening() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let route = |id: u32, is_vehicle: bool| {
        let mut sys = PathfindingSystem::new(200.0, 200.0);
        // A finite wall with one center-cell opening connects the two sides.
        // CPP internalFindPath accepts neighbors via validMovementPosition +
        // checkForMovement (AIPathfind.cpp:6200-6260); it does not apply the
        // destination-radius clearCellForDiameter gate to every expansion.
        for y in 0..20 {
            if y != 9 {
                sys.grid.set_blocked(GridPos::new(8, y), true);
            }
        }
        let start = sys.grid.grid_to_world(
            GridPos::new(2, 9),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let goal = sys.grid.grid_to_world(
            GridPos::new(15, 9),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let mut template = ThingTemplate::new(if is_vehicle { "Crusader" } else { "Ranger" });
        template.add_kind_of(if is_vehicle {
            KindOf::Vehicle
        } else {
            KindOf::Infantry
        });
        let mut unit = Object::new(template, ObjectId(id), Team::USA);
        unit.set_position(start);
        unit.display.selection_radius = if is_vehicle { 15.0 } else { 8.0 };
        let objects = registered_path_fixture([(unit.id, unit)]);
        let path = sys.find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(id)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, false),
        );
        let end_cell = path
            .as_ref()
            .and_then(|nodes| nodes.last())
            .map(|end| sys.grid.world_to_grid(*end));
        (path, end_cell)
    };

    let (infantry_path, infantry_end) = route(1, false);
    assert!(
        infantry_path.is_some(),
        "infantry should reach the far side"
    );
    assert!(
        infantry_end.is_some_and(|cell| cell.x >= 12),
        "infantry route should reach beyond wall x=8: {infantry_end:?}"
    );

    let (vehicle_path, vehicle_end) = route(2, true);
    assert!(
        vehicle_path.is_some(),
        "vehicle internal A* should reach the far side through the opening"
    );
    assert!(
        vehicle_end.is_some_and(|cell| cell.x >= 12),
        "vehicle route should reach beyond wall x=8: {vehicle_end:?}"
    );
}

#[test]
fn ground_footprints_include_the_last_row_and_column_and_exclude_adjacent_cells() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut template = ThingTemplate::new("FootprintVehicle");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    template.set_authored_ai_update_interface(Some(false));
    sphere(&mut template, 2.0);
    let mover = Object::new(template.clone(), ObjectId(1), Team::USA);
    let mut blocker = Object::new(template, ObjectId(2), Team::USA);
    blocker.set_position(Vec3::new(85.0, 0.0, 85.0));
    let mut finder = PathfindingSystem::new(180.0, 180.0);
    stamp_position(&mut finder.grid, &blocker);
    let objects = registered_path_fixture([(mover.id, mover), (blocker.id, blocker)]);
    finder.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));

    for width in 1..=6 {
        let footprint = movement_footprint::MovementFootprint {
            mover: ObjectId(1),
            start: GridPos::new(4, 4),
            radius: width / 2,
            center_in_cell: width % 2 == 1,
            is_infantry: false,
        };
        for left in 8 - width..=9 {
            for top in 8 - width..=9 {
                let center = GridPos::new(left + width / 2, top + width / 2);
                let blocked = (left..left + width).contains(&8) && (top..top + width).contains(&8);
                assert_eq!(
                    footprint.cost(&finder.grid, center, PathfindLayerEnum::Ground).is_none(),
                    blocked,
                    "width {width} at {center:?}",
                );
            }
        }
    }
}
