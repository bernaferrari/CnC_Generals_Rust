use super::*;

#[test]
fn extra_friction_overlap_force_and_rest_kill() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, MIN_NON_AERO_FRICTION_RESIDUAL,
    };
    use glam::Vec3;

    // OCL ExtraFriction sticks on non-loco debris (disabled / !can_move).
    let mut td = ThingTemplate::new("Chunk");
    td.add_kind_of(KindOf::Projectile);
    let mut debris = Object::new(td, ObjectId(7001), Team::USA);
    debris.status.disabled.unmanned = true;
    debris.set_extra_friction(-0.01);
    debris.set_locomotor_physics_options();
    assert!((debris.motion.physics_motion.extra_friction + 0.01).abs() < 1e-6);
    debris.motion.physics.forward_friction = 0.15;
    assert!((debris.get_forward_friction() - 0.14).abs() < 1e-5);

    // ExtraFriction floor still applies.
    debris.motion.physics.forward_friction = 0.0;
    debris.set_extra_friction(-1.0);
    assert!((debris.get_forward_friction() - MIN_NON_AERO_FRICTION_RESIDUAL).abs() < 1e-6);

    // Mobile collide: -min(overlap,5) * delta/dist via applyForce (accel).
    let mut tm = ThingTemplate::new("PanicInf");
    tm.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(tm, ObjectId(7002), Team::USA);
    inf.set_position(Vec3::new(0.0, 0.0, 0.0));
    inf.motion.physics.physics_mass = 1.0;
    inf.motion.physics.pending_velocity_change = Vec3::ZERO;
    inf.apply_overlap_collide_force(Vec3::new(2.0, 0.0, 0.0), 4.0, 0);
    // force = -4 * (2,0,0)/2 = (-4, 0, 0); accel = force/mass.
    assert!((inf.motion.physics.pending_velocity_change.x + 4.0).abs() < 1e-4);
    assert!(inf.motion.physics.pending_velocity_change.z.abs() < 1e-5);

    // Overlap cap 5.
    inf.motion.physics.pending_velocity_change = Vec3::ZERO;
    inf.apply_overlap_collide_force(Vec3::new(1.0, 0.0, 0.0), 9.0, 0);
    assert!((inf.motion.physics.pending_velocity_change.x + 5.0).abs() < 1e-4);

    // Airborne: 3D delta includes host Y.
    inf.set_position(Vec3::new(0.0, 10.0, 0.0));
    inf.motion.surface.ground_height = 0.0;
    inf.motion.physics.pending_velocity_change = Vec3::ZERO;
    inf.apply_overlap_collide_force(Vec3::new(0.0, 2.0, 0.0), 4.0, 0);
    // force = -4 * (0,-8,0)/8 = (0, 4, 0); accel = force/mass (mass 1).
    assert!((inf.motion.physics.pending_velocity_change.y - 4.0).abs() < 1e-4);
    assert!(inf.motion.physics.pending_velocity_change.z.abs() < 1e-5);

    // KillWhenResting uses Object::kill (UNRESISTABLE), not stun-destroy only.
    let mut tr = ThingTemplate::new("RestProp");
    tr.add_kind_of(KindOf::Vehicle);
    tr.set_health(50.0);
    let mut prop = Object::new(tr, ObjectId(7003), Team::USA);
    prop.motion.collision.kill_when_resting_on_ground = true;
    prop.active_body_ledger.health.current = 50.0;
    prop.active_body_ledger.health.maximum = 50.0;
    prop.set_position(Vec3::ZERO);
    prop.motion.surface.ground_height = 0.0;
    prop.movement.velocity = Vec3::ZERO;
    assert!(prop.maybe_kill_when_resting_on_ground(0, &mut health_events));
    assert!(prop.status.destroyed);
    assert!(prop.active_body_ledger.health.current <= 0.0);

    // Height > 0 is airborne (isAboveTerrain); 0.04 no longer counts as resting.
    let mut ta = ThingTemplate::new("RestProp2");
    ta.add_kind_of(KindOf::Vehicle);
    let mut air = Object::new(ta, ObjectId(7004), Team::USA);
    air.motion.collision.kill_when_resting_on_ground = true;
    air.set_position(Vec3::new(0.0, 0.04, 0.0));
    air.motion.surface.ground_height = 0.0;
    air.movement.velocity = Vec3::ZERO;
    assert!(!air.maybe_kill_when_resting_on_ground(0, &mut health_events));
    air.set_position(Vec3::ZERO);
    assert!(air.maybe_kill_when_resting_on_ground(0, &mut health_events));
}

#[test]
fn script_emoticon_flash_color_match_cpp() {
    let mut obj = make_test_object();
    obj.set_emoticon("EmoticonAlert", 60);
    assert_eq!(obj.display.appearance.emoticon.name, "EmoticonAlert");
    assert_eq!(obj.display.appearance.emoticon.frames_left, 60);
    obj.set_emoticon("EmoticonCheer", -30);
    assert_eq!(obj.display.appearance.emoticon.name, "EmoticonCheer");
    assert_eq!(obj.display.appearance.emoticon.frames_left, i32::MAX);
    obj.set_emoticon("Gone", 0);
    assert!(obj.display.appearance.emoticon.name.is_empty());
    assert_eq!(obj.display.appearance.emoticon.frames_left, 0);

    obj.set_script_flash(2, 0x00FF_FFFF);
    assert_eq!(obj.display.appearance.script_flash.count, 4, "2s * 30fps / 15 frames-per-flash");
    assert_eq!(obj.display.appearance.script_flash.color, 0x00FF_FFFF);
    obj.set_script_flash(0, 0x00FF_0000);
    assert_eq!(obj.display.appearance.script_flash.count, 4, "C++ named flash ignores seconds <= 0");

    obj.set_custom_indicator_color_raw(0xFFFF_0000);
    assert_eq!(obj.display.appearance.custom_indicator_color, Some(0xFFFF_0000));
    obj.set_custom_indicator_color_raw(0);
    assert_eq!(obj.display.appearance.custom_indicator_color, None);
}

#[test]
fn live_host_script_visual_status_apply() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use generals_sim::scripting::program::{
        Parameter, ParameterType, ScriptAction, ScriptActionType::*,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "PlyrAmerica", true);
    p.color_rgb = (0x12, 0x34, 0x56);
    logic.add_player(p);
    let mut tmpl = ThingTemplate::new("AmericaInfantryRanger");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), tmpl);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, Vec3::new(10.0, 0.0, 20.0))
        .expect("ranger");
    assert!(logic.set_host_object_name(id, "FlashRanger"));
    assert!(logic.add_receiving_named_script_object(id));
    let team = logic.host_object(id).unwrap().identity.team_instance_name.clone();
    let unit = || Parameter::with_string(ParameterType::Unit, "FlashRanger".into());
    let team = || Parameter::with_string(ParameterType::Team, team.clone());
    let int = |value| Parameter::with_int(ParameterType::Int, value);
    let emoticon = |name: &str| Parameter::with_string(ParameterType::Emoticon, name.into());
    let duration = |seconds| Parameter::with_real(ParameterType::Real, seconds);
    let execute = |world: &mut GameLogic, kind, params: Vec<Parameter>| {
        let mut action = ScriptAction::new(kind);
        for parameter in params {
            action.add_parameter(parameter).unwrap();
        }
        world.execute_owned_script_action_for_test(&action);
    };

    execute(
        &mut logic,
        NamedCustomColor,
        vec![unit(), int(0xFFFF_0000u32 as i32)],
    );
    execute(&mut logic, NamedFlash, vec![unit(), int(2)]);
    assert_eq!(logic.host_object(id).unwrap().display.appearance.script_flash.color, 0xFFFF_0000);
    execute(&mut logic, TeamFlashWhite, vec![team(), int(3)]);
    execute(
        &mut logic,
        NamedSetEmoticon,
        vec![unit(), emoticon("EmoticonAlert"), duration(-1.0)],
    );
    execute(&mut logic, NamedSetHeld, vec![unit(), int(1)]);
    execute(&mut logic, NamedSetRepulsor, vec![unit(), int(1)]);

    let obj = logic.host_object(id).expect("applied");
    assert_eq!(
        obj.display.appearance.script_flash.count, 6,
        "team white 3s * 30 / 15 overwrites named 2s"
    );
    assert_eq!(
        obj.display.appearance.script_flash.color, 0x00FF_FFFF,
        "FLASH_WHITE RGBColor(1,1,1).getAsInt"
    );
    assert_eq!(obj.display.appearance.emoticon.name, "EmoticonAlert");
    assert_eq!(
        obj.display.appearance.emoticon.frames_left,
        i32::MAX,
        "duration < 0 is FOREVER"
    );
    assert!(obj.status.disabled.held, "NAMED_SET_HELD DISABLED_HELD");
    assert!(obj.is_physics_held());
    assert!(!obj.can_move());
    assert_eq!(obj.display.appearance.custom_indicator_color, Some(0xFFFF_0000));
    assert!(obj.status.repulsor, "OBJECT_STATUS_REPULSOR");
    assert_eq!(obj.motion.blocking.repulsor_until_frame, 0, "script repulsor is permanent");

    execute(&mut logic, NamedSetHeld, vec![unit(), int(0)]);
    execute(&mut logic, NamedCustomColor, vec![unit(), int(0)]);
    execute(&mut logic, TeamSetRepulsor, vec![team(), int(0)]);
    execute(
        &mut logic,
        TeamSetEmoticon,
        vec![team(), emoticon("EmoticonCheer"), duration(1.5)],
    );
    execute(&mut logic, NamedFlash, vec![unit(), int(2)]);

    let obj = logic.host_object(id).expect("toggled");
    assert!(!obj.status.disabled.held);
    assert_eq!(obj.display.appearance.custom_indicator_color, None, "color 0 removes custom");
    assert!(!obj.status.repulsor);
    assert_eq!(obj.display.appearance.emoticon.name, "EmoticonCheer");
    assert_eq!(obj.display.appearance.emoticon.frames_left, 45);
    assert_eq!(obj.display.appearance.script_flash.count, 4);
    assert_eq!(
        obj.display.appearance.script_flash.color,
        crate::game_logic::host_radar::pack_player_color_argb((0x12, 0x34, 0x56)),
        "NAMED_FLASH uses getIndicatorColor"
    );
}

#[test]
fn dead_without_works_when_dead_skips_locomotor() {
    let mut jet = make_ground_unit("DeadSkipJet", 6101, KindOf::Aircraft);
    jet.active_body_ledger.health.current = 0.0;
    assert!(jet.host_skip_dead_locomotor());
    let mut definition = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
        crate::game_logic::locomotor_bootstrap::RAPTOR_JET_LOCOMOTOR,
    )
    .expect("fixture jet locomotor");
    std::sync::Arc::make_mut(&mut definition).locomotor_works_when_dead = true;
    jet.motion.locomotor.selected_locomotor_definition = Some(definition);
    assert!(!jet.host_skip_dead_locomotor());
    jet.motion.locomotor.selected_locomotor_definition = None;
    assert!(jet.host_skip_dead_locomotor());
}

#[test]
fn blocked_by_ignores_near_goal_and_reverse() {
    let mut tank = make_ground_unit("NearGoalTank", 6102, KindOf::Vehicle);
    tank.movement.target_position = Some(glam::Vec3::new(5.0, 0.0, 0.0));
    let mut inf = make_ground_unit("NearGoalInf", 6103, KindOf::Infantry);
    inf.set_position(glam::Vec3::new(2.0, 0.0, 0.0));
    assert!(
        !tank.ai_blocked_by(&inf, true),
        "within one pathfind cell of the goal is not blocked"
    );

    tank.movement.target_position = Some(glam::Vec3::new(40.0, 0.0, 0.0));
    tank.motion.locomotor.moving_backwards = true;
    assert!(
        !tank.ai_blocked_by(&inf, true),
        "reversing units skip blockedBy"
    );
}

#[test]
fn blocked_by_same_cell_uses_path_priority() {
    let mut dozer = make_ground_unit("PrioDozer", 6104, KindOf::Dozer);
    let mut inf = make_ground_unit("PrioInf", 6105, KindOf::Infantry);
    bind_blocking_fixture_locomotor(&mut dozer, "AmericaVehicleDozerLocomotor");
    bind_blocking_fixture_locomotor(&mut inf, "BasicHumanLocomotor");
    // Same cell (dsqr ~ 0).
    dozer.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    inf.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    assert!(
        dozer.ai_blocked_by(&inf, true),
        "dozer has higher path priority so is blocked (lowest priority wins)"
    );
    assert!(
        !inf.ai_blocked_by(&dozer, true),
        "infantry yields the stacked cell"
    );
}

#[test]
fn blocked_by_off_angle_higher_priority_yields() {
    let mut dozer = make_ground_unit("OffAngleDozer", 6106, KindOf::Dozer);
    let mut truck = make_ground_unit("OffAngleTruck", 6107, KindOf::Vehicle);
    bind_blocking_fixture_locomotor(&mut dozer, "AmericaVehicleDozerLocomotor");
    bind_blocking_fixture_locomotor(&mut truck, "SupplyTruckLocomotor");
    // C++ AIUpdate.cpp:1310 tests locomotor goals, not current velocity.
    dozer.motion.locomotor.locomotor_goal_type = LocoGoalType::PositionOnPath;
    truck.motion.locomotor.locomotor_goal_type = LocoGoalType::PositionOnPath;
    dozer.set_position(glam::Vec3::ZERO);
    dozer.set_orientation(0.0);
    dozer.movement.velocity = glam::Vec3::new(8.0, 0.0, 0.0);
    // Off-angle closer pair: headings still overlap (dot>0) and distance shrinks.
    truck.set_position(glam::Vec3::new(4.0, 0.0, 8.0));
    // Engine movement convention: yaw = (-dz).atan2(dx) (unit_direction_xz),
    // so heading (0.8,-0.6) is +atan2(0.6,0.8), not plain atan2(-0.6,0.8).
    truck.set_orientation(0.6f32.atan2(0.8));
    truck.movement.velocity = glam::Vec3::new(6.4, 0.0, -4.8);
    assert!(
        !dozer.ai_blocked_by(&truck, true),
        "higher-priority dozer yields leftover off-angle heading"
    );
    assert!(
        truck.ai_blocked_by(&dozer, true),
        "lower-priority truck stays blocked on leftover off-angle close"
    );
}

#[test]
fn blocked_speed_applies_formation_crowd_factor() {
    let mut a = make_ground_unit("FormA", 6108, KindOf::Vehicle);
    let mut b = make_ground_unit("FormB", 6109, KindOf::Vehicle);
    a.set_position(glam::Vec3::ZERO);
    a.set_orientation(0.0);
    b.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    b.set_orientation(0.0);
    b.movement.velocity = glam::Vec3::new(10.0, 0.0, 0.0);
    // C++ AIUpdate.cpp:2281 resets the previous collision cap for a new frame.
    a.clear_blocked_frame_state();
    let raw = a.calculate_max_blocked_speed(&b);
    a.motion.navigation.formation_id = 7;
    b.motion.navigation.formation_id = 7;
    let crowded = a.calculate_max_blocked_speed(&b);
    assert!(
        (raw - 10.0).abs() < 1e-4,
        "unformed blocked speed is away_speed, got {raw}"
    );
    assert!(
        (crowded - 5.5).abs() < 1e-4,
        "same formation scales blocked speed by 0.55, got {crowded}"
    );
}
