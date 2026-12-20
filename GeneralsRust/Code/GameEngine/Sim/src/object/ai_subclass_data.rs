//! Authored module data for AIUpdate subclasses moved from `GameLogic`.
//!
//! `ChinookAIUpdateModuleData` remains in `GameLogic` until its
//! `rope_color: generals_presentation::draw::RGBColor` field is decoupled from
//! `generals_presentation` (which `generals-sim` does not depend on).

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError, INILoadType};
use game_engine::common::thing::ai_update_data::{
    AI_UPDATE_FIELDS, AIUpdateModuleData, LocomotorSetType, TurretAIData,
};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real, UnsignedInt};
use std::any::Any;

const AUTO_ACQUIRE_ENEMIES_NAMES: &[&str] = &[
    "YES",
    "STEALTHED",
    "NO",
    "NOTWHILEATTACKING",
    "ATTACK_BUILDINGS",
];

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn value_tokens<'a>(tokens: &'a [&'a str]) -> Vec<&'a str> {
    tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect()
}

fn required_value_tokens<'a>(tokens: &'a [&'a str]) -> Result<Vec<&'a str>, INIError> {
    let values = value_tokens(tokens);
    if values.is_empty() {
        return Err(INIError::InvalidData);
    }
    Ok(values)
}

fn parse_auto_acquire_into(base: &mut AIUpdateModuleData, tokens: &[&str]) -> Result<(), INIError> {
    let values = value_tokens(tokens);
    let value = INI::parse_bit_string_32(&values, AUTO_ACQUIRE_ENEMIES_NAMES)?;
    base.set_auto_acquire_enemies_when_idle(value);
    Ok(())
}

fn parse_auto_acquire_required_into(
    base: &mut AIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values = required_value_tokens(tokens)?;
    let value = INI::parse_bit_string_32(&values, AUTO_ACQUIRE_ENEMIES_NAMES)?;
    base.set_auto_acquire_enemies_when_idle(value);
    Ok(())
}

fn parse_duration_field(
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_duration_unsigned_int(token)?);
    Ok(())
}

fn parse_bool_field(setter: &mut dyn FnMut(Bool), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_bool(token)?);
    Ok(())
}

fn parse_real_field(setter: &mut dyn FnMut(Real), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_real(token)?);
    Ok(())
}

fn parse_unsigned_int_field(
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_unsigned_int(token)?);
    Ok(())
}

fn parse_int_field(setter: &mut dyn FnMut(Int), tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_int(token)?);
    Ok(())
}

fn parse_locomotor_set_into(
    ini: &mut INI,
    base: &mut AIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values = required_value_tokens(tokens)?;
    if values.len() < 2 {
        return Err(INIError::InvalidData);
    }

    let set = match values[0] {
        "SET_NORMAL" => LocomotorSetType::Normal,
        "SET_NORMAL_UPGRADED" => LocomotorSetType::NormalUpgraded,
        "SET_FREEFALL" => LocomotorSetType::Freefall,
        "SET_WANDER" => LocomotorSetType::Wander,
        "SET_PANIC" => LocomotorSetType::Panic,
        "SET_TAXIING" => LocomotorSetType::Taxiing,
        "SET_SUPERSONIC" => LocomotorSetType::Supersonic,
        "SET_SLUGGISH" => LocomotorSetType::Sluggish,
        _ => return Err(INIError::InvalidData),
    };

    if base.has_locomotor_set(set) && ini.get_load_type() != INILoadType::CreateOverrides {
        return Err(INIError::InvalidData);
    }

    let mut entries = Vec::new();
    for token in values.iter().skip(1) {
        if token.is_empty() || token.eq_ignore_ascii_case("None") {
            continue;
        }
        entries.push(AsciiString::from(*token));
    }
    if entries.is_empty() {
        return Err(INIError::InvalidData);
    }
    base.set_locomotor_set_entries(set, entries);
    Ok(())
}

fn parse_turret_into(
    ini: &mut INI,
    base: &mut AIUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    if base.turret_primary().is_some() {
        return Err(INIError::InvalidData);
    }
    let mut turret = TurretAIData::default();
    turret.parse_from_ini(ini)?;
    base.set_turret_primary(turret);
    Ok(())
}

fn parse_alt_turret_into(
    ini: &mut INI,
    base: &mut AIUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    if base.turret_secondary().is_some() {
        return Err(INIError::InvalidData);
    }
    let mut turret = TurretAIData::default();
    turret.parse_from_ini(ini)?;
    base.set_turret_secondary(turret);
    Ok(())
}

/// AssaultTransportAIUpdate module data (INI-driven).
#[derive(Debug, Clone)]
pub struct AssaultTransportAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
    pub members_get_healed_at_life_ratio: Real,
    pub clear_range_required_to_continue_attack_move: Real,
}

impl Default for AssaultTransportAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
            members_get_healed_at_life_ratio: 0.0,
            clear_range_required_to_continue_attack_move: 50.0,
        }
    }
}

impl AssaultTransportAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            AI_UPDATE_FIELDS,
            ASSAULT_TRANSPORT_AI_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for AssaultTransportAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

const ASSAULT_TRANSPORT_AI_UPDATE_FIELDS: &[FieldParse<AssaultTransportAIUpdateModuleData>] = &[
    FieldParse {
        token: "AutoAcquireEnemiesWhenIdle",
        parse: |_, data, tokens| parse_auto_acquire_into(&mut data.base, tokens),
    },
    FieldParse {
        token: "MoodAttackCheckRate",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_mood_attack_check_rate(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "SurrenderDuration",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_surrender_duration_frames(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "ForbidPlayerCommands",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |value| data.base.set_forbid_player_commands(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsLinked",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |value| data.base.set_turrets_linked(value), tokens)
        },
    },
    FieldParse {
        token: "MembersGetHealedAtLifeRatio",
        parse: |_, data, tokens| {
            parse_real_field(
                &mut |value| data.members_get_healed_at_life_ratio = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "ClearRangeRequiredToContinueAttackMove",
        parse: |_, data, tokens| {
            parse_real_field(
                &mut |value| data.clear_range_required_to_continue_attack_move = value,
                tokens,
            )
        },
    },
];

/// Module data for DeployStyleAIUpdate.
#[derive(Debug, Clone)]
pub struct DeployStyleAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
    pub unpack_time: UnsignedInt,
    pub pack_time: UnsignedInt,
    pub reset_turret_before_packing: Bool,
    pub turrets_function_only_when_deployed: Bool,
    pub turrets_must_center_before_packing: Bool,
    pub manual_deploy_animations: Bool,
}

impl Default for DeployStyleAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
            unpack_time: 0,
            pack_time: 0,
            reset_turret_before_packing: false,
            turrets_function_only_when_deployed: false,
            turrets_must_center_before_packing: false,
            manual_deploy_animations: false,
        }
    }
}

impl DeployStyleAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            AI_UPDATE_FIELDS,
            DEPLOY_STYLE_AI_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for DeployStyleAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

const DEPLOY_STYLE_AI_UPDATE_FIELDS: &[FieldParse<DeployStyleAIUpdateModuleData>] = &[
    FieldParse {
        token: "AutoAcquireEnemiesWhenIdle",
        parse: |_, data, tokens| parse_auto_acquire_into(&mut data.base, tokens),
    },
    FieldParse {
        token: "MoodAttackCheckRate",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_mood_attack_check_rate(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "SurrenderDuration",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_surrender_duration_frames(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "ForbidPlayerCommands",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |value| data.base.set_forbid_player_commands(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsLinked",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |value| data.base.set_turrets_linked(value), tokens)
        },
    },
    FieldParse {
        token: "UnpackTime",
        parse: |_, data, tokens| parse_duration_field(&mut |v| data.unpack_time = v, tokens),
    },
    FieldParse {
        token: "PackTime",
        parse: |_, data, tokens| parse_duration_field(&mut |v| data.pack_time = v, tokens),
    },
    FieldParse {
        token: "ResetTurretBeforePacking",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |v| data.reset_turret_before_packing = v, tokens)
        },
    },
    FieldParse {
        token: "TurretsFunctionOnlyWhenDeployed",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |v| data.turrets_function_only_when_deployed = v,
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsMustCenterBeforePacking",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |v| data.turrets_must_center_before_packing = v, tokens)
        },
    },
    FieldParse {
        token: "ManualDeployAnimations",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |v| data.manual_deploy_animations = v, tokens)
        },
    },
];

/// HackInternetAIUpdate module data (INI-driven).
#[derive(Debug, Clone)]
pub struct HackInternetAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
    pub unpack_time: UnsignedInt,
    pub pack_time: UnsignedInt,
    pub cash_update_delay: UnsignedInt,
    pub cash_update_delay_fast: UnsignedInt,
    pub regular_cash_amount: UnsignedInt,
    pub veteran_cash_amount: UnsignedInt,
    pub elite_cash_amount: UnsignedInt,
    pub heroic_cash_amount: UnsignedInt,
    pub xp_per_cash_update: UnsignedInt,
    pub pack_unpack_variation_factor: Real,
}

impl Default for HackInternetAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
            unpack_time: 0,
            pack_time: 0,
            cash_update_delay: 0,
            cash_update_delay_fast: 0,
            regular_cash_amount: 0,
            veteran_cash_amount: 0,
            elite_cash_amount: 0,
            heroic_cash_amount: 0,
            xp_per_cash_update: 0,
            pack_unpack_variation_factor: 0.0,
        }
    }
}

impl HackInternetAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            AI_UPDATE_FIELDS,
            HACK_INTERNET_AI_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for HackInternetAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

const HACK_INTERNET_AI_UPDATE_FIELDS: &[FieldParse<HackInternetAIUpdateModuleData>] = &[
    FieldParse {
        token: "AutoAcquireEnemiesWhenIdle",
        parse: |_, data, tokens| parse_auto_acquire_required_into(&mut data.base, tokens),
    },
    FieldParse {
        token: "MoodAttackCheckRate",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_mood_attack_check_rate(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "SurrenderDuration",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_surrender_duration_frames(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "ForbidPlayerCommands",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |value| data.base.set_forbid_player_commands(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsLinked",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |value| data.base.set_turrets_linked(value), tokens)
        },
    },
    FieldParse {
        token: "UnpackTime",
        parse: |_, data, tokens| {
            parse_duration_field(&mut |value| data.unpack_time = value, tokens)
        },
    },
    FieldParse {
        token: "PackTime",
        parse: |_, data, tokens| parse_duration_field(&mut |value| data.pack_time = value, tokens),
    },
    FieldParse {
        token: "PackUnpackVariationFactor",
        parse: |_, data, tokens| {
            parse_real_field(
                &mut |value| data.pack_unpack_variation_factor = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "CashUpdateDelay",
        parse: |_, data, tokens| {
            parse_duration_field(&mut |value| data.cash_update_delay = value, tokens)
        },
    },
    FieldParse {
        token: "CashUpdateDelayFast",
        parse: |_, data, tokens| {
            parse_duration_field(&mut |value| data.cash_update_delay_fast = value, tokens)
        },
    },
    FieldParse {
        token: "RegularCashAmount",
        parse: |_, data, tokens| {
            parse_unsigned_int_field(&mut |value| data.regular_cash_amount = value, tokens)
        },
    },
    FieldParse {
        token: "VeteranCashAmount",
        parse: |_, data, tokens| {
            parse_unsigned_int_field(&mut |value| data.veteran_cash_amount = value, tokens)
        },
    },
    FieldParse {
        token: "EliteCashAmount",
        parse: |_, data, tokens| {
            parse_unsigned_int_field(&mut |value| data.elite_cash_amount = value, tokens)
        },
    },
    FieldParse {
        token: "HeroicCashAmount",
        parse: |_, data, tokens| {
            parse_unsigned_int_field(&mut |value| data.heroic_cash_amount = value, tokens)
        },
    },
    FieldParse {
        token: "XpPerCashUpdate",
        parse: |_, data, tokens| {
            parse_unsigned_int_field(&mut |value| data.xp_per_cash_update = value, tokens)
        },
    },
];

/// Module data for RailedTransportAIUpdate.
#[derive(Debug, Clone)]
pub struct RailedTransportAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
    pub path_prefix_name: AsciiString,
}

impl Default for RailedTransportAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
            path_prefix_name: AsciiString::new(),
        }
    }
}

impl RailedTransportAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            AI_UPDATE_FIELDS,
            RAILED_TRANSPORT_AI_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for RailedTransportAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

fn parse_path_prefix_name(
    _ini: &mut INI,
    data: &mut RailedTransportAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.path_prefix_name = AsciiString::from(&INI::parse_ascii_string(token)?);
    Ok(())
}

const RAILED_TRANSPORT_AI_UPDATE_FIELDS: &[FieldParse<RailedTransportAIUpdateModuleData>] = &[
    FieldParse {
        token: "AutoAcquireEnemiesWhenIdle",
        parse: |_, data, tokens| parse_auto_acquire_into(&mut data.base, tokens),
    },
    FieldParse {
        token: "MoodAttackCheckRate",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_mood_attack_check_rate(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "SurrenderDuration",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_surrender_duration_frames(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "ForbidPlayerCommands",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |value| data.base.set_forbid_player_commands(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsLinked",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |value| data.base.set_turrets_linked(value), tokens)
        },
    },
    FieldParse {
        token: "PathPrefixName",
        parse: parse_path_prefix_name,
    },
];

/// SupplyTruckAIUpdate module data (INI-driven).
#[derive(Debug, Clone)]
pub struct SupplyTruckAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
    pub max_boxes_data: Int,
    pub center_delay: UnsignedInt,
    pub warehouse_delay: UnsignedInt,
    pub warehouse_scan_distance: Real,
    pub supplies_depleted_voice: AsciiString,
}

impl Default for SupplyTruckAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
            max_boxes_data: 0,
            center_delay: 0,
            warehouse_delay: 0,
            warehouse_scan_distance: 100.0,
            supplies_depleted_voice: AsciiString::new(),
        }
    }
}

impl SupplyTruckAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            AI_UPDATE_FIELDS,
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
        )
    }
}

impl ModuleData for SupplyTruckAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

fn parse_supply_truck_audio_event(
    _ini: &mut INI,
    data: &mut SupplyTruckAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.supplies_depleted_voice = AsciiString::from(token);
    Ok(())
}

const SUPPLY_TRUCK_AI_UPDATE_FIELDS: &[FieldParse<SupplyTruckAIUpdateModuleData>] = &[
    FieldParse {
        token: "Turret",
        parse: |ini, data, tokens| parse_turret_into(ini, &mut data.base, tokens),
    },
    FieldParse {
        token: "AltTurret",
        parse: |ini, data, tokens| parse_alt_turret_into(ini, &mut data.base, tokens),
    },
    FieldParse {
        token: "AutoAcquireEnemiesWhenIdle",
        parse: |_, data, tokens| parse_auto_acquire_required_into(&mut data.base, tokens),
    },
    FieldParse {
        token: "Locomotor",
        parse: |ini, data, tokens| parse_locomotor_set_into(ini, &mut data.base, tokens),
    },
    FieldParse {
        token: "MoodAttackCheckRate",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_mood_attack_check_rate(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "SurrenderDuration",
        parse: |_, data, tokens| {
            parse_duration_field(
                &mut |value| data.base.set_surrender_duration_frames(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "ForbidPlayerCommands",
        parse: |_, data, tokens| {
            parse_bool_field(
                &mut |value| data.base.set_forbid_player_commands(value),
                tokens,
            )
        },
    },
    FieldParse {
        token: "TurretsLinked",
        parse: |_, data, tokens| {
            parse_bool_field(&mut |value| data.base.set_turrets_linked(value), tokens)
        },
    },
    FieldParse {
        token: "MaxBoxes",
        parse: |_, data, tokens| parse_int_field(&mut |value| data.max_boxes_data = value, tokens),
    },
    FieldParse {
        token: "SupplyCenterActionDelay",
        parse: |_, data, tokens| {
            parse_duration_field(&mut |value| data.center_delay = value, tokens)
        },
    },
    FieldParse {
        token: "SupplyWarehouseActionDelay",
        parse: |_, data, tokens| {
            parse_duration_field(&mut |value| data.warehouse_delay = value, tokens)
        },
    },
    FieldParse {
        token: "SupplyWarehouseScanDistance",
        parse: |_, data, tokens| {
            parse_real_field(&mut |value| data.warehouse_scan_distance = value, tokens)
        },
    },
    FieldParse {
        token: "SuppliesDepletedVoice",
        parse: parse_supply_truck_audio_event,
    },
];

/// Module data for TransportAIUpdate.
#[derive(Debug, Clone)]
pub struct TransportAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
}

impl Default for TransportAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
        }
    }
}

impl TransportAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // C++ TransportAIUpdate uses inherited AIUpdateModuleData::buildFieldParse.
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for TransportAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

/// Module data for WanderAIUpdate.
#[derive(Debug, Clone)]
pub struct WanderAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: AIUpdateModuleData,
}

impl Default for WanderAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: AIUpdateModuleData::default(),
        }
    }
}

impl WanderAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // C++ WanderAIUpdate uses inherited AIUpdateModuleData::buildFieldParse.
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for WanderAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.base)
    }

    fn ai_update_data_mut(&mut self) -> Option<&mut AIUpdateModuleData> {
        Some(&mut self.base)
    }
}

/// POWTruckAIUpdate configuration fields.
#[derive(Debug, Clone)]
pub struct POWTruckAIUpdateData {
    /// After this long we seek out targets in AUTOMATIC mode.
    pub bored_time_in_frames: UnsignedInt,
    /// This close is considered "at the prison" for purposes of waiting.
    pub hang_around_prison_distance: Real,
}

impl Default for POWTruckAIUpdateData {
    fn default() -> Self {
        Self {
            bored_time_in_frames: 0,
            hang_around_prison_distance: 0.0,
        }
    }
}

/// Module data for POWTruckAIUpdate.
#[derive(Debug, Clone)]
pub struct POWTruckAIUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub base: POWTruckAIUpdateData,
}

impl Default for POWTruckAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            base: POWTruckAIUpdateData::default(),
        }
    }
}

impl ModuleData for POWTruckAIUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn is_ai_module_data(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_field<T>(
        fields: &[FieldParse<T>],
        data: &mut T,
        token: &str,
        values: &[&str],
    ) {
        let field = fields
            .iter()
            .find(|field| field.token == token)
            .expect("field exists");
        let mut ini = INI::new();
        (field.parse)(&mut ini, data, values).expect("field parses");
    }

    #[test]
    fn assault_transport_fields_accept_ini_equals_token() {
        let mut data = AssaultTransportAIUpdateModuleData::default();

        parse_auto_acquire_into(&mut data.base, &["=", "YES", "ATTACK_BUILDINGS"]).unwrap();
        parse_duration_field(
            &mut |value| data.base.set_mood_attack_check_rate(value),
            &["=", "2000"],
        )
        .unwrap();
        parse_duration_field(
            &mut |value| data.base.set_surrender_duration_frames(value),
            &["=", "3000"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_forbid_player_commands(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_turrets_linked(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_real_field(
            &mut |value| data.members_get_healed_at_life_ratio = value,
            &["=", "0.6"],
        )
        .unwrap();
        parse_real_field(
            &mut |value| data.clear_range_required_to_continue_attack_move = value,
            &["=", "125.0"],
        )
        .unwrap();

        assert_eq!(data.base.auto_acquire_enemies_when_idle(), 0b10001);
        assert_eq!(data.base.mood_attack_check_rate(), 60);
        assert_eq!(data.base.surrender_duration_frames(), 90);
        assert!(data.base.forbid_player_commands());
        assert!(data.base.turrets_linked());
        assert!((data.members_get_healed_at_life_ratio - 0.6).abs() < f32::EPSILON);
        assert!((data.clear_range_required_to_continue_attack_move - 125.0).abs() < f32::EPSILON);
    }

    #[test]
    fn deploy_style_fields_accept_ini_equals_token() {
        let mut data = DeployStyleAIUpdateModuleData::default();

        parse_auto_acquire_into(&mut data.base, &["=", "YES", "ATTACK_BUILDINGS"]).unwrap();
        parse_duration_field(
            &mut |value| data.base.set_mood_attack_check_rate(value),
            &["=", "2000"],
        )
        .unwrap();
        parse_duration_field(
            &mut |value| data.base.set_surrender_duration_frames(value),
            &["=", "3000"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_forbid_player_commands(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_turrets_linked(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_duration_field(&mut |value| data.unpack_time = value, &["=", "1500"]).unwrap();
        parse_duration_field(&mut |value| data.pack_time = value, &["=", "2500"]).unwrap();
        parse_bool_field(
            &mut |value| data.reset_turret_before_packing = value,
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.turrets_function_only_when_deployed = value,
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.turrets_must_center_before_packing = value,
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.manual_deploy_animations = value,
            &["=", "Yes"],
        )
        .unwrap();

        assert_eq!(data.base.auto_acquire_enemies_when_idle(), 0b10001);
        assert_eq!(data.base.mood_attack_check_rate(), 60);
        assert_eq!(data.base.surrender_duration_frames(), 90);
        assert!(data.base.forbid_player_commands());
        assert!(data.base.turrets_linked());
        assert_eq!(data.unpack_time, 45);
        assert_eq!(data.pack_time, 75);
        assert!(data.reset_turret_before_packing);
        assert!(data.turrets_function_only_when_deployed);
        assert!(data.turrets_must_center_before_packing);
        assert!(data.manual_deploy_animations);
    }

    #[test]
    fn hack_internet_fields_accept_ini_equals_token() {
        let mut data = HackInternetAIUpdateModuleData::default();

        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "AutoAcquireEnemiesWhenIdle",
            &["=", "YES", "ATTACK_BUILDINGS"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "MoodAttackCheckRate",
            &["=", "2000"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "SurrenderDuration",
            &["=", "3000"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "ForbidPlayerCommands",
            &["=", "Yes"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "TurretsLinked",
            &["=", "Yes"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "UnpackTime",
            &["=", "1200"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "PackTime",
            &["=", "900"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "PackUnpackVariationFactor",
            &["=", "0.25"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "CashUpdateDelay",
            &["=", "4000"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "CashUpdateDelayFast",
            &["=", "1000"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "RegularCashAmount",
            &["=", "5"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "VeteranCashAmount",
            &["=", "6"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "EliteCashAmount",
            &["=", "7"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "HeroicCashAmount",
            &["=", "8"],
        );
        parse_field(
            HACK_INTERNET_AI_UPDATE_FIELDS,
            &mut data,
            "XpPerCashUpdate",
            &["=", "9"],
        );

        assert_ne!(data.base.auto_acquire_enemies_when_idle(), 0);
        assert_eq!(data.base.mood_attack_check_rate(), 60);
        assert_eq!(data.base.surrender_duration_frames(), 90);
        assert!(data.base.forbid_player_commands());
        assert!(data.base.turrets_linked());
        assert_eq!(data.unpack_time, 36);
        assert_eq!(data.pack_time, 27);
        assert_eq!(data.pack_unpack_variation_factor, 0.25);
        assert_eq!(data.cash_update_delay, 120);
        assert_eq!(data.cash_update_delay_fast, 30);
        assert_eq!(data.regular_cash_amount, 5);
        assert_eq!(data.veteran_cash_amount, 6);
        assert_eq!(data.elite_cash_amount, 7);
        assert_eq!(data.heroic_cash_amount, 8);
        assert_eq!(data.xp_per_cash_update, 9);
    }

    #[test]
    fn railed_transport_fields_accept_ini_equals_token() {
        let mut ini = INI::new();
        let mut data = RailedTransportAIUpdateModuleData::default();

        parse_auto_acquire_into(&mut data.base, &["=", "YES", "ATTACK_BUILDINGS"]).unwrap();
        parse_duration_field(
            &mut |value| data.base.set_mood_attack_check_rate(value),
            &["=", "2000"],
        )
        .unwrap();
        parse_duration_field(
            &mut |value| data.base.set_surrender_duration_frames(value),
            &["=", "3000"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_forbid_player_commands(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_bool_field(
            &mut |value| data.base.set_turrets_linked(value),
            &["=", "Yes"],
        )
        .unwrap();
        parse_path_prefix_name(&mut ini, &mut data, &["=", "TrainPath"]).unwrap();

        assert_eq!(data.base.auto_acquire_enemies_when_idle(), 0b10001);
        assert_eq!(data.base.mood_attack_check_rate(), 60);
        assert_eq!(data.base.surrender_duration_frames(), 90);
        assert!(data.base.forbid_player_commands());
        assert!(data.base.turrets_linked());
        assert_eq!(data.path_prefix_name.as_str(), "TrainPath");
    }

    #[test]
    fn supply_truck_fields_accept_ini_equals_token() {
        let mut data = SupplyTruckAIUpdateModuleData::default();

        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "AutoAcquireEnemiesWhenIdle",
            &["=", "YES", "ATTACK_BUILDINGS"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "Locomotor",
            &["=", "SET_NORMAL", "SupplyTruckLocomotor"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "MoodAttackCheckRate",
            &["=", "2000"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "SurrenderDuration",
            &["=", "3000"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "ForbidPlayerCommands",
            &["=", "Yes"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "TurretsLinked",
            &["=", "Yes"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "MaxBoxes",
            &["=", "5"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "SupplyCenterActionDelay",
            &["=", "1200"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "SupplyWarehouseActionDelay",
            &["=", "900"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "SupplyWarehouseScanDistance",
            &["=", "275.5"],
        );
        parse_field(
            SUPPLY_TRUCK_AI_UPDATE_FIELDS,
            &mut data,
            "SuppliesDepletedVoice",
            &["=", "SupplyTruckEmpty"],
        );

        assert_ne!(data.base.auto_acquire_enemies_when_idle(), 0);
        assert!(data.base.has_locomotor_set(LocomotorSetType::Normal));
        assert_eq!(data.base.mood_attack_check_rate(), 60);
        assert_eq!(data.base.surrender_duration_frames(), 90);
        assert!(data.base.forbid_player_commands());
        assert!(data.base.turrets_linked());
        assert_eq!(data.max_boxes_data, 5);
        assert_eq!(data.center_delay, 36);
        assert_eq!(data.warehouse_delay, 27);
        assert_eq!(data.warehouse_scan_distance, 275.5);
        assert_eq!(data.supplies_depleted_voice.as_str(), "SupplyTruckEmpty");
    }
}
