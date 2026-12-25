//! Ray Effect System
//!
//! Provides laser beams, particle beams, and other ray-based visual effects.
//! Used for weapon effects like particle cannons, lasers, and energy beams.

use std::collections::HashMap;
use std::time::Duration;
use crate::ClientInstant as Instant;

use super::{EffectsError, EffectsLOD};
use glam::Vec3;

/// Unique identifier for ray effects
pub type RayEffectId = u64;

/// Types of ray effects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RayType {
    /// Solid laser beam
    Laser,
    /// Particle cannon beam with particles
    ParticleBeam,
    /// Lightning effect with branching
    Lightning,
    /// Microwave beam effect
    Microwave,
    /// Generic energy beam
    EnergyBeam,
}

/// Ray beam configuration
#[derive(Debug, Clone)]
pub struct RayEffectConfig {
    /// Type of ray
    pub ray_type: RayType,

    /// Start position
    pub start: Vec3,

    /// End position
    pub end: Vec3,

    /// Primary color (RGBA)
    pub color: [f32; 4],

    /// Secondary color for gradients (RGBA)
    pub color_secondary: Option<[f32; 4]>,

    /// Beam width/thickness
    pub width: f32,

    /// Intensity/brightness
    pub intensity: f32,

    /// Pulse frequency (Hz, 0 = no pulse)
    pub pulse_frequency: f32,

    /// Scroll speed along beam axis
    pub scroll_speed: f32,

    /// Noise/distortion amount
    pub noise_amount: f32,

    /// Number of segments for rendering
    pub segments: u32,

    /// Lifetime (None = infinite)
    pub lifetime: Option<Duration>,

    /// Glow factor
    pub glow: f32,

    /// Fade in duration
    pub fade_in: Duration,

    /// Fade out duration
    pub fade_out: Duration,
}

impl Default for RayEffectConfig {
    fn default() -> Self {
        Self {
            ray_type: RayType::Laser,
            start: Vec3::ZERO,
            end: Vec3::new(0.0, 0.0, 10.0),
            color: [1.0, 0.0, 0.0, 1.0], // Red
            color_secondary: None,
            width: 0.2,
            intensity: 1.0,
            pulse_frequency: 0.0,
            scroll_speed: 0.0,
            noise_amount: 0.0,
            segments: 16,
            lifetime: Some(Duration::from_millis(500)),
            glow: 0.5,
            fade_in: Duration::from_millis(50),
            fade_out: Duration::from_millis(100),
        }
    }
}

impl RayEffectConfig {

    /// Create a laser beam configuration
    pub fn laser() -> Self {
        Self {
            ray_type: RayType::Laser,
            color: [1.0, 0.0, 0.0, 1.0], // Red
            width: 0.15,
            intensity: 1.0,
            pulse_frequency: 0.0,
            scroll_speed: 0.0,
            noise_amount: 0.02,
            segments: 8,
            glow: 0.8,
            ..Default::default()
        }
    }

    /// Create a lightning effect configuration
    pub fn lightning() -> Self {
        Self {
            ray_type: RayType::Lightning,
            color: [0.8, 0.9, 1.0, 1.0], // Blue-white
            color_secondary: Some([0.5, 0.6, 1.0, 0.6]),
            width: 0.3,
            intensity: 2.0,
            pulse_frequency: 60.0,
            scroll_speed: 0.0,
            noise_amount: 0.8,
            segments: 32,
            lifetime: Some(Duration::from_millis(150)),
            glow: 1.5,
            ..Default::default()
        }
    }

    /// Create a microwave beam configuration
    pub fn microwave() -> Self {
        Self {
            ray_type: RayType::Microwave,
            color: [1.0, 0.8, 0.2, 0.7], // Orange-yellow
            width: 0.4,
            intensity: 1.2,
            pulse_frequency: 15.0,
            scroll_speed: 30.0,
            noise_amount: 0.3,
            segments: 20,
            glow: 0.9,
            ..Default::default()
        }
    }

    /// Set start and end positions
    pub fn between(mut self, start: Vec3, end: Vec3) -> Self {
        self.start = start;
        self.end = end;
        self
    }

    /// Set color
    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }

}

/// Ray effect instance
pub struct RayEffect {
    id: RayEffectId,
    config: RayEffectConfig,
    created_at: Instant,
    /// Simulated age advanced by `update(delta_time)` (game time, not wall clock).
    age_secs: f32,
    active: bool,
    current_alpha: f32,
}

impl RayEffect {
    /// Create a new ray effect
    pub fn new(id: RayEffectId, config: RayEffectConfig) -> Self {
        Self {
            id,
            config,
            created_at: Instant::now(),
            age_secs: 0.0,
            active: true,
            current_alpha: 0.0,
        }
    }

    /// Get effect ID
    pub fn id(&self) -> RayEffectId {
        self.id
    }

    /// Check if effect is active
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Get start position
    pub fn start(&self) -> Vec3 {
        self.config.start
    }

    /// Get end position
    pub fn end(&self) -> Vec3 {
        self.config.end
    }

    /// Update effect state
    pub fn update(&mut self, delta_time: f32) {
        self.age_secs = (self.age_secs + delta_time.max(0.0)).max(0.0);
        let elapsed_secs = self.age_secs;

        // Check lifetime (sim time — matches C++ frame-driven FX, not wall Instant)
        if let Some(lifetime) = self.config.lifetime {
            if elapsed_secs > lifetime.as_secs_f32() {
                self.active = false;
                return;
            }
        }

        // Calculate alpha based on fade in/out
        let total_lifetime = self.config.lifetime.unwrap_or(Duration::from_secs(3600));
        let fade_in_secs = self.config.fade_in.as_secs_f32();
        let fade_out_secs = self.config.fade_out.as_secs_f32();
        let total_secs = total_lifetime.as_secs_f32();

        self.current_alpha = if elapsed_secs < fade_in_secs {
            // Fading in
            elapsed_secs / fade_in_secs
        } else if elapsed_secs > total_secs - fade_out_secs {
            // Fading out
            (total_secs - elapsed_secs) / fade_out_secs
        } else {
            // Full intensity
            1.0
        };

        self.current_alpha = self.current_alpha.clamp(0.0, 1.0);
    }

    /// Get current rendering alpha
    pub fn alpha(&self) -> f32 {
        self.current_alpha
    }

    /// Get current color with alpha applied
    pub fn current_color(&self) -> [f32; 4] {
        let mut color = self.config.color;
        color[3] *= self.current_alpha;
        color
    }

    /// Get effect age
    pub fn age(&self) -> Duration {
        Duration::from_secs_f32(self.age_secs.max(0.0))
    }

    /// Get configuration
    pub fn config(&self) -> &RayEffectConfig {
        &self.config
    }

}

/// Ray effect manager
pub struct RayEffectManager {
    effects: HashMap<RayEffectId, RayEffect>,
    next_id: RayEffectId,
    time: f32,
}

impl RayEffectManager {
    /// Create a new ray effect manager
    pub fn new() -> Self {
        Self {
            effects: HashMap::new(),
            next_id: 1,
            time: 0.0,
        }
    }

    /// Spawn a new ray effect
    pub fn spawn(&mut self, config: RayEffectConfig) -> RayEffectId {
        let id = self.next_id;
        self.next_id += 1;

        let effect = RayEffect::new(id, config);
        self.effects.insert(id, effect);

        id
    }

    /// Remove a ray effect
    pub fn remove(&mut self, id: RayEffectId) -> bool {
        self.effects.remove(&id).is_some()
    }

    /// Get ray effect
    pub fn get(&self, id: RayEffectId) -> Option<&RayEffect> {
        self.effects.get(&id)
    }

    /// Get mutable ray effect
    pub fn get_mut(&mut self, id: RayEffectId) -> Option<&mut RayEffect> {
        self.effects.get_mut(&id)
    }

    /// Update all ray effects
    pub fn update(&mut self, delta_time: f32) {
        self.time += delta_time;

        // Update all effects
        for effect in self.effects.values_mut() {
            effect.update(delta_time);
        }

        // Remove inactive effects
        self.effects.retain(|_, effect| effect.is_active());
    }

    /// Get all active effects
    pub fn active_effects(&self) -> impl Iterator<Item = &RayEffect> {
        self.effects.values().filter(|e| e.is_active())
    }

    /// Get current time
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Get number of active effects
    pub fn count(&self) -> usize {
        self.effects.len()
    }

    /// Clear all effects
    pub fn clear(&mut self) {
        self.effects.clear();
    }

}

impl Default for RayEffectManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ray_effect_creation() {
        crate::test_support::ensure_ambient_host();
        let config = RayEffectConfig::laser();
        let effect = RayEffect::new(1, config);

        assert_eq!(effect.id(), 1);
        assert!(effect.is_active());
        assert_eq!(effect.alpha(), 0.0); // Starts at 0 before first update
    }

    #[test]
    fn test_ray_effect_update() {
        crate::test_support::ensure_ambient_host();
        let config = RayEffectConfig::default();
        let mut effect = RayEffect::new(1, config);

        effect.update(0.1);
        assert!(effect.is_active());
        assert!(effect.alpha() > 0.0);
    }

    #[test]
    fn test_ray_effect_lifetime() {
        crate::test_support::ensure_ambient_host();
        let mut config = RayEffectConfig::default();
        config.lifetime = Some(Duration::from_millis(100));
        config.fade_in = Duration::from_millis(10);
        config.fade_out = Duration::from_millis(10);

        let mut effect = RayEffect::new(1, config);

        // Simulate time passing
        for _ in 0..20 {
            effect.update(0.01);
        }

        assert!(!effect.is_active());
    }

}
