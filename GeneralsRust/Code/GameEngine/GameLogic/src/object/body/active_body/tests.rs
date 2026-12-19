use super::*;
use game_engine::common::bit_flags::ArmorSetFlags as ArmorSetBits;
use game_engine::thing::thing_template::{
    ArmorTemplateSet as EngineArmorTemplateSet, ThingTemplate as EngineThingTemplateDataExt,
};
use std::sync::Arc;

fn create_test_active_body() -> ActiveBody {
    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 100.0;
    module_data.initial_health = 100.0;
    module_data.subdual_damage_cap = 50.0;
    module_data.subdual_damage_heal_rate = 30;
    module_data.subdual_damage_heal_amount = 10.0;

    ActiveBody::new(module_data)
}

#[test]
fn test_active_body_creation() {
    let body = create_test_active_body();

    assert_eq!(body.get_health(), 100.0);
    assert_eq!(body.get_max_health(), 100.0);
    assert_eq!(body.get_initial_health(), 100.0);
    assert_eq!(body.get_damage_state(), BodyDamageType::Pristine);
    assert!(!body.is_indestructible());
    assert!(body.can_be_subdued());
    assert!(!body.is_subdued());
}

#[test]
fn test_damage_state_calculation() {
    assert_eq!(
        ActiveBody::calc_damage_state(100.0, 100.0),
        BodyDamageType::Pristine
    );
    assert_eq!(
        ActiveBody::calc_damage_state(50.0, 100.0),
        BodyDamageType::Damaged
    );
    assert_eq!(
        ActiveBody::calc_damage_state(20.0, 100.0),
        BodyDamageType::ReallyDamaged
    );
    assert_eq!(
        ActiveBody::calc_damage_state(0.0, 100.0),
        BodyDamageType::Rubble
    );
}

#[test]
fn test_health_changes() {
    let mut body = create_test_active_body();

    // Test damage
    assert!(body.internal_change_health(-25.0).is_ok());
    assert_eq!(body.get_health(), 75.0);
    assert_eq!(body.get_previous_health(), 100.0);
    assert_eq!(body.get_damage_state(), BodyDamageType::Pristine);

    // Test more damage
    assert!(body.internal_change_health(-30.0).is_ok());
    assert_eq!(body.get_health(), 45.0);
    assert_eq!(body.get_damage_state(), BodyDamageType::Damaged);

    // Test healing
    assert!(body.internal_change_health(20.0).is_ok());
    assert_eq!(body.get_health(), 65.0);
    assert_eq!(body.get_damage_state(), BodyDamageType::Damaged);
}

#[test]
fn test_max_health_changes() {
    let mut body = create_test_active_body();

    // Damage to 50%
    assert!(body.internal_change_health(-50.0).is_ok());
    assert_eq!(body.get_health(), 50.0);

    // Increase max health preserving ratio
    assert!(body
        .set_max_health(200.0, MaxHealthChangeType::PreserveRatio)
        .is_ok());
    assert_eq!(body.get_max_health(), 200.0);
    assert_eq!(body.get_health(), 100.0); // Should be 50% of 200

    // Test full heal
    assert!(body
        .set_max_health(150.0, MaxHealthChangeType::FullyHeal)
        .is_ok());
    assert_eq!(body.get_max_health(), 150.0);
    assert_eq!(body.get_health(), 150.0);
}

#[test]
fn test_armor_set_flags() {
    let mut body = create_test_active_body();

    // Test setting and testing flags
    assert!(!body.test_armor_set_flag(ArmorSetType::Veteran));
    assert!(body.set_armor_set_flag(ArmorSetType::Veteran).is_ok());
    assert!(body.test_armor_set_flag(ArmorSetType::Veteran));

    // Test clearing flags
    assert!(body.clear_armor_set_flag(ArmorSetType::Veteran).is_ok());
    assert!(!body.test_armor_set_flag(ArmorSetType::Veteran));
}

#[test]
fn test_armor_adjustment() {
    TheArmorStore::reset();

    let mut template = ArmorTemplate::new();
    template.set_coefficient(DamageType::SmallArms, 0.5);
    let armor_name = AsciiString::from("TestArmor");
    TheArmorStore::register_template(&armor_name, template);

    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 100.0;
    module_data.initial_health = 100.0;
    module_data.default_armor_template = Some(armor_name.clone());

    let mut body = ActiveBody::new(module_data);
    let mut info = DamageInfo {
        input: DamageInfoInput {
            damage_type: DamageType::SmallArms,
            amount: 20.0,
            ..Default::default()
        },
        ..Default::default()
    };

    body.attempt_damage(&mut info)
        .expect("damage application failed");
    assert!(info.output.actual_damage_dealt < 20.0);
    assert_eq!(body.current_armor_template_name(), Some(armor_name.clone()));

    TheArmorStore::reset();
}

#[test]
fn test_damage_scalar() {
    let mut body = create_test_active_body();

    assert_eq!(body.get_damage_scalar(), 1.0);

    assert!(body.apply_damage_scalar(1.5).is_ok());
    assert_eq!(body.get_damage_scalar(), 1.5);

    assert!(body.apply_damage_scalar(2.0).is_ok());
    assert_eq!(body.get_damage_scalar(), 3.0);
}

#[test]
fn test_indestructible() {
    let mut body = create_test_active_body();

    assert!(!body.is_indestructible());

    assert!(body.set_indestructible(true).is_ok());
    assert!(body.is_indestructible());

    assert!(body.set_indestructible(false).is_ok());
    assert!(!body.is_indestructible());
}

#[test]
fn attempt_damage_water_death_flooded_records_last_death_type() {
    use crate::damage::HUGE_DAMAGE_AMOUNT;

    let mut body = create_test_active_body();
    assert_eq!(body.get_health(), 100.0);

    let mut info = DamageInfo::with_simple(
        HUGE_DAMAGE_AMOUNT,
        INVALID_ID,
        DamageType::Water,
        DeathType::Flooded,
    );
    body.attempt_damage(&mut info)
        .expect("water+flooded damage must apply");

    assert!(body.get_health() <= 0.0);
    let last = body
        .get_last_damage_info()
        .expect("last damage info must record the killing blow");
    assert_eq!(last.input.damage_type, DamageType::Water);
    assert_eq!(last.input.death_type, DeathType::Flooded);
    assert_eq!(last.death_type, DeathType::Flooded);
}
#[test]
fn resolves_armor_template_from_template_flags() {
    TheArmorStore::reset();
    init_global_damage_fx_store();
    if let Some(mut store) = get_damage_fx_store_mut() {
        store.reset();
    }

    let base_name = AsciiString::from("BaseArmor");
    let hero_name = AsciiString::from("HeroArmor");
    let hero_fx_name = AsciiString::from("HeroFX");

    let mut base_template = ArmorTemplate::new();
    base_template.set_default(1.0);
    TheArmorStore::register_template(&base_name, base_template);

    let mut hero_template = ArmorTemplate::new();
    hero_template.set_default(0.5);
    TheArmorStore::register_template(&hero_name, hero_template);

    if let Some(mut store) = get_damage_fx_store_mut() {
        store.add_damage_fx(hero_fx_name.as_str().to_string(), DamageFX::new());
    }

    let mut engine_template = EngineThingTemplateDataExt::new();
    let mut base_set = EngineArmorTemplateSet::new();
    base_set.set_armor_template_name(Some(base_name.clone()));
    engine_template.add_armor_template_set(base_set);

    let mut hero_set = EngineArmorTemplateSet::new();
    hero_set.types_mut().set(ArmorSetBits::HERO, true);
    hero_set.set_armor_template_name(Some(hero_name.clone()));
    hero_set.set_damage_fx_name(Some(hero_fx_name.clone()));
    engine_template.add_armor_template_set(hero_set);

    let template = Arc::new(engine_template);
    let mut body = create_test_active_body();
    body.set_engine_template(template);

    body.validate_armor_and_damage_fx()
        .expect("initial armor validate");
    assert_eq!(body.current_armor_template_name(), Some(base_name.clone()));
    assert!(body.current_damage_fx_name().is_none());

    body.set_armor_set_flag(ArmorSetType::Hero)
        .expect("set hero flag");
    body.validate_armor_and_damage_fx()
        .expect("hero armor validate");
    assert_eq!(body.current_armor_template_name(), Some(hero_name.clone()));
    assert_eq!(body.current_damage_fx_name(), Some(hero_fx_name.clone()));

    body.clear_armor_set_flag(ArmorSetType::Hero)
        .expect("clear hero flag");
    body.validate_armor_and_damage_fx()
        .expect("fallback armor validate");
    assert_eq!(body.current_armor_template_name(), Some(base_name.clone()));
    assert!(body.current_damage_fx_name().is_none());

    TheArmorStore::reset();
    if let Some(mut store) = get_damage_fx_store_mut() {
        store.reset();
    }
}
