//! WGPU Vertex Format Definitions
//!
//! This module provides WGPU-compatible vertex format definitions that mirror
//! the DirectX8 FVF (Flexible Vertex Format) system from dx8fvf.h

use crate::core::error::{Error, Result};
use bytemuck::{Pod, Zeroable};
use wgpu::{VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};

/// Vertex format flags (equivalent to DirectX8 FVF flags)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VertexFormatFlags {
    /// Position only (X, Y, Z)
    Xyz = 0x002,
    /// Position with normal (X, Y, Z, NX, NY, NZ)
    Xyzn = 0x042,
    /// Position, normal, 1 texture coordinate
    XyznUv1 = 0x242,
    /// Position, normal, 2 texture coordinates
    XyznUv2 = 0x442,
    /// Position, normal, diffuse color, 1 texture coordinate
    XyznDUv1 = 0x342,
    /// Position, normal, diffuse color, 2 texture coordinates
    XyznDUv2 = 0x542,
    /// Position, diffuse color, 1 texture coordinate
    XyzDUv1 = 0x142,
    /// Position, diffuse color, 2 texture coordinates
    XyzDUv2 = 0x1342,
    /// Position, 1 texture coordinate
    XyzUv1 = 0x1142,
    /// Position, 2 texture coordinates
    XyzUv2 = 0x1242,
    /// Position, normal, diffuse, tangent space (4 texture coordinates)
    XyznDUv1Tg3 = 0x3742,
    /// Position, normal, displacement mapping (3 texture coordinates)
    XyznUv2Dmap = 0x3462,
    /// Position, normal, diffuse, cube mapping
    XyznDCubemap = 0x2342,
}

