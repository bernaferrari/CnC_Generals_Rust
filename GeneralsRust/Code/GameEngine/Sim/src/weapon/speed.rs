//! C++ `DumbProjectileBehavior` scale-weapon-speed arithmetic.
//!
//! Hosts own projectile lookup, target-center selection, launch transforms, and
//! flight mutation. This module owns only the center-distance and interpolation
//! arithmetic from `DumbProjectileBehavior::projectileFireAtObjectOrPosition`.

use super::range::minimum_attack_range;

/// Exact `FROM_CENTER_2D` planar distance used by C++ partition queries
/// (PartitionManager.cpp:746-761). No geometry radius is subtracted and the
/// vertical axis is ignored.
pub fn center_distance_2d(source: (f32, f32), target: (f32, f32)) -> f32 {
    let dx = target.0 - source.0;
    let dy = target.1 - source.1;
    (dx * dx + dy * dy).sqrt()
}

/// Host-supplied template and launch facts for C++ ScaleWeaponSpeed.
///
/// `authored_minimum_attack_range` is the raw template `MinimumAttackRange`.
/// It is rationalized here because C++ calls `getMinimumAttackRange()`.
/// `unmodified_attack_range` is intentionally the raw template `AttackRange`
/// because C++ calls `getUnmodifiedAttackRange()` rather than the bonused and
/// quarter-cell-adjusted maximum (DumbProjectileBehavior.cpp:348-355).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSpeedScalingFacts {
    pub weapon_speed: f32,
    pub min_weapon_speed: f32,
    pub scale_weapon_speed: bool,
    pub unmodified_attack_range: f32,
    pub authored_minimum_attack_range: f32,
    pub center_range: f32,
}

/// Exact ScaleWeaponSpeed interpolation (DumbProjectileBehavior.cpp:348-358).
///
/// There is deliberately no zero-span fallback, ratio clamp, or nonnegative
/// speed clamp: C++ evaluates the rational expression exactly as written and
/// otherwise returns the unscaled weapon speed.
pub fn scaled_weapon_speed(facts: WeaponSpeedScalingFacts) -> f32 {
    if facts.scale_weapon_speed {
        let minimum_range = minimum_attack_range(facts.authored_minimum_attack_range);
        let range_ratio = (facts.center_range - minimum_range)
            / (facts.unmodified_attack_range - minimum_range);
        (range_ratio * (facts.weapon_speed - facts.min_weapon_speed)) + facts.min_weapon_speed
    } else {
        facts.weapon_speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(center_range: f32) -> WeaponSpeedScalingFacts {
        WeaponSpeedScalingFacts {
            weapon_speed: 300.0,
            min_weapon_speed: 75.0,
            scale_weapon_speed: true,
            unmodified_attack_range: 375.0,
            authored_minimum_attack_range: 50.0,
            center_range,
        }
    }

    #[test]
    fn center_distance_is_planar_and_not_boundary_shrunk() {
        assert_eq!(center_distance_2d((1.0, 2.0), (4.0, 6.0)), 5.0);
    }

    #[test]
    fn scaling_uses_rationalized_minimum_and_unmodified_maximum() {
        // Authored minimum 50 becomes 47.5; authored maximum remains 375.
        assert_eq!(scaled_weapon_speed(facts(47.5)), 75.0);
        assert_eq!(scaled_weapon_speed(facts(375.0)), 300.0);
        assert_eq!(scaled_weapon_speed(facts(211.25)), 187.5);
    }

    #[test]
    fn scaling_does_not_clamp_ratio_or_speed() {
        assert!(scaled_weapon_speed(facts(0.0)) < 75.0);
        assert!(scaled_weapon_speed(facts(400.0)) > 300.0);
    }

    #[test]
    fn scaling_preserves_ieee_zero_span_result() {
        let mut input = facts(47.5);
        input.unmodified_attack_range = 47.5;
        input.authored_minimum_attack_range = 50.0;
        let speed = scaled_weapon_speed(input);
        assert!(speed.is_nan());
    }

    #[test]
    fn unscaled_weapons_use_weapon_speed() {
        let mut input = facts(10.0);
        input.scale_weapon_speed = false;
        input.weapon_speed = 123.0;
        input.min_weapon_speed = 7.0;
        assert_eq!(scaled_weapon_speed(input), 123.0);
    }
}
