use super::*;

/// Exercise the final steering decision with a completely occupied prediction
/// fan. Only a later sweep can admit the requested step through the real hulls.
#[test]
fn a_slow_crossing_opens_in_stages_without_overriding_reservations() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("CrossingTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(1);
    let mut actor = Object::new(template, id, Team::USA);
    actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let start = Vec3::new(120., 0., 120.);
    actor.set_position(start);
    actor.movement.target_position = Some(start + 100. * Vec3::X);
    actor.movement.max_speed = 30.;
    actor.set_physical_velocity(1.5 * Vec3::X);
    world.objects.insert(id, actor);
    let mut crowd = Crowd::survey(&world);
    let boxed = |world: &mut GameLogic, crowd: &Crowd, waited: u16| {
        world.objects.get_mut(&id).unwrap().motion.blocking.standstill.1 = waited;
        let o = &world.objects[&id];
        let sight = Sight {
            objects: &world.objects,
            room: &world.logistics.field_operations.fieldcraft.room,
            grid: &world.pathfinding_system.grid,
            frame: world.timing.frame,
            rams: None,
        };
        let me = &crowd.bodies[crowd.places[&id] as usize];
        let goal = sight.steering_goal(crowd, me, o, Vec2::X, 100.).unwrap();
        let mut search = HeadingSearch::new(crowd, me, goal.want, 30., 60.);
        search.free.fill(Vec4::ZERO);
        let mut plan = Plan::default();
        search.finish_plan(crowd, sight.grid, o, &goal, &mut plan);
        (goal.close_pass, plan.course.unwrap().speed_limit)
    };

    assert_eq!(boxed(&mut world, &crowd, TIGHT_TURN_TICKS - 1), (false, 0.));
    assert_eq!(boxed(&mut world, &crowd, TIGHT_TURN_TICKS), (true, 0.));
    assert_eq!(boxed(&mut world, &crowd, PROBE_TICKS), (true, 6.));
    crowd.queue.insert(id, 0.);
    assert_eq!(boxed(&mut world, &crowd, 120), (false, 0.));
    crowd.queue.clear();
    crowd.bays.insert(id, start.xz() + 40. * Vec2::X);
    assert_eq!(boxed(&mut world, &crowd, 120), (false, 0.));
    crowd.bays.clear();
    crowd.leads.insert(id, start.xz() + 40. * Vec2::X);
    assert_eq!(boxed(&mut world, &crowd, 120), (true, 0.));
    crowd.leads.clear();

    world
        .objects
        .get_mut(&id)
        .unwrap()
        .set_physical_velocity(12. * Vec3::X);
    let moving = Crowd::survey(&world);
    assert_eq!(boxed(&mut world, &moving, 120), (false, 0.));
    assert_eq!(
        world.objects[&id].movement.target_position,
        Some(start + 100. * Vec3::X)
    );
}

#[test]
fn a_stalled_driver_uses_a_clear_shoulder_before_probing_the_blocked_rank() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut template = ThingTemplate::new("CrossingCrawler");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.major_radius = 3.;
    template.geometry.geometry_info.minor_radius = 2.;
    let id = ObjectId(1);
    let start = Vec3::new(120., 0., 120.);
    let target = start + Vec3::X * 100.;
    let mut actor = Object::new(template, id, Team::Neutral);
    actor.set_position(start);
    actor.set_orientation(0.);
    actor.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    actor.movement.target_position = Some(target);
    actor.motion.navigation.requested_destination = Some(target);
    actor.motion.blocking.standstill.1 = PROBE_TICKS;
    world.objects.insert(id, actor);
    let crowd = Crowd::survey(&world);
    let me = crowd.body(id).unwrap();
    let mut grid = PathfindingGrid::new(400., 400., 10.);
    let goal = SteeringGoal {
        want: Vec2::X,
        left: 100.,
        doorway_guided: false,
        queue: None,
        stalled: false,
        close_pass: true,
    };
    let mut search = HeadingSearch::new(&crowd, me, goal.want, 30., 60.);
    // Only one lane has room for the hull. Its turn costs more than
    // continuing straight for 1.9 units, which the driver cannot do.
    search.free.fill(Vec4::splat(1.9));
    let lane = crowd.fan.iter().position(|&(_, _, turn)| turn == 1.25).unwrap();
    search.free[lane / 4][lane % 4] = 6.;
    let decide = |grid: &PathfindingGrid, actor: &Object| {
        let mut plan = Plan::default();
        search.finish_plan(&crowd, grid, actor, &goal, &mut plan);
        plan.course.unwrap()
    };
    let dir = search.directions[lane];
    let course = decide(&grid, &world.objects[&id]);
    assert!(course.heading.xz().dot(dir) > 0.999);
    assert_eq!(course.speed_limit, 6.);
    let actor = world.objects.get_mut(&id).unwrap();
    assert_eq!(actor.movement.target_position, Some(target));
    actor.motion.navigation.is_exact_path = true;
    assert_eq!(decide(&grid, actor).heading, Vec3::X);
    actor.motion.navigation.is_exact_path = false;
    grid.set_cell_obstacle(grid.world_to_grid(start + Vec3::Z), false, false);
    // The current cell now blocks the shoulder. As before, a hull
    // already inside the cell may try to escape along its rank.
    assert_eq!(decide(&grid, actor).heading, Vec3::X);
}
