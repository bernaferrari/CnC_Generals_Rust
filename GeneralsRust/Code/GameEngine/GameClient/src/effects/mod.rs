//! # Visual Effects Module
//!
//! Comprehensive visual effects system including particle effects, weather,
//! decals, and environmental effects for Command & Conquer Generals Zero Hour.
//!
//! ## Features
//!
//! - High-performance particle systems with GPU acceleration
//! - Weather effects (rain, snow, dust storms)
//! - Ground decals for explosions and impacts
//! - Environmental effects (fire, smoke, sparks)
//! - Lighting effects and dynamic shadows
//! - Performance monitoring and optimization
//!
//! ## Architecture
//!
//! The effects system is built around several main components:
//! - [`ParticleSystem`] - Core particle rendering and simulation
//! - [`WeatherSystem`] - Environmental weather effects
//! - [`DecalManager`] - Ground and surface decals
//! - [`EffectsManager`] - Central coordinator for all visual effects
//!
//! ## Example Usage
//!
//! ```rust,no_run
//! use game_client_rust::effects::{EffectsManager, ParticleSystemDesc, WeatherType};
//!
//! let mut effects_manager = EffectsManager::new();
//! effects_manager.init().unwrap();
//!
//! // Create explosion effect
//! let explosion = ParticleSystemDesc::explosion()
//!     .at_position(100.0, 200.0, 0.0)
//!     .with_scale(2.0);
//! effects_manager.spawn_particle_system(explosion);
//!
//! // Enable weather
//! effects_manager.set_weather(WeatherType::Snow, 0.7);
//!
//! // Update effects in game loop
//! effects_manager.update(delta_time);
//! effects_manager.render();
//! ```

use glam::Vec3;
pub mod debug_draw;
pub mod decals;
pub mod fxlist_integration;
pub mod heat_haze;
pub mod particle_ini_loader;
pub mod particle_manager;
pub mod particle_presets;
pub mod particle_renderer;
pub mod particle_system;
pub mod particle_system_manager;
pub mod particles;
pub mod ray_effect_system;
pub mod ray_effect_registry;
pub mod ray_effects;
pub mod shadow_system;
pub mod tracer_fx;
pub mod weather_complete;
#[cfg(test)]
mod fire_light_tests;

/// Receiving-client ownership for legacy tracer/ray effect bookkeeping.
///
/// C++ has one GameClient per running game and owns both its tracer drawables
/// and `TheRayEffects` subsystem for the life of that client.  Rust FX callbacks
/// can cross the logic/presentation boundary, so the two state bags are shared
/// behind locks while the `Arc` itself remains owned by exactly one GameClient.
/// No process-wide compatibility store is involved.
pub struct TracerRayEffectStores {
    tracers: parking_lot::Mutex<tracer_fx::TracerFxState>,
    rays: parking_lot::Mutex<ray_effect_system::RayFxState>,
}

impl Default for TracerRayEffectStores {
    fn default() -> Self {
        Self {
            tracers: parking_lot::Mutex::new(tracer_fx::TracerFxState::default()),
            rays: parking_lot::Mutex::new(ray_effect_system::RayFxState::default()),
        }
    }
}

impl TracerRayEffectStores {
    pub fn lock_tracers(&self) -> parking_lot::MutexGuard<'_, tracer_fx::TracerFxState> {
        self.tracers.lock()
    }

    pub fn lock_rays(&self) -> parking_lot::MutexGuard<'_, ray_effect_system::RayFxState> {
        self.rays.lock()
    }

    pub fn clear(&self) {
        self.lock_tracers().clear();
        self.lock_rays().init();
    }
}

/// Clear transient effect streams after the owning client's drawables.
/// Light state belongs to the receiving client; its ray effects are reset by
/// the caller through its own `drawables.ray_effects`.
pub(crate) fn clear_live_effects_after_drawables(fx: &mut crate::fx_list::FxClientState) {
    fx.clear_scene_dynamic_lights();
    let _ = fx.drain_display_light_pulses();
}

use std::time::Duration;
use crate::ClientInstant as Instant;
use thiserror::Error;

use crate::display::image::GameImageError;
use crate::system::SubsystemInterface;

// Re-export main types for convenience
pub use decals::{Decal, DecalId, DecalManager, DecalSettings, DecalType, RadiusDecal};

// Generic effects particle types (non-C++ parity, used by EffectsManager for runtime effects)
pub use particles::{Particle as GenericParticle, ParticleEmitter, ParticleForce, ParticleRenderer as GenericParticleRenderer, ParticleStats, ParticleSystem as GenericParticleSystem, ParticleSystemId as GenericParticleSystemId, ParticleType as GenericParticleType};

// C++-parity particle system types (matches C++ ParticleSys.h/.cpp behavior exactly)
// These are the authoritative types used by the game logic and rendering pipeline.
pub use particle_ini_loader::ParticleSystemINIParser;
pub use particle_manager::{
    EmissionVelocity, EmissionVelocityType, EmissionVolume, EmissionVolumeType,
    GameClientRandomVariable, INVALID_PARTICLE_SYSTEM_ID, Keyframe, MAX_KEYFRAMES,
    ObjectId as ParticleObjectId, ParticlePriorityType, ParticleShaderType, ParticleSystemId,
    ParticleSystemManager, ParticleSystemTemplate, ParticleType as CppParticleTypeEnum,
    RGBColorKeyframe, RandomKeyframe, SampleParticleRandomVariable, WindMotion,
    initialize_particle_system_manager,
};
#[cfg(test)]
pub(crate) use particle_manager::{get_particle_system_manager, get_particle_system_manager_mut};

pub use heat_haze::{
    HeatHazeSmudge, HeatHazeVertex, build_heat_haze_quad, heat_haze_triangle_indices,
};
pub use particle_presets::{destruction, environment, explosions, get_preset_by_name, weapons};
pub use particle_renderer::{ParticleRenderStats, ParticleRenderer, ParticleUniforms, ParticleVertex, bake_particle_system_gpu_mesh, particle_type_name_is_smud, system_is_heat_smudge};
pub use particle_system::{Particle, ParticleInfo, ParticleSystem};

pub use ray_effect_system::{
    LiveRayEffect, MAX_RAY_EFFECTS, RayEffectGpuMesh, add_ray_effect,
    bake_ray_effect_gpu_endpoints, bake_ray_effect_gpu_mesh, RayFxState, create_ray_effect_by_template,
    create_ray_effect_by_template_in_state, delete_ray_effect, get_ray_effect_data,
    live_ray_effects, live_ray_effects_in_state, ray_effect_midpoint,
    reset_ray_effects, reset_ray_effects_in_state, update_ray_effects, update_ray_effects_in_state,
};
pub use ray_effects::{RayEffect, RayEffectConfig, RayEffectId, RayEffectManager, RayType};
pub use tracer_fx::{
    LiveTracerDrawable, TracerDrawableSpawn, TracerFxInstance, TracerFxState, TracerGpuMesh,
    TracerGpuVertex, bake_all_tracer_gpu_meshes, bake_tracer_gpu_mesh, build_tracer_transform,
    clear_tracer_fx, create_tracer_fx, live_tracer_drawables, live_tracer_fx,
    spawn_tracer_drawable_like_cpp, spawn_tracer_drawable_like_cpp_in_state, tracer_distance, tracer_expiration_frames,
    tracer_line3d_local_endpoints, tracer_opacity_after_frames, tracer_world_endpoints,
    update_tracer_fx,
};
#[cfg(test)]
pub use tracer_fx::lock_tracer_fx_tests;

pub use shadow_system::{ShadowCaster, ShadowMapResolution, ShadowQuality};
pub use weather_complete::WeatherType;

/// Visual effects errors
#[derive(Error, Debug)]
pub enum EffectsError {
    #[error("Effects system initialization failed: {0}")]
    InitializationError(String),

    #[error("Particle system error: {0}")]
    ParticleError(String),

    #[error("Weather system error: {0}")]
    WeatherError(String),

    #[error("Decal system error: {0}")]
    DecalError(String),

    #[error("Shadow system error: {0}")]
    ShadowError(String),

    #[error("Resource loading error: {0}")]
    ResourceError(#[from] GameImageError),

    #[error("Rendering error: {0}")]
    RenderingError(String),

    #[error("GPU resource error: {0}")]
    GPUError(String),
}

/// Effects quality settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EffectsQuality {
    /// Minimal effects for low-end hardware
    Low,
    /// Balanced effects for mid-range hardware
    #[default]
    Medium,
    /// Full effects for high-end hardware
    High,
    /// Ultra effects with all features enabled
    Ultra,
}

impl EffectsQuality {
    /// Get maximum number of particles for this quality level
    pub fn max_particles(self) -> usize {
        match self {
            EffectsQuality::Low => 500,
            EffectsQuality::Medium => 1500,
            EffectsQuality::High => 3000,
            EffectsQuality::Ultra => 6000,
        }
    }

    /// Check if weather effects are enabled
    pub fn weather_enabled(self) -> bool {
        matches!(
            self,
            EffectsQuality::Medium | EffectsQuality::High | EffectsQuality::Ultra
        )
    }

}

/// Effects configuration
#[derive(Debug, Clone)]
pub struct EffectsConfig {
    /// Quality level
    pub quality: EffectsQuality,

    /// Enable/disable particle effects
    pub particles_enabled: bool,

    /// Enable/disable weather effects
    pub weather_enabled: bool,

    /// Enable/disable decals
    pub decals_enabled: bool,

    /// Maximum number of active particle systems
    pub max_particle_systems: usize,

    /// Maximum lifetime for decals (seconds)
    pub decal_lifetime: f32,

    /// Enable performance monitoring
    pub performance_monitoring: bool,

    /// LOD (Level of Detail) distance thresholds
    pub lod_near_distance: f32,
    pub lod_medium_distance: f32,
    pub lod_far_distance: f32,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        let quality = EffectsQuality::default();

        Self {
            quality,
            particles_enabled: true,
            weather_enabled: quality.weather_enabled(),
            decals_enabled: true,
            max_particle_systems: 50,
            decal_lifetime: 30.0,
            performance_monitoring: true,
            lod_near_distance: 100.0,
            lod_medium_distance: 300.0,
            lod_far_distance: 600.0,
        }
    }
}

/// Level of detail for effects rendering
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectsLOD {
    /// Full detail effects
    High,
    /// Reduced particle count and detail
    Medium,
    /// Minimal effects
    Low,
    /// No effects (too far)
    None,
}

impl EffectsLOD {
    /// Get particle count multiplier for this LOD level
    pub fn particle_multiplier(self) -> f32 {
        match self {
            EffectsLOD::High => 1.0,
            EffectsLOD::Medium => 0.6,
            EffectsLOD::Low => 0.3,
            EffectsLOD::None => 0.0,
        }
    }

    /// Get update frequency multiplier for this LOD level
    pub fn update_multiplier(self) -> f32 {
        match self {
            EffectsLOD::High => 1.0,
            EffectsLOD::Medium => 0.8,
            EffectsLOD::Low => 0.5,
            EffectsLOD::None => 0.0,
        }
    }
}

/// Common effects utility functions
pub mod utils {
    use super::*;

    fn client_real(rng: &mut game_engine::common::random_value::RandomState, lo: f32, hi: f32) -> f32 {
        crate::GameClientRandomValueReal!(rng, lo, hi)
    }

    /// Generate random velocity within a cone
    pub fn random_cone_velocity(
        rng: &mut game_engine::common::random_value::RandomState,
        direction: Vec3,
        angle_radians: f32,
        min_speed: f32,
        max_speed: f32,
    ) -> Vec3 {
        // Generate random direction within cone
        let theta = client_real(rng, 0.0, 2.0 * std::f32::consts::PI);
        let phi = client_real(rng, 0.0, angle_radians);

        // Create rotation matrix to align with desired direction
        let up = if direction.y.abs() < 0.9 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };

        let right = direction.cross(up).normalize();
        let actual_up = right.cross(direction);

        // Generate random direction in cone
        let local_dir = Vec3::new(phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos());

        // Transform to world space
        let world_dir = direction * local_dir.z + right * local_dir.x + actual_up * local_dir.y;

        // Apply random speed
        let speed = client_real(rng, min_speed, max_speed);
        world_dir.normalize() * speed
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_effects_config_defaults() {
        crate::test_support::ensure_ambient_host();
        let config = EffectsConfig::default();

        assert!(config.particles_enabled);
        assert_eq!(config.quality, EffectsQuality::Medium);
        assert_eq!(config.max_particle_systems, 50);
        assert_eq!(config.decal_lifetime, 30.0);
    }

}
