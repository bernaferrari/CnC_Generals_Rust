//! # Height Map System
//!
//! Handles terrain height data loading, processing, and querying.
//! Supports multiple formats including .hmp, .tga, and .raw files.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
use glam::Vec3;
use image::{DynamicImage, ImageBuffer, Luma};

use super::textures::{BlendTileInfo, FLIPPED_MASK, INVERTED_MASK, TileData};
use super::{TerrainError, TerrainResult};

mod blend_and_shore;
mod loading;
mod mesh_and_mod;
mod sampling;
mod uv_and_cliff;

#[cfg(test)]
mod tests;

pub const K_MIN_HEIGHT: u8 = 0;
pub const K_MAX_HEIGHT: u8 = 255;
pub const NUM_SOURCE_TILES: usize = 1024;
pub const NUM_BLEND_TILES: usize = 16192;

const K_HORIZ: usize = 0;
const K_VERT: usize = 1;
const K_LDIAG: usize = 2;
const K_RDIAG: usize = 3;
const K_LLDIAG: usize = 4;
const K_LRDIAG: usize = 5;
const K_DIR_MOD: u8 = 0x05;
const K_INV: usize = 6;
const NUM_ALPHA_TILES: usize = 12;

/// Result of C++ `WorldHeightMap::getExtraAlphaUVData`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExtraAlphaUvData {
    pub u: [f32; 4],
    pub v: [f32; 4],
    pub alpha: [u8; 4],
    pub need_flip: bool,
    pub cliff: bool,
}

impl Default for ExtraAlphaUvData {
    fn default() -> Self {
        Self {
            u: [0.0, 1.0, 1.0, 0.0],
            v: [0.0, 0.0, 1.0, 1.0],
            alpha: [0; 4],
            need_flip: false,
            cliff: false,
        }
    }
}

/// One GPU extra-blend vertex (Y-up: x, height, z).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExtraBlendDrawVertex {
    pub position: [f32; 3],
    pub tex_coords: [f32; 2],
    pub color: [f32; 4],
}

/// Two-triangle extra-blend overlay mesh (C++ second 3-way pass).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtraBlendDrawMesh {
    pub vertices: Vec<ExtraBlendDrawVertex>,
    pub indices: Vec<u32>,
    pub tile_count: usize,
}

impl ExtraBlendDrawMesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() || self.indices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn index_count(&self) -> usize {
        self.indices.len()
    }
}

/// C++ `TCliffInfo` — per-cell mutant/flip UVs for steep faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TCliffInfo {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub u2: f32,
    pub v2: f32,
    pub u3: f32,
    pub v3: f32,
    pub flip: bool,
    pub mutant: bool,
    pub tile_index: i32,
}

impl Default for TCliffInfo {
    fn default() -> Self {
        Self {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 0.0,
            u2: 1.0,
            v2: 1.0,
            u3: 0.0,
            v3: 1.0,
            flip: false,
            mutant: false,
            tile_index: 0,
        }
    }
}

/// Result of C++ `WorldHeightMap::getUVForTileIndex`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeightMapUvData {
    pub u: [f32; 4],
    pub v: [f32; 4],
    pub flip: bool,
    pub stretched: bool,
}

impl Default for HeightMapUvData {
    fn default() -> Self {
        Self {
            u: [0.0, 1.0, 1.0, 0.0],
            v: [1.0, 1.0, 0.0, 0.0],
            flip: false,
            stretched: false,
        }
    }
}

/// C++ `shoreLineTileInfo` — cell that straddles the water plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShoreLineTile {
    pub packed_xy: u32,
    pub verts: [[f32; 3]; 4],
    pub t: [f32; 4],
    /// C++ `m_map->getQuickFlipState(x,y)` at this cell (BaseHeightMap.cpp:2542):
    /// the terrain triangulation diagonal the feather quad must follow.
    pub flip: bool,
}

/// Height map data structure
#[derive(Debug, Clone)]
pub struct HeightMap {
    /// Width of the heightmap in samples
    pub width: u32,

    /// Height of the heightmap in samples
    pub height: u32,

    /// Height data as normalized floats (0.0 to 1.0)
    pub heights: Vec<f32>,

    /// Maximum height value in world units
    pub max_height: f32,

    /// Scale factor for converting heightmap coordinates to world coordinates
    pub scale: f32,

    /// Minimum height value
    pub min_height: f32,

    /// Height range (max - min)
    pub height_range: f32,

    pub border_size: i32,

    pub tile_ndxes: Vec<i16>,
    pub blend_tile_ndxes: Vec<i16>,
    /// C++ `m_extraBlendTileNdxes` — second blend overlay, parallel to `blend_tile_ndxes`.
    pub extra_blend_tile_ndxes: Vec<i16>,
    /// C++ `m_blendedTiles` used by extra-blend UV/alpha/flip.
    pub blended_tiles: Vec<BlendTileInfo>,
    /// C++ `m_extraBlendedTiles` fallback for extra-blend info.
    pub extra_blended_tiles: Vec<BlendTileInfo>,
    /// C++ `m_cliffInfo` — index 0 unused.
    pub cliff_info: Vec<TCliffInfo>,
    /// C++ `m_cliffInfoNdxes` parallel to `tile_ndxes`.
    pub cliff_info_ndxes: Vec<i16>,
    pub adjust_cliff_textures: bool,
    pub draw_origin_x: i32,
    pub draw_origin_y: i32,
    pub draw_width: i32,
    pub draw_height: i32,
}

/// Height modification operation
#[derive(Debug, Clone, Copy)]
pub enum HeightModOperation {
    Raise,
    Lower,
    Flatten(f32), // Target height
    Smooth,
}

/// Vertex data for heightmap mesh generation
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct HeightMapVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tex_coords: [f32; 2],
}

/// Heightmap statistics
#[derive(Debug, Clone)]
pub struct HeightMapStats {
    pub width: u32,
    pub height: u32,
    pub min_height: f32,
    pub max_height: f32,
    pub average_height: f32,
    pub scale: f32,
    pub memory_usage: usize,
}

/// C++ `m_extraBlendTilePositions[n] = i | (j << 16)` for cells with extra blend.
pub fn collect_extra_blend_tile_positions(
    width: i32,
    height: i32,
    extra_blend_tile_ndxes: &[i16],
) -> Vec<u32> {
    if width < 2 || height < 2 {
        return Vec::new();
    }
    let mut positions = Vec::new();
    for j in 0..(height - 1) {
        for i in 0..(width - 1) {
            let ndx = (j * width + i) as usize;
            if extra_blend_tile_ndxes.get(ndx).copied().unwrap_or(0) > 0 {
                positions.push((i as u32) | ((j as u32) << 16));
            }
        }
    }
    positions
}
