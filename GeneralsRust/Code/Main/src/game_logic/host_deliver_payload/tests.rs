use super::*;

#[test]
fn queue_superweapon_ocl_bomb_matches_impact_delay() {
    use crate::game_logic::ObjectId;
    use crate::game_logic::Team;
    let mut reg = HostDeliverPayloadRegistry::new();
    let id = reg.queue_superweapon_ocl_bomb(
        ObjectId(1),
        Team::USA,
        glam::Vec3::new(100.0, 0.0, 100.0),
        0,
        "DaisyCutterBomb",
        90,
    );
    let m = reg.get(id).expect("mission");
    assert_eq!(m.drop_frame, 90);
    assert_eq!(m.approach_delay_override, Some(85));
    assert_eq!(m.door_delay_override, Some(5));
    let id2 = reg.queue_superweapon_ocl_bomb(
        ObjectId(2),
        Team::USA,
        glam::Vec3::new(50.0, 0.0, 50.0),
        10,
        "A10ThunderboltMissile",
        60,
    );
    let m2 = reg.get(id2).unwrap();
    assert_eq!(m2.drop_frame, 70); // 10 + 60
}

#[test]
fn superweapon_ocl_bomb_spawns_single_payload() {
    assert!(HostDeliverPayloadKind::SuperweaponOclBomb.spawns_payload_objects());
    assert_eq!(
        HostDeliverPayloadKind::SuperweaponOclBomb.payload_count(),
        1
    );
    assert_eq!(
        HostDeliverPayloadKind::SuperweaponOclBomb.approach_delay_frames(),
        SUPERWEAPON_OCL_BOMB_APPROACH_DELAY_FRAMES
    );
    assert_eq!(
        SUPERWEAPON_OCL_BOMB_APPROACH_DELAY_FRAMES + SUPERWEAPON_OCL_BOMB_DOOR_DELAY_FRAMES,
        90,
        "default SuperweaponOclBomb total matches Daisy impact delay"
    );
}

use crate::game_logic::Team;

#[test]
fn supply_drop_ocl_constants_match_retail() {
    assert_eq!(SUPPLY_DROP_CARGO_TRANSPORT, "AmericaJetCargoPlane");
    assert_eq!(SUPPLY_DROP_PAYLOAD_TEMPLATE, "SupplyDropZoneCrate");
    assert_eq!(SUPPLY_DROP_PUT_IN_CONTAINER, "AmericaCrateParachute");
    assert_eq!(SUPPLY_DROP_PAYLOAD_COUNT, 6);
    assert_eq!(SUPPLY_DROP_DROP_DELAY_MS, 350);
    assert_eq!(SUPPLY_DROP_DROP_DELAY_FRAMES, 11);
    assert_eq!(drop_delay_frames_from_ms(350), 11);
    assert_eq!(CARGO_PLANE_DOOR_DELAY_MS, 500);
    assert_eq!(CARGO_PLANE_DOOR_DELAY_FRAMES, 15);
    assert_eq!(drop_delay_frames_from_ms(500), 15);
    assert!((SUPPLY_DROP_DELIVERY_DISTANCE - 410.0).abs() < 0.01);
    assert_eq!(SUPPLY_DROP_MAX_ATTEMPTS, 4);
    assert!((SUPPLY_DROP_PRE_OPEN_DISTANCE - 0.0).abs() < 0.01);
    assert!((SUPPLY_DROP_DROP_OFFSET_Y - (-5.0)).abs() < 0.01);
    assert_eq!(CARGO_PLANE_APPROACH_DELAY_FRAMES, 90);
    assert!((CARGO_PLANE_PREFERRED_HEIGHT - 100.0).abs() < 0.01);
    assert!((CRATE_PARACHUTE_OPEN_DIST - 12.5).abs() < 0.01);
    assert!((CRATE_PARACHUTE_SPEED_LIMIT_Z - 15.0).abs() < 0.01);
    assert!(SUPPLY_DROP_PARACHUTE_DIRECTLY);
    assert!((cargo_crate_drop_height(SUPPLY_DROP_DROP_OFFSET_Y) - 95.0).abs() < 0.01);
    let supply_kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    assert_eq!(supply_kind.transport_template(), SUPPLY_DROP_CARGO_TRANSPORT);
    assert_eq!(supply_kind.put_in_container(), SUPPLY_DROP_PUT_IN_CONTAINER);
    assert_eq!(supply_kind.max_attempts(), SUPPLY_DROP_MAX_ATTEMPTS);
    assert!((supply_kind.delivery_distance() - SUPPLY_DROP_DELIVERY_DISTANCE).abs() < 0.01);
    assert!((supply_kind.pre_open_distance() - SUPPLY_DROP_PRE_OPEN_DISTANCE).abs() < 0.01);
    assert!(
        (residual_allowed_delivery_distance(HostDeliverPayloadKind::SupplyDropZoneCrate)
            - 410.0)
            .abs()
            < 0.01
    );
    assert!(
        (residual_allowed_delivery_distance(HostDeliverPayloadKind::AmericaParadrop) - 300.0)
            .abs()
            < 0.01
    );
}

#[test]
fn crate_parachute_open_dist_and_sink_residual() {
    // Freefall until fallen ≥ 12.5.
    assert!(!should_open_crate_parachute(95.0, 90.0)); // fallen 5
    assert!(should_open_crate_parachute(95.0, 82.5)); // fallen 12.5
    // Low-altitude fudge: start 10 < 2×12.5 → fudge to 25.
    let fudged = fudge_crate_parachute_start_height(10.0, 0.0);
    assert!((fudged - 25.0).abs() < 0.01);
    // Freefall faster than open.
    let (ff, _) = tick_crate_parachute_height(95.0, 0.0, false);
    let (open, _) = tick_crate_parachute_height(95.0, 0.0, true);
    assert!(ff < open, "freefall must sink faster than open chute");
    assert!((95.0 - ff - CRATE_PARACHUTE_FREEFALL_PER_FRAME).abs() < 0.01);
    assert!((95.0 - open - CRATE_PARACHUTE_SINK_PER_FRAME).abs() < 0.01);
    assert!(crate_is_above_terrain(10.0, 0.0));
    assert!(!crate_is_above_terrain(0.0, 0.0));
    assert!(!crate_is_above_terrain(0.4, 0.0));
}

#[test]
fn drop_delay_stagger_item_frames() {
    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    // activate 0 → first = 90 + 15 = 105, then +11 each
    assert_eq!(kind.item_drop_frame(0, 0), 105);
    assert_eq!(kind.item_drop_frame(0, 1), 116);
    assert_eq!(kind.item_drop_frame(0, 5), 105 + 5 * 11);
    assert_eq!(kind.mission_complete_frame(0), 105 + 5 * 11);
}

#[test]
fn queue_and_stagger_supply_drop_cargo() {
    let mut reg = HostDeliverPayloadRegistry::new();
    let id = reg.queue(
        HostDeliverPayloadKind::SupplyDropZoneCrate,
        ObjectId(1),
        Team::USA,
        Vec3::new(100.0, 0.0, 50.0),
        0,
        SUPPLY_DROP_PAYLOAD_TEMPLATE,
    );
    assert_eq!(reg.pending_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate).len(), 1);
    assert!(reg.completed_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate).is_empty());
    assert_eq!(reg.flights_queued(), 1);

    let mission = reg.get(id).expect("mission");
    assert_eq!(mission.drop_frame, 105);
    assert_eq!(mission.payload_count, 6);
    assert_eq!(mission.max_attempts, 4);
    assert_eq!(mission.transport_template, SUPPLY_DROP_CARGO_TRANSPORT);
    assert_eq!(mission.put_in_container, SUPPLY_DROP_PUT_IN_CONTAINER);

    assert!(reg.plan_due_item_spawns(104).is_empty());
    let first = reg.plan_due_item_spawns(105);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].item_index, 0);
    assert!(!first[0].is_final_item);
    // Cargo PreferredHeight 100 + DropOffset Y -5 → spawn Y 95 residual
    assert!(
        (first[0].spawn_position.y - cargo_crate_drop_height(SUPPLY_DROP_DROP_OFFSET_Y)).abs()
            < 0.01
    );

    reg.record_item_spawned(id, Some(ObjectId(10)));
    assert_eq!(
        reg.get(id).unwrap().phase,
        HostDeliverPayloadPhase::Dropping
    );
    assert_eq!(reg.get(id).unwrap().items_dropped, 1);

    // Not yet due for item 1
    assert!(reg.plan_due_item_spawns(115).is_empty());
    let second = reg.plan_due_item_spawns(116);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].item_index, 1);
    reg.record_item_spawned(id, Some(ObjectId(11)));

    // Finish remaining 4
    for i in 2..6 {
        let frame = HostDeliverPayloadKind::SupplyDropZoneCrate.item_drop_frame(0, i);
        let plans = reg.plan_due_item_spawns(frame);
        assert_eq!(plans.len(), 1, "item {i} at frame {frame}");
        assert_eq!(plans[0].is_final_item, i == 5);
        reg.record_item_spawned(id, Some(ObjectId(10 + i)));
    }
    assert_eq!(
        reg.get(id).unwrap().phase,
        HostDeliverPayloadPhase::Completed
    );
    assert_eq!(reg.get(id).unwrap().spawned_payload_ids.len(), 6);
    assert!(reg.stagger_items_total > 1);

    reg.record_cash_credited(id, 1500);
    assert_eq!(reg.get(id).unwrap().cash_credited, 1500);
    assert_eq!(reg.payload_spawned_total(), 6);
    assert_eq!(reg.cash_credited_total(), 1500);
}

#[test]
fn paradrop_cargo_completes_without_host_spawn() {
    let mut reg = HostDeliverPayloadRegistry::new();
    let id = reg.queue(
        HostDeliverPayloadKind::AmericaParadrop,
        ObjectId(2),
        Team::USA,
        Vec3::ZERO,
        10,
        "",
    );
    // complete_frame = 10 + 90 = 100
    let plans = reg.plan_due_drops(100);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].spawn_positions.is_empty());
    reg.record_drop_complete(id, Vec::new(), 0);
    assert_eq!(reg.completed_of_kind(HostDeliverPayloadKind::AmericaParadrop).len(), 1);
    assert!(reg.get(id).unwrap().spawned_payload_ids.is_empty());
    assert_eq!(
        reg.get(id).unwrap().pre_open_distance,
        PARADROP_PRE_OPEN_DISTANCE
    );
}

#[test]
fn drop_positions_line_formation_with_offset() {
    let positions = HostDeliverPayloadRegistry::drop_positions(
        Vec3::ZERO,
        6,
        20.0,
        Vec3::new(0.0, -5.0, 0.0),
    );
    assert_eq!(positions.len(), 6);
    assert!((positions[0].x - (-50.0)).abs() < 0.01);
    assert!((positions[5].x - 50.0).abs() < 0.01);
    assert!((positions[0].y - (-5.0)).abs() < 0.01);
}

#[test]
fn create_at_edge_closest_edge_and_preferred_height() {
    let target = Vec3::new(10.0, 0.0, 250.0);
    let edge = create_at_edge_spawn_residual(target);
    assert!((edge.x - RESIDUAL_MAP_EXTENT_MIN_X).abs() < 0.01);
    assert!((edge.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);
    assert!((edge.z - 250.0).abs() < 0.01);
    let target_r = Vec3::new(490.0, 0.0, 250.0);
    let edge_r = create_at_edge_spawn_residual(target_r);
    assert!((edge_r.x - RESIDUAL_MAP_EXTENT_MAX_X).abs() < 0.01);
    assert!((edge_r.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);
    assert!(SUPPLY_DROP_START_AT_PREFERRED_HEIGHT);
    assert!(SUPPLY_DROP_START_AT_MAX_SPEED);
    assert!((B52_LOCOMOTOR_SPEED - 125.0).abs() < 0.01);
    assert!((B52_SPEED_PER_FRAME - 125.0 / 30.0).abs() < 0.001);
    assert_eq!(CARGO_PLANE_MODEL_NAME, "AVCargoPln");
    assert_eq!(CARGO_PLANE_DOOR_MODEL_NAME, "AVCargoPln_A2");
    assert_eq!(CARGO_PLANE_EXIT_BONE, "WeaponA01");
}

#[test]
fn is_close_enough_delivery_band_inbound_preopen() {
    assert!(is_close_enough_to_target_residual(400.0, 450.0, 410.0, 0.0));
    assert!(!is_close_enough_to_target_residual(
        420.0, 450.0, 410.0, 0.0
    ));
    assert!(is_close_enough_to_target_residual(
        600.0, 700.0, 410.0, 300.0
    ));
    assert!(!is_close_enough_to_target_residual(
        600.0, 500.0, 410.0, 300.0
    ));
}

#[test]
fn close_enough_squared_residual_inbound_preopen_expansion() {
    // DeliverPayloadAIUpdate.cpp:348-370 — inbound expands the allowed band
    // to DeliveryDistance + PreOpenDistance; outbound never does.
    assert!(is_close_enough_to_target_squared_residual(
        120.0 * 120.0,
        200.0 * 200.0,
        100.0,
        50.0
    ));
    assert!(!is_close_enough_to_target_squared_residual(
        120.0 * 120.0,
        100.0 * 100.0,
        100.0,
        50.0
    ));
    // C++ strict boundary: allowed == current is outside the band.
    assert!(!is_close_enough_to_target_squared_residual(
        150.0 * 150.0,
        200.0 * 200.0,
        100.0,
        50.0
    ));
    // A10 / ClusterMines / ArtilleryBarrage retail OCLs omit
    // PreOpenDistance (0): expansion is the identity.
    assert!(is_close_enough_to_target_squared_residual(
        99.0 * 99.0,
        200.0 * 200.0,
        100.0,
        0.0
    ));
    assert!(!is_close_enough_to_target_squared_residual(
        101.0 * 101.0,
        200.0 * 200.0,
        100.0,
        0.0
    ));
}

#[test]
fn cargo_plane_flight_create_at_edge_approach_and_door() {
    let mut reg = HostDeliverPayloadRegistry::new();
    let target = Vec3::new(250.0, 0.0, 250.0);
    let id = reg.queue(
        HostDeliverPayloadKind::SupplyDropZoneCrate,
        ObjectId(1),
        Team::USA,
        target,
        0,
        SUPPLY_DROP_PAYLOAD_TEMPLATE,
    );
    assert!(reg.create_at_edge_spawns > 0);
    let flight = reg.cargo_flight(id).expect("flight residual");
    assert_eq!(flight.phase, HostCargoPlaneFlightPhase::EdgeSpawn);
    assert!((flight.current_pos.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);
    assert_eq!(flight.transport_template, "AmericaJetCargoPlane");
    assert_eq!(flight.model_name, "AVCargoPln");
    assert_eq!(flight.door_model_name, "AVCargoPln_A2");
    assert_eq!(flight.exit_bone, "WeaponA01");
    assert!(flight.start_at_preferred_height);
    assert!(flight.start_at_max_speed);
    assert!((flight.delivery_distance - 410.0).abs() < 0.01);
    for _ in 0..120 {
        reg.tick_cargo_flights();
        let f = reg.cargo_flight(id).unwrap();
        if matches!(
            f.phase,
            HostCargoPlaneFlightPhase::InDeliveryBand
                | HostCargoPlaneFlightPhase::DoorOpening
                | HostCargoPlaneFlightPhase::Delivering
        ) {
            break;
        }
    }
    let flight = reg.cargo_flight(id).unwrap();
    assert!(
        matches!(
            flight.phase,
            HostCargoPlaneFlightPhase::InDeliveryBand
                | HostCargoPlaneFlightPhase::DoorOpening
                | HostCargoPlaneFlightPhase::Delivering
        ),
        "must enter DeliveryDistance band residual, phase={:?}",
        flight.phase
    );
    assert!(reg.delivery_band_entries > 0);
    assert!(flight.door_open || reg.door_open_events > 0);
    assert!(flight.door_condition == CARGO_PLANE_DOOR_OPENING_CONDITION || flight.door_open);
    for i in 0..6 {
        reg.record_item_spawned(id, Some(ObjectId(100 + i)));
    }
    reg.tick_cargo_flights();
    let flight = reg.cargo_flight(id).unwrap();
    assert!(
        matches!(
            flight.phase,
            HostCargoPlaneFlightPhase::Departing | HostCargoPlaneFlightPhase::Complete
        ),
        "complete stagger must depart, phase={:?}",
        flight.phase
    );
}

#[test]
fn crate_parachute_bone_attach_residual() {
    let bones = crate_parachute_host_bone_offsets();
    assert_eq!(CRATE_PARA_BONE_COG, "PARA_COG");
    assert_eq!(CRATE_PARA_BONE_ATTCH, "PARA_ATTCH");
    assert!(bones.para_cog.1 > bones.para_attch.1, "COG above ATTCH");
    assert!((bones.crate_man.1 - 12.0).abs() < 0.01);
    let (attach, sway, para_sway) = crate_parachute_offsets_from_bones(bones);
    assert!(attach.1 < 0.0, "crate hangs below parachute origin");
    assert!((para_sway.1 - bones.para_cog.1).abs() < 0.001);
    assert!(sway.1 > 0.0, "crate sway pivot above attach");
    let mut reg = HostDeliverPayloadRegistry::new();
    let closed = reg.build_crate_parachute_attach((100.0, 95.0, 50.0), 0.1, -0.1, false);
    assert!(!closed.chute_open);
    assert_eq!(closed.crate_logic_pos, closed.crate_presentation_pos);
    let open = reg.build_crate_parachute_attach((100.0, 80.0, 50.0), 0.2, -0.15, true);
    assert!(open.chute_open);
    let delta = (
        open.crate_presentation_pos.0 - open.crate_logic_pos.0,
        open.crate_presentation_pos.1 - open.crate_logic_pos.1,
        open.crate_presentation_pos.2 - open.crate_logic_pos.2,
    );
    let sway_mag = (delta.0 * delta.0 + delta.1 * delta.1 + delta.2 * delta.2).sqrt();
    assert!(
        sway_mag > 0.001,
        "open chute must apply non-zero sway residual"
    );
    assert!(reg.crate_bone_attach_builds > 0);
}

#[test]
fn calc_min_turn_radius_b52_residual() {
    let speed = b52_max_speed_per_frame();
    let turn = b52_max_turn_rate_rad_per_frame();
    let radius = calc_min_turn_radius_residual(speed, turn);
    assert!((radius - b52_min_turn_radius_residual()).abs() < 0.001);
    // maxSpeed 125/sec, turn 25°/sec → radius = 125 / (25 * π/180) = 5*180/π
    let expected = 5.0 * (180.0 / std::f32::consts::PI);
    assert!(
        (radius - expected).abs() < 0.5,
        "radius={radius} expected≈{expected}"
    );
    let reapproach = b52_min_reapproach_dist_residual();
    assert!((reapproach - radius * 2.2).abs() < 0.01);
    let recover = b52_recover_off_map_frames_residual();
    // time = radius/speed_pf ≈ (286.48) / (125/30) ≈ 68.75 → 69
    assert!(recover >= 68 && recover <= 70, "recover_frames={recover}");
    // Zero turn rate → huge sentinel.
    assert!((calc_min_turn_radius_residual(1.0, 0.0) - 999_999.0).abs() < 0.1);
    assert!((B52_LOCOMOTOR_TURN_RATE - 25.0).abs() < 0.01);
    assert!((CONSIDER_NEW_APPROACH_DIST_FUDGE - 2.2).abs() < 0.001);
}

#[test]
fn consider_new_approach_max_attempts_residual() {
    let mut flight = HostCargoPlaneFlight::new_supply_drop(1, Vec3::new(250.0, 0.0, 250.0));
    // Place in delivery band mid-map with outbound heading so leave-band can fire.
    flight.current_pos = Vec3::new(250.0, CARGO_PLANE_PREFERRED_HEIGHT, 250.0);
    flight.dir_x = 1.0;
    flight.dir_z = 0.0;
    flight.previous_distance = 0.0;
    flight.phase = HostCargoPlaneFlightPhase::Delivering;
    flight.door_open = true;
    // Force leave band: previous_distance low so not inbound; place far past target.
    flight.current_pos = Vec3::new(
        250.0 + SUPPLY_DROP_DELIVERY_DISTANCE + 50.0,
        CARGO_PLANE_PREFERRED_HEIGHT,
        250.0,
    );
    flight.previous_distance = SUPPLY_DROP_DELIVERY_DISTANCE + 20.0;
    // items_dropped < payload, not complete → re-approach
    flight.tick(1, 6, false);
    assert_eq!(
        flight.phase,
        HostCargoPlaneFlightPhase::ConsideringNewApproach,
        "must enter ConsiderNewApproach residual"
    );
    assert_eq!(flight.reapproach_count, 1);
    assert!(!flight.door_open);
    let waypoint_dist = horizontal_distance_xz(flight.reapproach_pos, flight.current_pos);
    // reapproach_pos set at begin from current + dir * minDist
    assert!(
        (waypoint_dist - b52_min_reapproach_dist_residual()).abs() < 1.0 || waypoint_dist < 1.0,
        "reapproach waypoint residual, dist={waypoint_dist}"
    );

    // Exhaust MaxAttempts (4 re-approaches then give up).
    let mut f2 = HostCargoPlaneFlight::new_supply_drop(2, Vec3::new(100.0, 0.0, 100.0));
    f2.current_pos = Vec3::new(100.0, CARGO_PLANE_PREFERRED_HEIGHT, 100.0);
    f2.dir_x = 0.0;
    f2.dir_z = 1.0;
    for i in 1..=4 {
        assert!(f2.begin_new_approach(), "re-approach {i} should schedule");
        assert_eq!(f2.reapproach_count, i);
        assert_eq!(f2.phase, HostCargoPlaneFlightPhase::ConsideringNewApproach);
    }
    assert!(!f2.begin_new_approach(), "5th re-approach must give up");
    assert_eq!(f2.phase, HostCargoPlaneFlightPhase::Departing);
    assert!(!f2.accepting_commands);
}

#[test]
fn head_off_map_and_recover_from_off_map_residual() {
    // HeadOffMap: fly until off residual map extent → Complete.
    let mut flight = HostCargoPlaneFlight::new_supply_drop(3, Vec3::new(250.0, 0.0, 250.0));
    flight.current_pos = Vec3::new(490.0, CARGO_PLANE_PREFERRED_HEIGHT, 250.0);
    flight.dir_x = 1.0;
    flight.dir_z = 0.0;
    flight.begin_head_off_map();
    assert_eq!(flight.phase, HostCargoPlaneFlightPhase::Departing);
    assert!(!flight.accepting_commands);
    let mut completed = false;
    for _ in 0..60 {
        flight.tick(6, 6, false);
        if flight.phase == HostCargoPlaneFlightPhase::Complete {
            completed = true;
            break;
        }
    }
    assert!(completed, "HeadOffMap must complete once off residual map");
    assert!(is_off_map_default_residual(flight.current_pos));

    // RecoverFromOffMap: hide → wait turn-radius frames → edge re-entry → Approach.
    let mut f2 = HostCargoPlaneFlight::new_supply_drop(4, Vec3::new(250.0, 0.0, 250.0));
    f2.current_pos = Vec3::new(-10.0, CARGO_PLANE_PREFERRED_HEIGHT, 250.0);
    f2.begin_recover_from_off_map();
    assert!(f2.hidden);
    assert_eq!(f2.phase, HostCargoPlaneFlightPhase::RecoveringFromOffMap);
    assert_eq!(
        f2.recover_frames_left,
        b52_recover_off_map_frames_residual().max(1)
    );
    let wait = f2.recover_frames_left;
    for _ in 0..wait {
        f2.tick(0, 6, false);
    }
    assert!(!f2.hidden, "must unhide after recover delay");
    assert_eq!(f2.phase, HostCargoPlaneFlightPhase::Approaching);
    assert!(!is_off_map_default_residual(f2.current_pos));
    assert!((f2.current_pos.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);

    // Registry honesty path via re-approach event.
    let mut reg = HostDeliverPayloadRegistry::new();
    let id = reg.queue(
        HostDeliverPayloadKind::SupplyDropZoneCrate,
        ObjectId(1),
        Team::USA,
        Vec3::new(250.0, 0.0, 250.0),
        0,
        SUPPLY_DROP_PAYLOAD_TEMPLATE,
    );
    {
        let f = reg.cargo_flight_mut(id).unwrap();
        f.phase = HostCargoPlaneFlightPhase::Delivering;
        f.door_open = true;
        f.current_pos = Vec3::new(
            250.0 + SUPPLY_DROP_DELIVERY_DISTANCE + 80.0,
            CARGO_PLANE_PREFERRED_HEIGHT,
            250.0,
        );
        f.previous_distance = SUPPLY_DROP_DELIVERY_DISTANCE + 10.0;
        f.dir_x = 1.0;
        f.dir_z = 0.0;
    }
    // Record one item so mission is mid-stagger incomplete.
    reg.record_item_spawned(id, Some(ObjectId(99)));
    reg.tick_cargo_flights();
    assert!(reg.reapproach_events > 0);
}

#[test]
fn is_off_map_and_reapproach_point_residual() {
    assert!(!is_off_map_default_residual(Vec3::new(250.0, 100.0, 250.0)));
    assert!(is_off_map_default_residual(Vec3::new(-1.0, 100.0, 250.0)));
    assert!(is_off_map_default_residual(Vec3::new(501.0, 100.0, 250.0)));
    let p = reapproach_point_residual(Vec3::new(0.0, 100.0, 0.0), 1.0, 0.0, 100.0);
    assert!((p.x - 100.0).abs() < 0.01);
    assert!((p.y - 100.0).abs() < 0.01);
    let exit = head_off_map_exit_point_residual(
        Vec3::new(0.0, 100.0, 0.0),
        1.0,
        0.0,
        0.0,
        0.0,
        500.0,
        500.0,
    );
    assert!(exit.x > 500.0);
}

#[test]
fn drop_variance_residual_honesty() {
    assert_eq!(SUPPLY_DROP_DROP_VARIANCE, (0.0, 0.0, 0.0));
    assert_eq!(CLUSTER_MINES_DROP_VARIANCE, (20.0, 20.0, 0.0));
    assert_eq!(CARPET_BOMB_DROP_VARIANCE, (30.0, 40.0, 0.0));
    // Supply drop OCL: zero variance is identity regardless of samples.
    let base = Vec3::new(100.0, 50.0, 200.0);
    let zeroed = apply_drop_variance_residual(base, SUPPLY_DROP_DROP_VARIANCE, 1.0, -1.0, 0.5);
    assert!((zeroed.x - base.x).abs() < 0.001);
    assert!((zeroed.y - base.y).abs() < 0.001);
    assert!((zeroed.z - base.z).abs() < 0.001);
    // ClusterMines X:20 Y:20 Z:0 with unit samples ±1.
    let cm =
        apply_drop_variance_residual(Vec3::ZERO, CLUSTER_MINES_DROP_VARIANCE, 1.0, -1.0, 1.0);
    assert!((cm.x - 20.0).abs() < 0.001);
    assert!((cm.y - (-20.0)).abs() < 0.001);
    assert!((cm.z - 0.0).abs() < 0.001, "Z variance 0 must not scatter");
    // CarpetBomb X:30 Y:40 Z:0 mid samples.
    let cb = apply_drop_variance_residual(
        Vec3::new(10.0, 10.0, 10.0),
        CARPET_BOMB_DROP_VARIANCE,
        0.5,
        0.25,
        -1.0,
    );
    assert!((cb.x - (10.0 + 15.0)).abs() < 0.001);
    assert!((cb.y - (10.0 + 10.0)).abs() < 0.001);
    assert!((cb.z - 10.0).abs() < 0.001);
    // Sample clamp residual.
    let clamped =
        apply_drop_variance_residual(Vec3::ZERO, CLUSTER_MINES_DROP_VARIANCE, 2.0, -3.0, 0.0);
    assert!((clamped.x - 20.0).abs() < 0.001);
    assert!((clamped.y - (-20.0)).abs() < 0.001);

    let mut reg = HostDeliverPayloadRegistry::new();
    assert_eq!(reg.drop_variance_applies, 0);
    let applied = reg.apply_drop_variance(
        Vec3::new(0.0, 0.0, 0.0),
        SUPPLY_DROP_DROP_VARIANCE,
        0.5,
        0.5,
        0.5,
    );
    assert_eq!(applied, Vec3::ZERO);
    assert_eq!(reg.drop_variance_applies, 1);
    let _ = reg.apply_drop_variance(Vec3::ZERO, CARPET_BOMB_DROP_VARIANCE, -1.0, 1.0, 0.0);
    assert_eq!(reg.drop_variance_applies, 2);
}

#[test]
fn visible_payload_a10_rack_residual_honesty() {
    assert_eq!(A10_VISIBLE_ITEMS_DROPPED_PER_INTERVAL, 2);
    assert_eq!(A10_VISIBLE_DROP_BONE_BASE, "WeaponA");
    assert_eq!(A10_VISIBLE_SUBOBJECT_BASE, "Missile");
    assert_eq!(A10_VISIBLE_NUM_BONES, 6);
    assert_eq!(A10_VISIBLE_PAYLOAD_TEMPLATE, "A10ThunderboltMissile");
    assert_eq!(A10_VISIBLE_PAYLOAD_WEAPON, "A10ThunderboltMissileWeapon");
    assert_eq!(
        visible_payload_indexed_name(A10_VISIBLE_DROP_BONE_BASE, 1),
        "WeaponA01"
    );
    assert_eq!(
        visible_payload_indexed_name(A10_VISIBLE_SUBOBJECT_BASE, 6),
        "Missile06"
    );
    let mut rack = HostVisiblePayloadRack::a10_thunderbolt();
    assert_eq!(rack.drop_bone_base, A10_VISIBLE_DROP_BONE_BASE);
    assert_eq!(rack.subobject_base, A10_VISIBLE_SUBOBJECT_BASE);
    assert_eq!(rack.payload_template, A10_VISIBLE_PAYLOAD_TEMPLATE);
    assert_eq!(rack.weapon_template, A10_VISIBLE_PAYLOAD_WEAPON);
    assert!(rack.can_drop_more());
    assert_eq!(rack.num_bones, 6);
    assert_eq!(rack.items_per_interval, 2);

    let mut reg = HostDeliverPayloadRegistry::new();
    assert_eq!(reg.visible_payload_drops, 0);
    // Interval 1: slots 1-2.
    let e1 = reg.record_visible_payload_interval(&mut rack);
    assert_eq!(e1.len(), 2);
    assert_eq!(e1[0].drop_bone_name, "WeaponA01");
    assert_eq!(e1[0].subobject_name, "Missile01");
    assert_eq!(e1[0].payload_template, A10_VISIBLE_PAYLOAD_TEMPLATE);
    assert_eq!(e1[0].weapon_template, A10_VISIBLE_PAYLOAD_WEAPON);
    assert_eq!(e1[1].drop_bone_name, "WeaponA02");
    assert_eq!(e1[1].subobject_name, "Missile02");
    assert_eq!(rack.items_delivered, 2);
    // Interval 2-3 empty the rack (6 bones / 2 per interval).
    let e2 = reg.record_visible_payload_interval(&mut rack);
    assert_eq!(e2.len(), 2);
    assert_eq!(e2[0].drop_bone_name, "WeaponA03");
    let e3 = reg.record_visible_payload_interval(&mut rack);
    assert_eq!(e3.len(), 2);
    assert_eq!(e3[1].drop_bone_name, "WeaponA06");
    assert_eq!(e3[1].subobject_name, "Missile06");
    assert!(!rack.can_drop_more());
    let empty = reg.record_visible_payload_interval(&mut rack);
    assert!(empty.is_empty());
    assert_eq!(reg.visible_payload_drops, 6);
    assert_eq!(reg.visible_payload_intervals, 3);
    assert_eq!(reg.visible_payload_drops, 6);
}

#[test]
fn supply_drop_crate_geometry_pack_residual_honesty() {
    assert!((CRATE_RIDER_GEOMETRY_HEIGHT - 12.0).abs() < 0.01);
    assert!((CRATE_RIDER_GEOMETRY_MAJOR_RADIUS - 12.0).abs() < 0.01);
    assert!((CRATE_RIDER_GEOMETRY_MINOR_RADIUS - 12.0).abs() < 0.01);
    assert!(CRATE_RIDER_GEOMETRY_IS_SMALL);
    assert!((CRATE_RIDER_MASS - 75.0).abs() < 0.01);
    assert_eq!(CRATE_RIDER_MONEY_PROVIDED, 250);
    assert_eq!(CRATE_RIDER_TRANSPORT_SLOT_COUNT, 1);
    // Crate has no ActiveBody MaxHealth residual (MoneyCrateCollide object).
    assert!(!CRATE_RIDER_HAS_ACTIVE_BODY_MAX_HEALTH);
    // Rider hang residual: crate height 12 vs parachute GeometryHeight 10.
    assert!((CRATE_RIDER_GEOMETRY_HEIGHT - 12.0).abs() < 0.01);
    assert!((CRATE_PARA_GEOMETRY_HEIGHT - 10.0).abs() < 0.01);
    assert!((CRATE_RIDER_GEOMETRY_HEIGHT - CRATE_PARA_GEOMETRY_HEIGHT).abs() > 0.01);
}
