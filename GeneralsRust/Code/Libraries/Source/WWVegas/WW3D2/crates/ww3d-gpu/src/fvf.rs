//! Flexible Vertex Format (FVF) System
//!
//! This module provides DirectX 8 FVF compatibility by translating FVF codes
//! into wgpu VertexBufferLayout structures. It supports all common vertex formats
//! used in the original C++ codebase.

use bytemuck::{Pod, Zeroable};
use std::mem;
use wgpu::{VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};

// Vertex structure definitions matching C++ FVF formats

/// Position + Normal + Diffuse + 2 UVs (XYZNDUV2) - Dynamic buffer format
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct VertexXYZNDUV2 {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub diffuse: u32,
    pub texcoord0: [f32; 2],
    pub texcoord1: [f32; 2],
}

impl VertexXYZNDUV2 {
    pub fn layout<'a>() -> VertexBufferLayout<'a> {
        const ATTRIBUTES: &[VertexAttribute] = &[
            VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: VertexFormat::Float32x3,
            },
            VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: VertexFormat::Float32x3,
            },
            VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: VertexFormat::Unorm8x4,
            },
            VertexAttribute {
                offset: 28,
                shader_location: 3,
                format: VertexFormat::Float32x2,
            },
            VertexAttribute {
                offset: 36,
                shader_location: 4,
                format: VertexFormat::Float32x2,
            },
        ];

        VertexBufferLayout {
            array_stride: mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: VertexStepMode::Vertex,
            attributes: ATTRIBUTES,
        }
    }
}

