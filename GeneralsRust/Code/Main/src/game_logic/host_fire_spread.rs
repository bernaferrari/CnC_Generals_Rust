//! Bind authored flammable and fire-spread modules to simulation state.

pub use generals_sim::fire_spread::*;

/// Authored-module install: the first authored `FlammableUpdate` supplies
/// the FlammableUpdate fields (C++ FlammableUpdateModuleData), and an
/// authored `FireSpreadUpdate` supplies spread timers, range, and ember list.
pub(crate) fn fire_spread_from_authored(
    template: &crate::game_logic::ThingTemplate,
) -> Option<HostFireSpreadData> {
    use gamelogic::object::behavior::flammable_update::FlammableUpdateModuleData;
    use gamelogic::object::update::fire_spread_update::FireSpreadUpdateModuleData;
    let flame = template.authored_module_data::<FlammableUpdateModuleData>("FlammableUpdate")?;
    let spread = template.authored_module_data::<FireSpreadUpdateModuleData>("FireSpreadUpdate");
    Some(HostFireSpreadData {
        flame_damage_limit: flame.flame_damage_limit,
        flame_damage_limit_data: flame.flame_damage_limit,
        flame_damage_expiration: flame.flame_damage_expiration_delay,
        aflame_duration: flame.aflame_duration,
        burned_delay: flame.burned_delay,
        aflame_damage_amount: flame.aflame_damage_amount,
        aflame_damage_delay: flame.aflame_damage_delay,
        burning_sound_name: flame.burning_sound_name.to_string(),
        spread_enabled: spread.is_some(),
        min_spread_delay: spread.as_ref().map_or(0, |s| s.min_spread_try_delay),
        max_spread_delay: spread.as_ref().map_or(0, |s| s.max_spread_try_delay),
        spread_try_range: spread.as_ref().map_or(0.0, |s| s.spread_try_range),
        ocl_embers: spread
            .as_ref()
            .and_then(|data| data.ocl_embers.as_deref())
            .unwrap_or_default()
            .to_owned(),
        ..HostFireSpreadData::tree_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_modules_install_fire_spread_not_the_template_name() {
        // No name guesswork: a tree-shaped name without modules installs
        // nothing, a flammable-only building installs without spread, and the
        // tree's authored values drive the runtime fields.
        let mut world = crate::game_logic::GameLogic::new();
        let mut ini = fire_fixture_ini(&["FixtureTreeAlpha"], &["FixtureOilBuilding"]);
        ini.push_str(
            "Object DogwoodTreeDecoy\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\nEnd\n",
        );
        world
            .admit_object_ini_sources([("fire-fixture.ini".into(), ini)])
            .expect("fire fixture INI admitted");

        let tree = world.templates.get("FixtureTreeAlpha").unwrap();
        let tree_data = fire_spread_from_authored(tree).expect("tree");
        assert!(tree_data.spread_enabled);
        assert_eq!(tree_data.min_spread_delay, TREE_MIN_SPREAD_DELAY_FRAMES);
        assert_eq!(tree_data.max_spread_delay, TREE_MAX_SPREAD_DELAY_FRAMES);
        assert_eq!(tree_data.spread_try_range, TREE_SPREAD_TRY_RANGE);
        assert_eq!(tree_data.ocl_embers, TREE_OCL_EMBERS);
        assert_eq!(tree_data.burned_delay, TREE_BURNED_DELAY_FRAMES);
        assert!((tree_data.flame_damage_limit - TREE_FLAME_DAMAGE_LIMIT).abs() < 0.01);
        assert_eq!(tree_data.burning_sound_name, TREE_BURNING_SOUND);

        let building = world.templates.get("FixtureOilBuilding").unwrap();
        let building_data = fire_spread_from_authored(building).expect("oil");
        assert!(!building_data.spread_enabled);
        assert!((building_data.flame_damage_limit_data - 20.0).abs() < 0.01);
        assert!((building_data.aflame_damage_amount - 25.0).abs() < 0.01);
        assert_eq!(building_data.burned_delay, 0);
        assert_eq!(building_data.min_spread_delay, 0);
        assert_eq!(building_data.ocl_embers, "");

        let decoy = world.templates.get("DogwoodTreeDecoy").unwrap();
        assert!(
            fire_spread_from_authored(decoy).is_none(),
            "a tree-shaped name without authored fire modules installs nothing"
        );
    }
}

/// Retail-style flammable fixture INI (NatureProp.ini tree timings; the
/// building block mirrors the oil-derrick residual: no FireSpreadUpdate).
/// Assembled from the authored module blocks only — no name inference.
#[cfg(test)]
pub(crate) fn fire_fixture_ini(trees: &[&str], buildings: &[&str]) -> String {
    let mut ini = String::new();
    for name in trees {
        ini.push_str(&format!(
            "Object {name}\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\n Behavior = FlammableUpdate BurnTag\n FlameDamageLimit = 2\n FlameDamageExpiration = 2000\n BurnedDelay = 2500\n AflameDuration = 3500\n AflameDamageDelay = 500\n AflameDamageAmount = 5\n BurningSoundName = GenericFireMediumLoop\n End\n Behavior = FireSpreadUpdate SpreadTag\n MinSpreadDelay = 1000\n MaxSpreadDelay = 2000\n SpreadTryRange = 50\n OCLEmbers = OCL_BurningEmbers\n End\nEnd\n"
        ));
    }
    for name in buildings {
        ini.push_str(&format!(
            "Object {name}\n KindOf = STRUCTURE\n Body = ActiveBody BodyTag\n MaxHealth = 2000\n InitialHealth = 2000\n End\n Behavior = FlammableUpdate BurnTag\n FlameDamageLimit = 20\n FlameDamageExpiration = 2000\n BurnedDelay = 0\n AflameDuration = 5000\n AflameDamageDelay = 500\n AflameDamageAmount = 25\n BurningSoundName = GenericFireMediumLoop\n End\nEnd\n"
        ));
    }
    ini
}

/// Admit the fire fixture Objects as this world's ordered startup content.
#[cfg(test)]
pub(crate) fn admit_fire_fixture(
    world: &mut crate::game_logic::GameLogic,
    trees: &[&str],
    buildings: &[&str],
) {
    world
        .admit_object_ini_sources([("fire-fixture.ini".into(), fire_fixture_ini(trees, buildings))])
        .expect("fire fixture INI admitted");
}
