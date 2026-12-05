//! C++ `Drawable` terrain-decal runtime state.
//!
//! The simulation object owns the authoritative fade envelope; presentation
//! consumes the same ordered sample that `Drawable::updateDrawable` submits
//! before stepping the fade.

use serde::{Deserialize, Serialize};

/// C++ `TERRAIN_DECAL_NONE` ordinal.
pub const TERRAIN_DECAL_NONE: u8 = 8;

/// Live terrain-decal state owned by one object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainDecalState {
    /// C++ `Drawable` terrain-decal type residual (HordeUpdate rings).
    #[serde(default = "TerrainDecalState::default_type")]
    pub decal_type: u8,
    /// C++ `Drawable::setTerrainDecalSize` residual. The original host keeps
    /// the X extent; Y is accepted by the API but not retained separately.
    #[serde(default)]
    pub size: f32,
    /// C++ `Drawable::setTerrainDecalFadeTarget` target opacity.
    #[serde(default)]
    pub fade_target: f32,
    /// C++ `Drawable::setTerrainDecalFadeTarget` per-client-tick opacity step.
    #[serde(default)]
    pub fade_rate: f32,
    /// C++ `Drawable::m_decalOpacity` residual.
    #[serde(default)]
    pub opacity: f32,
    /// Last opacity delivered to the draw module by the client tick.
    /// Runtime-only like the C++ draw-module submission; it is not save data.
    #[serde(skip)]
    pub draw_opacity: Option<f32>,
}

impl Default for TerrainDecalState {
    fn default() -> Self {
        Self {
            decal_type: TERRAIN_DECAL_NONE,
            size: 0.0,
            fade_target: 0.0,
            fade_rate: 0.0,
            opacity: 0.0,
            draw_opacity: None,
        }
    }
}

impl TerrainDecalState {
    pub(crate) const fn default_type() -> u8 {
        TERRAIN_DECAL_NONE
    }

    /// C++ `Drawable::setTerrainDecal`: type changes invalidate the last
    /// submitted draw sample; repeated writes of the same type do not.
    pub fn set_type(&mut self, decal_type: u8) {
        if self.decal_type == decal_type {
            return;
        }
        self.decal_type = decal_type;
        self.draw_opacity = None;
    }

    /// C++ `Drawable::setTerrainDecalSize` residual.
    pub fn set_size(&mut self, x: f32) {
        self.size = x;
    }

    /// C++ `Drawable::setTerrainDecalFadeTarget`: changing the rate alone is
    /// not enough once the same target has already been reached.
    pub fn set_fade_target(&mut self, target: f32, rate: f32) {
        if self.fade_target != target {
            self.fade_target = target;
            self.fade_rate = rate;
        }
    }

    /// Immediate opacity writes invalidate the previously submitted sample.
    pub fn set_opacity_immediate(&mut self, opacity: f32) {
        self.opacity = opacity;
        self.draw_opacity = None;
    }

    /// Opacity observed by presentation for the current client tick.
    pub fn presentation_opacity(&self) -> f32 {
        self.draw_opacity.unwrap_or(self.opacity)
    }

    /// C++ `Drawable::update` terrain-decal fade step. The draw sample is
    /// captured before integration; reaching zero clears the decal type.
    pub fn tick_fade(&mut self) {
        if self.decal_type == TERRAIN_DECAL_NONE {
            if self.opacity != 0.0 {
                self.set_opacity_immediate(0.0);
            }
            return;
        }
        if self.fade_rate == 0.0 {
            return;
        }
        self.draw_opacity = Some(self.opacity);
        self.opacity += self.fade_rate;
        if self.fade_rate < 0.0 && self.opacity <= 0.0 {
            self.set_opacity_immediate(0.0);
            self.fade_rate = 0.0;
            self.set_type(TERRAIN_DECAL_NONE);
        } else if self.fade_rate > 0.0 && self.opacity >= 1.0 {
            self.set_opacity_immediate(1.0);
            self.fade_rate = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_none_with_zero_opacity() {
        let state = TerrainDecalState::default();
        assert_eq!(state.decal_type, TERRAIN_DECAL_NONE);
        assert_eq!(state.size, 0.0);
        assert_eq!(state.fade_target, 0.0);
        assert_eq!(state.fade_rate, 0.0);
        assert_eq!(state.opacity, 0.0);
        assert_eq!(state.draw_opacity, None);
    }

    #[test]
    fn fade_in_submits_prior_sample_then_clamps() {
        let mut state = TerrainDecalState::default();
        state.set_type(5);
        state.set_opacity_immediate(0.0);
        state.set_fade_target(1.0, 0.5);
        state.tick_fade();
        assert_eq!(state.draw_opacity, Some(0.0));
        assert_eq!(state.presentation_opacity(), 0.0);
        assert_eq!(state.opacity, 0.5);
        state.tick_fade();
        // Legacy ordering: the pre-integration sample is submitted, then the
        // clamp's immediate-opacity write invalidates it, so presentation
        // reads the clamped opacity directly.
        assert_eq!(state.draw_opacity, None);
        assert_eq!(state.opacity, 1.0);
        assert_eq!(state.fade_rate, 0.0);
        assert_eq!(state.presentation_opacity(), 1.0);
    }

    #[test]
    fn fade_out_clears_type_at_zero() {
        let mut state = TerrainDecalState::default();
        state.set_type(5);
        state.set_opacity_immediate(0.4);
        // The legacy guard keys on target *change*: arm 1.0 first so the
        // transition to 0.0 rearms the fade-out rate.
        state.set_fade_target(1.0, 0.5);
        state.set_fade_target(0.0, -0.5);
        assert_eq!(state.fade_rate, -0.5);
        state.tick_fade();
        assert_eq!(state.opacity, 0.0);
        assert_eq!(state.fade_rate, 0.0);
        assert_eq!(state.decal_type, TERRAIN_DECAL_NONE);
        assert_eq!(state.presentation_opacity(), 0.0);
    }

    #[test]
    fn unchanged_target_does_not_rearm_rate() {
        // Legacy guard: writing the same target again leaves the rate
        // untouched, even when the rate differs. The default target is 0.0,
        // so a fresh state cannot arm a fade-out directly.
        let mut state = TerrainDecalState::default();
        state.set_fade_target(0.0, -0.5);
        assert_eq!(state.fade_rate, 0.0);

        state.set_fade_target(1.0, 0.25);
        assert_eq!(state.fade_rate, 0.25);
        state.set_fade_target(1.0, 0.75);
        assert_eq!(state.fade_rate, 0.25);
    }

}
