//! ActiveBody ordinary-hit execution and damage-state transition decisions.
//!
//! C++ authority: ActiveBody.cpp:321-515 (attemptDamage admission and amount),
//! ActiveBody.cpp:539-542 (DamageInfo output meaning), ActiveBody.cpp:640-649
//! (death transition), ActiveBody.cpp:1188-1228 (internalChangeHealth ordering),
//! ActiveBody.cpp:81-104 and 184-212 (damage-state classification and rubble
//! effects), ImmortalBody.cpp:31-37 (one-hit-point floor), and
//! HighlanderBody.cpp:30-36 / UndeadBody.cpp:52-72 for the raw pre-armor clamps
//! supplied by hosts before this ordinary ActiveBody core runs.
//!
//! The module owns arithmetic and branch ordering only. Hosts own object lookup,
//! armor-template resolution, model/drawable effects, pathfinding, module
//! callbacks, scoring, onDie, audio, FX, and all mutable object state.

use super::{body::classify_body_damage, BodyDamageType};
use crate::damage::{is_subdual_damage, DamageType};
use game_engine::common::game_common::convert_duration_from_msecs_to_frames;

/// Lazy victim/body facts needed by the special damage-type branches of
/// `ActiveBody::attemptDamage`. Each method is called at the same point as the
/// corresponding object/contain read in C++; in particular, implementors must
/// not precompute moving or garrison facts for damage types that never ask.
pub trait ActiveBodySpecialDamageHostFacts {
    /// `obj->isKindOf(KINDOF_VEHICLE)` at ActiveBody.cpp:369.
    fn kill_pilot_victim_is_vehicle(&mut self) -> bool;
    /// `contain && contain->isRiderChangeContain()` at ActiveBody.cpp:374-375.
    /// This is queried only for a vehicle.
    fn kill_pilot_rider_change_contain(&mut self) -> bool;
    /// `ai->isMoving()` at ActiveBody.cpp:378-380. This is queried only for a
    /// rider-change vehicle; hosts own the concrete AI object and its legacy
    /// non-null invariant.
    fn kill_pilot_rider_change_moving(&mut self) -> bool;
    /// `contain->getContainCount()` at ActiveBody.cpp:431-432. A missing
    /// contain module is represented as zero, which fails the same gate.
    fn kill_garrisoned_contain_count(&mut self) -> usize;
    /// `contain->isGarrisonable()` at ActiveBody.cpp:432, queried only when
    /// the count is nonzero.
    fn kill_garrisoned_is_garrisonable(&mut self) -> bool;
    /// `contain->isImmuneToClearBuildingAttacks()` at ActiveBody.cpp:432,
    /// queried only after the count and garrisonable gates pass.
    fn kill_garrisoned_immune_to_clear_building_attacks(&mut self) -> bool;
    /// Body-owned subdual state read at ActiveBody.cpp:473-478 and 1232-1245.
    fn subdual_body_facts(&mut self) -> SubdualBodyFacts;
}

/// C++ kill-pilot victim classification. Hosts execute evacuation, unmanned
/// state, object death, scoring, team transfer, and academy statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillPilotActionDecision {
    /// Non-vehicles perform no victim action, but the damage type is still
    /// alreadyHandled and suppresses the modifier at ActiveBody.cpp:416-417.
    NoVehicle,
    /// Ordinary vehicles become unmanned and transfer to neutral
    /// (ActiveBody.cpp:399-410).
    UnmanVehicle,
    /// A moving rider-change vehicle is killed outright
    /// (ActiveBody.cpp:380-386).
    KillMovingRiderChangeVehicle,
    /// A stationary rider-change vehicle evacuates and kills its first rider
    /// (ActiveBody.cpp:387-397).
    EvacuateAndKillRider,
}

/// Kill-pilot action plus the vehicle-statistic gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KillPilotDecision {
    pub action: KillPilotActionDecision,
    /// ActiveBody.cpp:412-414 records the neutral-player statistic only when
    /// the victim passed the vehicle gate.
    pub record_vehicle_sniped: bool,
}

/// Garrison-clearing admission decided from the raw DamageInfo amount and the
/// lazy contain gates in ActiveBody.cpp:430-432.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KillGarrisonedDecision {
    /// `REAL_TO_INT_FLOOR(damageInfo->in.m_amount)`. This deliberately uses
    /// the raw input amount, not the armor-adjusted local `amount`.
    pub kills_to_make: i32,
    /// Whether the contain gate admits iteration over occupants at all.
    pub clearing_admitted: bool,
}

/// Occupant-loop decision for ActiveBody.cpp:440-444. The loop-limit test is
/// evaluated before the occupant's effective-death fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GarrisonedOccupantKillAdmission {
    Complete,
    SkipDead,
    Kill,
}

pub fn evaluate_garrisoned_occupant_kill(
    kills_to_make: i32,
    kills_made: i32,
    occupant_effectively_dead: bool,
) -> GarrisonedOccupantKillAdmission {
    if kills_made >= kills_to_make {
        return GarrisonedOccupantKillAdmission::Complete;
    }
    if occupant_effectively_dead {
        return GarrisonedOccupantKillAdmission::SkipDead;
    }
    GarrisonedOccupantKillAdmission::Kill
}

/// Status-damage duration conversion in ActiveBody.cpp:460-464. The armor-
/// adjusted amount is a duration in milliseconds, not hit points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusDamageDecision {
    pub armor_adjusted_amount: f32,
    pub real_frames_to_status_for: f32,
    /// `REAL_TO_INT_CEIL(realFramesToStatusFor)` before it is passed back to
    /// `Object::doStatusDamage` as a Real.
    pub frames_to_status_for: i32,
}

/// Body state consumed by subdual arithmetic. `subdual_damage_cap` is module
/// data; the other two fields are mutable body state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubdualBodyFacts {
    pub subdual_damage_cap: f32,
    pub current_subdual_damage: f32,
    pub maximum_health: f32,
}

/// C++ `canBeSubdued` (ActiveBody.cpp:1242-1245).
pub fn active_body_can_be_subdued(subdual_damage_cap: f32) -> bool {
    subdual_damage_cap > 0.0
}

/// C++ `isSubdued` (ActiveBody.cpp:1292-1295). This is an exact <= comparison
/// against maximum health; it is not cap-relative and has no epsilon.
pub fn active_body_is_subdued(maximum_health: f32, current_subdual_damage: f32) -> bool {
    maximum_health <= current_subdual_damage
}

/// Arithmetic for one accepted subdual hit. Hosts execute the mutation,
/// disabled-state/module notification, and projectile jam effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubdualDamagePlan {
    pub armor_adjusted_amount: f32,
    pub previous_subdual_damage: f32,
    pub new_subdual_damage: f32,
    pub cap_clamped: bool,
    pub was_subdued: bool,
    pub now_subdued: bool,
    pub subdual_state_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SubdualDamageDecision {
    /// ActiveBody.cpp:473-474 returns from attemptDamage before history or FX.
    Immune,
    /// ActiveBody.cpp:476-487 accepts and applies subdual arithmetic.
    Apply(SubdualDamagePlan),
}

pub fn evaluate_subdual_damage(
    armor_adjusted_amount: f32,
    facts: SubdualBodyFacts,
) -> SubdualDamageDecision {
    if !active_body_can_be_subdued(facts.subdual_damage_cap) {
        return SubdualDamageDecision::Immune;
    }
    let was_subdued = active_body_is_subdued(facts.maximum_health, facts.current_subdual_damage);
    let unclamped = facts.current_subdual_damage + armor_adjusted_amount;
    let new_subdual_damage = if unclamped > facts.subdual_damage_cap {
        facts.subdual_damage_cap
    } else {
        unclamped
    };
    let now_subdued = active_body_is_subdued(facts.maximum_health, new_subdual_damage);
    SubdualDamageDecision::Apply(SubdualDamagePlan {
        armor_adjusted_amount,
        previous_subdual_damage: facts.current_subdual_damage,
        new_subdual_damage,
        cap_clamped: new_subdual_damage != unclamped,
        was_subdued,
        now_subdued,
        subdual_state_changed: was_subdued != now_subdued,
    })
}

/// Host-effect instruction selected by the ActiveBody damage-type switch and
/// the following subdual branch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveBodyDamageTypeEffect {
    Ordinary,
    KillPilot(KillPilotDecision),
    KillGarrisoned(KillGarrisonedDecision),
    Status(StatusDamageDecision),
    Subdual(SubdualDamagePlan),
}

/// Damage-type handling flags consumed by the common amount kernel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveBodyDamageTypeContinuation {
    /// C++ `alreadyHandled`: suppresses internalChangeHealth but not the
    /// amount>0/kill history-and-output block.
    pub already_handled: bool,
    /// C++ `allowModifier`: gates m_damageScalar before unresistable logic.
    pub allow_modifier: bool,
    pub effect: ActiveBodyDamageTypeEffect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveBodyDamageTypeDecision {
    /// Non-kill DAMAGE_HEALING delegates to attemptHealing and returns
    /// (ActiveBody.cpp:355-362).
    DelegateToHealing,
    /// The type branch returns from attemptDamage without reaching the common
    /// history/FX tail: kill-flagged healing or immune subdual.
    ReturnNoEffect,
    Continue(ActiveBodyDamageTypeContinuation),
}

fn ordinary_type_continuation() -> ActiveBodyDamageTypeContinuation {
    ActiveBodyDamageTypeContinuation {
        already_handled: false,
        allow_modifier: true,
        effect: ActiveBodyDamageTypeEffect::Ordinary,
    }
}

fn handled_type_continuation(
    effect: ActiveBodyDamageTypeEffect,
) -> ActiveBodyDamageTypeContinuation {
    ActiveBodyDamageTypeContinuation {
        already_handled: true,
        allow_modifier: false,
        effect,
    }
}

/// Evaluate the special-type dispatch in ActiveBody.cpp:353-488. Armor
/// adjustment itself remains a host content lookup and has already happened;
/// all object facts are pulled lazily through `facts` in C++ short-circuit
/// order. The returned effect is a decision only: hosts perform every object,
/// contain, AI, score, audio, death, and status mutation it names.
pub fn evaluate_active_body_damage_type_branch<F>(
    damage_type: DamageType,
    raw_amount: f32,
    armor_adjusted_amount: f32,
    kill: bool,
    facts: &mut F,
) -> ActiveBodyDamageTypeDecision
where
    F: ActiveBodySpecialDamageHostFacts + ?Sized,
{
    match damage_type {
        DamageType::Healing => {
            return if kill {
                ActiveBodyDamageTypeDecision::ReturnNoEffect
            } else {
                ActiveBodyDamageTypeDecision::DelegateToHealing
            };
        }
        DamageType::KillPilot => {
            let action = if !facts.kill_pilot_victim_is_vehicle() {
                KillPilotActionDecision::NoVehicle
            } else if facts.kill_pilot_rider_change_contain() {
                if facts.kill_pilot_rider_change_moving() {
                    KillPilotActionDecision::KillMovingRiderChangeVehicle
                } else {
                    KillPilotActionDecision::EvacuateAndKillRider
                }
            } else {
                KillPilotActionDecision::UnmanVehicle
            };
            return ActiveBodyDamageTypeDecision::Continue(handled_type_continuation(
                ActiveBodyDamageTypeEffect::KillPilot(KillPilotDecision {
                    action,
                    record_vehicle_sniped: action != KillPilotActionDecision::NoVehicle,
                }),
            ));
        }
        DamageType::KillGarrisoned => {
            let kills_to_make = raw_amount.floor() as i32;
            let clearing_admitted = facts.kill_garrisoned_contain_count() > 0
                && facts.kill_garrisoned_is_garrisonable()
                && !facts.kill_garrisoned_immune_to_clear_building_attacks();
            return ActiveBodyDamageTypeDecision::Continue(handled_type_continuation(
                ActiveBodyDamageTypeEffect::KillGarrisoned(KillGarrisonedDecision {
                    kills_to_make,
                    clearing_admitted,
                }),
            ));
        }
        DamageType::Status => {
            let real_frames_to_status_for =
                convert_duration_from_msecs_to_frames(armor_adjusted_amount);
            return ActiveBodyDamageTypeDecision::Continue(handled_type_continuation(
                ActiveBodyDamageTypeEffect::Status(StatusDamageDecision {
                    armor_adjusted_amount,
                    real_frames_to_status_for,
                    frames_to_status_for: real_frames_to_status_for.ceil() as i32,
                }),
            ));
        }
        _ => {}
    }

    if is_subdual_damage(damage_type) {
        return match evaluate_subdual_damage(armor_adjusted_amount, facts.subdual_body_facts()) {
            SubdualDamageDecision::Immune => ActiveBodyDamageTypeDecision::ReturnNoEffect,
            SubdualDamageDecision::Apply(plan) => ActiveBodyDamageTypeDecision::Continue(
                handled_type_continuation(ActiveBodyDamageTypeEffect::Subdual(plan)),
            ),
        };
    }

    ActiveBodyDamageTypeDecision::Continue(ordinary_type_continuation())
}

/// Facts needed by the ordinary health-damaging portion of
/// `ActiveBody::attemptDamage`. `armor_adjusted_amount` is already the result
/// of the object's current ArmorTemplate; resolving that template remains a
/// host content lookup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrdinaryBodyDamageFacts {
    /// Exact C++ `damageType == DAMAGE_UNRESISTABLE` fact. Hosts own their
    /// compatibility enum representation; sim owns how the fact gates scalar.
    pub unresistable: bool,
    pub armor_adjusted_amount: f32,
    pub damage_scalar: f32,
    /// C++ `allowModifier` after the damage-type switch. Special branches
    /// suppress the scalar even for a resistable type.
    pub allow_modifier: bool,
    /// C++ `alreadyHandled`: amount/history output still runs, but
    /// internalChangeHealth is not invoked.
    pub already_handled: bool,
    pub kill: bool,
    pub current_health: f32,
    pub indestructible: bool,
    pub effectively_dead: bool,
}

/// C++ amount/admission decision for the ordinary HP path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrdinaryBodyDamageDecision {
    /// ActiveBody.cpp:329-330 runs before the damage-type switch and armor.
    RejectIndestructible,
    /// ActiveBody.cpp:336-339 rejects damage to an effectively dead object.
    RejectEffectivelyDead,
    /// ActiveBody.cpp:500-501 is false after armor/scalar/kill evaluation.
    NoEffect {
        armor_adjusted_amount: f32,
        scaled_amount: f32,
    },
    /// ActiveBody.cpp:500-515 accepts one ordinary hit.
    Apply(OrdinaryBodyDamagePlan),
}

/// Planned arithmetic for an accepted ordinary hit. `amount` is the
/// post-armor/post-scalar DamageInfo amount before ImmortalBody's later delta
/// floor; `health_delta` is the signed delta passed to internalChangeHealth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrdinaryBodyDamagePlan {
    pub armor_adjusted_amount: f32,
    pub damage_scalar_applied: bool,
    pub scaled_amount: f32,
    pub kill_replaced_amount: bool,
    pub amount: f32,
    /// Whether C++ reaches `internalChangeHealth(-amount)`. Special branches
    /// keep the signed delta visible here but set this flag false.
    pub apply_health_change: bool,
    pub health_delta: f32,
}

/// Evaluate ActiveBody.cpp:329-341, 351, 490-515 for an ordinary HP type.
/// Special type branches (healing, kill-pilot, garrison clearing, status, and
/// subdual) are decided before this function by the type switch and are not
/// collapsed into this ordinary core.
pub fn evaluate_ordinary_body_damage(facts: OrdinaryBodyDamageFacts) -> OrdinaryBodyDamageDecision {
    if facts.indestructible {
        return OrdinaryBodyDamageDecision::RejectIndestructible;
    }
    if facts.effectively_dead {
        return OrdinaryBodyDamageDecision::RejectEffectivelyDead;
    }

    let armor_adjusted_amount = facts.armor_adjusted_amount;
    let damage_scalar_applied = facts.allow_modifier && !facts.unresistable;
    let mut amount = if damage_scalar_applied {
        armor_adjusted_amount * facts.damage_scalar
    } else {
        armor_adjusted_amount
    };
    let scaled_amount = amount;
    let kill_replaced_amount = facts.kill;
    if facts.kill {
        amount = facts.current_health;
    }

    if amount > 0.0 || facts.kill {
        OrdinaryBodyDamageDecision::Apply(OrdinaryBodyDamagePlan {
            armor_adjusted_amount,
            damage_scalar_applied,
            scaled_amount,
            kill_replaced_amount,
            amount,
            apply_health_change: !facts.already_handled,
            health_delta: -amount,
        })
    } else {
        OrdinaryBodyDamageDecision::NoEffect {
            armor_adjusted_amount,
            scaled_amount,
        }
    }
}

/// Inputs to the low-level ActiveBody health transition. Hosts supply the
/// current state rather than re-deriving it because saved/restored bodies can
/// legitimately observe a pre-existing state before this operation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalHealthChangeFacts {
    pub current_health: f32,
    pub maximum_health: f32,
    /// Maximum used only for ratio classification. Main's compatibility
    /// object can carry a separate fallback when its mutable health maximum
    /// is zero; normally this equals `maximum_health`.
    pub classification_maximum_health: f32,
    pub delta: f32,
    /// ImmortalBody's floor (`Some(1.0)`). Ordinary ActiveBody uses `None`.
    pub delta_health_floor: Option<f32>,
    pub current_state: BodyDamageType,
    /// `(unitDamagedThresh, unitReallyDamagedThresh)`. `None` models C++'s
    /// missing-global-data pristine fallback.
    pub damage_thresholds: Option<(f32, f32)>,
    /// Main's host object can retain a destroyed flag while positive-HP slow
    /// death finishes. C++ classifies health only; this explicit host fact is
    /// kept separate so the adapter is visible rather than hidden.
    pub force_rubble: bool,
    pub under_construction: bool,
    pub is_structure: bool,
}

/// Result of ActiveBody::internalChangeHealth through the point where the
/// object is flagged effectively dead. Effects are instructions, not executed
/// side effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalHealthChangeDecision {
    pub previous_health: f32,
    pub requested_delta: f32,
    pub applied_delta: f32,
    pub immortal_floor_clamped: bool,
    pub unclamped_health: f32,
    pub new_health: f32,
    pub old_state: BodyDamageType,
    pub new_state: BodyDamageType,
    pub state_changed: bool,
    /// ActiveBody.cpp:1211-1220: visual evaluation occurs only on a state edge
    /// and is suppressed while OBJECT_STATUS_UNDER_CONSTRUCTION is set.
    pub visual_state_change_admitted: bool,
    /// ActiveBody.cpp:1224-1227. This is written after the visual reaction.
    pub effectively_dead: bool,
    /// The zero/nonzero HP crossing that ActiveBody.cpp:640-649 later uses to
    /// admit scoreTheKill + onDie after ordinary damage bookkeeping.
    pub death_crossing: bool,
    /// ActiveBody.cpp:189-208 runs whenever the recalculated state is rubble
    /// for a structure, not only on the first edge into rubble.
    pub structure_rubble_effects_required: bool,
}

/// Classify health with C++ ActiveBody.cpp:81-104 plus an explicit host
/// destroyed-state override. Missing thresholds use the C++ missing-global
/// pristine fallback before any division occurs.
pub fn evaluate_body_damage_state(
    health: f32,
    maximum_health: f32,
    damage_thresholds: Option<(f32, f32)>,
    force_rubble: bool,
) -> BodyDamageType {
    if force_rubble {
        return BodyDamageType::Rubble;
    }
    match damage_thresholds {
        Some(thresholds) => classify_body_damage(health, maximum_health, thresholds),
        None => BodyDamageType::Pristine,
    }
}

/// Evaluate ActiveBody::internalChangeHealth ordering without mutating host
/// state. The returned visual flag intentionally precedes `effectively_dead`;
/// hosts must execute effects in that order.
pub fn evaluate_internal_health_change(
    facts: InternalHealthChangeFacts,
) -> InternalHealthChangeDecision {
    let previous_health = facts.current_health;
    let applied_delta = match facts.delta_health_floor {
        Some(floor) => facts.delta.max(-facts.current_health + floor),
        None => facts.delta,
    };
    let immortal_floor_clamped = applied_delta != facts.delta;
    let unclamped_health = facts.current_health + applied_delta;
    let mut new_health = unclamped_health;
    if new_health > facts.maximum_health {
        new_health = facts.maximum_health;
    }
    if new_health < 0.0 {
        new_health = 0.0;
    }

    let old_state = facts.current_state;
    let new_state = evaluate_body_damage_state(
        new_health,
        facts.classification_maximum_health,
        facts.damage_thresholds,
        facts.force_rubble,
    );
    let state_changed = new_state != old_state;

    InternalHealthChangeDecision {
        previous_health,
        requested_delta: facts.delta,
        applied_delta,
        immortal_floor_clamped,
        unclamped_health,
        new_health,
        old_state,
        new_state,
        state_changed,
        visual_state_change_admitted: state_changed
            && (!facts.under_construction || facts.force_rubble),
        effectively_dead: new_health <= 0.0,
        death_crossing: new_health <= 0.0 && previous_health > 0.0,
        structure_rubble_effects_required: new_state == BodyDamageType::Rubble
            && facts.is_structure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary_facts(amount: f32) -> OrdinaryBodyDamageFacts {
        OrdinaryBodyDamageFacts {
            unresistable: false,
            armor_adjusted_amount: amount,
            damage_scalar: 1.0,
            allow_modifier: true,
            already_handled: false,
            kill: false,
            current_health: 100.0,
            indestructible: false,
            effectively_dead: false,
        }
    }

    #[test]
    fn ordinary_damage_applies_scalar_except_unresistable() {
        let mut facts = ordinary_facts(40.0);
        facts.damage_scalar = 0.5;
        let OrdinaryBodyDamageDecision::Apply(plan) = evaluate_ordinary_body_damage(facts) else {
            panic!("ordinary hit must apply")
        };
        assert_eq!(plan.scaled_amount, 20.0);
        assert!(plan.damage_scalar_applied);

        facts.unresistable = true;
        let OrdinaryBodyDamageDecision::Apply(plan) = evaluate_ordinary_body_damage(facts) else {
            panic!("unresistable hit must apply")
        };
        assert_eq!(plan.scaled_amount, 40.0);
        assert!(!plan.damage_scalar_applied);
    }

    #[test]
    fn kill_replaces_post_scalar_amount_with_current_health() {
        let mut facts = ordinary_facts(1.0);
        facts.damage_scalar = 0.25;
        facts.kill = true;
        facts.current_health = 77.0;
        let OrdinaryBodyDamageDecision::Apply(plan) = evaluate_ordinary_body_damage(facts) else {
            panic!("kill hit must apply")
        };
        assert!(plan.kill_replaced_amount);
        assert_eq!(plan.amount, 77.0);
        assert_eq!(plan.health_delta, -77.0);
    }

    #[test]
    fn admission_rejects_indestructible_before_dead_and_amount() {
        let mut facts = ordinary_facts(100.0);
        facts.indestructible = true;
        facts.effectively_dead = true;
        assert_eq!(
            evaluate_ordinary_body_damage(facts),
            OrdinaryBodyDamageDecision::RejectIndestructible
        );
        facts.indestructible = false;
        assert_eq!(
            evaluate_ordinary_body_damage(facts),
            OrdinaryBodyDamageDecision::RejectEffectivelyDead
        );
    }

    fn health_facts(delta: f32) -> InternalHealthChangeFacts {
        InternalHealthChangeFacts {
            current_health: 100.0,
            maximum_health: 100.0,
            classification_maximum_health: 100.0,
            delta,
            delta_health_floor: None,
            current_state: BodyDamageType::Pristine,
            damage_thresholds: Some((0.7, 0.3)),
            force_rubble: false,
            under_construction: false,
            is_structure: false,
        }
    }

    #[test]
    fn internal_health_clamps_and_classifies_strict_thresholds() {
        let decision = evaluate_internal_health_change(health_facts(-30.0));
        assert_eq!(decision.new_health, 70.0);
        assert_eq!(decision.new_state, BodyDamageType::Damaged);
        assert!(decision.state_changed);
        assert!(decision.visual_state_change_admitted);
        assert!(!decision.effectively_dead);

        let decision = evaluate_internal_health_change(health_facts(-100.0));
        assert_eq!(decision.new_health, 0.0);
        assert_eq!(decision.new_state, BodyDamageType::Rubble);
        assert!(decision.effectively_dead);
        assert!(decision.death_crossing);
    }

    #[test]
    fn immortal_floor_clamps_delta_before_health_clamp() {
        let mut facts = health_facts(-100.0);
        facts.delta_health_floor = Some(1.0);
        let decision = evaluate_internal_health_change(facts);
        assert_eq!(decision.applied_delta, -99.0);
        assert!(decision.immortal_floor_clamped);
        assert_eq!(decision.new_health, 1.0);
        assert!(!decision.effectively_dead);
        assert!(!decision.death_crossing);
    }

    #[test]
    fn under_construction_suppresses_visual_but_not_state_or_dead_flag() {
        let mut facts = health_facts(-100.0);
        facts.under_construction = true;
        let decision = evaluate_internal_health_change(facts);
        assert!(decision.state_changed);
        assert!(!decision.visual_state_change_admitted);
        assert!(decision.effectively_dead);
        facts.force_rubble = true;
        assert!(evaluate_internal_health_change(facts).visual_state_change_admitted);
    }

    #[test]
    fn structure_rubble_effects_are_required_whenever_state_is_rubble() {
        let mut facts = health_facts(0.0);
        facts.current_health = 0.0;
        facts.current_state = BodyDamageType::Rubble;
        facts.is_structure = true;
        let decision = evaluate_internal_health_change(facts);
        assert!(!decision.state_changed);
        assert!(decision.structure_rubble_effects_required);

        facts.is_structure = false;
        assert!(!evaluate_internal_health_change(facts).structure_rubble_effects_required);
    }

    #[derive(Debug)]
    struct SpecialFacts {
        vehicle: bool,
        rider_change: bool,
        moving: bool,
        contain_count: usize,
        garrisonable: bool,
        immune: bool,
        subdual: SubdualBodyFacts,
        queries: Vec<&'static str>,
    }

    impl Default for SpecialFacts {
        fn default() -> Self {
            Self {
                vehicle: false,
                rider_change: false,
                moving: false,
                contain_count: 0,
                garrisonable: false,
                immune: false,
                subdual: SubdualBodyFacts {
                    subdual_damage_cap: 0.0,
                    current_subdual_damage: 0.0,
                    maximum_health: 100.0,
                },
                queries: Vec::new(),
            }
        }
    }

    impl ActiveBodySpecialDamageHostFacts for SpecialFacts {
        fn kill_pilot_victim_is_vehicle(&mut self) -> bool {
            self.queries.push("vehicle");
            self.vehicle
        }
        fn kill_pilot_rider_change_contain(&mut self) -> bool {
            self.queries.push("rider-change");
            self.rider_change
        }
        fn kill_pilot_rider_change_moving(&mut self) -> bool {
            self.queries.push("moving");
            self.moving
        }
        fn kill_garrisoned_contain_count(&mut self) -> usize {
            self.queries.push("count");
            self.contain_count
        }
        fn kill_garrisoned_is_garrisonable(&mut self) -> bool {
            self.queries.push("garrisonable");
            self.garrisonable
        }
        fn kill_garrisoned_immune_to_clear_building_attacks(&mut self) -> bool {
            self.queries.push("immune");
            self.immune
        }
        fn subdual_body_facts(&mut self) -> SubdualBodyFacts {
            self.queries.push("subdual");
            self.subdual
        }
    }

    fn type_decision(
        damage_type: DamageType,
        facts: &mut SpecialFacts,
    ) -> ActiveBodyDamageTypeDecision {
        evaluate_active_body_damage_type_branch(damage_type, 3.0, 2.0, false, facts)
    }

    #[test]
    fn healing_type_branch_delegates_unless_kill_flagged() {
        let mut facts = SpecialFacts::default();
        assert_eq!(
            type_decision(DamageType::Healing, &mut facts),
            ActiveBodyDamageTypeDecision::DelegateToHealing
        );
        assert_eq!(
            evaluate_active_body_damage_type_branch(
                DamageType::Healing,
                3.0,
                2.0,
                true,
                &mut facts,
            ),
            ActiveBodyDamageTypeDecision::ReturnNoEffect
        );
        assert!(facts.queries.is_empty());
    }

    #[test]
    fn kill_pilot_type_branch_classifies_vehicle_and_rider_change_lazily() {
        let mut facts = SpecialFacts::default();
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillPilot, &mut facts)
        else {
            panic!("kill pilot continues through amount accounting")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillPilot(KillPilotDecision {
                action: KillPilotActionDecision::NoVehicle,
                record_vehicle_sniped: false,
            })
        );
        assert!(cont.already_handled && !cont.allow_modifier);
        assert_eq!(facts.queries, ["vehicle"]);

        let mut facts = SpecialFacts {
            vehicle: true,
            ..SpecialFacts::default()
        };
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillPilot, &mut facts)
        else {
            panic!("kill pilot continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillPilot(KillPilotDecision {
                action: KillPilotActionDecision::UnmanVehicle,
                record_vehicle_sniped: true,
            })
        );
        assert_eq!(facts.queries, ["vehicle", "rider-change"]);

        facts.rider_change = true;
        facts.queries.clear();
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillPilot, &mut facts)
        else {
            panic!("kill pilot continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillPilot(KillPilotDecision {
                action: KillPilotActionDecision::EvacuateAndKillRider,
                record_vehicle_sniped: true,
            })
        );
        assert_eq!(facts.queries, ["vehicle", "rider-change", "moving"]);

        facts.moving = true;
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillPilot, &mut facts)
        else {
            panic!("kill pilot continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillPilot(KillPilotDecision {
                action: KillPilotActionDecision::KillMovingRiderChangeVehicle,
                record_vehicle_sniped: true,
            })
        );
    }

    #[test]
    fn kill_garrisoned_uses_raw_floor_and_cpp_gate_order() {
        let mut facts = SpecialFacts::default();
        let ActiveBodyDamageTypeDecision::Continue(cont) = evaluate_active_body_damage_type_branch(
            DamageType::KillGarrisoned,
            2.75,
            999.0,
            false,
            &mut facts,
        ) else {
            panic!("kill garrisoned continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillGarrisoned(KillGarrisonedDecision {
                kills_to_make: 2,
                clearing_admitted: false,
            })
        );
        assert_eq!(facts.queries, ["count"]);

        facts.contain_count = 3;
        facts.garrisonable = false;
        facts.queries.clear();
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillGarrisoned, &mut facts)
        else {
            panic!("kill garrisoned continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillGarrisoned(KillGarrisonedDecision {
                kills_to_make: 3,
                clearing_admitted: false,
            })
        );
        assert_eq!(facts.queries, ["count", "garrisonable"]);

        facts.garrisonable = true;
        facts.immune = true;
        facts.queries.clear();
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillGarrisoned, &mut facts)
        else {
            panic!("kill garrisoned continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillGarrisoned(KillGarrisonedDecision {
                kills_to_make: 3,
                clearing_admitted: false,
            })
        );
        assert_eq!(facts.queries, ["count", "garrisonable", "immune"]);

        facts.immune = false;
        let ActiveBodyDamageTypeDecision::Continue(cont) =
            type_decision(DamageType::KillGarrisoned, &mut facts)
        else {
            panic!("kill garrisoned continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::KillGarrisoned(KillGarrisonedDecision {
                kills_to_make: 3,
                clearing_admitted: true,
            })
        );

        assert_eq!(
            evaluate_garrisoned_occupant_kill(2, 2, false),
            GarrisonedOccupantKillAdmission::Complete
        );
        assert_eq!(
            evaluate_garrisoned_occupant_kill(2, 1, true),
            GarrisonedOccupantKillAdmission::SkipDead
        );
        assert_eq!(
            evaluate_garrisoned_occupant_kill(2, 1, false),
            GarrisonedOccupantKillAdmission::Kill
        );
    }

    #[test]
    fn status_type_branch_uses_msec_to_logic_frame_ceil() {
        let mut facts = SpecialFacts::default();
        let ActiveBodyDamageTypeDecision::Continue(cont) = evaluate_active_body_damage_type_branch(
            DamageType::Status,
            1000.0,
            1000.0,
            false,
            &mut facts,
        ) else {
            panic!("status continues")
        };
        let ActiveBodyDamageTypeEffect::Status(status) = cont.effect else {
            panic!("status effect")
        };
        assert_eq!(status.frames_to_status_for, 30);
        assert!(cont.already_handled && !cont.allow_modifier);
        assert!(facts.queries.is_empty());
    }

    #[test]
    fn subdual_branch_uses_cap_for_immunity_and_max_health_for_threshold() {
        let mut facts = SpecialFacts::default();
        facts.subdual.subdual_damage_cap = 0.0;
        assert_eq!(
            type_decision(DamageType::SubdualMissile, &mut facts),
            ActiveBodyDamageTypeDecision::ReturnNoEffect
        );
        assert_eq!(facts.queries, ["subdual"]);

        facts.subdual = SubdualBodyFacts {
            subdual_damage_cap: 100.0,
            current_subdual_damage: 75.0,
            maximum_health: 100.0,
        };
        facts.queries.clear();
        let ActiveBodyDamageTypeDecision::Continue(cont) = evaluate_active_body_damage_type_branch(
            DamageType::SubdualVehicle,
            50.0,
            50.0,
            false,
            &mut facts,
        ) else {
            panic!("subdual continues")
        };
        assert_eq!(
            cont.effect,
            ActiveBodyDamageTypeEffect::Subdual(SubdualDamagePlan {
                armor_adjusted_amount: 50.0,
                previous_subdual_damage: 75.0,
                new_subdual_damage: 100.0,
                cap_clamped: true,
                was_subdued: false,
                now_subdued: true,
                subdual_state_changed: true,
            })
        );
        assert!(cont.already_handled && !cont.allow_modifier);
    }

    #[test]
    fn type_continuation_feeds_scalar_and_health_change_flags_to_amount_kernel() {
        let mut facts = ordinary_facts(40.0);
        facts.damage_scalar = 0.5;
        facts.allow_modifier = false;
        facts.already_handled = true;
        let OrdinaryBodyDamageDecision::Apply(plan) = evaluate_ordinary_body_damage(facts) else {
            panic!("special-type amount accounting still applies")
        };
        assert_eq!(plan.scaled_amount, 40.0);
        assert!(!plan.damage_scalar_applied);
        assert!(!plan.apply_health_change);
        assert_eq!(plan.health_delta, -40.0);
    }
}
