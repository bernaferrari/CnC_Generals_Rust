//! Animation Evaluator - Bridge between playback controller and HCompressedAnimClass
//!
//! This module bridges AnimationPlayback with the ww3d-animation crate's skeletal
//! animation system (HCompressedAnimClass, HTreeClass). It handles:
//!
//! - Bone transform evaluation at current playback frame
//! - Skeleton hierarchy application
//! - GPU skinning data generation
//! - Animation blending and state management

use glam::{Mat4, Quat, Vec3};

use ww3d_animation::{HAnimClass, HCompressedAnimClass, HTreeClass};

/// Blend modes for combining animations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    /// Replace: Use only primary or secondary based on factor
    Replace,
    /// Additive: Add primary + (secondary * factor)
    Additive,
    /// Multiplicative: primary * (secondary * factor)
    Multiplicative,
    /// Lerp: Linear interpolation
    Lerp,
}

