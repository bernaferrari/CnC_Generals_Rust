//! Enhanced landings take their rebound from the saved map material; Classic
//! keeps the authored ground stiffness everywhere.
use super::super::*;
use crate::game_logic::ground_surface::GroundSurface;
use generals_sim::material::Material;
use generals_sim::world_rules::MotionRules;

const BODY: ObjectId = ObjectId(41);

/// Upward speed of a stunned body one tick after it meets flat ground.
fn rebound(rules: MotionRules, material: Material) -> f32 {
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
