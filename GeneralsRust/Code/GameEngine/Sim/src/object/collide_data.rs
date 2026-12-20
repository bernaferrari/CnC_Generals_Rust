//! Authored module data for collision and crate-collision modules moved from
//! `GameLogic/src/object/collide/{collide_module,fire_weapon_collide,squish_collide}.rs`
//! and `GameLogic/src/object/collide/crate_collide/`.
//!
//! `CrateCollideModuleData`, `MoneyCrateCollideModuleData`,
//! `SalvageCrateCollideModuleData`, `SabotagePowerPlantCrateCollideModuleData`,
//! and `CrateCollideDataAdapter` live in `crate::crate_pickup` and are
//! re-exported here so callers have a single module-data entry point.

pub use crate::crate_pickup::power_plant_sabotage::SabotagePowerPlantCrateCollideModuleData;
pub use crate::crate_pickup::{
    CrateCollideDataAdapter, CrateCollideModuleData, KindOfMaskType, MoneyCrateCollideModuleData,
    SalvageCrateCollideModuleData, UpgradePair, parse_crate_pickup_science,
};
use crate::kind_of::classic::kindof_from_name;
use crate::object::ObjectStatusMaskType;
use crate::object::collision_weapon::CollisionWeapon;
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType, ShroudCrateCollideConfig};
use serde::{Deserialize, Serialize};
use std::any::Any;

// ---------------------------------------------------------------------------
// Base CollideModuleData
// ---------------------------------------------------------------------------

/// Module data for basic collision modules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollideModuleData {
    // Base behavior module data would go here.
    // Currently empty as per the C++ version, plus the owning module tag key.
    #[serde(default)]
    module_tag_name_key: NameKeyType,
}

impl CollideModuleData {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ModuleData for CollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

// ---------------------------------------------------------------------------
// FireWeaponCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for fire weapon collision.
#[derive(Debug, Clone, Default)]
pub struct FireWeaponCollideModuleData {
    module_tag_name_key: NameKeyType,
    pub weapon: CollisionWeapon,
    pub template_override: Option<String>,
}

impl ModuleData for FireWeaponCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl FireWeaponCollideModuleData {
    /// Associate an override weapon template name with this module data.
    pub fn set_weapon_template_override<S: Into<String>>(&mut self, name: S) {
        let name = name.into();
        self.weapon.weapon_name = Some(name.clone());
        self.template_override = Some(name);
    }

    /// Record the authored weapon identity and clear any explicit override.
    pub fn set_weapon_template_name<S: Into<String>>(&mut self, name: S) {
        self.weapon.weapon_name = Some(name.into());
        self.template_override = None;
    }

    /// Apply the required-status mask from a list of status names.
    pub fn set_required_status_from_names(&mut self, names: &[&str]) -> Result<(), String> {
        let mask = ObjectStatusMaskType::parse_tokens(names.iter().copied())?;
        self.weapon.gate.required_status = mask;
        Ok(())
    }

    /// Apply the forbidden-status mask from a list of status names.
    pub fn set_forbidden_status_from_names(&mut self, names: &[&str]) -> Result<(), String> {
        let mask = ObjectStatusMaskType::parse_tokens(names.iter().copied())?;
        self.weapon.gate.forbidden_status = mask;
        Ok(())
    }

    /// Populate this module data from an INI definition.
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_WEAPON_COLLIDE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn normalized_tokens<'a>(tokens: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    tokens.iter().copied().filter(|token| *token != "=")
}

fn parse_collide_weapon_field(
    _ini: &mut INI,
    data: &mut FireWeaponCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.set_weapon_template_name(name);
    Ok(())
}

fn parse_fire_once_field(
    _ini: &mut INI,
    data: &mut FireWeaponCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.weapon.gate.fire_once = parse_bool_flag(value)?;
    Ok(())
}

fn parse_required_status_field(
    _ini: &mut INI,
    data: &mut FireWeaponCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let status_tokens: Vec<&str> = normalized_tokens(tokens).collect();
    data.set_required_status_from_names(&status_tokens)
        .map_err(|_| INIError::InvalidData)
}

fn parse_forbidden_status_field(
    _ini: &mut INI,
    data: &mut FireWeaponCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let status_tokens: Vec<&str> = normalized_tokens(tokens).collect();
    data.set_forbidden_status_from_names(&status_tokens)
        .map_err(|_| INIError::InvalidData)
}

fn parse_bool_flag(value: &str) -> Result<bool, INIError> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" | "on" => Ok(true),
        "false" | "no" | "0" | "off" => Ok(false),
        _ => Err(INIError::InvalidData),
    }
}

pub const FIRE_WEAPON_COLLIDE_FIELDS: &[FieldParse<FireWeaponCollideModuleData>] = &[
    FieldParse {
        token: "CollideWeapon",
        parse: parse_collide_weapon_field,
    },
    FieldParse {
        token: "FireOnce",
        parse: parse_fire_once_field,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status_field,
    },
    FieldParse {
        token: "ForbiddenStatus",
        parse: parse_forbidden_status_field,
    },
];

// ---------------------------------------------------------------------------
// SquishCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for `SquishCollide`. The legacy C++ module does not expose any
/// additional INI-configurable state, but we retain the module tag to keep the
/// module factory parity intact.
#[derive(Debug, Clone, Default)]
pub struct SquishCollideModuleData {
    module_tag_name_key: NameKeyType,
}

impl SquishCollideModuleData {
    pub fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    pub fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl ModuleData for SquishCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

// ---------------------------------------------------------------------------
// Shared CrateCollide INI parsing helpers + macro
// ---------------------------------------------------------------------------

pub fn crate_parse_kind_of_mask(tokens: &[&str]) -> Result<u128, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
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
        let Some(kind) = kindof_from_name(token) else {
            return Err(INIError::InvalidData);
        };
        mask |= kind.cpp_mask();
    }
    Ok(mask)
}

pub fn crate_first_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub fn crate_parse_required_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.required_kind_of = crate_parse_kind_of_mask(tokens)?;
    Ok(())
}

pub fn crate_parse_forbidden_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.forbidden_kind_of = crate_parse_kind_of_mask(tokens)?;
    Ok(())
}

pub fn crate_parse_forbid_owner_player(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_forbid_owner_player = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn crate_parse_building_pickup(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_building_pickup = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn crate_parse_human_only(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_human_only_pickup = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn crate_parse_pickup_science(
    ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_crate_pickup_science(ini, data, crate_first_token(tokens)?)
}

pub fn crate_parse_execute_fx(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_fx = Some(crate_first_token(tokens)?.to_string());
    Ok(())
}

pub fn crate_parse_execute_animation(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execution_animation_template = crate_first_token(tokens)?.to_string();
    Ok(())
}

pub fn crate_parse_execute_animation_time(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_display_time_seconds = INI::parse_real(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn crate_parse_execute_animation_z_rise(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_z_rise_per_second = INI::parse_real(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn crate_parse_execute_animation_fades(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_fades = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

/// Shared INI field parser table for `CrateCollide` subclasses that embed a
/// `CrateCollideModuleData` field (`base`, or `crate_data` in `ShroudCrateCollide`).
macro_rules! crate_collide_field_parse {
    ($field:ident $(, $token:expr => $parse:expr )* $(,)?) => {
        &[
            FieldParse {
                token: "RequiredKindOf",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_required_kind_of(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ForbiddenKindOf",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_forbidden_kind_of(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ForbidOwnerPlayer",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_forbid_owner_player(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "BuildingPickup",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_building_pickup(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "HumanOnly",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_human_only(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "PickupScience",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_pickup_science(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ExecuteFX",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_execute_fx(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ExecuteAnimation",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_execute_animation(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ExecuteAnimationTime",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_execute_animation_time(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ExecuteAnimationZRise",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_execute_animation_z_rise(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            FieldParse {
                token: "ExecuteAnimationFades",
                parse: |ini, data, tokens| {
                    $crate::object::collide_data::crate_parse_execute_animation_fades(
                        ini,
                        &mut data.$field,
                        tokens,
                    )
                },
            },
            $(
                FieldParse {
                    token: $token,
                    parse: $parse,
                },
            )*
        ]
    };
}

// ---------------------------------------------------------------------------
// ConvertToCarBombCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for convert to car bomb crate collide behavior.
#[derive(Debug, Clone, Default)]
pub struct ConvertToCarBombCrateCollideModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Range of effect for the conversion (unused in C++ but present).
    pub range_of_effect: u32,
    /// FX list name to play when conversion occurs (resolved at runtime).
    pub fx_list: Option<String>,
}

impl ModuleData for ConvertToCarBombCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl ConvertToCarBombCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CONVERT_TO_CAR_BOMB_CRATE_COLLIDE_FIELDS)
    }
}

fn parse_conversion_fx_list(
    _ini: &mut INI,
    data: &mut ConvertToCarBombCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = crate_first_token(tokens)?;
    data.fx_list = if token.eq_ignore_ascii_case("NONE") {
        None
    } else {
        get_fx_list_store()
            .find_fx_list(token)
            .map(|definition| definition.name.as_str().to_string())
    };
    Ok(())
}

const CONVERT_TO_CAR_BOMB_CRATE_COLLIDE_FIELDS: &[FieldParse<
    ConvertToCarBombCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "FXList" => parse_conversion_fx_list,
);

// ---------------------------------------------------------------------------
// ConvertToHijackedVehicleCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for hijacked vehicle conversion.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConvertToHijackedVehicleCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Range of effect for the hijacking (currently unused but present in C++).
    pub range_of_effect: u32,
}

impl ModuleData for ConvertToHijackedVehicleCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl ConvertToHijackedVehicleCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CONVERT_TO_HIJACKED_VEHICLE_CRATE_COLLIDE_FIELDS)
    }
}

const CONVERT_TO_HIJACKED_VEHICLE_CRATE_COLLIDE_FIELDS: &[FieldParse<
    ConvertToHijackedVehicleCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

// ---------------------------------------------------------------------------
// HealCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Configuration data for `HealCrateCollide`.
///
/// C++ exposes only inherited `CrateCollide` module data for this module.
#[derive(Debug, Clone, Default)]
pub struct HealCrateCollideModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Base crate collision data.
    pub base: CrateCollideModuleData,
}

impl ModuleData for HealCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl HealCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HEAL_CRATE_COLLIDE_FIELDS)
    }
}

const HEAL_CRATE_COLLIDE_FIELDS: &[FieldParse<HealCrateCollideModuleData>] =
    crate_collide_field_parse!(base);

// ---------------------------------------------------------------------------
// SabotageCommandCenterCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage command center crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageCommandCenterCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
}

impl ModuleData for SabotageCommandCenterCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageCommandCenterCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_COMMAND_CENTER_CRATE_COLLIDE_FIELDS)
    }
}

const SABOTAGE_COMMAND_CENTER_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageCommandCenterCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

// ---------------------------------------------------------------------------
// SabotageFakeBuildingCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage fake building crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageFakeBuildingCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
}

impl ModuleData for SabotageFakeBuildingCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageFakeBuildingCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_FAKE_BUILDING_CRATE_COLLIDE_FIELDS)
    }
}

const SABOTAGE_FAKE_BUILDING_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageFakeBuildingCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

// ---------------------------------------------------------------------------
// SabotageInternetCenterCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage internet center crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageInternetCenterCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Duration of sabotage effect in frames.
    pub sabotage_frames: u32,
}

impl ModuleData for SabotageInternetCenterCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageInternetCenterCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_INTERNET_CENTER_CRATE_COLLIDE_FIELDS)
    }
}

pub fn parse_sabotage_internet_center_duration(
    _ini: &mut INI,
    data: &mut SabotageInternetCenterCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sabotage_frames = INI::parse_duration_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_INTERNET_CENTER_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageInternetCenterCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "SabotageDuration" => parse_sabotage_internet_center_duration,
);

// ---------------------------------------------------------------------------
// SabotageMilitaryFactoryCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage military factory crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageMilitaryFactoryCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Duration of sabotage effect in frames.
    pub sabotage_frames: u32,
}

impl ModuleData for SabotageMilitaryFactoryCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageMilitaryFactoryCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_MILITARY_FACTORY_CRATE_COLLIDE_FIELDS)
    }
}

pub fn parse_sabotage_military_factory_duration(
    _ini: &mut INI,
    data: &mut SabotageMilitaryFactoryCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sabotage_frames = INI::parse_duration_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_MILITARY_FACTORY_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageMilitaryFactoryCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "SabotageDuration" => parse_sabotage_military_factory_duration,
);

// ---------------------------------------------------------------------------
// SabotageSuperweaponCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage superweapon crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageSuperweaponCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
}

impl ModuleData for SabotageSuperweaponCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageSuperweaponCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_SUPERWEAPON_CRATE_COLLIDE_FIELDS)
    }
}

const SABOTAGE_SUPERWEAPON_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageSuperweaponCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

// ---------------------------------------------------------------------------
// SabotageSupplyCenterCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage supply center crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageSupplyCenterCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Amount of cash to steal.
    pub steal_cash_amount: u32,
}

impl ModuleData for SabotageSupplyCenterCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageSupplyCenterCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_SUPPLY_CENTER_CRATE_COLLIDE_FIELDS)
    }
}

pub fn parse_sabotage_supply_center_steal_cash_amount(
    _ini: &mut INI,
    data: &mut SabotageSupplyCenterCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.steal_cash_amount = INI::parse_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_SUPPLY_CENTER_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageSupplyCenterCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "StealCashAmount" => parse_sabotage_supply_center_steal_cash_amount,
);

// ---------------------------------------------------------------------------
// SabotageSupplyDropzoneCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for sabotage supply dropzone crate collide behavior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotageSupplyDropzoneCrateCollideModuleData {
    #[serde(default)]
    pub module_tag_name_key: NameKeyType,
    /// Base crate collide module data.
    pub base: CrateCollideModuleData,
    /// Amount of cash to steal.
    pub steal_cash_amount: u32,
}

impl ModuleData for SabotageSupplyDropzoneCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SabotageSupplyDropzoneCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_SUPPLY_DROPZONE_CRATE_COLLIDE_FIELDS)
    }
}

pub fn parse_sabotage_supply_dropzone_steal_cash_amount(
    _ini: &mut INI,
    data: &mut SabotageSupplyDropzoneCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.steal_cash_amount = INI::parse_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_SUPPLY_DROPZONE_CRATE_COLLIDE_FIELDS: &[FieldParse<
    SabotageSupplyDropzoneCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "StealCashAmount" => parse_sabotage_supply_dropzone_steal_cash_amount,
);

// ---------------------------------------------------------------------------
// ShroudCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data for shroud crates. C++ exposes only the inherited `CrateCollide`
/// fields, so the shroud-specific config is the base crate collision data.
#[derive(Debug, Clone, Default)]
pub struct ShroudCrateCollideModuleData {
    module_tag_name_key: NameKeyType,
    pub crate_data: CrateCollideModuleData,
}

impl ShroudCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SHROUD_CRATE_COLLIDE_FIELDS)
    }

    pub fn crate_data(&self) -> CrateCollideModuleData {
        self.crate_data.clone()
    }

    pub fn to_config(&self) -> ShroudCrateCollideConfig {
        ShroudCrateCollideConfig {
            required_kind_of: self.crate_data.required_kind_of as u64,
            forbidden_kind_of: self.crate_data.forbidden_kind_of as u64,
            is_forbid_owner_player: self.crate_data.is_forbid_owner_player,
            is_building_pickup: self.crate_data.is_building_pickup,
            is_human_only_pickup: self.crate_data.is_human_only_pickup,
            pickup_science: self.crate_data.pickup_science,
            execute_fx: self.crate_data.execute_fx.clone(),
            execution_animation_template: self.crate_data.execution_animation_template.clone(),
            execute_animation_display_time_seconds: self
                .crate_data
                .execute_animation_display_time_seconds,
            execute_animation_z_rise_per_second: self
                .crate_data
                .execute_animation_z_rise_per_second,
            execute_animation_fades: self.crate_data.execute_animation_fades,
        }
    }

    pub fn from_config(config: ShroudCrateCollideConfig, module_tag_name_key: NameKeyType) -> Self {
        let mut crate_data = CrateCollideModuleData::default();
        crate_data.required_kind_of = config.required_kind_of as KindOfMaskType;
        crate_data.forbidden_kind_of = config.forbidden_kind_of as KindOfMaskType;
        crate_data.is_forbid_owner_player = config.is_forbid_owner_player;
        crate_data.is_building_pickup = config.is_building_pickup;
        crate_data.is_human_only_pickup = config.is_human_only_pickup;
        crate_data.pickup_science = config.pickup_science;
        crate_data.execute_fx = config.execute_fx;
        crate_data.execution_animation_template = config.execution_animation_template;
        crate_data.execute_animation_display_time_seconds =
            config.execute_animation_display_time_seconds;
        crate_data.execute_animation_z_rise_per_second = config.execute_animation_z_rise_per_second;
        crate_data.execute_animation_fades = config.execute_animation_fades;

        Self {
            module_tag_name_key,
            crate_data,
        }
    }
}

impl ModuleData for ShroudCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn get_shroud_crate_collide_config(&self) -> Option<ShroudCrateCollideConfig> {
        Some(self.to_config())
    }
}

const SHROUD_CRATE_COLLIDE_FIELDS: &[FieldParse<ShroudCrateCollideModuleData>] =
    crate_collide_field_parse!(crate_data);

// ---------------------------------------------------------------------------
// UnitCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data specific to unit crate collision.
#[derive(Debug, Clone, Default)]
pub struct UnitCrateCollideModuleData {
    pub module_tag_name_key: NameKeyType,
    pub base: CrateCollideModuleData,
    /// Number of units to create.
    pub unit_count: u32,
    /// Type/name of unit to create.
    pub unit_type: String,
}

impl ModuleData for UnitCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl UnitCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, UNIT_CRATE_COLLIDE_FIELDS)
    }
}

pub fn parse_unit_crate_unit_count(
    _ini: &mut INI,
    data: &mut UnitCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.unit_count = INI::parse_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

pub fn parse_unit_crate_unit_name(
    _ini: &mut INI,
    data: &mut UnitCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.unit_type = INI::parse_ascii_string(crate_first_token(tokens)?)?;
    Ok(())
}

const UNIT_CRATE_COLLIDE_FIELDS: &[FieldParse<UnitCrateCollideModuleData>] = crate_collide_field_parse!(
    base,
    "UnitCount" => parse_unit_crate_unit_count,
    "UnitName" => parse_unit_crate_unit_name,
);

// ---------------------------------------------------------------------------
// VeterancyCrateCollideModuleData
// ---------------------------------------------------------------------------

/// Module data specific to veterancy crate collision.
#[derive(Debug, Clone, Default)]
pub struct VeterancyCrateCollideModuleData {
    pub module_tag_name_key: NameKeyType,
    pub base: CrateCollideModuleData,
    /// Range of effect for veterancy bonus (0 = single target only).
    pub range_of_effect: u32,
    /// If true, adds owner's veterancy level to bonus.
    pub adds_owner_veterancy: bool,
    /// If true, this is a pilot entering a vehicle.
    pub is_pilot: bool,
}

impl ModuleData for VeterancyCrateCollideModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl VeterancyCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, VETERANCY_CRATE_COLLIDE_FIELDS)
    }
}

fn parse_effect_range(
    _ini: &mut INI,
    data: &mut VeterancyCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.range_of_effect = INI::parse_unsigned_int(crate_first_token(tokens)?)?;
    Ok(())
}

fn parse_adds_owner_veterancy(
    _ini: &mut INI,
    data: &mut VeterancyCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.adds_owner_veterancy = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

fn parse_is_pilot(
    _ini: &mut INI,
    data: &mut VeterancyCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_pilot = INI::parse_bool(crate_first_token(tokens)?)?;
    Ok(())
}

const VETERANCY_CRATE_COLLIDE_FIELDS: &[FieldParse<VeterancyCrateCollideModuleData>] = crate_collide_field_parse!(
    base,
    "EffectRange" => parse_effect_range,
    "AddsOwnerVeterancy" => parse_adds_owner_veterancy,
    "IsPilot" => parse_is_pilot,
);
