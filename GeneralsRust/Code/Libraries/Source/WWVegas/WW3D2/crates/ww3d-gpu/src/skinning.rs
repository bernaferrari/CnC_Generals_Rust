//! GPU Skinning System
//!
//! This module implements skeletal animation skinning on the GPU using WGSL shaders.
//! Port of skinning.cpp (lines 80-150) shader generation logic.

use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;

