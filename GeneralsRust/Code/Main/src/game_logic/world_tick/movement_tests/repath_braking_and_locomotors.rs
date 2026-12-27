//! Host movement regression fixtures — repath braking and locomotors.
use generals_sim::object::locomotor::FinalPosition;
use super::*;

#[test]
fn locomotor_layer_uses_receiving_bridge_and_raw_predecessor() {
    use crate::game_logic::pathfinding::PathRoute;
    let id = ObjectId(9634);
    let mut worlds = Vec::new();
    for deck_height in [20.0, 80.0] {
        let mut world = GameLogic::new();
        world.pathfinding_system =
            crate::game_logic::pathfinding::PathfindingSystem::new(200.0, 120.0);
        world.pathfinding_system.grid.stamp_bridge_deck(
            Vec3::new(30.0, deck_height, 40.0),
            Vec3::new(30.0, deck_height, 60.0),
            Vec3::new(130.0, deck_height, 40.0),
            Vec3::new(130.0, deck_height, 60.0),
            false,
            &PathfindingGround::Flat(0.0),
        );
        let mut unit = ranger_at(id.0, Vec3::new(55.0, 20.0, 50.0));
        bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
        assert!(PathfindingGrid::is_doing_ground_movement_full(&unit));
        assert_eq!(
            world.pathfinding_system.grid.object_interacts_with_bridge_layer(
                unit.get_position(), unit.geometry_info().minor_radius, unit.pathfind_layer, 2,
            ),
            deck_height == 20.0,
        );
        let route = PathRoute::from_layered(
            vec![
                Vec3::new(30.0, 20.0, 50.0),
                Vec3::new(50.0, 20.0, 50.0),
                Vec3::new(70.0, 20.0, 50.0),
                Vec3::new(130.0, 20.0, 50.0),
            ],
            vec![2, 2, 1, 1],
        );
        let mut nodes = route.nodes().to_vec();
        nodes[0].next_optimized = Some(2);
        let route = PathRoute::from_nodes(nodes, route.blocked_by_ally).expect("valid route topology");
        unit.movement.path = route;
        unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
        unit.movement.target_position = Some(Vec3::new(70.0, 20.0, 50.0));
        unit.set_locomotor_goal_position_on_path();
        unit.set_status_moving(true);
        world.objects.insert(id, unit);
        worlds.push(world);
    }
    for world in &mut worlds {
        world.update_movement_locomotor_pass(&[id], 0.0).unwrap();
    }
    assert_eq!(worlds[0].objects.get(&id).unwrap().pathfind_layer, 2);
    assert_eq!(worlds[1].objects.get(&id).unwrap().pathfind_layer, 1);

    // The next optimized segment starts at the ground node, whose raw
    // predecessor is the skipped bridge node. It must leave the bridge even
    // though the first optimized node still has the bridge layer.
    for world in &mut worlds {
        world.set_fixture_object_position(id, Vec3::new(85.0, 20.0, 50.0));
        world.update_movement_locomotor_pass(&[id], 0.0).unwrap();
        let unit = world.objects.get(&id).unwrap();
        assert_eq!(unit.pathfind_layer, 1);
        assert_eq!(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor), 2);
        assert_eq!(unit.movement.path.len(), 3);
        assert!(unit.status.moving, "movement must continue after the skipped raw node");
        world.set_fixture_object_position(id, Vec3::new(95.0, 20.0, 50.0));
        world.update_movement_locomotor_pass(&[id], 0.0).unwrap();
        let unit = world.objects.get(&id).unwrap();
        assert_eq!(unit.pathfind_layer, 1);
        assert_eq!(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor), 2);
        assert!(unit.status.moving);
    }
}

#[test]
fn batched_repaths_install_each_units_own_searched_layers() {
    let mut logic = GameLogic::new();
    logic.pathfinding_system =
        crate::game_logic::pathfinding::PathfindingSystem::new(200.0, 120.0);
    logic.pathfinding_system.grid.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &PathfindingGround::Flat(0.0),
    );
    logic.pathfinding_system.grid.rebuild_path_zones();
    let mut ids = Vec::new();
    for (id, height, z, layer) in [(9635, 0.0, 45.0, 1), (9636, 20.0, 55.0, 2)] {
        let id = ObjectId(id);
        let mut unit = ranger_at(id.0, Vec3::new(45.0, height, z));
        unit.pathfind_layer = layer;
        unit.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
        unit.requested_destination = Some(Vec3::new(115.0, height, z));
        unit.is_final_goal = true;
        unit.set_status_moving(true);
        logic.objects.insert(id, unit);
        ids.push(id);
    }
    logic.update_movement_locomotor_pass(&ids, 0.0).unwrap();
    let ground = logic.objects.get(&ids[0]).unwrap();
    let bridge = logic.objects.get(&ids[1]).unwrap();
    assert!(ground.movement.path.len() >= 2);
    assert_eq!(ground.movement.path.len(), bridge.movement.path.len());
    assert!((0..ground.movement.path.len()).all(|i| ground.movement.path.optimized_layer(i) == Some(1)));
    assert!((0..bridge.movement.path.len()).all(|i| bridge.movement.path.optimized_layer(i) == Some(2)));
}

#[test]
fn appended_waypoint_keeps_existing_and_searched_bridge_layers() {
    let mut logic = GameLogic::new();
    logic.pathfinding_system =
        crate::game_logic::pathfinding::PathfindingSystem::new(200.0, 120.0);
    logic.pathfinding_system.grid.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &PathfindingGround::Flat(0.0),
    );
    logic.pathfinding_system.grid.rebuild_path_zones();
    let id = ObjectId(9637);
    let start = Vec3::new(45.0, 20.0, 55.0);
    let prior_goal = Vec3::new(75.0, 20.0, 55.0);
    let waypoint = Vec3::new(115.0, 20.0, 55.0);
    let mut unit = ranger_at(id.0, start);
    unit.pathfind_layer = 2;
    unit.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
    unit.movement.set_path_with_layers(vec![start, prior_goal], vec![2, 2]);
    unit.movement.target_position = Some(prior_goal);
    unit.set_status_moving(true);
    logic.objects.insert(id, unit);
    assert!(logic.append_unit_waypoint(id, waypoint));
    let unit = logic.objects.get(&id).unwrap();
    assert!(unit.movement.path.len() >= 3);
    assert!((0..unit.movement.path.len()).all(|i| unit.movement.path.optimized_layer(i) == Some(2)));
    assert_eq!(unit.movement.path.last().copied(), Some(waypoint));
}

#[test]
fn exact_waypoint_paths_resolve_layers_in_each_receiving_world() {
    let mut worlds = Vec::new();
    for deck_height in [20.0, 0.0] {
        let mut logic = GameLogic::new();
        logic.pathfinding_system =
            crate::game_logic::pathfinding::PathfindingSystem::new(200.0, 120.0);
        logic.pathfinding_system.grid.stamp_bridge_deck(
            Vec3::new(30.0, deck_height, 40.0),
            Vec3::new(30.0, deck_height, 60.0),
            Vec3::new(130.0, deck_height, 40.0),
            Vec3::new(130.0, deck_height, 60.0),
            false,
            &PathfindingGround::Flat(0.0),
        );
        let id = ObjectId(9638);
        let start = Vec3::new(45.0, 20.0, 55.0);
        logic.objects.insert(id, ranger_at(id.0, start));
        let mid = Vec3::new(75.0, 20.0, 55.0);
        let goal = Vec3::new(115.0, 20.0, 55.0);
        assert!(logic.assign_unit_path_exact(id, goal, &[start, mid]));
        worlds.push(logic);
    }
    let id = ObjectId(9638);
    assert!((0..3).all(|i| worlds[0].objects.get(&id).unwrap().movement.path.optimized_layer(i) == Some(2)));
    assert!((0..3).all(|i| worlds[1].objects.get(&id).unwrap().movement.path.optimized_layer(i) == Some(1)));
}

#[test]
fn multi_hop_search_installs_every_bridge_node_layer() {
    let mut logic = GameLogic::new();
    logic.pathfinding_system =
        crate::game_logic::pathfinding::PathfindingSystem::new(200.0, 120.0);
    logic.pathfinding_system.grid.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &PathfindingGround::Flat(0.0),
    );
    logic.pathfinding_system.grid.rebuild_path_zones();
    let id = ObjectId(9639);
    let start = Vec3::new(45.0, 20.0, 55.0);
    let mid = Vec3::new(75.0, 20.0, 55.0);
    let goal = Vec3::new(115.0, 20.0, 55.0);
    let mut unit = ranger_at(id.0, start);
    unit.pathfind_layer = 2;
    unit.is_final_goal = true;
    logic.objects.insert(id, unit);
    assert!(logic.assign_unit_path(id, goal, &[mid]));
    let unit = logic.objects.get(&id).unwrap();
    assert!(unit.movement.path.len() >= 3);
    assert!((0..unit.movement.path.len()).all(|i| unit.movement.path.optimized_layer(i) == Some(2)));
}

#[test]
fn fast_attack_approach_and_safe_repath_wait_two_seconds() {
    let mut attack = Object::new(ThingTemplate::new("Ranger"), ObjectId(9621), Team::USA);
    attack.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    assert!(attack.begin_request_attack_path(None, Vec3::new(10.0, 0.0, 0.0), 100));
    attack.path_timestamp = 100;
    assert!(!attack.begin_request_attack_path(None, Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(attack.queue_for_path_frame, 162);
    assert_eq!(
        attack.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );

    let mut approach = Object::new(ThingTemplate::new("Ranger"), ObjectId(9622), Team::USA);
    approach.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    assert!(approach.begin_request_approach_path(Vec3::new(10.0, 0.0, 0.0), 100));
    approach.path_timestamp = 100;
    assert!(!approach.begin_request_approach_path(Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(approach.queue_for_path_frame, 162);
    assert_ne!(
        approach.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );

    let mut safe = Object::new(ThingTemplate::new("Ranger"), ObjectId(9623), Team::USA);
    assert!(safe.begin_request_safe_path(ObjectId(1), Vec3::new(10.0, 0.0, 0.0), 100));
    safe.path_timestamp = 100;
    assert!(!safe.begin_request_safe_path(ObjectId(1), Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(safe.queue_for_path_frame, 162);
}

#[test]
fn expired_path_delay_is_queued_again() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9624);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, id, Team::USA);
    let dest = Vec3::new(40.0, 0.0, 0.0);
    assert!(unit.begin_request_move_path(dest, 100));
    unit.path_timestamp = 100;
    assert!(!unit.begin_request_move_path(Vec3::new(50.0, 0.0, 0.0), 102));
    unit.queue_for_path_frame = 1;
    unit.movement.max_speed = 20.0;
    logic.objects.insert(id, unit);
    logic.frame = 1;
    logic.update_owned_path_retry(id);
    let _ = logic.process_pathfind_queue();
    let obj = logic.objects.get(&id).expect("ranger");
    assert_eq!(obj.queue_for_path_frame, 0);
    assert!(!obj.movement.path.is_empty());

    let atk_id = ObjectId(9625);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut attack = Object::new(tmpl, atk_id, Team::USA);
    bind_fixture_locomotor(&mut attack, "BasicHumanLocomotor");
    crate::fixture_content::arm_with_stats(&mut attack, crate::game_logic::Weapon {
        range: 5.0,
        ..Default::default()
    });
    attack.movement.max_speed = 20.0;
    let victim_id = ObjectId(9626);
    let mut victim = ranger_at(victim_id.0, Vec3::new(30.0, 0.0, 0.0));
    victim.team = Team::China;
    logic.objects.insert(victim_id, victim);
    assert!(attack.weapon.is_some());
    assert!(attack.begin_request_attack_path(Some(victim_id), Vec3::new(10.0, 0.0, 0.0), 200));
    attack.path_timestamp = 200;
    assert!(!attack.begin_request_attack_path(Some(victim_id), Vec3::new(30.0, 0.0, 0.0), 202));
    assert!(attack.is_attack_path);
    attack.queue_for_path_frame = 2;
    logic.objects.insert(atk_id, attack);
    logic.update_owned_path_retry(atk_id);
    let mid = logic.objects.get(&atk_id).expect("attack");
    assert_eq!(mid.queue_for_path_frame, 2);
    assert!(mid.waiting_for_path);
    assert!(mid.movement.path.is_empty());
    logic.frame = 2;
    logic.update_owned_path_retry(atk_id);
    let _ = logic.process_pathfind_queue();
    let done = logic.objects.get(&atk_id).expect("attack");
    assert_eq!(done.queue_for_path_frame, 0);
    assert!(done.is_attack_path);
    assert!(!done.movement.path.is_empty());
}

#[test]
fn safe_queue_one_repulsor_clears_the_old_path() {
    let mut logic = GameLogic::new();
    let mut definitions = logic.ai_definitions.data().clone();
    definitions.repulsed_distance = 40.0;
    logic.set_ai_definition_base(definitions);
    let id = ObjectId(9631);
    let threat = ObjectId(9632);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl.clone(), id, Team::USA);
    unit.movement.max_speed = 20.0;
    unit.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    unit.vision_range = 30.0;
    unit.is_safe_path = true;
    unit.requested_victim_id = Some(threat);
    unit.is_attack_path = true;
    unit.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    unit.safe_path_repulsor2 = None;
    unit.movement.set_path_coords(vec![Vec3::new(999.0, 0.0, 999.0)]);
    unit.set_position(Vec3::new(10.0, 0.0, 0.0));
    // C++ requestSafePath/requestApproachPath admits this latch before queueForPath.
    unit.waiting_for_path = true;
    logic.objects.insert(id, unit);
    logic
        .objects
        .insert(threat, Object::new(tmpl, threat, Team::GLA));
    if let Some(t) = logic.objects.get_mut(&threat) {
        t.set_position(Vec3::ZERO);
    }
    let _ = logic
        .pathfinding_system
        .queue_path(crate::game_logic::pathfinding::PendingHostPath {
            unit_id: id,
            start: Vec3::new(10.0, 0.0, 0.0),
            destination: Vec3::new(40.0, 0.0, 0.0),
            waypoints: Vec::new(),
            aircraft: false,
            surfaces: 0,
            is_crusher: false,
            ignore_obstacle: None,
            adjust_destinations: true,
            follow_path_appends: Vec::new(),
        });
    let _ = logic.process_pathfind_queue();
    let obj = logic.objects.get(&id).expect("ranger");
    assert!(!obj.waiting_for_path);
    assert!(
        !obj.movement.path.is_empty(),
        "one repulsor must still produce a flee path"
    );
    let radius = 30.0 + 40.0;
    assert!(!obj.waiting_for_path);
    assert!(!obj.is_attack_path);
    assert_eq!(
        obj.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );
    let goal = *obj.movement.path.last().expect("flee goal");
    let goal_dist = goal.x.hypot(goal.z);
    assert!(
        goal_dist > radius,
        "flee goal {goal:?} is inside vision+repulsed_distance {radius}"
    );
    assert!(
        goal_dist < radius + 60.0,
        "flee goal {goal_dist} is too far for radius {radius}"
    );
}

#[test]
fn airborne_approach_request_drops_the_approach_flag() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9633);
    let mut tmpl = ThingTemplate::new("Jet");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.loco_appearance = LocomotorAppearance::Wings;
    unit.movement.max_speed = 40.0;
    unit.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    unit.is_approach_path = true;
    unit.movement.set_path_coords(vec![Vec3::new(999.0, 0.0, 999.0)]);
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    // C++ requestSafePath/requestApproachPath admits this latch before queueForPath.
    unit.waiting_for_path = true;
    logic.objects.insert(id, unit);
    let _ = logic
        .pathfinding_system
        .queue_path(crate::game_logic::pathfinding::PendingHostPath {
            unit_id: id,
            start: Vec3::new(0.0, 20.0, 0.0),
            destination: Vec3::new(80.0, 20.0, 0.0),
            waypoints: Vec::new(),
            aircraft: true,
            surfaces: 0,
            is_crusher: false,
            ignore_obstacle: None,
            adjust_destinations: true,
            follow_path_appends: Vec::new(),
        });
    let _ = logic.process_pathfind_queue();
    let obj = logic.objects.get(&id).expect("jet");
    assert!(
        !obj.is_approach_path,
        "an airborne approach is not findClosestPath"
    );
    assert!(
        !obj.movement.path.is_empty(),
        "airborne falls through to computePath"
    );
    let dest = Vec3::new(80.0, 20.0, 0.0);
    let goal = *obj.movement.path.last().expect("path");
    assert!(
        goal.distance(dest) < Vec3::new(999.0, 0.0, 999.0).distance(dest),
        "the normal path install replaced the old path"
    );
}

#[test]
fn blocked_speed_cap_resets_after_the_move() {
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let mut tmpl = ThingTemplate::new("Truck");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(tmpl, ObjectId(9527), Team::USA);
        unit.loco_appearance = LocomotorAppearance::WheelsFour;
        unit.allow_invalid_position = true;
        // C++ reset is inside `if (m_curLocomotor)`; bind a real set member.
        bind_fixture_locomotor(&mut unit, "HumveeLocomotor");
        unit.cur_max_blocked_speed = 4.0;
        unit.movement.max_speed = 40.0;
        unit.ground_height = 0.0;

        unit.set_position(Vec3::ZERO);
        unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
        unit.set_status_moving(true);
        logic.objects.insert(ObjectId(9527), unit);
        logic.update_movement_for_test(&[ObjectId(9527)], 1.0 / 30.0);
        let obj = logic.objects.get(&ObjectId(9527)).expect("truck");
        assert!(
            obj.cur_max_blocked_speed > 1_000.0,
            "blocked speed cap must reset after the move, cap={}",
            obj.cur_max_blocked_speed
        );
    });
}

#[test]
fn emp_unit_does_not_move_its_turret() {
    use crate::game_logic::object::TurretSubState;
    let mut logic = GameLogic::new();
    let id = ObjectId(9630);
    let mut unit = Object::new(ThingTemplate::new("Tank"), id, Team::USA);
    unit.turret_ai.turret_enabled = true;
    unit.turret_ai.turret_substate = TurretSubState::Recenter;
    unit.turret_ai.turret_angle_deg = 40.0;
    unit.turret_ai.turret_natural_angle_deg = 0.0;
    unit.turret_ai.turret_turn_rate_rad = 1.0;
    unit.status.disabled_emp = true;
    logic.objects.insert(id, unit);
    logic.tick_all_turret_state_machines(&[id], 0.0, 1);
    let obj = logic.objects.get(&id).expect("tank");
    assert!(
        (obj.turret_ai.turret_angle_deg - 40.0).abs() < 0.01,
        "DISABLED_EMP must not run the turret"
    );
}

#[test]
fn no_goal_tread_maintains_and_clears_braking() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Tank");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9533), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Treads);
    unit.loco_appearance = LocomotorAppearance::Treads;
    unit.is_braking = true;
    unit.ground_height = 0.0;
    unit.set_position(Vec3::new(3.0, 0.0, 4.0));
    unit.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    unit.movement.target_position = None;
    logic.objects.insert(ObjectId(9533), unit);
    logic.update_movement_for_test(&[ObjectId(9533)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9533)).expect("tank");
    assert!(!obj.is_braking);
    assert!(obj.maintain_pos_valid);
    assert_eq!(obj.maintain_pos, Some(Vec3::new(3.0, 0.0, 4.0)));
    assert!(obj.movement.velocity.length() < 1e-3);
}

#[test]
fn blocked_speed_clamp_does_not_drop_the_frame_count() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9525), Team::USA);
    bind_fixture_locomotor(&mut unit, "HumveeLocomotor");
    unit.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.allow_invalid_position = true;
    unit.is_blocked = true;
    unit.num_frames_blocked = 5;
    unit.cur_max_blocked_speed = 1.0;
    unit.movement.max_speed = 40.0;
    unit.movement.acceleration = 1.0e6;
    unit.movement.velocity = Vec3::new(1.0, 0.0, 0.0);
    // C++ clears blocked when pivot yaw is TURN_NONE.
    // Exercise the speed cap while the locomotor still needs to rotate.
    unit.set_orientation(std::f32::consts::FRAC_PI_4);
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_locomotor_goal_position_on_path();
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9525), unit);
    logic.update_movement_for_test(&[ObjectId(9525)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9525)).expect("truck");
    assert!(
        obj.num_frames_blocked > 1,
        "a move still inside the blocked-speed clamp must keep the count, frames={}",
        obj.num_frames_blocked
    );
}

#[test]
fn blocked_rotator_still_accumulates_frames() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9526), Team::USA);
    unit.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.allow_invalid_position = true;
    unit.is_blocked = true;
    unit.num_frames_blocked = 5;
    unit.cur_max_blocked_speed = 1.0;
    unit.movement.max_speed = 40.0;
    unit.movement.velocity = Vec3::new(1.0, 0.0, 0.0);
    // Face away from the goal so needToRotate is true.
    unit.set_orientation(std::f32::consts::PI);
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9526), unit);
    logic.update_movement_for_test(&[ObjectId(9526)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9526)).expect("truck");
    assert_eq!(
        obj.num_frames_blocked, 6,
        "doLocomotor must increment while blocked even if the unit needs to rotate"
    );
}

#[test]
fn move_toward_goal_clears_maintain_position() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Hover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9521), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Hover);
    unit.loco_appearance = LocomotorAppearance::Hover;
    unit.maintain_pos_valid = true;
    unit.maintain_pos = Some(Vec3::new(0.0, 8.0, 0.0));
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.max_speed = 20.0;
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9521), unit);
    logic.update_movement_for_test(&[ObjectId(9521)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9521)).expect("hover");
    assert!(
        !obj.maintain_pos_valid,
        "a move toward a goal must clear MAINTAIN_POS_IS_VALID"
    );
}

#[test]
fn group_speed_factor_caps_the_live_march() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("HalfForm");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9523), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
    unit.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.group_speed_factor = 0.5;
    unit.movement.max_speed = 40.0;
    unit.movement.acceleration = 1.0e6;
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9523), unit);
    for _ in 0..45 { logic.update_movement_for_test(&[ObjectId(9523)], 1.0 / 30.0); }
    let obj = logic.objects.get(&ObjectId(9523)).expect("truck");
    let spd = obj.movement.velocity.length();
    assert!(
        spd <= 20.5 && spd > 15.0,
        "group factor 0.5 must cap a max of 40 once, spd={spd}"
    );
}

#[test]
fn immune_landing_does_not_bounce() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Shell");
    tmpl.add_kind_of(KindOf::Projectile);
    tmpl.set_health(50.0);
    let mut unit = Object::new(tmpl, ObjectId(9517), Team::USA);
    unit.physics_motion.was_airborne_last_frame = true;
    unit.immune_to_falling_damage = true;
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.velocity = Vec3::new(0.0, -40.0, 0.0);
    unit.health.current = 50.0;
    logic.objects.insert(ObjectId(9517), unit);
    logic.update_movement_for_test(&[ObjectId(9517)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9517)).expect("shell");
    assert_eq!(obj.landing_bounce.events, 0);
    assert!(!obj.physics_motion.pending_ground_collide);
    assert!((obj.health.current - 50.0).abs() < 0.01);
}

#[test]
fn resting_on_ground_kills_when_the_flag_is_set() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Mine");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(50.0);
    let mut unit = Object::new(tmpl, ObjectId(9516), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Other);
    unit.kill_when_resting_on_ground = true;
    unit.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.velocity = Vec3::ZERO;
    unit.health.current = 50.0;
    logic.objects.insert(ObjectId(9516), unit);
    logic.update_movement_for_test(&[ObjectId(9516)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9516)).expect("mine");
    assert!(
        obj.status.destroyed || !obj.is_alive(),
        "a unit that comes to rest on the ground must die"
    );
}

#[test]
fn stunned_landing_does_not_splat_twice() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Faller");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(200.0);
    // Create a registered body so the receiving partition runs its end-of-frame
    // cleanup. Inserting directly leaves no dirty entry for collision dispatch.
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "Physics", true));
    logic.templates.insert("Faller".into(), tmpl);
    let id = logic.create_object_for_player("Faller", 1, Vec3::ZERO).unwrap();
    let unit = logic.objects.get_mut(&id).unwrap();
    unit.physics_motion.was_airborne_last_frame = true;
    unit.shock.was_airborne = true;
    unit.shock.stun_frames = 40;
    unit.physics_mass = 1.0;
    unit.fall_height_damage_factor = 1.0;
    unit.ground_height = 0.0;
    unit.movement.velocity = Vec3::new(0.0, -40.0, 0.0);
    unit.health.current = 200.0;
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    logic.tick_shock_stun_all();
    let land = |logic: &mut GameLogic| {
        logic.objects.get_mut(&id).unwrap().integrate_physics_force_phase(logic.frame);
        logic.drive_owned_contact_with_effects(
            id,
            crate::game_logic::object::MotionContact::Start(0.0),
            Object::step_motion_contact_with_effects,
            &mut Default::default(),
        ).unwrap();
    };
    land(&mut logic);
    let obj = logic.objects.get(&id).expect("faller");
    assert!(
        obj.health.current < 200.0 && obj.health.current > 150.0,
        "one landing splat, not two, hp={}",
        obj.health.current
    );
    logic.tick_physics_collisions_all();
    logic.set_fixture_object_position(id, Vec3::ZERO);
    {
        let o = logic.objects.get_mut(&id).expect("faller");
        assert!(!o.physics_motion.landing_splat_done);
        o.physics_motion.was_airborne_last_frame = true;
        o.health.current = 200.0;
        o.movement.velocity = Vec3::new(0.0, -40.0, 0.0);
    }
    land(&mut logic);
    let obj = logic.objects.get(&id).expect("faller");
    assert!(
        obj.health.current < 200.0,
        "a later physics-only landing must still splat, hp={}",
        obj.health.current
    );
}

#[test]
fn downhill_only_refuses_an_uphill_path_waypoint() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("SkiPath");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9503), Team::USA);
    unit.set_position(Vec3::ZERO);
    unit.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.downhill_only = true;
    unit.movement.max_speed = 30.0;
    unit.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::new(20.0, 10.0, 0.0)]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(0);
    unit.movement.target_position = Some(Vec3::new(20.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9503), unit);
    logic.update_movement_for_test(&[ObjectId(9503)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9503)).expect("ski");
    assert!(
        (obj.movement.velocity.x - 8.0).abs() < 0.5,
        "legs uphill return must not scrub velocity, vel={}",
        obj.movement.velocity
    );
    assert!(
        obj.get_position().x.abs() < 0.1,
        "downhill-only must stay put on an uphill path, pos={:?}",
        obj.get_position()
    );
}

#[test]
fn climber_slows_on_steep_slope() {
    let mut unit = {
        let mut tmpl = ThingTemplate::new("RedGuardClimber");
        tmpl.add_kind_of(KindOf::Infantry);
        Object::new(tmpl, ObjectId(9502), Team::USA)
    };
    unit.loco_appearance = LocomotorAppearance::Climber;
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    let goal = Vec3::new(10.0, 0.0, 0.0);
    let _ = unit.update_climber_flags(unit.get_position(), goal, 5.0);
    assert!(unit.is_climbing, " |dz| > cell must set FLAG_CLIMBING");
    let scale = unit.climber_slope_speed_scale(20.0, 5.0);
    assert!(
        scale < 0.05,
        "slope 15 must divide speed by 60, scale={scale}"
    );
}

/// Path lead must keep goal Y so FLAG_CLIMBING latches.
#[test]
fn climber_path_lead_keeps_goal_y_and_latches_climbing() {
    let mut logic = GameLogic::new();
    let id = ObjectId(95021);
    let mut unit = {
        let mut tmpl = ThingTemplate::new("RedGuardClimberPath");
        tmpl.add_kind_of(KindOf::Infantry);
        Object::new(tmpl, id, Team::USA)
    };
    hand_locomotor(&mut unit, LocomotorAppearance::Climber);
    unit.loco_appearance = LocomotorAppearance::Climber;
    unit.loco_behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    unit.ground_height = 20.0;
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.no_slow_down_as_approaching_dest = true;
    unit.set_status_moving(true);
    let start = Vec3::new(0.0, 20.0, 0.0);
    let goal = Vec3::new(40.0, 0.0, 0.0);
    unit.movement.set_path_coords(vec![start, goal]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.movement.target_position = Some(goal);
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("climber");
    let stored_y = obj
        .movement
        .target_position
        .expect("climber must keep a goal")
        .y;
    assert!(
        stored_y < 1.0,
        "climber path lead must not flatten goal Y, stored_y={stored_y}"
    );
    assert!(
        obj.is_climbing,
        " |dz| > PATHFIND_CELL_SIZE_F must latch FLAG_CLIMBING"
    );
}

/// Descent while CLIMBING faces away and drives reverse toward goal.
#[test]
fn climber_descent_reverses_toward_goal() {
    let mut logic = GameLogic::new();
    let gw = logic.pathfinding_system.grid.width().max(0) as u32;
    let gh = logic.pathfinding_system.grid.height().max(0) as u32;
    assert!(gw > 0 && gh > 0, "host grid must exist for height samples");
    // Sit just before a cell boundary so the 1-unit climb probe crosses
    // into a lower cell (cache is per-cell; leftover samples terrain).
    let start = Vec3::new(3.5, 20.0, 0.0);
    let goal = Vec3::new(43.5, 0.0, 0.0);
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    let mut heights = vec![5.0; gw as usize * gh as usize];
    if start_cell.x >= 0
        && start_cell.y >= 0
        && (start_cell.x as u32) < gw
        && (start_cell.y as u32) < gh
    {
        heights[(start_cell.y as u32 * gw + start_cell.x as u32) as usize] = 20.0;
    }
    assert!(logic.restore_terrain_heights_from_grid(gw, gh, &heights));

    let id = ObjectId(95022);
    let mut unit = {
        let mut tmpl = ThingTemplate::new("RedGuardClimberDescent");
        tmpl.add_kind_of(KindOf::Infantry);
        Object::new(tmpl, id, Team::USA)
    };
    hand_locomotor_with(
        &mut unit,
        LocomotorAppearance::Climber,
        &["AllowAirborneMotiveForce = Yes"],
    );
    unit.loco_appearance = LocomotorAppearance::Climber;
    unit.loco_behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
    // Height-map interpolation at a cell edge can report ground << 20 and
    // trip treatAsAirborne (~0.64wu). Motive still applies on the cliff.
    unit.set_position(start);
    // Already facing away so angleCoeff is 0 and reverse drive is live
    // this frame (Locomotor.cpp:1760-1774).
    unit.set_orientation(std::f32::consts::PI);
    unit.ground_height = 20.0;
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.turn_rate = 0.0;
    unit.no_slow_down_as_approaching_dest = true;
    unit.set_status_moving(true);
    unit.movement.set_path_coords(vec![start, goal]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.movement.target_position = Some(goal);
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("climber");
    assert!(obj.is_climbing, "descent goal must latch FLAG_CLIMBING");
    assert!(
        obj.moving_backwards,
        "ground 1wu ahead lower must set MOVING_BACKWARDS"
    );
    assert!(
        obj.movement.velocity.x > 0.4 && obj.movement.velocity.x < 1.2,
        "slope cut must be far below max speed 30, vel={:?}",
        obj.movement.velocity
    );
    assert!(
        obj.get_orientation().abs() > 2.5,
        "descent must keep facing away from the goal, yaw={}",
        obj.get_orientation()
    );
}

#[test]
fn legs_brake_uses_min_speed_not_dest_zero_snap() {
    let mut unit = {
        let mut tmpl = ThingTemplate::new("RangerLegs");
        tmpl.add_kind_of(KindOf::Infantry);
        Object::new(tmpl, ObjectId(9503), Team::USA)
    };
    unit.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.min_speed = 4.0;
    unit.braking = 20.0;
    unit.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    let goal = unit.apply_cpp_approach_brake(2.0, 20.0, 20.0, 0);
    assert!(
        !unit.is_braking,
        "legs must not set IS_BRAKING (Locomotor.cpp:1648-1653)"
    );
    assert!(
        (goal - 4.0).abs() < 1e-4,
        "legs must drop to minSpeed not 0, goal={goal}"
    );

    let mut hover = {
        let mut tmpl = ThingTemplate::new("ComancheHover");
        tmpl.add_kind_of(KindOf::Aircraft);
        Object::new(tmpl, ObjectId(9507), Team::USA)
    };
    hover.loco_appearance = LocomotorAppearance::Hover;
    hover.min_speed = 4.0;
    hover.braking = 20.0;
    hover.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    let hover_goal = hover.apply_cpp_approach_brake(2.0, 20.0, 20.0, 0);
    assert!(
        !hover.is_braking,
        "hover must not set IS_BRAKING (Locomotor.cpp:2368-2374)"
    );
    assert!((hover_goal - 4.0).abs() < 1e-4);
}

#[test]
fn treads_use_squared_braking_factor() {
    let mut tank = {
        let mut tmpl = ThingTemplate::new("Crusader");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9504), Team::USA)
    };
    tank.loco_appearance = LocomotorAppearance::Treads;
    tank.braking = 10.0;
    tank.movement.velocity = Vec3::new(30.0, 0.0, 0.0);
    let _ = tank.apply_cpp_approach_brake(5.0, 30.0, 30.0, 0);
    assert!(tank.is_braking);
    assert!(
        tank.braking_factor > 1.0,
        "treads must square braking_factor, got {}",
        tank.braking_factor
    );
    assert!(tank.braking_factor <= 5.0);
}

#[test]
fn wheels_donut_forces_brake_and_wings_never_brake() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9505), Team::USA)
    };
    truck.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.braking = 10.0;
    truck.donut_timer = 0;
    let _ = truck.apply_cpp_approach_brake(5.0, 10.0, 20.0, 80);
    assert!(
        truck.is_braking,
        "donut timer expired must force IS_BRAKING"
    );
    assert!(
        (truck.braking_factor - 1.0).abs() < 1e-5,
        "wheels overwrite braking_factor to 1.0"
    );

    let mut jet = {
        let mut tmpl = ThingTemplate::new("Raptor");
        tmpl.add_kind_of(KindOf::Aircraft);
        Object::new(tmpl, ObjectId(9506), Team::USA)
    };
    jet.loco_appearance = LocomotorAppearance::Wings;
    jet.is_braking = true;
    jet.min_speed = 10.0;
    jet.braking = 10.0;
    jet.movement.max_speed = 40.0;
    let goal = jet.apply_cpp_approach_brake(1.0, 40.0, 40.0, 0);
    assert!(!jet.is_braking, "wings never latch IS_BRAKING");
    assert!(
        (goal - 10.0).abs() < 1e-5,
        "wings must floor to minSpeed on approach, got {goal}"
    );
    let cruise = jet.apply_cpp_approach_brake(200.0, 40.0, 40.0, 0);
    assert!(
        (cruise - 40.0).abs() < 1e-5,
        "wings keep cruise when outside slowDownDist, got {cruise}"
    );
}

#[test]
fn path_raise_latches_is_braking_at_2x_before_raise() {
    let mut tank = {
        let mut tmpl = ThingTemplate::new("Crusader");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9507), Team::USA)
    };
    tank.loco_appearance = LocomotorAppearance::Treads;
    let raised = tank.raise_on_path_dist_to_goal(80.0, 10.0);
    assert!(
        tank.is_braking,
        "dist 80 > 2*on_path 10 must latch IS_BRAKING (Locomotor.cpp:980-992)"
    );
    assert!((raised - 80.0).abs() < 1e-5);

    let mut proj = {
        let mut tmpl = ThingTemplate::new("Missile");
        tmpl.add_kind_of(KindOf::Projectile);
        Object::new(tmpl, ObjectId(9508), Team::USA)
    };
    proj.object_type = crate::game_logic::ObjectType::Projectile;
    let proj_raised = proj.raise_on_path_dist_to_goal(80.0, 10.0);
    assert!(!proj.is_braking, "projectiles must not 2x-latch IS_BRAKING");
    assert!((proj_raised - 80.0).abs() < 1e-5);
}

#[test]
fn wheeled_min_turn_speed_floor_uses_max_speed() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9509), Team::USA)
    };
    truck.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.min_turn_speed = 0.0;
    truck.movement.max_speed = 40.0;
    let floor = truck.wheeled_turn_speed_floor();
    assert!(
        (floor - 10.0).abs() < 1e-5,
        "floor is maxSpeed/4=10, not reduced desiredSpeed/4, got {floor}"
    );
}

#[test]
fn treads_angle_coeff_slows_hard_turns() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9601);
    let mut tmpl = ThingTemplate::new("Crusader");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tmpl, id, Team::USA);
    hand_locomotor(&mut tank, LocomotorAppearance::Treads);
    tank.set_position(Vec3::ZERO);
    tank.set_orientation(0.0);
    tank.loco_appearance = LocomotorAppearance::Treads;
    tank.movement.turn_rate = std::f32::consts::PI;
    tank.movement.max_speed = 40.0;
    tank.movement.acceleration = 10_000.0;
    tank.movement.velocity = Vec3::ZERO;
    tank.no_slow_down_as_approaching_dest = true;
    tank.movement.target_position = Some(Vec3::new(0.0, 0.0, 80.0));
    logic.objects.insert(id, tank);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("tank");
    assert!(
        obj.movement.velocity.length() < 1.0,
        "90° treads turn must zero goalSpeed via angleCoeff, vel={}",
        obj.movement.velocity.length()
    );
    assert!(
        obj.get_orientation().abs() > 1e-4,
        "treads must still yaw toward the goal"
    );
}

#[test]
fn tracks_back_into_a_nearby_post_without_spinning_the_hull() {
    for (shell, distance, reverse) in [(true, 12.0, true), (false, 12.0, true), (true, 60.0, false)] {
        let mut logic = GameLogic::new();
        if shell {
            logic.game_mode = crate::game_logic::GameMode::Shell;
        }
        let id = ObjectId(9602);
        let mut tmpl = ThingTemplate::new("TrackedVehicle");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(tmpl, id, Team::USA);
        hand_locomotor_with(&mut unit, LocomotorAppearance::Treads, &[]);
        unit.set_position(Vec3::ZERO);
        unit.set_orientation(0.0);
        unit.loco_appearance = LocomotorAppearance::Treads;
        unit.movement.max_speed = 30.0;
        unit.movement.turn_rate = std::f32::consts::PI;
        unit.movement.acceleration = 30.0;
        unit.braking = 1.0;
        unit.no_slow_down_as_approaching_dest = true;
        let mut geometry = *unit.geometry_info();
        geometry.authored = true;
        geometry.major_radius = 8.0;
        unit.set_geometry_shape(geometry);
        unit.movement.target_position = Some(Vec3::new(-distance, 0.0, 0.0));
        logic.objects.insert(id, unit);
        for _ in 0..10 { logic.update_movement_for_test(&[id], 1.0 / 30.0); }
        let unit = &logic.objects[&id];
        if reverse {
            assert!(unit.get_orientation().abs() < 0.001);
            assert!(unit.movement.velocity.x < -0.9, "{:?}", unit.movement.velocity);
        } else {
            assert!(unit.get_orientation().abs() > 0.01, "shell {shell} {distance} {:?} {:?}", unit.movement.velocity, unit.get_position());
        }
    }
}

#[test]
fn wheeled_can_move_backwards_reverses_nearby_rear_goal() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9602);
    let mut tmpl = ThingTemplate::new("Humvee");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut truck = Object::new(tmpl, id, Team::USA);
    hand_locomotor_with(
        &mut truck,
        LocomotorAppearance::WheelsFour,
        &["CanMoveBackwards = Yes"],
    );
    truck.set_position(Vec3::ZERO);
    truck.set_orientation(0.0);
    truck.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.min_turn_speed = 15.0;
    truck.movement.max_speed = 40.0;
    truck.movement.turn_rate = std::f32::consts::PI;
    truck.movement.acceleration = 30.0;
    truck.braking = 1.0;
    truck.movement.velocity = Vec3::ZERO;
    truck.no_slow_down_as_approaching_dest = true;
    // Live geometry belongs to the Thing; the template only seeds it.
    let mut geometry = *truck.geometry_info();
    geometry.authored = true;
    geometry.major_radius = 8.0;
    truck.set_geometry_shape(geometry);
    truck.movement.target_position = Some(Vec3::new(-20.0, 0.0, 0.0));
    logic.objects.insert(id, truck);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("truck");
    assert!(
        obj.moving_backwards,
        "CanMoveBackwards + rear goal at rest must set MOVING_BACKWARDS"
    );
    assert!(
        !obj.doing_three_point_turn,
        "goal inside 5*majorRadius must not set DOING_THREE_POINT_TURN"
    );
    assert!(
        (obj.movement.velocity.x + 1.0).abs() < 0.05,
        "reverse startup must take the accel step (30/30), not braking/30, vel={:?}",
        obj.movement.velocity
    );
    assert!(
        obj.get_orientation().abs() < 0.2,
        "nearby reverse must not flip heading, yaw={}",
        obj.get_orientation()
    );
}

/// Live march must yaw about TurnPivotOffset, not hull center.
#[test]
fn march_yaws_around_turn_pivot_offset() {
    let mut logic = GameLogic::new();
    let mk = |id, offset| {
        let mut tmpl = ThingTemplate::new("CombatBike");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut bike = Object::new(tmpl, ObjectId(id), Team::USA);
        hand_locomotor(&mut bike, LocomotorAppearance::Motorcycle);
        bike.set_position(Vec3::ZERO);
        bike.set_orientation(0.0);
        bike.loco_appearance = LocomotorAppearance::Motorcycle;
        bike.turn_pivot_offset = offset;
        bike.selection_radius = 10.0;
        bike.min_turn_speed = 5.0;
        bike.movement.turn_rate = std::f32::consts::PI;
        bike.movement.max_speed = 40.0;
        bike.movement.acceleration = 10_000.0;
        bike.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
        bike.no_slow_down_as_approaching_dest = true;
        bike.movement.target_position = Some(Vec3::new(0.0, 0.0, 80.0));
        bike
    };
    logic.objects.insert(ObjectId(9610), mk(9610, 0.0));
    logic.objects.insert(ObjectId(9611), mk(9611, -0.60));
    logic.update_movement_for_test(&[ObjectId(9610), ObjectId(9611)], 1.0 / 30.0);
    let center = logic.objects.get(&ObjectId(9610)).unwrap().get_position();
    let pivoted = logic.objects.get(&ObjectId(9611)).unwrap().get_position();
    let drift = (pivoted.x - center.x).abs() + (pivoted.z - center.z).abs();
    assert!(
        drift > 1e-3,
        "TurnPivotOffset must translate hull vs center yaw, center={center:?} pivoted={pivoted:?}"
    );
}

/// Wings idle hold circles instead of freezing at last waypoint.
#[test]
fn wings_idle_hold_circles_at_min_speed() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9701);
    let mut tmpl = ThingTemplate::new("Raptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(tmpl, id, Team::USA);
    hand_locomotor(&mut jet, LocomotorAppearance::Wings);
    jet.set_position(Vec3::new(0.0, 50.0, 0.0));
    jet.ground_height = 0.0;
    jet.loco_appearance = LocomotorAppearance::Wings;
    jet.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    jet.min_speed = 20.0;
    jet.circling_radius = 40.0;
    jet.movement.max_speed = 80.0;
    jet.movement.acceleration = 10_000.0;
    jet.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    jet.motive_force_expires = 10;
    jet.status.airborne_target = true;
    jet.movement.set_path_coords(vec![Vec3::new(0.0, 50.0, 0.0)]);
    jet.movement.path_cursor = jet.movement.path.cursor_at_ordinal(0);
    jet.movement.target_position = Some(Vec3::new(0.0, 50.0, 0.0));
    let start = jet.get_position();
    logic.objects.insert(id, jet);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("jet");
    assert!(
        obj.maintain_pos_valid,
        "wings hold must install maintain pos"
    );
    assert!(
        obj.movement.velocity.length() > 5.0,
        "wings must keep flying, vel={}",
        obj.movement.velocity.length()
    );
    let moved = obj.get_position().distance(start);
    assert!(moved > 0.05, "wings idle must circle, moved={moved}");
    assert!(
        obj.movement.target_position.is_none(),
        "hold must not keep a grounded move order"
    );
    let held = obj.get_position();
    logic.tick_physics_collisions_all();
    let after = logic.objects.get(&id).unwrap().get_position();
    assert_eq!((after.x, after.z), (held.x, held.z), "contact must not fly another horizontal step");
}

/// SET_NORMAL cliff member activates on CELL_CLIFF.
#[test]
fn choose_good_locomotor_switches_on_cliff_cell() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9702);
    let mut tmpl = ThingTemplate::new("CombatBike");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut bike = Object::new(tmpl, id, Team::USA);
    bike.set_position(Vec3::new(15.0, 0.0, 15.0));
    bike.locomotor_set_names = vec![
        crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_GROUND_LOCOMOTOR.to_string(),
        crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_CLIFF_LOCOMOTOR.to_string(),
    ];
    bike.cur_locomotor_name =
        Some(crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_GROUND_LOCOMOTOR.to_string());
    bike.locomotor_surfaces = crate::game_logic::LOCO_SURFACE_GROUND;
    let cell = logic
        .pathfinding_system
        .grid
        .world_to_grid(bike.get_position());
    logic
        .pathfinding_system
        .grid
        .set_cell_type(cell, generals_sim::pathfinding::PathfindCellType::Cliff);
    logic.objects.insert(id, bike);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("bike");
    assert_eq!(
        obj.cur_locomotor_name.as_deref(),
        Some(crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_CLIFF_LOCOMOTOR),
        "cliff cell must pick CombatBikeCliffLocomotor"
    );
    assert_eq!(
        obj.locomotor_surfaces & crate::game_logic::LOCO_SURFACE_CLIFF,
        crate::game_logic::LOCO_SURFACE_CLIFF
    );
}

/// Known SET_NORMAL members bind from template name (no manual list).
#[test]
fn choose_good_locomotor_fills_burton_set_from_template_name() {
    let mut logic = GameLogic::new();
    let id = ObjectId(97021);
    let mut tmpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut burton = Object::new(tmpl, id, Team::USA);
    burton.set_position(Vec3::new(25.0, 0.0, 25.0));
    burton.cur_locomotor_name =
        Some(crate::game_logic::locomotor_bootstrap::COLONEL_BURTON_GROUND_LOCOMOTOR.to_string());
    burton.locomotor_surfaces = crate::game_logic::LOCO_SURFACE_GROUND;
    let cell = logic
        .pathfinding_system
        .grid
        .world_to_grid(burton.get_position());
    logic
        .pathfinding_system
        .grid
        .set_cell_type(cell, generals_sim::pathfinding::PathfindCellType::Cliff);
    logic.objects.insert(id, burton);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("burton");
    assert_eq!(
        obj.cur_locomotor_name.as_deref(),
        Some(crate::game_logic::locomotor_bootstrap::HUMAN_CLIFF_LOCOMOTOR),
        "cliff cell must pick HumanCliffLocomotor"
    );
    assert_eq!(obj.loco_appearance, LocomotorAppearance::Climber);
    assert_eq!(
        obj.locomotor_surfaces & crate::game_logic::LOCO_SURFACE_CLIFF,
        crate::game_logic::LOCO_SURFACE_CLIFF
    );
}

/// Hover OVER_WATER is sampled from the water table.
#[test]
fn hover_sets_over_water_from_water_table() {
    let mut logic = GameLogic::new();
    #[cfg(feature = "game_client")]
    {
        use crate::game_logic::terrain::TerrainData;
        use game_client::terrain::height_map::HeightMap;
        let mut hm = HeightMap::new(8, 8, 100.0, 1.0);
        for h in hm.heights.iter_mut() {
            *h = 0.05;
        }
        let mut terrain = TerrainData::from_heightmap(
            hm,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(70.0, 0.0, 70.0),
            0,
        );
        terrain.water_plane_y = Some(20.0);
        logic.terrain = Some(terrain);
    }
    let id = ObjectId(9703);
    let mut tmpl = ThingTemplate::new("CombatChinook");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut heli = Object::new(tmpl, id, Team::USA);
    hand_locomotor(&mut heli, LocomotorAppearance::Hover);
    heli.set_position(Vec3::new(20.0, 5.0, 20.0));
    heli.loco_appearance = LocomotorAppearance::Hover;
    heli.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    heli.over_water = false;
    logic.objects.insert(id, heli);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("heli");
    #[cfg(feature = "game_client")]
    {
        assert!(obj.over_water, "hover over water plane must set OVER_WATER");
        let bit = crate::game_logic::host_enum_table_residual::over_water_model_bit();
        assert_ne!(obj.model_condition_bits & (1u128 << bit), 0);
    }
    #[cfg(not(feature = "game_client"))]
    {
        let mut heli = Object::new(
            {
                let mut t = ThingTemplate::new("CombatChinook");
                t.add_kind_of(KindOf::Aircraft);
                t
            },
            ObjectId(97031),
            Team::USA,
        );
        hand_locomotor(&mut heli, LocomotorAppearance::Hover);
        heli.loco_appearance = LocomotorAppearance::Hover;
        heli.apply_hover_over_water(true);
        assert!(heli.over_water);
    }
}

/// Blocked-wait caps speed before the march via bumpSpeedLimit.
#[test]
fn blocked_wait_caps_speed_before_march() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9704);
    let mut unit = ranger_at(9704, Vec3::ZERO);
    unit.set_orientation(0.0);
    unit.movement.max_speed = 40.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.is_blocked = true;
    unit.cur_max_blocked_speed = 4.0;
    unit.bump_speed_limit = 4.0;
    unit.no_slow_down_as_approaching_dest = true;
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("unit");
    assert!(
        obj.movement.velocity.length() < 5.0,
        "blocked march must use bumpSpeedLimit, vel={}",
        obj.movement.velocity.length()
    );
    assert!(
        obj.bump_speed_limit < 4.0,
        "blocked must decay bumpSpeedLimit * 0.95, bump={}",
        obj.bump_speed_limit
    );
    assert_eq!(obj.num_frames_blocked, 1);
}

#[test]
fn blocked_and_stuck_when_other_stopped() {
    let mut self_u = ranger_at(9705, Vec3::ZERO);
    bind_fixture_locomotor(&mut self_u, "BasicHumanLocomotor");
    self_u.set_orientation(0.0);
    self_u.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    self_u.set_locomotor_goal_position_on_path();
    self_u.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
    self_u.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    let mut other = ranger_at(9706, Vec3::new(8.0, 0.0, 0.0));
    bind_fixture_locomotor(&mut other, "BasicHumanLocomotor");
    other.set_orientation(0.0);
    other.movement.velocity = Vec3::ZERO;
    assert!(self_u.ai_process_collision(&other, 1, true, true) == false);
    assert!(self_u.is_blocked);
    assert!(
        self_u.is_blocked_and_stuck,
        "other stopped + facing dest must stick immediately"
    );
}

#[test]
fn march_apply_motive_force_zero_flags_driven() {
    let mut logic = GameLogic::new();
    let mut unit = ranger_at(9801, Vec3::ZERO);
    unit.set_orientation(0.0);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.motive_force_expires = 0;
    logic.objects.insert(ObjectId(9801), unit);
    logic.update_movement_for_test(&[ObjectId(9801)], 1.0 / 30.0);
    {
        let obj = logic.objects.get(&ObjectId(9801)).expect("unit");
        assert_eq!(
            obj.motive_force_expires,
            logic.frame + crate::game_logic::MOTIVE_FRAMES_RESIDUAL,
            "C++ applyMotiveForce(0) must arm motive so collide is lateral-only"
        );
    }
    let frame = logic.frame;
    let obj = logic.objects.get_mut(&ObjectId(9801)).expect("unit");
    obj.apply_physics_force(Vec3::new(10.0, 0.0, 0.0), frame);
    assert!(
        obj.physics_accel.x.abs() < 1e-4,
        "motive march must reject forward collide force, accel.x={}",
        obj.physics_accel.x
    );
}

#[test]
fn start_move_resets_donut_so_short_order_does_not_instant_brake() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9810), Team::USA)
    };
    truck.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.braking = 10.0;
    truck.movement.max_speed = 20.0;
    truck.donut_timer = 0;
    truck.start_move();
    assert_eq!(truck.donut_timer, u32::MAX);
    let _ = truck.apply_cpp_approach_brake(35.0, 10.0, 20.0, 0);
    assert!(
        !truck.is_braking,
        "startMove must open a 2.5s donut window (Locomotor.cpp:761-765)"
    );
}

#[test]
fn owned_maintain_uses_receiving_frame_before_the_single_altitude_phase() {
    let mut logic = GameLogic::new();
    let id = ObjectId(98_130);
    let mut template = ThingTemplate::new("Humvee");
    template.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(template, id, Team::USA);
    unit.set_position(Vec3::new(80.0, 100.0, 80.0));
    bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
    unit.loco_appearance = LocomotorAppearance::Hover;
    unit.loco_behavior_z = LocomotorBehaviorZ::FixedAbsoluteHeight;
    unit.loco_preferred_height = 45.0;
    unit.donut_timer = 0;
    unit.is_braking = true;
    logic.objects.insert(id, unit);

    let frame = 321;
    // This is the same owned appearance call made by the production
    // locomotor pass; C++ stamps the donut deadline before appearance and
    // runs handleBehaviorZ only after maintainCurrentPosition returns.
    assert!(logic.maintain_owned_locomotor_appearance_with_effects(
        id,
        1.0 / 30.0,
        frame,
        &mut Default::default(),
        &mut Default::default(),
    ));
    let after_appearance = logic.objects.get(&id).expect("receiving unit");
    assert_eq!(after_appearance.donut_timer, frame.wrapping_add(75));
    assert!(!after_appearance.is_braking);
    assert_eq!(after_appearance.get_position().y, 100.0);

    // The production caller performs the one Z callback after appearance.
    assert!(
        logic
            .apply_owned_locomotor_z_with_effects(id, Some(100.0), frame, &mut Default::default(),)
            .unwrap()
    );
    let after_altitude = logic.objects.get(&id).expect("receiving unit");
    assert_eq!(after_altitude.donut_timer, frame.wrapping_add(75));
    assert_eq!(after_altitude.get_position().y, 45.0);
}

#[test]
fn maintain_resets_donut_and_clears_braking() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9811), Team::USA)
    };
    truck.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.is_braking = true;
    truck.donut_timer = 0;
    let _ = truck.loco_maintain_current_position(0.0, 1.0 / 30.0, 0);
    assert!(!truck.is_braking, "maintain must clear IS_BRAKING");
    // Locomotor.cpp:2420: m_donutTimer = frame + DONUT_TIME_DELAY_SECONDS(2.5) * 30.
    assert_eq!(
        truck.donut_timer,
        75,
        "maintain must reset donut timer (Locomotor.cpp:2420-2421)"
    );
}

#[test]
fn hover_maintain_bleeds_speed_not_scrub() {
    let mut hover = {
        let mut tmpl = ThingTemplate::new("Comanche");
        tmpl.add_kind_of(KindOf::Aircraft);
        Object::new(tmpl, ObjectId(9812), Team::USA)
    };
    hover.loco_appearance = LocomotorAppearance::Hover;
    hover.min_speed = 0.0;
    hover.braking = 5.0;
    hover.movement.acceleration = 5.0;
    hover.set_orientation(0.0);
    let dir = hover.unit_direction_vector_2d();
    hover.movement.velocity = Vec3::new(dir.x * 20.0, 0.0, dir.y * 20.0);
    hover.motive_force_expires = 3;
    let _ = hover.loco_maintain_current_position(0.0, 1.0 / 30.0, 0);
    let speed = hover.forward_speed_2d();
    assert!(
        speed > 1.0,
        "hover maintain must not scrub vel to 0, speed={speed}"
    );
    assert!(
        speed < 20.0,
        "hover maintain must apply brake force, speed={speed}"
    );
}

#[test]
fn dist_along_path_is_remaining_not_lead() {
    let path = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 100.0),
    ];
    let pos = Vec3::new(50.0, 0.0, 0.0);
    let remaining = crate::game_logic::PathfindingSystem::dist_along_path(pos, &path);
    assert!(
        (remaining - 150.0).abs() < 0.5,
        "closest-point remaining must be 150, got {remaining}"
    );
    let lead = crate::game_logic::PathfindingSystem::compute_point_on_path(pos, &path);
    let lead_d = {
        let dx = pos.x - lead.x;
        let dz = pos.z - lead.z;
        (dx * dx + dz * dz).sqrt()
    };
    assert!(
        remaining > lead_d + 40.0,
        "distAlongPath {remaining} must exceed lead range {lead_d}"
    );
}

/// Hover/air flight-dist is projected remaining, not closest-point winding.
#[test]
fn flight_dist_to_goal_does_not_snap_to_later_dogleg() {
    let path = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 100.0),
    ];
    let corner_cut = Vec3::new(50.0, 0.0, 50.0);
    let winding = crate::game_logic::PathfindingSystem::dist_along_path(corner_cut, &path);
    let flight =
        crate::game_logic::PathfindingSystem::compute_flight_dist_to_goal(corner_cut, &path);
    assert!(
        (winding - 150.0).abs() < 0.5,
        "closest-point winding must stay 150, got {winding}"
    );
    assert!(
        (flight - 100.0).abs() < 0.5,
        "computeFlightDistToGoal must be 50+50=100, got {flight}"
    );
    assert!(
        flight + 40.0 < winding,
        "flight remaining {flight} must be shorter than winding {winding}"
    );
}

#[test]
fn approach_brake_does_not_trigger_mid_long_path() {
    let mut tank = {
        let mut tmpl = ThingTemplate::new("Crusader");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9813), Team::USA)
    };
    tank.loco_appearance = LocomotorAppearance::Treads;
    tank.braking = 10.0;
    tank.movement.max_speed = 30.0;
    tank.movement.velocity = Vec3::new(30.0, 0.0, 0.0);
    tank.is_braking = true;
    let _ = tank.apply_cpp_approach_brake(200.0, 30.0, 30.0, 0);
    assert!(
        !tank.is_braking,
        "treads unlatch when on_path > 2*slowDownDist (Locomotor.cpp:1200-1203)"
    );
}

#[test]
fn goal_none_settles_final_position() {
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let id = ObjectId(7003);
        let mut unit = ranger_at(7003, Vec3::ZERO);
        bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
        unit.final_position = FinalPosition::new(
            Vec3::new(20.0, 0.0, 0.0),
            true,
        );
        unit.set_locomotor_goal_none();
        logic.objects.insert(id, unit);
        logic.update_movement_for_test(&[id], 1.0 / 30.0);
        let obj = logic.objects.get(&id).expect("unit");
        let step = 2.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL / 30.0;
        assert!(
            obj.final_position.is_pending(),
            "far final position must keep settling"
        );
        assert!(
            (obj.get_position().x - step).abs() < 1.0e-3,
            "settle steps 2 cells/s, x={} expected {step}",
            obj.get_position().x
        );
    });

    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let mut unit = ranger_at(7004, Vec3::new(20.0, 0.0, 0.0));
        bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
        unit.final_position = FinalPosition::new(
            Vec3::new(20.1, 0.0, 0.0),
            true,
        );
        unit.set_locomotor_goal_none();
        logic.objects.insert(ObjectId(7004), unit);
        logic.update_movement_for_test(&[ObjectId(7004)], 1.0 / 30.0);
        let obj = logic.objects.get(&ObjectId(7004)).expect("close");
        assert!(
            !obj.final_position.is_pending(),
            "dSqr < 0.25 snaps and clears do_final_position"
        );
        assert!(
            (obj.get_position().x - 20.1).abs() < 1.0e-4,
            "close settle snaps to the final position, x={}",
            obj.get_position().x
        );
    });
}

#[test]
fn goal_none_snap_updates_only_the_receiving_worlds_destination() {
    let id = ObjectId(7004);
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    let current = Vec3::new(20.0, 0.0, 12.0);
    let destination = Vec3::new(20.1, 9.0, 12.1);
    let peer_destination = Vec3::new(20.0, 5.0, 27.0);
    for (world, target) in [(&mut owner, destination), (&mut peer, peer_destination)] {
        let mut unit = ranger_at(id.0, current);
        bind_fixture_locomotor(&mut unit, "BasicHumanLocomotor");
        unit.final_position = FinalPosition::new(target, true);
        unit.set_locomotor_goal_none();
        world.objects.insert(id, unit);
    }

    peer.update_movement_for_test(&[id], 1.0 / 30.0);
    owner.update_movement_for_test(&[id], 1.0 / 30.0);

    let settled = &owner.objects[&id];
    let expected = Vec3::new(destination.x, 0.0, destination.z);
    assert_eq!(settled.get_position(), expected);
    assert_eq!(settled.final_position.target(), expected);
    assert!(!settled.final_position.is_pending());

    let advancing = &peer.objects[&id];
    assert!(advancing.get_position().z > current.z);
    assert_eq!(advancing.final_position.target(), peer_destination);
    assert!(advancing.final_position.is_pending());
}

/// Blocked locoUpdate scrubs 2D motive when already at/above cap.
#[test]
fn blocked_loco_update_scrubs_instead_of_marching() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9710);
    let mut unit = ranger_at(9710, Vec3::ZERO);
    unit.set_orientation(0.0);
    unit.movement.max_speed = 40.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.is_blocked = true;
    unit.cur_max_blocked_speed = 4.0;
    unit.bump_speed_limit = 4.0;
    unit.no_slow_down_as_approaching_dest = true;
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("unit");
    assert!(
        obj.get_position().x < 0.15,
        "blocked unit at/above cap must not apply 2D motive, pos={}",
        obj.get_position().x
    );
    assert!(
        obj.movement.velocity.x <= 4.0 + 1e-3,
        "scrubVelocity2D must cap, vel={}",
        obj.movement.velocity.x
    );
}

#[test]
fn hover_ship_coasting_or_waypoint_arrival_never_jumps_30x() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9711);
    let mut tmpl = ThingTemplate::new("AmphibiousTransport");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut hover = Object::new(tmpl, id, Team::USA);
    hover.set_position(Vec3::new(100.0, 11.0, 100.0));
    hover.ground_height = 0.0;
    hover.set_orientation(0.0);
    hand_locomotor(&mut hover, LocomotorAppearance::Hover);
    hover.loco_appearance = LocomotorAppearance::Hover;
    hover.movement.max_speed = 40.0;
    hover.movement.velocity = Vec3::new(40.0, 0.0, 0.0);
    // Simulate waypoint-leg arrival frame: update_movement already stepped
    // horizontal v * dt, then ClearTargetAndBraking cleared target_position.
    hover.horizontal_stepped_frame = Some(logic.get_frame());
    logic.objects.insert(id, hover);

    let frame = logic.get_frame();
    let _ = logic
        .objects
        .get_mut(&id)
        .unwrap()
        .step_motion_contact_with_effects(
            crate::game_logic::object::MotionContact::Start(0.0),
            false,
            frame,
            None,
            None,
            &mut Default::default(),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    let after_arrival = logic.objects.get(&id).unwrap().get_position().x;
    assert!(
        (after_arrival - 100.0).abs() < 1e-4,
        "already-stepped arrival frame must not double-step or 30x jump, x={after_arrival}"
    );

    // Next frame: coasting without target_position must integrate v / 30 (~1.33),
    // NOT raw v (40.0).
    let _ = logic
        .objects
        .get_mut(&id)
        .unwrap()
        .step_motion_contact_with_effects(
            crate::game_logic::object::MotionContact::Start(0.0),
            false,
            frame + 1,
            None,
            None,
            &mut Default::default(),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    let after_coast = logic.objects.get(&id).unwrap().get_position().x;
    let dx = after_coast - after_arrival;
    assert!(
        (dx - (40.0 / 30.0)).abs() < 0.05,
        "coasting Hover ship must move v/30 (~1.33), not jump 40 units; dx={dx}"
    );
}

#[test]
fn dead_marching_infantry_flung_moves_horizontally_and_never_jumps_30x() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9712);
    let mut tmpl = ThingTemplate::new("GLAInfantryRebel");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut soldier = Object::new(tmpl, id, Team::GLA);
    soldier.set_position(Vec3::new(100.0, 2.0, 100.0));
    soldier.ground_height = 0.0;
    soldier.loco_appearance = LocomotorAppearance::LegsTwo;
    // Simulates a marching soldier killed by battleship fire while carrying
    // per-second horizontal marching velocity and a remaining target/path.
    soldier.movement.velocity = Vec3::new(15.0, 1.8, -9.0);
    soldier.movement.target_position = Some(Vec3::new(200.0, 0.0, 100.0));
    soldier.horizontal_stepped_frame = Some(logic.get_frame());
    soldier.physics_motion.allow_to_fall = true;
    soldier.health.current = 0.0;
    soldier.status.destroyed = true;
    logic.objects.insert(id, soldier);

    let next_frame = logic.get_frame() + 1;
    let _ = logic
        .objects
        .get_mut(&id)
        .unwrap()
        .step_motion_contact_with_effects(
            crate::game_logic::object::MotionContact::Start(0.0),
            false,
            next_frame,
            None,
            None,
            &mut Default::default(),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    let pos = logic.objects.get(&id).unwrap().get_position();
    assert!(
        (pos.x - 100.5).abs() < 0.05 && (pos.z - 99.7).abs() < 0.05,
        "flung dead marching soldier must travel horizontally at converted per-frame speed (+0.5, -0.3) instead of levitating in place or jumping 30x; pos={pos:?}"
    );
    assert!(pos.y > 2.5, "vertical fling velocity must still lift the corpse; y={}", pos.y);
}

#[test]
fn wheeled_jump_keeps_inertia_without_airborne_steering() {
    for appearance in [LocomotorAppearance::Motorcycle, LocomotorAppearance::WheelsFour] {
        let mut logic = GameLogic::new();
        let id = ObjectId(9638);
        let mut tmpl = ThingTemplate::new("RidgeVehicle");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut bike = Object::new(tmpl, id, Team::USA);
        hand_locomotor(&mut bike, appearance);
        bike.set_position(Vec3::new(50., 30., 50.));
        bike.movement.max_speed = 120.;
        bike.movement.velocity = Vec3::new(120., -1., 0.);
        bike.movement.target_position = Some(Vec3::new(200., 0., 150.));
        bike.ground_height = 0.;
        logic.objects.insert(id, bike);
        logic.update_movement_for_test(&[id], 1. / 30.);
        let pos = logic.objects.get(&id).unwrap().get_position();
        assert!((pos.x - 54.).abs() < 0.01 && (pos.z - 50.).abs() < 0.01, "{appearance:?} {pos:?}");
    }
}

#[test]
fn ground_march_catches_thin_walls_in_both_directions() {
    let mut grid = PathfindingGrid::new(200., 200., 10.);
    let a = Vec3::new(25., 0., 25.);
    let b = Vec3::new(75., 0., 25.);
    let mid = grid.world_to_grid(a.lerp(b, 0.5));
    grid.set_cell_obstacle(mid, false, false);
    assert!((grid.solid_contact(a, b, false).unwrap().x - 49.99).abs() < 0.001);
    assert!((grid.solid_contact(b, a, true).unwrap().x - 60.01).abs() < 0.001);
    assert!(grid.solid_contact(a.lerp(b, 0.5), b, false).is_none());
    grid.set_cell_obstacle(mid, true, false);
    assert!(grid.solid_contact(a, b, true).is_none());
}

#[test]
fn infantry_holds_aim_across_target_changes_but_releases_to_march() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.status.moving = true;
    unit.status.attacking = true;
    unit.status.is_aiming_weapon = true;
    unit.last_fire_frame = 15;
    unit.fire_intent_count = 1;
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
    unit.status.attacking = false;
    unit.status.is_aiming_weapon = false;
    assert!(unit.holds_weapon_pose(16));
    assert!(!unit.holds_weapon_pose(25));
    unit.set_position(Vec3::X * 0.7);
    unit.observe_gait(true);
    assert!(!unit.holds_weapon_pose(17));
    assert!(unit.visually_moving());
    unit.observe_gait(false);
    assert!(!unit.holds_weapon_pose(18));
}

#[test]
fn infantry_facing_rejects_a_single_backstep_and_still_turns_to_aim() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.set_orientation(0.);
    unit.observe_gait(true);
    unit.set_orientation(3.);
    unit.set_position(-Vec3::X * 0.6);
    unit.observe_gait(true);
    assert!(unit.gait_facing().abs() <= 0.22);
    unit.status.is_aiming_weapon = true;
    for _ in 0..16 {
        unit.observe_gait(true);
    }
    assert!((unit.gait_facing() - 3.).cos() > 0.999);
    unit.set_orientation(-1.);
    unit.observe_gait(false);
    assert_eq!(unit.gait_facing(), unit.get_orientation());
}

#[test]
fn infantry_gait_filters_repeated_crowd_corrections_without_losing_a_real_start() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.status.moving = true;
    for _ in 0..4 {
        unit.observe_gait(true);
    }
    for i in 0..16 {
        unit.set_position(Vec3::X * (0.35 * ((i + 1) % 2) as f32));
        unit.observe_gait(true);
        assert!(!unit.visually_moving());
    }
    unit.set_position(Vec3::X * 0.9);
    unit.observe_gait(true);
    assert!(unit.visually_moving());
}

#[test]
fn infantry_crowd_pursuit_keeps_stride_after_move_flag_clears() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.status.attacking = true;
    unit.observe_gait(true);
    unit.set_position(Vec3::X * 0.7);
    unit.observe_gait(true);
    assert!(unit.visually_moving());
}

#[test]
fn infantry_crowd_blocked_order_does_not_start_a_stride() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.observe_gait(true);
    unit.status.moving = true;
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
}

#[test]
fn infantry_crowd_coasts_only_after_real_stride() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.movement.max_speed = 30.;
    unit.observe_gait(true);
    unit.status.moving = true;
    unit.set_position(Vec3::X * 0.7);
    unit.observe_gait(true);
    assert!(unit.visually_moving());
    unit.observe_gait(true);
    assert!(unit.visually_moving());
    unit.observe_gait(true);
    assert!(unit.visually_moving());
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
    assert!(unit.status.moving);
    unit.set_position(Vec3::X * 100.);
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
}

#[test]
fn infantry_stationary_pursuit_does_not_alias_into_run() {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(
        "Object RangerAliasProbe\n Draw = W3DModelDraw ModuleTag_Draw\n  DefaultConditionState\n   Model = Standing\n  End\n  ConditionState = MOVING\n   Model = Running\n   AliasConditionState = MOVING ATTACKING\n  End\n End\nEnd\n",
        "ranger_alias_probe.ini",
    ).unwrap();
    let definition = parser.get_definition("RangerAliasProbe").unwrap();

    let mut unit = ranger_at(9640, Vec3::ZERO);
    unit.status.attacking = true;
    unit.weapon_fire_status = crate::game_logic::WeaponFireStatus::ReadyToFire;
    unit.observe_gait(true);
    let id = unit.id;
    let mut world = GameLogic::new();
    world.add_object(unit);
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let input = frame.native_resident_drawable_inputs().into_iter()
        .find(|input| input.id == id).unwrap();
    let bits = input.model_condition_bits_with_combat_flags();
    assert!(world.host_object(id).unwrap().status.attacking);
    let selected = definition.select_draw_models_for_conditions(bits).unwrap();
    assert_eq!(selected[0].model_key, "Standing");

    let mut classic = ranger_at(9641, Vec3::ZERO);
    classic.status.attacking = true;
    classic.weapon_fire_status = crate::game_logic::WeaponFireStatus::ReadyToFire;
    classic.observe_gait(false);
    let classic_id = classic.id;
    let mut classic_world = GameLogic::new();
    classic_world.add_object(classic);
    let classic_frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut classic_world, 0).unwrap();
    let classic_input = classic_frame.native_resident_drawable_inputs().into_iter()
        .find(|input| input.id == classic_id).unwrap();
    assert_ne!(
        classic_input.model_condition_bits_with_combat_flags()
            & (1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_ATTACKING),
        0,
    );
}

#[test]
fn infantry_gait_stops_on_block_and_resumes_on_displacement() {
    let mut unit = ranger_at(9639, Vec3::ZERO);
    unit.status.moving = true;
    unit.movement.velocity = Vec3::X * 30.;
    unit.movement.max_speed = 20.;
    for tick in 0..4 {
        unit.set_position(Vec3::X * (tick as f32 * 0.08));
        unit.observe_gait(true);
    }
    assert!(!unit.visually_moving());
    assert_eq!(unit.observed_stride_speed(), Some(0.));
    assert!(unit.status.moving);
    unit.set_position(Vec3::X * 0.54);
    unit.observe_gait(true);
    assert!((unit.observed_stride_speed().unwrap() - 9.).abs() < 0.001);
    unit.set_position(Vec3::X);
    unit.observe_gait(true);
    assert!(unit.visually_moving());
    unit.status.moving = false;
    unit.set_position(Vec3::X * 1.4);
    unit.observe_gait(true);
    assert!(unit.visually_moving());
    unit.set_position(Vec3::X * 100.);
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
}

#[test]
fn infantry_plants_feet_without_losing_attack_move_destination() {
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let id = ObjectId(9670);
    let start = Vec3::new(35., 0., 45.);
    let goal = start + Vec3::X * 60.;
    let mut unit = ranger_at(id.0, start);
    unit.set_ai_state(AIState::AttackMoving, 0, &mut ObjectAudio::record(&mut Vec::new()));
    unit.set_attack_substate(crate::game_logic::AttackSubState::FireWeapon);
    unit.set_status_attacking(true);
    unit.set_status_moving(true);
    world.pathfinding_system.grid = PathfindingGrid::new(300., 200., 10.);
    let target = ObjectId(9671);
    let mut victim = ranger_at(target.0, start + Vec3::X * 40.);
    victim.health.current = 100.;
    world.objects.insert(target, victim);
    unit.weapon = Some(crate::game_logic::Weapon {
        damage: 10.,
        range: 80.,
        ..Default::default()
    });
    unit.target = Some(target);
    unit.movement.velocity = Vec3::X * 20.;
    unit.movement.target_position = Some(goal);
    world.objects.insert(id, unit);
    world.update_movement_for_test(&[id], 1. / 30.);
    let unit = world.objects.get(&id).unwrap();
    assert_eq!(unit.get_position(), start);
    assert_eq!(unit.movement.target_position, Some(goal));
    assert_eq!(unit.movement.velocity.x, 0.);
    assert!(!unit.status.moving);

    // The movement tick can precede the next target refresh.
    world.objects.get_mut(&target).unwrap().set_position(start + Vec3::X * 180.);
    world.update_movement_for_test(&[id], 1. / 30.);
    assert!(world.objects[&id].status.moving);
    {
        let victim = world.objects.get_mut(&target).unwrap();
        victim.set_position(start + Vec3::X * 40.);
        victim.status.destroyed = true;
    }
    for _ in 0..8 {
        world.update_movement_for_test(&[id], 1. / 30.);
        world.tick_physics_collisions_all();
    }
    assert!(world.objects[&id].get_position().x > start.x);
}

#[test]
fn wheeled_jump_lands_without_crossing_the_floor() {
    let mut tmpl = ThingTemplate::new("RidgeVehicle");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut bike = Object::new(tmpl, ObjectId(9640), Team::USA);
    hand_locomotor(&mut bike, LocomotorAppearance::Motorcycle);
    bike.immune_to_falling_damage = true;
    bike.set_position(Vec3::Y * 120.);
    bike.ground_height = 0.;
    let mut events = crate::game_logic::HostHealthEvents::default();
    for frame in 0..32 {
        bike.tick_physics_motion_step(frame, 0., &mut events);
        assert!(bike.get_position().y >= 0.);
        if bike.get_position().y == 0. {
            assert!(frame > 2);
            return;
        }
    }
    panic!("bike still airborne at {:?}", bike.get_position());
}

#[test]
fn chassis_contact_catches_a_grazing_flank_and_allows_parallel_travel() {
    use glam::Vec2;
    let mut grid = PathfindingGrid::new(200., 200., 10.);
    grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(55., 0., 55.)), false, false);
    let a = Vec3::new(25., 0., 46.);
    let b = a + Vec3::X * 60.;
    let sweep = |a, b, dir| grid.chassis_contact(a, b, dir, Vec2::new(8., 5.), false);
    let (stop, axis) = sweep(a, b, Vec2::X).unwrap();
    assert!((stop.x - 41.99).abs() < 0.001);
    assert_eq!(axis, -Vec2::X);
    assert!(sweep(stop, stop + Vec3::Z * 40., Vec2::X).is_none());
    assert!(sweep(a - Vec3::Z * 2., b - Vec3::Z * 2., Vec2::X).is_none());
    assert!(sweep(a - Vec3::Z * 2., b - Vec3::Z * 2., Vec2::Y).is_some());
    assert!(sweep(b, a, Vec2::X).unwrap().0.x > 68.);

    let mut vehicle = Object::new(ThingTemplate::new("TestCar"), ObjectId(9680), Team::USA);
    vehicle.set_orientation(0.);
    let mut shape = *vehicle.geometry_info();
    shape.authored = true;
    shape.geom_type = crate::game_logic::HostGeometryType::Box;
    shape.major_radius = 8.;
    shape.minor_radius = 5.;
    vehicle.set_geometry_shape(shape);
    vehicle.movement.velocity = Vec3::new(30., 0., 5.);
    let near = Vec3::new(41., 0., 46.);
    let next = near + Vec3::new(2., 0., 1.);
    let driven = grid.march_contact(&vehicle, near, next, generals_sim::world_rules::MotionRules::Enhanced);
    let inertial = grid.ground_contact(&vehicle, near, next);
    assert_eq!(driven, inertial, "a short drive must still sweep the flank");
    let (hit, velocity) = driven.unwrap();
    assert!((hit.x - stop.x).abs() < 0.01);
    assert_eq!(hit.z, next.z);
    assert_eq!(velocity, Vec3::Z * 5.);
    assert!(grid.ground_contact(&vehicle, a, b).is_some());
    assert_eq!(
        grid.march_contact(&vehicle, a, b, generals_sim::world_rules::MotionRules::Classic),
        Some((stop, Vec3::ZERO)),
        "Classic braking still needs the same hull clearance",
    );
}

#[test]
fn walking_contact_keeps_tangent_and_resolves_coincident_feet() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
    let p = Vec3::new(49.9, 0., 25.);
    let grid = &mut world.pathfinding_system.grid;
    grid.set_cell_obstacle(grid.world_to_grid(p + Vec3::X), false, false);
    let mut a = ranger_at(9921, p);
    assert_eq!(a.pathfind_layer, generals_sim::pathfinding::PathfindLayerEnum::Ground as u8);
    a.movement.velocity = Vec3::new(15., 0., 12.);
    let (stop, v) = grid.ground_contact(&a, p, p + Vec3::new(0.5, 0., 0.4)).unwrap();
    assert!(stop.x < 50. && (stop.z - 25.4).abs() < 0.001);
    assert_eq!(v, Vec3::Z * 12.);
    let b = ranger_at(9922, p);
    let ids = [b.id, a.id];
    world.objects.insert(a.id, a);
    world.objects.insert(b.id, b);
    for _ in 0..10 {
        let mut contacts = crate::game_logic::game_logic::world_tick::world_contacts::WorldContacts::default();
        contacts.receive(&world, &world.objects[&ids[0]], &world.objects[&ids[1]]);
        contacts.commit(&mut world, &mut Default::default());
    }
    let positions = ids.map(|id| world.objects[&id].get_position());
    assert!(positions.iter().all(|q| q.x < 50.));
    assert!(positions[0].distance(positions[1]) > 2.9, "{positions:?}");
}

#[test]
fn ground_contacts_transfer_only_closing_motion_to_loose_stones() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
    let mut chassis = ranger_at(9923, Vec3::new(45., 0., 50.));
    chassis.loco_appearance = LocomotorAppearance::Treads;
    // Heavy enough that the mass coupling keeps the closing transfer within
    // a percent of the full pre-coupling displacement this test pins.
    chassis.physics_mass = 1000.;
    let id = ObjectId(9924);
    let mut template = ThingTemplate::new("RockClusterSmall01");
    template.add_kind_of(KindOf::Immobile);
    let mut stone = Object::new(template, id, Team::USA);
    stone.set_position(Vec3::new(50., 0., 50.));
    world.objects.insert(id, stone);
    // The first shove leaves the stone moving at nearly 30. Matching its
    // speed transfers no second impulse. Catching up at 60 closes at 30.
    for (speed, expected, reverse) in [
        (30., 51., false), (0., 51., false), (-30., 51., false),
        (30., 51., true), (60., 52., true),
    ] {
        chassis.movement.velocity = Vec3::X * speed;
        let mut contacts = crate::game_logic::game_logic::world_tick::world_contacts::WorldContacts::default();
        let stone = &world.objects[&id];
        let (a, b) = if reverse { (stone, &chassis) } else { (&chassis, stone) };
        assert!(contacts.receive(&world, a, b));
        contacts.commit(&mut world, &mut Default::default());
        let x = world.objects[&id].get_position().x;
        assert!((x - expected).abs() < 0.02, "speed {speed} reverse {reverse}: {x} vs {expected}");
    }
}

#[test]
fn ground_contacts_use_the_nearest_chassis_face_in_either_order() {
    use crate::game_logic::game_logic::world_tick::world_contacts::WorldContacts;
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
    let p = Vec3::new(50., 0., 50.);
    let mut car = ranger_at(9925, p);
    car.loco_appearance = LocomotorAppearance::Treads;
    car.set_orientation(0.);
    let mut shape = *car.geometry_info();
    shape.authored = true;
    shape.geom_type = crate::game_logic::HostGeometryType::Box;
    shape.major_radius = 8.;
    shape.minor_radius = 3.;
    car.set_geometry_shape(shape);
    let start = p + Vec3::new(5., 0., 2.);
    let id = ObjectId(9926);
    for reverse in [false, true] {
        world.objects.insert(id, ranger_at(id.0, start));
        let walker = &world.objects[&id];
        let mut contacts = WorldContacts::default();
        let (a, b) = if reverse { (walker, &car) } else { (&car, walker) };
        assert!(!contacts.receive(&world, a, b));
        contacts.commit(&mut world, &mut Default::default());
        assert_eq!(world.objects[&id].get_position(), start + Vec3::Z * 0.8);
    }
    let mut contacts = WorldContacts::default();
    car.ignored_obstacle_id = Some(id);
    contacts.receive(&world, &car, &world.objects[&id]);
    contacts.commit(&mut world, &mut Default::default());
    assert_eq!(world.objects[&id].get_position(), start + Vec3::Z * 0.8);
}

#[test]
fn ground_contacts_leave_heavy_rock_in_place_and_respect_wall() {
    use crate::game_logic::game_logic::world_tick::world_contacts::WorldContacts;
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
    let p = Vec3::new(49.8, 0., 45.);
    let grid = &mut world.pathfinding_system.grid;
    grid.set_cell_obstacle(grid.world_to_grid(p + Vec3::X), false, false);
    let mut template = ThingTemplate::new("RockClusterLarge01");
    template.add_kind_of(KindOf::Immobile);
    let mut rock = Object::new(template, ObjectId(9927), Team::USA);
    rock.set_position(p - Vec3::X);
    let walker = ranger_at(9928, p);
    let id = walker.id;
    world.objects.insert(id, walker);
    world.objects.insert(rock.id, rock);
    let mut contacts = WorldContacts::default();
    contacts.receive(&world, &world.objects[&id], &world.objects[&ObjectId(9927)]);
    contacts.commit(&mut world, &mut Default::default());
    let x = world.objects[&id].get_position().x;
    assert!(x > p.x && x < 50., "{x}");
    assert_eq!(world.objects[&ObjectId(9927)].get_position(), p - Vec3::X);
}

#[test]
fn driven_chassis_preserves_wall_tangent_until_a_second_face() {
    use generals_sim::world_rules::MotionRules;
    let mut grid = PathfindingGrid::new(100., 100., 10.);
    let from = Vec3::new(49.9, 0., 29.5);
    let to = from + Vec3::new(0.5, 0., 1.);
    grid.set_cell_obstacle(grid.world_to_grid(from + Vec3::X), false, false);
    let mut unit = Object::new(ThingTemplate::new("CornerCar"), ObjectId(9681), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
    unit.movement.velocity = (to - from) * 30.;
    let step = |grid: &PathfindingGrid, rules| grid.march_contact(&unit, from, to, rules).unwrap();
    assert_eq!(step(&grid, MotionRules::Classic).1, Vec3::ZERO);
    let (stop, velocity) = step(&grid, MotionRules::Enhanced);
    assert!(stop.x < 50. && (stop.z - to.z).abs() < 0.001);
    assert_eq!(velocity, Vec3::Z * 30.);
    grid.set_cell_obstacle(grid.world_to_grid(from + Vec3::Z), false, false);
    let (corner, velocity) = step(&grid, MotionRules::Enhanced);
    assert!(corner.x < 50. && corner.z < 30.);
    assert_eq!(velocity, Vec3::ZERO);
}

#[test]
fn a_builder_can_leave_its_assigned_pad_without_ignoring_the_next_wall() {
    let mut grid = PathfindingGrid::new(200., 200., 10.);
    let site = ObjectId(810);
    let next_wall = ObjectId(811);
    let at = |x| Vec3::new(x, 0., 55.);
    for (x, owner) in [(45., site), (55., site), (65., site), (95., next_wall)] {
        grid.set_cell_obstacle_owned(grid.world_to_grid(at(x)), false, false, owner.0, Some(0), Some(Team::USA));
    }
    let mut template = ThingTemplate::new("ExitDozer");
    template.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Dozer).set_health(100.);
    let mut builder = Object::new(template, ObjectId(203), Team::USA);
    let mut shape = *builder.geometry_info();
    shape.authored = true;
    shape.geom_type = crate::game_logic::HostGeometryType::Box;
    shape.major_radius = 8.;
    shape.minor_radius = 5.;
    builder.set_geometry_shape(shape);
    builder.set_position(at(45.));
    builder.set_orientation(0.);
    builder.loco_appearance = LocomotorAppearance::Treads;
    builder.movement.velocity = Vec3::X * 30.;
    assert!(!grid.ground_step_clear(&builder, at(45.), at(80.)));
    builder.set_dozer_task_build_target(Some(site));
    builder.ignored_obstacle_id = Some(site);
    assert!(grid.ground_step_clear(&builder, at(45.), at(80.)));
    let (stop, velocity) = grid.ground_contact(&builder, at(45.), at(120.)).unwrap();
    assert!((stop.x - 86.99).abs() < 0.02, "{stop:?}");
    assert_eq!(velocity, Vec3::ZERO);
    builder.ignored_obstacle_id = None;
    builder.set_dozer_task_build_target(None);
    assert!(!grid.ground_step_clear(&builder, at(80.), at(45.)));

    // A factory admits its own unit only for the exit leg. The producer
    // ID survives that leg, so it cannot grant permanent access on its own.
    builder.producer_id = Some(site);
    builder.ignored_obstacle_id = Some(next_wall);
    assert!(!grid.ground_step_clear(&builder, at(45.), at(80.)));
    builder.ignored_obstacle_id = Some(site);
    assert!(grid.ground_step_clear(&builder, at(45.), at(80.)));
    assert!(!grid.ground_step_clear(&builder, at(45.), at(120.)));
    builder.ignored_obstacle_id = None;
    assert!(!grid.ground_step_clear(&builder, at(80.), at(45.)));
}
