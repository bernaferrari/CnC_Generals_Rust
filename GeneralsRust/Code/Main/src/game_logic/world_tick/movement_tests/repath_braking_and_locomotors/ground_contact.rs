use super::*;

#[test]
fn dead_marching_infantry_flung_moves_horizontally_and_never_jumps_30x() {
    let mut logic = GameLogic::new();
    let id = ObjectId(9712);
    let mut tmpl = ThingTemplate::new("GLAInfantryRebel");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut soldier = Object::new(tmpl, id, Team::GLA);
    soldier.set_position(Vec3::new(100.0, 2.0, 100.0));
    soldier.motion.surface.ground_height = 0.0;
    soldier.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    // Simulates a marching soldier killed by battleship fire while carrying
    // per-second horizontal marching velocity and a remaining target/path.
    soldier.movement.velocity = Vec3::new(15.0, 54.0, -9.0);
    soldier.movement.target_position = Some(Vec3::new(200.0, 0.0, 100.0));
    soldier.motion.locomotor.horizontal_stepped_frame = Some(logic.get_frame());
    soldier.motion.physics_motion.allow_to_fall = true;
    soldier.active_body_ledger.health.current = 0.0;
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
            crate::game_logic::object::ContactFrame {
                frame: next_frame,
                ..Default::default()
            },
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
        bike.movement.velocity = Vec3::new(120., -30., 0.);
        bike.movement.target_position = Some(Vec3::new(200., 0., 150.));
        bike.motion.surface.ground_height = 0.;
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
    unit.status.weapon.aiming = true;
    unit.armament.firing.last_fire_frame = 15;
    unit.armament.firing.fire_intent_count = 1;
    unit.observe_gait(true);
    assert!(!unit.visually_moving());
    unit.status.attacking = false;
    unit.status.weapon.aiming = false;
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
    unit.status.weapon.aiming = true;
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
    unit.armament.firing.weapon_fire_status = crate::game_logic::WeaponFireStatus::ReadyToFire;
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
    classic.armament.firing.weapon_fire_status = crate::game_logic::WeaponFireStatus::ReadyToFire;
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
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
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
    victim.active_body_ledger.health.current = 100.;
    world.objects.insert(target, victim);
    unit.armament.weapon = Some(crate::game_logic::Weapon {
        damage: 10.,
        range: 80.,
        ..Default::default()
    });
    unit.targeting.target = Some(target);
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
    bike.motion.collision.immune_to_falling_damage = true;
    bike.set_position(Vec3::Y * 120.);
    bike.motion.surface.ground_height = 0.;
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
    assert_eq!(a.motion.pathfind_layer, generals_sim::pathfinding::PathfindLayerEnum::Ground as u8);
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
    chassis.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    // Heavy enough that the mass coupling keeps the closing transfer within
    // a percent of the full pre-coupling displacement this test pins.
    chassis.motion.physics.physics_mass = 1000.;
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
    car.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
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
    car.motion.blocking.ignored_obstacle_id = Some(id);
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
    builder.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    builder.movement.velocity = Vec3::X * 30.;
    assert!(grid.ground_step_clear(&builder, at(45.), at(80.)), "whoever stands inside may always leave");
    builder.set_position(at(25.));
    assert!(!grid.ground_step_clear(&builder, at(25.), at(80.)));
    builder.set_dozer_task_build_target(Some(site));
    builder.motion.blocking.ignored_obstacle_id = Some(site);
    assert!(grid.ground_step_clear(&builder, at(25.), at(80.)));
    builder.set_position(at(45.));
    let (stop, velocity) = grid.ground_contact(&builder, at(45.), at(120.)).unwrap();
    assert!((stop.x - 86.99).abs() < 0.02, "{stop:?}");
    assert_eq!(velocity, Vec3::ZERO);
    builder.motion.blocking.ignored_obstacle_id = None;
    builder.set_dozer_task_build_target(None);
    builder.set_position(at(80.));
    assert!(!grid.ground_step_clear(&builder, at(80.), at(45.)));

    // A factory admits its own unit only for the exit leg. The producer
    // ID survives that leg, so it cannot grant permanent access on its own.
    builder.set_position(at(25.));
    builder.work.producer_id = Some(site);
    builder.motion.blocking.ignored_obstacle_id = Some(next_wall);
    assert!(!grid.ground_step_clear(&builder, at(25.), at(80.)));
    builder.motion.blocking.ignored_obstacle_id = Some(site);
    assert!(grid.ground_step_clear(&builder, at(25.), at(80.)));
    assert!(!grid.ground_step_clear(&builder, at(45.), at(120.)));
    builder.motion.blocking.ignored_obstacle_id = None;
    assert!(!grid.ground_step_clear(&builder, at(80.), at(45.)));
}
