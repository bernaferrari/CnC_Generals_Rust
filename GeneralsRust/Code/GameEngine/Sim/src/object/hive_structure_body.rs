//! Authored module data for `HiveStructureBody`.

use super::active_body::ACTIVE_BODY_FIELDS;
use super::structure_body::StructureBodyModuleData;
use crate::damage::DamageTypeFlags;
use crate::damage::flag_parsing::parse_damage_type_flags_empty_start;
use game_engine::common::ini::{FieldParse, INI, INIError};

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
fn parse_damage_types_to_propagate(
    _ini: &mut INI,
    data: &mut HiveStructureBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_types_to_propagate_to_slaves = parse_damage_type_flags_empty_start(tokens, false)?;
    Ok(())
}

fn parse_damage_types_to_swallow(
    _ini: &mut INI,
    data: &mut HiveStructureBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_types_to_swallow = parse_damage_type_flags_empty_start(tokens, false)?;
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

impl_module_data!(HiveStructureBodyModuleData, base: base);
