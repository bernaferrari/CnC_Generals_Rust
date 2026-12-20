//! Authored module data for AutoHealBehavior.

use crate::kind_of::classic::parse_kind_of_mask;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_particle_sys::{IniParticleSys, ParticleSystemTemplate};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::sync::Arc;

const UINT_MAX: u32 = u32::MAX;
const KIND_OF_MASK_ALL: u128 = u128::MAX;
const KIND_OF_MASK_NONE: u128 = 0;

/// AutoHealBehaviorModuleData - Configuration for AutoHeal behavior.
#[derive(Clone, Debug)]
pub struct AutoHealBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    pub initially_active: bool,
    pub single_burst: bool,
    pub healing_amount: i32,
    pub healing_delay: u32,
    pub start_healing_delay: u32,
    pub radius: f32,
    pub affects_whole_player: bool,
    pub skip_self_for_healing: bool,
    pub kind_of: u128,
    pub forbidden_kind_of: u128,
    pub radius_particle_system_tmpl: Option<Arc<ParticleSystemTemplate>>,
    pub unit_heal_pulse_particle_system_tmpl: Option<Arc<ParticleSystemTemplate>>,
}

impl AutoHealBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            initially_active: false,
            single_burst: false,
            healing_amount: 0,
            healing_delay: UINT_MAX,
            start_healing_delay: 0,
            radius: 0.0,
            affects_whole_player: false,
            skip_self_for_healing: false,
            kind_of: KIND_OF_MASK_ALL,
            forbidden_kind_of: KIND_OF_MASK_NONE,
            radius_particle_system_tmpl: None,
            unit_heal_pulse_particle_system_tmpl: None,
        }
    }

    /// C++ `ModuleTag_DefaultAutoHealBehavior` inheritable retail values.
    /// StartsActive=Yes, HealingAmount=2, HealingDelay=1000ms, StartHealingDelay=5000ms, radius 0.
    pub fn default_auto_heal() -> Self {
        let mut data = Self::new();
        data.initially_active = true;
        data.healing_amount = 2;
        data.healing_delay = 30;
        data.start_healing_delay = 150;
        data.radius = 0.0;
        data
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, AUTO_HEAL_BEHAVIOR_FIELDS)
    }
}

impl Default for AutoHealBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for AutoHealBehaviorModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_bool_flag(value: &str) -> Result<bool, INIError> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" | "on" => Ok(true),
        "false" | "no" | "0" | "off" => Ok(false),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_int(value: &str) -> Result<i32, INIError> {
    value.parse::<i32>().map_err(|_| INIError::InvalidData)
}

fn parse_real(value: &str) -> Result<f32, INIError> {
    INI::parse_real(value)
}

fn parse_starts_active_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.initially_active = parse_bool_flag(value)?;
    Ok(())
}

fn parse_single_burst_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.single_burst = parse_bool_flag(value)?;
    Ok(())
}

fn parse_healing_amount_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.healing_amount = parse_int(value)?;
    Ok(())
}

fn parse_healing_delay_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.healing_delay = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_start_healing_delay_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.start_healing_delay = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_radius_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.radius = parse_real(value)?;
    Ok(())
}

fn parse_affects_whole_player_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.affects_whole_player = parse_bool_flag(value)?;
    Ok(())
}

fn parse_skip_self_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.skip_self_for_healing = parse_bool_flag(value)?;
    Ok(())
}

fn parse_kind_of_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.kind_of = parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_forbidden_kind_of_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.forbidden_kind_of = parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_particle_system_template(
    tokens: &[&str],
) -> Result<Option<Arc<ParticleSystemTemplate>>, INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let name = AsciiString::from(value);
    // C++ INI::parseParticleSystemTemplate:
    // TheParticleSystemManager->findTemplate(token). Missing names stay NULL;
    // never synthesize an empty ParticleSystemTemplate shell.
    Ok(IniParticleSys::find_template_by_name(&name).map(Arc::new))
}

fn parse_radius_particle_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.radius_particle_system_tmpl = parse_particle_system_template(tokens)?;
    Ok(())
}

fn parse_pulse_particle_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.unit_heal_pulse_particle_system_tmpl = parse_particle_system_template(tokens)?;
    Ok(())
}

fn parse_triggered_by_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_conflicts_with_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_removes_upgrades_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_requires_all_triggers_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

fn parse_fx_list_upgrade_field(
    _ini: &mut INI,
    data: &mut AutoHealBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_fx_list_upgrade_tokens(tokens)
}

pub const AUTO_HEAL_BEHAVIOR_FIELDS: &[FieldParse<AutoHealBehaviorModuleData>] = &[
    FieldParse {
        token: "StartsActive",
        parse: parse_starts_active_field,
    },
    FieldParse {
        token: "SingleBurst",
        parse: parse_single_burst_field,
    },
    FieldParse {
        token: "HealingAmount",
        parse: parse_healing_amount_field,
    },
    FieldParse {
        token: "HealingDelay",
        parse: parse_healing_delay_field,
    },
    FieldParse {
        token: "StartHealingDelay",
        parse: parse_start_healing_delay_field,
    },
    FieldParse {
        token: "Radius",
        parse: parse_radius_field,
    },
    FieldParse {
        token: "AffectsWholePlayer",
        parse: parse_affects_whole_player_field,
    },
    FieldParse {
        token: "SkipSelfForHealing",
        parse: parse_skip_self_field,
    },
    FieldParse {
        token: "KindOf",
        parse: parse_kind_of_field,
    },
    FieldParse {
        token: "ForbiddenKindOf",
        parse: parse_forbidden_kind_of_field,
    },
    FieldParse {
        token: "RadiusParticleSystemName",
        parse: parse_radius_particle_field,
    },
    FieldParse {
        token: "UnitHealPulseParticleSystemName",
        parse: parse_pulse_particle_field,
    },
    FieldParse {
        token: "TriggeredBy",
        parse: parse_triggered_by_field,
    },
    FieldParse {
        token: "ConflictsWith",
        parse: parse_conflicts_with_field,
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: parse_removes_upgrades_field,
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: parse_requires_all_triggers_field,
    },
    FieldParse {
        token: "FXListUpgrade",
        parse: parse_fx_list_upgrade_field,
    },
];
