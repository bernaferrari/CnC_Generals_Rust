//! Pure-name die-module data definitions moved from
//! `GameLogic/src/object/die/{fx_list_die,create_object_die,eject_pilot_die,special_power_completion_die,crush_die}.rs`.

use crate::object::die_module_data::{
    DieModuleData, parse_die_mux_death_types, parse_die_mux_exempt_status,
    parse_die_mux_required_status, parse_die_mux_veterancy_levels,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, UnsignedInt};
use std::any::Any;

macro_rules! die_mux_field_parse {
    ($base:ident $(, $token:expr => $parse:expr )* $(,)?) => {
        &[
            FieldParse {
                token: "DeathTypes",
                parse: |_ini, data, tokens| {
                    parse_die_mux_death_types(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "VeterancyLevels",
                parse: |_ini, data, tokens| {
                    parse_die_mux_veterancy_levels(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "RequiredStatus",
                parse: |_ini, data, tokens| {
                    parse_die_mux_required_status(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "ExemptStatus",
                parse: |_ini, data, tokens| {
                    parse_die_mux_exempt_status(&mut data.$base.die_mux_data, tokens)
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

/// Module data for FXListDie
/// (Matches C++ FXListDieModuleData)
#[derive(Debug, Clone)]
pub struct FXListDieModuleData {
    pub base: DieModuleData,
    /// Default death FX to play
    pub default_death_fx: Option<String>,
    /// Whether to orient the FX to the object that caused the death
    pub orient_to_object: Bool,
    /// Whether the module is initially active (for upgrade system)
    pub initially_active: Bool,
    /// Upgrade mux data (trigger/conflict/removal/FX)
    pub upgrade_mux_data: UpgradeMuxData,
}

impl Default for FXListDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            default_death_fx: None,
            orient_to_object: true,
            initially_active: true, // Matches C++ default (Patch 1.02 hack)
            upgrade_mux_data: UpgradeMuxData::default(),
        }
    }
}

impl ModuleData for FXListDieModuleData {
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

impl FXListDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FX_LIST_DIE_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn value_tokens<'a>(tokens: &'a [&str]) -> impl Iterator<Item = &'a str> + 'a {
    tokens.iter().copied().filter(|token| *token != "=")
}

fn parse_starts_active(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.initially_active = INI::parse_bool(token)?;
    Ok(())
}

fn parse_death_fx(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("None") {
        data.default_death_fx = None;
    } else {
        data.default_death_fx = Some(token.to_string());
    }
    Ok(())
}

fn parse_orient_to_object(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.orient_to_object = INI::parse_bool(token)?;
    Ok(())
}

fn parse_triggered_by(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let mut parsed_any = false;
    for token in value_tokens(tokens) {
        data.upgrade_mux_data
            .definition
            .trigger_upgrade_names
            .push(AsciiString::from(token));
        parsed_any = true;
    }
    if !parsed_any {
        return Err(INIError::InvalidData);
    }
    Ok(())
}

fn parse_conflicts_with(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let mut parsed_any = false;
    for token in value_tokens(tokens) {
        data.upgrade_mux_data
            .definition
            .conflicting_upgrade_names
            .push(AsciiString::from(token));
        parsed_any = true;
    }
    if !parsed_any {
        return Err(INIError::InvalidData);
    }
    Ok(())
}

fn parse_removes_upgrades(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let mut parsed_any = false;
    for token in value_tokens(tokens) {
        data.upgrade_mux_data
            .definition
            .removal_upgrade_names
            .push(AsciiString::from(token));
        parsed_any = true;
    }
    if !parsed_any {
        return Err(INIError::InvalidData);
    }
    Ok(())
}

fn parse_requires_all_triggers(
    _ini: &mut INI,
    data: &mut FXListDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.upgrade_mux_data.definition.requires_all_triggers = INI::parse_bool(token)?;
    Ok(())
}

pub const FX_LIST_DIE_FIELDS: &[FieldParse<FXListDieModuleData>] = die_mux_field_parse!(
    base,
    "StartsActive" => parse_starts_active,
    "DeathFX" => parse_death_fx,
    "OrientToObject" => parse_orient_to_object,
    "TriggeredBy" => parse_triggered_by,
    "ConflictsWith" => parse_conflicts_with,
    "RemovesUpgrades" => parse_removes_upgrades,
    "RequiresAllTriggers" => parse_requires_all_triggers,
);

/// Module data for CreateObjectDie
/// (Matches C++ CreateObjectDieModuleData)
#[derive(Debug, Clone)]
pub struct CreateObjectDieModuleData {
    pub base: DieModuleData,
    /// Object creation list - names of objects to spawn
    pub ocl: Vec<String>,
    /// Whether to transfer health from the dying object to the created object
    pub transfer_previous_health: Bool,
}

impl Default for CreateObjectDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            ocl: Vec::new(),
            transfer_previous_health: false,
        }
    }
}

impl ModuleData for CreateObjectDieModuleData {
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

impl CreateObjectDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CREATE_OBJECT_DIE_FIELDS)
    }
}

fn parse_creation_list(
    _ini: &mut INI,
    data: &mut CreateObjectDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.ocl = vec![(*token).to_string()];
    Ok(())
}

fn parse_transfer_previous_health(
    _ini: &mut INI,
    data: &mut CreateObjectDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.transfer_previous_health = INI::parse_bool(token)?;
    Ok(())
}

pub const CREATE_OBJECT_DIE_FIELDS: &[FieldParse<CreateObjectDieModuleData>] = die_mux_field_parse!(
    base,
    "CreationList" => parse_creation_list,
    "TransferPreviousHealth" => parse_transfer_previous_health,
);

/// Module data for EjectPilotDie
/// (Matches C++ EjectPilotDieModuleData)
#[derive(Debug, Clone)]
pub struct EjectPilotDieModuleData {
    pub base: DieModuleData,
    /// Object creation list for pilot in air (with parachute)
    pub ocl_in_air: Vec<String>,
    /// Object creation list for pilot on ground (no parachute)
    pub ocl_on_ground: Vec<String>,
    /// Time in milliseconds that the pilot is invulnerable after ejection
    pub invulnerable_time: UnsignedInt,
}

impl Default for EjectPilotDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            ocl_in_air: Vec::new(),
            ocl_on_ground: Vec::new(),
            invulnerable_time: 0,
        }
    }
}

impl ModuleData for EjectPilotDieModuleData {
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

impl EjectPilotDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, EJECT_PILOT_DIE_FIELDS)
    }
}

fn parse_air_creation_list(
    _ini: &mut INI,
    data: &mut EjectPilotDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.ocl_in_air = vec![(*token).to_string()];
    Ok(())
}

fn parse_ground_creation_list(
    _ini: &mut INI,
    data: &mut EjectPilotDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.ocl_on_ground = vec![(*token).to_string()];
    Ok(())
}

fn parse_invulnerable_time(
    _ini: &mut INI,
    data: &mut EjectPilotDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.invulnerable_time = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

pub const EJECT_PILOT_DIE_FIELDS: &[FieldParse<EjectPilotDieModuleData>] = die_mux_field_parse!(
    base,
    "AirCreationList" => parse_air_creation_list,
    "GroundCreationList" => parse_ground_creation_list,
    "InvulnerableTime" => parse_invulnerable_time,
);

/// Module data for SpecialPowerCompletionDie
/// (Matches C++ SpecialPowerCompletionDieModuleData)
#[derive(Debug, Clone)]
pub struct SpecialPowerCompletionDieModuleData {
    pub base: DieModuleData,
    /// Name of the special power template associated with this object
    pub special_power_template: Option<String>,
}

impl Default for SpecialPowerCompletionDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            special_power_template: None,
        }
    }
}

impl ModuleData for SpecialPowerCompletionDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }

    fn get_special_power_completion_template(&self) -> Option<&str> {
        self.special_power_template.as_deref()
    }
}

impl SpecialPowerCompletionDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPECIAL_POWER_COMPLETION_DIE_FIELDS)
    }
}

fn parse_special_power_template(
    _ini: &mut INI,
    data: &mut SpecialPowerCompletionDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.special_power_template = Some((*token).to_string());
    Ok(())
}

pub const SPECIAL_POWER_COMPLETION_DIE_FIELDS: &[FieldParse<SpecialPowerCompletionDieModuleData>] =
    die_mux_field_parse!(
        base,
        "SpecialPowerTemplate" => parse_special_power_template,
    );

/// Crush type enumeration - indicates which part was crushed
/// (Matches C++ CrushEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CrushEnum {
    TotalCrush = 0,
    BackEndCrush = 1,
    FrontEndCrush = 2,
    NoCrush = 3,
}

/// Number of crush types
pub const CRUSH_COUNT: usize = 4;

/// Module data for CrushDie
/// (Matches C++ CrushDieModuleData)
#[derive(Debug, Clone)]
pub struct CrushDieModuleData {
    pub base: DieModuleData,
    /// Sound effects for each crush type
    pub crush_sounds: [Option<String>; CRUSH_COUNT],
    /// Percentage chance to play each crush sound (0-100)
    pub crush_sound_percent: [Int; CRUSH_COUNT],
}

impl Default for CrushDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            crush_sounds: [None, None, None, None],
            crush_sound_percent: [100, 100, 100, 100],
        }
    }
}

impl ModuleData for CrushDieModuleData {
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

impl CrushDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CRUSH_DIE_FIELDS)
    }
}

pub const CRUSH_DIE_FIELDS: &[FieldParse<CrushDieModuleData>] = die_mux_field_parse!(base);
