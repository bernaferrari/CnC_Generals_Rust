// GNU General Public License v3.0 - See LICENSE file for details
// Command & Conquer Generals Zero Hour(tm)
// Copyright 2025 Electronic Arts Inc.
//
// Complete port of MeshMatDescClass from C++ (meshmatdesc.h/cpp)
// Original: meshmatdesc.h lines 38-494, meshmatdesc.cpp lines 38-987

use super::mesh_geometry::ShareBuffer;
use super::shader_system::shader::ShaderClass;
use crate::material_system::VertexMaterialClass;
use crate::texture_system::TextureClass;
use glam::Vec2;
use std::sync::Arc;

/// Maximum number of rendering passes
/// C++: MAX_PASSES (meshmatdesc.h line 68)
pub const MAX_PASSES: usize = 4;

/// Maximum number of texture stages per pass
/// C++: MAX_TEX_STAGES (meshmatdesc.h line 69)
pub const MAX_TEX_STAGES: usize = 2;

/// Color source type for vertex materials
/// C++: VertexMaterialClass::ColorSourceType (vertmaterial.h)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSourceType {
    Material,
    Color1,
    Color2,
}

