/***********************************************************************************************
 ***              C O N F I D E N T I A L  ---  W E S T W O O D  S T U D I O S               ***
 ***********************************************************************************************
 *                                                                                             *
 *                 Project Name : WW3D                                                         *
 *                                                                                             *
 *                     $Archive:: /VSS_Sync/ww3d2/shader.h                                    $*
 *                                                                                             *
 *                       Author:: Greg Hjelstrom                                               *
 *                                                                                             *
 *                     $Modtime:: 8/29/01 7:29p                                               $*
 *                                                                                             *
 *                    $Revision:: 16                                                          $*
 *                                                                                             *
 *---------------------------------------------------------------------------------------------*
 * Functions:                                                                                  *
 * - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - */

mod encoding;
mod pipeline;
mod state_cache;
mod types;
#[cfg(test)]
mod tests;

pub use pipeline::{ShaderApplyResources, UVTransformUniform, VertexLayoutKind};
pub use types::{
    AlphaTestType, ColorMaskType, CullModeType, DepthCompareType, DepthMaskType,
    DetailAlphaFuncType, DetailColorFuncType, DstBlendFuncType, FogFuncType, MASK_ALPHATEST,
    MASK_COLORMASK, MASK_CULLMODE, MASK_DEPTHCOMPARE, MASK_DEPTHMASK, MASK_DSTBLEND, MASK_FOG,
    MASK_NPATCHENABLE, MASK_POSTDETAILALPHAFUNC, MASK_POSTDETAILCOLORFUNC, MASK_PRIGRADIENT,
    MASK_SECGRADIENT, MASK_SRCBLEND, MASK_TEXTURING, MAX_SORT_LEVEL, MaterialBlendMode, NPatchType,
    PriGradientType, SHIFT_ALPHATEST, SHIFT_COLORMASK, SHIFT_CULLMODE, SHIFT_DEPTHCOMPARE,
    SHIFT_DEPTHMASK, SHIFT_DSTBLEND, SHIFT_FOG, SHIFT_NPATCHENABLE, SHIFT_POSTDETAILALPHAFUNC,
    SHIFT_POSTDETAILCOLORFUNC, SHIFT_PRIGRADIENT, SHIFT_SECGRADIENT, SHIFT_SRCBLEND,
    SHIFT_TEXTURING, SORT_LEVEL_BIN1, SORT_LEVEL_BIN2, SORT_LEVEL_BIN3, SORT_LEVEL_NONE,
    SecGradientType, ShaderType, SrcBlendFuncType, StaticSortCategoryType, StringClass,
    TexturingType, W3dMaterial3Struct, shade_const,
};

/// Main ShaderClass
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaderClass {
    bits: u32, // Packed shader settings
}

impl Default for ShaderClass {
    fn default() -> Self {
        Self::new()
    }
}
