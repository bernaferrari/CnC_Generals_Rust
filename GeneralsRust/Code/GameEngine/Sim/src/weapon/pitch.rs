//! C++ `Weapon::isWithinTargetPitch` and `GeometryInfo::calcPitches` arithmetic.
//!
//! Hosts own object lookup, weapon-template lookup, contact classification, and
//! geometry storage. This module owns only the deterministic pitch geometry:
//! the small-height-difference waiver, source-center calculation inputs,
//! top/bottom target pitch span, and interval-intersection test.
//!
//! Coordinates are axis-neutral: `ground` is the host horizontal plane and
//! `height` is the host vertical axis. Main supplies `(x, z, y)`; legacy C++
//! would supply `(x, y, z)`.

use generals_game_domain::math::PortableMath as _;
use glam::Vec2;

/// C++ `ACCCEPTABLE_DZ` in `Weapon::isWithinTargetPitch` (Weapon.cpp:2764).
/// The misspelling is retained in the constant name's documentation only.
pub const TARGET_PITCH_ACCEPTABLE_DZ: f32 = 10.0;

/// A position decomposed into the horizontal plane used by geometry pitch
/// arithmetic and its vertical component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponPitchPoint {
    pub ground: Vec2,
    pub height: f32,
}

impl WeaponPitchPoint {
    pub fn new(ground_x: f32, ground_y: f32, height: f32) -> Self {
        Self {
            ground: Vec2::new(ground_x, ground_y),
            height,
        }
    }
}

/// Host-supplied facts for C++ `Weapon::isWithinTargetPitch`.
///
/// `source_center_height` is the exact C++ `getZDeltaToCenterPosition` value.
/// `target_height_above` and `target_height_below` are the exact C++
/// `getMaxHeightAbovePosition` / `getMaxHeightBelowPosition` values. They are
/// not clamped here because C++ does not clamp authored geometry extents in
/// this calculation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponTargetPitchFacts {
    pub source_position: WeaponPitchPoint,
    pub source_center_height: f32,
    pub target_position: WeaponPitchPoint,
    pub target_height_above: f32,
    pub target_height_below: f32,
    pub minimum_pitch: f32,
    pub maximum_pitch: f32,
    pub contact_weapon: bool,
}

/// C++ pitch-limit construction test: limited when either end is inside the
/// full `[-PI, PI]` sphere (Weapon.cpp:1737,1758,1780).
pub fn target_pitch_is_limited(minimum_pitch: f32, maximum_pitch: f32) -> bool {
    minimum_pitch > -std::f32::consts::PI || maximum_pitch < std::f32::consts::PI
}

/// C++ `GeometryInfo::calcPitches` (Geometry.cpp:151-168). The result is
/// `(minimum, maximum)`: target bottom-center first, then target top-center.
///
/// Like C++ `atan2(dz, dxy)`, a zero horizontal displacement keeps the atan2
/// result rather than substituting a host fallback. In particular, a zero dz
/// at zero horizontal distance has pitch zero.
pub fn calc_target_pitches(
    source_position: WeaponPitchPoint,
    source_center_height: f32,
    target_position: WeaponPitchPoint,
    target_height_above: f32,
    target_height_below: f32,
) -> (f32, f32) {
    let horizontal = (target_position.ground - source_position.ground).length();
    let source_center = source_position.height + source_center_height;
    let maximum_dz = (target_position.height + target_height_above) - source_center;
    let minimum_dz = (target_position.height - target_height_below) - source_center;
    (minimum_dz.p_atan2(horizontal), maximum_dz.p_atan2(horizontal))
}

/// Exact C++ interval-intersection test from Weapon.cpp:2771-2774.
pub fn target_pitch_ranges_intersect(
    minimum_target_pitch: f32,
    maximum_target_pitch: f32,
    minimum_weapon_pitch: f32,
    maximum_weapon_pitch: f32,
) -> bool {
    (minimum_target_pitch >= minimum_weapon_pitch && minimum_target_pitch <= maximum_weapon_pitch)
        || (maximum_target_pitch >= minimum_weapon_pitch
            && maximum_target_pitch <= maximum_weapon_pitch)
        || (minimum_target_pitch <= minimum_weapon_pitch
            && maximum_target_pitch >= maximum_weapon_pitch)
}

/// Evaluate C++ `Weapon::isWithinTargetPitch` through the end of its pure
/// geometry decision (Weapon.cpp:2755-2779).
pub fn within_target_pitch(facts: WeaponTargetPitchFacts) -> bool {
    if facts.contact_weapon || !target_pitch_is_limited(facts.minimum_pitch, facts.maximum_pitch) {
        return true;
    }

    if (facts.target_position.height - facts.source_position.height).abs()
        < TARGET_PITCH_ACCEPTABLE_DZ
    {
        return true;
    }

    let (minimum_target_pitch, maximum_target_pitch) = calc_target_pitches(
        facts.source_position,
        facts.source_center_height,
        facts.target_position,
        facts.target_height_above,
        facts.target_height_below,
    );
    target_pitch_ranges_intersect(
        minimum_target_pitch,
        maximum_target_pitch,
        facts.minimum_pitch,
        facts.maximum_pitch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32, height: f32) -> WeaponPitchPoint {
        WeaponPitchPoint::new(x, y, height)
    }

    fn facts(minimum_pitch: f32, maximum_pitch: f32) -> WeaponTargetPitchFacts {
        WeaponTargetPitchFacts {
            source_position: point(0.0, 0.0, 0.0),
            source_center_height: 0.0,
            target_position: point(100.0, 0.0, 0.0),
            target_height_above: 0.0,
            target_height_below: 0.0,
            minimum_pitch,
            maximum_pitch,
            contact_weapon: false,
        }
    }

    #[test]
    fn contact_and_unlimited_pitch_pass_before_geometry() {
        let mut input = facts(-1.0, 1.0);
        input.contact_weapon = true;
        input.target_position.height = 1_000.0;
        assert!(within_target_pitch(input));

        input.contact_weapon = false;
        input.minimum_pitch = -std::f32::consts::PI;
        input.maximum_pitch = std::f32::consts::PI;
        assert!(within_target_pitch(input));
    }

    #[test]
    fn small_position_height_difference_always_passes() {
        let mut input = facts(-1.0, 1.0);
        input.target_position.ground = Vec2::new(1.0, 0.0);
        input.target_position.height = TARGET_PITCH_ACCEPTABLE_DZ - 0.001;
        assert!(within_target_pitch(input));
        input.target_position.height = TARGET_PITCH_ACCEPTABLE_DZ;
        assert!(!within_target_pitch(input));
    }

    #[test]
    fn calc_pitches_uses_target_bottom_then_top_against_source_center() {
        let (minimum, maximum) = calc_target_pitches(
            point(0.0, 0.0, 10.0),
            5.0,
            point(100.0, 0.0, 20.0),
            30.0,
            10.0,
        );
        assert_eq!(minimum, (-5.0f32).p_atan2(100.0));
        assert_eq!(maximum, 35.0f32.p_atan2(100.0));
    }

    #[test]
    fn zero_horizontal_distance_uses_plain_atan2_without_fallback() {
        let (minimum, maximum) =
            calc_target_pitches(point(0.0, 0.0, 0.0), 0.0, point(0.0, 0.0, 10.0), 10.0, 40.0);
        assert_eq!(minimum, -std::f32::consts::FRAC_PI_2);
        assert_eq!(maximum, std::f32::consts::FRAC_PI_2);

        let (zero_min, zero_max) =
            calc_target_pitches(point(0.0, 0.0, 0.0), 0.0, point(0.0, 0.0, 0.0), 0.0, 0.0);
        assert_eq!((zero_min, zero_max), (0.0, 0.0));
    }

    #[test]
    fn weapon_window_intersects_any_part_of_geometry_span() {
        assert!(target_pitch_ranges_intersect(-1.0, 1.0, 0.0, 0.5));
        assert!(target_pitch_ranges_intersect(-1.0, 1.0, -2.0, -0.5));
        assert!(target_pitch_ranges_intersect(-2.0, 2.0, -1.0, 1.0));
        assert!(!target_pitch_ranges_intersect(-1.0, 1.0, 2.0, 3.0));
    }

    #[test]
    fn steep_target_outside_window_is_rejected() {
        let mut input = facts(45f32.to_radians(), 80f32.to_radians());
        input.target_position.height = -80.0;
        assert!(!within_target_pitch(input));

        input.target_position.height = 105.0;
        input.target_height_above = 20.0;
        assert!(within_target_pitch(input));
    }
}
