//! All live worlds run interactive physics. Only comparison tests can
//! construct a world with the original movement and contact behavior.
//! The release type has one possible value, so checks fold away.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionRules {
    #[default]
    Enhanced,
    #[cfg(any(test, feature = "test-motion-parity"))]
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
    fn default_world_enables_unit_response() {
        assert!(MotionRules::default().enhanced());
        assert!(!MotionRules::Classic.enhanced());
    }
}
