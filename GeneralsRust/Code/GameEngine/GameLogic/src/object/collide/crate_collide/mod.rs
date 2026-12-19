//! Crate collision modules
//!
//! This module contains all crate collision behaviors including:
//! - Power-up crates (money, heal, veterancy, shroud, units)
//! - Salvage crates
//! - Conversion crates (car bomb, hijacked vehicle)
//! - Sabotage crates (8 types)

/// Shared INI field parser table for `CrateCollide` subclasses that embed a
/// `CrateCollideModuleData` field (`base`, or `crate_data` in `ShroudCrateCollide`).
macro_rules! crate_collide_field_parse {
    ($field:ident $(, $token:expr => $parse:expr )* $(,)?) => {
        &[
            game_engine::common::ini::FieldParse {
                token: "RequiredKindOf",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_required_kind_of(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ForbiddenKindOf",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_forbidden_kind_of(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ForbidOwnerPlayer",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_forbid_owner_player(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "BuildingPickup",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_building_pickup(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "HumanOnly",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_human_only(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "PickupScience",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_pickup_science(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ExecuteFX",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_execute_fx(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ExecuteAnimation",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_execute_animation(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ExecuteAnimationTime",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_execute_animation_time(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ExecuteAnimationZRise",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_execute_animation_z_rise(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ExecuteAnimationFades",
                parse: |ini, data, tokens| {
                    $crate::object::collide::crate_collide::crate_parse_execute_animation_fades(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            $(
                game_engine::common::ini::FieldParse {
                    token: $token,
                    parse: $parse,
                },
            )*
        ]
    };
}

// Base crate collision module
pub mod crate_collide;

// Power-up crates
pub mod heal_crate_collide;
pub mod money_crate_collide;
pub mod shroud_crate_collide;
pub mod unit_crate_collide;
pub mod veterancy_crate_collide;

// Salvage crate
pub mod salvage_crate_collide;

// Conversion crates
pub mod convert_to_car_bomb_crate_collide;
pub mod convert_to_hijacked_vehicle_crate_collide;

// Sabotage crates
pub mod sabotage_command_center_crate_collide;
pub mod sabotage_fake_building_crate_collide;
pub mod sabotage_internet_center_crate_collide;
pub mod sabotage_military_factory_crate_collide;
pub mod sabotage_power_plant_crate_collide;
pub mod sabotage_superweapon_crate_collide;
pub mod sabotage_supply_center_crate_collide;
pub mod sabotage_supply_dropzone_crate_collide;

pub use self::crate_collide::*;

use super::*;
pub use super::{CollisionError, Coord3D, GameObject};
use std::sync::{Arc, RwLock};

/// Audio event for crate pickup sounds.
#[derive(Debug, Clone)]
pub struct AudioEvent {
    pub object_id: ObjectId,
    pub sound_type: String,
}

impl AudioEvent {
    pub fn new(object_id: ObjectId, sound_type: &str) -> Self {
        Self {
            object_id,
            sound_type: sound_type.to_string(),
        }
    }
}

pub(crate) use generals_sim::crate_pickup::parse_crate_pickup_science;

pub(super) fn crate_parse_kind_of_mask(
    tokens: &[&str],
) -> Result<u128, game_engine::common::ini::INIError> {
    if tokens.is_empty() {
        return Err(game_engine::common::ini::INIError::InvalidData);
    }

    let mut mask = 0u128;
    for token in tokens
        .iter()
        .filter(|token| **token != "=")
        .flat_map(|token| token.split('|'))
    {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let Some(kind) = crate::common::kindof_from_name(token) else {
            return Err(game_engine::common::ini::INIError::InvalidData);
        };
        mask |= kind.cpp_mask();
    }
    Ok(mask)
}

pub(super) fn crate_first_token<'a>(
    tokens: &'a [&'a str],
) -> Result<&'a str, game_engine::common::ini::INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(game_engine::common::ini::INIError::InvalidData)
}

pub(super) fn crate_parse_required_kind_of(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.required_kind_of = crate_parse_kind_of_mask(tokens)?;
    Ok(())
}

pub(super) fn crate_parse_forbidden_kind_of(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.forbidden_kind_of = crate_parse_kind_of_mask(tokens)?;
    Ok(())
}

pub(super) fn crate_parse_forbid_owner_player(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.is_forbid_owner_player =
        game_engine::common::ini::INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub(super) fn crate_parse_building_pickup(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.is_building_pickup =
        game_engine::common::ini::INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub(super) fn crate_parse_human_only(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.is_human_only_pickup =
        game_engine::common::ini::INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub(super) fn crate_parse_pickup_science(
    ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    parse_crate_pickup_science(ini, data, crate_first_token(tokens)?)
}

pub(super) fn crate_parse_execute_fx(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.execute_fx = Some(crate_first_token(tokens)?.to_string());
    Ok(())
}

pub(super) fn crate_parse_execute_animation(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.execution_animation_template = crate_first_token(tokens)?.to_string();
    Ok(())
}

pub(super) fn crate_parse_execute_animation_time(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.execute_animation_display_time_seconds =
        game_engine::common::ini::INI::parse_real(crate_first_token(tokens)?)?;
    Ok(())
}

pub(super) fn crate_parse_execute_animation_z_rise(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.execute_animation_z_rise_per_second =
        game_engine::common::ini::INI::parse_real(crate_first_token(tokens)?)?;
    Ok(())
}

pub(super) fn crate_parse_execute_animation_fades(
    _ini: &mut game_engine::common::ini::INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    data.execute_animation_fades =
        game_engine::common::ini::INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub(crate) fn format_cpp_integer_template(template: &str, amount: u32) -> Option<String> {
    let amount = amount.to_string();
    let mut output = String::with_capacity(template.len() + amount.len());
    let mut chars = template.chars().peekable();
    let mut replaced = false;

    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }

        if matches!(chars.peek(), Some('%')) {
            chars.next();
            output.push('%');
            continue;
        }

        let mut specifier = String::from("%");
        while let Some(next) = chars.next() {
            specifier.push(next);
            if matches!(next, 'd' | 'i' | 'u') {
                output.push_str(&amount);
                replaced = true;
                break;
            }
            if !matches!(next, '-' | '+' | ' ' | '#' | '0' | '1'..='9' | '.') {
                output.push_str(&specifier);
                break;
            }
        }
    }

    replaced.then_some(output)
}

pub(crate) fn format_cash_template(template: &str, amount: u32, fallback_prefix: &str) -> String {
    format_cpp_integer_template(template, amount)
        .unwrap_or_else(|| format!("{fallback_prefix}${amount}"))
}

/// `GUI:AddCash` from TheGameText of the engine that owns `object`.
pub(crate) fn format_add_cash(object: &crate::object::Object, amount: u32) -> String {
    format_cash_template(
        &crate::helpers::TheGameText::fetch_for(object, "GUI:AddCash"),
        amount,
        "+",
    )
}

/// `GUI:LoseCash` from TheGameText of the engine that owns `object`.
pub(crate) fn format_lose_cash(object: &crate::object::Object, amount: u32) -> String {
    format_cash_template(
        &crate::helpers::TheGameText::fetch_for(object, "GUI:LoseCash"),
        amount,
        "-",
    )
}

/// Sabotage victim types for feedback effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SabotageVictimType {
    Generic = 0,
    CommandCenter,
    FakeBuilding,
    InternetCenter,
    MilitaryFactory,
    PowerPlant,
    Superweapon,
    SupplyCenter,
    DropZone,
}
