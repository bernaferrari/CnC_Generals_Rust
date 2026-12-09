//! Presentation-clock capability for one receiving operation.
//!
//! C++ GameClient owns a clock distinct from GameLogic. A headless operation
//! explicitly disables presentation; an absent capability is an admission error.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientFrameContext {
    Frame(u32),
    NoPresentation,
}

impl ClientFrameContext {
    /// `None` means explicitly disabled presentation, never an unknown clock.
    pub fn presentation_frame(self) -> Option<u32> {
        match self {
            Self::Frame(frame) => Some(frame),
            Self::NoPresentation => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_frame_distinguishes_disabled_from_zero() {
        assert_eq!(ClientFrameContext::NoPresentation.presentation_frame(), None);
        assert_eq!(ClientFrameContext::Frame(0).presentation_frame(), Some(0));
        assert_eq!(ClientFrameContext::Frame(37).presentation_frame(), Some(37));
    }
}
