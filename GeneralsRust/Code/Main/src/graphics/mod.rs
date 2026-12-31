/*
** Command & Conquer Generals Zero Hour(tm) - C++ SAGE Engine Equivalent Modules
** Copyright 2025 Electronic Arts Inc.
**
** Module declarations for C++ SAGE engine equivalent structures
*/

pub mod fow_uniform_integration;
pub mod graphics_system;
pub mod laser_draw;
pub mod laser_segment_upload;
pub mod projected_shroud_upload;
pub use projected_shroud_upload::{
    PROJECTED_SHROUD_SAMPLER_POLICY, PROJECTED_SHROUD_TEXTURE_FORMAT, ProjectedShroudGpuUploader,
    ProjectedShroudSamplerPolicy, ProjectedShroudTextureState, ProjectedShroudUploadAction,
    ProjectedShroudUploadPlan,
};
pub mod minimap_renderer;
pub mod occlusion_bridge;

pub mod render_item;
pub mod render_pipeline;
pub mod sprite_stack;

pub(crate) mod radar_view;
mod order_lines;
pub mod selection_renderer;
pub(crate) mod ui_radar;
#[cfg(feature = "integration-tests")]
pub use ui_radar::NativeRadarFrame;
pub mod ui_render_pass;
pub use graphics_system::{GlobalUniforms, GraphicsStatistics, GraphicsSystem};
pub use laser_segment_upload::{
    LASER_BYTES_PER_SEGMENT, LASER_VERTEX_FLOATS, LASER_VERTS_PER_SEGMENT, LaserSegmentUpload,
};
pub use minimap_renderer::{MinimapCoordinates, MinimapTextureRenderer};
pub use render_item::RenderItem;
pub use render_pipeline::{RenderPass, RenderPipeline};

impl crate::presentation_frame::camera::viewport::TacticalViewport {
    /// Resolve from the same normalized bounds installed on the mesh camera.
    /// Keep logical picking independent of render-target resolution.
    pub(super) fn scene_viewport(self, size: (u32, u32)) -> ww3d_renderer_3d::SceneViewport {
        let (min, max) = self.normalized_bounds();
        ww3d_renderer_3d::SceneViewport::resolve(
            ww3d_renderer_3d::ViewportClass::from_min_max(min, max),
            size,
        )
    }
}
