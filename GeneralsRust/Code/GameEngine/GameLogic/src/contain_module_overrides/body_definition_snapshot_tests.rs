//! ActiveBody.h:27-41 inherits the empty ModuleData snapshot hooks through
//! BodyModuleData and BehaviorModuleData. Authored rules are not runtime health.
//! Factory CRC is guarded; Save/Load also exercises typed definition data.
use super::*;
use game_engine::common::thing::module_factory::ModuleFactory;
use std::io::Cursor;

fn authored_data(factory: &mut ModuleFactory, tag: &str) -> ModuleDataHandle {
    let mut ini = INI::new();
    ini.with_inline_source(
        "MaxHealth = 500\nInitialHealth = 450\nSubdualDamageCap = 90\n\
         SubdualDamageHealRate = 800\nSubdualDamageHealAmount = 6\nEnd\n",
        |ini| {
            Ok(
                factory.new_module_data_from_ini(
                    Some(ini),
                    "ActiveBody",
                    ModuleType::Behavior,
                    tag,
                ),
            )
        },
    )
    .unwrap()
    .unwrap()
}

fn definition(data: &dyn ModuleData) -> &ActiveBodyModuleData {
    data.as_any()
        .downcast_ref()
        .expect("registered ActiveBody data")
}

fn assert_rules(data: &ActiveBodyModuleData, tag: NameKeyType) {
    assert_eq!(data.get_module_tag_name_key(), tag);
    assert_eq!(data.max_health, 500.0);
    assert_eq!(data.initial_health, 450.0);
    assert_eq!(data.subdual_damage_cap, 90.0);
    assert_eq!(data.subdual_damage_heal_rate, 24);
    assert_eq!(data.subdual_damage_heal_amount, 6.0);
    assert!(data.default_armor_template.is_none());
}



