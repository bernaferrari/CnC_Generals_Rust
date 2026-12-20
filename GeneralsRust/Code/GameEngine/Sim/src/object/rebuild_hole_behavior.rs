//! Authored module data for RebuildHoleBehavior.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored configuration for `RebuildHoleBehavior`.
#[derive(Debug, Clone)]
pub struct RebuildHoleBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub worker_template_name: AsciiString,
    pub worker_respawn_delay: u32,
    pub hole_health_regen_percent_per_second: f32,
}

impl Default for RebuildHoleBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            worker_template_name: AsciiString::default(),
            worker_respawn_delay: 0,
            hole_health_regen_percent_per_second: 0.1,
        }
    }
}

impl ModuleData for RebuildHoleBehaviorModuleData {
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

impl RebuildHoleBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, REBUILD_HOLE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub fn parse_duration_real_frames(tokens: &[&str]) -> Result<u32, INIError> {
    Ok(INI::parse_duration_real(first_value_token(tokens)?)? as u32)
}

const REBUILD_HOLE_FIELDS: &[FieldParse<RebuildHoleBehaviorModuleData>] = &[
    FieldParse {
        token: "WorkerObjectName",
        parse: |_, data, tokens| {
            let token = first_value_token(tokens)?;
            data.worker_template_name = AsciiString::from(&INI::parse_ascii_string(token)?);
            Ok(())
        },
    },
    FieldParse {
        token: "WorkerRespawnDelay",
        parse: |_, data, tokens| {
            data.worker_respawn_delay = parse_duration_real_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "HoleHealthRegen%PerSecond",
        parse: |_, data, tokens| {
            data.hole_health_regen_percent_per_second =
                INI::parse_percent_to_real(first_value_token(tokens)?)?;
            Ok(())
        },
    },
];
