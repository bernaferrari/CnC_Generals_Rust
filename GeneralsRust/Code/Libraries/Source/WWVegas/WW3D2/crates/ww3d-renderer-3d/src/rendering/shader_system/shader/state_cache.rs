use super::*;

/// Session shader state lives on [`crate::process_state::Renderer3dState::shader_state`].
use crate::lock_or_recover;
use crate::process_state::ShaderGlobalState;

/// Run `f` with mutable access to the session shader state.
fn with_shader_state<R>(
    r3d: &crate::process_state::Renderer3dState,
    f: impl FnOnce(&mut ShaderGlobalState) -> R,
) -> R {
    f(&mut lock_or_recover(&r3d.shader_state))
}

impl ShaderClass {

    /// Invalidate shader cache - forces full state application on next apply
    /// Matches C++ ShaderClass::Invalidate() behavior (shader.cpp line 428: ShaderDirty=true)
    /// Call this when:
    /// - Switching render targets
    /// - After device reset
    /// - When external render state changes occur
    pub fn invalidate(r3d: &crate::process_state::Renderer3dState) {
        with_shader_state(r3d, |state| state.dirty = true);
    }

    #[cfg(test)]
    pub(super) fn debug_applied_state_snapshot(r3d: &crate::process_state::Renderer3dState) -> (u32, u32, u32, u32, u32, u32, u32) {
        with_shader_state(r3d, |state| {
            (
                state.applied_blend_bits,
                state.applied_fog_bits,
                state.applied_texture_stage_bits,
                state.applied_depth_bits,
                state.applied_cull_bits,
                state.applied_sec_gradient_bits,
                state.applied_npatch_bits,
            )
        })
    }
}
