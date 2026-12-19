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

/// Negative resolutions owned by one pipeline. Collection borrows this state
/// synchronously; independent pipelines must not suppress one another's loads.
/// Successful model-cache lookups still precede this retry policy.
#[derive(Default)]
pub(super) struct FailedModelResolutions {
    keys: game_engine::common::fast_hash::FxHashSet<String>,
}

impl FailedModelResolutions {
    fn contains(&self, model_name: &str) -> bool {
        if self.keys.is_empty() {
            return false;
        }
        let canonical = crate::assets::mesh_asset_resolve::canonical_model_key_str(model_name);
        if canonical.is_empty() {
            return false;
        }
        let mut folded = [0u8; 64];
        if let Some(buf) = folded.get_mut(..canonical.len()) {
            buf.copy_from_slice(canonical.as_bytes());
            buf.make_ascii_lowercase();
            if let Ok(lower) = std::str::from_utf8(buf) {
                return self.keys.contains(lower);
            }
        }
        let lower = canonical.to_ascii_lowercase();
        self.keys.contains(&lower)
    }

    fn record(&mut self, model_name: &str) {
        let canonical = crate::assets::mesh_asset_resolve::canonical_model_key_str(model_name);
        if !canonical.is_empty() {
            self.keys.insert(canonical.to_ascii_lowercase());
        }
    }

    /// Invalidate only this pipeline after an asset-provider change.
    fn clear(&mut self) {
        let cleared = self.keys.len();
        self.keys.clear();
        if cleared > 0 {
            info!("Cleared {cleared} failed model resolutions for late archive provider recovery");
        }
    }
}

/// Borrow the selected source modules, creating an owned row only for the
/// legacy model-key fallback.
fn selected_draw_models_for_collection<'a>(
    draw_models: &'a [crate::assets::AuthoredDrawModel],
    model_key: &str,
) -> std::borrow::Cow<'a, [crate::assets::AuthoredDrawModel]> {
    if draw_models.is_empty() && !model_key.trim().is_empty() {
        std::borrow::Cow::Owned(vec![crate::assets::AuthoredDrawModel {
            module_index: 0,
            model_key: model_key.to_owned(),
            ..Default::default()
        }])
    } else {
        std::borrow::Cow::Borrowed(draw_models)
    }
}

impl RenderPipeline {
    /// Late-provider recovery invalidates only this pipeline's retry history.
    pub(super) fn clear_failed_model_resolutions(&mut self) {
        self.failed_model_resolutions.clear();
    }

    /// Retain the exact source stamp and authored weapon-bone bases on every
    /// RenderItem emitted from one GameClient DrawSubmission.  This is a pure
    /// transport boundary: the active bridge still does not dispatch recoil
    /// from these fields, and it never interprets a bare WeaponDischarged
    /// event.  A later renderer path must validate the names against this
    /// freshly loaded W3D hierarchy before producing any bone controls.
    #[cfg(feature = "game_client")]
    fn attach_bridge_draw_metadata(
        item: &mut RenderItem,
        submission: &game_client::render_bridge::DrawSubmission,
    ) {
        item.legacy_model_draw_source = submission.legacy_model_draw_source.clone();
        item.legacy_weapon_bone_bindings = submission.legacy_weapon_bone_bindings.clone();
        // C++ Drawable::setDrawableOpacity / colorTint travel on the submission.
        // Placement ghosts are client drawables, not FOW — keep visibility_alpha at 1.
        let opacity = submission.render_state.opacity;
        if opacity.is_finite() && (opacity - 1.0).abs() > f32::EPSILON {
            item.set_presentation_opacity(opacity);
            item.set_fow_visibility(crate::fow_rendering::ObjectVisibility {
                visibility_alpha: 1.0,
                is_explored: 1.0,
                visibility_falloff: 1.0,
            });
        }
        if let Some(tint) = submission.render_state.construction_tint {
            let tint = glam::Vec3::new(tint[0], tint[1], tint[2]);
            item.material.diffuse_color *= tint;
            item.material.emissive_color += tint * 0.15;
        }
    }

    /// Translate the frozen GameClient W3DModelDraw animation record into the
    /// exact W3D frame used by the bridge collector. `ModelDrawState` carries
    /// a normalized 0..=1 progress fraction, so it is the authority here; do
    /// not infer a clip from RenderConditionFlags or a mesh basename.
    ///
    /// An absent animation is a deliberate bind-pose request. A named source
    /// animation which is not present in this exact W3D asset stays bind-pose
    /// too: choosing animation zero would invent visible bone state.
    fn bridge_draw_animation(
        application_assets: Option<&Mutex<crate::assets::AssetManager>>,
        model: &crate::assets::W3DModel,
        animation_name: Option<&str>,
        animation_time: f32,
    ) -> (Option<crate::assets::W3dAnimationBinding>, f32) {
        let Some(animation_name) = animation_name else {
            return (None, 0.0);
        };
        let Some(animation_binding) =
            Self::cached_draw_animation_binding(application_assets, model, animation_name)
        else {
            return (None, 0.0);
        };
        let Some((num_frames, _)) = model.animation_binding_metadata(&animation_binding) else {
            return (None, 0.0);
        };
        if !animation_time.is_finite() {
            return (None, 0.0);
        }
        let frame = animation_time.clamp(0.0, 1.0) * num_frames.saturating_sub(1) as f32;
        (Some(animation_binding), frame)
    }

    /// Collect render items from game objects - equivalent to C++ RenderPipeline::CollectRenderItems()
    /// Integrates FOW visibility filtering.
    ///
    /// # Presentation boundary (host path)
    /// When `presentation_frame` is set, the **main unit mesh pass** iterates
    /// `PresentationFrame::unit_render_inputs()` only:
    /// position / orientation / team / model_key / selected / selection_radius /
    /// aliveness / engine_bridged / **fow_visibility** / shell FOW bypass —
    /// all snapshot-owned.
    ///
    /// Remaining residuals (not unit identity; see mesh_asset_resolve residual notes):
    /// - live fallback when no presentation frame is set (boot/loading)
    /// - mesh asset resolve: GraphicsSystem cache + AssetManager + filesystem residual
    ///   (`assets::mesh_asset_resolve`); deferred load budget still incremental
    /// - terrain / cell-grid FOW overlay (not unit mesh identity)
    ///
    /// Do **not** re-read live position/orientation/health/team/selected/model_key/FOW
    /// when presentation owns those fields.
    pub(super) fn collect_render_items(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        allow_sync_model_loads: bool,
        deferred_model_load_budget: &mut usize,
        delta_time: f32,
        direct_scene_candidates: &mut Vec<FrozenDirectDrawableSceneCandidate>,
        #[cfg(feature = "game_client")] source: super::native_frame_receiver::NativeCollectSource<
            '_,
        >,
        #[cfg(not(feature = "game_client"))] mut complete_physics_visual: Option<
            &mut dyn FnMut(
                &mut crate::presentation_frame::UnitRenderInput,
                &crate::presentation_frame::PresentationFrame,
            ) -> std::result::Result<Option<Mat4>, String>,
        >,
    ) -> Result<std::collections::HashMap<ObjectID, f32>> {
        #[cfg(feature = "game_client")]
        let mut native_receiver = match source {
            super::native_frame_receiver::NativeCollectSource::Native(receiver) => Some(receiver),
            super::native_frame_receiver::NativeCollectSource::FrozenPreview => None,
        };
        #[cfg(feature = "game_client")]
        let native_roster = native_receiver
            .as_deref_mut()
            .map(|receiver| receiver.native_draw_candidates())
            .transpose()
            .map_err(anyhow::Error::msg)?;
        self.committed_host_ghost_draws.clear();
        let collect_started = Instant::now();
        self.wheels.begin_draw();
        let mut frame_poses = super::installed_draw_pose::FramePoses::default();
        let object_ids_started = Instant::now();
        // Snapshot ownership: when presentation is present, drive the main unit
        // mesh pass from unit_render_inputs (no live object identity / FOW re-read).
        // Keep frame installed for post-collect execute residual (minimap/shell/heightmap).
        // Share the immutable frame: copying its object roster and shroud bytes
        // here adds allocations on every draw without changing any render input.
        let presentation = self.presentation_frame.clone();
        let animation_roster = std::cell::LazyCell::new(|| {
            let frame = presentation.as_ref()?;
            let mut objects = game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
                frame.objects.len(),
                Default::default(),
            );
            for object in &frame.objects {
                // Preserve the first row selected by the previous ordered lookup.
                objects.entry(object.id).or_insert(object);
            }
            Some(objects)
        });
        // Consume detached restore data once against the frame actually drawn,
        // after any number of startup/load presentation handoffs.
        if let Some(frame) = presentation.as_deref() {
            self.prepare_pending_client_drawable_restore_for_frame(frame);
        }

        let visual_plans: Vec<crate::presentation_frame::FrozenWeaponVisualDispatchPlan> =
            presentation
                .as_ref()
                .map(|frame| {
                    frame
                        .events
                        .iter()
                        .filter_map(|event| match event {
                            crate::presentation_frame::PresentationEvent::WeaponDischarged {
                                visual_plan,
                                ..
                            } => visual_plan.clone().filter(|plan| plan.is_valid()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
        let presentation_unit_pass = presentation.is_some();
        // Reset live-identity residual each collect; presentation path must stay at 0.
        self.debug_last_live_unit_identity_reads = 0;
        self.debug_last_presentation_live_fallback_reads = 0;
        // Shell FOW bypass from snapshot when available (no live GameLogic re-read).
        let bypass_fow = presentation
            .as_ref()
            .map(|p| p.fow_shell_bypass)
            .unwrap_or(false);

        // Snapshot-owned unit inputs for the main mesh pass (empty when no frame).
        let mut unit_inputs = presentation
            .as_deref()
            .map(crate::presentation_frame::PresentationFrame::take_unit_render_inputs)
            .unwrap_or_default();
        // Shadow admission uses the same canonical inputs as the early reads,
        // before specialized meshes and materials modify the collector's rows.
        let volume_shadow_casters =
            crate::graphics::selection_renderer::volume_shadow_caster_ids(&unit_inputs);
        self.native_draw_world
            .live_draw_playback
            .retain(|key, _| key.is_alive());

        #[cfg(feature = "game_client")]
        if let (Some(bundle), Some(frame)) =
            (self.frozen_specialized_draw.as_ref(), presentation.as_ref())
        {
            bundle.apply_to_inputs(frame, &mut unit_inputs);
        }

        #[cfg(feature = "game_client")]
        if let (Some(bundle), Some(frame)) =
            (self.frozen_material_draw.as_ref(), presentation.as_ref())
        {
            bundle.apply_to_inputs(
                frame,
                &self.presentation_direct_shroud_states,
                &mut unit_inputs,
            );
        }

        trace!(
            "collect_render_items processing {} units (presentation_unit_pass={})",
            unit_inputs.len(),
            presentation_unit_pass
        );

        // Native draws visit the receiving Drawable list in construction
        // order. Only a frozen preview needs to sort its inputs by proximity.
        let ordered_input_indices = || {
            let mut indices: Vec<(f32, ObjectID, usize)> = Vec::with_capacity(unit_inputs.len());
            let mut is_sorted = true;
            for (index, input) in unit_inputs.iter().enumerate() {
                let distance = if allow_sync_model_loads {
                    0.0
                } else {
                    input.position.distance_squared(camera_position)
                };
                if let Some(&(prev_d, prev_id, _)) = indices.last() {
                    if prev_d
                        .partial_cmp(&distance)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| prev_id.cmp(&input.id))
                        == std::cmp::Ordering::Greater
                    {
                        is_sorted = false;
                    }
                }
                indices.push((distance, input.id, index));
            }
            if !is_sorted {
                indices.sort_by(|&(da, ida, _), &(db, idb, _)| {
                    da.partial_cmp(&db)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| ida.cmp(&idb))
                });
            }
            indices.into_iter().map(|(_, _, index)| index)
        };

        let mut alive_objects = 0usize;
        let mut fow_filtered = 0usize;
        let mut frustum_culled = 0usize;
        let mut model_missing = 0usize;
        // Wave 213: presentation FOW only — no live shroud batch / empty map residual.
        let visibility_started = Instant::now();
        let visibility_elapsed = visibility_started.elapsed();

        let view_proj = *projection_matrix * *view_matrix;
        let frustum_planes = extract_frustum_planes(&view_proj);
        #[cfg(feature = "game_client")]
        let sea_level = self
            .native_terrain
            .as_ref()
            .and_then(|terrain| terrain.visible_sea_level(view_proj));
        #[cfg(not(feature = "game_client"))]
        let sea_level = None;

        let mut render_model_load_elapsed = Duration::ZERO;
        let mut render_item_build_elapsed = Duration::ZERO;
        // A single C++ Drawable can own multiple source Draw modules and each
        // module can produce many meshes. `renderOneObject` refreshes its
        // clear timestamp once for the accepted Drawable, so retain one full
        // binding key per collection rather than one record per mesh.
        let mut direct_scene_candidate_bindings =
            game_engine::common::fast_hash::FxHashSet::with_capacity_and_hasher(
                unit_inputs.len(),
                Default::default(),
            );

        enum Candidate {
            Mesh(usize),
            #[cfg(feature = "game_client")]
            NativeActor(
                usize,
                game_client::core::PresentationDirectDrawableBindingKey,
            ),
            #[cfg(feature = "game_client")]
            Aux(game_client::core::game_client::NativeAuxiliaryReceipt),
        }
        #[cfg(feature = "game_client")]
        let mut candidates = if let Some(roster) = native_roster {
            let mut actors = game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
                unit_inputs.len(),
                Default::default(),
            );
            let mut repeated_id = false;
            for (index, input) in unit_inputs.iter().enumerate() {
                if !input.engine_bridged {
                    repeated_id |= actors.insert(input.id.0, index).is_some();
                }
            }
            // Preserve which row wins if a compatibility snapshot repeats an ID.
            if repeated_id {
                for index in ordered_input_indices() {
                    let input = &unit_inputs[index];
                    if !input.engine_bridged {
                        actors.insert(input.id.0, index);
                    }
                }
            }
            let mut ordered = Vec::with_capacity(roster.len());
            for candidate in roster {
                match candidate {
                    game_client::core::game_client::NativeDrawCandidate::Actor(key) => {
                        if let Some(index) = actors.remove(&key.object_id) {
                            ordered.push(Candidate::NativeActor(index, key));
                        }
                    }
                    game_client::core::game_client::NativeDrawCandidate::Aux(receipt) => {
                        ordered.push(Candidate::Aux(receipt))
                    }
                }
            }
            if !actors.is_empty() {
                let mut orphans: Vec<_> = actors.keys().copied().collect();
                orphans.sort_unstable();
                return Err(anyhow::anyhow!(
                    "native frozen actor has no canonical Drawable roster entry (objects {orphans:?})"
                ));
            }
            ordered
        } else {
            ordered_input_indices()
                .map(Candidate::Mesh)
                .collect::<Vec<_>>()
        };
        #[cfg(not(feature = "game_client"))]
        let mut candidates = ordered_input_indices()
            .map(Candidate::Mesh)
            .collect::<Vec<_>>();
        if let Some(presentation) = presentation.as_deref() {
            // Rally flags are client overlays with their own render inputs.
            // Only the simulation actor inputs above require roster entries.
            for marker in presentation.rally_point_marker_inputs() {
                candidates.push(Candidate::Mesh(unit_inputs.len()));
                unit_inputs.push(marker);
            }
        }
        let object_ids_elapsed = object_ids_started.elapsed();

        self.sinking_hulls.begin_draw();
        let trace_id = if cfg!(debug_assertions) {
            std::env::var("GENERALS_TRACE_INFANTRY")
                .ok()
                .and_then(|id| id.parse::<u32>().ok())
        } else {
            None
        };
        // C++ constructor-prepended Drawable visitation; render depth sorting
        // remains a later stage and never chooses callback execution priority.
        for candidate in candidates {
            let index = match candidate {
                Candidate::Mesh(index) => index,
                #[cfg(feature = "game_client")]
                Candidate::NativeActor(index, key) => {
                    if !native_receiver
                        .as_deref()
                        .expect("native candidate requires native source")
                        .actor_draw_candidate_is_current(key, &unit_inputs[index])
                        .map_err(anyhow::Error::msg)?
                    {
                        continue;
                    }
                    index
                }
                #[cfg(feature = "game_client")]
                Candidate::Aux(receipt) => {
                    let observed = native_receiver
                        .as_deref_mut()
                        .expect("Aux candidate requires native source")
                        .observe_auxiliary_drawable(&receipt)
                        .map_err(anyhow::Error::msg)?;
                    if let Some(observed) = observed {
                        self.collect_native_auxiliary_items(
                            graphics_system,
                            &receipt,
                            &observed,
                            &frustum_planes,
                            sea_level,
                            camera_position,
                            delta_time,
                        )?;
                    }
                    continue;
                }
            };
            let u = &mut unit_inputs[index];
            // engine_bridged already filtered in unit_render_inputs; keep guard.
            if u.engine_bridged {
                continue;
            }
            let object_id = u.id;
            let native_ghost_scales = presentation
                .as_ref()
                .and_then(|frame| frame.native_ghost_scale_sources.get(&object_id))
                .filter(|scales| u.draw_playback_identity.as_ref() == Some(&scales.identity));
            // The receiving completion copies only the actual Drawable instance
            // for this draw. Its canonical mutable owner remains in GameClient;
            // asset drawScale is baked separately from frozen instance scale.
            #[cfg(feature = "game_client")]
            let NativeDrawableMeshObservation {
                instance,
                scene_light_tint,
            } = if let Some(receiver) = native_receiver.as_deref() {
                receiver
                    .observe_drawable_mesh(u)
                    .map_err(anyhow::Error::msg)?
            } else {
                NativeDrawableMeshObservation::default()
            };
            #[cfg(not(feature = "game_client"))]
            let scene_light_tint = None;
            #[cfg(not(feature = "game_client"))]
            let instance = if let (Some(complete), Some(frame)) = (
                complete_physics_visual.as_deref_mut(),
                presentation.as_deref(),
            ) {
                complete(u, frame).map_err(anyhow::Error::msg)?
            } else {
                None
            };
            // Presentation froze the exact destination models; apply the
            // drawable runtime at collection before borrowing any per-input
            // specialized draw payloads.
            u.apply_live_draw_transition_playback(
                self.forward_pass.application_assets.as_deref(),
                &mut self.native_draw_world.live_draw_playback,
            );
            #[cfg(feature = "game_client")]
            let particle_draw_modules = match (
                native_receiver.as_deref_mut(),
                u.receiving_draw_models.as_deref(),
                u.draw_playback_identity.as_ref(),
            ) {
                (Some(receiver), Some(source), Some(identity)) => {
                    let mut pending = Vec::new();
                    for (module, module_tag) in source.transition_particle_modules() {
                        let Some(phase) = self
                            .native_draw_world
                            .live_draw_playback
                            .get(&identity.playback_key(*module))
                        else {
                            continue;
                        };
                        let Some(rows) = source.state_particle_rows(*module, phase.current_index)
                        else {
                            continue;
                        };
                        // This stage also retires previous particles from a
                        // Model=None or transition row that submits no mesh.
                        match receiver.receive_installed_state_particles(
                            u,
                            module_tag,
                            phase.current_index,
                            rows.is_empty().then_some(&[]),
                        ) {
                            Ok(true) => {
                                pending.push((*module, module_tag, phase.current_index, rows))
                            }
                            Ok(false) => {}
                            Err(error) => warn!(
                                "Receiving Draw state particles for {object_id:?} module {module}: {error}"
                            ),
                        }
                    }
                    pending
                }
                _ => Vec::new(),
            };
            #[cfg(feature = "game_client")]
            let instance = self.sinking_hulls.instance(
                u,
                instance,
                self.native_terrain.as_ref(),
                native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                camera_position,
            );
            let drawable_world_matrix = u.world_matrix_with_drawable_instance(instance);
            // Enhanced: ground-resting bodies follow the terrain's relief sink.
            #[cfg(feature = "game_client")]
            let drawable_world_matrix = u.relief_grounded(
                drawable_world_matrix,
                crate::presentation_frame::relief_grounding::drawn_relief(
                    self.native_terrain().is_some_and(|t| t.surface_detail_enabled()),
                    native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                ),
            );
            #[cfg(feature = "game_client")]
            let specialized_draw = u.specialized_draw.as_deref();
            // Presentation froze the exact destination model for each
            // ConditionState. Apply C++ current/next TransitionState at the
            // draw collection boundary using this RenderPipeline's explicit
            // state owner; never reconstruct a model from mesh-name suffixes.
            // Wave 501: deployed + radar dish bits included in stamp helper.
            // Wave 503: construction scaffold bits included in stamp helper.
            // Wave 504: GARRISONED bit included in stamp helper.
            // Wave 505: parachuting/jetexhaust/using-weapon bits included in stamp helper.
            // Wave 506: weaponset veterancy bits included in stamp helper.
            // Wave 507: OVER_WATER + transport RIDER bits included in stamp helper.
            // Wave 508: body-damage / DISGUISED / STUNNED bits included in stamp helper.
            // Wave 509: TOPPLED / FREEFALL / NIGHT / SNOW bits included in stamp helper.
            // Wave 510: CAPTURED / LOADED / POWER_PLANT_UPGRADED bits included in stamp helper.
            // Wave 511: BURNED / AFLAME / SPECIAL_CHEERING / CARRYING bits included in stamp helper.
            // Wave 513: JAMMED / DYING / RELOADING / PACKING / UNPACKING bits included in stamp helper.
            // Wave 515: RAISING_FLAG (surrendered) bit included in stamp helper.
            let u = &*u;
            let template_name = u.template_name.as_str();
            let selection_radius = u.selection_radius;
            let snapshot_fow = Some(u.fow_visibility);
            let selection_flash_intensity = u.selection_flash_intensity();
            // Wave 499: defector_flash folded into selection_flash_intensity(); poison via apply_poison_tint.
            let team_color = u.team_color;
            let selection_flash_color = u.selection_flash_color_rgba();

            // `UnitRenderInput::from_renderable` normalizes old snapshots to
            // one module. Keep the same compatibility at this boundary for
            // direct test/boot inputs which still provide only `model_key`.
            let mut draw_models = selected_draw_models_for_collection(&u.draw_models, &u.model_key);
            #[cfg(feature = "game_client")]
            if draw_models.is_empty() {
                if let Some(spec) = specialized_draw {
                    if spec.is_debris() && !spec.model_name.trim().is_empty() {
                        draw_models.to_mut().push(crate::assets::AuthoredDrawModel {
                            module_index: 0,
                            model_key: spec.model_name.clone(),
                            ..Default::default()
                        });
                    }
                }
            }
            #[cfg(feature = "game_client")]
            if specialized_draw.is_some_and(|spec| spec.is_science_hidden()) {
                continue;
            }

            alive_objects += 1;

            if draw_models.is_empty() && native_ghost_scales.is_none() {
                // Every source selection deliberately suppressed this object.
                // Eligible fog-memory owners still publish the empty current
                // observation, invalidating earlier art rather than borrowing it.
                continue;
            }

            // FOW never-explored skip: presentation path uses snapshot only.
            // Wave 213: unit inputs always carry presentation FOW snapshot.
            // Resolve an unseen map landmark once for the frozen scene.
            // Never submit the live mesh or its effects to the main pass.
            let chart_only = native_ghost_scales.is_some_and(|scales| scales.chart_only);
            let fow_visibility = {
                let snap_vis =
                    snapshot_fow.expect("unit_render_inputs always stamp fow_visibility");
                if !chart_only && !bypass_fow && !snap_vis.should_render() {
                    fow_filtered += 1;
                    trace!(
                        "Skipping object {} - never explored (presentation FOW) by player {}",
                        object_id, self.current_player_id
                    );
                    continue;
                }
                if bypass_fow {
                    ObjectVisibility::FULLY_VISIBLE
                } else {
                    snap_vis
                }
            };

            let mut expected_ghost_models = 0;
            let mut ghost_render_objects = Vec::new();
            for draw_model in draw_models.iter() {
                let draw_module_index = draw_model.module_index;
                #[cfg(feature = "game_client")]
                if u.receiving_draw_models.as_ref().is_some_and(|models| {
                    models
                        .module_class_name(draw_module_index)
                        .is_some_and(|class| class.eq_ignore_ascii_case("W3DTreeDraw"))
                }) {
                    // C++ W3DTreeDraw::doDrawModule is empty. Its authored
                    // texture and exact source mesh are owned by terrain.
                    continue;
                }
                expected_ghost_models += 1;
                // A queued v4 visual record is a one-shot candidate. Remove
                // it before culling/model resolution so an unavailable mesh
                // cannot retain stale saved playback for a later retry.
                let pending_client_drawable_restore = self
                    .native_draw_world
                    .pending_client_drawable_imports
                    .remove(&(object_id.0, draw_module_index));
                let authored_primary_turret = &draw_model.primary_turret;
                let model_name = draw_model.model_key.as_str();
                if model_name.trim().is_empty() {
                    // An empty key cannot be an exact Draw submission.
                    model_missing += 1;
                    continue;
                }
                // Follow the existing synchronized construction fraction, even
                // while the model itself rises out of the ground.
                let construction_front = (u.under_construction
                    && (0.0..1.0).contains(&u.construction_percent)
                    && u.max_height_above_position > 0.0)
                    .then(|| gameplay_to_render_transform(drawable_world_matrix).w_axis.y
                        + u.construction_percent * u.max_height_above_position);
                let mut draw_world_matrix = drawable_world_matrix;
                draw_model.adjust_construction_height(
                    &mut draw_world_matrix,
                    u.under_construction,
                    u.construction_percent,
                    u.max_height_above_position,
                );
                let world_matrix = gameplay_to_render_transform(draw_world_matrix);
                let world_position = world_matrix.w_axis.truncate();
                let (cull_center, cull_radius) = self.resolve_object_world_cull_sphere(
                    graphics_system,
                    model_name,
                    template_name,
                    selection_radius,
                    world_matrix,
                );
                let admission = scene_visibility(
                    &frustum_planes,
                    cull_center,
                    cull_radius,
                    camera_position,
                    sea_level,
                );
                let in_frustum = admission != SceneVisibility::Culled;
                let mirror_only = admission == SceneVisibility::MirrorOnly;
                if !in_frustum {
                    frustum_culled += 1;
                }

                // C++ `RTS3DScene::Visibility_Check` first accepts the
                // RenderObj's frustum sphere, then removes a direct Drawable
                // that is source-hidden (`m_hidden || m_hiddenByStealth`) or
                // whose GameClient update marked it fully obscured. The
                // immutable sidecar was captured before this execute call;
                // do not query or mutate GameClient here, and do not turn
                // this into the later `renderOneObject` clear-frame/material
                // decision.
                let scene_culled = chart_only || frozen_direct_candidate_is_scene_culled(
                    &self.presentation_direct_shroud_states,
                    self.presentation_direct_shroud_host_epoch,
                    object_id,
                    u.drawable_shroud,
                );
                if scene_culled {
                    fow_filtered += 1;
                }
                // Only eligible immobile fog-memory actors need an offscreen
                // native observation. Preserve existing early culling for
                // ordinary actors instead of advancing their unused playback.
                if native_ghost_scales.is_none() && (!in_frustum || scene_culled) {
                    continue;
                }

                let model_load_started = Instant::now();
                let render_model_load_result = Self::ensure_render_model_loaded(
                    self.forward_pass.application_assets.as_deref(),
                    &mut self.failed_model_resolutions,
                    graphics_system,
                    template_name,
                    model_name,
                    allow_sync_model_loads,
                    deferred_model_load_budget,
                );
                render_model_load_elapsed += model_load_started.elapsed();

                let render_item_build_started = Instant::now();
                match render_model_load_result {
                    RenderModelLoadResult::Ready(w3d_model) => {
                        let render_item_count_before_model = self.render_items.len();
                        let distance_to_camera = world_position.distance(camera_position);
                        {
                            let visibility = fow_visibility;

                            let (animation_binding, anim_frame, weapon_controls) = self
                                .advance_authored_draw_animation(
                                    object_id,
                                    animation_roster
                                        .as_ref()
                                        .and_then(|objects| objects.get(&object_id).copied()),
                                    draw_module_index,
                                    &w3d_model,
                                    template_name,
                                    draw_model,
                                    u.draw_animation_completion_target(draw_module_index),
                                    pending_client_drawable_restore,
                                    &visual_plans,
                                );
                            if trace_id.is_some_and(|id| id == 0 || id == object_id.0)
                                && matches!(
                                    u.object_type,
                                    crate::presentation_frame::PresentationObjectType::Infantry
                                )
                                && let Some(obj) = animation_roster
                                    .as_ref()
                                    .and_then(|objects| objects.get(&object_id).copied())
                            {
                                let animation_name = animation_binding.as_ref().and_then(|binding| {
                                    match binding {
                                        crate::assets::W3dAnimationBinding::Local { index } => {
                                            w3d_model.animations.get(*index).map(|animation| animation.name.as_str())
                                        }
                                        crate::assets::W3dAnimationBinding::Companion { animation, .. } => {
                                            Some(animation.name.as_str())
                                        }
                                    }
                                });
                                eprintln!(
                                    "[infantry] frame={} id={} module={} pos={:?} vel={:?} yaw={} target={:?} clip={:?} sample={} flags={:032x} moving={} attacking={} anim={:?}",
                                    u.logic_frame,
                                    object_id.0,
                                    draw_module_index,
                                    u.position,
                                    u.velocity,
                                    u.orientation,
                                    obj.attack_target,
                                    animation_binding.as_ref().map(|binding| binding.state_key()),
                                    anim_frame,
                                    u.model_condition_bits_with_combat_flags(),
                                    u.moving,
                                    u.attacking,
                                    animation_name,
                                );
                            }

                            let installed_controls = w3d_model.native_draw_capture_controls(
                                authored_primary_turret,
                                u.turret_angle_deg,
                                u.turret_pitch_deg,
                                (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                                &weapon_controls,
                            );
                            self.install_native_draw_pose(
                                object_id,
                                draw_module_index,
                                Arc::clone(&w3d_model),
                                draw_model,
                                world_matrix,
                                animation_binding.clone(),
                                installed_controls,
                                authored_primary_turret.has_any_turret_bone()
                                    || weapon_controls
                                        .iter()
                                        .any(|control| control.recoil_pivot_index.is_some()),
                            );

                            // Native W3DSupplyDraw carries the retained object's
                            // child state across rows. Direct meshes and the fog
                            // copy use the same child writes and final upgrades.
                            #[cfg(feature = "game_client")]
                            let installed_children = self
                                .native_draw_world
                                .drawable_visual_states
                                .get(&(NativeDrawOwnerId::Actor(object_id.0), draw_module_index))
                                .filter(|state| state.native_supply_draw)
                                .filter(|state| {
                                    state.native_host_identity.as_ref().is_some_and(|identity| {
                                        Some(identity) == u.draw_playback_identity.as_ref()
                                    })
                                })
                                .filter(|state| {
                                    state.native_selected_condition.as_ref().is_some_and(
                                        |selected| {
                                            selected
                                                .model_key
                                                .eq_ignore_ascii_case(&draw_model.model_key)
                                        },
                                    )
                                })
                                .and_then(|state| match &state.installed_draw_pose {
                                    installed_draw_pose::InstalledDrawObject::Ready(pose)
                                        if Arc::ptr_eq(&pose.model, &w3d_model)
                                            && pose
                                                .turret_names
                                                .matches(&draw_model.primary_turret) =>
                                    {
                                        Some(pose.supply_child_visibility.as_slice())
                                    }
                                    _ => None,
                                });
                            #[cfg(feature = "game_client")]
                            let authored_subobject_visibility = u
                                .authored_subobject_visibility_with_installed_children(
                                    draw_model,
                                    installed_children,
                                );
                            #[cfg(not(feature = "game_client"))]
                            let authored_subobject_visibility =
                                u.authored_subobject_visibility_for_draw_model(draw_model);

                            let mesh_pose_at = |frame| {
                                w3d_model.draw_mesh_pose(
                                    animation_binding.as_ref(),
                                    frame,
                                    authored_primary_turret,
                                    (u.turret_angle_deg, u.turret_pitch_deg),
                                    (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                                    &weapon_controls,
                                )
                            };
                            let pre_cull_frame = anim_frame;
                            let pre_cull_mesh_pose = mesh_pose_at(pre_cull_frame);
                            // Retain the real native ModelDraw pose before any
                            // mesh visibility/frustum output is converted into
                            // ordinary items. C++ clones hidden children too.
                            let color = super::native_ghost_color(u.team_color);
                            if let (Some(color), Some(scales)) = (color, native_ghost_scales) {
                                // C++ asset creation scales geometry/HTree; the
                                // Drawable instance scale remains in its matrix.
                                // Geometry owns the absolute scale. Reuse the
                                // pose kernel without it; never invert zero.
                                let mut parent =
                                    u.world_matrix_without_geometry_scale_and_instance(instance);
                                parent.w_axis = draw_world_matrix.w_axis;
                                let parent = gameplay_to_render_transform(parent);
                                if let Some(render_object) = w3d_model
                                    .capture_native_ghost_with_mesh_pose(
                                        parent,
                                        scales.asset_scale,
                                        color,
                                        animation_binding.is_some(),
                                        &pre_cull_mesh_pose,
                                        &weapon_controls,
                                        &authored_subobject_visibility,
                                        u.world_is_night,
                                    )
                                {
                                    ghost_render_objects.push(render_object);
                                }
                            }

                            // C++ ModelDraw updates its RenderObj even when
                            // RTS3DScene later rejects it. A culled building
                            // must not retain an earlier animation/turret pose
                            // when PartitionData subsequently captures fog.
                            if !in_frustum || scene_culled {
                                continue;
                            }

                            // Parent RTS3DScene eligibility was accepted above.
                            // Freeze ONE receiving RenderObj hierarchy now, before
                            // mesh visibility/rigid transforms/aggregate palettes.
                            // ForwardPass consumes those immutable results; it must
                            // not advance a second clock or write another owner.
                            let visual_state_key = (
                                NativeDrawOwnerId::Actor(object_id.0),
                                draw_module_index,
                            );
                            let visual_state = self
                                .native_draw_world
                                .drawable_visual_states
                                .get_mut(&visual_state_key)
                                .expect("Draw installed its exact owner");
                            let anim_frame = match visual_state
                                .admit_parent_with_samples(self.animation_sync_ms, Some(&mut frame_poses))
                            {
                                Ok(frame) => frame,
                                Err(error) => {
                                    warn!(
                                        "Invalid owned RenderObj hierarchy for object {} Draw {}: {:?}",
                                        object_id, draw_module_index, error
                                    );
                                    continue;
                                }
                            };

                            #[cfg(feature = "game_client")]
                            if let Some((_, module_tag, state_index, rows)) = particle_draw_modules
                                .iter()
                                .find(|(module, _, _, _)| *module == draw_module_index)
                                && let Some(receiver) = native_receiver.as_deref_mut()
                            {
                                use generals_presentation::draw::InstalledStateParticleRow;
                                let instance_scale = Mat4::from_scale(Vec3::splat(u.mesh_scale));
                                let axis = super::gameplay_to_render_axis_matrix();
                                let cpp_world = axis * world_matrix * axis;
                                let prepared: Result<Vec<_>, _> = rows
                                    .iter()
                                    .map(|(bone_name, template)| {
                                        let bone = visual_state.installed_client_bone(
                                            self.animation_sync_ms,
                                            bone_name,
                                        )?;
                                        Ok(InstalledStateParticleRow {
                                            template: template.clone(),
                                            bone_name: bone_name.clone(),
                                            bone: bone.map(|(index, local)| {
                                                (index as i32, instance_scale * local)
                                            }),
                                            world_bone: bone.map(|(_, local)| cpp_world * local),
                                        })
                                    })
                                    .collect::<Result<
                                        _,
                                        super::installed_draw_pose::NativeCameraPoseUnavailable,
                                    >>();
                                if let Err(error) = prepared
                                    .map_err(|error| format!("{error:?}"))
                                    .and_then(|rows| {
                                        receiver.receive_installed_state_particles(
                                            u,
                                            module_tag,
                                            *state_index,
                                            Some(&rows),
                                        )
                                    })
                                {
                                    warn!(
                                        "Receiving installed particle pose for {object_id:?} module {draw_module_index}: {error}"
                                    );
                                }
                            }

                            // C++ `HLodClass::Update_Sub_Object_Transforms`
                            // samples its additional-model parent bones after
                            // the same turret/recoil controls that position
                            // the rigid mesh children below. Retain the exact
                            // aggregate poses before the mesh loop so every
                            // resolvable external child sees that state once.
                            let aggregate_poses = w3d_model
                                .aggregate_attachment_poses_for_primary_turret_and_weapon_controls(
                                    animation_binding.as_ref(),
                                    anim_frame,
                                    authored_primary_turret,
                                    u.turret_angle_deg,
                                    u.turret_pitch_deg,
                                    (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                                    &weapon_controls,
                                );

                            // A newly admitted hierarchy can return a different
                            // HAnim frame. Reuse the fog pose only for the exact
                            // same source sample.
                            let admitted_mesh_pose = (anim_frame.to_bits()
                                != pre_cull_frame.to_bits())
                            .then(|| mesh_pose_at(anim_frame));
                            let mesh_pose =
                                admitted_mesh_pose.as_ref().unwrap_or(&pre_cull_mesh_pose);

                            let use_field_replacements = self
                                .forward_pass
                                .field_models
                                .use_replacements(u.enhanced_models);
                            let first_part = self.render_items.len();
                            let mut chassis = None;
                            for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                                // Run all cheap visibility, LOD, headlight, and transform
                                // guards BEFORE cloning materials or touching asset caches.
                                let Some((mesh_local_transform, animation_visible)) =
                                    mesh_pose(mesh_idx)
                                else {
                                    continue;
                                };
                                if !animation_visible {
                                    continue;
                                }
                                if !u.world_is_night && mesh.name.contains("HEADLIGHT") {
                                    continue;
                                }
                                if !w3d_model
                                    .muzzle_flash_visibility_override_for_mesh(
                                        mesh_idx,
                                        &weapon_controls,
                                    )
                                    .unwrap_or_else(|| {
                                        let default_muzzle_hidden = mesh
                                            .name
                                            .as_bytes()
                                            .get(..8)
                                            .is_some_and(|prefix| {
                                                prefix.eq_ignore_ascii_case(b"MUZZLEFX")
                                                    || prefix.eq_ignore_ascii_case(b"BARRELFX")
                                            });
                                        !default_muzzle_hidden
                                            && w3d_model
                                                .mesh_visible_for_authored_subobject_directives(
                                                    mesh_idx,
                                                    &authored_subobject_visibility,
                                                )
                                    })
                                {
                                    continue;
                                }
                                if !transform_is_reasonable_for_mesh(mesh_local_transform) {
                                    let key = format!(
                                        "{}::{}::{}",
                                        template_name, model_name, mesh.name
                                    );
                                    if self.debug_warned_bad_mesh_transforms.insert(key.clone()) {
                                        warn!(
                                            "Invalid mesh local transform for '{}': template='{}' model='{}' mesh='{}'; skipping (C++ does not identity-draw failed HLOD binds)",
                                            key, template_name, model_name, mesh.name
                                        );
                                    }
                                    continue;
                                }

                                let fallback_material;
                                let material: &W3DMaterial = if mesh.material.texture_name.is_some()
                                {
                                    &mesh.material
                                } else {
                                    let resolved_fallback = if let Some(cached) = self
                                        .template_fallback_texture_cache
                                        .get(template_name)
                                    {
                                        cached.as_deref()
                                    } else {
                                        let looked_up = self
                                            .forward_pass
                                            .application_assets
                                            .as_ref()
                                            .and_then(|asset_manager_arc| {
                                                let asset_manager = asset_manager_arc.lock().ok()?;
                                                if let Some(obj_def) = asset_manager
                                                    .resolve_object_definition(
                                                        template_name,
                                                        None,
                                                    )
                                                {
                                                    if let Some(texture_from_ini) =
                                                        obj_def.get_primary_texture()
                                                    {
                                                        trace!(
                                                            "WW3D material fallback: object {} ('{}') -> texture {}",
                                                            object_id,
                                                            template_name,
                                                            texture_from_ini
                                                        );
                                                        Some(texture_from_ini.to_string())
                                                    } else {
                                                        if self.missing_ini_objects.insert(format!(
                                                            "{}::texture",
                                                            template_name
                                                        )) {
                                                            debug!(
                                                                "WW3D assets: INI definition for '{}' defines no textures",
                                                                template_name
                                                            );
                                                        }
                                                        None
                                                    }
                                                } else {
                                                    if self
                                                        .missing_ini_objects
                                                        .insert(template_name.to_string())
                                                    {
                                                        debug!(
                                                            "WW3D assets: no INI definition for '{}' (model hint: {:?})",
                                                            template_name,
                                                            Some(model_name)
                                                        );
                                                    }
                                                    None
                                                }
                                            });
                                        self.template_fallback_texture_cache
                                            .insert(template_name.to_string(), looked_up);
                                        self.template_fallback_texture_cache
                                            .get(template_name)
                                            .and_then(|v| v.as_deref())
                                    };
                                    if let Some(tex) = resolved_fallback {
                                        let mut cloned = mesh.material.clone();
                                        cloned.texture_name = Some(tex.to_string());
                                        fallback_material = cloned;
                                        &fallback_material
                                    } else {
                                        &mesh.material
                                    }
                                };

                                let mut render_item = RenderItem::new(
                                    object_id,
                                    model_name.to_string(),
                                    mesh_idx,
                                    world_position,
                                    world_matrix,
                                    material,
                                    Self::render_pass_for_material(material),
                                );
                                let is_tire = wheel_motion::tire(&mesh.name);
                                let mut local = mesh_local_transform;
                                if is_tire
                                    && !crate::assets::W3DModel::mesh_declares_skin(mesh)
                                    && let Some(bounds) = &mesh.source_object_bounds
                                    && let Some((fitted, radius, half_width)) = wheel_motion::fit(local, bounds.min, bounds.max)
                                {
                                    let rig = chassis.get_or_insert_with(|| {
                                        let mut rear = local.w_axis.x;
                                        let mut front = rear;
                                        for (index, part) in w3d_model.meshes.iter().enumerate() {
                                            if wheel_motion::tire(&part.name)
                                                && let Some((pose, true)) = mesh_pose(index)
                                            {
                                                rear = rear.min(pose.w_axis.x);
                                                front = front.max(pose.w_axis.x);
                                            }
                                        }
                                        wheel_motion::Chassis {
                                            root: self.interpolation.projected_shadow_world(object_id, world_matrix),
                                            generation: u.draw_playback_identity.as_ref().map_or(0, |id| id.object_generation()),
                                            rear, front, dt: delta_time,
                                        }
                                    });
                                    local = self.wheels.articulate(
                                        (object_id, draw_module_index, mesh_idx), rig, fitted,
                                        radius, presentation.as_deref().map(|frame| wheel_motion::Contact {
                                            frame, half_width, item: self.render_items.len(),
                                            #[cfg(feature = "game_client")]
                                            terrain: self.native_terrain.as_ref(),
                                            grounded: u.rests_on_ground,
                                            #[cfg(feature = "game_client")]
                                            relief: crate::presentation_frame::relief_grounding::drawn_relief(
                                                self.native_terrain.as_ref().is_some_and(|t| t.surface_detail_enabled()),
                                                native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                                            ),
                                            #[cfg(not(feature = "game_client"))]
                                            relief: None,
                                        }),
                                    );
                                }
                                render_item.set_mesh_local_transform(local);
                                stamp_skinned_hierarchy_bind_pose(&mut render_item, mesh);
                                render_item.field_skin = use_field_replacements
                                    && (mesh.vertex_influences.is_some()
                                        || is_tire
                                        || field_model::missile::supported(mesh));
                                render_item.distance = distance_to_camera;
                                render_item.apply_frozen_presentation_visuals(
                                    visibility,
                                    selection_flash_intensity,
                                    team_color,
                                    u.poison_tinted,
                                    selection_flash_color,
                                );

                                render_item.apply_status_tint(u.status_tint);
                                render_item.construction_front = construction_front;
                                render_item.scene_light_tint = scene_light_tint;
                                render_item.set_presentation_opacity(u.presentation_opacity);
                                render_item
                                    .apply_heat_vision_second_pass(u.second_material_pass_opacity);
                                render_item.apply_house_color_livery(&mesh.name);
                                render_item.animation_frame = anim_frame;
                                render_item.animation_binding = animation_binding.clone();
                                #[cfg(feature = "game_client")]
                                if let Some(spec) = specialized_draw {
                                    if let Some(uv) = spec.tread_uv_for_mesh(&mesh.name) {
                                        render_item.uv_offset_override =
                                            Some(glam::Vec2::new(uv[0], uv[1]));
                                    }
                                }

                                self.render_items.push(render_item);
                            }

                            let mut world_matrix = world_matrix;
                            if chassis.is_some() {
                                world_matrix.w_axis.y += self.wheels.settle(&mut self.render_items, first_part);
                            }
                            // `HLodClass` renders each AdditionalModel after
                            // its selected parent LOD. The independently
                            // created child keeps the parent Drawable's world
                            // transform/FOW ownership, while its exact HTree
                            // attachment pose was frozen above with the same
                            // HAnim, turret, and recoil controls as the rigid
                            // source children.
                            if let Some(aggregate_poses) = aggregate_poses {
                                let fallback_parent_material = W3DMaterial::default();
                                let parent_material = w3d_model
                                    .meshes
                                    .first()
                                    .map(|mesh| &mesh.material)
                                    .unwrap_or(&fallback_parent_material);
                                let mut aggregate_parent_item = RenderItem::new(
                                    object_id,
                                    model_name.to_string(),
                                    0,
                                    world_position,
                                    world_matrix,
                                    parent_material,
                                    Self::render_pass_for_material(parent_material),
                                );
                                aggregate_parent_item.field_skin = use_field_replacements;
                                aggregate_parent_item.apply_frozen_presentation_visuals(
                                    visibility,
                                    selection_flash_intensity,
                                    team_color,
                                    u.poison_tinted,
                                    selection_flash_color,
                                );

                                aggregate_parent_item.apply_status_tint(u.status_tint);
                                aggregate_parent_item.construction_front = construction_front;
                                aggregate_parent_item.scene_light_tint = scene_light_tint;
                                aggregate_parent_item.apply_house_color_livery(
                                    w3d_model
                                        .meshes
                                        .first()
                                        .map(|m| m.name.as_str())
                                        .unwrap_or(""),
                                );
                                aggregate_parent_item
                                    .set_presentation_opacity(u.presentation_opacity);
                                aggregate_parent_item
                                    .apply_heat_vision_second_pass(u.second_material_pass_opacity);
                                self.render_items.extend(
                                    super::hlod_aggregate_render::collect_cached_hlod_aggregate_render_items(
                                        self.forward_pass.application_assets.as_deref(),
                                        graphics_system,
                                        &aggregate_parent_item,
                                        &aggregate_poses,
                                        camera_position,
                                    ),
                                );
                            }

                            // This is intentionally after every source W3D
                            // mesh and aggregate has had a chance to append a
                            // real item, but before fallback/debug geometry.
                            // It is the narrow Main-only seam for C++ scene
                            // timing: a frustum-accepted direct Drawable
                            // reaches renderOneObject only if it actually
                            // submitted an eligible source render item.
                            if self.render_items.len() > render_item_count_before_model {
                                #[cfg(feature = "game_client")]
                                if mirror_only {
                                    for item in
                                        &mut self.render_items[render_item_count_before_model..]
                                    {
                                        item.sea_mirror_only = true;
                                    }
                                } else {
                                    self.render_items[render_item_count_before_model]
                                        .native_projected_shadow_module_index =
                                        Some(draw_module_index);
                                }
                                if let Some(candidate) = frozen_direct_scene_candidate(
                                    &self.presentation_direct_shroud_states,
                                    self.presentation_direct_shroud_host_epoch,
                                    object_id,
                                    u.drawable_shroud,
                                ) {
                                    let binding_key = (
                                        candidate.host_epoch,
                                        candidate.object_id.0,
                                        candidate.drawable_id,
                                        candidate.binding_generation,
                                    );
                                    if direct_scene_candidate_bindings.insert(binding_key) {
                                        direct_scene_candidates.push(candidate);
                                    }
                                }
                            }
                            if self.render_items.len() > render_item_count_before_model {
                                trace!(
                                    "Object {} will render with FOW alpha={}, explored={}",
                                    object_id, visibility.visibility_alpha, visibility.is_explored
                                );
                                render_item_build_elapsed += render_item_build_started.elapsed();
                                continue; // Skip the fallback path
                            }
                        }

                        if w3d_model.meshes.is_empty() {
                            self.debug_last_zero_mesh_models += 1;
                            // Ready-but-empty is a missing visual, not a successful draw.
                            model_missing += 1;
                            if self.debug_last_missing_model_samples.len() < 16 {
                                self.debug_last_missing_model_samples.push(format!(
                                    "{}:{} [zero-mesh Ready]",
                                    template_name, model_name
                                ));
                            }
                        }
                        // Animation/HLOD produced no items. Do not skip the
                        // fallback cube — the previous meshes.is_empty() gate
                        // hid every real W3D that failed its pose.
                        // Fall through to fallback cube below (same as Failed path).

                        if Self::missing_model_debug_cubes_enabled()
                            && !real_w3d_name_resolved(model_name)
                        {
                            if let Some(fallback_model) =
                                graphics_system.get_model_or_fallback("__fallback_cube__")
                            {
                                if !fallback_model.meshes.is_empty() {
                                    let fallback_mesh = &fallback_model.meshes[0];
                                    let mut render_item = RenderItem::new(
                                        object_id,
                                        "__fallback_cube__".to_string(),
                                        0,
                                        world_position,
                                        world_matrix,
                                        &fallback_mesh.material,
                                        RenderPass::ForwardOpaque,
                                    );
                                    render_item.distance = distance_to_camera;
                                    render_item.apply_frozen_presentation_visuals(
                                        fow_visibility,
                                        selection_flash_intensity,
                                        team_color,
                                        u.poison_tinted,
                                        selection_flash_color,
                                    );

                                    render_item.apply_status_tint(u.status_tint);
                                    render_item.construction_front = construction_front;
                                    render_item.set_presentation_opacity(u.presentation_opacity);
                                    render_item.apply_heat_vision_second_pass(
                                        u.second_material_pass_opacity,
                                    );

                                    render_item.sea_mirror_only = mirror_only;
                                    self.render_items.push(render_item);
                                }
                            }
                        }
                    }
                    RenderModelLoadResult::SkippedByBudget => {
                        self.debug_last_model_budget_skips += 1;
                        if self.debug_last_missing_model_samples.len() < 16 {
                            self.debug_last_missing_model_samples
                                .push(format!("{}:{} [budget]", template_name, model_name));
                        }
                        model_missing += 1;
                    }
                    RenderModelLoadResult::Deferred => {
                        // AssetManager is not initialized (or is currently
                        // unavailable). Leave the key retryable next frame.
                        model_missing += 1;
                    }
                    RenderModelLoadResult::Failed => {
                        if self.debug_last_missing_model_samples.len() < 16 {
                            // Prefer presentation/live-resolved model hint (no re-read of Object).
                            self.debug_last_missing_model_samples.push(format!(
                                "{}:{} explicit_model={}",
                                template_name,
                                model_name,
                                if model_name.is_empty() {
                                    "<none>"
                                } else {
                                    model_name
                                }
                            ));
                        }
                        model_missing += 1;

                        if Self::missing_model_debug_cubes_enabled()
                            && !real_w3d_name_resolved(model_name)
                        {
                            if let Some(fallback_model) =
                                graphics_system.get_model_or_fallback("__fallback_cube__")
                            {
                                if !fallback_model.meshes.is_empty() {
                                    let fallback_mesh = &fallback_model.meshes[0];
                                    let mut render_item = RenderItem::new(
                                        object_id,
                                        "__fallback_cube__".to_string(),
                                        0,
                                        world_position,
                                        world_matrix,
                                        &fallback_mesh.material,
                                        RenderPass::ForwardOpaque,
                                    );
                                    render_item.distance = world_position.distance(camera_position);
                                    render_item.apply_frozen_presentation_visuals(
                                        fow_visibility,
                                        selection_flash_intensity,
                                        team_color,
                                        u.poison_tinted,
                                        selection_flash_color,
                                    );

                                    render_item.apply_status_tint(u.status_tint);
                                    render_item.construction_front = construction_front;
                                    render_item.set_presentation_opacity(u.presentation_opacity);
                                    render_item.apply_heat_vision_second_pass(
                                        u.second_material_pass_opacity,
                                    );

                                    render_item.sea_mirror_only = mirror_only;
                                    self.render_items.push(render_item);
                                }
                            }
                        }
                    }
                }
                render_item_build_elapsed += render_item_build_started.elapsed();
            }
            if chart_only || native_ghost_scales.is_some()
                && matches!(
                    u.drawable_shroud.raw_status,
                    crate::presentation_frame::PresentationObjectShroudStatus::Clear
                        | crate::presentation_frame::PresentationObjectShroudStatus::PartialClear
                )
            {
                if let Some(identity) = u.draw_playback_identity.clone() {
                    // Missing/unsupported selected modules cannot leave the
                    // prior successful model cached under this actor identity.
                    if ghost_render_objects.len() != expected_ghost_models {
                        ghost_render_objects.clear();
                    }
                    self.committed_host_ghost_draws.push(
                        crate::game_logic::game_logic::world_objects::fog_ghosts::CommittedHostGhostDraw {
                            identity, generation: self.frame_number,
                            render_objects: ghost_render_objects,
                        },
                    );
                }
            }
        }
        #[cfg(feature = "game_client")]
        self.sinking_hulls.finish_draw(self.native_terrain.as_mut());

        // Presentation projectile mesh residual: enqueue model_key instances without
        // live GameLogic. Fail-closed when W3D missing (trail pack still primary).
        if presentation_unit_pass {
            let proj_inputs = self
                .presentation_frame
                .as_ref()
                .map(|p| p.standalone_projectile_render_inputs())
                .unwrap_or_default();
            #[cfg(feature = "game_client")]
            let enhanced_projectile_models = self.forward_pass.field_models.use_replacements(
                self.presentation_frame
                    .as_ref()
                    .is_some_and(|frame| frame.host_physics_visuals.enhanced),
            );
            for p in proj_inputs {
                let model_name = p.model_key.as_str();
                if model_name.is_empty() {
                    continue;
                }
                let world_matrix = gameplay_to_render_transform(p.world_matrix());
                let world_position = world_matrix.w_axis.truncate();
                let template_name = if p.projectile_object_name.is_empty() {
                    model_name
                } else {
                    p.projectile_object_name.as_str()
                };
                let render_model_load_result = Self::ensure_render_model_loaded(
                    self.forward_pass.application_assets.as_deref(),
                    &mut self.failed_model_resolutions,
                    graphics_system,
                    template_name,
                    model_name,
                    allow_sync_model_loads,
                    deferred_model_load_budget,
                );
                match render_model_load_result {
                    RenderModelLoadResult::Ready(w3d_model) => {
                        if w3d_model.meshes.is_empty() {
                            model_missing += 1;
                            continue;
                        }
                        for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                            let Some(mesh_local_transform) = w3d_model
                                .mesh_local_transform_for_animation(mesh_idx, 0, 0.0)
                                .filter(|transform| transform_is_reasonable_for_mesh(*transform))
                            else {
                                continue;
                            };
                            let mut render_item = RenderItem::new_presentation_projectile(
                                p.id,
                                model_name.to_string(),
                                mesh_idx,
                                world_position,
                                world_matrix,
                                &mesh.material,
                                Self::render_pass_for_material(&mesh.material),
                            );
                            #[cfg(feature = "game_client")]
                            {
                                render_item.field_skin = enhanced_projectile_models
                                    && field_model::missile::supported(mesh);
                            }
                            render_item.set_mesh_local_transform(mesh_local_transform);
                            stamp_skinned_hierarchy_bind_pose(&mut render_item, mesh);
                            self.render_items.push(render_item);
                        }
                        alive_objects += 1;
                    }
                    _ => {
                        model_missing += 1;
                    }
                }
            }
        }

        self.debug_last_alive_objects = alive_objects;
        self.debug_last_fow_filtered = fow_filtered;
        self.debug_last_frustum_culled = frustum_culled;
        self.debug_last_model_missing = model_missing;
        if self.frame_number <= 30 || self.frame_number.is_multiple_of(300) {
            info!(
                "Collected {} render items (alive={} fow_skip={} frustum_skip={} model_missing={}) player={}",
                self.render_items.len(),
                self.debug_last_alive_objects,
                self.debug_last_fow_filtered,
                self.debug_last_frustum_culled,
                self.debug_last_model_missing,
                self.current_player_id
            );
        }
        let collect_elapsed = collect_started.elapsed();
        if collect_elapsed >= PROFILE_STEP_LOG_THRESHOLD
            || object_ids_elapsed >= PROFILE_STEP_LOG_THRESHOLD
            || visibility_elapsed >= PROFILE_STEP_LOG_THRESHOLD
            || render_model_load_elapsed >= PROFILE_STEP_LOG_THRESHOLD
            || render_item_build_elapsed >= PROFILE_STEP_LOG_THRESHOLD
        {
            debug!(
                "Render collection breakdown: total={:?} ids={:?} visibility={:?} model_load={:?} item_build={:?} alive={} filtered={} missing={} items={}",
                collect_elapsed,
                object_ids_elapsed,
                visibility_elapsed,
                render_model_load_elapsed,
                render_item_build_elapsed,
                self.debug_last_alive_objects,
                self.debug_last_fow_filtered,
                self.debug_last_model_missing,
                self.render_items.len()
            );
        }

        self.interpolation_apply(0);

        Ok(volume_shadow_casters)
    }

    pub(super) fn resolve_object_world_cull_sphere(
        &mut self,
        graphics_system: &GraphicsSystem,
        model_name: &str,
        template_name: &str,
        selection_radius: f32,
        world_matrix: Mat4,
    ) -> (Vec3, f32) {
        let mut model_bounds = self.model_cull_bounds_cache.get(model_name).copied();
        if model_bounds.is_none() {
            // Bounds are cached under the resolved presentation model.  Using
            // a pristine template cache entry here would make a damaged or
            // construction state inherit the wrong cull sphere before its
            // exact mesh is loaded.
            let source = graphics_system.get_model(model_name);
            if let Some(model) = source {
                model_bounds = Self::model_local_cull_bounds(model.as_ref());
                if let Some(bounds) = model_bounds {
                    self.model_cull_bounds_cache
                        .insert(model_name.to_string(), bounds);
                }
            }
        }

        let world_scale = Self::world_cull_scale(world_matrix);
        let fallback_center = world_matrix.w_axis.truncate();
        match model_bounds {
            Some((local_center, local_radius)) => {
                // Prefer the W3D AABB. selection_radius 0→10 is only a lower
                // bound once real mesh extents exist — never the sole sphere.
                // `structure_cull_fallback_radius` only returns 10.0 or 64.0, so
                // skip scanning names when the AABB or selection radius already dominates.
                let fallback_radius = if local_radius >= 64.0 || selection_radius >= 64.0 {
                    selection_radius
                } else {
                    selection_radius.max(Self::structure_cull_fallback_radius(
                        template_name,
                        model_name,
                    ))
                };
                let world_center = world_matrix.transform_point3(local_center);
                let world_radius = Self::scaled_world_cull_radius(
                    Some(local_radius),
                    fallback_radius,
                    world_scale,
                );
                (world_center, world_radius)
            }
            None => {
                // No cached AABB: a 10-unit guess at the object origin culls
                // AmericaCommandCenter (1362) before the mesh can load, so the
                // bounds never populate. Pass through until the W3D AABB exists.
                (fallback_center, f32::INFINITY)
            }
        }
    }

    /// Largest affine-axis scale used to convert local W3D bounds into the
    /// presentation world's cull sphere. A valid authored visual replacement
    /// may be smaller than one (for example, a disguise template at 0.7), so
    /// do not inflate it to unit scale. Degenerate/non-finite matrices fail
    /// safely to unit scale instead of producing a NaN/zero cull radius.
    pub(super) fn world_cull_scale(world_matrix: Mat4) -> f32 {
        let axis_scales = [
            world_matrix.x_axis.truncate().length(),
            world_matrix.y_axis.truncate().length(),
            world_matrix.z_axis.truncate().length(),
        ];
        if axis_scales
            .iter()
            .all(|scale| scale.is_finite() && *scale > 0.0)
        {
            axis_scales.into_iter().fold(0.0, f32::max)
        } else {
            1.0
        }
    }

    /// Scale both the exact local W3D bounds and their cull fallback by the
    /// same current Drawable transform. The fallback remains a lower bound;
    /// it just lives in world space rather than unscaled model space.
    pub(super) fn scaled_world_cull_radius(
        local_radius: Option<f32>,
        fallback_radius: f32,
        world_scale: f32,
    ) -> f32 {
        let scaled_fallback_radius = fallback_radius * world_scale;
        local_radius
            .map(|local_radius| (local_radius * world_scale).max(scaled_fallback_radius))
            .unwrap_or(scaled_fallback_radius)
    }

    /// Minimum cull sphere radius when model bounds are not yet cached.
    /// Infantry/vehicles stay at 10; faction structures need a much larger pad
    /// so first-frame frustum tests do not drop CCs before W3D load.
    pub(super) fn structure_cull_fallback_radius(template_name: &str, model_name: &str) -> f32 {
        if bytes_contain_structure_cull_token(template_name.as_bytes())
            || bytes_contain_structure_cull_token(model_name.as_bytes())
        {
            64.0
        } else {
            10.0
        }
    }

    pub(super) fn model_local_cull_bounds(model: &crate::assets::W3DModel) -> Option<(Vec3, f32)> {
        if let Some(bounds) =
            Self::aabb_to_cull_sphere(model.bounding_box_min, model.bounding_box_max)
        {
            return Some(bounds);
        }
        // Bind-pose can fail for every HLOD child (container/identity mismatch),
        // leaving the stored AABB at the zero sentinel. Union mesh vertices in
        // their baked/local transform so a CC is not a radius-10 guess.
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let mut any = false;
        for mesh in &model.meshes {
            let xform = if mesh.transform.is_finite() {
                mesh.transform
            } else {
                Mat4::IDENTITY
            };
            for vertex in &mesh.vertices {
                let pos = xform.transform_point3(Vec3::from_array(vertex.position));
                if !pos.is_finite() {
                    continue;
                }
                min = min.min(pos);
                max = max.max(pos);
                any = true;
            }
        }
        if any {
            Self::aabb_to_cull_sphere(min, max)
        } else {
            None
        }
    }

    fn aabb_to_cull_sphere(min: Vec3, max: Vec3) -> Option<(Vec3, f32)> {
        if !min.is_finite() || !max.is_finite() {
            return None;
        }
        if min.x > max.x || min.y > max.y || min.z > max.z {
            return None;
        }
        let center = (min + max) * 0.5;
        let extents = (max - min) * 0.5;
        let radius = extents.length();
        if radius.is_finite() && radius > 0.0 {
            Some((center, radius))
        } else {
            None
        }
    }

    /// True when the authored Object INI template is a sound-only host
    /// template: no drawable/model, but an ambient loop. Those `Amb_*` map
    /// objects are seeded deliberately (host ambient audio); mesh resolution
    /// can never succeed and must be skipped, not retried every frame.
    fn template_definition_is_audio_only(
        asset_manager: &crate::assets::AssetManager,
        template_name: &str,
    ) -> bool {
        let Some(definition) = asset_manager.resolve_object_definition(template_name, None) else {
            return false;
        };
        object_definition_is_audio_only(definition)
    }

    pub(super) fn ensure_render_model_loaded(
        application_assets: Option<&Mutex<crate::assets::AssetManager>>,
        failed_model_resolutions: &mut FailedModelResolutions,
        graphics_system: &mut GraphicsSystem,
        template_name: &str,
        model_name: &str,
        allow_sync_model_loads: bool,
        deferred_model_load_budget: &mut usize,
    ) -> RenderModelLoadResult {
        use crate::assets::mesh_asset_resolve::{
            MeshResolveResult, PLACEHOLDER_MODEL_KEY, canonical_model_key_str,
            resolve_mesh_for_model_key,
        };

        let trace_this_attempt = !allow_sync_model_loads && {
            let startup_model_trace_count =
                &crate::main_services::main_services().startup_model_trace_count;
            startup_model_trace_count.load(Ordering::Relaxed) < 64
                && startup_model_trace_count
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                        (count < 64).then_some(count + 1)
                    })
                    .is_ok()
        };

        // `model_name` is an opaque, already-selected presentation key.  Only
        // normalize its filename spelling; never remap it through a template
        // alias or condition suffix table at render time.
        let resolved_key = canonical_model_key_str(model_name);
        if resolved_key.is_empty() {
            return RenderModelLoadResult::Failed;
        }

        if let Some(model) = graphics_system.get_model(resolved_key).cloned() {
            if trace_this_attempt {
                info!(
                    "Startup model load: cache hit template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::Ready(model);
        }
        if resolved_key != model_name {
            if let Some(model) = graphics_system.get_model(model_name).cloned() {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
                return RenderModelLoadResult::Ready(model);
            }
        }
        // Known-failed negative cache: the full chain (asset manager +
        // filesystem residual) already failed for this key in this pipeline.
        // Short-circuit before the budget gate so deferred startup loads do
        // not burn their budget on unresolvable keys, and before the asset
        // manager lock so repeats are O(1) with no warns or probes.
        if failed_model_resolutions.contains(model_name) {
            if trace_this_attempt {
                info!(
                    "Startup model load: known-failed negative cache hit template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::Failed;
        }

        if !allow_sync_model_loads && *deferred_model_load_budget == 0 {
            if trace_this_attempt {
                info!(
                    "Startup model load: skipped by budget template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::SkippedByBudget;
        }

        // Hold the live owner's guard once across the normal loader and the
        // explicit mesh resolver. Before initialization, leave the model
        // retryable rather than caching a process-wide-looking filesystem
        // miss from a temporary resolver. Check the budget first so an
        // uncached object with no remaining budget does not contend on this
        // lock every frame.
        let Some(asset_manager_arc) = application_assets else {
            return RenderModelLoadResult::Deferred;
        };
        let mut asset_manager = match asset_manager_arc.lock() {
            Ok(manager) => manager,
            Err(err) => {
                if trace_this_attempt {
                    warn!(
                        "Startup model load: asset manager lock poisoned for template='{}' model='{}': {}",
                        template_name, model_name, err
                    );
                }
                return RenderModelLoadResult::Deferred;
            }
        };
        if !asset_manager.is_initialized() {
            return RenderModelLoadResult::Deferred;
        }

        if !allow_sync_model_loads {
            *deferred_model_load_budget -= 1;
        }

        let requested_model_name = resolved_key.to_string();
        if trace_this_attempt {
            info!(
                "Startup model load: template='{}' exact_model='{}' requested='{}'",
                template_name, model_name, requested_model_name
            );
        }

        // Audio-only host templates (Amb_* ambient loops) are seeded
        // deliberately with no drawable/model. Resolution cannot succeed.
        if Self::template_definition_is_audio_only(&asset_manager, template_name) {
            failed_model_resolutions.record(model_name);
            return RenderModelLoadResult::Failed;
        }

        match asset_manager.load_w3d_model(&requested_model_name) {
            Ok(model) => {
                drop(asset_manager);
                graphics_system.cache_model(requested_model_name.clone(), model.clone());
                if requested_model_name != resolved_key {
                    graphics_system.cache_model(resolved_key.to_string(), model.clone());
                }
                if requested_model_name != model_name {
                    graphics_system.cache_model(model_name.to_string(), model.clone());
                }
                if trace_this_attempt {
                    info!(
                        "Startup model load: success template='{}' requested='{}'",
                        template_name, requested_model_name
                    );
                }
                let ready_model = graphics_system
                    .get_model(resolved_key)
                    .cloned()
                    .unwrap_or_else(|| std::sync::Arc::new(model));
                return RenderModelLoadResult::Ready(ready_model);
            }
            Err(err) => {
                // Do not turn a pristine model miss into a damaged,
                // construction, snow, or faction variant.
                warn!(
                    "Failed to load W3D model '{}' for object '{}': {}",
                    requested_model_name, template_name, err
                );
            }
        }

        let resolved = if let Some(model) = graphics_system.get_model(resolved_key).cloned() {
            Some(model)
        } else if let Some(model) = graphics_system.get_model(model_name).cloned() {
            if model_name != resolved_key {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
            }
            Some(model)
        } else if let Some(model) = graphics_system.get_model(&requested_model_name).cloned() {
            if requested_model_name != resolved_key {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
            }
            Some(model)
        } else {
            // Mesh residual path: filesystem W3D (extracted/sample) or honesty placeholder.
            // use_placeholder only when debug cubes are enabled (production remains fail-closed
            // for missing retail meshes unless opt-in).
            let use_placeholder = Self::missing_model_debug_cubes_enabled();
            let mesh_resolution =
                resolve_mesh_for_model_key(&mut asset_manager, resolved_key, use_placeholder);
            drop(asset_manager);
            match mesh_resolution {
                MeshResolveResult::Loaded {
                    model_key,
                    model,
                    source_path,
                } => {
                    if trace_this_attempt {
                        info!(
                            "Startup model load: residual resolve template='{}' key='{}' path={:?}",
                            template_name, model_key, source_path
                        );
                    }
                    graphics_system.cache_model(model_key.clone(), model.clone());
                    if model_key != model_name {
                        graphics_system.cache_model(model_name.to_string(), model.clone());
                    }
                    if model_key != resolved_key {
                        graphics_system.cache_model(resolved_key.to_string(), model.clone());
                    }
                    Some(std::sync::Arc::new(model))
                }
                MeshResolveResult::Placeholder { model, .. } => {
                    // Cache under both placeholder sentinel and requested key for draw.
                    graphics_system.cache_model(PLACEHOLDER_MODEL_KEY.to_string(), model.clone());
                    if use_placeholder {
                        // Return Ready so the unit pass can draw the honest placeholder mesh.
                        graphics_system.cache_model(resolved_key.to_string(), model.clone());
                        Some(std::sync::Arc::new(model))
                    } else {
                        None
                    }
                }
                MeshResolveResult::Missing { .. } => None,
            }
        };
        if trace_this_attempt && resolved.is_none() {
            warn!(
                "Startup model load: unresolved template='{}' model='{}' requested='{}'",
                template_name, model_name, requested_model_name
            );
        }
        if resolved.is_none() {
            // Pipeline negative cache: this key must not re-attempt the asset
            // manager load + filesystem residual chain on the next frame.
            failed_model_resolutions.record(model_name);
        }
        resolved
            .map(RenderModelLoadResult::Ready)
            .unwrap_or(RenderModelLoadResult::Failed)
    }

    /// Drain submissions from the GameClient RenderBridge and convert them
    /// into `RenderItem`s so they flow through the existing ForwardPass.
    ///
    /// C++ parity: drawables submit to the WW3D scene during
    /// `GameClient::update()`; the render pipeline then consumes those
    /// submissions during `RenderPipeline::execute()`.
    #[cfg(feature = "game_client")]
    pub(super) fn append_frozen_mesh_ghost_scene(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        camera_position: Vec3,
        allow_sync_model_loads: bool,
        deferred_model_load_budget: &mut usize,
    ) {
        let Some(frame) = self.frozen_ghost_scene.as_ref() else {
            return;
        };
        if frame.snapshots.is_empty() {
            return;
        }

        // The frozen scene names are the only permitted asset keys. Resolve
        // each exact source through the ordinary cache admission path, but do
        // not substitute a placeholder when a ghost asset is unavailable.
        let mut model_names = frame
            .snapshots
            .iter()
            .filter(|snapshot| {
                matches!(
                    snapshot.render_object.render_object.class_id,
                    generals_sim::w3d_ghost::RenderObjectClass::Mesh
                        | generals_sim::w3d_ghost::RenderObjectClass::HLod
                )
            })
            .map(|snapshot| snapshot.render_object.render_object.name.as_str())
            .collect::<Vec<_>>();
        model_names.sort_unstable();
        model_names.dedup();
        for &model_name in &model_names {
            if graphics_system.get_model(model_name).is_some() {
                continue;
            }
            let _ = Self::ensure_render_model_loaded(
                self.forward_pass.application_assets.as_deref(),
                &mut self.failed_model_resolutions,
                graphics_system,
                model_name,
                model_name,
                allow_sync_model_loads,
                deferred_model_load_budget,
            );
        }

        let Some(scene) = crate::graphics::render_item::materialize_frozen_w3d_ghost_scene(
            frame,
            |model_name| graphics_system.get_model(model_name).cloned(),
        ) else {
            return;
        };

        // C++ removes the parent RenderObj from the scene before inserting a
        // ghost snapshot. Preserve that ordering without touching projectile,
        // objectless, or other standalone client ownership domains.
        self.render_items.retain(|item| {
            !matches!(
                item.owner,
                RenderItemOwner::Object(object_id)
                    if scene.parent_suppression.suppresses(object_id)
            )
        });

        match game_client::drawable::evaluate_ghost_scene() {
            game_client::drawable::SceneShroudDecision::RenderGhostWithFogLight => {}
            _ => return,
        }
        for materialized in scene.items {
            let state = materialized.state;
            let model = materialized.asset;
            let color = state.argb_color_rgba();
            let color_rgb = Vec3::new(color[0], color[1], color[2]);
            let scale = Mat4::from_scale(Vec3::splat(state.geometry_scale));
            let world_position = state.world_transform.w_axis.truncate();
            for (mesh_index, mesh) in model.meshes.iter().enumerate() {
                let mesh_local_transform = if let Some(child) =
                    state.sub_objects.iter().find(|child| {
                        child.name.eq_ignore_ascii_case(&mesh.name)
                            || (!mesh.container_name.is_empty()
                                && eq_ignore_ascii_case_dotted(
                                    &child.name,
                                    &mesh.container_name,
                                    &mesh.name,
                                ))
                    }) {
                    if !child.visible {
                        continue;
                    }
                    child.local_transform
                } else {
                    let Some(transform) =
                        model.mesh_local_transform_for_animation(mesh_index, usize::MAX, 0.0)
                    else {
                        continue;
                    };
                    transform
                };
                if !transform_is_reasonable_for_mesh(mesh_local_transform) {
                    continue;
                }
                let mut material = mesh.material.clone();
                material.diffuse_color *= color_rgb;
                material.opacity *= color[3];
                let Some(mut item) = RenderItem::new_w3d_ghost(
                    state.clone(),
                    mesh_index,
                    &material,
                    RenderPass::Ghost,
                ) else {
                    continue;
                };
                // Captured child translation already includes the original
                // HTree asset scale. Scale vertices in child coordinates,
                // never multiply that world displacement a second time.
                item.set_mesh_local_transform(mesh_local_transform * scale);
                stamp_skinned_hierarchy_bind_pose(&mut item, mesh);
                item.distance = world_position.distance(camera_position);
                self.render_items.push(item);
            }
        }
    }

    /// Drain submissions from the GameClient RenderBridge and convert them
    #[cfg(feature = "game_client")]
    pub(super) fn drain_render_bridge_submissions(
        &mut self,
        bridge: &mut game_client::render_bridge::RenderBridge,
        graphics_system: &mut GraphicsSystem,
        camera_position: Vec3,
        deferred_model_load_budget: &mut usize,
    ) {
        // Replace the scene from this exact immutable presentation boundary.
        // Session changes cannot retain another world's pooled ghost IDs.
        self.frozen_ghost_scene = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| frame.w3d_ghost_scene.clone());

        // Live host never calls RenderBridge::begin_frame, so flush() has no
        // camera and would drain+drop pending. Pull them first so placement
        // ghosts (C++ InGameUI place-icons) reach graphics_system.
        let extra_pending = bridge.take_pending();
        bridge.flush_for_host_scene();
        let mut submissions = bridge.drain_scene_submissions();
        for submission in extra_pending {
            let is_transparent = submission.transparent || submission.render_state.opacity < 1.0;
            submissions.push(game_client::render_bridge::DrainedDrawSubmission {
                submission,
                is_transparent,
                model_resolution: None,
            });
        }
        if submissions.is_empty() {
            return;
        }

        let submissions_count = submissions.len();
        let mut bridge_items_added = 0usize;
        let items_start = self.render_items.len();

        for drained in submissions {
            let submission = drained.submission;
            let is_transparent = drained.is_transparent;
            let model_name = &submission.model_name;
            if model_name.is_empty() {
                continue;
            }
            // GameClient DrawableID and gameplay ObjectID are independent C++
            // identities.  Standalone drawables (tracers, placement previews,
            // FX) are legitimate client visuals, so preserve their distinct
            // ownership instead of either casting the ID or dropping them.
            let owner_object_id = submission.owner_object_id;
            // C++ objectless Drawables have no gameplay owner or direct
            // Drawable clear-frame state. Their optional
            // DrawableInfo::m_shroudStatusObjectID is resolved only against
            // this frozen presentation frame and retained on each resulting
            // render item. Never derive this branch from FOW alpha.
            let objectless_shroud = Self::frozen_objectless_drawable_shroud_for_submission(
                self.presentation_frame.as_deref(),
                &submission,
            );

            let render_pass = if is_transparent {
                RenderPass::ForwardTransparent
            } else {
                RenderPass::ForwardOpaque
            };

            let client_transform: Mat4 = submission.world_transform;
            let world_matrix = Mat4::from_cols_array_2d(&client_transform.to_cols_array_2d());
            let world_position = Vec3::new(
                world_matrix.w_axis.x,
                world_matrix.w_axis.y,
                world_matrix.w_axis.z,
            );

            let vis_alpha = submission.render_state.opacity;
            let fow_vis = ObjectVisibility {
                visibility_alpha: vis_alpha,
                is_explored: 1.0,
                visibility_falloff: 1.0,
            };

            // `DrawSubmission` transports persistent SELECTED/render-state
            // flags and a combined generic emissive tint, but it has no
            // frozen Drawable selection-envelope intensity or poisoned tint
            // status. Those cannot be reconstructed from a selected bit (or
            // from a tint that may represent another effect), so the bridge
            // intentionally does not fabricate the presentation modifiers
            // applied by the direct frozen-unit path above.

            let load_result = Self::ensure_render_model_loaded(
                self.forward_pass.application_assets.as_deref(),
                &mut self.failed_model_resolutions,
                graphics_system,
                model_name,
                model_name,
                true,
                deferred_model_load_budget,
            );

            match load_result {
                RenderModelLoadResult::Ready(w3d_model) => {
                    {
                        // GameClient freezes its selected W3DModelDraw clip
                        // and normalized frame fraction into the bridge
                        // submission. Apply that exact state so raw W3D bit
                        // channels govern HLOD children here too.
                        let (animation_binding, anim_frame) = Self::bridge_draw_animation(
                            self.forward_pass.application_assets.as_deref(),
                            &w3d_model,
                            submission.animation_name.as_deref(),
                            submission.animation_time,
                        );

                        let bridge_subobject_visibility = submission
                            .sub_object_visibility
                            .iter()
                            .map(|visibility| {
                                crate::assets::ini_parser::AuthoredDrawSubobjectVisibility {
                                    name: visibility.sub_object_name.clone(),
                                    hidden: visibility.hidden,
                                }
                            })
                            .collect::<Vec<_>>();
                        let capture_bone_controls = submission
                            .bone_overrides
                            .iter()
                            .map(|override_state| {
                                (
                                    override_state.bone_index,
                                    Mat4::from_cols_array_2d(
                                        &override_state.transform.to_cols_array_2d(),
                                    ),
                                )
                            })
                            .collect::<Vec<_>>();
                        let bridge_house_color = submission
                            .legacy_render_object_color
                            .and_then(house_color_from_argb);

                        for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                            let Some((mesh_local_transform, mesh_visible)) = w3d_model
                                .mesh_local_transform_and_visibility_for_binding_and_capture_controls(
                                    mesh_idx,
                                    animation_binding.as_ref(),
                                    anim_frame,
                                    &capture_bone_controls,
                                )
                            else {
                                continue;
                            };
                            if !mesh_visible {
                                continue;
                            }
                            if !w3d_model.mesh_visible_for_authored_subobject_directives(
                                mesh_idx,
                                &bridge_subobject_visibility,
                            ) {
                                continue;
                            }
                            // C++ hideAllHeadlights: day hides any child whose
                            // name contains HEADLIGHT. Night clears that hide.
                            if !submission
                                .condition_flags
                                .contains(game_client::render_bridge::RenderConditionFlags::NIGHT)
                                && mesh.name.contains("HEADLIGHT")
                            {
                                continue;
                            }
                            if !transform_is_reasonable_for_mesh(mesh_local_transform) {
                                continue;
                            }
                            let mut item = match owner_object_id {
                                Some(object_id) => RenderItem::new(
                                    crate::game_logic::ObjectId(object_id),
                                    model_name.clone(),
                                    mesh_idx,
                                    world_position,
                                    world_matrix,
                                    &mesh.material,
                                    render_pass,
                                ),
                                None => RenderItem::new_unbound_client_drawable(
                                    submission.drawable_id.0,
                                    model_name.clone(),
                                    mesh_idx,
                                    world_position,
                                    world_matrix,
                                    &mesh.material,
                                    render_pass,
                                ),
                            };
                            item.distance = world_position.distance(camera_position);
                            item.set_fow_visibility(fow_vis);
                            if let Some(state) = objectless_shroud {
                                item.set_frozen_objectless_drawable_shroud(state);
                            }
                            item.animation_frame = anim_frame;
                            item.animation_binding = animation_binding.clone();
                            item.capture_bone_controls = capture_bone_controls.clone();
                            item.set_mesh_local_transform(mesh_local_transform);
                            stamp_skinned_hierarchy_bind_pose(&mut item, mesh);
                            Self::attach_bridge_draw_metadata(&mut item, &submission);
                            if let Some(rgba) = bridge_house_color {
                                item.apply_house_color_livery_with(rgba, &mesh.name);
                            }
                            item.uv_offset_override =
                                Self::mesh_uv_override_for_submission(&submission, &mesh.name);
                            self.render_items.push(item);
                        }

                        // C++ `HLodClass::Update_Sub_Object_Transforms` also
                        // assigns the frozen parent HTree pose to every
                        // `AdditionalModels` entry.  Resolve those external
                        // render objects only from the strict cache; this
                        // bridge path already owns the exact capture controls
                        // frozen by GameClient, so aggregate bones receive the
                        // same palette/control state as the parent meshes.
                        let aggregate_poses = w3d_model
                            .aggregate_attachment_poses_for_binding_and_capture_controls(
                                animation_binding.as_ref(),
                                anim_frame,
                                &capture_bone_controls,
                            );
                        let has_source_aggregate_attachments = aggregate_poses
                            .as_ref()
                            .is_some_and(|poses| !poses.is_empty());
                        if let Some(aggregate_poses) = aggregate_poses {
                            let fallback_parent_material = W3DMaterial::default();
                            let parent_material = w3d_model
                                .meshes
                                .first()
                                .map(|mesh| &mesh.material)
                                .unwrap_or(&fallback_parent_material);
                            let mut aggregate_parent_item = match owner_object_id {
                                Some(object_id) => RenderItem::new(
                                    crate::game_logic::ObjectId(object_id),
                                    model_name.clone(),
                                    0,
                                    world_position,
                                    world_matrix,
                                    parent_material,
                                    render_pass,
                                ),
                                None => RenderItem::new_unbound_client_drawable(
                                    submission.drawable_id.0,
                                    model_name.clone(),
                                    0,
                                    world_position,
                                    world_matrix,
                                    parent_material,
                                    render_pass,
                                ),
                            };
                            Self::attach_bridge_draw_metadata(
                                &mut aggregate_parent_item,
                                &submission,
                            );
                            if let Some(rgba) = bridge_house_color {
                                aggregate_parent_item.apply_house_color_livery_with(
                                    rgba,
                                    w3d_model
                                        .meshes
                                        .first()
                                        .map(|m| m.name.as_str())
                                        .unwrap_or(""),
                                );
                            }
                            aggregate_parent_item.set_fow_visibility(fow_vis);
                            if let Some(state) = objectless_shroud {
                                aggregate_parent_item.set_frozen_objectless_drawable_shroud(state);
                            }
                            self.render_items.extend(
                                super::hlod_aggregate_render::collect_cached_hlod_aggregate_render_items(
                                    self.forward_pass.application_assets.as_deref(),
                                    graphics_system,
                                    &aggregate_parent_item,
                                    &aggregate_poses,
                                    camera_position,
                                ),
                            );
                        }

                        // A source HLOD can consist solely of AdditionalModels.
                        // C++ still builds and renders those child objects even
                        // when the selected parent level contributes no rigid
                        // mesh, so retain the valid aggregate source rather
                        // than replacing its independent children with a debug
                        // cube.  Missing child prototypes remain individually
                        // absent through the cache-only collector above.
                        if w3d_model.meshes.is_empty()
                            && !has_source_aggregate_attachments
                            && Self::missing_model_debug_cubes_enabled()
                            && !real_w3d_name_resolved(model_name)
                        {
                            if let Some(fallback_model) =
                                graphics_system.get_model_or_fallback("__fallback_cube__")
                            {
                                if !fallback_model.meshes.is_empty() {
                                    let mut item = match owner_object_id {
                                        Some(object_id) => RenderItem::new(
                                            crate::game_logic::ObjectId(object_id),
                                            "__fallback_cube__".to_string(),
                                            0,
                                            world_position,
                                            world_matrix,
                                            &fallback_model.meshes[0].material,
                                            render_pass,
                                        ),
                                        None => RenderItem::new_unbound_client_drawable(
                                            submission.drawable_id.0,
                                            "__fallback_cube__".to_string(),
                                            0,
                                            world_position,
                                            world_matrix,
                                            &fallback_model.meshes[0].material,
                                            render_pass,
                                        ),
                                    };
                                    item.distance = world_position.distance(camera_position);
                                    item.set_fow_visibility(fow_vis);
                                    if let Some(state) = objectless_shroud {
                                        item.set_frozen_objectless_drawable_shroud(state);
                                    }
                                    self.render_items.push(item);
                                }
                            }
                        }
                        bridge_items_added += 1;
                    }
                }
                RenderModelLoadResult::SkippedByBudget | RenderModelLoadResult::Failed => {
                    if Self::missing_model_debug_cubes_enabled()
                        && !real_w3d_name_resolved(model_name)
                    {
                        if let Some(fallback_model) =
                            graphics_system.get_model_or_fallback("__fallback_cube__")
                        {
                            if !fallback_model.meshes.is_empty() {
                                let mut item = match owner_object_id {
                                    Some(object_id) => RenderItem::new(
                                        crate::game_logic::ObjectId(object_id),
                                        "__fallback_cube__".to_string(),
                                        0,
                                        world_position,
                                        world_matrix,
                                        &fallback_model.meshes[0].material,
                                        render_pass,
                                    ),
                                    None => RenderItem::new_unbound_client_drawable(
                                        submission.drawable_id.0,
                                        "__fallback_cube__".to_string(),
                                        0,
                                        world_position,
                                        world_matrix,
                                        &fallback_model.meshes[0].material,
                                        render_pass,
                                    ),
                                };
                                item.distance = world_position.distance(camera_position);
                                item.set_fow_visibility(fow_vis);
                                if let Some(state) = objectless_shroud {
                                    item.set_frozen_objectless_drawable_shroud(state);
                                }
                                self.render_items.push(item);
                                bridge_items_added += 1;
                            }
                        }
                    }
                }
                RenderModelLoadResult::Deferred => {}
            }
        }

        self.interpolation_apply(items_start);

        if bridge_items_added > 0 && self.frame_number.is_multiple_of(300) {
            debug!(
                "RenderBridge drain: {} items from {} submissions",
                bridge_items_added, submissions_count
            );
        }
    }

    /// Resolve C++ `DrawableInfo::m_shroudStatusObjectID` for one standalone
    /// client Drawable from the immutable host presentation snapshot.
    ///
    /// W3DScene starts objectless drawables at `OBJECTSHROUD_CLEAR`; only a
    /// controller whose frozen status is `FOGGED` or worse changes that result
    /// to `OBJECTSHROUD_SHROUDED`. Missing controllers, clear/partial/invalid
    /// controllers, and a missing presentation frame all remain clear. This
    /// function intentionally never reads `ObjectVisibility` or alpha.
    #[cfg(feature = "game_client")]
    fn frozen_objectless_drawable_shroud_for_submission(
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        submission: &game_client::render_bridge::DrawSubmission,
    ) -> Option<FrozenObjectlessDrawableShroudRenderState> {
        if submission.owner_object_id.is_some() {
            return None;
        }

        Self::frozen_objectless_shroud_for_owner(
            presentation,
            submission.drawable_id.0,
            submission.shroud_status_object_id,
        )
    }

    #[cfg(feature = "game_client")]
    pub(super) fn frozen_objectless_shroud_for_owner(
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        drawable_id: u32,
        shroud_status_object_id: Option<u32>,
    ) -> Option<FrozenObjectlessDrawableShroudRenderState> {
        let controller_object_id = shroud_status_object_id
            .filter(|object_id| *object_id != 0)
            .map(crate::game_logic::ObjectId);

        let controller_status = controller_object_id.and_then(|controller_id| {
            let frame = presentation?;
            frame
                .objects
                .iter()
                .find(|object| object.id == controller_id)
                .or_else(|| {
                    frame
                        .direct_host_drawables
                        .iter()
                        .find(|direct| direct.object.id == controller_id && direct.resident)
                        .map(|direct| &direct.object)
                })
                .map(|object| object.drawable_shroud.raw_status)
        });

        let final_status = objectless_drawable_scene_status(controller_status);

        Some(FrozenObjectlessDrawableShroudRenderState {
            drawable_id,
            controller_object_id,
            controller_found: controller_status.is_some(),
            final_status,
            pushes_projected_shroud_pass: final_status
                != generals_sim::object::ObjectShroudStatus::Clear,
        })
    }

    #[cfg(feature = "game_client")]
    pub(super) fn mesh_uv_override_for_submission(
        submission: &game_client::render_bridge::DrawSubmission,
        mesh_name: &str,
    ) -> Option<Vec2> {
        let leaf_name = mesh_name.rsplit('.').next().unwrap_or(mesh_name);
        submission
            .mesh_uv_overrides
            .iter()
            .filter(|override_state| {
                leaf_name
                    .get(..override_state.mesh_name_prefix.len())
                    .is_some_and(|prefix| {
                        prefix.eq_ignore_ascii_case(&override_state.mesh_name_prefix)
                    })
            })
            .max_by_key(|override_state| override_state.mesh_name_prefix.len())
            .map(|override_state| Vec2::new(override_state.u_offset, override_state.v_offset))
    }

    /// Sort render items for optimal rendering - equivalent to C++ RenderPipeline::SortRenderItems()
    pub(super) fn sort_render_items(
        &mut self,
        volume_shadow_casters: &std::collections::HashMap<ObjectID, f32>,
    ) {
        // Sort compact 24-byte numeric keys (with dense lexicographic material
        // ranks) and apply an O(N) in-place cycle permutation so sorting avoids
        // dereferencing large RenderItem structs and comparing material Strings
        // on every comparison.
        let len = self.render_items.len();
        if len > 1 {
            let mut compact_order: Option<Vec<RenderSortKey>> = None;
            let mut fallback_order: Option<Vec<usize>> = None;
            {
                let items = &self.render_items;
                let mut unique_materials: Vec<&str> = Vec::new();
                let mut material_ids: game_engine::common::fast_hash::FxHashMap<&str, u32> =
                    game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
                        len.min(256),
                        Default::default(),
                    );
                let mut any_nan = false;
                let mut max_mesh_index = 0usize;
                for item in items {
                    if item.distance.is_nan() {
                        any_nan = true;
                        break;
                    }
                    max_mesh_index = max_mesh_index.max(item.mesh_index);
                    let key = item.material_key.as_str();
                    material_ids.entry(key).or_insert_with(|| {
                        unique_materials.push(key);
                        0
                    });
                }
                if !any_nan && len <= u32::MAX as usize && max_mesh_index <= u32::MAX as usize {
                    let single_material = unique_materials.len() <= 1;
                    if !single_material {
                        unique_materials.sort_unstable();
                        for (rank, &key) in unique_materials.iter().enumerate() {
                            if let Some(slot) = material_ids.get_mut(key) {
                                *slot = rank as u32;
                            }
                        }
                    }
                    let mut built = Vec::with_capacity(len);
                    for (index, item) in items.iter().enumerate() {
                        let material_rank = if single_material {
                            0
                        } else {
                            material_ids[item.material_key.as_str()]
                        };
                        let dist_key = distance_sort_key(item.distance);
                        let pass = u64::from(item.render_pass as u32) << 32;
                        let (pass_and_primary, secondary) =
                            if item.render_pass == RenderPass::ForwardTransparent {
                                (pass | u64::from(!dist_key), material_rank)
                            } else {
                                (pass | u64::from(material_rank), dist_key)
                            };
                        built.push(RenderSortKey {
                            pass_and_primary,
                            secondary,
                            object_id: item.object_id.0,
                            mesh_index: item.mesh_index as u32,
                            index: index as u32,
                        });
                    }
                    drop(material_ids);
                    drop(unique_materials);
                    let cmp_key = |a: &RenderSortKey, b: &RenderSortKey| {
                        a.pass_and_primary
                            .cmp(&b.pass_and_primary)
                            .then_with(|| a.secondary.cmp(&b.secondary))
                            .then_with(|| a.object_id.cmp(&b.object_id))
                            .then_with(|| {
                                items[a.index as usize]
                                    .model_name
                                    .cmp(&items[b.index as usize].model_name)
                            })
                            .then_with(|| a.mesh_index.cmp(&b.mesh_index))
                    };
                    let mut is_sorted = true;
                    for i in 1..built.len() {
                        if cmp_key(&built[i - 1], &built[i]) == std::cmp::Ordering::Greater {
                            is_sorted = false;
                            break;
                        }
                    }
                    if !is_sorted {
                        built.sort_by(cmp_key);
                        compact_order = Some(built);
                    }
                } else {
                    let is_sorted = (1..len).all(|i| {
                        Self::compare_render_items(&items[i - 1], &items[i])
                            != std::cmp::Ordering::Greater
                    });
                    if !is_sorted {
                        let mut order: Vec<usize> = (0..len).collect();
                        order.sort_by(|&a, &b| Self::compare_render_items(&items[a], &items[b]));
                        fallback_order = Some(order);
                    }
                }
            }
            if let Some(mut order) = compact_order {
                for i in 0..len {
                    if order[i].index as usize == i {
                        continue;
                    }
                    let mut current = i;
                    loop {
                        let target = order[current].index as usize;
                        order[current].index = current as u32;
                        if target == i {
                            break;
                        }
                        self.render_items.swap(current, target);
                        current = target;
                    }
                }
            } else if let Some(mut order) = fallback_order {
                for i in 0..len {
                    if order[i] == i {
                        continue;
                    }
                    let mut current = i;
                    loop {
                        let target = order[current];
                        order[current] = current;
                        if target == i {
                            break;
                        }
                        self.render_items.swap(current, target);
                        current = target;
                    }
                }
            }
        }
        // C++ W3DModelDraw submits authored volumes only while 3D shadows are enabled.
        // Mixed opaque+glass hulls (e.g. AVComancheAG.CHASSIS) can classify into
        // ForwardTransparent; `queue_mesh_with_shadow` filters pure-alpha sub-meshes
        // via `MeshClass::has_opaque_shadow_geometry`.
        let use_shadow_volumes = game_engine::common::game_lod::use_shadow_volumes();
        let has_volume_casters = !volume_shadow_casters.is_empty();
        #[cfg(feature = "game_client")]
        let remembered = self.native_terrain().is_some_and(|terrain| terrain.surface_detail_enabled());
        #[cfg(not(feature = "game_client"))]
        let remembered = false;
        for item in &mut self.render_items {
            let scale = if !use_shadow_volumes || item.sea_mirror_only {
                None
            } else {
                match (item.owner, item.render_pass) {
                    (RenderItemOwner::Object(id), RenderPass::ForwardOpaque | RenderPass::ForwardTransparent)
                        if has_volume_casters =>
                    {
                        volume_shadow_casters.get(&id).copied()
                    }
                    (RenderItemOwner::W3dGhost(_), RenderPass::Ghost) if remembered =>
                        item.ghost_render_state.as_ref()
                            .filter(|state| state.frozen_structure_shadow)
                            .map(|_| 0.0),
                    _ => None,
                }
            };
            item.casts_volume_shadow = scale.is_some();
            item.shadow_length_scale = scale.unwrap_or(0.0);
        }
    }

    /// Execute water rendering pass - equivalent to C++ RenderPipeline::ExecuteWaterPass()
    ///
    /// C++ renders water at static sort level 2, after opaque objects AND
    /// shadows (W3DWater.cpp:1019 `Set_Sort_Level(2)`, W3DScene.cpp:833
    /// Render_And_Clear_Static_Sort_Lists). The whole water scene — GlobalData
    /// sea plane (drawSea), water tracks, polygon rivers/trapezoids
    /// (renderWater), water grid mesh (renderWaterMesh) and its shroud pass —
    /// therefore records into a post-frame callback that depth-tests against
    /// the full scene depth buffer.
    pub(super) fn execute_water_pass(&mut self, graphics_system: &GraphicsSystem) -> Result<()> {
        self.current_pass = Some(RenderPass::WaterPass);
        #[cfg(feature = "game_client")]
        {
            if let Some(terrain_visual) = self.native_terrain.as_mut() {
                terrain_visual
                    .ensure_water_plane(graphics_system.device())
                    .map_err(|e| anyhow::anyhow!("water plane sync failed: {e}"))?;
            }
            let (vp_x, vp_y, vp_w, vp_h) = self.tactical_viewport.pixel_rect();
            if self.native_terrain.is_some() {
                self.forward_pass.renderer.enqueue_scoped_native_pass(
                    ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::StaticSort,
                    ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::TerrainWater,
                );
            }
        }
        let _ = graphics_system;
        Ok(())
    }

    /// Execute UI rendering pass - equivalent to C++ RenderPipeline::ExecuteUIPass()
    pub(super) fn execute_ui_pass(
        &mut self,
        _encoder: &mut wgpu::CommandEncoder,
        _graphics_system: &GraphicsSystem,
    ) -> Result<()> {
        self.current_pass = Some(RenderPass::UIPass);
        // UI pass implementation would go here
        Ok(())
    }

    /// Get current render pass
    pub fn current_pass(&self) -> Option<RenderPass> {
        self.current_pass
    }

    /// Get frame number
    pub fn frame_number(&self) -> u64 {
        self.frame_number
    }

    /// Set the current viewing player for FOW calculations
    pub fn set_current_player(&mut self, player_id: u32) {
        self.current_player_id = player_id;
        trace!("RenderPipeline: Set current player to {}", player_id);
    }

    /// Get the current viewing player
    pub fn get_current_player(&self) -> u32 {
        self.current_player_id
    }
}

#[derive(Clone, Copy)]
struct RenderSortKey {
    pass_and_primary: u64,
    secondary: u32,
    object_id: u32,
    mesh_index: u32,
    index: u32,
}

#[inline]
fn distance_sort_key(distance: f32) -> u32 {
    let normalized = if distance == 0.0 { 0.0 } else { distance };
    let bits = normalized.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    }
}

#[inline]
fn eq_ignore_ascii_case_dotted(candidate: &str, left: &str, right: &str) -> bool {
    let bytes = candidate.as_bytes();
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    bytes.len() == left_bytes.len() + 1 + right_bytes.len()
        && bytes[left_bytes.len()] == b'.'
        && bytes[..left_bytes.len()].eq_ignore_ascii_case(left_bytes)
        && bytes[left_bytes.len() + 1..].eq_ignore_ascii_case(right_bytes)
}

#[inline]
fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle))
}

fn bytes_contain_structure_cull_token(bytes: &[u8]) -> bool {
    for i in 0..bytes.len() {
        let rest = &bytes[i..];
        let matched = match bytes[i].to_ascii_lowercase() {
            b'a' => starts_with_ignore_ascii_case(rest, b"armsdealer"),
            b'b' => starts_with_ignore_ascii_case(rest, b"barracks"),
            b'c' => {
                starts_with_ignore_ascii_case(rest, b"commandcenter")
                    || starts_with_ignore_ascii_case(rest, b"command_center")
                    || starts_with_ignore_ascii_case(rest, b"cmdhq")
                    || starts_with_ignore_ascii_case(rest, b"conyard")
            }
            b'p' => {
                starts_with_ignore_ascii_case(rest, b"powerplant")
                    || starts_with_ignore_ascii_case(rest, b"power_plant")
                    || starts_with_ignore_ascii_case(rest, b"pwrplant")
                    || starts_with_ignore_ascii_case(rest, b"patriot")
            }
            b's' => {
                starts_with_ignore_ascii_case(rest, b"supplycenter")
                    || starts_with_ignore_ascii_case(rest, b"supply_center")
                    || starts_with_ignore_ascii_case(rest, b"supplyct")
                    || starts_with_ignore_ascii_case(rest, b"supplystash")
                    || starts_with_ignore_ascii_case(rest, b"supcent")
                    || starts_with_ignore_ascii_case(rest, b"stinger")
            }
            b't' => starts_with_ignore_ascii_case(rest, b"tunnel"),
            b'w' => {
                starts_with_ignore_ascii_case(rest, b"warfactory")
                    || starts_with_ignore_ascii_case(rest, b"war_factory")
                    || starts_with_ignore_ascii_case(rest, b"warfact")
            }
            _ => false,
        };
        if matched {
            return true;
        }
    }
    false
}

/// True when the authored Object INI definition carries no drawable/model but
/// a real ambient loop — the deliberately spawned `Amb_*` audio-only case.
/// Same predicate as template seeding (`is_audio_only` in spawn_templates).
fn object_definition_is_audio_only(definition: &crate::assets::ObjectDefinition) -> bool {
    use crate::game_logic::host_move_ambient_audio::definition_has_sound_ambient;
    let model_name = definition
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty() && !model.eq_ignore_ascii_case("none"));
    model_name.is_none() && definition_has_sound_ambient(definition)
}

/// True when the requested model is a real W3D key (not the diagnostic cube).
fn real_w3d_name_resolved(model_name: &str) -> bool {
    let t = model_name.trim();
    !t.is_empty() && t != crate::assets::mesh_asset_resolve::PLACEHOLDER_MODEL_KEY
}

/// C++ `MeshGeometryClass` sets `SKIN` only after a complete influence chunk.
/// Either the header geometry type or a retained influence array is enough to
/// require a real HTree palette instead of the renderer's identity pad.
fn mesh_declares_skin(mesh: &crate::assets::W3DMesh) -> bool {
    crate::assets::W3DModel::mesh_declares_skin(mesh)
}

pub(super) fn stamp_skinned_hierarchy_bind_pose(
    item: &mut RenderItem,
    mesh: &crate::assets::W3DMesh,
) {
    if mesh_declares_skin(mesh) {
        item.bone_palette_source = RenderItemBonePaletteSource::HierarchyBindPose;
    }
}

#[cfg(test)]
mod w3d_live_path_tests {
    use super::*;

    #[test]
    fn skin_meshes_stamp_hierarchy_bind_pose_not_identity_pad() {
        // C++ `MeshClass::Render` (`mesh.cpp:746-771`) deforms SKIN through
        // `Container->Get_HTree()`. Collect must stamp HierarchyBindPose so
        // the renderer does not upload the identity 64-mat pad.
        let mut skin = crate::assets::W3DMesh::new("skin".to_string());
        skin.vertex_influences = Some(vec![ww3d_core::w3d_format::W3dVertInfStruct {
            bone_idx: 1,
            pad: [0; 6],
        }]);
        let mut item = RenderItem::new(
            crate::game_logic::ObjectId(1),
            "SkinModel".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        stamp_skinned_hierarchy_bind_pose(&mut item, &skin);
        assert_eq!(
            item.bone_palette_source,
            RenderItemBonePaletteSource::HierarchyBindPose
        );

        let rigid = crate::assets::W3DMesh::new("rigid".to_string());
        let mut rigid_item = RenderItem::new(
            crate::game_logic::ObjectId(2),
            "RigidModel".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        stamp_skinned_hierarchy_bind_pose(&mut rigid_item, &rigid);
        assert_ne!(
            rigid_item.bone_palette_source,
            RenderItemBonePaletteSource::HierarchyBindPose
        );
    }

    #[test]
    fn w3d_hlod_visibility_bridge_uses_frozen_animation_identity_and_fraction() {
        let mut model = crate::assets::W3DModel::new("bridge_probe".to_string());
        model
            .animations
            .push(crate::assets::models::test_animation::raw_animation(
                "BridgeClip".to_string(),
                "BridgeHier".to_string(),
                10,
                30,
                Vec::new(),
                Vec::new(),
            ));

        model.hierarchy = Some(crate::assets::W3dHierarchy {
            name: "BridgeHier".to_string(),
            pivots: Vec::new(),
            pivot_fixups: Vec::new(),
        });

        let (binding, frame) =
            RenderPipeline::bridge_draw_animation(None, &model, Some("bridgehier.bridgeclip"), 0.5);
        assert!(matches!(
            binding,
            Some(crate::assets::W3dAnimationBinding::Local { index: 0 })
        ));
        assert_eq!(
            frame, 4.5,
            "the bridge fraction maps to the selected clip's source frame range"
        );
        let (missing_binding, missing_frame) =
            RenderPipeline::bridge_draw_animation(None, &model, Some("different.clip"), 0.5);
        assert!(
            missing_binding.is_none() && missing_frame == 0.0,
            "an unresolved named clip must not substitute animation zero"
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn bridge_render_items_retain_exact_draw_module_weapon_topology() {
        let mut item = RenderItem::new(
            crate::game_logic::ObjectId(41),
            "BridgeTopology".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        let source = generals_presentation::draw::ModelDrawSourceIdentity {
            runtime_draw_ordinal: 3,
            module_name: "W3DModelDraw".to_string(),
            module_tag: "Turret".to_string(),
            module_tag_name_key: 0x1234,
        };
        let mut bindings = generals_presentation::draw::ModelDrawWeaponBoneBindings::default();
        bindings.fire_fx[0] = "WeaponFireFXBone".to_string();
        bindings.recoil[0] = "WeaponRecoilBone".to_string();
        bindings.muzzle_flash[0] = "WeaponMuzzleFlash".to_string();
        bindings.launch[0] = "WeaponLaunchBone".to_string();

        let mut submission = game_client::render_bridge::DrawSubmission::default();
        submission.legacy_model_draw_source = Some(source.clone());
        submission.legacy_weapon_bone_bindings = Some(bindings.clone());
        RenderPipeline::attach_bridge_draw_metadata(&mut item, &submission);

        assert_eq!(item.legacy_model_draw_source, Some(source.clone()));
        assert_eq!(item.legacy_weapon_bone_bindings, Some(bindings.clone()));

        // Aggregate render objects remain children of this exact DrawModule;
        // the typed source metadata survives the child-item handoff without
        // enabling any recoil/event behavior.
        let mut child = RenderItem::new_unbound_client_drawable(
            99,
            "BridgeTopologyChild".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        child.copy_frozen_presentation_visuals_from(&item);
        assert_eq!(child.legacy_model_draw_source, Some(source));
        assert_eq!(child.legacy_weapon_bone_bindings, Some(bindings));
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn bridge_applies_cpp_placement_ghost_opacity_and_illegal_tint() {
        // C++ InGameUI.cpp:77-78, 1466, 3041 — setDrawableOpacity(0.45) + colorTint red.
        let mut item = RenderItem::new_unbound_client_drawable(
            0x504C_4143,
            "AmericaBarracks".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardTransparent,
        );
        item.material.opacity = 0.8;
        let mut submission = game_client::render_bridge::DrawSubmission::default();
        submission.render_state.opacity = 0.45;
        submission.render_state.construction_tint = Some([1.0, 0.0, 0.0]);
        RenderPipeline::attach_bridge_draw_metadata(&mut item, &submission);
        assert!(
            (item.presentation_opacity - 0.45).abs() < 1e-5,
            "placement ghost must use C++ placementOpacity 0.45"
        );
        assert!(
            (item.material.opacity - 0.8).abs() < 1e-5,
            "authored material opacity must not absorb drawable opacity"
        );
        assert!(
            (item.fow_visibility.visibility_alpha - 1.0).abs() < 1e-5,
            "placement opacity is not FOW"
        );
        assert!(item.material.diffuse_color.x > item.material.diffuse_color.y);
        assert!(item.material.diffuse_color.y.abs() < 1e-5);
    }

    #[test]
    fn real_w3d_name_does_not_count_as_fallback_cube() {
        assert!(real_w3d_name_resolved("avdozer"));
        assert!(!real_w3d_name_resolved("__fallback_cube__"));
        assert!(!real_w3d_name_resolved(""));
    }
}

#[cfg(test)]
mod failed_model_resolution_cache_tests {
    use super::*;

    #[test]
    fn failed_resolution_is_cached_per_pipeline_until_invalidated() {
        let mut cache = FailedModelResolutions::default();
        let key = "zzz_failed_resolution_cache_probe";
        assert!(!cache.contains(key), "fresh key must not start cached");

        cache.record(key);
        assert!(
            cache.contains(key),
            "the next frame must short-circuit on the pipeline negative cache"
        );
        // Presentation keys can arrive with path or extension decoration;
        // canonicalization must still hit the cached failure.
        assert!(cache.contains(&format!("Art/W3D/{key}.w3d")));

        // Late-provider invalidation must allow a re-attempt.
        cache.clear();
        assert!(
            !cache.contains(key),
            "provider install must clear the failed-resolution cache"
        );
    }

    #[test]
    fn failed_resolution_state_isolated_between_pipeline_owners() {
        let mut first = FailedModelResolutions::default();
        let second = FailedModelResolutions::default();
        let key = "zzz_pipeline_isolation_probe";
        first.record(key);
        assert!(first.contains("Art/W3D/ZZZ_PIPELINE_ISOLATION_PROBE.w3d"));
        assert!(
            !second.contains(key),
            "another pipeline must retry its own model resolution"
        );
    }

    #[test]
    fn invalidating_one_pipeline_retains_other_pipeline_failures() {
        let mut first = FailedModelResolutions::default();
        let mut second = FailedModelResolutions::default();
        let key = "zzz_pipeline_invalidation_probe";
        first.record(key);
        second.record(key);
        first.clear();
        assert!(!first.contains(key));
        assert!(
            second.contains(key),
            "provider recovery cannot reset another pipeline"
        );
    }

    #[test]
    fn audio_only_definitions_are_detected_without_a_model() {
        use crate::assets::ObjectDefinition;

        let mut ambient_only = ObjectDefinition::new("Amb_TestEmitter".to_string());
        ambient_only
            .attributes
            .insert("SoundAmbient".to_string(), "Amb_TestLoop".to_string());
        assert!(
            object_definition_is_audio_only(&ambient_only),
            "no model + ambient loop is the seeded audio-only host template case"
        );

        let mut with_model = ObjectDefinition::new("VisualUnit".to_string());
        with_model.model_name = Some("avleopard".to_string());
        with_model
            .attributes
            .insert("SoundAmbient".to_string(), "Amb_TestLoop".to_string());
        assert!(
            !object_definition_is_audio_only(&with_model),
            "a definition with a real model is not audio-only"
        );

        let mut nosound = ObjectDefinition::new("SilentTemplate".to_string());
        nosound
            .attributes
            .insert("SoundAmbient".to_string(), "NoSound".to_string());
        assert!(
            !object_definition_is_audio_only(&nosound),
            "SoundAmbient = NoSound is not an ambient loop"
        );
    }
}

#[cfg(test)]
#[path = "draw_model_collection_tests.rs"]
mod owned_draw_model_collection_tests;

#[cfg(all(test, feature = "game_client"))]
impl RenderPipeline {
    /// Test loan to the actual collection operation; no state or lifecycle is synthesized.
    pub(crate) fn collect_native_retirement_acceptance_frame(
        &mut self,
        graphics: &mut GraphicsSystem,
        object: u32,
    ) -> (usize, usize) {
        let eye = Vec3::new(0., 30., 60.);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let projection = Mat4::perspective_rh(1.2, 1., 0.1, 1000.);
        let mut budget = usize::MAX;
        let mut candidates = Vec::new();
        self.collect_render_items(
            graphics,
            &view,
            &projection,
            eye,
            true,
            &mut budget,
            1. / 30.,
            &mut candidates,
            #[cfg(feature = "game_client")]
            super::native_frame_receiver::NativeCollectSource::FrozenPreview,
            #[cfg(not(feature = "game_client"))]
            None,
        )
        .unwrap();
        let installed = self
            .native_draw_world
            .drawable_visual_states
            .iter()
            .filter(|((id, _), state)| {
                *id == NativeDrawOwnerId::Actor(object) && state.identity.is_some()
            })
            .count();
        let items = self
            .render_items
            .iter()
            .filter(|item| item.owner == RenderItemOwner::Object(ObjectID(object)))
            .count();
        (installed, items)
    }
}
