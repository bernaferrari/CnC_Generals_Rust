use super::*;
use ww3d_core::W3dShaderStruct;

impl ShaderClass {
    /// Create new shader with default settings
    pub fn new() -> Self {
        Self {
            bits: shade_const(
                DepthCompareType::Lequal as u32,
                DepthMaskType::Enable as u32,
                ColorMaskType::Enable as u32,
                SrcBlendFuncType::One as u32,
                DstBlendFuncType::Zero as u32,
                FogFuncType::Disable as u32,
                PriGradientType::Disable as u32,
                SecGradientType::Disable as u32,
                TexturingType::Disable as u32,
                AlphaTestType::Disable as u32,
                CullModeType::Enable as u32,
                DetailColorFuncType::Disable as u32,
                DetailAlphaFuncType::Disable as u32,
            ),
        }
    }

    /// Preset opaque solid shader
    ///
    /// C++ Reference: shader.cpp _PresetOpaqueSolidShader
    /// No texturing, default zbuffer reading/writing, primary gradient, no blending, no fogging
    /// Used for solid-colored opaque objects like lines
    pub fn preset_opaque_solid() -> Self {
        Self {
            bits: shade_const(
                DepthCompareType::Lequal as u32,
                DepthMaskType::Enable as u32,
                ColorMaskType::Enable as u32,
                SrcBlendFuncType::One as u32,
                DstBlendFuncType::Zero as u32,
                FogFuncType::Disable as u32,
                PriGradientType::Modulate as u32,
                SecGradientType::Disable as u32,
                TexturingType::Disable as u32,
                AlphaTestType::Disable as u32,
                CullModeType::Enable as u32,
                DetailColorFuncType::Disable as u32,
                DetailAlphaFuncType::Disable as u32,
            ),
        }
    }

    /// Build a shader instance from a legacy W3D shader definition.
    pub fn from_w3d_shader(shader: &W3dShaderStruct) -> Self {
        // Match C++ W3dUtilityClass::Convert_Shader (w3d_util.cpp):
        // - ColorMask in W3D struct is obsolete/ignored -> force color writes enabled.
        // - FogFunc in W3D struct is obsolete/ignored -> force fog disabled here.
        // - Post-detail funcs are populated from detail_* fields, not post_detail_*.
        let bits = shade_const(
            shader.depth_compare as u32,
            shader.depth_mask as u32,
            ColorMaskType::Enable as u32,
            shader.src_blend as u32,
            shader.dest_blend as u32,
            FogFuncType::Disable as u32,
            shader.pri_gradient as u32,
            shader.sec_gradient as u32,
            shader.texturing as u32,
            shader.alpha_test as u32,
            CullModeType::Enable as u32,
            shader.detail_color_func as u32,
            shader.detail_alpha_func as u32,
        );

        let mut shader_class = ShaderClass::new();
        shader_class.set_bits(bits);
        shader_class
    }

    /// Enable fog based on blend mode with validation
    /// Automatically selects the appropriate fog mode based on the shader's blend settings.
    pub fn enable_fog(&mut self, _reason: &str) {
        // Match the logic from ww3d-gpu shader.rs
        match (self.get_src_blend_func(), self.get_dst_blend_func()) {
            // Opaque: SrcOne, DstZero
            (SrcBlendFuncType::One, DstBlendFuncType::Zero) => {
                self.set_fog_func(FogFuncType::Enable);
            }
            // Alpha blend: SrcAlpha, DstOneMinusSrcAlpha
            (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::InvSrcAlpha) => {
                self.set_fog_func(FogFuncType::Enable);
            }
            // Additive: SrcOne, DstOne
            (SrcBlendFuncType::One, DstBlendFuncType::One) => {
                self.set_fog_func(FogFuncType::ScaleFragment);
            }
            // Default to Enable mode
            _ => {
                self.set_fog_func(FogFuncType::Enable);
            }
        }
    }

    /// Return the material blend mode encoded in the shader bits.
    pub fn blend_mode(&self) -> MaterialBlendMode {
        match (self.get_src_blend_func(), self.get_dst_blend_func()) {
            (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::InvSrcAlpha) => MaterialBlendMode::Alpha,
            (SrcBlendFuncType::SrcAlpha, DstBlendFuncType::One)
            | (SrcBlendFuncType::One, DstBlendFuncType::One) => MaterialBlendMode::Additive,
            (SrcBlendFuncType::One, DstBlendFuncType::InvSrcAlpha) => MaterialBlendMode::Decal,
            // Multiply blend: fragment * destination (darken effect)
            (SrcBlendFuncType::Zero, DstBlendFuncType::SrcColor) => MaterialBlendMode::Multiply,
            // Screen blend: 1 - (1-Src) * (1-Dst) (lighten effect)
            (SrcBlendFuncType::One, DstBlendFuncType::InvSrcColor) => MaterialBlendMode::Screen,
            _ => MaterialBlendMode::Opaque,
        }
    }
}

impl ShaderClass {
    /// Get depth compare setting
    pub fn get_depth_compare(&self) -> DepthCompareType {
        let value = (self.bits >> SHIFT_DEPTHCOMPARE) & ((1 << 3) - 1);
        match value {
            0 => DepthCompareType::Never,
            1 => DepthCompareType::Less,
            2 => DepthCompareType::Equal,
            3 => DepthCompareType::Lequal,
            4 => DepthCompareType::Greater,
            5 => DepthCompareType::Notequal,
            6 => DepthCompareType::Gequal,
            7 => DepthCompareType::Always,
            _ => DepthCompareType::Max,
        }
    }

    /// Set depth compare setting
    pub fn set_depth_compare(&mut self, value: DepthCompareType) {
        let mask = !(((1 << 3) - 1) << SHIFT_DEPTHCOMPARE);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_DEPTHCOMPARE);
    }

    /// Get depth mask setting
    pub fn get_depth_mask(&self) -> DepthMaskType {
        let value = (self.bits >> SHIFT_DEPTHMASK) & ((1 << 1) - 1);
        match value {
            0 => DepthMaskType::Disable,
            1 => DepthMaskType::Enable,
            _ => DepthMaskType::Max,
        }
    }

    /// Set depth mask setting
    pub fn set_depth_mask(&mut self, value: DepthMaskType) {
        let mask = !(((1 << 1) - 1) << SHIFT_DEPTHMASK);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_DEPTHMASK);
    }

    /// Get color mask setting
    pub fn get_color_mask(&self) -> ColorMaskType {
        let value = (self.bits >> SHIFT_COLORMASK) & ((1 << 1) - 1);
        match value {
            0 => ColorMaskType::Disable,
            1 => ColorMaskType::Enable,
            _ => ColorMaskType::Max,
        }
    }

    /// Set color mask setting
    pub fn set_color_mask(&mut self, value: ColorMaskType) {
        let mask = !(((1 << 1) - 1) << SHIFT_COLORMASK);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_COLORMASK);
    }

    pub fn get_dst_blend_func(&self) -> DstBlendFuncType {
        let value = (self.bits >> SHIFT_DSTBLEND) & ((1 << 3) - 1);
        match value {
            0 => DstBlendFuncType::Zero,
            1 => DstBlendFuncType::One,
            2 => DstBlendFuncType::SrcColor,
            3 => DstBlendFuncType::InvSrcColor,
            4 => DstBlendFuncType::SrcAlpha,
            5 => DstBlendFuncType::InvSrcAlpha,
            _ => DstBlendFuncType::Zero,
        }
    }

    /// Set destination blend setting
    pub fn set_dst_blend_func(&mut self, value: DstBlendFuncType) {
        let mask = !(((1 << 3) - 1) << SHIFT_DSTBLEND);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_DSTBLEND);
    }

    /// Get source blend setting
    pub fn get_src_blend_func(&self) -> SrcBlendFuncType {
        let value = (self.bits >> SHIFT_SRCBLEND) & ((1 << 2) - 1);
        match value {
            0 => SrcBlendFuncType::Zero,
            1 => SrcBlendFuncType::One,
            2 => SrcBlendFuncType::SrcAlpha,
            3 => SrcBlendFuncType::InvSrcAlpha,
            _ => SrcBlendFuncType::One,
        }
    }

    /// Set source blend setting
    pub fn set_src_blend_func(&mut self, value: SrcBlendFuncType) {
        let mask = !(((1 << 2) - 1) << SHIFT_SRCBLEND);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_SRCBLEND);
    }

    /// Set fog setting
    pub fn set_fog_func(&mut self, value: FogFuncType) {
        let mask = !(((1 << 2) - 1) << SHIFT_FOG);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_FOG);
    }

    /// Get texturing setting
    pub fn get_texturing(&self) -> TexturingType {
        let value = (self.bits >> SHIFT_TEXTURING) & ((1 << 1) - 1);
        match value {
            0 => TexturingType::Disable,
            1 => TexturingType::Enable,
            _ => TexturingType::Max,
        }
    }

    /// Set texturing setting
    pub fn set_texturing(&mut self, value: TexturingType) {
        let mask = !(((1 << 1) - 1) << SHIFT_TEXTURING);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_TEXTURING);
    }

    /// Get n-patch/skinned-geometry toggle bit.
    pub fn get_npatch_enable(&self) -> NPatchType {
        let value = (self.bits >> SHIFT_NPATCHENABLE) & ((1 << 1) - 1);
        match value {
            0 => NPatchType::Disable,
            1 => NPatchType::Enable,
            _ => NPatchType::Max,
        }
    }

    /// Set n-patch/skinned-geometry toggle bit.
    pub fn set_npatch_enable(&mut self, value: NPatchType) {
        let mask = !(((1 << 1) - 1) << SHIFT_NPATCHENABLE);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_NPATCHENABLE);
    }

    /// Get alpha test setting
    pub fn get_alpha_test(&self) -> AlphaTestType {
        let value = (self.bits >> SHIFT_ALPHATEST) & ((1 << 1) - 1);
        match value {
            0 => AlphaTestType::Disable,
            1 => AlphaTestType::Enable,
            _ => AlphaTestType::Max,
        }
    }

    /// Set alpha test setting
    pub fn set_alpha_test(&mut self, value: AlphaTestType) {
        let mask = !(((1 << 1) - 1) << SHIFT_ALPHATEST);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_ALPHATEST);
    }

    /// Get cull mode setting
    pub fn get_cull_mode(&self) -> CullModeType {
        let value = (self.bits >> SHIFT_CULLMODE) & ((1 << 1) - 1);
        match value {
            0 => CullModeType::Disable,
            1 => CullModeType::Enable,
            _ => CullModeType::Max,
        }
    }

    /// Set cull mode setting
    pub fn set_cull_mode(&mut self, value: CullModeType) {
        let mask = !(((1 << 1) - 1) << SHIFT_CULLMODE);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_CULLMODE);
    }

    /// Set post detail color function
    pub fn set_post_detail_color_func(&mut self, value: DetailColorFuncType) {
        let mask = !(((1 << 4) - 1) << SHIFT_POSTDETAILCOLORFUNC);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_POSTDETAILCOLORFUNC);
    }

    /// Set post detail alpha function
    pub fn set_post_detail_alpha_func(&mut self, value: DetailAlphaFuncType) {
        let mask = !(((1 << 2) - 1) << SHIFT_POSTDETAILALPHAFUNC);
        self.bits = (self.bits & mask) | ((value as u32) << SHIFT_POSTDETAILALPHAFUNC);
    }

    /// Get raw bits
    pub fn get_bits(&self) -> u32 {
        self.bits
    }

    /// Get shader ID (based on bits for unique identification)
    pub fn id(&self) -> u32 {
        self.bits
    }

    /// Set raw bits
    pub fn set_bits(&mut self, bits: u32) {
        self.bits = bits;
    }

    /// Create shader from individual components
    pub fn create_from_components(
        depth_compare: DepthCompareType,
        depth_mask: DepthMaskType,
        color_mask: ColorMaskType,
        src_blend: SrcBlendFuncType,
        dst_blend: DstBlendFuncType,
        fog: FogFuncType,
        pri_grad: PriGradientType,
        sec_grad: SecGradientType,
        texture: TexturingType,
        alpha_test: AlphaTestType,
        cullmode: CullModeType,
        post_det_color: DetailColorFuncType,
        post_det_alpha: DetailAlphaFuncType,
    ) -> Self {
        Self {
            bits: shade_const(
                depth_compare as u32,
                depth_mask as u32,
                color_mask as u32,
                src_blend as u32,
                dst_blend as u32,
                fog as u32,
                pri_grad as u32,
                sec_grad as u32,
                texture as u32,
                alpha_test as u32,
                cullmode as u32,
                post_det_color as u32,
                post_det_alpha as u32,
            ),
        }
    }

    pub fn set_alpha_blend_enable(&mut self, enabled: bool) {
        // This is handled by the blend functions, but we can set it to help with state management
        if enabled {
            // Default alpha blending setup
            self.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
            self.set_dst_blend_func(DstBlendFuncType::InvSrcAlpha);
        } else {
            // Opaque blending
            self.set_src_blend_func(SrcBlendFuncType::One);
            self.set_dst_blend_func(DstBlendFuncType::Zero);
        }
    }

    /// Get static sort category for render ordering
    /// This determines the order in which objects are rendered
    /// C++ shader.cpp Get_SS_Category.
    pub fn get_ss_category(&self) -> StaticSortCategoryType {
        if self.get_alpha_test() == AlphaTestType::Disable
            && self.get_dst_blend_func() == DstBlendFuncType::Zero
        {
            return StaticSortCategoryType::Opaque;
        }

        if self.get_alpha_test() == AlphaTestType::Enable {
            if self.get_dst_blend_func() == DstBlendFuncType::Zero {
                return StaticSortCategoryType::AlphaTest;
            }
            if self.get_src_blend_func() == SrcBlendFuncType::SrcAlpha
                && self.get_dst_blend_func() == DstBlendFuncType::InvSrcAlpha
            {
                return StaticSortCategoryType::AlphaTest;
            }
        }

        if self.get_src_blend_func() == SrcBlendFuncType::One
            && self.get_dst_blend_func() == DstBlendFuncType::One
        {
            return StaticSortCategoryType::Additive;
        }

        // C++ screen is ONE + ONE_MINUS_SRC_COLOR only, not inverse source alpha.
        if self.get_src_blend_func() == SrcBlendFuncType::One
            && self.get_dst_blend_func() == DstBlendFuncType::InvSrcColor
        {
            return StaticSortCategoryType::Screen;
        }

        StaticSortCategoryType::Other
    }

}

// Static method implementations for creating common shaders
impl ShaderClass {
    /// Get opaque shader
    pub fn get_opaque_shader() -> Self {
        Self::create_from_components(
            DepthCompareType::Lequal,
            DepthMaskType::Enable,
            ColorMaskType::Enable,
            SrcBlendFuncType::One,
            DstBlendFuncType::Zero,
            FogFuncType::Disable,
            PriGradientType::Disable,
            SecGradientType::Disable,
            TexturingType::Disable,
            AlphaTestType::Disable,
            CullModeType::Enable,
            DetailColorFuncType::Disable,
            DetailAlphaFuncType::Disable,
        )
    }

    /// Get additive shader
    pub fn get_additive_shader() -> Self {
        Self::create_from_components(
            DepthCompareType::Lequal,
            DepthMaskType::Disable,
            ColorMaskType::Enable,
            SrcBlendFuncType::One,
            DstBlendFuncType::One,
            FogFuncType::Disable,
            PriGradientType::Disable,
            SecGradientType::Disable,
            TexturingType::Disable,
            AlphaTestType::Disable,
            CullModeType::Enable,
            DetailColorFuncType::Disable,
            DetailAlphaFuncType::Disable,
        )
    }

    /// Get alpha shader
    pub fn get_alpha_shader() -> Self {
        Self::create_from_components(
            DepthCompareType::Lequal,
            DepthMaskType::Disable,
            ColorMaskType::Enable,
            SrcBlendFuncType::SrcAlpha,
            DstBlendFuncType::InvSrcAlpha,
            FogFuncType::Disable,
            PriGradientType::Disable,
            SecGradientType::Disable,
            TexturingType::Disable,
            AlphaTestType::Disable,
            CullModeType::Enable,
            DetailColorFuncType::Disable,
            DetailAlphaFuncType::Disable,
        )
    }

}
