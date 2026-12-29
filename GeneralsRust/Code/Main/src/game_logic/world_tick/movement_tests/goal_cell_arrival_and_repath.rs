//! Host movement regression fixtures — goal cell arrival and repath.
use super::*;

#[test]
fn explicit_goal_does_not_use_path_extra_distance() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Tank");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9530), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Treads);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.locomotor.locomotor_goal_type = LocoGoalType::PositionExplicit;
    unit.motion.locomotor.is_braking = false;
    unit.motion.locomotor.braking = 10.0;
    unit.motion.navigation.path_extra_distance = 100.0;
    unit.movement.max_speed = 20.0;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(5.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9530), unit);
    logic.update_movement_for_test(&[ObjectId(9530)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9530)).expect("tank");
    assert!(
        obj.motion.locomotor.is_braking,
        "explicit distance 0 must still be inside the slow-down, not cleared by path extra"
    );
    assert!(obj.motion.blocking.cur_max_blocked_speed > 1_000.0);
}

#[test]
fn idle_hover_keeps_the_first_maintain_point() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Hover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9531), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    unit.motion.locomotor.maintain_pos_valid = true;
    unit.motion.locomotor.maintain_pos = Some(Vec3::new(4.0, 6.0, 8.0));
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::ZERO);
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9531), unit);
    logic.update_movement_for_test(&[ObjectId(9531)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9531)).expect("hover");
    assert_eq!(obj.motion.locomotor.maintain_pos, Some(Vec3::new(4.0, 6.0, 8.0)));
    assert!(obj.motion.locomotor.maintain_pos_valid);
}

#[test]
fn idle_hover_keeps_its_ignored_obstacle() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Hover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9532), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    unit.motion.blocking.ignored_obstacle_id = Some(ObjectId(7));
    unit.motion.surface.ground_height = 0.0;
    unit.movement.target_position = Some(Vec3::ZERO);
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9532), unit);
    logic.update_movement_for_test(&[ObjectId(9532)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9532)).expect("hover");
    assert_eq!(obj.motion.blocking.ignored_obstacle_id, Some(ObjectId(7)));
}

#[test]
fn idle_wing_keeps_a_queued_repath() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Jet");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut unit = Object::new(tmpl, ObjectId(9534), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    unit.motion.navigation.queue_for_path_frame = 15;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::ZERO);
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9534), unit);
    logic.update_movement_for_test(&[ObjectId(9534)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9534)).expect("jet");
    assert_eq!(obj.motion.navigation.queue_for_path_frame, 15);
}

#[test]
fn moving_unit_already_on_goal_finishes_once() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Jet");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut unit = Object::new(tmpl, ObjectId(9535), Team::USA);
    bind_fixture_locomotor(&mut unit, "RaptorJetLocomotor");
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    unit.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    unit.motion.navigation.queue_for_path_frame = 15;
    unit.motion.blocking.ignored_obstacle_id = Some(ObjectId(7));
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    // C++ InternalMoveToState requires an installed Path, even at its goal.
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::ZERO]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.movement.target_position = Some(Vec3::ZERO);
    unit.set_locomotor_goal_position_on_path();
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9535), unit);
    logic.update_movement_for_test(&[ObjectId(9535)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9535)).expect("jet");
    assert_eq!(obj.motion.navigation.queue_for_path_frame, 0);
    assert!(obj.motion.blocking.ignored_obstacle_id.is_none());
    assert!(!obj.status.moving);
    assert!(obj.movement.target_position.is_none());
    if let Some(obj) = logic.objects.get_mut(&ObjectId(9535)) {
        obj.motion.navigation.queue_for_path_frame = 15;
        obj.motion.blocking.ignored_obstacle_id = Some(ObjectId(7));
    }
    logic.update_movement_for_test(&[ObjectId(9535)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9535)).expect("jet");
    assert_eq!(obj.motion.navigation.queue_for_path_frame, 15);
    assert_eq!(obj.motion.blocking.ignored_obstacle_id, Some(ObjectId(7)));
}

#[test]
fn arrival_without_a_goal_cell_does_not_snap() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9601), Team::USA);
    unit.display.selection_radius = 8.0;
    unit.motion.navigation.pathfind_goal_cell = (-1, -1);
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9601), unit);
    logic.apply_arrival_goal_snap(ObjectId(9601), Some(Vec3::new(80.0, 0.0, 80.0)));
    let obj = logic.objects.get(&ObjectId(9601)).expect("ranger");
    assert!(
        !obj.motion.navigation.final_position.is_pending(),
        "goalPosition fails when the goal cell was never registered"
    );
}

#[test]
fn arrival_snaps_to_the_stored_goal_cell_not_the_waypoint() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9602), Team::USA);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    unit.display.selection_radius = 8.0;
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9602), unit);
    let (radius, cell_size) = {
        let obj = logic.objects.get(&ObjectId(9602)).expect("ranger");
        (
            obj.display.selection_radius,
            logic.pathfinding_system.grid.grid_size(),
        )
    };
    let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(radius, cell_size);
    let cell = logic
        .pathfinding_system
        .grid
        .cell_for_unit_position(Vec3::new(3.0, 0.0, 3.0), center);
    let adjusted = ({
        let ground_source = PathfindingGround::Flat(0.0);
        logic
            .pathfinding_system
            .grid
            .adjust_coord_to_ground_cell(cell, center, &ground_source)
    });
    if let Some(obj) = logic.objects.get_mut(&ObjectId(9602)) {
        obj.motion.navigation.pathfind_goal_cell = (cell.x, cell.y);
        obj.set_position(adjusted);
    }
    logic.apply_arrival_goal_snap(ObjectId(9602), Some(Vec3::new(80.0, 0.0, 80.0)));
    let obj = logic.objects.get(&ObjectId(9602)).expect("ranger");
    assert!(!obj.motion.navigation.final_position.is_pending());
    assert!((obj.motion.navigation.final_position.target().x - adjusted.x).abs() < 0.01);
    assert!((obj.motion.navigation.final_position.target().z - adjusted.z).abs() < 0.01);
    assert!(
        obj.motion.navigation.final_position.target().x < 40.0,
        "the far waypoint must not choose the cell"
    );
}

#[test]
fn installed_path_registers_the_goal_cell() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9603), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Other);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    unit.display.selection_radius = 8.0;
    unit.motion.navigation.pathfind_goal_cell = (-1, -1);
    unit.motion.navigation.is_final_goal = true;
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9603), unit);
    let dest = Vec3::new(80.0, 0.0, 80.0);
    assert!(logic.apply_computed_unit_path(
        ObjectId(9603),
        Vec3::new(3.0, 0.0, 3.0),
        dest,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::new(3.0, 0.0, 3.0), dest], vec![1, 1]),
        false,
    ));
    let obj = logic.objects.get(&ObjectId(9603)).expect("ranger");
    // AIPathfind.cpp getRadiusAndCenter sizes the goal square from the
    // geometry bounding circle, not the selection radius.
    let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(
        obj.geometry_info().bounding_circle_radius(),
        logic.pathfinding_system.grid.grid_size(),
    );
    let cell = logic
        .pathfinding_system
        .grid
        .cell_for_unit_position(dest, center);
    assert_eq!(obj.motion.navigation.pathfind_goal_cell, (cell.x, cell.y));
    assert_ne!(obj.motion.navigation.pathfind_goal_cell, (-1, -1));
}

#[test]
fn safe_path_does_not_register_a_goal_cell() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9604), Team::USA);
    unit.display.selection_radius = 8.0;
    unit.motion.navigation.pathfind_goal_cell = (-1, -1);
    unit.motion.navigation.is_safe_path = true;
    unit.motion.navigation.is_final_goal = false;
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9604), unit);
    let dest = Vec3::new(80.0, 0.0, 80.0);
    assert!(logic.apply_computed_unit_path(
        ObjectId(9604),
        Vec3::new(3.0, 0.0, 3.0),
        dest,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::new(3.0, 0.0, 3.0), dest], vec![1, 1]),
        false,
    ));
    let obj = logic.objects.get(&ObjectId(9604)).expect("ranger");
    assert_eq!(
        obj.motion.navigation.pathfind_goal_cell,
        (-1, -1),
        "doPathfind returns before updateGoal on a safe path"
    );
}

#[test]
fn non_final_path_does_not_register_a_goal_cell() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9605), Team::USA);
    unit.display.selection_radius = 8.0;
    unit.motion.navigation.pathfind_goal_cell = (-1, -1);
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9605), unit);
    let dest = Vec3::new(80.0, 0.0, 80.0);
    assert!(logic.apply_computed_unit_path(
        ObjectId(9605),
        Vec3::new(3.0, 0.0, 3.0),
        dest,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::new(3.0, 0.0, 3.0), dest], vec![1, 1]),
        false,
    ));
    let obj = logic.objects.get(&ObjectId(9605)).expect("ranger");
    assert_eq!(
        obj.motion.navigation.pathfind_goal_cell,
        (-1, -1),
        "requestPath(..., false) must not updateGoal"
    );
}

#[test]
fn waited_path_removes_the_goal_when_not_adjusting() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9608), Team::USA);
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    unit.display.selection_radius = 8.0;
    unit.motion.navigation.is_final_goal = true;
    unit.motion.navigation.pathfind_goal_cell = (-1, -1);
    unit.set_position(Vec3::new(3.0, 0.0, 3.0));
    logic.objects.insert(ObjectId(9608), unit);
    let dest = Vec3::new(80.0, 0.0, 80.0);
    assert!(logic.apply_computed_unit_path(
        ObjectId(9608),
        Vec3::new(3.0, 0.0, 3.0),
        dest,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::new(3.0, 0.0, 3.0), dest], vec![1, 1]),
        false,
    ));
    let cell = {
        let obj = logic.objects.get(&ObjectId(9608)).expect("ranger");
        let cell = crate::game_logic::pathfinding::GridPos::new(
            obj.motion.navigation.pathfind_goal_cell.0,
            obj.motion.navigation.pathfind_goal_cell.1,
        );
        assert_ne!(obj.motion.navigation.pathfind_goal_cell, (-1, -1));
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), 9608);
        cell
    };
    if let Some(obj) = logic.objects.get_mut(&ObjectId(9608)) {
        obj.set_status_parachuting(true);
    }
    logic.on_waited_path_arrived(ObjectId(9608));
    let obj = logic.objects.get(&ObjectId(9608)).expect("ranger");
    assert_eq!(obj.motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), 0);
}

#[test]
fn failed_move_path_returns_to_idle() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9609), Team::USA);
    unit.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    unit.motion.navigation.waiting_for_path = true;
    logic.objects.insert(ObjectId(9609), unit);
    logic.on_waited_path_failed(ObjectId(9609)).unwrap();
    let obj = logic.objects.get(&ObjectId(9609)).expect("ranger");
    assert!(!obj.motion.navigation.waiting_for_path);
    assert_eq!(obj.ai_state(), AIState::Idle);

    let mut attacker = Object::new(ThingTemplate::new("Ranger"), ObjectId(9610), Team::USA);
    attacker.set_ai_state(
        AIState::Attacking,
        logic.timing.frame,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    attacker.motion.navigation.waiting_for_path = true;
    logic.objects.insert(ObjectId(9610), attacker);
    logic.on_waited_path_failed(ObjectId(9610)).unwrap();
    let obj = logic.objects.get(&ObjectId(9610)).expect("attacker");
    assert!(!obj.motion.navigation.waiting_for_path);
    assert_eq!(obj.ai_state(), AIState::Attacking);
}

#[test]
fn fast_repath_waits_one_logic_second() {
    let mut unit = Object::new(ThingTemplate::new("Ranger"), ObjectId(9620), Team::USA);
    assert!(unit.begin_request_move_path(Vec3::new(10.0, 0.0, 0.0), 100));
    assert_eq!(unit.motion.navigation.path_timestamp, 0);
    assert!(unit.begin_request_move_path(Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
    unit.motion.navigation.path_timestamp = 100;
    assert!(!unit.begin_request_move_path(Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 132);
    assert!(unit.motion.navigation.waiting_for_path);
    unit.motion.navigation.queue_for_path_frame = 0;
    assert!(unit.begin_request_move_path(Vec3::new(30.0, 0.0, 0.0), 103));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)]);
    unit.motion.blocking.is_blocked_and_stuck = true;
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.num_frames_blocked = 12;
    unit.motion.navigation.path_timestamp = 200;
    assert!(!unit.begin_request_move_path(Vec3::new(40.0, 0.0, 0.0), 202));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 232);
    assert_eq!(unit.motion.collision.ignore_collisions_until_frame, 262);
    assert_eq!(unit.motion.blocking.num_frames_blocked, 0);
    assert!(!unit.motion.blocking.is_blocked);
    assert!(!unit.motion.blocking.is_blocked_and_stuck);
    assert_eq!(unit.movement.path.len(), 2);
    unit.movement.clear_path();
    unit.motion.blocking.is_blocked_and_stuck = true;
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.num_frames_blocked = 8;
    unit.motion.collision.ignore_collisions_until_frame = 0;
    unit.motion.navigation.path_timestamp = 300;
    assert!(!unit.begin_request_move_path(Vec3::new(50.0, 0.0, 0.0), 302));
    assert_eq!(unit.motion.collision.ignore_collisions_until_frame, 0);
    assert_eq!(unit.motion.blocking.num_frames_blocked, 8);
    assert!(unit.motion.blocking.is_blocked);
    assert!(unit.motion.blocking.is_blocked_and_stuck);
}

#[test]
fn flying_non_aircraft_gets_a_two_node_quick_path() {
    let mut logic = GameLogic::new();
    logic.timing.frame = 15;
    let id = ObjectId(9641);
    let mut unit = Object::new(ThingTemplate::new("Hover"), id, Team::USA);
    unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    unit.movement.max_speed = 20.0;
    unit.motion.blocking.num_frames_blocked = 9;
    unit.motion.blocking.is_blocked_and_stuck = true;
    unit.set_position(Vec3::new(10.0, 5.0, 10.0));
    logic.objects.insert(id, unit);
    let dest = Vec3::new(80.0, 20.0, 40.0);
    assert!(logic.assign_unit_path(id, dest, &[]));
    let obj = logic.objects.get(&id).expect("hover");
    assert_eq!(obj.movement.path.len(), 2);
    assert_eq!(obj.movement.path[0], Vec3::new(10.0, 20.0, 10.0));
    assert_eq!(obj.movement.path[1], dest);
    assert_eq!(obj.motion.navigation.path_timestamp, 15);
    assert_eq!(obj.motion.blocking.num_frames_blocked, 0);
    assert!(!obj.motion.blocking.is_blocked_and_stuck);
    assert!(!obj.motion.navigation.waiting_for_path);
    let mut approach = Object::new(ThingTemplate::new("Ranger"), ObjectId(9642), Team::USA);
    let first = Vec3::new(20.0, 0.0, 0.0);
    assert!(approach.begin_request_approach_path(first, 10));
    let kept = vec![Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)];
    approach.movement.set_path_coords(kept.clone());
    approach.motion.navigation.path_timestamp = 10;
    assert!(!approach.begin_request_approach_path(Vec3::new(40.0, 0.0, 0.0), 12));
    assert_eq!(approach.motion.navigation.queue_for_path_frame, 72);
    assert_eq!(approach.movement.path.coords(), kept);
    let jet_id = ObjectId(9643);
    let mut jet_tmpl = ThingTemplate::new("Jet");
    jet_tmpl.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(jet_tmpl, jet_id, Team::USA);
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.movement.max_speed = 40.0;
    jet.set_position(Vec3::new(0.0, 30.0, 0.0));
    logic.objects.insert(jet_id, jet);
    let jet_dest = Vec3::new(90.0, 40.0, 20.0);
    assert!(logic.assign_unit_path(jet_id, jet_dest, &[]));
    let jet = logic.objects.get(&jet_id).expect("jet");
    assert!(!jet.motion.navigation.waiting_for_path);
    assert!(jet.movement.path.len() >= 2);
    assert!((jet.movement.path[0].y - jet_dest.y).abs() < 0.01);
    assert_eq!(jet.movement.path.last().copied(), Some(jet_dest));
    {
        let jet = logic.objects.get_mut(&jet_id).expect("jet");
        jet.movement.path_cursor = jet.movement.path.cursor_at_ordinal(1);
        jet.motion.blocking.num_frames_blocked = 4;
        jet.motion.blocking.is_blocked_and_stuck = true;
    }
    let stamp = logic.objects.get(&jet_id).expect("jet").motion.navigation.path_timestamp;
    let kept = logic
        .objects
        .get(&jet_id)
        .expect("jet")
        .movement
        .path
        .clone();
    assert!(logic.assign_unit_path(jet_id, jet_dest, &[]));
    let jet = logic.objects.get(&jet_id).expect("jet");
    assert_eq!(jet.movement.path.cursor_ordinal(&jet.movement.path_cursor), 1);
    assert_eq!(jet.motion.navigation.path_timestamp, stamp);
    assert_eq!(jet.motion.blocking.num_frames_blocked, 4);
    assert!(jet.motion.blocking.is_blocked_and_stuck);
    assert_eq!(jet.movement.path, kept);
}

#[test]
fn parachute_non_final_goal_keeps_the_raw_line() {
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(true);
    let id = ObjectId(9644);
    let mut tmpl = ThingTemplate::new("Pilot");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.set_status_parachuting(true);
    unit.motion.navigation.is_final_goal = false;
    unit.movement.max_speed = 20.0;
    unit.set_position(Vec3::new(10.0, 0.0, 10.0));
    logic.objects.insert(id, unit);
    let dest = Vec3::new(83.0, 0.0, 17.0);
    assert!(logic.assign_unit_path(id, dest, &[]));
    let _ = logic.process_pathfind_queue();
    let path = logic.objects.get(&id).expect("pilot").movement.path.clone();
    assert_eq!(path.len(), 2, "{path:?}");
    assert_eq!(path.last().copied(), Some(dest));
}

#[test]
fn ultra_accurate_path_ends_on_the_ordered_point() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9701);
    let mut unit = Object::new(ThingTemplate::new("Dozer"), id, Team::USA);
    bind_fixture_locomotor(&mut unit, "AmericaVehicleDozerLocomotor");
    unit.motion.locomotor.ultra_accurate = true;
    unit.movement.max_speed = 10.0;
    logic.objects.insert(id, unit);
    let ordered = Vec3::new(43.0, 1.0, 2.0);
    let snapped = Vec3::new(40.0, 0.0, 0.0);
    assert!(logic.apply_computed_unit_path(
        id,
        Vec3::ZERO,
        ordered,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::ZERO, snapped], vec![1, 1]),
        true,
    ));
    {
        let unit = logic.objects.get(&id).unwrap();
        assert_eq!(unit.movement.path.last().copied(), Some(ordered));
        assert_eq!(
            unit.motion.locomotor.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::PositionOnPath
        );
        assert_eq!(unit.motion.locomotor.locomotor_goal_angle, 0.0);
    }
    if let Some(unit) = logic.objects.get_mut(&id) {
        unit.set_locomotor_goal_none();
        unit.motion.locomotor.locomotor_goal_angle = 1.5;
    }
    assert!(logic.apply_computed_unit_path(
        id,
        Vec3::ZERO,
        ordered,
        crate::game_logic::pathfinding::PathRoute::from_layered(vec![Vec3::ZERO, snapped], vec![1, 1]),
        false,
    ));
    {
        let unit = logic.objects.get(&id).unwrap();
        assert_eq!(unit.movement.path.last().copied(), Some(snapped));
        assert_eq!(
            unit.motion.locomotor.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::PositionOnPath
        );
        assert_eq!(unit.motion.locomotor.locomotor_goal_angle, 0.0);
    }
}

#[test]
fn stuck_failed_search_snaps_and_waits_one_second() {
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(true);
    let id = ObjectId(9710);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, id, Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Other);
    unit.movement.max_speed = 20.0;
    unit.motion.navigation.is_final_goal = true;
    unit.set_position(Vec3::new(10.0, 0.0, 10.0));
    let kept = vec![Vec3::new(10.0, 0.0, 10.0), Vec3::new(20.0, 0.0, 10.0)];
    unit.movement.set_path_coords(kept.clone());
    unit.motion.blocking.num_frames_blocked = 8;
    unit.motion.navigation.path_extra_distance = 100.0;
    unit.motion.locomotor.desired_speed = 5.0;
    unit.motion.locomotor.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionExplicit;
    logic.objects.insert(id, unit);
    let w = logic.pathfinding_system.grid.width();
    let h = logic.pathfinding_system.grid.height();
    for x in 0..w {
        for y in 0..h {
            logic.pathfinding_system.grid.set_cell_type(
                crate::game_logic::pathfinding::GridPos::new(x, y),
                generals_sim::pathfinding::PathfindCellType::Impassable,
            );
        }
    }
    let far = Vec3::new(80.0, 0.0, 80.0);
    // A mobile unit that is not stuck drops its path (AIUpdate.cpp:1654-1656);
    // the invalid destination skips findPath (:1698-1701), and with no path
    // left findClosestPath runs and sets m_retryPath (:1713-1718). From an
    // invalid start cell that search tunnels (AIPathfind.cpp:8726-8737,
    // 6221-6249) to the clipped goal cell and builds a path (:8790-8830), so
    // the request succeeds and nothing snaps.
    assert!(logic.assign_unit_path_for_test(id, far, &[]));
    let unit = logic.objects.get(&id).expect("ranger");
    assert!(!unit.movement.path.is_empty());
    assert!(!unit.motion.navigation.final_position.is_pending());
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
    assert!(!unit.motion.navigation.waiting_for_path);
    assert!(unit.motion.blocking.retry_path, "AIUpdate.cpp:1717 after findClosestPath");
    assert!(!unit.motion.blocking.is_blocked_and_stuck);
    assert_eq!(unit.motion.blocking.num_frames_blocked, 0);
    assert_eq!(
        unit.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionOnPath
    );
    let mut stuck_tmpl = ThingTemplate::new("Ranger");
    stuck_tmpl.add_kind_of(KindOf::Infantry);
    let mut stuck = Object::new(stuck_tmpl, ObjectId(9714), Team::USA);
    hand_locomotor(&mut stuck, LocomotorAppearance::Other);
    stuck.movement.max_speed = 20.0;
    stuck.motion.navigation.is_final_goal = true;
    stuck.set_position(Vec3::new(10.0, 0.0, 10.0));
    stuck.movement.set_path_coords(kept.clone());
    stuck.motion.blocking.is_blocked_and_stuck = true;
    stuck.motion.blocking.num_frames_blocked = 8;
    stuck.motion.navigation.path_extra_distance = 100.0;
    stuck.motion.locomotor.desired_speed = 5.0;
    logic.objects.insert(ObjectId(9714), stuck);
    assert!(!logic.assign_unit_path_for_test(ObjectId(9714), far, &[]));
    let stuck = logic.objects.get(&ObjectId(9714)).expect("stuck");
    assert!(stuck.movement.path.is_empty());
    assert!(!stuck.motion.navigation.final_position.is_pending());
    assert_eq!(stuck.motion.navigation.queue_for_path_frame, 30);
    assert!(stuck.motion.navigation.waiting_for_path);
    assert_eq!(stuck.motion.navigation.requested_destination, Some(far));
    assert_eq!(stuck.motion.navigation.path_extra_distance, 100.0);
    assert_eq!(stuck.motion.locomotor.desired_speed, 5.0);

    let mut open_tmpl = ThingTemplate::new("Ranger");
    open_tmpl.add_kind_of(KindOf::Infantry);
    let mut open = Object::new(open_tmpl, ObjectId(9712), Team::USA);
    hand_locomotor(&mut open, LocomotorAppearance::Other);
    open.movement.max_speed = 20.0;
    open.motion.navigation.is_final_goal = true;
    open.set_position(Vec3::new(10.0, 0.0, 10.0));
    open.motion.blocking.num_frames_blocked = 6;
    open.motion.blocking.is_blocked_and_stuck = true;
    logic.objects.insert(ObjectId(9712), open);
    // Stuck without a path: there is nothing to snap back from (the snap needs
    // m_path, AIUpdate.cpp:1733), so findClosestPath runs with blocked=TRUE
    // (:1713-1718) and tunnels to the goal like the first unit.
    assert!(logic.assign_unit_path_for_test(ObjectId(9712), far, &[]));
    let open = logic.objects.get(&ObjectId(9712)).expect("open");
    assert!(!open.movement.path.is_empty());
    assert!(!open.motion.navigation.final_position.is_pending());
    assert_eq!(open.motion.navigation.queue_for_path_frame, 0);
    assert!(open.motion.blocking.retry_path, "AIUpdate.cpp:1717 after findClosestPath");
    assert_eq!(open.motion.blocking.num_frames_blocked, 0);
    assert!(!open.motion.blocking.is_blocked_and_stuck);

    let mut here_tmpl = ThingTemplate::new("Ranger");
    here_tmpl.add_kind_of(KindOf::Infantry);
    let mut here = Object::new(here_tmpl, ObjectId(9713), Team::USA);
    hand_locomotor(&mut here, LocomotorAppearance::Other);
    here.movement.max_speed = 20.0;
    here.motion.navigation.is_final_goal = true;
    here.set_position(Vec3::new(10.0, 0.0, 10.0));
    here.movement.set_path_coords(kept.clone());
    here.motion.blocking.num_frames_blocked = 4;
    here.motion.blocking.is_blocked_and_stuck = true;
    logic.objects.insert(ObjectId(9713), here);
    assert!(!logic.assign_unit_path_for_test(ObjectId(9713), Vec3::new(10.05, 0.0, 10.0), &[],));
    let here = logic.objects.get(&ObjectId(9713)).expect("here");
    assert_eq!(here.movement.path.coords(), kept);
    assert!(!here.motion.navigation.final_position.is_pending());
    assert_eq!(here.motion.blocking.num_frames_blocked, 0);
    assert!(!here.motion.blocking.is_blocked_and_stuck);
}

#[test]
fn stopping_clears_the_moving_model_condition() {
    use crate::game_logic::host_enum_table_residual::{MC_BIT_MOVING, moving_model_bit};
    let mut unit = Object::new(ThingTemplate::new("Ranger"), ObjectId(9720), Team::USA);
    let mc = 1u128 << MC_BIT_MOVING;
    let dock = 1u128 << moving_model_bit();
    unit.model_condition_bits |= mc | dock;
    unit.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    unit.set_status_moving(true);
    assert_ne!(unit.model_condition_bits & mc, 0);
    unit.stop_moving(&mut ObjectAudio::record(&mut Vec::new()));
    assert_eq!(unit.model_condition_bits & mc, 0);
    assert_eq!(unit.model_condition_bits & dock, 0);
    assert!(!unit.status.moving);
    assert_eq!(unit.ai_state(), AIState::Moving);
}

#[test]
fn unpinched_pathfinder_cliff_sets_climb_or_rappel() {
    use crate::game_logic::host_enum_table_residual::{climbing_model_bit, rappelling_model_bit};
    let mut unit = Object::new(ThingTemplate::new("Infantry"), ObjectId(9721), Team::USA);
    unit.motion.surface.cell_is_cliff = true;
    unit.stamp_internal_move_cliff_model(true);
    let climb = 1u128 << climbing_model_bit();
    let rappel = 1u128 << rappelling_model_bit();
    assert_ne!(unit.model_condition_bits & climb, 0);
    assert_eq!(unit.model_condition_bits & rappel, 0);
    unit.motion.locomotor.moving_backwards = true;
    unit.stamp_internal_move_cliff_model(true);
    assert_eq!(unit.model_condition_bits & climb, 0);
    assert_ne!(unit.model_condition_bits & rappel, 0);
    unit.stamp_internal_move_cliff_model(false);
    assert_eq!(unit.model_condition_bits & (climb | rappel), 0);
    assert!(!unit.status.moving);
}

#[test]
fn flying_projectile_repaths_to_a_moved_goal_every_frame() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9722);
    let mut tmpl = ThingTemplate::new("Missile");
    tmpl.add_kind_of(KindOf::Projectile);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    unit.movement.max_speed = 40.0;
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    unit.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::new(10.0, 20.0, 0.0)]);
    let goal = Vec3::new(80.0, 30.0, 40.0);
    unit.motion.navigation.requested_destination = Some(goal);
    unit.motion.navigation.path_timestamp = 100;

    logic.objects.insert(id, unit);
    logic.timing.frame = 50;
    let _ = logic.update_movement(&[id], 1.0 / 30.0);
    let unit = logic.objects.get(&id).expect("missile");
    assert_eq!(unit.motion.navigation.path_timestamp, 50);
    assert_eq!(unit.movement.path.last().copied(), Some(goal));
    assert_eq!(
        unit.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionOnPath
    );
    let close_id = ObjectId(9723);
    let mut close_tmpl = ThingTemplate::new("Missile");
    close_tmpl.add_kind_of(KindOf::Projectile);
    let mut close = Object::new(close_tmpl, close_id, Team::USA);
    close.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    close.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    close.movement.max_speed = 40.0;
    close.set_position(Vec3::new(0.0, 20.0, 0.0));
    close.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    let close_goal = Vec3::new(10.1, 20.0, 0.0);
    close.movement.set_path_coords(vec![Vec3::ZERO, close_goal]);
    close.motion.navigation.requested_destination = Some(close_goal);
    close.motion.navigation.path_timestamp = 100;
    logic.objects.insert(close_id, close);
    let _ = logic.update_movement(&[close_id], 1.0 / 30.0);
    let close = logic.objects.get(&close_id).expect("close");
    assert_eq!(close.motion.navigation.path_timestamp, 100);
    assert_eq!(close.movement.path.last().copied(), Some(close_goal));
    assert_eq!(
        close.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionOnPath
    );
    let attack_id = ObjectId(9724);
    let mut attack_tmpl = ThingTemplate::new("Missile");
    attack_tmpl.add_kind_of(KindOf::Projectile);
    let mut attack = Object::new(attack_tmpl, attack_id, Team::USA);
    attack.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    attack.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    attack.movement.max_speed = 40.0;
    attack.set_position(Vec3::new(0.0, 20.0, 0.0));
    attack.set_ai_state(
        AIState::Attacking,
        logic.timing.frame,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    let attack_path = vec![Vec3::ZERO, Vec3::new(12.0, 20.0, 0.0)];
    attack.movement.set_path_coords(attack_path.clone());
    attack.motion.navigation.requested_destination = Some(Vec3::new(90.0, 30.0, 10.0));
    attack.set_locomotor_goal_position_explicit(Vec3::new(4.0, 0.0, 0.0));
    attack.motion.navigation.path_timestamp = 100;
    logic.objects.insert(attack_id, attack);
    let _ = logic.update_movement(&[attack_id], 1.0 / 30.0);
    let attack = logic.objects.get(&attack_id).expect("attack");
    assert_eq!(attack.movement.path.coords(), attack_path);
    assert_eq!(attack.motion.navigation.path_timestamp, 100);
    assert_eq!(
        attack.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionExplicit
    );
}

#[test]
fn field_detour_replaces_only_the_threatened_leg_and_respects_exact_orders() {
    use generals_sim::environment::landscape::Deposit;
    let mut w = GameLogic::new();
    let id = ObjectId(90);
    let mut t = ThingTemplate::new("Ranger");
    t.add_kind_of(KindOf::Infantry).set_health(100.);
    let mut u = Object::new(t, id, Team::USA);
    let start = Vec3::new(15., 0., 75.);
    let via = Vec3::new(125., 0., 75.);
    let goal = Vec3::new(125., 0., 145.);
    u.set_position(start);
    u.movement.max_speed = 20.;
    u.set_ai_state(
        AIState::Moving,
        0,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    u.movement.set_path_coords(vec![start, via, goal]);
    u.movement.path_cursor = u.movement.path.cursor_at_ordinal(1);
    u.motion.navigation.requested_destination = Some(goal);
    u.motion.navigation.path_goal_position = Some(goal);
    u.motion.navigation.is_exact_path = true;
    w.objects.insert(id, u);
    w.timing.frame = 18;
    w.pathfinding_system.set_pathfind_cells_per_frame(10000);
    w.battle.environment.landscape
        .ground
        .deposit(glam::Vec2::splat(72.), Deposit::Heat, 4.);
    w.pathfinding_system
        .grid
        .observe_landscape(&w.battle.environment.landscape.ground);
    w.reconsider_exposed_moves(&[id]);
    assert_eq!(w.objects[&id].movement.path.len(), 3);
    w.objects.get_mut(&id).unwrap().motion.navigation.is_exact_path = false;
    w.reconsider_exposed_moves(&[id]);
    let o = &w.objects[&id];
    assert!(o.movement.path.len() > 3, "{:?}", o.movement.path);
    assert!(o.movement.path.iter().any(|p| *p == via));
    assert_eq!(o.movement.path.last(), Some(&goal));
    assert_eq!(o.motion.navigation.requested_destination, Some(goal));
}

#[test]
fn field_detour_sees_around_a_turn_without_cutting_the_waypoint() {
    use generals_sim::environment::landscape::Deposit;
    let mut world = GameLogic::new();
    let id = ObjectId(90);
    let mut template = ThingTemplate::new("Ranger");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let mut unit = Object::new(template, id, Team::USA);
    let start = Vec3::new(15., 0., 55.);
    let corner = Vec3::new(15., 0., 75.);
    let via = Vec3::new(125., 0., 75.);
    let goal = Vec3::new(125., 0., 145.);
    unit.set_position(start);
    unit.movement.max_speed = 20.;
    unit.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    unit.movement.set_path_coords(vec![start, corner, via, goal]);
    let cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.movement.path_cursor = cursor;
    unit.movement.target_position = Some(corner);
    unit.motion.navigation.requested_destination = Some(goal);
    world.objects.insert(id, unit);
    world.timing.frame = 18;
    world.pathfinding_system.set_pathfind_cells_per_frame(10000);
    world.battle.environment.landscape.ground.deposit(glam::Vec2::splat(72.), Deposit::Heat, 4.);
    world.pathfinding_system.grid.observe_landscape(&world.battle.environment.landscape.ground);
    world.reconsider_exposed_moves(&[id]);
    let unit = &world.objects[&id];
    let route = &unit.movement.path;
    assert_eq!(unit.movement.path_cursor, cursor);
    assert_eq!(unit.movement.target_position, Some(corner));
    assert_eq!(route[1], corner);
    assert!(route.len() > 4);
    assert_eq!(route[route.len() - 2], via);
    assert_eq!(route.last(), Some(&goal));
    assert_eq!(unit.motion.navigation.requested_destination, Some(goal));
}

#[test]
fn move_state_repaths_after_ten_frames_when_the_goal_moves() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9725);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.movement.max_speed = 20.0;
    unit.set_position(Vec3::ZERO);
    unit.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    let old = Vec3::new(30.0, 0.0, 0.0);
    let next = Vec3::new(120.0, 0.0, 40.0);
    unit.movement.set_path_coords(vec![Vec3::ZERO, old]);
    unit.motion.navigation.path_goal_position = Some(old);
    unit.motion.navigation.requested_destination = Some(next);
    unit.motion.navigation.path_timestamp = 0;
    logic.objects.insert(id, unit);
    logic.timing.frame = 5;
    let _ = logic.update_movement(&[id], 1.0 / 30.0);
    assert_eq!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .movement
            .path
            .last()
            .copied(),
        Some(old)
    );
    logic.timing.frame = 20;
    let _ = logic.update_movement(&[id], 1.0 / 30.0);
    let unit = logic.objects.get(&id).expect("ranger");
    assert_eq!(unit.motion.navigation.path_goal_position, Some(next));
    let last = unit.movement.path.last().copied().unwrap_or(Vec3::ZERO);
    assert!(
        last.distance(next) < 15.0,
        "goal moved, path should follow, got {last:?}"
    );
}

#[test]
fn arrival_clears_locomotor_goal_only_when_adjusting() {
    let mut logic = GameLogic::new();
    let here = Vec3::new(20.0, 0.0, 0.0);
    let explicit = Vec3::new(5.0, 0.0, 0.0);
    let mut keep_tmpl = ThingTemplate::new("Ranger");
    keep_tmpl.add_kind_of(KindOf::Infantry);
    let mut keep = Object::new(keep_tmpl, ObjectId(9726), Team::USA);
    hand_locomotor(&mut keep, LocomotorAppearance::Other);
    keep.movement.max_speed = 20.0;
    keep.set_position(here);
    keep.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    keep.movement.set_path_coords(vec![Vec3::ZERO, here]);
    keep.movement.path_cursor = keep.movement.path.cursor_at_ordinal(1);
    keep.set_status_parachuting(true);
    keep.motion.navigation.is_final_goal = true;
    keep.set_locomotor_goal_position_explicit(explicit);
    logic.objects.insert(ObjectId(9726), keep);
    let _ = logic.update_movement(&[ObjectId(9726)], 1.0 / 30.0);
    assert_eq!(
        logic
            .objects
            .get(&ObjectId(9726))
            .unwrap()
            .motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionExplicit
    );
    let mut clear_tmpl = ThingTemplate::new("Ranger");
    clear_tmpl.add_kind_of(KindOf::Infantry);
    let mut clear = Object::new(clear_tmpl, ObjectId(9727), Team::USA);
    hand_locomotor(&mut clear, LocomotorAppearance::Other);
    clear.movement.max_speed = 20.0;
    clear.set_position(here);
    clear.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    clear.movement.set_path_coords(vec![Vec3::ZERO, here]);
    clear.movement.path_cursor = clear.movement.path.cursor_at_ordinal(1);
    clear.motion.navigation.is_final_goal = false;
    clear.set_locomotor_goal_position_explicit(explicit);
    logic.objects.insert(ObjectId(9727), clear);
    let _ = logic.update_movement(&[ObjectId(9727)], 1.0 / 30.0);
    assert_eq!(
        logic
            .objects
            .get(&ObjectId(9727))
            .unwrap()
            .motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );
}

#[test]
fn zero_delta_arrival_keeps_goal_unless_adjusting() {
    let mut logic = GameLogic::new();
    let here = Vec3::new(20.0, 0.0, 0.0);
    let explicit = Vec3::new(5.0, 0.0, 0.0);
    let mut keep_tmpl = ThingTemplate::new("Ranger");
    keep_tmpl.add_kind_of(KindOf::Infantry);
    let mut keep = Object::new(keep_tmpl, ObjectId(9728), Team::USA);
    keep.movement.max_speed = 20.0;
    keep.set_position(here);
    keep.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    keep.movement.set_path_coords(vec![Vec3::ZERO, here]);
    keep.movement.path_cursor = keep.movement.path.cursor_at_ordinal(1);
    keep.motion.navigation.is_final_goal = false;
    keep.set_adjust_destinations(false);
    keep.set_locomotor_goal_position_explicit(explicit);
    logic.objects.insert(ObjectId(9728), keep);
    let _ = logic.update_movement(&[ObjectId(9728)], 1.0 / 30.0);
    assert_eq!(
        logic
            .objects
            .get(&ObjectId(9728))
            .unwrap()
            .motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionExplicit
    );
    let mut clear_tmpl = ThingTemplate::new("Ranger");
    clear_tmpl.add_kind_of(KindOf::Infantry);
    let mut clear = Object::new(clear_tmpl, ObjectId(9729), Team::USA);
    clear.movement.max_speed = 20.0;
    clear.set_position(here);
    clear.set_ai_state(AIState::Moving, logic.timing.frame, &mut ObjectAudio::record(&mut Vec::new()));
    clear.movement.clear_path();
    clear.movement.target_position = Some(here);
    clear.set_status_parachuting(true);
    clear.motion.navigation.is_final_goal = true;
    clear.set_locomotor_goal_position_explicit(explicit);
    logic.objects.insert(ObjectId(9729), clear);
    let _ = logic.update_movement(&[ObjectId(9729)], 1.0 / 30.0);
    assert_eq!(
        logic
            .objects
            .get(&ObjectId(9729))
            .unwrap()
            .motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::PositionExplicit
    );
}

#[test]
fn entering_move_clears_blocked_frames() {
    let mut unit = Object::new(ThingTemplate::new("Ranger"), ObjectId(9640), Team::USA);
    unit.motion.blocking.num_frames_blocked = 12;
    unit.motion.blocking.is_blocked_and_stuck = true;
    unit.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    assert_eq!(unit.motion.blocking.num_frames_blocked, 0);
    assert!(!unit.motion.blocking.is_blocked_and_stuck);
    assert!(unit.status.moving);
    unit.motion.blocking.num_frames_blocked = 9;
    unit.motion.blocking.is_blocked_and_stuck = true;
    unit.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    assert_eq!(
        unit.motion.blocking.num_frames_blocked, 9,
        "staying in Moving is not another onEnter"
    );
    assert!(unit.motion.blocking.is_blocked_and_stuck);
}
