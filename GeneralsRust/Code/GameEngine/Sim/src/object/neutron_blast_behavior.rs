//! Authored module data for NeutronBlastBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real};

/// Authored parameters for NeutronBlastBehavior.
#[derive(Clone, Debug)]
pub struct NeutronBlastBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub blast_radius: Real,
    pub is_affect_airborne: Bool,
    pub affect_allies: Bool,
}

impl Default for NeutronBlastBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            blast_radius: 10.0,
            is_affect_airborne: true,
            affect_allies: true,
        }
    }
}

impl ModuleData for NeutronBlastBehaviorModuleData {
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

impl NeutronBlastBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, NEUTRON_BLAST_BEHAVIOR_FIELDS)
    }
}

fn first_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

const NEUTRON_BLAST_BEHAVIOR_FIELDS: &[FieldParse<NeutronBlastBehaviorModuleData>] = &[
    FieldParse {
        token: "BlastRadius",
        parse: |_, data, tokens| {
            data.blast_radius = INI::parse_real(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AffectAirborne",
        parse: |_, data, tokens| {
            data.is_affect_airborne = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AffectAllies",
        parse: |_, data, tokens| {
            data.affect_allies = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
];
