// Sort level constants for static sorting
// C++ Reference: w3d_file.h lines 1195-1199
/// No sorting required (for opaque and alpha-tested objects)
pub const SORT_LEVEL_NONE: u32 = 0;
/// Maximum sort level value
pub const MAX_SORT_LEVEL: u32 = 32;
/// Sort bin 1 - default for transparent objects (priority 20)
pub const SORT_LEVEL_BIN1: u32 = 20;
/// Sort bin 2 - screen blend objects (priority 15)
pub const SORT_LEVEL_BIN2: u32 = 15;
/// Sort bin 3 - additive blend objects (priority 10, rendered last)
pub const SORT_LEVEL_BIN3: u32 = 10;

// Bit shift constants for shader settings (packed into ShaderClass::bits)
//
// NOTE: These are *internal* runtime bits for the ShaderClass state cache, not the on-disk
// `W3dShaderStruct` layout. They must be non-overlapping and wide enough to represent all enum
// variants used by the public setters/getters.
pub const SHIFT_DEPTHCOMPARE: u32 = 0; // 3 bits
pub const SHIFT_DEPTHMASK: u32 = 3; // 1 bit
pub const SHIFT_COLORMASK: u32 = 4; // 1 bit
pub const SHIFT_DSTBLEND: u32 = 5; // 3 bits
pub const SHIFT_FOG: u32 = 8; // 2 bits
pub const SHIFT_PRIGRADIENT: u32 = 10; // 3 bits
pub const SHIFT_SECGRADIENT: u32 = 13; // 1 bit
pub const SHIFT_SRCBLEND: u32 = 14; // 2 bits
pub const SHIFT_TEXTURING: u32 = 16; // 1 bit
pub const SHIFT_NPATCHENABLE: u32 = 17; // 1 bit
pub const SHIFT_ALPHATEST: u32 = 18; // 1 bit
pub const SHIFT_CULLMODE: u32 = 19; // 1 bit
pub const SHIFT_POSTDETAILCOLORFUNC: u32 = 20; // 4 bits
pub const SHIFT_POSTDETAILALPHAFUNC: u32 = 24; // 3 bits

// Bit masks for shader state categories (from C++ shader.cpp)
// These allow differential state application - only update changed categories
pub const MASK_DEPTHCOMPARE: u32 = ((1 << 3) - 1) << SHIFT_DEPTHCOMPARE;
pub const MASK_DEPTHMASK: u32 = ((1 << 1) - 1) << SHIFT_DEPTHMASK;
pub const MASK_COLORMASK: u32 = ((1 << 1) - 1) << SHIFT_COLORMASK;
pub const MASK_DSTBLEND: u32 = ((1 << 3) - 1) << SHIFT_DSTBLEND;
pub const MASK_FOG: u32 = ((1 << 2) - 1) << SHIFT_FOG;
pub const MASK_PRIGRADIENT: u32 = ((1 << 3) - 1) << SHIFT_PRIGRADIENT;
pub const MASK_SECGRADIENT: u32 = ((1 << 1) - 1) << SHIFT_SECGRADIENT;
pub const MASK_SRCBLEND: u32 = ((1 << 2) - 1) << SHIFT_SRCBLEND;
pub const MASK_TEXTURING: u32 = ((1 << 1) - 1) << SHIFT_TEXTURING;
pub const MASK_NPATCHENABLE: u32 = ((1 << 1) - 1) << SHIFT_NPATCHENABLE;
pub const MASK_ALPHATEST: u32 = ((1 << 1) - 1) << SHIFT_ALPHATEST;
pub const MASK_CULLMODE: u32 = ((1 << 1) - 1) << SHIFT_CULLMODE;
pub const MASK_POSTDETAILCOLORFUNC: u32 = ((1 << 4) - 1) << SHIFT_POSTDETAILCOLORFUNC;
pub const MASK_POSTDETAILALPHAFUNC: u32 = ((1 << 2) - 1) << SHIFT_POSTDETAILALPHAFUNC;

// Shader construction macro - converted to function
pub fn shade_const(
    depth_compare: u32,
    depth_mask: u32,
    color_mask: u32,
    src_blend: u32,
    dst_blend: u32,
    fog: u32,
    pri_grad: u32,
    sec_grad: u32,
    texture: u32,
    alpha_test: u32,
    cullmode: u32,
    post_det_color: u32,
    post_det_alpha: u32,
) -> u32 {
    (depth_compare << SHIFT_DEPTHCOMPARE)
        | (depth_mask << SHIFT_DEPTHMASK)
        | (color_mask << SHIFT_COLORMASK)
        | (dst_blend << SHIFT_DSTBLEND)
        | (fog << SHIFT_FOG)
        | (pri_grad << SHIFT_PRIGRADIENT)
        | (sec_grad << SHIFT_SECGRADIENT)
        | (src_blend << SHIFT_SRCBLEND)
        | (texture << SHIFT_TEXTURING)
        | (alpha_test << SHIFT_ALPHATEST)
        | (cullmode << SHIFT_CULLMODE)
        | (post_det_color << SHIFT_POSTDETAILCOLORFUNC)
        | (post_det_alpha << SHIFT_POSTDETAILALPHAFUNC)
}

// Placeholder for W3dMaterial3Struct
pub struct W3dMaterial3Struct;

// Placeholder for StringClass
pub struct StringClass(pub String);

impl StringClass {
    pub fn new(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// Shader type enumeration for WGSL shader selection
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShaderType {
    Opaque,
    Alpha,
    Additive,
    Decal,
    Line,
    Skinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialBlendMode {
    Opaque,
    Alpha,
    Additive,
    Decal,
    Multiply, // Dst * Src (darken blend)
    Screen,   // 1 - (1-Dst) * (1-Src) (lighten blend)
}

/// Static sort categories for render ordering
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaticSortCategoryType {
    Opaque = 0,
    AlphaTest = 1,
    Additive = 2,
    Screen = 3,
    Other = 4,
}

/// Shader enumerations
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AlphaTestType {
    Disable = 0, // disable alpha testing (default)
    Enable,      // enable alpha testing
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthCompareType {
    Never = 0, // pass never
    Less,      // pass if incoming less than stored
    Equal,     // pass if incoming equal to stored
    Lequal,    // pass if incoming less than or equal to stored (default)
    Greater,   // pass if incoming greater than stored
    Notequal,  // pass if incoming not equal to stored
    Gequal,    // pass if incoming greater than or equal to stored
    Always,    // pass always
    Max,       // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DepthMaskType {
    Disable = 0, // disable depth buffer writes
    Enable,      // enable depth buffer writes (default)
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorMaskType {
    Disable = 0, // disable color buffer writes
    Enable,      // enable color buffer writes (default)
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetailAlphaFuncType {
    Disable = 0, // local (default)
    Detail,      // other
    Scale,       // local * other
    Invscale,    // ~(~local * ~other) = local + (1-local)*other
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetailColorFuncType {
    Disable = 0, // local (default)
    Detail,      // other
    Scale,       // local * other
    Invscale,    // ~(~local * ~other) = local + (1-local)*other
    Add,         // local + other
    Sub,         // local - other
    Subr,        // other - local
    Blend,       // (localAlpha)*local + (~localAlpha)*other
    Detailblend, // (otherAlpha)*local + (~otherAlpha)*other
    Addsigned,   // (local + other - 0.5)
    Addsigned2x, // (local + other - 0.5) * 2
    Scale2x,     // local * other * 2
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SrcBlendFuncType {
    Zero = 0,        // SRCBLEND_ZERO: fragment not added to color buffer
    One = 1,         // SRCBLEND_ONE: fragment added unmodified (default)
    SrcAlpha = 2,    // SRCBLEND_SRC_ALPHA: fragment RGB multiplied by fragment A
    InvSrcAlpha = 3, // SRCBLEND_ONE_MINUS_SRC_ALPHA: fragment RGB multiplied by inverse A
    Max,             // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DstBlendFuncType {
    Zero = 0,        // DSTBLEND_ZERO: destination pixel doesn't affect blending (default)
    One = 1,         // DSTBLEND_ONE: destination pixel added unmodified
    SrcColor = 2,    // DSTBLEND_SRC_COLOR: destination multiplied by fragment RGB
    InvSrcColor = 3, // DSTBLEND_ONE_MINUS_SRC_COLOR: destination multiplied by inverse fragment RGB
    SrcAlpha = 4,    // DSTBLEND_SRC_ALPHA: destination multiplied by fragment alpha
    InvSrcAlpha = 5, // DSTBLEND_ONE_MINUS_SRC_ALPHA: destination multiplied by inverse fragment alpha
    Max,             // end of enumeration
}


#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CullModeType {
    Disable = 0, // disable culling
    Enable,      // enable clockwise culling
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PriGradientType {
    Disable = 0,            // GRADIENT_DISABLE
    Modulate = 1,           // GRADIENT_MODULATE (default)
    Add = 2,                // GRADIENT_ADD
    BumpEnvMap = 3,         // GRADIENT_BUMPENVMAP
    BumpEnvMapLuminance = 4, // GRADIENT_BUMPENVMAPLUMINANCE
    Modulate2x = 5,         // GRADIENT_MODULATE2X
    Max,                    // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SecGradientType {
    Disable = 0, // SECONDARY_GRADIENT_DISABLE (default)
    Enable = 1,  // SECONDARY_GRADIENT_ENABLE
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TexturingType {
    Disable = 0, // disable texturing
    Enable,      // enable texturing
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NPatchType {
    Disable = 0, // disable npatch
    Enable,      // enable npatch
    Max,         // end of enumeration
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FogFuncType {
    Disable = 0,   // disable fog
    Enable,        // enable fog: f*fogColor + (1-f)*fragment
    ScaleFragment, // scale fragment: (1-f)*fragment
    White,         // fade to white: f*fogColor (where fogColor is white)
    Max,           // end of enumeration
}
