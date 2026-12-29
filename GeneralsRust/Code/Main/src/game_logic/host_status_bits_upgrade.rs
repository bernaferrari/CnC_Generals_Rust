//! Host StatusBitsUpgrade.
//!
//! C++: `StatusBitsUpgrade::upgradeImplementation` →
//! `Object::setStatus(m_statusToSet)` + `Object::clearStatus(m_statusToClear)`.
//!
//! Bit names follow `ObjectStatusMaskType::s_bitNameList`
//! ([host_enum_table_residual::OBJECT_STATUS_BIT_NAME_LIST]).
//!
//! Residual peels:
//! - `Upgrade_GLABoobyTrap` → set `BOOBY_TRAPPED` on tagged structures
//! - `Upgrade_AmericaRangerFlashBangGrenade` residual path may clear `NO_ATTACK`
//!   when a unit gains attack ability via upgrade modules (synthetic host peel)
//! - Generic apply API for future INI-driven module data

use crate::game_logic::host_enum_table_residual::{
    OBJECT_STATUS_BIT_NAME_LIST, object_status_bit_name_index,
};
use crate::game_logic::host_types::host_contains_ascii_ci;
use serde::{Deserialize, Serialize};

/// One StatusBitsUpgrade module residual peel.
#[derive(Debug, Clone, Copy)]
pub struct StatusBitsUpgradePeel {
    pub triggered_by: &'static str,
    /// Optional template name substring filter (None = any).
    pub template_contains: Option<&'static str>,
    pub status_to_set: &'static [&'static str],
    pub status_to_clear: &'static [&'static str],
}

/// Retail / host residual peels.
pub const STATUS_BITS_UPGRADE_PEELS: &[StatusBitsUpgradePeel] = &[
    StatusBitsUpgradePeel {
        triggered_by: "Upgrade_GLABoobyTrap",
        template_contains: None,
        status_to_set: &["BOOBY_TRAPPED"],
        status_to_clear: &[],
    },
    StatusBitsUpgradePeel {
        triggered_by: "Upgrade_GLADemoTrap",
        template_contains: Some("Demo"),
        status_to_set: &["IS_CARBOMB"],
        status_to_clear: &[],
    },
    // Garrison / base-defense: unlock CAN_ATTACK status bit.
    StatusBitsUpgradePeel {
        triggered_by: "Upgrade_AmericaRangerFlashBangGrenade",
        template_contains: Some("Ranger"),
        status_to_set: &["CAN_ATTACK"],
        status_to_clear: &["NO_ATTACK"],
    },
];

/// Bit mask (bit N = OBJECT_STATUS_BIT_NAME_LIST[N]).
pub type ObjectStatusBits = u64;

// The host mask includes NONE at index zero. The INI list parser below skips it.
pub(crate) fn named_status_mask(name: &str) -> ObjectStatusBits {
    object_status_bit_name_index(name).map_or(0, |index| 1u64 << index)
}

pub fn object_status_mask_from_names(names: &[impl AsRef<str>]) -> ObjectStatusBits {
    names
        .iter()
        .fold(0, |mask, name| mask | named_status_mask(name.as_ref()))
}

pub fn status_bits_has(bits: ObjectStatusBits, name: &str) -> bool {
    bits & named_status_mask(name) != 0
}

/// Apply set/clear masks in authored order, with clear winning ties.
pub fn apply_status_bits_upgrade<S: AsRef<str>>(
    bits: ObjectStatusBits,
    set_names: &[S],
    clear_names: &[S],
) -> ObjectStatusBits {
    (bits | object_status_mask_from_names(set_names)) & !object_status_mask_from_names(clear_names)
}

/// Parse an ObjectStatusMaskType INI token list (`StatusToSet` / `StatusToClear`).
///
/// C++ `ObjectStatusMaskType::parseFromINI`: whitespace-separated bit names,
/// optional `+` prefix. Unknown names are dropped.
pub fn parse_status_mask_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = 1u64; // NONE
    for token in text.split(|c: char| c.is_whitespace() || c == ',') {
        let Some(index) = object_status_bit_name_index(token.trim_start_matches('+')) else {
            continue;
        };
        let bit = 1u64 << index;
        if seen & bit == 0 {
            seen |= bit;
            out.push(OBJECT_STATUS_BIT_NAME_LIST[index].to_owned());
        }
    }
    out
}

/// `TriggeredBy` lists the upgrades that must be complete (token match).
pub fn triggered_by_lists_upgrade(triggered_by: &str, upgrade_name: &str) -> bool {
    use crate::game_logic::host_upgrades::normalize_upgrade_identity;
    let want = normalize_upgrade_identity(upgrade_name);
    if want.is_empty() {
        return false;
    }
    triggered_by
        .split_whitespace()
        .any(|token| normalize_upgrade_identity(token) == want)
}

/// StatusBitsUpgrade modules authored on `template_name` that fire for `upgrade`.
///
/// Reads live Object INI `Behavior = StatusBitsUpgrade` `StatusToSet` /
/// `StatusToClear`. Empty when the asset catalog is not loaded.
pub fn status_bits_ini_modules_for_template(
    template_name: &str,
    upgrade_name: &str,
) -> Vec<(Vec<String>, Vec<String>)> {
    let Some(am) = crate::assets::get_asset_manager() else {
        return Vec::new();
    };
    let Ok(mgr) = am.lock() else {
        return Vec::new();
    };
    let Some(def) = mgr
        .get_object_definition(template_name)
        .or_else(|| mgr.resolve_object_definition(template_name, None))
    else {
        return Vec::new();
    };
    status_bits_modules_from_definition(&def, upgrade_name)
}

#[cfg(test)]
pub(crate) fn collect_status_bits_for_object(
    upgrade_name: &str,
    object: &crate::game_logic::Object,
) -> Vec<(Vec<String>, Vec<String>)> {
    if let Some(definition) = &object.thing().template.modules.receiving_object_definition {
        return status_bits_modules_from_definition(definition, upgrade_name);
    }
    collect_status_bits_for_upgrade(upgrade_name, &object.identity.template_name)
}

fn status_bits_modules_from_definition(
    def: &crate::assets::ini_parser::ObjectDefinition,
    upgrade_name: &str,
) -> Vec<(Vec<String>, Vec<String>)> {
    def.behavior_modules
        .iter()
        .filter(|module| module.class_name.eq_ignore_ascii_case("StatusBitsUpgrade"))
        .filter_map(|module| {
            let triggered = module.attribute("TriggeredBy")?;
            if !triggered_by_lists_upgrade(triggered, upgrade_name) {
                return None;
            }
            Some((
                parse_status_mask_tokens(module.attribute("StatusToSet").unwrap_or("")),
                parse_status_mask_tokens(module.attribute("StatusToClear").unwrap_or("")),
            ))
        })
        .filter(|(set, clear)| !set.is_empty() || !clear.is_empty())
        .collect()
}

/// INI modules when present, otherwise the residual name peels.
pub fn collect_status_bits_for_upgrade(
    upgrade_name: &str,
    template_name: &str,
) -> Vec<(Vec<String>, Vec<String>)> {
    let ini = status_bits_ini_modules_for_template(template_name, upgrade_name);
    if !ini.is_empty() {
        return ini;
    }
    peels_for_upgrade(upgrade_name)
        .filter(|peel| peel_applies_to_template(peel, template_name))
        .map(|peel| {
            (
                peel.status_to_set
                    .iter()
                    .copied()
                    .map(str::to_owned)
                    .collect(),
                peel.status_to_clear
                    .iter()
                    .copied()
                    .map(str::to_owned)
                    .collect(),
            )
        })
        .collect()
}

/// Retain the legacy bidirectional substring match, including the empty name.
fn peels_for_upgrade(
    upgrade_name: &str,
) -> impl Iterator<Item = &'static StatusBitsUpgradePeel> + '_ {
    STATUS_BITS_UPGRADE_PEELS.iter().filter(move |peel| {
        upgrade_name.is_empty()
            || host_contains_ascii_ci(upgrade_name, peel.triggered_by)
            || host_contains_ascii_ci(peel.triggered_by, upgrade_name)
    })
}

pub fn peel_applies_to_template(peel: &StatusBitsUpgradePeel, template_name: &str) -> bool {
    peel.template_contains
        .is_none_or(|sub| sub.is_empty() || host_contains_ascii_ci(template_name, sub))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostStatusBitsUpgradeRegistry {
    pub applies: u32,
    pub bits_set: u32,
    pub bits_cleared: u32,
    pub objects_touched: u32,
}

impl HostStatusBitsUpgradeRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_apply(&mut self, set_count: u32, clear_count: u32) {
        self.applies = self.applies.saturating_add(1);
        self.objects_touched = self.objects_touched.saturating_add(1);
        self.bits_set = self.bits_set.saturating_add(set_count);
        self.bits_cleared = self.bits_cleared.saturating_add(clear_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_mask_ops() {
        let mut bits = 0u64;
        bits = apply_status_bits_upgrade(bits, &["NO_ATTACK"], &[]);
        assert!(status_bits_has(bits, "NO_ATTACK"));
        bits = apply_status_bits_upgrade(bits, &["CAN_ATTACK"], &["NO_ATTACK"]);
        assert!(status_bits_has(bits, "CAN_ATTACK"));
        assert!(!status_bits_has(bits, "NO_ATTACK"));
    }

    #[test]
    fn booby_trap_peel() {
        let mut peels = peels_for_upgrade("Upgrade_GLABoobyTrap");
        let peel = peels.next().unwrap();
        assert!(peels.next().is_none());
        let m = apply_status_bits_upgrade(0, peel.status_to_set, peel.status_to_clear);
        assert!(status_bits_has(m, "BOOBY_TRAPPED"));
    }

    #[test]
    fn template_filter_demo_trap() {
        let peel = peels_for_upgrade("Upgrade_GLADemoTrap").next().unwrap();
        assert!(peel_applies_to_template(peel, "GLADemoTrap"));
        assert!(!peel_applies_to_template(peel, "AmericaTankCrusader"));
    }

    #[test]
    fn parses_ini_status_to_set_and_clear() {
        // C++ StatusBitsUpgrade.cpp:58-59 ObjectStatusMaskType::parseFromINI
        assert!(triggered_by_lists_upgrade(
            " Upgrade_GLABoobyTrap ",
            "Upgrade_GLABoobyTrap"
        ));
        let set =
            parse_status_mask_tokens("BOOBY_TRAPPED CAN_STEALTH, +booby_trapped NONE UNKNOWN");
        let clear = parse_status_mask_tokens("+NO_ATTACK");
        assert_eq!(set, ["BOOBY_TRAPPED", "CAN_STEALTH"]);
        assert_eq!(clear, ["NO_ATTACK"]);
        let bits = apply_status_bits_upgrade(named_status_mask("NO_ATTACK"), &set, &clear);
        assert!(status_bits_has(bits, "BOOBY_TRAPPED"));
        assert!(status_bits_has(bits, "CAN_STEALTH"));
        assert!(!status_bits_has(bits, "NO_ATTACK"));
    }

    #[test]
    fn non_peel_upgrade_honors_parsed_status_lists() {
        // upgrades outside the 3 hardcoded peels must still apply
        // authored StatusToSet/StatusToClear.
        assert!(
            peels_for_upgrade("Upgrade_DemoSuicideCarbomb")
                .next()
                .is_none()
        );
        let set = parse_status_mask_tokens("IS_CARBOMB");
        let bits = apply_status_bits_upgrade(0, &set, &[]);
        assert!(status_bits_has(bits, "IS_CARBOMB"));
    }
}
