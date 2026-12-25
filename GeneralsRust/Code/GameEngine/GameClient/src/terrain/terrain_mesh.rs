//! # Terrain Mesh System
//!
//! Handles terrain mesh generation, LOD management, and tile-based rendering.
//! Creates optimized triangle meshes from heightmap data with multiple detail levels.

use std::collections::HashMap;

use wgpu::{Buffer, Device, Queue, RenderPass};

use glam::{Mat4, Vec3};

use super::{
    ChunkId, HeightMap, TerrainConfig, TerrainError, TerrainLOD, TerrainResult,
    calculate_terrain_lod,
};

