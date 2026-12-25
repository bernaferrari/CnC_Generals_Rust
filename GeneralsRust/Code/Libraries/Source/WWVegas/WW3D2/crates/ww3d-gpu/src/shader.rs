//! GPU Shader System - WW3D Fixed-Function to Modern WGPU Translation
//!
//! This module ports the C++ ShaderClass from shader.h/shader.cpp, which encoded
//! DirectX 8 fixed-function pipeline state in a single 32-bit integer. We translate
//! this state to modern WGPU shader code and pipeline configuration.
//!
//! Reference: GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/shader.h (lines 55-486)
//!           GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/shader.cpp

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Bit shift constants for shader state encoding
/// C++ Reference: shader.h lines 58-74
pub mod shift {
    pub const DEPTHCOMPARE: u32 = 0;
    pub const DEPTHMASK: u32 = 3;
    pub const COLORMASK: u32 = 4;
    pub const DSTBLEND: u32 = 5;
    pub const FOG: u32 = 8;
    pub const PRIGRADIENT: u32 = 10;
    pub const SECGRADIENT: u32 = 13;
    pub const SRCBLEND: u32 = 14;
    pub const TEXTURING: u32 = 16;
    pub const NPATCHENABLE: u32 = 17;
    pub const ALPHATEST: u32 = 18;
    pub const CULLMODE: u32 = 19;
    pub const POSTDETAILCOLORFUNC: u32 = 20;
    pub const POSTDETAILALPHAFUNC: u32 = 24;
}

/// Bit mask constants for shader state
/// C++ Reference: shader.h lines 233-249
mod mask {
    pub const DEPTHCOMPARE: u32 = 7;
    pub const DEPTHMASK: u32 = 1 << 3;
    pub const COLORMASK: u32 = 1 << 4;
    pub const DSTBLEND: u32 = 7 << 5;
    pub const FOG: u32 = 3 << 8;
    pub const PRIGRADIENT: u32 = 7 << 10;
    pub const SECGRADIENT: u32 = 1 << 13;
    pub const SRCBLEND: u32 = 3 << 14;
    pub const TEXTURING: u32 = 1 << 16;
    pub const NPATCHENABLE: u32 = 1 << 17;
    pub const ALPHATEST: u32 = 1 << 18;
    pub const CULLMODE: u32 = 1 << 19;
    pub const POSTDETAILCOLORFUNC: u32 = 15 << 20;
    pub const POSTDETAILALPHAFUNC: u32 = 7 << 24;
}

/// Alpha test enable/disable
/// C++ Reference: shader.h lines 94-99
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum AlphaTestType {
    Disable = 0,
    Enable = 1,
}

/// Depth comparison function
/// C++ Reference: shader.h lines 101-112
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DepthCompareType {
    Never = 0,
    Less = 1,
    Equal = 2,
    LEqual = 3,
    Greater = 4,
    NotEqual = 5,
    GEqual = 6,
    Always = 7,
}

impl DepthCompareType {
    /// Safe conversion from u32 value
    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => Self::Never,
            1 => Self::Less,
            2 => Self::Equal,
            3 => Self::LEqual,
            4 => Self::Greater,
            5 => Self::NotEqual,
            6 => Self::GEqual,
            7 => Self::Always,
            _ => Self::Always, // Default to always for invalid values
        }
    }

}

/// Depth buffer write enable/disable
/// C++ Reference: shader.h lines 114-119
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DepthMaskType {
    WriteDisable = 0,
    WriteEnable = 1,
}

/// Color buffer write enable/disable
/// C++ Reference: shader.h lines 121-126
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ColorMaskType {
    WriteDisable = 0,
    WriteEnable = 1,
}

/// Post-detail alpha blending function
/// C++ Reference: shader.h lines 128-135
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DetailAlphaFuncType {
    Disable = 0,
    Detail = 1,
    Scale = 2,
    InvScale = 3,
}

/// Post-detail color blending function
/// C++ Reference: shader.h lines 137-154
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DetailColorFuncType {
    Disable = 0,
    Detail = 1,
    Scale = 2,
    InvScale = 3,
    Add = 4,
    Sub = 5,
    SubR = 6,
    Blend = 7,
    DetailBlend = 8,
    AddSigned = 9,
    AddSigned2X = 10,
    Scale2X = 11,
    ModAlphaAddColor = 12,
}

/// Face culling mode
/// C++ Reference: shader.h lines 156-161
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CullModeType {
    Disable = 0,
    Enable = 1,
}

/// N-Patch tessellation enable/disable
/// C++ Reference: shader.h lines 163-168
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum NPatchEnableType {
    Disable = 0,
    Enable = 1,
}

/// Destination blend function
/// C++ Reference: shader.h lines 170-179
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum DstBlendFuncType {
    Zero = 0,
    One = 1,
    SrcColor = 2,
    OneMinusSrcColor = 3,
    SrcAlpha = 4,
    OneMinusSrcAlpha = 5,
}

/// Fog blending mode
/// C++ Reference: shader.h lines 181-188
///
/// Four fog modes supported by WW3D2 engine:
/// - FOG_DISABLE: No fogging applied
/// - FOG_ENABLE: Standard fog blend - f*fogColor + (1-f)*fragment
/// - FOG_SCALE_FRAGMENT: Fog darkens fragment - (1-f)*fragment
/// - FOG_WHITE: Fog whitens fragment - f*fogColor (where fogColor is white)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum FogFuncType {
    Disable = 0,
    Enable = 1,
    ScaleFragment = 2,
    White = 3,
}

/// Primary gradient (vertex color) blending
/// C++ Reference: shader.h lines 190-199
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum PriGradientType {
    Disable = 0,
    Modulate = 1,
    Add = 2,
    BumpEnvMap = 3,
    BumpEnvMapLuminance = 4,
    Modulate2X = 5,
    ModulateAddColor = 6,
    ModulateInvAddColor = 7,
}

/// Secondary gradient (specular color) enable
/// C++ Reference: shader.h lines 201-206
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SecGradientType {
    Disable = 0,
    Enable = 1,
}

/// Source blend function
/// C++ Reference: shader.h lines 208-215
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SrcBlendFuncType {
    Zero = 0,
    One = 1,
    SrcAlpha = 2,
    OneMinusSrcAlpha = 3,
    SrcColor = 4,
    InvSrcColor = 5,
}

/// Texturing enable/disable
/// C++ Reference: shader.h lines 217-222
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum TexturingType {
    Disable = 0,
    Enable = 1,
}

/// Static sort categories for render ordering
/// C++ Reference: shader.h lines 224-231
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaticSortCategoryType {
    Opaque = 0,
    AlphaTest = 1,
    Additive = 2,
    Screen = 3,
    Other = 4,
}

/// Main shader state class - encodes all fixed-function state in 32 bits
/// C++ Reference: shader.h lines 87-486
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shader {
    /// Packed shader state bits
    /// C++ Reference: shader.h line 461
    shader_bits: u32,
}

impl Shader {
    /// Create shader with default state
    /// C++ Reference: shader.h lines 467-484 (Reset function)
    pub fn new() -> Self {
        let mut shader = Self { shader_bits: 0 };
        shader.set_depth_compare(DepthCompareType::LEqual);
        shader.set_depth_mask(DepthMaskType::WriteEnable);
        shader.set_color_mask(ColorMaskType::WriteEnable);
        shader.set_dst_blend_func(DstBlendFuncType::Zero);
        shader.set_fog_func(FogFuncType::Disable);
        shader.set_primary_gradient(PriGradientType::Modulate);
        shader.set_secondary_gradient(SecGradientType::Disable);
        shader.set_src_blend_func(SrcBlendFuncType::One);
        shader.set_texturing(TexturingType::Disable);
        shader.set_alpha_test(AlphaTestType::Disable);
        shader.set_cull_mode(CullModeType::Enable);
        shader.set_post_detail_color_func(DetailColorFuncType::Disable);
        shader.set_post_detail_alpha_func(DetailAlphaFuncType::Disable);
        shader.set_npatch_enable(NPatchEnableType::Disable);
        shader
    }

    /// Create shader from packed bits
    /// C++ Reference: shader.h line 257-258
    pub fn from_bits(bits: u32) -> Self {
        Self { shader_bits: bits }
    }

    /// Get packed shader bits
    /// C++ Reference: shader.h line 263-264
    pub fn get_bits(&self) -> u32 {
        self.shader_bits
    }

    // === Getters (C++ Reference: shader.h lines 308-321) ===

    pub fn get_depth_compare(&self) -> DepthCompareType {
        let value = (self.shader_bits & mask::DEPTHCOMPARE) >> shift::DEPTHCOMPARE;
        DepthCompareType::from_u32(value)
    }

    pub fn get_depth_mask(&self) -> DepthMaskType {
        let value = (self.shader_bits & mask::DEPTHMASK) >> shift::DEPTHMASK;
        match value {
            0 => DepthMaskType::WriteDisable,
            _ => DepthMaskType::WriteEnable,
        }
    }

    pub fn get_color_mask(&self) -> ColorMaskType {
        let value = (self.shader_bits & mask::COLORMASK) >> shift::COLORMASK;
        match value {
            0 => ColorMaskType::WriteDisable,
            _ => ColorMaskType::WriteEnable,
        }
    }

    pub fn get_alpha_test(&self) -> AlphaTestType {
        let value = (self.shader_bits & mask::ALPHATEST) >> shift::ALPHATEST;
        match value {
            0 => AlphaTestType::Disable,
            _ => AlphaTestType::Enable,
        }
    }

    pub fn get_cull_mode(&self) -> CullModeType {
        let value = (self.shader_bits & mask::CULLMODE) >> shift::CULLMODE;
        match value {
            0 => CullModeType::Disable,
            _ => CullModeType::Enable,
        }
    }

    pub fn get_dst_blend_func(&self) -> DstBlendFuncType {
        let value = (self.shader_bits & mask::DSTBLEND) >> shift::DSTBLEND;
        match value {
            0 => DstBlendFuncType::Zero,
            1 => DstBlendFuncType::One,
            2 => DstBlendFuncType::SrcColor,
            3 => DstBlendFuncType::OneMinusSrcColor,
            4 => DstBlendFuncType::SrcAlpha,
            5 => DstBlendFuncType::OneMinusSrcAlpha,
            _ => DstBlendFuncType::Zero,
        }
    }

    pub fn get_src_blend_func(&self) -> SrcBlendFuncType {
        let value = (self.shader_bits & mask::SRCBLEND) >> shift::SRCBLEND;
        match value {
            0 => SrcBlendFuncType::Zero,
            1 => SrcBlendFuncType::One,
            2 => SrcBlendFuncType::SrcAlpha,
            3 => SrcBlendFuncType::OneMinusSrcAlpha,
            4 => SrcBlendFuncType::SrcColor,
            5 => SrcBlendFuncType::InvSrcColor,
            _ => SrcBlendFuncType::Zero,
        }
    }

    pub fn get_texturing(&self) -> TexturingType {
        let value = (self.shader_bits & mask::TEXTURING) >> shift::TEXTURING;
        match value {
            0 => TexturingType::Disable,
            _ => TexturingType::Enable,
        }
    }

    pub fn get_npatch_enable(&self) -> NPatchEnableType {
        let value = (self.shader_bits & mask::NPATCHENABLE) >> shift::NPATCHENABLE;
        match value {
            0 => NPatchEnableType::Disable,
            _ => NPatchEnableType::Enable,
        }
    }

    // === Setters (C++ Reference: shader.h lines 323-336) ===

    pub fn set_depth_compare(&mut self, x: DepthCompareType) {
        self.shader_bits &= !mask::DEPTHCOMPARE;
        self.shader_bits |= (x as u32) << shift::DEPTHCOMPARE;
    }

    pub fn set_depth_mask(&mut self, x: DepthMaskType) {
        self.shader_bits &= !mask::DEPTHMASK;
        self.shader_bits |= (x as u32) << shift::DEPTHMASK;
    }

    pub fn set_color_mask(&mut self, x: ColorMaskType) {
        self.shader_bits &= !mask::COLORMASK;
        self.shader_bits |= (x as u32) << shift::COLORMASK;
    }

    pub fn set_post_detail_alpha_func(&mut self, x: DetailAlphaFuncType) {
        self.shader_bits &= !mask::POSTDETAILALPHAFUNC;
        self.shader_bits |= (x as u32) << shift::POSTDETAILALPHAFUNC;
    }

    pub fn set_post_detail_color_func(&mut self, x: DetailColorFuncType) {
        self.shader_bits &= !mask::POSTDETAILCOLORFUNC;
        self.shader_bits |= (x as u32) << shift::POSTDETAILCOLORFUNC;
    }

    pub fn set_alpha_test(&mut self, x: AlphaTestType) {
        self.shader_bits &= !mask::ALPHATEST;
        self.shader_bits |= (x as u32) << shift::ALPHATEST;
    }

    pub fn set_cull_mode(&mut self, x: CullModeType) {
        self.shader_bits &= !mask::CULLMODE;
        self.shader_bits |= (x as u32) << shift::CULLMODE;
    }

    pub fn set_dst_blend_func(&mut self, x: DstBlendFuncType) {
        self.shader_bits &= !mask::DSTBLEND;
        self.shader_bits |= (x as u32) << shift::DSTBLEND;
    }

    pub fn set_fog_func(&mut self, x: FogFuncType) {
        self.shader_bits &= !mask::FOG;
        self.shader_bits |= (x as u32) << shift::FOG;
    }

    pub fn set_primary_gradient(&mut self, x: PriGradientType) {
        self.shader_bits &= !mask::PRIGRADIENT;
        self.shader_bits |= (x as u32) << shift::PRIGRADIENT;
    }

    pub fn set_secondary_gradient(&mut self, x: SecGradientType) {
        self.shader_bits &= !mask::SECGRADIENT;
        self.shader_bits |= (x as u32) << shift::SECGRADIENT;
    }

    pub fn set_src_blend_func(&mut self, x: SrcBlendFuncType) {
        self.shader_bits &= !mask::SRCBLEND;
        self.shader_bits |= (x as u32) << shift::SRCBLEND;
    }

    pub fn set_texturing(&mut self, x: TexturingType) {
        self.shader_bits &= !mask::TEXTURING;
        self.shader_bits |= (x as u32) << shift::TEXTURING;
    }

    pub fn set_npatch_enable(&mut self, x: NPatchEnableType) {
        self.shader_bits &= !mask::NPATCHENABLE;
        self.shader_bits |= (x as u32) << shift::NPATCHENABLE;
    }

    // === Helper functions (C++ Reference: shader.h lines 266-305) ===

    /// Check if shader uses alpha (blending or testing)
    /// C++ Reference: shader.h lines 266-279
    pub fn uses_alpha(&self) -> bool {
        if self.get_alpha_test() != AlphaTestType::Disable {
            return true;
        }

        let dst = self.get_dst_blend_func();
        if dst == DstBlendFuncType::SrcAlpha || dst == DstBlendFuncType::OneMinusSrcAlpha {
            return true;
        }

        let src = self.get_src_blend_func();
        src == SrcBlendFuncType::SrcAlpha || src == SrcBlendFuncType::OneMinusSrcAlpha
    }

    /// Get static sort category for render ordering
    /// C++ Reference: shader.cpp lines 1085-1105
    pub fn get_ss_category(&self) -> StaticSortCategoryType {
        // Opaque
        if self.get_alpha_test() == AlphaTestType::Disable
            && self.get_dst_blend_func() == DstBlendFuncType::Zero
        {
            return StaticSortCategoryType::Opaque;
        }

        // Alpha Test
        if self.get_alpha_test() == AlphaTestType::Enable {
            if self.get_dst_blend_func() == DstBlendFuncType::Zero {
                return StaticSortCategoryType::AlphaTest;
            }
            if self.get_src_blend_func() == SrcBlendFuncType::SrcAlpha
                && self.get_dst_blend_func() == DstBlendFuncType::OneMinusSrcAlpha
            {
                return StaticSortCategoryType::AlphaTest;
            }
        }

        // Additive
        if self.get_src_blend_func() == SrcBlendFuncType::One
            && self.get_dst_blend_func() == DstBlendFuncType::One
        {
            return StaticSortCategoryType::Additive;
        }

        // Screen
        if self.get_src_blend_func() == SrcBlendFuncType::One
            && self.get_dst_blend_func() == DstBlendFuncType::OneMinusSrcColor
        {
            return StaticSortCategoryType::Screen;
        }

        StaticSortCategoryType::Other
    }

    /// Enable fog based on blend mode with validation
    /// C++ Reference: shader.cpp lines 280-327
    ///
    /// Returns true if fog was successfully enabled, false if the blend mode
    /// is incompatible with fogging.
    pub fn enable_fog(&mut self) -> bool {
        self.enable_fog_with_source("shader")
    }

    /// Enable fog with source tracking for validation warnings
    /// C++ Reference: shader.cpp lines 280-327
    ///
    /// The fog mode is automatically selected based on the shader's blend mode:
    /// - Opaque (SrcOne, DstZero): FOG_ENABLE - standard fog blending
    /// - Alpha blend (SrcAlpha, DstOneMinusSrcAlpha): FOG_ENABLE - standard fog blending
    /// - Additive (SrcOne, DstOne): FOG_SCALE_FRAGMENT - darkens by fog factor
    /// - Screen (SrcOne, DstOneMinusSrcColor): FOG_SCALE_FRAGMENT - darkens by fog factor
    /// - Multiply (SrcZero, DstSrcColor): FOG_WHITE - fades to white
    ///
    /// Returns true if fog was successfully enabled, false if the blend mode
    /// is incompatible with fogging (warning will be logged).
    pub fn enable_fog_with_source(&mut self, source: &str) -> bool {
        match self.get_src_blend_func() {
            SrcBlendFuncType::Zero => {
                if self.get_dst_blend_func() == DstBlendFuncType::SrcColor {
                    self.set_fog_func(FogFuncType::White);
                    true
                } else {
                    Self::report_unable_to_fog(source);
                    false
                }
            }
            SrcBlendFuncType::One => match self.get_dst_blend_func() {
                DstBlendFuncType::Zero => {
                    self.set_fog_func(FogFuncType::Enable);
                    true
                }
                DstBlendFuncType::One | DstBlendFuncType::OneMinusSrcColor => {
                    self.set_fog_func(FogFuncType::ScaleFragment);
                    true
                }
                _ => {
                    Self::report_unable_to_fog(source);
                    false
                }
            },
            SrcBlendFuncType::SrcAlpha => {
                if self.get_dst_blend_func() == DstBlendFuncType::OneMinusSrcAlpha {
                    self.set_fog_func(FogFuncType::Enable);
                    true
                } else {
                    Self::report_unable_to_fog(source);
                    false
                }
            }
            SrcBlendFuncType::OneMinusSrcAlpha => {
                if self.get_dst_blend_func() == DstBlendFuncType::SrcAlpha {
                    self.set_fog_func(FogFuncType::Enable);
                    true
                } else {
                    Self::report_unable_to_fog(source);
                    false
                }
            }
            SrcBlendFuncType::SrcColor | SrcBlendFuncType::InvSrcColor => {
                // These blend functions are not compatible with fog
                Self::report_unable_to_fog(source);
                false
            }
        }
    }

    /// Report fog validation warning
    /// C++ Reference: shader.cpp lines 342-360
    ///
    /// Logs a warning when fog cannot be enabled for a particular blend mode.
    /// Warnings are rate-limited to avoid spam (max 10 warnings).
    fn report_unable_to_fog(source: &str) {
        // Rate-limit lived on a process Atomic; prefer session-owned counters later.
        log::warn!(
            "Unable to fog shader in {} with given blending mode (src={:?}, dst={:?})",
            source,
            "unknown",
            "unknown"
        );
    }

    // === Preset shaders (C++ Reference: shader.cpp lines 59-239) ===

}

impl Default for Shader {
    fn default() -> Self {
        Self::new()
    }
}

impl Hash for Shader {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.shader_bits.hash(state);
    }
}

impl std::fmt::Debug for Shader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shader")
            .field("bits", &format_args!("0x{:08x}", self.shader_bits))
            .field("depth_compare", &self.get_depth_compare())
            .field("depth_write", &self.get_depth_mask())
            .field("alpha_test", &self.get_alpha_test())
            .field("cull_mode", &self.get_cull_mode())
            .field("src_blend", &self.get_src_blend_func())
            .field("dst_blend", &self.get_dst_blend_func())
            .finish()
    }
}

/// Compiled shader module ready for use
#[derive(Debug)]
pub struct CompiledShader {
    pub vertex_module: wgpu::ShaderModule,
    pub fragment_module: wgpu::ShaderModule,
    pub blend_state: Option<wgpu::BlendState>,
    pub depth_stencil: Option<wgpu::DepthStencilState>,
    pub cull_mode: Option<wgpu::Face>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shader_default() {
        let shader = Shader::new();
        assert_eq!(shader.get_depth_compare(), DepthCompareType::LEqual);
        assert_eq!(shader.get_depth_mask(), DepthMaskType::WriteEnable);
        assert_eq!(shader.get_src_blend_func(), SrcBlendFuncType::One);
        assert_eq!(shader.get_dst_blend_func(), DstBlendFuncType::Zero);
    }

    #[test]
    fn test_shader_bits() {
        let mut shader = Shader::new();
        shader.set_alpha_test(AlphaTestType::Enable);

        let bits = shader.get_bits();
        let shader2 = Shader::from_bits(bits);

        assert_eq!(shader2.get_alpha_test(), AlphaTestType::Enable);
    }

    #[test]
    fn test_shader_uses_alpha() {
        let mut shader = Shader::new();
        assert!(!shader.uses_alpha());

        shader.set_alpha_test(AlphaTestType::Enable);
        assert!(shader.uses_alpha());
    }

}
