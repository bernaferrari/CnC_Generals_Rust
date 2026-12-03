//! Object shroud state and object-status token and modifier decoding.

use serde::{Deserialize, Serialize};

/// The six C++ `ObjectShroudStatus` values in GameCommon.h.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[repr(u8)]
pub enum ObjectShroudStatus {
    /// Query the current partition state.
    #[default]
    Invalid = 0,
    Clear = 1,
    PartialClear = 2,
    Fogged = 3,
    Shrouded = 4,
    /// Recompute while retaining the saved previous state.
    InvalidButPreviousValid = 5,
}

impl ObjectShroudStatus {
    pub const COUNT: usize = 6;
}

pub fn object_status_bit_by_name(name: &str) -> Option<u64> {
    let index = object_status_bit_name_index(name)?;
    (index != 0).then_some(1 << index)
}

/// Parse a sequence of status-bit tokens into a mask.
///
/// Mirrors the legacy BitFlags::parse semantics:
/// - `NONE` clears the mask and cannot be combined with other tokens.
/// - `+FLAG` and `-FLAG` incrementally set or clear bits; these cannot be
///   mixed with bare flag names.
/// - Bare flag names replace the mask (first token clears, subsequent add).
pub fn parse_object_status_bits<'a, I>(tokens: I) -> Result<u64, String>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut mask = 0;
    let mut found_normal = false;
    let mut found_add_or_sub = false;

    for raw in tokens {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }

        if token.eq_ignore_ascii_case("NONE") {
            if found_normal || found_add_or_sub {
                return Err("cannot mix NONE with other object status tokens".to_string());
            }
            mask = 0;
            return Ok(mask);
        }

        let (op, name) = match token.chars().next() {
            Some('+') | Some('-') => (token.chars().next(), &token[1..]),
            _ => (None, token),
        };

        // BitFlagsIO checks the listing mode before scanning the name,
        // including unknown/empty names in a conflicting mode.
        match op {
            Some('+') if found_normal => {
                return Err(
                    "cannot mix additive object status tokens with direct listings".to_string(),
                );
            }
            Some('-') if found_normal => {
                return Err(
                    "cannot mix subtractive object status tokens with direct listings".to_string(),
                );
            }
            None if found_add_or_sub => {
                return Err(
                    "cannot mix direct object status listings with +/- modifiers".to_string(),
                );
            }
            _ => {}
        }

        if name.is_empty() {
            return Err(format!("invalid object status token '{token}'"));
        }

        let flag = object_status_bit_by_name(name)
            .ok_or_else(|| format!("unknown object status '{name}'"))?;

        match op {
            Some('+') => {
                mask |= flag;
                found_add_or_sub = true;
            }
            Some('-') => {
                mask &= !flag;
                found_add_or_sub = true;
            }
            None => {
                if !found_normal {
                    mask = 0;
                }
                mask |= flag;
                found_normal = true;
            }
            Some(other) => {
                return Err(format!(
                    "unsupported object status modifier '{}{}'",
                    other, name
                ));
            }
        }
    }

    Ok(mask)
}

/// C++ ObjectStatusMaskType::s_bitNameList, in bit order.
pub const OBJECT_STATUS_BIT_NAME_LIST: &[&str] = &[
    "NONE",
    "DESTROYED",
    "CAN_ATTACK",
    "UNDER_CONSTRUCTION",
    "UNSELECTABLE",
    "NO_COLLISIONS",
    "NO_ATTACK",
    "AIRBORNE_TARGET",
    "PARACHUTING",
    "REPULSOR",
    "HIJACKED",
    "AFLAME",
    "BURNED",
    "WET",
    "IS_FIRING_WEAPON",
    "IS_BRAKING",
    "STEALTHED",
    "DETECTED",
    "CAN_STEALTH",
    "SOLD",
    "UNDERGOING_REPAIR",
    "RECONSTRUCTING",
    "MASKED",
    "IS_ATTACKING",
    "USING_ABILITY",
    "IS_AIMING_WEAPON",
    "NO_ATTACK_FROM_AI",
    "IGNORING_STEALTH",
    "IS_CARBOMB",
    "DECK_HEIGHT_OFFSET",
    "STATUS_RIDER1",
    "STATUS_RIDER2",
    "STATUS_RIDER3",
    "STATUS_RIDER4",
    "STATUS_RIDER5",
    "STATUS_RIDER6",
    "STATUS_RIDER7",
    "STATUS_RIDER8",
    "FAERIE_FIRE",
    "KILLING_SELF",
    "REASSIGN_PARKING",
    "BOOBY_TRAPPED",
    "IMMOBILE",
    "DISGUISED",
    "DEPLOYED",
];

/// A token must match its first ASCII letter and length before its full name
/// can match. Each bit in the index denotes the original status ordinal.
const STATUS_NAMES_BY_INITIAL: [u64; 26] = {
    let mut masks = [0; 26];
    let mut i = 0;
    while i < OBJECT_STATUS_BIT_NAME_LIST.len() {
        let initial = (OBJECT_STATUS_BIT_NAME_LIST[i].as_bytes()[0] - b'A') as usize;
        masks[initial] |= 1 << i;
        i += 1;
    }
    masks
};
const STATUS_NAMES_BY_LENGTH: [u64; 32] = {
    let mut masks = [0; 32];
    let mut i = 0;
    while i < OBJECT_STATUS_BIT_NAME_LIST.len() {
        masks[OBJECT_STATUS_BIT_NAME_LIST[i].len()] |= 1 << i;
        i += 1;
    }
    masks
};

/// Find a C++ name ordinal, including the special bit-zero `NONE` name.
pub fn object_status_bit_name_index(name: &str) -> Option<usize> {
    let initial = name.as_bytes().first()?.to_ascii_uppercase().wrapping_sub(b'A');
    let mut candidates =
        STATUS_NAMES_BY_INITIAL.get(initial as usize)? & STATUS_NAMES_BY_LENGTH.get(name.len())?;
    while candidates != 0 {
        let index = candidates.trailing_zeros() as usize;
        if OBJECT_STATUS_BIT_NAME_LIST[index].eq_ignore_ascii_case(name) {
            return Some(index);
        }
        candidates &= candidates - 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_name_index_preserves_ordinals_and_none_policy() {
        for (index, name) in OBJECT_STATUS_BIT_NAME_LIST.iter().enumerate() {
            assert_eq!(object_status_bit_name_index(name), Some(index));
            assert_eq!(object_status_bit_name_index(&name.to_ascii_lowercase()), Some(index));
            assert_eq!(object_status_bit_by_name(name), (index != 0).then_some(1 << index));
        }
        for miss in ["", "STATuS_RIDER0", "DEPLOYE!", "StealthEd ", "é", "ＷＥＴ"] {
            assert_eq!(object_status_bit_name_index(miss), None);
        }
    }
}
