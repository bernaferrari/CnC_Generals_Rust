//! Integration with Main Renderer
//!
//! This module provides integration between the particle system and the main WW3D renderer,
//! ensuring proper render order, batching, and efficient GPU usage.

use super::buffer::ParticleBuffer;
use super::emitter::ParticleEmitter;
use super::manager::ParticleSystemManager;
use super::point_group::ParticleInstanceData;
use crate::ParticleSystem;
use glam::{Mat4, Vec3};
use std::cell::RefCell;
use std::sync::Arc;
use std::rc::Rc;
use wgpu::{CommandEncoder, Device, Queue, RenderPass};
use ww3d_collision::SphereClass;

// Note: Particle system integration with scene/camera requires trait-based abstraction
// to avoid circular dependencies (particles -> renderer-3d -> scene -> particles).
// Solution: Define Camera/Scene traits in ww3d-core, implement in respective crates.
// C++ equivalent: Forward declarations and interface segregation

#[derive(Debug, Clone)]
pub struct SceneParticleBuffer {
    pub buffer: Rc<RefCell<ParticleBuffer>>,
    pub blend_mode: BlendMode,
}

#[derive(Debug, Default)]
pub struct SceneClass {
    particle_buffers: Vec<SceneParticleBuffer>,
}

impl SceneClass {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn particle_buffers(&self) -> &[SceneParticleBuffer] {
        &self.particle_buffers
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CameraClass {
    position: Vec3,
}

impl CameraClass {
    pub fn new(position: Vec3) -> Self {
        Self { position }
    }

    pub fn get_position(&self) -> Vec3 {
        self.position
    }

    pub fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }
}

/// Particle blend modes
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlendMode {
    Opaque,
    Alpha,
    Additive,
}

/// Particle render statistics
#[derive(Debug, Clone)]
pub struct ParticleRenderStats {
    pub total_buffers: usize,
    pub total_particles: usize,
    pub opaque_buffers: usize,
    pub transparent_buffers: usize,
    pub additive_buffers: usize,
    pub batches_rendered: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{FrameMode, NewParticle, RenderMode};
    use crate::properties::{
        ParticleBlurTimeProperty, ParticleColorProperty, ParticleFrameProperty,
        ParticleOpacityProperty, ParticleRotationProperty, ParticleSizeProperty,
    };

    #[test]
    fn camera_position_is_stateful() {
        let mut camera = CameraClass::new(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(camera.get_position(), Vec3::new(1.0, 2.0, 3.0));
        camera.set_position(Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(camera.get_position(), Vec3::new(4.0, 5.0, 6.0));
    }
}
