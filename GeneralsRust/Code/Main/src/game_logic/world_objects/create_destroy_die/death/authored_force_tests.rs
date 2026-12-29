//! Source-backed OCL execution at the installed object's authored death callback.
use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::DamageHitContext;
use generals_sim::time::{LOGIC_FRAMES_PER_SECOND, LOGIC_FRAME_TIMESTEP};

/// The INI gives a per-frame impulse. The pending velocity change is in
/// world units per second and must include the wreck's actual loaded mass.
fn assert_vertical_launch(wreck: &crate::game_logic::Object, magnitude: f32) {
    let expected = magnitude / wreck.physics_get_mass();
    let actual = wreck.motion.physics.pending_velocity_change.y / LOGIC_FRAMES_PER_SECOND;
    assert!((actual - expected).abs() < 1e-5, "expected {expected}, got {actual}");
}

fn force_world(magnitude: u32, physics: bool, death: &str) -> GameLogic {
    force_world_with_kinds("VEHICLE", magnitude, physics, death)
}

fn force_world_with_kinds(kinds: &str, magnitude: u32, physics: bool, death: &str) -> GameLogic {
    force_world_with_objects(kinds, magnitude, physics, death, "")
}

fn force_world_with_objects(
    kinds: &str,
    magnitude: u32,
    physics: bool,
    death: &str,
    extra_objects: &str,
) -> GameLogic {
    let physics = if physics {
        "Behavior = PhysicsBehavior PhysicsTag\nMass = 5\nEnd\n"
    } else {
        ""
    };
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "ocl-random-force.ini".to_owned(),
        format!(
            "Object AuthoredWreck\nKindOf = {kinds}\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{physics}{death}\nEnd\n{extra_objects}"
        ),
    )]).unwrap();
    let mut world = GameLogic::new();
    world
        .admit_ocl_application_sources(&[format!(
            "ObjectCreationList WreckToss\nApplyRandomForce\nMinForceMagnitude = {magnitude}\nMaxForceMagnitude = {magnitude}\nMinForcePitch = 90\nMaxForcePitch = 90\nSpinRate = 90\nEnd\nEnd"
        )])
        .unwrap();
    world.admit_receiving_module_content(content).unwrap();
    world
}

fn kill(world: &mut GameLogic, id: ObjectId) {
    world
        .apply_owned_damage(
            id,
            1_000.0,
            None,
            DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
}

fn force_slow_death_lod_scale(world: &mut GameLogic, scale: f32) {
    use game_engine::common::ini::ini_game_lod::DynamicGameLODLevel;

    let mut lod = world.services.world_services.common().ini.game_lod.write();
    let current = lod.get_dynamic_lod_level();
    let target = if current == DynamicGameLODLevel::Low {
        DynamicGameLODLevel::High
    } else {
        DynamicGameLODLevel::Low
    };
    let index = target.to_index().unwrap();
    lod.dynamic_game_lod_info[index].slow_death_scale = scale;
    assert!(lod.set_dynamic_lod_level(target));
}

#[test]
fn authored_object_death_consumes_force_draws_on_the_receiving_world() {
    let death = "Behavior = CreateObjectDie DeathTag\nCreationList = WreckToss\nEnd";
    let mut first = force_world(50, true, death);
    let mut peer = force_world(100, true, death);
    let mut no_physics = force_world(150, false, death);
    let spawn = |world: &mut GameLogic| {
        world
            .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
            .unwrap()
    };
    let id = spawn(&mut first);
    assert_eq!(id, spawn(&mut peer));
    assert_eq!(id, spawn(&mut no_physics));

    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(first.timing.logic_random.seed_words());
    let original_peer_seed = peer.timing.logic_random.seed_words();
    let original_pose = first.objects[&id].get_transform_matrix();
    let original_velocity = first.objects[&id].movement.velocity;
    expected.next_real(0.0, std::f32::consts::TAU);
    expected.next_real(std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
    expected.next_real(50.0, 50.0);
    let spin = 90.0_f32.to_radians() * LOGIC_FRAME_TIMESTEP;
    let rates = std::array::from_fn::<_, 3, _>(|_| expected.next_real(-spin, spin));

    peer.with_own_services(|| kill(&mut first, id));
    let object = &first.objects[&id];
    assert_vertical_launch(object, 50.0);
    assert_eq!(object.get_transform_matrix(), original_pose);
    assert_eq!(object.movement.velocity, original_velocity);
    assert!((object.motion.shock.yaw_rate - rates[0]).abs() < 1e-7);
    assert!((object.motion.shock.roll_rate - rates[1]).abs() < 1e-7);
    assert!((object.motion.shock.pitch_rate - rates[2]).abs() < 1e-7);
    assert_eq!(first.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), original_peer_seed);
    assert_eq!(peer.objects[&id].motion.physics.pending_velocity_change, Vec3::ZERO);

    kill(&mut peer, id);
    let peer_object = &peer.objects[&id];
    assert_vertical_launch(peer_object, 100.0);
    let seed = no_physics.timing.logic_random.seed_words();
    kill(&mut no_physics, id);
    assert_eq!(no_physics.objects[&id].motion.physics.pending_velocity_change, Vec3::ZERO);
    assert_eq!(no_physics.timing.logic_random.seed_words(), seed);
}

#[test]
fn ordinary_slow_death_runs_initial_force_once_at_admission() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nDestructionDelay = 500\nOCL = INITIAL WreckToss\nEnd";
    let mut world = force_world(75, true, death);
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    let seed = world.timing.logic_random.seed_words();
    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(seed);
    expected.next_int(0, 9); // One applicable SlowDeath with the default weight.
    expected.next_int(0, 0); // Sink delay variance.
    expected.next_int(0, 0); // Destruction delay variance.
    expected.next_int(5, 9); // C++ midpoint bounds for a 15-frame lifetime.
    expected.next_int(0, 0); // One authored INITIAL entry.
    expected.next_real(0.0, std::f32::consts::TAU);
    let spin = 90.0_f32.to_radians() * LOGIC_FRAME_TIMESTEP;
    for _ in 0..3 {
        expected.next_real(-spin, spin);
    }

    kill(&mut world, id);
    let wreck = &world.objects[&id];
    assert!(
        wreck
            .life.slow_death
            .as_ref()
            .is_some_and(|death| death.is_active())
    );
    let accel = wreck.motion.physics.pending_velocity_change;
    assert_vertical_launch(wreck, 75.0);
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    kill(&mut world, id);
    assert_eq!(world.objects[&id].motion.physics.pending_velocity_change, accel);
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn authored_slow_death_selection_uses_clipped_overkill_and_fractional_truncation() {
    let death = r"Behavior = AIUpdateInterface Brain
End
Behavior = SlowDeathBehavior Regular
DestructionDelay = 500
End
Behavior = SlowDeathBehavior Overkill
DestructionDelay = 1000
ModifierBonusPerOverkillPercent = 100000%
End";
    // A first raw draw of 100 gives roll 1 for weights (10, 10) and
    // roll 21 for weights (10, 30). The fractional overkill truncates to zero.
    let seed = [100, 0, 0, 0, 0, 0];
    for line in include_str!("slow_death_selection.trace").lines() {
        let mut fields = line.split_ascii_whitespace();
        let damage = fields.next().unwrap().parse().unwrap();
        let total = fields.next().unwrap().parse().unwrap();
        let delay = match fields.next().unwrap() {
            "Regular" => 15,
            "Overkill" => 30,
            tag => panic!("unexpected original SlowDeath slot {tag}"),
        };
        let mut world = force_world(50, false, death);
        world.timing.frame = 41;
        let id = world
            .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
            .unwrap();
        assert!(world.objects[&id].has_ai_update_interface());
        world.timing.logic_random.set_seed_words(seed);
        world
            .apply_owned_damage(
                id,
                damage,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap();
        let mut expected = game_engine::common::random_value::RandomState::default();
        expected.set_seed_words(seed);
        expected.next_int(1, total);
        expected.next_int(0, 0);
        expected.next_int(0, 0);
        let midpoint = expected.next_int(delay * 35 / 100, delay * 65 / 100) as u32;
        let wreck = &world.objects[&id];
        assert_eq!(
            wreck.life.slow_death.as_ref().unwrap().destroy_at_frame,
            41 + delay as u32
        );
        assert_eq!(
            wreck.life.native_die_runtime.slow_death.unwrap().midpoint_frame,
            41 + midpoint
        );
        assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    }
}

#[test]
fn authored_slow_death_hulk_override_uses_fixed_offsets_and_the_receiving_world() {
    let death = r"Behavior = SlowDeathBehavior DeathTag
SinkDelay = 1000
DestructionDelay = 5000
End";
    let mut scripted = force_world_with_kinds("VEHICLE HULK", 50, false, death);
    let mut ordinary = force_world_with_kinds("VEHICLE HULK", 50, false, death);
    scripted.timing.frame = 41;
    ordinary.timing.frame = 41;
    let spawn = |world: &mut GameLogic| {
        world
            .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
            .unwrap()
    };
    let scripted_id = spawn(&mut scripted);
    let ordinary_id = spawn(&mut ordinary);
    assert_eq!(scripted_id, ordinary_id);
    assert!(scripted.objects[&scripted_id].is_kind_of(KindOf::Hulk));
    scripted.view.draw_effects.native_hulk_max_lifetime_override = 9;
    let seed = [100, 0, 0, 0, 0, 0];
    scripted.timing.logic_random.set_seed_words(seed);
    ordinary.timing.logic_random.set_seed_words(seed);
    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(seed);
    expected.next_int(1, 10);
    ordinary.with_own_services(|| kill(&mut scripted, scripted_id));
    let wreck = &scripted.objects[&scripted_id];
    let timer = wreck.life.slow_death.as_ref().unwrap();
    assert_eq!((timer.sink_at_frame, timer.destroy_at_frame), (42, 72));
    assert_eq!(
        wreck.life.native_die_runtime.slow_death.unwrap().midpoint_frame,
        57
    );
    assert_eq!(scripted.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(ordinary.timing.logic_random.seed_words(), seed);

    scripted.with_own_services(|| kill(&mut ordinary, ordinary_id));
    let timer = ordinary.objects[&ordinary_id].life.slow_death.as_ref().unwrap();
    assert_eq!((timer.sink_at_frame, timer.destroy_at_frame), (71, 191));
}

#[test]
fn authored_slow_death_fling_applies_receiving_force_in_cpp_draw_order() {
    use crate::game_logic::host_enum_table_residual::exploded_flailing_model_bit;

    let death = r"Behavior = SlowDeathBehavior DeathTag
DestructionDelay = 1000
FlingForce = 60
FlingForceVariance = 20
FlingPitch = 15
FlingPitchVariance = 20
End";
    let mut owner = force_world(50, true, death);
    let mut peer = force_world(50, false, death);
    let spawn = |world: &mut GameLogic| {
        world
            .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
            .unwrap()
    };
    let id = spawn(&mut owner);
    assert_eq!(id, spawn(&mut peer));
    let seed = game_engine::common::random_value::RandomState::default().seed_words();
    owner.timing.logic_random.set_seed_words(seed);
    peer.timing.logic_random.set_seed_words(seed);
    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(seed);
    expected.next_int(1, 10);
    expected.next_int(0, 0);
    expected.next_int(0, 0);
    expected.next_int(10, 19);
    let no_physics_seed = expected.seed_words();
    let angle = expected.next_real(-std::f32::consts::PI, std::f32::consts::PI);
    let pitch = expected.next_real(15.0_f32.to_radians(), 35.0_f32.to_radians());
    let magnitude = expected.next_real(60.0, 80.0);
    let horizontal = magnitude * pitch.cos();
    let force = Vec3::new(
        horizontal * angle.cos(),
        magnitude * pitch.sin(),
        horizontal * angle.sin(),
    );
    let initial_velocity = owner.objects[&id].movement.velocity;

    peer.with_own_services(|| kill(&mut owner, id));
    let wreck = &owner.objects[&id];
    assert!(
        (wreck.motion.physics.pending_velocity_change / LOGIC_FRAMES_PER_SECOND)
            .abs_diff_eq(force / wreck.physics_get_mass(), 1e-5)
    );
    assert_eq!(wreck.movement.velocity, initial_velocity);
    assert_eq!(wreck.get_position().y, 1.0);
    // Compare the transformed forward axis to the actual horizontal fling.
    // Testing the raw C++ yaw here would miss the X/Y/Z to X/Z/Y reflection.
    let expected_forward = Vec3::new(force.x, 0.0, force.z).normalize();
    let forward = wreck.get_transform_matrix().transform_vector3(Vec3::X);
    assert!(forward.abs_diff_eq(expected_forward, 1e-6));
    assert_eq!(wreck.motion.physics_motion.extra_bounciness, -1.0);
    assert!(wreck.motion.physics_motion.allow_to_fall && wreck.motion.shock.allow_bounce);
    assert_ne!(
        wreck.model_condition_bits & (1u128 << exploded_flailing_model_bit()),
        0
    );
    assert_eq!(owner.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), seed);

    kill(&mut peer, id);
    let wreck = &peer.objects[&id];
    assert_eq!(wreck.get_position(), Vec3::ZERO);
    assert_eq!(wreck.motion.physics.pending_velocity_change, Vec3::ZERO);
    assert_eq!(wreck.movement.velocity, initial_velocity);
    assert_eq!(peer.timing.logic_random.seed_words(), no_physics_seed);
}

#[test]
fn authored_slow_death_fling_lift_adds_one_unit_to_current_altitude() {
    let death = r"Behavior = SlowDeathBehavior DeathTag
DestructionDelay = 1000
FlingForce = 8
FlingPitch = 30
End";
    let mut world = force_world(50, true, death);
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    let frame = world.timing.frame;
    assert!(world.set_owned_object_position_with_effects(
        id,
        Vec3::new(0.0, 0.25, 0.0),
        frame,
        &mut Default::default(),
    ));

    kill(&mut world, id);
    // SlowDeathBehavior.cpp:266-274 tests altitude<1 but then executes
    // pos.z += 1.0; it does not clamp the object to altitude exactly one.
    assert_eq!(world.objects[&id].get_position().y, 1.25);
}

#[test]
fn authored_slow_death_sink_updates_the_world_pose_on_the_deadline() {
    let death = r"Behavior = SlowDeathBehavior DeathTag
SinkDelay = 100
SinkRate = 30
DestructionDelay = 1000
DestructionAltitude = -0.1
End";
    let mut world = force_world(50, true, death);
    world.timing.frame = 41;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut world, id);
    world.timing.frame = 43;
    world
        .tick_authored_slow_death_base(id, &mut Default::default())
        .unwrap();
    assert_eq!(world.objects[&id].get_position(), Vec3::ZERO);
    world.timing.frame = 44;
    world
        .tick_authored_slow_death_base(id, &mut Default::default())
        .unwrap();
    let wreck = &world.objects[&id];
    assert_eq!(wreck.get_position(), -Vec3::Y);
    assert!(wreck.status.disabled.held);
    assert_eq!(wreck.life.slow_death.as_ref().unwrap().sink_offset, 0.0);
}

#[test]
fn authored_slow_death_scales_begin_deadlines_by_receiving_lod() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nSinkDelay = 500\nSinkRate = 1\nDestructionDelay = 1000\nEnd";
    let mut world = force_world(50, false, death);
    force_slow_death_lod_scale(&mut world, 0.5);
    world.timing.frame = 40;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();

    kill(&mut world, id);

    let wreck = &world.objects[&id];
    let timer = wreck.life.slow_death.as_ref().unwrap();
    assert_eq!(timer.sink_at_frame, 47); // 40 + trunc(0.5 * 15)
    assert_eq!(timer.destroy_at_frame, 55); // 40 + trunc(0.5 * 30)
    assert_eq!(timer.accelerated_time_scale, 0.5);
    let midpoint = wreck.life.native_die_runtime.slow_death.unwrap().midpoint_frame;
    assert!((45..=49).contains(&midpoint));
}

#[test]
fn authored_slow_death_scale_zero_skips_lod_effects_free_death_before_clocks() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nSinkDelay = 500\nDestructionDelay = 1000\nFX = INITIAL MissingFx\nEnd";
    let mut world = force_world(50, false, death);
    force_slow_death_lod_scale(&mut world, 0.0);
    world.timing.frame = 40;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();

    kill(&mut world, id);

    let wreck = &world.objects[&id];
    assert!(wreck.life.slow_death.is_none());
    assert!(wreck.life.native_die_runtime.slow_death.is_none());
    assert!(world.objects_to_destroy.iter().any(|event| event.id == id));
}

#[test]
fn authored_slow_death_scale_zero_keeps_non_lod_effects_on_zero_clock() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nDestructionDelay = 1000\nOCL = INITIAL WreckToss\nEnd";
    let mut world = force_world(50, false, death);
    force_slow_death_lod_scale(&mut world, 0.0);
    world.timing.frame = 40;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();

    kill(&mut world, id);

    let wreck = &world.objects[&id];
    let timer = wreck.life.slow_death.as_ref().unwrap();
    assert_eq!(timer.destroy_at_frame, 40);
    assert_eq!(timer.accelerated_time_scale, 0.0);
    assert!(!world.objects_to_destroy.iter().any(|event| event.id == id));
    assert!(
        world
            .tick_authored_slow_death_base(id, &mut Default::default())
            .unwrap()
    );
    assert!(world.objects_to_destroy.iter().any(|event| event.id == id));
}

#[test]
fn authored_slow_death_update_acceleration_scales_absolute_frames_once() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nSinkDelay = 500\nSinkRate = 1\nDestructionDelay = 1000\nEnd";
    let mut world = force_world(50, false, death);
    world.timing.frame = 40;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut world, id);
    let (sink, midpoint, destruction) = {
        let wreck = &world.objects[&id];
        (
            wreck.life.slow_death.as_ref().unwrap().sink_at_frame,
            wreck.life.native_die_runtime.slow_death.unwrap().midpoint_frame,
            wreck.life.slow_death.as_ref().unwrap().destroy_at_frame,
        )
    };
    assert_eq!((sink, destruction), (55, 70));

    force_slow_death_lod_scale(&mut world, 0.5);
    world.timing.frame = 41;
    assert!(
        world
            .tick_authored_slow_death_base(id, &mut Default::default())
            .unwrap()
    );

    let wreck = &world.objects[&id];
    let timer = wreck.life.slow_death.as_ref().unwrap();
    assert_eq!(timer.sink_at_frame, (sink as f32 * 0.5) as u32);
    assert_eq!(
        wreck.life.native_die_runtime.slow_death.unwrap().midpoint_frame,
        (midpoint as f32 * 0.5) as u32
    );
    assert_eq!(timer.destroy_at_frame, (destruction as f32 * 0.5) as u32);
    assert_eq!(timer.accelerated_time_scale, 0.5);
    assert!(world.objects_to_destroy.iter().any(|event| event.id == id));
}

const SINKING_VISUAL_DEATH: &str = r"Shadow = SHADOW_DECAL
ShadowTexture = ShadowInfantry
Draw = W3DModelDraw UnitDraw
 DefaultConditionState
  Model = TestInfantry
 End
End
Behavior = SlowDeathBehavior DeathTag
 SinkDelay = 3000
 SinkRate = 1
 DestructionDelay = 5000
End";

fn sinking_decal_world(kinds: &str, definition: &str) -> (GameLogic, ObjectId) {
    use crate::game_logic::host_battlemaster::TERRAIN_DECAL_CRATE;

    let mut world = force_world_with_kinds(kinds, 50, false, definition);
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    let object = world.objects.get_mut(&id).unwrap();
    object.set_terrain_decal(TERRAIN_DECAL_CRATE);
    object.set_terrain_decal_size(4.0, 4.0);
    object.set_terrain_decal_fade_target(1.0, 0.25);
    for _ in 0..4 {
        world.update();
    }
    assert_eq!(world.objects[&id].display.appearance.terrain_decal.opacity, 1.0);
    (world, id)
}

fn observe_sinking_visuals(world: &mut GameLogic, id: ObjectId) -> String {
    use crate::presentation_frame::{PresentationFrame, live_terrain_decal_specs};

    let frame = PresentationFrame::try_build_from_logic(world, 0).unwrap();
    let object = frame.objects.iter().find(|object| object.id == id).unwrap();
    let rendered = live_terrain_decal_specs(&frame.objects, frame.local.team)
        .into_iter()
        .find(|item| item.object_id == id)
        .map_or(0.0, |item| item.opacity);
    assert_eq!(object.visual.decal.opacity, rendered);
    let state = &world.objects[&id];
    format!(
        "{} {:.3} {:.3} {:.3}",
        u8::from(object.visual.shadow.enabled),
        rendered,
        state.display.appearance.terrain_decal.opacity,
        state.display.appearance.terrain_decal.fade_rate,
    )
}

#[test]
fn a_dead_mans_ground_decal_fades_the_same_after_loading() {
    use crate::save_load::snapshot::SnapshotBuilder;

    let (mut owner, id) = sinking_decal_world("INFANTRY", SINKING_VISUAL_DEATH);
    let (mut peer, peer_id) = sinking_decal_world("INFANTRY", SINKING_VISUAL_DEATH);
    assert_eq!(id, peer_id);
    let before = observe_sinking_visuals(&mut owner, id);
    peer.with_own_services(|| kill(&mut owner, id));
    assert_eq!(observe_sinking_visuals(&mut peer, id), before);
    owner.update();

    let snapshot = SnapshotBuilder::new().create_world_snapshot(&owner).unwrap();
    let mut restored = force_world_with_kinds("INFANTRY", 50, false, SINKING_VISUAL_DEATH);
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let mut last = owner.objects[&id].display.appearance.terrain_decal.opacity;
    for _ in 0..6 {
        owner.update();
        restored.update();
        assert_eq!(
            observe_sinking_visuals(&mut owner, id),
            observe_sinking_visuals(&mut restored, id)
        );
        let opacity = owner.objects[&id].display.appearance.terrain_decal.opacity;
        assert!(opacity < last || opacity == 0.0, "{opacity} after {last}");
        last = opacity;
    }
    assert_eq!(last, 0.0, "the decal is gone");
    assert_eq!(observe_sinking_visuals(&mut peer, id), before);
}

#[test]
fn authored_slow_death_leaves_same_target_decal_fade_rate_intact() {
    let mut trace = include_str!("slow_death_visuals.trace").lines().rev();
    let (mut world, id) = sinking_decal_world("INFANTRY", SINKING_VISUAL_DEATH);
    // This C++ trace includes the Classic shadow bit. Enhanced keeps the
    // caster attached to the body, tested separately through retirement.
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    world
        .objects
        .get_mut(&id)
        .unwrap()
        .set_terrain_decal_fade_target(0.0, -0.125);
    kill(&mut world, id);
    assert_eq!(
        observe_sinking_visuals(&mut world, id),
        trace.next().unwrap()
    );

    let death = SINKING_VISUAL_DEATH.replace("SinkRate = 1", "SinkRate = 0");
    let (mut zero_sink, id) = sinking_decal_world("INFANTRY", &death);
    zero_sink.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    kill(&mut zero_sink, id);
    assert_eq!(
        observe_sinking_visuals(&mut zero_sink, id),
        trace.next().unwrap()
    );
}

#[test]
fn authored_slow_death_flight_continues_through_save_and_first_landing() {
    use crate::game_logic::native_die_definition::SlowDeathFlight;
    use crate::save_load::snapshot::SnapshotBuilder;

    let death = r"Behavior = SlowDeathBehavior DeathTag
SinkDelay = 500
DestructionDelay = 1000
FlingForce = 8
FlingPitch = 30
End";
    let mut source = force_world(50, true, death);
    let mut restored = force_world(50, true, death);
    source.timing.frame = 41;
    let id = source
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut source, id);
    let read = |world: &GameLogic| {
        let wreck = &world.objects[&id];
        let timer = wreck.life.slow_death.as_ref().unwrap();
        let receipt = wreck.life.native_die_runtime.slow_death.unwrap();
        (
            timer.sink_at_frame,
            receipt.midpoint_frame,
            timer.destroy_at_frame,
            receipt.flight,
        )
    };
    let (sink, midpoint, destruction, flight) = read(&source);
    assert_eq!(flight, SlowDeathFlight::Flailing);
    let check_trace = |world: &GameLogic, expected: &str| {
        let (current_sink, current_midpoint, current_destruction, flight) = read(world);
        let model = match flight {
            SlowDeathFlight::Flailing => "flailing",
            SlowDeathFlight::Bouncing => "bouncing",
            phase => panic!("unexpected flight phase {phase:?}"),
        };
        assert_eq!(
            format!(
                "{} {} {} {model}",
                current_sink - sink,
                current_midpoint - midpoint,
                current_destruction - destruction
            ),
            expected,
        );
    };
    let mut trace = include_str!("slow_death_flight.trace").lines();
    let flying = trace.next().unwrap();
    let landing = trace.next().unwrap();
    let settled = trace.next().unwrap();
    source.timing.frame = 42;
    source
        .tick_authored_slow_death_base(id, &mut Default::default())
        .unwrap();
    check_trace(&source, flying);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(read(&source), read(&restored));
    assert_eq!(
        source.objects[&id].motion.physics.pending_velocity_change,
        restored.objects[&id].motion.physics.pending_velocity_change
    );
    assert_eq!(
        source.objects[&id].get_transform_matrix(),
        restored.objects[&id].get_transform_matrix()
    );
    let check_model = |world: &GameLogic, active: u32, inactive: u32| {
        let bits = world.objects[&id].model_condition_bits;
        assert_ne!(bits & (1u128 << active), 0);
        assert_eq!(bits & (1u128 << inactive), 0);
    };
    use crate::game_logic::host_enum_table_residual::{
        exploded_bouncing_model_bit, exploded_flailing_model_bit,
    };
    check_model(
        &restored,
        exploded_flailing_model_bit(),
        exploded_bouncing_model_bit(),
    );
    for world in [&mut restored, &mut source] {
        world.timing.frame = 43;
        assert!(world.set_owned_object_position_with_effects(
            id,
            Vec3::ZERO,
            world.timing.frame,
            &mut Default::default(),
        ));
        world
            .tick_authored_slow_death_base(id, &mut Default::default())
            .unwrap();
        check_trace(world, landing);
        check_model(
            world,
            exploded_bouncing_model_bit(),
            exploded_flailing_model_bit(),
        );
        world.timing.frame = 44;
        world
            .tick_authored_slow_death_base(id, &mut Default::default())
            .unwrap();
        check_trace(world, settled);
    }
    assert_eq!(
        source.timing.logic_random.seed_words(),
        restored.timing.logic_random.seed_words()
    );
}

#[test]
fn authored_slow_death_shrub_contact_on_landing_runs_before_retirement() {
    use crate::game_logic::native_die_definition::SlowDeathFlight;
    use game_engine::common::bit_flags::ModelConditionFlags as M;

    let death = r"Behavior = SlowDeathBehavior DeathTag
SinkDelay = 500
SinkRate = 30
DestructionDelay = 1000
FlingForce = 8
FlingPitch = 30
End";
    let shrub = r"Object FlingFixtureShrub
KindOf = SHRUBBERY IMMOBILE
Body = ActiveBody TreeBody
MaxHealth = 100
InitialHealth = 100
End
End";
    let mut world = force_world_with_objects("VEHICLE", 50, true, death, shrub);
    let tree = world
        .create_object("FlingFixtureShrub", Team::Neutral, Vec3::Z)
        .unwrap();
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut world, id);
    world.timing.frame += 1;
    assert!(world.set_owned_object_position_with_effects(
        id,
        Vec3::ZERO,
        world.timing.frame,
        &mut Default::default(),
    ));
    world.objects.get_mut(&id).unwrap().motion.collision.collision_interaction.last_collidee = Some(tree);
    assert!(
        world
            .tick_authored_slow_death_base(id, &mut Default::default())
            .unwrap()
    );
    let wreck = &world.objects[&id];
    assert_eq!(
        wreck.life.native_die_runtime.slow_death.unwrap().flight,
        SlowDeathFlight::LandedInTree
    );
    assert_eq!(
        wreck.model_condition_bits
            & ((1u128 << M::EXPLODED_FLAILING) | (1u128 << M::EXPLODED_BOUNCING)),
        0,
    );
    assert_ne!(wreck.model_condition_bits & (1u128 << M::PARACHUTING), 0);
    let retired = world
        .pending_object_removal_snapshot()
        .iter()
        .any(|event| event.id == id);
    assert_eq!(
        format!(
            "{:.0} parachuting {} {}",
            wreck.get_position().y,
            u8::from(wreck.status.disabled.held),
            u8::from(retired)
        ),
        include_str!("slow_death_flight.trace")
            .lines()
            .nth(3)
            .unwrap(),
    );
}

#[test]
fn location_ocl_with_owner_id_never_draws_object_force() {
    let mut world = force_world(75, true, "");
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    let seed = world.timing.logic_random.seed_words();
    world
        .execute_parsed_weapon_ocl_at(
            "WreckToss",
            Some(id),
            Team::GLA,
            crate::game_logic::VeterancyLevel::Rookie,
            0.0,
            Vec3::ZERO,
            Vec3::X,
        )
        .unwrap();
    assert_eq!(world.objects[&id].motion.physics.pending_velocity_change, Vec3::ZERO);
    assert_eq!(world.timing.logic_random.seed_words(), seed);
}

#[test]
fn authored_jet_deck_death_executes_ground_ocl_before_removal() {
    let death = r"Behavior = JetSlowDeathBehavior DeathTag
 DeathTypes = NONE +CRUSHED
 OCLOnGroundDeath = WreckToss
End";
    let mut world = force_world_with_kinds("VEHICLE AIRCRAFT", 50, true, death);
    world.timing.frame = 41;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::Y * 25.0)
        .unwrap();
    world
        .objects
        .get_mut(&id)
        .unwrap()
        .status
        .deck_height_offset = true;
    kill(&mut world, id);
    let wreck = &world.objects[&id];
    assert_vertical_launch(wreck, 50.0);
    assert!(!wreck.status.deck_height_offset);
    assert!(wreck.life.slow_death.is_none());
    assert!(
        world
            .pending_object_removal_snapshot()
            .iter()
            .any(|event| event.id == id)
    );
}

#[test]
fn authored_jet_air_death_runs_base_and_derived_initial_ocls() {
    let death = r"Behavior = AIUpdateInterface Brain
End
Behavior = JetSlowDeathBehavior DeathTag
 DestructionDelay = 10000
 OCL = INITIAL WreckToss
 OCLInitialDeath = WreckToss
 RollRate = 0.125
 RollRateDelta = 50%
 PitchRate = 0.375
 FallHowFast = 110%
End";
    let mut world = force_world_with_kinds("VEHICLE AIRCRAFT", 50, true, death);
    let mut map = game_engine::map_data::MapData::new();
    map.width = 8;
    map.height = 8;
    map.heightmap = vec![0; 64];
    map.boundaries = vec![glam::IVec2::new(8, 8)];
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .try_load_map_geometry(map)
        .unwrap();
    world.timing.frame = 41;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::Y * 25.0)
        .unwrap();
    // A cached support plane at the plane's altitude must not look like
    // ground contact to a jet whose deck offset is clear.
    world.objects.get_mut(&id).unwrap().motion.surface.ground_height = 25.0;
    let seed = world.timing.logic_random.seed_words();
    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(seed);
    expected.next_int(1, 10);
    expected.next_int(0, 0);
    expected.next_int(0, 0);
    expected.next_int(105, 195);
    expected.next_int(0, 0);
    let spin = 90.0_f32.to_radians() * LOGIC_FRAME_TIMESTEP;
    for _ in 0..2 {
        expected.next_real(0.0, std::f32::consts::TAU);
        for _ in 0..3 {
            expected.next_real(-spin, spin);
        }
    }
    kill(&mut world, id);
    let wreck = &world.objects[&id];
    assert_vertical_launch(wreck, 100.0);
    let jet = wreck.life.demise.jet_slow_death.as_ref().unwrap();
    assert_eq!(jet.death_frame, 41);
    assert_eq!(jet.roll_rate, 0.125);
    assert_eq!(jet.roll_rate_delta, 0.5);
    assert_eq!(wreck.life.slow_death.as_ref().unwrap().destroy_at_frame, 341);
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn authored_jet_same_frame_contact_and_secondary_match_original_after_restore() {
    let death = r"Behavior = AIUpdateInterface Brain
End
Behavior = JetSlowDeathBehavior DeathTag
 DestructionDelay = 133
 OCL = INITIAL BaseInitial
 OCL = FINAL BaseFinal
 OCLInitialDeath = JetInitial
 OCLHitGround = JetContact
 OCLSecondary = JetSecondary
 OCLFinalBlowUp = JetFinal
 RollRate = 0.125
 RollRateDelta = 50%
 PitchRate = 0.375
 DelaySecondaryFromInitialDeath = 100
 DelayFinalBlowUpFromHitGround = 0
End";
    let markers = [
        "BaseInitial",
        "JetInitial",
        "JetContact",
        "JetSecondary",
        "BaseFinal",
        "JetFinal",
    ];
    let fixture = || {
        let objects = markers
            .iter()
            .map(|name| format!("Object {name}\nKindOf = IMMOBILE\nEnd\n"))
            .collect::<String>();
        let mut world = force_world_with_objects("VEHICLE AIRCRAFT", 50, true, death, &objects);
        let ocls = markers.map(|name| {
            format!(
                "ObjectCreationList {name}\nCreateObject\nObjectNames = {name}\nCount = 1\nEnd\nEnd"
            )
        });
        world.apply_receiving_ocl_overrides(&ocls).unwrap();
        world
    };
    let mut source = fixture();
    source.timing.frame = 41;
    let id = source
        .create_object("AuthoredWreck", Team::GLA, Vec3::Y * 25.0)
        .unwrap();
    let tick = |world: &mut GameLogic, frame| {
        world.timing.frame = frame;
        world
            .update_ai_with_effects(&[id], LOGIC_FRAME_TIMESTEP, &mut Default::default())
            .unwrap();
    };
    let read = |world: &GameLogic| {
        let mut created: Vec<_> = world
            .objects
            .registered()
            .filter_map(|(id, object)| {
                let name = object.identity.template_name.as_str();
                markers.contains(&name).then(|| (id.0, name.to_owned()))
            })
            .collect();
        // This registry iterates in update order. Allocation IDs reflect the
        // synchronous creation order observed by the original callback probe.
        created.sort_unstable_by_key(|(id, _)| *id);
        created
            .into_iter()
            .map(|(_, name)| name)
            .collect::<Vec<_>>()
    };

    kill(&mut source, id);
    assert_eq!(read(&source).len(), 2);
    assert_eq!(
        source.objects[&id]
            .life.slow_death
            .as_ref()
            .unwrap()
            .destroy_at_frame,
        45
    );
    tick(&mut source, 42);
    let builder = crate::save_load::SnapshotBuilder::new();
    let state = source.objects.get_mut(&id).unwrap().life.demise.jet_slow_death.take();
    let error = builder.create_world_snapshot(&source).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("selected slot and Jet continuation disagree")
    );
    source.objects.get_mut(&id).unwrap().life.demise.jet_slow_death = state;
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = fixture();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();

    for world in [&mut source, &mut restored] {
        tick(world, 43);
        let initial = read(world);
        assert_eq!(initial.len(), 2);
        assert_eq!(world.objects[&id].motion.shock.roll_rate, 0.0625);
        assert!(world.set_owned_object_position_with_effects(
            id,
            Vec3::ZERO,
            44,
            &mut Default::default(),
        ));
        tick(world, 44);
        let object = &world.objects[&id];
        let jet = object.life.demise.jet_slow_death.as_ref().unwrap();
        assert_eq!(jet.hit_ground_frame, 44);
        assert_eq!(jet.death_frame, 0);
        assert_eq!(object.motion.shock.pitch_rate, 0.375);
        assert!(
            !world
                .pending_object_removal_snapshot()
                .iter()
                .any(|event| event.id == id)
        );

        let contact = read(world);
        tick(world, 45);
        assert!(
            world
                .pending_object_removal_snapshot()
                .iter()
                .any(|event| event.id == id)
        );
        let final_effects = read(world);
        let trace = [
            (41, &initial[..]),
            (44, &contact[initial.len()..]),
            (45, &final_effects[contact.len()..]),
        ]
        .into_iter()
        .flat_map(|(frame, effects)| effects.iter().map(move |name| format!("{frame} {name}")))
        .collect::<Vec<_>>()
        .join("\n");
        assert_eq!(trace, include_str!("jet_slow_death_order.trace").trim_end());
        tick(world, 46);
        assert_eq!(read(world).len(), 6);
    }
    assert_eq!(
        source.timing.logic_random.seed_words(),
        restored.timing.logic_random.seed_words()
    );
}

#[test]
fn legacy_air_death_name_does_not_supply_an_unauthored_force() {
    let mut world = GameLogic::new();
    let name = "GLAVehicleTechnicalAirDeath";
    let mut template = crate::game_logic::ThingTemplate::new(name);
    template
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(100.0);
    world.definitions.templates.insert(name.into(), template);
    let id = world.create_object(name, Team::GLA, Vec3::Y).unwrap();
    let velocity = world.objects[&id].movement.velocity;
    kill(&mut world, id);
    assert_eq!(world.objects[&id].movement.velocity, velocity);
    assert_eq!(world.objects[&id].motion.physics.pending_velocity_change, Vec3::ZERO);
}

#[test]
fn same_frame_slow_death_runs_midpoint_then_final_before_retirement() {
    let death = "Behavior = SlowDeathBehavior DeathTag\nDestructionDelay = 0\nOCL = MIDPOINT WreckToss\nOCL = FINAL FinalToss\nEnd";
    let mut world = force_world(50, true, death);
    world.apply_receiving_ocl_overrides(&[
        "ObjectCreationList FinalToss\nApplyRandomForce\nMinForceMagnitude = 50\nMaxForceMagnitude = 50\nMinForcePitch = 90\nMaxForcePitch = 90\nSpinRate = 0\nEnd\nEnd".into(),
    ]).unwrap();
    world.timing.frame = 41;
    let id = world
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut world, id);
    assert_eq!(world.objects[&id].motion.physics.pending_velocity_change, Vec3::ZERO);
    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.set_seed_words(world.timing.logic_random.seed_words());
    let mut expected_force = 0.0;
    let mut expected_spin = [0.0; 3];
    let mut expected_retirement = false;
    for action in include_str!("slow_death_same_frame.trace").lines() {
        match action {
            "draw" => {
                expected.next_int(0, 0);
            }
            "ocl WreckToss" | "ocl FinalToss" => {
                expected_force += 50.0;
                expected.next_real(0.0, std::f32::consts::TAU);
                let spin = if action == "ocl WreckToss" {
                    90.0_f32.to_radians() * LOGIC_FRAME_TIMESTEP
                } else {
                    0.0
                };
                expected_spin = std::array::from_fn(|_| expected.next_real(-spin, spin));
            }
            "retire" => expected_retirement = true,
            _ => panic!("unexpected original SlowDeath action: {action}"),
        }
    }
    world.update_ai(&[id], LOGIC_FRAME_TIMESTEP).unwrap();
    let wreck = &world.objects[&id];
    assert_vertical_launch(wreck, expected_force);
    assert_eq!(
        [
            wreck.motion.shock.yaw_rate,
            wreck.motion.shock.roll_rate,
            wreck.motion.shock.pitch_rate
        ],
        expected_spin
    );
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(
        world
            .pending_object_removal_snapshot()
            .iter()
            .any(|record| record.id == id),
        expected_retirement,
    );
}

#[test]
fn saved_slow_death_resumes_selected_clock_without_replaying_midpoint() {
    use crate::save_load::snapshot::SnapshotBuilder;

    let death = "Behavior = SlowDeathBehavior DeathTag\nDestructionDelay = 1000\nOCL = MIDPOINT WreckToss\nOCL = FINAL WreckToss\nEnd";
    let mut source = force_world(50, true, death);
    source.timing.frame = 41;
    let id = source
        .create_object("AuthoredWreck", Team::GLA, Vec3::ZERO)
        .unwrap();
    kill(&mut source, id);
    let receipt = source.objects[&id].life.native_die_runtime.slow_death.unwrap();
    assert!((51..=60).contains(&receipt.midpoint_frame));
    source.timing.frame = receipt.midpoint_frame;
    source.update_ai(&[id], LOGIC_FRAME_TIMESTEP).unwrap();
    let timer = source.objects[&id].life.slow_death.as_ref().unwrap();
    assert!(timer.midpoint_played);
    let final_frame = timer.destroy_at_frame;
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = force_world(50, true, death);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.objects[&id].life.native_die_runtime.slow_death,
        Some(receipt)
    );
    let post_midpoint = restored.timing.logic_random.seed_words();
    let saved_accel = restored.objects[&id].motion.physics.pending_velocity_change;
    restored.update_ai(&[id], LOGIC_FRAME_TIMESTEP).unwrap();
    assert_eq!(restored.timing.logic_random.seed_words(), post_midpoint);
    assert_eq!(restored.objects[&id].motion.physics.pending_velocity_change, saved_accel);
    for world in [&mut restored, &mut source] {
        world.timing.frame = final_frame;
        world.update_ai(&[id], LOGIC_FRAME_TIMESTEP).unwrap();
        assert!(
            world
                .pending_object_removal_snapshot()
                .iter()
                .any(|record| record.id == id)
        );
    }
    assert_eq!(
        restored.timing.logic_random.seed_words(),
        source.timing.logic_random.seed_words()
    );
}

#[test]
fn authored_helicopter_keeps_blade_and_contact_callbacks_on_the_same_tick_after_restore() {
    struct RotorBones;
    impl crate::assets::pristine_bones::PristineBoneAssets for RotorBones {
        fn pristine_bones_for_draws(
            &self,
            _: &crate::assets::pristine_bones::PristineBoneSource<'_>,
            name: &str,
            _: i32,
            _: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            assert_eq!(name, "Blade");
            Ok(vec![glam::Mat4::from_translation(Vec3::new(2., 3., 4.))])
        }
    }
    let death = r"Draw = W3DModelDraw DrawTag
 DefaultConditionState
  Model = CrashRotor
 End
End
Behavior = AIUpdateInterface Brain
End
Behavior = HelicopterSlowDeathBehavior DeathTag
 DestructionDelay = 133
 OCL = INITIAL HeliBaseInitial
 OCL = FINAL HeliBaseFinal
 MinBladeFlyOffDelay = 91
 MaxBladeFlyOffDelay = 91
 BladeBoneName = Blade
 AttachParticle = HeliCrashSmoke
 AttachParticleLoc = X:1 Y:0 Z:0
 OCLBlade = HeliBlade
 OCLEjectPilot = HeliPilot
 OCLHitGround = HeliContact
 OCLFinalBlowUp = HeliFinal
 DelayFromGroundToFinalDeath = 50
 SpiralOrbitForwardSpeed = 60
 SpiralOrbitTurnRate = 2700
 SpiralOrbitForwardSpeedDamping = 0.5
 MinSelfSpin = 429.71835
 MaxSelfSpin = 1289.155
 SelfSpinUpdateDelay = 50
 SelfSpinUpdateAmount = 1718.8734
 FallHowFast = 125%
 FinalRubbleObject = HeliRubble
End";
    let names = [
        "HeliBaseInitial",
        "HeliBaseFinal",
        "HeliBlade",
        "HeliPilot",
        "HeliContact",
        "HeliFinal",
        "HeliRubble",
    ];
    let fixture = || {
        let definitions = names.map(|name| {
            let physics = if name == "HeliBlade" {
                "Behavior = PhysicsBehavior BladePhysics\nMass = 2\nEnd\n"
            } else {
                ""
            };
            format!("Object {name}\nKindOf = IMMOBILE\n{physics}End\n")
        });
        let mut world =
            force_world_with_objects("VEHICLE AIRCRAFT", 50, true, death, &definitions.join(""));
        let lists = names.map(|name| {
            let launch = if name == "HeliBlade" {
                "Disposition = SEND_IT_FLYING\nDispositionIntensity = 1\nSpinRate = 50\nOffset = X:1 Y:2 Z:3\n"
            } else {
                ""
            };
            format!("ObjectCreationList {name}\nCreateObject\nObjectNames = {name}\nCount = 1\n{launch}End\nEnd")
        });
        world.apply_receiving_ocl_overrides(&lists).unwrap();
        world
    };
    let read = |world: &GameLogic| {
        let mut spawned: Vec<_> = world
            .objects
            .registered()
            .filter_map(|(id, object)| {
                let name = object.identity.template_name.as_str();
                names.contains(&name).then_some((id.0, name))
            })
            .collect();
        spawned.sort_unstable_by_key(|(id, _)| *id);
        spawned
            .into_iter()
            .map(|(_, name)| name.to_owned())
            .collect::<Vec<_>>()
    };
    let stamp_bridge = |world: &mut GameLogic| {
        let owner = world.services.world_services.terrain();
        let terrain = owner.read().unwrap();
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            world.scenario.map_load.map_loaded,
            world.battle.terrain.as_ref(),
            &world.pathfinding_system.grid,
        );
        world.pathfinding_system.grid.stamp_bridge_deck(
            Vec3::new(5., 8., 5.),
            Vec3::new(35., 8., 5.),
            Vec3::new(5., 8., 35.),
            Vec3::new(35., 8., 35.),
            false,
            &ground,
        );
        world
            .pathfinding_system
            .grid
            .first_bridge_layer_id()
            .unwrap()
    };
    let mut source = fixture();
    let source_bridge = stamp_bridge(&mut source);
    source.timing.frame = 41;
    let id = source
        .create_object("AuthoredWreck", Team::GLA, Vec3::new(10., 25., 20.))
        .unwrap();
    source.objects.get_mut(&id).unwrap().veterancy.experience.level =
        crate::game_logic::VeterancyLevel::Veteran;
    kill(&mut source, id);
    assert_eq!(read(&source), ["HeliBaseInitial"]);
    let tick = |world: &mut GameLogic, frame| {
        world.timing.frame = frame;
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(&RotorBones),
            ..Default::default()
        };
        world
            .update_ai_with_effects(&[id], LOGIC_FRAME_TIMESTEP, &mut effects)
            .unwrap();
    };
    tick(&mut source, 42);
    let check_heading = |world: &GameLogic, angle: f32| {
        let x_axis = world.objects[&id].get_transform_matrix().x_axis;
        assert!((x_axis.z.atan2(x_axis.x) - angle).abs() < 1e-5);
    };
    check_heading(&source, 0.25);
    let builder = crate::save_load::SnapshotBuilder::new();
    let bytes =
        generals_save::codec::encode(&builder.create_world_snapshot(&source).unwrap()).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = fixture();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();

    let restored_bridge = stamp_bridge(&mut restored);
    for (world, bridge) in [
        (&mut source, source_bridge),
        (&mut restored, restored_bridge),
    ] {
        let contact = Vec3::new(10., 8.5, 20.);
        assert!(world.set_owned_object_position_with_effects(
            id,
            contact,
            43,
            &mut Default::default()
        ));
        tick(world, 43);
        assert_eq!(
            read(world),
            ["HeliBaseInitial", "HeliBlade", "HeliPilot", "HeliContact"]
        );
        assert_eq!(world.objects[&id].motion.pathfind_layer, bridge);
        let blade = world
            .objects
            .registered()
            .find_map(|(_, object)| (object.identity.template_name == "HeliBlade").then_some(object))
            .unwrap();
        let mut blade_position = include_str!("helicopter_slow_death.trace")
            .lines()
            .find_map(|line| line.strip_prefix("43 HeliBlade "))
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse::<f32>().unwrap());
        let x = blade_position.next().unwrap();
        let z = blade_position.next().unwrap();
        let y = blade_position.next().unwrap();
        assert_ne!(blade.motion.physics.pending_velocity_change, Vec3::ZERO);
        assert_eq!(blade.get_orientation(), 0.0);
        assert!((blade.get_position() - Vec3::new(x, y, z)).length() < 0.001);
        check_heading(world, 1.0);
        world.sync_live_state_particles(&mut ());
        let smoke = world
            .weapons.combat_particles
            .systems_of_kind(crate::game_logic::combat_particles::CombatParticleKind::DeathSmoke)
            .into_iter()
            .find(|smoke| smoke.active && smoke.template_name == "HeliCrashSmoke")
            .expect("crash smoke must outlive draw-bone reconciliation and save/load");
        assert_eq!(
            smoke.position,
            world.objects[&id]
                .get_transform_matrix()
                .transform_point3(Vec3::X)
        );
        assert_eq!(world.objects[&id].get_position(), contact);
        assert!(world.objects[&id].status.disabled.held);
        assert_ne!(
            world.objects[&id].model_condition_bits
                & (1 << crate::game_logic::host_enum_table_residual::special_damaged_model_bit()),
            0
        );
        tick(world, 44);
        assert_eq!(
            read(world).len(),
            4,
            "the final delay uses strict greater-than"
        );
        tick(world, 45);
        let cpp_order = include_str!("helicopter_slow_death.trace")
            .lines()
            .filter_map(|row| row.split_whitespace().nth(1))
            .filter(|name| names.contains(name))
            .collect::<Vec<_>>();
        assert_eq!(read(world), cpp_order);
        let rubble = world
            .objects
            .registered()
            .find_map(|(_, object)| (object.identity.template_name == "HeliRubble").then_some(object))
            .unwrap();
        assert_eq!(
            rubble.get_transform_matrix(),
            world.objects[&id].get_transform_matrix()
        );
        assert!(
            world
                .pending_object_removal_snapshot()
                .iter()
                .any(|event| event.id == id)
        );
    }
    assert_eq!(
        source.timing.logic_random.seed_words(),
        restored.timing.logic_random.seed_words()
    );
}

#[test]
fn enhanced_slow_death_leaves_a_body_that_never_sinks_or_fades() {
    let (mut world, id) = sinking_decal_world("INFANTRY", SINKING_VISUAL_DEATH);
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    kill(&mut world, id);
    let start = world.objects[&id].get_position();
    let end = world.objects[&id].life.slow_death.as_ref().unwrap().destroy_at_frame;
    // Long enough for the fall to end and the scenery to take him over.
    assert!((240..=330).contains(&(end - world.timing.frame)));
    while world.timing.frame < end - 1 {
        world.update();
        let body = &world.objects[&id];
        assert_eq!(body.get_position(), start);
        assert_eq!(body.sinking_body_opacity(world.timing.frame), 1.0);
    }
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(frame.objects.iter().find(|o| o.id == id).unwrap().visual.shadow.enabled);
    while world.timing.frame <= end + 1 {
        world.update();
    }
    assert!(world.objects.get(&id).is_none());
}

#[test]
fn neutron_flash_retires_only_fatal_core_infantry_visuals() {
    use generals_sim::world_rules::MotionRules;
    for rules in [MotionRules::Enhanced, MotionRules::Classic] {
        let mut world = force_world_with_kinds("INFANTRY", 0, false, SINKING_VISUAL_DEATH);
        world.rules.motion_rules = rules;
        let [core, outer] = [15., 179.].map(|x| {
            world.create_object("AuthoredWreck", Team::GLA, Vec3::X * x).unwrap()
        });
        world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
            ObjectId(9001), Team::China, Vec3::ZERO, world.timing.frame, 1,
        );
        for _ in 0..50 {
            world.timing.frame += 1;
            world.update_neutron_slow_death_fields().unwrap();
        }
        for id in [core, outer] {
            let body = &world.objects[&id];
            assert!(!body.is_alive());
            let flash = rules.enhanced() && id == core;
            assert_eq!(body.display.appearance.drawable_hidden, flash);
            assert_eq!(body.retired_blast_shell(), flash);
            if rules.enhanced() && id == outer {
                assert!(body.movement.velocity.x > 0. && body.movement.velocity.y > 0.);
                assert_eq!(body.movement.velocity.z, 0.);
                assert!(body.motion.physics_motion.allow_to_fall);
            } else if !rules.enhanced() {
                assert_eq!(body.movement.velocity, Vec3::ZERO);
            }
        }
        if rules.enhanced() {
            let start = world.objects[&outer].get_position();
            let core_pos = world.objects[&core].get_position();
            let mut peak = start.y;
            for _ in 0..90 {
                world.timing.frame += 1;
                world.tick_physics_collisions_all();
                let p = world.objects[&outer].get_position();
                peak = peak.max(p.y);
                assert!(p.is_finite() && p.y >= start.y - 0.01);
                assert_eq!(world.objects[&core].get_position(), core_pos);
            }
            let end = world.objects[&outer].get_position();
            assert!(peak > start.y + 1. && end.x > start.x);
            assert!((end.y - start.y).abs() < 0.1, "failed to land at {end:?}");
        }
    }
}

#[test]
fn simultaneous_pressure_fronts_lift_once_and_combined_heat_retires_the_shell() {
    use generals_sim::world_rules::MotionRules;
    let strike = |centers: &[f32]| {
        let mut world = force_world_with_kinds("INFANTRY", 0, false, SINKING_VISUAL_DEATH);
        world.rules.motion_rules = MotionRules::Enhanced;
        let id = world.create_object("AuthoredWreck", Team::GLA, Vec3::ZERO).unwrap();
        for (i, &x) in centers.iter().enumerate() {
            world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
                ObjectId(9001 + i as u32), Team::China, Vec3::X * x, world.timing.frame, i as u32 + 1,
            );
        }
        for _ in 0..40 {
            world.timing.frame += 1;
            world.update_neutron_slow_death_fields().unwrap();
        }
        let body = &world.objects[&id];
        assert!(!body.is_alive());
        (body.retired_blast_shell(), body.movement.velocity)
    };
    let (hidden, single) = strike(&[-180.]);
    assert!(!hidden && single.x > 0.);
    let opposed = strike(&[-180., 180.]);
    assert!(!opposed.0 && opposed.1.x.abs() < 0.001 && opposed.1.y > single.y);
    assert_eq!(opposed, strike(&[180., -180.]));
    assert!(strike(&[-180., 180., 180.]).0);
}

#[cfg(feature = "game_client")]
#[test]
fn neutron_surface_receives_one_map_space_impact_even_on_empty_ground() {
    use generals_sim::world_rules::MotionRules;
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    let mut terrain = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    let mut effects = crate::game_logic::ScriptPresentationEffects {
        terrain: Some(&mut terrain),
        ..Default::default()
    };
    world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9001), Team::China, Vec3::new(405., 16., 317.), world.timing.frame, 1,
    );
    for tick in 1..=110 {
        world.timing.frame += 1;
        world.update_neutron_slow_death_fields_with_effects(&mut effects).unwrap();
        let impacts = std::mem::take(&mut world.work.frame_scratch.surface_impacts);
        if tick == 28 {
            assert_eq!(impacts.len(), 1);
            assert_eq!(impacts[0].position.x, 405.);
            assert_eq!(impacts[0].position.z, 317.);
            assert_eq!(impacts[0].radius(), generals_sim::environment::landscape::MAX_CRATER_RADIUS);
            assert_eq!(impacts[0].energy, 2.);
        } else {
            assert!(impacts.is_empty(), "unexpected heat at tick {tick}");
        }
    }
    let marks = terrain.scorch_marks();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].location, [405., 317., 16.]);
    assert_eq!(marks[0].radius, 135.);
}

#[test]
fn missile_throw_uses_the_same_scale_and_only_the_lethal_hit_launches() {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::object::DamageHitContext;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use generals_sim::world_rules::MotionRules;
    let launch = |kind, damage, radial| {
        let mut world = force_world_with_kinds("INFANTRY", 0, false, SINKING_VISUAL_DEATH);
        world.rules.motion_rules = MotionRules::Enhanced;
        let from = world.create_object("AuthoredWreck", Team::China, Vec3::ZERO).unwrap();
        let id = world.create_object("AuthoredWreck", Team::GLA, Vec3::X * 40.).unwrap();
        let context = DamageHitContext::new(world.objects.get(&from), None, kind);
        let context = if radial {
            context.with_blast_offset(Vec3::Z * 9., 10.)
        } else {
            context
        };
        for amount in [1., damage, damage * 2.] {
            let previous = world.objects[&id].movement.velocity;
            let alive = world.objects[&id].is_alive();
            world.apply_owned_damage(id, amount, Some(from), kind, HostDeathType::Exploded, None, &context).unwrap();
            if !alive || amount == 1. {
                assert_eq!(world.objects[&id].movement.velocity, previous);
            }
        }
        assert!(!world.objects[&id].is_alive());
        world.objects[&id].movement.velocity
    };
    let missile = launch(DamageType::InfantryMissile, 125., false);
    let shell = launch(DamageType::Explosive, 500., false);
    let splash = launch(DamageType::Explosive, 125., true);
    assert!(missile.x > 0. && missile.y > 0. && missile.z == 0.);
    assert!(shell.x > missile.x && shell.y > missile.y);
    assert!(splash.x == 0. && splash.z > 0. && splash.z < missile.x);
    assert_eq!(launch(DamageType::Bullet, 125., false), Vec3::ZERO);
}

#[test]
fn blast_shell_ground_armor_is_consumed_in_core_and_shielded_by_a_wall() {
    use crate::game_logic::physical_consequences::tests::{CENTER, spawn, world};
    use generals_sim::world_rules::MotionRules;
    let mut w = world(MotionRules::Enhanced);
    let open = spawn(&mut w, "Tank", Vec3::X * 15.);
    let shielded = spawn(&mut w, "Tank", Vec3::NEG_X * 15.);
    spawn(&mut w, "Shelter", Vec3::NEG_X * 7.);
    w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    w.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9001), Team::China, CENTER, w.timing.frame, 1,
    );
    for _ in 0..36 {
        w.timing.frame += 1;
        w.update_neutron_slow_death_fields().unwrap();
    }
    assert!(!w.objects[&open].is_alive() && w.objects[&open].retired_blast_shell());
    assert!(!w.objects[&shielded].is_alive() && !w.objects[&shielded].retired_blast_shell());
}

#[test]
fn a_later_flash_consumes_a_parked_wreck_without_restarting_its_timer() {
    let mut world = force_world_with_kinds("VEHICLE", 0, false, SINKING_VISUAL_DEATH);
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let [wreck, light, heavy] = [0., 1., 2.].map(|z| {
        world.create_object("AuthoredWreck", Team::GLA, Vec3::new(138., 0., z)).unwrap()
    });
    for id in [wreck, light] { world.objects.get_mut(&id).unwrap().motion.collision.crushable_level = 1; }
    world.objects.get_mut(&heavy).unwrap().motion.collision.crushable_level = 2;
    kill(&mut world, wreck);
    let deadline = world.objects[&wreck].life.slow_death.as_ref().unwrap().destroy_at_frame;
    world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9001), Team::China, Vec3::ZERO, world.timing.frame, 1,
    );
    for _ in 0..36 {
        world.timing.frame += 1;
        world.update_neutron_slow_death_fields().unwrap();
    }
    assert!(world.objects[&wreck].retired_blast_shell());
    assert_eq!(world.objects[&wreck].life.slow_death.as_ref().unwrap().destroy_at_frame, deadline);
    assert!(world.objects[&light].retired_blast_shell());
    assert!(!world.objects[&heavy].retired_blast_shell());
}
