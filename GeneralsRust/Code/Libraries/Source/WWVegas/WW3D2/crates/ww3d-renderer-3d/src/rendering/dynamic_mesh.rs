//! Dynamic Mesh System - Runtime mesh deformation
//!
//! This module provides the DynamicMeshClass functionality from C++ WW3D2,
//! allowing runtime mesh modification for effects like tank treads, building
//! destruction, water surfaces, and other dynamic geometry.

use crate::bounding_volumes::aabox::AABoxClass;
use crate::material_system::VertexMaterialClass;
use crate::rendering::shader_system::shader::ShaderClass;
use crate::texture_system::TextureClass;
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::sync::Arc;
use ww3d_collision::bounding_volumes::sphere::SphereClass;

const MAX_PASSES: usize = 4;

