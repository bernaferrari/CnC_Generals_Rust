//! W3D Mesh Management System

use super::W3DResult;
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use thiserror::Error;
use wgpu::{Buffer, BufferUsages, Device, util::DeviceExt};

#[derive(Error, Debug)]
pub enum W3DMeshError {
    #[error("Mesh creation failed: {0}")]
    CreationFailed(String),
    #[error("Invalid mesh data: {0}")]
    InvalidData(String),
}

/// W3D Vertex data
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct W3DVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub bone_indices: [u32; 4],
    pub bone_weights: [f32; 4],
}

/// W3D Mesh
pub struct W3DMesh {
    vertex_buffer: Buffer,
    index_buffer: Buffer,
    vertex_count: u32,
    index_count: u32,
    material_id: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex() -> W3DVertex {
        W3DVertex {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
            bone_indices: [0; 4],
            bone_weights: [0.0; 4],
        }
    }

}
