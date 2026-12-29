use super::*;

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
    jet.motion.surface.ground_height = 0.0;
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    jet.motion.locomotor.min_speed = 20.0;
    jet.motion.locomotor.circling_radius = 40.0;
    jet.movement.max_speed = 80.0;
    jet.movement.acceleration = 10_000.0;
    jet.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
    jet.motion.physics.motive_force_expires = 10;
    jet.status.airborne_target = true;
    jet.movement.set_path_coords(vec![Vec3::new(0.0, 50.0, 0.0)]);
    jet.movement.path_cursor = jet.movement.path.cursor_at_ordinal(0);
    jet.movement.target_position = Some(Vec3::new(0.0, 50.0, 0.0));
    let start = jet.get_position();
    logic.objects.insert(id, jet);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("jet");
    assert!(
        obj.motion.locomotor.maintain_pos_valid,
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
    bike.motion.locomotor.locomotor_set_names = vec![
        crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_GROUND_LOCOMOTOR.to_string(),
        crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_CLIFF_LOCOMOTOR.to_string(),
    ];
    bike.motion.locomotor.cur_locomotor_name =
        Some(crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_GROUND_LOCOMOTOR.to_string());
    bike.motion.locomotor.locomotor_surfaces = crate::game_logic::LOCO_SURFACE_GROUND;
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
        obj.motion.locomotor.cur_locomotor_name.as_deref(),
        Some(crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_CLIFF_LOCOMOTOR),
        "cliff cell must pick CombatBikeCliffLocomotor"
    );
    assert_eq!(
        obj.motion.locomotor.locomotor_surfaces & crate::game_logic::LOCO_SURFACE_CLIFF,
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
    burton.motion.locomotor.cur_locomotor_name =
        Some(crate::game_logic::locomotor_bootstrap::COLONEL_BURTON_GROUND_LOCOMOTOR.to_string());
    burton.motion.locomotor.locomotor_surfaces = crate::game_logic::LOCO_SURFACE_GROUND;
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
        obj.motion.locomotor.cur_locomotor_name.as_deref(),
        Some(crate::game_logic::locomotor_bootstrap::HUMAN_CLIFF_LOCOMOTOR),
        "cliff cell must pick HumanCliffLocomotor"
    );
    assert_eq!(obj.motion.locomotor.loco_appearance, LocomotorAppearance::Climber);
    assert_eq!(
        obj.motion.locomotor.locomotor_surfaces & crate::game_logic::LOCO_SURFACE_CLIFF,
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
        logic.battle.terrain = Some(terrain);
    }
    let id = ObjectId(9703);
    let mut tmpl = ThingTemplate::new("CombatChinook");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut heli = Object::new(tmpl, id, Team::USA);
    hand_locomotor(&mut heli, LocomotorAppearance::Hover);
    heli.set_position(Vec3::new(20.0, 5.0, 20.0));
    heli.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    heli.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    heli.motion.surface.over_water = false;
    logic.objects.insert(id, heli);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("heli");
    #[cfg(feature = "game_client")]
    {
        assert!(obj.motion.surface.over_water, "hover over water plane must set OVER_WATER");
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
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.cur_max_blocked_speed = 4.0;
    unit.motion.blocking.bump_speed_limit = 4.0;
    unit.motion.locomotor.no_slow_down_as_approaching_dest = true;
    logic.objects.insert(id, unit);
    logic.update_movement_for_test(&[id], 1.0 / 30.0);
    let obj = logic.objects.get(&id).expect("unit");
    assert!(
        obj.movement.velocity.length() < 5.0,
        "blocked march must use bumpSpeedLimit, vel={}",
        obj.movement.velocity.length()
    );
    assert!(
        obj.motion.blocking.bump_speed_limit < 4.0,
        "blocked must decay bumpSpeedLimit * 0.95, bump={}",
        obj.motion.blocking.bump_speed_limit
    );
    assert_eq!(obj.motion.blocking.num_frames_blocked, 1);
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
    assert!(self_u.motion.blocking.is_blocked);
    assert!(
        self_u.motion.blocking.is_blocked_and_stuck,
        "other stopped + facing dest must stick immediately"
    );
}

#[test]
fn march_apply_motive_force_zero_flags_driven() {
    let mut logic = GameLogic::new();
    let mut unit = ranger_at(9801, Vec3::ZERO);
    unit.set_orientation(0.0);
    unit.movement.target_position = Some(Vec3::new(80.0, 0.0, 0.0));
    unit.motion.physics.motive_force_expires = 0;
    logic.objects.insert(ObjectId(9801), unit);
    logic.update_movement_for_test(&[ObjectId(9801)], 1.0 / 30.0);
    {
        let obj = logic.objects.get(&ObjectId(9801)).expect("unit");
        assert_eq!(
            obj.motion.physics.motive_force_expires,
            logic.timing.frame + crate::game_logic::MOTIVE_FRAMES_RESIDUAL,
            "C++ applyMotiveForce(0) must arm motive so collide is lateral-only"
        );
    }
    let frame = logic.timing.frame;
    let obj = logic.objects.get_mut(&ObjectId(9801)).expect("unit");
    obj.apply_physics_force(Vec3::new(10.0, 0.0, 0.0), frame);
    assert!(
        obj.motion.physics.pending_velocity_change.x.abs() < 1e-4,
        "motive march must reject forward collide force, accel.x={}",
        obj.motion.physics.pending_velocity_change.x
    );
}

#[test]
fn start_move_resets_donut_so_short_order_does_not_instant_brake() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9810), Team::USA)
    };
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.braking = 10.0;
    truck.movement.max_speed = 20.0;
    truck.motion.locomotor.donut_timer = 0;
    truck.start_move();
    assert_eq!(truck.motion.locomotor.donut_timer, u32::MAX);
    let _ = truck.apply_cpp_approach_brake(35.0, 10.0, 20.0, 0);
    assert!(
        !truck.motion.locomotor.is_braking,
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
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    unit.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::FixedAbsoluteHeight;
    unit.motion.locomotor.loco_preferred_height = 45.0;
    unit.motion.locomotor.donut_timer = 0;
    unit.motion.locomotor.is_braking = true;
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
    assert_eq!(after_appearance.motion.locomotor.donut_timer, frame.wrapping_add(75));
    assert!(!after_appearance.motion.locomotor.is_braking);
    assert_eq!(after_appearance.get_position().y, 100.0);

    // The production caller performs the one Z callback after appearance.
    assert!(
        logic
            .apply_owned_locomotor_z_with_effects(id, Some(100.0), frame, &mut Default::default(),)
            .unwrap()
    );
    let after_altitude = logic.objects.get(&id).expect("receiving unit");
    assert_eq!(after_altitude.motion.locomotor.donut_timer, frame.wrapping_add(75));
    assert_eq!(after_altitude.get_position().y, 45.0);
}

#[test]
fn maintain_resets_donut_and_clears_braking() {
    let mut truck = {
        let mut tmpl = ThingTemplate::new("Humvee");
        tmpl.add_kind_of(KindOf::Vehicle);
        Object::new(tmpl, ObjectId(9811), Team::USA)
    };
    truck.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    truck.motion.locomotor.is_braking = true;
    truck.motion.locomotor.donut_timer = 0;
    let _ = truck.loco_maintain_current_position(0.0, 1.0 / 30.0, 0);
    assert!(!truck.motion.locomotor.is_braking, "maintain must clear IS_BRAKING");
    // Locomotor.cpp:2420: m_donutTimer = frame + DONUT_TIME_DELAY_SECONDS(2.5) * 30.
    assert_eq!(
        truck.motion.locomotor.donut_timer,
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
    hover.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    hover.motion.locomotor.min_speed = 0.0;
    hover.motion.locomotor.braking = 5.0;
    hover.movement.acceleration = 5.0;
    hover.set_orientation(0.0);
    let dir = hover.unit_direction_vector_2d();
    hover.movement.velocity = Vec3::new(dir.x * 20.0, 0.0, dir.y * 20.0);
    hover.motion.physics.motive_force_expires = 3;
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
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    tank.motion.locomotor.braking = 10.0;
    tank.movement.max_speed = 30.0;
    tank.movement.velocity = Vec3::new(30.0, 0.0, 0.0);
    tank.motion.locomotor.is_braking = true;
    let _ = tank.apply_cpp_approach_brake(200.0, 30.0, 30.0, 0);
    assert!(
        !tank.motion.locomotor.is_braking,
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
        unit.motion.navigation.final_position = FinalPosition::new(
            Vec3::new(20.0, 0.0, 0.0),
            true,
        );
        unit.set_locomotor_goal_none();
        logic.objects.insert(id, unit);
        logic.update_movement_for_test(&[id], 1.0 / 30.0);
        let obj = logic.objects.get(&id).expect("unit");
        let step = 2.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL / 30.0;
        assert!(
            obj.motion.navigation.final_position.is_pending(),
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
        unit.motion.navigation.final_position = FinalPosition::new(
            Vec3::new(20.1, 0.0, 0.0),
            true,
        );
        unit.set_locomotor_goal_none();
        logic.objects.insert(ObjectId(7004), unit);
        logic.update_movement_for_test(&[ObjectId(7004)], 1.0 / 30.0);
        let obj = logic.objects.get(&ObjectId(7004)).expect("close");
        assert!(
            !obj.motion.navigation.final_position.is_pending(),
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
        unit.motion.navigation.final_position = FinalPosition::new(target, true);
        unit.set_locomotor_goal_none();
        world.objects.insert(id, unit);
    }

    peer.update_movement_for_test(&[id], 1.0 / 30.0);
    owner.update_movement_for_test(&[id], 1.0 / 30.0);

    let settled = &owner.objects[&id];
    let expected = Vec3::new(destination.x, 0.0, destination.z);
    assert_eq!(settled.get_position(), expected);
    assert_eq!(settled.motion.navigation.final_position.target(), expected);
    assert!(!settled.motion.navigation.final_position.is_pending());

    let advancing = &peer.objects[&id];
    assert!(advancing.get_position().z > current.z);
    assert_eq!(advancing.motion.navigation.final_position.target(), peer_destination);
    assert!(advancing.motion.navigation.final_position.is_pending());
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
    unit.motion.blocking.is_blocked = true;
    unit.motion.blocking.cur_max_blocked_speed = 4.0;
    unit.motion.blocking.bump_speed_limit = 4.0;
    unit.motion.locomotor.no_slow_down_as_approaching_dest = true;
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
    hover.motion.surface.ground_height = 0.0;
    hover.set_orientation(0.0);
    hand_locomotor(&mut hover, LocomotorAppearance::Hover);
    hover.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    hover.movement.max_speed = 40.0;
    hover.movement.velocity = Vec3::new(40.0, 0.0, 0.0);
    // Simulate waypoint-leg arrival frame: update_movement already stepped
    // horizontal v * dt, then ClearTargetAndBraking cleared target_position.
    hover.motion.locomotor.horizontal_stepped_frame = Some(logic.get_frame());
    logic.objects.insert(id, hover);

    let frame = logic.get_frame();
    let _ = logic
        .objects
        .get_mut(&id)
        .unwrap()
        .step_motion_contact_with_effects(
            crate::game_logic::object::MotionContact::Start(0.0),
            false,
            crate::game_logic::object::ContactFrame {
                frame: frame,
                ..Default::default()
            },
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
            crate::game_logic::object::ContactFrame {
                frame: frame + 1,
                ..Default::default()
            },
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
