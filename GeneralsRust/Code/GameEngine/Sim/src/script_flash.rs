//! C++ `Drawable` script flash residual (`m_flashCount` / `m_flashColor`).
//!
//! Script `NAMED/TEAM FLASH` actions write the packed envelope directly; the
//! draw modules consume it on the client tick. This is distinct from the
//! `flashAsSelected` envelope in `selection_flash`.

use serde::{Deserialize, Serialize};

/// C++ `DRAWABLE_FRAMES_PER_FLASH` divisor applied to the 30fps frame count.
pub const DRAWABLE_FRAMES_PER_FLASH: i32 = 15;

/// Script flash state owned by one object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptFlashState {
    /// C++ `Drawable::m_flashCount` flash repetition counter.
    #[serde(default)]
    pub count: i32,
    /// C++ `Drawable::m_flashColor` packed RGB (`RGBColor::getAsInt`).
    #[serde(default)]
    pub color: u32,
}

impl ScriptFlashState {
    /// C++ team/named script flash: `seconds` scale at 30 logic fps and divide
    /// by the frames-per-flash envelope. The signed count is written even when
    /// the duration is nonpositive (a zero/negative write clears or leaves a
    /// nonpositive count exactly as the original assignment did).
    pub fn set_flash(&mut self, seconds: i32, color: u32) {
        let frames = 30i32.saturating_mul(seconds);
        self.count = frames / DRAWABLE_FRAMES_PER_FLASH;
        self.color = color;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_duration_scales_at_30fps_per_flash() {
        let mut state = ScriptFlashState::default();
        state.set_flash(2, 0x00FF_FFFF);
        assert_eq!(state.count, 4, "2s * 30fps / 15 frames-per-flash");
        assert_eq!(state.color, 0x00FF_FFFF);
    }

    #[test]
    fn nonpositive_duration_still_writes_signed_count() {
        let mut state = ScriptFlashState::default();
        state.set_flash(2, 0x00FF_FFFF);
        state.set_flash(0, 0x00FF_FFFF);
        assert_eq!(state.count, 0);
        assert_eq!(state.color, 0x00FF_FFFF);
    }

    #[test]
    fn multiplication_saturates_instead_of_overflowing() {
        let mut state = ScriptFlashState::default();
        state.set_flash(i32::MAX, 1);
        assert_eq!(state.count, i32::MAX / DRAWABLE_FRAMES_PER_FLASH);
    }
}
