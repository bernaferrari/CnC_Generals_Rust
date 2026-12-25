//! 2D Render Sentence System
//!
//! This module implements the legacy WW3D Render2DSentence system on top of the
//! modern wgpu-based Render2D helpers. The goal is to preserve the original C++
//! behaviour (word wrapping, clipping, shader control, batching per texture)
//! while exposing a safe, ergonomic Rust API.

use crate::rendering::render2d::font3d::Font3DData;
use crate::rendering::render2d::{Rect, Render2D, Render2DGpuContext};
use crate::rendering::shader_system::{
    DstBlendFuncType, PriGradientType, SecGradientType, ShaderClass, SrcBlendFuncType,
};
use glam::Vec2;
use std::sync::Arc;

fn offset_rect(rect: Rect, offset: Vec2) -> Rect {
    Rect::new(
        rect.left + offset.x,
        rect.top + offset.y,
        rect.right + offset.x,
        rect.bottom + offset.y,
    )
}

