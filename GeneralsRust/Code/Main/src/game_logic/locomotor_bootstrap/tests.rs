use super::*;
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Team, ThingTemplate};
use glam::Vec3;

fn store_has(name: &str) -> bool {
    default_host_locomotor_store().find_template(name).is_some()
}

#[test]
fn map_and_solo_locomotors_stay_with_the_receiving_world() {
    use game_engine::common::game_common::{
        convert_acceleration_in_secs_to_frames, convert_velocity_in_secs_to_frames,
    };

    const NAME: &str = "MissionWalker";
    let directory = tempfile::tempdir().unwrap();
    let mission = directory.path().join("Mission");
    let next = directory.path().join("Next");
    std::fs::create_dir(&mission).unwrap();
    std::fs::create_dir(&next).unwrap();
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        out.write_int(value);
    }
    for _ in 0..441 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    let geometry = out.into_ckmp_bytes();
    let mission_map = mission.join("Mission.map");
    let next_map = next.join("Next.map");
    std::fs::write(&mission_map, &geometry).unwrap();
    std::fs::write(&next_map, geometry).unwrap();
    std::fs::write(
        mission.join("Map.ini"),
        "Locomotor MissionWalker\n Speed = 120\n Acceleration = 900\nEnd\n",
    ).unwrap();
    std::fs::write(
        mission.join("Solo.ini"),
        "Locomotor MissionWalker\n Speed = 150\nEnd\nGameData\n DefaultStartingCash = 4500\nEnd\n",
    ).unwrap();

    let mut baseline = LocomotorStore::new_owned();
    baseline.apply_source(
        "Locomotor MissionWalker\n Surfaces = GROUND\n Speed = 60\n Acceleration = 1800\nEnd\n",
    ).unwrap();
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    world.admit_locomotor_definitions(baseline.clone()).unwrap();
    peer.admit_locomotor_definitions(baseline).unwrap();
    // Even an empty map applies companion overrides to an admitted
    // object baseline. Both worlds start with the same content.
    for instance in [&mut world, &mut peer] {
        instance.admit_object_ini_sources(std::iter::empty()).unwrap();
    }
    let movement = |world: &GameLogic| {
        let template = world.locomotor_catalog().find_template(NAME).unwrap();
        (template.max_speed, template.acceleration)
    };
    assert!(world.load_map(mission_map.to_str().unwrap()));
    let per_frame = |speed, acceleration| {
        (
            convert_velocity_in_secs_to_frames(speed),
            convert_acceleration_in_secs_to_frames(acceleration),
        )
    };
    assert_eq!(movement(&world), per_frame(150.0, 900.0));
    assert_eq!(movement(&peer), per_frame(60.0, 1800.0));
    assert_eq!(
        world.last_parsed_map_settings().unwrap().default_starting_cash,
        Some(4500),
    );
    assert!(world.load_map(next_map.to_str().unwrap()));
    assert_eq!(movement(&world), movement(&peer));
}

#[test]
fn default_locomotor_bootstrap_finishes_before_parallel_readers() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "default_locomotor_bootstrap_finishes_before_parallel_readers",
        || {
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(16));
            let workers: Vec<_> = (0..16)
                .map(|_| {
                    let barrier = std::sync::Arc::clone(&barrier);
                    std::thread::spawn(move || {
                        barrier.wait();
                        fixture_locomotor_binding(BASIC_HUMAN_LOCOMOTOR).unwrap()
                    })
                })
                .collect();
            let definitions: Vec<_> = workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect();
            for definition in &definitions[1..] {
                assert_eq!(
                    definition, &definitions[0],
                    "one completed default admission for every concurrent reader"
                );
            }
        },
    );
}

#[test]
fn selected_locomotor_owns_physics_options_across_same_id_worlds_and_restore() {
    fn world(works_when_dead: bool) -> (GameLogic, ObjectId) {
        const NAME: &str = "OwnedFlight";
        let mut catalog = LocomotorStore::new_owned();
        let enabled = if works_when_dead { "Yes" } else { "No" };
        let friction = if works_when_dead { 0.25 } else { 0.125 };
        let slide_millis = if works_when_dead { 100 } else { 200 };
        catalog
            .apply_source(&format!(
                "Locomotor {NAME}
                 Surfaces = AIR
                 Speed = 60
                 LocomotorWorksWhenDead = {enabled}
                 AllowAirborneMotiveForce = {enabled}
                 Apply2DFrictionWhenAirborne = {enabled}
                 Extra2DFriction = {friction}
                 CanMoveBackwards = {enabled}
                 SlideIntoPlaceTime = {slide_millis}
                 End\n"
            ))
            .unwrap();
        let mut world = GameLogic::new();
        world.admit_locomotor_definitions(catalog).unwrap();
        let mut template = ThingTemplate::new("FlightOwner");
        template
            .add_kind_of(KindOf::Aircraft)
            .set_health(100.0)
            .set_locomotor_name(NAME);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world.create_object("FlightOwner", Team::USA, Vec3::ZERO).unwrap();
        (world, id)
    }

    let (mut a, id) = world(true);
    let (mut b, peer) = world(false);
    assert_eq!(id, peer);
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&a).unwrap();

    for (world, enabled, friction, slide_frames) in
        [(&mut a, true, 0.75, 3.0), (&mut b, false, 0.625, 6.0)]
    {
        let actor = world.host_object_mut(id).unwrap();
        actor.set_ultra_accurate(true);
        assert_eq!(actor.motion.physics_motion.extra_friction, friction);
        assert_eq!(actor.motion.physics_motion.apply_friction_2d_when_airborne, enabled);
        assert_eq!(actor.allows_airborne_motive_force(), enabled);
        assert_eq!(actor.can_move_backward(), enabled);
        assert_eq!(actor.ultra_accurate_slide_factor(), slide_frames);
        actor.active_body_ledger.health.current = 0.0;
        assert_eq!(actor.host_skip_dead_locomotor(), !enabled);
    }
    builder.restore_from_snapshot(&saved, &mut a).unwrap();
    let restored = a.host_object_mut(id).unwrap();
    restored.set_locomotor_physics_options();
    assert_eq!(restored.motion.physics_motion.extra_friction, 0.25);
    assert!(restored.motion.physics_motion.apply_friction_2d_when_airborne);
    assert!(restored.allows_airborne_motive_force());
    assert!(restored.can_move_backward());
    assert_eq!(restored.ultra_accurate_slide_factor(), 3.0);
    restored.active_body_ledger.health.current = 0.0;
    assert!(!restored.host_skip_dead_locomotor());
    assert!(b.host_object(id).unwrap().host_skip_dead_locomotor());
}

#[test]
fn bootstrap_seeds_basic_human_at_retail_speed() {
    assert!(store_has(BASIC_HUMAN_LOCOMOTOR));
    let m = movement_from_store(&default_host_locomotor_store(), BASIC_HUMAN_LOCOMOTOR).expect("movement");
    assert!(
        (m.max_speed - 20.0).abs() < 0.05,
        "retail BasicHumanLocomotor Speed is 20 u/s, got {}",
        m.max_speed
    );
    assert!(
        (m.acceleration - 100.0).abs() < 0.5,
        "retail Acceleration is 100, got {}",
        m.acceleration
    );
}

#[test]
fn create_object_usa_ranger_binds_retail_infantry_speed() {

    let mut logic = crate::game_logic::GameLogic::new();
    let mut ranger = ThingTemplate::new("USA_Ranger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0)
        .set_locomotor_name(BASIC_HUMAN_LOCOMOTOR);
    logic.definitions.templates.insert("USA_Ranger".to_string(), ranger);

    let id = logic
        .create_object("USA_Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("create USA_Ranger");
    let obj = logic.objects.get(&id).expect("object");
    // Catalog path must replace Movement::default() (10) with retail ~20.
    assert!(
        (obj.movement.max_speed - 10.0).abs() > 0.01,
        "expected catalog speed, still host default 10: {}",
        obj.movement.max_speed
    );
    assert!(
        (obj.movement.max_speed - 20.0).abs() < 0.05,
        "expected BasicHumanLocomotor 20 u/s, got {}",
        obj.movement.max_speed
    );
    assert!(
        (obj.movement.acceleration - 100.0).abs() < 0.5,
        "expected retail accel 100, got {}",
        obj.movement.acceleration
    );
    assert!(
        (obj.movement.max_speed_damaged - 10.0).abs() < 0.05
            || (obj.movement.max_speed_damaged - 20.0).abs() < 0.05,
        "SpeedDamaged must come from INI/seed, not Movement::default 5: {}",
        obj.movement.max_speed_damaged
    );
    assert!(
        (obj.motion.locomotor.braking - 50.0).abs() > 0.5,
        "INI/omitted Braking must not stay hardcoded 50, got {}",
        obj.motion.locomotor.braking
    );
    let admitted = fixture_locomotor_binding(BASIC_HUMAN_LOCOMOTOR).unwrap();
    assert_eq!(
        obj.motion.locomotor.wander_width_factor, admitted.wander_width_factor,
        "preserve the admitted width; retail BasicHuman omits it (C++ default zero)"
    );
    assert!(
        obj.motion.locomotor.wander_offset_increment > 0.0,
        "wander phase increment must come from the shared logic stream"
    );
    assert_eq!(
        obj.motion.locomotor.loco_appearance,
        crate::game_logic::LocomotorAppearance::LegsTwo
    );
}
#[test]
fn wander_phase_consumes_three_shared_logic_draws_in_cpp_order() {
    use game_engine::common::random_value::{RandomState, with_logic_rng_owner};

    let mut stream = RandomState::default();
    let mut expected_stream = stream.clone();
    let pi = std::f32::consts::PI;
    let expected_angle = expected_stream.next_real(-pi / 6.0, pi / 6.0);
    let expected_factor = expected_stream.next_real(0.8, 1.2);
    let expected_increasing = expected_stream.next_int(0, 1) != 0;
    let expected_words = expected_stream.seed_words();

    let binding = fixture_locomotor_binding(BASIC_HUMAN_LOCOMOTOR).expect("binding");
    let mut object = Object::new(
        ThingTemplate::new("SharedStreamWanderProbe"),
        ObjectId(339),
        Team::USA,
    );
    with_logic_rng_owner(&mut stream, || {
        apply_host_locomotor_binding(&mut object, &binding);
    });

    let wander_len = if binding.wander_length_factor.abs() < 1.0e-6 {
        1.0
    } else {
        binding.wander_length_factor
    };
    assert_eq!(object.motion.locomotor.wander_angle_offset, expected_angle);
    assert_eq!(
        object.motion.locomotor.wander_offset_increment,
        (pi / 40.0) * (expected_factor / wander_len)
    );
    assert_eq!(object.motion.locomotor.wander_offset_increasing, expected_increasing);
    assert_eq!(stream.seed_words(), expected_words);
}

#[test]
fn authored_wander_width_preserves_cpp_zero_default_and_explicit_value() {
    // Locomotor.cpp325/476: omitted width is zero; authored values pass
    // through unchanged. Do not infer weave merely from infantry kind.
    let mut properties = HashMap::from([
        ("Speed".into(), "20".into()),
        ("Surfaces".into(), "GROUND".into()),
    ]);
    let mut object = Object::new(
        ThingTemplate::new("WanderWidthProbe"),
        ObjectId(338),
        Team::USA,
    );
    for expected in [0.0, 2.5, 0.0] {
        if expected == 0.0 {
            properties.remove("WanderWidthFactor");
        } else {
            properties.insert("WanderWidthFactor".into(), "2.5".into());
        }
        let template = parse_locomotor_template_definition("WidthProbe", &properties).unwrap();
        let binding = admit_locomotor_definition(&template).unwrap();
        assert_eq!(binding.wander_width_factor, expected);
        apply_host_locomotor_binding(&mut object, &binding);
        assert_eq!(object.motion.locomotor.wander_width_factor, expected);
    }
}

#[test]
fn infantry_template_resolves_movement_from_locomotor_path() {
    let mut t = ThingTemplate::new("USA_Ranger");
    t.add_kind_of(KindOf::Infantry)
        .set_locomotor_name(BASIC_HUMAN_LOCOMOTOR);
    let m = t
        .resolve_movement(&default_host_locomotor_store())
        .expect("locomotor path");
    assert!((m.max_speed - 20.0).abs() < 0.05);
}

#[test]
fn host_binding_retains_exact_drawable_visual_locomotor_constants() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "30".to_string());
    properties.insert("Surfaces".to_string(), "GROUND".to_string());
    properties.insert("AccelerationPitchLimit".to_string(), "0.11".to_string());
    properties.insert("DecelerationPitchLimit".to_string(), "0.22".to_string());
    properties.insert("BounceAmount".to_string(), "0.33".to_string());
    properties.insert("PitchStiffness".to_string(), "0.44".to_string());
    properties.insert("RollStiffness".to_string(), "0.55".to_string());
    properties.insert("PitchDamping".to_string(), "0.66".to_string());
    properties.insert("RollDamping".to_string(), "0.77".to_string());
    properties.insert(
        "PitchInDirectionOfZVelFactor".to_string(),
        "0.88".to_string(),
    );
    properties.insert("ThrustRoll".to_string(), "0.99".to_string());
    properties.insert("ThrustWobbleRate".to_string(), "1.11".to_string());
    properties.insert("ThrustMinWobble".to_string(), "1.22".to_string());
    properties.insert("ThrustMaxWobble".to_string(), "1.33".to_string());
    properties.insert("ForwardVelocityPitchFactor".to_string(), "1.44".to_string());
    properties.insert("LateralVelocityRollFactor".to_string(), "1.55".to_string());
    properties.insert(
        "ForwardAccelerationPitchFactor".to_string(),
        "1.66".to_string(),
    );
    properties.insert(
        "LateralAccelerationRollFactor".to_string(),
        "1.77".to_string(),
    );
    properties.insert("UniformAxialDamping".to_string(), "1.88".to_string());
    properties.insert("HasSuspension".to_string(), "Yes".to_string());
    properties.insert("MaximumWheelExtension".to_string(), "-1.99".to_string());
    properties.insert("MaximumWheelCompression".to_string(), "2.11".to_string());
    properties.insert("FrontWheelTurnAngle".to_string(), "2.22".to_string());
    properties.insert("RudderCorrectionDegree".to_string(), "2.33".to_string());
    properties.insert("RudderCorrectionRate".to_string(), "2.44".to_string());
    properties.insert("ElevatorCorrectionDegree".to_string(), "2.55".to_string());
    properties.insert("ElevatorCorrectionRate".to_string(), "2.66".to_string());

    let template = parse_locomotor_template_definition("VisualProbe", &properties)
        .expect("parse visual locomotor source");
    let binding =
        admit_locomotor_definition(&template).expect("visual locomotor binding");
    let visual = binding.visual_physics;

    assert_eq!(visual.accel_pitch_limit, 0.11);
    assert_eq!(visual.decel_pitch_limit, 0.22);
    assert_eq!(visual.bounce_kick, 0.33);
    assert_eq!(visual.pitch_stiffness, 0.44);
    assert_eq!(visual.roll_stiffness, 0.55);
    assert_eq!(visual.pitch_damping, 0.66);
    assert_eq!(visual.roll_damping, 0.77);
    assert_eq!(visual.pitch_by_z_vel_coef, 0.88);
    assert_eq!(visual.thrust_roll, 0.99);
    assert_eq!(visual.wobble_rate, 1.11);
    assert_eq!(visual.min_wobble, 1.22);
    assert_eq!(visual.max_wobble, 1.33);
    assert_eq!(visual.forward_vel_coef, 1.44);
    assert_eq!(visual.lateral_vel_coef, 1.55);
    assert_eq!(visual.forward_accel_coef, 1.66);
    assert_eq!(visual.lateral_accel_coef, 1.77);
    assert_eq!(visual.uniform_axial_damping, 1.88);
    assert!(visual.has_suspension);
    assert_eq!(visual.maximum_wheel_extension, -1.99);
    assert_eq!(visual.maximum_wheel_compression, 2.11);
    assert_eq!(visual.wheel_turn_angle, 2.22);
    assert_eq!(visual.rudder_correction_degree, 2.33);
    assert_eq!(visual.rudder_correction_rate, 2.44);
    assert_eq!(visual.elevator_correction_degree, 2.55);
    assert_eq!(visual.elevator_correction_rate, 2.66);

    let mut changed = *binding;
    changed.visual_physics.pitch_damping += 1.0;
    assert!(!same_host_locomotor_behavior(&binding, &changed));
}

#[test]
fn omitted_airborne_targeting_height_binds_int_max() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "20".to_string());
    properties.insert("Surfaces".to_string(), "GROUND".to_string());
    let omitted = parse_locomotor_template_definition("GroundNoHeight", &properties)
        .expect("parse ground locomotor");
    let omitted_binding =
        admit_locomotor_definition(&omitted).expect("bind omitted height");
    assert_eq!(omitted_binding.airborne_targeting_height, i32::MAX);

    properties.insert("AirborneTargetingHeight".to_string(), "30".to_string());
    let authored = parse_locomotor_template_definition("AirHeightLoco", &properties)
        .expect("parse authored height");
    let authored_binding =
        admit_locomotor_definition(&authored).expect("bind authored height");
    assert_eq!(authored_binding.airborne_targeting_height, 30);
}

#[test]
fn slide_into_place_time_binds_duration_real() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "150".to_string());
    properties.insert("Surfaces".to_string(), "AIR".to_string());
    properties.insert("Appearance".to_string(), "HOVER".to_string());
    properties.insert("SlideIntoPlaceTime".to_string(), "100".to_string());
    let authored = parse_locomotor_template_definition("ChinookSlide", &properties)
        .expect("parse SlideIntoPlaceTime");
    assert!(
        (authored.ultra_accurate_slide_into_place_factor - 100.0).abs() < 1e-6,
        "Common stores raw msec, got {}",
        authored.ultra_accurate_slide_into_place_factor
    );
    let leftover = gamelogic::locomotor::ini_bridge::from_common_ini_template(&authored);
    let binding =
        admit_locomotor_definition(&authored).expect("bind SlideIntoPlaceTime");
    assert!(
        (binding.ultra_accurate_slide_factor - leftover.ultra_accurate_slide_factor).abs()
            < 1e-6
    );
    assert!(
        (binding.ultra_accurate_slide_factor - 3.0).abs() < 1e-6,
        "leftover parse_duration_real(100 msec) is 3 frames, got {}",
        binding.ultra_accurate_slide_factor
    );

    let mut tmpl = ThingTemplate::new("SlideProbe");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut obj = Object::new(tmpl, ObjectId(1), Team::USA);
    apply_host_locomotor_binding(&mut obj, &binding);
    assert!(
        (obj.ultra_accurate_slide_factor() - 3.0).abs() < 1e-6,
        "apply must stamp leftover slide factor, got {}",
        obj.ultra_accurate_slide_factor()
    );

    let omitted = parse_locomotor_template_definition("NoSlide", &{
        let mut p = HashMap::new();
        p.insert("Speed".to_string(), "20".to_string());
        p.insert("Surfaces".to_string(), "GROUND".to_string());
        p
    })
    .expect("parse omitted SlideIntoPlaceTime");
    let omitted_binding =
        admit_locomotor_definition(&omitted).expect("bind omitted slide");
    assert_eq!(omitted_binding.ultra_accurate_slide_factor, 0.0);

    let mut changed = *binding;
    changed.ultra_accurate_slide_factor += 1.0;
    assert!(!same_host_locomotor_behavior(&binding, &changed));
}

#[test]
fn locomotor_works_when_dead_binds_and_applies() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "80".to_string());
    properties.insert("Surfaces".to_string(), "AIR".to_string());
    properties.insert("LocomotorWorksWhenDead".to_string(), "Yes".to_string());
    let authored = parse_locomotor_template_definition("DeadJetLoco", &properties)
        .expect("parse LocomotorWorksWhenDead");
    assert!(authored.locomotor_works_when_dead);
    let binding =
        admit_locomotor_definition(&authored).expect("bind works-when-dead");
    assert!(binding.locomotor_works_when_dead);

    let mut tmpl = ThingTemplate::new("DeadJetProbe");
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut obj = Object::new(tmpl, ObjectId(2), Team::USA);
    obj.active_body_ledger.health.current = 0.0;
    assert!(obj.host_skip_dead_locomotor());
    apply_host_locomotor_binding(&mut obj, &binding);
    assert!(!obj.is_alive());
    assert!(
        !obj.host_skip_dead_locomotor(),
        "authored dead locos keep motive"
    );

    let omitted = parse_locomotor_template_definition("GroundDeadNo", &{
        let mut p = HashMap::new();
        p.insert("Speed".to_string(), "20".to_string());
        p.insert("Surfaces".to_string(), "GROUND".to_string());
        p
    })
    .expect("parse omitted works-when-dead");
    let omitted_binding = admit_locomotor_definition(&omitted).expect("bind omitted");
    assert!(!omitted_binding.locomotor_works_when_dead);
    let mut changed = *binding;
    changed.locomotor_works_when_dead = false;
    assert!(!same_host_locomotor_behavior(&binding, &changed));
}

#[test]
fn close_enough_dist_3d_binds_and_arrival_is_2d_unless_flag() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "20".to_string());
    properties.insert("Surfaces".to_string(), "GROUND".to_string());
    properties.insert("CloseEnoughDist3D".to_string(), "Yes".to_string());
    let authored = parse_locomotor_template_definition("ScudDive", &properties)
        .expect("parse CloseEnoughDist3D");
    let leftover = gamelogic::locomotor::ini_bridge::from_common_ini_template(&authored);
    assert!(leftover.is_close_enough_dist_3d);
    let binding = admit_locomotor_definition(&authored).expect("bind 3d");
    assert!(binding.close_enough_dist_3d);

    let mut tmpl = ThingTemplate::new("GroundSlope");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut stamped = Object::new(tmpl, ObjectId(3), Team::USA);
    apply_host_locomotor_binding(&mut stamped, &binding);
    assert!(stamped.motion.navigation.close_enough_dist_3d);

    let omitted = parse_locomotor_template_definition("Ground2d", &{
        let mut p = HashMap::new();
        p.insert("Speed".to_string(), "20".to_string());
        p.insert("Surfaces".to_string(), "GROUND".to_string());
        p
    })
    .expect("parse omitted CloseEnoughDist3D");
    let omitted_binding =
        admit_locomotor_definition(&omitted).expect("bind omitted 3d");
    assert!(!omitted_binding.close_enough_dist_3d);
    let mut changed = *binding;
    changed.close_enough_dist_3d = false;
    assert!(!same_host_locomotor_behavior(&binding, &changed));

    // Slope: 2D=1, 3D~10. Leftover ground uses 2D so plants; flag uses 3D.
    let mut ground = Object::new(ThingTemplate::new("SlopeScout"), ObjectId(4), Team::USA);
    apply_host_locomotor_binding(&mut ground, &omitted_binding);
    ground.set_position(Vec3::new(0.0, 10.0, 0.0));
    ground.motion.navigation.close_enough_dist = Some(2.0);
    ground.movement.target_position = Some(Vec3::new(1.0, 0.0, 0.0));
    ground.movement.max_speed = 0.0;
    ground.movement.velocity = Vec3::ZERO;
    assert!(
        (ground
            .host_locomotor_distance_to_goal(ground.get_position(), Vec3::new(1.0, 0.0, 0.0))
            - 1.0)
            .abs()
            < 1e-4
    );
    ground.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(
        ground.movement.target_position.is_none(),
        "ground leftover arrival is 2D, 1wu < 2"
    );

    let mut dive = Object::new(ThingTemplate::new("ScudDiveObj"), ObjectId(5), Team::USA);
    apply_host_locomotor_binding(&mut dive, &binding);
    dive.set_position(Vec3::new(0.0, 10.0, 0.0));
    dive.motion.navigation.close_enough_dist = Some(2.0);
    dive.movement.target_position = Some(Vec3::new(1.0, 0.0, 0.0));
    dive.movement.max_speed = 0.0;
    dive.movement.velocity = Vec3::ZERO;
    let d3 =
        dive.host_locomotor_distance_to_goal(dive.get_position(), Vec3::new(1.0, 0.0, 0.0));
    assert!(d3 > 9.0, "flag uses 3D hypotenuse, got {d3}");
    dive.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(
        dive.movement.target_position.is_some(),
        "CloseEnoughDist3D must not plant on 2D when 3D > arrive"
    );

    let mut proj_tmpl = ThingTemplate::new("Missile");
    proj_tmpl.add_kind_of(KindOf::Projectile);
    let mut proj = Object::new(proj_tmpl, ObjectId(6), Team::USA);
    apply_host_locomotor_binding(&mut proj, &omitted_binding);
    assert!(!proj.motion.navigation.close_enough_dist_3d);
    proj.set_position(Vec3::new(0.0, 10.0, 0.0));
    let pd =
        proj.host_locomotor_distance_to_goal(proj.get_position(), Vec3::new(1.0, 0.0, 0.0));
    assert!(pd > 9.0, "KINDOF_PROJECTILE leftover-uses 3D, got {pd}");
}

#[test]
fn chinook_helix_seed_binds_slide_into_place_time() {
    let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        for name in [CHINOOK_LOCOMOTOR, HELIX_LOCOMOTOR] {
            let binding = fixture_locomotor_binding(name)
                .unwrap_or_else(|| panic!("{name} must resolve"));
            assert!(
                (binding.ultra_accurate_slide_factor - 3.0).abs() < 1e-6,
                "{name} SlideIntoPlaceTime 100 msec → 3 frames, got {}",
                binding.ultra_accurate_slide_factor
            );
            assert_eq!(
                binding.appearance,
                crate::game_logic::LocomotorAppearance::Hover,
                "{name} retail appearance is HOVER"
            );
        }

        let mut logic = crate::game_logic::GameLogic::new();
        let mut chinook = ThingTemplate::new("AmericaVehicleChinook");
        chinook
            .add_kind_of(KindOf::Aircraft)
            .set_locomotor_name(CHINOOK_LOCOMOTOR);
        logic
            .definitions.templates
            .insert("AmericaVehicleChinook".to_string(), chinook);
        let id = logic
            .create_object("AmericaVehicleChinook", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("create Chinook");
        let obj = logic.objects.get(&id).expect("chinook");
        assert!(
            (obj.ultra_accurate_slide_factor() - 3.0).abs() < 1e-6,
            "create_object must stamp Chinook slide factor, got {}",
            obj.ultra_accurate_slide_factor()
        );
    });
}

#[test]
fn lift_and_speed_limit_z_bind_per_frame_units() {
    let mut properties = HashMap::new();
    properties.insert("Speed".to_string(), "20".to_string());
    properties.insert("Surfaces".to_string(), "AIR".to_string());
    properties.insert("Lift".to_string(), "90".to_string());
    properties.insert("LiftDamaged".to_string(), "45".to_string());
    properties.insert("SpeedLimitZ".to_string(), "30".to_string());
    let authored = parse_locomotor_template_definition("HoverLift", &properties)
        .expect("parse hover lift locomotor");
    assert!(
        (authored.lift - 0.1).abs() < 1e-6,
        "Common stores Lift/900, got {}",
        authored.lift
    );
    let binding = admit_locomotor_definition(&authored).expect("bind hover lift");
    assert!(
        (binding.max_lift - 0.1).abs() < 1e-6,
        "live lift must stay per-frame², not *900, got {}",
        binding.max_lift
    );
    assert!(
        (binding.max_lift_damaged - 0.05).abs() < 1e-6,
        "live liftDamaged must stay per-frame², got {}",
        binding.max_lift_damaged
    );
    assert!(
        (binding.speed_limit_z - 1.0).abs() < 1e-6,
        "SpeedLimitZ must be parseVelocityReal (÷30), got {}",
        binding.speed_limit_z
    );

    let omitted = parse_locomotor_template_definition("NoZLimit", &{
        let mut p = HashMap::new();
        p.insert("Speed".to_string(), "20".to_string());
        p.insert("Surfaces".to_string(), "GROUND".to_string());
        p
    })
    .expect("parse omitted SpeedLimitZ");
    let omitted_binding =
        admit_locomotor_definition(&omitted).expect("bind omitted z limit");
    assert!(
        (omitted_binding.speed_limit_z - 999_999.0).abs() < 1e-3,
        "omitted SpeedLimitZ stays BIGNUM, got {}",
        omitted_binding.speed_limit_z
    );
}

#[test]
fn locomotor_name_for_known_units() {
    assert_eq!(
        locomotor_name_for_unit("USA_Ranger"),
        Some(BASIC_HUMAN_LOCOMOTOR)
    );
    assert_eq!(
        locomotor_name_for_unit("USA_Humvee"),
        Some(HUMVEE_LOCOMOTOR)
    );
    assert_eq!(
        locomotor_name_for_unit("USA_Dozer"),
        Some(AMERICA_DOZER_LOCOMOTOR)
    );
    assert_eq!(
        locomotor_name_for_unit("China_Soldier"),
        Some(REDGUARD_LOCOMOTOR)
    );
    assert_eq!(
        locomotor_name_for_unit("AmericaInfantryPathfinder"),
        Some(COLONEL_BURTON_GROUND_LOCOMOTOR)
    );
    assert_eq!(
        locomotor_name_for_unit("AmericaVehicleTomahawk"),
        Some(TOMAHAWK_LOCOMOTOR)
    );
}

fn assert_movement_speed(store: &LocomotorStore, name: &str, expected: f32) {
    let movement = movement_from_store(store, name)
        .unwrap_or_else(|| panic!("{name} must resolve from the fallback catalog"));
    assert!(
        (movement.max_speed - expected).abs() < 0.5,
        "{name} speed {} must match retail {expected}",
        movement.max_speed
    );
}

#[test]
fn core_unit_locomotor_seeds_resolve_retail_movement() {
    let store = default_host_locomotor_store();
    for (name, speed) in [
        (BASIC_HUMAN_LOCOMOTOR, 20.0),
        (COLONEL_BURTON_GROUND_LOCOMOTOR, 30.0),
        (TOMAHAWK_LOCOMOTOR, 30.0),
        (SCUD_LAUNCHER_LOCOMOTOR, 20.0),
        (QUAD_CANNON_LOCOMOTOR, 40.0),
        (RAPTOR_JET_LOCOMOTOR, 175.0),
        (TECHNICAL_LOCOMOTOR, 90.0),
        (HUMVEE_LOCOMOTOR, 60.0),
    ] {
        assert_movement_speed(&store, name, speed);
    }
    for (unit, locomotor) in [
        ("AmericaInfantryPathfinder", COLONEL_BURTON_GROUND_LOCOMOTOR),
        ("AmericaVehicleTomahawk", TOMAHAWK_LOCOMOTOR),
        ("GLAVehicleQuadCannon", QUAD_CANNON_LOCOMOTOR),
        ("AmericaJetRaptor", RAPTOR_JET_LOCOMOTOR),
    ] {
        assert_eq!(locomotor_name_for_unit(unit), Some(locomotor));
    }
}

#[test]
fn heavy_and_air_locomotor_seeds_resolve_retail_movement() {
    let store = default_host_locomotor_store();
    for (name, speed) in [
        (OVERLORD_LOCOMOTOR, 20.0),
        (MARAUDER_LOCOMOTOR, 40.0),
        (DRAGON_LOCOMOTOR, 30.0),
        (COMANCHE_LOCOMOTOR, 120.0),
        (MIG_LOCOMOTOR, 160.0),
        (ROCKET_BUGGY_LOCOMOTOR, 90.0),
        (BATTLE_BUS_LOCOMOTOR, 70.0),
        (SUPPLY_TRUCK_LOCOMOTOR, 40.0),
        (AVENGER_LOCOMOTOR, 30.0),
        (GATTLING_TANK_LOCOMOTOR, 40.0),
        (INFERNO_LOCOMOTOR, 30.0),
        (AMERICA_DOZER_LOCOMOTOR, 30.0),
        (HELIX_LOCOMOTOR, 75.0),
    ] {
        assert_movement_speed(&store, name, speed);
    }
    for (unit, locomotor) in [
        ("ChinaTankOverlord", OVERLORD_LOCOMOTOR),
        ("GLATankMarauder", MARAUDER_LOCOMOTOR),
        ("ChinaTankDragon", DRAGON_LOCOMOTOR),
        ("AmericaVehicleComanche", COMANCHE_LOCOMOTOR),
        ("ChinaJetMIG", MIG_LOCOMOTOR),
        ("GLAVehicleRocketBuggy", ROCKET_BUGGY_LOCOMOTOR),
        ("AmericaTankAvenger", AVENGER_LOCOMOTOR),
        ("ChinaVehicleHelix", HELIX_LOCOMOTOR),
    ] {
        assert_eq!(locomotor_name_for_unit(unit), Some(locomotor));
    }
}

#[test]
fn specialist_and_aircraft_locomotor_seeds_resolve_retail_movement() {
    let store = default_host_locomotor_store();
    for (name, speed) in [
        (BOMB_TRUCK_LOCOMOTOR, 50.0),
        (TROOP_CRAWLER_LOCOMOTOR, 40.0),
        (RADAR_VAN_LOCOMOTOR, 40.0),
        (TOXIN_TRUCK_LOCOMOTOR, 30.0),
        (CHINOOK_LOCOMOTOR, 150.0),
        (A10_THUNDERBOLT_LOCOMOTOR, 120.0),
        (B52_LOCOMOTOR, 125.0),
        (COMBAT_BIKE_GROUND_LOCOMOTOR, 120.0),
        (POW_TRUCK_LOCOMOTOR, 60.0),
        (NUCLEAR_BATTLE_MASTER_LOCOMOTOR, 35.0),
        (JARMEN_KELL_LOCOMOTOR, 30.0),
        (BLACK_LOTUS_LOCOMOTOR, 30.0),
        (SABOTEUR_GROUND_LOCOMOTOR, 30.0),
        (MISSILE_DEFENDER_LOCOMOTOR, 20.0),
    ] {
        assert_movement_speed(&store, name, speed);
    }
    for (unit, locomotor) in [
        ("GLAVehicleBombTruck", BOMB_TRUCK_LOCOMOTOR),
        ("ChinaVehicleTroopCrawler", TROOP_CRAWLER_LOCOMOTOR),
        ("GLAVehicleRadarVan", RADAR_VAN_LOCOMOTOR),
        ("GLAVehicleToxinTruck", TOXIN_TRUCK_LOCOMOTOR),
        ("AmericaVehicleChinook", CHINOOK_LOCOMOTOR),
        ("AmericaJetA10Thunderbolt", A10_THUNDERBOLT_LOCOMOTOR),
        ("AmericaJetB52", B52_LOCOMOTOR),
        ("GLAVehicleCombatBike", COMBAT_BIKE_GROUND_LOCOMOTOR),
        ("GLAInfantryJarmenKell", JARMEN_KELL_LOCOMOTOR),
        ("ChinaInfantryBlackLotus", BLACK_LOTUS_LOCOMOTOR),
        ("AmericaInfantryMissileDefender", MISSILE_DEFENDER_LOCOMOTOR),
    ] {
        assert_eq!(locomotor_name_for_unit(unit), Some(locomotor));
    }
}

#[test]
fn create_object_humvee_binds_vehicle_speed_when_catalog_present() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut humvee = ThingTemplate::new("USA_Humvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_locomotor_name(HUMVEE_LOCOMOTOR);
    logic.definitions.templates.insert("USA_Humvee".to_string(), humvee);

    let id = logic
        .create_object("USA_Humvee", Team::USA, Vec3::ZERO)
        .expect("create");
    let obj = logic.objects.get(&id).expect("object");
    assert!(
        (obj.movement.max_speed - 60.0).abs() < 0.1,
        "HumveeLocomotor Speed is 60, got {}",
        obj.movement.max_speed
    );
}

#[test]
fn locomotor_set_names_for_unit_lists_cliff_members() {
    let bike = locomotor_set_names_for_unit("GLAVehicleCombatBike");
    assert_eq!(
        bike,
        vec![
            COMBAT_BIKE_GROUND_LOCOMOTOR.to_string(),
            COMBAT_BIKE_CLIFF_LOCOMOTOR.to_string()
        ]
    );
    let burton = locomotor_set_names_for_unit("AmericaInfantryColonelBurton");
    assert_eq!(
        burton,
        vec![
            COLONEL_BURTON_GROUND_LOCOMOTOR.to_string(),
            HUMAN_CLIFF_LOCOMOTOR.to_string()
        ]
    );
    let cliff = fixture_locomotor_binding(HUMAN_CLIFF_LOCOMOTOR)
        .expect("HumanCliffLocomotor seed");
    assert_eq!(
        cliff.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_CLIFF,
        crate::game_logic::object::LOCO_SURFACE_CLIFF
    );
    assert_eq!(
        cliff.appearance,
        crate::game_logic::LocomotorAppearance::Climber
    );
}
