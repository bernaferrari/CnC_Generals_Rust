// Drawable state, camera view bridge, and TheGameClient
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

// Frozen draw records moved to `generals_presentation::draw` under hq-z1ahpj.1;
// re-exported so `gamelogic::helpers::X` keeps resolving for logic-side users.
pub use generals_presentation::draw::{
    BoneOverrideState, DrawWheelInfo, MeshUvOverrideState,
    RayEffectTemplateVisuals, SubObjectVisibilityState,
};
use generals_presentation::draw::{ModelDrawSourceIdentity, ModelDrawState};

#[derive(Clone, Debug)]
pub struct ProjectileStreamState {
    pub lines: Vec<Vec<Coord3D>>,
    pub texture_name: AsciiString,
    pub width: Real,
    pub tile_factor: Real,
    pub scroll_rate: Real,
}

#[derive(Clone, Debug)]
pub struct DrawableState {
    pub template_name: String,
    pub indicator_color: Color,
    pub position: Coord3D,
    pub orientation: Real,
    pub shroud_status_object_id: ObjectID,
    pub beam_start: Option<Coord3D>,
    pub beam_end: Option<Coord3D>,
    pub beam_width: Option<Real>,
    pub laser_growth_frames: Option<i32>,
    pub laser_growth_start_frame: Option<UnsignedInt>,
    pub projectile_stream: Option<ProjectileStreamState>,
    /// Registry-owned strong handle. This map is the authoritative owner of
    /// `Drawable`s (including objectless ones); `Object::drawable` holds a
    /// clone. Read live at render time by the presentation frame
    /// (`Main/src/presentation_frame/queries.rs`) and particle effects
    /// (`GameClient/src/effects/particle_system.rs`), so it cannot collapse
    /// into `Object`-owned state.
    pub drawable: Option<Arc<RwLock<Drawable>>>,
    pub expiration_frame: Option<UnsignedInt>,
}

fn laser_width_scalar(growth_frames: Option<i32>, growth_start: Option<UnsignedInt>) -> Real {
    let Some(frames) = growth_frames else {
        return 1.0;
    };
    if frames == 0 {
        return 1.0;
    }
    let start = growth_start.unwrap_or(0);
    let now = TheGameLogic::get_frame();
    let elapsed = now.saturating_sub(start) as Real;
    let span = frames.unsigned_abs() as Real;
    if span <= 0.0 {
        return 1.0;
    }
    if frames > 0 {
        (elapsed / span).clamp(0.0, 1.0)
    } else {
        (1.0 - (elapsed / span)).clamp(0.0, 1.0)
    }
}

/// Per-object bridge state for one logic drawable frame.
///
/// This is intentionally separate from `DRAWABLE_STATE`, which is keyed by a
/// GameClient `DrawableID`.  C++ keeps DrawableID and ObjectID distinct and
/// binds them by pointer; collapsing them made normal W3D output disappear or
/// attach to a different object whenever the two counters diverged.
#[derive(Default)]
pub(crate) struct ObjectModelDrawFrameState {
    active_source: Option<ModelDrawSourceIdentity>,
    active: Option<ModelDrawState>,
    committed: Vec<ModelDrawState>,
}

/// Persistent point light (C++ `W3DDynamicLight` used by police cars).
#[derive(Clone, Debug)]
pub struct ScenePointLight {
    pub id: u64,
    pub pos: [f32; 3],
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub far_start: f32,
    pub far_end: f32,
    pub enabled: bool,
    pub fade_remaining: u32,
}

#[derive(Clone, Copy, Debug)]
struct ScenePointLightFade {
    total: u32,
    ambient: [f32; 3],
    diffuse: [f32; 3],
    far_end: f32,
}

impl ScenePointLightFade {
    fn start(light: &mut ScenePointLight, frames: u32) -> Self {
        let total = frames.max(1);
        light.fade_remaining = total;
        Self {
            total,
            ambient: light.ambient,
            diffuse: light.diffuse,
            far_end: light.far_end,
        }
    }

    fn advance(&self, light: &mut ScenePointLight) -> bool {
        light.fade_remaining = light.fade_remaining.saturating_sub(1);
        if light.fade_remaining == 0 {
            // C++ disables and returns at zero before writing a zero-valued frame.
            light.enabled = false;
            return true;
        }

        let factor = light.fade_remaining as f32 / self.total as f32;
        light.ambient = self.ambient.map(|value| value * factor);
        light.diffuse = self.diffuse.map(|value| value * factor);
        light.far_end = (self.far_end * factor).max(light.far_start);
        false
    }
}

/// Frozen tactical-view inputs consumed by gameplay audio for one world.
///
/// C++ `AudioManager::update` reads `TheTacticalView` directly. The receiving
/// GameClient owns that view in Rust, so it publishes these plain values into
/// its admitted world; no view or client object crosses the gameplay boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObserverAudioViewState {
    pub tactical_view_position: [Real; 3],
    pub tactical_view_angle: Real,
    pub camera_position: [Real; 3],
}

/// Light value and its transient fade state share the point-light map's lock.
#[derive(Clone, Debug)]
pub(crate) struct ScenePointLightState {
    light: ScenePointLight,
    fade: Option<ScenePointLightFade>,
}

impl ScenePointLightState {
    fn begin_fade(&mut self, frames: u32) {
        // C++ W3DDynamicLight treats a zero decay-frame count as "never decays"
        // in On_Frame_Update. Do not turn that value into a one-frame removal.
        if frames == 0 {
            self.light.fade_remaining = 0;
            self.fade = None;
            return;
        }
        self.fade = Some(ScenePointLightFade::start(&mut self.light, frames));
    }

    fn update(
        &mut self,
        pos: [f32; 3],
        ambient: [f32; 3],
        diffuse: [f32; 3],
        far_start: f32,
        far_end: f32,
    ) {
        self.light.pos = pos;
        self.light.ambient = ambient;
        self.light.diffuse = diffuse;
        self.light.far_start = far_start;
        self.light.far_end = far_end;
        self.light.enabled = true;
        self.light.fade_remaining = 0;
        self.fade = None;
    }

    fn advance_fade(&mut self) -> bool {
        let Some(fade) = self.fade else {
            return false;
        };
        if fade.advance(&mut self.light) {
            self.fade = None;
            true
        } else {
            false
        }
    }
}

/// Presentation data associated with one GameLogic world. C++ stores its
/// Drawable list on GameClient and W3D lights in draw modules. These bridge
/// maps belong to the world bundle so a staged restore cannot mutate the
/// still-playable world or leak records into the next match.
pub(crate) struct ClientVisualState {
    pub(crate) drawables: Mutex<HashMap<u32, DrawableState>>,
    pub(crate) model_draw_frames: Mutex<HashMap<ObjectID, ObjectModelDrawFrameState>>,
    pub(crate) wheel_info: Mutex<HashMap<ObjectID, DrawWheelInfo>>,
    pub(crate) point_lights: Mutex<HashMap<u64, ScenePointLightState>>,
    pub(crate) next_point_light: std::sync::atomic::AtomicU64,
    pub(crate) terrain_trees: Mutex<HashMap<u32, TerrainTreeRegistration>>,
    pub(crate) weapon_recoils: Mutex<Vec<(ObjectID, f32, f32)>>,
    /// Latest logic-authored `Drawable::setReceivesDynamicLights` state by
    /// object for this world/session only. Unlike recoil impulses this is a
    /// backing-store state: it must remain available when presentation
    /// admission happens after the draw-module bind that published it.
    pub(crate) receives_dynamic_light_states: Mutex<HashMap<ObjectID, bool>>,
    /// Latest observer look-at target published by the receiving UI for this
    /// world/session only. `None` is the C++ no-target state.
    pub(crate) observer_look_at: Mutex<Option<i32>>,
    /// Script cameo-flash requests owned by this world until its bound ControlBar
    /// consumes them (C++ ScriptActions::doCameoFlash → ControlBar).
    pub(crate) cameo_flash_requests: Mutex<Vec<(String, i32)>>,
    /// Latest tactical-view audio pose published by the receiving client for
    /// this world/session only. `None` means no owning client has bound yet.
    pub(crate) observer_audio_view: Mutex<Option<ObserverAudioViewState>>,
    /// Presentation FX object poses for this world/session only.
    pub(crate) host_fx_poses: Mutex<HostFxPoseMap>,
    pub(crate) terrain_water_receiver: Mutex<Option<Arc<TerrainWaterReceiver>>>,
    pub(crate) terrain_visual_raw_height: parking_lot::Mutex<Option<fn(i32, i32, i32)>>,
    pub(crate) terrain_visual_lighting_changed: parking_lot::Mutex<Option<fn()>>,
    pub(crate) recalc_camera_constraints: std::sync::OnceLock<fn()>,
    pub(crate) terrain_visual_add_prop:
        parking_lot::Mutex<Option<fn(u32, [f32; 3], f32, f32, &str)>>,
    pub(crate) terrain_visual_pending_props: Mutex<Vec<(u32, [f32; 3], f32, f32, String)>>,
    /// Leftover `addWaterVelocity` impulses queued for this world only.
    pub(crate) water_velocity_impulses: Mutex<Vec<(Real, Real, Real, Real, UnsignedInt)>>,
    pub(crate) texture_aspect_hook: parking_lot::Mutex<Option<fn(&str) -> Option<Real>>>,
    pub(crate) preload_asset_hook: parking_lot::Mutex<Option<fn(&str)>>,
    pub(crate) receives_dynamic_lights_hook: parking_lot::Mutex<Option<fn(ObjectID, bool)>>,
    /// Type-erased receiving-client legacy tracer/ray owner. GameLogic cannot
    /// name the GameClient concrete type; installation and downcasting both
    /// happen in GameClient, scoped to this world rather than the process.
    pub(crate) legacy_tracer_ray_owner: Mutex<Option<Arc<dyn std::any::Any + Send + Sync>>>,
    /// Type-erased per-world bridge FX pending queue (light pulses and particle
    /// system spawns emitted through `FXListManagerInterface`).
    pub(crate) bridge_fx_pending: Mutex<Option<Arc<dyn std::any::Any + Send + Sync>>>,
}

impl Default for ClientVisualState {
    fn default() -> Self {
        Self {
            drawables: Mutex::new(HashMap::new()),
            model_draw_frames: Mutex::new(HashMap::new()),
            wheel_info: Mutex::new(HashMap::new()),
            point_lights: Mutex::new(HashMap::new()),
            next_point_light: std::sync::atomic::AtomicU64::new(1),
            terrain_trees: Mutex::new(HashMap::new()),
            weapon_recoils: Mutex::new(Vec::new()),
            receives_dynamic_light_states: Mutex::new(HashMap::new()),
            observer_look_at: Mutex::new(None),
            cameo_flash_requests: Mutex::new(Vec::new()),
            observer_audio_view: Mutex::new(None),
            host_fx_poses: Mutex::new(HostFxPoseMap::default()),
            terrain_water_receiver: Mutex::new(None),
            terrain_visual_raw_height: parking_lot::Mutex::new(None),
            terrain_visual_lighting_changed: parking_lot::Mutex::new(None),
            recalc_camera_constraints: std::sync::OnceLock::new(),
            terrain_visual_add_prop: parking_lot::Mutex::new(None),
            terrain_visual_pending_props: Mutex::new(Vec::new()),
            water_velocity_impulses: Mutex::new(Vec::new()),
            texture_aspect_hook: parking_lot::Mutex::new(None),
            preload_asset_hook: parking_lot::Mutex::new(None),
            receives_dynamic_lights_hook: parking_lot::Mutex::new(None),
            legacy_tracer_ray_owner: Mutex::new(None),
            bridge_fx_pending: Mutex::new(None),
        }
    }
}

pub fn bridge_fx_pending_in(
    world: &Arc<crate::system::engine_stores::WorldServices>,
) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
    world
        .client_visuals()
        .bridge_fx_pending
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

pub fn get_or_init_bridge_fx_pending_in<T: Default + Send + Sync + 'static>(
    world: &Arc<crate::system::engine_stores::WorldServices>,
) -> Arc<T> {
    let mut slot = world
        .client_visuals()
        .bridge_fx_pending
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(existing) = slot.as_ref().and_then(|v| v.clone().downcast::<T>().ok()) {
        return existing;
    }
    let created = Arc::new(T::default());
    *slot = Some(Arc::clone(&created) as Arc<dyn std::any::Any + Send + Sync>);
    created
}

pub fn install_legacy_tracer_ray_owner_in(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    owner: Arc<dyn std::any::Any + Send + Sync>,
) {
    *world
        .client_visuals()
        .legacy_tracer_ray_owner
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(owner);
}

pub fn legacy_tracer_ray_owner_in(
    world: &Arc<crate::system::engine_stores::WorldServices>,
) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
    world
        .client_visuals()
        .legacy_tracer_ray_owner
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}
