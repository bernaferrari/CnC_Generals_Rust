use super::*;

#[test]
fn blocked_speed_cap_resets_after_the_move() {
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let mut tmpl = ThingTemplate::new("Truck");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(tmpl, ObjectId(9527), Team::USA);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        unit.motion.navigation.allow_invalid_position = true;
        // C++ reset is inside `if (m_curLocomotor)`; bind a real set member.
        bind_fixture_locomotor(&mut unit, "HumveeLocomotor");
        unit.motion.blocking.cur_max_blocked_speed = 4.0;
        unit.movement.max_speed = 40.0;
        unit.motion.surface.ground_height = 0.0;

        unit.set_position(Vec3::ZERO);
        unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
        unit.set_status_moving(true);
        logic.objects.insert(ObjectId(9527), unit);
        logic.update_movement_for_test(&[ObjectId(9527)], 1.0 / 30.0);
        let obj = logic.objects.get(&ObjectId(9527)).expect("truck");
        assert!(
            obj.motion.blocking.cur_max_blocked_speed > 1_000.0,
            "blocked speed cap must reset after the move, cap={}",
            obj.motion.blocking.cur_max_blocked_speed
        );
    });
}

#[test]
fn emp_unit_does_not_move_its_turret() {
    use crate::game_logic::object::TurretSubState;
    let mut logic = GameLogic::new();
    let id = ObjectId(9630);
    let mut unit = Object::new(ThingTemplate::new("Tank"), id, Team::USA);
    unit.turrets.turret_ai.turret_enabled = true;
    unit.turrets.turret_ai.turret_substate = TurretSubState::Recenter;
    unit.turrets.turret_ai.turret_angle_deg = 40.0;
    unit.turrets.turret_ai.turret_natural_angle_deg = 0.0;
    unit.turrets.turret_ai.turret_turn_rate_rad = 1.0;
    unit.status.disabled.emp = true;
    logic.objects.insert(id, unit);
    logic.tick_all_turret_state_machines(&[id], 0.0, 1);
    let obj = logic.objects.get(&id).expect("tank");
    assert!(
        (obj.turrets.turret_ai.turret_angle_deg - 40.0).abs() < 0.01,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    unit.motion.locomotor.is_braking = true;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::new(3.0, 0.0, 4.0));
    unit.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    unit.movement.target_position = None;
    logic.objects.insert(ObjectId(9533), unit);
    logic.update_movement_for_test(&[ObjectId(9533)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9533)).expect("tank");
    assert!(!obj.motion.locomotor.is_braking);
    assert!(obj.motion.locomotor.maintain_pos_valid);
    assert_eq!(obj.motion.locomotor.maintain_pos, Some(Vec3::new(3.0, 0.0, 4.0)));
    assert!(obj.movement.velocity.length() < 1e-3);
}

#[test]
fn blocked_speed_clamp_does_not_drop_the_frame_count() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9525), Team::USA);
    bind_fixture_locomotor(&mut unit, "HumveeLocomotor");
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.num_frames_blocked = 5;
    unit.motion.blocking.cur_max_blocked_speed = 1.0;
    unit.movement.max_speed = 40.0;
    unit.movement.acceleration = 1.0e6;
    unit.movement.velocity = Vec3::new(1.0, 0.0, 0.0);
    // C++ clears blocked when pivot yaw is TURN_NONE.
    // Exercise the speed cap while the locomotor still needs to rotate.
    unit.set_orientation(std::f32::consts::FRAC_PI_4);
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_locomotor_goal_position_on_path();
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9525), unit);
    logic.update_movement_for_test(&[ObjectId(9525)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9525)).expect("truck");
    assert!(
        obj.motion.blocking.num_frames_blocked > 1,
        "a move still inside the blocked-speed clamp must keep the count, frames={}",
        obj.motion.blocking.num_frames_blocked
    );
}

#[test]
fn blocked_rotator_still_accumulates_frames() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Truck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(9526), Team::USA);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    unit.motion.navigation.allow_invalid_position = true;
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.num_frames_blocked = 5;
    unit.motion.blocking.cur_max_blocked_speed = 1.0;
    unit.movement.max_speed = 40.0;
    unit.movement.velocity = Vec3::new(1.0, 0.0, 0.0);
    // Face away from the goal so needToRotate is true.
    unit.set_orientation(std::f32::consts::PI);
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9526), unit);
    logic.update_movement_for_test(&[ObjectId(9526)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9526)).expect("truck");
    assert_eq!(
        obj.motion.blocking.num_frames_blocked, 6,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    unit.motion.locomotor.maintain_pos_valid = true;
    unit.motion.locomotor.maintain_pos = Some(Vec3::new(0.0, 8.0, 0.0));
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.max_speed = 20.0;
    unit.movement.target_position = Some(Vec3::new(40.0, 0.0, 0.0));
    unit.set_status_moving(true);
    logic.objects.insert(ObjectId(9521), unit);
    logic.update_movement_for_test(&[ObjectId(9521)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9521)).expect("hover");
    assert!(
        !obj.motion.locomotor.maintain_pos_valid,
        "a move toward a goal must clear MAINTAIN_POS_IS_VALID"
    );
}

#[test]
fn group_speed_factor_caps_the_live_march() {
    use generals_sim::world_rules::MotionRules;
    for (rules, expected) in [(MotionRules::Classic, 20.), (MotionRules::Enhanced, 40.)] {
        let mut logic = GameLogic::new();
        logic.rules.motion_rules = rules;
        let mut tmpl = ThingTemplate::new("HalfForm");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(tmpl, ObjectId(9523), Team::USA);
        hand_locomotor(&mut unit, LocomotorAppearance::WheelsFour);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        unit.motion.locomotor.group_speed_factor = 0.5;
        unit.motion.locomotor.braking = 1000.;
        unit.movement.max_speed = 40.0;
        unit.movement.acceleration = 1.0e6;
        unit.motion.surface.ground_height = 0.0;
        unit.set_position(Vec3::ZERO);
        unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
        unit.set_status_moving(true);
        logic.objects.insert(ObjectId(9523), unit);
        for _ in 0..45 { logic.update_movement_for_test(&[ObjectId(9523)], 1.0 / 30.0); }
        let obj = logic.objects.get(&ObjectId(9523)).expect("truck");
        let spd = obj.movement.velocity.length();
        assert!((spd - expected).abs() < 0.5, "half cruise under {rules:?}, spd={spd}");
        assert_eq!(obj.movement.max_speed, 40., "the authored stat must stay intact");
    }
}

#[test]
fn immune_landing_does_not_bounce() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Shell");
    tmpl.add_kind_of(KindOf::Projectile);
    tmpl.set_health(50.0);
    let mut unit = Object::new(tmpl, ObjectId(9517), Team::USA);
    unit.motion.physics_motion.was_airborne_last_frame = true;
    unit.motion.collision.immune_to_falling_damage = true;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.set_velocity_per_tick(Vec3::new(0.0, -40.0, 0.0));
    unit.active_body_ledger.health.current = 50.0;
    logic.objects.insert(ObjectId(9517), unit);
    logic.update_movement_for_test(&[ObjectId(9517)], 1.0 / 30.0);
    let obj = logic.objects.get(&ObjectId(9517)).expect("shell");
    assert_eq!(obj.motion.collision.landing_bounce.events, 0);
    assert!(!obj.motion.physics_motion.pending_ground_collide);
    assert!((obj.active_body_ledger.health.current - 50.0).abs() < 0.01);
}

#[test]
fn resting_on_ground_kills_when_the_flag_is_set() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Mine");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(50.0);
    let mut unit = Object::new(tmpl, ObjectId(9516), Team::USA);
    hand_locomotor(&mut unit, LocomotorAppearance::Other);
    unit.motion.collision.kill_when_resting_on_ground = true;
    unit.motion.surface.ground_height = 0.0;
    unit.set_position(Vec3::ZERO);
    unit.movement.velocity = Vec3::ZERO;
    unit.active_body_ledger.health.current = 50.0;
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
    logic.definitions.templates.insert("Faller".into(), tmpl);
    let id = logic.create_object_for_player("Faller", 1, Vec3::ZERO).unwrap();
    let unit = logic.objects.get_mut(&id).unwrap();
    unit.motion.physics_motion.was_airborne_last_frame = true;
    unit.motion.shock.was_airborne = true;
    unit.motion.shock.stun_frames = 40;
    unit.motion.physics.physics_mass = 1.0;
    unit.motion.collision.fall_height_damage_factor = 1.0;
    unit.motion.surface.ground_height = 0.0;
    unit.set_velocity_per_tick(Vec3::new(0.0, -40.0, 0.0));
    unit.active_body_ledger.health.current = 200.0;
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    logic.tick_shock_stun_all();
    let land = |logic: &mut GameLogic| {
        logic.objects.get_mut(&id).unwrap().integrate_physics_force_phase(logic.timing.frame);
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
        obj.active_body_ledger.health.current < 200.0 && obj.active_body_ledger.health.current > 150.0,
        "one landing splat, not two, hp={}",
        obj.active_body_ledger.health.current
    );
    logic.tick_physics_collisions_all();
    logic.set_fixture_object_position(id, Vec3::ZERO);
    {
        let o = logic.objects.get_mut(&id).expect("faller");
        assert!(!o.motion.physics_motion.landing_splat_done);
        o.motion.physics_motion.was_airborne_last_frame = true;
        o.active_body_ledger.health.current = 200.0;
        o.set_velocity_per_tick(Vec3::new(0.0, -40.0, 0.0));
    }
    land(&mut logic);
    let obj = logic.objects.get(&id).expect("faller");
    assert!(
        obj.active_body_ledger.health.current < 200.0,
        "a later physics-only landing must still splat, hp={}",
        obj.active_body_ledger.health.current
    );
}

#[test]
fn downhill_only_refuses_an_uphill_path_waypoint() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("SkiPath");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(9503), Team::USA);
    unit.set_position(Vec3::ZERO);
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.motion.locomotor.downhill_only = true;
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Climber;
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    let goal = Vec3::new(10.0, 0.0, 0.0);
    let _ = unit.update_climber_flags(unit.get_position(), goal, 5.0);
    assert!(unit.motion.locomotor.is_climbing, " |dz| > cell must set FLAG_CLIMBING");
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Climber;
    unit.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
    unit.set_position(Vec3::new(0.0, 20.0, 0.0));
    unit.motion.surface.ground_height = 20.0;
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
        obj.motion.locomotor.is_climbing,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Climber;
    unit.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::NoZMotiveForce;
    // Height-map interpolation at a cell edge can report ground << 20 and
    // trip treatAsAirborne (~0.64wu). Motive still applies on the cliff.
    unit.set_position(start);
    // Already facing away so angleCoeff is 0 and reverse drive is live
    // this frame (Locomotor.cpp:1760-1774).
    unit.set_orientation(std::f32::consts::PI);
    unit.motion.surface.ground_height = 20.0;
    unit.movement.max_speed = 30.0;
    unit.movement.acceleration = 10_000.0;
    unit.movement.turn_rate = 0.0;
    unit.motion.locomotor.no_slow_down_as_approaching_dest = true;
    unit.set_status_moving(true);
    unit.movement.set_path_coords(vec![start, goal]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.movement.target_position = Some(goal);
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("climber");
    assert!(obj.motion.locomotor.is_climbing, "descent goal must latch FLAG_CLIMBING");
    assert!(
        obj.motion.locomotor.moving_backwards,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.motion.locomotor.min_speed = 4.0;
    unit.motion.locomotor.braking = 20.0;
    unit.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    let goal = unit.apply_cpp_approach_brake(2.0, 20.0, 20.0, 0);
    assert!(
        !unit.motion.locomotor.is_braking,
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
    hover.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    hover.motion.locomotor.min_speed = 4.0;
    hover.motion.locomotor.braking = 20.0;
    hover.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    let hover_goal = hover.apply_cpp_approach_brake(2.0, 20.0, 20.0, 0);
    assert!(
        !hover.motion.locomotor.is_braking,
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
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    tank.motion.locomotor.braking = 10.0;
    tank.movement.velocity = Vec3::new(30.0, 0.0, 0.0);
    let _ = tank.apply_cpp_approach_brake(5.0, 30.0, 30.0, 0);
    assert!(tank.motion.locomotor.is_braking);
    assert!(
        tank.motion.locomotor.braking_factor > 1.0,
        "treads must square braking_factor, got {}",
        tank.motion.locomotor.braking_factor
    );
    assert!(tank.motion.locomotor.braking_factor <= 5.0);
}

#[test]
fn wheels_donut_forces_brake_and_wings_never_brake() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9505), Team::USA)
    };
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.braking = 10.0;
    truck.motion.locomotor.donut_timer = 0;
    let _ = truck.apply_cpp_approach_brake(5.0, 10.0, 20.0, 80);
    assert!(
        truck.motion.locomotor.is_braking,
        "donut timer expired must force IS_BRAKING"
    );
    assert!(
        (truck.motion.locomotor.braking_factor - 1.0).abs() < 1e-5,
        "wheels overwrite braking_factor to 1.0"
    );

    let mut jet = {
        let mut tmpl = ThingTemplate::new("Raptor");
        tmpl.add_kind_of(KindOf::Aircraft);
        Object::new(tmpl, ObjectId(9506), Team::USA)
    };
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.is_braking = true;
    jet.motion.locomotor.min_speed = 10.0;
    jet.motion.locomotor.braking = 10.0;
    jet.movement.max_speed = 40.0;
    let goal = jet.apply_cpp_approach_brake(1.0, 40.0, 40.0, 0);
    assert!(!jet.motion.locomotor.is_braking, "wings never latch IS_BRAKING");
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
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let raised = tank.raise_on_path_dist_to_goal(80.0, 10.0);
    assert!(
        tank.motion.locomotor.is_braking,
        "dist 80 > 2*on_path 10 must latch IS_BRAKING (Locomotor.cpp:980-992)"
    );
    assert!((raised - 80.0).abs() < 1e-5);

    let mut proj = {
        let mut tmpl = ThingTemplate::new("Missile");
        tmpl.add_kind_of(KindOf::Projectile);
        Object::new(tmpl, ObjectId(9508), Team::USA)
    };
    proj.identity.object_type = crate::game_logic::ObjectType::Projectile;
    let proj_raised = proj.raise_on_path_dist_to_goal(80.0, 10.0);
    assert!(!proj.motion.locomotor.is_braking, "projectiles must not 2x-latch IS_BRAKING");
    assert!((proj_raised - 80.0).abs() < 1e-5);
}

#[test]
fn wheeled_min_turn_speed_floor_uses_max_speed() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9509), Team::USA)
    };
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.min_turn_speed = 0.0;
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
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    tank.movement.turn_rate = std::f32::consts::PI;
    tank.movement.max_speed = 40.0;
    tank.movement.acceleration = 10_000.0;
    tank.movement.velocity = Vec3::ZERO;
    tank.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
            logic.rules.match_rules.game_mode = crate::game_logic::GameMode::Shell;
        }
        let id = ObjectId(9602);
        let mut tmpl = ThingTemplate::new("TrackedVehicle");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(tmpl, id, Team::USA);
        hand_locomotor_with(&mut unit, LocomotorAppearance::Treads, &[]);
        unit.set_position(Vec3::ZERO);
        unit.set_orientation(0.0);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        unit.movement.max_speed = 30.0;
        unit.movement.turn_rate = std::f32::consts::PI;
        unit.movement.acceleration = 30.0;
        unit.motion.locomotor.braking = 1.0;
        unit.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.min_turn_speed = 15.0;
    truck.movement.max_speed = 40.0;
    truck.movement.turn_rate = std::f32::consts::PI;
    truck.movement.acceleration = 30.0;
    truck.motion.locomotor.braking = 1.0;
    truck.movement.velocity = Vec3::ZERO;
    truck.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
        obj.motion.locomotor.moving_backwards,
        "CanMoveBackwards + rear goal at rest must set MOVING_BACKWARDS"
    );
    assert!(
        !obj.motion.locomotor.doing_three_point_turn,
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
        bike.motion.locomotor.loco_appearance = LocomotorAppearance::Motorcycle;
        bike.motion.locomotor.turn_pivot_offset = offset;
        bike.display.selection_radius = 10.0;
        bike.motion.locomotor.min_turn_speed = 5.0;
        bike.movement.turn_rate = std::f32::consts::PI;
        bike.movement.max_speed = 40.0;
        bike.movement.acceleration = 10_000.0;
        bike.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
        bike.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
