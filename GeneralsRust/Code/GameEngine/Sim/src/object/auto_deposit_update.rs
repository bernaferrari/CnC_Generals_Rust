//! Authored module data for AutoDepositUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::rts::AsciiString;
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Upgrade pair structure for supply boost. Matches C++ `AutoDepositUpdate.cpp` lines 47-76.
#[derive(Clone, Debug)]
pub struct UpgradePair {
    pub upgrade_type: AsciiString,
    pub boost_amount: i32,
}

/// Configuration for auto deposit behavior.
#[derive(Clone, Debug)]
pub struct AutoDepositUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Frames between deposits.
    pub deposit_frame: u32,
    /// Amount to deposit each time.
    pub deposit_amount: i32,
    /// Bonus awarded on initial capture.
    pub initial_capture_bonus: i32,
    /// Whether this is actual money or just a counter.
    pub is_actual_money: bool,
    /// List of upgrade pairs that boost supply.
    pub upgrade_boost: Vec<UpgradePair>,
}

impl Default for AutoDepositUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            deposit_frame: 0,
            deposit_amount: 0,
            initial_capture_bonus: 0,
            is_actual_money: true,
            upgrade_boost: Vec::new(),
        }
    }
}

impl ModuleData for AutoDepositUpdateModuleData {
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

impl AutoDepositUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, AUTO_DEPOSIT_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

pub const AUTO_DEPOSIT_UPDATE_FIELDS: &[FieldParse<AutoDepositUpdateModuleData>] = &[
    FieldParse {
        token: "DepositTiming",
        parse: |_ini, data, tokens| {
            data.deposit_frame = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DepositAmount",
        parse: |_ini, data, tokens| {
            data.deposit_amount = INI::parse_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialCaptureBonus",
        parse: |_ini, data, tokens| {
            data.initial_capture_bonus = INI::parse_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ActualMoney",
        parse: |_ini, data, tokens| {
            data.is_actual_money = INI::parse_bool(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "UpgradedBoost",
        parse: |_ini, data, tokens| {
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
            let upgrade_type = AsciiString::from(iter.next().ok_or(INIError::InvalidData)?);

            let second_key = iter.next().ok_or(INIError::InvalidData)?;
            if !second_key.eq_ignore_ascii_case("Boost") {
                return Err(INIError::InvalidData);
            }
            let boost_amount = INI::parse_int(iter.next().ok_or(INIError::InvalidData)?)?;

            data.upgrade_boost.push(UpgradePair {
                upgrade_type,
                boost_amount,
            });
            Ok(())
        },
    },
];
