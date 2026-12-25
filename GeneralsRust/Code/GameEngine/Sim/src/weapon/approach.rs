//! C++ `Weapon::computeApproachTarget` decision arithmetic (Weapon.cpp:1977-2102).
//!
//! The host owns object lookup, geometry reads, weapon bonus composition,
//! terrain clipping, aircraft destination unstacking, pathing, mutation, and
//! effects. This module owns only the deterministic vector arithmetic and the
//! branch order once those host facts are known:
//! minimum-range backup, then close-enough, then contact, then normal standoff.
//!
//! Coordinates are axis-neutral: `ground` is the host's horizontal plane in
//! the host's own axis order, and `height` is the remaining vertical component.
//! Main supplies `(x, z, y)`; legacy GameLogic supplies C++ `(x, y, z)`.

use generals_game_domain::math::PortableMath as _;
use glam::Vec2;

use crate::pathfinding::PATHFIND_CELL_SIZE_F;

/// C++ `FUDGE` for an already-reached approach destination (Weapon.cpp:2061).
pub const APPROACH_CLOSE_ENOUGH_FUDGE: f32 = 0.001;
/// C++ `ATTACK_RANGE_APPROACH_FUDGE` for ordinary non-contact approach
/// positioning (Weapon.cpp:2090).
pub const ATTACK_RANGE_APPROACH_FUDGE: f32 = 0.9;

/// A position decomposed into the horizontal plane used by range arithmetic
/// and its vertical component. Keeping the plane explicit avoids baking either
/// Rust-world XZ or legacy C++ XY axis ownership into the arithmetic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponApproachPoint {
    pub ground: Vec2,
    pub height: f32,
}

impl WeaponApproachPoint {
    pub fn new(ground_x: f32, ground_y: f32, height: f32) -> Self {
        Self {
            ground: Vec2::new(ground_x, ground_y),
            height,
        }
    }

    fn offset(self, direction: Vec2, distance: f32) -> Self {
        Self {
            ground: self.ground + direction * distance,
            height: self.height,
        }
    }
}

/// The target form controls one C++ radius rule: backup standoff adds a target
/// bounding radius only for object targets, never for position targets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeaponApproachTarget {
    Object {
        position: WeaponApproachPoint,
        bounding_radius: f32,
    },
    Position(WeaponApproachPoint),
}

impl WeaponApproachTarget {
    fn position(self) -> WeaponApproachPoint {
        match self {
            Self::Object { position, .. } | Self::Position(position) => position,
        }
    }
}

/// Host-supplied facts consumed by `Weapon::computeApproachTarget`.
///
/// `attack_range` is the already bonus-composed, rationalized C++
/// `getAttackRange(source)`. `minimum_attack_range` is the already
/// rationalized C++ `getMinimumAttackRange()`. `contact_weapon` is classified
/// from the authored unmodified range; none of those composition steps are
/// re-owned here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponApproachFacts {
    pub source_position: WeaponApproachPoint,
    pub source_bounding_radius: f32,
    pub source_orientation: f32,
    pub source_above_terrain: bool,
    pub target: WeaponApproachTarget,
    pub attack_range: f32,
    pub minimum_attack_range: f32,
    pub contact_weapon: bool,
    pub angle_offset: f32,
}

/// Exact branch selected by C++ `Weapon::computeApproachTarget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponApproachBranch {
    MinimumRangeBackup,
    CloseEnough,
    ContactTarget,
    NormalStandoff,
}

/// Deterministic approach decision. `position` excludes host terrain clipping
/// in the backup branch and excludes host aircraft unstacking in the normal
/// branch; both are applied by the owning host at the original call sites.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponApproachEvaluation {
    pub branch: WeaponApproachBranch,
    pub position: WeaponApproachPoint,
    /// Outward boundary vector from the target toward the source. In the
    /// position-target form this is the flipped C++ vector from Weapon.cpp:1990-1994.
    pub outward_vector: Vec2,
    /// Length of `outward_vector`; this is the boundary distance used by the
    /// minimum-range and close-enough gates.
    pub boundary_distance: f32,
}

impl WeaponApproachEvaluation {
    pub fn close_enough(&self) -> bool {
        self.branch == WeaponApproachBranch::CloseEnough
    }
}

/// Vector form of C++ `FROM_BOUNDINGSPHERE_2D`
/// (PartitionManager.cpp:769-819): scale the center vector by the clamped
/// boundary distance / center distance. Overlapping boundaries produce the
/// zero vector, never a negative-distance vector or a synthetic fallback.
pub fn boundary_vector_2d(
    from: WeaponApproachPoint,
    from_radius: f32,
    to: WeaponApproachPoint,
    to_radius: f32,
) -> Vec2 {
    let diff = to.ground - from.ground;
    let actual_distance_squared = diff.length_squared();
    let total_radius = from_radius + to_radius;
    let mut shrink_factor = 1.0;
    if total_radius > 0.0 {
        let actual_distance = actual_distance_squared.sqrt();
        let shrunken_distance = actual_distance - total_radius;
        if shrunken_distance <= 0.0 {
            shrink_factor = 0.0;
        } else {
            shrink_factor = shrunken_distance / actual_distance;
        }
    }
    diff * shrink_factor
}

/// Exact C++ minimum-range backup admission gate (Weapon.cpp:2003-2005).
///
/// There is no host floating-point tolerance here: C++ compares the boundary
/// vector length directly against the already rationalized minimum range, and
/// only enters the branch when that minimum exceeds one pathfind cell.
pub fn minimum_range_backup_required(boundary_distance: f32, minimum_attack_range: f32) -> bool {
    minimum_attack_range > PATHFIND_CELL_SIZE_F && boundary_distance < minimum_attack_range
}

/// C++ backup direction after the boundary vector is deliberately recomputed
/// from object centers (Weapon.cpp:2009-2040). A zero center vector remains
/// zero exactly like `Coord3D::normalize` in BaseType.h:320-330.
pub fn minimum_range_backup_direction(
    source_position: WeaponApproachPoint,
    target_position: WeaponApproachPoint,
    source_orientation: f32,
    source_above_terrain: bool,
    angle_offset: f32,
) -> Vec2 {
    let mut direction = source_position.ground - target_position.ground;
    let length = direction.length();
    if length != 0.0 {
        direction /= length;
    }

    if source_above_terrain {
        // C++ intentionally performs at most one +/- 2π correction, not a
        // fully normalized angle wrap (Weapon.cpp:2024-2028).
        let angle = (-direction.y).p_atan2(-direction.x);
        let mut relative_angle = source_orientation - angle;
        let two_pi = std::f32::consts::TAU;
        if relative_angle > two_pi {
            relative_angle -= two_pi;
        }
        if relative_angle < -two_pi {
            relative_angle += two_pi;
        }
        if relative_angle.abs() < std::f32::consts::FRAC_PI_2 {
            direction = -direction;
        }
    }

    apply_angle_offset(direction, angle_offset)
}

fn apply_angle_offset(mut direction: Vec2, angle_offset: f32) -> Vec2 {
    if angle_offset != 0.0 {
        let angle = direction.y.p_atan2(direction.x) + angle_offset;
        direction.x = angle.p_cos();
        direction.y = angle.p_sin();
    }
    direction
}

/// Position form of the minimum-range backup branch (Weapon.cpp:2042-2055).
/// Bounding radii are added here, unlike the normal branch, because C++ is
/// converting the center-line direction back into a boundary standoff. The
/// target radius is present only for object targets.
pub fn minimum_range_backup_position(
    source_position: WeaponApproachPoint,
    source_bounding_radius: f32,
    source_orientation: f32,
    source_above_terrain: bool,
    target: WeaponApproachTarget,
    attack_range: f32,
    minimum_attack_range: f32,
    angle_offset: f32,
) -> WeaponApproachPoint {
    let target_position = target.position();
    let direction = minimum_range_backup_direction(
        source_position,
        target_position,
        source_orientation,
        source_above_terrain,
        angle_offset,
    );
    let target_radius = match target {
        WeaponApproachTarget::Object {
            bounding_radius, ..
        } => bounding_radius,
        WeaponApproachTarget::Position(_) => 0.0,
    };
    let standoff =
        (attack_range + minimum_attack_range) * 0.5 + target_radius + source_bounding_radius;
    target_position.offset(direction, standoff)
}

/// Evaluate C++ `Weapon::computeApproachTarget` through the point where host
/// side effects begin. The branch order is load-bearing and must not be
/// rearranged: backup wins even over close/contact, close-enough wins over
/// contact, and aircraft unstacking exists only in the normal branch in C++.
pub fn evaluate_weapon_approach(facts: WeaponApproachFacts) -> WeaponApproachEvaluation {
    let target_position = facts.target.position();
    let outward_vector = match facts.target {
        WeaponApproachTarget::Object {
            position,
            bounding_radius,
        } => boundary_vector_2d(
            position,
            bounding_radius,
            facts.source_position,
            facts.source_bounding_radius,
        ),
        WeaponApproachTarget::Position(position) => -boundary_vector_2d(
            facts.source_position,
            facts.source_bounding_radius,
            position,
            0.0,
        ),
    };
    let boundary_distance = outward_vector.length();

    if minimum_range_backup_required(boundary_distance, facts.minimum_attack_range) {
        return WeaponApproachEvaluation {
            branch: WeaponApproachBranch::MinimumRangeBackup,
            position: minimum_range_backup_position(
                facts.source_position,
                facts.source_bounding_radius,
                facts.source_orientation,
                facts.source_above_terrain,
                facts.target,
                facts.attack_range,
                facts.minimum_attack_range,
                facts.angle_offset,
            ),
            outward_vector,
            boundary_distance,
        };
    }

    if boundary_distance < APPROACH_CLOSE_ENOUGH_FUDGE {
        return WeaponApproachEvaluation {
            branch: WeaponApproachBranch::CloseEnough,
            position: facts.source_position,
            outward_vector,
            boundary_distance,
        };
    }

    if facts.contact_weapon {
        return WeaponApproachEvaluation {
            branch: WeaponApproachBranch::ContactTarget,
            position: target_position,
            outward_vector,
            boundary_distance,
        };
    }

    let mut direction = outward_vector / boundary_distance;
    direction = apply_angle_offset(direction, facts.angle_offset);
    let standoff = facts.attack_range * ATTACK_RANGE_APPROACH_FUDGE;
    WeaponApproachEvaluation {
        branch: WeaponApproachBranch::NormalStandoff,
        position: target_position.offset(direction, standoff),
        outward_vector,
        boundary_distance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32) -> WeaponApproachPoint {
        WeaponApproachPoint::new(x, y, 0.0)
    }

    fn facts(
        source: WeaponApproachPoint,
        target: WeaponApproachTarget,
        attack_range: f32,
        minimum_range: f32,
        contact: bool,
    ) -> WeaponApproachFacts {
        WeaponApproachFacts {
            source_position: source,
            source_bounding_radius: 0.0,
            source_orientation: 0.0,
            source_above_terrain: false,
            target,
            attack_range,
            minimum_attack_range: minimum_range,
            contact_weapon: contact,
            angle_offset: 0.0,
        }
    }

    fn object_target(position: WeaponApproachPoint, radius: f32) -> WeaponApproachTarget {
        WeaponApproachTarget::Object {
            position,
            bounding_radius: radius,
        }
    }

    #[test]
    fn outward_vector_points_from_target_toward_source_for_objects_and_positions() {
        let source = point(0.0, 0.0);
        let target = point(100.0, 0.0);
        for target_form in [
            object_target(target, 0.0),
            WeaponApproachTarget::Position(target),
        ] {
            let evaluation = evaluate_weapon_approach(facts(source, target_form, 40.0, 0.0, false));
            assert_eq!(evaluation.branch, WeaponApproachBranch::NormalStandoff);
            assert_eq!(evaluation.position.ground, Vec2::new(64.0, 0.0));
            assert!(evaluation.outward_vector.x < 0.0);
        }
    }

    #[test]
    fn normal_standoff_uses_ninety_percent_without_adding_bounding_radii() {
        let mut input = facts(
            point(0.0, 0.0),
            object_target(point(100.0, 0.0), 7.0),
            40.0,
            0.0,
            false,
        );
        input.source_bounding_radius = 5.0;
        let evaluation = evaluate_weapon_approach(input);
        assert_eq!(evaluation.branch, WeaponApproachBranch::NormalStandoff);
        assert_eq!(evaluation.position.ground, Vec2::new(64.0, 0.0));
    }

    #[test]
    fn minimum_backup_precedes_close_enough_and_contact() {
        let mut input = facts(
            point(1.0, 0.0),
            object_target(point(0.0, 0.0), 3.0),
            100.0,
            40.0,
            true,
        );
        input.source_bounding_radius = 2.0;
        let evaluation = evaluate_weapon_approach(input);
        assert_eq!(evaluation.branch, WeaponApproachBranch::MinimumRangeBackup);
        assert_eq!(evaluation.position.ground, Vec2::new(75.0, 0.0));
    }

    #[test]
    fn minimum_backup_gate_requires_more_than_one_pathfind_cell() {
        let minimum_at_cell = PATHFIND_CELL_SIZE_F;
        let evaluation = evaluate_weapon_approach(facts(
            point(1.0, 0.0),
            object_target(point(0.0, 0.0), 0.0),
            100.0,
            minimum_at_cell,
            false,
        ));
        assert_ne!(evaluation.branch, WeaponApproachBranch::MinimumRangeBackup);
    }

    #[test]
    fn close_enough_precedes_contact() {
        let evaluation = evaluate_weapon_approach(facts(
            point(1.0, 0.0),
            object_target(point(0.0, 0.0), 5.0),
            5.0,
            0.0,
            true,
        ));
        assert_eq!(evaluation.branch, WeaponApproachBranch::CloseEnough);
        assert_eq!(evaluation.position, point(1.0, 0.0));
        assert!(evaluation.close_enough());
    }

    #[test]
    fn contact_returns_the_target_position_after_close_enough() {
        let evaluation = evaluate_weapon_approach(facts(
            point(30.0, 0.0),
            object_target(point(0.0, 4.0), 0.0),
            5.0,
            0.0,
            true,
        ));
        assert_eq!(evaluation.branch, WeaponApproachBranch::ContactTarget);
        assert_eq!(evaluation.position, point(0.0, 4.0));
    }

    #[test]
    fn position_backup_adds_source_radius_but_no_target_radius() {
        let mut input = facts(
            point(10.0, 0.0),
            WeaponApproachTarget::Position(point(0.0, 0.0)),
            100.0,
            40.0,
            false,
        );
        input.source_bounding_radius = 2.0;
        let evaluation = evaluate_weapon_approach(input);
        assert_eq!(evaluation.branch, WeaponApproachBranch::MinimumRangeBackup);
        assert_eq!(evaluation.position.ground, Vec2::new(72.0, 0.0));
    }

    #[test]
    fn backup_airborne_flip_uses_the_exact_ninety_degree_rule() {
        let mut input = facts(
            point(10.0, 1.0),
            object_target(point(0.0, 0.0), 0.0),
            100.0,
            40.0,
            false,
        );
        let length = (10.0f32 * 10.0 + 1.0).sqrt();
        let outward = Vec2::new(10.0 / length, 1.0 / length);
        let reverse_angle = (-outward.y).p_atan2(-outward.x);
        input.source_above_terrain = true;
        input.source_orientation = reverse_angle;
        let flipped = evaluate_weapon_approach(input);
        assert!((flipped.position.ground + outward * 70.0).length() < 1e-4);

        input.source_orientation = reverse_angle + std::f32::consts::PI;
        let unflipped = evaluate_weapon_approach(input);
        assert!((unflipped.position.ground - outward * 70.0).length() < 1e-4);
    }

    #[test]
    fn angle_offset_rotates_backup_and_normal_directions() {
        let mut backup = facts(
            point(10.0, 0.0),
            object_target(point(0.0, 0.0), 0.0),
            100.0,
            40.0,
            false,
        );
        backup.angle_offset = std::f32::consts::FRAC_PI_2;
        let backup = evaluate_weapon_approach(backup);
        assert!((backup.position.ground.x).abs() < 1e-5);
        assert!((backup.position.ground.y - 70.0).abs() < 1e-5);

        let mut normal = facts(
            point(0.0, 0.0),
            object_target(point(100.0, 0.0), 0.0),
            40.0,
            0.0,
            false,
        );
        normal.angle_offset = std::f32::consts::FRAC_PI_2;
        let normal = evaluate_weapon_approach(normal);
        assert!((normal.position.ground.x - 100.0).abs() < 1e-5);
        assert!((normal.position.ground.y + 36.0).abs() < 1e-5);
    }

    #[test]
    fn zero_center_backup_direction_stays_zero_without_a_fallback() {
        let evaluation = evaluate_weapon_approach(facts(
            point(0.0, 0.0),
            object_target(point(0.0, 0.0), 0.0),
            100.0,
            40.0,
            false,
        ));
        assert_eq!(evaluation.branch, WeaponApproachBranch::MinimumRangeBackup);
        assert_eq!(evaluation.position.ground, Vec2::ZERO);
    }
}
