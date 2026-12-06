//! Request-assistance arithmetic shared by weapon owners.

use glam::Vec3;

/// Authored clip budget and slot for AssistedTargetingUpdate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AssistedTargeting {
    /// The signed C++ Int is stored as its bit pattern.
    pub clip_size: u32,
    pub weapon_slot: u8,
}

impl Default for AssistedTargeting {
    fn default() -> Self {
        Self { clip_size: 1, weapon_slot: 0 }
    }
}

/// C++ `Weapon::shouldRequestAssist` truth gate (Weapon.cpp:2477-2478):
/// floating-point nonzero range plus a victim. Signed ranges are not clamped.
pub fn requests_assistance(request_assist_range: f32, victim_exists: bool) -> bool {
    request_assist_range != 0.0 && victim_exists
}

/// C++ `Weapon::processRequestAssistance` center-distance test
/// (Weapon.cpp:2907-2909).
///
/// The original squares the raw authored range, so even a signed negative
/// nonzero range retains a positive radius. It also uses an early-out `>`
/// comparison: NaN distances do not enter that branch and therefore do not
/// reject the candidate. This helper intentionally preserves that comparison
/// polarity instead of rewriting it as `<=`.
pub fn within_request_assist_range(
    requester_center: Vec3,
    assistant_center: Vec3,
    request_assist_range: f32,
) -> bool {
    let dx = assistant_center.x - requester_center.x;
    let dz = assistant_center.z - requester_center.z;
    let dist_sq = dx * dx + dz * dz;
    let request_distance_squared = request_assist_range * request_assist_range;
    if dist_sq > request_distance_squared {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_nonzero_range_squares_like_cpp() {
        let requester = Vec3::ZERO;
        assert!(within_request_assist_range(
            requester,
            Vec3::new(4.0, 0.0, 3.0),
            -5.0
        ));
        assert!(!within_request_assist_range(
            requester,
            Vec3::new(4.0, 0.0, 3.1),
            -5.0
        ));
        assert!(requests_assistance(-5.0, true));
        assert!(!requests_assistance(0.0, true));
        assert!(!requests_assistance(-5.0, false));
    }

    #[test]
    fn comparison_polarity_preserves_cpp_nan_early_out() {
        assert!(within_request_assist_range(
            Vec3::ZERO,
            Vec3::splat(f32::NAN),
            5.0
        ));
    }
}
