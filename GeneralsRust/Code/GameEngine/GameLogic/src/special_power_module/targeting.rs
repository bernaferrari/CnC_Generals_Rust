//! Targeting System for Special Powers

use super::types::*;
use crate::common::*;

/// Targeting information for special powers
#[derive(Debug, Clone)]
pub struct TargetingInfo {
    /// Target position in world coordinates
    pub position: Coord3D,
    /// Target object ID (if targeting specific object)
    pub target_object: Option<ObjectID>,
    /// Range of the power
    pub range: Real,
    /// Radius of effect
    pub radius: Real,
    /// Whether line of sight is required
    pub requires_los: Bool,
    /// Minimum range (for some powers)
    pub min_range: Real,
    /// Maximum altitude for targeting
    pub max_altitude: Real,
    /// Flags controlling targeting behavior
    pub flags: SpecialPowerFlags,
}

impl TargetingInfo {
    pub fn new(position: Coord3D, range: Real, radius: Real) -> Self {
        Self {
            position,
            target_object: None,
            range,
            radius,
            requires_los: false,
            min_range: 0.0,
            max_altitude: 1000.0,
            flags: SpecialPowerFlags::empty(),
        }
    }
}

/// Target validator for special powers
pub struct TargetValidator;
