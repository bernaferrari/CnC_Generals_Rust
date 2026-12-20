use generals_sim::object::locomotor::FinalPosition;
use super::super::*;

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

fn open_grid(w: i32, h: i32) -> PathfindingGrid {
    PathfindingGrid::new(w as f32 * 10.0, h as f32 * 10.0, 10.0)
}

fn sphere(template: &mut crate::game_logic::ThingTemplate, radius: f32) {
    template.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    template.geometry_info.major_radius = radius;
    template.geometry_info.authored = true;
}

fn stamp_position(grid: &mut PathfindingGrid, actor: &crate::game_logic::Object) {
    let footprint = grid.path_position_footprint(actor);
    grid.update_path_position_cell(&footprint, (-1, -1), actor.get_position());
    // AIIdleState::doInitIdleState registers the same cell as the idle goal.
    grid.update_ground_goal_cell(actor.id.0, footprint.radius, false, (-1, -1), actor.get_position());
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
    vehicle.locomotor_surfaces = SURFACE_GROUND;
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
        world.templates.insert("CorridorMover".into(), mover_template);
        let mut blocker_template = ThingTemplate::new("CorridorBlocker");
        blocker_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        sphere(&mut blocker_template, 2.0);
        world.templates.insert("CorridorBlocker".into(), blocker_template);
        let mover = world.create_object_for_player("CorridorMover", 0, start).unwrap();
        world.host_object_mut(mover).unwrap().downhill_only = true;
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
            world.host_objects(),
            false,
            SURFACE_GROUND,
            false,
            Some(mover),
            &ground,
        )
    };
    let reaches_goal = |route: Option<PathRoute>| {
        route.is_some_and(|route| route.nodes().last().is_some_and(|node| node.position == goal))
    };

    assert!(!reaches_goal(query(&mut finder, &world)));
    let mut defector = HostDefectionHelperData::default();
    defector.set_undetected_defector(true);
    world.host_object_mut(blocker).unwrap().defection_helper = Some(defector);

    let allied_route = query(&mut finder, &world).expect("the mover can plan past a fixed ally");
    assert!(allied_route.blocked_by_ally);
    assert!(reaches_goal(Some(allied_route)));
    assert!(!reaches_goal(query(&mut peer_finder, &peer_world)));

    world.host_object_mut(blocker).unwrap().defection_helper = None;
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
            objects.read(),
            false,
            SURFACE_GROUND,
            false,
            Some(ObjectId(1)),
            &ground,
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
    let line_clear = |grid: &PathfindingGrid| grid.line_passable_on_layer(
        GridPos::new(0, 0), GridPos::new(1, 1), SURFACE_GROUND, false,
        false, None, 0, false, PathfindLayerEnum::Ground,
    );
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
        SURFACE_GROUND,
        false,
        None,
        0,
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
        SURFACE_GROUND,
        false,
        Some(0),
        0,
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
        SURFACE_GROUND,
        false,
        None,
        0,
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
    named.fence_width = 0.0;
    let mut prop = Object::new(named, ObjectId(1), Team::Neutral);
    prop.set_position(Vec3::new(40.0, 0.0, 40.0));
    prop.selection_radius = 20.0;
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
    real.fence_width = 40.0;
    real.fence_x_offset = 0.0;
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
    factory.selection_radius = 20.0;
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
    logic.templates.insert("TestScaffoldBarracks".into(), place);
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
    logic.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path(id, Vec3::new(80.0, 0.0, 10.0), &[]));
    let unit = logic.host_object(id).expect("unit");
    assert!(unit.waiting_for_path);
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
        unit.selection_radius = if is_vehicle { 15.0 } else { 8.0 };
        let objects = registered_path_fixture([(unit.id, unit)]);
        let path = sys.find_path_ex_surfaces(
            start,
            goal,
            objects.read(),
            false,
            SURFACE_GROUND,
            false,
            Some(ObjectId(id)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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

/// hq-dypfr: adjustToPossibleDestination walks near a blocked seed dest.
#[test]
fn adjust_to_possible_destination_walks_near_blocked_goal() {
    let mut g = open_grid(8, 8);
    g.set_cell_type(GridPos::new(6, 4), PathfindCellType::Impassable);
    g.rebuild_path_zones();
    let start = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        super::adjust_fixture(&g,
            start,
            &mut dest,
            SURFACE_GROUND,
            false,
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "must find a same-zone cell near the impassable seed"
    );
    assert_ne!(g.world_to_grid(dest), GridPos::new(6, 4));
    assert!(g.quick_path_exists(start, dest));
}

/// hq-dypfr: C++ worldToCell outside bounds fails adjustToPossibleDestination.
#[test]
fn adjust_to_possible_destination_out_of_bounds_fails() {
    let g = open_grid(8, 8);
    let start = g.grid_to_world(
        GridPos::new(1, 1),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = Vec3::new(50_000.0, 0.0, 50_000.0);
    assert!(!super::adjust_fixture(&g,
        start,
        &mut dest,
        SURFACE_GROUND,
        false,
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
    ));
}

/// hq-su78f: full queue refuses the newest, keeps the oldest.
#[test]
fn queue_overflow_refuses_newest() {
    let mut sys = PathfindingSystem::new(100.0, 100.0);
    let mk = |id: u32| PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::ZERO,
        destination: Vec3::new(id as f32, 0.0, 0.0),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    };
    for i in 1..=MAX_PENDING_PATH_REQUESTS as u32 {
        assert!(sys.queue_path(mk(i)), "slot {i} must enqueue");
    }
    assert_eq!(sys.pending_path_count(), MAX_PENDING_PATH_REQUESTS);
    assert!(
        !sys.queue_path(mk(9000)),
        "C++ queueForPath refuses when nextSlot==head"
    );
    assert_eq!(sys.pending_path_count(), MAX_PENDING_PATH_REQUESTS);
    assert!(
        sys.queue_path(mk(1)),
        "duplicate ObjectID is a no-op success"
    );
    let drained = sys.take_pending_paths();
    assert_eq!(drained.len(), MAX_PENDING_PATH_REQUESTS);
    assert_eq!(drained[0].unit_id, ObjectId(1), "oldest waiter stays");
    assert!(
        drained.iter().all(|p| p.unit_id != ObjectId(9000)),
        "newest must not evict oldest"
    );
}

/// hq-p1pwi: moveAllies leaves packing/unpacking units planted.
#[test]
fn move_allies_skips_deploy_style_busy() {
    use crate::game_logic::host_deploy_style::{HostDeployStyleData, HostDeployStyleState};
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut mover_t = ThingTemplate::new("Ranger");
    mover_t.add_kind_of(KindOf::Infantry);
    let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
    mover.set_position(Vec3::new(10.0, 0.0, 10.0));
    objects.admit(mover.id, mover);

    let mut idle_t = ThingTemplate::new("Humvee");
    idle_t.add_kind_of(KindOf::Vehicle);
    let mut idle = Object::new(idle_t, ObjectId(2), Team::USA);
    idle.set_position(Vec3::new(50.0, 0.0, 10.0));
    objects.admit(idle.id, idle);

    let mut busy_t = ThingTemplate::new("NukeCannon");
    busy_t.add_kind_of(KindOf::Vehicle);
    let mut busy = Object::new(busy_t, ObjectId(3), Team::USA);
    busy.set_position(Vec3::new(60.0, 0.0, 10.0));
    let mut style = HostDeployStyleData::default();
    style.state = HostDeployStyleState::Deploying;
    busy.deploy_style = Some(style);
    objects.admit(busy.id, busy);

    let path = vec![
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(50.0, 0.0, 10.0),
        Vec3::new(60.0, 0.0, 10.0),
    ];
    let nudged = sys.allies_to_nudge_off_path(ObjectId(1), &path, objects.read());
    assert!(
        nudged.contains(&ObjectId(2)),
        "idle ally on the path must scoot"
    );
    assert!(
        !nudged.contains(&ObjectId(3)),
        "packing unit must stay planted"
    );
}

/// hq-8cfgs: 4-corner CLEAR / pinch CLIFF / dest layer / walk-on-wall A*.
#[test]
fn layer_wall_classify_and_search() {
    let mut g = open_grid(16, 16);
    g.set_wall_height(12.0);
    // Fat enough that cell (8,8) and its 3x3 are 4-corner CLEAR (no pinch).
    g.add_wall_piece(1, Vec3::new(85.0, 0.0, 85.0), 0.0, 40.0, 40.0);
    g.allocate_and_classify_wall_layer();
    assert!(g.wall_piece_count() == 1);
    let center = GridPos::new(8, 8);
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, center),
        Some(PathfindCellType::Clear),
        "interior 4-corner cell must be CLEAR on LAYER_WALL"
    );
    // Cell (4,8) is [40,50]×[80,90]: two corners on the 40-radius deck.
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, GridPos::new(4, 8)),
        Some(PathfindCellType::BridgeImpassable),
        "1–3 corner cells are BRIDGE_IMPASSABLE (AIPathfind.cpp:3794-3796)"
    );
    g.clear_static_blocks();
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, center),
        Some(PathfindCellType::Clear),
        "terrain rebuild must reclassify remaining wall pieces"
    );
    let on_wall = Vec3::new(85.0, 12.0, 85.0);
    assert!(g.is_point_on_wall(on_wall));
    assert_eq!(
        g.layer_for_destination(
            on_wall,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall,
        "dest at wall height on a CLEAR cell is LAYER_WALL"
    );
    let on_ground = Vec3::new(85.0, 0.0, 85.0);
    assert_ne!(
        g.layer_for_destination(
            on_ground,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall,
        "ground-height click on the footprint stays off LAYER_WALL"
    );
    g.remove_wall_piece(1);
    assert_eq!(g.wall_piece_count(), 0);
    assert!(
        g.layer_cell_type(LAYER_WALL_ID, center).is_none(),
        "removing the last piece drops LAYER_WALL"
    );
    assert!(!g.is_point_on_wall(on_wall));
}

#[test]
fn infantry_paths_along_classified_wall() {
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    sys.set_wall_height(12.0);
    for x in 4..13 {
        sys.grid
            .set_cell_type(GridPos::new(x, 8), PathfindCellType::Obstacle);
    }
    sys.grid
        .add_wall_piece(7, Vec3::new(85.0, 0.0, 85.0), 0.0, 50.0, 25.0);
    sys.grid.allocate_and_classify_wall_layer();
    let objects = HostObjectStore::new();
    let from = Vec3::new(50.0, 12.0, 85.0);
    let to = Vec3::new(110.0, 12.0, 85.0);
    assert_eq!(
        sys.grid.layer_for_destination(
            from,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall
    );
    assert_eq!(
        sys.grid.layer_for_destination(
            to,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall
    );
    let path = sys.find_path(
        from,
        to,
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        path.as_ref().map(|p| p.coords().len() >= 2).unwrap_or(false),
        "infantry A* must walk LAYER_WALL over the blocked ground"
    );
}

#[test]
fn wall_reclassification_resets_only_the_classified_layer_claims() {
    let mut grid = open_grid(32, 32);
    let wall = PathfindLayerEnum::Wall;
    let ground = PathfindLayerEnum::Ground;
    let kept_deck = GridPos::new(17, 8);
    grid.add_wall_piece(1, Vec3::new(85.0, 0.0, 85.0), 0.0, 35.0, 35.0);
    grid.add_wall_piece(2, Vec3::new(175.0, 0.0, 85.0), 0.0, 35.0, 35.0);
    grid.allocate_and_classify_wall_layer();
    assert_eq!(grid.path_cell_on_layer(kept_deck, wall), (wall, PathfindCellType::Clear));

    for (layer, unit) in [(wall, 3), (ground, 4)] {
        grid.mark_occupancy(kept_deck, false, unit, layer);
        grid.mark_occupancy(kept_deck, true, unit, layer);
    }
    assert_eq!(grid.raw_occupancy_bits(kept_deck, wall).goal_unit, 3);
    assert_eq!(grid.raw_occupancy_bits(kept_deck, wall).pos_unit, 3);

    grid.remove_wall_piece(1);

    assert_eq!(grid.path_cell_on_layer(kept_deck, wall), (wall, PathfindCellType::Clear));
    let wall_claims = grid.raw_occupancy_bits(kept_deck, wall);
    let ground_claims = grid.raw_occupancy_bits(kept_deck, ground);
    assert_eq!((wall_claims.pos_unit, wall_claims.goal_unit), (0, 0));
    assert_eq!((ground_claims.pos_unit, ground_claims.goal_unit), (4, 4));
    assert!(!grid.occupant_slots.contains_key(&3));
    assert!(grid.occupant_slots.contains_key(&4));
}

/// hq-1bkmw: infantry occupancy is getRadiusAndCenter (1 cell), not 3×3.
#[test]
fn infantry_occupancy_is_single_cell() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 5.0);
    let mut inf = Object::new(tmpl, ObjectId(1), Team::USA);
    inf.set_position(Vec3::new(55.0, 0.0, 55.0));
    inf.owner_player_id = Some(0);
    inf.selection_radius = 5.0;
    stamp_position(&mut g, &inf);
    objects.admit(inf.id, inf);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(g.is_blocked(center), "infantry center cell must occupy");
    assert!(
        !g.is_blocked(GridPos::new(center.x + 1, center.y)),
        "r=5 infantry must not stamp a 3x3 Chebyshev"
    );
    assert!(
        !g.is_blocked(GridPos::new(center.x, center.y + 1)),
        "r=5 infantry must not stamp a 3x3 Chebyshev"
    );
}

/// hq-7q7d9: landing dest rejects Obstacle and scans aircraft radius.
#[test]
fn landing_dest_rejects_obstacle_and_uses_radius() {
    let mut g = open_grid(16, 16);
    let obstacle = GridPos::new(5, 5);
    g.set_cell_type(obstacle, PathfindCellType::Obstacle);
    let land = g
        .adjust_to_landing_destination(obstacle, 400, PathfindLayerEnum::Ground)
        .expect("spiral off obstacle");
    assert_ne!(land, obstacle);
    assert_ne!(g.cell_type(land), PathfindCellType::Obstacle);

    let rail = GridPos::new(8, 8);
    g.set_cell_type(rail, PathfindCellType::BridgeImpassable);
    let land_rail = g
        .adjust_to_landing_destination(rail, 400, PathfindLayerEnum::Ground)
        .expect("spiral off bridge rail");
    assert_ne!(g.cell_type(land_rail), PathfindCellType::BridgeImpassable);

    let mut g2 = open_grid(16, 16);
    g2.set_cell_type(GridPos::new(6, 5), PathfindCellType::Obstacle);
    let dest = GridPos::new(5, 5);
    assert_eq!(
        g2.adjust_to_landing_destination_for(dest, 400, PathfindLayerEnum::Ground, 0, true),
        Some(dest),
        "radius 0 may land on a clear center"
    );
    let wide = g2
        .adjust_to_landing_destination_for(dest, 400, PathfindLayerEnum::Ground, 1, true)
        .expect("spiral off radius-1 obstacle");
    assert_ne!(
        wide, dest,
        "radius 1 footprint must refuse neighbor Obstacle"
    );
}

#[test]
fn landing_checks_ground_goals_without_the_previous_routes_ignore() {
    let mut system = PathfindingSystem::new(160.0, 160.0);
    let requested = GridPos::new(5, 5);
    let reserved_by = ObjectId(17);
    system.grid.mark_occupancy(requested, true, reserved_by.0, PathfindLayerEnum::Ground);
    system.set_ignore_obstacle(Some(reserved_by));
    let available = |id| system.grid.check_for_landing(
        requested, PathfindLayerEnum::Ground, 0, true, Some(id),
    );
    assert!(available(reserved_by));
    assert!(!available(ObjectId(18)));

    assert_eq!(
        system.grid.adjust_to_landing_destination(requested, 400, PathfindLayerEnum::Ground),
        Some(GridPos::new(6, 5)),
        "the NULL receiver refuses every ground reservation"
    );
}

#[test]
fn landing_search_can_reenter_the_grid_and_uses_the_selected_cells_height() {
    let system = PathfindingSystem::new(160.0, 160.0);
    let ground = PathfindingGround::Flat(7.0);
    let requested = Vec3::new(-15.0, 80.0, 25.0);
    let on_map = Vec3::new(15.0, 20.0, 25.0);
    let just_outside = Vec3::new(-0.25, 20.0, 25.0);
    assert_eq!(
        system.adjust_to_landing_destination(on_map, requested, &ground),
        Vec3::new(5.0, 7.0, 25.0),
        "the first inward candidate is the center of grid cell (0, 2)"
    );
    assert_eq!(
        system.adjust_to_landing_destination(just_outside, requested, &ground),
        requested,
        "only an already off-map aircraft keeps its off-map scripted target"
    );
}

/// hq-lhwsl: yield A* walks off the avoided path, not a 20wu shove.
#[test]
fn get_move_away_from_path_leaves_avoided_route() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = Vec3::new(50.0, 0.0, 50.0);
    let avoided = vec![
        Vec3::new(10.0, 0.0, 50.0),
        Vec3::new(50.0, 0.0, 50.0),
        Vec3::new(150.0, 0.0, 50.0),
    ];
    let mut fixture = super::super::standalone_path_fixture();
    fixture.get_mut(&ObjectId(1)).unwrap().set_position(from);
    let path = sys
        .get_move_away_from_path(
            &avoided,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            fixture.read(),
            ObjectId(1),
            ObjectId(1),
        )
        .expect("yield path");
    assert!(path.len() >= 2);
    let dest = *path.last().unwrap();
    assert!(
        (dest.x - from.x).abs() > 1.0 || (dest.z - from.z).abs() > 1.0,
        "must leave the start cell, dest={dest:?}"
    );
    assert!(
        (dest.z - 50.0).abs() > 5.0 || dest.x < 20.0 || dest.x > 140.0,
        "dest must not sit on the avoided corridor, dest={dest:?}"
    );
}

/// hq-fyn6i: moveAllies uses ALLIES / ignoreObstacle / mover radius.
#[test]
fn move_allies_uses_allies_radius_and_ignore() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    sys.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    let mut mover_t = ThingTemplate::new("Overlord");
    mover_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut mover_t, 25.0);
    let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
    mover.set_position(Vec3::new(10.0, 0.0, 10.0));
    mover.selection_radius = 25.0;
    mover.owner_player_id = Some(0);
    objects.admit(mover.id, mover);

    let mut ally_t = ThingTemplate::new("Battlemaster");
    ally_t.add_kind_of(KindOf::Vehicle);
    let mut ally = Object::new(ally_t, ObjectId(2), Team::China);
    ally.set_position(Vec3::new(70.0, 0.0, 10.0));
    ally.owner_player_id = Some(1);
    objects.admit(ally.id, ally);

    let mut ignored_t = ThingTemplate::new("Dozer");
    ignored_t.add_kind_of(KindOf::Vehicle);
    ignored_t.add_kind_of(KindOf::Dozer);
    let mut ignored = Object::new(ignored_t, ObjectId(3), Team::USA);
    ignored.set_position(Vec3::new(80.0, 0.0, 10.0));
    ignored.owner_player_id = Some(0);
    objects.admit(ignored.id, ignored);

    let mut off_t = ThingTemplate::new("Humvee");
    off_t.add_kind_of(KindOf::Vehicle);
    let mut off = Object::new(off_t, ObjectId(4), Team::USA);
    off.set_position(Vec3::new(70.0, 0.0, 40.0));
    off.owner_player_id = Some(0);
    objects.admit(off.id, off);

    let path = vec![Vec3::new(10.0, 0.0, 10.0), Vec3::new(80.0, 0.0, 10.0)];
    sys.set_ignore_obstacle(Some(ObjectId(3)));
    let nudged = sys.allies_to_nudge_off_path(ObjectId(1), &path, objects.read());
    assert!(
        nudged.contains(&ObjectId(2)),
        "allied other-player unit on the Overlord radius must scoot"
    );
    assert!(
        !nudged.contains(&ObjectId(3)),
        "ignoreObstacle must stay planted"
    );
    assert!(
        !nudged.contains(&ObjectId(4)),
        "unit off the mover footprint must not fidget"
    );
}

/// hq-8lb00: oriented box, not a clamped selection-radius square.
#[test]
fn structure_box_footprint_is_not_clamped_square() {
    use crate::game_logic::{
        HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate,
    };
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("LongThinFactory");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 20.0,
        major_radius: 40.0,
        minor_radius: 8.0,
        authored: true,
    };
    let mut factory = Object::new(tmpl, ObjectId(1), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.set_orientation(0.0);
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert!(sys.grid.is_static_blocked(center), "box center must stamp");
    let along_major = sys.grid.world_to_grid(Vec3::new(110.0, 0.0, 80.0));
    assert!(
        sys.grid.is_static_blocked(along_major),
        "long major axis must stamp past a 4-cell clamp"
    );
    let off_minor = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 110.0));
    assert!(
        !sys.grid.is_static_blocked(off_minor),
        "thin minor axis must not become a square"
    );
}

/// hq-hjx23: C++ pinch pass after structure stamp.
#[test]
fn structure_placement_runs_pinch_pass() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaWarFactory");
    tmpl.add_kind_of(KindOf::Structure);
    let mut factory = Object::new(tmpl, ObjectId(2), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.selection_radius = 15.0;
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert!(sys.grid.is_static_blocked(center));
    let mut found_pinched = false;
    for dy in -4..=4 {
        for dx in -4..=4 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let n = GridPos::new(center.x + dx, center.y + dy);
            if sys.grid.is_valid_pos(n)
                && sys.grid.cell_type(n) == PathfindCellType::Clear
                && sys.grid.is_pinched(n)
            {
                found_pinched = true;
            }
        }
    }
    assert!(
        found_pinched,
        "C++ MARK_BORDER_PINCHED must mark obstacle-adjacent Clear cells"
    );
}

/// hq-nkgtf: adjustDestination must not snap into a disconnected pocket.
#[test]
fn adjust_destination_rejects_disconnected_pocket() {
    let mut g = open_grid(16, 16);
    for y in 0..16 {
        g.set_cell_type(GridPos::new(8, y), PathfindCellType::Water);
    }
    g.rebuild_path_zones();
    let from = GridPos::new(2, 8);
    let dest = GridPos::new(12, 8);
    assert_ne!(g.path_zone(from), g.path_zone(dest));
    let from_world = g.grid_to_world(from, &PathfindingGround::Flat(0.0));
    g.query_from = Some(from_world);
    g.query_orig_dest = Some(from_world);
    let snapped = g.adjust_destination_ex(
        dest,
        SURFACE_GROUND,
        false,
        64,
        None,
        0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(cell) = snapped {
        assert_eq!(
            g.path_zone(cell),
            g.path_zone(from),
            "must not accept the far-bank pocket cell {cell:?}"
        );
    }
    assert_ne!(snapped, Some(dest), "disconnected dest must not be kept");
}

/// hq-zjbin: parked/taxiing aircraft do not stamp UNIT_PRESENT.
#[test]
fn grounded_aircraft_do_not_stamp_unit_present() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut jet = Object::new(tmpl, ObjectId(7), Team::USA);
    jet.object_type = ObjectType::Aircraft;
    jet.loco_appearance = LocomotorAppearance::Wings;
    jet.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.status.airborne_target = false;
    jet.set_position(Vec3::new(55.0, 0.0, 55.0));
    jet.owner_player_id = Some(0);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(
        !g.is_blocked(center),
        "C++ updatePos never stamps air-movement UNIT_PRESENT"
    );
}

/// CPP AIUpdate.cpp:2339-2380: no current locomotor, HELD, and airborne
/// allow-to-fall each make an object ineligible for ground path occupancy.
#[test]
fn ground_movement_requires_live_ground_locomotor_and_not_held_or_falling() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};

    let mut mover = Object::new(ThingTemplate::new("TestMover"), ObjectId(70), Team::USA);
    mover.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP isDoingGroundMovement returns false when m_curLocomotor is null"
    );

    mover.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    assert!(PathfindingGrid::is_doing_ground_movement(&mover));

    mover.status.disabled_held = true;
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP HELD objects are not doing ground movement"
    );
    mover.status.disabled_held = false;

    mover.physics_motion.allow_to_fall = true;
    mover.set_position(Vec3::new(20.0, 5.0, 20.0));
    assert!(mover.is_above_terrain());
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP airborne allow-to-fall objects are not doing ground movement"
    );

    // AIUpdate.cpp:2342-2345 special-cases an unmanned helicopter produced
    // at a helipad before checking current locomotor/surface state.
    let mut heli_template = ThingTemplate::new("AmericaHelicopterComanche");
    heli_template.add_kind_of(crate::game_logic::KindOf::ProducedAtHelipad);
    let mut parked_heli = Object::new(
        heli_template,
        ObjectId(71),
        Team::USA,
    );
    parked_heli.status.disabled_unmanned = true;
    assert!(
        PathfindingGrid::is_doing_ground_movement(&parked_heli),
        "CPP grounds an unmanned helipad-produced helicopter without a current locomotor"
    );
}

/// hq-2pdvs: invented Structure+radius>=20 set must not detour aircraft.
#[test]
fn tall_building_detour_requires_aircraft_path_around() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("WideBarracks");
    tmpl.add_kind_of(KindOf::Structure);
    let mut bldg = Object::new(tmpl, ObjectId(3), Team::USA);
    bldg.set_position(Vec3::new(50.0, 0.0, 0.0));
    bldg.selection_radius = 30.0;
    objects.admit(bldg.id, bldg);
    let from = Vec3::new(0.0, 40.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let path = PathfindingSystem::detour_path_around_tall_buildings(&[from, to], objects.read());
    assert_eq!(
        path.len(),
        2,
        "without AIRCRAFT_PATH_AROUND, no invented tall detour"
    );
    let adj = PathfindingSystem::circle_clips_tall_building(from, to, 80.0, objects.read(), None);
    assert!(adj.is_none(), "circleClips is AIRCRAFT_PATH_AROUND only");
}

/// hq-0i8ht: human checkForAdjust / A* stay inside m_logicalExtent.
#[test]
fn human_units_stay_in_logical_extent() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid
        .set_logical_extent(GridPos::new(0, 0), GridPos::new(10, 10));
    sys.grid.set_query_is_human(true);

    assert!(sys.grid.in_logical_extent(GridPos::new(5, 5)));
    assert!(!sys.grid.in_logical_extent(GridPos::new(15, 5)));

    let inside = sys.grid.adjust_destination_on_layer(
        GridPos::new(5, 5),
        SURFACE_GROUND,
        false,
        8,
        Some(0),
        0,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(inside.is_some(), "human dest inside logical extent is ok");

    let outside = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        SURFACE_GROUND,
        false,
        4,
        Some(0),
        0,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(adj) = outside {
        assert!(
            sys.grid.in_logical_extent(adj),
            "human adjust must not land outside m_logicalExtent"
        );
    }

    sys.grid.set_query_is_human(false);
    let ai = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        SURFACE_GROUND,
        false,
        4,
        Some(1),
        0,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(ai.is_some(), "computer players may leave the logical map");

    let mut objects = HostObjectStore::new();
    let tmpl = ThingTemplate::new("Ranger");
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(Vec3::new(20.0, 0.0, 20.0));
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);
    sys.grid.set_query_is_human(true);
    let path = sys.find_path_ex(
        Vec3::new(20.0, 0.0, 20.0),
        Vec3::new(180.0, 0.0, 20.0),
        objects.read(),
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(path) = path {
        for p in &path.coords() {
            let cell = sys.grid.world_to_grid(*p);
            assert!(
                sys.grid.in_logical_extent(cell),
                "human A* waypoint {:?} outside logical extent",
                cell
            );
        }
    }
}

/// hq-8kkhs: dozerHack reaches live crate A*.
#[test]
fn dozer_hack_reaches_live_astar() {
    let mut sys = PathfindingSystem::new(120.0, 80.0);
    for y in 0..8 {
        sys.grid
            .set_cell_type(GridPos::new(5, y), PathfindCellType::Impassable);
    }
    sys.grid.set_cell_obstacle_owned(
        GridPos::new(5, 3),
        false,
        false,
        20,
        Some(0),
        Some(Team::USA),
    );

    let mut objects = HostObjectStore::new();
    let mut dozer_t = ThingTemplate::new("AmericaDozer");
    dozer_t.add_kind_of(KindOf::Dozer);
    dozer_t.add_kind_of(KindOf::Vehicle);
    let mut dozer = Object::new(dozer_t, ObjectId(1), Team::USA);
    dozer.set_position(Vec3::new(20.0, 0.0, 35.0));
    dozer.owner_player_id = Some(0);
    objects.admit(dozer.id, dozer);
    // dozerHack resolves the live obstacle object, not cached owner metadata.
    for (id, player, team) in [(20, 0, Team::USA), (21, 2, Team::GLA)] {
        let mut template = ThingTemplate::new("DozerGapOwner");
        template.add_kind_of(KindOf::Structure).set_health(100.0);
        let mut obstacle = Object::new(template, ObjectId(id), team);
        obstacle.owner_player_id = Some(player);
        objects.admit(obstacle.id, obstacle);
    }

    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    let path = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("dozer must step through non-enemy CELL_OBSTACLE").coords();
    assert!(path.len() >= 2);

    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(2), Team::USA);
    inf.set_position(start);
    inf.owner_player_id = Some(0);
    let mut inf_objects = HostObjectStore::new();
    inf_objects.admit(inf.id, inf);
    let blocked = sys.find_path_ex(
        start,
        goal,
        inf_objects.read(),
        false,
        Some(ObjectId(2)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        blocked.is_none(),
        "non-dozer cannot dozerHack a CELL_OBSTACLE gap"
    );

    sys.grid.set_cell_obstacle_owned(
        GridPos::new(5, 3),
        false,
        false,
        21,
        Some(2),
        Some(Team::GLA),
    );
    let enemy = sys.find_path_ex(
        start,
        goal,
        objects.read(),
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        enemy.is_none(),
        "dozer must not dozerHack an ENEMIES obstacle"
    );
}


/// hq-dtquay: dozerHack admits through enemy CELL_OBSTACLE only when seeker or
/// obstacle is an undetected defector (C++ AIPathfind.cpp:6215 / Object.cpp:1548).
#[test]
fn pathfind_cluster_dozer_defector_obstacle_relationship() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    fn wall_sys() -> PathfindingSystem {
        let mut sys = PathfindingSystem::new(120.0, 80.0);
        for y in 0..8 {
            sys.grid
                .set_cell_type(GridPos::new(5, y), PathfindCellType::Impassable);
        }
        sys
    }
    fn admit_dozer(objects: &mut HostObjectStore, id: u32, team: Team, player: u32) {
        let mut dozer_t = ThingTemplate::new("AmericaDozer");
        dozer_t.add_kind_of(KindOf::Dozer);
        dozer_t.add_kind_of(KindOf::Vehicle);
        let mut dozer = Object::new(dozer_t, ObjectId(id), team);
        dozer.set_position(Vec3::new(20.0, 0.0, 35.0));
        dozer.owner_player_id = Some(player);
        objects.admit(dozer.id, dozer);
    }
    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);

    // Enemy obstacle blocks ordinary dozer.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_none(),
            "enemy obstacle must block non-defector dozer"
        );
    }

    // Seeker undetected defector may pass the same enemy obstacle.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        objects
            .get_mut(&ObjectId(1))
            .unwrap()
            .begin_undetected_defection(0, 600, false);
        assert!(
            objects.get(&ObjectId(1)).unwrap().is_undetected_defector(),
            "seeker must be undetected defector"
        );
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_some(),
            "undetected-defector seeker must dozerHack enemy obstacle"
        );
    }

    // Obstacle undetected defector also grants passage.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        enemy.begin_undetected_defection(0, 600, false);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_some(),
            "undetected-defector obstacle must admit dozerHack"
        );
    }

    // Stale obstacle id (no live object) must not grant passage.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            99,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_none(),
            "missing obstacle object must not admit dozerHack"
        );
    }
}


/// hq-ugt0x: downhill-only is not hardcoded false on the live A* call.

#[test]
fn downhill_only_will_not_step_up_a_sampled_ridge() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(80.0, 40.0);
    let w = sys.grid.width();
    let h = sys.grid.height();
    let mut heights = vec![0.0f32; (w * h) as usize];
    for y in 0..h {
        let idx = (y * w + 3) as usize;
        if let Some(slot) = heights.get_mut(idx) {
            *slot = 20.0;
        }
    }
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::Coarse {
        values: &heights,
        width: w,
        height: h,
        origin: sys.grid.origin(),
        cell_size: sys.grid.grid_size(),
    };
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ski");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(3), Team::USA);
    unit.downhill_only = true;
    unit.loco_appearance = crate::game_logic::LocomotorAppearance::LegsTwo;
    objects.admit(unit.id, unit);
    let from = sys.grid.grid_to_world(GridPos::new(1, 1), &ground_source);
    let to = sys.grid.grid_to_world(GridPos::new(5, 1), &ground_source);
    assert!(
        sys.find_path_ex(
            from,
            to,
            objects.read(),
            false,
            Some(ObjectId(3)),
            &ground_source
        )
        .is_none(),
        "downhill-only must not cross a 20-high ridge"
    );
    objects.get_mut(&ObjectId(3)).unwrap().downhill_only = false;
    assert!(
        sys.find_path_ex(
            from,
            to,
            objects.read(),
            false,
            Some(ObjectId(3)),
            &ground_source
        )
        .is_some(),
        "the same ridge is walkable when downhill-only is off"
    );
}

/// hq-9za5p: findClosestPath walks to a valid neighbor when the goal is blocked.
#[test]
fn find_closest_path_walks_to_valid_cell_when_goal_impassable() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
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
            SURFACE_GROUND,
            false,
            true,
            0.2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("closest path").coords();
    let end = *path.last().expect("end");
    let end_cell = sys.grid.world_to_grid(end);
    assert_ne!(end_cell, goal, "must not stand on the impassable click");
    assert!(
        sys.grid.cell_passable_for(end_cell, SURFACE_GROUND, false),
        "closest dest {end_cell:?} must be a valid destination"
    );
    let d = (end_cell.x - goal.x).abs() + (end_cell.y - goal.y).abs();
    assert!(d <= 2, "should hug the blocked cell, end={end_cell:?}");
}

/// hq-1g4ym: flee cell stays outside both repulsor radii.
#[test]
fn find_safe_path_stays_outside_both_repulsors() {
    let mut sys = PathfindingSystem::new(400.0, 400.0);
    let from = Vec3::new(100.0, 0.0, 100.0);
    let r1 = Vec3::new(100.0, 0.0, 100.0);
    let r2 = Vec3::new(160.0, 0.0, 100.0);
    let radius = 40.0;
    let path = sys
        .find_safe_path_from(
            from,
            r1,
            r2,
            radius,
            SURFACE_GROUND,
            false,
            true,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("safe path").coords();
    let end = *path.last().expect("end");
    let d1 = (end.x - r1.x).hypot(end.z - r1.z);
    let d2 = (end.x - r2.x).hypot(end.z - r2.z);
    assert!(
        d1.min(d2) > radius * 0.9,
        "end {end:?} must leave both radii d1={d1} d2={d2}"
    );
}

/// hq-2ugs5: checkPathCost straight line passes the 1.4*(dx+dy) gate.
#[test]
fn check_path_cost_straight_line_passes_group_gate() {
    let g = open_grid(32, 32);
    let from = Vec3::new(20.0, 0.0, 20.0);
    let to = Vec3::new(80.0, 0.0, 20.0);
    let cost = g.check_path_cost(SURFACE_GROUND, false, from, to);
    let dx = (to.x - from.x).abs();
    let dz = (to.z - from.z).abs();
    assert!(
        cost <= 1.4 * (dx + dz) + 1.0,
        "straight cost {cost} should pass 1.4*(dx+dz)={}",
        1.4 * (dx + dz)
    );
    let bad = g.check_path_cost(SURFACE_GROUND, false, Vec3::new(-100.0, 0.0, -100.0), to);
    assert!(bad >= 0x7fff_0000u32 as f32 * 0.5);
}

/// cnc-hr4z / AIPathfind.cpp:8573-8589: every valid neighbor burns the
/// checkPathCost cell budget, even the already-visited cell behind the head.
#[test]
fn check_path_cost_budget_counts_reexamined_neighbors() {
    let mut g = open_grid(300, 3);
    for x in 0..300 {
        g.set_cell_type(GridPos::new(x, 0), PathfindCellType::Impassable);
        g.set_cell_type(GridPos::new(x, 2), PathfindCellType::Impassable);
    }
    let ground = PathfindingGround::Flat(0.0);
    let from = g.grid_to_world(GridPos::new(1, 1), &ground);
    let near = g.grid_to_world(GridPos::new(200, 1), &ground);
    let far = g.grid_to_world(GridPos::new(280, 1), &ground);

    assert!(
        g.check_path_cost(SURFACE_GROUND, false, from, near) < 0x7fff_0000u32 as f32,
        "the nearer corridor goal is inside the 500-neighbor budget"
    );
    assert_eq!(
        g.check_path_cost(SURFACE_GROUND, false, from, far),
        0x7fff_0000u32 as f32,
        "two valid neighbors per corridor cell exhaust the budget before x=280"
    );
}

/// hq-2ugs5: groupDest cost gate rejects a long detour around a wall.
#[test]
fn adjust_destination_for_group_rejects_long_detour() {
    let mut g = open_grid(24, 24);
    // Wall between group click (4,10) and offset dest (16,10).
    for y in 0..24 {
        g.set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    // Leave a far gap at the top so a path exists but is expensive.
    g.set_cell_type(GridPos::new(10, 22), PathfindCellType::Clear);
    let dest = GridPos::new(16, 10);
    let group = GridPos::new(4, 10);
    let snapped = g.adjust_destination_for_group(
        dest,
        group,
        SURFACE_GROUND,
        false,
        None,
        0,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(cell) = snapped {
        let cost = g.check_path_cost(
            SURFACE_GROUND,
            false,
            g.grid_to_world(
                group,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            ),
            g.grid_to_world(
                cell,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            ),
        );
        let w = g.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let gw = g.grid_to_world(
            group,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let dx = (gw.x - w.x).abs();
        let dz = (gw.z - w.z).abs();
        assert!(
            cost <= 1.4 * (dx + dz) + 1.0 || cell != dest,
            "group adjust must reject the far-side dest or pick a cheap cell, got {cell:?} cost={cost}"
        );
    }
}

/// hq-f4q2o: attack A* walks around a partial wall instead of through it.
#[test]
fn find_attack_path_goes_around_partial_wall() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..12 {
        sys.grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    let objects = HostObjectStore::new();
    let from = Vec3::new(20.0, 0.0, 50.0);
    let victim = Vec3::new(150.0, 0.0, 50.0);
    if let Some(p) = sys.find_attack_firing_position(
        from,
        victim,
        80.0,
        objects.read(),
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ) {
        let crosses = p.coords().windows(2).any(|w| {
            let a = sys.grid.world_to_grid(w[0]);
            let b = sys.grid.world_to_grid(w[1]);
            sys.grid.cell_type(a) == PathfindCellType::Impassable
                || sys.grid.cell_type(b) == PathfindCellType::Impassable
        });
        assert!(
            !crosses,
            "attack A* must not step on Impassable, path={p:?}"
        );
        let end = *p.last().unwrap();
        let dist = (end.x - victim.x).hypot(end.z - victim.z);
        assert!(
            dist <= 80.0 + 15.0,
            "firing cell should be in/near range, end={end:?} dist={dist}"
        );
    }
}

/// Original checkForMovement rejects a fixed ally, but allows a crushable
/// fixed enemy when the receiving mover can crush it.
#[test]
fn seed_line_checks_fixed_occupants_against_the_receiving_mover() {
    use crate::game_logic::pathfinding::movement_footprint::MovementFootprint;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut masks = [0u16; 16];
    masks[0] = (1 << 0) | (1 << 1);
    g.set_player_ally_masks(masks);
    let mut objects = HostObjectStore::new();
    let mut mover_template = ThingTemplate::new("Mover");
    mover_template.add_kind_of(KindOf::Vehicle);
    let mut mover = Object::new(mover_template, ObjectId(1), Team::USA);
    mover.owner_player_id = Some(0);
    mover.crusher_level = 2;
    objects.admit(mover.id, mover);
    for (id, player, team, cell) in [
        (2, 1, Team::China, GridPos::new(8, 8)),
        (3, 2, Team::GLA, GridPos::new(10, 8)),
    ] {
        let mut template = ThingTemplate::new("Occupant");
        template.add_kind_of(KindOf::Vehicle);
        let mut occupant = Object::new(template, ObjectId(id), team);
        let position = g.grid_to_world(cell, &PathfindingGround::Flat(0.0));
        occupant.set_position(position);
        occupant.owner_player_id = Some(player);
        occupant.crushable_level = 1;
        objects.admit(occupant.id, occupant);
        let footprint = g.path_position_footprint(objects.lookup(&ObjectId(id)).unwrap());
        g.update_path_position_cell(&footprint, (-1, -1), position);
        g.update_ground_goal_cell(id, 2.0, false, (-1, -1), position);
    }
    g.update_dynamic_obstacles(objects.read(), &PathfindingGround::Flat(0.0));
    g.bind_query_occupants(objects.read(), Some(ObjectId(1)));
    let footprint = MovementFootprint {
        mover: ObjectId(1),
        start: GridPos::new(4, 4),
        radius: 0,
        center_in_cell: true,
        is_infantry: false,
    };
    assert!(!footprint.line_seed_clear(&g, GridPos::new(8, 8), PathfindLayerEnum::Ground));
    assert!(footprint.line_seed_clear(&g, GridPos::new(10, 8), PathfindLayerEnum::Ground));
    assert!(footprint.line_seed_clear(&g, GridPos::new(4, 4), PathfindLayerEnum::Ground));

    let wide = MovementFootprint { radius: 2, ..footprint };
    let middle = GridPos::new(8, 8);
    assert_eq!(
        wide.cost_and_ally_block(&g, middle, PathfindLayerEnum::Ground),
        Some((3 * COST_DIAGONAL as i32, true)),
    );
    assert_eq!(
        wide.cost_and_ally_block(&g, GridPos::new(1, 8), PathfindLayerEnum::Ground),
        None,
    );
    g.query_ignore_unit_id = 2;
    assert_eq!(
        wide.cost_and_ally_block(&g, middle, PathfindLayerEnum::Ground),
        Some((0, false)),
    );
}

#[test]
fn final_position_stamps_only_after_the_path_is_cleared() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 5.0);
    let mut inf = Object::new(tmpl, ObjectId(7), Team::USA);
    let stand = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_end = g.grid_to_world(
        GridPos::new(12, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let planted = g.grid_to_world(
        GridPos::new(18, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    inf.set_position(stand);
    inf.owner_player_id = Some(0);
    inf.selection_radius = 5.0;
    inf.movement.path = PathRoute::from_coords(vec![stand, path_end]);
    inf.movement.path_cursor = inf.movement.path.cursor_at_ordinal(1);
    inf.final_position = FinalPosition::new(planted, true);
    let old_goal = g.update_ground_goal_cell(inf.id.0, inf.geometry_info().bounding_circle_radius(), false, (-1, -1), path_end);
    objects.admit(inf.id, inf);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_cell = g.cell_for_unit_position(path_end, true);
    let final_cell = g.cell_for_unit_position(planted, true);
    assert_eq!(
        g.occupancy_bits(path_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        7,
        "a live path stamps the path node"
    );
    assert_eq!(
        g.occupancy_bits(final_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        0
    );
    objects.get_mut(&ObjectId(7)).unwrap().movement.clear_path();
    let actor = objects.get(&ObjectId(7)).unwrap();
    g.update_ground_goal_cell(
        actor.id.0,
        actor.geometry_info().bounding_circle_radius(),
        false,
        old_goal,
        actor.final_position.target(),
    );
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.occupancy_bits(final_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        7,
        "an empty path stamps the snapped final cell"
    );
    assert_eq!(
        g.occupancy_bits(path_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        0
    );
}

#[test]
fn aircraft_final_cell_stamps_only_after_the_path_is_cleared() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Raptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    sphere(&mut tmpl, 5.0);
    let mut jet = Object::new(tmpl, ObjectId(8), Team::USA);
    let stand = g.grid_to_world(
        GridPos::new(4, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_end = g.grid_to_world(
        GridPos::new(12, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let planted = g.grid_to_world(
        GridPos::new(18, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    jet.set_position(stand);
    jet.loco_appearance = LocomotorAppearance::Wings;
    jet.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.selection_radius = 5.0;
    jet.movement.path = PathRoute::from_coords(vec![stand, path_end]);
    jet.final_position = FinalPosition::new(planted, true);
    let old_goal = g.update_aircraft_goal_cell(jet.id.0, jet.geometry_info().bounding_circle_radius(), (-1, -1), 0, path_end, true);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_cell = g.cell_for_unit_position(path_end, true);
    let final_cell = g.cell_for_unit_position(planted, true);
    assert_eq!(g.goal_aircraft(path_cell), 8);
    assert_eq!(g.goal_aircraft(final_cell), 0);
    objects.get_mut(&ObjectId(8)).unwrap().movement.clear_path();
    let actor = objects.get(&ObjectId(8)).unwrap();
    g.update_aircraft_goal_cell(
        actor.id.0,
        actor.geometry_info().bounding_circle_radius(),
        old_goal,
        0,
        actor.final_position.target(),
        true,
    );
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(g.goal_aircraft(final_cell), 8);
    assert_eq!(g.goal_aircraft(path_cell), 0);
}

#[test]
fn obstacle_start_quick_path_preserves_surface_combiner_zone_identity() {
    for (barrier, surface) in [
        (PathfindCellType::Water, SURFACE_WATER),
        (PathfindCellType::Cliff, SURFACE_CLIFF),
        (PathfindCellType::Rubble, SURFACE_RUBBLE),
    ] {
        let mut grid = open_grid(8, 5);
        let start = GridPos::new(1, 2);
        grid.set_cell_type(start, PathfindCellType::Obstacle);
        for y in 0..5 {
            grid.set_cell_type(GridPos::new(3, y), barrier);
        }
        grid.rebuild_path_zones();
        let from = grid.grid_to_world(
            start,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let nearby = grid.grid_to_world(
            GridPos::new(2, 2),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let beyond = grid.grid_to_world(
            GridPos::new(6, 2),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            grid.quick_path_exists_for(from, nearby, SURFACE_GROUND),
            "factory obstacle maps into adjacent clear terrain"
        );
        assert!(
            !grid.quick_path_exists_for(from, beyond, SURFACE_GROUND),
            "{barrier:?} still divides ground locomotion"
        );
        assert!(
            grid.quick_path_exists_for(from, beyond, SURFACE_GROUND | surface),
            "{barrier:?} must use the original surface combiner after terrain mapping"
        );
        assert!(
            !grid.quick_path_exists_for(beyond, from, SURFACE_GROUND | surface),
            "blocked building destination remains inadmissible"
        );
    }
}

#[test]
fn obstacle_start_terrain_mapping_never_bridges_an_impassable_wall() {
    let mut grid = open_grid(8, 5);
    grid.set_cell_type(GridPos::new(1, 2), PathfindCellType::Obstacle);
    for y in 0..5 {
        grid.set_cell_type(GridPos::new(3, y), PathfindCellType::Impassable);
    }
    grid.rebuild_path_zones();
    let from = grid.grid_to_world(
        GridPos::new(1, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = grid.grid_to_world(
        GridPos::new(6, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_WATER));
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_CLIFF));
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_RUBBLE));
}

/// Cluster proof for hq-985ts + hq-zjbin + hq-wbbbc2: one pass over
/// clearCellForDiameter, grounded-aircraft UNIT_PRESENT, and human logical extent.
#[test]
fn pathfind_cluster_diameter_aircraft_human_extent() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};

    // hq-985ts — diameter clearance shrinks when an adjacent cell is blocked.
    let mut g = open_grid(16, 16);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2), 2);
    g.set_blocked(GridPos::new(7, 8), true);
    assert_eq!(
        g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2),
        1,
        "blocked neighbor must reduce clearCellForDiameter"
    );

    // hq-zjbin — parked/taxiing aircraft never stamp UNIT_PRESENT.
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut jet = Object::new(tmpl, ObjectId(7), Team::USA);
    jet.object_type = ObjectType::Aircraft;
    jet.loco_appearance = LocomotorAppearance::Wings;
    jet.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.status.airborne_target = false;
    jet.set_position(Vec3::new(55.0, 0.0, 55.0));
    jet.owner_player_id = Some(0);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(
        !g.is_blocked(center),
        "grounded aircraft must not stamp UNIT_PRESENT"
    );

    // hq-wbbbc2 — human adjustDestination stays inside m_logicalExtent.
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid
        .set_logical_extent(GridPos::new(0, 0), GridPos::new(10, 10));
    sys.grid.set_query_is_human(true);
    let outside = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        SURFACE_GROUND,
        false,
        4,
        Some(0),
        0,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(adj) = outside {
        assert!(
            sys.grid.in_logical_extent(adj),
            "human adjust must not land outside m_logicalExtent"
        );
    }
}

/// Cluster proof for hq-8vmd8e (+ su78f overflow): pending max is PATHFIND_QUEUE_LEN-1.
#[test]
fn pathfind_cluster_reserved_slot_capacity_matches_cpp() {
    assert_eq!(
        MAX_PENDING_PATH_REQUESTS, 511,
        "C++ admits while nextSlot != head over a 512-slot ring"
    );
    let mut sys = PathfindingSystem::new(100.0, 100.0);
    let mk = |id: u32| PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::ZERO,
        destination: Vec3::new(id as f32, 0.0, 0.0),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    };
    for i in 1..=MAX_PENDING_PATH_REQUESTS as u32 {
        assert!(sys.queue_path(mk(i)));
    }
    assert!(!sys.queue_path(mk(9000)));
    assert_eq!(sys.pending_path_count(), 511);
}
/// Cluster proof for hq-ofskc + hq-edfif1: exact bridge-layer cell identity and
/// line passability that reads the resolved deck cell, not pinched ground.
#[test]
fn pathfind_cluster_bridge_layer_identity_and_line_passable() {
    use generals_sim::pathfinding::PathfindCellType;
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let mut g = open_grid(20, 12);
    // Seed ground water under a future deck cell.
    g.set_cell_type(GridPos::new(8, 5), PathfindCellType::Water);
    g.set_cell_type(GridPos::new(9, 5), PathfindCellType::Impassable);
    g.stamp_bridge_deck(
        Vec3::new(50.0, 20.0, 40.0),
        Vec3::new(50.0, 20.0, 60.0),
        Vec3::new(150.0, 20.0, 40.0),
        Vec3::new(150.0, 20.0, 60.0),
        false,
        &ground,
    );
    let deck_id = g.first_bridge_layer_id().expect("deck layer");
    let deck = PathfindLayerEnum::from_u32(deck_id as u32);
    assert_ne!(deck, PathfindLayerEnum::Ground);

    let pos = GridPos::new(8, 5);
    let (actual, ty) = g.path_cell_on_layer(pos, deck);
    assert_eq!(actual, deck, "hq-ofskc: deck read must keep exact layer id");
    assert_ne!(
        ty,
        PathfindCellType::Water,
        "hq-ofskc: deck cell must not fall through to seeded ground Water"
    );

    // Missing peer layer falls back to ground Water without inventing Top.
    let missing = PathfindLayerEnum::from_u32(deck_id as u32 + 1);
    let (fb_layer, fb_ty) = g.path_cell_on_layer(pos, missing);
    assert_eq!(fb_layer, PathfindLayerEnum::Ground);
    assert_eq!(fb_ty, PathfindCellType::Water);

    // hq-edfif1: line across deck over impassable ground stays passable on deck layer.
    let ok = g.line_passable_on_layer(
        GridPos::new(5, 5),
        GridPos::new(12, 5),
        SURFACE_GROUND,
        false,
        true,
        None,
        0,
        false,
        deck,
    );
    assert!(
        ok,
        "resolved deck line must clear ground Impassable via layer cells"
    );
}

/// Cluster proof for hq-oapxl1: move-away search identity follows resolved
/// bridge-layer getCell (object layer), not height-picked ground under the deck.
#[test]
fn pathfind_cluster_move_away_uses_resolved_bridge_layer() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let mut sys = PathfindingSystem::new(200.0, 120.0);
    for x in 4..14 {
        for y in 0..12 {
            sys.grid
                .set_cell_type(GridPos::new(x, y), PathfindCellType::Impassable);
        }
    }
    sys.grid.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &ground,
    );
    let deck_id = sys.grid.first_bridge_layer_id().expect("deck");
    let deck = PathfindLayerEnum::from_u32(deck_id as u32);
    let from = Vec3::new(55.0, 0.0, 55.0);
    let cell = sys.grid.world_to_grid(from);
    let (resolved, _) = sys.grid.path_cell_on_layer(cell, deck);
    assert_eq!(resolved, deck);

    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("BridgeMover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(from);
    unit.pathfind_layer = deck_id;
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);

    let avoided = vec![
        Vec3::new(30.0, 0.0, 55.0),
        from,
        Vec3::new(120.0, 0.0, 55.0),
    ];
    let path = sys
        .get_move_away_from_path(&avoided, None, &ground, objects.read(), ObjectId(1), ObjectId(1))
        .expect("deck move-away must search on the bridge layer over impassable ground");
    assert!(path.len() >= 2);
    let dest = *path.last().unwrap();
    let dest_cell = sys.grid.world_to_grid(dest);
    let (dest_layer, _) = sys.grid.path_cell_on_layer(dest_cell, deck);
    assert_eq!(
        dest_layer, deck,
        "yield dest must stay resolved on the deck, not fall to impassable ground"
    );
}

/// Cluster proof for hq-bmxm81 (+ even-footprint half-cell shift used by move-away):
/// C++ AIPathfind.cpp:10199-10231 shifts start index X by one cell for even diameters.
#[test]
fn pathfind_cluster_move_away_even_footprint_start_shift() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let cell = 10.0;
    let (radius, center_in_cell) = PathfindingGrid::radius_and_center(8.0, cell);
    assert_eq!(radius, 1);
    assert!(
        !center_in_cell,
        "8wu radius snaps to even 2-cell diameter (centerInCell false)"
    );

    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = Vec3::new(55.0, 0.0, 55.0);
    let physical = sys.grid.world_to_grid(from);
    let mut shifted = from;
    shifted.x += cell * 0.5;
    shifted.x += cell * 0.5; // matches get_move_away_from_path
    let start_index = sys.grid.world_to_grid(shifted);
    assert_ne!(
        physical.x, start_index.x,
        "even footprint must move the search index by a full cell in X"
    );

    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("EvenCrusader");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(from);
    unit.selection_radius = 8.0;
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);
    let avoided = vec![
        Vec3::new(10.0, 0.0, 55.0),
        from,
        Vec3::new(150.0, 0.0, 55.0),
    ];
    let path = sys
        .get_move_away_from_path(
            &avoided,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            objects.read(),
            ObjectId(1),
            ObjectId(1),
        )
        .expect("even-footprint move-away must still yield");
    assert!(path.len() >= 2);
}

#[test]
fn snap_goal_uses_receiving_object_not_previous_query() {
    use crate::game_logic::{GameLogic, Player, Team};

    let start = Vec3::new(25.0, 0.0, 25.0);
    let goal = Vec3::new(85.0, 0.0, 85.0);
    let make_world = || {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([(
            "SnapReceiver.ini".into(),
            "Object SnapReceiver\n KindOf = SELECTABLE INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into(),
        )]).unwrap();
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        let mover = world.create_object_for_player("SnapReceiver", 1, start).unwrap();
        let other = world.create_object_for_player("SnapReceiver", 1, start).unwrap();
        let mut sys = PathfindingSystem::new(160.0, 160.0);
        sys.grid.update_ground_goal_cell(other.0, 0.0, false, (-1, -1), goal);
        (world, sys, mover, other)
    };
    let (mut world, mut sys, mover, other) = make_world();
    let (mut peer, mut peer_sys, peer_mover, peer_other) = make_world();
    assert_eq!((mover, other), (peer_mover, peer_other));
    peer.host_object_mut(peer_mover).unwrap().ignored_obstacle_id = Some(peer_other);
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let snap = |sys: &PathfindingSystem, world: &GameLogic| {
        let obj = world.host_object(mover).unwrap();
        sys.snap_closest_goal_position_with_receiver(
            goal, SURFACE_GROUND, false, 0.0, &ground, Some((obj, world.host_objects())),
        )
    };
    sys.seeker_id = Some(other);
    let blocked = snap(&sys, &world);
    assert_ne!(sys.grid.world_to_grid(blocked), sys.grid.world_to_grid(goal));
    peer_sys.seeker_id = Some(other);
    assert_eq!(peer_sys.grid.world_to_grid(snap(&peer_sys, &peer)), peer_sys.grid.world_to_grid(goal));
    assert_eq!(snap(&sys, &world), blocked);
    world.host_object_mut(mover).unwrap().ignored_obstacle_id = Some(other);
    sys.seeker_id = None;
    assert_eq!(sys.grid.world_to_grid(snap(&sys, &world)), sys.grid.world_to_grid(goal));
    peer.host_object_mut(peer_mover).unwrap().ignored_obstacle_id = None;
    assert_eq!(snap(&peer_sys, &peer), blocked);
}

#[test]
fn move_allies_visits_each_idle_ally_once_in_reverse_waypoint_order() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let sys = PathfindingSystem::new(300., 200.);
    let mut objects = HostObjectStore::new();
    let point = |x| Vec3::new(x, 0., 20.);
    for (id, x) in [(1, 10.), (2, 75.), (3, 155.), (4, 75.), (5, 10.)] {
        let mut template = ThingTemplate::new("TestVehicle");
        template.add_kind_of(KindOf::Vehicle);
        let mut vehicle = Object::new(template, ObjectId(id), Team::USA);
        vehicle.set_position(point(x));
        objects.admit(vehicle.id, vehicle);
    }
    let route = [point(10.), point(75.), point(155.), point(75.)];
    let mut expected = sys.allies_to_nudge_off_path(ObjectId(1), &[route[0], route[1]], objects.read());
    assert_eq!(expected.len(), 2);
    expected.push(ObjectId(3));
    assert_eq!(sys.allies_to_nudge_off_path(ObjectId(1), &route, objects.read()), expected);
}

/// hq-c2: a distant bridge must not defeat the occupied-goal early-out.
/// C++ ground pathing cannot step onto a layer nowhere near the goal, so a
/// fixed enemy on the goal cell rejects the search before any cell expansion.
#[test]
fn occupied_goal_with_distant_bridge_rejects_before_allocating_cells() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let start = Vec3::new(50.0, 0.0, 50.0);
    let goal = Vec3::new(100.0, 0.0, 100.0);
    let ground = PathfindingGround::Flat(0.0);
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Mover", false));
    world.add_player(Player::new(1, Team::GLA, "Occupant", false));
    let mut mover_template = ThingTemplate::new("EarlyOutMover");
    mover_template.add_kind_of(KindOf::Infantry).set_health(100.0);
    sphere(&mut mover_template, 2.0);
    world.templates.insert("EarlyOutMover".into(), mover_template);
    let mut blocker_template = ThingTemplate::new("EarlyOutBlocker");
    blocker_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    sphere(&mut blocker_template, 2.0);
    world.templates.insert("EarlyOutBlocker".into(), blocker_template);
    let mover = world.create_object_for_player("EarlyOutMover", 0, start).unwrap();
    let blocker = world.create_object_for_player("EarlyOutBlocker", 1, goal).unwrap();

    let mut finder = PathfindingSystem::new(400.0, 400.0);
    // Bridge deck far in the opposite corner of the map.
    finder.grid.stamp_bridge_deck(
        Vec3::new(300.0, 20.0, 300.0),
        Vec3::new(300.0, 20.0, 320.0),
        Vec3::new(380.0, 20.0, 300.0),
        Vec3::new(380.0, 20.0, 320.0),
        false,
        &ground,
    );
    finder.grid.rebuild_path_zones();
    stamp_position(&mut finder.grid, world.host_object(blocker).unwrap());
    finder.set_adjust_goal(false);
    finder.note_logic_frame(17);

    let route = finder.find_path_ex_surfaces(
        start,
        goal,
        world.host_objects(),
        false,
        SURFACE_GROUND,
        false,
        Some(mover),
        &ground,
    );
    // C++ doPathfind retries computePath after adjustToPossibleDestination
    // moves off the occupied cell, so the outer call can still produce a
    // route. The early-out proof is in the budget: the rejected first search
    // allocates zero cells and the adjusted neighbor retry costs only a
    // handful — a full-map flood on this 40x40 grid would examine ~1600.
    assert!(
        finder.cumulative_cells_allocated() < 100,
        "distant bridge must not defeat the occupied-goal early-out: {} cells allocated",
        finder.cumulative_cells_allocated()
    );
    if let Some(route) = route {
        assert!(
            route.nodes().last().is_some_and(|node| node.position != goal),
            "the path must not end on the enemy-occupied cell"
        );
    }
}

