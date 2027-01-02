/// Game client bridge for drawables/scorch marks and visual effects
pub struct TheGameClient;

impl TheGameClient {
    pub fn get() -> Option<&'static Self> {
        static CLIENT: TheGameClient = TheGameClient;
        Some(&CLIENT)
    }

    fn set_drawable_position_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        position: &Coord3D,
    ) {
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock();
        if let Some(state) = map.get_mut(&id) {
            state.position = *position;
            if let Some(drawable) = state.drawable.as_ref()
                && let Ok(mut guard) = drawable.write() {
                    guard.set_transform(Matrix3D::from_translation(*position));
                }
        }
    }
}

impl TheGameClient {

    pub(crate) fn destroy_drawable_in(stores: &Arc<crate::system::engine_stores::WorldServices>, id: u32) {
        Self::remove_drawable_in(stores, id, None);
    }

    pub(crate) fn remove_bound_drawable_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        drawable: &Arc<RwLock<Drawable>>,
    ) {
        Self::remove_drawable_in(stores, id, Some(drawable));
    }

    fn remove_drawable_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        expected: Option<&Arc<RwLock<Drawable>>>,
    ) {
        let visuals = stores.client_visuals();
        let removed = {
            let mut map = visuals.drawables.lock();
            if expected.is_some_and(|expected| {
                !map.get(&id)
                    .and_then(|state| state.drawable.as_ref())
                    .is_some_and(|registered| Arc::ptr_eq(registered, expected))
            }) {
                return;
            }
            map.remove(&id)
        };
        let removed_drawable = removed
            .and_then(|state| state.drawable)
            .and_then(|drawable| drawable.read().ok().map(|guard| guard.get_object_id()));

        if let Some(object_id) = removed_drawable
            && object_id != INVALID_ID {
                visuals.model_draw_frames.lock().remove(&object_id);
            }

        let mut tree_map = visuals.terrain_trees.lock();
        let removed = tree_map.remove(&id).is_some();
        drop(tree_map);

        if removed {
            let hook = stores.terrain_tree_hook().lock().clone();
            if let Some(hook) = hook {
                hook(TerrainTreeEvent::Remove(id));
            }
        }
    }

    pub(crate) fn set_drawable_projectile_stream(
        &self,
        id: u32,
        lines: Vec<Vec<Coord3D>>,
        texture_name: AsciiString,
        width: Real,
        tile_factor: Real,
        scroll_rate: Real,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock();
        if let Some(state) = map.get_mut(&id) {
            state.projectile_stream = Some(ProjectileStreamState {
                lines,
                texture_name,
                width,
                tile_factor,
                scroll_rate,
            });
        }
    }

    /// Begin a new C++ `Drawable::draw()` bridge frame for one bound object.
    ///
    /// This clears the previous committed records before the hidden early-out
    /// in `Drawable::draw`, so stale model output cannot survive a hidden,
    /// stealth, or shroud-suppressed frame.
    pub(crate) fn begin_object_model_draw_frame(&self, object_id: ObjectID) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = None;
        frame.active = None;
        frame.committed.clear();
    }

    /// Start one actual DRAW-interface module invocation.  The outer drawable
    /// commits its active record only after that module has returned, allowing
    /// Truck/Police subclasses to refine their own base W3D result without
    /// overwriting an earlier module in the same frame.
    pub(crate) fn begin_active_object_model_draw(
        &self,
        object_id: ObjectID,
        source: ModelDrawSourceIdentity,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = Some(source);
        frame.active = None;
    }

    /// Replace the active result of the current draw-module invocation.
    /// Results without an enclosing `begin_active_object_model_draw` are
    /// discarded rather than creating an unbound, guessed association.
    pub(crate) fn set_active_object_model_draw(&self, object_id: ObjectID, model_draw: ModelDrawState) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock();
        let Some(frame) = frames.get_mut(&object_id) else {
            return;
        };
        if frame.active_source.is_some() {
            frame.active = Some(model_draw);
        }
    }

    /// Mutate only the active result of the current draw-module invocation.
    /// In particular, this never exposes previously committed module output to
    /// a wrapper whose base module did not publish a result.
    pub(crate) fn with_active_object_model_draw<R>(
        &self,
        object_id: ObjectID,
        func: impl FnOnce(&mut ModelDrawState) -> R,
    ) -> Option<R> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }

        let mut frames = visuals.model_draw_frames.lock();
        let frame = frames.get_mut(&object_id)?;
        frame.active.as_mut().map(func)
    }

    pub(crate) fn get_object_wheel_info(&self, object_id: ObjectID) -> Option<DrawWheelInfo> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }
        visuals.wheel_info.lock().get(&object_id).copied()
    }

    /// Commit the active output after its enclosing draw module completes.
    pub(crate) fn commit_active_object_model_draw(&self, object_id: ObjectID, logic_drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock();
        let Some(frame) = frames.get_mut(&object_id) else {
            return;
        };
        let source = frame.active_source.take();
        let active = frame.active.take();
        if let (Some(source), Some(mut active)) = (source, active) {
            active.source = source;
            active.logic_drawable_id = logic_drawable_id;
            frame.committed.push(active);
        }
    }

    /// Read the complete ordered W3D model output for a gameplay object.
    /// The client `DrawableID` map is intentionally not consulted here.
    pub(crate) fn object_model_draws(&self, object_id: ObjectID) -> Vec<ModelDrawState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return Vec::new();
        }

        visuals
            .model_draw_frames
            .lock()
            .get(&object_id)
            .map(|frame| frame.committed.clone())
            .unwrap_or_default()
    }

    /// Build the exact logic-side input record available to a W3D ghost
    /// snapshot provider for one object.
    ///
    /// This is intentionally a source bridge, not a final
    /// `W3DGhostSnapshotCapture`: the logic side has the current Drawable
    /// transform/geometry and committed W3DModelDraw records, but it does not
    /// own the cloned W3D render object (class, object color/scale, and
    /// per-sub-object transforms). A device adapter must materialize those
    /// fields before registering the final capture hook.
    pub fn object_w3d_ghost_snapshot_source(
        &self,
        object_id: ObjectID,
    ) -> Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource> {
        if object_id == INVALID_ID {
            return None;
        }

        let object = TheGameLogic::find_object_by_id(object_id)?;
        let (drawable, geometry, position, angle) = {
            let object_guard = object.read().ok()?;
            (
                object_guard.get_drawable()?,
                *object_guard.get_geometry_info(),
                *object_guard.get_position(),
                object_guard.get_orientation(),
            )
        };

        let drawable_guard = drawable.read().ok()?;
        let drawable_id = drawable_guard.get_drawable_id();
        let world_scale = drawable_guard.get_world_scale();
        let source = crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource {
            object_id,
            drawable_id,
            drawable_effectively_hidden: drawable_guard.is_drawable_effectively_hidden(),
            drawable_transform: crate::object::w3d_ghost_object::Matrix3x4::from_logic_matrix(
                drawable_guard.get_transform_matrix(),
            ),
            drawable_scale: [world_scale.x, world_scale.y, world_scale.z],
            model_draws: self.object_model_draws(object_id),
            geometry: crate::object::w3d_ghost_object::ParentGeometrySnapshot {
                geometry_type: crate::common::types::geometry_type_to_u32(
                    geometry.get_geometry_type(),
                ),
                is_small: geometry.get_is_small(),
                major_radius: geometry.get_major_radius(),
                minor_radius: geometry.get_minor_radius(),
                position: [position.x, position.y, position.z],
                angle,
            },
        };
        Some(source)
    }

    /// Remove all retained bridge state for an object that is being destroyed
    /// or rebound.  This is separate from `destroy_drawable`, because a
    /// DrawableID is not an ObjectID.
    pub(crate) fn clear_object_model_draws(&self, object_id: ObjectID) {
        Self::clear_object_model_draws_in(
            &crate::system::engine_stores::active_services(),
            object_id,
        );
    }

    pub(crate) fn clear_object_model_draws_in(
        stores: &crate::system::engine_stores::WorldServices,
        object_id: ObjectID,
    ) {
        let visuals = stores.client_visuals();
        if object_id != INVALID_ID {
            visuals.model_draw_frames.lock().remove(&object_id);
        }
    }

    pub(crate) fn find_drawable_by_id(&self, id: u32) -> Option<DrawableState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock();
        map.get(&id).cloned()
    }

    pub(crate) fn get_drawable_arc_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
    ) -> Option<Arc<RwLock<Drawable>>> {
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock();
        map.get(&id)
            .and_then(|state| state.drawable.as_ref().cloned())
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` reads `getDrawable()` current
    /// pose (`W3DTreeDraw.cpp:115-127`). Prefer a non-blocking drawable read so
    /// a caller already holding the drawable write lock (set_transform) can
    /// still fall back to the last bridged DRAWABLE_STATE pose.
    pub(crate) fn drawable_pose_for_tree(&self, id: u32) -> Option<(Coord3D, Real, Real)> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if id == INVALID_ID {
            return None;
        }
        let map = visuals.drawables.lock();
        let state = map.get(&id)?;
        if let Some(drawable) = state.drawable.as_ref()
            && let Ok(guard) = drawable.try_read() {
                let pos = guard.get_position();
                let transform = guard.get_transform_matrix();
                let (_, rotation, _) = transform.to_scale_rotation_translation();
                let (_, _, angle) = rotation.to_euler(glam::EulerRot::XYZ);
                let scale = guard.get_instance_scale();
                return Some((pos, angle, scale));
            }
        Some((state.position, state.orientation, 1.0))
    }

    #[cfg(test)]
    pub(crate) fn seed_drawable_pose_for_test(
        &self,
        id: u32,
        position: Coord3D,
        orientation: Real,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock();
        if let Some(state) = map.get_mut(&id) {
            state.position = position;
            state.orientation = orientation;
            return;
        }
        map.insert(
            id,
            DrawableState {
                template_name: "TestTree".to_string(),
                indicator_color: Color::default(),
                position,
                orientation,
                shroud_status_object_id: INVALID_ID,
                beam_start: None,
                beam_end: None,
                beam_width: None,
                laser_growth_frames: None,
                laser_growth_start_frame: None,
                projectile_stream: None,
                drawable: None,
                expiration_frame: None,
            },
        );
    }

    pub(crate) fn get_animation_metadata(&self, animation_name: &str) -> Option<crate::helpers::AnimationMetadata> {
        let hook = get_animation_metadata_hook()?;
        if animation_name.trim().is_empty() {
            return None;
        }
        hook(animation_name)
    }

    pub(crate) fn add_tree(
        &self,
        drawable_id: u32,
        location: &Coord3D,
        scale: Real,
        angle: Real,
        random_scale_amount: Real,
        module_data: &W3DTreeDrawModuleData,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if drawable_id == INVALID_ID {
            return;
        }

        let registration = TerrainTreeRegistration {
            drawable_id,
            location: *location,
            scale,
            angle,
            random_scale_amount,
            module_data: module_data.clone(),
        };

        let mut tree_map = visuals.terrain_trees.lock();
        tree_map.insert(drawable_id, registration.clone());
        drop(tree_map);

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Add(registration));
        }
    }

    pub(crate) fn remove_tree(&self, drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if drawable_id == INVALID_ID {
            return;
        }

        visuals.terrain_trees.lock().remove(&drawable_id);

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Remove(drawable_id));
        }
    }
}
