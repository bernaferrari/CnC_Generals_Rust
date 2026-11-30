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
    let damage_scalar_applied = !facts.unresistable;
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
}
