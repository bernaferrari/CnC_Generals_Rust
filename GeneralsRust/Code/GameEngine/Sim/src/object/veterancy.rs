//! Pure object veterancy/experience arithmetic extracted from the Main hosts.
//!
//! C++ references:
//! - `GameLogic/Object/ExperienceTracker.cpp` — scalar application, point
//!   accumulation, the ordered threshold scan, `gainExpForLevel` target
//!   computation, `setVeterancyLevel` / `setMinVeterancyLevel` XP seeding, and
//!   sink-forwarding multiplication.
//! - `GameLogic/Object/Body/ActiveBody.cpp` `onVeterancyLevelChanged` —
//!   `setMaxHealth(m_maxHealth * (newBonus/oldBonus), PRESERVE_RATIO)`.
//! - `GameLogic/Object/Object.cpp` `onVeterancyLevelChanged` — exclusive
//!   `WEAPONSET_VETERAN/ELITE/HERO` and `WEAPONBONUSCONDITION_VETERAN/ELITE/HERO`
//!   flag matrix, plus the promote-feedback admission predicate.
//!
//! Ownership contract: this module owns pure decisions and arithmetic. Hosts
//! own object mutation, upgrade application, audio/FX/UI feedback, locomotor
//! and weapon-row effects, and save/load typing. Nothing here discovers
//! session state; every fact arrives as a parameter.
//!
//! Numeric note: C++ stores experience as `Int`. Main's object ledger is a
//! host-owned `f32` whose save typing is outside this slice, so these
//! functions are written over `f32` point values. Scalar multiplications still
//! truncate toward zero at the same boundaries where C++ assigns their product
//! to an `Int`.

use super::VeterancyLevel;

/// C++ veterancy `LEVEL_COUNT` (Regular, Veteran, Elite, Heroic).
pub const VETERANCY_LEVEL_COUNT: usize = 4;

/// Zero-based rank index for a veterancy level (Regular = 0).
pub fn level_index(level: VeterancyLevel) -> usize {
    match level {
        VeterancyLevel::Rookie => 0,
        VeterancyLevel::Veteran => 1,
        VeterancyLevel::Elite => 2,
        VeterancyLevel::Heroic => 3,
    }
}

/// Level for a zero-based rank index, saturated at Heroic.
pub fn level_from_index(index: usize) -> VeterancyLevel {
    match index {
        0 => VeterancyLevel::Rookie,
        1 => VeterancyLevel::Veteran,
        2 => VeterancyLevel::Elite,
        _ => VeterancyLevel::Heroic,
    }
}

/// C++ `ThingTemplate::getExperienceRequired(level)` restricted to the values
/// Main's template storage admits: the regular rank requires 0 and the three
/// authored entries seed Veteran/Elite/Heroic.
pub fn experience_required_for_level(level: VeterancyLevel, thresholds: [f32; 3]) -> f32 {
    match level {
        VeterancyLevel::Rookie => 0.0,
        VeterancyLevel::Veteran => thresholds[0],
        VeterancyLevel::Elite => thresholds[1],
        VeterancyLevel::Heroic => thresholds[2],
    }
}

/// C++ `ExperienceTracker::addExperiencePoints` / `setExperienceAndLevel`
/// threshold scan. This is an ordered scan, not a largest-match search:
/// the index advances only while each consecutive threshold is met, so a
/// template with unordered thresholds stops at the first gap.
///
/// ```text
/// levelIndex = 0
/// while (levelIndex + 1) < LEVEL_COUNT
///     && experience >= getExperienceRequired(levelIndex + 1):
///     levelIndex += 1
/// ```
pub fn scan_level_for_experience(experience: f32, thresholds: [f32; 3]) -> VeterancyLevel {
    let required = [
        0.0,
        thresholds[0],
        thresholds[1],
        thresholds[2],
    ];
    let mut level_index = 0usize;
    while level_index + 1 < VETERANCY_LEVEL_COUNT && experience >= required[level_index + 1] {
        level_index += 1;
    }
    level_from_index(level_index)
}

/// C++ `amountToGain = experienceGain; if (canScaleForBonus) amountToGain *= m_experienceScalar`.
///
/// The scalar multiplication is unconditional when scaling is enabled; there
/// is no positivity or finiteness re-test inside the tracker. Both the
/// incoming `experienceGain` parameter and `amountToGain` are `Int` in C++
/// (`ExperienceTracker.cpp:124-148`), so fractional inputs truncate toward
/// zero at the call boundary as well as after scaling.
pub fn scaled_experience_amount(experience_gain: f32, experience_scalar: f32, can_scale: bool) -> f32 {
    let base = experience_gain.trunc();
    if can_scale {
        (base * experience_scalar).trunc()
    } else {
        base
    }
}

/// C++ sink forwarding in `addExperiencePoints` / `setExperienceAndLevel`:
/// the source multiplies by *its own* scalar before the sink re-applies its
/// scaling decision. Forwarding happens before the trainable safety check.
/// Both the incoming parameter and the multiplied value are C++ `Int`,
/// truncating toward zero.
pub fn forwarded_sink_amount(experience_gain: f32, source_scalar: f32) -> f32 {
    (experience_gain.trunc() * source_scalar).trunc()
}

/// Sink-vs-self destination decision. C++ forwards only while the sink object
/// still exists; a dead sink falls through to the source's own accumulation.
pub fn sink_forward_target<T: Copy + PartialEq>(
    recipient: T,
    sink: Option<T>,
    sink_exists: impl Fn(T) -> bool,
) -> Option<T> {
    sink.filter(|sink_id| *sink_id != recipient && sink_exists(*sink_id))
}

/// Result of the C++ accumulation arithmetic, before host mutation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccumulationDecision {
    pub amount_to_gain: f32,
    pub new_experience: f32,
    pub previous_level: VeterancyLevel,
    pub new_level: VeterancyLevel,
}

impl AccumulationDecision {
    pub fn level_changed(self) -> bool {
        self.new_level != self.previous_level
    }
}

/// Pure arithmetic of `ExperienceTracker::addExperiencePoints` after the sink
/// and trainable gates: scale, accumulate, rescan. The scan recomputes from
/// Regular every time, so point loss can demote.
pub fn accumulation_decision(
    current_experience: f32,
    current_level: VeterancyLevel,
    experience_gain: f32,
    experience_scalar: f32,
    can_scale: bool,
    thresholds: [f32; 3],
) -> AccumulationDecision {
    let amount_to_gain = scaled_experience_amount(experience_gain, experience_scalar, can_scale);
    let new_experience = current_experience + amount_to_gain;
    let new_level = scan_level_for_experience(new_experience, thresholds);
    AccumulationDecision {
        amount_to_gain,
        new_experience,
        previous_level: current_level,
        new_level,
    }
}

/// C++ `ExperienceTracker::canGainExpForLevel`: gain whatever fits up to
/// Heroic; only a Heroic object (or `levels_to_gain <= 0`) is blocked.
pub fn can_gain_exp_for_level(current_level: VeterancyLevel, levels_to_gain: i32) -> bool {
    if levels_to_gain <= 0 {
        return false;
    }
    let new_level = ((level_index(current_level) as i32) + levels_to_gain)
        .min(VETERANCY_LEVEL_COUNT as i32 - 1);
    new_level > level_index(current_level) as i32
}

/// C++ `ExperienceTracker::gainExpForLevel` target computation: clamp the
/// requested rank to Heroic, then grant exactly `required(target) - current`
/// points in one addition. Returns `None` when no level can be gained.
///
/// The returned amount may be negative when the object already carries more
/// points than the target threshold; C++ still routes it through
/// `addExperiencePoints`, and the ordered scan leaves the rank unchanged.
pub fn gain_exp_for_level_target(
    current_level: VeterancyLevel,
    current_experience: f32,
    levels_to_gain: i32,
    thresholds: [f32; 3],
) -> Option<(VeterancyLevel, f32)> {
    if !can_gain_exp_for_level(current_level, levels_to_gain) {
        return None;
    }
    let target_index = ((level_index(current_level) as i32) + levels_to_gain)
        .min(VETERANCY_LEVEL_COUNT as i32 - 1) as usize;
    let target = level_from_index(target_index);
    let needed = experience_required_for_level(target, thresholds) - current_experience;
    Some((target, needed))
}

/// C++ `ExperienceTracker::setVeterancyLevel` / `setMinVeterancyLevel` XP
/// seeding: an assigned rank resets the ledger to the template minimum for
/// that level. Returns the seed for `level`, or `None` when the assignment
/// would not change the current level.
pub fn exact_level_assignment(
    current_level: VeterancyLevel,
    level: VeterancyLevel,
    thresholds: [f32; 3],
) -> Option<f32> {
    if current_level == level {
        return None;
    }
    Some(experience_required_for_level(level, thresholds))
}

/// C++ `setMinVeterancyLevel`: never lowers rank; the `<=` comparison is on
/// the enum order itself.
pub fn min_level_assignment(
    current_level: VeterancyLevel,
    minimum_level: VeterancyLevel,
    thresholds: [f32; 3],
) -> Option<f32> {
    if minimum_level <= current_level {
        return None;
    }
    Some(experience_required_for_level(minimum_level, thresholds))
}

/// C++ `TheGlobalData->m_healthBonus[newLevel] / m_healthBonus[oldLevel]`.
/// The table is the receiving session's admitted GameData; indexes beyond
/// Heroic are never consulted for veterancy.
pub fn veterancy_health_bonus_scale(
    health_bonus: &[f32],
    previous_level: VeterancyLevel,
    new_level: VeterancyLevel,
) -> f32 {
    health_bonus[level_index(new_level)] / health_bonus[level_index(previous_level)]
}

/// C++ `ActiveBody::onVeterancyLevelChanged`:
/// `setMaxHealth(m_maxHealth * (newBonus/oldBonus), PRESERVE_RATIO)`.
///
/// The multiplication uses the body's *current* maximum, so other max-health
/// upgrades survive promotion. Returns the new maximum before any host-side
/// clamping policy.
pub fn veterancy_scaled_max_health(
    current_max_health: f32,
    health_bonus: &[f32],
    previous_level: VeterancyLevel,
    new_level: VeterancyLevel,
) -> f32 {
    current_max_health * veterancy_health_bonus_scale(health_bonus, previous_level, new_level)
}

/// Exclusive veterancy flag triple `(veteran, elite, heroic)`.
///
/// C++ `Object::onVeterancyLevelChanged` sets exactly one of
/// `WEAPONSET_VETERAN/ELITE/HERO` and clears the other two; the same triple
/// drives `WEAPONBONUSCONDITION_VETERAN/ELITE/HERO` and the armor-set flags
/// in `ActiveBody`.
pub fn veterancy_level_flags(level: VeterancyLevel) -> (bool, bool, bool) {
    match level {
        VeterancyLevel::Rookie => (false, false, false),
        VeterancyLevel::Veteran => (true, false, false),
        VeterancyLevel::Elite => (false, true, false),
        VeterancyLevel::Heroic => (false, false, true),
    }
}

/// C++ `Object::onVeterancyLevelChanged` stealth gate for the level-gain
/// animation: hidden only for non-locally-controlled stealthed objects that
/// are neither detected nor disguised.
pub fn hide_promote_feedback_for_stealth(
    locally_controlled: bool,
    stealthed: bool,
    detected: bool,
    disguised: bool,
) -> bool {
    !locally_controlled && stealthed && !detected && !disguised
}

/// C++ promote-feedback admission: feedback is requested, the object draws
/// its UI icon, it is not hidden for stealth, not GUI-ignored, and the rank
/// actually increased.
pub fn should_queue_promote_feedback(
    previous_level: VeterancyLevel,
    new_level: VeterancyLevel,
    ignored_in_gui: bool,
    hide_for_stealth: bool,
    draw_icon_ui: bool,
    provide_feedback: bool,
) -> bool {
    provide_feedback
        && draw_icon_ui
        && !hide_for_stealth
        && !ignored_in_gui
        && new_level > previous_level
}

#[cfg(test)]
mod tests {
    use super::*;

    const RETAIL_THRESHOLDS: [f32; 3] = [50.0, 150.0, 300.0];

    #[test]
    fn ordered_scan_matches_cpp_while_loop() {
        assert_eq!(scan_level_for_experience(0.0, RETAIL_THRESHOLDS), VeterancyLevel::Rookie);
        assert_eq!(scan_level_for_experience(49.0, RETAIL_THRESHOLDS), VeterancyLevel::Rookie);
        assert_eq!(scan_level_for_experience(50.0, RETAIL_THRESHOLDS), VeterancyLevel::Veteran);
        assert_eq!(scan_level_for_experience(150.0, RETAIL_THRESHOLDS), VeterancyLevel::Elite);
        assert_eq!(scan_level_for_experience(300.0, RETAIL_THRESHOLDS), VeterancyLevel::Heroic);
        assert_eq!(scan_level_for_experience(10_000.0, RETAIL_THRESHOLDS), VeterancyLevel::Heroic);
    }

    #[test]
    fn ordered_scan_stops_at_first_unmet_threshold() {
        // Unordered template: the C++ while-loop stops at the first gap
        // instead of searching for the largest matching index.
        let unordered = [100.0, 40.0, 30.0];
        assert_eq!(scan_level_for_experience(50.0, unordered), VeterancyLevel::Rookie);
        assert_eq!(scan_level_for_experience(100.0, unordered), VeterancyLevel::Heroic);
    }

    #[test]
    fn negative_experience_rescans_to_regular() {
        assert_eq!(scan_level_for_experience(-5.0, RETAIL_THRESHOLDS), VeterancyLevel::Rookie);
    }

    #[test]
    fn scalar_applies_only_when_scaling_enabled() {
        assert_eq!(scaled_experience_amount(10.0, 2.0, true), 20.0);
        assert_eq!(scaled_experience_amount(10.0, 2.0, false), 10.0);
    }

    #[test]
    fn scalar_products_truncate_like_cpp_int() {
        assert_eq!(scaled_experience_amount(10.0, 1.75, true), 17.0);
        assert_eq!(scaled_experience_amount(-10.0, 1.75, true), -17.0);
        // Unscaled and fractional inputs also truncate at the C++ Int call boundary.
        assert_eq!(scaled_experience_amount(10.9, 1.75, false), 10.0);
        assert_eq!(scaled_experience_amount(-10.9, 1.75, false), -10.0);
        assert_eq!(scaled_experience_amount(10.9, 1.5, true), 15.0);
        assert_eq!(forwarded_sink_amount(10.0, 1.75), 17.0);
        assert_eq!(forwarded_sink_amount(10.9, 1.5), 15.0);
        assert_eq!(forwarded_sink_amount(-10.0, 1.75), -17.0);
    }

    #[test]
    fn accumulation_rescans_from_zero_so_point_loss_demotes() {
        let decision = accumulation_decision(160.0, VeterancyLevel::Elite, -200.0, 1.0, true, RETAIL_THRESHOLDS);
        assert_eq!(decision.new_experience, -40.0);
        assert_eq!(decision.new_level, VeterancyLevel::Rookie);
        assert!(decision.level_changed());
    }

    #[test]
    fn gain_exp_for_level_clamps_to_heroic_and_computes_single_amount() {
        let (target, needed) = gain_exp_for_level_target(VeterancyLevel::Veteran, 60.0, 5, RETAIL_THRESHOLDS).unwrap();
        assert_eq!(target, VeterancyLevel::Heroic);
        assert_eq!(needed, 240.0);
        assert!(gain_exp_for_level_target(VeterancyLevel::Heroic, 500.0, 1, RETAIL_THRESHOLDS).is_none());
        assert!(gain_exp_for_level_target(VeterancyLevel::Rookie, 0.0, 0, RETAIL_THRESHOLDS).is_none());
        assert!(can_gain_exp_for_level(VeterancyLevel::Elite, 2));
        assert!(!can_gain_exp_for_level(VeterancyLevel::Heroic, 1));
    }

    #[test]
    fn exact_and_min_assignments_seed_template_thresholds() {
        assert_eq!(exact_level_assignment(VeterancyLevel::Rookie, VeterancyLevel::Elite, RETAIL_THRESHOLDS), Some(150.0));
        assert_eq!(exact_level_assignment(VeterancyLevel::Veteran, VeterancyLevel::Veteran, RETAIL_THRESHOLDS), None);
        assert_eq!(min_level_assignment(VeterancyLevel::Veteran, VeterancyLevel::Rookie, RETAIL_THRESHOLDS), None);
        assert_eq!(min_level_assignment(VeterancyLevel::Veteran, VeterancyLevel::Heroic, RETAIL_THRESHOLDS), Some(300.0));
    }

    #[test]
    fn health_scale_uses_receiving_table_ratio() {
        let table = [1.0, 1.2, 1.3, 1.5, 1.0, 1.0, 1.0, 1.0];
        let scale = veterancy_health_bonus_scale(&table, VeterancyLevel::Rookie, VeterancyLevel::Veteran);
        assert!((scale - 1.2).abs() < 1e-6);
        let max = veterancy_scaled_max_health(200.0, &table, VeterancyLevel::Rookie, VeterancyLevel::Veteran);
        assert!((max - 240.0).abs() < 1e-4);
    }

    #[test]
    fn level_flags_are_exclusive() {
        assert_eq!(veterancy_level_flags(VeterancyLevel::Rookie), (false, false, false));
        assert_eq!(veterancy_level_flags(VeterancyLevel::Veteran), (true, false, false));
        assert_eq!(veterancy_level_flags(VeterancyLevel::Elite), (false, true, false));
        assert_eq!(veterancy_level_flags(VeterancyLevel::Heroic), (false, false, true));
    }

    #[test]
    fn feedback_predicates_match_cpp_matrix() {
        assert!(hide_promote_feedback_for_stealth(false, true, false, false));
        assert!(!hide_promote_feedback_for_stealth(true, true, false, false));
        assert!(!hide_promote_feedback_for_stealth(false, true, true, false));
        assert!(!hide_promote_feedback_for_stealth(false, true, false, true));
        assert!(should_queue_promote_feedback(
            VeterancyLevel::Rookie,
            VeterancyLevel::Veteran,
            false,
            false,
            true,
            true,
        ));
        assert!(!should_queue_promote_feedback(
            VeterancyLevel::Elite,
            VeterancyLevel::Veteran,
            false,
            false,
            true,
            true,
        ));
    }
}
