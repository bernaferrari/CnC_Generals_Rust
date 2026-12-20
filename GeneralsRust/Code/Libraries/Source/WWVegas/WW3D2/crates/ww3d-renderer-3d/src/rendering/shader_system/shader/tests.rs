use super::*;

#[test]
fn test_static_sort_category_opaque() {
    // Test opaque shader: no alpha test, dst blend = zero
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Enable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::Zero,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::Opaque);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_NONE);
}

#[test]
fn test_static_sort_category_alpha_test() {
    // Test alpha-tested shader: alpha test enabled, dst blend = zero
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Enable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::Zero,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Enable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::AlphaTest);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_NONE);
}

#[test]
fn test_static_sort_category_alpha_test_with_blend() {
    // Test alpha-tested shader with alpha blending (depth write disabled)
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Disable,
        ColorMaskType::Enable,
        SrcBlendFuncType::SrcAlpha,
        DstBlendFuncType::InvSrcAlpha,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Enable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    // C++ Get_SS_Category keeps this exact alpha blend pair in AlphaTest,
    // regardless of the depth mask.
    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::AlphaTest);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_NONE);
}

#[test]
fn test_static_sort_category_additive() {
    // Test additive shader: src=one, dst=one
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Disable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::One,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::Additive);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_BIN3);
}

#[test]
fn test_static_sort_category_screen() {
    // Test screen shader: src=one, dst=inv_src_color
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Disable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::InvSrcColor,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::Screen);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_BIN2);
}

#[test]
fn test_static_sort_category_other() {
    // Test other blend mode: src=src_alpha, dst=inv_src_alpha (standard alpha blend)
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Disable,
        ColorMaskType::Enable,
        SrcBlendFuncType::SrcAlpha,
        DstBlendFuncType::InvSrcAlpha,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::Other);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_BIN1);
}

#[test]
fn alpha_test_with_src_alpha_blend_stays_unsorted() {
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Enable,
        ColorMaskType::Enable,
        SrcBlendFuncType::SrcAlpha,
        DstBlendFuncType::InvSrcAlpha,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Enable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::AlphaTest);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_NONE);
}

#[test]
fn one_plus_inv_src_alpha_is_not_screen() {
    let shader = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Disable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::InvSrcAlpha,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader.get_ss_category(), StaticSortCategoryType::Other);
    assert_eq!(shader.guess_sort_level(), SORT_LEVEL_BIN1);
}

#[test]
fn test_sort_level_constants() {
    // Verify sort level values match C++ implementation
    assert_eq!(SORT_LEVEL_NONE, 0);
    assert_eq!(SORT_LEVEL_BIN1, 20);
    assert_eq!(SORT_LEVEL_BIN2, 15);
    assert_eq!(SORT_LEVEL_BIN3, 10);
    assert_eq!(MAX_SORT_LEVEL, 32);

    // Verify sorting order (higher values rendered first)
    assert!(SORT_LEVEL_BIN1 > SORT_LEVEL_BIN2);
    assert!(SORT_LEVEL_BIN2 > SORT_LEVEL_BIN3);
    assert!(SORT_LEVEL_BIN3 > SORT_LEVEL_NONE);
}

#[test]
fn test_preset_shaders_categorization() {
    // Test opaque shader
    let opaque = ShaderClass::get_opaque_shader();
    assert_eq!(opaque.get_ss_category(), StaticSortCategoryType::Opaque);
    assert_eq!(opaque.guess_sort_level(), SORT_LEVEL_NONE);

    // Test additive shader
    let additive = ShaderClass::get_additive_shader();
    assert_eq!(additive.get_ss_category(), StaticSortCategoryType::Additive);
    assert_eq!(additive.guess_sort_level(), SORT_LEVEL_BIN3);

    // Test alpha shader
    let alpha = ShaderClass::get_alpha_shader();
    assert_eq!(alpha.get_ss_category(), StaticSortCategoryType::Other);
    assert_eq!(alpha.guess_sort_level(), SORT_LEVEL_BIN1);
}

#[test]
fn test_render_order_optimization() {
    // Create various shader types
    let opaque = ShaderClass::get_opaque_shader();
    let alpha = ShaderClass::get_alpha_shader();
    let additive = ShaderClass::get_additive_shader();

    // Get their sort levels
    let opaque_level = opaque.guess_sort_level();
    let alpha_level = alpha.guess_sort_level();
    let additive_level = additive.guess_sort_level();

    // Verify render order: opaque first (0), then alpha (20), then additive (10)
    // For front-to-back: opaque objects should be rendered first (level 0)
    // For back-to-front: higher sort levels are rendered before lower ones
    assert_eq!(opaque_level, SORT_LEVEL_NONE);
    assert!(alpha_level > additive_level);
}

#[test]
fn test_static_sort_category_deterministic() {
    // Create the same shader twice and verify categorization is consistent
    let shader1 = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Enable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::Zero,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    let shader2 = ShaderClass::create_from_components(
        DepthCompareType::Lequal,
        DepthMaskType::Enable,
        ColorMaskType::Enable,
        SrcBlendFuncType::One,
        DstBlendFuncType::Zero,
        FogFuncType::Disable,
        PriGradientType::Disable,
        SecGradientType::Disable,
        TexturingType::Enable,
        AlphaTestType::Disable,
        CullModeType::Enable,
        DetailColorFuncType::Disable,
        DetailAlphaFuncType::Disable,
    );

    assert_eq!(shader1.get_ss_category(), shader2.get_ss_category());
    assert_eq!(shader1.guess_sort_level(), shader2.guess_sort_level());
}

// ============================================================================
// Shader State Caching and Dirty-Flag Optimization Tests
// ============================================================================

#[test]
fn test_shader_invalidate() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state for clean test
    ShaderClass::invalidate(&r3d);

    // After invalidation, shader should be dirty
    assert!(ShaderClass::shader_dirty(&r3d));

    // Create and apply a shader
    let shader = ShaderClass::get_opaque_shader();
    shader.apply_differential(&r3d);

    // After apply, should no longer be dirty
    assert!(!ShaderClass::shader_dirty(&r3d));

    // Invalidate again
    ShaderClass::invalidate(&r3d);
    assert!(ShaderClass::shader_dirty(&r3d));
}

#[test]
fn test_differential_same_shader() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader = ShaderClass::get_opaque_shader();

    // First apply should return true (state changed)
    assert!(shader.apply_differential(&r3d));

    // Second apply of same shader should return false (no change)
    assert!(!shader.apply_differential(&r3d));

    // Third apply should also return false
    assert!(!shader.apply_differential(&r3d));
}

#[test]
fn test_differential_different_shaders() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let opaque = ShaderClass::get_opaque_shader();
    let alpha = ShaderClass::get_alpha_shader();

    // Apply opaque shader
    assert!(opaque.apply_differential(&r3d));

    // Apply different shader should return true (state changed)
    assert!(alpha.apply_differential(&r3d));

    // Apply opaque again should return true (different from alpha)
    assert!(opaque.apply_differential(&r3d));
}

#[test]
fn test_calculate_diff_when_dirty() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset and set dirty
    ShaderClass::invalidate(&r3d);

    let shader = ShaderClass::get_opaque_shader();

    // When dirty, diff should be all bits set
    let diff = shader.calculate_diff(&r3d);
    assert_eq!(diff, 0xffffffff);
}

#[test]
fn test_calculate_diff_no_change() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader = ShaderClass::get_opaque_shader();

    // Apply shader to set current state
    shader.apply_differential(&r3d);

    // Calculate diff for same shader should be 0
    let diff = shader.calculate_diff(&r3d);
    assert_eq!(diff, 0);
}

#[test]
fn test_calculate_diff_blend_change() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader1 = ShaderClass::get_opaque_shader();
    let bits1 = shader1.get_bits();
    shader1.apply_differential(&r3d);

    // Create shader with different blend mode
    let mut shader2 = shader1;
    shader2.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
    let bits2 = shader2.get_bits();

    // Verify bits actually changed
    assert_ne!(
        bits1, bits2,
        "Bits should be different after set_src_blend_func"
    );

    // Calculate diff - should show blend bits changed
    let diff = shader2.calculate_diff(&r3d);
    assert_ne!(diff, 0, "Diff should be non-zero when blend changed");
    assert_ne!(
        diff & MASK_SRCBLEND,
        0,
        "Blend mask bits should be set in diff"
    );
}

#[test]
fn test_calculate_diff_depth_change() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader1 = ShaderClass::get_opaque_shader();
    shader1.apply_differential(&r3d);

    // Create shader with different depth compare
    let mut shader2 = shader1;
    shader2.set_depth_compare(DepthCompareType::Always);

    // Calculate diff - should show depth bits changed
    let diff = shader2.calculate_diff(&r3d);
    assert_ne!(diff, 0);
    assert_ne!(diff & MASK_DEPTHCOMPARE, 0);
}

#[test]
fn test_calculate_diff_multiple_changes() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader1 = ShaderClass::get_opaque_shader();
    shader1.apply_differential(&r3d);

    // Create shader with multiple changes
    let mut shader2 = shader1;
    shader2.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
    shader2.set_depth_compare(DepthCompareType::Always);
    shader2.set_cull_mode(CullModeType::Disable);

    // Calculate diff - should show multiple category bits changed
    let diff = shader2.calculate_diff(&r3d);
    assert_ne!(diff, 0);
    assert_ne!(diff & MASK_SRCBLEND, 0);
    assert_ne!(diff & MASK_DEPTHCOMPARE, 0);
    assert_ne!(diff & MASK_CULLMODE, 0);
}

#[test]
fn test_bit_masks_no_overlap() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Verify bit masks don't overlap (each controls distinct bits)
    let masks = [
        MASK_DEPTHCOMPARE,
        MASK_DEPTHMASK,
        MASK_COLORMASK,
        MASK_DSTBLEND,
        MASK_FOG,
        MASK_PRIGRADIENT,
        MASK_SECGRADIENT,
        MASK_SRCBLEND,
        MASK_TEXTURING,
        MASK_NPATCHENABLE,
        MASK_ALPHATEST,
        MASK_CULLMODE,
        MASK_POSTDETAILCOLORFUNC,
        MASK_POSTDETAILALPHAFUNC,
    ];

    for (i, &mask1) in masks.iter().enumerate() {
        for (j, &mask2) in masks.iter().enumerate() {
            if i != j {
                // Different masks should not overlap
                assert_eq!(mask1 & mask2, 0, "Mask {} overlaps with mask {}", i, j);
            }
        }
    }
}

#[test]
fn test_early_exit_optimization() {
    let r3d = crate::process_state::Renderer3dState::new();
    // This test verifies the early exit optimization works
    // Reset state
    ShaderClass::invalidate(&r3d);

    let shader = ShaderClass::get_opaque_shader();

    // First apply
    let result1 = shader.apply_differential(&r3d);
    assert!(result1); // Should apply state

    // Second apply should exit early
    let result2 = shader.apply_differential(&r3d);
    assert!(!result2); // Should not apply (no changes)
}

#[test]
fn test_state_persistence_across_applications() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Test that state persists correctly across multiple shader applications
    ShaderClass::invalidate(&r3d);

    let opaque = ShaderClass::get_opaque_shader();
    let alpha = ShaderClass::get_alpha_shader();
    let additive = ShaderClass::get_additive_shader();

    // Apply sequence of shaders
    assert!(opaque.apply_differential(&r3d)); // First: full apply
    assert!(alpha.apply_differential(&r3d)); // Different: should apply
    assert!(additive.apply_differential(&r3d)); // Different: should apply
    assert!(alpha.apply_differential(&r3d)); // Back to alpha: should apply
    assert!(!alpha.apply_differential(&r3d)); // Same alpha: no apply
    assert!(opaque.apply_differential(&r3d)); // Back to opaque: should apply
}

#[test]
fn test_xor_diff_calculation() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Test that XOR correctly identifies changed bits
    let bits1: u32 = 0b1010;
    let bits2: u32 = 0b1100;
    let expected_diff: u32 = 0b0110; // Bits that differ

    assert_eq!(bits1 ^ bits2, expected_diff);

    // Apply to real shader scenario
    ShaderClass::invalidate(&r3d);

    let shader1 = ShaderClass::get_opaque_shader();
    shader1.apply_differential(&r3d);

    let shader2 = ShaderClass::get_alpha_shader();
    let diff = shader2.calculate_diff(&r3d);

    // Diff should only contain bits that differ between opaque and alpha
    let manual_diff = shader1.get_bits() ^ shader2.get_bits();
    assert_eq!(diff, manual_diff);
}

#[test]
fn test_performance_skip_unchanged_categories() {
    let r3d = crate::process_state::Renderer3dState::new();
    // This test demonstrates the performance optimization
    // When only one category changes, we should skip processing other categories
    ShaderClass::invalidate(&r3d);

    let shader1 = ShaderClass::get_opaque_shader();
    shader1.apply_differential(&r3d);

    // Change only blend mode
    let mut shader2 = shader1;
    shader2.set_src_blend_func(SrcBlendFuncType::SrcAlpha);

    let diff = shader2.calculate_diff(&r3d);

    // Verify only blend-related bits changed
    assert_ne!(diff & MASK_SRCBLEND, 0);
    // Depth, cull, fog etc should be unchanged
    assert_eq!(diff & MASK_DEPTHCOMPARE, 0);
    assert_eq!(diff & MASK_CULLMODE, 0);
    assert_eq!(diff & MASK_FOG, 0);
}

#[test]
fn test_concurrent_invalidation() {
    let r3d = crate::process_state::Renderer3dState::new();
    // Test that invalidation works correctly even with interleaved operations
    ShaderClass::invalidate(&r3d);

    let shader = ShaderClass::get_opaque_shader();
    assert!(shader.apply_differential(&r3d));

    // Invalidate
    ShaderClass::invalidate(&r3d);

    // Next apply should be full (dirty)
    let diff = shader.calculate_diff(&r3d);
    assert_eq!(diff, 0xffffffff);
}

#[test]
fn test_npatch_enable_marks_shader_as_skinned() {
    let r3d = crate::process_state::Renderer3dState::new();
    let mut shader = ShaderClass::new();
    assert!(!shader.is_skinned());
    assert_ne!(shader.determine_shader_type(), ShaderType::Skinned);

    shader.set_npatch_enable(NPatchType::Enable);

    assert!(shader.is_skinned());
    assert_eq!(shader.determine_shader_type(), ShaderType::Skinned);
}

#[test]
fn test_set_grayscale_enable_updates_post_detail_color_func() {
    let r3d = crate::process_state::Renderer3dState::new();
    let mut shader = ShaderClass::new();
    shader.set_grayscale_enable(true);
    assert_eq!(
        shader.get_post_detail_color_func(),
        DetailColorFuncType::Detailblend
    );

    shader.set_grayscale_enable(false);
    assert_eq!(
        shader.get_post_detail_color_func(),
        DetailColorFuncType::Disable
    );
}

#[test]
fn test_apply_differential_tracks_applied_category_masks() {
    let r3d = crate::process_state::Renderer3dState::new();
    ShaderClass::invalidate(&r3d);

    let mut shader = ShaderClass::new();
    shader.set_src_blend_func(SrcBlendFuncType::SrcAlpha);
    shader.set_dst_blend_func(DstBlendFuncType::InvSrcAlpha);
    shader.set_fog_func(FogFuncType::Enable);
    shader.set_texturing(TexturingType::Enable);
    shader.set_post_detail_color_func(DetailColorFuncType::Scale);
    shader.set_depth_compare(DepthCompareType::Always);
    shader.set_depth_mask(DepthMaskType::Disable);
    shader.set_cull_mode(CullModeType::Disable);
    shader.set_sec_gradient(SecGradientType::Enable);
    shader.set_npatch_enable(NPatchType::Enable);

    assert!(shader.apply_differential(&r3d));

    let (
        blend_bits,
        fog_bits,
        texture_stage_bits,
        depth_bits,
        cull_bits,
        sec_gradient_bits,
        npatch_bits,
    ) = ShaderClass::debug_applied_state_snapshot(&r3d);

    assert_eq!(
        blend_bits,
        shader.get_bits() & (MASK_COLORMASK | MASK_SRCBLEND | MASK_DSTBLEND | MASK_ALPHATEST)
    );
    assert_eq!(fog_bits, shader.get_bits() & MASK_FOG);
    assert_eq!(
        texture_stage_bits,
        shader.get_bits()
            & (MASK_PRIGRADIENT
                | MASK_TEXTURING
                | MASK_POSTDETAILCOLORFUNC
                | MASK_POSTDETAILALPHAFUNC)
    );
    assert_eq!(
        depth_bits,
        shader.get_bits() & (MASK_DEPTHCOMPARE | MASK_DEPTHMASK)
    );
    assert_eq!(cull_bits, shader.get_bits() & MASK_CULLMODE);
    assert_eq!(sec_gradient_bits, shader.get_bits() & MASK_SECGRADIENT);
    assert_eq!(npatch_bits, shader.get_bits() & MASK_NPATCHENABLE);
}
