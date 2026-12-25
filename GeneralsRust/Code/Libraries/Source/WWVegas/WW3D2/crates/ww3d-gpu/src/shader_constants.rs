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

