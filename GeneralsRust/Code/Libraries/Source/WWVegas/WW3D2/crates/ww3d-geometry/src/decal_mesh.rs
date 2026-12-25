//! Decal Mesh System
//!
//! This module provides decal functionality for applying textures/decals
//! to surfaces, similar to the C++ DecalMeshClass.

use crate::mesh_mat_desc::Texture;
use crate::render_info::RenderInfoClass;
use crate::*;
use glam::{Mat4, Vec2, Vec3};
use std::rc::Rc;

/// Individual decal data
#[derive(Debug, Clone)]
pub struct Decal {
    pub id: usize,
    pub position: Vec3,
    pub normal: Vec3,
    pub size: f32,
    pub texture: Rc<Texture>,
    pub triangles: Vec<usize>, // Indices of triangles affected by this decal
    pub vertices: Vec<Vec3>,
    pub tex_coords: Vec<Vec2>,
}

