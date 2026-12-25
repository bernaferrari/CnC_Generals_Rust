//! Mesh Builder System - Runtime mesh construction
//!
//! This module provides the MeshBuilderClass functionality from C++ WW3D2,
//! allowing procedural mesh generation at runtime. Used for terrain, decals,
//! dynamic effects, and other runtime geometry.

use glam::{Vec2, Vec3};
use std::collections::HashSet;

const EPSILON: f32 = 0.0001;
const MAX_PASSES: usize = 4;
const MAX_STAGES: usize = 8;

/// Builder state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuilderState {
    /// Accepting input triangles
    AcceptingInput,
    /// Mesh has been processed
    MeshProcessed,
}

/// World info interface for smoothing across meshes.
pub trait WorldInfo {
    fn get_shared_vertex_normal(&self, pos: Vec3, smgroup: i32) -> Vec3;
    fn are_meshes_smoothed(&self) -> bool {
        true
    }
}

/// Vertex data for mesh building
#[derive(Debug, Clone)]
pub struct VertClass {
    /// Position of the vertex
    pub position: Vec3,
    /// Vertex normal (can be calculated by mesh builder)
    pub normal: Vec3,
    /// Smoothing group of the face this vertex was submitted with
    pub sm_group: i32,
    /// ID of the vertex, must match for vert to be welded
    pub id: i32,
    /// Bone influence if the mesh is a skin
    pub bone_index: i32,
    /// Index into the Max mesh.vertCol array
    pub max_vert_col_index: i32,
    /// Texture coordinates for each pass and stage
    pub tex_coord: [[Vec2; MAX_STAGES]; MAX_PASSES],
    /// Diffuse color for each pass
    pub diffuse_color: [Vec3; MAX_PASSES],
    /// Specular color for each pass
    pub specular_color: [Vec3; MAX_PASSES],
    /// Pre-calculated diffuse illumination for each pass
    pub diffuse_illumination: [Vec3; MAX_PASSES],
    /// Alpha for each pass
    pub alpha: [f32; MAX_PASSES],
    /// Vertex material index for each pass
    pub vertex_material_index: [i32; MAX_PASSES],
    /// User-set attributes
    pub attribute0: i32,
    pub attribute1: i32,

    // Internal fields set by builder
    /// Smooth bits that were on in all faces that contributed to this final vertex
    pub shared_sm_group: i32,
    /// Internal unique index
    pub unique_index: i32,
    /// Internal shade index
    pub shade_index: i32,
}

impl Default for VertClass {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            normal: Vec3::ZERO,
            sm_group: 0,
            id: 0,
            bone_index: 0,
            max_vert_col_index: 0,
            tex_coord: [[Vec2::ZERO; MAX_STAGES]; MAX_PASSES],
            diffuse_color: [Vec3::ONE; MAX_PASSES],
            specular_color: [Vec3::ONE; MAX_PASSES],
            diffuse_illumination: [Vec3::ZERO; MAX_PASSES],
            alpha: [1.0; MAX_PASSES],
            vertex_material_index: [-1; MAX_PASSES],
            attribute0: 0,
            attribute1: 0,
            shared_sm_group: 0,
            unique_index: 0,
            shade_index: 0,
        }
    }
}

/// Face data for mesh building
#[derive(Debug, Clone)]
pub struct FaceClass {
    /// Array of 3 vertices
    pub verts: [VertClass; 3],
    /// Smoothing group
    pub sm_group: i32,
    /// User-set index of the face
    pub index: i32,
    /// User-set attributes
    pub attributes: i32,
    /// Texture to use for each pass and stage
    pub texture_index: [[i32; MAX_STAGES]; MAX_PASSES],
    /// Shader for each pass
    pub shader_index: [i32; MAX_PASSES],
    /// Surface type identifier
    pub surface_type: u32,

    // Set by builder
    /// Index of addition
    pub add_index: i32,
    /// "Optimized" vertex indices
    pub vert_idx: [i32; 3],
    /// Face normal
    pub normal: Vec3,
    /// Plane distance
    pub dist: f32,
}

impl Default for FaceClass {
    fn default() -> Self {
        Self {
            verts: [
                VertClass::default(),
                VertClass::default(),
                VertClass::default(),
            ],
            sm_group: 0,
            index: 0,
            attributes: 0,
            texture_index: [[-1; MAX_STAGES]; MAX_PASSES],
            shader_index: [-1; MAX_PASSES],
            surface_type: 0,
            add_index: 0,
            vert_idx: [0; 3],
            normal: Vec3::ZERO,
            dist: 0.0,
        }
    }
}

impl FaceClass {
    /// Reset this face to default state
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Compute the plane equation for this face
    pub fn compute_plane(&mut self) {
        let v0 = self.verts[0].position;
        let v1 = self.verts[1].position;
        let v2 = self.verts[2].position;

        let edge1 = v1 - v0;
        let edge2 = v2 - v0;

        self.normal = edge1.cross(edge2);
        let length = self.normal.length();

        if length > EPSILON {
            self.normal /= length;
            self.dist = self.normal.dot(v0);
        } else {
            self.normal = Vec3::Z;
            self.dist = 0.0;
        }
    }

    /// Check if face is degenerate
    pub fn is_degenerate(&self) -> bool {
        for v0 in 0..3 {
            for v1 in (v0 + 1)..3 {
                if self.vert_idx[v0] == self.vert_idx[v1] {
                    return true;
                }
                let p0 = self.verts[v0].position;
                let p1 = self.verts[v1].position;
                if p0 == p1 {
                    return true;
                }
            }
        }
        let v0 = self.verts[0].position;
        let v1 = self.verts[1].position;
        let v2 = self.verts[2].position;

        let edge1 = v1 - v0;
        let edge2 = v2 - v0;

        let cross = edge1.cross(edge2);
        cross.length_squared() < EPSILON * EPSILON
    }
}

/// Statistics about the mesh
#[derive(Debug, Clone)]
pub struct MeshStats {
    /// Has at least one texture in given pass/stage
    pub has_texture: [[bool; MAX_STAGES]; MAX_PASSES],
    /// Has at least one shader in given pass
    pub has_shader: [bool; MAX_PASSES],
    /// Has at least one vert material in given pass
    pub has_vertex_material: [bool; MAX_PASSES],
    /// Has 2+ textures in given pass/stage
    pub has_per_poly_texture: [[bool; MAX_STAGES]; MAX_PASSES],
    /// Has 2+ shaders in given pass
    pub has_per_poly_shader: [bool; MAX_PASSES],
    /// Has 2+ vertex materials in given pass
    pub has_per_vertex_material: [bool; MAX_PASSES],
    /// Has diffuse colors in given pass
    pub has_diffuse_color: [bool; MAX_PASSES],
    /// Has specular colors in given pass
    pub has_specular_color: [bool; MAX_PASSES],
    /// Has diffuse illumination in given pass
    pub has_diffuse_illumination: [bool; MAX_PASSES],
    /// Has texture coords in given pass
    pub has_tex_coords: [[bool; MAX_STAGES]; MAX_PASSES],
    /// How many vertices were split due solely to UV discontinuities
    pub uv_split_count: i32,
    /// Number of strips that were created
    pub strip_count: i32,
    /// Longest strip created
    pub max_strip_length: i32,
    /// Average strip length
    pub avg_strip_length: f32,
}

impl Default for MeshStats {
    fn default() -> Self {
        Self {
            has_texture: [[false; MAX_STAGES]; MAX_PASSES],
            has_shader: [false; MAX_PASSES],
            has_vertex_material: [false; MAX_PASSES],
            has_per_poly_texture: [[false; MAX_STAGES]; MAX_PASSES],
            has_per_poly_shader: [false; MAX_PASSES],
            has_per_vertex_material: [false; MAX_PASSES],
            has_diffuse_color: [false; MAX_PASSES],
            has_specular_color: [false; MAX_PASSES],
            has_diffuse_illumination: [false; MAX_PASSES],
            has_tex_coords: [[false; MAX_STAGES]; MAX_PASSES],
            uv_split_count: 0,
            strip_count: 0,
            max_strip_length: 0,
            avg_strip_length: 0.0,
        }
    }
}

/// Main mesh builder class for procedural mesh generation
pub struct MeshBuilderClass {
    /// Current state of the builder
    state: BuilderState,
    /// Number of render passes
    pass_count: usize,
    /// Array of faces
    faces: Vec<FaceClass>,
    /// Number of faces currently added
    face_count: usize,
    /// Array of vertices
    verts: Vec<VertClass>,
    /// Number of vertices
    vert_count: usize,
    /// Current face being added
    cur_face: usize,
    /// Statistics about the mesh
    stats: MeshStats,
    /// Order the polys using texture indices in this pass
    poly_order_pass: usize,
    /// Order the polys using texture indices in this stage
    poly_order_stage: usize,
    /// Allocated face count
    alloc_face_count: usize,
    /// Growth rate of face array
    alloc_face_growth: usize,
    /// Optional world info for smoothing
    world_info: Option<Box<dyn WorldInfo + Send + Sync>>,
    uv_split_count: i32,
}

impl MeshBuilderClass {
    /// Create a new mesh builder
    pub fn new(pass_count: usize, face_count_guess: usize, face_count_growth_rate: usize) -> Self {
        let mut builder = Self {
            state: BuilderState::AcceptingInput,
            pass_count: pass_count.min(MAX_PASSES),
            faces: Vec::with_capacity(face_count_guess),
            face_count: 0,
            verts: Vec::new(),
            vert_count: 0,
            cur_face: 0,
            stats: MeshStats::default(),
            poly_order_pass: 0,
            poly_order_stage: 0,
            alloc_face_count: face_count_guess,
            alloc_face_growth: face_count_growth_rate,
            world_info: None,
            uv_split_count: 0,
        };

        // Pre-allocate faces
        builder.faces.resize(face_count_guess, FaceClass::default());

        builder
    }

    /// Reset the builder to accept new input
    pub fn reset(
        &mut self,
        pass_count: usize,
        face_count_guess: usize,
        face_count_growth_rate: usize,
    ) {
        self.state = BuilderState::AcceptingInput;
        self.pass_count = pass_count.min(MAX_PASSES);
        self.face_count = 0;
        self.vert_count = 0;
        self.cur_face = 0;
        self.stats = MeshStats::default();
        self.poly_order_pass = 0;
        self.poly_order_stage = 0;
        self.alloc_face_count = face_count_guess;
        self.alloc_face_growth = face_count_growth_rate;
        self.world_info = None;
        self.uv_split_count = 0;

        self.faces.clear();
        self.faces.resize(face_count_guess, FaceClass::default());
        self.verts.clear();
    }

    /// Create a hash key for vertex uniqueness testing
    /// Compute vertex normals
    fn compute_vertex_normals(&mut self) {
        // Reset all normals
        for vert in &mut self.verts {
            vert.normal = Vec3::ZERO;
        }

        // Accumulate face normals
        for face in &self.faces[0..self.face_count] {
            for &vert_idx in &face.vert_idx {
                if (vert_idx as usize) < self.verts.len() {
                    let shade_index = self.verts[vert_idx as usize].shade_index as usize;
                    if shade_index < self.verts.len() {
                        self.verts[shade_index].normal += face.normal;
                    }
                }
            }
        }

        // Smooth with world info
        if let Some(world) = &self.world_info {
            if world.are_meshes_smoothed() {
                for vert in &mut self.verts {
                    if vert.shade_index as usize == vert.unique_index as usize {
                        vert.normal +=
                            world.get_shared_vertex_normal(vert.position, vert.shared_sm_group);
                    }
                }
            }
        }

        // Normalize
        for vert in &mut self.verts {
            let length = vert.normal.length();
            if length > EPSILON {
                vert.normal /= length;
            }
        }

        // Propagate normals to all verts with same shade index
        for idx in 0..self.verts.len() {
            let shade_index = self.verts[idx].shade_index as usize;
            if shade_index < self.verts.len() {
                self.verts[idx].normal = self.verts[shade_index].normal.normalize_or_zero();
            }
        }
    }

    /// Get pass count
    pub fn get_pass_count(&self) -> usize {
        self.pass_count
    }

}

#[cfg(test)]
mod tests {
    use super::*;

}
