//! Update-module data/module factory functions.
//! Split from `contain_module_overrides.rs`. Factory names stay identical.

use super::helpers::*;
use super::*;

active_behavior_factories!(
    animation_steering_update_data_factory,
    animation_steering_update_module_factory,
    AnimationSteeringUpdateModuleData,
    AnimationSteeringUpdate,
    "AnimationSteeringUpdate"
);
active_behavior_factories!(
    assisted_targeting_update_data_factory,
    assisted_targeting_update_module_factory,
    AssistedTargetingUpdateModuleData,
    AssistedTargetingUpdate,
    "AssistedTargetingUpdate"
);
active_behavior_factories!(
    auto_deposit_update_data_factory,
    auto_deposit_update_module_factory,
    AutoDepositUpdateModuleData,
    AutoDepositUpdate,
    "AutoDepositUpdate"
);
active_behavior_factories!(
    auto_find_healing_update_data_factory,
    auto_find_healing_update_module_factory,
    AutoFindHealingUpdateModuleData,
    AutoFindHealingUpdate,
    "AutoFindHealingUpdate"
);
active_behavior_factories!(
    base_regenerate_update_data_factory,
    base_regenerate_update_module_factory,
    BaseRegenerateUpdateModuleData,
    BaseRegenerateUpdate,
    "BaseRegenerateUpdate"
);

pub(super) fn battle_plan_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BattlePlanUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse BattlePlanUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn battle_plan_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<BattlePlanUpdateModuleData, _, _>(
        "BattlePlanUpdate",
        module_data,
        |data| {
            BattlePlanUpdate::new_with_module_data(
                crate::object::supplied_module_owner(thing.as_ref())?,
                data,
            )
        },
        BattlePlanUpdateModule::new,
    )
}

pub(super) fn cleanup_hazard_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = CleanupHazardUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse CleanupHazardUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn cleanup_hazard_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<CleanupHazardUpdateModuleData, _, _>(
        "CleanupHazardUpdate",
        module_data,
        |data| {
            CleanupHazardUpdate::new(crate::object::supplied_module_owner(thing.as_ref())?, data)
        },
        CleanupHazardUpdateModule::new,
    )
}

pub(super) fn command_button_hunt_update_data_factory(
    ini: Option<&mut INI>,
) -> Box<dyn ModuleData> {
    let mut data = CommandButtonHuntUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse CommandButtonHuntUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn command_button_hunt_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<CommandButtonHuntUpdateModuleData>(
        "CommandButtonHuntUpdate",
        module_data,
        |module_data| {
            let owner_id = resolve_owner_id(&thing);
            let behavior = CommandButtonHuntUpdate::new(owner_id, module_data.clone());
            Box::new(CommandButtonHuntUpdateModule::new(
                behavior,
                &AsciiString::from("CommandButtonHuntUpdate"),
                module_data,
            ))
        },
    )
}

pub(super) fn spy_vision_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = SpyVisionUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse SpyVisionUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn spy_vision_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<SpyVisionUpdateModuleData>("SpyVisionUpdate", module_data, |module_data| {
        let owner_id = resolve_owner_id(&thing);
        let module_name = AsciiString::from("SpyVisionUpdate");
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        let behavior = SpyVisionUpdate::new(module_name_key, module_data.clone(), owner_id);
        Box::new(SpyVisionUpdateModule::new(
            behavior,
            &module_name,
            module_data,
        ))
    })
}

pub(super) fn slaved_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = SlavedUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse SlavedUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn slaved_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<SlavedUpdateModuleData, _, _>(
        "SlavedUpdate",
        module_data,
        |data| SlavedUpdate::new(resolve_owner_id(&thing), data),
        SlavedUpdateModule::new,
    )
}

pub(super) fn mob_member_slaved_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = MobMemberSlavedUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse MobMemberSlavedUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn mob_member_slaved_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<MobMemberSlavedUpdateModuleData, _, _>(
        "MobMemberSlavedUpdate",
        module_data,
        |data| {
            MobMemberSlavedUpdate::new(crate::object::supplied_module_owner(thing.as_ref())?, data)
        },
        MobMemberSlavedUpdateModule::new,
    )
}

pub(super) fn fire_spread_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = FireSpreadUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse FireSpreadUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn fire_spread_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<FireSpreadUpdateModuleData>("FireSpreadUpdate", module_data, |module_data| {
        let behavior =
            FireSpreadUpdate::with_module_data(resolve_owner_id(&thing), module_data.clone());
        Box::new(FireSpreadUpdateModule::new(
            behavior,
            &AsciiString::from("FireSpreadUpdate"),
            module_data,
        ))
    })
}

pub(super) fn rebuild_hole_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = RebuildHoleBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse RebuildHoleBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn rebuild_hole_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<RebuildHoleBehaviorModuleData>(
        "RebuildHoleBehavior",
        module_data,
        |module_data| {
            let behavior = RebuildHoleBehavior::from_module_thing(thing, module_data.clone());
            Box::new(RebuildHoleBehaviorModule::new(
                behavior,
                &AsciiString::from("RebuildHoleBehavior"),
                module_data,
            ))
        },
    )
}

pub(super) fn overcharge_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = OverchargeBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse OverchargeBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn overcharge_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<OverchargeBehaviorModuleData>(
        "OverchargeBehavior",
        module_data,
        |module_data| {
            let behavior = OverchargeBehavior::from_module_thing(thing, module_data.clone());
            Box::new(OverchargeBehaviorModule::new(
                behavior,
                &game_engine::ascii_string::AsciiString::from("OverchargeBehavior"),
                module_data,
            ))
        },
    )
}

pub(super) fn auto_heal_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = AutoHealBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse AutoHealBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn auto_heal_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<AutoHealBehaviorModuleData>("AutoHealBehavior", module_data, |module_data| {
        let behavior = AutoHealBehavior::from_module_thing(thing, module_data.clone());
        Box::new(AutoHealBehaviorModule::new(
            behavior,
            &AsciiString::from("AutoHealBehavior"),
            module_data,
        ))
    })
}

pub(crate) fn register_inert_auto_heal(
    factory: &mut game_engine::common::thing::module_factory::ModuleFactory,
) -> Result<(), String> {
    factory.register_override(
        "AutoHealBehavior",
        ModuleType::Behavior,
        auto_heal_behavior_module_factory_inert,
        auto_heal_behavior_data_factory,
    )
}
fn auto_heal_behavior_module_factory_inert(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    with_module_data::<AutoHealBehaviorModuleData>("AutoHealBehavior", module_data, |module_data| {
        let id = thing
            .as_object()
            .map(|object| object.get_object_id())
            .unwrap_or(crate::common::INVALID_ID);
        Box::new(AutoHealBehaviorModule::new(
            AutoHealBehavior::construct_inert_with_object_id(id, module_data.clone())
                .with_mounted_owner(thing.as_ref()),
            &AsciiString::from("AutoHealBehavior"),
            module_data,
        ))
    })
}

pub(super) fn countermeasures_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = CountermeasuresBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse CountermeasuresBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn countermeasures_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<CountermeasuresBehaviorModuleData, _, _>(
        "CountermeasuresBehavior",
        module_data,
        |data| CountermeasuresBehavior::from_module_thing(thing, data),
        CountermeasuresBehaviorModule::new,
    )
}

pub(super) fn dumb_projectile_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = DumbProjectileBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse DumbProjectileBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn dumb_projectile_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<DumbProjectileBehaviorModuleData, _, _>(
        "DumbProjectileBehavior",
        module_data,
        |data| DumbProjectileBehavior::from_module_thing(thing, data),
        DumbProjectileBehaviorModule::new,
    )
}

pub(super) fn bridge_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BridgeBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse BridgeBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn bridge_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<BridgeBehaviorModuleData, _, _>(
        "BridgeBehavior",
        module_data,
        |data| BridgeBehavior::from_module_thing(thing, data),
        BridgeBehaviorModule::new,
    )
}

pub(super) fn bridge_scaffold_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BridgeScaffoldBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse BridgeScaffoldBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn bridge_scaffold_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<BridgeScaffoldBehaviorModuleData, _, _>(
        "BridgeScaffoldBehavior",
        module_data,
        |data| BridgeScaffoldBehavior::from_module_thing(thing, data),
        BridgeScaffoldBehaviorModule::new,
    )
}

pub(super) fn bridge_tower_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BridgeTowerBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse BridgeTowerBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn bridge_tower_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<BridgeTowerBehaviorModuleData, _, _>(
        "BridgeTowerBehavior",
        module_data,
        |data| BridgeTowerBehavior::from_module_thing(thing, data),
        BridgeTowerBehaviorModule::new,
    )
}

pub(super) fn structure_collapse_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = StructureCollapseUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse StructureCollapseUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn structure_collapse_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<StructureCollapseUpdateModuleData, _, _>(
        "StructureCollapseUpdate",
        module_data,
        |data| {
            StructureCollapseUpdate::new_with_data(
                crate::object::supplied_module_owner(thing.as_ref())?,
                data,
            )
        },
        StructureCollapseUpdateModule::new,
    )
}

pub(super) fn structure_topple_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = StructureToppleUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse StructureToppleUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn structure_topple_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<StructureToppleUpdateModuleData, _, _>(
        "StructureToppleUpdate",
        module_data,
        |data| {
            StructureToppleUpdate::new_with_data(
                crate::object::supplied_module_owner(thing.as_ref())?,
                data,
            )
        },
        StructureToppleUpdateModule::new,
    )
}

pub(super) fn grant_stealth_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = GrantStealthBehaviorModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse GrantStealthBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn grant_stealth_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<GrantStealthBehaviorModuleData, _, _>(
        "GrantStealthBehavior",
        module_data,
        |data| {
            GrantStealthBehavior::new_with_data(
                crate::object::supplied_module_owner(thing.as_ref())?,
                data,
            )
        },
        GrantStealthBehaviorModule::new,
    )
}

pub(super) fn stealth_update_module_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = StealthUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse StealthUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn stealth_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let key = NameKeyGenerator::name_to_key("StealthUpdate");
    match CoreStealthUpdateModule::new_staged(key, module_data.clone(), resolve_owner_id(&thing)) {
        Ok(module) => Box::new(module),
        Err(error) => failed_initialization_module("StealthUpdate", module_data, error),
    }
}

pub(super) fn transition_damage_fx_module_data_factory(
    ini: Option<&mut INI>,
) -> Box<dyn ModuleData> {
    let mut data = TransitionDamageFXModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse TransitionDamageFX module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn transition_damage_fx_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    match TransitionDamageFX::from_module_thing(thing, module_data.clone()) {
        Ok(behavior) => Box::new(TransitionDamageFXModule::new(behavior)),
        Err(error) => {
            failed_initialization_module("TransitionDamageFX", module_data, error.to_string())
        }
    }
}

pub(super) fn emp_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = EMPUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse EMPUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn emp_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<EMPUpdateModuleData, _, _>(
        "EMPUpdate",
        module_data,
        |data| {
            EMPUpdate::new_with_data(crate::object::supplied_module_owner(thing.as_ref())?, data)
        },
        EMPUpdateModule::new,
    )
}

pub(super) fn bone_fx_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BoneFXUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse BoneFXUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn bone_fx_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let owner_id = resolve_owner_id(&thing);
    with_module_data::<BoneFXUpdateModuleData>("BoneFXUpdate", module_data, |module_data| {
        let behavior = BoneFXUpdate::new(owner_id, module_data.clone());
        Box::new(BoneFXUpdateModule::new(
            behavior,
            &AsciiString::from("BoneFXUpdate"),
            module_data,
        ))
    })
}

pub(super) fn bone_fx_damage_data_factory(_ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    Box::new(DamageModuleData::default())
}

pub(super) fn bone_fx_damage_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let owner_id = resolve_owner_id(&thing);
    with_module_data::<DamageModuleData>("BoneFXDamage", module_data, |module_data| {
        let behavior = BoneFXDamage::new(owner_id);
        Box::new(BoneFXDamageModule::new(
            behavior,
            &AsciiString::from("BoneFXDamage"),
            module_data,
        ))
    })
}

pub(super) fn spawn_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = SpawnBehaviorModuleData::new();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse SpawnBehavior module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn spawn_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<SpawnBehaviorModuleData, _, _>(
        "SpawnBehavior",
        module_data,
        |data| {
            let id = resolve_owner_id(&thing);
            if id == crate::common::INVALID_ID {
                return Err("SpawnBehavior requires an object ID".into());
            }
            SpawnBehavior::new_with_data(id, data)
        },
        SpawnBehaviorModule::new,
    )
}

pub(super) fn particle_uplink_cannon_update_data_factory(
    ini: Option<&mut INI>,
) -> Box<dyn ModuleData> {
    let mut data = ParticleUplinkCannonUpdateModuleData::default();
    if let Some(ini) = ini
        && let Err(err) = data.parse_from_ini(ini)
    {
        warn!(
            "Failed to parse ParticleUplinkCannonUpdate module data at line {}: {}",
            ini.get_line_num(),
            err
        );
    }
    Box::new(data)
}

pub(super) fn particle_uplink_cannon_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    wrapped_behavior::<ParticleUplinkCannonUpdateModuleData, _, _>(
        "ParticleUplinkCannonUpdate",
        module_data,
        |data| {
            ParticleUplinkCannonUpdate::new_with_data(
                crate::object::supplied_module_owner(thing.as_ref())?,
                data,
            )
        },
        ParticleUplinkCannonUpdateModule::new,
    )
}
