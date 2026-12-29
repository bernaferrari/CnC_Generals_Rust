use super::*;
use generals_game_domain::math::PortableMath as _;
#[test]
fn neutral_walkers_break_a_deadlock_without_replacing_their_orders() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut template = ThingTemplate::new("CrossingWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    for id in 1..=2 {
        let mut actor = Object::new(template.clone(), ObjectId(id), Team::Neutral);
        actor.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        actor.set_position(Vec3::new(100. + id as f32, 0., 100.));
        actor.movement.max_speed = 8.;
        actor.set_physical_velocity(if id == 1 { Vec3::X * 8. } else { -Vec3::X * 8. });
        actor.movement.target_position =
            Some(actor.get_position() + actor.physical_velocity() * 10.);
        world.objects.insert(actor.id, actor);
    }
    let mut crowd = Crowd::survey(&world);
    let id = ObjectId(1);
    let goal = world.objects[&id].movement.target_position;
    let limit = |w: &GameLogic, crowd: &mut Crowd| {
        w.find_way(crowd, &w.objects[&id], Vec3::X, 80.)
            .map(|c| c.speed_limit)
    };
    assert_eq!(limit(&world, &mut crowd), Some(0.));
    world.objects.get_mut(&id).unwrap().motion.blocking.standstill.1 = Object::IMPATIENT;
    assert_eq!(limit(&world, &mut crowd), None, "resume the original route");
    assert_eq!(world.objects[&id].movement.target_position, goal);

    // A parked chassis needs a real sweep even for a stalled pedestrian.
    // The short probe must never let that unit slip through a traffic hold.
    let peer = &mut crowd.bodies[crowd.places[&ObjectId(2)] as usize];
    peer.is_walker = false;
    peer.moving = false;
    peer.velocity = Vec2::ZERO;
    peer.speed = 0.;
    peer.course = peer.axis;
    let cruise = world.objects[&id].march_speed(world.rules.motion_rules);
    assert!(limit(&world, &mut crowd).is_some_and(|speed| speed > 0. && speed < cruise * 0.5));
    crowd.queue.insert(id, 0.);
    assert_eq!(limit(&world, &mut crowd), Some(0.));
}

#[test]
fn a_stalled_driver_checks_the_nose_before_committing_to_a_turn() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut grid = crate::game_logic::PathfindingGrid::new(200., 200., 10.);
    grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(55., 0., 55.)), false, false);
    let mut template = ThingTemplate::new("TurningTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(54);
    let mut actor = Object::new(template, id, Team::Neutral);
    actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let mut shape = *actor.geometry_info();
    shape.authored = true;
    shape.geom_type = crate::game_logic::HostGeometryType::Box;
    shape.major_radius = 8.;
    shape.minor_radius = 5.;
    actor.set_geometry_shape(shape);
    let from = Vec3::new(41.9, 0., 46.);
    actor.set_orientation(0.);
    actor.set_position(from);
    actor.motion.blocking.standstill.1 = 15;
    world.objects.insert(id, actor);
    let crowd = Crowd::survey(&world);
    let actor = &world.objects[&id];
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let want = Vec2::new(0.8, -0.6);
    let search = HeadingSearch::new(&crowd, me, want, 30., 45.);
    let probe = |v: Vec2| from + Vec3::new(v.x, 0., v.y) * me.radius;
    assert!(
        grid.steering_contact(from, probe(want), want, Vec2::new(8., 5.), false)
            .is_none()
    );
    assert!(!grid.ground_step_clear(actor, from, probe(want)));
    let lane = search.choose(&crowd, &grid, actor, &search.distances(), false);
    assert!(grid.ground_step_clear(actor, from, probe(search.directions[lane])));

    let goal = probe(want);
    let bend = from - Vec3::Z * 5.;
    world.pathfinding_system.grid = grid;
    let actor = world.objects.get_mut(&id).unwrap();
    actor.movement.set_path_coords(vec![from, bend, goal]);
    actor.movement.path_cursor = actor.movement.path.cursor_at_ordinal(1);
    world.cut_corners(&[id]);
    assert_eq!(
        world.objects[&id].movement.current_path_position(),
        Some(bend)
    );
    world
        .objects
        .get_mut(&id)
        .unwrap()
        .set_orientation((-want.y).p_atan2(want.x));
    world.cut_corners(&[id]);
    assert_eq!(
        world.objects[&id].movement.current_path_position(),
        Some(goal)
    );
}

#[test]
fn a_short_final_lead_only_stops_a_driver_at_the_assigned_post() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
    let mut template = ThingTemplate::new("RedirectedTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.major_radius = 16.;
    template.geometry.geometry_info.minor_radius = 8.;
    let id = ObjectId(1);
    let mut driver = Object::new(template, id, Team::USA);
    driver.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let at = Vec3::new(200., 0., 200.);
    let lead = at - Vec3::X * 3.;
    driver.set_position(at);
    driver.set_orientation(0.);
    driver.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    driver.movement.set_path_coords(vec![at, lead]);
    driver.movement.path_cursor = driver.movement.path.cursor_at_ordinal(1);
    driver.movement.target_position = Some(lead);
    world.objects.insert(id, driver);

    for (post, stop) in [(at + Vec3::Z * 300., false), (lead, true)] {
        world.objects.get_mut(&id).unwrap().motion.navigation.requested_destination = Some(post);
        world.share_berths(&[id]);
        let mut crowd = Crowd::survey(&world);
        world.find_way(&mut crowd, &world.objects[&id], -Vec3::X, 3.);
        assert_eq!(crowd.stop_at_post.contains(&id), stop, "post {post:?}");
    }
}

#[test]
fn special_routes_clear_the_nearest_blocker_without_losing_the_order() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
    let mut template = ThingTemplate::new("ExactRouteTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(1);
    let mut actor = Object::new(template, id, Team::USA);
    actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    actor.set_position(Vec3::new(200., 0., 200.));
    world.objects.insert(id, actor);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let mut search = HeadingSearch::new(&crowd, me, Vec2::X, 30., 45.);
    search.candidates = vec![
        YieldCandidate {
            distance: 31.,
            id: ObjectId(2),
            is_walker: false,
        },
        YieldCandidate {
            distance: 8.,
            id: ObjectId(3),
            is_walker: false,
        },
    ];
    let mut goal = SteeringGoal {
        want: Vec2::X,
        left: 80.,
        stalled: true,
        doorway_guided: false,
        queue: None,
        close_pass: true,
    };
    for kind in 0..3 {
        let o = world.objects.get_mut(&id).unwrap();
        o.motion.navigation.is_attack_path = kind == 0;
        o.motion.navigation.is_safe_path = kind == 1;
        o.motion.navigation.is_exact_path = kind == 2;
        for queue in [None, Some(0.)] {
            goal.queue = queue;
            let mut plan = Plan::default();
            search.finish_plan(&crowd, &world.pathfinding_system.grid, o, &goal, &mut plan);
            if queue.is_none() {
                assert_eq!(plan.asked, vec![(ObjectId(3), Vec2::X)]);
            } else {
                assert!(plan.asked.is_empty());
            }
            assert!(!plan.stop_at_post);
        }
    }
}

#[test]
fn walker_uses_the_far_post_to_pass_a_parked_tank_without_cutting_walls() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut t = ThingTemplate::new("FootTraffic");
    t.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut walker = Object::new(t, id, Team::USA);
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    let from = Vec3::new(110., 0., 150.);
    let post = from + Vec3::X * 45.;
    walker.set_position(from);
    walker.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    walker.motion.navigation.requested_destination = Some(post);
    world.objects.insert(id, walker);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let blocker = Body {
        id: ObjectId(2),
        at: me.at + Vec2::X * 15.,
        axis: Vec2::X,
        is_walker: false,
        moving: false,
        disc_offset: 4.,
        radius: 7.,
        ..*me
    };
    let goal = SteeringGoal {
        want: Vec2::X,
        left: f32::INFINITY,
        stalled: false,
        doorway_guided: false,
        queue: None,
        close_pass: false,
    };
    let mut search = HeadingSearch::new(&crowd, me, goal.want, 20., 30.);
    search.parked_ahead = Some((1., blocker));
    let o = &world.objects[&id];
    let grid = &mut world.pathfinding_system.grid;
    let mut plan = Plan::default();
    search.finish_plan(&crowd, grid, o, &goal, &mut plan);
    let course = plan.course.unwrap();
    assert!(course.heading.z.abs() > 0.5);
    assert!(plan.asked.is_empty());
    grid.set_cell_obstacle(grid.world_to_grid(from + Vec3::X * 20.), false, false);
    assert!(search.detour_target(grid, o, &goal, 1., blocker).is_none());
}

#[test]
fn pinned_infantry_probe_the_shoulder_without_skipping_doorway_or_exact_orders() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut t = ThingTemplate::new("CornerWalker");
    t.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut walker = Object::new(t, id, Team::USA);
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    walker.set_position(Vec3::new(150., 0., 150.));
    walker.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    walker.motion.navigation.requested_destination = Some(Vec3::new(210., 0., 150.));
    walker.motion.blocking.standstill.1 = WALKER_PROBE_TICKS - 1;
    world.objects.insert(id, walker);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let search = HeadingSearch::new(&crowd, me, Vec2::X, 20., 30.);
    let mut goal = SteeringGoal {
        want: Vec2::X,
        left: 60.,
        stalled: true,
        doorway_guided: false,
        queue: None,
        close_pass: false,
    };
    let plan = |world: &GameLogic, goal: &SteeringGoal| {
        let mut result = Plan::default();
        search.finish_plan(
            &crowd,
            &world.pathfinding_system.grid,
            &world.objects[&id],
            goal,
            &mut result,
        );
        result.course
    };
    assert!(plan(&world, &goal).is_none());
    world.objects.get_mut(&id).unwrap().motion.blocking.standstill.1 = WALKER_PROBE_TICKS;
    let first = plan(&world, &goal).unwrap().heading;
    assert!(first.z.abs() > 0.9);
    world.objects.get_mut(&id).unwrap().motion.blocking.standstill.1 = WALKER_PROBE_TICKS + WALKER_PROBE_TICKS / 2;
    assert!(
        plan(&world, &goal).is_none(),
        "return to the original route after one sidestep"
    );
    world.objects.get_mut(&id).unwrap().motion.blocking.standstill.1 = WALKER_PROBE_TICKS * 2;
    assert!(first.z * plan(&world, &goal).unwrap().heading.z < 0.);
    let mut blocked = HeadingSearch::new(&crowd, me, Vec2::X, 20., 30.);
    blocked.candidates = vec![
        YieldCandidate {
            distance: 1.,
            id: ObjectId(2),
            is_walker: true,
        },
        YieldCandidate {
            distance: 3.,
            id: ObjectId(3),
            is_walker: false,
        },
        YieldCandidate {
            distance: 4.,
            id: ObjectId(4),
            is_walker: false,
        },
    ];
    let mut retry = Plan::default();
    blocked.finish_plan(
        &crowd,
        &world.pathfinding_system.grid,
        &world.objects[&id],
        &goal,
        &mut retry,
    );
    assert_eq!(retry.asked, vec![(ObjectId(3), Vec2::X)]);
    assert!(retry.course.is_some());
    goal.queue = Some(0.);
    assert_eq!(plan(&world, &goal).unwrap().speed_limit, 0.);
    goal.queue = None;
    world.objects.get_mut(&id).unwrap().motion.navigation.is_exact_path = true;
    assert!(plan(&world, &goal).is_none());
}

#[test]
fn steering_commits_a_prediction_only_once_and_only_for_the_same_leg() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("PreparedDriver");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(1);
    let mut driver = Object::new(template, id, Team::USA);
    driver.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    driver.set_position(Vec3::new(120., 0., 120.));
    world.objects.insert(id, driver);
    let driver = &world.objects[&id];
    let bystander = ObjectId(2);
    for (direction, distance, reuse) in [
        (Vec3::X, f32::INFINITY, true),
        (Vec3::Z, f32::INFINITY, false),
        (Vec3::X, 20., false),
    ] {
        let mut crowd = Crowd::survey(&world);
        crowd.plans.push(Some(PreparedPlan {
            want: Vec3::X,
            left: f32::INFINITY,
            plan: Plan {
                asked: vec![(bystander, Vec2::X)],
                ..Plan::default()
            },
        }));
        world.find_way(&mut crowd, driver, direction, distance);
        assert_eq!(crowd.requests.contains_key(&bystander), reuse);
        crowd.requests.clear();
        world.find_way(&mut crowd, driver, Vec3::X, f32::INFINITY);
        assert!(crowd.requests.is_empty());
    }
}

#[test]
fn a_queued_vehicle_only_asks_pedestrians_within_reach() {
    let world = GameLogic::new();
    let grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("QueuingVehicle");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let mut driver = Object::new(template, ObjectId(1), Team::USA);
    driver.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    driver.set_position(Vec3::new(200., 0., 200.));
    driver.set_physical_velocity(Vec3::X * 30.);
    let me = Body::from_object(&world, &driver).unwrap();
    let crowd = Crowd {
        fan: steering_fan(),
        ..Crowd::default()
    };
    let mut search = HeadingSearch::new(&crowd, &me, Vec2::X, 30., 45.);
    let walker = |id, distance| YieldCandidate {
        id: ObjectId(id),
        distance,
        is_walker: true,
    };
    search.candidates = vec![walker(2, 6.), walker(3, 20.)];
    let requests = |queue| {
        let goal = SteeringGoal {
            want: Vec2::X,
            left: 100.,
            doorway_guided: false,
            queue,
            stalled: false,
            close_pass: false,
        };
        let mut plan = Plan::default();
        search.finish_plan(&crowd, &grid, &driver, &goal, &mut plan);
        plan.asked
    };
    assert_eq!(requests(Some(0.)), [(ObjectId(2), Vec2::X)]);
    assert_eq!(
        requests(None),
        [(ObjectId(2), Vec2::X), (ObjectId(3), Vec2::X)]
    );
}
