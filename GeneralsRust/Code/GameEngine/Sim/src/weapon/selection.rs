//! Weapon selection decisions from C++ `WeaponSet::chooseBestWeaponForTarget`.
//!
//! The host owns concrete weapon instances, object geometry, AI/turret state,
//! bonus resolution, and damage-estimate execution. This module owns the
//! selection chain itself (WeaponSet.cpp:782-947): lock/no-victim admission,
//! command-source filtering, elimination order, lazy fact ordering, readiness
//! tiers, PreferredAgainst magnification, tie rules, and fallback mutation
//! decision. Host trait methods are facts only; they must not decide gates.

use game_engine::common::game_common::CommandSourceType;

use super::{WeaponFireStatus, WeaponSlotType};
use crate::damage::DamageType;

const WEAPON_SLOT_COUNT: usize = 3;

/// C++ WeaponSet.cpp:819 tests `okSrcs & CMD_DEFAULT_SWITCH_WEAPON` directly.
/// `CMD_DEFAULT_SWITCH_WEAPON` is enum value 4, not the bit produced by
/// `1 << CMD_DEFAULT_SWITCH_WEAPON` (16). Preserve that literal predicate even
/// though it makes the fallback overlap the FROM_AI mask bit; the C++ object
/// code, not the apparent intent, is the behavioral specification.
pub const CPP_DEFAULT_SWITCH_WEAPON_MASK_TEST: u32 =
    CommandSourceType::DefaultSwitchWeapon as u32;

/// C++ WeaponSet.cpp:815-823 command-source admission for one slot mask.
pub fn command_source_mask_allows_weapon(mask: u32, command_source: u32) -> bool {
    let source_bit = 1u32.checked_shl(command_source).unwrap_or(0);
    mask & source_bit != 0 || mask & CPP_DEFAULT_SWITCH_WEAPON_MASK_TEST != 0
}

/// Victim classification facts consumed by the selection chain. The victim
/// anti-mask is already the result of the sim-owned `getVictimAntiMask`
/// classifier; `kind_of_mask` is the victim's C++ KindOf bit set used only by
/// PreferredAgainst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponSelectionVictimFacts {
    pub anti_mask: u32,
    pub kind_of_mask: u128,
}

/// Static per-slot facts. Slot array order is PRIMARY, SECONDARY, TERTIARY.
/// A slot is `None` only when the host has no weapon instance there, matching
/// the `m_weapons[i]` null rejection at WeaponSet.cpp:811-813.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSlotSelectionFacts {
    pub command_source_mask: u32,
    pub anti_mask: u32,
    pub damage_type: DamageType,
    pub auto_reloads_clip: bool,
    pub preferred_against_mask: u128,
}

/// Scalar input for one C++ chooseBestWeaponForTarget decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSelectionQuery {
    pub criteria: WeaponChoiceCriteria,
    pub command_source: CommandSourceType,
    pub current_weapon_locked: bool,
    pub victim: Option<WeaponSelectionVictimFacts>,
    pub slots: [Option<WeaponSlotSelectionFacts>; WEAPON_SLOT_COUNT],
}

/// Lazy host facts needed at exactly the point C++ reads them.
///
/// Implementations may use mutable interior state to reproduce C++
/// `Weapon::getStatus`'s mutable-status behavior, but they remain fact reads:
/// elimination, ordering, magnification, and tie policy stay in this module.
pub trait WeaponSelectionHost {
    /// C++ `Weapon::getStatus()` for this slot. The evaluator deliberately
    /// calls this more than once on the PreferredAgainst path, as C++ does.
    fn weapon_status(&mut self, slot: WeaponSlotType) -> WeaponFireStatus;

    /// C++ `Weapon::isWithinTargetPitch(obj, victim)` for this slot.
    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool;

    /// C++ `Weapon::estimateWeaponDamage(obj, victim)` for this slot.
    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32;

    /// C++ `Weapon::getAttackRange(obj)` for this slot. C++ evaluates this for
    /// both criteria, so hosts must expect the call even for PREFER_MOST_DAMAGE.
    fn slot_attack_range(&mut self, slot: WeaponSlotType) -> f32;

    /// C++ `obj->getAI()->isWeaponSlotOnTurretAndAimingAtTarget(slot, victim)`.
    /// Return false when the source has no AI, matching the C++ null guard.
    fn weapon_slot_turret_aiming_at_target(&mut self, slot: WeaponSlotType) -> bool;
}

/// Mutation/result decision for C++ chooseBestWeaponForTarget. The host owns
/// the actual `m_curWeapon` write; the sim owns which write C++ would make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponSelectionDecision {
    /// WeaponSet.cpp:782-783 — locked weapon is TRUE by fiat and unchanged.
    LockedCurrentWeapon,
    /// WeaponSet.cpp:785-790 — a null victim selects PRIMARY and returns TRUE.
    ResetPrimaryForGround,
    /// WeaponSet.cpp:793-947 — victim selection commits this slot. `found` is
    /// the C++ return value; when false the slot is PRIMARY by the fallback at
    /// lines 939-943.
    Victim {
        slot_to_commit: WeaponSlotType,
        found: bool,
    },
}

impl WeaponSelectionDecision {
    pub fn found(self) -> bool {
        match self {
            Self::LockedCurrentWeapon | Self::ResetPrimaryForGround => true,
            Self::Victim { found, .. } => found,
        }
    }

    pub fn slot_to_commit(self) -> Option<WeaponSlotType> {
        match self {
            Self::LockedCurrentWeapon => None,
            Self::ResetPrimaryForGround => Some(WeaponSlotType::Primary),
            Self::Victim { slot_to_commit, .. } => Some(slot_to_commit),
        }
    }
}

fn slot_from_index(index: usize) -> WeaponSlotType {
    match index {
        0 => WeaponSlotType::Primary,
        1 => WeaponSlotType::Secondary,
        _ => WeaponSlotType::Tertiary,
    }
}

fn preferred_against_matches(preferred: u128, victim_kinds: u128) -> bool {
    // WeaponSet.cpp:869-870 plus BitFlags' isKindOfMulti(required, NONE):
    // a nonempty required set must be completely present on the victim.
    preferred != 0 && victim_kinds & preferred == preferred
}

/// Execute C++ `WeaponSet::chooseBestWeaponForTarget` (WeaponSet.cpp:782-947).
pub fn evaluate_weapon_selection<H>(
    query: WeaponSelectionQuery,
    host: &mut H,
) -> WeaponSelectionDecision
where
    H: WeaponSelectionHost + ?Sized,
{
    // WeaponSet.cpp:782-783 — lock wins before the null-victim branch and is
    // true even when the locked weapon could not otherwise affect this victim.
    if query.current_weapon_locked {
        return WeaponSelectionDecision::LockedCurrentWeapon;
    }

    // WeaponSet.cpp:785-790 — ground attacks select PRIMARY by fiat.
    let Some(victim) = query.victim else {
        return WeaponSelectionDecision::ResetPrimaryForGround;
    };

    // WeaponSet.cpp:793-802. Ready and backup tracks are deliberately separate;
    // readiness trumps either criterion only after the whole scan.
    let mut found = false;
    let mut found_backup = false;
    let mut longest_range = 0.0f32;
    let mut best_damage = 0.0f32;
    let mut longest_range_backup = 0.0f32;
    let mut best_damage_backup = 0.0f32;
    let mut current_decision = WeaponSlotType::Primary;
    let mut current_decision_backup = WeaponSlotType::Primary;

    // WeaponSet.cpp:804-805 — descend TERTIARY → PRIMARY. With damage's `>=`
    // comparison, ties are overwritten by the lower slot, so PRIMARY wins ties.
    for index in (0..WEAPON_SLOT_COUNT).rev() {
        let slot = slot_from_index(index);
        let Some(facts) = query.slots[index] else {
            continue;
        };

        // WeaponSet.cpp:815-823 — command-source mask with the literal
        // CMD_DEFAULT_SWITCH_WEAPON fallback test documented above.
        if !command_source_mask_allows_weapon(
            facts.command_source_mask,
            query.command_source as u32,
        ) {
            continue;
        }

        // WeaponSet.cpp:834-836 — a non-auto-reloading empty clip is not even
        // a backup candidate. This is the first lazy status read.
        if host.weapon_status(slot) == WeaponFireStatus::OutOfAmmo && !facts.auto_reloads_clip {
            continue;
        }

        // WeaponSet.cpp:838-840 — this is the per-slot anti-mask gate. It is
        // intentionally absent from the physical-eligibility chain.
        if facts.anti_mask & victim.anti_mask == 0 {
            continue;
        }

        // WeaponSet.cpp:842-843.
        if !host.slot_within_target_pitch(slot) {
            continue;
        }

        // WeaponSet.cpp:845-847 — both damage and range are evaluated before
        // readiness, regardless of which criterion the switch later uses.
        let mut damage = host.estimate_slot_damage(slot);
        let mut attack_range = host.slot_attack_range(slot);
        let mut weapon_is_ready = host.weapon_status(slot) == WeaponFireStatus::ReadyToFire;

        // WeaponSet.cpp:849-851 — turret aim demotes readiness. C++ asks this
        // fact before the zero-damage rejection below, so the lazy order is
        // observable and must remain exactly here.
        if host.weapon_slot_turret_aiming_at_target(slot) {
            weapon_is_ready = false;
        }

        // WeaponSet.cpp:853-856 — zero damage eliminates the slot except for
        // DAMAGE_UNRESISTABLE.
        if !weapon_damage_is_eligible(damage, facts.damage_type) {
            continue;
        }

        // WeaponSet.cpp:863-878 — PreferredAgainst is a deliberate cheese:
        // HUGE_DAMAGE/HUGE_RANGE magnify both metrics and the readiness test
        // is re-read as merely not-out-of-ammo, erasing the turret demotion.
        if preferred_against_matches(facts.preferred_against_mask, victim.kind_of_mask) {
            const HUGE_DAMAGE: f32 = 1.0e10;
            const HUGE_RANGE: f32 = 1.0e10;
            damage = HUGE_DAMAGE;
            attack_range = HUGE_RANGE;
            weapon_is_ready = host.weapon_status(slot) != WeaponFireStatus::OutOfAmmo;
        }

        // WeaponSet.cpp:880-925 — readiness selects the tier first; criterion
        // ordering applies only within that tier.
        match query.criteria {
            WeaponChoiceCriteria::PreferMostDamage => {
                if !weapon_is_ready {
                    if damage >= best_damage_backup {
                        best_damage_backup = damage;
                        current_decision_backup = slot;
                        found_backup = true;
                    }
                } else if damage >= best_damage {
                    best_damage = damage;
                    current_decision = slot;
                    found = true;
                }
            }
            WeaponChoiceCriteria::PreferLongestRange => {
                if !weapon_is_ready {
                    if attack_range > longest_range_backup {
                        longest_range_backup = attack_range;
                        current_decision_backup = slot;
                        found_backup = true;
                    }
                } else if attack_range > longest_range {
                    longest_range = attack_range;
                    current_decision = slot;
                    found = true;
                }
            }
        }
    }

    // WeaponSet.cpp:928-943 — a ready weapon wins; otherwise the best unready
    // backup is still a successful selection; otherwise PRIMARY is committed
    // while returning FALSE.
    if found {
        WeaponSelectionDecision::Victim {
            slot_to_commit: current_decision,
            found: true,
        }
    } else if found_backup {
        WeaponSelectionDecision::Victim {
            slot_to_commit: current_decision_backup,
            found: true,
        }
    } else {
        WeaponSelectionDecision::Victim {
            slot_to_commit: WeaponSlotType::Primary,
            found: false,
        }
    }
}

/// The metric used after putting ready weapons ahead of backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponChoiceCriteria {
    PreferMostDamage,
    PreferLongestRange,
}

/// C++ permits zero damage for unresistable weapons.
pub fn weapon_damage_is_eligible(damage: f32, damage_type: DamageType) -> bool {
    !(damage <= 0.0 && damage_type != DamageType::Unresistable)
}

/// Observations for an eligible slot. The score is damage or range according
/// to the selector's criteria.
///
/// Compatibility accumulator retained while hosts are migrated to
/// [`evaluate_weapon_selection`]. It is not the full C++ decision chain.
pub struct WeaponCandidate {
    pub slot: WeaponSlotType,
    pub score: f32,
    pub status: WeaponFireStatus,
    pub preferred: bool,
    pub turret_aiming: bool,
}

/// Visit eligible slots in descending ordinal order.
pub struct WeaponSelection {
    criteria: WeaponChoiceCriteria,
    ready: Option<(WeaponSlotType, f32)>,
    backup: Option<(WeaponSlotType, f32)>,
}

impl WeaponSelection {
    pub fn new(criteria: WeaponChoiceCriteria) -> Self {
        Self {
            criteria,
            ready: None,
            backup: None,
        }
    }

    pub fn consider(&mut self, candidate: WeaponCandidate) {
        let (score, ready) = if candidate.preferred {
            (1.0e10, candidate.status != WeaponFireStatus::OutOfAmmo)
        } else {
            (
                candidate.score,
                candidate.status == WeaponFireStatus::ReadyToFire && !candidate.turret_aiming,
            )
        };
        let tier = if ready {
            &mut self.ready
        } else {
            &mut self.backup
        };
        let best = tier.map_or(0.0, |(_, score)| score);
        // Among equal scores, damage takes the later (lower) slot and range
        // keeps the earlier (higher) slot. Both start with a score of zero.
        let outranks = match self.criteria {
            WeaponChoiceCriteria::PreferMostDamage => score >= best,
            WeaponChoiceCriteria::PreferLongestRange => score > best,
        };
        if outranks {
            *tier = Some((candidate.slot, score));
        }
    }

    pub fn selected_slot(&self) -> Option<WeaponSlotType> {
        self.ready.or(self.backup).map(|(slot, _)| slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Status(WeaponSlotType),
        Pitch(WeaponSlotType),
        Damage(WeaponSlotType),
        Range(WeaponSlotType),
        Turret(WeaponSlotType),
    }

    #[derive(Default)]
    struct Host {
        events: Vec<Event>,
        statuses: [WeaponFireStatus; 3],
        pitch: [bool; 3],
        damage: [f32; 3],
        range: [f32; 3],
        turret: [bool; 3],
    }

    impl Host {
        fn ready() -> Self {
            Self {
                statuses: [WeaponFireStatus::ReadyToFire; 3],
                pitch: [true; 3],
                damage: [10.0; 3],
                range: [100.0; 3],
                ..Self::default()
            }
        }
    }

    impl WeaponSelectionHost for Host {
        fn weapon_status(&mut self, slot: WeaponSlotType) -> WeaponFireStatus {
            self.events.push(Event::Status(slot));
            self.statuses[slot as usize]
        }

        fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
            self.events.push(Event::Pitch(slot));
            self.pitch[slot as usize]
        }

        fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
            self.events.push(Event::Damage(slot));
            self.damage[slot as usize]
        }

        fn slot_attack_range(&mut self, slot: WeaponSlotType) -> f32 {
            self.events.push(Event::Range(slot));
            self.range[slot as usize]
        }

        fn weapon_slot_turret_aiming_at_target(&mut self, slot: WeaponSlotType) -> bool {
            self.events.push(Event::Turret(slot));
            self.turret[slot as usize]
        }
    }

    fn facts() -> WeaponSlotSelectionFacts {
        WeaponSlotSelectionFacts {
            command_source_mask: 1 << CommandSourceType::FromPlayer as u32,
            anti_mask: super::super::WeaponAntiMask::GROUND,
            damage_type: DamageType::Explosion,
            auto_reloads_clip: true,
            preferred_against_mask: 0,
        }
    }

    fn query() -> WeaponSelectionQuery {
        WeaponSelectionQuery {
            criteria: WeaponChoiceCriteria::PreferMostDamage,
            command_source: CommandSourceType::FromPlayer,
            current_weapon_locked: false,
            victim: Some(WeaponSelectionVictimFacts {
                anti_mask: super::super::WeaponAntiMask::GROUND,
                kind_of_mask: 0,
            }),
            slots: [Some(facts()), Some(facts()), Some(facts())],
        }
    }

    #[test]
    fn locked_weapon_returns_true_without_reading_any_selection_fact() {
        let mut q = query();
        q.current_weapon_locked = true;
        q.slots = [None, None, None];
        let mut host = Host::default();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::LockedCurrentWeapon
        );
        assert!(host.events.is_empty());
    }

    #[test]
    fn null_victim_selects_primary_without_reading_slot_facts() {
        let mut q = query();
        q.victim = None;
        let mut host = Host::default();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::ResetPrimaryForGround
        );
        assert!(host.events.is_empty());
    }

    #[test]
    fn cpp_default_switch_fallback_uses_the_literal_enum_value_as_a_mask() {
        let mut q = query();
        q.slots = [None, None, Some(facts())];

        // The authored DEFAULT_SWITCH_WEAPON bit is 1 << 4. C++ line 819 does
        // not test that bit; it tests enum value 4, so this slot is rejected.
        q.slots[2].as_mut().unwrap().command_source_mask =
            1 << CommandSourceType::DefaultSwitchWeapon as u32;
        let mut host = Host::ready();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Primary,
                found: false,
            }
        );
        assert!(host.events.is_empty());

        // Decimal 4 is also the FROM_AI bit. Because line 819 uses it directly,
        // an AI-autochooseable weapon is the de-facto fallback for a player.
        q.slots[2].as_mut().unwrap().command_source_mask =
            1 << CommandSourceType::FromAi as u32;
        let mut host = Host::ready();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
        assert!(!host.events.is_empty());
    }

    #[test]
    fn elimination_order_short_circuits_before_pitch_damage_and_turret() {
        let mut q = query();
        q.slots[1] = Some(facts());
        q.slots[0] = Some(facts());
        q.slots[2] = None;
        q.slots[1].as_mut().unwrap().anti_mask = 0;
        q.slots[0].as_mut().unwrap().auto_reloads_clip = false;

        let mut host = Host::ready();
        host.statuses[0] = WeaponFireStatus::OutOfAmmo;
        let decision = evaluate_weapon_selection(q, &mut host);
        assert_eq!(
            decision,
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Primary,
                found: false,
            }
        );
        assert_eq!(
            host.events,
            vec![
                Event::Status(WeaponSlotType::Secondary),
                Event::Status(WeaponSlotType::Primary),
            ]
        );
    }

    #[test]
    fn accepted_slot_reads_lazy_facts_in_cpp_order() {
        let mut q = query();
        q.slots[0] = None;
        q.slots[1] = None;
        let mut host = Host::ready();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
        assert_eq!(
            host.events,
            vec![
                Event::Status(WeaponSlotType::Tertiary),
                Event::Pitch(WeaponSlotType::Tertiary),
                Event::Damage(WeaponSlotType::Tertiary),
                Event::Range(WeaponSlotType::Tertiary),
                Event::Status(WeaponSlotType::Tertiary),
                Event::Turret(WeaponSlotType::Tertiary),
            ]
        );
    }

    #[test]
    fn zero_damage_rejection_still_observes_turret_first() {
        let mut q = query();
        q.slots[0] = None;
        q.slots[1] = None;
        let mut host = Host::ready();
        host.damage[2] = 0.0;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Primary,
                found: false,
            }
        );
        assert_eq!(
            host.events,
            vec![
                Event::Status(WeaponSlotType::Tertiary),
                Event::Pitch(WeaponSlotType::Tertiary),
                Event::Damage(WeaponSlotType::Tertiary),
                Event::Range(WeaponSlotType::Tertiary),
                Event::Status(WeaponSlotType::Tertiary),
                Event::Turret(WeaponSlotType::Tertiary),
            ]
        );

        q.slots[2].as_mut().unwrap().damage_type = DamageType::Unresistable;
        let mut host = Host::ready();
        host.damage[2] = 0.0;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
    }

    #[test]
    fn ready_lower_damage_trumps_unready_higher_damage_backup() {
        let mut q = query();
        q.slots[0] = None;
        let mut host = Host::ready();
        host.statuses[2] = WeaponFireStatus::ReloadingClip;
        host.damage[2] = 100.0;
        host.damage[1] = 1.0;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Secondary,
                found: true,
            }
        );

        host.statuses[1] = WeaponFireStatus::BetweenFiringShots;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
    }

    #[test]
    fn damage_tie_prefers_primary_but_range_tie_prefers_tertiary() {
        let q = query();
        let mut host = Host::ready();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Primary,
                found: true,
            }
        );

        let mut q = query();
        q.criteria = WeaponChoiceCriteria::PreferLongestRange;
        let mut host = Host::ready();
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
    }

    #[test]
    fn preferred_against_magnifies_and_rereads_status_after_turret() {
        const INFANTRY_BIT: u128 = 1 << 8;
        let mut q = query();
        q.victim.as_mut().unwrap().kind_of_mask = INFANTRY_BIT;
        q.slots[0] = None;
        q.slots[1] = None;
        q.slots[2].as_mut().unwrap().preferred_against_mask = INFANTRY_BIT;

        let mut host = Host::ready();
        host.statuses[2] = WeaponFireStatus::ReloadingClip;
        host.turret[2] = true;
        host.damage[2] = 1.0;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            }
        );
        assert_eq!(
            host.events
                .iter()
                .filter(|event| matches!(event, Event::Status(WeaponSlotType::Tertiary)))
                .count(),
            3,
            "status is read for ammo, readiness, and the preferred re-read"
        );

        let mut host = Host::ready();
        host.statuses[2] = WeaponFireStatus::OutOfAmmo;
        host.damage[2] = 1.0;
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Tertiary,
                found: true,
            },
            "auto-reloading out-of-ammo remains a backup candidate"
        );
    }

    #[test]
    fn longest_range_zero_range_ready_weapons_do_not_qualify() {
        let mut q = query();
        q.criteria = WeaponChoiceCriteria::PreferLongestRange;
        let mut host = Host::ready();
        host.range = [0.0, 0.0, 0.0];
        assert_eq!(
            evaluate_weapon_selection(q, &mut host),
            WeaponSelectionDecision::Victim {
                slot_to_commit: WeaponSlotType::Primary,
                found: false,
            }
        );
    }

    fn candidate(slot: WeaponSlotType, score: f32, status: WeaponFireStatus) -> WeaponCandidate {
        WeaponCandidate {
            slot,
            score,
            status,
            preferred: false,
            turret_aiming: false,
        }
    }

    #[test]
    fn legacy_accumulator_equal_damage_prefers_primary_and_equal_range_prefers_tertiary() {
        let mut damage = WeaponSelection::new(WeaponChoiceCriteria::PreferMostDamage);
        let mut range = WeaponSelection::new(WeaponChoiceCriteria::PreferLongestRange);
        for slot in WeaponSlotType::DESCENDING {
            damage.consider(candidate(slot, 30.0, WeaponFireStatus::ReadyToFire));
            range.consider(candidate(slot, 30.0, WeaponFireStatus::ReadyToFire));
        }
        assert_eq!(damage.selected_slot(), Some(WeaponSlotType::Primary));
        assert_eq!(range.selected_slot(), Some(WeaponSlotType::Tertiary));
    }

    #[test]
    fn zero_damage_gate_keeps_unresistable() {
        assert!(!weapon_damage_is_eligible(0.0, DamageType::Explosion));
        assert!(weapon_damage_is_eligible(0.0, DamageType::Unresistable));
        assert!(weapon_damage_is_eligible(1.0, DamageType::Explosion));
    }
}
