//! Receiving native owners lent only at their original render phases.
use super::*;
pub(super) enum NativeCollectSource<'a> {
    Native(&'a mut dyn NativeFrameRenderReceiver),
    /// Explicit frozen-only preview; it cannot manufacture native Aux lifetimes.
    #[cfg(test)]
    FrozenPreview,
}

#[derive(Default)]
pub struct NativeDrawableMeshObservation {
    pub instance: Option<Mat4>,
    pub(crate) scene_light_tint: Option<super::DrawableSceneLightTint>,
}

pub trait NativeFrameRenderReceiver {
    /// Preview receivers may lack a driving world's surface history.
    fn ground_conditions(&self) -> Option<&generals_sim::environment::EnvironmentField> {
        None
    }

    fn native_draw_candidates(
        &mut self,
    ) -> Result<Vec<game_client::core::game_client::NativeDrawCandidate>, String>;
    fn observe_auxiliary_drawable(
        &mut self,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
    ) -> Result<Option<game_client::core::game_client::NativeAuxiliaryDrawObservation>, String>;

    /// Validate the world birth and Drawable generation together. A stale
    /// candidate never reaches pose, materials or particle installation.
    fn observe_drawable_mesh(
        &self,
        key: game_client::core::PresentationDirectDrawableBindingKey,
        input: &mut crate::presentation_frame::UnitRenderInput,
    ) -> std::result::Result<Option<NativeDrawableMeshObservation>, String>;
    fn receive_installed_state_particles(
        &mut self,
        key: game_client::core::PresentationDirectDrawableBindingKey,
        module_tag: &str,
        state_index: u32,
        rows: Option<&[generals_presentation::draw::InstalledStateParticleRow]>,
    ) -> std::result::Result<bool, String>;
    fn direct_scene_decisions(
        &mut self,
        candidates: &[FrozenDirectDrawableSceneCandidate],
    ) -> Vec<FrozenDirectDrawableSceneDecision>;
    fn view_filter(&self) -> &game_client::display::view_filter::ViewFilterState;
    fn view_filter_mut(&mut self) -> &mut game_client::display::view_filter::ViewFilterState;
    fn complete_filter_camera(
        &mut self,
        point: Option<Vec3>,
        poses: &mut native_pose_loan::NativeInstalledPoseLoan<'_>,
        graphics: &mut GraphicsSystem,
    ) -> std::result::Result<FilterCameraMatrices, String>;
    fn flush_water_tracks(
        &self,
        visual: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
    ) -> game_client::terrain::TerrainResult<()>;
    fn complete_tree_cpu_draw(
        &mut self,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        poses: native_pose_loan::NativeInstalledPoseLoan<'_>,
        graphics: &mut GraphicsSystem,
        motion: game_client::terrain::terrain_visual::TerrainVisualMotion,
    ) -> std::result::Result<Option<game_client::terrain::TreeCpuDrawReceipt>, String>;
}
