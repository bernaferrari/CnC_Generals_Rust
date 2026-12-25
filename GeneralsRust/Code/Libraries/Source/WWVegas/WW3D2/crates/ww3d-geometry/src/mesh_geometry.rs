//! Mesh Geometry Module
//!
//! This module provides comprehensive mesh geometry functionality,
//! matching the original C++ WW3D mesh system including vertex data,
//! triangle lists, mesh optimization, and geometric operations.

use crate::*;
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};
use std::collections::HashMap;

/// Vertex structure with position, normal, and texture coordinates
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coords: Vec2,
}

impl MeshVertex {
    pub fn new(position: Vec3, normal: Vec3, tex_coords: Vec2) -> Self {
        Self {
            position,
            normal,
            tex_coords,
        }
    }
}

/// Triangle structure for mesh faces
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct MeshTriangle {
    pub indices: [u32; 3], // Vertex indices
    pub material_index: u32,
}

impl MeshTriangle {
    pub fn new(a: u32, b: u32, c: u32, material_index: u32) -> Self {
        Self {
            indices: [a, b, c],
            material_index,
        }
    }
}

/// Mesh geometry structure
#[derive(Debug, Clone)]
pub struct MeshGeometry {
    pub mesh_name: Option<String>,
    pub user_text: Option<String>,
    pub flags: u32,
    pub sort_level: i32,
    pub w3d_attributes: u32,
    pub vertices: Vec<MeshVertex>,
    pub triangles: Vec<MeshTriangle>,
    pub materials: Vec<MeshMaterial>,
    pub poly_surface_types: Vec<u32>,
    pub plane_equations: Vec<Vec4>,
    pub bounding_box: AABox,
    pub bounding_sphere: Sphere,
    // Optional WW3D extended data
    pub vertex_shade_indices: Option<Vec<u32>>, // parity with W3D vertex shade indices
    pub vertex_influences: Option<Vec<[u8; 4]>>, // packed bone indices (weights kept elsewhere)
    pub poly_count: usize,
    pub vertex_count: usize,
    pub cull_tree: Option<AABTree>,
}

impl Default for MeshGeometry {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshGeometry {
    pub fn new() -> Self {
        Self {
            mesh_name: None,
            user_text: None,
            flags: 0,
            sort_level: 0,
            w3d_attributes: 0,
            vertices: Vec::new(),
            triangles: Vec::new(),
            materials: Vec::new(),
            poly_surface_types: Vec::new(),
            plane_equations: Vec::new(),
            bounding_box: AABox::new(Vec3::ZERO, Vec3::ZERO),
            bounding_sphere: Sphere::new(Vec3::ZERO, 0.0),
            vertex_shade_indices: None,
            vertex_influences: None,
            poly_count: 0,
            vertex_count: 0,
            cull_tree: None,
        }
    }

    /// Add a material to the mesh
    pub fn add_material(&mut self, material: MeshMaterial) {
        self.materials.push(material);
    }

    /// Get mesh name
    pub fn mesh_name(&self) -> Option<&str> {
        self.mesh_name.as_deref()
    }

    /// Get user text
    pub fn user_text(&self) -> Option<&str> {
        self.user_text.as_deref()
    }

    /// Compute plane equations (Vec4 form) for every polygon
    pub fn compute_plane_equations(&mut self) {
        if self.triangles.is_empty() {
            self.plane_equations.clear();
            return;
        }

        if self.plane_equations.len() != self.triangles.len() {
            self.plane_equations
                .resize(self.triangles.len(), Vec4::ZERO);
        }

        for (i, triangle) in self.triangles.iter().enumerate() {
            let v0 = self.vertices[triangle.indices[0] as usize].position;
            let v1 = self.vertices[triangle.indices[1] as usize].position;
            let v2 = self.vertices[triangle.indices[2] as usize].position;

            let edge1 = v1 - v0;
            let edge2 = v2 - v0;
            let normal = edge1.cross(edge2);

            if normal.length_squared() > EPSILON * EPSILON {
                let n = normal.normalize();
                let d = -n.dot(v0);
                self.plane_equations[i] = Vec4::new(n.x, n.y, n.z, d);
            } else {
                self.plane_equations[i] = Vec4::ZERO;
            }
        }

        self.invalidate_cull_tree();
    }

    /// Access computed plane equations
    pub fn plane_equations(&self) -> &[Vec4] {
        &self.plane_equations
    }

    fn invalidate_cull_tree(&mut self) {
        self.cull_tree = None;
    }

    /// Update bounding volumes
    pub fn update_bounds(&mut self) {
        if self.vertices.is_empty() {
            self.bounding_box = AABox::new(Vec3::ZERO, Vec3::ZERO);
            self.bounding_sphere = Sphere::new(Vec3::ZERO, 0.0);
            return;
        }

        // Calculate AABB
        let mut min = self.vertices[0].position;
        let mut max = self.vertices[0].position;

        for vertex in &self.vertices {
            min = min.min(vertex.position);
            max = max.max(vertex.position);
        }

        let center = (min + max) / 2.0;
        let extent = (max - min) / 2.0;
        self.bounding_box = AABox::new(center, extent);

        // Calculate bounding sphere
        let mut max_distance_squared: f32 = 0.0;
        for vertex in &self.vertices {
            let distance_squared = (vertex.position - center).length_squared();
            max_distance_squared = max_distance_squared.max(distance_squared);
        }

        self.bounding_sphere = Sphere::new(center, max_distance_squared.sqrt());
        self.invalidate_cull_tree();
    }

    /// Get vertex count
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Get triangle count
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Flip triangle winding order
    pub fn flip_winding(&mut self) {
        for triangle in &mut self.triangles {
            triangle.indices.swap(1, 2);
        }
        self.compute_plane_equations();
    }

}

/// Mesh material structure
#[derive(Debug, Clone, PartialEq)]
pub struct MeshMaterial {
    pub name: String,
    pub diffuse_color: Vec3,
    pub specular_color: Vec3,
    pub shininess: f32,
    pub diffuse_texture: Option<String>,
    pub normal_texture: Option<String>,
    pub specular_texture: Option<String>,
}

impl MeshMaterial {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            diffuse_color: Vec3::new(0.8, 0.8, 0.8),
            specular_color: Vec3::new(1.0, 1.0, 1.0),
            shininess: 32.0,
            diffuse_texture: None,
            normal_texture: None,
            specular_texture: None,
        }
    }
}

/// Mesh statistics
#[derive(Debug, Clone)]
pub struct MeshStats {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub material_count: usize,
    pub bounding_box_volume: f32,
    pub surface_area: f32,
}

impl MeshGeometry {
    pub fn get_stats(&self) -> MeshStats {
        let bounding_box_volume = self.bounding_box.extent.x
            * self.bounding_box.extent.y
            * self.bounding_box.extent.z
            * 8.0;

        let surface_area = self
            .triangles
            .iter()
            .map(|triangle| {
                let v0 = self.vertices[triangle.indices[0] as usize].position;
                let v1 = self.vertices[triangle.indices[1] as usize].position;
                let v2 = self.vertices[triangle.indices[2] as usize].position;

                let edge1 = v1 - v0;
                let edge2 = v2 - v0;
                edge1.cross(edge2).length() * 0.5
            })
            .sum();

        MeshStats {
            vertex_count: self.vertex_count(),
            triangle_count: self.triangle_count(),
            material_count: self.materials.len(),
            bounding_box_volume,
            surface_area,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

}
