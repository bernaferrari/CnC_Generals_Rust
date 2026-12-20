//! Authored module data for SmartBombTargetHomingUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// INI-configurable data for SmartBombTargetHomingUpdate.
#[derive(Clone, Debug)]
pub struct SmartBombTargetHomingUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Course correction scalar (0.0-1.0) - higher = more inertia, lower = homes faster
    pub course_correction_scalar: f32,
}

impl Default for SmartBombTargetHomingUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            course_correction_scalar: 0.99, // Match C++ default
        }
    }
}

impl_module_data!(SmartBombTargetHomingUpdateModuleData);

impl SmartBombTargetHomingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SMART_BOMB_TARGET_HOMING_UPDATE_FIELDS)
    }
}

const SMART_BOMB_TARGET_HOMING_UPDATE_FIELDS: &[FieldParse<
    SmartBombTargetHomingUpdateModuleData,
>] = &[FieldParse {
    token: "CourseCorrectionScalar",
    parse: |_ini, data, tokens| {
        let token = tokens.first().ok_or(INIError::InvalidData)?;
        data.course_correction_scalar = INI::parse_real(token)?;
        Ok(())
    },
}];
