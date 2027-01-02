/// A completed logical water grid for map admission or a running simulation.
pub(crate) enum TerrainWaterUpdate<'a> {
    Map(&'a generals_sim::terrain::WaterGridState),
    Simulation(&'a generals_sim::terrain::WaterGridState),
}

pub(crate) type TerrainWaterReceiver = dyn Fn(TerrainWaterUpdate<'_>) + Send + Sync;

/// Narrow HLOD live-child capture/store access pinned to one admitted logic world.
///
/// The port carries only frozen child records and primitive capture inputs. It
/// never lends the renderer, `Object`, `Drawable`, or `WorldServices` across
/// the boundary.
#[derive(Clone)]
pub(crate) struct ClientHlodLiveChildPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientHlodLiveChildPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub(crate) fn try_capture(
        &self,
        request: &crate::object::draw::w3d_model_draw::HlodLiveChildCaptureRequest<'_>,
    ) -> Option<Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>> {
        crate::object::draw::w3d_model_draw::try_capture_hlod_live_child_states_in(
            &self.stores,
            request,
        )
    }

    pub(crate) fn publish(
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

    pub(crate) fn peek(
        &self,
        object_id: ObjectID,
    ) -> Option<Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>> {
        crate::object::draw::w3d_model_draw::peek_hlod_live_child_states_in(&self.stores, object_id)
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
pub(crate) struct ClientVisualHookPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientVisualHookPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    fn terrain_decal_client(
        &self,
    ) -> Option<Arc<dyn generals_presentation::draw::TerrainDecalClient>> {
        self.stores.terrain_decal_client().lock().clone()
    }

    fn terrain_track_client(
        &self,
    ) -> Option<Arc<dyn generals_presentation::draw::TerrainTrackClient>> {
        self.stores.terrain_track_client().lock().clone()
    }

    pub(crate) fn set_terrain_decal(&self, desc: &generals_presentation::draw::TerrainDecalDesc) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_decal(desc);
        }
    }

    pub(crate) fn release_terrain_decal(&self, object_id: ObjectID) {
        if let Some(client) = self.terrain_decal_client() {
            client.release(object_id);
        }
    }

    pub(crate) fn release_unit_shadow(&self, object_id: ObjectID) {
        if let Some(client) = self.terrain_decal_client() {
            client.release_unit_shadow(object_id);
        }
    }

    pub(crate) fn add_unit_shadow(&self, desc: &generals_presentation::draw::TerrainDecalDesc) {
        if let Some(client) = self.terrain_decal_client() {
            client.add_unit_shadow(desc);
        }
    }

    pub(crate) fn set_terrain_decal_size(&self, object_id: ObjectID, x: Real, y: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_size(object_id, x, y);
        }
    }

    pub(crate) fn set_terrain_decal_opacity(&self, object_id: ObjectID, opacity: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_opacity(object_id, opacity);
        }
    }

    pub(crate) fn set_terrain_decal_pose(&self, object_id: ObjectID, position: Coord3D, angle: Real) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_pose(object_id, position, angle);
        }
    }

    /// C++ `W3DProjectedShadow.cpp:782, 819-822`:
    /// `BRIDGE_OFFSET_FACTOR + TheTerrainLogic->getLayerHeight(pos.X, pos.Y, objectLayer)`
    /// when the owning object is not on `LAYER_GROUND`.
    pub(crate) fn projected_decal_layer_height(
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

    pub(crate) fn set_terrain_decal_shrouded(&self, object_id: ObjectID, shrouded: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_shrouded(object_id, shrouded);
        }
    }

    pub(crate) fn set_terrain_shadow_enabled(&self, object_id: ObjectID, enabled: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_shadow_enabled(object_id, enabled);
        }
    }

    pub(crate) fn set_terrain_blob_render(&self, object_id: ObjectID, enabled: bool) {
        if let Some(client) = self.terrain_decal_client() {
            client.set_blob_render(object_id, enabled);
        }
    }

    pub(crate) fn bind_terrain_track(
        &self,
        object_id: ObjectID,
        width: Real,
        texture: &str,
    ) -> Option<u32> {
        self.terrain_track_client()
            .and_then(|client| client.bind_track(object_id, width, texture))
    }

    pub(crate) fn unbind_terrain_track(&self, handle: u32) {
        if let Some(client) = self.terrain_track_client() {
            client.unbind_track(handle);
        }
    }

    pub(crate) fn preload_draw_asset(&self, name: &str) {
        if name.is_empty() {
            return;
        }
        let hook = self
            .stores
            .client_visuals()
            .hooks
            .lock()
            .preload_asset_hook;
        if let Some(hook) = hook {
            hook(name);
        }
    }

    pub(crate) fn lookup_pristine_bone(
        &self,
        model: &str,
        scale: Real,
        frame: i32,
        bone_name: &str,
    ) -> Option<(i32, Matrix3D)> {
        let hook = self.stores.pristine_bone_lookup_hook()?;
        hook(model, scale, frame, bone_name)
    }

    pub(crate) fn lookup_sub_object_names(&self, model: &str) -> Vec<String> {
        let Some(hook) = self.stores.sub_object_name_hook() else {
            return Vec::new();
        };
        hook(model)
    }

    pub(crate) fn lookup_model_obj_bounds(&self, model: &str) -> Option<([f32; 3], [f32; 3])> {
        let hook = self.stores.model_obj_bounds_hook()?;
        hook(model)
    }
}

/// A captured world for presentation reads and save/load handoff. Constructing
/// this handle never publishes a world; the caller chooses its owner explicitly.
#[derive(Clone)]
pub(crate) struct ClientVisualHandle {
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
}

impl ClientVisualHandle {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Narrow visual-hook invocation input pinned to the captured world.
    pub(crate) fn visual_hook_port(&self) -> ClientVisualHookPort {
        ClientVisualHookPort::new(Arc::clone(&self.stores))
    }

    /// Narrow HLOD live-child capture/store input pinned to the captured world.
    pub(crate) fn hlod_live_child_port(&self) -> ClientHlodLiveChildPort {
        ClientHlodLiveChildPort::new(Arc::clone(&self.stores))
    }
}


pub(crate) fn create_scene_point_light() -> u64 {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    let id = visuals
        .next_point_light
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut lights = visuals.point_lights.lock();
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
        },
    );
    id
}

pub(crate) fn update_scene_point_light(
    id: u64,
    pos: [f32; 3],
    ambient: [f32; 3],
    diffuse: [f32; 3],
    far_start: f32,
    far_end: f32,
) {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    let mut lights = visuals.point_lights.lock();
    if let Some(light) = lights.get_mut(&id) {
        light.update(pos, ambient, diffuse, far_start, far_end);
    }
}

pub(crate) fn fade_scene_point_light(id: u64, frames: u32) {
    let stores = crate::system::engine_stores::active_services();
    let visuals = stores.client_visuals();
    let mut lights = visuals.point_lights.lock();
    if let Some(light) = lights.get_mut(&id) {
        light.begin_fade(frames);
    }
}

