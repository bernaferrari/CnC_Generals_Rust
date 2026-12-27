//! Simulation rules are part of a match. The build selects the default for
//! new games. A save or recording supplies its own rules before the first tick.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MotionRules {
    #[cfg_attr(not(feature = "original-rules"), default)]
    Enhanced,
    #[cfg_attr(feature = "original-rules", default)]
    Classic,
}

impl MotionRules {
    #[inline]
    pub fn enhanced(self) -> bool {
        self == Self::Enhanced
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_match_rules_follow_the_build_selection() {
        assert_eq!(MotionRules::default().enhanced(), !cfg!(feature = "original-rules"));
        assert!(MotionRules::Enhanced.enhanced());
        assert!(!MotionRules::Classic.enhanced());
    }
}
