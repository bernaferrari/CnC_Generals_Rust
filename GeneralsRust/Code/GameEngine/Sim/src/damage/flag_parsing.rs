//! Original INI.cpp:1780–1812: begin with all bits, then ALL/NONE/+name/-name.
use super::{DamageType, DamageTypeFlags};
use game_engine::common::ini::INIError;
use std::str::FromStr;

pub fn parse_damage_type_flags_tokens(tokens: &[&str]) -> Result<DamageTypeFlags, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let mut flags = DamageTypeFlags::all_flags();
    for token in tokens {
        for entry in token.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if entry.eq_ignore_ascii_case("ALL") {
                flags = DamageTypeFlags::all_flags();
                continue;
            }
            if entry.eq_ignore_ascii_case("NONE") {
                flags = DamageTypeFlags::empty();
                continue;
            }
            let (remove, name) = if let Some(name) = entry.strip_prefix('-') {
                (true, name)
            } else if let Some(name) = entry.strip_prefix('+') {
                (false, name)
            } else {
                return Err(INIError::InvalidData);
            };
            let damage = DamageType::from_str(name).map_err(|_| INIError::InvalidData)?;
            flags.set(
                DamageTypeFlags::from_bits_truncate(1 << damage as u64),
                !remove,
            );
        }
    }
    Ok(flags)
}

/// Empty-start damage-type mask parser for modules that begin with
/// `DamageTypeFlags::empty()`, accept bare names alongside `+/-`, and ignore
/// unknown damage-type names. When `reject_empty_after_split` is true, inputs
/// with no non-empty comma-delimited entries return `INIError::InvalidData`.
pub fn parse_damage_type_flags_empty_start(
    tokens: &[&str],
    reject_empty_after_split: bool,
) -> Result<DamageTypeFlags, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut flags = DamageTypeFlags::empty();
    let mut saw_entry = false;
    for token in tokens {
        for entry in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            saw_entry = true;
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
                flags.set(
                    DamageTypeFlags::from_bits_truncate(1 << damage_type as u64),
                    !remove,
                );
            }
        }
    }

    if reject_empty_after_split && !saw_entry {
        return Err(INIError::InvalidData);
    }

    Ok(flags)
}

/// INI.cpp:1817 begins with all flags and applies each authored operation in order.
pub fn parse_death_type_flags_tokens(tokens: &[&str]) -> Result<u32, INIError> {
    parse_die_flags(tokens, |name| {
        super::DEATH_TYPE_NAMES
            .iter()
            .position(|entry| entry.eq_ignore_ascii_case(name))
            .map(|ordinal| {
                super::set_death_type_flag(0, super::DeathType::from_u32(ordinal as u32))
            })
    })
}

/// INI.cpp:1727 uses one bit per veterancy ordinal.
pub fn parse_veterancy_level_flags_tokens(tokens: &[&str]) -> Result<u32, INIError> {
    parse_die_flags(tokens, |name| {
        ["REGULAR", "VETERAN", "ELITE", "HEROIC"]
            .iter()
            .position(|entry| entry.eq_ignore_ascii_case(name))
            .map(|ordinal| 1u32 << ordinal)
    })
}

/// ObjectStatusMaskType::parseFromINI uses the shared object status grammar.
pub fn parse_die_status_bits(tokens: &[&str]) -> Result<u64, INIError> {
    generals_game_domain::object_status::parse_object_status_bits(tokens.iter().copied())
        .map_err(|_| INIError::InvalidData)
}

fn parse_die_flags(
    tokens: &[&str],
    bit_for_name: impl Fn(&str) -> Option<u32>,
) -> Result<u32, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let mut flags = u32::MAX;
    for entry in tokens
        .iter()
        .flat_map(|token| token.split(','))
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        if entry.eq_ignore_ascii_case("ALL") {
            flags = u32::MAX;
        } else if entry.eq_ignore_ascii_case("NONE") {
            flags = 0;
        } else if let Some(name) = entry.strip_prefix('+') {
            flags |= bit_for_name(name.trim()).ok_or(INIError::InvalidData)?;
        } else if let Some(name) = entry.strip_prefix('-') {
            flags &= !bit_for_name(name.trim()).ok_or(INIError::InvalidData)?;
        } else {
            return Err(INIError::InvalidData);
        }
    }
    Ok(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn die_masks_keep_cpp_bit_order_and_high_status_flags() {
        let flags = parse_death_type_flags_tokens(&["NONE,+NORMAL", "+extra_8,-NORMAL"]).unwrap();
        assert!(!super::super::get_death_type_flag(
            flags,
            super::super::DeathType::Normal
        ));
        assert!(super::super::get_death_type_flag(
            flags,
            super::super::DeathType::Extra8
        ));
        assert_eq!(
            parse_veterancy_level_flags_tokens(&["ALL", "-HEROIC"]).unwrap(),
            u32::MAX ^ 8
        );
        assert_eq!(parse_die_status_bits(&["DEPLOYED"]).unwrap(), 1u64 << 44);
    }

    #[test]
    fn damage_flags_start_from_all_and_apply_operations_in_cpp_order() {
        let flags = parse_damage_type_flags_tokens(&["-FLAME"]).unwrap();
        assert!(!flags.contains_damage_type(DamageType::Flame));
        assert!(flags.contains_damage_type(DamageType::Explosion));
        let flags =
            parse_damage_type_flags_tokens(&["NONE", "+FLAME", "-FLAME", "+SMALL_ARMS"]).unwrap();
        assert_eq!(flags, DamageTypeFlags::SMALL_ARMS);
        assert_eq!(
            parse_damage_type_flags_tokens(&["NONE", "ALL"]).unwrap(),
            DamageTypeFlags::all_flags()
        );
    }

    #[test]
    fn original_damage_flags_reject_missing_bare_and_unknown_tokens() {
        for tokens in [
            &[][..],
            &["FLAME"][..],
            &["+UNKNOWN"][..],
            &["ALL", "-"][..],
        ] {
            assert!(parse_damage_type_flags_tokens(tokens).is_err());
        }
    }
}
