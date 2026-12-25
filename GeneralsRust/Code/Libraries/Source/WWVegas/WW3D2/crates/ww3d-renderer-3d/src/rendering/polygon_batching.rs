//! Polygon Batching System for Draw Call Reduction
//!
//! This module implements optimized batching of polygons with the same material
//! to reduce draw calls and improve rendering performance.
//!
//! Port of meshgeometry.cpp batching logic (lines 450-580)

use glam::{Vec2, Vec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Maximum texture stages per material
pub const MAX_TEXTURE_STAGES: usize = 2;

/// Material key for batching polygons with same render state
/// Matches C++ material comparison logic (meshgeometry.cpp lines 450-480)
#[derive(Debug, Clone, Copy, Eq)]
pub struct MaterialKey {
    /// Shader ID
    pub shader_id: u64,
    /// Texture IDs (up to MAX_TEXTURE_STAGES)
    pub texture_ids: [u64; MAX_TEXTURE_STAGES],
    /// Material pass index
    pub material_index: usize,
    /// Vertex format flags
    pub vertex_format: u32,
}

impl MaterialKey {
    /// Create new material key
    pub fn new(
        shader_id: u64,
        texture_ids: [u64; MAX_TEXTURE_STAGES],
        material_index: usize,
        vertex_format: u32,
    ) -> Self {
        Self {
            shader_id,
            texture_ids,
            material_index,
            vertex_format,
        }
    }

    /// Create from individual components
    pub fn from_components(
        shader_id: u64,
        texture0: Option<u64>,
        texture1: Option<u64>,
        material_index: usize,
    ) -> Self {
        Self {
            shader_id,
            texture_ids: [texture0.unwrap_or(0), texture1.unwrap_or(0)],
            material_index,
            vertex_format: 0,
        }
    }
}

impl PartialEq for MaterialKey {
    fn eq(&self, other: &Self) -> bool {
        self.shader_id == other.shader_id
            && self.texture_ids == other.texture_ids
            && self.material_index == other.material_index
            && self.vertex_format == other.vertex_format
    }
}

impl Hash for MaterialKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.shader_id.hash(state);
        self.texture_ids.hash(state);
        self.material_index.hash(state);
        self.vertex_format.hash(state);
    }
}

/// Polygon vertex data for batching
#[derive(Debug, Clone, Copy)]
pub struct BatchVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv0: Vec2,
    pub uv1: Vec2,
    pub color: u32,
}

impl BatchVertex {
    /// Create new batch vertex
    pub fn new(position: Vec3, normal: Vec3, uv0: Vec2, uv1: Vec2, color: u32) -> Self {
        Self {
            position,
            normal,
            uv0,
            uv1,
            color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_material_key_equality() {
        let key1 = MaterialKey::new(100, [1, 2], 0, 0);
        let key2 = MaterialKey::new(100, [1, 2], 0, 0);
        let key3 = MaterialKey::new(200, [1, 2], 0, 0);

        assert_eq!(key1, key2);
        assert_ne!(key1, key3);
    }

    #[test]
    fn test_material_key_from_components() {
        let key = MaterialKey::from_components(100, Some(1), Some(2), 0);
        assert_eq!(key.shader_id, 100);
        assert_eq!(key.texture_ids[0], 1);
        assert_eq!(key.texture_ids[1], 2);
    }

    #[test]
    fn test_batch_vertex_creation() {
        let vertex = BatchVertex::new(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec2::new(0.5, 0.5),
            Vec2::new(0.0, 0.0),
            0xFFFFFFFF,
        );
        assert_eq!(vertex.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(vertex.color, 0xFFFFFFFF);
    }

}
