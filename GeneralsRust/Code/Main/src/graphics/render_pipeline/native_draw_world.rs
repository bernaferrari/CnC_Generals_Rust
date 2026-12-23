//! One movable CPU Draw world, separate from the renderer's device services.
//! Constructor state, playback and pending restore records have one owner.
//! A failed map candidate can drop this value without changing the live world.
use super::*;

/// Per-Draw-module state keyed by (owner, module index). Ordered so one
/// Drawable's modules are a contiguous range: C++ reaches a Drawable's own
/// module list directly instead of scanning every Drawable.
pub(crate) type DrawableVisualStates =
    std::collections::BTreeMap<(NativeDrawOwnerId, u32), installed_draw_pose::ObjectVisualState>;

/// Every module key of one Draw owner within `DrawableVisualStates`.
pub(crate) fn owner_module_keys(
    owner: NativeDrawOwnerId,
) -> std::ops::RangeInclusive<(NativeDrawOwnerId, u32)> {
    (owner, 0)..=(owner, u32::MAX)
}

/// Device-adjacent services borrowed independently of either live or candidate
/// world. The animation clock remains the driving renderer's one clock.
pub(crate) struct NativeDrawServices<'a> {
    failed_model_resolutions: &'a mut pipeline_collect::FailedModelResolutions,
    application_assets: Option<Arc<Mutex<crate::assets::AssetManager>>>,
    animation_sync_ms: u32,
}

impl RenderPipeline {
    pub(crate) fn borrow_native_draw_services(&mut self) -> NativeDrawServices<'_> {
        NativeDrawServices {
            failed_model_resolutions: &mut self.failed_model_resolutions,
            application_assets: self.forward_pass.application_assets.clone(),
            animation_sync_ms: self.animation_sync_ms,
        }
    }
}

/// The driving native surface only, with no world/model ownership loan.
pub(crate) struct NativeLoadSurface<'a> {
    forward: &'a mut ForwardPass,
}
impl NativeLoadSurface<'_> {
    pub(crate) fn present(
        &mut self,
        ui: &mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>,
    ) -> Result<(), String> {
        if !self.forward.is_ready() {
            return Err("native loading surface is unavailable".into());
        }
        let mut overlay = |frame: &mut ww3d_engine::RenderFrame| ui(frame, None);
        ww3d_renderer_3d::rendering::wgpu_main_renderer::present_optional_frame(
            &mut self.forward.renderer,
            |renderer| renderer.begin_frame(),
            |renderer| renderer.end_frame_with_scene_policy(true, Some(&mut overlay)),
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
}
impl RenderPipeline {
    pub(crate) fn borrow_native_load_surface(&mut self) -> NativeLoadSurface<'_> {
        NativeLoadSurface {
            forward: &mut self.forward_pass,
        }
    }
    pub(crate) fn borrow_native_draw_services_and_load_surface(
        &mut self,
    ) -> (NativeDrawServices<'_>, NativeLoadSurface<'_>) {
        (
            NativeDrawServices {
                failed_model_resolutions: &mut self.failed_model_resolutions,
                application_assets: self.forward_pass.application_assets.clone(),
                animation_sync_ms: self.animation_sync_ms,
            },
            NativeLoadSurface {
                forward: &mut self.forward_pass,
            },
        )
    }
}
impl<'a> NativeDrawServices<'a> {
    pub(crate) fn bind_world(
        self,
        world: &'a mut NativeDrawWorld,
    ) -> native_pose_loan::NativeInstalledPoseLoan<'a> {
        world.borrow_installed_poses(
            self.failed_model_resolutions,
            self.animation_sync_ms,
            self.application_assets,
        )
    }
}

/// Actual per-object constructor lifetime, including authored NoDraw actors.
/// Module-level identities remain consistency checks while their broader move
/// is pending; lifecycle decisions use this canonical constructor record.
#[derive(Debug, Clone)]
pub(super) struct NativeDrawableLifetime {
    pub(super) identity: crate::assets::LiveDrawPlaybackIdentity,
    pub(super) auxiliary: Option<Arc<crate::game_logic::thing::ReceivingDrawModels>>,
    /// Last condition bits for which every module of this owner was observed
    /// marked and supported. Cleared on any install/recovery transition so
    /// same-bit re-marks stay exact.
    pub(super) last_supported_condition_bits: Option<u128>,
    #[cfg(feature = "game_client")]
    pub(super) last_mirrored_pose: Option<super::native_draw_source::MirroredDrawablePose>,
    #[cfg(feature = "game_client")]
    pub(super) binding: Option<game_client::core::PresentationDirectDrawableBindingKey>,
}
// Both pose queries and scene submission must match the same installed birth.
// An object ID alone can be recycled while an older frame is still in flight.
#[cfg(feature = "game_client")]
pub(super) fn matches_actor_binding(
    lifetimes: &game_engine::common::fast_hash::FxHashMap<NativeDrawOwnerId, NativeDrawableLifetime>,
    identity: &crate::assets::LiveDrawPlaybackIdentity,
    key: game_client::core::PresentationDirectDrawableBindingKey,
) -> bool {
    key.object_id == identity.object_id()
        && lifetimes.get(&NativeDrawOwnerId::Actor(key.object_id))
            .is_some_and(|life| life.identity == *identity && life.binding == Some(key))
}

#[derive(Default)]
pub(crate) struct NativeDrawWorld {
    #[cfg(feature = "game_client")]
    pub(super) pending_native_props: game_client::terrain::terrain_visual::TerrainPropQueue,
    #[cfg(feature = "game_client")]
    pub(super) pending_native_trees: game_client::terrain::terrain_visual::TerrainTreeQueue,
    pub(super) native_drawable_lifetimes:
        game_engine::common::fast_hash::FxHashMap<NativeDrawOwnerId, NativeDrawableLifetime>,
    /// Runtime identity and current state for each original Draw module.
    pub(super) drawable_visual_states: DrawableVisualStates,
    pub(super) live_draw_playback:
        HashMap<crate::assets::LiveDrawPlaybackKey, crate::assets::LiveDrawPlayback>,
    /// Validated payload awaiting actual receiving topology, consumed once.
    pub(super) pending_client_drawable_restore:
        Option<crate::save_load::snapshot::ClientDrawableWorldSnapshot>,
    pub(super) pending_client_drawable_imports:
        HashMap<(u32, u32), crate::save_load::snapshot::ClientDrawableStateSnapshot>,
}

impl NativeDrawWorld {
    pub(crate) fn borrow_installed_poses<'a>(
        &'a mut self,
        failed_model_resolutions: &'a mut pipeline_collect::FailedModelResolutions,
        animation_sync_ms: u32,
        application_assets: Option<Arc<Mutex<crate::assets::AssetManager>>>,
    ) -> native_pose_loan::NativeInstalledPoseLoan<'a> {
        native_pose_loan::NativeInstalledPoseLoan {
            #[cfg(feature = "game_client")]
            pending_native_props: &mut self.pending_native_props,
            #[cfg(feature = "game_client")]
            pending_native_trees: &mut self.pending_native_trees,
            native_drawable_lifetimes: &mut self.native_drawable_lifetimes,
            live_draw_playback: &mut self.live_draw_playback,
            drawable_visual_states: &mut self.drawable_visual_states,
            failed_model_resolutions,
            application_assets,
            pending_client_drawable_restore: &mut self.pending_client_drawable_restore,
            pending_client_drawable_imports: &mut self.pending_client_drawable_imports,
            animation_sync_ms,
        }
    }
}

impl RenderPipeline {
    /// Commit already constructed CPU Draw state after retiring the old Client.
    /// Device services and caches retain their application lifetime. Never copy
    /// bindings or replay Creating: candidate identity is already admitted.
    pub(crate) fn install_native_draw_world(&mut self, world: NativeDrawWorld) {
        self.invalidate_world_visual_state();
        self.frame_poses = Default::default();
        let current: &mut NativeDrawWorld = &mut self.native_draw_world;
        *current = world;
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn begin_draw_tick(&mut self) -> game_client::core::scene_access::TickAccess<NativeDrawWorld> {
        self.native_draw_world.begin_tick()
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn finish_draw_tick(&mut self, access: game_client::core::scene_access::TickAccess<NativeDrawWorld>) {
        self.native_draw_world.finish_tick(access);
    }

    pub(crate) fn set_reuse_collected_items(&mut self, reuse: bool) {
        self.reuse_collected_items = reuse;
    }

    pub(crate) fn has_cached_render_items(&self) -> bool {
        !self.render_items.is_empty()
    }

    pub(crate) fn animation_sync_ms(&self) -> u32 {
        self.animation_sync_ms
    }

    pub(crate) fn model_misses(&self) -> FailedModelResolutions {
        self.failed_model_resolutions.clone()
    }

    pub(crate) fn publish_model_misses(&mut self, misses: FailedModelResolutions) {
        self.failed_model_resolutions = misses;
    }

    pub(crate) fn application_assets_handle(
        &self,
    ) -> Option<Arc<Mutex<crate::assets::AssetManager>>> {
        self.forward_pass.application_assets.clone()
    }
}
