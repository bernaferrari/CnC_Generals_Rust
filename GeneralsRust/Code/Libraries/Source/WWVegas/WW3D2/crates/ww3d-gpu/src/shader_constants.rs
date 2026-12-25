//! Shader Constants Management
//!
//! This module provides a modern replacement for DX8's register-based shader constants.
//! Instead of setting individual constants by register index, we use structured uniform
//! buffers with named fields.

use crate::{GpuBuffer, GpuError};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;

/// Maximum vertex shader constants (matching DX8 capability)
pub const MAX_VERTEX_SHADER_CONSTANTS: usize = 96;

/// Maximum pixel shader constants (matching DX8 capability)
pub const MAX_PIXEL_SHADER_CONSTANTS: usize = 8;

/// 4-component vector constant (matches DX8 Vector4/D3DXVECTOR4)
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct ShaderConstant {
    pub data: [f32; 4],
}

impl ShaderConstant {
    pub fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { data: [x, y, z, w] }
    }

    pub fn from_vec3(v: [f32; 3], w: f32) -> Self {
        Self {
            data: [v[0], v[1], v[2], w],
        }
    }

    pub fn zero() -> Self {
        Self { data: [0.0; 4] }
    }
}

/// Vertex shader constants buffer
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct VertexShaderConstants {
    /// Constants c0-c95 (96 vec4s)
    pub constants: [ShaderConstant; MAX_VERTEX_SHADER_CONSTANTS],
}

impl VertexShaderConstants {
    pub fn new() -> Self {
        Self {
            constants: [ShaderConstant::zero(); MAX_VERTEX_SHADER_CONSTANTS],
        }
    }

    /// Set a constant by index (matching DX8 API)
    pub fn set_constant(&mut self, index: usize, value: ShaderConstant) {
        if index < MAX_VERTEX_SHADER_CONSTANTS {
            self.constants[index] = value;
        }
    }

    /// Set multiple constants starting at index
    pub fn set_constants(&mut self, start_index: usize, values: &[ShaderConstant]) {
        let end_index = (start_index + values.len()).min(MAX_VERTEX_SHADER_CONSTANTS);
        let count = end_index - start_index;
        self.constants[start_index..end_index].copy_from_slice(&values[..count]);
    }

    /// Get constant by index
    pub fn get_constant(&self, index: usize) -> Option<ShaderConstant> {
        self.constants.get(index).copied()
    }

    /// Convert to bytes for buffer upload
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }
}

impl Default for VertexShaderConstants {
    fn default() -> Self {
        Self::new()
    }
}

/// Pixel shader constants buffer
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct PixelShaderConstants {
    /// Constants c0-c7 (8 vec4s)
    pub constants: [ShaderConstant; MAX_PIXEL_SHADER_CONSTANTS],
}

impl PixelShaderConstants {
    pub fn new() -> Self {
        Self {
            constants: [ShaderConstant::zero(); MAX_PIXEL_SHADER_CONSTANTS],
        }
    }

    pub fn set_constant(&mut self, index: usize, value: ShaderConstant) {
        if index < MAX_PIXEL_SHADER_CONSTANTS {
            self.constants[index] = value;
        }
    }

    pub fn set_constants(&mut self, start_index: usize, values: &[ShaderConstant]) {
        let end_index = (start_index + values.len()).min(MAX_PIXEL_SHADER_CONSTANTS);
        let count = end_index - start_index;
        self.constants[start_index..end_index].copy_from_slice(&values[..count]);
    }

    pub fn get_constant(&self, index: usize) -> Option<ShaderConstant> {
        self.constants.get(index).copied()
    }

    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }
}

impl Default for PixelShaderConstants {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shader_constant_creation() {
        let c = ShaderConstant::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(c.data, [1.0, 2.0, 3.0, 4.0]);

        let c2 = ShaderConstant::from_vec3([1.0, 2.0, 3.0], 4.0);
        assert_eq!(c2.data, [1.0, 2.0, 3.0, 4.0]);

        let c3 = ShaderConstant::zero();
        assert_eq!(c3.data, [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn test_vertex_shader_constants() {
        let mut constants = VertexShaderConstants::new();

        let value = ShaderConstant::new(1.0, 2.0, 3.0, 4.0);
        constants.set_constant(0, value);

        assert_eq!(
            constants.get_constant(0).unwrap().data,
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(
            constants.get_constant(1).unwrap().data,
            [0.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn test_pixel_shader_constants() {
        let mut constants = PixelShaderConstants::new();

        let values = [
            ShaderConstant::new(1.0, 0.0, 0.0, 1.0),
            ShaderConstant::new(0.0, 1.0, 0.0, 1.0),
        ];
        constants.set_constants(0, &values);

        assert_eq!(
            constants.get_constant(0).unwrap().data,
            [1.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(
            constants.get_constant(1).unwrap().data,
            [0.0, 1.0, 0.0, 1.0]
        );
    }

    #[test]
    fn test_constant_sizes() {
        assert_eq!(std::mem::size_of::<ShaderConstant>(), 16);
        assert_eq!(
            std::mem::size_of::<VertexShaderConstants>(),
            16 * MAX_VERTEX_SHADER_CONSTANTS
        );
        assert_eq!(
            std::mem::size_of::<PixelShaderConstants>(),
            16 * MAX_PIXEL_SHADER_CONSTANTS
        );
    }
}
