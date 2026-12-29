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
                unit.get_position(), unit.geometry_info().minor_radius, unit.motion.pathfind_layer, 2,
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
    assert_eq!(worlds[0].objects.get(&id).unwrap().motion.pathfind_layer, 2);
    assert_eq!(worlds[1].objects.get(&id).unwrap().motion.pathfind_layer, 1);

    // The next optimized segment starts at the ground node, whose raw
    // predecessor is the skipped bridge node. It must leave the bridge even
    // though the first optimized node still has the bridge layer.
    for world in &mut worlds {
        world.set_fixture_object_position(id, Vec3::new(85.0, 20.0, 50.0));
        world.update_movement_locomotor_pass(&[id], 0.0).unwrap();
        let unit = world.objects.get(&id).unwrap();
        assert_eq!(unit.motion.pathfind_layer, 1);
        assert_eq!(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor), 2);
        assert_eq!(unit.movement.path.len(), 3);
        assert!(unit.status.moving, "movement must continue after the skipped raw node");
        world.set_fixture_object_position(id, Vec3::new(95.0, 20.0, 50.0));
        world.update_movement_locomotor_pass(&[id], 0.0).unwrap();
        let unit = world.objects.get(&id).unwrap();
        assert_eq!(unit.motion.pathfind_layer, 1);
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
        unit.motion.pathfind_layer = layer;
        unit.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
        unit.motion.navigation.requested_destination = Some(Vec3::new(115.0, height, z));
        unit.motion.navigation.is_final_goal = true;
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
    unit.motion.pathfind_layer = 2;
    unit.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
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
    unit.motion.pathfind_layer = 2;
    unit.motion.navigation.is_final_goal = true;
    logic.objects.insert(id, unit);
    assert!(logic.assign_unit_path(id, goal, &[mid]));
    let unit = logic.objects.get(&id).unwrap();
    assert!(unit.movement.path.len() >= 3);
    assert!((0..unit.movement.path.len()).all(|i| unit.movement.path.optimized_layer(i) == Some(2)));
}

#[test]
fn dock_approach_replaces_a_queued_move_once_and_keeps_its_two_second_retry() {
    use crate::game_logic::AIState;
    use generals_sim::time::LOGIC_HZ;

    let mut world = GameLogic::new();
    let id = ObjectId(9640);
    let goal = Vec3::new(85.0, 0.0, 45.0);
    let mut worker = ranger_at(id.0, Vec3::new(15.0, 0.0, 45.0));
    worker.motion.navigation.path_timestamp = 100;
    world.objects.insert(id, worker);
    world.timing.frame = 102;

    // The next supply tick can reserve the same point an ordinary move requested.
    assert!(world.path_approach_with_state(id, goal, AIState::Gathering));
    let nav = &world.host_object(id).unwrap().motion.navigation;
    assert!(!nav.is_approach_path);
    assert_eq!(nav.queue_for_path_frame, 102 + LOGIC_HZ);

    for frame in [102, 103, 104] {
        world.timing.frame = frame;
        assert!(world.dock_approach_with_state(id, goal, AIState::Gathering));
        let worker = world.host_object(id).unwrap();
        let nav = &worker.motion.navigation;
        assert_eq!(worker.ai_state(), AIState::Gathering);
        assert!(nav.is_approach_path && nav.is_final_goal && nav.waiting_for_path);
        assert_eq!(nav.requested_destination, Some(goal));
        assert_eq!(nav.queue_for_path_frame, 102 + 2 * LOGIC_HZ);
    }
}

#[test]
fn dock_approach_does_not_inherit_the_previous_obstacle_or_move_retry() {
    use crate::game_logic::AIState;
    use generals_sim::time::LOGIC_HZ;

    let mut world = GameLogic::new();
    let id = ObjectId(9641);
    let mut worker = ranger_at(id.0, Vec3::new(15.0, 0.0, 45.0));
    worker.motion.navigation.path_timestamp = 100;
    worker.motion.blocking.ignored_obstacle_id = Some(ObjectId(9642));
    world.objects.insert(id, worker);
    world.timing.frame = 102;
    let goal = Vec3::new(85.0, 0.0, 45.0);
    assert!(world.dock_approach_with_state(id, goal, AIState::Gathering));
    let worker = world.host_object(id).unwrap();
    assert_eq!(worker.motion.blocking.ignored_obstacle_id, None);
    assert_eq!(
        worker.motion.navigation.queue_for_path_frame,
        102 + 2 * LOGIC_HZ
    );
}

#[test]
fn fast_attack_approach_and_safe_repath_wait_two_seconds() {
    let mut attack = Object::new(ThingTemplate::new("Ranger"), ObjectId(9621), Team::USA);
    attack.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    assert!(attack.begin_request_attack_path(None, Vec3::new(10.0, 0.0, 0.0), 100));
    attack.motion.navigation.path_timestamp = 100;
    assert!(!attack.begin_request_attack_path(None, Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(attack.motion.navigation.queue_for_path_frame, 162);
    assert_eq!(
        attack.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );

    let mut approach = Object::new(ThingTemplate::new("Ranger"), ObjectId(9622), Team::USA);
    approach.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    assert!(approach.begin_request_approach_path(Vec3::new(10.0, 0.0, 0.0), 100));
    approach.motion.navigation.path_timestamp = 100;
    assert!(!approach.begin_request_approach_path(Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(approach.motion.navigation.queue_for_path_frame, 162);
    assert_ne!(
        approach.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );

    let mut safe = Object::new(ThingTemplate::new("Ranger"), ObjectId(9623), Team::USA);
    assert!(safe.begin_request_safe_path(ObjectId(1), Vec3::new(10.0, 0.0, 0.0), 100));
    safe.motion.navigation.path_timestamp = 100;
    assert!(!safe.begin_request_safe_path(ObjectId(1), Vec3::new(20.0, 0.0, 0.0), 102));
    assert_eq!(safe.motion.navigation.queue_for_path_frame, 162);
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
    unit.motion.navigation.path_timestamp = 100;
    assert!(!unit.begin_request_move_path(Vec3::new(50.0, 0.0, 0.0), 102));
    unit.motion.navigation.queue_for_path_frame = 1;
    unit.movement.max_speed = 20.0;
    logic.objects.insert(id, unit);
    logic.timing.frame = 1;
    logic.update_owned_path_retry(id);
    let _ = logic.process_pathfind_queue();
    let obj = logic.objects.get(&id).expect("ranger");
    assert_eq!(obj.motion.navigation.queue_for_path_frame, 0);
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
    assert!(attack.armament.weapon.is_some());
    assert!(attack.begin_request_attack_path(Some(victim_id), Vec3::new(10.0, 0.0, 0.0), 200));
    attack.motion.navigation.path_timestamp = 200;
    assert!(!attack.begin_request_attack_path(Some(victim_id), Vec3::new(30.0, 0.0, 0.0), 202));
    assert!(attack.motion.navigation.is_attack_path);
    attack.motion.navigation.queue_for_path_frame = 2;
    logic.objects.insert(atk_id, attack);
    logic.update_owned_path_retry(atk_id);
    let mid = logic.objects.get(&atk_id).expect("attack");
    assert_eq!(mid.motion.navigation.queue_for_path_frame, 2);
    assert!(mid.motion.navigation.waiting_for_path);
    assert!(mid.movement.path.is_empty());
    logic.timing.frame = 2;
    logic.update_owned_path_retry(atk_id);
    let _ = logic.process_pathfind_queue();
    let done = logic.objects.get(&atk_id).expect("attack");
    assert_eq!(done.motion.navigation.queue_for_path_frame, 0);
    assert!(done.motion.navigation.is_attack_path);
    assert!(!done.movement.path.is_empty());
}

#[test]
fn safe_queue_one_repulsor_clears_the_old_path() {
    let mut logic = GameLogic::new();
    let mut definitions = logic.definitions.map_definitions.ai_definitions.data().clone();
    definitions.repulsed_distance = 40.0;
    logic.set_ai_definition_base(definitions);
    let id = ObjectId(9631);
    let threat = ObjectId(9632);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl.clone(), id, Team::USA);
    unit.movement.max_speed = 20.0;
    unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    unit.sensors.vision.vision_range = 30.0;
    unit.motion.navigation.is_safe_path = true;
    unit.motion.navigation.requested_victim_id = Some(threat);
    unit.motion.navigation.is_attack_path = true;
    unit.set_locomotor_goal_position_explicit(Vec3::new(5.0, 0.0, 0.0));
    unit.motion.navigation.safe_path_repulsor2 = None;
    unit.movement.set_path_coords(vec![Vec3::new(999.0, 0.0, 999.0)]);
    unit.set_position(Vec3::new(10.0, 0.0, 0.0));
    // C++ requestSafePath/requestApproachPath admits this latch before queueForPath.
    unit.motion.navigation.waiting_for_path = true;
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
    assert!(!obj.motion.navigation.waiting_for_path);
    assert!(
        !obj.movement.path.is_empty(),
        "one repulsor must still produce a flee path"
    );
    let radius = 30.0 + 40.0;
    assert!(!obj.motion.navigation.waiting_for_path);
    assert!(!obj.motion.navigation.is_attack_path);
    assert_eq!(
        obj.motion.locomotor.locomotor_goal_type,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    unit.movement.max_speed = 40.0;
    unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    unit.motion.navigation.is_approach_path = true;
    unit.movement.set_path_coords(vec![Vec3::new(999.0, 0.0, 999.0)]);
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    // C++ requestSafePath/requestApproachPath admits this latch before queueForPath.
    unit.motion.navigation.waiting_for_path = true;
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
        !obj.motion.navigation.is_approach_path,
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
