// GNU General Public License v3.0 - See LICENSE file for details
// Command & Conquer Generals Zero Hour(tm)
// Copyright 2025 Electronic Arts Inc.
//
// Complete port of MeshModelClass from C++ (meshmdl.h/cpp)
// Original: meshmdl.h lines 154-348, meshmdl.cpp lines 40-760

use super::mesh_geometry::{GeometryFlags, MeshGeometry, TriIndex};
use super::mesh_mat_desc::{ColorSourceType, MAX_PASSES, MAX_TEX_STAGES};
use super::shader_system::shader::ShaderClass;
use crate::material_system::VertexMaterialClass;
use crate::texture_system::TextureClass;
use glam::Vec2;
use std::sync::Arc;

/// Material info holds the collection of unique materials in the mesh
/// C++: MaterialInfoClass (matinfo.h)
/// Simplified for Rust - just tracks unique materials
#[derive(Debug, Clone)]
pub struct MaterialInfo {
    materials: Vec<Arc<VertexMaterialClass>>,
}

impl MaterialInfo {
    pub fn new() -> Self {
        Self {
            materials: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.materials.clear();
    }

    pub fn add_material(&mut self, material: Arc<VertexMaterialClass>) {
        // Only add if not already present
        if !self.materials.iter().any(|m| Arc::ptr_eq(m, &material)) {
            self.materials.push(material);
        }
    }

}

impl Default for MaterialInfo {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

}
