//! Authored module data for `InstantDeathBehavior`.

use crate::object::die_module_data::{
    DieModuleData, parse_die_mux_death_types, parse_die_mux_exempt_status,
    parse_die_mux_required_status, parse_die_mux_veterancy_levels,
};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::any::Any;

#[derive(Debug, Clone, Default)]
pub struct InstantDeathBehaviorModuleData {
    pub base: DieModuleData,
    pub fx: Vec<String>,
    pub ocls: Vec<Option<String>>,
    pub weapons: Vec<String>,
}

impl ModuleData for InstantDeathBehaviorModuleData {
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

impl InstantDeathBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, INSTANT_DEATH_BEHAVIOR_FIELDS)
    }
}

fn parse_fx(
    _ini: &mut INI,
    data: &mut InstantDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    for token in tokens {
        for name in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            data.fx.push(name.to_string());
        }
    }
    Ok(())
}

fn parse_ocl(
    _ini: &mut INI,
    data: &mut InstantDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    for token in tokens {
        for name in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            data.ocls
                .push((!name.eq_ignore_ascii_case("NONE")).then(|| name.to_string()));
        }
    }
    Ok(())
}

fn parse_weapon(
    _ini: &mut INI,
    data: &mut InstantDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    for token in tokens {
        for name in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            data.weapons.push(name.to_string());
        }
    }
    Ok(())
}

const INSTANT_DEATH_BEHAVIOR_FIELDS: &[FieldParse<InstantDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "DeathTypes",
        parse: |_ini, data, tokens| parse_die_mux_death_types(&mut data.base.die_mux_data, tokens),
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
        token: "FX",
        parse: parse_fx,
    },
    FieldParse {
        token: "OCL",
        parse: parse_ocl,
    },
    FieldParse {
        token: "Weapon",
        parse: parse_weapon,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_preserves_comma_split_entries_and_none_ocl_slots() {
        let mut ini = INI::new();
        let mut data = InstantDeathBehaviorModuleData::default();
        ini.with_inline_source(
            "FX = FX_A, FX_B\nOCL = OCL_First, NONE OCL_Last\nWeapon = Wpn_A,Wpn_B\nEnd\n",
            |ini| data.parse_from_ini(ini),
        )
        .unwrap();

        assert_eq!(data.fx, vec!["FX_A", "FX_B"]);
        assert_eq!(
            data.ocls,
            vec![
                Some("OCL_First".to_string()),
                None,
                Some("OCL_Last".to_string()),
            ]
        );
        assert_eq!(data.weapons, vec!["Wpn_A", "Wpn_B"]);
    }
}
