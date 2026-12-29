//! Receiving resident Drawable definitions, independent of mesh visibility.
use super::*;
impl PresentationFrame {
    pub(crate) fn native_resident_drawable_inputs(&self) -> Vec<UnitRenderInput> {
        self.poses.direct_host_drawables
            .iter()
            .filter(|direct| direct.resident)
            .map(|direct| {
                let mut input = UnitRenderInput::from_renderable_with_environment(
                    self.scene.asset_owner.0.as_deref(),
                    &direct.object,
                    self.world_env.is_snow,
                    self.world_env.night_model_condition,
                    self.frame.0,
                );
                input.object_pose = self.poses.object_poses.get(&input.id).copied();
                if !direct.visual_template_name.trim().is_empty() {
                    input.template_name = direct.visual_template_name.clone();
                    input.receiving_draw_models = direct.receiving_visual_draw_models.clone();
                    if direct.visual_mesh_scale.is_finite() {
                        input.mesh_scale = direct.visual_mesh_scale;
                    }
                }
                input.apply_debris_model_override(direct.debris_model_override.as_deref());
                input
            })
            .collect()
    }
}
