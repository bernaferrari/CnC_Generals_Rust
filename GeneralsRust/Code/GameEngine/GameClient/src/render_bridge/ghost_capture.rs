use super::*;
use ww3d_assets::assets::RenderObj as _;

impl RenderBridge {
    /// Expose an exact ghost payload for one already-resolved live W3D draw.
    ///
    /// This deliberately operates on the renderer-owned model cache instead
    /// of recreating an object from `model_name`.  Callers must provide the
    /// same committed submission that reached this bridge; if the cache has
    /// not resolved that object, or if any required W3D field is unavailable,
    /// the result is `None` and the ghost path remains fail-closed.
    pub fn materialize_exact_w3d_render_object_snapshot(
        &self,
        submission: &DrawSubmission,
    ) -> Option<W3DRenderObjectSnapshot> {
        let model = self
            .model_cache
            .get(&submission.model_name.to_lowercase())?;
        let wrapper = model.as_any().downcast_ref::<WrapRenderObj>()?;
        wrapper.materialize_exact_ghost_snapshot(submission, &self.asset_manager)
    }

    /// Materialize the strict Mesh-only portion of the W3D ghost capture
    /// contract from a committed GameLogic model-draw frame.
    ///
    /// `ModelDrawState` is the only live W3D source currently crossing the
    /// GameLogic/GameClient boundary.  It carries the render-object transform,
    /// scale, and ARGB value captured by `W3DModelDraw`; this adapter does not
    /// derive any of them from the presentation Drawable or an asset default.
    /// `recoil` is the receiving client's presentation transform, captured
    /// before borrowing the bridge and post-multiplied onto each model draw.
    /// The asset manager is consulted only to resolve the exact named asset
    /// and its registered class.  A missing asset, identity mismatch, dynamic
    /// Mesh control, HLOD/Other class, or stale Drawable identity returns
    /// `None` rather than producing a partial ghost.
    pub fn materialize_exact_mesh_w3d_ghost_capture(
        &mut self,
        source: &W3DGhostSnapshotCaptureSource,
        recoil: Option<glam::Mat4>,
    ) -> Option<W3DGhostSnapshotCapture> {
        if source.object_id == INVALID_OBJECT_ID
            || source.drawable_id == INVALID_DRAWABLE_ID
            || source.model_draws.is_empty()
            || !matrix3x4_is_finite(&source.drawable_transform)
            || !source.drawable_scale.iter().all(|value| value.is_finite())
        {
            return None;
        }

        let mut render_objects = Vec::with_capacity(source.model_draws.len());
        for model_draw in &source.model_draws {
            // `commit_active_object_model_draw` stamps the live DrawableID on
            // every record.  Requiring the same ID prevents a retained frame
            // from being attached to a rebound Drawable.
            if model_draw.logic_drawable_id != source.drawable_id {
                return None;
            }

            let snapshot = self.materialize_exact_w3d_render_object_snapshot_from_model_draw(
                source.object_id,
                model_draw,
                recoil,
            )?;
            match snapshot.render_object.class_id {
                RenderObjectClass::Mesh => {
                    if snapshot.uv_animations_disabled
                        || snapshot.muzzle_fx_hidden
                        || !snapshot.render_object.sub_objects.is_empty()
                    {
                        return None;
                    }
                }
                RenderObjectClass::HLod => {}
                RenderObjectClass::Other => return None,
            }
            render_objects.push(snapshot.render_object);
        }

        Some(W3DGhostSnapshotCapture {
            capture_window_generation: None,
            drawable_effectively_hidden: source.drawable_effectively_hidden,
            render_objects,
            geometry: source.geometry,
        })
    }

    /// Match a logic-side source to the exact W3D submissions accepted by the
    /// most recent renderer flush.  Every committed DrawModule record must
    /// match the same object, Drawable, source identity, model, and live
    /// render-object fields; any missing or ambiguous record fails closed.
    pub fn capture_window_generation_for_source(
        &self,
        source: &W3DGhostSnapshotCaptureSource,
    ) -> Option<u64> {
        if source.object_id == INVALID_OBJECT_ID
            || source.drawable_id == INVALID_DRAWABLE_ID
            || source.model_draws.is_empty()
        {
            return None;
        }

        let mut generation = None;
        for model_draw in &source.model_draws {
            let matches = self
                .last_flushed_capture_submissions
                .iter()
                .filter(|submission| {
                    submission.owner_object_id == Some(source.object_id)
                        && submission.drawable_id == DrawableId(source.drawable_id)
                        && submission.capture_window_generation.is_some()
                        && submission.legacy_model_draw_source.as_ref() == Some(&model_draw.source)
                        && submission
                            .model_name
                            .eq_ignore_ascii_case(&model_draw.model_name)
                        && submission.legacy_render_object_scale == model_draw.render_object_scale
                        && submission.legacy_render_object_color == model_draw.render_object_color
                        && submission
                            .legacy_render_object_transform
                            .is_some_and(|transform| {
                                transform.to_cols_array()
                                    == model_draw.world_transform.to_cols_array()
                            })
                })
                .filter_map(|submission| submission.capture_window_generation)
                .collect::<Vec<_>>();

            let Some(first) = matches.first().copied() else {
                return None;
            };
            if matches.iter().any(|candidate| *candidate != first) {
                return None;
            }
            if generation.is_some_and(|candidate| candidate != first) {
                return None;
            }
            generation = Some(first);
        }
        generation
    }

    /// Final capture entry point used by the registered GameClient hook.  It
    /// is impossible to materialize a production ghost without a generation
    /// from the same flushed handoff, even when the lower-level Mesh adapter
    /// can otherwise resolve the asset.
    pub fn materialize_exact_mesh_w3d_ghost_capture_at(
        &mut self,
        source: &W3DGhostSnapshotCaptureSource,
        expected_generation: u64,
        recoil: Option<glam::Mat4>,
    ) -> Option<W3DGhostSnapshotCapture> {
        if self.capture_window_generation_for_source(source)? != expected_generation {
            return None;
        }
        let mut capture = self.materialize_exact_mesh_w3d_ghost_capture(source, recoil)?;
        capture.capture_window_generation = Some(expected_generation);
        Some(capture)
    }

    /// Convert one committed ModelDrawState into the DrawSubmission-shaped
    /// view required by the exact render-object materializer.  The conversion
    /// preserves all dynamic controls so the Mesh adapter can reject them;
    /// it never substitutes presentation state for a missing live field.
    fn materialize_exact_w3d_render_object_snapshot_from_model_draw(
        &mut self,
        object_id: u32,
        model_draw: &ModelDrawState,
        recoil: Option<glam::Mat4>,
    ) -> Option<W3DRenderObjectSnapshot> {
        if model_draw.model_name.trim().is_empty()
            || model_draw.render_object_scale.is_none()
            || model_draw.render_object_color.is_none()
        {
            return None;
        }

        if !self.is_model_loaded(&model_draw.model_name) {
            // This resolves only an exact registered asset/prototype.  The
            // resolver has no placeholder path, so an unavailable live asset
            // remains fail-closed.
            self.mark_model_loaded(&model_draw.model_name);
        }

        let mut world_transform = model_draw.world_transform;
        if let Some(recoil) = recoil {
            world_transform *= recoil;
        }
        let submission = DrawSubmission {
            drawable_id: DrawableId(model_draw.logic_drawable_id),
            owner_object_id: Some(object_id),
            legacy_model_draw_source: Some(model_draw.source.clone()),
            legacy_render_object_transform: Some(world_transform),
            legacy_render_object_scale: model_draw.render_object_scale,
            legacy_render_object_color: model_draw.render_object_color,
            model_name: model_draw.model_name.clone(),
            world_transform,
            bone_overrides: model_draw
                .bone_overrides
                .iter()
                .map(|override_state| BoneOverride {
                    bone_index: override_state.bone_index,
                    bone_name: None,
                    transform: override_state.transform,
                })
                .collect(),
            mesh_uv_overrides: model_draw
                .mesh_uv_overrides
                .iter()
                .map(|uv| MeshUvOverride {
                    mesh_name_prefix: uv.mesh_name_prefix.clone(),
                    u_offset: uv.u_offset,
                    v_offset: uv.v_offset,
                })
                .collect(),
            sub_object_visibility: model_draw
                .sub_object_visibility
                .iter()
                .map(|visibility| SubObjectVisibility {
                    sub_object_name: visibility.sub_object_name.clone(),
                    hidden: visibility.hidden,
                })
                .collect(),
            animation_name: model_draw.animation_name.clone(),
            animation_time: model_draw.animation_time,
            ..Default::default()
        };

        self.materialize_exact_w3d_render_object_snapshot(&submission)
    }

    /// Apply logic-owned scene mutations without translating them into normal
    /// DrawSubmissions. Ghosts retain their own identity and fog-light route.
    pub fn apply_ghost_scene_events(
        &mut self,
        events: impl IntoIterator<Item = FrozenW3DGhostSceneEvent>,
    ) {
        let mut changed = false;
        for event in events {
            changed = true;
            match event {
                FrozenW3DGhostSceneEvent::RemoveParentObject {
                    ghost_id,
                    parent_object_id,
                } => {
                    self.ghost_hidden_parents.insert(ghost_id, parent_object_id);
                }
                FrozenW3DGhostSceneEvent::RestoreParentObject { ghost_id, .. } => {
                    self.ghost_hidden_parents.remove(&ghost_id);
                }
                FrozenW3DGhostSceneEvent::UpsertSnapshot(snapshot) => {
                    self.ghost_snapshots.insert(snapshot.key, snapshot);
                }
                FrozenW3DGhostSceneEvent::RemoveSnapshot(key) => {
                    self.ghost_snapshots.remove(&key);
                }
            }
        }
        if changed {
            self.ghost_scene_revision = self.ghost_scene_revision.wrapping_add(1);
        }
    }

    /// Freeze the active ghost scene. Sorting makes the handoff deterministic
    /// even though the bridge uses hash tables for event application.
    pub fn freeze_ghost_scene(&self) -> FrozenGhostSceneFrame {
        let mut snapshots = self.ghost_snapshots.values().cloned().collect::<Vec<_>>();
        snapshots.sort_by_key(|snapshot| {
            (
                snapshot.key.ghost_id,
                snapshot.key.player_index,
                snapshot.key.snapshot_index,
            )
        });
        let mut hidden_parent_object_ids = self
            .ghost_hidden_parents
            .values()
            .copied()
            .collect::<Vec<_>>();
        hidden_parent_object_ids.sort_unstable();
        hidden_parent_object_ids.dedup();
        FrozenGhostSceneFrame {
            revision: self.ghost_scene_revision,
            snapshots,
            hidden_parent_object_ids,
        }
    }
}

/// Adapter that wraps a `ww3d_assets::RenderObj` as a `ww3d_core::RenderObject`.
#[derive(Debug)]
pub(super) struct WrapRenderObj {
    pub(super) inner: Box<dyn ww3d_assets::assets::RenderObj>,
    /// The class registry is the only authoritative class source currently
    /// available at this boundary.  Keep it optional so ghost capture can
    /// reject an asset whose source metadata was not registered.
    pub(super) class_id: Option<ww3d_core::RenderObjClassId>,
}

fn materialize_hlod_ghost_children(
    hlod: &ww3d_assets::prototypes::HlodInstance,
    submission: &DrawSubmission,
    assets: &AssetManager,
) -> Option<Vec<RenderSubObjectSnapshot>> {
    crate::hlod_live_child_capture::materialize_hlod_ghost_children(hlod, submission, assets)
        .map(|(sub_objects, _path)| sub_objects)
}

impl WrapRenderObj {
    /// Materialize only the subset of render objects for which the current
    /// W3D bridge has every live field required by `W3DRenderObjectSnapshot`.
    ///
    /// The generic renderer may retain compatibility fallbacks (for example,
    /// treating an unregistered object as a mesh), but ghost persistence may
    /// not.  Missing class, transform, scale, color, or dynamic W3D state
    /// returns `None` instead of inventing a default.
    fn materialize_exact_ghost_snapshot(
        &self,
        submission: &DrawSubmission,
        assets: &AssetManager,
    ) -> Option<W3DRenderObjectSnapshot> {
        let class_id = self.class_id?;
        let scale = submission.legacy_render_object_scale?;
        let color = submission.legacy_render_object_color?;
        let transform = submission.legacy_render_object_transform?;

        if !scale.is_finite() || !transform.is_finite() {
            return None;
        }
        if submission.model_name.is_empty()
            || !submission
                .model_name
                .eq_ignore_ascii_case(self.inner.get_name())
        {
            return None;
        }

        let (class_id, sub_objects) = match class_id {
            ww3d_core::RenderObjClassId::Mesh => {
                // Mesh has no C++ sub-object collection.  Any dynamic state
                // here would require a live MeshClass adapter that does not
                // exist yet, so leave the ghost source fail-closed.
                if self
                    .inner
                    .as_any()
                    .downcast_ref::<ww3d_assets::prototypes::MeshInstance>()
                    .is_none()
                    || !submission.bone_overrides.is_empty()
                    || !submission.mesh_uv_overrides.is_empty()
                    || !submission.sub_object_visibility.is_empty()
                    || submission.animation_name.is_some()
                {
                    return None;
                }
                (RenderObjectClass::Mesh, Vec::new())
            }
            ww3d_core::RenderObjClassId::Hlod => {
                let hlod = self
                    .inner
                    .as_any()
                    .downcast_ref::<ww3d_assets::prototypes::HlodInstance>()?;
                // C++ Generals never re-selects HLOD LODs at render time:
                // `RTS3DScene` disables its `Prepare_LOD` calls
                // (W3DScene.cpp:496-501, "We're not using LOD yet so I
                // disabled this code. MW"), so the live object always renders
                // at the constructor-selected level (hlod.cpp:928-931) and
                // `W3DRenderObjectSnapshot::update` clones exactly that level.
                // The shared cache instance carries the same constructor
                // selection, so the ghost reads it as-is.
                let mut sub_objects = materialize_hlod_ghost_children(hlod, submission, assets)?;
                // CPP hlod.cpp:3242/3253 installs the world-rooted HTree
                // matrix on every child. Ghost xfer writes Get_Transform,
                // never a local bone pose. The scratch adapter above samples
                // relative to identity; compose its actual parent exactly once.
                for child in &mut sub_objects {
                    child.transform =
                        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(
                            transform * child.transform.to_logic_matrix(),
                        );
                }
                (RenderObjectClass::HLod, sub_objects)
            }
            _ => return None,
        };

        Some(W3DRenderObjectSnapshot::new(RenderObjectState {
            name: self.inner.get_name().to_string(),
            scale,
            geometry_scale: scale,
            color,
            transform: generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(transform),
            sub_objects,
            class_id,
        }))
    }
}

impl RenderObject for WrapRenderObj {
    fn class_id(&self) -> ww3d_core::RenderObjClassId {
        // Preserve the renderer's legacy fallback for ordinary draw calls.
        // Exact ghost capture calls `materialize_exact_ghost_snapshot`, which
        // requires the optional registry value and never reaches this branch.
        self.class_id.unwrap_or(ww3d_core::RenderObjClassId::Mesh)
    }

    fn name(&self) -> &str {
        self.inner.get_name()
    }

    fn set_name(&mut self, name: String) {
        self.inner.set_name(&name);
    }

    fn clone_object(&self) -> Box<dyn RenderObject> {
        Box::new(WrapRenderObj {
            inner: self.inner.clone_box(),
            class_id: self.class_id,
        })
    }

    fn render(&mut self, _info: &RenderInfo) -> ww3d_core::errors::W3DResult<()> {
        self.inner.render();
        Ok(())
    }

    fn get_obj_space_bounding_sphere(&self) -> BoundingSphere {
        self.inner
            .get_obj_space_bounding_sphere()
            .map(|(center, radius)| BoundingSphere::new(center, radius))
            .unwrap_or(BoundingSphere::zero())
    }

    fn get_obj_space_bounding_box(&self) -> AABox {
        self.inner
            .get_obj_space_bounding_box()
            .map(|(min, max)| AABox { min, max })
            .unwrap_or(AABox {
                min: glam::Vec3::ZERO,
                max: glam::Vec3::ZERO,
            })
    }

    fn get_transform(&self) -> ww3d_core::glam::Mat4 {
        *self.inner.get_transform()
    }

    fn set_transform(&mut self, transform: ww3d_core::glam::Mat4) {
        self.inner.set_transform(transform);
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn matrix3x4_is_finite(matrix: &generals_sim::w3d_ghost::Matrix3x4) -> bool {
    matrix.rows.iter().flatten().all(|value| value.is_finite())
}
