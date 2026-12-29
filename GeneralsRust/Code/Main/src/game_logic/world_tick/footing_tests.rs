//! Enhanced infantry lose pace where feet sink into the saved map material;
//! Classic keeps the authored speed on every surface.
use super::super::*;
use crate::game_logic::ground_surface::GroundSurface;
use generals_sim::material::Material;
use generals_sim::world_rules::MotionRules;

const WALKER: ObjectId = ObjectId(43);

/// Compare the same part of the acceleration curve at each cruise speed.
fn walk(rules: MotionRules, material: Material, appearance: &str) -> f32 {
    let mut world = GameLogic::new();
    world.rules.motion_rules = rules;
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.battle.environment.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    let mut tmpl = ThingTemplate::new("Rifleman");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, WALKER, Team::USA);
    crate::fixture_content::locomote(
        &mut unit,
        &["Surfaces = GROUND", "Speed = 20", "Acceleration = 1000000", "Braking = 1000000",
          "TurnRate = 360", appearance],
    );
    unit.motion.surface.ground_height = 0.;
    unit.set_position(Vec3::new(200., 0., 200.));
    unit.set_orientation(0.);
    unit.movement.target_position = Some(Vec3::new(500., 0., 200.));
    unit.set_status_moving(true);
    let seconds = unit.effective_max_speed() / unit.march_speed(rules);
    let ticks = (seconds * generals_sim::time::LOGIC_FRAMES_PER_SECOND).round() as usize;
    world.objects.insert(WALKER, unit);
    for _ in 0..ticks {
        world.update_movement_for_test(&[WALKER], generals_sim::time::LOGIC_FRAME_TIMESTEP);
    }
    world.objects[&WALKER].get_position().x - 200.
}

#[test]
fn enhanced_infantry_slow_in_mud_and_snow_and_classic_keeps_the_authored_pace() {
    let legs = "Appearance = TWO_LEGS";
    let classic = walk(MotionRules::Classic, Material::Concrete, legs);
    assert!(classic > 10., "the witness must actually walk, {classic}");
    assert_eq!(walk(MotionRules::Classic, Material::Mud, legs), classic);
    // No two men keep the same step, and none leaves at full speed.
    let paved = walk(MotionRules::Enhanced, Material::Concrete, legs);
    assert!((0.7 * classic..1.05 * classic).contains(&paved), "{paved} of {classic}");
    let sand = walk(MotionRules::Enhanced, Material::Sand, legs);
    let snow = walk(MotionRules::Enhanced, Material::Snow, legs);
    let mud = walk(MotionRules::Enhanced, Material::Mud, legs);
    assert!(classic > sand && sand > snow && snow > mud, "{classic} {sand} {snow} {mud}");
    assert!(mud > 0.5 * classic, "mud slows, it never strands: {mud} of {classic}");
    // Footing is for feet: wheels keep their own grip model.
    let wheels = "Appearance = FOUR_WHEELS";
    // Weight: tracks and wheels gather speed instead of jumping to it.
    let authored = walk(MotionRules::Classic, Material::Concrete, wheels);
    for appearance in [wheels, "Appearance = TREADS"] {
        let covered = walk(MotionRules::Enhanced, Material::Concrete, appearance);
        assert!((0.5 * authored..0.9 * authored).contains(&covered), "{appearance}: {covered} of {authored}");
    }
}
