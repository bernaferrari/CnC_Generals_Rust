//! Weapon target admission decisions from C++ WeaponSet.cpp.
//!
//! The host owns object storage, player/team resolution, containment graphs,
//! and every downstream weapon-range or damage query. This module owns the
//! portable admission chain itself: victim anti-mask construction, exact gate
//! ordering, stealth/disguise exceptions, relationship policy, and lazy host
//! fact reads. Host facts are requested only at the point C++ reaches them.

use game_engine::common::game_common::{
    AbleToAttackType, CommandSourceType, Relationship, is_forced_attack,
};

use super::{Weapon, WeaponAntiMask};

/// C++ CanAttackResult discriminants (WeaponSet.h).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum CanAttackResult {
    NotPossible = 0,
    InvalidShot = 1,
    PossibleAfterMoving = 2,
    Possible = 3,
}

/// Object classification facts consumed by C++ `getVictimAntiMask`.
///
/// These are booleans rather than a KindOf type so both the legacy GameLogic
/// object model and the receiving Main object model can supply their exact
/// native classifications without converting ownership of those taxonomies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VictimAntiMaskFacts {
    pub small_missile: bool,
    pub ballistic_missile: bool,
    pub projectile: bool,
    pub mine: bool,
    pub demo_trap: bool,
    pub airborne_target: bool,
    pub vehicle: bool,
    pub infantry: bool,
    pub parachute: bool,
}

/// C++ `getVictimAntiMask` (WeaponSet.cpp:377-421). Ordering is material:
/// small and ballistic missiles are also projectiles, but their specific
/// masks win; mines and demolition traps carry both MINE and GROUND.
pub fn victim_anti_mask(facts: VictimAntiMaskFacts) -> u32 {
    if facts.small_missile {
        WeaponAntiMask::SMALL_MISSILE
    } else if facts.ballistic_missile {
        WeaponAntiMask::BALLISTIC_MISSILE
    } else if facts.projectile {
        WeaponAntiMask::PROJECTILE
    } else if facts.mine || facts.demo_trap {
        WeaponAntiMask::MINE | WeaponAntiMask::GROUND
    } else if facts.airborne_target {
        if facts.vehicle {
            WeaponAntiMask::AIRBORNE_VEHICLE
        } else if facts.infantry {
            WeaponAntiMask::AIRBORNE_INFANTRY
        } else if facts.parachute {
            WeaponAntiMask::PARACHUTE
        } else {
            0
        }
    } else {
        WeaponAntiMask::GROUND
    }
}

/// Match the selected slot's authored anti-mask. Programmatic weapons supply
/// air/ground capability on the instance when there is no authored row.
pub fn weapon_allows_target_mask(
    weapon: &Weapon,
    authored_mask: Option<u32>,
    target_mask: u32,
    mine_detail_ground_order: bool,
) -> bool {
    if let Some(mask) = authored_mask {
        return (mask & target_mask) != 0
            || (mine_detail_ground_order
                && target_mask == WeaponAntiMask::GROUND
                && (mask & WeaponAntiMask::MINE) != 0);
    }
    if (target_mask & WeaponAntiMask::GROUND) != 0 {
        weapon.can_target_ground
    } else {
        weapon.can_target_air
            && (target_mask
                & (WeaponAntiMask::AIRBORNE_VEHICLE
                    | WeaponAntiMask::AIRBORNE_INFANTRY
                    | WeaponAntiMask::PARACHUTE))
                != 0
    }
}

/// Scalar object/status facts for `getAbleToAttackSpecificObject` target
/// admission. Cross-object and containment facts stay behind the host trait so
/// they remain lazy and instance-bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttackTargetAdmissionFacts {
    pub source_effectively_dead: bool,
    pub victim_effectively_dead: bool,
    pub source_destroyed: bool,
    pub victim_destroyed: bool,
    pub same_object: bool,
    /// Exact controlling-player identity equality, not merely alliance.
    pub same_controlling_player: bool,
    pub victim_masked: bool,
    pub victim_unattackable: bool,
    pub victim_no_attack_from_ai: bool,
    pub source_ignoring_stealth: bool,
    /// Authored KINDOF_DISGUISER, distinct from the temporary DISGUISED status.
    pub victim_disguiser_kind: bool,
    pub victim_disguised: bool,
    pub victim_stealthed: bool,
    pub victim_detected: bool,
    pub victim_mine: bool,
    pub victim_script_targetable: bool,
}

impl Default for AttackTargetAdmissionFacts {
    fn default() -> Self {
        Self {
            source_effectively_dead: false,
            victim_effectively_dead: false,
            source_destroyed: false,
            victim_destroyed: false,
            same_object: false,
            same_controlling_player: false,
            victim_masked: false,
            victim_unattackable: false,
            victim_no_attack_from_ai: false,
            source_ignoring_stealth: false,
            victim_disguiser_kind: false,
            victim_disguised: false,
            victim_stealthed: false,
            victim_detected: false,
            victim_mine: false,
            victim_script_targetable: false,
        }
    }
}

/// Lazy host facts needed by the portable target-admission chain.
///
/// Every method is a fact read, not a decision. Implementations may traverse
/// their owning world's object/player/containment graphs, but must not mutate
/// them. The simulation decides whether and when each fact is needed, which
/// preserves C++ short-circuit ordering across disparate object models.
pub trait AttackTargetAdmissionHost {
    /// True only when the victim is currently disguised and its apparent
    /// controller is not ENEMIES to the source controller. Missing stealth,
    /// player, or team data fails open exactly like the C++ null checks.
    fn disguised_controller_non_enemy(&mut self) -> bool;

    /// C++ `source->getRelationship(victim)` at the post-stealth boundary.
    fn source_victim_relationship(&mut self) -> Relationship;

    /// True when the victim's immediate container encloses it. Merely being
    /// contained is not enough; open transport/passenger arrangements remain
    /// targetable.
    fn victim_enclosed_by_container(&mut self) -> bool;

    /// Relationship from the source team to the victim container's apparent
    /// controller default team. `None` means there is no victim contain, no
    /// apparent controller, or required player/team state is unavailable.
    fn apparent_controller_relationship(&mut self) -> Option<Relationship>;
}

/// C++ WeaponSet.cpp:552-571 — a non-force FROM_PLAYER attack is rejected
/// when the victim contain's apparent controller is not ENEMIES, unless the
/// victim is SCRIPT_TARGETABLE and not ALLIES.
pub fn apparent_controller_blocks_player(
    apparent_controller_present: bool,
    source_team_to_apparent_default: Relationship,
    from_player: bool,
    script_targetable: bool,
    source_to_victim: Relationship,
) -> bool {
    if !apparent_controller_present {
        return false;
    }
    if source_team_to_apparent_default == Relationship::Enemies {
        return false;
    }
    from_player && (!script_targetable || source_to_victim == Relationship::Allies)
}

/// Execute the portable admission half of C++
/// `WeaponSet::getAbleToAttackSpecificObject`.
///
/// `Possible` means only that the victim is a legal target. The caller then
/// executes the host-owned physical weapon eligibility query
/// (`getAbleToUseWeaponAgainstTarget`) at the original call site.
pub fn admit_attack_target<H>(
    facts: AttackTargetAdmissionFacts,
    attack_type: AbleToAttackType,
    command_source: CommandSourceType,
    host: &mut H,
) -> CanAttackResult
where
    H: AttackTargetAdmissionHost + ?Sized,
{
    if facts.source_effectively_dead
        || facts.victim_effectively_dead
        || facts.source_destroyed
        || facts.victim_destroyed
        || facts.same_object
    {
        return CanAttackResult::NotPossible;
    }

    let forced = is_forced_attack(attack_type);
    let same_owner_force = facts.same_controlling_player && forced;

    if facts.victim_masked {
        return CanAttackResult::NotPossible;
    }
    if facts.victim_unattackable {
        return CanAttackResult::NotPossible;
    }
    if facts.victim_no_attack_from_ai && command_source == CommandSourceType::FromAi {
        return CanAttackResult::NotPossible;
    }

    let mut allow_stealth_to_prevent_attacks = true;
    if facts.source_ignoring_stealth || same_owner_force {
        allow_stealth_to_prevent_attacks = false;
    }
    if forced && facts.victim_disguiser_kind && facts.victim_disguised {
        allow_stealth_to_prevent_attacks = false;
    }

    if allow_stealth_to_prevent_attacks && facts.victim_stealthed && !facts.victim_detected {
        if !facts.victim_disguiser_kind {
            return CanAttackResult::NotPossible;
        }
        if host.disguised_controller_non_enemy() {
            return CanAttackResult::NotPossible;
        }
    }

    let relationship = host.source_victim_relationship();
    if relationship != Relationship::Enemies
        && !forced
        && !(facts.victim_mine && relationship != Relationship::Allies)
        && command_source == CommandSourceType::FromPlayer
        && (!facts.victim_script_targetable || relationship == Relationship::Allies)
    {
        return CanAttackResult::NotPossible;
    }

    if host.victim_enclosed_by_container() {
        return CanAttackResult::NotPossible;
    }

    if !forced {
        let apparent = host.apparent_controller_relationship();
        if apparent_controller_blocks_player(
            apparent.is_some(),
            apparent.unwrap_or(Relationship::Neutral),
            command_source == CommandSourceType::FromPlayer,
            facts.victim_script_targetable,
            relationship,
        ) {
            return CanAttackResult::NotPossible;
        }
    }

    CanAttackResult::Possible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Event {
        Disguise,
        Relationship,
        Enclosure,
        Apparent,
    }

    struct Host {
        events: Vec<Event>,
        disguised_non_enemy: bool,
        relationship: Relationship,
        enclosed: bool,
        apparent: Option<Relationship>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                events: Vec::new(),
                disguised_non_enemy: false,
                relationship: Relationship::Neutral,
                enclosed: false,
                apparent: None,
            }
        }
    }

    impl Host {
        fn new() -> Self {
            Self {
                relationship: Relationship::Enemies,
                ..Self::default()
            }
        }
    }

    impl AttackTargetAdmissionHost for Host {
        fn disguised_controller_non_enemy(&mut self) -> bool {
            self.events.push(Event::Disguise);
            self.disguised_non_enemy
        }

        fn source_victim_relationship(&mut self) -> Relationship {
            self.events.push(Event::Relationship);
            self.relationship
        }

        fn victim_enclosed_by_container(&mut self) -> bool {
            self.events.push(Event::Enclosure);
            self.enclosed
        }

        fn apparent_controller_relationship(&mut self) -> Option<Relationship> {
            self.events.push(Event::Apparent);
            self.apparent
        }
    }

    fn admit(
        facts: AttackTargetAdmissionFacts,
        host: &mut Host,
    ) -> CanAttackResult {
        admit_attack_target(
            facts,
            AbleToAttackType::NewTarget,
            CommandSourceType::FromPlayer,
            host,
        )
    }

    #[test]
    fn victim_mask_specific_missiles_beat_projectile_and_mines_include_ground() {
        assert_eq!(
            victim_anti_mask(VictimAntiMaskFacts {
                small_missile: true,
                projectile: true,
                ..VictimAntiMaskFacts::default()
            }),
            WeaponAntiMask::SMALL_MISSILE
        );
        assert_eq!(
            victim_anti_mask(VictimAntiMaskFacts {
                ballistic_missile: true,
                projectile: true,
                ..VictimAntiMaskFacts::default()
            }),
            WeaponAntiMask::BALLISTIC_MISSILE
        );
        assert_eq!(
            victim_anti_mask(VictimAntiMaskFacts {
                mine: true,
                ..VictimAntiMaskFacts::default()
            }),
            WeaponAntiMask::MINE | WeaponAntiMask::GROUND
        );
        assert_eq!(
            victim_anti_mask(VictimAntiMaskFacts {
                airborne_target: true,
                infantry: true,
                vehicle: true,
                ..VictimAntiMaskFacts::default()
            }),
            WeaponAntiMask::AIRBORNE_VEHICLE
        );
        assert_eq!(victim_anti_mask(VictimAntiMaskFacts::default()), WeaponAntiMask::GROUND);
    }

    #[test]
    fn enemy_target_reads_relationship_enclosure_and_apparent_in_cpp_order() {
        let mut host = Host::new();
        assert_eq!(
            admit(AttackTargetAdmissionFacts::default(), &mut host),
            CanAttackResult::Possible
        );
        assert_eq!(
            host.events,
            [Event::Relationship, Event::Enclosure, Event::Apparent]
        );
    }

    #[test]
    fn basic_and_masked_gates_short_circuit_before_lazy_host_facts() {
        for facts in [
            AttackTargetAdmissionFacts {
                source_effectively_dead: true,
                ..AttackTargetAdmissionFacts::default()
            },
            AttackTargetAdmissionFacts {
                victim_masked: true,
                ..AttackTargetAdmissionFacts::default()
            },
            AttackTargetAdmissionFacts {
                victim_unattackable: true,
                ..AttackTargetAdmissionFacts::default()
            },
        ] {
            let mut host = Host::new();
            assert_eq!(admit(facts, &mut host), CanAttackResult::NotPossible);
            assert!(host.events.is_empty());
        }
    }

    #[test]
    fn no_attack_from_ai_is_source_sensitive() {
        let facts = AttackTargetAdmissionFacts {
            victim_no_attack_from_ai: true,
            ..AttackTargetAdmissionFacts::default()
        };
        let mut host = Host::new();
        assert_eq!(
            admit_attack_target(
                facts,
                AbleToAttackType::NewTarget,
                CommandSourceType::FromAi,
                &mut host,
            ),
            CanAttackResult::NotPossible
        );
        assert!(host.events.is_empty());

        let mut host = Host::new();
        assert_eq!(
            admit(facts, &mut host),
            CanAttackResult::Possible
        );
        assert_eq!(
            host.events,
            [Event::Relationship, Event::Enclosure, Event::Apparent]
        );
    }

    #[test]
    fn undetected_stealth_disguiser_uses_lazy_disguise_fact_before_relationship() {
        let facts = AttackTargetAdmissionFacts {
            victim_disguiser_kind: true,
            victim_stealthed: true,
            ..AttackTargetAdmissionFacts::default()
        };
        let mut host = Host::new();
        host.disguised_non_enemy = true;
        assert_eq!(admit(facts, &mut host), CanAttackResult::NotPossible);
        assert_eq!(host.events, [Event::Disguise]);

        let mut host = Host::new();
        assert_eq!(admit(facts, &mut host), CanAttackResult::Possible);
        assert_eq!(
            host.events,
            [
                Event::Disguise,
                Event::Relationship,
                Event::Enclosure,
                Event::Apparent
            ]
        );
    }

    #[test]
    fn forced_disguised_and_same_owner_attacks_bypass_stealth_fact_lookup() {
        for same_controller in [false, true] {
            let facts = AttackTargetAdmissionFacts {
                same_controlling_player: same_controller,
                victim_disguiser_kind: true,
                victim_disguised: true,
                victim_stealthed: true,
                ..AttackTargetAdmissionFacts::default()
            };
            let mut host = Host::new();
            assert_eq!(
                admit_attack_target(
                    facts,
                    AbleToAttackType::NewTargetForced,
                    CommandSourceType::FromPlayer,
                    &mut host,
                ),
                CanAttackResult::Possible
            );
            assert_eq!(
                host.events,
                [Event::Relationship, Event::Enclosure],
                "force attacks skip apparent-controller evaluation"
            );
        }
    }

    #[test]
    fn player_relationship_gate_preserves_mine_and_script_targetable_exceptions() {
        let mut facts = AttackTargetAdmissionFacts {
            victim_script_targetable: false,
            ..AttackTargetAdmissionFacts::default()
        };
        let mut host = Host::new();
        host.relationship = Relationship::Neutral;
        assert_eq!(admit(facts, &mut host), CanAttackResult::NotPossible);

        facts.victim_mine = true;
        let mut host = Host::new();
        host.relationship = Relationship::Neutral;
        assert_eq!(admit(facts, &mut host), CanAttackResult::Possible);

        facts.victim_mine = false;
        facts.victim_script_targetable = true;
        let mut host = Host::new();
        host.relationship = Relationship::Neutral;
        assert_eq!(admit(facts, &mut host), CanAttackResult::Possible);

        let mut host = Host::new();
        host.relationship = Relationship::Allies;
        assert_eq!(admit(facts, &mut host), CanAttackResult::NotPossible);
    }

    #[test]
    fn enclosure_and_non_enemy_apparent_controller_gate_in_order() {
        let mut host = Host::new();
        host.enclosed = true;
        assert_eq!(
            admit(AttackTargetAdmissionFacts::default(), &mut host),
            CanAttackResult::NotPossible
        );
        assert_eq!(host.events, [Event::Relationship, Event::Enclosure]);

        let facts = AttackTargetAdmissionFacts {
            victim_script_targetable: false,
            ..AttackTargetAdmissionFacts::default()
        };
        let mut host = Host::new();
        host.relationship = Relationship::Enemies;
        host.apparent = Some(Relationship::Allies);
        assert_eq!(admit(facts, &mut host), CanAttackResult::NotPossible);
        assert_eq!(
            host.events,
            [Event::Relationship, Event::Enclosure, Event::Apparent]
        );

        let mut host = Host::new();
        host.relationship = Relationship::Neutral;
        host.apparent = Some(Relationship::Enemies);
        // The ordinary non-enemy player gate rejects before the apparent
        // controller exception can be observed; use script-targetable here.
        let facts = AttackTargetAdmissionFacts {
            victim_script_targetable: true,
            ..AttackTargetAdmissionFacts::default()
        };
        assert_eq!(admit(facts, &mut host), CanAttackResult::Possible);
    }
}
