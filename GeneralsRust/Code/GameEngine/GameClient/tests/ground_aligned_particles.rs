//! IsGroundAligned systems must lie flat on world-XZ (host is Y-up).
//!
//! C++ PointGroup `Set_Billboard(shouldBillboard())` with `shouldBillboard = !m_isGroundAligned`
//! keeps the ground-axis constant (Z-up world-XY). The live wgpu path must remap that to XZ.

use std::sync::Arc;

use game_client_rust::effects::particle_manager::{
    ParticleSystemManager, ParticleSystemTemplate, ParticleType,
};
use game_client_rust::effects::particle_renderer::bake_particle_system_gpu_mesh;
use game_client_rust::effects::particle_system::{Particle, ParticleInfo};
use glam::Vec3;

