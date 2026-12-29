//! Host present-path physics visual regressions.

use super::physics_visual_host::{
    FrozenHostPhysicsObject, FrozenHostPhysicsVisuals, HostPhysicsVisualFacts,
    HostPhysicsVisualState, body_for_object, cached_show_client_physics, collect_facts,
};
use super::physics_visual_host_inputs::{ObjectVisualIni, terrain_normal_zup_from_height_samples};
use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
use game_client::physics_visual::{
    LocomotorVisualParams, PhysicsVisualAppearance, PhysicsVisualBody, PhysicsVisualLocoState,
};
use glam::Mat4;
use glam::Vec3;
use std::collections::HashMap;

fn registered_physics_objects(
    objects: impl IntoIterator<Item = (ObjectId, Object)>,
) -> crate::game_logic::HostObjectStore {
    let mut store = crate::game_logic::HostObjectStore::new();
    for (id, object) in objects {
        store.admit(id, object);
    }
    store
}

fn hover_facts(motive_accel_x: f32, frozen: bool) -> HostPhysicsVisualFacts {
    HostPhysicsVisualFacts {
        support_lift: 0.,
        appearance: PhysicsVisualAppearance::Hover,
        params: LocomotorVisualParams {
            forward_accel_coef: 0.5,
            pitch_stiffness: 0.1,
            pitch_damping: 0.9,
            uniform_axial_damping: 1.0,
            ..LocomotorVisualParams::default()
        },
        body: PhysicsVisualBody {
            is_motive: true,
            accel_x: motive_accel_x,
            dir_x: 1.0,
            dir_y: 0.0,
            ..PhysicsVisualBody::default()
        },
        object_disabled_held: false,
        show_client_physics: true,
        tactical_view_time_frozen: false,
        camera_movement_finished: true,
        script_time_frozen_debug: false,
        script_time_frozen_script: frozen,
        aircraft: false,
        aircraft_coupling: None,
        crash_tumble: None,
        enhanced: None,
    }
}

fn frozen_test_frame(
    state: &HostPhysicsVisualState,
    id: ObjectId,
    facts: HostPhysicsVisualFacts,
    ordinal: u64,
) -> FrozenHostPhysicsVisuals {
    FrozenHostPhysicsVisuals {
        origin: std::sync::Arc::clone(&state.origin),
        ordinal,
        world_epoch: 1,
        frozen: false,
        enhanced: false,
        objects: HashMap::from([(
            id,
            FrozenHostPhysicsObject {
                layer: generals_sim::pathfinding::PathfindLayerEnum::Ground,
                generation: 1,
                facts,
            },
        )]),
    }
}

#[test]
fn wings_draw_preserves_per_frame_climb_for_pitch() {
    let mut jet = test_object(1, "CirclingAircraft");
    jet.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Wings;
    jet.movement.velocity = Vec3::new(90.0, 30.0, 15.0);
    let objects = registered_physics_objects([(jet.id, jet.clone())]);
    let body = body_for_object(&jet, objects.read(), 1, |_| None, |_| ObjectVisualIni::default());
    let velocity = Vec3::new(body.vel_x, body.vel_y, body.vel_z);
    assert!(velocity.abs_diff_eq(Vec3::new(3.0, 0.5, 1.0), 1e-5));
    assert!((body.velocity_magnitude - velocity.length()).abs() < 1e-5);
}

#[test]
fn hover_draw_uses_the_integrated_lift_and_horizontal_step() {
    use game_client::physics_visual::{
        ScriptedClientRng, calc_physics_visual_xform, glam_yup_physics_visual_local,
    };

    let mut helicopter = test_object(1, "AmericaVehicleChinook");
    helicopter.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Hover;
    // The drawable reads one tick of motion on all three axes.
    helicopter.movement.velocity = Vec3::new(90.0, 30.0, 15.0);
    assert_eq!(helicopter.physical_velocity(), Vec3::new(90., 30., 15.));
    helicopter.movement.max_speed = 120.0;
    helicopter.motion.physics.last_velocity_change = Vec3::new(9.0, 3.0, 6.0);
    let objects = registered_physics_objects([(helicopter.id, helicopter.clone())]);
    let mut body = body_for_object(&helicopter, objects.read(), 1, |_| None, |_| {
        ObjectVisualIni::default()
    });
    let cpp_velocity = Vec3::new(body.vel_x, body.vel_y, body.vel_z);
    assert!(cpp_velocity.abs_diff_eq(Vec3::new(3.0, 0.5, 1.0), 1e-5));
    let cpp_acceleration = Vec3::new(body.accel_x, body.accel_y, body.accel_z);
    assert!(cpp_acceleration.abs_diff_eq(Vec3::new(0.3, 0.2, 0.1), 1e-5));
    assert!((body.velocity_magnitude - cpp_velocity.length()).abs() < 1e-5);
    assert!((body.cur_locomotor_speed - 4.0).abs() < 1e-5);
    assert!((body.forward_speed_2d - helicopter.forward_speed_2d() / 30.0).abs() < 1e-5);

    // Retail ChinookLocomotor applies these coefficients to velocity in logic frames.
    body.dir_x = 1.0;
    body.dir_y = 0.0;
    body.is_motive = true;
    let params = LocomotorVisualParams {
        pitch_stiffness: 0.5,
        roll_stiffness: 0.1,
        pitch_damping: 0.9,
        roll_damping: 0.9,
        forward_vel_coef: -0.1,
        lateral_vel_coef: 0.1,
        uniform_axial_damping: 1.0,
        ..LocomotorVisualParams::default()
    };
    let mut loco = PhysicsVisualLocoState::default();
    let mut rng = ScriptedClientRng::ints(Vec::new());
    for _ in 0..60 {
        let visual = calc_physics_visual_xform(
            PhysicsVisualAppearance::Hover,
            &mut loco,
            &params,
            &body,
            &mut rng,
        )
        .expect("retail hover drawable transform");
        let up = glam_yup_physics_visual_local(visual).y_axis.y;
        assert!(up > 0.8, "authored helicopter banking flipped the hull: {up}");
    }
}

#[test]
#[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_patrol_helicopters_keep_their_hulls_upright() {
    use crate::game_logic::{GameLogic, GameMode};
    use crate::parallel_harness::RetailWorldDefinitions;
    use game_client::physics_visual::{
        ScriptedClientRng, calc_physics_visual_xform, glam_yup_physics_visual_local,
    };

    let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = definitions.boot_skirmish_world().expect("retail world");
    world.with_own_services_mut(|world| {
        world.start_new_game(GameMode::Shell).expect("start shell");
        assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
    });

    let mut frozen_visuals = HostPhysicsVisualState::default();
    let mut suspension = HashMap::<ObjectId, PhysicsVisualLocoState>::new();
    let mut rng = ScriptedClientRng::ints(Vec::new());
    let templates = [
        "AirF_AmericaVehicleChinook",
        "AmericaVehicleChinook",
        "AmericaVehicleComanche",
        "ChinaVehicleHelix",
    ];
    let mut sampled_templates = HashMap::<&str, std::collections::HashSet<ObjectId>>::new();
    let mut minimum_world_up = 1.0_f32;
    let mut sample_count = 0;
    for _ in 0..7400 {
        world.with_own_services_mut(GameLogic::update);
        let frozen = frozen_visuals.freeze(HostPhysicsVisualState::capture(&world));
        for (id, helicopter) in world.host_objects().registered() {
            if !helicopter.is_alive() {
                continue;
            }
            let Some(template) = templates
                .into_iter()
                .find(|name| *name == helicopter.get_template().name)
            else {
                continue;
            };
            let Some(visual) = frozen.objects.get(id) else {
                continue;
            };
            let facts = visual.facts;
            if frozen.frozen || !facts.show_client_physics || facts.object_disabled_held {
                continue;
            }
            let bank = calc_physics_visual_xform(
                facts.appearance,
                suspension.entry(*id).or_default(),
                &facts.params,
                &facts.body,
                &mut rng,
            )
            .expect("retail patrol hover transform");
            let hull = helicopter.get_transform_matrix() * glam_yup_physics_visual_local(bank);
            sampled_templates.entry(template).or_default().insert(*id);
            minimum_world_up = minimum_world_up.min(hull.y_axis.y);
            sample_count += 1;
            assert!(
                hull.y_axis.y > 0.0,
                "{template} {id:?} inverted at shell tick {}: world up {}",
                world.get_current_frame(),
                hull.y_axis.y,
            );
        }
    }
    assert_eq!(sampled_templates["AirF_AmericaVehicleChinook"].len(), 3);
    assert_eq!(sampled_templates["AmericaVehicleComanche"].len(), 2);
    assert_eq!(sampled_templates["ChinaVehicleHelix"].len(), 1);
    assert!(sampled_templates["AmericaVehicleChinook"].len() >= 3);
    eprintln!(
        "Checked {sample_count} hull poses through tick 7400. Maximum tilt was {:.2} degrees.",
        minimum_world_up.acos().to_degrees(),
    );
}

#[test]
fn native_shell_hover_advances_once_even_when_the_tick_is_republished() {
    assert_one_aircraft_pose_per_tick(crate::game_logic::LocomotorAppearance::Hover);
}

#[test]
fn native_shell_wings_advance_once_even_when_the_tick_is_republished() {
    assert_one_aircraft_pose_per_tick(crate::game_logic::LocomotorAppearance::Wings);
}

fn assert_one_aircraft_pose_per_tick(appearance: crate::game_logic::LocomotorAppearance) {
    use crate::game_logic::{GameLogic, GameMode};
    use crate::presentation_frame::PresentationFrame;

    let mut world = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut world,
        &[crate::fixture_content::FixtureObject::new("AmericaVehicleChinook")
            .kind_of("AIRCRAFT")
            .health(100.0)],
    );
    world.start_new_game(GameMode::Shell).unwrap();
    let id = world
        .create_object("AmericaVehicleChinook", Team::USA, Vec3::ZERO)
        .unwrap();
    let aircraft = world.host_object_mut(id).unwrap();
    aircraft.motion.locomotor.loco_appearance = appearance;
    let generation = aircraft.display.visual_object_generation;
    let mut drawable_loco = None;
    let mut random = Default::default();

    let mut draw = |world: &mut GameLogic| {
        let mut frame = PresentationFrame::try_build_from_logic(world, 1).unwrap();
        let facts = &mut frame.poses.host_physics_visuals.objects.get_mut(&id).unwrap().facts;
        *facts = HostPhysicsVisualFacts {
            appearance: facts.appearance,
            ..hover_facts(4.0, false)
        };
        let pose = world
            .view.draw_effects.host_physics_visuals
            .advance_native_draw(&frame, id, generation, &mut drawable_loco, &mut random, 1.0)
            .unwrap();
        (pose, drawable_loco.clone())
    };

    let first = draw(&mut world);
    for _ in 0..4 {
        assert_eq!(draw(&mut world), first);
    }
    world.timing.frame += 1;
    let next = draw(&mut world);
    assert_ne!(next.0, first.0);
    assert_ne!(next.1, first.1);
    assert_eq!(draw(&mut world), next);
}

#[test]
fn physics_option_is_read_lazily_and_once_per_frozen_frame() {
    let mut cached = None;
    let mut object = test_object(1, "NonPhysics");
    object.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Other;
    let objects = registered_physics_objects([(object.id, object.clone())]);
    assert!(
        collect_facts(
            &object,
            objects.read(),
            0,
            false,
            false,
            &mut cached,
            || true,
            |_| None
        )
        .is_none()
    );
    assert_eq!(cached, None, "no eligible drawable means no option read");

    object.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Hover;
    let objects = registered_physics_objects([(object.id, object.clone())]);
    let first = collect_facts(
        &object,
        objects.read(),
        0,
        false,
        false,
        &mut cached,
        || true,
        |_| None,
    )
    .unwrap();
    assert_eq!(cached, Some(first.show_client_physics));

    let second = collect_facts(
        &object,
        objects.read(),
        0,
        false,
        false,
        &mut cached,
        || true,
        |_| None,
    )
    .unwrap();
    assert_eq!(second.show_client_physics, first.show_client_physics);

    let mut reads = 0;
    assert_eq!(
        cached_show_client_physics(&mut cached, || {
            reads += 1;
            !first.show_client_physics
        }),
        first.show_client_physics
    );
    assert_eq!(reads, 0, "later objects reuse the first sampled option");

    let mut receiving_cache = None;
    let disabled = collect_facts(
        &object,
        objects.read(),
        0,
        false,
        false,
        &mut receiving_cache,
        || false,
        |_| None,
    )
    .unwrap();
    assert!(
        !disabled.show_client_physics,
        "frozen facts use their receiving owner's value"
    );
}

#[test]
fn visual_motive_observation_expires_at_world_frame() {
    let mut object = test_object(1, "Motive");
    object.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Hover;
    object.motion.physics.motive_force_expires = 12;
    let objects = registered_physics_objects([(object.id, object.clone())]);
    let sample = |frame| {
        collect_facts(
            &object,
            objects.read(),
            frame,
            false,
            false,
            &mut None,
            || true,
            |_| None,
        )
        .unwrap()
        .body
        .is_motive
    };
    assert!(sample(11));
    assert!(!sample(12));
}

#[test]
fn accelerating_unit_pitches_on_host_present() {
    let mut state = HostPhysicsVisualState::default();
    let id = ObjectId(42);
    let mut frame = frozen_test_frame(&state, id, hover_facts(4.0, false), 1);
    let _ = state.local_matrix(
        &frame,
        id,
        &mut game_client::physics_visual::ScriptedClientRng::ints(Vec::new()),
    );
    let loco = state.loco_state(id);
    assert!(
        loco.acceleration_pitch_rate < 0.0,
        "forward accel should kick nose-up pitch rate, got {}",
        loco.acceleration_pitch_rate
    );
}

#[test]
fn stored_loco_state_advances_across_two_frames() {
    let mut state = HostPhysicsVisualState::default();
    let id = ObjectId(43);
    let mut frame = frozen_test_frame(&state, id, hover_facts(4.0, false), 1);
    let _ = state.local_matrix(
        &frame,
        id,
        &mut game_client::physics_visual::ScriptedClientRng::ints(Vec::new()),
    );
    let first = state.loco_state(id);
    frame.ordinal += 1;
    let _ = state.local_matrix(
        &frame,
        id,
        &mut game_client::physics_visual::ScriptedClientRng::ints(Vec::new()),
    );
    let second = state.loco_state(id);
    assert_ne!(first, second);
}

#[test]
fn script_freeze_stops_loco_advancement() {
    let mut state = HostPhysicsVisualState::default();
    let id = ObjectId(44);
    let frame = frozen_test_frame(&state, id, hover_facts(4.0, true), 1);
    let _ = state.local_matrix(
        &frame,
        id,
        &mut game_client::physics_visual::ScriptedClientRng::ints(Vec::new()),
    );
    assert_eq!(state.loco_state(id), PhysicsVisualLocoState::default());
}

#[test]
fn held_gate_skips_host_physics_visual() {
    let mut state = HostPhysicsVisualState::default();
    let id = ObjectId(45);
    let mut facts = hover_facts(4.0, false);
    facts.object_disabled_held = true;
    let frame = frozen_test_frame(&state, id, facts, 1);
    let _ = state.local_matrix(
        &frame,
        id,
        &mut game_client::physics_visual::ScriptedClientRng::ints(Vec::new()),
    );
    assert_eq!(state.loco_state(id), PhysicsVisualLocoState::default());
}

#[test]
fn wheel_pitch_follows_sloped_host_terrain_normal() {
    let pos = Vec3::new(0.0, 0.0, 0.0);
    let sloped = terrain_normal_zup_from_height_samples(|sample| Some(sample.x * 0.2), pos);
    assert!(
        sloped.0 < 0.0 && sloped.2 > 0.0,
        "rising +X slope must tilt the C++ Z-up normal, got {sloped:?}"
    );
    assert_ne!(sloped, (0.0, 0.0, 1.0));

    let flat = terrain_normal_zup_from_height_samples(|_| None, pos);
    assert_eq!(flat, (0.0, 0.0, 1.0));
}

#[test]
#[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_battleship_keeps_hull_orientation_while_bombarding() {
    use crate::game_logic::{AIState, GameLogic, GameMode};
    use crate::parallel_harness::RetailWorldDefinitions;

    let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = definitions.boot_skirmish_world().expect("retail world");
    world.with_own_services_mut(|world| {
        world.start_new_game(GameMode::Shell).expect("start shell");
        assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
    });

    let mut initial_battleships: HashMap<ObjectId, (glam::Vec3, f32)> = HashMap::new();
    let mut saw_battleship_attacking = false;
    for tick in 0..600 {
        world.with_own_services_mut(GameLogic::update);
        for (id, obj) in world.host_objects().registered() {
            if obj.get_template().name == "AmericaVehicleBattleShip" {
                let p = obj.get_position();
                let yaw = obj.get_orientation();
                let (init_pos, init_yaw) = *initial_battleships.entry(*id).or_insert((p, yaw));
                if obj.ai_state() == AIState::Attacking {
                    saw_battleship_attacking = true;
                }
                assert!(
                    p.distance(init_pos) < 1e-3,
                    "Battleship '{}' {id:?} jumped position at tick {tick}: {init_pos:?} -> {p:?}",
                    obj.identity.name
                );
                assert!(
                    (yaw - init_yaw).abs() < 1e-4,
                    "Battleship '{}' {id:?} snapped hull yaw at tick {tick}: {init_yaw:.4} -> {yaw:.4} (ai={:?}, held={})",
                    obj.identity.name,
                    obj.ai_state(),
                    obj.status.disabled.held,
                );
            }
        }
    }
    assert_eq!(initial_battleships.len(), 2);
    assert!(
        saw_battleship_attacking,
        "ShellMapMD Battleship_One must still enter Attacking during bombardment cycle"
    );
}

#[test]
#[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_flung_infantry_keep_shadow_until_sinking() {
    use crate::game_logic::{GameLogic, GameMode, KindOf};
    use crate::parallel_harness::RetailWorldDefinitions;

    let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = definitions.boot_skirmish_world().expect("retail world");
    world.with_own_services_mut(|world| {
        world.start_new_game(GameMode::Shell).expect("start shell");
        assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
    });

    let mut saw_airborne_flung_with_shadow = 0usize;
    let mut saw_landed_flung_with_shadow = 0usize;
    let mut airborne_since = std::collections::HashMap::new();
    let mut landed = 0;
    let mut overlaps = std::collections::HashMap::new();
    let mut longest = 0;
    for tick in 0..900 {
        world.with_own_services_mut(GameLogic::update);
        // Ignore brief crossings. A persistent shared footprint produces
        // intersecting skins even if both actors keep playing a run cycle.
        if tick % 6 == 0 {
            let walkers: Vec<_> = world.host_objects().registered()
                .filter(|(_, o)| o.is_alive() && o.transit.contained_by.is_none()
                    && o.is_kind_of(KindOf::Infantry) && !o.is_kind_of(KindOf::Vehicle)
                    && !o.is_parachuting() && !o.status.no_collisions)
                .map(|(id, o)| (id.0, o.get_position())).collect();
            for (i, &(a, p)) in walkers.iter().enumerate() {
                for &(b, q) in &walkers[i+1..] {
                    if p.distance_squared(q) >= 1.0 { continue; }
                    let pair = (a.min(b), a.max(b));
                    let (prev, count) = overlaps.entry(pair).or_insert((tick, 0));
                    *count = if *prev + 6 == tick { *count + 6 } else { 0 };
                    *prev = tick;
                    longest = longest.max(*count);
                    assert!(*count < 60, "{pair:?} sharing footprint at {p:?} for {count} ticks");
                }
            }
        }
        for (_, obj) in world.host_objects().registered() {
            if !obj.is_kind_of(KindOf::Infantry) || obj.is_alive() {
                continue;
            }
            let Some(death) = obj.life.slow_death.as_ref() else {
                continue;
            };
            let is_flung = obj.life.native_die_runtime.slow_death.is_some_and(|sd| {
                matches!(
                    sd.flight,
                    crate::game_logic::native_die_definition::SlowDeathFlight::Flailing
                        | crate::game_logic::native_die_definition::SlowDeathFlight::Bouncing
                )
            });
            if !is_flung || death.sink_offset < 0.0 {
                continue;
            }
            if obj.life.native_die_runtime.slow_death.is_some_and(|sd| sd.flight.is_airborne()) {
                let first = *airborne_since.entry(obj.id).or_insert(tick);
                assert!(tick - first < 120, "infantry {:?} stuck airborne at {:?}, velocity {:?}, support {}, terrain {:?}, held {}", obj.id, obj.get_position(), obj.movement.velocity, obj.motion.surface.ground_height, world.terrain_height_at(obj.get_position()), obj.is_physics_held());
            } else if airborne_since.remove(&obj.id).is_some() {
                landed += 1;
            }
            let sinking = matches!(
                death.phase,
                crate::game_logic::host_slow_death::HostSlowDeathPhase::Sinking
                    | crate::game_logic::host_slow_death::HostSlowDeathPhase::Done
            );
            if !sinking {
                assert!(
                    obj.presentation_shadows_enabled(),
                    "flung infantry {:?} must keep shadow while flying/landing before sinking",
                    obj.id
                );
                if obj.get_position().y > obj.motion.surface.ground_height + 1.0 {
                    saw_airborne_flung_with_shadow += 1;
                } else {
                    saw_landed_flung_with_shadow += 1;
                }
            }
        }
    }
    eprintln!("Shell infantry longest shared footprint: {longest} ticks, {landed} landings");
    assert!(landed > 0, "the same airborne actor must transition to landed");
    assert!(
        saw_airborne_flung_with_shadow > 0,
        "expected ShellMapMD bombardment to fling at least one infantryman with shadow intact"
    );
    assert!(
        saw_landed_flung_with_shadow > 0,
        "expected flung infantryman to land back on the sand with shadow intact before sinking"
    );
}

fn test_object(id: u32, template: &str) -> Object {
    Object::new(ThingTemplate::new(template), ObjectId(id), Team::USA)
}

#[test]
fn treads_overlap_uses_ini_geometry_and_kindof_tokens() {
    let mut definitions = HashMap::new();
    definitions.insert(
        "SlopeTank",
        ObjectVisualIni {
            major_radius: Some(12.0),
            minor_radius: Some(4.0),
            height: Some(6.0),
            geometry: Some("BOX".into()),
            kindof: None,
        },
    );
    definitions.insert(
        "Bush",
        ObjectVisualIni {
            major_radius: Some(3.0),
            minor_radius: Some(3.0),
            height: Some(2.0),
            geometry: Some("CYLINDER".into()),
            kindof: Some("SHRUBBERY STRUCTURE".into()),
        },
    );
    definitions.insert(
        "Curb",
        ObjectVisualIni {
            major_radius: Some(5.0),
            minor_radius: Some(2.0),
            height: Some(1.0),
            geometry: Some("BOX".into()),
            kindof: Some("LOW_OVERLAPPABLE".into()),
        },
    );

    let mut tank = test_object(1, "SlopeTank");
    tank.motion.collision.collision_interaction.current_overlap = Some(ObjectId(2));
    let bush = test_object(2, "Bush");
    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.admit(bush.id, bush);
    let body = body_for_object(
        &tank,
        objects.read(),
        0,
        |_| Some(0.0),
        |object| {
            definitions
                .get(object.identity.template_name.as_str())
                .cloned()
                .unwrap_or_default()
        },
    );
    assert!((body.major_radius - 12.0).abs() < f32::EPSILON);
    assert!((body.minor_radius - 4.0).abs() < f32::EPSILON);
    let overlap = body.current_overlap.expect("bush overlap");
    assert!(overlap.is_shrubbery);
    assert!(!overlap.is_low_overlappable);

    tank.motion.collision.collision_interaction.current_overlap = Some(ObjectId(3));
    let curb = test_object(3, "Curb");
    objects.insert(curb.id, curb);
    let body = body_for_object(
        &tank,
        objects.read(),
        0,
        |_| Some(0.0),
        |object| {
            definitions
                .get(object.identity.template_name.as_str())
                .cloned()
                .unwrap_or_default()
        },
    );
    let overlap = body.current_overlap.expect("curb overlap");
    assert!(!overlap.is_shrubbery);
    assert!(overlap.is_low_overlappable);
    assert!((overlap.bounding_circle_radius - 5.0_f32.hypot(2.0)).abs() < 0.001);

    let missing = test_object(4, "NoDefinition");
    let body = body_for_object(
        &missing,
        crate::game_logic::HostObjectStore::new().read(),
        0,
        |_| None,
        |object| {
            definitions
                .get(object.identity.template_name.as_str())
                .cloned()
                .unwrap_or_default()
        },
    );
    assert_eq!(body.terrain_normal_x, 0.0);
    assert_eq!(body.terrain_normal_y, 0.0);
    assert_eq!(body.terrain_normal_z, 1.0);
    assert!((body.major_radius - missing.display.selection_radius.max(1.0)).abs() < f32::EPSILON);
}

#[test]
fn same_name_local_definitions_remain_independent_in_shared_body_sampling() {
    let mut object = test_object(1, "SharedVisual");
    object.motion.collision.collision_interaction.current_overlap = Some(ObjectId(2));
    let other = test_object(2, "SharedOverlap");
    let objects = registered_physics_objects([(other.id, other)]);
    let a = HashMap::from([
        (
            "SharedVisual",
            ObjectVisualIni {
                major_radius: Some(12.0),
                minor_radius: Some(4.0),
                ..ObjectVisualIni::default()
            },
        ),
        (
            "SharedOverlap",
            ObjectVisualIni {
                major_radius: Some(3.0),
                height: Some(2.0),
                geometry: Some("CYLINDER".into()),
                kindof: Some("SHRUBBERY".into()),
                ..ObjectVisualIni::default()
            },
        ),
    ]);
    let b = HashMap::from([
        (
            "SharedVisual",
            ObjectVisualIni {
                major_radius: Some(30.0),
                minor_radius: Some(8.0),
                ..ObjectVisualIni::default()
            },
        ),
        (
            "SharedOverlap",
            ObjectVisualIni {
                major_radius: Some(5.0),
                height: Some(7.0),
                geometry: Some("CYLINDER".into()),
                kindof: Some("LOW_OVERLAPPABLE".into()),
                ..ObjectVisualIni::default()
            },
        ),
    ]);
    let sample = |definitions: &HashMap<&str, ObjectVisualIni>| {
        body_for_object(
            &object,
            objects.read(),
            0,
            |_| Some(0.0),
            |object| {
                definitions
                    .get(object.identity.template_name.as_str())
                    .cloned()
                    .unwrap_or_default()
            },
        )
    };
    let first = sample(&a);
    let foreign = sample(&b);
    assert_eq!((first.major_radius, first.minor_radius), (12.0, 4.0));
    assert_eq!((foreign.major_radius, foreign.minor_radius), (30.0, 8.0));
    let overlap = first.current_overlap.unwrap();
    assert!(overlap.is_shrubbery);
    assert!(!overlap.is_low_overlappable);
    assert_eq!(overlap.max_height_above_position, 2.0);
    let overlap = foreign.current_overlap.unwrap();
    assert!(!overlap.is_shrubbery);
    assert!(overlap.is_low_overlappable);
    assert_eq!(overlap.max_height_above_position, 7.0);
    drop(b);
    assert_eq!(sample(&a), first);
}

#[test]
fn same_id_worlds_and_rebuilt_same_logic_frame_keep_independent_loco() {
    let id = ObjectId(42);
    let mut a = HostPhysicsVisualState::default();
    let mut b = HostPhysicsVisualState::default();
    let a1 = frozen_test_frame(&a, id, hover_facts(4.0, false), 1);
    let b1 = frozen_test_frame(&b, id, hover_facts(-9.0, false), 1);
    let mut rng = game_client::physics_visual::ScriptedClientRng::ints(Vec::new());
    a.local_matrix(&a1, id, &mut rng);
    let first = a.loco_state(id);
    let foreign = a.local_matrix(&b1, id, &mut rng);
    assert_eq!(foreign, None);
    assert_eq!(a.loco_state(id), first);
    b.local_matrix(&b1, id, &mut rng);
    let mut a2 = a1.clone();
    a2.ordinal = 2;
    a.local_matrix(&a2, id, &mut rng);
    let mut isolated = HostPhysicsVisualState::default();
    let i1 = frozen_test_frame(&isolated, id, hover_facts(4.0, false), 1);
    isolated.local_matrix(&i1, id, &mut rng);
    let mut i2 = i1.clone();
    i2.ordinal = 2;
    isolated.local_matrix(&i2, id, &mut rng);
    assert_eq!(a.loco_state(id), isolated.loco_state(id));
    let second = a.loco_state(id);
    assert_eq!(a.local_matrix(&a1, id, &mut rng), None);
    assert_eq!(a.loco_state(id), second);
    a = HostPhysicsVisualState::default();
    assert_eq!(a.local_matrix(&a2, id, &mut rng), None);
    assert_eq!(a.loco_state(id), PhysicsVisualLocoState::default());
}

#[test]
fn completed_inputs_are_inert_and_actual_admission_restore_reset_reject_stale_frames() {
    use crate::game_logic::{GameLogic, LocomotorAppearance};
    use crate::presentation_frame::{PresentationFrame, UnitRenderInput};
    use crate::save_load::SnapshotBuilder;
    let mut world = GameLogic::new();
    let id = ObjectId(77);
    let mut object = test_object(77, "OwnerHover");
    object.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    world.add_object(object);
    let original_generation = world.host_object(id).unwrap().display.visual_object_generation;
    let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    frame
        .poses.host_physics_visuals
        .objects
        .get_mut(&id)
        .unwrap()
        .facts = hover_facts(4.0, false);
    let mut input = UnitRenderInput::from_renderable(
        frame.objects.iter().find(|object| object.id == id).unwrap(),
    );
    world
        .view.draw_effects.host_physics_visuals
        .complete_input(&mut input, &frame, &mut Default::default());
    let matrix = input.world_matrix();
    let first = world.view.draw_effects.host_physics_visuals.loco_state(id);
    let _candidate = GameLogic::new();
    world.host_object_mut(id).unwrap().motion.physics.last_velocity_change = Vec3::splat(999.0);
    world
        .view.draw_effects.host_physics_visuals
        .complete_input(&mut input, &frame, &mut Default::default());
    assert_eq!(input.world_matrix(), matrix);
    assert_eq!(world.view.draw_effects.host_physics_visuals.loco_state(id), first);
    let mut moved = input.clone();
    moved.position.x += 50.0;
    assert_ne!(
        moved.world_matrix(),
        matrix,
        "cache retains local transform, not old world position"
    );
    assert_eq!(world.view.draw_effects.host_physics_visuals.loco_state(id), first);
    let cloned = world.host_object(id).unwrap().clone();
    assert!(world.try_add_object(cloned.clone()).is_err());
    assert_eq!(
        world.host_object(id).unwrap().display.visual_object_generation,
        original_generation
    );
    world.destroy_object(id).unwrap();
    world.process_destroy_list();
    world.add_object(cloned);
    let replacement_generation = world.host_object(id).unwrap().display.visual_object_generation;
    assert_ne!(replacement_generation, original_generation);
    let mut replacement = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    replacement
        .poses.host_physics_visuals
        .objects
        .get_mut(&id)
        .unwrap()
        .facts = hover_facts(4.0, false);
    let mut new_input = UnitRenderInput::from_renderable(
        replacement
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap(),
    );
    world
        .view.draw_effects.host_physics_visuals
        .complete_input(&mut new_input, &replacement, &mut Default::default());
    assert_eq!(
        world.view.draw_effects.host_physics_visuals.loco_state(id),
        first,
        "replacement starts a fresh loco"
    );
    assert_eq!(input.world_matrix(), matrix);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    let restored_generation = world.host_object(id).unwrap().display.visual_object_generation;
    assert_ne!(restored_generation, replacement_generation);
    let mut stale = new_input.clone();
    world
        .view.draw_effects.host_physics_visuals
        .complete_input(&mut stale, &replacement, &mut Default::default());
    assert_eq!(stale.physics_visual_local, None);
    assert_eq!(
        world.view.draw_effects.host_physics_visuals.loco_state(id),
        PhysicsVisualLocoState::default()
    );
    world.reset();
    world
        .view.draw_effects.host_physics_visuals
        .complete_input(&mut stale, &frame, &mut Default::default());
    assert_eq!(stale.physics_visual_local, None);
    assert_eq!(input.world_matrix(), matrix);
}

#[derive(Default)]
struct CountingRng {
    draws: Vec<i32>,
}
impl game_client::physics_visual::ClientVisualRng for CountingRng {
    fn random_int(&mut self, lo: i32, hi: i32) -> i32 {
        let next = (self.draws.len() as i32).clamp(lo, hi);
        self.draws.push(next);
        next
    }
    fn random_real(&mut self, lo: f32, _hi: f32) -> f32 {
        self.draws.push(-1);
        lo
    }
}

#[test]
fn completion_order_repeat_freeze_and_generation_prune_preserve_rng() {
    let mut state = HostPhysicsVisualState::default();
    let mut facts = hover_facts(0.0, false);
    facts.appearance = PhysicsVisualAppearance::WheelsFour;
    facts.params.bounce_kick = 4.0;
    facts.body.velocity_magnitude = 10.0;
    facts.body.cur_locomotor_speed = 10.0;
    let mut frame = frozen_test_frame(&state, ObjectId(1), facts, 1);
    frame.objects.insert(
        ObjectId(2),
        FrozenHostPhysicsObject {
            layer: generals_sim::pathfinding::PathfindLayerEnum::Ground,
            generation: 1,
            facts,
        },
    );
    let mut rng = CountingRng::default();
    // Existing collector order is driving order, not HashMap order.
    state.local_matrix(&frame, ObjectId(2), &mut rng);
    state.local_matrix(&frame, ObjectId(1), &mut rng);
    assert_eq!(rng.draws, [0, 1]);
    assert!(state.loco_state(ObjectId(2)).pitch_rate < 0.0);
    assert!(state.loco_state(ObjectId(1)).pitch_rate > 0.0);
    state.local_matrix(&frame, ObjectId(2), &mut rng);
    assert_eq!(rng.draws, [0, 1]);
    let before = state.loco_state(ObjectId(2));
    frame.ordinal = 2;
    frame.frozen = true;
    state.local_matrix(&frame, ObjectId(2), &mut rng);
    assert_eq!(rng.draws, [0, 1]);
    assert_eq!(state.loco_state(ObjectId(2)), before);
    let empty_world = crate::game_logic::GameLogic::new();
    let _ = state.freeze(HostPhysicsVisualState::capture(&empty_world));
    assert_eq!(
        state.loco_state(ObjectId(2)),
        PhysicsVisualLocoState::default()
    );
}

#[test]
fn both_creation_paths_admit_fresh_visual_identity_and_live_reinsertion_retains_it() {
    let mut world = crate::game_logic::GameLogic::new();
    world
        .definitions.templates
        .insert("AdmissionUnit".into(), ThingTemplate::new("AdmissionUnit"));
    let first = world
        .create_object("AdmissionUnit", Team::USA, Vec3::ZERO)
        .unwrap();
    let second = world
        .create_object_under_construction("AdmissionUnit", Team::USA, Vec3::ZERO)
        .unwrap().expect("ObjectId");
    let first_generation = world.host_object(first).unwrap().display.visual_object_generation;
    let second_generation = world.host_object(second).unwrap().display.visual_object_generation;
    assert_ne!(first_generation, 0);
    assert_ne!(second_generation, 0);
    assert_ne!(first_generation, second_generation);
    // Physics crush handling temporarily extracts and returns an existing
    // object. Returning that live object must not be treated as admission.
    let live_object = world.objects.remove(&first).unwrap();
    world.objects.insert(first, live_object);
    assert_eq!(
        world.host_object(first).unwrap().display.visual_object_generation,
        first_generation
    );
}

#[test]
#[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_beach_motion() {
    use crate::game_logic::{GameLogic, GameMode};
    use crate::parallel_harness::RetailWorldDefinitions;

    let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = definitions.boot_skirmish_world().expect("retail world");
    world.with_own_services_mut(|world| {
        world.start_new_game(GameMode::Shell).expect("start shell");
        assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
    });
    // Straight sections run along model Z. At a diagonal join, a mirrored
    // map heading turns both rails across the road instead of along the quay.
    let mut diagonal = Vec::new();
    for (_, obj) in world.host_objects().registered() {
        if obj.get_template().name.as_str() == "DockPieceStraight" {
            let axis = obj.get_transform_matrix().z_axis.truncate().normalize();
            if axis.x.abs() > 0.4 && axis.z.abs() > 0.4 {
                diagonal.push((obj.get_position(), axis));
            }
        }
    }
    assert_eq!(diagonal.len(), 2);
    let tangent = (diagonal[1].0 - diagonal[0].0).normalize();
    for (_, axis) in diagonal {
        assert!(axis.dot(tangent).abs() > 0.99, "dock {axis:?} crossing {tangent:?}");
    }
    let mut previous = HashMap::new();
    let mut turns = HashMap::<ObjectId, f32>::new();
    let mut cliff_turns = HashMap::<ObjectId, f32>::new();
    let mut flight_samples = 0;
    let mut shell_peak = 0.0_f32;
    let mut shell_approached_goal = false;
    world.work.frame_scratch.observed_flight_steps = Some(HashMap::new());
    for tick in 0..1800 {
        world.work.frame_scratch.observed_flight_steps.as_mut().unwrap().clear();
        world.with_own_services_mut(GameLogic::update);
        for (id, obj) in world.host_objects().registered() {
            let name = obj.get_template().name.as_str();
            if name == "StrategyCenterArtilleryShell" && obj.is_alive()
                && let Some(shot) = world.weapons.combat_system.get_projectiles().get(id)
            {
                let pos = obj.get_position();
                let clearance = pos.y - world.terrain_height_at(pos).unwrap();
                let goal = shot.flight_runtime.original_target_pos;
                let distance = pos.distance(goal);
                if distance > 10.0 {
                    assert!(clearance > 0.0, "shell skated along terrain at {tick}");
                }
                shell_peak = shell_peak.max(clearance);
                shell_approached_goal |= distance < 10.0 && obj.movement.velocity.y < 0.0;
            }
            if !obj.is_alive() || !matches!(name, "ChinaJetMIG" | "AmericaVehicleTomahawk") {
                continue;
            }
            let pos = obj.get_position();
            let yaw = obj.get_orientation();
            let Some((last, last_yaw)) = previous.insert(*id, (pos, yaw)) else {
                continue;
            };
            if name == "ChinaJetMIG" {
                if tick > 180 && obj.movement.target_position.is_none() {
                    let ground = world.terrain_height_at(pos).unwrap();
                    assert!(pos.y > ground + 5.0, "patrol touched terrain at {tick}");
                    let delta = pos - last;
                    let horizontal = delta.x.hypot(delta.z);
                    // Drag and contact may change velocity after XZ integration.
                    // Check the speed used to move and count actual flight legs.
                    let steps = world.work.frame_scratch.observed_flight_steps.as_ref().unwrap().get(id)
                        .map(Vec::as_slice).unwrap_or_default();
                    assert!(steps.len() <= 1, "multiple flight steps at {tick}: {steps:?}");
                    let speed = steps.first().copied().unwrap_or_else(||
                        obj.movement.velocity.x.hypot(obj.movement.velocity.z));
                    assert!(horizontal <= speed / 30.0 + 0.25,
                        "jet advanced twice at {tick}: {horizontal}, speed {speed}");
                    flight_samples += 1;
                }
            } else {
                let delta = yaw - last_yaw;
                let angle = delta.sin().atan2(delta.cos()).abs();
                if tick < 1350 {
                    *turns.entry(*id).or_default() += angle;
                }
                // The camera reaches the cliff after the beach at 49–58s.
                if (1470..1740).contains(&tick) {
                    *cliff_turns.entry(*id).or_default() += angle;
                }
            }
        }
    }
    assert!(shell_peak > 20.0, "missing artillery arc");
    assert!(shell_approached_goal, "no descending shell reached its aim point");
    assert!(flight_samples > 300);
    assert_eq!(cliff_turns.len(), 2);
    for (id, radians) in cliff_turns {
        let revolutions = radians / std::f32::consts::TAU;
        eprintln!("cliff launcher {id:?} turned {revolutions:.2} revolutions");
        assert!(revolutions < 1.0, "launcher {id:?} spun {revolutions:.2} turns on the cliff");
    }
    assert_eq!(turns.len(), 2);
    for (id, radians) in turns {
        let revolutions = radians / std::f32::consts::TAU;
        assert!(revolutions < 2.0, "launcher {id:?} spun {revolutions:.2} turns");
    }
}

#[test]
fn suspension_recovers_consumed_acceleration_only_across_contiguous_draws() {
    let mut state = HostPhysicsVisualState::default();
    let id = ObjectId(8);
    let mut sample = |tick, generation, speed, accel| {
        let mut facts = hover_facts(accel, false);
        facts.appearance = PhysicsVisualAppearance::WheelsFour;
        facts.body.vel_x = speed;
        let mut object = FrozenHostPhysicsObject { layer: generals_sim::pathfinding::PathfindLayerEnum::Ground, generation, facts };
        state.sample_motion(id, 1, tick, &mut object);
        object.facts.body.accel_x
    };
    assert_eq!(sample(1, 1, 0.0, 0.0), 0.0);
    assert_eq!(sample(2, 1, 0.05, 0.0), 0.05);
    assert_eq!(sample(2, 1, 0.05, 0.0), 0.05);
    assert_eq!(sample(3, 1, 3.0, 0.02), 0.02);
    assert!((sample(4, 1, 0.0, 0.0) + 0.1).abs() < 1e-6);
    assert_eq!(sample(6, 1, 2.0, 0.0), 0.0);
    assert_eq!(sample(7, 2, 0.0, 0.0), 0.0);
}

#[test]
fn coordinated_turns_bank_symmetrically_only_in_flight() {
    let bank_input = |side, airborne, epoch| {
        let mut state = HostPhysicsVisualState::default();
        let mut facts = hover_facts(0.0, false);
        facts.params.lateral_vel_coef = 0.1;
        facts.body.significantly_above_terrain = airborne;
        facts.body.vel_x = 3.0;
        facts.body.vel_y = side;
        let mut object = FrozenHostPhysicsObject { layer: generals_sim::pathfinding::PathfindLayerEnum::Ground, generation: 1, facts };
        state.sample_motion(ObjectId(1), 1, 1, &mut object);
        object.facts.body.vel_y = 0.0;
        state.sample_motion(ObjectId(1), epoch, 2, &mut object);
        assert_eq!(object.facts.body.vel_x, 3.0);
        object.facts.body.vel_y
    };
    assert_eq!(bank_input(0.2, true, 1), 0.2);
    assert_eq!(bank_input(-0.2, true, 1), -0.2);
    assert_eq!(bank_input(0.2, false, 1), 0.0);
    assert_eq!(bank_input(0.2, true, 2), 0.0);
}

#[test]
fn host_converts_authored_degrees_and_bounce_rate_once() {
    use game_engine::common::ini::ini_locomotor::LocomotorTemplate;
    use generals_sim::object::locomotor_definition::admit_locomotor_definition;

    let mut source = LocomotorTemplate::new("Suspension".into());
    source.surfaces.0 = 1;
    source.accel_pitch_limit = 5.0;
    source.decel_pitch_limit = 10.0;
    source.wheel_turn_angle = 30.0;
    source.bounce_kick = 60.0;
    let mut vehicle = test_object(1, "Vehicle");
    vehicle.motion.locomotor.selected_locomotor_definition = admit_locomotor_definition(&source);
    let params = super::physics_visual_host::params_for_object(&vehicle);
    assert_eq!(params.accel_pitch_limit, 5.0_f32.to_radians());
    assert_eq!(params.decel_pitch_limit, 10.0_f32.to_radians());
    assert_eq!(params.wheel_turn_angle, 30.0_f32.to_radians());
    assert!((params.bounce_kick - 2.0_f32.to_radians()).abs() < 1e-6);
}

#[test]
fn wheeled_jump_pitch_follows_velocity_and_levels_before_touchdown() {
    use crate::game_logic::LocomotorAppearance;
    use game_client::physics_visual::{ScriptedClientRng, calc_physics_visual_xform};
    for (motion, visual) in [
        (LocomotorAppearance::Motorcycle, PhysicsVisualAppearance::Motorcycle),
        (LocomotorAppearance::WheelsFour, PhysicsVisualAppearance::WheelsFour),
    ] {
        let mut bike = test_object(1, "RidgeVehicle");
        bike.motion.locomotor.loco_appearance = motion;
        bike.movement.velocity = Vec3::new(120., -60., 0.);
        bike.set_position(Vec3::Y * 30.);
        let objects = registered_physics_objects([(bike.id, bike.clone())]);
        let mut body = body_for_object(&bike, objects.read(), 1, |_| None, |_| ObjectVisualIni::default());
        assert_eq!(body.vel_z, -2.);
        let mut loco = PhysicsVisualLocoState::default();
        let mut rng = ScriptedClientRng::ints(vec![]);
        let mut step = |b: &PhysicsVisualBody| {
            calc_physics_visual_xform(visual, &mut loco, &Default::default(), b, &mut rng)
                .unwrap().total_pitch
        };
        for _ in 0..10 { step(&body); }
        let dive = step(&body);
        assert!(dive > 0.15 && dive < 0.65, "{visual:?} {dive}");
        body.pos_z = 1.;
        for _ in 0..8 { step(&body); }
        assert!(step(&body).abs() < dive);
    }
}

/// Drive one tracked hull through acceleration then braking and return the
/// presented pose next to the pure C++ calc of the same frozen facts.
fn tracked_hull_poses(rules: generals_sim::world_rules::MotionRules) -> Vec<(Mat4, Mat4)> {
    use crate::game_logic::{GameLogic, GameMode};
    use crate::presentation_frame::PresentationFrame;
    use game_client::physics_visual::{
        LiveClientRng, calc_physics_visual_xform, glam_yup_physics_visual_local,
    };

    let mut world = GameLogic::new();
    world.rules.motion_rules = rules;
    crate::fixture_content::admit_fixture_objects(
        &mut world,
        &[crate::fixture_content::FixtureObject::new("LoadTransferTank")
            .kind_of("VEHICLE")
            .health(100.0)],
    );
    world.start_new_game(GameMode::Shell).unwrap();
    let id = world.create_object("LoadTransferTank", Team::USA, Vec3::ZERO).unwrap();
    world.host_object_mut(id).unwrap().motion.locomotor.loco_appearance =
        crate::game_logic::LocomotorAppearance::Treads;
    let generation = world.host_object(id).unwrap().display.visual_object_generation;
    let mut drawable_loco = None;
    let mut random = game_engine::common::random_value::RandomState::default();
    let mut expected_random = random.clone();
    let mut expected_loco = PhysicsVisualLocoState::default();
    let mut expected_motion = HostPhysicsVisualState::default();
    let speeds = [0.0, 6.0, 12.0, 18.0, 24.0, 24.0, 24.0, 18.0, 12.0, 6.0, 0.0, 0.0];
    let mut poses = Vec::new();
    for speed in speeds {
        world.timing.frame += 1;
        world.host_object_mut(id).unwrap().movement.velocity = Vec3::new(speed, 0.0, 0.0);
        let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        let frozen = &frame.poses.host_physics_visuals;
        let mut sampled = frozen.objects[&id];
        assert_eq!(sampled.facts.enhanced.is_some(), rules.enhanced());
        let pose = world
            .view.draw_effects.host_physics_visuals
            .advance_native_draw(&frame, id, generation, &mut drawable_loco, &mut random, 1.0)
            .unwrap();
        expected_motion.sample_motion(id, frozen.world_epoch, frame.frame.0, &mut sampled);
        let facts = sampled.facts;
        let xform = calc_physics_visual_xform(
            facts.appearance,
            &mut expected_loco,
            &facts.params,
            &facts.body,
            &mut LiveClientRng(&mut expected_random),
        )
        .unwrap();
        poses.push((pose, glam_yup_physics_visual_local(xform)));
    }
    poses
}

#[test]
fn classic_tracked_pose_is_the_exact_cpp_calc() {
    for (pose, cpp) in tracked_hull_poses(generals_sim::world_rules::MotionRules::Classic) {
        assert_eq!(pose, cpp);
    }
}

#[test]
fn enhanced_tracked_hull_squats_on_acceleration_and_dips_on_braking() {
    let poses = tracked_hull_poses(generals_sim::world_rules::MotionRules::Enhanced);
    // Nose height of the hull's forward axis relative to the C++ pose.
    let nose = |(pose, cpp): &(Mat4, Mat4)| {
        pose.transform_vector3(Vec3::X).y - cpp.transform_vector3(Vec3::X).y
    };
    let lift = poses[1..6].iter().map(nose).fold(f32::MIN, f32::max);
    let dip = poses[7..].iter().map(nose).fold(f32::MAX, f32::min);
    assert!(lift > 0.005, "accelerating lifts the nose: {lift}");
    assert!(dip < -0.005, "braking dips the nose: {dip}");
}

#[test]
fn both_modes_share_the_contact_plane_and_only_enhanced_adds_load_sway() {
    let mut tank = test_object(1, "RoughTank");
    tank.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Treads;
    let objects = registered_physics_objects([(tank.id, tank.clone())]);
    // A rock under the front-left of the hull, flat under its center.
    let rock = |p: Vec3| Some(if p.x > 0.1 && p.z > 0.1 { 1.0 } else { 0.0 });
    let classic = super::physics_visual_host::collect_facts_with_rules(&tank, objects.read(), false, rock)
        .unwrap();
    let enhanced = super::physics_visual_host::collect_facts_with_rules(&tank, objects.read(), true, rock)
        .unwrap();
    assert_eq!(classic.enhanced, None);
    assert!(enhanced.enhanced.is_some_and(|c| c.compliance > 0.0));
    assert_eq!(classic.body, enhanced.body);
    assert_eq!(classic.support_lift, enhanced.support_lift);
}

#[test]
fn ground_vehicle_uses_axle_support_but_a_deck_ignores_the_terrain_below() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    let mut truck = test_object(1, "RoughTruck");
    truck.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::WheelsFour;
    truck.display.selection_radius = 8.;
    assert_eq!(truck.motion.pathfind_layer, PathfindLayerEnum::Ground as u8);
    let objects = registered_physics_objects([(truck.id, truck.clone())]);
    let lift = |vehicle: &Object| {
        super::physics_visual_host::collect_facts_with_rules(
            vehicle, objects.read(), true,
            |p| Some(if p.x.abs() > 1. { 0.5 } else { 0. }),
        ).unwrap().support_lift
    };
    assert_eq!(lift(&truck), 0.5);
    truck.motion.pathfind_layer = PathfindLayerEnum::Top as u8;
    assert_eq!(lift(&truck), 0.);
}
