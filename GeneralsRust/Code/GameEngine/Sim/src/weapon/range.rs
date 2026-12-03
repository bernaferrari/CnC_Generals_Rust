//! Weapon range arithmetic from C++ `WeaponTemplate`/`Weapon` range queries.
//!
//! Hosts own object positions, geometry, weapon bonus composition, terrain
//! bridge data, and collision queries. This module owns the portable scalar
//! arithmetic those hosts feed into C++ range decisions: the rationalized
//! quarter-cell adjustment, 2D boundary distances, min/max admission, and the
//! bridge abutment choice.
//!
//! C++ anchors: Weapon.cpp:437-462 (`WeaponTemplate::getAttackRange` and
//! `getMinimumAttackRange`), Weapon.cpp:2135-2207 (`Weapon::isWithinAttackRange`),
//! and Weapon.cpp:2211-2238 (`Weapon::isTooClose`). `RATIONALIZE_ATTACK_RANGE`
//! is the compiled behavior in this port.

use crate::pathfinding::PATHFIND_CELL_SIZE_F;

/// One quarter of a pathfind cell, deducted once from authored ranges when
/// `RATIONALIZE_ATTACK_RANGE` is enabled (Weapon.cpp:437-462).
pub const RANGE_UNDERSIZE: f32 = PATHFIND_CELL_SIZE_F * 0.25;

/// C++ `WeaponTemplate::getAttackRange`: apply the RANGE multiplier before
/// deducting one quarter-cell, then clamp at zero (Weapon.cpp:437-451).
///
/// The ordering is observable: this is `(authored * multiplier) - undersize`,
/// never `(authored - undersize) * multiplier`.
pub fn attack_range_with_multiplier(authored_range: f32, range_multiplier: f32) -> f32 {
    (authored_range * range_multiplier - RANGE_UNDERSIZE).max(0.0)
}

/// C++ `WeaponTemplate::getMinimumAttackRange`: deduct one quarter-cell and
/// clamp at zero (Weapon.cpp:454-462).
pub fn minimum_attack_range(authored_minimum_range: f32) -> f32 {
    (authored_minimum_range - RANGE_UNDERSIZE).max(0.0)
}

/// Distance in the host-supplied ground plane after subtracting both boundary
/// radii, clamped at zero. This is the linear form of C++
/// `FROM_BOUNDINGSPHERE_2D` used by the partition distance queries.
///
/// Coordinates are `(ground_x, ground_y)`; hosts convert their native plane at
/// the boundary. Radii are zero for position targets.
pub fn boundary_distance_2d(
    source: (f32, f32),
    source_radius: f32,
    target: (f32, f32),
    target_radius: f32,
) -> f32 {
    let dx = source.0 - target.0;
    let dy = source.1 - target.1;
    let center = (dx * dx + dy * dy).sqrt();
    (center - source_radius - target_radius).max(0.0)
}

/// Squared form of [`boundary_distance_2d`]. Keeping this beside the linear
/// form prevents each host from re-owning the radius subtraction.
pub fn boundary_distance_squared_2d(
    source: (f32, f32),
    source_radius: f32,
    target: (f32, f32),
    target_radius: f32,
) -> f32 {
    let distance = boundary_distance_2d(source, source_radius, target, target_radius);
    distance * distance
}

/// Exact min/max range admission after callers have rationalized both ranges.
///
/// The minimum-range gate is evaluated even when `leech_range` is active: the
/// host-facing Leech Range residual waives only maximum range. This function
/// has no tolerance because it represents the C++ comparison policy.
pub fn within_attack_range_exact(
    distance: f32,
    minimum_range: f32,
    attack_range: f32,
    leech_range: bool,
) -> bool {
    within_attack_range_with_tolerances(
        distance,
        minimum_range,
        attack_range,
        leech_range,
        0.0,
        0.0,
    )
}

/// Min/max admission with explicit host floating-distance tolerances.
///
/// Main's legacy runtime compares linear boundary distances rather than the
/// partition manager's squared distances and uses small tolerances to avoid
/// rejecting mathematically exact boundary hits after a square root. Those
/// tolerances are supplied explicitly by that host; they are not hidden C++
/// behavior. The decision order remains the C++ order: minimum rejection,
/// then Leech Range maximum waiver, then maximum admission.
pub fn within_attack_range_with_tolerances(
    distance: f32,
    minimum_range: f32,
    attack_range: f32,
    leech_range: bool,
    minimum_epsilon: f32,
    maximum_epsilon: f32,
) -> bool {
    if minimum_range > 0.0 && distance + minimum_epsilon < minimum_range {
        return false;
    }
    if leech_range {
        return true;
    }
    distance <= attack_range + maximum_epsilon
}

/// C++ bridge range choice: measure abutment one first and only measure/use
/// abutment two when the first distance is outside maximum range
/// (Weapon.cpp:2161-2171). `attack_range` is the same maximum threshold the
/// caller will use for admission, including any explicit host tolerance.
pub fn bridge_abutment_distance_2d(
    source: (f32, f32),
    source_radius: f32,
    first_abutment: (f32, f32),
    second_abutment: (f32, f32),
    attack_range: f32,
) -> f32 {
    let first = boundary_distance_2d(source, source_radius, first_abutment, 0.0);
    if first <= attack_range {
        first
    } else {
        boundary_distance_2d(source, source_radius, second_abutment, 0.0)
    }
}

/// C++ `Weapon::isGoalPosWithinAttackRange` maximum-range adjustment
/// (Weapon.cpp:2241-2251): even with `RATIONALIZE_ATTACK_RANGE`, the
/// destination goal is undersized by another quarter cell so it does not sit
/// exactly on the firing boundary. The input is the already rationalized
/// `getAttackRange` value.
///
/// C++ squares this signed delta directly. Do not clamp it here: a negative
/// remainder still squares to a positive maximum in the original arithmetic.
pub fn goal_destination_attack_range(rationalized_attack_range: f32) -> f32 {
    rationalized_attack_range - RANGE_UNDERSIZE
}

/// C++ `Weapon::isGoalPosWithinAttackRange` minimum-range adjustment
/// (Weapon.cpp:2268-2274): the already rationalized
/// `getMinimumAttackRange` is oversized by one quarter cell for the same
/// edge-of-range reason.
pub fn goal_destination_minimum_range(rationalized_minimum_range: f32) -> f32 {
    rationalized_minimum_range + RANGE_UNDERSIZE
}

/// Squared-distance form of the C++ goal-destination range predicate
/// (Weapon.cpp:2241-2287). Inputs are boundary distances and the already
/// rationalized weapon ranges. The comparison order is minimum rejection,
/// then maximum admission; Leech Range is handled by callers before this
/// scalar predicate is needed.
pub fn within_goal_destination_attack_range_squared(
    distance_squared: f32,
    rationalized_attack_range: f32,
    rationalized_minimum_range: f32,
) -> bool {
    let maximum = goal_destination_attack_range(rationalized_attack_range);
    let minimum = goal_destination_minimum_range(rationalized_minimum_range);
    if distance_squared < minimum * minimum {
        return false;
    }
    distance_squared <= maximum * maximum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_multiplier_precedes_one_quarter_cell_deduction() {
        assert_eq!(attack_range_with_multiplier(100.0, 2.0), 197.5);
        assert_eq!(attack_range_with_multiplier(5.0, 1.0), 2.5);
        assert_eq!(attack_range_with_multiplier(1.0, 1.0), 0.0);
    }

    #[test]
    fn minimum_range_is_rationalized_once_and_clamped() {
        assert_eq!(minimum_attack_range(10.0), 7.5);
        assert_eq!(minimum_attack_range(2.5), 0.0);
        assert_eq!(minimum_attack_range(0.0), 0.0);
    }

    #[test]
    fn boundary_distance_subtracts_radii_in_ground_plane() {
        assert_eq!(boundary_distance_2d((0.0, 0.0), 2.0, (10.0, 0.0), 3.0), 5.0);
        assert_eq!(boundary_distance_2d((0.0, 0.0), 6.0, (10.0, 0.0), 4.0), 0.0);
        assert_eq!(
            boundary_distance_squared_2d((0.0, 0.0), 2.0, (10.0, 0.0), 3.0),
            25.0
        );
    }

    #[test]
    fn admission_orders_minimum_leech_and_maximum() {
        assert!(!within_attack_range_exact(4.0, 5.0, 100.0, true));
        assert!(within_attack_range_exact(5.0, 5.0, 100.0, false));
        assert!(within_attack_range_exact(101.0, 5.0, 100.0, true));
        assert!(!within_attack_range_exact(101.0, 5.0, 100.0, false));
    }

    #[test]
    fn explicit_tolerances_are_applied_only_where_supplied() {
        assert!(within_attack_range_with_tolerances(
            100.0005, 0.0, 100.0, false, 0.0, 0.001
        ));
        assert!(!within_attack_range_exact(100.0005, 0.0, 100.0, false));
        assert!(within_attack_range_with_tolerances(
            9.99995, 10.0, 100.0, false, 0.0001, 0.0
        ));
        assert!(!within_attack_range_exact(9.99995, 10.0, 100.0, false));
    }

    #[test]
    fn goal_destination_window_applies_second_signed_quarter_cell() {
        assert!(within_goal_destination_attack_range_squared(10.0 * 10.0, 97.5, 7.5));
        assert!(!within_goal_destination_attack_range_squared(9.99 * 9.99, 97.5, 7.5));
        assert!(within_goal_destination_attack_range_squared(95.0 * 95.0, 97.5, 7.5));
        assert!(!within_goal_destination_attack_range_squared(95.01 * 95.01, 97.5, 7.5));
        assert_eq!(goal_destination_attack_range(1.0), -1.5);
        assert!(!within_goal_destination_attack_range_squared(
            1.5 * 1.5,
            1.0,
            0.0
        ));
        assert!(within_goal_destination_attack_range_squared(
            2.5 * 2.5,
            5.0,
            0.0
        ));
    }

    #[test]
    fn bridge_choice_tries_first_abutment_before_second() {
        let source = (0.0, 0.0);
        let first = (10.0, 0.0);
        let second = (100.0, 0.0);
        assert_eq!(
            bridge_abutment_distance_2d(source, 0.0, first, second, 20.0),
            10.0
        );
        assert_eq!(
            bridge_abutment_distance_2d(source, 0.0, first, second, 5.0),
            100.0
        );
    }
}
