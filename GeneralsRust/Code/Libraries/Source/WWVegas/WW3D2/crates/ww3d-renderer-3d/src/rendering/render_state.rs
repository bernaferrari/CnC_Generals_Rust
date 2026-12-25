//! Render state caching system
//!
//! Minimizes GPU state changes by caching current state and only applying
//! changes when necessary. This is critical for performance as GPU state
//! changes are expensive operations.

use crate::rendering::shader_system::shader::{
    AlphaTestType, CullModeType, DepthCompareType, DepthMaskType, DstBlendFuncType, FogFuncType,
    ShaderClass, SrcBlendFuncType,
};

/// Handle to a texture (for state tracking)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureHandle(pub u64);

/// Blend mode state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlendMode {
    pub src_blend: SrcBlendFuncType,
    pub dst_blend: DstBlendFuncType,
    pub enabled: bool,
}

impl BlendMode {
    /// Create opaque blend mode (no blending)
    pub fn opaque() -> Self {
        Self {
            src_blend: SrcBlendFuncType::One,
            dst_blend: DstBlendFuncType::Zero,
            enabled: false,
        }
    }

    /// Create alpha blend mode
    pub fn alpha() -> Self {
        Self {
            src_blend: SrcBlendFuncType::SrcAlpha,
            dst_blend: DstBlendFuncType::InvSrcAlpha,
            enabled: true,
        }
    }

    /// Create additive blend mode
    pub fn additive() -> Self {
        Self {
            src_blend: SrcBlendFuncType::One,
            dst_blend: DstBlendFuncType::One,
            enabled: true,
        }
    }

}

/// Culling state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CullMode {
    pub enabled: bool,
    pub cull_backface: bool,
}

impl CullMode {
    /// Create default cull mode (backface culling enabled)
    pub fn default() -> Self {
        Self {
            enabled: true,
            cull_backface: true,
        }
    }

}

/// Alpha test state
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlphaTest {
    pub enabled: bool,
    pub reference: f32,
}

impl AlphaTest {
    /// Create disabled alpha test
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            reference: 0.0,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_mode_equality() {
        let opaque1 = BlendMode::opaque();
        let opaque2 = BlendMode::opaque();
        assert_eq!(opaque1, opaque2);

        let alpha = BlendMode::alpha();
        assert_ne!(opaque1, alpha);
    }

}
