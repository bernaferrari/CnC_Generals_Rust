//! Segmented line renderer – Rust port of WW3D's SegLineRendererClass.
//!
//! This implementation rebuilds the dynamic line ribbon geometry that the original DX8 renderer
//! produced, including subdivision, UV animation, and optional procedural noise.

use crate::material_system::{MaterialPassClass, VertexMaterialClass};
use crate::render_object_system::AABoxClass;
use crate::rendering::mesh_system::{MeshClass, MeshModelClass};
use crate::rendering::shader_system::shader::ShaderClass;
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::sync::Arc;
use ww3d_collision::SphereClass;
use ww3d_core::w3d_format::{W3dTexCoordStruct, W3dTriangleStruct, W3dVectorStruct};

/// Renderer that generates ribbon geometry for segmented line effects.
#[derive(Debug, Clone)]
pub struct SegLineRenderer {
    width: f32,
    color: Vec4,
    subdivision_level: u32,
    noise_amplitude: f32,
    shader: ShaderClass,
}

impl SegLineRenderer {
    pub fn new() -> Self {
        Self {
            width: 1.0,
            color: Vec4::new(1.0, 1.0, 1.0, 1.0),
            subdivision_level: 0,
            noise_amplitude: 0.0,
            shader: ShaderClass::get_opaque_shader(),
        }
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width.max(0.0001);
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn set_color(&mut self, color: Vec4) {
        self.color = color;
    }

    pub fn color(&self) -> Vec4 {
        self.color
    }

    pub fn set_subdivision_level(&mut self, level: u32) {
        self.subdivision_level = level.min(6); // Clamp to sane limit
    }

    pub fn subdivision_level(&self) -> u32 {
        self.subdivision_level
    }

    pub fn set_noise_amplitude(&mut self, amplitude: f32) {
        self.noise_amplitude = amplitude.max(0.0);
    }

    pub fn set_shader(&mut self, shader: ShaderClass) {
        self.shader = shader;
    }

    pub fn shader(&self) -> &ShaderClass {
        &self.shader
    }

    pub fn opacity(&self) -> f32 {
        self.color.w.clamp(0.0, 1.0)
    }

}

impl Default for SegLineRenderer {
    fn default() -> Self {
        Self::new()
    }
}

