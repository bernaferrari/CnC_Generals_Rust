//! Dynamic Mesh Model
//!
//! This module provides dynamic mesh functionality that can be modified
//! at runtime, similar to the C++ DynamicMeshModel class.

use crate::mesh_geometry::{MeshTriangle, MeshVertex};
use crate::mesh_mat_desc::{Texture, VertexMaterial};
use crate::render_info::RenderInfoClass;
use crate::*;
use glam::{Vec2, Vec3};
use std::cell::RefCell;
use std::rc::Rc;

/// Material info structure
#[derive(Debug, Clone)]
pub struct MaterialInfo {
    pub vertex_materials: Vec<Rc<VertexMaterial>>,
    pub textures: Vec<Rc<Texture>>,
}

impl Default for MaterialInfo {
    fn default() -> Self {
        Self::new()
    }
}

impl MaterialInfo {
    pub fn new() -> Self {
        Self {
            vertex_materials: Vec::new(),
            textures: Vec::new(),
        }
    }

    pub fn add_texture(&mut self, texture: Texture) {
        self.textures.push(Rc::new(texture));
    }
}

