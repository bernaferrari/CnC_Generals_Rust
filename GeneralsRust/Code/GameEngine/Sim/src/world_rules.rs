//! Per-match simulation rules that have no C++ counterpart.
//!
//! `Classic` reproduces GeneralsMD movement and contact behaviour exactly:
//! every Rust-only response (passive separation, moving-body sweeps,
//! anticipatory flight avoidance, ramp jumps, hover drift, material traction)
//! returns before touching state. `Enhanced` enables them together so a
//! coherent world never mixes half of one rule set with half of another.
//!
//! The value is fixed when a match starts, saved with the world, and folded
//! into the logic CRC only when it differs from Classic, so Classic lockstep
//! and replay checksums stay byte-identical to the original.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MotionRules {
    /// Exact original movement and contact behaviour.
    Classic,
    /// Shared physical properties drive contacts, flight and traction.
    #[default]
    Enhanced,
}

impl MotionRules {
    pub fn enhanced(self) -> bool {
        self == MotionRules::Enhanced
    }

    /// Parse a command-line or options token. Unknown text keeps the default.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "classic" | "original" | "retail" => Some(MotionRules::Classic),
            "enhanced" | "modern" => Some(MotionRules::Enhanced),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MotionRules::Classic => "Classic",
            MotionRules::Enhanced => "Enhanced",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip() {
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            assert_eq!(MotionRules::parse(rules.as_str()), Some(rules));
        }
        assert_eq!(MotionRules::parse("retail"), Some(MotionRules::Classic));
        assert_eq!(MotionRules::parse("??"), None);
        assert!(MotionRules::default().enhanced());
    }
}
