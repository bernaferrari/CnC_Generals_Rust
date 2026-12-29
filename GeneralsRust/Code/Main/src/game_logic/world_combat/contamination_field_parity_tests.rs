//! Witnesses for retail bounding-sphere contamination admission and field-object attribution.
use crate::game_logic::{
    GameLogic, HostGeometryType, KindOf, Team, ThingTemplate,
};
use glam::Vec3;

fn insert_sphere_template(
    logic: &mut GameLogic,
    name: &str,
    radius: f32,
    health: f32,
    aircraft: bool,
) {
    let mut template = ThingTemplate::new(name);
    template.set_health(health);
    template.geometry.geometry_info.geom_type = HostGeometryType::Sphere;
    template.geometry.geometry_info.major_radius = radius;
    template.geometry.geometry_info.minor_radius = radius;
    template.geometry.geometry_info.height = radius;
    if aircraft {
        template.add_kind_of(KindOf::Aircraft);
    }
    logic.definitions.templates.insert(name.to_string(), template);
}

fn radiation_fixture(name: &str, radius: f32) -> GameLogic {
    let mut logic = GameLogic::new();
    // Retail's flat circle. Enhanced rules let the ground dose do the harm.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    insert_sphere_template(&mut logic, name, radius, 100.0, false);
    logic
}

#[test]
fn nuke_cannon_medium_radiation_admits_bounding_sphere_edge_and_sources_field_object() {
    let mut logic = radiation_fixture("NukeMediumVictim", 15.0);
    let source = logic
        .create_object("NukeMediumVictim", Team::China, Vec3::new(1000.0, 0.0, 0.0))
        .unwrap();
    let admitted = logic
        .create_object("NukeMediumVictim", Team::USA, Vec3::new(64.0, 0.0, 0.0))
        .unwrap();
    let strict_edge = logic
        .create_object("NukeMediumVictim", Team::USA, Vec3::new(65.0, 0.0, 0.0))
        .unwrap();
    logic.objects.get_mut(&admitted).unwrap().active_body_ledger.health.current = 1.0;

    logic.weapons.contamination.nuke_cannon_registry.spawn_radiation_zone(
        source,
        Team::China,
        Vec3::ZERO,
        logic.timing.frame,
    );
    logic.update_nuke_cannon_radiation_zones().unwrap();

    let field_object = logic.weapons.contamination.nuke_cannon_registry.active_zones()[0]
        .object_id
        .expect("field object bound before first tick");
    assert_eq!(
        logic.objects[&field_object].identity.template_name,
        "RadiationFieldMedium"
    );
    assert!(
        logic.objects[&admitted].active_body_ledger.health.current <= 0.0,
        "center distance 64 > radius 50 is admitted by the 15-unit bounding sphere"
    );
    assert_eq!(
        logic.objects[&admitted].condition.damage.last_damage_source,
        Some(field_object),
        "kill/damage attribution is the live field object, not the launcher"
    );
    assert_eq!(
        logic.objects[&strict_edge].active_body_ledger.health.current,
        100.0,
        "PartitionManager uses a strict edge distance < radius comparison"
    );
}

#[test]
fn nuclear_tanks_small_radiation_admits_bounding_sphere_edge_and_sources_field_object() {
    let mut logic = radiation_fixture("NuclearSmallVictim", 10.0);
    let source = logic
        .create_object("NuclearSmallVictim", Team::China, Vec3::new(1000.0, 0.0, 0.0))
        .unwrap();
    let admitted = logic
        .create_object("NuclearSmallVictim", Team::USA, Vec3::new(24.0, 0.0, 0.0))
        .unwrap();
    let strict_edge = logic
        .create_object("NuclearSmallVictim", Team::USA, Vec3::new(25.0, 0.0, 0.0))
        .unwrap();
    logic.objects.get_mut(&admitted).unwrap().active_body_ledger.health.current = 1.0;

    logic.weapons.bombs.nuclear_tanks.spawn_radiation_zone(
        source,
        Team::China,
        Vec3::ZERO,
        logic.timing.frame,
    );
    logic.update_nuclear_tanks_radiation_zones().unwrap();

    let field_object = logic.weapons.bombs.nuclear_tanks.active_zones()[0]
        .object_id
        .expect("field object bound before first tick");
    assert_eq!(
        logic.objects[&field_object].identity.template_name,
        "RadiationFieldSmall"
    );
    assert!(
        logic.objects[&admitted].active_body_ledger.health.current <= 0.0,
        "center distance 24 > radius 15 is admitted by the 10-unit bounding sphere"
    );
    assert_eq!(
        logic.objects[&admitted].condition.damage.last_damage_source,
        Some(field_object),
        "kill/damage attribution is the live field object, not the dead tank"
    );
    assert_eq!(
        logic.objects[&strict_edge].active_body_ledger.health.current,
        100.0,
        "edge distance exactly equal to radius is outside the strict retail comparison"
    );
}

#[test]
fn toxin_tractor_poison_damages_landed_aircraft_by_bounding_sphere_and_sources_field_object() {
    let mut logic = GameLogic::new();
    insert_sphere_template(&mut logic, "ToxinLandedAircraft", 15.0, 100.0, true);
    insert_sphere_template(&mut logic, "ToxinSource", 5.0, 100.0, false);
    let source = logic
        .create_object("ToxinSource", Team::GLA, Vec3::new(1000.0, 0.0, 0.0))
        .unwrap();
    let landed = logic
        .create_object("ToxinLandedAircraft", Team::USA, Vec3::new(94.0, 0.0, 0.0))
        .unwrap();
    let strict_edge = logic
        .create_object("ToxinLandedAircraft", Team::USA, Vec3::new(95.0, 0.0, 0.0))
        .unwrap();
    let flying = logic
        .create_object("ToxinLandedAircraft", Team::USA, Vec3::new(0.0, 30.0, 0.0))
        .unwrap();
    logic.objects.get_mut(&landed).unwrap().active_body_ledger.health.current = 0.0001;

    logic.weapons.contamination.toxin_tractor.spawn_medium_field(
        source,
        Team::GLA,
        Vec3::ZERO,
        logic.timing.frame,
        crate::game_logic::host_toxin_tractor::AnthraxFieldTier::None,
    );
    logic
        .update_toxin_tractor_poison_zones_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();

    let field_object = logic.weapons.contamination.toxin_tractor.active_zones()[0]
        .object_id
        .expect("field object bound before first tick");
    assert_eq!(
        logic.objects[&field_object].identity.template_name,
        "PoisonFieldMedium"
    );
    assert!(
        logic.objects[&landed].active_body_ledger.health.current <= 0.0,
        "AIRCRAFT KindOf alone must not immune a landed aircraft; center distance 94 > radius 80 is admitted by geometry"
    );
    assert_eq!(
        logic.objects[&landed].condition.damage.last_damage_source,
        Some(field_object),
        "kill/damage attribution is the live poison field object"
    );
    assert_eq!(
        logic.objects[&strict_edge].active_body_ledger.health.current,
        100.0,
        "edge distance exactly equal to radius is outside the strict retail comparison"
    );
    assert_eq!(
        logic.objects[&flying].active_body_ledger.health.current,
        100.0,
        "isSignificantlyAboveTerrain remains the airborne exclusion"
    );
}

#[test]
fn enhanced_radiation_deposits_fallout_without_direct_damage_and_waits_between_ticks() {
    use glam::Vec3Swizzles;
    let mut logic = radiation_fixture("GroundVictim", 2.0);
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let at = Vec3::new(320.0, 0.0, 320.0);
    let source = logic
        .create_object("GroundVictim", Team::China, Vec3::ZERO)
        .unwrap();
    let victim = logic.create_object("GroundVictim", Team::USA, at).unwrap();
    logic
        .weapons
        .bombs
        .nuclear_tanks
        .spawn_radiation_zone(source, Team::China, at, 0);

    logic.update_nuclear_tanks_radiation_zones().unwrap();
    let fallout = logic
        .battle
        .environment
        .landscape
        .ground
        .sample(at.xz())
        .fallout;
    assert!(fallout > 0.0);
    assert_eq!(
        logic.objects[&victim].active_body_ledger.health.current,
        100.0
    );
    assert_eq!(
        logic
            .weapons
            .bombs
            .nuclear_tanks
            .radiation_damage_applications,
        0
    );

    logic.timing.frame = 1;
    logic.update_nuclear_tanks_radiation_zones().unwrap();
    assert_eq!(
        logic
            .battle
            .environment
            .landscape
            .ground
            .sample(at.xz())
            .fallout,
        fallout
    );
}
