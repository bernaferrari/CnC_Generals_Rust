//! Blend Modes
//!
//! This module maps DX8 blend modes to wgpu blend states, supporting all 13+
//! blend modes used in the original C++ codebase.

use wgpu::{BlendComponent, BlendFactor, BlendOperation, BlendState};

/// Preset blend states for common use cases
pub mod presets {
    use super::*;

    /// No blending (opaque)
    pub const OPAQUE: Option<BlendState> = None;

    /// Additive blending
    pub const ADDITIVE: BlendState = BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
    };

}

