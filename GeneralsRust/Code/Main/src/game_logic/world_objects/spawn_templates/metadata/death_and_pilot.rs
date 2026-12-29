//! Authored structure death, eject-pilot die, rebuild-hole die, pilot
//! veterancy/find-vehicle, veterancy-gain create, and temporary weapon metadata.

use super::parsing::{
    parse_bool, parse_starting_level, parse_yes_no_bool, split_flag_tokens, strip_comment,
    tokenize_kind_of, trimmed_nonempty,
};
use super::*;

/// C++ creates these update/Die interfaces only for authored module rows.
pub(super) fn apply_authored_structure_death_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    template.destruction.authored_structure_topple = definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("StructureToppleUpdate")
    });
    template.destruction.structure_topple_definition = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("StructureToppleUpdate"))
        .map(|module| {
            crate::game_logic::host_structure_topple::definition::StructureToppleDefinition::from_module(
                module,
            )
            .map(std::sync::Arc::new)
        });
    template.destruction.authored_structure_collapse = definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("StructureCollapseUpdate")
    });
}

/// Retain the exact retail `VeterancyCrateCollide IsPilot` behavior used by
/// `AmericaInfantryPilot` to re-crew an unmanned vehicle.
pub(super) fn apply_authored_pilot_veterancy_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::VeterancyCrateCollideMetadata;

    fn exactly_one_kind_token(value: &str, expected: &str) -> bool {
        let mut tokens = tokenize_kind_of(value);
        let Some(token) = tokens.next() else {
            return false;
        };
        token.eq_ignore_ascii_case(expected) && tokens.next().is_none()
    }

    // Duplicate pilot behaviors have cumulative C++ semantics the bounded
    // re-crew path cannot safely collapse.
    let pilot_modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("VeterancyCrateCollide")
                && module.attribute("IsPilot").and_then(parse_bool) == Some(true)
        })
        .collect();
    let [module] = pilot_modules.as_slice() else {
        template.destruction.veterancy_crate_collide = None;
        return;
    };

    let gain_modules: Vec<_> = definition
        .behavior_modules
        .iter()
        .filter(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("VeterancyGainCreate")
        })
        .collect();
    let starting_level = match gain_modules.as_slice() {
        [gain] => gain
            .attribute("StartingLevel")
            .and_then(parse_starting_level),
        _ => None,
    };

    let effect_range = module
        .attribute("EffectRange")
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite());
    template.destruction.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: module
            .attribute("RequiredKindOf")
            .is_some_and(|value| exactly_one_kind_token(value, "VEHICLE")),
        forbidden_kind_of_dozer: module
            .attribute("ForbiddenKindOf")
            .is_some_and(|value| exactly_one_kind_token(value, "DOZER")),
        effect_range,
        adds_owner_veterancy: module.attribute("AddsOwnerVeterancy").and_then(parse_bool)
            == Some(true),
        starting_level,
    });
}

/// Retain a single authored `PilotFindVehicleUpdate` module.
pub(super) fn apply_authored_pilot_find_vehicle(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use game_engine::common::ini::INI;

    let mut modules = definition.behavior_modules.iter().filter(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("PilotFindVehicleUpdate")
    });
    template.destruction.pilot_find_vehicle = (|| {
        let module = modules.next()?;
        if modules.next().is_some() {
            return None;
        }
        let scan_frames = module.attribute("ScanRate").map_or(Some(0), |value| {
            INI::parse_duration_unsigned_int(value.trim()).ok()
        })?;
        let read_real = |name, default| {
            module.attribute(name).map_or(Some(default), |value| {
                INI::parse_real(value.trim())
                    .ok()
                    .filter(|value| value.is_finite())
            })
        };
        Some(crate::game_logic::PilotFindVehicleMetadata {
            scan_frames,
            scan_range: read_real("ScanRange", 0.0)?,
            min_health: read_real("MinHealth", 0.5)?,
        })
    })();
}

/// C++ `VeterancyGainCreate` modules: StartingLevel + optional ScienceRequired.
pub(super) fn apply_authored_veterancy_gain_create(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    template.upgrades.veterancy_gain_creates = definition
        .behavior_modules
        .iter()
        .filter(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("VeterancyGainCreate")
        })
        .map(|module| crate::game_logic::VeterancyGainCreateMetadata {
            starting_level: module
                .attribute("StartingLevel")
                .and_then(parse_starting_level)
                .unwrap_or(VeterancyLevel::Rookie),
            science_required: module
                .attribute("ScienceRequired")
                .and_then(trimmed_nonempty),
        })
        .collect();
}

/// Retain one C++ `EjectPilotDieModuleData` declaration as typed Object metadata.
pub(super) fn apply_authored_eject_pilot_die_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::{
        EjectPilotCreationList, EjectPilotDeathTypes, EjectPilotDieMetadata,
        EjectPilotExemptStatus, EjectPilotRequiredStatus, EjectPilotVeterancyLevels,
    };

    fn parse_creation_list(value: &str) -> Option<EjectPilotCreationList> {
        match strip_comment(value) {
            value if value.eq_ignore_ascii_case("OCL_EjectPilotOnGround") => {
                Some(EjectPilotCreationList::OnGround)
            }
            value if value.eq_ignore_ascii_case("OCL_EjectPilotViaParachute") => {
                Some(EjectPilotCreationList::ViaParachute)
            }
            _ => None,
        }
    }

    fn parse_duration_ms(value: &str) -> Option<u32> {
        // Active retail blocks omit this field (default 0); non-bare custom
        // durations are not approximated by the compact bridge.
        strip_comment(value).parse::<u32>().ok()
    }

    fn parse_death_types(value: &str) -> EjectPilotDeathTypes {
        let raw_tokens = split_flag_tokens(value);
        let Ok(mask) =
            generals_sim::damage::flag_parsing::parse_death_type_flags_tokens(&raw_tokens)
        else {
            return EjectPilotDeathTypes::Unsupported;
        };
        if Some(mask) == EjectPilotDeathTypes::All.to_mask() {
            EjectPilotDeathTypes::All
        } else if Some(mask) == EjectPilotDeathTypes::AllExceptCrushedAndSplatted.to_mask() {
            EjectPilotDeathTypes::AllExceptCrushedAndSplatted
        } else {
            EjectPilotDeathTypes::Mask(mask)
        }
    }

    fn parse_veterancy_levels(value: &str) -> EjectPilotVeterancyLevels {
        let raw_tokens = split_flag_tokens(value);
        let Ok(mask) =
            generals_sim::damage::flag_parsing::parse_veterancy_level_flags_tokens(&raw_tokens)
        else {
            return EjectPilotVeterancyLevels::Unsupported;
        };
        if Some(mask) == EjectPilotVeterancyLevels::All.to_mask() {
            EjectPilotVeterancyLevels::All
        } else if Some(mask) == EjectPilotVeterancyLevels::AllExceptRegular.to_mask() {
            EjectPilotVeterancyLevels::AllExceptRegular
        } else {
            EjectPilotVeterancyLevels::Mask(mask)
        }
    }

    fn parse_exempt_status(value: &str) -> EjectPilotExemptStatus {
        let raw_tokens = split_flag_tokens(value);
        if raw_tokens.is_empty() {
            return EjectPilotExemptStatus::None;
        }
        let Ok(mask) = generals_sim::damage::flag_parsing::parse_die_status_bits(&raw_tokens)
        else {
            return EjectPilotExemptStatus::Unsupported;
        };
        if mask == 0 {
            EjectPilotExemptStatus::None
        } else if Some(mask) == EjectPilotExemptStatus::Hijacked.to_mask() {
            EjectPilotExemptStatus::Hijacked
        } else {
            EjectPilotExemptStatus::Mask(mask)
        }
    }

    fn parse_required_status(value: &str) -> EjectPilotRequiredStatus {
        let raw_tokens = split_flag_tokens(value);
        if raw_tokens.is_empty() {
            return EjectPilotRequiredStatus::None;
        }
        let Ok(mask) = generals_sim::damage::flag_parsing::parse_die_status_bits(&raw_tokens)
        else {
            return EjectPilotRequiredStatus::Unsupported;
        };
        if mask == 0 {
            EjectPilotRequiredStatus::None
        } else {
            EjectPilotRequiredStatus::Mask(mask)
        }
    }

    let mut eject_modules = definition
        .behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case("EjectPilotDie"));
    let Some(module) = eject_modules.next() else {
        template.destruction.eject_pilot_die = None;
        return;
    };

    // Retain presence for Hijacker even when multiple die modules cannot be
    // losslessly collapsed into one spawned-pilot behavior.
    if eject_modules.next().is_some() {
        template.destruction.eject_pilot_die = Some(EjectPilotDieMetadata {
            invulnerable_time_ms: None,
            death_types: EjectPilotDeathTypes::Unsupported,
            veterancy_levels: EjectPilotVeterancyLevels::Unsupported,
            exempt_status: EjectPilotExemptStatus::Unsupported,
            required_status: EjectPilotRequiredStatus::Unsupported,
            ..EjectPilotDieMetadata::default()
        });
        return;
    }

    template.destruction.eject_pilot_die = Some(EjectPilotDieMetadata {
        ground_creation_list: module
            .attribute("GroundCreationList")
            .and_then(parse_creation_list),
        air_creation_list: module
            .attribute("AirCreationList")
            .and_then(parse_creation_list),
        // Constructor default is 0; the retail 2000ms shield belongs to the OCL.
        invulnerable_time_ms: match module.attribute("InvulnerableTime") {
            Some(value) => parse_duration_ms(value),
            None => Some(0),
        },
        death_types: module
            .attribute("DeathTypes")
            .map(parse_death_types)
            .unwrap_or(EjectPilotDeathTypes::All),
        veterancy_levels: module
            .attribute("VeterancyLevels")
            .map(parse_veterancy_levels)
            .unwrap_or(EjectPilotVeterancyLevels::All),
        exempt_status: module
            .attribute("ExemptStatus")
            .map(parse_exempt_status)
            .unwrap_or(EjectPilotExemptStatus::None),
        required_status: module
            .attribute("RequiredStatus")
            .map(parse_required_status)
            .unwrap_or(EjectPilotRequiredStatus::None),
    });
}

/// Retain one C++ `RebuildHoleExposeDieModuleData` declaration.
pub(super) fn apply_authored_rebuild_hole_expose_die_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    let mut modules = definition.behavior_modules.iter().filter(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("RebuildHoleExposeDie")
    });
    let Some(module) = modules.next() else {
        template.destruction.rebuild_hole_expose = None;
        return;
    };
    let _ = modules.next();

    let hole_name = module
        .attribute("HoleName")
        .map(strip_comment)
        .filter(|name| !name.is_empty())
        .unwrap_or("")
        .to_string();
    if hole_name.is_empty() {
        template.destruction.rebuild_hole_expose = None;
        return;
    }
    template.destruction.rebuild_hole_expose = Some(crate::game_logic::RebuildHoleExposeDieMetadata {
        hole_name,
        hole_max_health: module
            .attribute("HoleMaxHealth")
            .and_then(|value| strip_comment(value).parse::<f32>().ok())
            .unwrap_or(0.0),
        transfer_attackers: module
            .attribute("TransferAttackers")
            .and_then(parse_yes_no_bool)
            .unwrap_or(true),
    });
}

/// Retain exact source data for C++ `FireWeaponWhenDamagedBehavior` and
/// `FireWeaponWhenDeadBehavior` without activating a second live firing path.
pub(super) fn apply_authored_temporary_weapon_behavior_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::host_temporary_weapon_behavior::{
        parse_fire_weapon_when_damaged_metadata, parse_fire_weapon_when_dead_metadata,
    };

    template.weapons.fire_weapon_when_damaged_behaviors = definition
        .behavior_modules
        .iter()
        .enumerate()
        .filter_map(|(source_index, module)| {
            parse_fire_weapon_when_damaged_metadata(module, source_index)
        })
        .collect();
    template.weapons.fire_weapon_when_dead_behaviors = definition
        .behavior_modules
        .iter()
        .enumerate()
        .filter_map(|(source_index, module)| {
            parse_fire_weapon_when_dead_metadata(module, source_index)
        })
        .collect();
}
