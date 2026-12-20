//! Authored module data for `UndeadBody`.

use super::active_body::{ACTIVE_BODY_FIELDS, ActiveBodyModuleData};
use game_engine::common::ini::{FieldParse, INI, INIError};

/// Configuration data specific to undead bodies.
#[derive(Debug, Clone)]
pub struct UndeadBodyModuleData {
    /// Base active body module data.
    pub base: ActiveBodyModuleData,
    /// Maximum health for the second life.
    pub second_life_max_health: f32,
}

impl Default for UndeadBodyModuleData {
    fn default() -> Self {
        Self {
            base: ActiveBodyModuleData::default(),
            second_life_max_health: 1.0,
        }
    }
}

impl From<ActiveBodyModuleData> for UndeadBodyModuleData {
    fn from(base: ActiveBodyModuleData) -> Self {
        Self {
            base,
            second_life_max_health: 1.0,
        }
    }
}

fn parse_second_life_max_health(
    _ini: &mut INI,
    data: &mut UndeadBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.second_life_max_health = INI::parse_real(token)?;
    Ok(())
}

const UNDEAD_BODY_FIELDS: &[FieldParse<UndeadBodyModuleData>] = &[FieldParse {
    token: "SecondLifeMaxHealth",
    parse: parse_second_life_max_health,
}];

impl UndeadBodyModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            ACTIVE_BODY_FIELDS,
            UNDEAD_BODY_FIELDS,
        )
    }
}

impl_module_data!(UndeadBodyModuleData, base: base);
