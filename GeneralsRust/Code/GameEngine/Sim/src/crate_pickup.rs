//! Authored data for CrateCollide, MoneyCrateCollide and SalvageCrateCollide.

use crate::kind_of::classic::kindof_from_name;
use game_engine::common::ini::{FieldParse as IniFieldParse, INI, INIError};
use game_engine::common::rts::science::{SCIENCE_INVALID, ScienceType, get_science_store};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    BaseModuleData, ModuleData, ModuleDataHandle, NameKeyType,
};
use serde::{Deserialize, Serialize};
use std::any::Any;

/// Kind-of mask type for object classification
pub type KindOfMaskType = u128;

/// Configuration data for crate collision modules
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrateCollideModuleData {
    /// The kind(s) of units that can collide with this crate
    pub required_kind_of: KindOfMaskType,
    /// The kind(s) of units that CANNOT collide with this crate
    pub forbidden_kind_of: KindOfMaskType,
    /// This crate cannot be picked up by the player of the dead thing that made it
    pub is_forbid_owner_player: bool,
    /// This crate can be picked up by a building (bypassing AI requirement)
    pub is_building_pickup: bool,
    /// Can this crate only be picked up by a human player?
    pub is_human_only_pickup: bool,
    /// Science required to pick up this crate
    pub pickup_science: ScienceType,
    /// FX list to play when activated
    pub execute_fx: Option<String>, // In real implementation, this would be FXList
    /// Animation template to play at crate location
    pub execution_animation_template: String,
    /// Time to play animation for
    pub execute_animation_display_time_seconds: f32,
    /// Rise animation up while playing
    pub execute_animation_z_rise_per_second: f32,
    /// Animation fades out
    pub execute_animation_fades: bool,
}

impl CrateCollideModuleData {
    pub fn new() -> Self {
        Self {
            required_kind_of: 0,
            forbidden_kind_of: 0,
            is_forbid_owner_player: false,
            is_building_pickup: false,
            is_human_only_pickup: false,
            pickup_science: SCIENCE_INVALID,
            execute_fx: None,
            execution_animation_template: String::new(),
            execute_animation_display_time_seconds: 0.0,
            execute_animation_z_rise_per_second: 0.0,
            execute_animation_fades: true,
        }
    }
}

impl Default for CrateCollideModuleData {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_crate_pickup_science(
    ini: &INI,
    data: &mut CrateCollideModuleData,
    science_name: &str,
) -> Result<(), INIError> {
    data.pickup_science = match ini.receiving_science_names() {
        Some(sciences) => sciences.science(science_name),
        None => get_science_store()
            .map(|store| store.get_science_from_internal_name(science_name))
            .filter(|&science| science != SCIENCE_INVALID)
            .map(|science| science as ScienceType),
    }
    .ok_or(INIError::InvalidData)?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct CrateCollideDataAdapter<T: Clone + Send + Sync + std::fmt::Debug + 'static> {
    base: BaseModuleData,
    pub data: T,
}

impl<T: Clone + Send + Sync + std::fmt::Debug + 'static> CrateCollideDataAdapter<T> {
    pub fn new(data: T) -> Self {
        Self {
            base: BaseModuleData::new(),
            data,
        }
    }
}

impl<T: Clone + Send + Sync + std::fmt::Debug + 'static> ModuleData for CrateCollideDataAdapter<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl<T: Clone + Send + Sync + std::fmt::Debug + 'static> Snapshotable
    for CrateCollideDataAdapter<T>
{
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// Upgrade pair structure for bonus calculations
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradePair {
    /// Type/name of the upgrade
    pub upgrade_type: String,
    /// Bonus amount provided by this upgrade
    pub amount: i32,
}

impl UpgradePair {
    pub fn new(upgrade_type: String, amount: i32) -> Self {
        Self {
            upgrade_type,
            amount,
        }
    }
}

/// Configuration data for MoneyCrateCollide
#[derive(Debug, Clone)]
pub struct MoneyCrateCollideModuleData {
    /// Base crate collision data
    pub base: CrateCollideModuleData,
    /// Base amount of money provided by this crate
    pub money_provided: u32,
    /// List of upgrade pairs that provide bonus money
    pub upgrade_boosts: Vec<UpgradePair>,
}

impl MoneyCrateCollideModuleData {
    /// Copy the typed INI row installed by strict receiving admission.
    pub fn from_authored_handle(handle: &ModuleDataHandle) -> Option<Self> {
        let adapter = handle
            .read()
            .into_downcast::<CrateCollideDataAdapter<Self>>()?;
        Some(adapter.data.clone())
    }

    pub fn new() -> Self {
        Self {
            base: CrateCollideModuleData::new(),
            money_provided: 0,
            upgrade_boosts: Vec::new(),
        }
    }

    pub fn with_money_amount(mut self, amount: u32) -> Self {
        self.money_provided = amount;
        self
    }

    pub fn with_upgrade_boost(mut self, upgrade_type: String, bonus_amount: i32) -> Self {
        self.upgrade_boosts
            .push(UpgradePair::new(upgrade_type, bonus_amount));
        self
    }

    pub fn with_upgrade_boosts(mut self, boosts: Vec<UpgradePair>) -> Self {
        self.upgrade_boosts = boosts;
        self
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, MONEY_CRATE_COLLIDE_FIELDS)
    }
}

impl Default for MoneyCrateCollideModuleData {
    fn default() -> Self {
        Self::new()
    }
}

/// INI configuration for salvage crates.
#[derive(Debug, Clone)]
pub struct SalvageCrateCollideModuleData {
    /// Base crate metadata (required/forbidden kinds etc.).
    pub base: CrateCollideModuleData,
    /// Chance to award a weapon upgrade if the object qualifies.
    pub weapon_chance: f32,
    /// Chance to award a veterancy level if weapon bonus fails.
    pub level_chance: f32,
    /// Chance to award money if weapon and level both fail.
    pub money_chance: f32,
    /// Minimum cash payout.
    pub minimum_money: i32,
    /// Maximum cash payout.
    pub maximum_money: i32,
}

impl Default for SalvageCrateCollideModuleData {
    fn default() -> Self {
        Self {
            base: CrateCollideModuleData::new(),
            weapon_chance: 1.0,
            level_chance: 0.25,
            money_chance: 0.75,
            minimum_money: 25,
            maximum_money: 75,
        }
    }
}

impl SalvageCrateCollideModuleData {
    /// Copy the typed INI row installed by strict receiving admission.
    pub fn from_authored_handle(handle: &ModuleDataHandle) -> Option<Self> {
        let adapter = handle
            .read()
            .into_downcast::<CrateCollideDataAdapter<Self>>()?;
        Some(adapter.data.clone())
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SALVAGE_CRATE_COLLIDE_FIELDS)
    }
}

#[derive(Debug, Clone)]
pub enum AuthoredCrateCollide {
    Money(MoneyCrateCollideModuleData),
    Salvage(SalvageCrateCollideModuleData),
}

impl AuthoredCrateCollide {
    pub fn from_module_data(module_name: &str, handle: &ModuleDataHandle) -> Option<Self> {
        if module_name.eq_ignore_ascii_case("MoneyCrateCollide") {
            MoneyCrateCollideModuleData::from_authored_handle(handle).map(Self::Money)
        } else if module_name.eq_ignore_ascii_case("SalvageCrateCollide") {
            SalvageCrateCollideModuleData::from_authored_handle(handle).map(Self::Salvage)
        } else {
            None
        }
    }

    pub fn base(&self) -> &CrateCollideModuleData {
        match self {
            Self::Money(data) => &data.base,
            Self::Salvage(data) => &data.base,
        }
    }

    pub fn is_salvage(&self) -> bool {
        matches!(self, Self::Salvage(_))
    }
}

fn parse_kind_of_mask(tokens: &[&str]) -> Result<u128, INIError> {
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

fn first_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_required_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.required_kind_of = parse_kind_of_mask(tokens)?;
    Ok(())
}

fn parse_forbidden_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.forbidden_kind_of = parse_kind_of_mask(tokens)?;
    Ok(())
}

fn parse_forbid_owner_player(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_forbid_owner_player = INI::parse_bool(first_token(tokens)?)?;
    Ok(())
}

fn parse_building_pickup(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_building_pickup = INI::parse_bool(first_token(tokens)?)?;
    Ok(())
}

fn parse_human_only(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.is_human_only_pickup = INI::parse_bool(first_token(tokens)?)?;
    Ok(())
}

fn parse_pickup_science(
    ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_crate_pickup_science(ini, data, first_token(tokens)?)
}

fn parse_execute_fx(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_fx = Some(first_token(tokens)?.to_string());
    Ok(())
}

fn parse_execute_animation(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execution_animation_template = first_token(tokens)?.to_string();
    Ok(())
}

fn parse_execute_animation_time(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_display_time_seconds = INI::parse_real(first_token(tokens)?)?;
    Ok(())
}

fn parse_execute_animation_z_rise(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_z_rise_per_second = INI::parse_real(first_token(tokens)?)?;
    Ok(())
}

fn parse_execute_animation_fades(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.execute_animation_fades = INI::parse_bool(first_token(tokens)?)?;
    Ok(())
}

fn parse_money_provided(
    _ini: &mut INI,
    data: &mut MoneyCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.money_provided = INI::parse_unsigned_int(first_token(tokens)?)?;
    Ok(())
}

fn parse_upgrade_boost(
    _ini: &mut INI,
    data: &mut MoneyCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut parts: Vec<&str> = Vec::new();
    for token in tokens {
        if *token == "=" {
            continue;
        }
        for part in token.split(':') {
            if !part.is_empty() {
                parts.push(part);
            }
        }
    }

    let mut iter = parts.into_iter();
    let first_key = iter.next().ok_or(INIError::InvalidData)?;
    if !first_key.eq_ignore_ascii_case("UpgradeType") {
        return Err(INIError::InvalidData);
    }
    let upgrade_type = iter.next().ok_or(INIError::InvalidData)?;

    let second_key = iter.next().ok_or(INIError::InvalidData)?;
    if !second_key.eq_ignore_ascii_case("Boost") {
        return Err(INIError::InvalidData);
    }
    let amount = INI::parse_int(iter.next().ok_or(INIError::InvalidData)?)?;

    data.upgrade_boosts
        .push(UpgradePair::new(upgrade_type.to_string(), amount));
    Ok(())
}

fn parse_weapon_chance(
    _ini: &mut INI,
    data: &mut SalvageCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.weapon_chance = INI::parse_percent_to_real(first_token(tokens)?)?;
    Ok(())
}

fn parse_level_chance(
    _ini: &mut INI,
    data: &mut SalvageCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.level_chance = INI::parse_percent_to_real(first_token(tokens)?)?;
    Ok(())
}

fn parse_money_chance(
    _ini: &mut INI,
    data: &mut SalvageCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.money_chance = INI::parse_percent_to_real(first_token(tokens)?)?;
    Ok(())
}

fn parse_min_money(
    _ini: &mut INI,
    data: &mut SalvageCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.minimum_money = INI::parse_int(first_token(tokens)?)?;
    Ok(())
}

fn parse_max_money(
    _ini: &mut INI,
    data: &mut SalvageCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.maximum_money = INI::parse_int(first_token(tokens)?)?;
    Ok(())
}

// Crate modules share the same parsers for their base fields.
macro_rules! crate_fields {
    ($($token:literal => $parse:ident),+ $(,)?) => {
        crate_fields![
            kind_of = (parse_required_kind_of, parse_forbidden_kind_of);
            $($token => $parse),+
        ]
    };
    (kind_of = ($required:ident, $forbidden:ident); $($token:literal => $parse:ident),+ $(,)?) => {
        &[
            IniFieldParse {
                token: "RequiredKindOf",
                parse: |ini, data, tokens| $required(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ForbiddenKindOf",
                parse: |ini, data, tokens| $forbidden(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ForbidOwnerPlayer",
                parse: |ini, data, tokens| parse_forbid_owner_player(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "BuildingPickup",
                parse: |ini, data, tokens| parse_building_pickup(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "HumanOnly",
                parse: |ini, data, tokens| parse_human_only(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "PickupScience",
                parse: |ini, data, tokens| parse_pickup_science(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ExecuteFX",
                parse: |ini, data, tokens| parse_execute_fx(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ExecuteAnimation",
                parse: |ini, data, tokens| parse_execute_animation(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ExecuteAnimationTime",
                parse: |ini, data, tokens| parse_execute_animation_time(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ExecuteAnimationZRise",
                parse: |ini, data, tokens| parse_execute_animation_z_rise(ini, &mut data.base, tokens),
            },
            IniFieldParse {
                token: "ExecuteAnimationFades",
                parse: |ini, data, tokens| parse_execute_animation_fades(ini, &mut data.base, tokens),
            },
            $(IniFieldParse { token: $token, parse: $parse },)+
        ]
    };
}

const MONEY_CRATE_COLLIDE_FIELDS: &[IniFieldParse<MoneyCrateCollideModuleData>] = crate_fields![
    "MoneyProvided" => parse_money_provided,
    "UpgradedBoost" => parse_upgrade_boost,
];

const SALVAGE_CRATE_COLLIDE_FIELDS: &[IniFieldParse<SalvageCrateCollideModuleData>] = crate_fields![
    "WeaponChance" => parse_weapon_chance,
    "LevelChance" => parse_level_chance,
    "MoneyChance" => parse_money_chance,
    "MinMoney" => parse_min_money,
    "MaxMoney" => parse_max_money,
];

pub mod power_plant_sabotage;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_crate_rejects_malformed_upgrade_pair_like_cpp() {
        let mut data = MoneyCrateCollideModuleData::default();
        let mut ini = INI::new();

        let err = parse_upgrade_boost(
            &mut ini,
            &mut data,
            &["=", "Boost:125", "UpgradeType:UpgradeSupplyLines"],
        )
        .expect_err("wrong key order should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert!(data.upgrade_boosts.is_empty());
    }
}
