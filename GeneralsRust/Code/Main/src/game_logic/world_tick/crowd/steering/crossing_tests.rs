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
