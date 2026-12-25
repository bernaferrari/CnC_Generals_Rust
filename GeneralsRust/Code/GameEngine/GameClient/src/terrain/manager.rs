//! # Terrain Manager
//!
//! Central coordinator for terrain operations including heightmap loading,
//! chunk management, and terrain modifications.

use glam::{Mat4, Vec3};
use log::warn;
use std::path::Path;

use super::{
    HeightMap, TerrainConfig, TerrainError, TerrainModification, TerrainStats, TerrainVisual,
    chunk::ChunkManager, height_map::HeightModOperation, terrain_visual::get_terrain_visual,
};
use crate::system::SubsystemInterface;

