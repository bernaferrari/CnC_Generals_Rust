//! Visual effects: particles, decals, rays and tracers.

pub mod decals;
pub mod heat_haze;
pub mod particle_ini_loader;
pub mod particle_manager;
pub mod particle_renderer;
pub mod particle_system;
pub mod particle_system_manager;
pub mod ray_effect_registry;
pub mod tracer_fx;
#[cfg(test)]
mod fire_light_tests;

pub use decals::DecalRenderItem;

pub use particle_ini_loader::ParticleSystemINIParser;
pub use particle_manager::{
    EmissionVelocity, EmissionVelocityType, EmissionVolume, EmissionVolumeType,
    GameClientRandomVariable, INVALID_PARTICLE_SYSTEM_ID, Keyframe, MAX_KEYFRAMES,
    ObjectId as ParticleObjectId, ParticlePriorityType, ParticleShaderType, ParticleSystemId,
    ParticleSystemManager, ParticleSystemTemplate, ParticleType as CppParticleTypeEnum,
    RGBColorKeyframe, RandomKeyframe, WindMotion,
    initialize_particle_system_manager,
};
#[cfg(test)]
pub(crate) use particle_manager::{get_particle_system_manager, get_particle_system_manager_mut};

pub use heat_haze::{
    HeatHazeSmudge, HeatHazeVertex, build_heat_haze_quad, heat_haze_triangle_indices,
};
pub use particle_renderer::{ParticleRenderStats, ParticleRenderer, ParticleUniforms, ParticleVertex, bake_particle_system_gpu_mesh, particle_type_name_is_smud, system_is_heat_smudge};
pub use particle_system::{Particle, ParticleInfo, ParticleSystem};
