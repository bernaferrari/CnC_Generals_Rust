//! Per-match simulation rules that have no C++ counterpart.
//!
//! `Classic` reproduces GeneralsMD movement and contact behaviour exactly:
//! every Rust-only response (passive separation, moving-body sweeps,
//! anticipatory flight avoidance, ramp jumps, hover drift, material traction)
//! returns before touching state. `Enhanced` enables them together so a
//! coherent world never mixes half of one rule set with half of another.
//!
//! Native launches use Ambient by default. Environment sources continue
//! to run, but the units use Classic rules. Only Enhanced contributes its
//! extra state to the logic CRC. All three modes round-trip in native saves.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MotionRules {
    /// Exact original movement and contact behaviour.
    Classic,
    /// Shared physical properties drive contacts, flight and traction.
    #[default]
    Enhanced,
    /// Keep original unit simulation while driving environmental presentation.
    Ambient,
}

impl MotionRules {
    pub fn enhanced(self) -> bool {
        self == MotionRules::Enhanced
    }

    pub fn environment(self) -> bool {
        self != Self::Classic
    }

    /// Match launch policy. Tools constructing an isolated physics world
    /// still choose their own rules. Explicit replay parity takes priority.
    pub fn for_launch(classic: bool, interactive: bool) -> Self {
        if classic {
            Self::Classic
        } else if interactive {
            Self::Enhanced
        } else {
            Self::Ambient
        }
    }

    /// Parse a command-line or options token. Unknown text keeps the default.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "classic" | "original" | "retail" => Some(MotionRules::Classic),
            "ambient" => Some(MotionRules::Ambient),
            "enhanced" | "modern" | "interactive" => Some(MotionRules::Enhanced),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MotionRules::Classic => "Classic",
            MotionRules::Enhanced => "Enhanced",
            MotionRules::Ambient => "Ambient",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip() {
        for rules in [MotionRules::Classic, MotionRules::Ambient, MotionRules::Enhanced] {
            assert_eq!(MotionRules::parse(rules.as_str()), Some(rules));
        }
        assert_eq!(MotionRules::parse("retail"), Some(MotionRules::Classic));
        assert_eq!(MotionRules::parse("??"), None);
        let ambient = MotionRules::for_launch(false, false);
        assert!(ambient.environment() && !ambient.enhanced());
        assert!(MotionRules::for_launch(false, true).enhanced());
        assert!(!MotionRules::for_launch(true, true).environment());
    }
}
