//! Authored module data for `RebuildHoleExposeDie`.

use crate::object::die_module_data::{
    DieModuleData, parse_die_mux_death_types, parse_die_mux_exempt_status,
    parse_die_mux_required_status, parse_die_mux_veterancy_levels,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real};
use std::any::Any;

/// Module data for RebuildHoleExposeDie
/// (Matches C++ RebuildHoleExposeDieModuleData)
#[derive(Debug, Clone)]
pub struct RebuildHoleExposeDieModuleData {
    pub base: DieModuleData,
    /// Name of the hole object template to create
    pub hole_name: AsciiString,
    /// Maximum health of the rebuild hole
    pub hole_max_health: Real,
    /// Whether to transfer attackers to the hole
    pub transfer_attackers: Bool,
}

impl Default for RebuildHoleExposeDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            hole_name: AsciiString::default(),
            hole_max_health: 0.0,
            transfer_attackers: true,
        }
    }
}

impl ModuleData for RebuildHoleExposeDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl RebuildHoleExposeDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, REBUILD_HOLE_EXPOSE_DIE_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_hole_name(
    _ini: &mut INI,
    data: &mut RebuildHoleExposeDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.hole_name = AsciiString::from(token);
    Ok(())
}

fn parse_hole_max_health(
    _ini: &mut INI,
    data: &mut RebuildHoleExposeDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.hole_max_health = INI::parse_real(token)?;
    Ok(())
}

fn parse_transfer_attackers(
    _ini: &mut INI,
    data: &mut RebuildHoleExposeDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.transfer_attackers = INI::parse_bool(token)?;
    Ok(())
}

const REBUILD_HOLE_EXPOSE_DIE_FIELDS: &[FieldParse<RebuildHoleExposeDieModuleData>] = &[
    FieldParse {
        token: "DeathTypes",
        parse: |_ini, data, tokens| {
            parse_die_mux_death_types(&mut data.base.die_mux_data, tokens)
        },
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: |_ini, data, tokens| {
            parse_die_mux_veterancy_levels(&mut data.base.die_mux_data, tokens)
        },
    },
    FieldParse {
        token: "RequiredStatus",
        parse: |_ini, data, tokens| {
            parse_die_mux_required_status(&mut data.base.die_mux_data, tokens)
        },
    },
    FieldParse {
        token: "ExemptStatus",
        parse: |_ini, data, tokens| {
            parse_die_mux_exempt_status(&mut data.base.die_mux_data, tokens)
        },
    },
    FieldParse {
        token: "HoleName",
        parse: parse_hole_name,
    },
    FieldParse {
        token: "HoleMaxHealth",
        parse: parse_hole_max_health,
    },
    FieldParse {
        token: "TransferAttackers",
        parse: parse_transfer_attackers,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_field_parsers_match_existing_behavior() {
        let mut data = RebuildHoleExposeDieModuleData::default();
        assert!(data.hole_name.is_empty());
        assert_eq!(data.hole_max_health, 0.0);
        assert!(data.transfer_attackers);

        let mut ini = INI::new();
        parse_hole_name(&mut ini, &mut data, &["=", "RebuildHole_Fixture"]).expect("hole name");
        parse_hole_max_health(&mut ini, &mut data, &["=", "30.0"]).expect("max health");
        parse_transfer_attackers(&mut ini, &mut data, &["=", "No"]).expect("transfer");

        assert_eq!(data.hole_name.as_str(), "RebuildHole_Fixture");
        assert_eq!(data.hole_max_health, 30.0);
        assert!(!data.transfer_attackers);
    }
}
