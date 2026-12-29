//! Borrowed inputs at the boundary between the host and one rendered frame.

#[cfg(not(feature = "game_client"))]
use super::{FrozenDirectDrawableSceneCandidate, FrozenDirectDrawableSceneDecision};
#[cfg(feature = "game_client")]
use super::{NativeFrameRenderReceiver, NativeParticleFrame};
use glam::{Mat4, Vec3};

/// Final camera after the synchronous filter postRender continuation.
#[derive(Clone, Copy, Debug)]
pub struct FilterCameraMatrices {
    pub view: Mat4,
    pub projection: Mat4,
    pub position: Vec3,
}

/// The model loader either completes synchronously or spends a frame-local
/// budget. A zero deferred budget permits drawing resident models only.
#[derive(Clone, Copy, Debug)]
pub enum ModelLoading {
    Synchronous,
    Deferred(usize),
}

impl ModelLoading {
    /// Only deferred attempts contribute to the startup frame counters.
    pub(super) fn deferred_budget(self) -> usize {
        match self {
            Self::Synchronous => 0,
            Self::Deferred(remaining) => remaining,
        }
    }
}

/// Per-frame inputs. The immutable scene snapshot is already on the pipeline.
/// Neither the graphics device nor the UI callback is retained after execution.
pub struct RenderFrame<'a> {
    pub view: &'a Mat4,
    pub projection: &'a Mat4,
    pub eye: Vec3,
    pub delta_seconds: f32,
    pub model_loading: ModelLoading,
    pub skip_world_scene: bool,
    #[cfg(feature = "game_client")]
    pub client: ClientFrame<'a>,
    #[cfg(not(feature = "game_client"))]
    pub callbacks: SceneCallbacks<'a>,
}

#[cfg(feature = "game_client")]
pub struct ClientFrame<'a> {
    pub bridge: &'a mut game_client::render_bridge::RenderBridge,
    pub receiver: &'a mut dyn NativeFrameRenderReceiver,
    pub radius_items: Vec<game_client::effects::decals::DecalRenderItem>,
    pub particles: Option<NativeParticleFrame>,
    pub snow: &'a game_client::snow::SnowRenderState,
    pub filter_scroll: glam::Vec2,
    pub logic_frame: u32,
}

/// Host callbacks run synchronously against the same frozen presentation frame.
#[cfg(not(feature = "game_client"))]
#[derive(Default)]
pub struct SceneCallbacks<'a> {
    pub resolve_scene: Option<
        &'a mut dyn FnMut(
            &[FrozenDirectDrawableSceneCandidate],
        ) -> Vec<FrozenDirectDrawableSceneDecision>,
    >,
    pub complete_physics: Option<
        &'a mut dyn FnMut(
            &mut crate::presentation_frame::UnitRenderInput,
            &crate::presentation_frame::PresentationFrame,
        ) -> std::result::Result<Option<Mat4>, String>,
    >,
}

#[cfg(all(feature = "game_client", test))]
impl<'a> RenderFrame<'a> {
    /// Draw resident models with no elapsed time or optional effects.
    pub(crate) fn for_test(
        bridge: &'a mut game_client::render_bridge::RenderBridge,
        receiver: &'a mut dyn NativeFrameRenderReceiver,
        snow: &'a game_client::snow::SnowRenderState,
        logic_frame: u32,
    ) -> Self {
        Self {
            view: &Mat4::IDENTITY,
            projection: &Mat4::IDENTITY,
            eye: Vec3::ZERO,
            delta_seconds: 0.0,
            model_loading: ModelLoading::Deferred(0),
            skip_world_scene: false,
            client: ClientFrame {
                bridge,
                receiver,
                snow,
                logic_frame,
                radius_items: Vec::new(),
                particles: None,
                filter_scroll: glam::Vec2::ZERO,
            },
        }
    }
}
