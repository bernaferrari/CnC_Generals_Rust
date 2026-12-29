//! Enhanced landings take their rebound from the saved map material; Classic
//! keeps the authored ground stiffness everywhere.
use super::super::*;
use crate::game_logic::ground_surface::GroundSurface;
use generals_sim::material::Material;
use generals_sim::world_rules::MotionRules;

const BODY: ObjectId = ObjectId(41);

/// Upward impulse per mass awaiting the next step after contact.
fn rebound(rules: MotionRules, material: Material) -> f32 {
    chunk_rebound(rules, material, None)
}

fn chunk_rebound(rules: MotionRules, material: Material, model: Option<&str>) -> f32 {
    let mut world = GameLogic::new();
    world.rules.motion_rules = rules;
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.battle.environment.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    let mut body = Object::new(ThingTemplate::new("Crate"), BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 1., 200.));
    body.set_velocity_per_tick(Vec3::new(0., -4., 0.));
    body.motion.shock.stun_frames = 20;
    body.motion.shock.allow_bounce = true;
    body.motion.shock.grounded_once = false;
    body.motion.collision.immune_to_falling_damage = true;
    body.display.appearance.debris_draw = model.map(|model_name| crate::game_logic::object::visual::DebrisDrawState {
        model_name: model_name.into(),
        anim_initial: String::new(),
        anim_flying: String::new(),
        anim_final: String::new(),
        fx_final: None,
        allow_model_color_change: false,
        shadow_type: 0,
    }.into());
    world.add_object(body);
    world.tick_shock_stun_all();
    let body = &world.objects[&BODY];
    assert_eq!(body.motion.collision.ground_rebound_bias, 0., "no stamped response outlives its contact");
    assert_eq!(body.movement.velocity.y, 0., "the floor absorbs the incoming speed");
    body.motion.physics.pending_velocity_change.y
}

#[test]
fn enhanced_falls_rebound_by_ground_material_and_classic_keeps_the_authored_stiffness() {
    let classic = rebound(MotionRules::Classic, Material::Concrete);
    assert!(classic > 0., "the witness must actually bounce");
    assert_eq!(rebound(MotionRules::Classic, Material::Sand), classic);
    let soil = rebound(MotionRules::Enhanced, Material::Soil);
    assert_eq!(soil, classic, "authored stiffness already describes ordinary soil");
    let paving = rebound(MotionRules::Enhanced, Material::Concrete);
    let sand = rebound(MotionRules::Enhanced, Material::Sand);
    assert!(paving > soil && soil > sand, "paving {paving} soil {soil} sand {sand}");
    // The default rules author 0.8 ground stiffness: the impact speed is
    // classic / 0.8, and even paving keeps the original 0.99 ceiling.
    let impact = classic / 0.8;
    assert!(paving <= 0.99 * impact + 1e-4 && paving < impact, "{paving} from {impact}");
}

#[test]
fn enhanced_metal_debris_clangs_higher_than_masonry_and_classic_ignores_the_chunk() {
    let soil = Material::Soil;
    let classic = chunk_rebound(MotionRules::Classic, soil, None);
    assert_eq!(chunk_rebound(MotionRules::Classic, soil, Some("AVTankDebris1")), classic);
    let masonry = chunk_rebound(MotionRules::Enhanced, soil, Some("ABBarracks_D1"));
    assert_eq!(masonry, chunk_rebound(MotionRules::Enhanced, soil, None));
    let metal = chunk_rebound(MotionRules::Enhanced, soil, Some("AVTankDebris1"));
    let wood = chunk_rebound(MotionRules::Enhanced, soil, Some("WoodCrateChunk"));
    assert!(metal > masonry && masonry > wood, "metal {metal} masonry {masonry} wood {wood}");
}

fn sliding_chunk(rules: MotionRules, material: Material, model: &str, velocity: Vec3) -> GameLogic {
    let mut world = GameLogic::new();
    world.rules.motion_rules = rules;
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.battle.environment.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    let mut body = Object::new(ThingTemplate::new("GenericDebris"), BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 0., 200.));
    body.set_physical_velocity(velocity);
    body.display.appearance.debris_draw = Some(crate::game_logic::object::visual::DebrisDrawState {
        model_name: model.into(),
        anim_initial: String::new(),
        anim_flying: String::new(),
        anim_final: String::new(),
        fx_final: None,
        allow_model_color_change: false,
        shadow_type: 0,
    }.into());
    world.add_object(body);
    world
}

#[test]
fn sticking_to_ground_removes_only_normal_motion_and_allows_later_release() {
    let mut world = GameLogic::new();
    let launch = Vec3::new(12., 30., -9.);
    let mut body = Object::new(ThingTemplate::new("GroundedProbe"), BODY, Team::USA);
    body.motion.physics_motion.stick_to_ground = true;
    body.motion.physics_motion.allow_to_fall = false;
    body.set_position(Vec3::new(200., 5., 200.));
    body.set_physical_velocity(launch);
    world.add_object(body);

    world.stamp_airborne_targets_from_locomotor(&[BODY]);
    let body = world.objects.get_mut(&BODY).unwrap();
    assert_eq!(body.get_position().y, 0.);
    assert_eq!(body.physical_velocity(), launch.with_y(0.));

    body.set_physical_velocity(launch);
    world.tick_physics_collisions_all();
    let body = world.objects.get_mut(&BODY).unwrap();
    assert_eq!(body.get_position().y, 0.);
    let slide = body.physical_velocity();
    assert_eq!(slide.y, 0.);
    assert!(slide.x > 0. && slide.z < 0.);

    body.motion.physics_motion.allow_to_fall = true;
    body.set_physical_velocity(launch);
    world.tick_physics_collisions_all();
    assert!(world.objects[&BODY].get_position().y > 0.);
    assert!(world.objects[&BODY].physical_velocity().y > 0.);
}

#[test]
fn high_drag_cannot_reverse_or_accelerate_a_sliding_chunk() {
    let start = Vec3::new(12., 0., -9.);
    let mut world = sliding_chunk(MotionRules::Enhanced, Material::Mud, "ABBarracks_D1", start);
    let body = world.objects.get_mut(&BODY).unwrap();
    body.motion.physics.physics_mass = 5.;
    body.set_extra_friction(1.);
    let mut previous = start;
    for _ in 0..3 {
        world.tick_physics_collisions_all();
        let v = world.objects[&BODY].physical_velocity();
        assert!((0. ..=previous.x).contains(&v.x), "forward velocity {previous:?} -> {v:?}");
        assert!((previous.z..=0.).contains(&v.z), "lateral velocity {previous:?} -> {v:?}");
        assert!(v.length() <= previous.length() * 0.011);
        previous = v;
    }
}

/// Distance a thrown chunk skids in half a second after landing flat.
fn skid(rules: MotionRules, material: Material, model: &str) -> f32 {
    let mut world = sliding_chunk(rules, material, model, Vec3::X * 12.);
    for _ in 0..15 {
        world.tick_physics_collisions_all();
    }
    world.objects[&BODY].get_position().x - 200.
}

#[test]
fn enhanced_chunks_plough_into_sand_and_skate_on_snow_and_classic_keeps_authored_friction() {
    let rubble = "ABBarracks_D1";
    let classic = skid(MotionRules::Classic, Material::Concrete, rubble);
    assert!(classic > 0.5, "the witness must actually slide, {classic}");
    assert_eq!(skid(MotionRules::Classic, Material::Sand, rubble), classic);
    assert_eq!(skid(MotionRules::Enhanced, Material::Concrete, rubble), classic);
    let sand = skid(MotionRules::Enhanced, Material::Sand, rubble);
    let snow = skid(MotionRules::Enhanced, Material::Snow, rubble);
    let metal = skid(MotionRules::Enhanced, Material::Concrete, "AVTankDebris1");
    assert!(sand < classic && classic < snow, "sand {sand} paving {classic} snow {snow}");
    assert!(metal > classic, "metal slides further than rubble: {metal} {classic}");
}

/// Whether a chunk landing on this ground queues its authored bounce sound.
fn clangs(rules: MotionRules, material: Material) -> bool {
    let mut world = GameLogic::new();
    world.rules.motion_rules = rules;
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.battle.environment.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    let mut body = Object::new(ThingTemplate::new("Crate"), BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 1., 200.));
    body.set_velocity_per_tick(Vec3::new(0., -4., 0.));
    body.motion.shock.stun_frames = 20;
    body.motion.shock.allow_bounce = true;
    body.motion.shock.grounded_once = false;
    body.motion.collision.immune_to_falling_damage = true;
    body.motion.collision.landing_bounce.sound_name = "DebrisBounce".into();
    world.add_object(body);
    world.queued_audio_events.clear();
    world.tick_shock_stun_all();
    world.queued_audio_events.iter().any(|e| e.event_type == "DebrisBounce")
}

#[test]
fn enhanced_soft_ground_swallows_the_bounce_sound() {
    assert!(clangs(MotionRules::Classic, Material::Concrete), "the witness must clang");
    assert!(clangs(MotionRules::Classic, Material::Mud), "Classic keeps the authored sound");
    assert!(clangs(MotionRules::Enhanced, Material::Stone));
    assert!(!clangs(MotionRules::Enhanced, Material::Mud));
    assert!(!clangs(MotionRules::Enhanced, Material::Snow));
}

#[test]
fn debris_material_is_derived_once_and_never_written_to_the_save() {
    use crate::game_logic::object::visual::{DebrisChunk, DebrisDrawState};
    assert!(std::mem::size_of::<Option<DebrisChunk>>() < std::mem::size_of::<DebrisDrawState>());
    for (name, material) in [("AVTank", Some(Material::Metal)), ("ABBrick", Some(Material::Concrete)), ("X01", None)] {
        let state = DebrisDrawState {
            model_name: name.into(),
            anim_initial: "Start".into(),
            anim_flying: String::new(),
            anim_final: String::new(),
            fx_final: None,
            allow_model_color_change: false,
            shadow_type: 0,
        };
        let bytes = serde_json::to_vec(&state).unwrap();
        let chunk: DebrisChunk = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(chunk.material, material);
        assert_eq!(*chunk, state);
        assert_eq!(serde_json::to_vec(&chunk).unwrap(), bytes);
    }
}
