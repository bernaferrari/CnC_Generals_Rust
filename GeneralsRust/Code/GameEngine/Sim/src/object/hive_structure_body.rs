//! Authored module data for `HiveStructureBody`.

use super::active_body::ACTIVE_BODY_FIELDS;
use super::structure_body::StructureBodyModuleData;
use crate::damage::{DamageType, DamageTypeFlags};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::str::FromStr;

/// Configuration data specific to hive structure bodies.
#[derive(Debug, Clone)]
pub struct HiveStructureBodyModuleData {
    /// Base structure body module data.
    pub base: StructureBodyModuleData,
    /// Damage types to propagate to slaves when they exist.
    pub damage_types_to_propagate_to_slaves: DamageTypeFlags,
    /// Damage types to swallow (not take ourselves) if no slaves exist.
    pub damage_types_to_swallow: DamageTypeFlags,
}

impl Default for HiveStructureBodyModuleData {
    fn default() -> Self {
        Self {
            base: StructureBodyModuleData::default(),
            damage_types_to_propagate_to_slaves: DamageTypeFlags::empty(),
            damage_types_to_swallow: DamageTypeFlags::empty(),
        }
    }
}

impl From<StructureBodyModuleData> for HiveStructureBodyModuleData {
    fn from(base: StructureBodyModuleData) -> Self {
        Self {
            base,
            damage_types_to_propagate_to_slaves: DamageTypeFlags::empty(),
            damage_types_to_swallow: DamageTypeFlags::empty(),
        }
    }
}

// Preserves the exact HiveStructureBody grammar: starts empty, accepts bare
// names alongside +/-, and ignores unknown damage type names. Do not replace
// with `flag_parsing::parse_damage_type_flags_tokens` (which starts from all).
fn parse_damage_type_flags(tokens: &[&str]) -> Result<DamageTypeFlags, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut flags = DamageTypeFlags::empty();
    for token in tokens {
        for entry in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if entry.eq_ignore_ascii_case("ALL") {
                flags = DamageTypeFlags::all_flags();
                continue;
            }
            if entry.eq_ignore_ascii_case("NONE") {
                flags = DamageTypeFlags::empty();
                continue;
            }

            let (remove, name) = if let Some(stripped) = entry.strip_prefix('-') {
                (true, stripped.trim())
            } else if let Some(stripped) = entry.strip_prefix('+') {
                (false, stripped.trim())
            } else {
                (false, entry)
            };

            if let Ok(damage_type) = DamageType::from_str(name) {
                let flag = DamageTypeFlags::from_bits_truncate(1 << damage_type as u64);
                if remove {
                    flags.remove(flag);
                } else {
                    flags.insert(flag);
                }
            }
        }
    }

    Ok(flags)
}

fn parse_damage_types_to_propagate(
    _ini: &mut INI,
    data: &mut HiveStructureBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_types_to_propagate_to_slaves = parse_damage_type_flags(tokens)?;
    Ok(())
}

fn parse_damage_types_to_swallow(
    _ini: &mut INI,
    data: &mut HiveStructureBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_types_to_swallow = parse_damage_type_flags(tokens)?;
    Ok(())
}

const HIVE_STRUCTURE_BODY_FIELDS: &[FieldParse<HiveStructureBodyModuleData>] = &[
    FieldParse {
        token: "PropagateDamageTypesToSlavesWhenExisting",
        parse: parse_damage_types_to_propagate,
    },
    FieldParse {
        token: "SwallowDamageTypesIfSlavesNotExisting",
        parse: parse_damage_types_to_swallow,
    },
];

impl HiveStructureBodyModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base.base,
            ACTIVE_BODY_FIELDS,
            HIVE_STRUCTURE_BODY_FIELDS,
        )
    }
}

impl ModuleData for HiveStructureBodyModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}
