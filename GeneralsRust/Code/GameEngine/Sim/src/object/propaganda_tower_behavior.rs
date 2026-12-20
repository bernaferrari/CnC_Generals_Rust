//! Authored module data for `PropagandaTowerBehavior` moved from
//! `GameLogic/src/object/behavior/propaganda_tower_behavior.rs`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};
use std::any::Any;

/// Configuration data for propaganda tower behavior module.
#[derive(Debug, Clone)]
pub struct PropagandaTowerBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Radius of scan area.
    pub scan_radius: Real,
    /// How frequently we do an update scan (in frames).
    pub scan_delay_in_frames: UnsignedInt,
    /// How much % of max health we heal per second.
    pub auto_heal_percent_per_second: Real,
    /// Different percent to use for healing if upgraded.
    pub upgraded_auto_heal_percent_per_second: Real,
    /// FX list name to play when scan is updated.
    pub pulse_fx: Option<AsciiString>,
    /// Upgrade required to use the upgraded pulse FX.
    pub upgrade_required: AsciiString,
    /// FX list name to play for pulse when upgraded.
    pub upgraded_pulse_fx: Option<AsciiString>,
    /// Allow effect to affect ourselves.
    pub affects_self: Bool,
}

impl Default for PropagandaTowerBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            scan_radius: 1.0,
            scan_delay_in_frames: 100,
            auto_heal_percent_per_second: 0.01,
            upgraded_auto_heal_percent_per_second: 0.02,
            pulse_fx: None,
            upgrade_required: AsciiString::from(""),
            upgraded_pulse_fx: None,
            affects_self: false,
        }
    }
}

impl ModuleData for PropagandaTowerBehaviorModuleData {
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

impl PropagandaTowerBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PROPAGANDA_TOWER_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub fn parse_radius(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.scan_radius = INI::parse_real(required_value(tokens)?)?;
    Ok(())
}

pub fn parse_delay_between_updates(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.scan_delay_in_frames = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
    Ok(())
}

pub fn parse_heal_percent_each_second(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.auto_heal_percent_per_second = INI::parse_percent_to_real(required_value(tokens)?)?;
    Ok(())
}

pub fn parse_upgraded_heal_percent_each_second(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgraded_auto_heal_percent_per_second =
        INI::parse_percent_to_real(required_value(tokens)?)?;
    Ok(())
}

pub fn parse_pulse_fx(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.pulse_fx = get_fx_list_store()
        .find_fx_list(required_value(tokens)?)
        .map(|definition| definition.name.clone());
    Ok(())
}

pub fn parse_upgrade_required(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_required = AsciiString::from(required_value(tokens)?);
    Ok(())
}

pub fn parse_upgraded_pulse_fx(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgraded_pulse_fx = get_fx_list_store()
        .find_fx_list(required_value(tokens)?)
        .map(|definition| definition.name.clone());
    Ok(())
}

pub fn parse_affects_self(
    _ini: &mut INI,
    data: &mut PropagandaTowerBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.affects_self = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

pub const PROPAGANDA_TOWER_FIELDS: &[FieldParse<PropagandaTowerBehaviorModuleData>] = &[
    FieldParse {
        token: "Radius",
        parse: parse_radius,
    },
    FieldParse {
        token: "DelayBetweenUpdates",
        parse: parse_delay_between_updates,
    },
    FieldParse {
        token: "HealPercentEachSecond",
        parse: parse_heal_percent_each_second,
    },
    FieldParse {
        token: "UpgradedHealPercentEachSecond",
        parse: parse_upgraded_heal_percent_each_second,
    },
    FieldParse {
        token: "PulseFX",
        parse: parse_pulse_fx,
    },
    FieldParse {
        token: "UpgradeRequired",
        parse: parse_upgrade_required,
    },
    FieldParse {
        token: "UpgradedPulseFX",
        parse: parse_upgraded_pulse_fx,
    },
    FieldParse {
        token: "AffectsSelf",
        parse: parse_affects_self,
    },
];
