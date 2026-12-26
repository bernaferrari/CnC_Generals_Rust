use super::super::*;
use super::{real_w3d_name_resolved, stamp_skinned_hierarchy_bind_pose};

impl RenderPipeline {
    /// Retain the exact source stamp and authored weapon-bone bases on every
    /// RenderItem emitted from one GameClient DrawSubmission.  This is a pure
    /// transport boundary: the active bridge still does not dispatch recoil
    /// from these fields, and it never interprets a bare WeaponDischarged
    /// event.  A later renderer path must validate the names against this
    /// freshly loaded W3D hierarchy before producing any bone controls.
    #[cfg(feature = "game_client")]
    pub(super) fn attach_bridge_draw_metadata(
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
        if (crate::cnc_game_engine::PLAN_DRAWABLES).contains(&submission.drawable_id.0) {
            item.construction_front = Some((f32::from(u8::from(submission.render_state.construction_tint.is_some())), 4));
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
    pub(super) fn bridge_draw_animation(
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

    /// Drain submissions from the GameClient RenderBridge and convert them
    /// into `RenderItem`s so they flow through the existing ForwardPass.
    ///
    /// C++ parity: drawables submit to the WW3D scene during
    /// `GameClient::update()`; the render pipeline then consumes those
    /// submissions during `RenderPipeline::execute()`.
    #[cfg(feature = "game_client")]
    pub(in crate::graphics::render_pipeline) fn append_frozen_mesh_ghost_scene(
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
    pub(in crate::graphics::render_pipeline) fn drain_render_bridge_submissions(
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
                                super::super::hlod_aggregate_render::collect_cached_hlod_aggregate_render_items(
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
    pub(in crate::graphics::render_pipeline) fn frozen_objectless_shroud_for_owner(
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
    pub(in crate::graphics::render_pipeline) fn mesh_uv_override_for_submission(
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
