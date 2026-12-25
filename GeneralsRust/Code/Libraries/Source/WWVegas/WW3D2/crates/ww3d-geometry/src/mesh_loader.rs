//! Mesh File Format Loading
//!
//! This module provides functionality for loading mesh data from various
//! file formats including OBJ, STL, PLY, and custom WW3D formats.

use crate::mesh_geometry::{MeshMaterial, MeshTriangle, MeshVertex};
use crate::*;
use binrw::BinRead;
use glam::{Vec2, Vec3};
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use ww3d_core::{
    W3DChunkType, W3dChunkHeader, W3dMeshHeader3Struct, W3dTexCoordStruct, W3dTriangleStruct,
    W3dVectorStruct,
};

/// Mesh loader result
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum MeshLoadResult {
    Success(MeshGeometry),
    Error(String),
}

/// Supported mesh file formats
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeshFormat {
    Obj,
    Stl,
    Ply,
    W3d,
}

/// Mesh loader trait
pub trait MeshLoader {
    fn load_from_file(&self, path: &Path) -> MeshLoadResult;
    fn load_from_bytes(&self, data: &[u8]) -> MeshLoadResult;
    fn supported_formats(&self) -> Vec<MeshFormat>;
}

