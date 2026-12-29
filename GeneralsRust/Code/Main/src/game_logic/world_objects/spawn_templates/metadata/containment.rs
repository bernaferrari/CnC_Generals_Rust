//! Authored DockUpdate, ContainModule, RiderChange, and Parachute metadata.

use super::parsing::{
    parse_bool, parse_duration_frames_prefix, parse_percent_to_real, parse_strict_usize,
    parse_trimmed, tokenize_kind_of, trimmed_non_none, trimmed_nonempty,
};
use super::*;
use crate::assets::BehaviorModuleDefinition;
use crate::game_logic::{
    ContainAdmission, ContainModuleKind, ContainModuleMetadata, DockKind, ParachuteContainMetadata,
    RiderChangeRiderMetadata,
};

fn parse_contain_audio_event(module: &BehaviorModuleDefinition, key: &str) -> String {
    module
        .attribute(key)
        .and_then(trimmed_non_none)
        .unwrap_or_default()
}

/// Decode leftover `AllowInsideKindOf` / `ForbidInsideKindOf` KindOf masks.
/// Infantry / Vehicle / Aircraft drive the coarse admission enum; other
/// leftover-known bits (`HUGE_VEHICLE`, `STRUCTURE`, ...) stay on the module
/// mask and must not fail-close Enter.
fn kind_token_known(token: &str) -> bool {
    game_engine::common::system::kind_of::KindOfMask::from_string(token).is_some()
}

/// C++ GarrisonContain / TransportContain / MobNexusContain ctors (and leftover
/// Defaults) set `m_allowInsideKindOf = KINDOF_INFANTRY`. HelixContain inherits
/// the TransportContain module-data ctor; plain OpenContain allows everything.
fn unauthored_allow_inside_is_infantry(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("GarrisonContain")
        || class_name.eq_ignore_ascii_case("TransportContain")
        || class_name.eq_ignore_ascii_case("HelixContain")
        || class_name.eq_ignore_ascii_case("MobNexusContain")
}

fn parse_leftover_kind_of_mask(raw: Option<&str>) -> u128 {
    let Some(raw) = raw else {
        return 0;
    };
    use game_engine::common::system::kind_of::KindOfMask;
    KindOfMask::parse_ini(KindOfMask::empty(), raw)
        .map(|mask| mask.bits())
        .unwrap_or(0)
}

fn parse_leftover_allow_inside_kind_of(module: &BehaviorModuleDefinition) -> u128 {
    match module.attribute("AllowInsideKindOf") {
        Some(raw) => parse_leftover_kind_of_mask(Some(raw)),
        None if unauthored_allow_inside_is_infantry(&module.class_name) => {
            game_engine::common::system::kind_of::KindOfMask::INFANTRY.bits()
        }
        None => 0,
    }
}

fn parse_admission(module: &BehaviorModuleDefinition) -> ContainAdmission {
    if let Some(raw) = module.attribute("AllowInsideKindOf") {
        let tokens: Vec<&str> = tokenize_kind_of(raw).collect();
        if tokens
            .iter()
            .any(|token| token.eq_ignore_ascii_case("MONEY_HACKER"))
        {
            // Main can faithfully admit this exact one-kind mask. Any
            // combined/forbidden custom mask needs C++'s full KindOf algebra
            // and remains unavailable rather than widening Internet Center entry.
            return if tokens.len() == 1
                && tokens[0].eq_ignore_ascii_case("MONEY_HACKER")
                && module.attribute("ForbidInsideKindOf").is_none()
            {
                ContainAdmission::MoneyHackerOnly
            } else {
                ContainAdmission::Unsupported
            };
        }
    }
    // Un-authored AllowInsideKindOf: leftover/C++ Infantry-only for
    // Garrison/Transport/MobNexus. OpenContain stays AnyMobile.
    let mut allowed = if unauthored_allow_inside_is_infantry(&module.class_name) {
        [true, false, false]
    } else {
        [true, true, true] // infantry, vehicle, aircraft
    };
    if let Some(raw) = module.attribute("AllowInsideKindOf") {
        allowed = [false, false, false];
        for token in tokenize_kind_of(raw) {
            match token.to_ascii_uppercase().as_str() {
                "INFANTRY" => allowed[0] = true,
                "VEHICLE" => allowed[1] = true,
                "AIRCRAFT" => allowed[2] = true,
                "ALL" => allowed = [true, true, true],
                other if kind_token_known(other) => {}
                _ => return ContainAdmission::Unsupported,
            }
        }
    }
    if let Some(raw) = module.attribute("ForbidInsideKindOf") {
        for token in tokenize_kind_of(raw) {
            match token.to_ascii_uppercase().as_str() {
                "INFANTRY" => allowed[0] = false,
                "VEHICLE" => allowed[1] = false,
                "AIRCRAFT" => allowed[2] = false,
                other if kind_token_known(other) => {}
                _ => return ContainAdmission::Unsupported,
            }
        }
    }

    match allowed {
        [true, true, true] => ContainAdmission::AnyMobile,
        [true, false, false] => ContainAdmission::InfantryOnly,
        [true, true, false] => ContainAdmission::InfantryOrVehicle,
        _ => ContainAdmission::Unsupported,
    }
}

fn parse_slots(module: &BehaviorModuleDefinition, name: &str) -> Option<usize> {
    module.attribute(name).and_then(parse_strict_usize)
}

fn model_condition_mask_for(name: &str) -> u128 {
    crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(name)
        .filter(|bit| *bit < 128)
        .map(|bit| 1u128 << bit)
        .unwrap_or(0)
}

/// Retain every representable C++ RiderChange token without inferring rider
/// class from template name. A row is live only when it resolves as a complete
/// authored Locomotor set (every member live, disjoint surfaces).
fn parse_rider_change(
    module: &BehaviorModuleDefinition,
    definition: &ObjectDefinition,
    rider_change_normal_locomotors: Option<&[String]>,
    locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> (Vec<RiderChangeRiderMetadata>, Option<u32>, String, u128) {
    let mut riders = Vec::new();
    let normal_locomotor_binding = rider_change_normal_locomotors.and_then(|names| {
        crate::game_logic::locomotor_bootstrap::resolve_complete_host_locomotor_set(
            names, locomotors,
        )
    });
    let sluggish_names = unambiguous_locomotors_for_set(definition, "SET_SLUGGISH");
    let sluggish_locomotor_binding = sluggish_names.as_deref().and_then(|names| {
        crate::game_logic::locomotor_bootstrap::resolve_complete_host_locomotor_set(
            names, locomotors,
        )
    });

    for slot in 1u8..=8 {
        let key = format!("Rider{slot}");
        let Some(raw) = module.attribute(&key) else {
            continue;
        };
        let fields: Vec<&str> = raw.split_whitespace().collect();
        // C++ parseRiderInfo consumes exactly six positional fields.
        if fields.len() != 6 || fields.iter().any(|field| field.is_empty()) {
            continue;
        }
        let model_condition = fields[1].to_string();
        let object_status = fields[3].to_string();
        let model_condition_mask = model_condition_mask_for(&model_condition);
        let object_status_mask =
            crate::game_logic::host_enum_table_residual::object_status_bit_name_index(
                &object_status,
            )
            .filter(|bit| *bit < 64)
            .map(|bit| 1u64 << bit)
            .unwrap_or(0);
        let weapon_set = fields[2].to_string();
        let command_set = fields[4].to_string();
        let locomotor_set = fields[5].to_string();
        // The active bounded bridge can apply the retail Combat Cycle weapon
        // table only by its authored RiderN index; reject arbitrary spellings
        // or an unimplemented eighth slot.
        let expected_weapon_set = format!("WEAPON_RIDER{slot}");
        let expected_model_condition = format!("RIDER{slot}");
        let expected_object_status = format!("STATUS_RIDER{slot}");
        let set_binding = if locomotor_set.eq_ignore_ascii_case("SET_NORMAL") {
            normal_locomotor_binding.as_ref()
        } else if locomotor_set.eq_ignore_ascii_case("SET_SLUGGISH") {
            sluggish_locomotor_binding.as_ref()
        } else {
            None
        };
        let (active_locomotor_name, active_locomotor_names, active_locomotor_surfaces) =
            set_binding
                .map(|binding| {
                    (
                        Some(binding.representative_name.clone()),
                        binding.locomotor_names.clone(),
                        binding.locomotor_surfaces,
                    )
                })
                .unwrap_or((None, Vec::new(), 0));
        let physical_enter_supported = slot <= 7
            && model_condition_mask != 0
            && object_status_mask != 0
            && model_condition.eq_ignore_ascii_case(&expected_model_condition)
            && weapon_set.eq_ignore_ascii_case(&expected_weapon_set)
            && object_status.eq_ignore_ascii_case(&expected_object_status)
            && !command_set.is_empty()
            && set_binding.is_some();

        riders.push(RiderChangeRiderMetadata {
            slot,
            template_name: fields[0].to_string(),
            model_condition,
            weapon_set,
            object_status,
            command_set,
            locomotor_set,
            active_locomotor_name,
            active_locomotor_names,
            active_locomotor_surfaces,
            model_condition_mask,
            object_status_mask,
            physical_enter_supported,
        });
    }

    let scuttle_delay_frames = match module.attribute("ScuttleDelay") {
        Some(value) => parse_duration_frames_prefix(value),
        // C++ RiderChangeContain defaults to zero frames.
        None => Some(0),
    };
    let scuttle_status = module
        .attribute("ScuttleStatus")
        .unwrap_or("TOPPLED")
        .trim()
        .to_string();
    let scuttle_status_mask = model_condition_mask_for(&scuttle_status);
    (
        riders,
        scuttle_delay_frames,
        scuttle_status,
        scuttle_status_mask,
    )
}

fn classify_dock_kind(class_name: &str) -> Option<DockKind> {
    if class_name.eq_ignore_ascii_case("SupplyCenterDockUpdate") {
        Some(DockKind::SupplyCenter)
    } else if class_name.eq_ignore_ascii_case("SupplyWarehouseDockUpdate") {
        Some(DockKind::SupplyWarehouse)
    } else if class_name.eq_ignore_ascii_case("RailedTransportDockUpdate") {
        Some(DockKind::RailedTransport)
    } else {
        None
    }
}

fn apply_dock_module_fields(
    template: &mut ThingTemplate,
    candidate: DockKind,
    module: &BehaviorModuleDefinition,
) {
    // Retail dock modules author this base field explicitly. Keep test-built /
    // reduced fixtures on the host residual fallback when absent.
    template.docking.dock_number_approach_positions = module
        .attribute("NumberApproachPositions")
        .and_then(parse_trimmed::<i32>);
    if candidate == DockKind::SupplyCenter {
        template.docking.dock_temporary_stealth_frames = module
            .attribute("GrantTemporaryStealth")
            .and_then(|value| {
                game_engine::common::ini::INI::parse_duration_unsigned_int(value).ok()
            })
            .unwrap_or(0);
    }
    if candidate == DockKind::SupplyWarehouse {
        template.docking.dock_starting_boxes = Some(
            module
                .attribute("StartingBoxes")
                .and_then(parse_trimmed::<i32>)
                .unwrap_or(1),
        );
        template.docking.dock_delete_when_empty =
            module.attribute("DeleteWhenEmpty").and_then(parse_bool) == Some(true);
    }
}

fn classify_contain_module(
    module: &BehaviorModuleDefinition,
    template: &mut ThingTemplate,
) -> Option<(ContainModuleKind, Option<usize>)> {
    let class = module.class_name.as_str();
    if class.eq_ignore_ascii_case("TransportContain")
        || class.eq_ignore_ascii_case("HelixContain")
        || class.eq_ignore_ascii_case("OverlordContain")
    {
        Some((ContainModuleKind::Transport, parse_slots(module, "Slots")))
    } else if class.eq_ignore_ascii_case("ParachuteContain") {
        // OpenContain retains ContainMax; one-rider admission is a separate override.
        Some((
            ContainModuleKind::Parachute,
            parse_slots(module, "ContainMax"),
        ))
    } else if class.eq_ignore_ascii_case("RiderChangeContain") {
        Some((ContainModuleKind::RiderChange, parse_slots(module, "Slots")))
    } else if class.eq_ignore_ascii_case("RailedTransportContain") {
        let slots = parse_slots(module, "Slots");
        template.transport.railed_transport_slots = slots;
        Some((ContainModuleKind::RailedTransport, slots))
    } else if class.eq_ignore_ascii_case("GarrisonContain") {
        Some((
            ContainModuleKind::Garrison,
            parse_slots(module, "ContainMax"),
        ))
    } else if class.eq_ignore_ascii_case("InternetHackContain") {
        Some((
            ContainModuleKind::InternetHack,
            parse_slots(module, "Slots"),
        ))
    } else if class.eq_ignore_ascii_case("HealContain") {
        Some((ContainModuleKind::Heal, parse_slots(module, "ContainMax")))
    } else if class.eq_ignore_ascii_case("CaveContain") {
        Some((ContainModuleKind::Cave, parse_slots(module, "ContainMax")))
    } else if class.eq_ignore_ascii_case("TunnelContain") {
        Some((ContainModuleKind::Tunnel, parse_slots(module, "ContainMax")))
    } else {
        None
    }
}

fn parse_parachute_metadata(module: &BehaviorModuleDefinition) -> ParachuteContainMetadata {
    let number = |key: &str, default: f32| {
        module
            .attribute(key)
            .and_then(parse_trimmed::<f32>)
            .unwrap_or(default)
    };
    ParachuteContainMetadata {
        pitch_rate_max: number("PitchRateMax", 0.).to_radians() / 30.,
        roll_rate_max: number("RollRateMax", 0.).to_radians() / 30.,
        low_altitude_damping: number("LowAltitudeDamping", 0.2),
        open_distance: number("ParachuteOpenDist", 0.),
        free_fall_damage_percent: module
            .attribute("FreeFallDamagePercent")
            .and_then(|value| value.trim().trim_end_matches('%').parse::<f32>().ok())
            .map(|value| value / 100.)
            .unwrap_or(0.5),
        kill_when_landing_in_water_slop: number("KillWhenLandingInWaterSlop", 10.),
        open_sound: parse_contain_audio_event(module, "ParachuteOpenSound"),
    }
}

fn build_contain_module_metadata(
    kind: ContainModuleKind,
    slots: Option<usize>,
    module: &BehaviorModuleDefinition,
    definition: &ObjectDefinition,
    rider_change_normal_locomotors: Option<&[String]>,
    locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> ContainModuleMetadata {
    let (
        rider_change_riders,
        rider_change_scuttle_delay_frames,
        rider_change_scuttle_status,
        rider_change_scuttle_status_mask,
    ) = if kind == ContainModuleKind::RiderChange {
        parse_rider_change(
            module,
            definition,
            rider_change_normal_locomotors,
            locomotors,
        )
    } else {
        (Vec::new(), None, String::new(), 0)
    };

    let frames_for_full_heal = match module.attribute("TimeForFullHeal") {
        Some(value) => parse_duration_frames_prefix(value),
        None if kind == ContainModuleKind::Heal => Some(0),
        None if kind == ContainModuleKind::Tunnel => Some(1),
        None => None,
    };
    let immune_to_clear_building_attacks = kind == ContainModuleKind::Garrison
        && module
            .attribute("ImmuneToClearBuildingAttacks")
            .and_then(parse_bool)
            .unwrap_or(false);
    let is_enclosing_container = match kind {
        ContainModuleKind::Parachute => false,
        ContainModuleKind::Garrison => module
            .attribute("IsEnclosingContainer")
            .and_then(parse_bool)
            .unwrap_or(true),
        _ => true,
    };
    let cave_index = if kind == ContainModuleKind::Cave {
        module
            .attribute("CaveIndex")
            .and_then(parse_trimmed::<i32>)
            .unwrap_or(0)
    } else {
        0
    };
    let (heal_objects, initial_roster) = if kind == ContainModuleKind::Garrison {
        let heal_objects = module
            .attribute("HealObjects")
            .and_then(parse_bool)
            .unwrap_or(false);
        let roster = module
            .attribute("InitialRoster")
            .map(|raw| raw.split_whitespace().collect::<Vec<_>>())
            .and_then(|tokens| {
                generals_sim::garrison::InitialRoster::parse_from_tokens(&tokens).ok()
            })
            .unwrap_or_default();
        (heal_objects, roster)
    } else {
        (false, Default::default())
    };
    let parachute =
        (kind == ContainModuleKind::Parachute).then(|| parse_parachute_metadata(module));
    let is_helix_contain = module.class_name.eq_ignore_ascii_case("HelixContain");
    let is_overlord_contain = module.class_name.eq_ignore_ascii_case("OverlordContain");
    let payload_template_names = if is_helix_contain || is_overlord_contain {
        module
            .attribute("PayloadTemplateName")
            .into_iter()
            .flat_map(str::split_whitespace)
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    let initial_transport_payload = if kind == ContainModuleKind::RiderChange {
        module.attribute("InitialPayload").and_then(|raw| {
            let mut tokens = raw.split_whitespace();
            let name = tokens.next()?;
            let count = match tokens.next() {
                Some(value) => value.parse::<i32>().ok()?,
                None => 1,
            };
            Some((name.to_owned(), count))
        })
    } else {
        None
    };

    ContainModuleMetadata {
        kind,
        is_helix_contain,
        is_overlord_contain,
        payload_template_names,
        initial_transport_payload,
        experience_sink_for_rider: module
            .attribute("ExperienceSinkForRider")
            .and_then(parse_bool)
            .unwrap_or(true),
        slots,
        passengers_in_turret: module
            .attribute("PassengersInTurret")
            .and_then(parse_bool)
            .unwrap_or(false),
        parachute,
        damage_percent_to_units: Some(
            module
                .attribute("DamagePercentToUnits")
                .and_then(parse_percent_to_real)
                .unwrap_or(0.0),
        ),
        burned_death_to_units: module
            .attribute("BurnedDeathToUnits")
            .and_then(parse_bool)
            .unwrap_or(true),
        destroy_riders_who_are_not_free_to_exit: module
            .attribute("DestroyRidersWhoAreNotFreeToExit")
            .and_then(parse_bool)
            .unwrap_or(false),
        death_rules: Some(ContainDeathRules::from_attributes(
            &module
                .attributes
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect::<Vec<_>>(),
        )),
        admission: parse_admission(module),
        allow_allies_inside: module
            .attribute("AllowAlliesInside")
            .and_then(parse_bool)
            .unwrap_or(true),
        allow_enemies_inside: module
            .attribute("AllowEnemiesInside")
            .and_then(parse_bool)
            .unwrap_or(true),
        allow_neutral_inside: module
            .attribute("AllowNeutralInside")
            .and_then(parse_bool)
            .unwrap_or(true),
        rider_change_riders,
        rider_change_scuttle_delay_frames,
        rider_change_scuttle_status,
        rider_change_scuttle_status_mask,
        frames_for_full_heal,
        immune_to_clear_building_attacks,
        is_enclosing_container,
        cave_index,
        heal_objects,
        initial_roster,
        weapon_bonus_passed_to_passengers: module
            .attribute("WeaponBonusPassedToPassengers")
            .and_then(parse_bool)
            .unwrap_or(false),
        passengers_allowed_to_fire: module
            .attribute("PassengersAllowedToFire")
            .and_then(parse_bool)
            .unwrap_or(false),
        enter_sound: parse_contain_audio_event(module, "EnterSound"),
        exit_sound: parse_contain_audio_event(module, "ExitSound"),
        allow_inside_kind_of: parse_leftover_allow_inside_kind_of(module),
        forbid_inside_kind_of: parse_leftover_kind_of_mask(module.attribute("ForbidInsideKindOf")),
        keep_container_velocity_on_exit: module
            .attribute("KeepContainerVelocityOnExit")
            .and_then(parse_bool)
            .unwrap_or(false),
        reset_mood_check_time_on_exit: module
            .attribute("ResetMoodCheckTimeOnExit")
            .and_then(parse_bool)
            .unwrap_or(true),
        door_open_time: module
            .attribute("DoorOpenTime")
            .and_then(generals_sim::containment_door::parse_door_open_time)
            .unwrap_or(generals_sim::containment_door::DEFAULT_DOOR_OPEN_TIME),
    }
}

/// Preserve the exact DockUpdate and normal-containment slice that the
/// physical RMB path needs from Object INI Behavior declarations.
pub(super) fn apply_authored_dock_and_contain_modules(
    template: &mut ThingTemplate,
    definition: &ObjectDefinition,
    rider_change_normal_locomotors: Option<&[String]>,
    locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) {
    template.destruction.hijacker_parachute_name = definition
        .behavior_modules
        .iter()
        .find(|module| module.class_name.eq_ignore_ascii_case("HijackerUpdate"))
        .map(|module| {
            module
                .attribute("ParachuteName")
                .unwrap_or("")
                .trim()
                .to_owned()
        });

    let mut dock_kind = DockKind::None;
    template.docking.dock_temporary_stealth_frames = 0;
    template.docking.dock_starting_boxes = None;
    template.docking.repair_dock_frames_for_full_heal = None;
    template.docking.dock_delete_when_empty = false;
    template.transport.railed_transport_slots = None;
    template.transport.railed_path_prefix_name = definition
        .behavior_modules
        .iter()
        .find(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("RailedTransportAIUpdate")
        })
        .and_then(|module| module.attribute("PathPrefixName"))
        .and_then(trimmed_nonempty)
        .unwrap_or_default();

    template.transport.contain_module = ContainModuleMetadata::default();
    template.transport.transport_slot_count =
        GameLogic::object_definition_attr(definition, "transportslotcount")
            .as_deref()
            .and_then(parse_strict_usize);
    let mut parsed_contain: Option<ContainModuleMetadata> = None;
    for module in &definition.behavior_modules {
        if module.class_name.eq_ignore_ascii_case("RepairDockUpdate") {
            // INI::parseDurationReal retains fractional frames (no ceiling).
            template.docking.repair_dock_frames_for_full_heal = match module.attribute("TimeForFullHeal") {
                None => Some(1.0),
                Some(value) => parse_trimmed::<f32>(value)
                    .filter(|milliseconds| milliseconds.is_finite())
                    .map(|milliseconds| milliseconds * (30.0_f32 / 1000.0)),
            };
        }

        if let Some(candidate) = classify_dock_kind(&module.class_name) {
            // Multiple different dock interfaces would be ambiguous in this
            // compact host mapping; reject malformed/custom combinations.
            if dock_kind != DockKind::None && dock_kind != candidate {
                template.docking.dock_kind = DockKind::None;
                template.docking.dock_number_approach_positions = None;
                template.docking.dock_temporary_stealth_frames = 0;
                template.docking.dock_starting_boxes = None;
                return;
            }
            dock_kind = candidate;
            apply_dock_module_fields(template, candidate, module);
        }

        if let Some((kind, slots)) = classify_contain_module(module, template) {
            let candidate = build_contain_module_metadata(
                kind,
                slots,
                module,
                definition,
                rider_change_normal_locomotors,
                locomotors,
            );
            // Retail gives an object one active normal contain interface; reject
            // malformed/custom stacks rather than guessing precedence.
            if parsed_contain.is_some() {
                template.transport.contain_module = ContainModuleMetadata::default();
                template.transport.railed_transport_slots = None;
                return;
            }
            parsed_contain = Some(candidate);
        }
    }
    template.docking.dock_kind = dock_kind;
    if let Some(contain) = parsed_contain {
        template.transport.contain_module = contain;
    }
}
