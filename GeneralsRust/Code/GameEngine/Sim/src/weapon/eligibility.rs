//! Physical weapon eligibility decisions from C++ WeaponSet.cpp:581-760.
//!
//! The host owns object storage, weapon-template lookup, bonus resolution,
//! geometry queries, containment membership, and recursive object lookup. This
//! module owns the portable decision chain itself: victim/ground anti-mask
//! selection, exact current-slot range probing (including the original loop's
//! `m_curWeapon` aliasing), boundary-distance and range comparison, immobile
//! rejection, pitch/damage slot precedence, passenger recursion order, spawn
//! aggregation, and the stinger-site result promotion. Host trait methods are
//! lazy facts or recursive queries only; they must not decide gate ordering.

use game_engine::common::game_common::{AbleToAttackType, CommandSourceType};
use generals_game_domain::weapon::WeaponSlotType;

use crate::damage::DamageType;

use super::{CanAttackResult, VictimAntiMaskFacts, WeaponAntiMask, victim_anti_mask};

/// C++ `WEAPONSLOT_COUNT` (GameType.h:149-155).
pub const WEAPON_SLOT_COUNT: usize = 3;

/// TransportContain::letRidersUpgradeWeaponSet inspects every installed
/// weapon slot for infantry riders only.
pub fn transport_rider_arms_weapon_set(
    is_infantry: bool,
    viable_in_slot: impl FnMut(u8) -> bool,
) -> bool {
    is_infantry && (0..WEAPON_SLOT_COUNT as u8).any(viable_in_slot)
}

/// Position in the ground plane used by C++ `FROM_BOUNDINGSPHERE_2D`.
///
/// Hosts convert their native coordinate system into `(ground_x, ground_y)`
/// before calling. `height` is carried for host-side pitch/geometry facts but
/// is intentionally absent from the C++ 2D attack-range distance calculation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeaponEligibilityPosition {
    pub ground_x: f32,
    pub ground_y: f32,
    pub height: f32,
}

impl WeaponEligibilityPosition {
    pub const fn new(ground_x: f32, ground_y: f32, height: f32) -> Self {
        Self {
            ground_x,
            ground_y,
            height,
        }
    }
}

/// C++ `distCalcProc_BoundaryAndBoundary_2D` distance squared.
///
/// Positions already include any fake goal-position substitution. A missing
/// object radius is zero, matching the partition manager's null-object cases.
pub fn boundary_distance_squared_2d(
    a: WeaponEligibilityPosition,
    a_radius: f32,
    b: WeaponEligibilityPosition,
    b_radius: f32,
) -> f32 {
    super::range::boundary_distance_squared_2d(
        (a.ground_x, a.ground_y),
        a_radius,
        (b.ground_x, b.ground_y),
        b_radius,
    )
}

/// Static victim facts needed by the physical weapon chain. The victim's
/// anti-mask remains a sim decision built from the portable kind facts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponVictimEligibilityFacts {
    pub anti_mask: VictimAntiMaskFacts,
    pub position: WeaponEligibilityPosition,
    pub bounding_circle_radius: f32,
    pub bridge: bool,
    pub structure: bool,
}

/// Static source facts. KindOf bits are booleans so either host object model
/// can supply its native classification without moving that taxonomy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSourceEligibilityFacts {
    pub position: WeaponEligibilityPosition,
    pub bounding_circle_radius: f32,
    pub immobile: bool,
    pub spawns_are_the_weapons: bool,
    pub contained: bool,
    pub hero: bool,
}

/// Per-slot weapon facts needed for range/damage eligibility.
///
/// `attack_range` and `minimum_attack_range` are the fully bonus-resolved C++
/// template ranges after the original quarter-cell adjustment. Bonus selection
/// remains a host fact in this slice; all comparison arithmetic is sim-owned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSlotEligibilityFacts {
    pub attack_range: f32,
    pub minimum_attack_range: f32,
    pub contact_weapon: bool,
    pub damage_type: DamageType,
}

/// Static WeaponSet facts. Slot array order is PRIMARY, SECONDARY, TERTIARY.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSetEligibilityFacts {
    pub current_slot: WeaponSlotType,
    pub current_weapon_locked: bool,
    pub specific_slot: Option<WeaponSlotType>,
    pub total_anti_mask: u32,
    pub has_damage_weapon: bool,
    pub has_pitch_limit: bool,
    pub weapons: [Option<WeaponSlotEligibilityFacts>; WEAPON_SLOT_COUNT],
}

/// Complete scalar input for one physical eligibility query. Cross-object,
/// geometry, and recursive facts stay behind [`WeaponEligibilityHost`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponEligibilityQuery {
    pub attack_type: AbleToAttackType,
    pub command_source: CommandSourceType,
    pub victim: Option<WeaponVictimEligibilityFacts>,
    /// Supplied position for a ground attack. Ignored when `victim` is present,
    /// exactly as C++ replaces `pos` with `victim->getPosition()` at line 593.
    pub position: WeaponEligibilityPosition,
    pub source: WeaponSourceEligibilityFacts,
    pub weapon_set: WeaponSetEligibilityFacts,
}

/// Lazy host facts and recursive queries for physical weapon eligibility.
///
/// `MemberId` is opaque to the sim. It is used only to preserve the host's
/// passenger/spawn iteration order when recursively querying other objects.
pub trait WeaponEligibilityHost {
    type MemberId: Copy;

    /// Enclosing-garrison fire-point query for the current source object.
    ///
    /// - `None`: no enclosing garrison fire-point path; use the ordinary range test.
    /// - `Some(None)`: enclosing garrison, but `calcBestGarrisonPosition` failed.
    ///   C++ does not fall through to the ordinary test in this case.
    /// - `Some(Some(goal))`: fake-move the source to this goal position.
    fn enclosing_garrison_goal(&mut self) -> Option<Option<WeaponEligibilityPosition>>;

    /// C++ bridge attack points. Called only for a bridge victim after the
    /// first abutment is outside maximum range, or once up front when the host
    /// cannot lazily defer terrain lookup inside its fact implementation.
    fn bridge_attack_points(
        &mut self,
    ) -> Option<(WeaponEligibilityPosition, WeaponEligibilityPosition)>;

    /// Contact-weapon collision fact. Called only after numeric min/max range
    /// has already passed for a contact weapon attacking a structure.
    fn contact_collision(&mut self) -> bool;

    /// Host geometry fact for C++ `Weapon::isWithinTargetPitch` in this slot.
    /// The sim owns the WeaponSet has-pitch gate and slot iteration.
    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool;

    /// Host weapon/victim estimate fact for C++ `Weapon::estimateWeaponDamage`.
    /// The sim owns slot ordering and the nonzero/KillPilot gates.
    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32;

    /// Occupants when the source contain allows passengers to fire; `None`
    /// means no such contain path exists. Order must be the host containment order.
    fn passenger_fire_members(&mut self) -> Option<Vec<Self::MemberId>>;

    /// C++ `garrisonedMember->isAbleToAttack()` fact.
    fn passenger_member_can_attack(&mut self, member: Self::MemberId) -> bool;

    /// Recursive physical eligibility for one passenger. Hosts implement this
    /// by re-entering their instance-bound adapter, which itself calls back
    /// into this sim function for the member's own weapon set.
    fn passenger_member_weapon_eligibility(
        &mut self,
        member: Self::MemberId,
        attack_type: AbleToAttackType,
        command_source: CommandSourceType,
    ) -> CanAttackResult;

    /// Spawn/slave object order when a SpawnBehaviorInterface exists.
    fn spawn_members(&mut self) -> Option<Vec<Self::MemberId>>;

    /// Recursive physical eligibility for one spawned slave.
    fn spawn_member_weapon_eligibility(
        &mut self,
        member: Self::MemberId,
        attack_type: AbleToAttackType,
        command_source: CommandSourceType,
    ) -> CanAttackResult;
}

fn slot_index(slot: WeaponSlotType) -> usize {
    slot as usize
}

fn slot_from_index(index: usize) -> WeaponSlotType {
    match index {
        0 => WeaponSlotType::Primary,
        1 => WeaponSlotType::Secondary,
        _ => WeaponSlotType::Tertiary,
    }
}

/// C++ Weapon.cpp:2110-2131 goal-position range predicate. This overload has
/// no bridge abutment special case and no contact-collision follow-up.
pub fn goal_position_within_attack_range(
    weapon: WeaponSlotEligibilityFacts,
    source_radius: f32,
    goal: WeaponEligibilityPosition,
    target: WeaponEligibilityPosition,
    target_radius: f32,
) -> bool {
    let dist_sqr = boundary_distance_squared_2d(goal, source_radius, target, target_radius);
    let min_sqr = weapon.minimum_attack_range * weapon.minimum_attack_range;
    if dist_sqr < min_sqr {
        return false;
    }
    dist_sqr <= weapon.attack_range * weapon.attack_range
}

/// C++ Weapon.cpp:2135-2148 position range predicate. Position targets have
/// zero radius and never enter the object-only contact-collision branch.
pub fn position_within_attack_range(
    weapon: WeaponSlotEligibilityFacts,
    source: WeaponSourceEligibilityFacts,
    target: WeaponEligibilityPosition,
) -> bool {
    let dist_sqr = boundary_distance_squared_2d(
        source.position,
        source.bounding_circle_radius,
        target,
        0.0,
    );
    let min_sqr = weapon.minimum_attack_range * weapon.minimum_attack_range;
    if dist_sqr < min_sqr {
        return false;
    }
    dist_sqr <= weapon.attack_range * weapon.attack_range
}

/// C++ Weapon.cpp:2152-2207 object range predicate with lazy bridge/contact facts.
pub fn victim_within_attack_range<H>(
    weapon: WeaponSlotEligibilityFacts,
    source: WeaponSourceEligibilityFacts,
    victim: WeaponVictimEligibilityFacts,
    host: &mut H,
) -> bool
where
    H: WeaponEligibilityHost + ?Sized,
{
    let attack_range_sqr = weapon.attack_range * weapon.attack_range;
    let dist_sqr = if victim.bridge {
        // C++ Weapon.cpp:2157-2172: for KINDOF_BRIDGE, always measure against
        // bridge attack point 1, then point 2 if point 1 is out of range (never
        // victim center/bounding-circle radius first).
        if let Some((first, second)) = host.bridge_attack_points() {
            let mut distance = boundary_distance_squared_2d(
                source.position,
                source.bounding_circle_radius,
                first,
                0.0,
            );
            if distance > attack_range_sqr {
                distance = boundary_distance_squared_2d(
                    source.position,
                    source.bounding_circle_radius,
                    second,
                    0.0,
                );
            }
            distance
        } else {
            boundary_distance_squared_2d(
                source.position,
                source.bounding_circle_radius,
                victim.position,
                victim.bounding_circle_radius,
            )
        }
    } else {
        boundary_distance_squared_2d(
            source.position,
            source.bounding_circle_radius,
            victim.position,
            victim.bounding_circle_radius,
        )
    };

    let min_sqr = weapon.minimum_attack_range * weapon.minimum_attack_range;
    if dist_sqr < min_sqr || dist_sqr > attack_range_sqr {
        return false;
    }
    if weapon.contact_weapon && victim.structure {
        return host.contact_collision();
    }
    true
}

/// SpawnBehavior.cpp:424-458 result aggregation. The sim owns the early
/// Possible/PossibleAfterMoving return and InvalidShot-over-NotPossible priority.
pub fn aggregate_spawn_weapon_results(
    results: impl IntoIterator<Item = CanAttackResult>,
) -> CanAttackResult {
    let mut invalid_shot = false;
    for result in results {
        match result {
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving => return result,
            CanAttackResult::InvalidShot => invalid_shot = true,
            CanAttackResult::NotPossible => {}
        }
    }
    if invalid_shot {
        CanAttackResult::InvalidShot
    } else {
        CanAttackResult::NotPossible
    }
}

/// Execute C++ `WeaponSet::getAbleToUseWeaponAgainstTarget` (WeaponSet.cpp:581-760).
pub fn evaluate_weapon_eligibility<H>(
    query: WeaponEligibilityQuery,
    host: &mut H,
) -> CanAttackResult
where
    H: WeaponEligibilityHost + ?Sized,
{
    // WeaponSet.cpp:584-599 — victim masks win over the caller's position;
    // ground attacks use exactly WEAPON_ANTI_GROUND.
    let target_anti_mask = query
        .victim
        .map(|victim| victim_anti_mask(victim.anti_mask))
        .unwrap_or(WeaponAntiMask::GROUND);
    let target_position = query
        .victim
        .map(|victim| victim.position)
        .unwrap_or(query.position);

    // WeaponSet.cpp:617-654. The original loop variable is unused in the
    // indexing expression: every pass probes `m_weapons[m_curWeapon]`. Preserve
    // that aliasing rather than "fixing" it into a per-slot scan.
    let mut within_attack_range = false;
    let mut has_a_weapon = false;
    let mut has_a_weapon_in_range = false;
    for _slot in 0..WEAPON_SLOT_COUNT - 1 {
        let Some(weapon) = query.weapon_set.weapons[slot_index(query.weapon_set.current_slot)]
        else {
            continue;
        };
        has_a_weapon = true;
        if (query.weapon_set.total_anti_mask & target_anti_mask) == 0 {
            continue;
        }

        within_attack_range = if query.source.contained {
            match host.enclosing_garrison_goal() {
                Some(Some(goal)) => goal_position_within_attack_range(
                    weapon,
                    query.source.bounding_circle_radius,
                    goal,
                    target_position,
                    query.victim
                        .map(|victim| victim.bounding_circle_radius)
                        .unwrap_or(0.0),
                ),
                Some(None) => false,
                None => {
                    if let Some(victim) = query.victim {
                        victim_within_attack_range(weapon, query.source, victim, host)
                    } else {
                        position_within_attack_range(weapon, query.source, target_position)
                    }
                }
            }
        } else if let Some(victim) = query.victim {
            victim_within_attack_range(weapon, query.source, victim, host)
        } else {
            position_within_attack_range(weapon, query.source, target_position)
        };

        if within_attack_range {
            has_a_weapon_in_range = true;
            break;
        }
    }

    // WeaponSet.cpp:656-660 — immobile/spawn/contained sources cannot receive
    // a walk-within-range answer when their bound weapon cannot make the shot.
    if (query.source.immobile
        || query.source.spawns_are_the_weapons
        || query.source.contained)
        && has_a_weapon
        && !has_a_weapon_in_range
        && query.attack_type != AbleToAttackType::TunnelNetworkGuard
    {
        return CanAttackResult::InvalidShot;
    }

    let mut ok_result = if within_attack_range {
        CanAttackResult::Possible
    } else {
        CanAttackResult::PossibleAfterMoving
    };

    if query.weapon_set.has_damage_weapon {
        // WeaponSet.cpp:668-676 — the aggregate mask, not an individual slot
        // mask, is the anti-mask legality gate. Position attacks return here.
        if (query.weapon_set.total_anti_mask & target_anti_mask) == 0 {
            return CanAttackResult::InvalidShot;
        }
        if query.victim.is_none() {
            return ok_result;
        }

        // WeaponSet.cpp:678-679 plus isAnyWithinTargetPitch at 406-419.
        if query.weapon_set.has_pitch_limit {
            let mut any_pitch = false;
            for index in 0..WEAPON_SLOT_COUNT {
                if query.weapon_set.weapons[index].is_some()
                    && host.slot_within_target_pitch(slot_from_index(index))
                {
                    any_pitch = true;
                    break;
                }
            }
            if !any_pitch {
                return CanAttackResult::InvalidShot;
            }
        }

        // WeaponSet.cpp:681-696 — locked/specific slots collapse the scan;
        // otherwise descend TERTIARY → PRIMARY so ties prefer the lower slot.
        let (first, last) = if query.weapon_set.current_weapon_locked {
            let cur = slot_index(query.weapon_set.current_slot);
            (cur, cur)
        } else if let Some(specific) = query.weapon_set.specific_slot {
            let slot = slot_index(specific);
            (slot, slot)
        } else {
            (WEAPON_SLOT_COUNT - 1, 0)
        };

        let mut index = first as isize;
        let last = last as isize;
        while index >= last {
            let slot = slot_from_index(index as usize);
            if query.weapon_set.weapons[index as usize].is_some() {
                let damage = host.estimate_slot_damage(slot);
                // WeaponSet.cpp:702 uses truthiness of the Real estimate, not
                // a positive-only test. Weapon.cpp additionally zeroes manual
                // out-of-ammo weapons inside the host estimate fact.
                if damage != 0.0 {
                    // WeaponSet.cpp:704-709 — rifle-mode hero KillPilot surgical exclusion.
                    let weapon = query.weapon_set.weapons[index as usize].expect("checked");
                    if weapon.damage_type == DamageType::KillPilot
                        && query.source.hero
                        && query.weapon_set.current_slot == WeaponSlotType::Primary
                        && query.weapon_set.specific_slot.is_none()
                    {
                        index -= 1;
                        continue;
                    }
                    return ok_result;
                }
            }
            index -= 1;
        }
    }

    // WeaponSet.cpp:716-737 — one able passenger with Possible or
    // PossibleAfterMoving supplies the container's result, in containment order.
    if let Some(members) = host.passenger_fire_members() {
        for member in members {
            if !host.passenger_member_can_attack(member) {
                continue;
            }
            let result = host.passenger_member_weapon_eligibility(
                member,
                query.attack_type,
                query.command_source,
            );
            if matches!(
                result,
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
            ) {
                return result;
            }
        }
    }

    // WeaponSet.cpp:741-756 — spawn success enters only for exactly POSSIBLE.
    // SpawnBehavior's aggregation can return AFTER_MOVING, but this gate does
    // not accept it; that original asymmetry is behavior, not a Rust invention.
    if let Some(members) = host.spawn_members() {
        let mut invalid_shot = false;
        let mut aggregate = CanAttackResult::NotPossible;
        for member in members {
            let result = host.spawn_member_weapon_eligibility(
                member,
                query.attack_type,
                query.command_source,
            );
            match result {
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving => {
                    aggregate = result;
                    break;
                }
                CanAttackResult::InvalidShot => invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }
        if aggregate == CanAttackResult::NotPossible && invalid_shot {
            aggregate = CanAttackResult::InvalidShot;
        }
        if aggregate == CanAttackResult::Possible {
            if query.source.immobile
                && query.source.spawns_are_the_weapons
                && ok_result == CanAttackResult::PossibleAfterMoving
            {
                ok_result = CanAttackResult::Possible;
            }
            return ok_result;
        }
    }

    CanAttackResult::InvalidShot
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::DamageType;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Goal,
        Bridge,
        Contact,
        Pitch(WeaponSlotType),
        Damage(WeaponSlotType),
        Passengers,
        PassengerCan(u32),
        PassengerEval(u32),
        Spawns,
        SpawnEval(u32),
    }

    #[derive(Default)]
    struct Host {
        events: Vec<Event>,
        goal: Option<Option<WeaponEligibilityPosition>>,
        bridge: Option<(WeaponEligibilityPosition, WeaponEligibilityPosition)>,
        contact: bool,
        pitch: bool,
        damages: [f32; 3],
        passenger_members: Option<Vec<u32>>,
        passenger_can_attack: bool,
        passenger_results: Vec<CanAttackResult>,
        spawn_members: Option<Vec<u32>>,
        spawn_results: Vec<CanAttackResult>,
    }

    impl WeaponEligibilityHost for Host {
        type MemberId = u32;

        fn enclosing_garrison_goal(&mut self) -> Option<Option<WeaponEligibilityPosition>> {
            self.events.push(Event::Goal);
            self.goal
        }

        fn bridge_attack_points(
            &mut self,
        ) -> Option<(WeaponEligibilityPosition, WeaponEligibilityPosition)> {
            self.events.push(Event::Bridge);
            self.bridge
        }

        fn contact_collision(&mut self) -> bool {
            self.events.push(Event::Contact);
            self.contact
        }

        fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
            self.events.push(Event::Pitch(slot));
            self.pitch
        }

        fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
            self.events.push(Event::Damage(slot));
            self.damages[slot as usize]
        }

        fn passenger_fire_members(&mut self) -> Option<Vec<Self::MemberId>> {
            self.events.push(Event::Passengers);
            self.passenger_members.clone()
        }

        fn passenger_member_can_attack(&mut self, member: Self::MemberId) -> bool {
            self.events.push(Event::PassengerCan(member));
            self.passenger_can_attack
        }

        fn passenger_member_weapon_eligibility(
            &mut self,
            member: Self::MemberId,
            _: AbleToAttackType,
            _: CommandSourceType,
        ) -> CanAttackResult {
            self.events.push(Event::PassengerEval(member));
            self.passenger_results
                .get(member as usize)
                .copied()
                .unwrap_or(CanAttackResult::NotPossible)
        }

        fn spawn_members(&mut self) -> Option<Vec<Self::MemberId>> {
            self.events.push(Event::Spawns);
            self.spawn_members.clone()
        }

        fn spawn_member_weapon_eligibility(
            &mut self,
            member: Self::MemberId,
            _: AbleToAttackType,
            _: CommandSourceType,
        ) -> CanAttackResult {
            self.events.push(Event::SpawnEval(member));
            self.spawn_results
                .get(member as usize)
                .copied()
                .unwrap_or(CanAttackResult::NotPossible)
        }
    }

    fn pos(x: f32, y: f32) -> WeaponEligibilityPosition {
        WeaponEligibilityPosition::new(x, y, 0.0)
    }

    fn weapon(range: f32, damage_type: DamageType) -> Option<WeaponSlotEligibilityFacts> {
        Some(WeaponSlotEligibilityFacts {
            attack_range: range,
            minimum_attack_range: 0.0,
            contact_weapon: false,
            damage_type,
        })
    }

    fn query() -> WeaponEligibilityQuery {
        WeaponEligibilityQuery {
            attack_type: AbleToAttackType::NewTarget,
            command_source: CommandSourceType::FromPlayer,
            victim: Some(WeaponVictimEligibilityFacts {
                anti_mask: VictimAntiMaskFacts::default(),
                position: pos(50.0, 0.0),
                bounding_circle_radius: 0.0,
                bridge: false,
                structure: false,
            }),
            position: pos(50.0, 0.0),
            source: WeaponSourceEligibilityFacts {
                position: pos(0.0, 0.0),
                bounding_circle_radius: 0.0,
                immobile: false,
                spawns_are_the_weapons: false,
                contained: false,
                hero: false,
            },
            weapon_set: WeaponSetEligibilityFacts {
                current_slot: WeaponSlotType::Primary,
                current_weapon_locked: false,
                specific_slot: None,
                total_anti_mask: WeaponAntiMask::GROUND,
                has_damage_weapon: true,
                has_pitch_limit: false,
                weapons: [
                    weapon(100.0, DamageType::Explosion),
                    weapon(1.0, DamageType::Explosion),
                    weapon(1.0, DamageType::Explosion),
                ],
            },
        }
    }

    fn base_host() -> Host {
        Host {
            damages: [10.0, 10.0, 10.0],
            passenger_members: None,
            spawn_members: None,
            ..Host::default()
        }
    }

    #[test]
    fn range_uses_current_weapon_not_secondary_or_tertiary() {
        let mut q = query();
        q.weapon_set.weapons[0] = weapon(10.0, DamageType::Explosion);
        q.weapon_set.weapons[1] = weapon(500.0, DamageType::Explosion);
        q.weapon_set.weapons[2] = weapon(500.0, DamageType::Explosion);
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::PossibleAfterMoving
        );
    }

    #[test]
    fn boundary_radius_and_minimum_range_comparisons_are_sim_owned() {
        let mut q = query();
        q.source.bounding_circle_radius = 10.0;
        q.victim.as_mut().unwrap().bounding_circle_radius = 10.0;
        q.victim.as_mut().unwrap().position = pos(70.0, 0.0);
        q.weapon_set.weapons[0] = weapon(50.0, DamageType::Explosion);
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );

        q.weapon_set.weapons[0].as_mut().unwrap().minimum_attack_range = 51.0;
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::PossibleAfterMoving
        );
    }

    #[test]
    fn immobile_out_of_range_is_invalid_but_mobile_is_after_moving() {
        let mut q = query();
        q.weapon_set.weapons[0] = weapon(10.0, DamageType::Explosion);
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::PossibleAfterMoving
        );

        q.source.immobile = true;
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::InvalidShot
        );
    }

    #[test]
    fn anti_mask_intersection_rejects_before_pitch_or_damage_facts() {
        let mut q = query();
        q.weapon_set.total_anti_mask = WeaponAntiMask::AIRBORNE_VEHICLE;
        q.weapon_set.has_pitch_limit = true;
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::InvalidShot
        );
        assert!(!host.events.iter().any(|event| matches!(
            event,
            Event::Pitch(_) | Event::Damage(_) | Event::Passengers | Event::Spawns
        )));
    }

    #[test]
    fn ground_position_returns_after_total_mask_without_victim_gates() {
        let mut q = query();
        q.victim = None;
        q.weapon_set.has_pitch_limit = true;
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );
        assert!(!host.events.iter().any(|event| matches!(
            event,
            Event::Pitch(_) | Event::Damage(_)
        )));
    }

    #[test]
    fn damage_scan_order_is_descending_and_locked_or_specific_slot_collapses() {
        let mut q = query();
        q.weapon_set.weapons[0] = weapon(100.0, DamageType::Explosion);
        q.weapon_set.weapons[1] = weapon(100.0, DamageType::Explosion);
        q.weapon_set.weapons[2] = weapon(100.0, DamageType::Explosion);
        let mut host = base_host();
        host.damages = [1.0, 2.0, 0.0];
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );
        assert_eq!(
            host.events.iter().filter(|event| matches!(event, Event::Damage(_))).collect::<Vec<_>>(),
            [&Event::Damage(WeaponSlotType::Tertiary), &Event::Damage(WeaponSlotType::Secondary)]
        );

        q.weapon_set.specific_slot = Some(WeaponSlotType::Primary);
        let mut host = base_host();
        evaluate_weapon_eligibility(q, &mut host);
        assert_eq!(
            host.events.iter().filter(|event| matches!(event, Event::Damage(_))).collect::<Vec<_>>(),
            [&Event::Damage(WeaponSlotType::Primary)]
        );
    }

    #[test]
    fn killpilot_hero_primary_is_skipped_only_without_specific_slot() {
        let mut q = query();
        q.source.hero = true;
        for slot in 0..3 {
            q.weapon_set.weapons[slot] = weapon(100.0, DamageType::KillPilot);
        }
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::InvalidShot
        );
        assert!(host.events.iter().any(|event| matches!(event, Event::Damage(WeaponSlotType::Primary))));

        q.weapon_set.specific_slot = Some(WeaponSlotType::Primary);
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );
    }

    #[test]
    fn contact_collision_is_lazy_until_numeric_range_passes() {
        let mut q = query();
        q.victim.as_mut().unwrap().structure = true;
        q.weapon_set.weapons[0].as_mut().unwrap().contact_weapon = true;
        q.weapon_set.weapons[0].as_mut().unwrap().attack_range = 10.0;
        let mut host = base_host();
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::PossibleAfterMoving
        );
        assert!(!host.events.iter().any(|event| matches!(event, Event::Contact)));

        q.weapon_set.weapons[0].as_mut().unwrap().attack_range = 100.0;
        let mut host = base_host();
        host.contact = true;
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );
        assert!(host.events.iter().any(|event| matches!(event, Event::Contact)));
    }

    #[test]
    fn passenger_results_accept_possible_after_moving_in_member_order() {
        let mut q = query();
        q.weapon_set.has_damage_weapon = false;
        let mut host = base_host();
        host.passenger_members = Some(vec![0, 1]);
        host.passenger_can_attack = true;
        host.passenger_results = vec![
            CanAttackResult::InvalidShot,
            CanAttackResult::PossibleAfterMoving,
        ];
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::PossibleAfterMoving
        );
        assert!(host.events.contains(&Event::PassengerEval(0)));
        assert!(host.events.contains(&Event::PassengerEval(1)));
    }

    #[test]
    fn spawn_exact_possible_promotes_immobile_stinger_but_after_moving_does_not_enter() {
        let mut q = query();
        q.weapon_set.has_damage_weapon = false;
        q.weapon_set.weapons[0] = weapon(1.0, DamageType::Explosion);
        q.source.immobile = true;
        q.source.spawns_are_the_weapons = true;
        q.attack_type = AbleToAttackType::TunnelNetworkGuard;
        let mut host = base_host();
        host.spawn_members = Some(vec![0]);
        host.spawn_results = vec![CanAttackResult::Possible];
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::Possible
        );

        let mut host = base_host();
        host.spawn_members = Some(vec![0]);
        host.spawn_results = vec![CanAttackResult::PossibleAfterMoving];
        assert_eq!(
            evaluate_weapon_eligibility(q, &mut host),
            CanAttackResult::InvalidShot
        );
    }

    #[test]
    fn spawn_aggregation_prioritizes_invalid_after_not_possible() {
        assert_eq!(
            aggregate_spawn_weapon_results([
                CanAttackResult::NotPossible,
                CanAttackResult::InvalidShot,
            ]),
            CanAttackResult::InvalidShot
        );
        assert_eq!(
            aggregate_spawn_weapon_results([
                CanAttackResult::InvalidShot,
                CanAttackResult::PossibleAfterMoving,
            ]),
            CanAttackResult::PossibleAfterMoving
        );
    }
}
