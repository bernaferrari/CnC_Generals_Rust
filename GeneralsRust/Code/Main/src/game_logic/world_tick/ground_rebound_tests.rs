//! Enhanced landings take their rebound from the saved map material; Classic
//! keeps the authored ground stiffness everywhere.
use super::super::*;
use crate::game_logic::ground_surface::GroundSurface;
use generals_sim::material::Material;
use generals_sim::world_rules::MotionRules;

const BODY: ObjectId = ObjectId(41);

/// Upward speed of a stunned body one tick after it meets flat ground.
fn rebound(rules: MotionRules, material: Material) -> f32 {
    chunk_rebound(rules, material, None)
}

fn chunk_rebound(rules: MotionRules, material: Material, model: Option<&str>) -> f32 {
    let mut world = GameLogic::new();
    world.motion_rules = rules;
    world.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    let mut body = Object::new(ThingTemplate::new("Crate"), BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 1., 200.));
    body.movement.velocity = Vec3::new(0., -4., 0.);
    body.shock.stun_frames = 20;
    body.shock.allow_bounce = true;
    body.shock.grounded_once = false;
    body.immune_to_falling_damage = true;
    body.debris_draw = model.map(|model_name| crate::game_logic::object::visual::DebrisDrawState {
        model_name: model_name.into(),
        anim_initial: String::new(),
        anim_flying: String::new(),
        anim_final: String::new(),
        fx_final: None,
        allow_model_color_change: false,
        shadow_type: 0,
    });
    world.add_object(body);
    world.tick_shock_stun_all();
    let body = &world.objects[&BODY];
    assert_eq!(body.ground_rebound_bias, 0., "no stamped response outlives its contact");
    body.movement.velocity.y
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
