#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

impl RenderPipeline {
    pub(crate) fn reset_surface_presented(&mut self) {
        self.forward_pass.renderer.reset_surface_presented();
    }

    pub(crate) fn last_window_frame_output(
        &self,
    ) -> Option<ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput> {
        self.forward_pass.renderer.last_window_frame_output()
    }

    /// Retire renderer-side constructor receipts after the receiving
    /// GameClient has completed its source-ordered Drawable reset. This is
    /// intentionally separate from full world invalidation, which occurs
    /// after GameLogic's Object teardown callbacks.
    #[cfg(feature = "game_client")]
    pub(crate) fn retire_native_drawables_after_client_reset(
        &mut self,
        client: &game_client::core::game_client::NativeDrawableOwner<'_>,
    ) -> Result<(), String> {
        self.borrow_native_installed_poses()
            .retire_after_game_client_reset(client)?;
        if let Some(terrain) = self.native_terrain.as_mut() {
            terrain.retire_terrain_tracks_after_drawable_reset();
        }
        Ok(())
    }

    /// Initialize render pipeline - equivalent to C++ RenderPipeline::Initialize()
    pub fn initialize(
        engine: ww3d_engine::SharedEngine,
        graphics_system: &GraphicsSystem,
    ) -> Result<Self> {
        info!("Initializing RenderPipeline (C++ SAGE equivalent)");

        // Initialize forward pass
        let forward_pass = ForwardPass::initialize(engine, graphics_system)?;
        let (ambient_light, sun_color, sun_direction) = graphics_system.current_lighting();
        let initial_lighting = CachedLighting {
            #[cfg(feature = "game_client")]
            dynamic_lights: Vec::new(),
            sun_direction: Some(sun_direction),
            sun_color: Some(sun_color),
            ambient_color: Some(ambient_light),
            fog_color: None,
            fog_range: None,
            fogged_light_fraction: None,
        };

        info!("RenderPipeline initialized successfully");

        Ok(Self {
            #[cfg(feature = "game_client")]
            native_terrain: None,
            forward_pass,
            #[cfg(feature = "game_client")]
            view_filter_resources: Default::default(),
            #[cfg(feature = "game_client")]
            camera_fade_resources: Default::default(),
            selection_renderer_cache: Default::default(),
            occlusion_overlay_pipeline: None,
            minimap_renderer: None, // Will be initialized when needed
            minimap_base_needs_refresh: false,
            heightmap_path_hint: None,
            pending_heightmap_hint_load: false,
            skybox_textures_hint: None,
            skybox_enabled: true,
            heightmap_world_size: None,
            #[cfg(feature = "game_client")]
            radar_terrain_colors: None,
            #[cfg(feature = "game_client")]
            radar_terrain_colors_generation: 0,
            #[cfg(feature = "game_client")]
            radar_terrain_colors_admitted_generation: 0,
            cached_lighting: Some(initial_lighting.clone()),
            cached_terrain_lighting: Some(initial_lighting),
            model_warmup: Default::default(),
            hlod_aggregate_prewarm_attempts: HashSet::new(),
            render_items: Vec::new(),
            interpolation: Default::default(),
            wheels: Default::default(),
            soldiers: Default::default(),
            ruins: Default::default(),
            remains: Default::default(),
            committed_host_ghost_draws: Vec::new(),
            frame_number: 0,
            current_pass: None,
            current_player_id: 0, // Default to player 0
            missing_ini_objects: HashSet::new(),
            template_fallback_texture_cache: HashMap::new(),
            failed_model_resolutions: Default::default(),
            reuse_collected_items: false,
            sinking_hulls: Default::default(),
            debug_last_alive_objects: 0,
            debug_last_terrain_chunks: 0,
            debug_last_terrain_visible_chunks: 0,
            debug_last_terrain_total_chunks: 0,
            debug_last_selection_indicators: 0,
            debug_last_ui_draw_items: 0,
            debug_last_live_unit_identity_reads: 0,
            debug_last_presentation_live_fallback_reads: 0,
            debug_last_fow_filtered: 0,
            debug_last_frustum_culled: 0,
            debug_last_present_ms: 0.0,
            debug_last_collect_ms: 0.0,
            debug_last_terrain_ms: 0.0,
            debug_last_forward_ms: 0.0,
            debug_last_model_missing: 0,
            debug_last_deferred_model_loads: 0,
            debug_last_deferred_model_load_budget: 0,
            debug_last_model_budget_skips: 0,
            debug_last_zero_mesh_models: 0,
            debug_last_missing_model_samples: Vec::new(),
            debug_warned_bad_mesh_transforms: HashSet::new(),
            model_cull_bounds_cache: HashMap::new(),
            native_draw_world: Default::default(),
            frame_poses: Default::default(),
            #[cfg(feature = "game_client")]
            frozen_ghost_scene: None,
            animation_sync_ms: 0,
            presentation_frame: None,
            unit_preparation: Default::default(),
            #[cfg(feature = "game_client")]
            frozen_specialized_draw: None,
            #[cfg(feature = "game_client")]
            frozen_material_draw: None,
            presentation_direct_shroud_states: HashMap::new(),
            presentation_direct_shroud_host_epoch: None,
            tactical_viewport: Default::default(),
        })
    }

    /// Bind this renderer to its application asset owner after asset
    /// initialization. The renderer captures that owner and still resolves
    /// textures lazily at first material use.
    pub(crate) fn bind_application_assets(
        &mut self,
        application_assets: Arc<Mutex<crate::assets::AssetManager>>,
    ) {
        install_archive_pass_texture_provider(
            &self.forward_pass.renderer,
            Arc::clone(&application_assets),
        );
        if let Ok(mut manager) = application_assets.lock() {
            // Startup model misses before archive-backed resolution was bound
            // need one retry through this renderer's asset owner.
            manager.clear_missing_model_cache();
        }
        self.template_fallback_texture_cache.clear();
        self.model_warmup = Default::default();
        self.hlod_aggregate_prewarm_attempts.clear();
        self.forward_pass.application_assets = Some(application_assets);
    }

    /// Keep selection GPU resources on the same device as the scene renderer.
    /// A new RenderPipeline starts empty; the cache also checks device/queue
    /// identity if the forward pass is replaced during this instance's life.
    pub(crate) fn selection_renderer(
        &mut self,
    ) -> Arc<crate::graphics::selection_renderer::SelectionRenderer> {
        self.selection_renderer_cache.get_or_create(
            Arc::clone(&self.forward_pass.device),
            Arc::clone(&self.forward_pass.queue),
        )
    }

    pub fn debug_selection_renderer_creations(&self) -> u64 {
        self.selection_renderer_cache.creation_count()
    }

    pub fn debug_selection_renderer_build_time(&self) -> Duration {
        self.selection_renderer_cache.build_time()
    }

    /// Buildings that died lately, and the blasts that may move what they left.
    #[cfg(feature = "game_client")]
    pub(crate) fn hear_falls(
        &mut self, falls: &[crate::game_logic::gunnery::Fall],
        charges: &[game_client::effects::particle_renderer::Charge], knocks: &[crate::game_logic::gunnery::Knock], now: u32,
    ) {
        use game_client::effects::particle_renderer::ChargeKind;
        use glam::Vec3Swizzles;
        self.ruins.hear(falls.iter().map(|f| (f.id, f.tick)), charges.iter().filter(|c| c.kind == ChargeKind::Blast)
            .map(|c| ruins::Blow { at: c.at.xzy(), tick: c.tick, damage: c.damage, reach: c.reach }),
            &knocks.iter().map(|k| ruins::Knock { id: k.id, at: k.at, tick: k.tick, left: k.left }).collect::<Vec<_>>(), now);
    }

    /// Provide full presentation snapshot for the next collect_render_items pass.
    pub fn set_presentation_frame(
        &mut self,
        frame: Option<Arc<crate::presentation_frame::PresentationFrame>>,
    ) {
        #[cfg(feature = "game_client")]
        if let (Some(terrain), Some(frame)) = (self.native_terrain.as_mut(), frame.as_ref()) {
            terrain
                .set_use_3way_terrain_blends(frame.world_env.use_3way_terrain_blends.unwrap_or(1));
            let water_areas = &frame.world_env.water_areas;
            if self
                .presentation_frame
                .as_ref()
                .is_none_or(|previous| &previous.world_env.water_areas != water_areas)
            {
                terrain.set_map_water_areas(
                    water_areas
                        .iter()
                        .map(|area| area.to_terrain_water_area())
                        .collect(),
                );
            }
        }
        #[cfg(feature = "game_client")]
        specialized_draw_inputs::FrozenSpecializedDrawFrame::retain_for_frame(
            &mut self.frozen_specialized_draw,
            frame.as_ref(),
        );
        self.forward_pass.object_scene_lights =
            frame.as_ref().map_or_else(Default::default, |frame| {
                frame.world_env.object_global_lights
            });
        let previous = std::mem::replace(&mut self.presentation_frame, frame);
        if let Some(frame) = &self.presentation_frame {
            self.unit_preparation.schedule(frame);
            // Prioritize the incoming frame. Returning old storage is optional.
            if let Some(previous) = previous {
                self.unit_preparation.retire(previous);
            }
        }
        self.reset_draw_inputs();
    }

    pub(crate) fn vacant_snapshot_storage(
        &self,
    ) -> crate::presentation_frame::render_worker::SnapshotStorage {
        self.unit_preparation.vacant_storage()
    }

    /// Start projection before UI and camera work on render-only wakes.
    /// A newly published frame may already have an outstanding ticket.
    pub(crate) fn prepare_published_units(&mut self, frame: &Arc<crate::presentation_frame::PresentationFrame>) {
        self.unit_preparation.begin_draw(frame);
    }

    pub(crate) fn finish_published_units(
        &mut self,
        frame: &Arc<crate::presentation_frame::PresentationFrame>,
    ) {
        self.unit_preparation.end_draw(frame);
    }

    /// Repeated interpolated draws keep the installed map, lighting and
    /// specialized data. Only per-draw observations need a fresh handoff.
    pub(crate) fn begin_presentation_draw(
        &mut self,
        frame: Option<&Arc<crate::presentation_frame::PresentationFrame>>,
    ) {
        if frame.is_some_and(|frame| self.shares_presentation_frame(frame)) {
            self.reset_draw_inputs();
        } else {
            self.set_presentation_frame(frame.cloned());
        }
    }

    fn reset_draw_inputs(&mut self) {
        #[cfg(feature = "game_client")]
        {
            // A material capture is completed for one explicit Draw handoff,
            // even when the same immutable frame is presented again.
            self.frozen_material_draw = None;
        }
        // Direct-host shroud state is meaningful only for this exact frozen
        // topology. Main installs its replacement sidecar immediately after
        // this call; every other handoff intentionally stays empty rather
        // than reusing an object ID from an earlier frame.
        self.presentation_direct_shroud_states.clear();
        self.presentation_direct_shroud_host_epoch = None;
        // Frame setup may run repeatedly during load/UI seeding. Keep the
        // detached Drawable payload until actual collection admits this frame.
        #[cfg(feature = "game_client")]
        if !self.native_draw_world.available() {
            // The next collection starts only after the callback phase ends.
            return;
        }
        self.native_draw_world.pending_client_drawable_imports.clear();
    }

    /// Capture completed module values after the driving client has synced.
    /// Weak frame identity permits first-frame seeding without retaining or
    /// copying the large PresentationFrame allocation.
    #[cfg(feature = "game_client")]
    pub(crate) fn capture_specialized_draw_inputs(
        &mut self,
        frame: &Arc<crate::presentation_frame::PresentationFrame>,
        client: &game_client::core::GameClient,
        host_epoch: u64,
    ) {
        self.frozen_specialized_draw = Some(
            specialized_draw_inputs::FrozenSpecializedDrawFrame::capture(
                frame,
                host_epoch,
                client.presentation_specialized_draw_snapshots(host_epoch),
            ),
        );
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn ensure_specialized_draw_inputs(
        &mut self,
        frame: &Arc<crate::presentation_frame::PresentationFrame>,
        client: &game_client::core::GameClient,
        host_epoch: u64,
    ) {
        specialized_draw_inputs::FrozenSpecializedDrawFrame::ensure_for_frame(
            &mut self.frozen_specialized_draw,
            frame,
            host_epoch,
            || client.presentation_specialized_draw_snapshots(host_epoch),
        );
    }

    /// Replace completed Drawable material values at every render handoff.
    /// Reusing the frozen topology must never reuse an earlier Draw result.
    #[cfg(feature = "game_client")]
    pub(crate) fn capture_direct_draw_inputs(
        &mut self,
        frame: &Arc<crate::presentation_frame::PresentationFrame>,
        client: &game_client::core::GameClient,
        host_epoch: u64,
    ) {
        let (materials, shroud) =
            material_draw_inputs::FrozenMaterialDrawFrame::capture(frame, client, host_epoch);
        self.set_presentation_direct_shroud_states(shroud);
        self.frozen_material_draw = Some(materials);
    }

    pub(crate) fn set_native_radar_frame(
        &mut self,
        frame: crate::graphics::ui_radar::NativeRadarFrame,
    ) {
        self.forward_pass.native_radar_frame = Some(frame);
    }

    /// Copy the receiving View's admitted integer viewport. Render adapters
    /// never reconstruct its height from a fractional surface size.
    pub(crate) fn set_tactical_3d_viewport(
        &mut self,
        viewport: crate::presentation_frame::camera::viewport::TacticalViewport,
    ) {
        self.tactical_viewport = viewport;
        self.forward_pass.tactical_viewport = viewport;
    }

    pub(crate) fn tactical_viewport(
        &self,
    ) -> crate::presentation_frame::camera::viewport::TacticalViewport {
        self.tactical_viewport
    }

    pub fn tactical_viewport_pixel_size(&self) -> (f32, f32) {
        let (width, height) = self.tactical_viewport.size();
        (width as f32, height as f32)
    }

    /// Exact admitted origin and dimensions, including offset tactical views.
    pub fn tactical_viewport_pixel_rect(&self) -> (f32, f32, f32, f32) {
        self.tactical_viewport.pixel_rect()
    }

    /// Install the immutable direct-host shroud sidecar for the frame just
    /// supplied to [`Self::set_presentation_frame`].
    ///
    /// Main obtains each entry through GameClient's guarded current binding
    /// query before calling this method. This renderer-owned method performs
    /// no GameClient/GameLogic read and merely replaces the current-frame map.
    pub fn set_presentation_direct_shroud_states<I>(&mut self, states: I)
    where
        I: IntoIterator<Item = FrozenDirectDrawableShroudState>,
    {
        self.presentation_direct_shroud_states.clear();
        self.presentation_direct_shroud_host_epoch = None;
        for state in states {
            if state.host_epoch == 0
                || state.object_id.0 == 0
                || state.drawable_id == 0
                || state.binding_generation == 0
            {
                continue;
            }
            match self.presentation_direct_shroud_host_epoch {
                None => self.presentation_direct_shroud_host_epoch = Some(state.host_epoch),
                Some(epoch) if epoch == state.host_epoch => {}
                // A renderer handoff must describe exactly one current host
                // world.  Mixed epochs are a malformed/stale batch, not a
                // reason to merge object IDs across world replacements.
                Some(_) => continue,
            }
            self.presentation_direct_shroud_states
                .insert(state.object_id, state);
        }
    }

    /// Discard renderer-local state tied to the current logical world.
    ///
    /// This is deliberately *not* part of [`Self::set_presentation_frame`]: a
    /// presentation frame can be absent during an ordinary handoff, while a
    /// successful map install, reset, or complete `GameLogic` replacement
    /// invalidates every raw object-id timeline.  Asset, terrain, minimap,
    /// lighting, and frame-counter caches have their own lifetimes and remain
    /// intact here.
    pub fn invalidate_world_visual_state(&mut self) {
        #[cfg(feature = "game_client")]
        self.native_draw_world.pending_native_props.clear();
        #[cfg(feature = "game_client")]
        self.native_draw_world.pending_native_trees.clear();
        self.native_draw_world.native_drawable_lifetimes.clear();
        self.wheels = Default::default();
        self.soldiers = Default::default();
        self.ruins = Default::default();
        self.remains = Default::default();
        clear_visual_world_state_components(
            &mut self.native_draw_world.drawable_visual_states,
            &mut self.render_items,
            &mut self.current_pass,
        );
        self.presentation_frame = None;
        self.forward_pass.object_scene_lights = Default::default();
        self.presentation_direct_shroud_states.clear();
        self.presentation_direct_shroud_host_epoch = None;
        self.native_draw_world.pending_client_drawable_restore = None;
        self.native_draw_world.pending_client_drawable_imports.clear();
        #[cfg(feature = "game_client")]
        {
            self.frozen_ghost_scene = None;
            self.frozen_material_draw = None;
            // Captures belong to this world, not each immutable frame handoff.
            self.view_filter_resources = Default::default();
        }
        self.hlod_aggregate_prewarm_attempts.clear();
        self.model_warmup = Default::default();
    }

    #[inline]
    pub fn presentation_frame(&self) -> Option<&crate::presentation_frame::PresentationFrame> {
        self.presentation_frame.as_deref()
    }

    /// Retain the same immutable snapshot for another presentation consumer.
    #[inline]
    pub fn presentation_frame_handle(
        &self,
    ) -> Option<Arc<crate::presentation_frame::PresentationFrame>> {
        self.presentation_frame.clone()
    }

    /// Diagnostic identity check: render/UI consumers retain one frozen roster.
    pub fn shares_presentation_frame(
        &self,
        frame: &Arc<crate::presentation_frame::PresentationFrame>,
    ) -> bool {
        self.presentation_frame
            .as_ref()
            .is_some_and(|installed| Arc::ptr_eq(installed, frame))
    }

    #[inline]
    pub fn presentation_frame_mut(
        &mut self,
    ) -> Option<&mut crate::presentation_frame::PresentationFrame> {
        self.presentation_frame.as_mut().map(Arc::make_mut)
    }

    #[cfg(feature = "game_client")]
    pub fn frozen_ghost_scene(&self) -> Option<&game_client::render_bridge::FrozenGhostSceneFrame> {
        self.frozen_ghost_scene.as_ref()
    }

    /// Live GameLogic identity reads during last unit mesh collect (0 when presentation owns pass).
    pub fn last_live_unit_identity_reads(&self) -> usize {
        self.debug_last_live_unit_identity_reads
    }

    /// Live GameLogic dual-reads observed while presentation_frame was installed.
    /// Honesty residual: must remain 0 on the presentation-owned path.
    pub fn last_presentation_live_fallback_reads(&self) -> usize {
        self.debug_last_presentation_live_fallback_reads
    }

    /// Residual: presentation dual-read honesty — must stay 0 when frame installed.
    pub fn presentation_live_fallback_honesty_ok(&self) -> bool {
        self.debug_last_presentation_live_fallback_reads == 0
    }

    /// Pure unit-identity + FOW collection for the main mesh pass (no GameLogic borrow).
    ///
    /// Production `collect_render_items` uses this when a presentation frame is set.
    /// W3D mesh asset load remains outside this helper.
    pub fn collect_unit_render_inputs_from_presentation(
        frame: &crate::presentation_frame::PresentationFrame,
    ) -> Vec<crate::presentation_frame::UnitRenderInput> {
        // Wave 502: stealth filter/alpha applied inside unit_render_inputs (presentation-only).
        // Wave 503: disguise mesh swap + construction bits via stamp helper.
        // Wave 504: contained units filtered; garrisoned bits in stamp helper.
        // Wave 505: parachuting/jetexhaust/using-weapon stamp via unit_render_inputs.
        // Wave 506: weaponset veterancy stamp via unit_render_inputs.
        // Wave 507: over-water + transport RIDER stamp via unit_render_inputs.
        // Wave 508: body-damage / disguise / stun stamp via unit_render_inputs.
        // Wave 509: topple/freefall/night/snow stamp via unit_render_inputs.
        // Wave 510: captured/loaded/overcharge stamp via unit_render_inputs.
        // Wave 511: burned/aflame/cheer/carry stamp via unit_render_inputs.
        // Wave 512: continuous-fire/prone/preattack/turret stamp via unit_render_inputs.
        // Wave 513: jammed/dying/reload/packing stamp via unit_render_inputs.
        // Wave 515: surrender/raising-flag stamp via unit_render_inputs.
        frame.unit_render_inputs()
    }

    /// Backward-compatible: store IDs-only by building a minimal frame is not needed;
    /// prefer set_presentation_frame. Kept as thin alias for call sites.
    pub fn set_presentation_object_ids(&mut self, ids: Option<Vec<ObjectID>>) {
        if ids.is_none() {
            self.presentation_frame = None;
            self.forward_pass.object_scene_lights = Default::default();
            #[cfg(feature = "game_client")]
            {
                self.frozen_specialized_draw = None;
                self.frozen_material_draw = None;
            }
        }
        // IDs-only path no longer used; clear frame when None.
    }
}

#[cfg(test)]
mod presentation_handle_tests {
    use super::*;

    #[test]
    fn presentation_handles_share_frozen_frame_and_mutation_detaches() {
        let mut logic = crate::game_logic::GameLogic::new();
        let mut host: Arc<crate::presentation_frame::PresentationFrame> =
            crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
                .unwrap()
                .into();
        let original_supplies = host.local_supplies;
        let renderer = host.clone();
        let ui = renderer.clone();
        assert!(Arc::ptr_eq(&host, &renderer));
        assert!(Arc::ptr_eq(&renderer, &ui));
        Arc::make_mut(&mut host).local_supplies = original_supplies.wrapping_add(1);
        assert!(!Arc::ptr_eq(&host, &renderer));
        assert!(Arc::ptr_eq(&renderer, &ui));
        assert_eq!(renderer.local_supplies, original_supplies);
        assert_eq!(ui.local_supplies, original_supplies);
        assert_eq!(host.local_supplies, original_supplies.wrapping_add(1));
    }
}

impl RenderPipeline {
    /// Observe an actual Sync operation. Pose evaluation stays lazy on each owner.
    pub(crate) fn observe_animation_sync(&mut self, sync_time_ms: u32) {
        self.animation_sync_ms = sync_time_ms;
        self.forward_pass.renderer.ww3d.sync(sync_time_ms);
    }

    /// Apply map-authored ARGB shadow color to the stencil shadow volume renderer
    /// (`WorldHeightMap.cpp:822-827` -> `TheW3DShadowManager->setShadowColor`).
    pub fn set_shadow_color_argb(&mut self, argb: u32) {
        let _ = ww3d_renderer_3d::Renderer::with_global_mut(
            &self.forward_pass.renderer.ww3d,
            |renderer| {
                renderer.set_shadow_color_argb(argb);
                Ok(())
            },
        );
    }

    /// Drain WW3D attachment records from the owned session renderer.
    pub(crate) fn drain_pending_attachments(&mut self) -> Vec<ww3d_renderer_3d::AttachmentRecord> {
        ww3d_renderer_3d::Renderer::with_global_mut(&self.forward_pass.renderer.ww3d, |renderer| {
            Ok(renderer.take_pending_attachments())
        })
        .unwrap_or_default()
    }
}
