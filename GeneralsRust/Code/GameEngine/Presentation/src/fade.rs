//! A drawable samples both endpoints of its opacity ramp, once per logic frame.

use crate::drawable_archive::FadingMode;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawableFade {
    mode: FadingMode,
    elapsed: u32,
    duration: u32,
}

impl Default for DrawableFade {
    fn default() -> Self {
        Self::restore(FadingMode::None, 0, 0)
    }
}

impl DrawableFade {
    /// Restore archived counters verbatim, including completed fades.
    pub fn restore(mode: FadingMode, elapsed: u32, duration: u32) -> Self {
        Self {
            mode,
            elapsed,
            duration,
        }
    }

    pub fn mode(&self) -> FadingMode {
        self.mode
    }

    pub fn elapsed(&self) -> u32 {
        self.elapsed
    }

    pub fn duration(&self) -> u32 {
        self.duration
    }

    pub fn start_in(&mut self, frames: u32) {
        *self = Self::restore(FadingMode::FadingIn, 0, frames.max(1));
    }

    pub fn start_out(&mut self, frames: u32) {
        *self = Self::restore(FadingMode::FadingOut, 0, frames.max(1));
    }

    /// Return the explicit opacity for this frame. An idle ramp leaves it untouched.
    pub fn advance(&mut self) -> Option<f32> {
        let numerator = match self.mode {
            FadingMode::None => return None,
            FadingMode::FadingIn => self.elapsed.min(self.duration),
            FadingMode::FadingOut => self.duration.saturating_sub(self.elapsed),
        };
        if self.elapsed >= self.duration {
            self.mode = FadingMode::None;
        }
        self.elapsed = self.elapsed.saturating_add(1);
        Some(numerator as f32 / self.duration.max(1) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_include_endpoints_and_restart_in_either_direction() {
        let mut fade = DrawableFade::default();
        assert_eq!(fade.advance(), None);
        fade.start_in(2);
        assert_eq!(fade.advance(), Some(0.0));
        assert_eq!(fade.advance(), Some(0.5));
        assert_eq!(fade.advance(), Some(1.0));
        assert_eq!(fade.advance(), None);
        assert_eq!(fade.elapsed(), 3);
        fade.start_out(0);
        assert_eq!(fade.advance(), Some(1.0));
        assert_eq!(fade.advance(), Some(0.0));
        assert_eq!(fade.advance(), None);
    }

    #[test]
    fn restored_ramp_finishes_even_when_elapsed_cannot_increment() {
        let mut fade = DrawableFade::restore(FadingMode::FadingOut, u32::MAX, u32::MAX);
        assert_eq!(fade.advance(), Some(0.0));
        assert_eq!(fade.advance(), None);
    }
}
