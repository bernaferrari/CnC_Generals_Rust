//! Mesh Material Description
//!
//! This module handles material descriptions for meshes, including
//! vertex materials, textures, and UV coordinates per polygon/vertex.

use crate::*;
use glam::{Vec2, Vec3};
use std::hash::Hash;
use std::rc::Rc;

/// Vertex material class
#[derive(Debug, Clone)]
pub struct VertexMaterial {
    pub name: String,
    pub diffuse_color: Vec3,
    pub specular_color: Vec3,
    pub emissive_color: Vec3,
    pub shininess: f32,
    pub opacity: f32,
    pub diffuse_texture: Option<Rc<Texture>>,
    pub normal_texture: Option<Rc<Texture>>,
    pub specular_texture: Option<Rc<Texture>>,
}

impl VertexMaterial {
    /// Create a new vertex material
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            diffuse_color: Vec3::new(0.8, 0.8, 0.8),
            specular_color: Vec3::new(1.0, 1.0, 1.0),
            emissive_color: Vec3::ZERO,
            shininess: 32.0,
            opacity: 1.0,
            diffuse_texture: None,
            normal_texture: None,
            specular_texture: None,
        }
    }

}

// Hash implementation for Vec3 - using a wrapper to avoid orphan rule
#[derive(Debug, Clone, Copy)]
pub struct Vec3Hashable(Vec3);

impl Vec3Hashable {
    pub fn new(v: Vec3) -> Self {
        Self(v)
    }

    pub fn inner(&self) -> Vec3 {
        self.0
    }
}

impl Hash for Vec3Hashable {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.x.to_bits().hash(state);
        self.0.y.to_bits().hash(state);
        self.0.z.to_bits().hash(state);
    }
}

impl Hash for VertexMaterial {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
        Vec3Hashable(self.diffuse_color).hash(state);
        Vec3Hashable(self.specular_color).hash(state);
        Vec3Hashable(self.emissive_color).hash(state);
        self.shininess.to_bits().hash(state);
        self.opacity.to_bits().hash(state);
    }
}

/// Texture class
#[derive(Debug, Clone)]
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub data: Option<Vec<u8>>,
}

impl Texture {
    /// Create a new texture
    pub fn new(name: &str, width: u32, height: u32) -> Self {
        Self {
            name: name.to_string(),
            width,
            height,
            data: None,
        }
    }

    /// Create texture with data
    pub fn with_data(name: &str, width: u32, height: u32, data: Vec<u8>) -> Self {
        Self {
            name: name.to_string(),
            width,
            height,
            data: Some(data),
        }
    }
}

impl Hash for Texture {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
        self.width.hash(state);
        self.height.hash(state);
    }
}

/// Shader class
#[derive(Debug, Clone, Copy)]
pub struct Shader {
    pub depth_compare: DepthCompare,
    pub depth_mask: DepthMask,
    pub color_mask: ColorMask,
    pub src_blend: BlendFactor,
    pub dest_blend: BlendFactor,
    pub fog_func: FogFunc,
    pub alpha_test: AlphaTest,
    pub cull_mode: CullMode,
}

impl Shader {
    /// Create default shader
    pub fn new() -> Self {
        Self {
            depth_compare: DepthCompare::LessEqual,
            depth_mask: DepthMask::WriteEnable,
            color_mask: ColorMask::WriteEnable,
            src_blend: BlendFactor::One,
            dest_blend: BlendFactor::Zero,
            fog_func: FogFunc::Disable,
            alpha_test: AlphaTest::Disable,
            cull_mode: CullMode::Backface,
        }
    }
}
impl Default for Shader {
    fn default() -> Self {
        Self::new()
    }
}

/// Shader enumeration types
#[derive(Debug, Clone, Copy)]
pub enum DepthCompare {
    PassAlways,
    PassNever,
    Less,
    LessEqual,
    Equal,
    Greater,
    GreaterEqual,
    NotEqual,
}

#[derive(Debug, Clone, Copy)]
pub enum DepthMask {
    WriteEnable,
    WriteDisable,
}

#[derive(Debug, Clone, Copy)]
pub enum ColorMask {
    WriteEnable,
    WriteDisable,
}

#[derive(Debug, Clone, Copy)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    InvSrcColor,
    SrcAlpha,
    InvSrcAlpha,
    DestAlpha,
    InvDestAlpha,
}

#[derive(Debug, Clone, Copy)]
pub enum FogFunc {
    Disable,
    Enable,
}

#[derive(Debug, Clone, Copy)]
pub enum AlphaTest {
    Disable,
    Enable,
}

#[derive(Debug, Clone, Copy)]
pub enum CullMode {
    None,
    Frontface,
    Backface,
}

#[cfg(test)]
mod tests {
    use super::*;

}
