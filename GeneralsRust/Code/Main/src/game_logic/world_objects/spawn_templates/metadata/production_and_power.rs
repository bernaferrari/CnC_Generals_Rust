//! Authored supply collector, production exit, create-module, overcharge,
//! and power-plant update metadata.

use super::parsing::{
    parse_bool, parse_coord3, parse_cxx_int, parse_duration_frames_prefix, parse_optional_attr,
    parse_percent_to_real, parse_strict_duration_frames, parse_stripped_duration_frames_prefix,
    parse_trimmed, parse_unsigned_prefix, trimmed_nonempty,
};
use super::*;

/// Retain exact `SupplyTruckAIUpdate` / `ChinookAIUpdate` / `WorkerAIUpdate`
/// data. A generic HARVESTER KindOf is insufficient on its own.
pub(super) fn apply_authored_supply_truck_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::SupplyTruckMetadata;

    let modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| {
            let class = module.class_name.as_str();
            class.eq_ignore_ascii_case("SupplyTruckAIUpdate")
                || class.eq_ignore_ascii_case("ChinookAIUpdate")
                || class.eq_ignore_ascii_case("WorkerAIUpdate")
        })
        .collect();
    template.ai.worker_ai_update = matches!(
        modules.as_slice(),
        [module] if module.class_name.eq_ignore_ascii_case("WorkerAIUpdate")
    );
    let [module] = modules.as_slice() else {
        template.docking.supply_truck_metadata = None;
        template.audio.supplies_depleted_voice.clear();
        return;
    };
    template.audio.supplies_depleted_voice = module
        .attribute("SuppliesDepletedVoice")
        .unwrap_or("")
        .trim()
        .to_string();
    template.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: module
            .attribute("MaxBoxes")
            .and_then(parse_trimmed::<i32>)
            .unwrap_or(0),
        warehouse_scan_distance: module
            .attribute("SupplyWarehouseScanDistance")
            .and_then(parse_trimmed::<f32>)
            .filter(|value| value.is_finite())
            // SupplyTruckAIUpdateModuleData ctor: m_warehouseScanDistance = 100.
            .unwrap_or(100.0),
        warehouse_delay_frames: module
            .attribute("SupplyWarehouseActionDelay")
            .and_then(parse_strict_duration_frames)
            .unwrap_or(0),
        center_delay_frames: module
            .attribute("SupplyCenterActionDelay")
            .and_then(parse_strict_duration_frames)
            .unwrap_or(0),
        upgraded_supply_boost: module
            .attribute("UpgradedSupplyBoost")
            .and_then(parse_trimmed::<u32>)
            .unwrap_or(0),
    });
}

/// Retain the first admitted production-exit declaration from Object INI.
pub(super) fn apply_authored_production_exit_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::{ProductionExitMetadata, ProductionExitStyle};

    // Object::getObjectExitInterface selects the first admitted behavior.
    let Some(module) = definition.behavior_modules.iter().find(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("QueueProductionExitUpdate")
            || module
                .class_name
                .eq_ignore_ascii_case("DefaultProductionExitUpdate")
            || module
                .class_name
                .eq_ignore_ascii_case("SupplyCenterProductionExitUpdate")
    }) else {
        template.construction.production_exit_metadata = None;
        return;
    };

    let style = if module
        .class_name
        .eq_ignore_ascii_case("QueueProductionExitUpdate")
    {
        ProductionExitStyle::Queue
    } else if module
        .class_name
        .eq_ignore_ascii_case("SupplyCenterProductionExitUpdate")
    {
        ProductionExitStyle::SupplyCenter
    } else {
        ProductionExitStyle::Default
    };
    let metadata = (|| -> Option<ProductionExitMetadata> {
        // Both C++ module constructors zero these coordinates.
        let unit_create_point =
            parse_optional_attr(module, "UnitCreatePoint", parse_coord3, [0.0, 0.0, 0.0])?;
        let natural_rally_point =
            parse_optional_attr(module, "NaturalRallyPoint", parse_coord3, [0.0, 0.0, 0.0])?;
        let base = ProductionExitMetadata {
            style,
            unit_create_point,
            natural_rally_point,
            exit_delay_frames: 0,
            allow_airborne_creation: false,
            initial_burst: 0,
            use_spawn_rally_point: false,
            grant_temporary_stealth_frames: 0,
        };
        match style {
            ProductionExitStyle::Queue => Some(ProductionExitMetadata {
                exit_delay_frames: parse_optional_attr(
                    module,
                    "ExitDelay",
                    parse_duration_frames_prefix,
                    0,
                )?,
                allow_airborne_creation: parse_optional_attr(
                    module,
                    "AllowAirborneCreation",
                    parse_bool,
                    false,
                )?,
                initial_burst: parse_optional_attr(
                    module,
                    "InitialBurst",
                    parse_unsigned_prefix,
                    0,
                )?,
                ..base
            }),
            ProductionExitStyle::Default => Some(ProductionExitMetadata {
                use_spawn_rally_point: parse_optional_attr(
                    module,
                    "UseSpawnRallyPoint",
                    parse_bool,
                    false,
                )?,
                ..base
            }),
            ProductionExitStyle::SupplyCenter => Some(ProductionExitMetadata {
                grant_temporary_stealth_frames: parse_optional_attr(
                    module,
                    "GrantTemporaryStealth",
                    parse_duration_frames_prefix,
                    0,
                )?,
                ..base
            }),
        }
    })();
    template.construction.production_exit_metadata = metadata;
}

/// C++ Create modules authored on the Object INI (not template-name heuristics).
pub(super) fn apply_authored_create_modules(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    let has_module = |class_name: &str| {
        definition
            .behavior_modules
            .iter()
            .any(|module| module.class_name.eq_ignore_ascii_case(class_name))
    };

    template.upgrades.grant_upgrade_creates = definition
        .behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case("GrantUpgradeCreate"))
        .filter_map(|module| {
            let upgrade_name = module
                .attribute("UpgradeToGrant")
                .and_then(trimmed_nonempty)?;
            let exempt = module
                .attribute("ExemptStatus")
                .map(|s| s.to_ascii_uppercase())
                .unwrap_or_default();
            Some(crate::game_logic::GrantUpgradeCreateMetadata {
                upgrade_name,
                exempt_under_construction: exempt.contains("UNDER_CONSTRUCTION"),
            })
        })
        .collect();

    template.weapons.lock_weapon_slot = definition.behavior_modules.iter().find_map(|module| {
        if !module.class_name.eq_ignore_ascii_case("LockWeaponCreate") {
            return None;
        }
        let slot = module
            .attribute("SlotToLock")
            .unwrap_or("PRIMARY_WEAPON")
            .trim()
            .to_ascii_uppercase();
        match slot.as_str() {
            "PRIMARY" | "PRIMARY_WEAPON" => Some(0),
            "SECONDARY" | "SECONDARY_WEAPON" => Some(1),
            "TERTIARY" | "TERTIARY_WEAPON" => Some(2),
            _ => Some(0),
        }
    });

    template.modules.has_preorder_create = has_module("PreorderCreate");
    template.modules.has_special_power_create = has_module("SpecialPowerCreate");
    template.modules.has_supply_center_create = has_module("SupplyCenterCreate");
    template.modules.has_supply_warehouse_create = has_module("SupplyWarehouseCreate");
}

/// Retain the exact Object INI data C++ `OverchargeBehavior` consumes.
pub(super) fn apply_authored_overcharge_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::OverchargeBehaviorMetadata;

    // `EnergyBonus` belongs to ThingTemplate rather than the Behavior; a
    // malformed present field rejects the whole live behavior.
    template.power_plant.energy_bonus = match GameLogic::object_definition_attr(definition, "energybonus") {
        Some(value) => match parse_cxx_int(&value) {
            Some(value) => Some(value),
            None => {
                template.power_plant.overcharge_behavior = None;
                return;
            }
        },
        None => None,
    };

    let modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case("OverchargeBehavior"))
        .collect();
    let [module] = modules.as_slice() else {
        template.power_plant.overcharge_behavior = None;
        return;
    };

    let parse = || -> Option<OverchargeBehaviorMetadata> {
        Some(OverchargeBehaviorMetadata {
            health_percent_to_drain_per_second: parse_optional_attr(
                module,
                "HealthPercentToDrainPerSecond",
                parse_percent_to_real,
                0.0,
            )?,
            not_allowed_when_health_below_percent: parse_optional_attr(
                module,
                "NotAllowedWhenHealthBelowPercent",
                parse_percent_to_real,
                0.0,
            )?,
        })
    };
    template.power_plant.overcharge_behavior = parse();
}

/// Retain the exact `PowerPlantUpdate` interface used by
/// `OverchargeBehavior::enable` solely for its rod model conditions.
pub(super) fn apply_authored_power_plant_update_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::PowerPlantUpdateMetadata;

    let modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case("PowerPlantUpdate"))
        .collect();
    let [module] = modules.as_slice() else {
        template.power_plant.power_plant_update = None;
        return;
    };

    template.power_plant.power_plant_update = parse_optional_attr(
        module,
        "RodsExtendTime",
        parse_stripped_duration_frames_prefix,
        0,
    )
    .map(|rods_extend_time_frames| PowerPlantUpdateMetadata {
        rods_extend_time_frames,
    });
}
