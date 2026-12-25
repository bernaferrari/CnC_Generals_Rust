//! Effects Integration Module
//!
//! This module provides integration between ww3d-effects and ww3d-renderer-3d,
//! enabling particle systems, decals, and other effects to render correctly.

use crate::Renderer;
use crate::rendering::mesh_system::MeshClass;
use std::sync::Arc;
use ww3d_core::errors::W3DResult;

/// Blend mode for effects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    /// Standard alpha blending
    AlphaBlend,
    /// Additive blending (for glows, fire)
    Additive,
    /// Multiplicative blending (for darkening effects)
    Multiplicative,
    /// No blending (opaque)
    Opaque,
    /// Premultiplied alpha
    PremultipliedAlpha,
}

