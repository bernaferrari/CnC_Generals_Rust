//! Authored upgrade-module data types moved from `GameLogic/src/upgrade/modules/`.

use std::any::Any;

use crate::object::ObjectStatusMaskType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::model_condition::ModelConditionFlags;
use game_engine::common::system::upgrade::{
    MaxHealthChangeType, ObjectCreationUpgradeDefinition, UpgradeMuxData,
};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::Real;

/// Shared INI field parse entries for `UpgradeMuxData` (`TriggeredBy`,
/// `ConflictsWith`, `RemovesUpgrades`, `RequiresAllTriggers`).
///
/// Delegates to `UpgradeMuxDefinition::parse_*_tokens` so repeated vector
/// fields replace (matching C++ `UpgradeModule.h:73-76` / `INI.cpp:649-657`)
/// instead of appending, and `TriggeredBy` writes `activation_upgrade_names`.
macro_rules! upgrade_mux_field_parse {
    ($mux_field:ident, $trigger_field:ident $(, $token:expr => $parse:expr )* $(,)?) => {
        &[
            $(
                game_engine::common::ini::FieldParse {
                    token: $token,
                    parse: $parse,
                },
            )*
            game_engine::common::ini::FieldParse {
                token: "TriggeredBy",
                parse: |_ini, data, tokens| {
                    data.$mux_field.definition.parse_triggered_by_tokens(tokens)
                },
            },
            game_engine::common::ini::FieldParse {
                token: "ConflictsWith",
                parse: |_ini, data, tokens| {
                    data.$mux_field.definition.parse_conflicts_with_tokens(tokens)
                },
            },
            game_engine::common::ini::FieldParse {
                token: "RemovesUpgrades",
                parse: |_ini, data, tokens| {
                    data.$mux_field.definition.parse_removes_upgrades_tokens(tokens)
                },
            },
            game_engine::common::ini::FieldParse {
                token: "RequiresAllTriggers",
                parse: |_ini, data, tokens| {
                    data.$mux_field
                        .definition
                        .parse_requires_all_triggers_tokens(tokens)
                },
            },
        ]
    };
}

/// Module data for armor upgrade.
/// C++ `ArmorUpgrade.h`: no fields beyond `UpgradeMux` / `UpgradeModule`.
#[derive(Debug, Clone)]
pub struct ArmorUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    /// Upgrade mux configuration
    pub upgrade_mux_data: UpgradeMuxData,
}

impl Default for ArmorUpgradeModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
        }
    }
}

impl ArmorUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // C++ ArmorUpgrade.h: MAKE_STANDARD_MODULE_MACRO → UpgradeMux fields only.
        self.upgrade_mux_data.parse_from_ini(ini)
    }
}

impl ModuleData for ArmorUpgradeModuleData {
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

/// Module data for ExperienceScalarUpgrade
/// Matches C++ ExperienceScalarUpgradeModuleData
#[derive(Debug, Clone, Default)]
pub struct ExperienceScalarUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    /// Experience scalar to add when upgrade triggers
    /// Matches C++ m_addXPScalar
    pub add_xp_scalar: Real,
}

impl ExperienceScalarUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, EXPERIENCE_SCALAR_UPGRADE_FIELDS)
    }
}

impl ModuleData for ExperienceScalarUpgradeModuleData {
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

fn parse_add_xp_scalar(
    _ini: &mut INI,
    data: &mut ExperienceScalarUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.add_xp_scalar = INI::parse_real(value)?;
    Ok(())
}

const EXPERIENCE_SCALAR_UPGRADE_FIELDS: &[FieldParse<ExperienceScalarUpgradeModuleData>] =
    upgrade_mux_field_parse!(
        upgrade_mux_data,
        activation_upgrade_names,
        "AddXPScalar" => parse_add_xp_scalar,
    );

/// Module data for MaxHealthUpgrade
#[derive(Debug, Clone, Default)]
pub struct MaxHealthUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    pub health_bonus: Real,
    pub change_type: MaxHealthChangeType,
}

impl ModuleData for MaxHealthUpgradeModuleData {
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

impl MaxHealthUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, MAX_HEALTH_UPGRADE_FIELDS)
    }
}

fn parse_add_max_health(
    _ini: &mut INI,
    data: &mut MaxHealthUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.health_bonus = INI::parse_real(value)?;
    Ok(())
}

fn parse_change_type(
    _ini: &mut INI,
    data: &mut MaxHealthUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.change_type = match value.to_uppercase().as_str() {
        "SAME_CURRENTHEALTH" => MaxHealthChangeType::SameCurrentHealth,
        "PRESERVE_RATIO" => MaxHealthChangeType::PreserveRatio,
        "ADD_CURRENT_HEALTH_TOO" => MaxHealthChangeType::AddCurrentHealthToo,
        "FULLY_HEAL" => MaxHealthChangeType::FullyHeal,
        _ => return Err(INIError::InvalidData),
    };
    Ok(())
}

const MAX_HEALTH_UPGRADE_FIELDS: &[FieldParse<MaxHealthUpgradeModuleData>] =
    upgrade_mux_field_parse!(
        upgrade_mux_data,
        activation_upgrade_names,
        "AddMaxHealth" => parse_add_max_health,
        "ChangeType" => parse_change_type,
    );

/// Module data for ModelConditionUpgrade
#[derive(Debug, Clone)]
pub struct ModelConditionUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    pub condition_flag: ModelConditionFlags,
}

impl Default for ModelConditionUpgradeModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            condition_flag: ModelConditionFlags::empty(),
        }
    }
}

impl ModelConditionUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, MODEL_CONDITION_UPGRADE_FIELDS)
    }
}

impl ModuleData for ModelConditionUpgradeModuleData {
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

fn parse_condition_flag(
    _ini: &mut INI,
    data: &mut ModelConditionUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.condition_flag = parse_model_condition_flag(value).ok_or(INIError::InvalidData)?;
    Ok(())
}

const MODEL_CONDITION_UPGRADE_FIELDS: &[FieldParse<ModelConditionUpgradeModuleData>] =
    upgrade_mux_field_parse!(
        upgrade_mux_data,
        activation_upgrade_names,
        "ConditionFlag" => parse_condition_flag,
    );

/// Parse a model condition flag name (with optional `MODELCONDITION_` prefix and compact aliases).
pub fn parse_model_condition_flag(value: &str) -> Option<ModelConditionFlags> {
    let key = value.trim();
    if key.is_empty() {
        return None;
    }
    let mut upper = key.to_uppercase();
    if let Some(stripped) = upper.strip_prefix("MODELCONDITION_") {
        upper = stripped.to_string();
    }
    if let Some(flag) = ModelConditionFlags::from_ini_name(&upper) {
        return Some(flag);
    }
    let normalized = upper.replace('_', "");
    match normalized.as_str() {
        "INVALID" => Some(ModelConditionFlags::Invalid),
        "PRISTINE" => Some(ModelConditionFlags::PRISTINE),
        "DAMAGED" => Some(ModelConditionFlags::DAMAGED),
        "REALLYDAMAGED" => Some(ModelConditionFlags::REALLY_DAMAGED),
        "RUBBLE" => Some(ModelConditionFlags::RUBBLE),
        "MOVING" => Some(ModelConditionFlags::MOVING),
        "FIRINGPRIMARY" => Some(ModelConditionFlags::FIRING_PRIMARY),
        "FIRINGSECONDARY" => Some(ModelConditionFlags::FIRING_SECONDARY),
        "FIRINGTERTIARY" => Some(ModelConditionFlags::FIRING_TERTIARY),
        "SELECTED" => Some(ModelConditionFlags::SELECTED),
        "POWERPLANTUPGRADING" => Some(ModelConditionFlags::POWER_PLANT_UPGRADING),
        "POWERPLANTUPGRADED" => Some(ModelConditionFlags::POWER_PLANT_UPGRADED),
        "ACTIVELYBEINGCONSTRUCTED" => Some(ModelConditionFlags::ACTIVELY_BEING_CONSTRUCTED),
        "PARTIALLYCONSTRUCTED" => Some(ModelConditionFlags::PARTIALLY_CONSTRUCTED),
        "AWAITINGCONSTRUCTION" => Some(ModelConditionFlags::AWAITING_CONSTRUCTION),
        "CONSTRUCTIONCOMPLETE" => Some(ModelConditionFlags::CONSTRUCTION_COMPLETE),
        "NIGHT" => Some(ModelConditionFlags::NIGHT),
        "SNOW" => Some(ModelConditionFlags::SNOW),
        "WEAPONUPGRADED" => Some(ModelConditionFlags::WEAPON_UPGRADED),
        "ARMORUPGRADED" => Some(ModelConditionFlags::ARMOR_UPGRADED),
        "DOOR1OPENING" => Some(ModelConditionFlags::DOOR_1_OPENING),
        "DOOR1WAITINGOPEN" => Some(ModelConditionFlags::DOOR_1_WAITING_OPEN),
        "DOOR1CLOSING" => Some(ModelConditionFlags::DOOR_1_CLOSING),
        "DOOR2OPENING" => Some(ModelConditionFlags::DOOR_2_OPENING),
        "DOOR2WAITINGOPEN" => Some(ModelConditionFlags::DOOR_2_WAITING_OPEN),
        "DOOR2CLOSING" => Some(ModelConditionFlags::DOOR_2_CLOSING),
        "DOOR3OPENING" => Some(ModelConditionFlags::DOOR_3_OPENING),
        "DOOR3WAITINGOPEN" => Some(ModelConditionFlags::DOOR_3_WAITING_OPEN),
        "DOOR3CLOSING" => Some(ModelConditionFlags::DOOR_3_CLOSING),
        "DOOR4OPENING" => Some(ModelConditionFlags::DOOR_4_OPENING),
        "DOOR4WAITINGOPEN" => Some(ModelConditionFlags::DOOR_4_WAITING_OPEN),
        "DOOR4CLOSING" => Some(ModelConditionFlags::DOOR_4_CLOSING),
        "PARACHUTING" => Some(ModelConditionFlags::PARACHUTING),
        "EXPLODEDFLAILING" => Some(ModelConditionFlags::EXPLODED_FLAILING),
        "EXPLODEDBOUNCING" => Some(ModelConditionFlags::EXPLODED_BOUNCING),
        "SPLATTED" => Some(ModelConditionFlags::SPLATTED),
        "CAPTURED" => Some(ModelConditionFlags::CAPTURED),
        "CENTERTORIGHT" => Some(ModelConditionFlags::CenterToRight),
        "CENTERTOLEFT" => Some(ModelConditionFlags::CenterToLeft),
        "RIGHTTOCENTER" => Some(ModelConditionFlags::RightToCenter),
        "LEFTTOCENTER" => Some(ModelConditionFlags::LeftToCenter),
        "PACKING" => Some(ModelConditionFlags::Packing),
        "UNPACKING" => Some(ModelConditionFlags::Unpacking),
        "FIRINGB" => Some(ModelConditionFlags::FiringB),
        "FIRINGC" => Some(ModelConditionFlags::FiringC),
        "BETWEENFIRINGSHOTSB" => Some(ModelConditionFlags::BetweenFiringShotsB),
        "BETWEENFIRINGSHOTSC" => Some(ModelConditionFlags::BetweenFiringShotsC),
        "RELOADINGB" => Some(ModelConditionFlags::ReloadingB),
        "RELOADINGC" => Some(ModelConditionFlags::ReloadingC),
        "ACTIVELYCONSTRUCTING" => Some(ModelConditionFlags::ActivelyConstructing),
        "RADAREXTENDING" => Some(ModelConditionFlags::RadarExtending),
        "RADARUPGRADED" => Some(ModelConditionFlags::RadarUpgraded),
        "AFLAME" => Some(ModelConditionFlags::Aflame),
        "SMOLDERING" => Some(ModelConditionFlags::Smoldering),
        "BURNED" => Some(ModelConditionFlags::Burned),
        "DOOR1WAITINGTOCLOSE" => Some(ModelConditionFlags::Door1WaitingToClose),
        "DOOR2WAITINGTOCLOSE" => Some(ModelConditionFlags::Door2WaitingToClose),
        "DOOR3WAITINGTOCLOSE" => Some(ModelConditionFlags::Door3WaitingToClose),
        "LOADED" => Some(ModelConditionFlags::Loaded),
        "ARMORSETCRATEUPGRADEONE" => Some(ModelConditionFlags::ArmorsetCrateUpgradeOne),
        "ARMORSETCRATEUPGRADETWO" => Some(ModelConditionFlags::ArmorsetCrateUpgradeTwo),
        "DISGUISED" => Some(ModelConditionFlags::DISGUISED),
        "TOPPLED" => Some(ModelConditionFlags::TOPPLED),
        "FLOODED" => Some(ModelConditionFlags::FLOODED),
        "POSTCOLLAPSE" => Some(ModelConditionFlags::POST_COLLAPSE),
        "JETAFTERBURNER" => Some(ModelConditionFlags::JETAFTERBURNER),
        "JETEXHAUST" => Some(ModelConditionFlags::JETEXHAUST),
        "PREORDER" => Some(ModelConditionFlags::PREORDER),
        "ENEMYNEAR" => Some(ModelConditionFlags::ENEMYNEAR),
        "STUNNEDFLAILING" => Some(ModelConditionFlags::STUNNED_FLAILING),
        "STUNNED" => Some(ModelConditionFlags::STUNNED),
        "FREEFALL" => Some(ModelConditionFlags::FREEFALL),
        "PRONE" => Some(ModelConditionFlags::PRONE),
        "PANICKING" => Some(ModelConditionFlags::PANICKING),
        "GARRISONED" => Some(ModelConditionFlags::GARRISONED),
        "USER1" => Some(ModelConditionFlags::USER_1),
        "USER2" => Some(ModelConditionFlags::USER_2),
        "BETWEENFIRINGSHOTSA" => Some(ModelConditionFlags::BetweenFiringShotsA),
        "RELOADINGA" => Some(ModelConditionFlags::ReloadingA),
        "PREATTACKA" => Some(ModelConditionFlags::PreAttackA),
        "USINGWEAPONA" => Some(ModelConditionFlags::UsingWeaponA),
        "PREATTACKB" => Some(ModelConditionFlags::PreAttackB),
        "USINGWEAPONB" => Some(ModelConditionFlags::UsingWeaponB),
        "PREATTACKC" => Some(ModelConditionFlags::PreAttackC),
        "USINGWEAPONC" => Some(ModelConditionFlags::UsingWeaponC),
        "DOCKING" => Some(ModelConditionFlags::DOCKING),
        "DOCKINGBEGINNING" => Some(ModelConditionFlags::DOCKING_BEGINNING),
        "DOCKINGACTIVE" => Some(ModelConditionFlags::DOCKING_ACTIVE),
        "DOCKINGENDING" => Some(ModelConditionFlags::DOCKING_ENDING),
        "CLIMBING" => Some(ModelConditionFlags::CLIMBING),
        "RAPPELLING" => Some(ModelConditionFlags::RAPPELLING),
        "RIDER1" => Some(ModelConditionFlags::RIDER1),
        "RIDER2" => Some(ModelConditionFlags::RIDER2),
        "RIDER3" => Some(ModelConditionFlags::RIDER3),
        "RIDER4" => Some(ModelConditionFlags::RIDER4),
        "RIDER5" => Some(ModelConditionFlags::RIDER5),
        "RIDER6" => Some(ModelConditionFlags::RIDER6),
        "RIDER7" => Some(ModelConditionFlags::RIDER7),
        "RIDER8" => Some(ModelConditionFlags::RIDER8),
        "SPECIALCHEERING" => Some(ModelConditionFlags::SPECIAL_CHEERING),
        "SPECIALDAMAGED" => Some(ModelConditionFlags::SPECIAL_DAMAGED),
        "ATTACKING" => Some(ModelConditionFlags::ATTACKING),
        "DYING" => Some(ModelConditionFlags::DYING),
        "CARRYING" => Some(ModelConditionFlags::CARRYING),
        "DEPLOYED" => Some(ModelConditionFlags::DEPLOYED),
        "OVERWATER" => Some(ModelConditionFlags::OVER_WATER),
        "SOLD" => Some(ModelConditionFlags::SOLD),
        "ARMED" => Some(ModelConditionFlags::ARMED),
        "SECONDLIFE" => Some(ModelConditionFlags::SECOND_LIFE),
        "JAMMED" => Some(ModelConditionFlags::JAMMED),
        "WEAPONSETVETERAN" => Some(ModelConditionFlags::WEAPONSET_VETERAN),
        "WEAPONSETELITE" => Some(ModelConditionFlags::WEAPONSET_ELITE),
        "WEAPONSETHERO" => Some(ModelConditionFlags::WEAPONSET_HERO),
        "WEAPONSETCRATEUPGRADEONE" => Some(ModelConditionFlags::WEAPONSET_CRATEUPGRADE_ONE),
        "WEAPONSETCRATEUPGRADETWO" => Some(ModelConditionFlags::WEAPONSET_CRATEUPGRADE_TWO),
        "WEAPONSETPLAYERUPGRADE" => Some(ModelConditionFlags::WEAPONSET_PLAYER_UPGRADE),
        _ => None,
    }
}

/// Authored ObjectCreationUpgrade module data; OCL name is resolved by the runtime owner.
#[derive(Debug, Clone, Default)]
pub struct ObjectCreationUpgradeModuleData {
    pub authored: ObjectCreationUpgradeDefinition,
    pub ocl: Option<String>,
}

impl ObjectCreationUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        let ocl = &mut self.ocl;
        self.authored.parse_from_ini_with_ocl(ini, |name| {
            *ocl = Some(name.to_owned());
        })
    }
}

impl ModuleData for ObjectCreationUpgradeModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get_object_creation_upgrade_definition(&self) -> Option<&ObjectCreationUpgradeDefinition> {
        Some(&self.authored)
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.authored.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.authored.get_module_tag_name_key()
    }
}

/// Module data for StatusBitsUpgrade
#[derive(Debug, Clone)]
pub struct StatusBitsUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    pub status_to_set: ObjectStatusMaskType,
    pub status_to_clear: ObjectStatusMaskType,
}

impl Default for StatusBitsUpgradeModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            status_to_set: ObjectStatusMaskType::none(),
            status_to_clear: ObjectStatusMaskType::none(),
        }
    }
}

impl StatusBitsUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STATUS_BITS_UPGRADE_FIELDS)
    }
}

impl ModuleData for StatusBitsUpgradeModuleData {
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

fn parse_status_to_set(
    _ini: &mut INI,
    data: &mut StatusBitsUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.status_to_set = ObjectStatusMaskType::parse_tokens(tokens.iter().copied())
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_status_to_clear(
    _ini: &mut INI,
    data: &mut StatusBitsUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.status_to_clear = ObjectStatusMaskType::parse_tokens(tokens.iter().copied())
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

const STATUS_BITS_UPGRADE_FIELDS: &[FieldParse<StatusBitsUpgradeModuleData>] =
    upgrade_mux_field_parse!(
        upgrade_mux_data,
        activation_upgrade_names,
        "StatusToSet" => parse_status_to_set,
        "StatusToClear" => parse_status_to_clear,
    );

/// Module data for stealth upgrade
/// Matches C++ StealthUpgrade (no specific module data, uses base UpgradeModuleData)
#[derive(Debug, Clone, Default)]
pub struct StealthUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl StealthUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STEALTH_UPGRADE_FIELDS)
    }
}

impl ModuleData for StealthUpgradeModuleData {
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

const STEALTH_UPGRADE_FIELDS: &[FieldParse<StealthUpgradeModuleData>] =
    upgrade_mux_field_parse!(upgrade_mux_data, activation_upgrade_names);

/// Module data for WeaponBonusUpgrade
#[derive(Debug, Clone, Default)]
pub struct WeaponBonusUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl WeaponBonusUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, WEAPON_BONUS_UPGRADE_FIELDS)
    }
}

impl ModuleData for WeaponBonusUpgradeModuleData {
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

const WEAPON_BONUS_UPGRADE_FIELDS: &[FieldParse<WeaponBonusUpgradeModuleData>] =
    upgrade_mux_field_parse!(upgrade_mux_data, activation_upgrade_names);

/// Module data for WeaponSetUpgrade
#[derive(Debug, Clone, Default)]
pub struct WeaponSetUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl WeaponSetUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, WEAPON_SET_UPGRADE_FIELDS)
    }
}

impl ModuleData for WeaponSetUpgradeModuleData {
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

const WEAPON_SET_UPGRADE_FIELDS: &[FieldParse<WeaponSetUpgradeModuleData>] =
    upgrade_mux_field_parse!(upgrade_mux_data, activation_upgrade_names);
