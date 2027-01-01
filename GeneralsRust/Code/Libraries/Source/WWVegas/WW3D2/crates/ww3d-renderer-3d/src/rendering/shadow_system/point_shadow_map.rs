//! Point Shadow Maps
//!
//! This module provides point light shadow mapping using cube maps.
//! Each point light renders to 6 faces of a cube map for full 360-degree shadows.

use glam::{Mat4, Vec3};
use std::convert::TryInto;
use std::sync::Arc;
use wgpu::{
    CommandEncoder, Device, RenderPass, Texture, TextureView, TextureViewDescriptor,
    TextureViewDimension,
};

/// Cube map face directions
#[derive(Debug, Clone, Copy)]
pub enum CubeFace {
    PositiveX = 0,
    NegativeX = 1,
    PositiveY = 2,
    NegativeY = 3,
    PositiveZ = 4,
    NegativeZ = 5,
}

