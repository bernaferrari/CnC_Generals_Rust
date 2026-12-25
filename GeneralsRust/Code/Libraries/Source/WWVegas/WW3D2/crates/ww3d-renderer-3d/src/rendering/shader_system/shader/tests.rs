use super::*;

// ============================================================================
// Shader State Caching and Dirty-Flag Optimization Tests
// ============================================================================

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

