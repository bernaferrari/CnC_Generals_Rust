//! Text drawing utilities mirroring the legacy WW3D TextDrawClass.
//!
//! This module emulates the behaviour of the original C++ TextDraw system while
//! emitting geometry through the modern Render2D batching layer.

use crate::rendering::render2d::{Rect, Render2D, Render2DGpuContext};
use crate::rendering::render2d::font3d::Font3DInstance;
use crate::rendering::shader_system::{
    CullModeType, DepthCompareType, DepthMaskType, DstBlendFuncType, ShaderClass, SrcBlendFuncType,
    TexturingType,
};
use glam::{Vec2, Vec3};

