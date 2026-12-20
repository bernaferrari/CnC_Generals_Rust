//! Authored module data for `FireWeaponWhenDamagedBehavior`.

use crate::damage::{DamageType, DamageTypeFlags};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real};
use std::any::Any;
use std::str::FromStr;

/// FireWeaponWhenDamagedBehaviorModuleData - Configuration
/// Matches C++ FireWeaponWhenDamagedBehavior.h module data structure
#[derive(Clone, Debug)]
pub struct FireWeaponWhenDamagedBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,

    // Reaction weapons - fire once on damage. Matches C++ lines 50-73
    pub reaction_weapon_pristine: Option<String>,
    pub reaction_weapon_damaged: Option<String>,
    pub reaction_weapon_really_damaged: Option<String>,
    pub reaction_weapon_rubble: Option<String>,

    // Continuous weapons - fire repeatedly. Matches C++ lines 76-99
    pub continuous_weapon_pristine: Option<String>,
    pub continuous_weapon_damaged: Option<String>,
    pub continuous_weapon_really_damaged: Option<String>,
    pub continuous_weapon_rubble: Option<String>,

    // Damage filter. Matches C++ line 154
    pub damage_types: DamageTypeFlags, // Bitmask of damage types to respond to
    pub damage_amount: Real,           // Minimum damage to trigger. Matches C++ line 159
    pub initially_active: Bool,        // Matches C++ line 101
}

impl Default for FireWeaponWhenDamagedBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            reaction_weapon_pristine: None,
            reaction_weapon_damaged: None,
            reaction_weapon_really_damaged: None,
            reaction_weapon_rubble: None,
            continuous_weapon_pristine: None,
            continuous_weapon_damaged: None,
            continuous_weapon_really_damaged: None,
            continuous_weapon_rubble: None,
            damage_types: DamageTypeFlags::all_flags(),
            damage_amount: 0.0,
            initially_active: false,
        }
    }
}

impl ModuleData for FireWeaponWhenDamagedBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl FireWeaponWhenDamagedBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_WEAPON_WHEN_DAMAGED_FIELDS)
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

fn parse_starts_active(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.initially_active = INI::parse_bool(token)?;
    Ok(())
}

fn parse_weapon_template_name(tokens: &[&str]) -> Result<Option<String>, INIError> {
    let token = required_value(tokens)?;
    Ok((!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string()))
}

fn parse_reaction_weapon_pristine(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.reaction_weapon_pristine = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_reaction_weapon_damaged(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.reaction_weapon_damaged = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_reaction_weapon_really_damaged(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.reaction_weapon_really_damaged = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_reaction_weapon_rubble(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.reaction_weapon_rubble = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_continuous_weapon_pristine(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.continuous_weapon_pristine = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_continuous_weapon_damaged(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.continuous_weapon_damaged = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_continuous_weapon_really_damaged(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.continuous_weapon_really_damaged = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_continuous_weapon_rubble(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.continuous_weapon_rubble = parse_weapon_template_name(tokens)?;
    Ok(())
}

fn parse_damage_types(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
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

    data.damage_types = flags;
    Ok(())
}

fn parse_damage_amount(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.damage_amount = INI::parse_real(token)?;
    Ok(())
}

fn parse_triggered_by(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_conflicts_with(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_removes_upgrades(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_requires_all_triggers(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDamagedBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

const FIRE_WEAPON_WHEN_DAMAGED_FIELDS: &[FieldParse<FireWeaponWhenDamagedBehaviorModuleData>] = &[
    FieldParse {
        token: "StartsActive",
        parse: parse_starts_active,
    },
    FieldParse {
        token: "ReactionWeaponPristine",
        parse: parse_reaction_weapon_pristine,
    },
    FieldParse {
        token: "ReactionWeaponDamaged",
        parse: parse_reaction_weapon_damaged,
    },
    FieldParse {
        token: "ReactionWeaponReallyDamaged",
        parse: parse_reaction_weapon_really_damaged,
    },
    FieldParse {
        token: "ReactionWeaponRubble",
        parse: parse_reaction_weapon_rubble,
    },
    FieldParse {
        token: "ContinuousWeaponPristine",
        parse: parse_continuous_weapon_pristine,
    },
    FieldParse {
        token: "ContinuousWeaponDamaged",
        parse: parse_continuous_weapon_damaged,
    },
    FieldParse {
        token: "ContinuousWeaponReallyDamaged",
        parse: parse_continuous_weapon_really_damaged,
    },
    FieldParse {
        token: "ContinuousWeaponRubble",
        parse: parse_continuous_weapon_rubble,
    },
    FieldParse {
        token: "DamageTypes",
        parse: parse_damage_types,
    },
    FieldParse {
        token: "DamageAmount",
        parse: parse_damage_amount,
    },
    FieldParse {
        token: "TriggeredBy",
        parse: parse_triggered_by,
    },
    FieldParse {
        token: "ConflictsWith",
        parse: parse_conflicts_with,
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: parse_removes_upgrades,
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: parse_requires_all_triggers,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_weapon_names_and_none_clearing() {
        let mut data = FireWeaponWhenDamagedBehaviorModuleData::default();
        let mut ini = INI::new();

        parse_reaction_weapon_pristine(&mut ini, &mut data, &["=", "ReactPristine"])
            .expect("reaction pristine");
        parse_continuous_weapon_rubble(&mut ini, &mut data, &["ContRubble"])
            .expect("continuous rubble");
        assert_eq!(data.reaction_weapon_pristine.as_deref(), Some("ReactPristine"));
        assert_eq!(data.continuous_weapon_rubble.as_deref(), Some("ContRubble"));

        parse_reaction_weapon_pristine(&mut ini, &mut data, &["None"]).expect("none");
        assert!(data.reaction_weapon_pristine.is_none());
    }

    #[test]
    fn parse_damage_types_preserves_existing_empty_start_and_unknown_skip() {
        let mut data = FireWeaponWhenDamagedBehaviorModuleData::default();
        let mut ini = INI::new();

        parse_damage_types(&mut ini, &mut data, &["FLAME,UNKNOWN", "+SMALL_ARMS"])
            .expect("damage types");
        assert!(data.damage_types.contains_damage_type(DamageType::Flame));
        assert!(data.damage_types.contains_damage_type(DamageType::SmallArms));
        assert!(!data.damage_types.contains_damage_type(DamageType::Explosion));

        parse_damage_types(&mut ini, &mut data, &["ALL", "-FLAME"]).expect("remove");
        assert!(!data.damage_types.contains_damage_type(DamageType::Flame));
        assert!(data.damage_types.contains_damage_type(DamageType::Explosion));
    }
}
