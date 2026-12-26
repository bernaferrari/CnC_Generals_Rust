use super::super::*;
use super::{
    real_w3d_name_resolved, selected_draw_models_for_collection, stamp_skinned_hierarchy_bind_pose,
};

/// Where and how a tree object stands, from the matrix its model would use.
#[cfg(feature = "game_client")]
fn rooted_stem(
    species: &game_client::terrain::grove::Species,
    model: &crate::assets::W3DModel,
    unit: &crate::presentation_frame::UnitRenderInput,
    world: Mat4,
) -> game_client::terrain::grove::Stem {
    use glam::Vec3Swizzles;
    use game_client::terrain::grove::Stem;
    let (low, high) = (model.bounding_box_min, model.bounding_box_max);
    let scale = world.y_axis.truncate().length();
    let up = world.y_axis.truncate().normalize_or(Vec3::Y).xzy();
    let lean = glam::Quat::from_rotation_arc(Vec3::Z, up);
    let ahead = lean.inverse() * world.x_axis.truncate().xzy();
    let reach = (high.x - low.x).max(high.z - low.z) * 0.5;
    let root = world.w_axis.truncate().xzy();
    let mut stem = Stem::new(species, root, ahead.y.atan2(ahead.x), high.y * scale, reach * scale);
    stem.lean = lean.to_array();
    stem.down = f32::from(up.z < 0.12);
    if unit.model_condition_bits >> crate::game_logic::host_enum_table_residual::aflame_model_bit() & 1 != 0 {
        stem.burning = 1.;
        stem.charred = stem.charred.max(0.55);
        stem.lost = stem.lost.max(0.25);
    }
    stem.turn_to_ash(glam::Vec2::new(unit.topple_dir_x, unit.topple_dir_y), unit.ash);
    stem
}

impl RenderPipeline {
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
    pub(in crate::graphics::render_pipeline) fn collect_render_items(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        allow_sync_model_loads: bool,
        deferred_model_load_budget: &mut usize,
        delta_time: f32,
        direct_scene_candidates: &mut Vec<FrozenDirectDrawableSceneCandidate>,
        #[cfg(feature = "game_client")]
        source: super::super::native_frame_receiver::NativeCollectSource<'_>,
        #[cfg(not(feature = "game_client"))] mut complete_physics_visual: Option<
            &mut dyn FnMut(
                &mut crate::presentation_frame::UnitRenderInput,
                &crate::presentation_frame::PresentationFrame,
            ) -> std::result::Result<Option<Mat4>, String>,
        >,
    ) -> Result<std::collections::HashMap<ObjectID, f32>> {
        #[cfg(feature = "game_client")]
        let mut native_receiver = match source {
            super::super::native_frame_receiver::NativeCollectSource::Native(receiver) => {
                Some(receiver)
            }
            #[cfg(test)]
            super::super::native_frame_receiver::NativeCollectSource::FrozenPreview => None,
        };
        #[cfg(feature = "game_client")]
        let native_roster = native_receiver
            .as_deref_mut()
            .map(|receiver| receiver.native_draw_candidates())
            .transpose()
            .map_err(anyhow::Error::msg)?;
        self.committed_host_ghost_draws.clear();
        // Per-Draw timing is only consumed by the debug breakdown. The
        // performance sampler times the complete pass in execute_inner.
        let trace_costs = log::log_enabled!(log::Level::Debug);
        let collect_started = trace_costs.then(Instant::now);
        self.wheels.begin_draw();
        self.soldiers.begin_draw();
        #[cfg(feature = "game_client")]
        if let Some(grove) = self.native_terrain.as_mut().and_then(|t| t.grove()) {
            grove.clear_guests();
            for (at, away, tall) in self.soldiers.scattered.drain(..) { grove.scatter_ash(at, away, tall); }
        }
        let mut frame_poses = std::mem::take(&mut self.frame_poses);
        frame_poses.begin_collection();

        // Snapshot ownership: when presentation is present, drive the main unit
        // mesh pass from unit_render_inputs (no live object identity / FOW re-read).
        // Keep frame installed for post-collect execute (minimap/shell/heightmap).
        // Share the immutable frame: copying its object roster and shroud bytes
        // here adds allocations on every draw without changing any render input.
        let presentation = self.presentation_frame.clone();
        // Consume detached restore data once against the frame actually drawn,
        // after any number of startup/load presentation handoffs.
        if let Some(frame) = presentation.as_deref() {
            self.prepare_pending_client_drawable_restore_for_frame(frame);
        }

        let shots = pipeline_drawable_state::index_fire_starts(
            &mut self.native_draw_world.drawable_visual_states,
            presentation.iter().flat_map(|frame| &frame.events).filter_map(|event| {
                match event {
                    crate::presentation_frame::PresentationEvent::WeaponDischarged {
                        visual_plan, ..
                    } => visual_plan.as_ref(),
                    _ => None,
                }
            }),
        );
        let mut frame_binding_cache =
            super::super::pipeline_drawable_state::FrameAnimationBindingCache::default();
        let mut frame_topology_cache =
            super::super::pipeline_drawable_state::FrameWeaponTopologyCache::default();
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
        let draw_index = presentation.as_ref()
            .map(|frame| frame.take_draw_index(&unit_inputs))
            .unwrap_or_default();
        let volume_shadow_casters = draw_index.volume;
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
        // Inspect a bounded set of cached models just outside the view. A
        // formation can repeat one mesh hundreds of times in the same frame.
        let mut nearby_models = [None; 8];
        let mut nearby_count = 0usize;
        let mut model_missing = 0usize;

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
            let mut actors = draw_index.actors;
            // Preserve which row wins if a compatibility snapshot repeats an ID.
            if draw_index.repeated_id {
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
        let object_ids_elapsed = collect_started.as_ref().map_or(Duration::ZERO, |start| start.elapsed());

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
        let enhanced = presentation.as_deref().is_some_and(|f| f.host_physics_visuals.enhanced);
        // Ground taken by buildings, for the machines that need some of it.
        let plots: Vec<_> = presentation.as_deref()
            .filter(|f| enhanced && f.objects.iter().any(|o| o.under_construction && !o.destroyed))
            .map(|f| f.objects.iter().filter(|o| (o.is_structure || o.is_mobile) && !o.destroyed).map(|o| {
                let half = o.pick_box_half_extents.map_or(glam::Vec2::splat(o.selection_radius * 0.8), Into::into);
                (o.id, field_model::crane::Plot { at: o.position, yaw: o.orientation, half, height: o.max_height_above_position }, o.is_structure)
            }).collect())
            .unwrap_or_default();
        self.crews.retain(|id, _| plots.iter().any(|p| p.0 == *id));
        let mut taking: Option<(ObjectID, usize, super::super::ruins::remains::Kind, usize)> = None;
        for candidate in candidates {
            if let Some(dead) = taking.take() { self.take_remains(dead, &unit_inputs); }
            #[cfg(feature = "game_client")]
            let mut actor = None;
            let index = match candidate {
                Candidate::Mesh(index) => index,
                #[cfg(feature = "game_client")]
                Candidate::NativeActor(index, key) => {
                    let identity = unit_inputs[index].draw_playback_identity.as_ref()
                        .ok_or_else(|| anyhow::anyhow!("native actor candidate has no frozen birth"))?;
                    if !native_draw_world::matches_actor_binding(
                        &self.native_draw_world.native_drawable_lifetimes, identity, key,
                    ) {
                        continue;
                    }
                    let Some(observation) = native_receiver
                        .as_deref()
                        .expect("native candidate requires native source")
                        .observe_drawable_mesh(key, &mut unit_inputs[index])
                        .map_err(anyhow::Error::msg)?
                    else { continue };
                    actor = Some((key, observation));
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
            use super::super::ruins::remains::Care;
            let care = if enhanced { self.remains.care(u, u.logic_frame, || self.soldiers.at_rest(object_id)) } else { Care::Living };
            match care {
                Care::Kept => continue,
                Care::Take(kind) => taking = Some((object_id, index, kind, self.render_items.len())),
                Care::Watch | Care::Living => {}
            }
            // What killed a man shows on him: soot after fire, a sick pallor after gas.
            let death_tint = if u.object_type != crate::presentation_frame::PresentationObjectType::Infantry { u.status_tint }
                else if u.death_type_name.contains("BURNED") { [-0.6; 3] }
                else if u.death_type_name.contains("POISONED") { [-0.22, -0.02, -0.3] }
                else { u.status_tint };
            let native_ghost_scales = presentation
                .as_ref()
                .and_then(|frame| frame.native_ghost_scale_sources.get(&object_id))
                .filter(|scales| u.draw_playback_identity.as_ref() == Some(&scales.identity));
            // The receiving completion copies only the actual Drawable instance
            // for this draw. Its canonical mutable owner remains in GameClient;
            // asset drawScale is baked separately from frozen instance scale.
            #[cfg(feature = "game_client")]
            let (
                binding,
                NativeDrawableMeshObservation {
                    instance,
                    scene_light_tint,
                },
            ) = actor
                .map(|(key, observation)| (Some(key), observation))
                .unwrap_or_default();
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
                native_receiver.as_deref_mut().zip(binding),
                u.receiving_draw_models.as_deref(),
                u.draw_playback_identity.as_ref(),
            ) {
                (Some((receiver, key)), Some(source), Some(identity)) => {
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
                            key,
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
                native_receiver
                    .as_deref()
                    .and_then(|receiver| receiver.ground_conditions()),
                camera_position,
            );
            let drawable_world_matrix = u.world_matrix_with_drawable_instance(instance);
            // Enhanced: ground-resting bodies follow the terrain's relief sink.
            #[cfg(feature = "game_client")]
            let drawable_world_matrix = u.relief_grounded(
                drawable_world_matrix,
                crate::presentation_frame::relief_grounding::drawn_relief(
                    self.native_terrain.is_some(),
                    native_receiver
                        .as_deref()
                        .and_then(|receiver| receiver.ground_conditions()),
                ),
            );
            let drawable_world_matrix = self.climb(u, drawable_world_matrix);
            #[cfg(feature = "game_client")]
            let specialized_draw = u.specialized_draw.as_deref();
            // Presentation froze the exact destination model for each
            // ConditionState. Apply C++ current/next TransitionState at the
            // draw collection boundary using this RenderPipeline's explicit
            // state owner; never reconstruct a model from mesh-name suffixes.
            // Deployed + radar dish bits included in stamp helper.
            // Construction scaffold bits included in stamp helper.
            // GARRISONED bit included in stamp helper.
            // parachuting/jetexhaust/using-weapon bits included in stamp helper.
            // Weaponset veterancy bits included in stamp helper.
            // OVER_WATER + transport RIDER bits included in stamp helper.
            // Body-damage / DISGUISED / STUNNED bits included in stamp helper.
            // TOPPLED / FREEFALL / NIGHT / SNOW bits included in stamp helper.
            // CAPTURED / LOADED / POWER_PLANT_UPGRADED bits included in stamp helper.
            // BURNED / AFLAME / SPECIAL_CHEERING / CARRYING bits included in stamp helper.
            // JAMMED / DYING / RELOADING / PACKING / UNPACKING bits included in stamp helper.
            // RAISING_FLAG (surrendered) bit included in stamp helper.
            // Until the first spade goes in there is only the plan: the same
            // see-through building the player put down.
            let planned = u.under_construction && u.enhanced_models && u.construction_percent <= 0.;
            if planned { u.presentation_opacity *= 0.42; }
            let u = &*u;
            let template_name = u.template_name.as_str();
            let selection_radius = u.selection_radius;
            let snapshot_fow = Some(u.fow_visibility);
            let selection_flash_intensity = u.selection_flash_intensity();
            // defector_flash folded into selection_flash_intensity(); poison via apply_poison_tint.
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

            if u.is_structure && self.ruins.holds(object_id) { continue; }
            alive_objects += 1;

            if draw_models.is_empty() && native_ghost_scales.is_none() {
                // Every source selection deliberately suppressed this object.
                // Eligible fog-memory owners still publish the empty current
                // observation, invalidating earlier art rather than borrowing it.
                continue;
            }

            // FOW never-explored skip: presentation path uses snapshot only.
            // Unit inputs always carry presentation FOW snapshot.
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
            let mut crane = false;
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
                // Our own frame and cladding stand in for the authored scaffolds.
                let framed = u.under_construction && u.enhanced_models
                    && self.native_terrain.as_ref().is_some();
                if framed && !draw_model.rises_with_construction() { continue; }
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
                    && !planned
                    && (0.0..1.0).contains(&u.construction_percent)
                    && u.max_height_above_position > 0.0)
                    .then(|| {
                        gameplay_to_render_transform(drawable_world_matrix)
                            .w_axis
                            .y
                            + if framed {
                                // Walls follow once the scaffolding stands, and are
                                // painted by the time it comes down.
                                ((u.construction_percent - 0.12) / 0.76).clamp(0., 1.) * (u.max_height_above_position + 37.) - 9.
                            } else {
                                u.construction_percent * u.max_height_above_position
                            }
                    })
                    // The upper bits tell sites apart: build order, panels, steel.
                    .map(|front| (front, if framed {
                        let steel = (u.construction_percent / 0.3).min(1.) * (u.max_height_above_position + 6.);
                        1 | (steel.clamp(0., 255.) as u32) << 8 | (object_id.0.wrapping_mul(0x9E37_79B9) >> 16) << 16
                    } else { 0 }))
                    .or_else(|| (u.ash > 0. && u.object_type == crate::presentation_frame::PresentationObjectType::Infantry)
                        .then_some((u.ash, 3)))
                    .or(planned.then_some((0., 4)));
                if construction_front.is_some_and(|(ash, mode)| mode == 3 && ash > 0.85) { continue; }
                let mut draw_world_matrix = drawable_world_matrix;
                if !framed {
                    draw_model.adjust_construction_height(
                        &mut draw_world_matrix,
                        u.under_construction,
                        u.construction_percent,
                        u.max_height_above_position,
                    );
                }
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
                // The dead finish their fall off screen too.
                let in_frustum = admission != SceneVisibility::Culled || care != Care::Living;
                let mirror_only = admission == SceneVisibility::MirrorOnly && care == Care::Living;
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
                let scene_culled = chart_only
                    || frozen_direct_candidate_is_scene_culled(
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
                    // Only stage already-known, visible-to-this-player art. No
                    // model loads, animation or fog reveals in the lookahead.
                    if !scene_culled && nearby_count < nearby_models.len()
                        && self.forward_pass.pending_texture_stream.len() < 64
                        && world_sphere_in_expanded_frustum(
                            &frustum_planes, cull_center, cull_radius + 48., camera_position,
                        )
                        && let Some(model) = graphics_system.get_model(model_name)
                        && !nearby_models[..nearby_count].contains(&Some(Arc::as_ptr(model)))
                    {
                        nearby_models[nearby_count] = Some(Arc::as_ptr(model));
                        nearby_count += 1;
                        for texture in model.texture_dependencies().take(12) {
                            if ForwardPass::is_valid_texture_name(texture) {
                                self.forward_pass.queue_texture_stream(texture);
                            }
                        }
                    }
                    continue;
                }

                let model_load_started = trace_costs.then(Instant::now);
                let render_model_load_result = Self::ensure_render_model_loaded(
                    self.forward_pass.application_assets.as_deref(),
                    &mut self.failed_model_resolutions,
                    graphics_system,
                    template_name,
                    model_name,
                    allow_sync_model_loads,
                    deferred_model_load_budget,
                );
                if let Some(start) = model_load_started { render_model_load_elapsed += start.elapsed(); }

                // Palms and reeds grow from our own fronds. The object keeps
                // deciding how they lean, burn and fall.
                #[cfg(feature = "game_client")]
                if !mirror_only && let Some(species) = self.native_terrain().and_then(|t| t.draws_species(model_name)) {
                    if let RenderModelLoadResult::Ready(model) = &render_model_load_result {
                        let stem = rooted_stem(&species, model, u, world_matrix);
                        if let Some(grove) = self.native_terrain.as_mut().and_then(|t| t.grove()) {
                            grove.plant(object_id.0, species, stem);
                        }
                    }
                    continue;
                }

                let render_item_build_started = trace_costs.then(Instant::now);
                match render_model_load_result {
                    RenderModelLoadResult::Ready(w3d_model) => {
                        let render_item_count_before_model = self.render_items.len();
                        let distance_to_camera = world_position.distance(camera_position);
                        {
                            let visibility = fow_visibility;

                            let animation_object = presentation
                                .as_deref()
                                .and_then(|frame| frame.objects.by_id(object_id));
                            let (animation_binding, anim_frame, weapon_controls) = self
                                .advance_authored_draw_animation(
                                    object_id,
                                    animation_object,
                                    draw_module_index,
                                    &w3d_model,
                                    template_name,
                                    draw_model,
                                    u.draw_animation_completion_target(draw_module_index),
                                    pending_client_drawable_restore,
                                    shots.get(&object_id).map_or(&[], Vec::as_slice),
                                    &mut frame_binding_cache,
                                    &mut frame_topology_cache,
                                );
                            if trace_id.is_some_and(|id| id == 0 || id == object_id.0)
                                && matches!(
                                    u.object_type,
                                    crate::presentation_frame::PresentationObjectType::Infantry
                                )
                                && let Some(obj) = animation_object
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

                            let mesh_pose_at = |frame, admitted| {
                                w3d_model.draw_mesh_pose(
                                    animation_binding.as_ref(),
                                    frame,
                                    authored_primary_turret,
                                    (u.turret_angle_deg, u.turret_pitch_deg),
                                    (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                                    &weapon_controls,
                                    admitted,
                                )
                            };
                            let pre_cull_frame = anim_frame;
                            let pre_cull_mesh_pose = mesh_pose_at(pre_cull_frame, None);
                            // Retain the real native ModelDraw pose before any
                            // mesh visibility/frustum output is converted into
                            // ordinary items. C++ clones hidden children too.
                            let color = super::super::native_ghost_color(u.team_color);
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
                                let axis = super::super::gameplay_to_render_axis_matrix();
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
                                        super::super::installed_draw_pose::NativeCameraPoseUnavailable,
                                    >>();
                                if let Err(error) = prepared
                                    .map_err(|error| format!("{error:?}"))
                                    .and_then(|rows| {
                                        receiver.receive_installed_state_particles(
                                            binding
                                                .expect("particle rows require an admitted actor"),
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

                            // The admitted pose belongs to this Draw, after the
                            // client clock advanced. Fog used the earlier frame.
                            let admitted = visual_state.admitted_mesh_transforms();
                            let admitted_mesh_pose = (admitted.is_some()
                                || anim_frame.to_bits() != pre_cull_frame.to_bits())
                                .then(|| mesh_pose_at(anim_frame, admitted));
                            let mesh_pose =
                                admitted_mesh_pose.as_ref().unwrap_or(&pre_cull_mesh_pose);

                            let use_field_replacements = self
                                .forward_pass
                                .field_models
                                .use_replacements(u.enhanced_models);
                            let first_part = self.render_items.len();
                            let mut chassis = None;
                            let outfit = use_field_replacements
                                .then(|| w3d_model.meshes.iter().find_map(|mesh| self.forward_pass.field_models.outfit(mesh)))
                                .flatten();
                            let mut dressed = false;
                            let rocket = use_field_replacements
                                .then(|| crate::game_logic::rocket::Rocket::of(template_name)).flatten();
                            for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                                // One body per man. Retail flashes and props
                                // hang on bones that this body does not have.
                                if outfit.is_some() && (dressed || !super::super::soldier::kit::is_body(mesh)) {
                                    continue;
                                }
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
                                                self.native_terrain.as_ref().is_some(),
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
                                    && (super::super::soldier::kit::is_body(mesh)
                                        || is_tire
                                        || field_model::missile::supported(mesh)
                                        || field_model::cargo::supported(mesh));
                                render_item.distance = distance_to_camera;
                                render_item.apply_frozen_presentation_visuals(
                                    visibility,
                                    selection_flash_intensity,
                                    team_color,
                                    u.poison_tinted,
                                    selection_flash_color,
                                );

                                render_item.apply_status_tint(death_tint);
                                render_item.construction_front = construction_front;
                                if framed && !planned && !std::mem::replace(&mut crane, true)
                                    && let Some(plot) = plots.iter().find(|p| p.0 == object_id).map(|p| p.1)
                                {
                                    let near = |solid: bool| plots.iter().filter(|p| p.0 != object_id && (p.2 || !solid)
                                        && p.1.at.distance_squared(plot.at) < 260. * 260.).map(|p| p.1).collect::<Vec<_>>();
                                    let seed = object_id.0.wrapping_mul(0x9E37_79B9);
                                    let buildings = near(true);
                                    let ground = |at: Vec3| self.native_terrain.as_ref().and_then(|t| t.rendered_ground_height(at.x, at.z, None));
                                    let crew = self.crews.entry(object_id).or_default();
                                    // A machine keeps its spot unless someone builds there.
                                    if crew.spot.is_none_or(|spot| spot.is_some_and(|s| s.blocked(&buildings))) {
                                        crew.spot = Some(field_model::crane::stand(&plot, seed, &near(false), ground));
                                    }
                                    if crew.blocks.is_none() {
                                        crew.blocks = Some(field_model::worksite::trace(&plot, w3d_model.meshes.iter().enumerate()
                                            .filter(|(_, m)| !m.material.alpha_test_enabled && matches!(m.material.blend_mode, crate::assets::models::BlendMode::Opaque))
                                            .filter_map(|(i, m)| {
                                                let (pose, true) = mesh_pose(i)? else { return None };
                                                let axis = if m.vertices_in_render_space { Mat4::IDENTITY } else { crate::graphics::render_pipeline::gameplay_to_render_axis_matrix() };
                                                Some((m, world_matrix * pose * axis))
                                            })));
                                    }
                                    crew.work(u.construction_percent, self.interpolation.shown_tick(u.logic_frame));
                                    let style = field_model::worksite::Style::of(template_name);
                                    for prop in crew.props(&plot, style, seed, &buildings, ground) {
                                        let mut item = render_item.clone();
                                        item.model_name = prop.model.into();
                                        item.mesh_index = prop.part;
                                        item.material = Default::default();
                                        item.material_key = prop.model.into();
                                        item.field_skin = true;
                                        item.construction_front = None;
                                        item.world_matrix = prop.at;
                                        item.world_position = prop.at.w_axis.truncate();
                                        item.set_mesh_local_transform(Mat4::IDENTITY);
                                        item.set_presentation_opacity(prop.solid);
                                        self.render_items.push(item);
                                    }
                                }
                                render_item.scene_light_tint = scene_light_tint;
                                render_item.set_presentation_opacity(u.presentation_opacity);
                                render_item
                                    .apply_heat_vision_second_pass(u.second_material_pass_opacity);
                                render_item.apply_house_color_livery(&mesh.name);
                                render_item.animation_frame = anim_frame;
                                render_item.animation_binding = animation_binding.clone();
                                if let Some(outfit) = &outfit {
                                    let Some((palette, source)) = self.soldiers.follow(
                                        (object_id, draw_module_index), outfit, u, animation_object,
                                        presentation.as_deref(), shots.get(&object_id).map_or(&[], Vec::as_slice),
                                        self.interpolation.shown_tick(u.logic_frame), self.interpolation.projected_shadow_world(object_id, world_matrix),
                                        &|x, z| self.ruins.thick(x, z),
                                        #[cfg(feature = "game_client")]
                                        self.native_terrain.as_ref(),
                                        #[cfg(feature = "game_client")]
                                        crate::presentation_frame::relief_grounding::drawn_relief(
                                            self.native_terrain.as_ref().is_some(),
                                            native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                                        ),
                                    ) else { continue };
                                    render_item.pose_source = crate::graphics::render_item::PoseSource::Soldier(source);
                                    render_item.admitted_skin = Some(crate::graphics::render_item::AdmittedSkin::Pose(palette));
                                    // The pose already says where every joint is.
                                    render_item.set_mesh_local_transform(Mat4::IDENTITY);
                                    dressed = true;
                                } else if matches!(render_item.bone_palette_source,
                                    crate::graphics::render_item::RenderItemBonePaletteSource::HierarchyBindPose)
                                    && render_item.capture_bone_controls.is_empty()
                                {
                                    render_item.admitted_skin = frame_poses.skin(
                                        &w3d_model, animation_binding.as_ref(), anim_frame,
                                    );
                                }
                                #[cfg(feature = "game_client")]
                                if let Some(spec) = specialized_draw {
                                    if let Some(uv) = spec.tread_uv_for_mesh(&mesh.name) {
                                        render_item.uv_offset_override =
                                            Some(glam::Vec2::new(uv[0], uv[1]));
                                    }
                                }

                                if let Some(kind) = rocket {
                                    field_model::missile::fly(&mut render_item, kind);
                                    self.render_items.push(render_item);
                                    break;
                                }
                                if framed && !planned {
                                    // The fence goes up first, as on any site.
                                    if mesh.material.alpha_test_enabled || matches!(mesh.material.blend_mode, crate::assets::models::BlendMode::Alpha) {
                                        render_item.construction_front = None;
                                        render_item.set_presentation_opacity(u.presentation_opacity * (0.42 + u.construction_percent * 15.).min(1.));
                                    } else if u.construction_percent < 0.2 {
                                        // The plan fades while the frame takes its place.
                                        let mut plan = render_item.clone();
                                        plan.construction_front = Some((0., 4));
                                        plan.set_presentation_opacity(u.presentation_opacity * 0.42 * (1. - u.construction_percent / 0.2));
                                        self.render_items.push(plan);
                                    }
                                }
                                self.render_items.push(render_item);
                            }

                            let mut world_matrix = world_matrix;
                            if chassis.is_some() {
                                world_matrix.w_axis.y +=
                                    self.wheels.settle(&mut self.render_items, first_part);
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
                                    super::super::hlod_aggregate_render::collect_cached_hlod_aggregate_render_items(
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
                                if let Some(start) = render_item_build_started { render_item_build_elapsed += start.elapsed(); }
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

                                    render_item.apply_status_tint(death_tint);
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

                                    render_item.apply_status_tint(death_tint);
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
                if let Some(start) = render_item_build_started { render_item_build_elapsed += start.elapsed(); }
            }
            if chart_only
                || native_ghost_scales.is_some()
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
                            identity,
                            generation: self.frame_number,
                            render_objects: ghost_render_objects,
                        },
                    );
                }
            }
        }
        #[cfg(feature = "game_client")]
        if let Some(dead) = taking { self.take_remains(dead, &unit_inputs); }
        #[cfg(feature = "game_client")]
        self.sinking_hulls.finish_draw(self.native_terrain.as_mut());

        self.collect_ruins(graphics_system, presentation.as_deref(), &unit_inputs, &frustum_planes, camera_position, bypass_fow,
            #[cfg(feature = "game_client")]
            crate::presentation_frame::relief_grounding::drawn_relief(
                self.native_terrain.as_ref().is_some(),
                native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
            ),
        );
        self.unit_preparation.recycle(unit_inputs);
        // Flight interpolation includes all projectiles. Only those without
        // a Drawable owner need a standalone mesh.
        if presentation_unit_pass {
            let proj_inputs = draw_index.projectiles;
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
                            #[cfg(feature = "game_client")]
                            if enhanced_projectile_models
                                && let Some(kind) = crate::game_logic::rocket::Rocket::of(template_name)
                            {
                                field_model::missile::fly(&mut render_item, kind);
                                self.render_items.push(render_item);
                                break;
                            }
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
        if let Some(collect_elapsed) = collect_started.map(|start| start.elapsed())
            && collect_elapsed >= PROFILE_STEP_LOG_THRESHOLD
        {
            debug!(
                "Render collection breakdown: total={:?} ids={:?} model_load={:?} item_build={:?} alive={} filtered={} missing={} items={}",
                collect_elapsed,
                object_ids_elapsed,
                render_model_load_elapsed,
                render_item_build_elapsed,
                self.debug_last_alive_objects,
                self.debug_last_fow_filtered,
                self.debug_last_model_missing,
                self.render_items.len()
            );
        }

        self.frame_poses = frame_poses;
        self.interpolation_apply(0);

        Ok(volume_shadow_casters)
    }
}
