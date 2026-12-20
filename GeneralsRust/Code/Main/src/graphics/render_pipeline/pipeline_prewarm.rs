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

/// Match the exact first clip selected by the native W3D Draw owner.
fn draw_animation_for_prewarm(draw: &crate::assets::AuthoredDrawModel) -> Option<&str> {
    if draw.model_key.trim().is_empty()
        || matches!(
            draw.animation_mode,
            crate::assets::AuthoredDrawAnimationMode::Unsupported(_)
        )
    {
        return None;
    }
    let identity = draw.animations.first()?.name.trim();
    (!identity.is_empty() && !identity.eq_ignore_ascii_case("none")).then_some(identity)
}

impl RenderPipeline {
    /// Resolve exact external raw HAnim files from the frozen presentation
    /// frame before the mesh collector runs. Collection itself may only read
    /// the resulting cache: opening an archive there would make a snapshot's
    /// selected Draw state depend on timing and could stall the render pass.
    ///
    /// The collector currently selects the first authored animation in a
    /// multi-clip state. Warm that same HAnim even for a list of idle clips.
    pub(super) fn prewarm_frozen_draw_animation_bindings(
        &mut self,
        deferred_companion_budget: Option<usize>,
    ) -> usize {
        let Some(presentation) = self.presentation_frame.as_ref() else {
            return 0;
        };

        let mut requests = Vec::<(String, String)>::new();
        let mut seen = HashSet::new();
        for input in presentation.unit_render_inputs_shared().iter() {
            if deferred_companion_budget.is_some() && !input.fow_visibility.should_render() {
                continue;
            }
            for draw_model in input.draw_models.iter() {
                let Some(identity) = draw_animation_for_prewarm(draw_model) else {
                    continue;
                };
                // This is only an in-frame de-duplication optimization. The
                // persistent AssetManager cache uses identity + hierarchy,
                // never this model-key string.
                let request_key = format!(
                    "{}\u{0}{}",
                    draw_model.model_key.to_ascii_lowercase(),
                    identity.to_ascii_lowercase()
                );
                if seen.insert(request_key) {
                    requests.push((draw_model.model_key.clone(), identity.to_string()));
                }
            }
        }

        if requests.is_empty() {
            return 0;
        }

        let Some(asset_manager_arc) = self.forward_pass.application_assets.as_ref() else {
            return 0;
        };
        let Ok(mut asset_manager) = asset_manager_arc.lock() else {
            warn!("W3D Draw companion prewarm skipped: asset manager mutex poisoned");
            return 0;
        };
        let mut companion_load_attempts = 0;
        for (model_key, identity) in requests {
            match deferred_companion_budget {
                Some(limit) if companion_load_attempts == limit => break,
                Some(_) => {
                    let model_key =
                        crate::assets::mesh_asset_resolve::canonical_model_key(&model_key);
                    if asset_manager
                        .try_load_w3d_companion_for_cached_geometry(&model_key, &identity)
                    {
                        companion_load_attempts += 1;
                    }
                }
                None => {
                    asset_manager.prewarm_w3d_draw_animation_binding(&model_key, &identity);
                }
            }
        }
        companion_load_attempts
    }

    /// Populate the strict C++ render-object registry for source HLOD
    /// `AdditionalModels` and rigid HMODEL connections before collection
    /// begins. Collection itself uses only cache lookups: opening an archive
    /// while building RenderItems would make a frozen presentation frame
    /// timing-dependent and can stall WGPU.
    ///
    /// This runs only from the already-authorized synchronous prewarm lane.
    /// It starts from resident normal models, then follows only exact HLOD and
    /// rigid HMODEL prototype records to a bounded token count. Missing,
    /// malformed, and SKIN_NODE source children are remembered as attempted or
    /// absent; they never turn into a presentation alias or fallback cube.
    pub(super) fn prewarm_cached_hlod_aggregate_render_objects(
        &mut self,
        graphics_system: &GraphicsSystem,
    ) {
        const MAX_HLOD_AGGREGATE_PREWARM_TOKENS: usize = 96;

        let mut pending = VecDeque::new();
        for (_, model) in graphics_system.get_all_models() {
            pending
                .extend(super::hlod_aggregate_render::aggregate_prototype_names_for_prewarm(model));
        }
        if pending.is_empty() {
            return;
        }

        let Some(asset_manager_arc) = self.forward_pass.application_assets.as_ref() else {
            return;
        };
        let Ok(mut asset_manager) = asset_manager_arc.lock() else {
            warn!("HLOD aggregate prewarm skipped: asset manager mutex poisoned");
            return;
        };

        let mut attempted_now = 0usize;
        let mut resolved_now = 0usize;
        while let Some(full_name) = pending.pop_front() {
            if attempted_now >= MAX_HLOD_AGGREGATE_PREWARM_TOKENS {
                break;
            }
            let identity_key = full_name.to_ascii_lowercase();
            if full_name.is_empty() || !self.hlod_aggregate_prewarm_attempts.insert(identity_key) {
                continue;
            }
            attempted_now += 1;

            let Some(prototype) =
                asset_manager.resolve_w3d_render_object_prototype_blocking(&full_name)
            else {
                continue;
            };
            resolved_now += 1;

            let Some(source_model) =
                asset_manager.cached_w3d_render_object_source_model(&prototype)
            else {
                continue;
            };
            match prototype.kind() {
                // An independently created HLOD can contribute its exact
                // constructor-selected LOD children and `AdditionalModels`.
                // The registry token's immutable index is authoritative: a
                // source W3D may contain several independent HLOD chunks.
                crate::assets::W3dRenderObjectPrototypeKind::Hlod { hlod_index } => {
                    pending.extend(
                        super::hlod_aggregate_render::hlod_prototype_names_for_prewarm(
                            source_model,
                            hlod_index,
                        ),
                    );
                }
                crate::assets::W3dRenderObjectPrototypeKind::Hmodel { hmodel_index } => {
                    // This intentionally reuses the HMODEL renderer's exact
                    // default-root/named-HTree validation. It sees only
                    // NODE/COLLISION_NODE; a SKIN_NODE cannot be warmed into
                    // an inferred-palette render path.
                    pending.extend(
                        super::hlod_aggregate_render::hmodel_rigid_node_names_for_prewarm(
                            source_model,
                            hmodel_index,
                        ),
                    );
                }
                crate::assets::W3dRenderObjectPrototypeKind::Collection { collection_index } => {
                    if let Some(collection) = source_model.collections.get(collection_index) {
                        pending.extend(collection.object_names.iter().cloned());
                    }
                }
                crate::assets::W3dRenderObjectPrototypeKind::Aggregate { aggregate_index } => {
                    if let Some(aggregate) = source_model.aggregates.get(aggregate_index) {
                        if !aggregate.base_model_name.is_empty() {
                            pending.push_back(aggregate.base_model_name.clone());
                        }
                        pending.extend(
                            aggregate
                                .subobjects
                                .iter()
                                .map(|sub| sub.subobject_name.clone()),
                        );
                    }
                }
                crate::assets::W3dRenderObjectPrototypeKind::DistLod { dist_lod_index } => {
                    if let Some(dist_lod) = source_model.dist_lods.get(dist_lod_index) {
                        pending.extend(dist_lod.lods.iter().map(|lod| lod.render_obj_name.clone()));
                    }
                }
                crate::assets::W3dRenderObjectPrototypeKind::Mesh { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Emitter { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Dazzle { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Box { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Ring { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Sphere { .. }
                | crate::assets::W3dRenderObjectPrototypeKind::Null { .. } => {}
            }
        }

        if attempted_now > 0 {
            debug!(
                "HLOD aggregate prewarm: attempted={} resolved={} remaining={} cap={}",
                attempted_now,
                resolved_now,
                pending.len(),
                MAX_HLOD_AGGREGATE_PREWARM_TOKENS
            );
        }
    }

    pub(super) fn prewarm_startup_models(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        allow_sync_model_loads: bool,
    ) {
        if self.forward_pass.application_assets.is_none() {
            // Binding happens after pipeline construction; do not consume the
            // map's prewarm signature before the receiving owner exists.
            return;
        }
        // Presentation-only: map signature comes from frozen world_env.
        let Some(pres) = self.presentation_frame.as_ref() else {
            return;
        };
        let map_name = pres.world_env.map_name.clone();
        let signature = pres.world_env.prewarm_signature(pres.fow_shell_bypass);

        if self
            .last_startup_model_prewarm_signature
            .as_deref()
            .is_some_and(|prev| prev == signature)
        {
            return;
        }

        // Prefer frozen prewarm names from PresentationWorldEnv (capped list).
        // When a presentation frame is installed, never re-query live map metadata
        // (empty prewarm list is fail-closed: skip names rather than dual-read logic).
        let template_names = &pres.world_env.prewarm_template_names;

        let mut candidates: Vec<String> = Vec::new();
        let mut seen = HashSet::new();

        if !template_names.is_empty() {
            if let Some(asset_manager_arc) = self.forward_pass.application_assets.as_ref() {
                if let Ok(asset_manager) = asset_manager_arc.lock() {
                    for template_raw in template_names.iter() {
                        let template = template_raw.trim();
                        if template.is_empty() {
                            continue;
                        }
                        if !Self::should_prewarm_startup_map_template(&asset_manager, template) {
                            continue;
                        }
                        let key = template.to_ascii_lowercase();
                        if seen.insert(key) {
                            candidates.push(template.to_string());
                        }
                    }
                } else {
                    warn!("Startup model prewarm skipped: asset manager mutex poisoned");
                }
            }
        }

        let prewarm_limit = if allow_sync_model_loads { 48 } else { 12 };
        candidates.truncate(prewarm_limit);
        if candidates.is_empty() {
            self.last_startup_model_prewarm_signature = Some(signature);
            return;
        }

        let mut cached_to_graphics = 0usize;
        let mut stats = ModelPrewarmStats::default();
        let mut prewarm_texture_names: Vec<String> = Vec::new();

        if let Some(asset_manager_arc) = self.forward_pass.application_assets.as_ref() {
            match asset_manager_arc.lock() {
                Ok(mut asset_manager) => {
                    stats = asset_manager.prewarm_object_models_blocking(candidates.iter());
                    // C++ loads every condition-state model of a used template up
                    // front. Damage transitions mid-combat must not be the first
                    // time a `_D`/`_E`/`_R` variant mesh or texture is fetched.
                    let mut variant_names = Vec::new();
                    let mut variant_seen = HashSet::new();
                    for template in &candidates {
                        let Some(definition) = asset_manager.get_object_definition(template) else {
                            continue;
                        };
                        for module in &definition.draw_modules {
                            for state in &module.condition_states {
                                if let crate::assets::ini_parser::AuthoredConditionModel::Named(model) =
                                    &state.model
                                {
                                    let key = model.to_ascii_lowercase();
                                    if !model.trim().is_empty() && variant_seen.insert(key) {
                                        variant_names.push(model.clone());
                                    }
                                }
                            }
                        }
                    }
                    if !variant_names.is_empty() {
                        asset_manager.prewarm_object_models_blocking(variant_names.iter());
                    }
                    let mut texture_seen = HashSet::new();
                    let mut collect_model_textures = |asset_manager: &crate::assets::AssetManager,
                                                      name: &str| {
                        if let Some(model) = asset_manager.get_cached_model(name) {
                            for texture in &model.texture_names {
                                let key = texture.to_ascii_lowercase();
                                if !texture.trim().is_empty() && texture_seen.insert(key) {
                                    prewarm_texture_names.push(texture.clone());
                                }
                            }
                        }
                    };
                    for name in candidates.iter().chain(variant_names.iter()) {
                        collect_model_textures(&asset_manager, name);
                        if let Some(resolved) = asset_manager.get_model_for_object(name) {
                            collect_model_textures(&asset_manager, &resolved);
                        }
                    }
                    for name in &candidates {
                        if let Some(model) = asset_manager.get_cached_model(name) {
                            let resolved_name = asset_manager
                                .get_model_for_object(name)
                                .unwrap_or_else(|| name.clone());
                            graphics_system.cache_model(resolved_name.clone(), model.clone());
                            if resolved_name != *name {
                                graphics_system.cache_model(name.clone(), model);
                            }
                            cached_to_graphics += 1;
                        }
                    }
                    // Damage variants render through the same graphics cache.
                    for name in &variant_names {
                        if let Some(model) = asset_manager.get_cached_model(name) {
                            graphics_system.cache_model(name.clone(), model);
                        }
                    }
                }
                Err(_) => {
                    warn!("Startup model prewarm skipped: asset manager mutex poisoned");
                }
            }
        }
        if !prewarm_texture_names.is_empty() {
            if let Err(e) = self.prewarm_textures_blocking(prewarm_texture_names.iter()) {
                warn!("Startup texture prewarm failed: {e}");
            }
        }

        info!(
            "Startup model prewarm: map='{}' candidates={} requested={} cache_hits={} resolved={} missing={} graphics_cached={}",
            if map_name.is_empty() {
                "<unknown>"
            } else {
                &map_name
            },
            candidates.len(),
            stats.requested,
            stats.cache_hits,
            stats.resolved,
            stats.missing,
            cached_to_graphics
        );

        self.last_startup_model_prewarm_signature = Some(signature);
    }

    pub(super) fn maybe_load_heightmap_hint_after_first_present(
        &mut self,
        graphics_system: &GraphicsSystem,
    ) {
        if !self.pending_heightmap_hint_load || self.frame_number <= 1 {
            return;
        }

        let Some(world_bounds) = self
            .presentation_frame
            .as_ref()
            .map(|p| p.world_env.world_bounds_vec3())
        else {
            return;
        };
        match self.load_heightmap_from_hint(
            &graphics_system.device_arc(),
            &graphics_system.queue_arc(),
            Some(world_bounds),
        ) {
            Ok(()) => {
                self.pending_heightmap_hint_load = false;
            }
            Err(err) => {
                warn!("Deferred heightmap hint load failed: {}", err);
                self.pending_heightmap_hint_load = false;
            }
        }
    }

    /// Build visible terrain chunks before the first interactive shell frame.
    /// The first `render`+`update` is the multi-hundred-ms hitch.
    #[cfg(feature = "game_client")]
    pub(crate) fn warm_loaded_terrain(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow: &game_client::snow::SnowRenderState,
        motion: crate::presentation_frame::PresentationTerrainMotion,
    ) -> Result<()> {
        self.update_and_enqueue_terrain_pass_with_motion(
            view_matrix,
            projection_matrix,
            snow,
            Some(motion),
        )
    }

    #[cfg(feature = "game_client")]
    pub(super) fn update_and_enqueue_terrain_pass(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow: &game_client::snow::SnowRenderState,
    ) -> Result<()> {
        self.update_and_enqueue_terrain_pass_with_motion(view_matrix, projection_matrix, snow, None)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn update_and_enqueue_terrain_pass_after_tree_cpu(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        snow: &game_client::snow::SnowRenderState,
        tree_receipt: Option<&game_client::terrain::TreeCpuDrawReceipt>,
        receiver: &dyn NativeFrameRenderReceiver,
        draw_water_tracks: bool,
    ) -> Result<()> {
        self.update_and_enqueue_terrain_pass_observed(
            view,
            projection,
            snow,
            None,
            Some((tree_receipt, receiver, draw_water_tracks)),
        )
    }
    #[cfg(feature = "game_client")]
    pub(super) fn update_and_enqueue_terrain_pass_with_motion(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow: &game_client::snow::SnowRenderState,
        warm_motion: Option<crate::presentation_frame::PresentationTerrainMotion>,
    ) -> Result<()> {
        self.update_and_enqueue_terrain_pass_observed(
            view_matrix,
            projection_matrix,
            snow,
            warm_motion,
            None,
        )
    }
    #[cfg(feature = "game_client")]
    fn update_and_enqueue_terrain_pass_observed(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow: &game_client::snow::SnowRenderState,
        warm_motion: Option<crate::presentation_frame::PresentationTerrainMotion>,
        native_after_tree: Option<(
            Option<&game_client::terrain::TreeCpuDrawReceipt>,
            &dyn NativeFrameRenderReceiver,
            bool,
        )>,
    ) -> Result<()> {
        static LOGGED_ZERO_TERRAIN_CHUNKS: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        static LOGGED_NONZERO_TERRAIN_CHUNKS: std::sync::OnceLock<()> = std::sync::OnceLock::new();

        let snow_min_height = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| frame.world_env.runtime_heightmap.as_ref())
            .map_or(0., |heightmap| heightmap.min_height);
        let terrain_pass_started = Instant::now();
        let motion = warm_motion.or_else(|| {
            self.presentation_frame
                .as_ref()
                .map(|frame| frame.world_env.terrain_motion)
        });
        if let Some(terrain_visual) = self.native_terrain.as_mut() {
            let motion = motion
                .ok_or_else(|| anyhow::anyhow!("receiving terrain frame observation is absent"))?
                .native()
                .map_err(anyhow::Error::msg)?;
            let client_view_matrix = Mat4::from_cols_array_2d(&view_matrix.to_cols_array_2d());
            let client_projection_matrix =
                Mat4::from_cols_array_2d(&projection_matrix.to_cols_array_2d());
            let terrain_render_started = Instant::now();
            (if let Some((tree_receipt, _, _)) = native_after_tree {
                terrain_visual.render_native_y_up_after_tree_cpu(
                    &client_view_matrix,
                    &client_projection_matrix,
                    snow_min_height,
                    snow,
                    motion,
                    tree_receipt,
                )
            } else {
                terrain_visual.render_native_y_up_with_motion(
                    &client_view_matrix,
                    &client_projection_matrix,
                    snow_min_height,
                    snow,
                    motion,
                    // Native tree sway runs in native_frame_receiver with the
                    // session stream (tree_cpu_completed route).
                    None,
                )
            })
            .map_err(|e| anyhow::anyhow!("terrain visual render state update failed: {}", e))?;
            let terrain_render_elapsed = terrain_render_started.elapsed();
            let terrain_update_started = Instant::now();
            (if let Some((tree_receipt, receiver, draw_water_tracks)) = native_after_tree {
                terrain_visual.update_native_after_tree_cpu_with_water_tracks(
                    motion,
                    tree_receipt,
                    Some(&mut |visual| {
                        // W3DView skips the water render and wake clock while
                        // MotionBlur uses the previous scene capture.
                        if draw_water_tracks {
                            receiver.flush_water_tracks(visual)
                        } else {
                            Ok(())
                        }
                    }),
                )
            } else {
                terrain_visual.update_native(motion, None)
            })
            .map_err(|e| anyhow::anyhow!("terrain visual update failed: {}", e))?;
            if let Some(assets) = &self.forward_pass.application_assets {
                // A retained MotionBlur scene does not run DoTrees. Keep a
                // first dirty-build request pending until a real terrain pass.
                if native_after_tree.is_some_and(|(_, _, draw_scene)| draw_scene) {
                    terrain_visual.prepare_projected_tree_decal_texture(|path| {
                        assets
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .archive_file_system_mut()
                            .open_file_sync(path)
                            .ok()
                    });
                }
                let ground = native_after_tree.and_then(|(_, receiver, _)| receiver.ground_conditions());
                terrain_visual.sync_ground_memory(ground);
                terrain_visual.prepare_tank_track_draws_on_ground(ground, |path| {
                    assets
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .archive_file_system_mut()
                        .open_file_sync(path)
                        .ok()
                });
            }
            let terrain_update_elapsed = terrain_update_started.elapsed();

            let chunk_count = terrain_visual.chunk_draw_count();
            self.debug_last_terrain_chunks = chunk_count;
            self.debug_last_terrain_visible_chunks = terrain_visual.debug_visible_chunk_count();
            self.debug_last_terrain_total_chunks = terrain_visual.debug_total_chunk_count();
            let terrain_total_elapsed = terrain_pass_started.elapsed();
            if terrain_total_elapsed >= PROFILE_STEP_LOG_THRESHOLD
                || terrain_render_elapsed >= PROFILE_STEP_LOG_THRESHOLD
                || terrain_update_elapsed >= PROFILE_STEP_LOG_THRESHOLD
            {
                debug!(
                    "TerrainVisual breakdown: total={:?} render={:?} update={:?} visible_chunks={} total_chunks={} pending_visible_chunks={}",
                    terrain_total_elapsed,
                    terrain_render_elapsed,
                    terrain_update_elapsed,
                    terrain_visual.debug_visible_chunk_count(),
                    terrain_visual.debug_total_chunk_count(),
                    terrain_visual.debug_pending_visible_chunk_count()
                );
            }
            if chunk_count == 0 {
                if LOGGED_ZERO_TERRAIN_CHUNKS.set(()).is_ok() {
                    warn!("Terrain visual updated but no visible chunks were selected for drawing");
                }
            } else if LOGGED_NONZERO_TERRAIN_CHUNKS.set(()).is_ok() {
                info!(
                    "Terrain visual selected {} visible chunks for drawing",
                    chunk_count
                );
            }
        } else {
            self.debug_last_terrain_chunks = 0;
            self.debug_last_terrain_visible_chunks = 0;
            self.debug_last_terrain_total_chunks = 0;
            return Ok(());
        }

        let _view = *view_matrix;
        let _projection = *projection_matrix;
        // Terrain is the first color pass; later scene/water Load the
        // backbuffer. Clear BLACK like C++ Begin_Render, not fog peach.
        let clear_color = self.terrain_clear_color();
        let (vp_x, vp_y, vp_w, vp_h) = self.tactical_viewport.pixel_rect();
        self.forward_pass.renderer.enqueue_scoped_native_pass(
            ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::Terrain,
            ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::TerrainGround,
        );
        if self
            .native_terrain
            .as_ref()
            .is_some_and(|visual| visual.has_native_tree_scene_draws())
        {
            self.forward_pass.renderer.enqueue_scoped_native_pass(
                ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::Trees,
                ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::TerrainTrees,
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod animation_tests {
    use super::*;
    use crate::assets::{AuthoredDrawAnimation, AuthoredDrawAnimationMode, AuthoredDrawModel};

    #[test]
    fn multi_clip_prewarm_matches_the_installed_draw_selection() {
        let mut draw = AuthoredDrawModel {
            model_key: "infantry_skn".into(),
            animations: ["infantry_skl.stand", "infantry_skl.idle"]
                .into_iter()
                .map(|name| AuthoredDrawAnimation {
                    name: name.into(),
                    is_idle: true,
                    distance_covered_token: None,
                })
                .collect(),
            animation_mode: AuthoredDrawAnimationMode::LoopPingPong,
            ..Default::default()
        };
        let selected =
            super::super::pipeline_drawable_state::frozen_visual_identity_for_draw_model(
                "Infantry", &draw,
            )
            .unwrap()
            .animation
            .unwrap();
        assert_eq!(
            draw_animation_for_prewarm(&draw),
            Some(selected.hierarchy_animation.as_str())
        );
        draw.animations.clear();
        assert_eq!(draw_animation_for_prewarm(&draw), None);
    }

    #[test]
    #[ignore = "requires an installed retail Zero Hour game via GENERALS_ASSETS_DIR"]
    fn retail_shell_rebel_draw_samples_the_authored_idle_and_firing_poses() {
        let mut assets = crate::assets::AssetManager::new().unwrap();
        pollster::block_on(assets.init_cpu_content()).expect("mount retail game assets");
        for (condition, expected) in [
            (0, "UIRGrd_SKL.UIRGrd_STN"),
            (
                1u128 << crate::game_logic::host_enum_table_residual::using_weapon_a_model_bit(),
                "UIRGrd_SKL.UIRGrd_ATA",
            ),
        ] {
            let draws = assets
                .select_draw_models_for_object_conditions("GLAInfantryRebel", condition)
                .expect("retail GLAInfantryRebel Draw");
            let draw = draws.first().expect("W3DModelDraw");
            let requested = draw_animation_for_prewarm(draw).expect("selected companion animation");
            assert!(
                requested.eq_ignore_ascii_case(expected),
                "expected {expected}, got {requested}"
            );
            if condition == 0 {
                assert!(
                    !assets.try_load_w3d_companion_for_cached_geometry(&draw.model_key, requested,)
                );
                assert!(assets.get_cached_model_ref(&draw.model_key).is_none());
            }
            let model = assets
                .load_w3d_model(&draw.model_key)
                .expect("retail Rebel model");
            assert!(
                model
                    .local_animation_binding_for_draw_identity(requested)
                    .is_none(),
                "the Rebel uses a separate W3D animation file"
            );
            assert!(assets.try_load_w3d_companion_for_cached_geometry(&draw.model_key, requested,));
            assert!(
                !assets.try_load_w3d_companion_for_cached_geometry(&draw.model_key, requested,)
            );
            let binding = assets
                .cached_w3d_draw_animation_binding(&model, requested)
                .expect("exact compatible retail HAnim");
            let (frames, fps) = model
                .animation_binding_metadata(&binding)
                .expect("clip metadata");
            let first = model
                .sample_animation_binding(&binding, 0.0)
                .expect("first pose");
            let later = model
                .sample_animation_binding(&binding, (frames / 2) as f32)
                .expect("later pose");
            assert_ne!(first, later, "{requested} must animate the hierarchy");
            eprintln!(
                "{requested}: {frames} frames at {fps} fps, {} sampled joint matrices",
                later.len()
            );
        }
        let missing = "UIRGrd_SKL.IntroNoSuchClip";
        assert!(assets.try_load_w3d_companion_for_cached_geometry("UIRGrd_SKN", missing));
        assert!(!assets.try_load_w3d_companion_for_cached_geometry("UIRGrd_SKN", missing));
    }
}
