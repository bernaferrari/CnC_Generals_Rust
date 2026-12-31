//! Host movement regression fixtures — ground march and physics.
use super::*;
use crate::game_logic::pathfinding::PathGoals;

#[test]
fn short_ground_orders_stop_at_the_click_in_both_path_queues() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.override_world_size(1000., 1000.);
    let id = ObjectId(9001);
    let start = Vec3::new(321., 0., 321.);
    let goal = Vec3::new(319., 0., 319.);
    let mut unit = ranger_at(id.0, start);
    unit.motion.navigation.is_final_goal = true;
    let surfaces = unit.motion.locomotor.locomotor_surfaces;
    world.objects.insert(id, unit);
    let (queued, _) = world
        .compute_assigned_unit_path(
            id,
            start,
            PathGoals {
                destination: goal,
                waypoints: &[],
                adjust_snapshot: None,
            },
            false,
            surfaces,
            false,
        )
        .expect("open diagonal");
    assert_eq!(queued.last(), Some(&goal));

    world.move_object_with_pathfinding_for_test(id, goal, None);
    assert_eq!(world.objects[&id].movement.path.last(), Some(&goal));
    for _ in 0..60 {
        world.update_movement_for_test(&[id], 1. / 30.);
    }
    let end = world.objects[&id].get_position();
    assert!(end.distance(goal) < start.distance(goal), "walked past the click to {end:?}");
}

#[test]
fn moving_within_a_cell_from_its_center_still_has_an_active_leg() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.override_world_size(1000., 1000.);
    let id = ObjectId(9001);
    let start = Vec3::new(315., 0., 315.);
    let goal = Vec3::new(319., 0., 319.);
    let mut unit = ranger_at(id.0, start);
    unit.motion.navigation.is_final_goal = true;
    let surfaces = unit.motion.locomotor.locomotor_surfaces;
    world.objects.insert(id, unit);
    let (route, ground) = world
        .compute_assigned_unit_path(
            id,
            start,
            PathGoals {
                destination: goal,
                waypoints: &[],
                adjust_snapshot: None,
            },
            false,
            surfaces,
            false,
        )
        .expect("open ground");
    assert_eq!(route.coords(), [start, goal]);
    assert!(world.apply_computed_unit_path(id, start, goal, route, ground));
    assert_eq!(world.objects[&id].movement.target_position, Some(goal));
}

#[test]
fn shifting_an_endpoint_inside_its_cell_cannot_cut_a_riverbank() {
    use generals_sim::pathfinding::{PathfindCellType, SURFACE_GROUND, SURFACE_WATER};
    let mut grid = PathfindingGrid::new(400., 400., 10.);
    let from = Vec3::new(105., 0., 105.);
    let center = Vec3::new(125., 0., 115.);
    let corner = Vec3::new(129., 0., 111.);
    grid.set_cell_type(grid.world_to_grid(Vec3::new(125., 0., 105.)), PathfindCellType::Water);
    assert!(grid.ground_leg_clear(from, center, SURFACE_GROUND, false));
    assert!(!grid.ground_leg_clear(from, corner, SURFACE_GROUND, false));
    assert!(grid.ground_leg_clear(from, corner, SURFACE_GROUND | SURFACE_WATER, false));
}

#[test]
fn exact_parking_never_undoes_a_reroute_or_cuts_a_sealed_corner() {
    use crate::game_logic::pathfinding::PathRoute;
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.override_world_size(1000., 1000.);
    let start = Vec3::new(105., 0., 105.);
    let approved = Vec3::new(115., 0., 115.);
    let id = ObjectId(9001);
    let mut unit = ranger_at(id.0, start);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    unit.set_ultra_accurate(true);
    let surfaces = unit.motion.locomotor.locomotor_surfaces;
    world.objects.insert(id, unit);
    let mut path = PathRoute::from_coords(vec![start, approved]);
    let adjacent = approved + Vec3::X * 10.;
    world.refine_ground_goal(id, &mut path, adjacent, surfaces);
    assert_eq!(path.last(), Some(&approved));
    let grid = &mut world.pathfinding_system.grid;
    for corner in [start + Vec3::X * 10., start + Vec3::Z * 10.] {
        grid.set_cell_obstacle(grid.world_to_grid(corner), false, false);
    }
    world.refine_ground_goal(id, &mut path, approved + Vec3::new(1., 0., 1.), surfaces);
    assert_eq!(path.last(), Some(&approved));
    assert!(world.apply_computed_unit_path(id, start, adjacent, path, true));
    let movement = &world.objects[&id].movement;
    assert_eq!(movement.path.last(), Some(&approved));
    assert_eq!(movement.target_position, Some(approved));
}

/// C++ computePath can retain a findClosestPath prefix after findPath fails
/// (AIUpdate.cpp:1692-1701). It must never install a direct target through
/// the sealed wall, including the former `distance < 20` skip.
#[test]
fn blocked_astar_does_not_install_direct_through_obstacle_move() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9002);
    let mut unit = ranger_at(9002, Vec3::ZERO);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    // Admit the actual footprint before sealing its neighboring column.
    // Even diameters use C++ worldToCell's half-cell shift; a raw point
    // can otherwise round from the asserted clear cell into the wall.
    let start = admitted_cell_position(&logic, &unit, Vec3::new(100.0, 0.0, 100.0));
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    unit.set_position(start);
    // distance 19.5 < 20: pre-fix skipped A* and marched through the wall.
    let goal = start + Vec3::new(19.5, 0.0, 0.0);
    let goal_cell = logic.pathfinding_system.grid.world_to_grid(goal);
    assert_ne!(start_cell, goal_cell, "short move must span two cells");
    let wall_x = if start_cell.x < goal_cell.x {
        start_cell.x + 1
    } else {
        start_cell.x - 1
    };
    assert!(
        wall_x < goal_cell.x,
        "goal must be beyond the sealed column"
    );
    seal_column(&mut logic, wall_x);
    assert!(
        ({
            let ground_source = PathfindingGround::Flat(0.0);
            logic
                .pathfinding_system
                .find_path(start, goal, logic.objects.read(), &ground_source)
        })
        .is_none(),
        "sealed wall must make A* fail"
    );

    logic.objects.insert(id, unit);
    logic.move_object_with_pathfinding_for_test(id, goal, None);

    let obj = logic.objects.get(&id).expect("unit");
    assert_reachable_side_of_wall(&logic, obj, wall_x);
    assert_eq!(obj.get_position(), start);
}

/// Same closest-path/no-crossing contract beyond the old 20-unit skip.
#[test]
fn blocked_astar_long_range_does_not_fail_open() {
    let mut logic = GameLogic::new();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let goal = Vec3::new(100.0, 0.0, 0.0);
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    let goal_cell = logic.pathfinding_system.grid.world_to_grid(goal);
    let wall_x = (start_cell.x + goal_cell.x) / 2;
    seal_column(&mut logic, wall_x);
    assert!(
        ({
            let ground_source = PathfindingGround::Flat(0.0);
            logic
                .pathfinding_system
                .find_path(start, goal, logic.objects.read(), &ground_source)
        })
        .is_none()
    );

    let id = ObjectId(9003);
    let mut unit = ranger_at(9003, start);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    logic.objects.insert(id, unit);
    logic.move_object_with_pathfinding_for_test(id, goal, None);

    let obj = logic.objects.get(&id).expect("unit");
    assert_reachable_side_of_wall(&logic, obj, wall_x);
    assert_eq!(obj.get_position(), start);
}

#[test]
fn open_field_path_still_installs_waypoints() {
    let mut logic = GameLogic::new();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let goal = Vec3::new(80.0, 0.0, 0.0);
    let id = ObjectId(9004);
    logic.objects.insert(id, ranger_at(9004, start));
    logic.move_object_with_pathfinding_for_test(id, goal, None);
    let obj = logic.objects.get(&id).expect("unit");
    assert!(
        obj.movement.path.len() >= 2,
        "open field must still get an A* path"
    );
    assert!(obj.movement.target_position.is_some());
    assert!(obj.status.moving);
}

/// C++ Pathfinder::validMovementTerrain uses locomotor surfaces
/// (AIPathfind.cpp:4779-4782). Water is WATER|AIR only, so a ground
/// infantry right-click must stay on the reachable side of a water wall
/// while an amphibious unit with SURFACE_WATER succeeds.
#[test]
fn right_click_move_uses_unit_locomotor_surfaces() {
    use crate::game_logic::{LOCO_SURFACE_GROUND, LOCO_SURFACE_WATER};
    use generals_sim::pathfinding::PathfindCellType;
    let mut logic = GameLogic::new();
    let start = Vec3::new(10.0, 0.0, 10.0);
    let goal = Vec3::new(80.0, 0.0, 10.0);
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    let goal_cell = logic.pathfinding_system.grid.world_to_grid(goal);
    let wall_x = (start_cell.x + goal_cell.x) / 2;
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Water);
    }

    let ground_id = ObjectId(9101);
    let mut ranger = ranger_at(9101, start);
    ranger.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_GROUND;
    logic.objects.insert(ground_id, ranger);
    logic.move_object_with_pathfinding_for_test(ground_id, goal, None);
    let ground = logic.objects.get(&ground_id).expect("ranger");
    assert_reachable_side_of_wall(&logic, ground, wall_x);

    let amph_id = ObjectId(9102);
    let mut tmpl = ThingTemplate::new("AmphibHover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut hover = Object::new(tmpl, amph_id, Team::USA);
    hover.set_position(start);
    hover.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_GROUND | LOCO_SURFACE_WATER;
    logic.objects.insert(amph_id, hover);
    logic.move_object_with_pathfinding_for_test(amph_id, goal, None);
    let hover = logic.objects.get(&amph_id).expect("hover");
    assert!(
        hover.movement.path.len() >= 2,
        "amphibious locomotor must path WATER cells (AIPathfind.cpp:4750)"
    );
    assert!(hover.movement.target_position.is_some());
}

/// C++ `validMovementPosition` requires the RUBBLE locomotor surface even
/// for crushers; a rubble-capable unit can cross where ground-only units cannot.
#[test]
fn rubble_capable_unit_paths_rubble_that_blocks_ground_only_unit() {
    use crate::game_logic::LOCO_SURFACE_GROUND;
    use crate::game_logic::object::LOCO_SURFACE_RUBBLE;
    use generals_sim::pathfinding::PathfindCellType;
    let mut logic = GameLogic::new();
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

    let inf_id = ObjectId(9201);
    let mut ranger = ranger_at(9201, start);
    ranger.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_GROUND;
    ranger.motion.collision.crusher_level = 0;
    logic.objects.insert(inf_id, ranger);
    logic.move_object_with_pathfinding_for_test(inf_id, goal, None);
    let inf = logic.objects.get(&inf_id).expect("ranger");
    assert_reachable_side_of_wall(&logic, inf, wall_x);

    let tank_id = ObjectId(9202);
    let mut tmpl = ThingTemplate::new("Overlord");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tmpl, tank_id, Team::USA);
    tank.set_position(start);
    tank.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_GROUND | LOCO_SURFACE_RUBBLE;
    tank.motion.collision.crusher_level = 1;
    logic.objects.insert(tank_id, tank);
    logic.move_object_with_pathfinding_for_test(tank_id, goal, None);
    let tank = logic.objects.get(&tank_id).expect("overlord");
    assert!(
        tank.movement.path.len() >= 2,
        "a rubble-capable locomotor must path through CELL_RUBBLE"
    );
    assert!(tank.movement.target_position.is_some());
}

#[test]
fn live_march_turns_at_turn_rate_not_snap() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9010);
    let mut unit = ranger_at(9010, Vec3::ZERO);
    unit.set_orientation(0.0);
    unit.movement.turn_rate = 1.0; // rad/sec
    unit.movement.max_speed = 10.0;
    unit.movement.acceleration = 100.0;
    unit.movement.target_position = Some(Vec3::new(0.0, 0.0, 20.0));
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("unit");
    let yaw = obj.get_orientation();
    assert!(
        yaw.abs() > 1e-3 && yaw.abs() < 0.2,
        "must rotate a fraction of a right-angle per frame, yaw={yaw}"
    );
}

/// C++ `Pathfinder::worldToGrid` uses `REAL_TO_INT` truncate-toward-zero
/// (AIPathfind.h:856-858, BaseType.h:213). Host must not round.
#[test]
fn host_world_to_grid_truncates_like_cpp_real_to_int() {
    let g = PathfindingGrid::new(200.0, 200.0, 10.0);
    assert_eq!(
        g.world_to_grid(Vec3::new(19.9, 0.0, 5.0)),
        GridPos::new(1, 0),
        "19.9/10=1.99 and 5/10=0.5 must truncate, not round"
    );
    assert_eq!(
        g.world_to_grid(Vec3::new(20.0, 0.0, 0.0)),
        GridPos::new(2, 0)
    );
    assert_eq!(
        g.world_to_grid(Vec3::new(-19.9, 0.0, -5.1)),
        GridPos::new(-1, 0)
    );
}

/// C++ GameLogic.cpp:3677-3718 skips UpdateModules while disabled
/// (EMP / hack / unmanned / leaflet). Host `update_movement` must halt.
#[test]
fn disabled_unit_does_not_advance_in_update_movement() {
    let mut logic = GameLogic::new();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let id = ObjectId(9010);
    let mut unit = ranger_at(9010, start);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.status.disabled.emp = true;
    logic.objects.insert(id, unit);

    logic.update_movement_for_test(&[id], 1.0 / 30.0);

    let obj = logic.objects.get(&id).expect("unit");
    assert_eq!(obj.get_position(), start, "EMP unit must not integrate");
    assert_eq!(obj.movement.velocity, Vec3::ZERO);
}

/// ReallyDamaged uses SpeedDamaged, not pristine max.
#[test]
fn really_damaged_unit_uses_speed_damaged() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9020);
    let mut unit = ranger_at(9020, Vec3::ZERO);
    unit.movement.max_speed = 40.0;
    unit.movement.max_speed_damaged = 10.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.acceleration_damaged = 10_000.0;
    unit.active_body_ledger.body_damage_state =
        generals_sim::object::BodyDamageType::ReallyDamaged;
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.set_orientation(0.0);
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("unit");
    let speed = obj.movement.velocity.length();
    assert!(
        speed < 15.0,
        "ReallyDamaged must cap at SpeedDamaged 10, got {speed}"
    );
    assert!(speed > 1.0, "must still move, got {speed}");
}

/// Wander weave offsets heading so two units diverge.
#[test]
fn legs_wander_offsets_heading() {
    let mut logic = GameLogic::new();
    let mut make = |id: u32, inc: f32, increasing: bool| {
        let mut unit = ranger_at(id, Vec3::ZERO);
        bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
        unit.movement.max_speed = 30.0;
        unit.movement.acceleration = 10_000.0;
        // C++ scales phase advance by the pre-motive forward speed.
        unit.movement.velocity = Vec3::new(30.0, 0.0, 0.0);
        unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
        unit.set_locomotor_goal_position_on_path();
        unit.set_orientation(0.0);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        unit.motion.locomotor.wander_width_factor = 1.0;
        unit.motion.locomotor.wander_angle_offset = 0.0;
        unit.motion.locomotor.wander_offset_increment = inc;
        unit.motion.locomotor.wander_offset_increasing = increasing;
        unit
    };
    logic.objects.insert(ObjectId(9021), make(9021, 0.2, true));
    logic.objects.insert(ObjectId(9022), make(9022, 0.2, false));
    logic.update_movement_for_test(&[ObjectId(9021), ObjectId(9022)], 1.0 / 30.0);
    let a = logic
        .objects
        .get(&ObjectId(9021))
        .unwrap()
        .get_orientation();
    let b = logic
        .objects
        .get(&ObjectId(9022))
        .unwrap()
        .get_orientation();
    assert!(
        (a - b).abs() > 1e-3,
        "wander phase must split heading, {a} vs {b}"
    );
}

/// Original BIGNUM is frame²; the host stores its sec² equivalent.
#[test]
fn object_default_braking_is_bignum() {
    let unit = ranger_at(9023, Vec3::ZERO);
    assert_eq!(
        unit.motion.locomotor.braking.to_bits(),
        crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_BRAKING.to_bits(),
        "C++ BIGNUM default in host sec²"
    );
}

/// C++ Object.cpp:2580-2583 notifyTerrainObjectMoved → W3DTreeBuffer::unitMoved.
#[cfg(feature = "game_client")]
#[test]
fn unit_move_notifies_tree_buffer_topple() {
    fn receiving_tree() -> (
        game_client::terrain::terrain_visual::TerrainVisualImpl,
        usize,
    ) {
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        visual.tree_buffer_mut().clear_all_trees();
        visual
            .tree_buffer_mut()
            .set_bounds(game_client::terrain::TreeRegion2D::new(
                glam::Vec2::ZERO,
                glam::Vec2::new(100.0, 100.0),
            ));
        let mut data = game_client::terrain::TreeModuleData::default();
        data.model_name = "Oak".into();
        data.do_topple = true;
        let index = visual
            .tree_buffer_mut()
            .add_tree(
                77,
                glam::Vec3::new(10.0, 10.0, 0.0),
                1.0,
                0.0,
                1.0,
                data,
                game_client::terrain::TreeSphere {
                    center: glam::Vec3::ZERO,
                    radius: 5.0,
                },
            )
            .expect("add tree");
        (visual, index)
    }
    let (mut visual, tree_ndx) = receiving_tree();
    let (mut peer, peer_tree_ndx) = receiving_tree();

    let mut tank_tmpl = ThingTemplate::new("CrusherTank");
    tank_tmpl.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tank_tmpl, ObjectId(9100), Team::USA);
    tank.set_position(Vec3::ZERO);
    tank.motion.collision.crusher_level = 2;
    tank.display.selection_radius = 8.0;
    // Integer XY change from (0,0) → (10,10) must notify trees.
    tank.set_position_with_effects(
        Vec3::new(10.0, 0.0, 10.0),
        1,
        &mut crate::game_logic::ScriptPresentationEffects {
            terrain: Some(&mut visual),
            ..Default::default()
        },
    );
    assert_ne!(
        peer.tree_buffer_mut().trees()[peer_tree_ndx].topple_state,
        game_client::terrain::W3DToppleState::Falling,
        "peer terrain must not receive the driving unit movement"
    );
    assert_eq!(
        visual.tree_buffer_mut().trees()[tree_ndx].topple_state,
        game_client::terrain::W3DToppleState::Falling,
        "hq-rdyvl: moving crusher must topple map trees"
    );
}

/// One logic frame of motion in C++ order: AIUpdate drives the Locomotor
/// (forces), then PhysicsBehavior::update integrates them (GameLogic.cpp
/// update order), so a Locomotor force moves the body in the same frame.
fn locomote_then_integrate(logic: &mut GameLogic, ids: &[ObjectId]) {
    logic.update_movement_for_test(ids, 1.0 / 30.0);
    logic.tick_physics_collisions_all();
}

/// C++ `Locomotor::handleBehaviorZ` Z_SURFACE_RELATIVE_HEIGHT
/// (Locomotor.cpp:2288-2316): lift force + Euler, never kinematic snap
/// to preferredHeight+surface.
#[test]
fn hover_surface_relative_follows_preferred_height() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9301);
    let mut tmpl = ThingTemplate::new("Comanche");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut heli = Object::new(tmpl, id, Team::USA);
    crate::fixture_content::locomote(
        &mut heli,
        &[
            "Surfaces = AIR", "Speed = 30", "Acceleration = 10000", "Braking = 10000", "TurnRate = 360",
            "Lift = 1000000", "Appearance = HOVER", "ZAxisBehavior = SURFACE_RELATIVE_HEIGHT",
            "PreferredHeight = 10", "PreferredHeightDamping = 1",
        ],
    );
    heli.set_position(Vec3::new(0.0, 20.0, 0.0));
    heli.motion.surface.ground_height = 20.0;
    // C++ Locomotor::setMaxLift: the mutable runtime cap under the template.
    heli.motion.locomotor.max_lift = 5.0;
    heli.motion.physics.physics_mass = 1.0;
    heli.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    heli.set_locomotor_goal_position_on_path();
    logic.objects.insert(id, heli);
    locomote_then_integrate(&mut logic, &[id]);
    let obj = logic.objects.get(&id).expect("heli");
    let y = obj.get_position().y;
    assert!(
        y > 20.5 && y < 35.0,
        "hover must rise by lift (maxLift=5), not snap to 30; y={}",
        y
    );
}

/// Idle hover maintain still applies lift toward preferredHeight
/// (Locomotor.cpp:2473 / :2288-2316) — no kinematic snap.
#[test]
fn idle_hover_maintain_holds_preferred_height() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9302);
    let mut tmpl = ThingTemplate::new("ComancheIdle");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut heli = Object::new(tmpl, id, Team::USA);
    crate::fixture_content::locomote(
        &mut heli,
        &[
            "Surfaces = AIR", "Speed = 30", "Acceleration = 10000", "Braking = 10000", "TurnRate = 360",
            "Lift = 1000000", "Appearance = HOVER", "ZAxisBehavior = SURFACE_RELATIVE_HEIGHT",
            "PreferredHeight = 12", "PreferredHeightDamping = 1",
        ],
    );
    heli.set_position(Vec3::new(0.0, 4.0, 0.0));
    heli.motion.surface.ground_height = 8.0;
    // C++ Locomotor::setMaxLift: the mutable runtime cap under the template.
    heli.motion.locomotor.max_lift = 5.0;
    heli.motion.physics.physics_mass = 1.0;
    logic.objects.insert(id, heli);
    locomote_then_integrate(&mut logic, &[id]);
    let obj = logic.objects.get(&id).expect("heli");
    let y = obj.get_position().y;
    assert!(
        y > 4.5 && y < 16.0,
        "idle hover must rise by lift, not snap to 20; y={}",
        y
    );
}

/// Ground locos still must not dive to Y=0 path cells.
#[test]
fn ground_march_does_not_dive_to_path_y() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9303);
    let mut unit = ranger_at(9303, Vec3::new(0.0, 5.0, 0.0));
    unit.motion.surface.ground_height = 5.0;
    unit.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("ranger");
    assert!(
        (obj.get_position().y - 5.0).abs() < 0.05,
        "ground march must keep Y, got {}",
        obj.get_position().y
    );
}

#[test]
fn wheeled_truck_does_not_spin_in_place() {
    // C++ Locomotor.cpp:1437-1454 turnFactor = |speed|/minTurnSpeed.
    let mut logic = GameLogic::new();
    let id = ObjectId(9401);
    let mut tmpl = ThingTemplate::new("Humvee");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut truck = Object::new(tmpl, id, Team::USA);
    truck.set_position(Vec3::ZERO);
    truck.set_orientation(0.0);
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.min_turn_speed = 15.0;
    truck.movement.turn_rate = std::f32::consts::PI;
    truck.movement.max_speed = 40.0;
    truck.movement.acceleration = 10_000.0;
    truck.movement.velocity = Vec3::ZERO;
    truck.movement.target_position = Some(Vec3::new(0.0, 0.0, 80.0));
    logic.objects.insert(id, truck);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("truck");
    assert!(
        obj.get_orientation().abs() < 1e-4,
        "stationary wheels must not yaw, got {}",
        obj.get_orientation()
    );
}

#[test]
fn ultra_accurate_doubles_turn_rate() {
    // C++ Locomotor.cpp:796-798 getMaxTurnRate * 2.
    let mut tmpl = ThingTemplate::new("Dozer");
    tmpl.add_kind_of(KindOf::Dozer);
    let mut dozer = Object::new(tmpl, ObjectId(9402), Team::USA);
    dozer.movement.turn_rate = 1.0;
    assert!((dozer.effective_turn_rate() - 1.0).abs() < 1e-5);
    dozer.set_ultra_accurate(true);
    assert!((dozer.effective_turn_rate() - 2.0).abs() < 1e-5);
    dozer.set_ai_state(
        AIState::Constructing,
        0,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    assert!(dozer.motion.locomotor.ultra_accurate);
}

#[test]
fn downhill_only_refuses_uphill_goal() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ski");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9501), Team::USA);
    unit.set_position(Vec3::new(0.0, 0.0, 0.0));
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.motion.locomotor.downhill_only = true;
    unit.movement.max_speed = 30.0;
    unit.movement.target_position = Some(Vec3::new(20.0, 10.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9501), unit);
    logic.update_movement_for_test(&[ObjectId(9501)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9501)).expect("ski");
    assert!(
        obj.movement.velocity.length() < 1e-3,
        "downhill-only must not climb, vel={}",
        obj.movement.velocity
    );
    assert!(
        obj.get_position().x.abs() < 0.1,
        "downhill-only must stay put, pos={:?}",
        obj.get_position()
    );
}

#[test]
fn stick_to_ground_pulls_a_walker_down_to_the_layer() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9510), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.motion.physics_motion.stick_to_ground = true;
    unit.motion.physics_motion.allow_to_fall = false;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::new(0.0, 5.0, 0.0));
    unit.movement.max_speed = 30.0;
    unit.movement.target_position = Some(Vec3::new(10.0, 5.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9510), unit);
    locomote_then_integrate(&mut logic, &[ObjectId(9510)]);
    let obj = logic.objects.get(&ObjectId(9510)).expect("ranger");
    assert!(
        obj.get_position().y.abs() < 0.05,
        "stick-to-ground must drop the walker onto the layer, y={}",
        obj.get_position().y
    );
}

#[test]
fn ground_slam_lifts_a_vehicle_onto_the_cell_just_entered() {
    let mut logic = GameLogic::new();
    logic.pathfinding_system = crate::game_logic::pathfinding::PathfindingSystem::new(80.0, 40.0);
    let w = logic.pathfinding_system.grid.width() as u32;
    let h = logic.pathfinding_system.grid.height() as u32;
    let mut heights = vec![0.0f32; (w * h) as usize];
    for y in 0..h {
        for x in 2..w {
            heights[(y * w + x) as usize] = 12.0;
        }
    }
    assert!(logic.restore_terrain_heights_from_grid(w, h, &heights));
    let (start, goal) = {
        let ground = PathfindingGround::mapless(
            None,
            &logic.pathfinding_system.grid,
        );
        let grid = &logic.pathfinding_system.grid;
        (
            grid.grid_to_world(GridPos::new(1, 1), &ground),
            grid.grid_to_world(GridPos::new(5, 1), &ground),
        )
    };
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9511), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.motion.physics_motion.stick_to_ground = false;
    unit.motion.physics_motion.allow_to_fall = true;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(start);
    unit.movement.max_speed = 900.0;
    unit.movement.acceleration = 1.0e6;
    unit.movement.velocity = Vec3::new(900.0, 0.0, 0.0);
    unit.movement.target_position = Some(goal);
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9511), unit);
    for _ in 0..8 {
        logic.update_movement_for_test(&[ObjectId(9511)], 1.0 / 30.0);
    }
    let obj = logic.objects.get(&ObjectId(9511)).expect("truck");
    let cell = logic
        .pathfinding_system
        .grid
        .world_to_grid(obj.get_position());
    assert!(
        cell.x >= 2,
        "unstunned vehicle should enter the higher cells, cell={cell:?} pos={:?}",
        obj.get_position()
    );
    assert!(
        (obj.get_position().y - 12.0).abs() < 0.05,
        "ground slam must lift onto the cell just entered, y={}",
        obj.get_position().y
    );
    assert!(!obj.motion.shock.grounded_once);
}

#[test]
fn ground_slam_marks_a_stunned_unit_already_on_its_cell() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9512), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.motion.physics_motion.stick_to_ground = false;
    unit.motion.surface.ground_height = 20.0;
    unit.motion.physics_motion.allow_to_fall = true;
    unit.motion.physics_motion.is_in_freefall = true;
    unit.set_status_disabled_freefall(true);
    unit.motion.shock.stun_frames = 40;
    unit.set_position(Vec3::new(0.0, 0.0, 0.0));
    unit.movement.velocity = Vec3::ZERO;
    logic.objects.insert(ObjectId(9512), unit);
    logic.update_movement_for_test(&[ObjectId(9512)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9512)).expect("stunned");
    assert!(obj.motion.shock.grounded_once);
    assert!(!obj.motion.physics_motion.allow_to_fall);
    assert!(!obj.status.disabled.freefall);
    assert!(!obj.motion.physics_motion.is_in_freefall);
    assert!(obj.movement.velocity.y <= 0.0);
}

#[test]
fn airborne_freefall_is_disabled_without_parachuting() {
    use crate::game_logic::host_enum_table_residual::{MC_BIT_FREEFALL, host_model_condition_has};
    let mut logic = GameLogic::new();
    let mut wreck_t = ThingTemplate::new("Wreck");
    wreck_t.add_kind_of(KindOf::Vehicle);
    let mut wreck = Object::new(wreck_t, ObjectId(9513), Team::USA);
    hand_locomotor(&mut wreck, LocomotorAppearance::Other);
    wreck.motion.physics_motion.is_in_freefall = true;
    wreck.motion.physics_motion.stick_to_ground = false;
    wreck.motion.physics_motion.allow_to_fall = true;
    wreck.motion.surface.ground_height = 0.0;
    wreck.set_position(Vec3::new(0.0, 30.0, 0.0));
    logic.objects.insert(ObjectId(9513), wreck);
    let mut chute_t = ThingTemplate::new("AmericaParachute");
    chute_t.add_kind_of(KindOf::Infantry);
    let mut chute = Object::new(chute_t, ObjectId(9514), Team::USA);
    hand_locomotor(&mut chute, LocomotorAppearance::Other);
    chute.set_status_parachuting(true);
    chute.motion.physics_motion.is_in_freefall = false;
    chute.motion.physics_motion.stick_to_ground = false;
    chute.motion.surface.ground_height = 0.0;
    chute.set_position(Vec3::new(10.0, 30.0, 0.0));
    logic.objects.insert(ObjectId(9514), chute);
    locomote_then_integrate(&mut logic, &[ObjectId(9513), ObjectId(9514)]);
    let wreck = logic.objects.get(&ObjectId(9513)).expect("wreck");
    assert!(wreck.status.disabled.freefall);
    assert!(host_model_condition_has(
        wreck.model_condition_bits,
        MC_BIT_FREEFALL
    ));
    assert!(wreck.get_position().y > 1.0);
    let chute = logic.objects.get(&ObjectId(9514)).expect("chute");
    assert!(
        !chute.status.disabled.freefall,
        "parachuting alone is not IS_IN_FREEFALL"
    );
}

#[test]
fn landing_from_last_frame_air_deals_falling_damage() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Faller");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(200.0);
    let mut unit = Object::new(tmpl, ObjectId(9515), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Other);
    unit.motion.physics_motion.was_airborne_last_frame = true;
    unit.motion.collision.immune_to_falling_damage = false;
    unit.motion.physics_motion.stick_to_ground = false;
    unit.motion.surface.ground_height = 0.0;
    // Already on the layer. The bounce correction is zero; damage uses vy.
    unit.set_position(Vec3::ZERO);
    unit.set_velocity_per_tick(Vec3::new(0.0, -40.0, 0.0));
    unit.active_body_ledger.health.current = 200.0;
    logic.objects.insert(ObjectId(9515), unit);
    locomote_then_integrate(&mut logic, &[ObjectId(9515)]);
    let obj = logic.objects.get(&ObjectId(9515)).expect("faller");
    assert!(
        obj.active_body_ledger.health.current < 200.0,
        "steep landing must deal falling damage, hp={}",
        obj.active_body_ledger.health.current
    );
    assert!(!obj.motion.physics_motion.was_airborne_last_frame);
    // The landing's onCollide(NULL) runs inside the same Physics update
    // (PhysicsUpdate.cpp:822-831), so the ground contact is already consumed.
    assert!(!obj.motion.physics_motion.pending_ground_collide);
    assert!(obj.motion.collision.landing_bounce.events > 0);
    assert!(obj.motion.collision.landing_bounce.fall_dy.abs() < 0.05);
}

#[test]
fn unit_still_above_the_layer_does_not_bounce() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Faller");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(200.0);
    let mut unit = Object::new(tmpl, ObjectId(9518), Team::USA);
    unit.motion.physics_motion.was_airborne_last_frame = true;
    unit.motion.collision.immune_to_falling_damage = false;
    unit.motion.physics_motion.stick_to_ground = false;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::new(0.0, 30.0, 0.0));
    unit.set_velocity_per_tick(Vec3::new(0.0, -40.0, 0.0));
    unit.active_body_ledger.health.current = 200.0;
    logic.objects.insert(ObjectId(9518), unit);
    logic.update_movement_for_test(&[ObjectId(9518)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9518)).expect("faller");
    assert!(
        obj.get_position().y > 1.0,
        "an XZ march must not invent a landing, y={}",
        obj.get_position().y
    );
    assert_eq!(obj.motion.collision.landing_bounce.events, 0);
    assert!(!obj.motion.physics_motion.pending_ground_collide);
    assert!((obj.active_body_ledger.health.current - 200.0).abs() < 0.01);
}

#[test]
fn march_applies_locomotor_physics_options() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("LocoInf");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9520), Team::USA);
    hand_locomotor_with(
        &mut unit,
        LocomotorAppearance::Other,
        &["Extra2DFriction = 0.1"],
    );
    unit.motion.locomotor.ultra_accurate = true;
    unit.motion.physics_motion.stick_to_ground = false;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.max_speed = 10.0;
    unit.movement.target_position = Some(Vec3::new(20.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9520), unit);
    logic.update_movement_for_test(&[ObjectId(9520)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9520)).expect("inf");
    assert!((obj.motion.physics_motion.extra_friction - 0.6).abs() < 1e-5);
    assert!(
        !obj.motion.physics_motion.stick_to_ground,
        "the march must not force StickToGround on"
    );
}

#[test]
fn desired_speed_caps_the_march() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("SlowGroup");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9522), Team::USA);
    crate::fixture_content::locomote(
        &mut unit,
        &["Surfaces = GROUND", "Speed = 40", "Acceleration = 1000000", "Braking = 1000000", "TurnRate = 360", "Appearance = FOUR_WHEELS"],
    );
    unit.motion.locomotor.desired_speed = 5.0;
    unit.set_attack_substate(crate::game_logic::AttackSubState::ChaseTarget);
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9522), unit);
    logic.update_movement_for_test(&[ObjectId(9522)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9522)).expect("truck");
    let spd = obj.movement.velocity.length();
    assert!(
        spd <= 5.5 && spd > 1.0,
        "desired speed 5 must cap a max of 40, spd={spd}"
    );
}

#[test]
fn unblocked_move_keeps_one_blocked_frame() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9524), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.num_frames_blocked = 5;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.max_speed = 20.0;
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9524), unit);
    logic.update_movement_for_test(&[ObjectId(9524)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9524)).expect("truck");
    assert_eq!(obj.motion.blocking.num_frames_blocked, 1);
    assert!(!obj.motion.blocking.is_blocked);
}

#[test]
fn released_tread_brake_moves_only_one_velocity_step() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut template = ThingTemplate::new("TreadBrake");
    template.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(9529);
    let mut tank = Object::new(template, id, Team::USA);
    hand_locomotor(&mut tank, LocomotorAppearance::Treads);
    tank.motion.navigation.allow_invalid_position = true;
    tank.motion.locomotor.is_braking = true;
    tank.motion.locomotor.braking = 30.;
    tank.movement.max_speed = 30.;
    let start = Vec3::new(100., 0., 100.);
    tank.set_position(start);
    tank.set_physical_velocity(Vec3::X * 15.);
    tank.movement.target_position = Some(start + Vec3::X * 200.);
    tank.set_status_moving(true);
    world.objects.insert(id, tank);
    let dt = 1. / 30.;
    world.update_movement_for_test(&[id], dt);
    let tank = &world.objects[&id];
    assert!(!tank.motion.locomotor.is_braking);
    let drive = tank.physical_velocity().with_y(0.) * dt;
    assert!(drive.x > 0.1);
    let travel = (tank.get_position() - start).with_y(0.);
    assert!(travel.abs_diff_eq(drive, 1e-4), "{travel:?} vs {drive:?}");
}

#[test]
fn path_extra_distance_unlatches_braking_before_the_raise() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Tank");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9528), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Treads);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.locomotor.is_braking = true;
    unit.motion.locomotor.braking = 10.0;
    unit.motion.locomotor.braking_factor = 2.0;
    unit.motion.navigation.path_extra_distance = 100.0;
    unit.movement.max_speed = 20.0;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    // Straight distance is ~5, below dist-to-stop (~20). Extra makes it far.
    unit.movement.target_position = Some(Vec3::new(5.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9528), unit);
    logic.update_movement_for_test(&[ObjectId(9528)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9528)).expect("tank");
    assert!(
        !obj.motion.locomotor.is_braking,
        "path extra distance must count in the far-from-goal unlatch"
    );
    assert!((obj.motion.locomotor.braking_factor - 1.0).abs() < 1e-4);
}

#[test]
fn ground_surface_limits_drive_force_only_in_enhanced_motion() {
    use crate::game_logic::ground_surface::GroundSurface;
    use generals_sim::{material::Material, world_rules::MotionRules};

    for appearance in [
        LocomotorAppearance::WheelsFour,
        LocomotorAppearance::Motorcycle,
        LocomotorAppearance::Treads,
    ] {
        let start = |material: Material, rules| {
            let mut logic = GameLogic::new();
            logic.rules.motion_rules = rules;
            logic.battle.environment.ground_surface = Some(GroundSurface::new(32, 0, vec![material as u8; 1024].into()));
            let id = ObjectId(9401);
            let mut template = ThingTemplate::new("Driver");
            template.add_kind_of(KindOf::Vehicle);
            let mut driver = Object::new(template, id, Team::USA);
            hand_locomotor(&mut driver, appearance);
            driver.set_status_moving(true);
            driver.motion.surface.ground_height = 0.;
            driver.motion.locomotor.braking = 30.;
            driver.set_position(Vec3::new(80., 0., 80.));
            driver.set_orientation(0.);
            driver.movement.max_speed = 40.;
            driver.movement.acceleration = 30.;
            driver.movement.target_position = Some(Vec3::new(240., 0., 80.));
            logic.objects.insert(id, driver);
            logic.update_movement_for_test(&[id], 1. / 30.);
            logic.objects[&id].movement.velocity.x
        };
        let snow = start(Material::Snow, MotionRules::Enhanced);
        let sand = start(Material::Sand, MotionRules::Enhanced);
        let grass = start(Material::Turf, MotionRules::Enhanced);
        let road = start(Material::Concrete, MotionRules::Enhanced);
        assert!(
            0. < snow && snow < sand && sand < grass && grass < road,
            "{appearance:?} {snow} {sand} {grass} {road}"
        );
        for material in [Material::Snow, Material::Sand, Material::Turf, Material::Concrete] {
            assert_eq!(start(material, MotionRules::Classic), road);
        }
    }
}

#[test]
fn ground_surface_controls_side_slip_only_at_contact() {
    use crate::game_logic::ground_surface::GroundSurface;
    use generals_sim::{material::Material, world_rules::MotionRules};
    let drift = |material: Material, rules, height: f32| {
        let map = GroundSurface::new(4, 0, vec![material as u8; 16].into());
        let mut unit = Object::new(ThingTemplate::new("Driver"), ObjectId(77), Team::USA);
        hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
        unit.set_position(Vec3::new(10., height, 10.));
        unit.set_orientation(0.);
        unit.motion.physics.lateral_friction = 0.5;
        unit.motion.physics.physics_mass = 1.;
        unit.movement.velocity = Vec3::Z * 12.;
        let grip = unit.ground_grip(rules, Some(&map), 0.);
        unit.integrate_force_with_grip(1, grip);
        unit.movement.velocity.z
    };
    let road = drift(Material::Concrete, MotionRules::Enhanced, 0.);
    let snow = drift(Material::Snow, MotionRules::Enhanced, 0.);
    assert!(road < snow && snow < 12., "{road} {snow}");
    assert_eq!(drift(Material::Snow, MotionRules::Classic, 0.), road);
    assert_eq!(drift(Material::Snow, MotionRules::Enhanced, 10.), drift(Material::Concrete, MotionRules::Enhanced, 10.));
}

#[test]
fn loose_ground_keeps_a_breaking_slide_and_classic_keeps_authored_friction() {
    use crate::game_logic::ground_surface::GroundSurface;
    use generals_sim::{material::Material, world_rules::MotionRules};
    // Side speed left after a few ticks for a hull sliding sideways.
    let drift = |material: Material, rules, appearance, slip: f32| {
        let map = GroundSurface::new(4, 0, vec![material as u8; 16].into());
        let mut unit = Object::new(ThingTemplate::new("Slider"), ObjectId(78), Team::USA);
        hand_locomotor(&mut unit, appearance);
        unit.set_position(Vec3::new(10., 0., 10.));
        unit.set_orientation(0.);
        unit.motion.physics.lateral_friction = 0.3;
        unit.motion.physics.physics_mass = 1.;
        unit.movement.velocity = Vec3::Z * slip;
        for frame in 1..=4 {
            let grip = unit.ground_grip(rules, Some(&map), 0.);
            unit.integrate_force_with_grip(frame, grip);
        }
        unit.movement.velocity.z / slip
    };
    use LocomotorAppearance::{Treads, WheelsFour};
    let enhanced = MotionRules::Enhanced;
    // A gentle creep holds with the linear grip; a fast slide breaks loose.
    let creep = drift(Material::Mud, enhanced, WheelsFour, 0.5);
    let slide = drift(Material::Mud, enhanced, WheelsFour, 20.);
    assert!(slide > creep, "kinetic friction keeps the slide: {creep} {slide}");
    // Tracks dig in harder than tyres once sliding.
    assert!(drift(Material::Mud, enhanced, Treads, 20.) < slide);
    // Paving and Classic never change.
    let road = drift(Material::Concrete, enhanced, WheelsFour, 20.);
    assert!((drift(Material::Concrete, enhanced, WheelsFour, 0.5) - road).abs() < 1e-5);
    for material in [Material::Mud, Material::Sand, Material::Snow] {
        assert_eq!(drift(material, MotionRules::Classic, WheelsFour, 20.), road);
        assert_eq!(drift(material, MotionRules::Classic, Treads, 20.), drift(Material::Concrete, enhanced, Treads, 20.));
    }
}

#[test]
fn loose_ground_lengthens_tyre_braking_only_in_enhanced() {
    use crate::game_logic::ground_surface::{braking_bite, sliding_bite};
    assert_eq!(braking_bite(1., false), 1.);
    assert_eq!(braking_bite(0.6, true), 0.6);
    assert!((braking_bite(0.6, false) - 0.36).abs() < 1e-6);
    assert_eq!(sliding_bite(1., 100., false), 1.);
    assert_eq!(sliding_bite(0.6, 1., false), 0.6);
    assert!(sliding_bite(0.6, 10., false) < sliding_bite(0.6, 10., true));
}

#[test]
fn ground_steps_and_sideways_corrections_respect_the_locomotor_surface() {
    use generals_sim::pathfinding::{PathfindCellType, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_WATER};
    let mut grid = PathfindingGrid::new(400., 400., 10.);
    let from = Vec3::new(109.5, 0., 105.);
    let end = from + Vec3::new(1., 0., 1.);
    let mut person = ranger_at(9082, from);
    person.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    person.movement.velocity = (end - from) * 30.;
    for (terrain, permission) in [
        (PathfindCellType::Water, SURFACE_WATER),
        (PathfindCellType::Cliff, SURFACE_CLIFF),
    ] {
        grid.set_cell_type(grid.world_to_grid(end), terrain);
        person.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
        assert!(!grid.ground_step_clear(&person, from, end));
        // A bridge waypoint cannot authorize an unrelated stretch of water.
        person.movement.set_path_coords(vec![from, end + Vec3::X * 50.]);
        person.movement.path.set_node_layer(1, Some(3));
        person.movement.path_cursor = person.movement.path.cursor_at_ordinal(1);
        assert!(!grid.ground_step_clear(&person, from, end));
        let (stop, velocity) = grid.ground_contact(&person, from, end).unwrap();
        assert!(stop.x < 110. && stop.z == end.z);
        assert_eq!(velocity, Vec3::Z * 30.);
        assert!(grid.ground_step_clear(&person, end, from), "can escape an invalid spawn");
        person.motion.locomotor.locomotor_surfaces |= permission;
        assert!(grid.ground_step_clear(&person, from, end));
    }
}

#[test]
fn formation_size_cannot_change_acceleration_or_distance_per_tick() {
    use generals_sim::{object::group_movement::MASS_ORDER, time::LOGIC_FRAME_TIMESTEP};
    let drive = |count: usize| {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.override_world_size(800., 800.);
        let mut template = ThingTemplate::new("FormationDrive");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        let id = ObjectId(1);
        let mut tank = Object::new(template, id, Team::USA);
        hand_locomotor(&mut tank, LocomotorAppearance::Treads);
        let start = Vec3::new(105., 0., 105.);
        let end = start + Vec3::X * 400.;
        tank.set_position(start);
        tank.movement.max_speed = 40.;
        tank.movement.acceleration = 60.;
        tank.motion.locomotor.braking = 70.;
        tank.set_physical_velocity(Vec3::X * 12.);
        tank.motion.navigation.requested_destination = Some(end);
        tank.movement.target_position = Some(end);
        tank.set_status_moving(true);
        tank.set_ai_state(AIState::Moving, 0, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        world.objects.insert(id, tank);
        world.logistics.field_operations.fieldcraft.room.assign((0..count).map(|i| {
            (ObjectId(i as u32 + 1), glam::Vec2::new(end.x, end.z + i as f32))
        }));
        world.update_movement_for_test(&[id], LOGIC_FRAME_TIMESTEP);
        let body = &world.objects[&id];
        let travel = (body.get_position() - start).with_y(0.);
        let velocity = body.physical_velocity().with_y(0.);
        assert!(travel.x > 0.1);
        assert!(travel.abs_diff_eq(velocity * LOGIC_FRAME_TIMESTEP, 1e-4));
        (travel, velocity)
    };
    let solo = drive(0);
    for count in [1, MASS_ORDER - 1, MASS_ORDER, MASS_ORDER * 3] {
        assert_eq!(drive(count), solo);
    }
}
