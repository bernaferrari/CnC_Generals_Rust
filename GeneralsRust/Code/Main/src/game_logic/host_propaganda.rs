//! Host China Propaganda / Speaker Tower residual (heal + weapon buff).
//!
//! Residual slice (playability):
//! - ChinaSpeakerTower / *PropagandaTower / Emperor tanks:
//!   C++ `PropagandaTowerBehavior` radius pulse residual —
//!   heals damaged **allied non-structure SCORE** units in radius over time and
//!   applies ENTHUSIASTIC (base) / SUBLIMINAL (upgrade) weapon-bonus flags
//!   only when `hasAnyDamageWeapon`.
//! - Listening Outpost is **not** a propaganda source (no PropagandaTowerBehavior).
//! - Retail ChinaSpeakerTower INI ModuleTag_06 residual:
//!   Radius=150, DelayBetweenUpdates=2000ms, HealPercentEachSecond=2%,
//!   UpgradedHealPercentEachSecond=4%, UpgradeRequired=Upgrade_ChinaSubliminalMessaging.
//!
//! Wave 52 residual pack:
//! - Radius / DelayBetweenUpdates frames / HealPercent residual honesty
//! - ENTHUSIASTIC / SUBLIMINAL WeaponBonusCondition discriminants + ROF 125%
//! - Sole-benefactor residual map (first-tower-wins per pulse; multi-tower reject)
//! - UpgradeRequired = Upgrade_ChinaSubliminalMessaging residual
//!
//! C++ gates now on the live host pulse:
//! - OBJECT_STATUS_SOLD → removeAllInfluence
//! - Scan delay 2000ms for enter/leave membership (`m_lastScanFrame`)
//! - Double-contain strips influence; single-contained vehicle sources suppress scan/FX but keep existing influence
//! - PartitionFilterRelationship ALLOW_ALLIES
//! - SCORE kinds + hasAnyDamageWeapon for weapon bonus
//! - Stealthed PulseFX suppress for non-local owners
//!
//! Fail-closed honesty:
//! - Not full C++ multi-tower ObjectTracker influence matrix beyond residual map
//! - Not full player vs object UpgradeType switch matrix beyond residual tag
//! - Not network propaganda replication (network deferred)

use super::ObjectId;
use std::collections::HashMap;

/// Logic frames per second residual (C++ LOGICFRAMES_PER_SECOND).
pub const PROPAGANDA_LOGIC_FPS: f32 = 30.0;

/// Retail speaker-tower scan radius residual (ChinaSpeakerTower Radius = 150).
pub const HOST_PROPAGANDA_TOWER_RADIUS: f32 = 150.0;

/// Retail DelayBetweenUpdates residual (msec).
pub const HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_MS: u32 = 2000;
/// DelayBetweenUpdates 2000ms → 60 frames @ 30 FPS (parseDurationUnsignedInt ceil).
pub const HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES: u32 = 60;

/// Retail base heal percent of max health per second (HealPercentEachSecond = 2%).
pub const HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC: f32 = 0.02;

/// Retail upgraded heal percent of max health per second (4%).
pub const HOST_PROPAGANDA_UPGRADED_HEAL_PERCENT_PER_SEC: f32 = 0.04;

/// Player upgrade residual that enables SUBLIMINAL + upgraded heal rate.
pub const UPGRADE_CHINA_SUBLIMINAL_MESSAGING: &str = "Upgrade_ChinaSubliminalMessaging";

/// Retail PulseFX residual names (ChinaSpeakerTower ModuleTag_06).
pub const PROPAGANDA_PULSE_FX: &str = "FX_PropagandaTowerPropagandaPulse";
pub const PROPAGANDA_UPGRADED_PULSE_FX: &str = "FX_PropagandaTowerSubliminalPulse";

/// Retail GameData.ini WeaponBonus ENTHUSIASTIC RATE_OF_FIRE residual (125%).
pub const ENTHUSIASTIC_RATE_OF_FIRE_MULT: f32 = 1.25;
/// Retail GameData.ini WeaponBonus SUBLIMINAL RATE_OF_FIRE residual (125%).
pub const SUBLIMINAL_RATE_OF_FIRE_MULT: f32 = 1.25;

/// C++ `WeaponBonusConditionType` residual discriminants (ALLOW_DEMORALIZE off).
/// WEAPONBONUSCONDITION_ENTHUSIASTIC = 8, WEAPONBONUSCONDITION_SUBLIMINAL = 15.
pub const WEAPON_BONUS_ENTHUSIASTIC: u8 = 8;
pub const WEAPON_BONUS_SUBLIMINAL: u8 = 15;

/// Retail condition residual names.
pub const ENTHUSIASTIC_CONDITION_NAME: &str = "ENTHUSIASTIC";
pub const SUBLIMINAL_CONDITION_NAME: &str = "SUBLIMINAL";

/// Exact per-module data for one authored `PropagandaTowerBehavior`.
///
/// C++ `PropagandaTowerBehaviorModuleData` defaults (ctor lines 57-69) are
/// deliberately tiny/inert; retail objects override them in INI. The host
/// residual constants above remain only as the legacy fallback for fixture
/// templates that do not carry a receiving Object definition.
#[derive(Debug, Clone, PartialEq)]
pub struct PropagandaTowerRules {
    pub radius: f32,
    pub scan_delay_frames: u32,
    pub heal_percent_per_second: f32,
    pub upgraded_heal_percent_per_second: f32,
    pub upgrade_required: String,
    pub pulse_fx: String,
    pub upgraded_pulse_fx: String,
    pub affects_self: bool,
}

impl PropagandaTowerRules {
    /// C++ constructor defaults, not retail speaker-tower values.
    pub fn cpp_defaults() -> Self {
        Self {
            radius: 1.0,
            scan_delay_frames: 100,
            heal_percent_per_second: 0.01,
            upgraded_heal_percent_per_second: 0.02,
            upgrade_required: String::new(),
            pulse_fx: String::new(),
            upgraded_pulse_fx: String::new(),
            affects_self: false,
        }
    }

    /// Legacy fixture fallback for the retail speaker tower.
    pub fn speaker_residual() -> Self {
        Self {
            radius: HOST_PROPAGANDA_TOWER_RADIUS,
            scan_delay_frames: HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
            heal_percent_per_second: HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC,
            upgraded_heal_percent_per_second: HOST_PROPAGANDA_UPGRADED_HEAL_PERCENT_PER_SEC,
            upgrade_required: UPGRADE_CHINA_SUBLIMINAL_MESSAGING.to_string(),
            pulse_fx: PROPAGANDA_PULSE_FX.to_string(),
            upgraded_pulse_fx: PROPAGANDA_UPGRADED_PULSE_FX.to_string(),
            affects_self: false,
        }
    }

    /// Legacy fixture fallback for portable/innate Overlord-style towers.
    pub fn overlord_residual() -> Self {
        let mut rules = Self::speaker_residual();
        rules.heal_percent_per_second = 0.01;
        rules.upgraded_heal_percent_per_second = 0.02;
        rules
    }

    /// Parse the authored module fields in C++ `buildFieldParse` order and
    /// keep constructor defaults for absent fields.
    pub fn from_module(module: &crate::assets::BehaviorModuleDefinition) -> Self {
        use game_engine::common::ini::INI;
        let mut rules = Self::cpp_defaults();
        if let Some(value) = module.attribute("Radius") {
            if let Ok(parsed) = INI::parse_real(value.trim()) {
                rules.radius = parsed;
            }
        }
        if let Some(value) = module.attribute("DelayBetweenUpdates") {
            if let Ok(parsed) = INI::parse_duration_unsigned_int(value.trim()) {
                rules.scan_delay_frames = parsed;
            }
        }
        if let Some(value) = module.attribute("HealPercentEachSecond") {
            if let Ok(parsed) = INI::parse_percent_to_real(value.trim()) {
                rules.heal_percent_per_second = parsed;
            }
        }
        if let Some(value) = module.attribute("UpgradedHealPercentEachSecond") {
            if let Ok(parsed) = INI::parse_percent_to_real(value.trim()) {
                rules.upgraded_heal_percent_per_second = parsed;
            }
        }
        if let Some(value) = module.attribute("UpgradeRequired") {
            rules.upgrade_required = value.trim().to_string();
        }
        if let Some(value) = module.attribute("PulseFX") {
            rules.pulse_fx = value.trim().to_string();
        }
        if let Some(value) = module.attribute("UpgradedPulseFX") {
            rules.upgraded_pulse_fx = value.trim().to_string();
        }
        if let Some(value) = module.attribute("AffectsSelf") {
            if let Ok(parsed) = INI::parse_bool(value.trim()) {
                rules.affects_self = parsed;
            }
        }
        rules
    }

    /// Retail name residual used only when no receiving Object definition is
    /// available (older fixture/programmatic templates).
    pub fn fixture_residual(template_name: &str, overlord_style: bool) -> Self {
        let _ = template_name;
        if overlord_style {
            Self::overlord_residual()
        } else {
            Self::speaker_residual()
        }
    }
}

/// Convert msec residual → logic frames @ 30 FPS (C++ parseDurationUnsignedInt ceil).
pub fn propaganda_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * (PROPAGANDA_LOGIC_FPS / 1000.0)).ceil() as u32
}

/// Whether template is a residual propaganda / speaker tower source.
///
/// Fail-closed: name-based residual (not full INI PropagandaTowerBehavior module matrix).
/// Excludes PropagandaCenter (research building) and Listening Outpost
/// (`ChinaVehicleListeningOutpost` has no PropagandaTowerBehavior).
pub fn is_propaganda_tower(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.contains("propagandacenter") || n.contains("listeningoutpost") {
        return false;
    }
    n.contains("speakertower")
        || n.contains("propagandatower")
        || n.contains("tankemperor")
        || n.ends_with("emperor")
}

/// Portable Overlord/Helix propaganda payload (C++ KINDOF_PORTABLE_STRUCTURE).
pub fn is_portable_propaganda_structure(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    n.contains("propagandatower")
}

/// C++ `update` double-contain check (`PropagandaTowerBehavior.cpp:190-198`).
/// This is the only containment state that calls removeAllInfluence.
pub fn propaganda_double_contained(contained: bool, container_is_contained: bool) -> bool {
    contained && container_is_contained
}

/// C++ `doScan` Emperor-in-container early return
/// (`PropagandaTowerBehavior.cpp:413-437`). The scan and pulse FX stop, but
/// unlike double-contain this path does not remove existing influence.
pub fn propaganda_scan_suppressed_in_container(
    contained: bool,
    is_vehicle: bool,
    is_portable_structure: bool,
) -> bool {
    contained && is_vehicle && !is_portable_structure
}

/// Whether residual target can receive propaganda heal/buff.
///
/// C++ filters: ALLOW_ALLIES, alive, same map status, not STRUCTURE,
/// optional AffectsSelf=false. SCORE / hasAnyDamageWeapon are applied later.
pub fn is_legal_propaganda_target(
    is_structure: bool,
    is_alive: bool,
    is_ally: bool,
    is_self: bool,
) -> bool {
    !is_structure && is_alive && is_ally && !is_self
}

/// C++ `update` effectLogic gate: SCORE | SCORE_CREATE | SCORE_DESTROY | MP_COUNT_FOR_VICTORY.
pub fn is_propaganda_score_kind(
    score: bool,
    score_create: bool,
    score_destroy: bool,
    mp_count_for_victory: bool,
) -> bool {
    score || score_create || score_destroy || mp_count_for_victory
}

/// C++ `effectLogic` weapon-bonus gate (`hasAnyDamageWeapon`).
/// Heal still applies to SCORE units without a damage weapon.
pub fn propaganda_applies_weapon_bonus(has_any_damage_weapon: bool) -> bool {
    has_any_damage_weapon
}

/// Host `hasAnyDamageWeapon` residual.
///
/// Kind-default `Weapon` on Dozer/Worker/Harvester is not a C++ damage weapon.
pub fn host_has_any_damage_weapon(
    has_bound_damage_weapon: bool,
    is_unarmed_worker_kind: bool,
    has_authored_weapon_name: bool,
) -> bool {
    if is_unarmed_worker_kind && !has_authored_weapon_name {
        return false;
    }
    has_bound_damage_weapon
}

/// C++ `doScan` PulseFX suppress (PropagandaTowerBehavior.cpp:411-448).
///
/// Non-local owner + stealthed (self or container) and not DETECTED → no FX.
pub fn should_play_propaganda_pulse_fx(
    is_local_owner: bool,
    self_stealthed: bool,
    self_detected: bool,
    contained: bool,
    container_stealthed: bool,
    container_detected: bool,
) -> bool {
    if contained && !is_local_owner && container_stealthed && !container_detected {
        return false;
    }
    if !is_local_owner && self_stealthed && !self_detected {
        return false;
    }
    true
}

/// 2D distance check residual (C++ FROM_CENTER_2D).
pub fn in_propaganda_radius_2d(tower_pos: (f32, f32), target_pos: (f32, f32), radius: f32) -> bool {
    let dx = tower_pos.0 - target_pos.0;
    let dy = tower_pos.1 - target_pos.1;
    dx * dx + dy * dy <= radius * radius
}

/// Continuous residual heal amount for one tick given max health and upgrade state.
pub fn propaganda_heal_amount(max_health: f32, upgraded: bool, dt: f32) -> f32 {
    if max_health <= 0.0 || dt <= 0.0 {
        return 0.0;
    }
    let percent = if upgraded {
        HOST_PROPAGANDA_UPGRADED_HEAL_PERCENT_PER_SEC
    } else {
        HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC
    };
    percent * max_health * dt
}

/// Heal amount residual for one DelayBetweenUpdates pulse (2s).
///
/// Host continuous path uses `propaganda_heal_amount`; this helper is the
/// retail pulse-window residual honesty (percent_per_sec * max * 2.0s).
pub fn propaganda_heal_amount_per_pulse(max_health: f32, upgraded: bool) -> f32 {
    propaganda_heal_amount(max_health, upgraded, 2.0)
}

/// C++ `PropagandaTowerBehavior::effectLogic:275`
/// `getControllingPlayer()->hasUpgradeComplete(m_upgradeRequired)`.
/// `UpgradeRequired` is `Upgrade_ChinaSubliminalMessaging` — not an
/// Overlord/Helix propaganda addon install tag.
pub fn is_subliminal_upgrade_active(player_has_subliminal: bool) -> bool {
    player_has_subliminal
}

/// Residual weapon-bonus flag pair from upgrade coverage.
///
/// Base cover → ENTHUSIASTIC; upgraded cover → ENTHUSIASTIC + SUBLIMINAL.
pub fn propaganda_weapon_bonus_flags(upgraded: bool) -> (bool, bool) {
    // (enthusiastic, subliminal)
    (true, upgraded)
}

/// Residual sole-benefactor exclusivity map (ObjectId → tower_id).
///
/// Host residual: first-tower-wins per pulse/frame — a target accepts heal only
/// from the first propaganda source that claims it. Clears each pulse for next cycle.
/// Mirrors ambulance `HostAmbulanceHealExclusivity` pattern (Wave 48).
#[derive(Debug, Clone, Default)]
pub struct HostPropagandaHealExclusivity {
    /// Target ObjectId → claiming tower ObjectId.
    beneficiaries: HashMap<ObjectId, ObjectId>,
    /// Claims that won (first tower for a target).
    pub claims_granted: u32,
    /// Later towers rejected because target already claimed (multi-tower reject).
    pub claims_rejected: u32,
}

impl HostPropagandaHealExclusivity {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.beneficiaries.clear();
        // Keep historical honesty counters (do not zero).
    }

    pub fn clear_pulse(&mut self) {
        self.beneficiaries.clear();
    }

    pub fn reset_honesty(&mut self) {
        *self = Self::default();
    }

    /// First-tower-wins claim. Returns true if `tower` may heal `target`.
    pub fn try_claim(&mut self, target: ObjectId, tower: ObjectId) -> bool {
        match self.beneficiaries.get(&target) {
            Some(existing) if *existing == tower => true,
            Some(_) => {
                self.claims_rejected = self.claims_rejected.saturating_add(1);
                false
            }
            None => {
                self.beneficiaries.insert(target, tower);
                self.claims_granted = self.claims_granted.saturating_add(1);
                true
            }
        }
    }

    pub fn claimed_tower(&self, target: ObjectId) -> Option<ObjectId> {
        self.beneficiaries.get(&target).copied()
    }
}

/// Per-tower `m_lastScanFrame` + `m_insideList` (C++ PropagandaTowerBehavior).
#[derive(Debug, Clone, Default)]
pub struct HostPropagandaScanState {
    last_scan_frame: HashMap<ObjectId, u32>,
    inside: HashMap<ObjectId, Vec<ObjectId>>,
}

impl HostPropagandaScanState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.last_scan_frame.clear();
        self.inside.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.last_scan_frame.is_empty() && self.inside.is_empty()
    }

    /// C++ constructor zeroes `m_lastScanFrame`; therefore a pre-existing
    /// module waits until frame `delay`, while a module first encountered
    /// after that time scans on its first update.
    pub fn should_scan(&self, tower: ObjectId, frame: u32, delay: u32) -> bool {
        match self.last_scan_frame.get(&tower) {
            None => frame >= delay,
            Some(last) => frame.saturating_sub(*last) >= delay,
        }
    }

    pub fn mark_scanned(&mut self, tower: ObjectId, frame: u32) {
        self.last_scan_frame.insert(tower, frame);
    }

    pub fn set_inside(&mut self, tower: ObjectId, ids: Vec<ObjectId>) {
        self.inside.insert(tower, ids);
    }

    pub fn inside(&self, tower: ObjectId) -> &[ObjectId] {
        self.inside.get(&tower).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn take_tower(&mut self, tower: ObjectId) -> Vec<ObjectId> {
        self.last_scan_frame.remove(&tower);
        self.inside.remove(&tower).unwrap_or_default()
    }

    pub fn covered_targets(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.inside.values().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_rules_parse_module_data_over_cpp_defaults() {
        let module = crate::assets::ini_parser::BehaviorModuleDefinition {
            class_name: "PropagandaTowerBehavior".into(),
            module_tag: Some("Tower".into()),
            attributes: [
                ("Radius".to_string(), "175.5".to_string()),
                ("DelayBetweenUpdates".to_string(), "900".to_string()),
                ("HealPercentEachSecond".to_string(), "3%".to_string()),
                (
                    "UpgradedHealPercentEachSecond".to_string(),
                    "6%".to_string(),
                ),
                ("UpgradeRequired".to_string(), "Upgrade_Test".to_string()),
                ("PulseFX".to_string(), "FX_Base".to_string()),
                ("UpgradedPulseFX".to_string(), "FX_Upgraded".to_string()),
                ("AffectsSelf".to_string(), "Yes".to_string()),
            ]
            .into_iter()
            .collect(),
        };
        let rules = PropagandaTowerRules::from_module(&module);
        assert!((rules.radius - 175.5).abs() < f32::EPSILON);
        assert_eq!(rules.scan_delay_frames, 27);
        assert!((rules.heal_percent_per_second - 0.03).abs() < f32::EPSILON);
        assert!((rules.upgraded_heal_percent_per_second - 0.06).abs() < f32::EPSILON);
        assert_eq!(rules.upgrade_required, "Upgrade_Test");
        assert_eq!(rules.pulse_fx, "FX_Base");
        assert_eq!(rules.upgraded_pulse_fx, "FX_Upgraded");
        assert!(rules.affects_self);

        let empty = crate::assets::ini_parser::BehaviorModuleDefinition {
            class_name: "PropagandaTowerBehavior".into(),
            module_tag: None,
            attributes: Default::default(),
        };
        let defaults = PropagandaTowerRules::from_module(&empty);
        assert!((defaults.radius - 1.0).abs() < f32::EPSILON);
        assert_eq!(defaults.scan_delay_frames, 100);
        assert!((defaults.heal_percent_per_second - 0.01).abs() < f32::EPSILON);
        assert!((defaults.upgraded_heal_percent_per_second - 0.02).abs() < f32::EPSILON);
        assert!(defaults.upgrade_required.is_empty());
        assert!(!defaults.affects_self);
    }

    #[test]
    fn propaganda_tower_name_matrix() {
        assert!(is_propaganda_tower("ChinaSpeakerTower"));
        assert!(is_propaganda_tower("Tank_ChinaSpeakerTower"));
        assert!(is_propaganda_tower("ChinaTankOverlordPropagandaTower"));
        assert!(is_propaganda_tower("ChinaHelixPropagandaTower"));
        assert!(!is_propaganda_tower("ChinaVehicleListeningOutpost"));
        assert!(!is_propaganda_tower("Tank_ChinaVehicleListeningOutpost"));
        assert!(is_portable_propaganda_structure(
            "ChinaTankOverlordPropagandaTower"
        ));
        assert!(!is_portable_propaganda_structure("Tank_ChinaTankEmperor"));
        assert!(!is_portable_propaganda_structure("ChinaSpeakerTower"));
        assert!(is_propaganda_tower("Tank_ChinaTankEmperor"));
        assert!(is_propaganda_tower("Boss_SpeakerTower"));
        assert!(!is_propaganda_tower("ChinaPropagandaCenter"));
        assert!(!is_propaganda_tower("Tank_ChinaPropagandaCenter"));
        assert!(!is_propaganda_tower("USA_Ranger"));
        assert!(!is_propaganda_tower("AmericaVehicleMedic"));
        assert!(!is_propaganda_tower("TestInfantry"));
    }

    #[test]
    fn legal_propaganda_target_matrix() {
        assert!(is_legal_propaganda_target(false, true, true, false));
        assert!(!is_legal_propaganda_target(true, true, true, false));
        assert!(!is_legal_propaganda_target(false, false, true, false));
        assert!(!is_legal_propaganda_target(false, true, false, false));
        assert!(!is_legal_propaganda_target(false, true, true, true));
    }

    #[test]
    fn propaganda_radius_heal_and_upgrade_math() {
        assert!(HOST_PROPAGANDA_TOWER_RADIUS > 0.0);
        assert!(HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC > 0.0);
        assert!(
            HOST_PROPAGANDA_UPGRADED_HEAL_PERCENT_PER_SEC > HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC
        );
        assert!(in_propaganda_radius_2d((0.0, 0.0), (50.0, 0.0), 150.0));
        assert!(!in_propaganda_radius_2d((0.0, 0.0), (200.0, 0.0), 150.0));

        let base = propaganda_heal_amount(100.0, false, 1.0);
        let up = propaganda_heal_amount(100.0, true, 1.0);
        assert!((base - 2.0).abs() < f32::EPSILON);
        assert!((up - 4.0).abs() < f32::EPSILON);
        assert_eq!(propaganda_heal_amount(100.0, false, 0.0), 0.0);
        assert!(is_subliminal_upgrade_active(true));
        assert!(!is_subliminal_upgrade_active(false));
    }

    #[test]
    fn propaganda_pulse_and_bonus_behavior() {
        // Radius=150, DelayBetweenUpdates=2000ms→60f, HealPercent 2%/4%.
        assert_eq!(HOST_PROPAGANDA_TOWER_RADIUS, 150.0);
        assert_eq!(HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_MS, 2000);
        assert_eq!(HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES, 60);
        assert_eq!(propaganda_ms_to_frames(2000), 60);
        assert!((HOST_PROPAGANDA_HEAL_PERCENT_PER_SEC - 0.02).abs() < 0.0001);
        assert!((HOST_PROPAGANDA_UPGRADED_HEAL_PERCENT_PER_SEC - 0.04).abs() < 0.0001);
        // Pulse-window residual: 2% * 100 * 2s = 4 HP base; 4% * 100 * 2s = 8 HP upgraded.
        assert!((propaganda_heal_amount_per_pulse(100.0, false) - 4.0).abs() < 0.001);
        assert!((propaganda_heal_amount_per_pulse(100.0, true) - 8.0).abs() < 0.001);
        // ENTHUSIASTIC / SUBLIMINAL residual flag discriminants.
        assert_eq!(WEAPON_BONUS_ENTHUSIASTIC, 8);
        assert_eq!(WEAPON_BONUS_SUBLIMINAL, 15);
        assert_eq!(ENTHUSIASTIC_CONDITION_NAME, "ENTHUSIASTIC");
        assert_eq!(SUBLIMINAL_CONDITION_NAME, "SUBLIMINAL");
        assert!((ENTHUSIASTIC_RATE_OF_FIRE_MULT - 1.25).abs() < 0.001);
        assert!((SUBLIMINAL_RATE_OF_FIRE_MULT - 1.25).abs() < 0.001);
        assert_eq!(propaganda_weapon_bonus_flags(false), (true, false));
        assert_eq!(propaganda_weapon_bonus_flags(true), (true, true));
        // UpgradeRequired residual.
        assert_eq!(
            UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
            "Upgrade_ChinaSubliminalMessaging"
        );
    }

    #[test]
    fn sole_benefactor_first_tower_wins() {
        let mut excl = HostPropagandaHealExclusivity::new();
        let target = ObjectId(10);
        let tower_a = ObjectId(1);
        let tower_b = ObjectId(2);
        assert!(excl.try_claim(target, tower_a));
        assert_eq!(excl.claimed_tower(target), Some(tower_a));
        // Second tower rejected for same target (multi-tower reject residual).
        assert!(!excl.try_claim(target, tower_b));
        // Same tower re-claims ok.
        assert!(excl.try_claim(target, tower_a));
        assert_eq!(excl.claims_granted, 1);
        assert_eq!(excl.claims_rejected, 1);
        excl.clear_pulse();
        assert!(excl.try_claim(target, tower_b));
        assert_eq!(excl.claimed_tower(target), Some(tower_b));
    }
    #[test]
    fn listening_outpost_is_not_a_propaganda_source() {
        assert!(!is_propaganda_tower("ChinaVehicleListeningOutpost"));
        assert!(!is_propaganda_tower("Nuke_ChinaVehicleListeningOutpost"));
        assert!(!is_propaganda_tower("Infa_ChinaVehicleListeningOutpost"));
    }

    #[test]
    fn score_kind_and_unarmed_weapon_bonus_gates() {
        assert!(is_propaganda_score_kind(true, false, false, false));
        assert!(is_propaganda_score_kind(false, true, false, false));
        assert!(is_propaganda_score_kind(false, false, true, false));
        assert!(is_propaganda_score_kind(false, false, false, true));
        assert!(!is_propaganda_score_kind(false, false, false, false));
        assert!(propaganda_applies_weapon_bonus(true));
        assert!(!propaganda_applies_weapon_bonus(false));
        assert!(!host_has_any_damage_weapon(true, true, false));
        assert!(host_has_any_damage_weapon(true, true, true));
        assert!(host_has_any_damage_weapon(true, false, false));
        assert!(!host_has_any_damage_weapon(false, false, false));
    }

    #[test]
    fn stealthed_pulse_fx_hidden_from_enemies() {
        assert!(should_play_propaganda_pulse_fx(
            true, true, false, false, false, false
        ));
        assert!(!should_play_propaganda_pulse_fx(
            false, true, false, false, false, false
        ));
        assert!(should_play_propaganda_pulse_fx(
            false, true, true, false, false, false
        ));
        assert!(!should_play_propaganda_pulse_fx(
            false, false, false, true, true, false
        ));
        assert!(should_play_propaganda_pulse_fx(
            false, false, false, true, true, true
        ));
        assert!(should_play_propaganda_pulse_fx(
            true, false, false, true, true, false
        ));
    }

    #[test]
    fn containment_suppression_matches_update_and_scan_paths() {
        assert!(!propaganda_double_contained(false, false));
        assert!(!propaganda_double_contained(true, false));
        assert!(propaganda_double_contained(true, true));

        // A portable tower on an Overlord scans; a vehicle source carried in a
        // transport returns from doScan; double-contain is the removal path.
        assert!(!propaganda_scan_suppressed_in_container(false, true, false));
        assert!(!propaganda_scan_suppressed_in_container(true, false, true));
        assert!(propaganda_scan_suppressed_in_container(true, true, false));
        assert!(!propaganda_scan_suppressed_in_container(true, true, true));
    }

    #[test]
    fn scan_delay_lags_enter_and_leave() {
        let mut scan = HostPropagandaScanState::new();
        let tower = ObjectId(1);
        let unit = ObjectId(2);
        assert!(!scan.should_scan(tower, 0, 60));
        assert!(!scan.should_scan(tower, 59, 60));
        assert!(scan.should_scan(tower, 60, 60));
        scan.set_inside(tower, vec![unit]);
        scan.mark_scanned(tower, 60);
        assert!(!scan.should_scan(tower, 60, 60));
        assert!(!scan.should_scan(tower, 119, 60));
        assert!(scan.should_scan(tower, 120, 60));
        assert_eq!(scan.inside(tower), &[unit]);
        let dropped = scan.take_tower(tower);
        assert_eq!(dropped, vec![unit]);
        assert!(scan.should_scan(tower, 120, 60));
    }
}
