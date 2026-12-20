//! Authored module data for `CountermeasuresBehavior`.

use std::any::Any;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_ascii_string(value: &str) -> Result<AsciiString, INIError> {
    Ok(AsciiString::from(&INI::parse_ascii_string(value)?))
}

fn parse_unsigned(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_unsigned_int(value)
}

fn parse_real(value: &str) -> Result<Real, INIError> {
    INI::parse_real(value)
}

fn parse_bool(value: &str) -> Result<Bool, INIError> {
    INI::parse_bool(value)
}

fn parse_angle(value: &str) -> Result<Real, INIError> {
    INI::parse_angle_real(value)
}

pub fn parse_duration_frames(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(value)
}

fn parse_mux_triggered_by(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_mux_conflicts_with(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_mux_removes_upgrades(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_mux_requires_all_triggers(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

fn parse_mux_fx_list_upgrade(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_fx_list_upgrade_tokens(tokens)
}

fn parse_flare_template_name_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.flare_template_name = parse_ascii_string(value)?;
    Ok(())
}

fn parse_flare_bone_base_name_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.flare_bone_base_name = parse_ascii_string(value)?;
    Ok(())
}

fn parse_volley_size_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_size = parse_unsigned(value)?;
    Ok(())
}

fn parse_volley_arc_angle_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_arc_angle = parse_angle(value)?;
    Ok(())
}

fn parse_volley_velocity_factor_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.volley_velocity_factor = parse_real(value)?;
    Ok(())
}

fn parse_delay_between_volleys_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.frames_between_volleys = parse_duration_frames(value)?;
    Ok(())
}

fn parse_number_of_volleys_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.number_of_volleys = parse_unsigned(value)?;
    Ok(())
}

fn parse_reload_time_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.reload_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_evasion_rate_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.evasion_rate = INI::parse_percent_to_real(value)?;
    Ok(())
}

fn parse_must_reload_at_airfield_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.must_reload_at_airfield = parse_bool(value)?;
    Ok(())
}

fn parse_missile_decoy_delay_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.missile_decoy_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_reaction_launch_latency_field(
    _ini: &mut INI,
    data: &mut CountermeasuresBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.countermeasure_reaction_frames = parse_duration_frames(value)?;
    Ok(())
}

// C++ CountermeasuresBehavior.h:54-75 adds UpgradeMuxData's table to the
// same body. A second parser pass would begin after End and lose inheritance.
const COUNTERMEASURES_BEHAVIOR_FIELDS: &[FieldParse<CountermeasuresBehaviorModuleData>] = &[
    FieldParse {
        token: "TriggeredBy",
        parse: parse_mux_triggered_by,
    },
    FieldParse {
        token: "ConflictsWith",
        parse: parse_mux_conflicts_with,
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: parse_mux_removes_upgrades,
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: parse_mux_requires_all_triggers,
    },
    FieldParse {
        token: "FXListUpgrade",
        parse: parse_mux_fx_list_upgrade,
    },
    FieldParse {
        token: "FlareTemplateName",
        parse: parse_flare_template_name_field,
    },
    FieldParse {
        token: "FlareBoneBaseName",
        parse: parse_flare_bone_base_name_field,
    },
    FieldParse {
        token: "VolleySize",
        parse: parse_volley_size_field,
    },
    FieldParse {
        token: "VolleyArcAngle",
        parse: parse_volley_arc_angle_field,
    },
    FieldParse {
        token: "VolleyVelocityFactor",
        parse: parse_volley_velocity_factor_field,
    },
    FieldParse {
        token: "DelayBetweenVolleys",
        parse: parse_delay_between_volleys_field,
    },
    FieldParse {
        token: "NumberOfVolleys",
        parse: parse_number_of_volleys_field,
    },
    FieldParse {
        token: "ReloadTime",
        parse: parse_reload_time_field,
    },
    FieldParse {
        token: "EvasionRate",
        parse: parse_evasion_rate_field,
    },
    FieldParse {
        token: "MustReloadAtAirfield",
        parse: parse_must_reload_at_airfield_field,
    },
    FieldParse {
        token: "MissileDecoyDelay",
        parse: parse_missile_decoy_delay_field,
    },
    FieldParse {
        token: "ReactionLaunchLatency",
        parse: parse_reaction_launch_latency_field,
    },
];

/// Configuration data for countermeasures behavior.
#[derive(Debug, Clone)]
pub struct CountermeasuresBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    pub flare_template_name: AsciiString,
    pub flare_bone_base_name: AsciiString,
    pub evasion_rate: Real,
    pub volley_size: UnsignedInt,
    pub volley_arc_angle: Real,
    pub volley_velocity_factor: Real,
    pub frames_between_volleys: UnsignedInt,
    pub number_of_volleys: UnsignedInt,
    pub reload_frames: UnsignedInt,
    pub missile_decoy_frames: UnsignedInt,
    pub countermeasure_reaction_frames: UnsignedInt,
    pub must_reload_at_airfield: Bool,
}

impl CountermeasuresBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            flare_template_name: AsciiString::default(),
            flare_bone_base_name: AsciiString::default(),
            evasion_rate: 0.0,
            volley_size: 0,
            volley_arc_angle: 0.0,
            volley_velocity_factor: 1.0,
            frames_between_volleys: 0,
            number_of_volleys: 0,
            reload_frames: 0,
            missile_decoy_frames: 0,
            countermeasure_reaction_frames: 0,
            must_reload_at_airfield: false,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, COUNTERMEASURES_BEHAVIOR_FIELDS)
    }
}

impl Default for CountermeasuresBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for CountermeasuresBehaviorModuleData {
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
