//! Authored SpecialPowerModule, HackerDisableBuilding, charge-plant,
//! leftover SpecialAbilityUpdate trigger sound, and capture metadata.

use super::parsing::{
    has_kind_token, parse_bool, parse_optional_attr, parse_percent_to_real,
    parse_strict_nonnegative_real, parse_strict_u32, parse_strict_usize, parse_stripped_bool,
    parse_stripped_nonnegative_real, parse_stripped_unsigned_prefix, strip_comment,
    trimmed_nonempty,
};
use super::*;
use game_engine::common::ini::ini_science::{ScienceType, get_science_store};
use game_engine::common::rts::special_power::{
    SCIENCE_INVALID, SpecialPowerStore, get_special_power_store,
};
use game_engine::common::thing::receiving_module_content::ReceivingModuleContent;

fn with_power_store<R>(
    receiving: Option<&ReceivingModuleContent>,
    f: impl FnOnce(&SpecialPowerStore) -> R,
) -> R {
    if let Some(content) = receiving {
        f(&content.action_definitions().powers)
    } else {
        let standalone = get_special_power_store();
        f(&standalone)
    }
}

fn resolve_required_science(
    required_science: i32,
    receiving: Option<&ReceivingModuleContent>,
) -> Option<Option<String>> {
    if required_science == SCIENCE_INVALID {
        return Some(None);
    }
    if let Some(content) = receiving {
        content
            .science_name(required_science)
            .map(|name| Some(name.to_string()))
    } else {
        get_science_store()
            .get_internal_name_for_science(ScienceType(required_science))
            .map(|science| Some(science.as_str().to_string()))
    }
}

/// Retain generic C++ `SpecialPowerModule` interfaces in Object INI
/// declaration order.
pub(super) fn apply_authored_special_power_module_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    receiving: Option<&ReceivingModuleContent>,
) {
    use crate::command_system::special_power_type_from_template_name;
    use crate::game_logic::{
        CashHackModuleMetadata, SpecialPowerModuleKind, SpecialPowerModuleMetadata,
    };
    use game_engine::common::ini::parse_decimal_integer_prefix;

    if receiving.is_none() {
        template.power_plant.energy_production =
            GameLogic::object_definition_attr(definition, "energyproduction")
                .and_then(|value| parse_decimal_integer_prefix(&value));
    }
    template.construction.max_simultaneous_link_key =
        GameLogic::object_definition_attr(definition, "maxsimultaneouslinkkey")
            .map(|value| strip_comment(&value).to_string())
            .filter(|value| !value.is_empty());
    // C++ ThingTemplate::parseMaxSimultaneous: numeric UnsignedShort or
    // DeterminedBySuperweaponRestriction (stores 0 + the restriction bool).
    if let Some(value) = GameLogic::object_definition_attr(definition, "maxsimultaneousoftype") {
        let token = strip_comment(&value);
        if token.eq_ignore_ascii_case("DeterminedBySuperweaponRestriction") {
            template.construction.max_simultaneous_determined_by_superweapon_restriction = true;
            template.construction.max_simultaneous_of_type = 0;
        } else if let Some(n) =
            parse_decimal_integer_prefix(token).and_then(|v| u16::try_from(v).ok())
        {
            template.construction.max_simultaneous_of_type = n;
            template.construction.max_simultaneous_determined_by_superweapon_restriction = false;
        }
    }

    template.powers.special_power_modules.clear();
    template.powers.cash_hack_module = None;
    template.powers.defector_detection_frames = None;
    with_power_store(receiving, |power_store| {
        for (source_index, module) in definition.behavior_modules.iter().enumerate() {
            let Some(module_kind) =
                SpecialPowerModuleKind::from_behavior_class_name(&module.class_name)
            else {
                continue;
            };
            if module_kind == SpecialPowerModuleKind::CashHackSpecialPower
                && template.powers.cash_hack_module.is_none()
            {
                let default_amount_to_steal = module
                    .attribute("MoneyAmount")
                    .and_then(|value| parse_decimal_integer_prefix(strip_comment(value)))
                    .unwrap_or(0);
                let mut upgrades = Vec::new();
                if let Some(raw_upgrades) = module.attribute("UpgradeMoneyAmount") {
                    for raw_line in raw_upgrades.lines() {
                        let line = strip_comment(raw_line);
                        let mut parts = line.split_whitespace();
                        if let (Some(science), Some(amount_tok)) = (parts.next(), parts.next()) {
                            if let Some(amount) = parse_decimal_integer_prefix(amount_tok) {
                                upgrades.push((science.to_string(), amount));
                            }
                        }
                    }
                }
                template.powers.cash_hack_module = Some(CashHackModuleMetadata {
                    default_amount_to_steal,
                    upgrades,
                });
            }
            let Some(raw_template_name) = module.attribute("SpecialPowerTemplate") else {
                continue;
            };
            let Some(power) = power_store.find_template(strip_comment(raw_template_name)) else {
                continue;
            };
            if module_kind == SpecialPowerModuleKind::DefectorSpecialPower
                && template.powers.defector_detection_frames.is_none()
            {
                template.powers.defector_detection_frames = Some(power.detection_time);
            }
            // The C++ module points at a live ScienceTemplate; do not weaken
            // an unresolved science prerequisite into `None`.
            let Some(required_science) =
                resolve_required_science(power.required_science, receiving)
            else {
                continue;
            };

            let parsed = (|| -> Option<SpecialPowerModuleMetadata> {
                Some(SpecialPowerModuleMetadata {
                    source_index: source_index.min(u32::MAX as usize) as u32,
                    module_tag: module.module_tag.clone(),
                    module_kind,
                    special_power_template: power.name.clone(),
                    special_power_template_id: power.id,
                    command_power: special_power_type_from_template_name(&power.name),
                    reload_time_frames: power.reload_time,
                    required_science,
                    public_timer: power.public_timer,
                    shared_n_sync: power.shared_n_sync,
                    shortcut_power: power.shortcut_power,
                    update_module_starts_attack: parse_optional_attr(
                        module,
                        "UpdateModuleStartsAttack",
                        parse_stripped_bool,
                        false,
                    )?,
                    starts_paused: parse_optional_attr(
                        module,
                        "StartsPaused",
                        parse_stripped_bool,
                        false,
                    )?,
                    scripted_special_power_only: parse_optional_attr(
                        module,
                        "ScriptedSpecialPowerOnly",
                        parse_stripped_bool,
                        false,
                    )?,
                    // CashBountyPower.cpp:84 `Bounty` uses INI::parsePercentToReal.
                    cash_bounty: match module.attribute("Bounty") {
                        Some(value) if module_kind == SpecialPowerModuleKind::CashBountyPower => {
                            Some(parse_percent_to_real(value)?)
                        }
                        _ => None,
                    },
                    // OCLSpecialPower.cpp:80 `ReferenceObject`, only on the OCL subclass.
                    reference_object: if module_kind == SpecialPowerModuleKind::OclSpecialPower {
                        module
                            .attribute("ReferenceObject")
                            .map(|value| strip_comment(value).to_string())
                            .filter(|value| !value.is_empty())
                    } else {
                        None
                    },
                })
            })();
            if let Some(parsed) = parsed {
                template.powers.special_power_modules.push(parsed);
            }
        }
    });
}

/// Retain a complete `SPECIAL_HACKER_DISABLE_BUILDING` module pair (Hacker or
/// Microwave retail identity, both C++ enum `SPECIAL_HACKER_DISABLE_BUILDING`).
pub(super) fn apply_authored_hacker_disable_building_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    receiving: Option<&ReceivingModuleContent>,
) {
    use crate::command_system::{
        SpecialPowerType as HostSpecialPowerType, special_power_type_from_template_name,
    };
    use crate::game_logic::HackerDisableBuildingMetadata;
    use game_engine::common::rts::special_power::SpecialPowerType;

    const DEFAULT_ABILITY_RANGE: f32 = 10_000_000.0;

    template.powers.hacker_disable_building = None;
    with_power_store(receiving, |power_store| {
        let abilities: Vec<_> = definition
            .behavior_modules
            .iter()
            .filter_map(|module| {
                module
                    .class_name
                    .eq_ignore_ascii_case("SpecialAbility")
                    .then_some(module)
                    .and_then(|module| {
                        let raw = module.attribute("SpecialPowerTemplate")?.trim();
                        let power = power_store.find_template(raw)?;
                        (power.power_type == SpecialPowerType::HackerDisableBuilding
                            && matches!(
                                special_power_type_from_template_name(&power.name),
                                Some(HostSpecialPowerType::HackerDisableBuilding)
                                    | Some(HostSpecialPowerType::MicrowaveDisableBuilding)
                            ))
                        .then_some((module, power))
                    })
            })
            .collect();
        let [(ability, power)] = abilities.as_slice() else {
            return;
        };

        // The update must name this exact SpecialPowerTemplate, not merely a
        // second template sharing the HDB enum.
        let updates: Vec<_> = definition
            .behavior_modules
            .iter()
            .filter(|module| {
                module
                    .class_name
                    .eq_ignore_ascii_case("SpecialAbilityUpdate")
            })
            .filter(|module| {
                module
                    .attribute("SpecialPowerTemplate")
                    .and_then(|raw| power_store.find_template(raw.trim()))
                    .is_some_and(|candidate| candidate.id == power.id)
            })
            .collect();
        let [update] = updates.as_slice() else {
            return;
        };

        let Some(required_science) = resolve_required_science(power.required_science, receiving)
        else {
            return;
        };

        let parse = || -> Option<HackerDisableBuildingMetadata> {
            let dur =
                |key: &str| parse_optional_attr(update, key, parse_stripped_unsigned_prefix, 0);
            Some(HackerDisableBuildingMetadata {
                special_power_template: power.name.clone(),
                update_module_starts_attack: parse_optional_attr(
                    ability,
                    "UpdateModuleStartsAttack",
                    parse_stripped_bool,
                    false,
                )?,
                starts_paused: parse_optional_attr(
                    ability,
                    "StartsPaused",
                    parse_stripped_bool,
                    false,
                )?,
                scripted_special_power_only: parse_optional_attr(
                    ability,
                    "ScriptedSpecialPowerOnly",
                    parse_stripped_bool,
                    false,
                )?,
                reload_time_frames: power.reload_time,
                required_science,
                shared_n_sync: power.shared_n_sync,
                start_ability_range: parse_optional_attr(
                    update,
                    "StartAbilityRange",
                    parse_stripped_nonnegative_real,
                    DEFAULT_ABILITY_RANGE,
                )?,
                ability_abort_range: parse_optional_attr(
                    update,
                    "AbilityAbortRange",
                    parse_stripped_nonnegative_real,
                    DEFAULT_ABILITY_RANGE,
                )?,
                // `SpecialAbilityUpdateModuleData` defaults this to Yes.
                approach_requires_los: parse_optional_attr(
                    update,
                    "ApproachRequiresLOS",
                    parse_stripped_bool,
                    true,
                )?,
                unpack_time_ms: dur("UnpackTime")?,
                preparation_time_ms: dur("PreparationTime")?,
                persistent_prep_time_ms: dur("PersistentPrepTime")?,
                effect_duration_ms: dur("EffectDuration")?,
                pack_time_ms: dur("PackTime")?,
                pack_unpack_variation_factor: parse_optional_attr(
                    update,
                    "PackUnpackVariationFactor",
                    parse_stripped_nonnegative_real,
                    0.0,
                )?,
                persistence_requires_recharge: parse_optional_attr(
                    update,
                    "PersistenceRequiresRecharge",
                    parse_stripped_bool,
                    false,
                )?,
            })
        };
        template.powers.hacker_disable_building = parse();
    });
}

/// Retain authored Burton/TNT `SpecialAbilityUpdate` pack/unpack/flee data.
/// C++ `SpecialAbilityUpdateModuleData` (`SpecialAbilityUpdate.h:113`).
pub(super) fn apply_authored_charge_plant_metadata(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    fn is_charge_plant_power(name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        name.contains("timedcharges")
            || name.contains("remotecharges")
            || name.contains("tntattack")
    }

    template.powers.charge_plant_abilities.clear();
    for module in &definition.behavior_modules {
        if !module
            .class_name
            .eq_ignore_ascii_case("SpecialAbilityUpdate")
        {
            continue;
        }
        let Some(power) = module
            .attribute("SpecialPowerTemplate")
            .map(str::trim)
            .filter(|name| !name.is_empty() && is_charge_plant_power(name))
        else {
            continue;
        };
        template
            .powers.charge_plant_abilities
            .push(ChargePlantAbilityMetadata {
                special_power_template: power.to_string(),
                unpack_time_ms: module
                    .attribute("UnpackTime")
                    .and_then(parse_strict_u32)
                    .unwrap_or(0),
                pack_time_ms: module
                    .attribute("PackTime")
                    .and_then(parse_strict_u32)
                    .unwrap_or(0),
                pack_unpack_variation_factor: module
                    .attribute("PackUnpackVariationFactor")
                    .and_then(parse_strict_nonnegative_real)
                    .unwrap_or(0.0),
                flee_range_after_completion: module
                    .attribute("FleeRangeAfterCompletion")
                    .and_then(parse_strict_nonnegative_real)
                    .unwrap_or(0.0),
                flip_object_after_unpacking: module
                    .attribute("FlipOwnerAfterUnpacking")
                    .and_then(parse_bool)
                    == Some(true),
                flip_object_after_packing: module
                    .attribute("FlipOwnerAfterPacking")
                    .and_then(parse_bool)
                    == Some(true),
                special_object: module
                    .attribute("SpecialObject")
                    .and_then(|value| value.split_whitespace().next())
                    .filter(|name| !name.eq_ignore_ascii_case("None"))
                    .map(str::to_owned),
                max_special_objects: module
                    .attribute("MaxSpecialObjects")
                    .and_then(|value| value.split_whitespace().next())
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1),
                special_objects_persistent: module
                    .attribute("SpecialObjectsPersistent")
                    .and_then(|value| value.split_whitespace().next())
                    .and_then(parse_bool)
                    == Some(true),
            });
    }
}

/// C++ `SpecialAbilityUpdateModuleData::m_triggerSound` (INI `TriggerSound`).
/// Retail Lotus steal/disable author `BlackLotusTrigger`.
pub(super) fn apply_authored_special_ability_trigger_sound(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
) {
    template.powers.leftover_sa_trigger_sound = None;
    for module in &definition.behavior_modules {
        if !module
            .class_name
            .eq_ignore_ascii_case("SpecialAbilityUpdate")
        {
            continue;
        }
        let Some(power) = module
            .attribute("SpecialPowerTemplate")
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let lower = power.to_ascii_lowercase();
        if !(lower.contains("stealcash") || lower.contains("disablevehicle")) {
            continue;
        }
        if let Some(sound) = module.attribute("TriggerSound").and_then(trimmed_nonempty) {
            template.powers.leftover_sa_trigger_sound = Some(sound);
        }
    }
}

fn clear_capture_metadata(template: &mut ThingTemplate) {
    template.capture.starts_paused = false;
    template.capture.upgrade_trigger = None;
    template.capture.start_ability_range = None;
    template.capture.unpack_time_ms = None;
    template.capture.preparation_time_ms = None;
    template.capture.do_fx = false;
    template.capture.pack_time_ms = None;
    template.capture.pack_unpack_variation_factor = 0.0;
    template.capture.unpack_sound = None;
    template.capture.pack_sound = None;
    template.capture.trigger_sound = None;
}

/// Retain the small exact data slice consumed by C++
/// `ActionManager::canCaptureBuilding`.
pub(super) fn apply_authored_capture_metadata(
    template: &mut ThingTemplate,
    kind_of: &str,
    definition: &ObjectDefinition,
) {
    use crate::game_logic::CapturePowerKind;

    template.capture.capturable = has_kind_token(kind_of, "capturable");
    template.capture.immune_to_capture = has_kind_token(kind_of, "immune_to_capture");
    template.transport.garrison_contain_max = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("GarrisonContain"))
        .and_then(|module| module.attribute("ContainMax"))
        .and_then(parse_strict_usize);

    // Only `SpecialAbility` grants the SpecialPower interface queried by C++;
    // multiple distinct capture powers on one object are rejected.
    let mut power = CapturePowerKind::None;
    for module in &definition.behavior_modules {
        if !module.class_name.eq_ignore_ascii_case("SpecialAbility") {
            continue;
        }
        let candidate = module
            .attribute("SpecialPowerTemplate")
            .map(CapturePowerKind::from_special_power_template)
            .unwrap_or(CapturePowerKind::None);
        if candidate == CapturePowerKind::None {
            continue;
        }
        if power != CapturePowerKind::None && power != candidate {
            template.capture.power = CapturePowerKind::None;
            clear_capture_metadata(template);
            return;
        }
        power = candidate;
    }

    template.capture.power = power;
    clear_capture_metadata(template);
    if power == CapturePowerKind::None {
        return;
    }

    for module in &definition.behavior_modules {
        let module_power = module
            .attribute("SpecialPowerTemplate")
            .map(CapturePowerKind::from_special_power_template)
            .unwrap_or(CapturePowerKind::None);
        if module_power != power {
            continue;
        }
        if module.class_name.eq_ignore_ascii_case("SpecialAbility") {
            template.capture.starts_paused =
                module.attribute("StartsPaused").and_then(parse_bool) == Some(true);
        } else if module
            .class_name
            .eq_ignore_ascii_case("SpecialAbilityUpdate")
        {
            template.capture.start_ability_range = module
                .attribute("StartAbilityRange")
                .and_then(parse_strict_nonnegative_real);
            template.capture.unpack_time_ms =
                module.attribute("UnpackTime").and_then(parse_strict_u32);
            template.capture.preparation_time_ms = module
                .attribute("PreparationTime")
                .and_then(parse_strict_u32);
            template.capture.do_fx = module
                .attribute("DoCaptureFX")
                .and_then(|value| game_engine::common::ini::INI::parse_bool(value.trim()).ok())
                .unwrap_or_default();
            template.capture.pack_time_ms = module.attribute("PackTime").and_then(parse_strict_u32);
            template.capture.pack_unpack_variation_factor = module
                .attribute("PackUnpackVariationFactor")
                .and_then(parse_strict_nonnegative_real)
                .unwrap_or(0.0);
            template.capture.unpack_sound =
                module.attribute("UnpackSound").and_then(trimmed_nonempty);
            template.capture.pack_sound = module.attribute("PackSound").and_then(trimmed_nonempty);
            template.capture.trigger_sound =
                module.attribute("TriggerSound").and_then(trimmed_nonempty);
        } else if module
            .class_name
            .eq_ignore_ascii_case("UnpauseSpecialPowerUpgrade")
        {
            template.capture.upgrade_trigger =
                module.attribute("TriggeredBy").and_then(trimmed_nonempty);
        }
    }
}
