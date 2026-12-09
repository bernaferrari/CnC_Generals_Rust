/// A completed logical water grid for map admission or a running simulation.
pub enum TerrainWaterUpdate<'a> {
    Map(&'a generals_sim::terrain::WaterGridState),
    Simulation(&'a generals_sim::terrain::WaterGridState),
}

pub type TerrainWaterReceiver = dyn Fn(TerrainWaterUpdate<'_>) + Send + Sync;

/// Narrow HLOD live-child capture/store access pinned to one admitted logic world.
///
/// The port carries only frozen child records and primitive capture inputs. It
/// never lends the renderer, `Object`, `Drawable`, or `WorldServices` across
/// the boundary.
#[derive(Clone)]
pub struct ClientHlodLiveChildPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientHlodLiveChildPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn try_capture(
        &self,
        request: &crate::object::draw::w3d_model_draw::HlodLiveChildCaptureRequest<'_>,
    ) -> Option<Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>> {
        crate::object::draw::w3d_model_draw::try_capture_hlod_live_child_states_in(
            &self.stores,
            request,
        )
    }

    pub fn publish(
        &self,
        object_id: ObjectID,
        states: Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>,
    ) {
        crate::object::draw::w3d_model_draw::publish_hlod_live_child_states_in(
            &self.stores,
            object_id,
            states,
        );
    }

    pub fn peek(
        &self,
        object_id: ObjectID,
    ) -> Option<Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>> {
        crate::object::draw::w3d_model_draw::peek_hlod_live_child_states_in(&self.stores, object_id)
    }

    pub fn take(
        &self,
        object_id: ObjectID,
    ) -> Option<Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>> {
        crate::object::draw::w3d_model_draw::take_hlod_live_child_states_in(&self.stores, object_id)
    }
}

/// Narrow client visual hook access pinned to one admitted logic world.
///
/// Every method invokes the receiving world's installed hook with plain value
/// inputs and returns plain value results. The port never lends a `Drawable`,
/// `Object`, roster, or the backing `WorldServices` across the client boundary;
/// ownerless callers are responsible for choosing their documented active
/// compatibility world before constructing this port.
#[derive(Clone)]
pub struct ClientVisualHookPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientVisualHookPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    fn terrain_decal_client(
        &self,
    ) -> Option<Arc<dyn generals_presentation::draw::TerrainDecalClient>> {
        self.stores
            .terrain_decal_client()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn terrain_track_client(
        &self,
    ) -> Option<Arc<dyn generals_presentation::draw::TerrainTrackClient>> {
        self.stores
            .terrain_track_client()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set_terrain_decal(&self, desc: &generals_presentation::draw::TerrainDecalDesc) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_decal(desc);
        }
    }

    pub fn release_terrain_decal(&self, object_id: ObjectID) {
        if let Some(client) = self.terrain_decal_client() {
            client.release(object_id);
        }
    }

    pub fn release_unit_shadow(&self, object_id: ObjectID) {
        if let Some(client) = self.terrain_decal_client() {
            client.release_unit_shadow(object_id);
        }
    }

    pub fn add_unit_shadow(&self, desc: &generals_presentation::draw::TerrainDecalDesc) {
        if let Some(client) = self.terrain_decal_client() {
            client.add_unit_shadow(desc);
        }
    }

    pub fn set_terrain_decal_size(&self, object_id: ObjectID, x: Real, y: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_size(object_id, x, y);
        }
    }

    pub fn set_terrain_decal_opacity(&self, object_id: ObjectID, opacity: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_opacity(object_id, opacity);
        }
    }

    pub fn set_terrain_decal_pose(&self, object_id: ObjectID, position: Coord3D, angle: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_pose(object_id, position, angle);
        }
    }

    pub fn set_terrain_decal_layer_height(
        &self,
        object_id: ObjectID,
        layer_height: Option<Real>,
    ) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_layer_height(object_id, layer_height);
        }
    }

    /// C++ `W3DProjectedShadow.cpp:782, 819-822`:
    /// `BRIDGE_OFFSET_FACTOR + TheTerrainLogic->getLayerHeight(pos.X, pos.Y, objectLayer)`
    /// when the owning object is not on `LAYER_GROUND`.
    pub fn projected_decal_layer_height(
        &self,
        x: Real,
        y: Real,
        layer: crate::common::PathfindLayerEnum,
    ) -> Option<Real> {
        if layer == crate::common::PathfindLayerEnum::Ground {
            return None;
        }
        const BRIDGE_OFFSET_FACTOR: Real = 1.5;
        let terrain = self.stores.terrain().read().ok()?;
        let height =
            crate::helpers::TheTerrainLogic::get_layer_height_in(&terrain, x, y, layer);
        Some(BRIDGE_OFFSET_FACTOR + height)
    }

    pub fn set_terrain_decal_shrouded(&self, object_id: ObjectID, shrouded: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_shrouded(object_id, shrouded);
        }
    }

    pub fn set_terrain_shadow_enabled(&self, object_id: ObjectID, enabled: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_shadow_enabled(object_id, enabled);
        }
    }

    pub fn set_terrain_blob_render(&self, object_id: ObjectID, enabled: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_blob_render(object_id, enabled);
        }
    }

    pub fn bind_terrain_track(
        &self,
        object_id: ObjectID,
        width: Real,
        texture: &str,
    ) -> Option<u32> {
        self.terrain_track_client()
            .and_then(|client| client.bind_track(object_id, width, texture))
    }

    pub fn unbind_terrain_track(&self, handle: u32) {
        if let Some(client) = self.terrain_track_client() {
            client.unbind_track(handle);
        }
    }

    pub fn add_terrain_track_edge(&self, handle: u32, x: Real, y: Real, sync_time: u32) {
        if let Some(client) = self.terrain_track_client() {
            client.add_edge(handle, x, y, sync_time);
        }
    }

    pub fn add_terrain_track_cap(&self, handle: u32, x: Real, y: Real, sync_time: u32) {
        if let Some(client) = self.terrain_track_client() {
            client.add_cap(handle, x, y, sync_time);
        }
    }

    pub fn set_terrain_track_airborne(&self, handle: u32) {
        if let Some(client) = self.terrain_track_client() {
            client.set_airborne(handle);
        }
    }

    pub fn texture_aspect_ratio(&self, texture_name: &str) -> Option<Real> {
        (*self
            .stores
            .client_visuals()
            .texture_aspect_hook
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
        .and_then(|hook| hook(texture_name))
    }

    pub fn preload_draw_asset(&self, name: &str) {
        if name.is_empty() {
            return;
        }
        if let Some(hook) = *self
            .stores
            .client_visuals()
            .preload_asset_hook
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
        {
            hook(name);
        }
    }

    pub fn set_receives_dynamic_lights(&self, object_id: ObjectID, receives: bool) {
        // C++ writes a persistent Drawable property, not a one-shot impulse.
        // Publish the exact-world desired state before the legacy observer hook
        // so the receiving GameClient can apply it even when no hook is installed.
        self.stores
            .client_visuals()
            .receives_dynamic_light_states
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(object_id, receives);
        if let Some(hook) = *self
            .stores
            .client_visuals()
            .receives_dynamic_lights_hook
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
        {
            hook(object_id, receives);
        }
    }

    pub fn lookup_pristine_bone(
        &self,
        model: &str,
        scale: Real,
        frame: i32,
        bone_name: &str,
    ) -> Option<(i32, Matrix3D)> {
        let guard = self.stores.pristine_bone_lookup_hook().read().ok()?;
        guard.as_ref()?(model, scale, frame, bone_name)
    }

    pub fn lookup_sub_object_names(&self, model: &str) -> Vec<String> {
        let Ok(guard) = self.stores.sub_object_name_hook().read() else {
            return Vec::new();
        };
        let Some(hook) = guard.as_ref() else {
            return Vec::new();
        };
        hook(model)
    }

    pub fn lookup_model_obj_bounds(&self, model: &str) -> Option<([f32; 3], [f32; 3])> {
        let guard = self.stores.model_obj_bounds_hook().read().ok()?;
        guard.as_ref()?(model)
    }
}

/// A captured world for presentation reads and save/load handoff. Constructing
/// this handle never publishes a world; the caller chooses its owner explicitly.
#[derive(Clone)]
pub struct ClientVisualHandle {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

/// A drawable's link to its visual world. The world may own the drawable
/// through `ClientVisualState::drawables`, so this link must be weak.
#[derive(Clone)]
pub(crate) struct DrawableVisualOwner {
    stores: std::sync::Weak<crate::system::engine_stores::WorldServices>,
}

impl std::fmt::Debug for DrawableVisualOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DrawableVisualOwner(..)")
    }
}

impl DrawableVisualOwner {
    pub(crate) fn world_services(
        &self,
    ) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        self.stores.upgrade()
    }

    /// Visual hooks in exactly this Drawable's bound world. An expired weak
    /// owner yields no hooks; it never falls back to whichever world is active.
    pub(crate) fn visual_hook_port(&self) -> Option<ClientVisualHookPort> {
        self.world_services()
            .map(|stores| ClientVisualHandle::new(stores).visual_hook_port())
    }

    /// HLOD live-child access in exactly this Drawable's bound world. An
    /// expired weak owner yields no port; it never falls back to whichever
    /// world is active.
    pub(crate) fn hlod_live_child_port(&self) -> Option<ClientHlodLiveChildPort> {
        self.world_services()
            .map(|stores| ClientVisualHandle::new(stores).hlod_live_child_port())
    }

    pub(crate) fn note_weapon_recoil(&self, object_id: ObjectID, amount: f32, aim_angle: f32) {
        if let Some(stores) = self.stores.upgrade() {
            ClientVisualHandle::new(stores).note_weapon_recoil(object_id, amount, aim_angle);
        }
    }
}

impl ClientVisualHandle {
    pub fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn set_terrain_water_receiver(&self, receiver: Arc<TerrainWaterReceiver>) {
        *self
            .stores
            .client_visuals()
            .terrain_water_receiver
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(receiver);
    }

    /// World admitted to this client, shared by input and presentation.
    pub fn world_services(&self) -> &Arc<crate::system::engine_stores::WorldServices> {
        &self.stores
    }

    /// Visibility queries pinned to the captured world.
    pub fn shroud_visibility(&self) -> generals_sim::shroud::ShroudVisibility {
        self.stores.shroud_visibility()
    }

    /// Narrow shroud mutations pinned to the captured world.
    pub fn shroud_control(&self) -> generals_sim::shroud::ShroudControl {
        self.stores.shroud_control()
    }

    /// Narrow pause/object-enumeration input pinned to the captured world.
    pub fn object_draw_port(&self) -> ClientObjectDrawPort {
        ClientObjectDrawPort::new(Arc::clone(&self.stores))
    }

    /// Narrow visual-hook invocation input pinned to the captured world.
    pub fn visual_hook_port(&self) -> ClientVisualHookPort {
        ClientVisualHookPort::new(Arc::clone(&self.stores))
    }

    /// Narrow HLOD live-child capture/store input pinned to the captured world.
    pub fn hlod_live_child_port(&self) -> ClientHlodLiveChildPort {
        ClientHlodLiveChildPort::new(Arc::clone(&self.stores))
    }

    /// Narrow object-form FX resolution input pinned to the captured world.
    pub fn object_fx_port(&self) -> ClientObjectFxPort {
        ClientObjectFxPort::new(Arc::clone(&self.stores))
    }

    /// Narrow command ingress input pinned to the captured world.
    pub fn command_ingress_port(&self) -> ClientCommandIngressPort {
        ClientCommandIngressPort::new(Arc::clone(&self.stores))
    }

    /// Narrow build-placement object/template resolution pinned to the captured world.
    pub fn placement_port(&self) -> ClientPlacementPort {
        ClientPlacementPort::new(Arc::clone(&self.stores))
    }

    /// Narrow radius-cursor lookup input pinned to the captured world.
    pub fn radius_cursor_port(&self) -> ClientRadiusCursorPort {
        ClientRadiusCursorPort::new(Arc::clone(&self.stores))
    }

    /// Narrow control-bar local-player/roster input pinned to the captured world.
    pub fn control_bar_roster_port(&self) -> ClientControlBarRosterPort {
        ClientControlBarRosterPort::new(Arc::clone(&self.stores))
    }

    /// Narrow selection-state operations pinned to the captured world.
    pub fn selection_port(&self) -> ClientSelectionPort {
        ClientSelectionPort::new(Arc::clone(&self.stores))
    }

    /// Narrow script-action facts/effects pinned to the captured world.
    pub fn script_action_port(&self) -> ClientScriptActionPort {
        ClientScriptActionPort::new(Arc::clone(&self.stores))
    }

    /// Narrow local/observer player status input pinned to the captured world.
    pub fn player_status_port(&self) -> ClientPlayerStatusPort {
        ClientPlayerStatusPort::new(Arc::clone(self.stores.players()))
    }

    /// Narrow observer-target input pinned to the captured world.
    pub fn observer_target_port(&self) -> ClientObserverTargetPort {
        ClientObserverTargetPort::new(Arc::clone(&self.stores))
    }

    /// Narrow observer audio view input pinned to the captured world.
    pub fn observer_audio_view_port(&self) -> ClientObserverAudioViewPort {
        ClientObserverAudioViewPort::new(Arc::clone(&self.stores))
    }

    pub(crate) fn downgrade(&self) -> DrawableVisualOwner {
        DrawableVisualOwner {
            stores: Arc::downgrade(&self.stores),
        }
    }

    pub(crate) fn note_weapon_recoil(&self, object_id: ObjectID, amount: f32, aim_angle: f32) {
        if amount == 0.0 {
            return;
        }
        self.stores
            .client_visuals()
            .weapon_recoils
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((object_id, amount, aim_angle));
    }

    pub fn snapshot_objectless_drawables(&self) -> Vec<(u32, DrawableState)> {
        let Ok(map) = self.stores.client_visuals().drawables.lock() else {
            return Vec::new();
        };
        let mut entries: Vec<(u32, DrawableState)> = map
            .iter()
            .filter_map(|(id, state)| {
                let bound = state
                    .drawable
                    .as_ref()
                    .and_then(|drawable| drawable.read().ok())
                    .map(|guard| guard.get_object_id())
                    .unwrap_or(INVALID_ID);
                if bound != INVALID_ID && bound != 0 {
                    return None;
                }
                Some((*id, state.clone()))
            })
            .collect();
        entries.sort_by_key(|(id, _)| *id);
        entries
    }

    /// Destroy only objectless drawables in the captured world, in the same
    /// per-ID order as the existing GameClient Xfer bridge.
    pub fn clear_objectless_drawables(&self) {
        let ids: Vec<u32> = self
            .snapshot_objectless_drawables()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        // DrawModule teardown can still use the legacy client façade (for
        // example police lights). Keep that synchronous callback pinned to
        // this owner until those modules carry their own visual handle.
        crate::system::engine_stores::with_world_services(&self.stores, || {
            for id in ids {
                TheGameClient::destroy_drawable_in(&self.stores, id);
            }
        });
    }

    /// Recreate authored DrawModules in the captured world. Module transform
    /// callbacks still resolve some legacy state through TheGameClient, so
    /// scope only this synchronous operation to the captured owner.
    pub fn restore_objectless_drawable(&self, saved_id: u32, state: &DrawableState) {
        crate::system::engine_stores::with_world_services(&self.stores, || {
            TheGameClient::restore_objectless_drawable_in(&self.stores, saved_id, state);
        });
    }

    pub fn take_weapon_recoils(&self) -> Vec<(ObjectID, f32, f32)> {
        std::mem::take(
            &mut *self
                .stores
                .client_visuals()
                .weapon_recoils
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    /// Frozen latest dynamic-light states in exactly this world. The map is
    /// snapshotted rather than drained because the value is persistent Drawable
    /// state in C++ and may need to be applied to a later replacement Drawable.
    pub fn snapshot_receives_dynamic_light_states(&self) -> Vec<(ObjectID, bool)> {
        let mut states: Vec<(ObjectID, bool)> = self
            .stores
            .client_visuals()
            .receives_dynamic_light_states
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|(object_id, receives)| (*object_id, *receives))
            .collect();
        states.sort_by_key(|(object_id, _)| *object_id);
        states
    }

    /// Clear the presentation bridge for this world after its GameClient
    /// drawables have been destroyed. Save/load can stage another world in
    /// the active slot, so reset must use the owner captured by the engine.
    pub fn clear_visual_state_for_reset(&self) {
        let visuals = self.stores.client_visuals();
        let drawables =
            std::mem::take(&mut *visuals.drawables.lock().unwrap_or_else(|p| p.into_inner()));
        visuals
            .model_draw_frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        visuals
            .wheel_info
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        visuals
            .point_lights
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        visuals
            .next_point_light
            .store(1, std::sync::atomic::Ordering::Relaxed);
        visuals
            .terrain_trees
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        visuals
            .weapon_recoils
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        visuals
            .receives_dynamic_light_states
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        *visuals
            .observer_look_at
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        *visuals
            .observer_audio_view
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        drop(drawables);
    }
}

pub fn create_scene_point_light() -> u64 {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    let id = visuals
        .next_point_light
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut lights) = visuals.point_lights.lock() {
        lights.insert(
            id,
            ScenePointLightState {
                light: ScenePointLight {
                    id,
                    pos: [0.0; 3],
                    ambient: [0.0; 3],
                    diffuse: [0.0; 3],
                    far_start: 5.0,
                    far_end: 15.0,
                    enabled: true,
                    fade_remaining: 0,
                },
                fade: None,
            },
        );
    }
    id
}

pub fn update_scene_point_light(
    id: u64,
    pos: [f32; 3],
    ambient: [f32; 3],
    diffuse: [f32; 3],
    far_start: f32,
    far_end: f32,
) {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    if let Ok(mut lights) = visuals.point_lights.lock() {
        if let Some(light) = lights.get_mut(&id) {
            light.update(pos, ambient, diffuse, far_start, far_end);
        }
    }
}

pub fn fade_scene_point_light(id: u64, frames: u32) {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    if let Ok(mut lights) = visuals.point_lights.lock() {
        if let Some(light) = lights.get_mut(&id) {
            light.begin_fade(frames);
        }
    }
}

pub fn tick_scene_point_lights() {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    if let Ok(mut lights) = visuals.point_lights.lock() {
        let mut dead = Vec::new();
        for (&id, light) in lights.iter_mut() {
            if light.advance_fade() {
                dead.push(id);
            }
        }
        for id in dead {
            lights.remove(&id);
        }
    }
}

pub fn scene_point_lights() -> Vec<ScenePointLight> {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    visuals
        .point_lights
        .lock()
        .map(|lights| {
            lights
                .values()
                .filter(|state| state.light.enabled)
                .map(|state| state.light.clone())
                .collect()
        })
        .unwrap_or_default()
}
