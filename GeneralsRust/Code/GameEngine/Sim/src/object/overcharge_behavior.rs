//! Authored module data for OverchargeBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Configuration data for OverchargeBehavior.
#[derive(Debug, Clone, Default)]
pub struct OverchargeBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// When active, this much health is drained per second (as percentage)
    pub health_percent_to_drain_per_second: f32,
    /// You cannot overcharge when object is below this health percentage
    pub not_allowed_when_health_below_percent: f32,
}

impl ModuleData for OverchargeBehaviorModuleData {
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

impl OverchargeBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, OVERCHARGE_BEHAVIOR_FIELDS)
    }
}

fn parse_percent_field(tokens: &[&str]) -> Result<f32, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_percent_to_real(token)
}

const OVERCHARGE_BEHAVIOR_FIELDS: &[FieldParse<OverchargeBehaviorModuleData>] = &[
    FieldParse {
        token: "HealthPercentToDrainPerSecond",
        parse: |_ini, data, tokens| {
            data.health_percent_to_drain_per_second = parse_percent_field(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "NotAllowedWhenHealthBelowPercent",
        parse: |_ini, data, tokens| {
            data.not_allowed_when_health_below_percent = parse_percent_field(tokens)?;
            Ok(())
        },
    },
];
