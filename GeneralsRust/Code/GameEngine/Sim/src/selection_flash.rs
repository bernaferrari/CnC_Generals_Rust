//! C++ `Drawable::flashAsSelected` selection-flash envelope.
//!
//! The envelope counts down once per logic frame; the color clears with the
//! last frame. `None` color is the white default the C++ draw modules use
//! when no explicit house color was supplied.

use serde::{Deserialize, Serialize};

/// Selection-flash envelope state owned by one object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SelectionFlashState {
    /// C++ Drawable selection flash envelope residual (frames remaining).
    #[serde(default)]
    pub remaining: u32,
    /// C++ `flashAsSelected(&myHouseColor)` envelope RGB. `None` is the white
    /// default.
    #[serde(default)]
    pub color: Option<[f32; 3]>,
}

impl SelectionFlashState {
    /// C++ `Drawable::flashAsSelected()` — default white envelope.
    pub fn flash(&mut self, decay_frames: u32) {
        self.remaining = decay_frames;
        self.color = None;
    }

    /// C++ `Drawable::flashAsSelected(&color)` — explicit envelope RGB
    /// (already saturated by the caller).
    pub fn flash_with_color(&mut self, decay_frames: u32, color: [f32; 3]) {
        self.remaining = decay_frames;
        self.color = Some(color);
    }

    /// True while the selection flash envelope residual is active.
    pub fn is_flashing(&self) -> bool {
        self.remaining > 0
    }

    /// Tick the envelope once per logic frame. The color clears exactly with
    /// the last counted frame.
    pub fn tick(&mut self) {
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 {
            self.color = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_arms_default_white_envelope() {
        let mut state = SelectionFlashState::default();
        state.flash(45);
        assert_eq!(state.remaining, 45);
        assert_eq!(state.color, None);
        assert!(state.is_flashing());
    }

    #[test]
    fn flash_with_color_retains_explicit_rgb() {
        let mut state = SelectionFlashState::default();
        state.flash_with_color(45, [0.5, 0.25, 1.0]);
        assert_eq!(state.color, Some([0.5, 0.25, 1.0]));
        state.flash(45);
        assert_eq!(state.color, None, "re-flash without color resets to white");
    }

    #[test]
    fn tick_saturates_and_clears_color_with_last_frame() {
        let mut state = SelectionFlashState::default();
        state.flash_with_color(2, [1.0, 0.0, 0.0]);
        state.tick();
        assert_eq!(state.remaining, 1);
        assert_eq!(state.color, Some([1.0, 0.0, 0.0]));
        state.tick();
        assert_eq!(state.remaining, 0);
        assert_eq!(state.color, None);
        assert!(!state.is_flashing());
        state.tick();
        assert_eq!(state.remaining, 0, "saturating tick never underflows");
    }
}
