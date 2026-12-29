use super::*;
use crate::game_logic::pathfinding::{DestinationRules, PathQuery, Traversal};

/// hq-bw35t: attack / requestPath must not fail-open through sealed walls.
#[test]
fn attack_and_request_path_fail_closed_through_walls() {
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..20 {
        sys.grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    let objects = HostObjectStore::new();
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);
    let crosses_wall = |system: &PathfindingSystem, path: &[Vec3]| {
        path.windows(2).any(|w| {
            let a = system.grid.world_to_grid(w[0]);
            let b = system.grid.world_to_grid(w[1]);
            (a.x - 10) * (b.x - 10) <= 0 && (a.x != 10 || b.x != 10)
                || system.grid.cell_type(a) == PathfindCellType::Impassable
                || system.grid.cell_type(b) == PathfindCellType::Impassable
        })
    };
    if let Some(p) = sys.find_path_ex_surfaces(
        from,
        to,
        PathQuery::new(objects.read(), None, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, false),
    ) {
        assert!(
            !crosses_wall(&sys, &p.coords()),
            "A* must not walk Impassable, path={p:?}"
        );
    }
    if let Some(p) = sys.find_attack_firing_position(
        from,
        to,
        50.0,
        PathQuery::new(objects.read(), None, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
    ) {
        assert!(
            !crosses_wall(&sys, &p.coords()),
            "findAttackPath must not install a through-wall march, path={p:?}"
        );
        assert!(
            !(p.coords().len() == 2 && (p.coords()[1] - to).length() < 1.0),
            "must not fail-open start→goal through the wall"
        );
    }

    let mut logic = GameLogic::new();
    // GameLogic grids are centered at (-w/2,-h/2): derive the wall column from
    // the LIVE grid so it truly separates start and goal cells.
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        let wx = (start_cell.x + goal_cell.x) / 2;
        assert!(
            start_cell.x < wx && wx < goal_cell.x,
            "wall column {wx} must sit between start cell {start_cell:?} and goal cell {goal_cell:?}"
        );
        wx
    };
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
    }
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let id = ObjectId(7);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.set_position(from);
    logic.objects.admit(id, unit);
    let ok = logic.request_object_path(id, to);
    let unit = logic.objects.get(&id).expect("unit");
    if ok {
        let path = unit.movement.path.coords();
        let through = path.windows(2).any(|w| {
            let a = logic.pathfinding_system.grid.world_to_grid(w[0]);
            let b = logic.pathfinding_system.grid.world_to_grid(w[1]);
            (a.x - wall_x) * (b.x - wall_x) <= 0 && (a.x != wall_x || b.x != wall_x)
                || logic.pathfinding_system.grid.cell_type(a) == PathfindCellType::Impassable
                || logic.pathfinding_system.grid.cell_type(b) == PathfindCellType::Impassable
        });
        assert!(
            !through,
            "requestPath must not march through the wall: {path:?}"
        );
    }
}

/// A loaded map snaps a disconnected click to the reachable source zone.
#[test]
fn blocked_route_does_not_walk_the_click() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);
    let id = logic
        .create_object("Ranger", Team::USA, from)
        .expect("ranger");
    let scatter = logic
        .create_object("Ranger", Team::USA, from)
        .expect("scatter");
    let tight = logic
        .create_object("Ranger", Team::USA, from)
        .expect("tighten");
    let stun = logic
        .create_object("Ranger", Team::USA, from)
        .expect("stun");
    // These orders exercise ground Pathfinder requests, which in CPP require
    // an AIUpdate with a live ground locomotor before updateGoal can stamp.
    for unit_id in [id, scatter, tight, stun] {
        if let Some(unit) = logic.host_object_mut(unit_id) {
            unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
            unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        }
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        let wx = (start_cell.x + goal_cell.x) / 2;
        assert!(start_cell.x < wx && wx < goal_cell.x);
        wx
    };
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
    }
    logic.force_map_loaded_for_path_test(true);
    if let Some(unit) = logic.host_object_mut(stun) {
        unit.motion.shock.stun_frames = 20;
    }
    assert!(logic.unit_command_move_to_moving(stun, to));
    {
        let unit = logic.host_object(stun).expect("stun");
        assert_eq!(unit.motion.navigation.pending_move, Some(to));
        assert!(unit.movement.target_position.is_none());
        assert!(unit.movement.path.is_empty());
    }
    assert!(logic.unit_command_move_to(id, to));
    assert!(logic.unit_command_move_to_moving(scatter, to));
    assert!(logic.unit_command_tighten_to(tight, to));
    for _ in 0..4 {
        let _ = logic.process_pathfind_queue();
    }
    for unit_id in [id, scatter, tight] {
        let unit = logic.host_object(unit_id).expect("mover");
        assert!(!unit.motion.navigation.waiting_for_path);
        // CPP adjustDestination searches outward from a disconnected click
        // until it finds a valid cell in the mover's source zone. The path may
        // therefore end at the near side of this wall, but never cross it.
        let cells: Vec<_> = unit
            .movement
            .path
            .iter()
            .map(|point| logic.pathfinding_system.grid.world_to_grid(*point))
            .collect();
        assert!(
            !cells.is_empty(),
            "same-zone adjusted path should be installed"
        );
        assert!(
            cells.iter().all(|cell| cell.x < wall_x),
            "snapped goal/path must stay in the source zone before wall x={wall_x}: {cells:?}"
        );
        assert!(unit.movement.target_position.is_some());
    }
    if let Some(unit) = logic.host_object_mut(stun) {
        unit.motion.shock.stun_frames = 0;
    }
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(stun).expect("stun");
        assert!(unit.motion.navigation.pending_move.is_none());
        assert!(unit.motion.navigation.waiting_for_path);
        assert!(unit.movement.target_position.is_none());
    }
    let _ = logic.process_pathfind_queue();
    {
        let unit = logic.host_object(stun).expect("stun");
        let cells: Vec<_> = unit
            .movement
            .path
            .iter()
            .map(|point| logic.pathfinding_system.grid.world_to_grid(*point))
            .collect();
        assert!(
            !cells.is_empty(),
            "stun release should find a source-zone route"
        );
        assert!(
            cells.iter().all(|cell| cell.x < wall_x),
            "stun release must not route through wall x={wall_x}: {cells:?}"
        );
        assert!(unit.movement.target_position.is_some());
    }
    let packed = logic
        .create_object("Ranger", Team::USA, from)
        .expect("packed");
    let near = Vec3::new(from.x + 20.0, 0.0, from.z);
    if let Some(unit) = logic.host_object_mut(packed) {
        unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        unit.squad.deploy_style = Some(crate::game_logic::host_deploy_style::HostDeployStyleData {
            state: crate::game_logic::host_deploy_style::HostDeployStyleState::ReadyToAttack,
            ready_frame: 0,
            pack_frames: 2,
            unpack_frames: 2,
            turrets_must_center_before_packing: false,
        });
        unit.set_deployed(
            true,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.unit_command_move_to_moving(packed, near));
    logic.timing.frame = 0;
    let _ = logic.reissue_pending_moves();
    let pack_ready_frame = {
        let unit = logic.host_object(packed).expect("packed");
        assert_eq!(unit.motion.navigation.pending_move, Some(near));
        assert!(!unit.motion.navigation.waiting_for_path);
        assert!(unit.movement.path.is_empty());
        assert!(unit.movement.target_position.is_none());
        let ds = unit.squad.deploy_style.as_ref().expect("deploy style");
        assert_eq!(
            ds.state,
            crate::game_logic::host_deploy_style::HostDeployStyleState::Undeploying
        );
        assert!(ds.ready_frame > logic.timing.frame);
        ds.ready_frame
    };
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(packed).expect("still packing");
        let ds = unit.squad.deploy_style.as_ref().expect("deploy style");
        assert_eq!(
            ds.state,
            crate::game_logic::host_deploy_style::HostDeployStyleState::Undeploying
        );
        assert_eq!(ds.ready_frame, pack_ready_frame);
        assert_eq!(unit.motion.navigation.pending_move, Some(near));
        assert!(!unit.motion.navigation.waiting_for_path);
        assert!(unit.movement.path.is_empty());
    }
    let pack_done = 2u32;
    logic.timing.frame = pack_done;
    if let Some(unit) = logic.host_object_mut(packed) {
        if let Some(ds) = unit.squad.deploy_style.as_mut() {
            let (_attack, ready) = ds.tick(pack_done);
            assert!(ready);
        }
    }
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(packed).expect("ready");
        assert!(unit.motion.navigation.pending_move.is_none());
        assert!(unit.motion.navigation.waiting_for_path);
        assert!(unit.movement.target_position.is_none());
    }
}

/// C++ locomotors need the RUBBLE surface even when the mover is a crusher.
#[test]
fn assign_unit_path_rubble_capable_crusher_walks_rubble() {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(false);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let goal = Vec3::new(80.0, 0.0, 10.0);
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    let goal_cell = logic.pathfinding_system.grid.world_to_grid(goal);
    let wall_x = (start_cell.x + goal_cell.x) / 2;
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Rubble);
    }
    let mut tmpl = ThingTemplate::new("Overlord");
    tmpl.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("Overlord".into(), tmpl);
    let id = logic
        .create_object("Overlord", Team::USA, start)
        .expect("overlord");
    if let Some(u) = logic.host_object_mut(id) {
        u.motion.collision.crusher_level = 2;
        u.motion.locomotor.locomotor_surfaces = SURFACE_GROUND | SURFACE_RUBBLE;
        u.movement.max_speed = 20.0;
    }
    assert!(
        logic.assign_unit_path_for_test(id, goal, &[]),
        "crusher assign_unit_path must path CELL_RUBBLE"
    );
    let unit = logic.host_object(id).expect("unit");
    assert!(
        unit.movement.path.len() >= 2,
        "crusher must receive a live A* path, got {:?}",
        unit.movement.path
    );
}

/// hq-8q7gp: adjustDestination refuses uncrushable parked occupants.
#[test]
fn adjust_destination_refuses_enemy_fixed_occupant() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let dest = GridPos::new(8, 8);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("CivilianCar");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut car = Object::new(tmpl, ObjectId(9), Team::GLA);
    car.set_position(g.grid_to_world(
        dest,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    car.motion.collision.crushable_level = 1;
    car.owner_player_id = Some(1);
    objects.admit(car.id, car);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    // C++ checkDestination asks the moving object canCrushOrSquish (AIPathfind.cpp:4949-4953).
    for (id, crusher_level) in [(50, 0), (51, 2)] {
        let mut seeker = Object::new(ThingTemplate::new("Seeker"), ObjectId(id), Team::USA);
        seeker.owner_player_id = Some(0);
        seeker.motion.collision.crusher_level = crusher_level;
        objects.admit(seeker.id, seeker);
    }
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    let snapped = g
        .adjust_destination_ex(
            dest,
            DestinationRules { surfaces: SURFACE_GROUND, is_crusher: false, seeker_player: Some(0), crusher_level: 0 },
            64,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("neighbor");
    assert_ne!(snapped, dest, "must not accept the occupied cell");
    assert!(
        !g.has_blocking_fixed_occupant(snapped, 0),
        "spiral must land off the parked car"
    );
    g.bind_query_occupants(objects.read(), Some(ObjectId(51)));
    let crushed = g
        .adjust_destination_ex(
            dest,
            DestinationRules { surfaces: SURFACE_GROUND, is_crusher: true, seeker_player: Some(0), crusher_level: 2 },
            64,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("crusher");
    assert_eq!(crushed, dest, "crusher may occupy the crushable car cell");
}

/// hq-9erk0: rally uses structure-aware zones, not ForUI terrain zones.
#[test]
fn rally_gate_rejects_structure_enclosed_courtyard() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        g.set_cell_type(GridPos::new(6, y), PathfindCellType::Obstacle);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(2, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        g.quick_path_exists_for_ui(from, to, SURFACE_GROUND),
        "ForUI ignores structure obstacles"
    );
    assert!(
        !g.quick_path_exists(from, to),
        "clientSafeQuickDoesPathExist must split on Obstacle"
    );
}

/// hq-c88bl: rubble husks stamp CELL_RUBBLE, not Clear / Obstacle.
#[test]
fn destroyed_building_stamps_rubble_not_clear() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaWarFactory");
    tmpl.add_kind_of(KindOf::Structure);
    let mut factory = Object::new(tmpl, ObjectId(3), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.display.selection_radius = 20.0;
    factory.active_body_ledger.body_damage_state = BodyDamageType::Rubble;
    factory.status.death.keep_as_rubble = true;
    factory.status.effectively_dead = true;
    factory.active_body_ledger.health.current = 0.0;
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cell = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert_eq!(sys.grid.cell_type(cell), PathfindCellType::Rubble);
    assert_ne!(
        sys.grid.path_zone(cell),
        0,
        "rubble husk must get a real zone"
    );
    let nearby = sys.grid.world_to_grid(Vec3::new(20.0, 0.0, 20.0));
    assert_ne!(
        sys.grid.path_zone(cell),
        sys.grid.path_zone(nearby),
        "rubble husk must not merge into Clear ground"
    );
    assert!(
        !sys.grid.cell_passable_for(cell, SURFACE_GROUND, false),
        "infantry cannot walk rubble at full ground surfaces"
    );
    assert!(
        !sys.grid.cell_passable_for(cell, SURFACE_GROUND, true),
        "a crusher still needs the rubble surface"
    );
    assert!(
        sys.grid
            .cell_passable_for(cell, SURFACE_GROUND | SURFACE_RUBBLE, true),
        "rubble-capable locomotors can walk rubble"
    );
}

/// hq-2f8q0 revisited against AIPathfind.cpp:953-993: with no passable goal
/// an on-path unit (k == 0) still advances alongPathDist to the segment end,
/// so C++ Path::computePointOnPath returns the next node even when a wall
/// blocks the straight line (the path itself, not the lead, routes around).
#[test]
fn cpop_blocked_on_path_lead_heads_for_next_node_like_cpp() {
    let mut g = open_grid(16, 16);
    for y in 0..16 {
        g.set_cell_type(GridPos::new(8, y), PathfindCellType::Obstacle);
    }
    let a = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let b = g.grid_to_world(
        GridPos::new(14, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let pos = g.grid_to_world(
        GridPos::new(4, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let lead =
        PathfindingSystem::compute_point_on_path_ex(pos, &[a, b], Some(&g), SURFACE_GROUND, false);
    assert_eq!(lead, b, "C++ !gotPos with k == 0 targets the next node");
    let blind = PathfindingSystem::compute_point_on_path(pos, &[a, b]);
    let blind_cell = g.world_to_grid(blind);
    assert!(
        blind_cell.x >= 8,
        "ungated geometric lead still crosses the wall (control)"
    );
}

/// hq-5g9m3: C++ always tries lead; offset of 2 cells must still cut to next.
#[test]
fn cpop_leads_when_two_cells_off_clear_path() {
    let g = open_grid(16, 16);
    let a = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let b = g.grid_to_world(
        GridPos::new(14, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    // Two cells off the polyline (C++ k = 2/3, still tries next node).
    let pos = g.grid_to_world(
        GridPos::new(4, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let lead =
        PathfindingSystem::compute_point_on_path_ex(pos, &[a, b], Some(&g), SURFACE_GROUND, false);
    let lead_cell = g.world_to_grid(lead);
    assert!(
        lead_cell.x >= 12,
        "clear line must lead to next node, lead={lead:?} cell={lead_cell:?}"
    );
}

/// hq-csg1b: pinched cells on a straight A* jog still collapse.
#[test]
fn optimize_collapses_pinched_collinear_jog() {
    let mut g = open_grid(12, 8);
    for x in 3..9 {
        g.set_pinched(GridPos::new(x, 4), true);
    }
    let raw: Vec<Vec3> = (2..=10)
        .map(|x| {
            g.grid_to_world(
                GridPos::new(x, 4),
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            )
        })
        .collect();
    let opt = g.optimize_ground_path_ex(
        &raw,
        Traversal::new(SURFACE_GROUND, false),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        opt.len() <= 2,
        "straight pinched jog must collapse, got {opt:?}"
    );
}
