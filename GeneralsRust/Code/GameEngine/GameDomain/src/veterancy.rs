//! Veterancy level identity shared across simulation, logic, and presentation.

use std::fmt;

/// Veterancy level (matching C++ VeterancyLevel)
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[repr(i32)]
pub enum VeterancyLevel {
    Rookie = 0,
    Veteran = 1,
    Elite = 2,
    Heroic = 3,
}

impl VeterancyLevel {
    /// C++ INI name for the unpromoted rank.
    #[allow(non_upper_case_globals)]
    pub const Regular: Self = Self::Rookie;

    pub fn saturating_add_levels(self, delta: i32) -> Self {
        let raw = self as i32;
        let min = VeterancyLevel::Rookie as i32;
        let max = VeterancyLevel::Heroic as i32;
        let clamped = (raw + delta).clamp(min, max);
        match clamped {
            0 => VeterancyLevel::Rookie,
            1 => VeterancyLevel::Veteran,
            2 => VeterancyLevel::Elite,
            _ => VeterancyLevel::Heroic,
        }
    }
}

impl fmt::Display for VeterancyLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            VeterancyLevel::Rookie => "Regular",
            VeterancyLevel::Veteran => "Veteran",
            VeterancyLevel::Elite => "Elite",
            VeterancyLevel::Heroic => "Heroic",
        };
        write!(f, "{}", label)
    }
}
