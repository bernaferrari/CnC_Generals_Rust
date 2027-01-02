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
