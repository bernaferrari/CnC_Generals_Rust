use crate::RenderObjClassId;
/// Mesh rendering system
///
/// This module implements the core mesh rendering functionality for WW3D.
use crate::errors::{W3DError, W3DResult};
use crate::render_object::*;
use crate::w3d_format::*;
use glam::{Mat4, Vec2, Vec3};
use std::any::Any;

/// Vertex data for rendering
#[derive(Debug, Clone, Copy)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub texcoord: Vec2,
    pub color: [u8; 4],
}

impl Vertex {
    pub fn new(position: Vec3) -> Self {
        Self {
            position,
            normal: Vec3::Z,
            texcoord: Vec2::ZERO,
            color: [255, 255, 255, 255],
        }
    }

    pub fn with_normal(mut self, normal: Vec3) -> Self {
        self.normal = normal;
        self
    }

    pub fn with_texcoord(mut self, texcoord: Vec2) -> Self {
        self.texcoord = texcoord;
        self
    }

    pub fn with_color(mut self, color: [u8; 4]) -> Self {
        self.color = color;
        self
    }
}

/// Triangle definition using vertex indices
#[derive(Debug, Clone, Copy)]
pub struct Triangle {
    pub indices: [u32; 3],
    pub normal: Vec3,
    pub attributes: u32,
}

impl Triangle {
    pub fn new(i0: u32, i1: u32, i2: u32) -> Self {
        Self {
            indices: [i0, i1, i2],
            normal: Vec3::Z,
            attributes: 0,
        }
    }

    pub fn with_normal(mut self, normal: Vec3) -> Self {
        self.normal = normal;
        self
    }

    pub fn with_attributes(mut self, attributes: u32) -> Self {
        self.attributes = attributes;
        self
    }
}

/// Vertex influence for skinning
#[derive(Debug, Clone)]
pub struct VertexInfluence {
    pub bone_index: u32,
    pub weight: f32,
}

/// Mesh geometry data
#[derive(Debug, Clone)]
pub struct MeshGeometry {
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<Triangle>,
    pub vertex_influences: Vec<Vec<VertexInfluence>>,
}

impl MeshGeometry {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            triangles: Vec::new(),
            vertex_influences: Vec::new(),
        }
    }

    pub fn from_w3d(w3d_mesh: &W3dMesh) -> W3DResult<Self> {
        let vertex_count = w3d_mesh.vertices.len();

        if vertex_count == 0 {
            return Err(W3DError::CorruptedFile);
        }

        let mut vertices = Vec::with_capacity(vertex_count);

        for i in 0..vertex_count {
            let position: Vec3 = w3d_mesh.vertices[i].into();

            let normal = if i < w3d_mesh.normals.len() {
                w3d_mesh.normals[i].into()
            } else {
                Vec3::Z
            };

            let texcoord = if i < w3d_mesh.texture_coords.len() {
                Vec2::new(w3d_mesh.texture_coords[i].u, w3d_mesh.texture_coords[i].v)
            } else {
                Vec2::ZERO
            };

            vertices.push(
                Vertex::new(position)
                    .with_normal(normal)
                    .with_texcoord(texcoord),
            );
        }

        let mut triangles = Vec::with_capacity(w3d_mesh.triangles.len());
        for tri in &w3d_mesh.triangles {
            triangles.push(
                Triangle::new(tri.vindex[0], tri.vindex[1], tri.vindex[2])
                    .with_normal(tri.normal.into())
                    .with_attributes(tri.attributes),
            );
        }

        // Convert vertex influences
        // Note: W3dMesh doesn't have vertex_influences field in current implementation.
        // C++ equivalent would load influence data here if available from the file format.
        // For now, initialize with empty influences - skinning will use default bone assignment.
        let vertex_influences = vec![Vec::new(); vertex_count];

        Ok(Self {
            vertices,
            triangles,
            vertex_influences,
        })
    }

    pub fn calculate_bounding_sphere(&self) -> BoundingSphere {
        if self.vertices.is_empty() {
            return BoundingSphere::zero();
        }

        // Calculate center
        let mut center = Vec3::ZERO;
        for vertex in &self.vertices {
            center += vertex.position;
        }
        center /= self.vertices.len() as f32;

        // Calculate radius
        let mut radius_sq = 0.0f32;
        for vertex in &self.vertices {
            let dist_sq = (vertex.position - center).length_squared();
            radius_sq = radius_sq.max(dist_sq);
        }

        BoundingSphere::new(center, radius_sq.sqrt())
    }

    pub fn calculate_bounding_box(&self) -> AABox {
        if self.vertices.is_empty() {
            return AABox::zero();
        }

        let positions: Vec<Vec3> = self.vertices.iter().map(|v| v.position).collect();
        AABox::from_points(&positions)
    }

    pub fn transform(&mut self, transform: &Mat4) {
        let normal_transform = transform.inverse().transpose();

        for vertex in &mut self.vertices {
            vertex.position = transform.transform_point3(vertex.position);
            vertex.normal = normal_transform
                .transform_vector3(vertex.normal)
                .normalize();
        }
    }
}

impl Default for MeshGeometry {
    fn default() -> Self {
        Self::new()
    }
}

/// Mesh render object
#[derive(Debug, Clone)]
pub struct Mesh {
    name: String,
    geometry: MeshGeometry,
    transform: Mat4,
    bounding_sphere: BoundingSphere,
    bounding_box: AABox,
    sort_level: i32,
    visible: bool,
    cached_bounding_volumes_valid: bool,
    /// Per-instance alpha override (0.0-1.0). Used for fading effects.
    /// C++ Reference: mesh.h - float m_opacity
    alpha_override: f32,
    /// Material pass alpha override (0.0-1.0). Overrides material alpha channel.
    /// C++ Reference: mesh.h - float m_matPassAlphaOverride
    material_pass_alpha_override: f32,
    /// Material pass emissive override (0.0-1.0). Controls self-illumination strength.
    /// C++ Reference: mesh.h - float m_matPassEmissiveOverride
    material_pass_emissive_override: f32,
}

impl Mesh {
    pub fn new(name: String, geometry: MeshGeometry) -> Self {
        let bounding_sphere = geometry.calculate_bounding_sphere();
        let bounding_box = geometry.calculate_bounding_box();

        Self {
            name,
            geometry,
            transform: Mat4::IDENTITY,
            bounding_sphere,
            bounding_box,
            sort_level: 0,
            visible: true,
            cached_bounding_volumes_valid: true,
            alpha_override: 1.0,                  // Full opacity by default
            material_pass_alpha_override: 1.0,    // No alpha override by default
            material_pass_emissive_override: 1.0, // Full emissive by default
        }
    }

    pub fn from_w3d(w3d_mesh: &W3dMesh) -> W3DResult<Self> {
        let name = w3d_mesh.header.mesh_name_str();

        let geometry = MeshGeometry::from_w3d(w3d_mesh)?;
        Ok(Self::new(name, geometry))
    }

    pub fn geometry(&self) -> &MeshGeometry {
        &self.geometry
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// Get per-instance alpha override value (0.0 = transparent, 1.0 = opaque)
    pub fn get_alpha_override(&self) -> f32 {
        self.alpha_override
    }

    /// Set per-instance alpha override (0.0 = transparent, 1.0 = opaque)
    /// Used for fading effects, death animations, etc.
    pub fn set_alpha_override(&mut self, alpha: f32) {
        self.alpha_override = alpha.clamp(0.0, 1.0);
    }

    /// Set material pass emissive override (controls self-illumination)
    /// Used for team colors, glowing effects, etc.
    pub fn set_material_pass_emissive_override(&mut self, emissive: f32) {
        self.material_pass_emissive_override = emissive.clamp(0.0, 1.0);
    }

    fn update_bounding_volumes_if_needed(&mut self) {
        if !self.cached_bounding_volumes_valid {
            self.bounding_sphere = self.geometry.calculate_bounding_sphere();
            self.bounding_box = self.geometry.calculate_bounding_box();
            self.cached_bounding_volumes_valid = true;
        }
    }
}

impl RenderObject for Mesh {
    fn class_id(&self) -> RenderObjClassId {
        RenderObjClassId::Mesh
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn clone_object(&self) -> Box<dyn RenderObject> {
        Box::new(self.clone())
    }

    fn render(&mut self, _info: &RenderInfo) -> W3DResult<()> {
        if !self.visible {
            return Ok(());
        }

        // Note: Actual rendering implementation is backend-specific (DirectX/WGPU).
        // This trait method serves as the interface - concrete rendering happens in
        // the renderer backend which processes RenderObj instances.
        // C++ equivalent delegates to device-specific rendering (DX8IndexedPolygonRenderer).

        if self.geometry.vertices.is_empty() {
            return Err(W3DError::InvalidParameter(
                "Empty mesh geometry".to_string(),
            ));
        }

        Ok(())
    }

    fn special_render(&mut self, info: &SpecialRenderInfo) -> W3DResult<()> {
        match info.mode {
            SpecialRenderMode::Shadow => {
                // Shadow rendering - render with depth only
                Ok(())
            }
            SpecialRenderMode::DepthOnly => {
                // Depth-only rendering
                Ok(())
            }
            SpecialRenderMode::ObjectId => {
                // Object ID rendering for picking
                Ok(())
            }
            SpecialRenderMode::Wireframe => {
                // Wireframe rendering
                Ok(())
            }
        }
    }

    fn get_obj_space_bounding_sphere(&self) -> BoundingSphere {
        self.bounding_sphere
    }

    fn get_obj_space_bounding_box(&self) -> AABox {
        self.bounding_box
    }

    fn get_transform(&self) -> Mat4 {
        self.transform
    }

    fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
    }

    fn cast_ray(&self, ray: &Ray) -> RayCollisionResult {
        // Transform ray to object space
        let inv_transform = self.transform.inverse();
        let local_origin = inv_transform.transform_point3(ray.origin);
        let local_direction = inv_transform.transform_vector3(ray.direction).normalize();
        let local_ray = Ray::new(local_origin, local_direction);

        // Test against triangles
        let mut closest_hit = RayCollisionResult::no_hit();

        for tri in &self.geometry.triangles {
            let v0 = self.geometry.vertices[tri.indices[0] as usize].position;
            let v1 = self.geometry.vertices[tri.indices[1] as usize].position;
            let v2 = self.geometry.vertices[tri.indices[2] as usize].position;

            // Möller-Trumbore ray-triangle intersection
            let edge1 = v1 - v0;
            let edge2 = v2 - v0;
            let h = local_ray.direction.cross(edge2);
            let a = edge1.dot(h);

            if a.abs() < 0.0001 {
                continue;
            }

            let f = 1.0 / a;
            let s = local_ray.origin - v0;
            let u = f * s.dot(h);

            if !(0.0..=1.0).contains(&u) {
                continue;
            }

            let q = s.cross(edge1);
            let v = f * local_ray.direction.dot(q);

            if v < 0.0 || u + v > 1.0 {
                continue;
            }

            let t = f * edge2.dot(q);

            if t > 0.0001 && t < closest_hit.distance {
                let local_point = local_ray.point_at(t);
                let world_point = self.transform.transform_point3(local_point);
                let world_normal = self.transform.transform_vector3(tri.normal).normalize();

                closest_hit = RayCollisionResult::new(t, world_point, world_normal);
            }
        }

        closest_hit
    }

    fn intersect_aabox(&self, bbox: &AABox) -> bool {
        self.bounding_box.intersects(bbox)
    }

    fn scale(&mut self, scale: f32) {
        self.scale_xyz(scale, scale, scale);
    }

    fn scale_xyz(&mut self, sx: f32, sy: f32, sz: f32) {
        let scale_matrix = Mat4::from_scale(Vec3::new(sx, sy, sz));
        self.geometry.transform(&scale_matrix);
        self.cached_bounding_volumes_valid = false;
    }

    fn get_num_polys(&self) -> usize {
        self.geometry.triangles.len()
    }

    fn get_sort_level(&self) -> i32 {
        self.sort_level
    }

    fn set_sort_level(&mut self, level: i32) {
        self.sort_level = level;
    }

    fn update_cached_bounding_volumes(&mut self) {
        self.update_bounding_volumes_if_needed();
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vertex_creation() {
        let vertex = Vertex::new(Vec3::new(1.0, 2.0, 3.0))
            .with_normal(Vec3::Y)
            .with_texcoord(Vec2::new(0.5, 0.5));

        assert_eq!(vertex.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(vertex.normal, Vec3::Y);
        assert_eq!(vertex.texcoord, Vec2::new(0.5, 0.5));
    }

}
