// Drawable state, camera view bridge, and TheGameClient
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

// Frozen draw records moved to `generals_presentation::draw` under hq-z1ahpj.1;
// re-exported so `gamelogic::helpers::X` keeps resolving for logic-side users.
pub use generals_presentation::draw::{
    BoneOverrideState, DrawWheelInfo, MeshUvOverrideState, ModelDrawWeaponBoneBindings,
    RayEffectTemplateVisuals, SubObjectVisibilityState,
};

#[derive(Clone, Debug)]
pub struct ProjectileStreamState {
    pub lines: Vec<Vec<Coord3D>>,
    pub texture_name: AsciiString,
    pub width: Real,
    pub tile_factor: Real,
    pub scroll_rate: Real,
}

/// Stable identity for one actual DrawModule invocation in a logic drawable
/// frame.  This deliberately uses the runtime draw-module ordinal instead of
/// Rust's internal `ActiveModelState` index: C++ `Drawable::draw()` dispatches
/// its compacted `DrawModule**` list in that order, while a condition/transition
/// vector index is an implementation detail and is not a portable draw-state
/// identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelDrawSourceIdentity {
    pub runtime_draw_ordinal: u32,
    pub module_name: String,
    pub module_tag: String,
    pub module_tag_name_key: NameKeyType,
}

/// Per-frame model draw data written by W3DModelDraw::do_draw_module().
/// Read by the GameClient device layer to produce `render_bridge::DrawSubmission`.
#[derive(Clone, Debug)]
pub struct ModelDrawState {
    /// Filled only when the enclosing `Drawable::draw()` commits this active
    /// module result.  A module cannot mutate a result committed by a previous
    /// draw module in the same frame.
    pub source: ModelDrawSourceIdentity,
    /// The GameLogic drawable ID is diagnostic only.  It is intentionally not
    /// used as an object association key by the GameClient or Main renderer.
    pub logic_drawable_id: u32,
    pub model_name: String,
    pub world_transform: Matrix3D,
    /// Exact `RenderObjClass::Set_ObjectScale` input captured at the
    /// W3DModelDraw commit boundary.  `None` means the owning Drawable was not
    /// available; consumers must not substitute the usual scale of `1.0`.
    pub render_object_scale: Option<Real>,
    /// Exact `RenderObjClass::Set_ObjectColor` value captured at the
    /// W3DModelDraw commit boundary.  This is optional so source records made
    /// by non-W3D producers cannot accidentally acquire a guessed color.
    pub render_object_color: Option<u32>,
    /// Raw ModelConditionFlags bits (u128); client maps to RenderConditionFlags.
    pub condition_flags_bits: u128,
    pub bone_overrides: Vec<BoneOverrideState>,
    pub animation_name: Option<String>,
    /// 0.0–1.0 fraction through the current animation cycle.
    pub animation_time: f32,
    /// Matches AnimMode discriminant (0=Manual … 5=OnceBackwards).
    pub animation_mode: i32,
    pub mesh_uv_overrides: Vec<MeshUvOverrideState>,
    pub sub_object_visibility: Vec<SubObjectVisibilityState>,
    pub weapon_bone_bindings: ModelDrawWeaponBoneBindings,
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
    /// Latest tactical-view audio pose published by the receiving client for
    /// this world/session only. `None` means no owning client has bound yet.
    pub(crate) observer_audio_view: Mutex<Option<ObserverAudioViewState>>,
    /// Presentation FX object poses for this world/session only.
    pub(crate) host_fx_poses: Mutex<HostFxPoseMap>,
    /// GameClient terrain-water callbacks for this world/session only.
    pub(crate) water_hooks: Mutex<crate::terrain_water::VisualWaterHooks>,
    pub(crate) terrain_visual_raw_height: Mutex<Option<fn(i32, i32, i32)>>,
    pub(crate) terrain_visual_lighting_changed: Mutex<Option<fn()>>,
    pub(crate) recalc_camera_constraints: std::sync::OnceLock<fn()>,
    pub(crate) terrain_visual_add_prop: Mutex<Option<fn(u32, [f32; 3], f32, f32, &str)>>,
    pub(crate) terrain_visual_pending_props: Mutex<Vec<(u32, [f32; 3], f32, f32, String)>>,
    /// Leftover `addWaterVelocity` impulses queued for this world only.
    pub(crate) water_velocity_impulses: Mutex<Vec<(Real, Real, Real, Real, UnsignedInt)>>,
    pub(crate) texture_aspect_hook: Mutex<Option<fn(&str) -> Option<Real>>>,
    pub(crate) preload_asset_hook: Mutex<Option<fn(&str)>>,
    pub(crate) receives_dynamic_lights_hook: Mutex<Option<fn(ObjectID, bool)>>,
    /// Type-erased receiving-client legacy tracer/ray owner. GameLogic cannot
    /// name the GameClient concrete type; installation and downcasting both
    /// happen in GameClient, scoped to this world rather than the process.
    pub(crate) legacy_tracer_ray_owner: Mutex<Option<Arc<dyn std::any::Any + Send + Sync>>>,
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
            observer_audio_view: Mutex::new(None),
            host_fx_poses: Mutex::new(HostFxPoseMap::default()),
            water_hooks: Mutex::new(crate::terrain_water::VisualWaterHooks::default()),
            terrain_visual_raw_height: Mutex::new(None),
            terrain_visual_lighting_changed: Mutex::new(None),
            recalc_camera_constraints: std::sync::OnceLock::new(),
            terrain_visual_add_prop: Mutex::new(None),
            terrain_visual_pending_props: Mutex::new(Vec::new()),
            water_velocity_impulses: Mutex::new(Vec::new()),
            texture_aspect_hook: Mutex::new(None),
            preload_asset_hook: Mutex::new(None),
            receives_dynamic_lights_hook: Mutex::new(None),
            legacy_tracer_ray_owner: Mutex::new(None),
        }
    }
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

/// Narrow object/time input exposed to GameClient for one admitted logic world.
///
/// This deliberately hides `ObjectRegistry`, `Object`, and the script-engine
/// slot: callers receive only the pause/freeze bits and drawable handles needed
/// by the W3D display update. Enumeration preserves the legacy schedule
/// contract exactly: the registry's
/// object-ID-sorted object order is retained, objects whose read lock or
/// drawable link is unavailable are omitted, and region filtering/drawable
/// write locking remain the caller's responsibility.
#[derive(Clone)]
pub struct ClientObjectDrawPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObjectDrawPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// C++ `TheGameLogic->isGamePaused()` for this exact world only.
    pub fn is_game_paused(&self) -> bool {
        self.stores
            .session_flags()
            .game_paused
            .load(Ordering::Relaxed)
    }

    /// C++ `TheScriptEngine->isTimeFrozenDebug()` for this exact world only.
    /// An empty slot reads false, matching `TheScriptEngine == NULL`.
    pub fn is_time_frozen_debug(&self) -> bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|engine| engine.as_ref().map(|engine| engine.is_time_frozen_debug()))
            .unwrap_or(false)
    }

    /// C++ `TheScriptEngine->isTimeFrozenScript()` for this exact world only.
    /// An empty slot reads false, matching `TheScriptEngine == NULL`.
    pub fn is_time_frozen_script(&self) -> bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|engine| engine.as_ref().map(|engine| engine.is_time_frozen_script()))
            .unwrap_or(false)
    }

    /// Same empty/nonempty answer as the legacy `OBJECT_REGISTRY.is_empty()` gate.
    pub fn has_objects(&self) -> bool {
        !self.stores.object_registry().is_empty()
    }

    /// Drawable candidates in the same order as `OBJECT_REGISTRY.get_all_objects()`.
    /// Missing object read guards and missing drawable links are skipped here,
    /// exactly as the legacy client draw loop skipped them.
    pub fn drawable_candidates_in_object_order(&self) -> Vec<Arc<RwLock<Drawable>>> {
        self.stores
            .object_registry()
            .get_all_objects()
            .into_iter()
            .filter_map(|object| object.read().ok().and_then(|obj| obj.get_drawable()))
            .collect()
    }
}

/// Narrow object-resolution input exposed to GameClient FX dispatch for one
/// admitted logic world.
///
/// C++ `FXList::doFXObj` receives already-resolved object pointers. Rust's
/// legacy ID-entry compatibility path must reproduce that resolution without
/// asking whichever world is active. The registry lookup below preserves the
/// same authority chain as `TheGameLogic::findObjectByID`: first the world's
/// object-registry store, then only that registry's owning GameLogic.
#[derive(Clone)]
pub struct ClientObjectFxPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObjectFxPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Resolve a live object in exactly this world for the object-form FX
    /// compatibility path. Callers still borrow the returned object at the
    /// original callback point; this port only pins world identity.
    pub fn find_object_by_id(&self, id: ObjectID) -> Option<Arc<RwLock<crate::object::Object>>> {
        self.stores.object_registry().get_object(id)
    }

    /// Read the frozen host-FX pose published on exactly this world.
    pub fn host_fx_object_pose(
        &self,
        id: ObjectID,
    ) -> Option<generals_presentation::fx::HostFxObjectPose> {
        self.stores
            .client_visuals()
            .host_fx_poses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&id)
            .copied()
    }

    /// Raw local-player index used by C++ FXList visibility gates in exactly
    /// this world. The invalid sentinel is preserved; lock failure also fails
    /// closed as `-1` rather than consulting whichever world is active.
    pub fn local_player_index(&self) -> crate::player::PlayerIndex {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
            .unwrap_or(-1)
    }
}

/// Narrow command ingress exposed to GameClient message routing for one
/// admitted logic world.
///
/// C++ `CommandXlat` appends translated messages to the command list of the
/// game that received them. Rust keeps queue ownership inside this exact
/// world: GameClient passes plain command values, while the player queue and
/// its locking/ordering remain GameLogic state. Ownerless harnesses retain the
/// legacy active-world fallback at the caller; this port never performs one.
#[derive(Clone)]
pub struct ClientCommandIngressPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientCommandIngressPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Initialize this world's player queue. Initialization errors are the
    /// owning queue's errors; no foreign queue is consulted as a substitute.
    pub fn initialize_player(&self, player_id: Int) -> Result<(), AsciiString> {
        self.stores
            .logic_managers()
            .command_queue
            .lock()
            .map_err(|_| AsciiString::from("Command queue lock poisoned"))?
            .initialize_player(player_id)
    }

    /// Queue already translated commands in exactly this world. The batch is
    /// applied under one queue lock, preserving the legacy router's contiguous
    /// ordering and stop-at-first-error behavior.
    pub fn queue_player_commands(
        &self,
        commands: Vec<(Int, crate::commands::command_queue::QueuedCommand)>,
    ) -> Result<(), AsciiString> {
        let mut manager = self
            .stores
            .logic_managers()
            .command_queue
            .lock()
            .map_err(|_| AsciiString::from("Command queue lock poisoned"))?;
        for (player_id, command) in commands {
            manager.queue_player_command(player_id, command)?;
        }
        Ok(())
    }

    /// Plain queue counters used by exact-world regression tests. This copies
    /// the owning queue's stats rather than exposing the queue itself.
    #[cfg(feature = "internal")]
    pub fn player_command_stats(
        &self,
        player_id: Int,
    ) -> Option<crate::commands::command_queue::PlayerCommandQueueStats> {
        self.stores
            .logic_managers()
            .command_queue
            .lock()
            .ok()?
            .get_player_stats(player_id)
    }
}

/// Narrow script-action facts and effects exposed to GameClient for one
/// admitted logic world.
///
/// ScriptActions.cpp resolves these inputs through `ThePlayerList`,
/// `TheGameLogic`, and `TheTerrainLogic`. The port keeps only plain IDs,
/// positions, and effect commands across the client boundary; every lookup is
/// pinned to the world captured when this port was created. A missing player,
/// object, waypoint, or manager fails closed rather than asking whichever
/// world is active.
#[derive(Clone)]
pub struct ClientScriptActionPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientScriptActionPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// C++ `ThePlayerList->getLocalPlayer()->getPlayerIndex()` input used by
    /// script-triggered logical audio recipients, resolved in this world only.
    /// The raw roster index is returned, including the legacy invalid sentinel.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
    }

    /// Centroid input for C++ `MOVE_CAMERA_TO_SELECTION` (dispatched to
    /// `doModCameraMoveToSelection`). C++ iterates selected drawables and
    /// averages their live positions; this port performs the same scan through
    /// the drawables attached to objects in exactly this world's registry.
    pub fn selected_drawable_centroid(&self) -> Option<Coord3D> {
        let mut count = 0usize;
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut sum_z = 0.0;
        for object in self.stores.object_registry().get_all_objects() {
            let Ok(object_guard) = object.read() else {
                continue;
            };
            let Some(drawable) = object_guard.get_drawable() else {
                continue;
            };
            let Ok(drawable_guard) = drawable.read() else {
                continue;
            };
            if !drawable_guard.is_selected() {
                continue;
            }
            let pos = drawable_guard.get_position();
            count += 1;
            sum_x += pos.x;
            sum_y += pos.y;
            sum_z += pos.z;
        }
        if count == 0 {
            return None;
        }
        let divisor = count as Real;
        Some(Coord3D::new(sum_x / divisor, sum_y / divisor, sum_z / divisor))
    }

    /// Clear this world's player selection for the cinematic-input-disable
    /// branch. C++ disables input through `TheInGameUI->deselectAllDrawables`;
    /// this port pins Rust's existing selection-manager realization of that
    /// branch instead of asking the active selection manager.
    pub fn clear_player_selection(&self, player_id: Int) -> bool {
        self.stores
            .selection()
            .write()
            .ok()
            .and_then(|mut manager| manager.get_player_selection(player_id).map(|selection| {
                selection.clear_selection();
                true
            }))
            .unwrap_or(false)
    }

    /// C++ object resolution plus `Drawable::enableAmbientSound` for
    /// `ScriptActions::doEnableObjectSound`, with the object resolved only in
    /// this world's registry.
    pub fn set_object_script_sound_enabled(&self, id: ObjectID, enabled: Bool) -> bool {
        let Some(object) = self.stores.object_registry().get_object(id) else {
            return false;
        };
        let Ok(object_guard) = object.read() else {
            return false;
        };
        let Some(drawable) = object_guard.get_drawable() else {
            return false;
        };
        let Ok(mut drawable_guard) = drawable.write() else {
            return false;
        };
        drawable_guard.enable_ambient_sound_from_script(enabled);
        true
    }

    /// Waypoint-chain input for the script camera path. C++ resolves the start
    /// waypoint through `TheTerrainLogic`; Rust's compatibility path expands
    /// the first-unvisited link chain here. The chain is built only from this
    /// world's terrain; the legacy helper's process-global terrain read is
    /// intentionally not reused.
    pub fn waypoint_chain_by_name(&self, start_name: &str, max_points: usize) -> Vec<Coord3D> {
        let mut out = Vec::new();
        if start_name.trim().is_empty() {
            return out;
        }
        let Ok(terrain) = self.stores.terrain().read() else {
            return out;
        };
        let name = AsciiString::from(start_name);
        let Some(start) = terrain.get_waypoint_by_name(&name) else {
            return out;
        };

        let mut visited = HashSet::new();
        let mut current_id = Some(start.get_id());
        let limit = max_points.max(1);
        while let Some(id) = current_id {
            if !visited.insert(id) || out.len() >= limit {
                break;
            }
            let Some(waypoint) = terrain.get_waypoint_by_id(id) else {
                break;
            };
            out.push(*waypoint.get_location());
            current_id = (0..waypoint.get_num_links())
                .filter_map(|idx| waypoint.get_link(idx))
                .find(|candidate| !visited.contains(candidate));
        }
        out
    }

    /// C++ `TheTerrainLogic->getClosestWaypointOnPath`, resolved in this
    /// world's terrain and returned as a plain position.
    pub fn closest_waypoint_on_path(&self, pos: &Coord3D, label: &str) -> Option<Coord3D> {
        self.stores
            .terrain()
            .read()
            .ok()?
            .get_closest_waypoint_on_path(pos, label)
            .map(|waypoint| *waypoint.get_location())
    }

    /// C++ `FXList::doFXPos` dispatch for the script spawn-effect
    /// compatibility path, using only the FX manager installed on this world.
    pub fn do_fx_at_position(&self, fx_template: &str, pos: &Coord3D) -> bool {
        let manager = self
            .stores
            .fx_list_manager()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(manager) = manager else {
            return false;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_pos(fx_id, pos, None);
        true
    }
}

/// Frozen owner inputs consumed by GameClient radius decals.
///
/// C++ `RadiusDecalTemplate::createRadiusDecal` reads exactly these two facts
/// from the owning `Player*` at creation time: `getPlayerIndex()` for the
/// visibility gate and `getPlayerColor()` when the template color is zero. It
/// never re-reads the mutable player after creation, so the client boundary
/// carries the frozen pair rather than lending a live `Player`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOwnershipFacts {
    pub player_index: crate::player::PlayerIndex,
    pub player_color: Color,
}

/// Narrow radius-cursor lookup input exposed to GameClient UI for one admitted
/// logic world.
///
/// Every object/template lookup enters through this world's services. The port
/// returns only IDs, radii, and frozen owner facts; no mutable object or player
/// crosses the client boundary. A missing or expired fact fails closed rather
/// than consulting whichever world is active.
#[derive(Clone)]
pub struct ClientRadiusCursorPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientRadiusCursorPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    fn with_object<R>(
        &self,
        id: ObjectID,
        f: impl FnOnce(&crate::object::Object) -> R,
    ) -> Option<R> {
        self.stores.object_registry().with_object(id, f)
    }

    /// First object ID in this world's selection for the supplied player.
    /// The ordering intentionally mirrors the legacy `get_selection()` reader:
    /// the selection container itself is unordered, so this does not invent a
    /// new ordering while the broader selection migration remains outstanding.
    pub fn first_selected_object(&self, player_id: Int) -> Option<ObjectID> {
        self.stores
            .selection()
            .read()
            .ok()?
            .get_player_selection_ref(player_id)?
            .get_selected_objects()
            .into_iter()
            .next()
    }

    /// C++ `Player::findMostReadyShortcutSpecialPowerOfType` object identity,
    /// resolved entirely inside this world. The existing Rust scan order is
    /// preserved (ascending object ID); the ownership predicate is now the
    /// exact world roster's local-player index rather than the active roster
    /// consulted by `Object::is_locally_controlled`.
    /// Resolve the radius-cursor source object using C++ shortcut-power scan
    /// semantics in exactly this logic world.
    ///
    /// `power_id` remains the template ID stored by the client pending command.
    /// The scan itself, however, follows C++
    /// `Player::findMostReadyShortcutSpecialPowerOfType`: roster prototypes in
    /// Player order, prototype instances in admission order, team members in
    /// linked-list order, and `doFindSpecialPowerSourceObject` filtering. The
    /// first currently-ready (`readyFrame == 0`) object wins immediately;
    /// otherwise the lowest future ready frame wins. Only the returned object
    /// identity crosses into GameClient.
    pub fn most_ready_shortcut_object(&self, power_id: UnsignedInt) -> Option<ObjectID> {
        let power_type = {
            let store = self.stores.special_power_store().read().ok()?;
            store
                .find_special_power_template_by_id(power_id)
                .map(|template| template.get_special_power_type())
        }?;
        let local_index = self
            .stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())?;
        if local_index < 0 {
            return None;
        }

        let roster = self.stores.player_roster();
        let mut best: Option<(ObjectID, UnsignedInt)> = None;
        let mut found_ready_now = false;
        roster.iterate_player_objects_in_cpp_order(local_index, |id, object| {
            if found_ready_now {
                return;
            }
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
            {
                return;
            }
            if !object.has_special_power(power_type) {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }

            // C++ deliberately uses a finite far-future frame for disabled
            // objects instead of querying a cooldown whose owner may be paused.
            let ready_frame = if object.is_disabled() {
                UnsignedInt::MAX - 10
            } else {
                power.get_ready_frame()
            };
            if ready_frame == 0 {
                best = Some((id, ready_frame));
                found_ready_now = true;
            } else if best
                .as_ref()
                .is_none_or(|(_, best_frame)| ready_frame < *best_frame)
            {
                best = Some((id, ready_frame));
            }
        })?;
        best.map(|(id, _)| id)
    }

    /// Frozen owner index/color of exactly this world's object controller.
    pub fn owner_facts(&self, id: ObjectID) -> Option<PlayerOwnershipFacts> {
        let object = self.stores.object_registry().get_object(id)?;
        let guard = object.read().ok()?;
        guard.with_controlling_player(|player| PlayerOwnershipFacts {
            player_index: player.get_player_index(),
            player_color: player.get_player_color(),
        })
    }

    /// Primary-weapon damage radius for exactly this world's object.
    pub fn primary_damage_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_primary_damage_radius(id))
        })
        .flatten()
    }

    /// Primary-weapon scatter radius plus target scalar for exactly this world's object.
    pub fn scatter_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_scatter_radius() + weapon.get_scatter_target_scalar())
        })
        .flatten()
    }

    /// Primary-weapon continue-attack range for exactly this world's object.
    pub fn continue_attack_range(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            object
                .get_weapon_in_weapon_slot(generals_sim::weapon::WeaponSlotType::Primary)
                .map(|weapon| weapon.get_continue_attack_range())
        })
        .flatten()
    }

    /// Guard radius for exactly this world's object.
    ///
    /// C++ `AIGuardMachine::getStdGuardRange` computes the value when the UI
    /// asks for it, from the live object and the GameEngine AI that owns that
    /// object. Freezing it at bind time would miss attitude, containment,
    /// weapon-range, and controller changes. Rust therefore keeps this as an
    /// on-demand logic-side query: the exact object supplies its admitted Core
    /// runtime (`EngineStores`), whose AI performs the existing borrowed-source
    /// vision calculation. No object, AI, or runtime crosses into GameClient.
    ///
    /// Main's native host worlds have no Core `EngineStores` AI. In that case
    /// the port fails closed (`None`) so the host-supplied requested radius —
    /// already computed by the driving host world — remains the fallback.
    /// Ownerless harnesses stay on the legacy ambient wrapper in GameClient.
    pub fn guard_radius(&self, id: ObjectID) -> Option<Real> {
        self.with_object(id, |object| {
            let runtime = object.owning_pathfinding_runtime()?;
            let attitude = object
                .get_ai_update_interface()
                .and_then(|ai| ai.lock().ok().map(|ai| ai.get_attitude()));
            let ai = runtime.ai().read().ok()?;
            Some(ai.get_adjusted_vision_range_for_source(
                object,
                crate::ai::vision_factors::OWNER_TYPE
                    | crate::ai::vision_factors::MOOD
                    | crate::ai::vision_factors::GUARD_INNER,
                attitude,
            ))
        })
        .flatten()
    }

    /// Radius-cursor radius from this world's special-power template store.
    pub fn special_power_radius(&self, power_id: UnsignedInt) -> Option<Real> {
        self.stores
            .special_power_store()
            .read()
            .ok()?
            .find_special_power_template_by_id(power_id)
            .map(|template| template.get_radius_cursor_radius())
    }
}


/// C++ `CommandAvailability` reduced to plain values for the client control bar.
///
/// The enum order and names mirror `ControlBarCommand.cpp`; presentation maps
/// `NotReady` plus the inverse-clock percent separately because C++ draws that
/// clock as a side effect of availability evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientControlBarCommandAvailability {
    Hidden,
    Restricted,
    NotReady,
    CantAfford,
    Available,
    Active,
}

/// Upgrade facts copied from the client catalog into one owner-world query.
/// No `UpgradeTemplate` or catalog object crosses the logic/client boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientControlBarUpgradeInput {
    pub name: String,
    pub upgrade_type: crate::upgrade::UpgradeType,
    pub cost: Int,
    pub mask_bits: u128,
}

/// Command-button facts needed by `ControlBar::getCommandAvailability`.
///
/// C++ reads the button's immutable CommandButton.ini fields while evaluating
/// mutable object/player/module state. GameClient already owns those immutable
/// fields; this input carries only their plain values into the owning world.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarCommandInput {
    pub command_type: crate::commands::command::CommandType,
    /// Exact GUI token (`DOZER_CONSTRUCT`, `UNIT_BUILD`, `PLAYER_UPGRADE`,
    /// `OBJECT_UPGRADE`, ...), needed because several GUI commands share one
    /// network `CommandType` in Rust.
    pub gui_command: String,
    pub options: u32,
    pub weapon_slot: crate::weapon::WeaponSlotType,
    pub sciences: Vec<crate::common::science::ScienceType>,
    /// Exact `Upgrade =` token. Owner worlds resolve this name in their own
    /// UpgradeCenter; `upgrade` is only the client-copied fallback for
    /// minimal harnesses whose owner catalog is not populated.
    pub upgrade_name: String,
    pub upgrade: Option<ClientControlBarUpgradeInput>,
    pub special_power: String,
    pub object_template_name: String,
    /// `(resource name, cost)` pairs parsed from the command button. Only the
    /// positive cash/money costs are used by C++ availability.
    pub purchase_cost: Vec<(String, Int)>,
}

/// Result of one owner-world `getCommandAvailability` evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandAvailabilityResult {
    pub availability: ClientControlBarCommandAvailability,
    /// C++ `GadgetButtonDrawInverseClock` percent for fire-weapon and
    /// special-power `COMMAND_NOT_READY` results.
    pub inverse_clock_percent: Option<u8>,
}

/// Production queue entry snapshot for the client control bar.
///
/// C++ `ControlBar::populateBuildQueue` reads `ProductionUpdateInterface`
/// queue entries through the selected object. Only plain UI values cross the
/// logic/client boundary; the object, module, and production queue stay in
/// the owning world.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarProductionEntry {
    pub template_name: String,
    pub production_type: generals_game_domain::primitives::ProductionType,
    pub progress: Real,
    pub cost: Int,
    pub build_time: UnsignedInt,
    pub queue_index: usize,
}

/// Production-module scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientControlBarProductionScan {
    /// C++ production interface presence. This is intentionally not "queue is
    /// nonempty": ControlBarCommand.cpp tests the interface before deciding
    /// whether the build-queue context owns the portrait.
    pub has_production_interface: bool,
    pub queue_size: usize,
    pub first_progress: Option<Real>,
    pub entries: Vec<ClientControlBarProductionEntry>,
}

/// Contain/garrison scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientControlBarContainScan {
    pub displayed_on_control_bar: bool,
    pub garrisonable: bool,
    pub max_capacity: usize,
    pub contain_max: Int,
    pub contain_count: UnsignedInt,
    pub pip_max: Int,
    pub pip_full: Int,
    pub contained_object_ids: Vec<ObjectID>,
}

/// Selected-object scan used by the exact-world control bar.
///
/// C++ `ControlBar::evaluateContextUI`, `setPortraitByObject`,
/// `populateStructureInventory`, and `populateMultiSelect` inspect the same
/// selected object through the game instance that owns the UI. This snapshot
/// carries only the plain values those branches consume. `locally_controlled`
/// is evaluated by comparing the object's controlling player ID with this
/// world's local player index (Object.cpp:1667-1672), never by asking a
/// process-active player list.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObjectScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub command_set_name: String,
    pub controlling_player_id: Option<UnsignedInt>,
    pub locally_controlled: bool,
    pub neutral_to_local_player: bool,
    pub sold: bool,
    pub under_construction: bool,
    pub ignored_in_gui: bool,
    pub show_portrait_when_controlled: bool,
    pub disabled_unmanned: bool,
    pub veterancy_level: VeterancyLevel,
    pub contain: Option<ClientControlBarContainScan>,
}

/// Occupant scan for structure-inventory portraits.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarOccupantScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub button_image: String,
    pub veterancy_level: VeterancyLevel,
    pub can_rappel: bool,
}

/// Multi-select command-set scan for one selected object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandSetScan {
    pub object_id: ObjectID,
    pub ignored_in_gui: bool,
    pub sold: bool,
    pub command_set_name: String,
}

/// Plain rank/experience facts for the client control bar. No Player,
/// ScienceStore, CommandSet, or catalog object crosses the GameClient boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPlayerRankExperience {
    pub skill_points: i32,
    pub skill_points_level_down: i32,
    pub skill_points_level_up: i32,
    pub rank_level: i32,
    pub science_purchase_points: i32,
    /// C++ `((skill - levelDown) * 100) / (levelUp - levelDown)` from
    /// ControlBar::updateContextPurchaseScience. A degenerate empty rank
    /// catalog reports 0 rather than dividing by zero in Rust.
    pub progress_percent: i32,
}

/// One evaluated purchase-science command row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseScienceButton {
    pub command_name: String,
    pub science_type: crate::common::science::ScienceType,
    pub is_hidden: bool,
    pub is_enabled: bool,
    pub is_purchased: bool,
}

/// C++ `ControlBar::populatePurchaseScience` reduced to rows and scalar facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseSciencePresentation {
    pub available_points: i32,
    pub rank1_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank3_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank8_buttons: Vec<ClientPurchaseScienceButton>,
}

/// One observer-roster player scanned inside one admitted logic world.
///
/// C++ `ControlBar::populateObserverList` and
/// `ControlBar::populateObserverInfoWindow` read Player display/template,
/// money/energy, ScoreKeeper, and `Player::countObjects` values directly
/// (`ControlBarObserver.cpp:186-319`). This scan keeps Player and Object
/// access inside the owning world; only plain presentation values cross into
/// GameClient.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverPlayerScan {
    pub index: crate::player::PlayerIndex,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color: Color,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: Int,
    pub power_produced: Int,
    pub power_consumed: Int,
    pub num_units: Int,
    pub num_buildings: Int,
    pub units_killed: Int,
    pub units_lost: Int,
}

/// Observer roster/plain scalar input scanned from one admitted logic world.
///
/// `multiplayer` preserves the legacy Rust fallback's `GameLogic` game-mode
/// input for ownerless/headless clients. The fully admitted native Main path
/// separately supplies Recorder/GameInfo metadata through its receiving
/// roster; no such metadata is invented here.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverRosterScan {
    pub players: Vec<ClientControlBarObserverPlayerScan>,
    pub multiplayer: bool,
    pub frame: UnsignedInt,
}

/// Narrow control-bar roster/player lookup input pinned to one admitted logic
/// world.
///
/// C++ ControlBar shortcut and select-all paths read the local Player and then
/// scan that Player's team-member objects (`ControlBar.cpp`,
/// `ControlBarCommandProcessing.cpp`). This port keeps every Player, Team, and
/// Object lookup inside the captured world. Only booleans, counts, template
/// names, upgrade-mask bits, and object IDs cross into GameClient. Missing
/// local-player or roster data fails closed rather than consulting the
/// process-active player list.
#[derive(Clone)]
pub struct ClientControlBarRosterPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientControlBarRosterPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// This world's local player index, or `None` when no local player is set.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        let index = self
            .stores
            .players()
            .read()
            .ok()?
            .get_local_player_index();
        (index >= 0).then_some(index)
    }

    /// C++ `TheGameLogic->getFrame()` for this captured world. The value is
    /// scalar and safe to cross into presentation code.
    pub fn logic_frame(&self) -> UnsignedInt {
        self.stores.logic_frame()
    }

    /// C++ `TheGameLogic->getGameMode()` for this captured world.
    pub fn game_mode(&self) -> Option<Int> {
        self.stores
            .game_logic_mutex()
            .lock()
            .ok()
            .map(|logic| logic.get_game_mode())
    }

    /// C++ `TheGameLogic->isInReplayGame()` for this captured world.
    pub fn is_replay_game(&self) -> Option<Bool> {
        self.game_mode()
            .map(|mode| mode == crate::system::game_logic::GAME_REPLAY)
    }

    /// C++ `TheGameLogic->isInMultiplayerGame()` for this captured world.
    pub fn is_multiplayer_game(&self) -> Option<Bool> {
        self.stores
            .game_logic_mutex()
            .lock()
            .ok()
            .map(|logic| logic.is_in_multiplayer_game())
    }

    /// C++ `TheScriptEngine->isGameEnding()` for this captured world. A world
    /// without an initialized script engine is not ending, matching the legacy
    /// accessor's false fallback.
    pub fn script_is_game_ending(&self) -> Bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|slot| slot.as_ref().map(|engine| engine.is_game_ending()))
            .unwrap_or(false)
    }

    fn with_local_player<R>(&self, f: impl FnOnce(&crate::player::Player) -> R) -> Option<R> {
        let index = self.local_player_index()?;
        let player = self.stores.players().read().ok()?.get_player(index)?.clone();
        let player = player.read().ok()?;
        Some(f(&player))
    }

    fn shortcut_ready_frame(
        object: &crate::object::Object,
        power: &dyn crate::modules::SpecialPowerModuleInterface,
        current_frame: UnsignedInt,
    ) -> UnsignedInt {
        let shared_ready_frame = power
            .get_special_power_template_full()
            .filter(|template| template.is_shared_n_sync())
            .and_then(|template| {
                object.with_controlling_player_mut(|player| {
                    player.get_or_start_special_power_ready_frame(&template)
                })
            });
        let mut ready_frame = power.get_ready_frame_with_owner_state(
            object.is_disabled(),
            current_frame,
            shared_ready_frame,
        );
        #[cfg(any(debug_assertions, feature = "internal", feature = "allow_debug_cheats"))]
        if TheGlobalData::get()
            .map(|global| !global.get_special_power_uses_delay())
            .unwrap_or(false)
        {
            ready_frame = 0;
        }
        if object.is_disabled() {
            ready_frame = UnsignedInt::MAX - 10;
        }
        ready_frame
    }

    /// Whether this world's local player exists and is active.
    pub fn local_player_is_active(&self) -> Option<bool> {
        self.with_local_player(|player| player.is_player_active())
    }

    /// The shortcut command-set name of this world's local player template.
    pub fn local_shortcut_command_set(&self) -> Option<String> {
        self.with_local_player(|player| {
            player
                .get_player_template()
                .map(|template| template.get_special_power_shortcut_command_set().to_string())
        })
        .flatten()
    }

    /// C++ `Player::getSide` for this world's local player. The client uses
    /// the result for `ControlBarSchemeManager::setControlBarSchemeByPlayer`.
    pub fn local_player_side_name(&self) -> Option<String> {
        self.with_local_player(|player| player.get_side().clone())
    }

    /// C++ local-template shortcut layout facts
    /// (`getSpecialPowerShortcutButtonCount`, `getSpecialPowerShortcutWinName`).
    pub fn local_shortcut_layout(&self) -> Option<(usize, String)> {
        self.with_local_player(|player| {
            player.get_player_template().map(|template| {
                (
                    template.get_special_power_shortcut_button_count().max(0) as usize,
                    template.get_special_power_shortcut_win_name().to_string(),
                )
            })
        })
        .flatten()
    }

    /// C++ rank/experience getters used by
    /// `ControlBar::updateContextPurchaseScience` (ControlBar.cpp).
    pub fn local_player_rank_experience(&self) -> Option<ClientPlayerRankExperience> {
        self.with_local_player(|player| {
            let skill_points = player.get_skill_points();
            let level_down = player.get_skill_points_level_down();
            let level_up = player.get_skill_points_level_up();
            let denominator = level_up.wrapping_sub(level_down);
            let progress_percent = if denominator == 0 {
                0
            } else {
                skill_points.wrapping_sub(level_down).wrapping_mul(100) / denominator
            };
            ClientPlayerRankExperience {
                skill_points,
                skill_points_level_down: level_down,
                skill_points_level_up: level_up,
                rank_level: player.get_rank_level(),
                science_purchase_points: player.get_science_purchase_points(),
                progress_percent,
            }
        })
    }

    fn purchase_science_rows_for_set(
        player: &crate::player::Player,
        store: &game_engine::common::rts::science::ScienceStore,
        set: &crate::command_button::CommandSet,
        row_count: usize,
    ) -> Vec<ClientPurchaseScienceButton> {
        const SCRIPT_ONLY_OPTION: u32 = 0x00080000;
        let placeholder = |is_hidden: bool| ClientPurchaseScienceButton {
            command_name: String::new(),
            science_type: game_engine::common::rts::science::SCIENCE_INVALID,
            is_hidden,
            is_enabled: false,
            is_purchased: false,
        };
        let mut rows = Vec::with_capacity(row_count);
        for index in 0..row_count {
            let Some(command) = set.get_command_button(index) else {
                // The C++ UI has fixed rank windows: an absent slot hides that
                // slot without shifting later slots upward.
                rows.push(placeholder(true));
                continue;
            };
            if (command.get_options_bits() & SCRIPT_ONLY_OPTION) != 0 {
                rows.push(placeholder(true));
                continue;
            }
            let Some(status) = command.evaluate_science_requirement_with_store(store, player) else {
                rows.push(placeholder(false));
                continue;
            };
            // C++ ControlBar.cpp populatePurchaseScience branches in this
            // exact order: script-disabled first, script-hidden second, then
            // normal prereq/cost/purchase/root-prereq evaluation. In
            // particular the generic purchase predicate's `cost > 0` rule is
            // not part of this UI enable test.
            let mut is_hidden = false;
            let mut is_enabled = false;
            let mut is_purchased = false;
            if status.disabled {
                // Already disabled by default; no additional state is set.
            } else if status.hidden {
                is_hidden = true;
            } else {
                is_enabled = !status.owned
                    && status.prereqs_met
                    && status.cost <= status.purchase_points;
                is_purchased = status.owned;
                is_hidden = !status.root_prereqs_met;
            }
            rows.push(ClientPurchaseScienceButton {
                command_name: command.get_name().to_string(),
                science_type: status.science,
                is_hidden,
                is_enabled,
                is_purchased,
            });
        }
        rows
    }

    /// C++ `ControlBar::populatePurchaseScience`: resolve the local player's
    /// template rank command sets, read this world's ScienceStore and evaluate
    /// hidden/enabled/purchased row state entirely in the owning logic world.
    /// Missing player/template/catalog data fails closed (`None`).
    pub fn purchase_science_presentation(&self) -> Option<ClientPurchaseSciencePresentation> {
        let index = self.local_player_index()?;
        let player = self.stores.players().read().ok()?.get_player(index)?.clone();
        let player = player.read().ok()?;
        let template = player.get_player_template()?;
        let names = [
            template.get_purchase_science_command_set_rank1().to_string(),
            template.get_purchase_science_command_set_rank3().to_string(),
            template.get_purchase_science_command_set_rank8().to_string(),
        ];
        if names.iter().any(String::is_empty) {
            return None;
        }
        let bridge = self.stores.control_bar_bridge().read().ok()?.clone()?;
        let set1 = bridge.find_command_set_by_name(&names[0])?;
        let set3 = bridge.find_command_set_by_name(&names[1])?;
        let set8 = bridge.find_command_set_by_name(&names[2])?;
        let store = self.stores.common().ini.rts_science.read();
        Some(ClientPurchaseSciencePresentation {
            available_points: player.get_science_purchase_points(),
            rank1_buttons: Self::purchase_science_rows_for_set(&player, &store, set1, 4),
            rank3_buttons: Self::purchase_science_rows_for_set(&player, &store, set3, 15),
            rank8_buttons: Self::purchase_science_rows_for_set(&player, &store, set8, 4),
        })
    }

    /// C++ `Player::hasScience` for `player_index`, falling back to the local
    /// player exactly as the legacy control-bar refresh path did. Both lookups
    /// are confined to this world's PlayerList.
    pub fn player_or_local_has_science(
        &self,
        player_index: crate::player::PlayerIndex,
        science: crate::common::science::ScienceType,
    ) -> Option<bool> {
        let players = self.stores.players().read().ok()?;
        let player = players
            .get_player(player_index)
            .cloned()
            .or_else(|| players.get_local_player().cloned())?;
        drop(players);
        let player = player.read().ok()?;
        Some(player.has_science(science))
    }

    /// C++ `Player::hasScience` for this world's local player.
    pub fn local_player_has_science(&self, science: crate::common::science::ScienceType) -> Option<bool> {
        self.with_local_player(|player| player.has_science(science))
    }

    /// C++ `Player::hasUpgradeComplete` reduced to plain mask bits before it
    /// crosses the client boundary. GameClient supplies the bits of the
    /// catalog template it already holds; no UpgradeTemplate object crosses.
    pub fn local_player_has_completed_upgrade_mask(&self, mask_bits: u128) -> Option<bool> {
        self.with_local_player(|player| {
            (player.get_completed_upgrade_mask().bits() & mask_bits) != 0
        })
    }

    /// C++ `Player::hasAnyShortcutSpecialPower`, evaluated in C++
    /// `Player::iterateObjects` roster order for this world's local player.
    /// Order does not affect this boolean, but using the roster is what makes
    /// ownership exact when several same-index worlds are live.
    pub fn has_any_shortcut_special_power(&self) -> Option<bool> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let mut found = false;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if found
                || object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_any_special_power()
            {
                return;
            }
            let mut handle = match object.find_any_shortcut_special_power_module_interface() {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            if lease
                .get_special_power_module_interface_const()
                .map(|power| !power.is_script_only())
                .unwrap_or(false)
            {
                found = true;
            }
        })?;
        Some(found)
    }

    /// C++ `Player::countReadyShortcutSpecialPowersOfType` for this world's
    /// local player. The scan follows exact roster/team/member order and the
    /// C++ shared-N-sync branch; only the count crosses the client boundary.
    pub fn count_ready_shortcut_special_powers(
        &self,
        power_type: crate::object::special_power_types::SpecialPowerType,
    ) -> Option<Int> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let current_frame = self.stores.logic_frame();
        let mut count = 0;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_special_power(power_type)
            {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }
            let is_shared_n_sync = power
                .get_special_power_template_full()
                .map(|template| template.is_shared_n_sync())
                .unwrap_or(false);
            // C++ doCountSpecialPowersReady caps shared-N-sync powers after
            // the first ready one; they do not stack on the shortcut button.
            if is_shared_n_sync && count == 1 {
                return;
            }
            if Self::shortcut_ready_frame(object, power, current_frame) < current_frame {
                count += 1;
            }
        })?;
        Some(count)
    }

    /// C++ `Player::findMostReadyShortcutSpecialPowerOfType`, exact-world form.
    /// The first object whose ready frame is before this world's logic frame
    /// wins immediately; otherwise the lowest future ready frame wins.
    pub fn most_ready_shortcut_object(
        &self,
        power_type: crate::object::special_power_types::SpecialPowerType,
    ) -> Option<ObjectID> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let current_frame = self.stores.logic_frame();
        let mut best: Option<(ObjectID, UnsignedInt)> = None;
        let mut found_ready_now = false;
        roster.iterate_player_objects_in_cpp_order(index, |id, object| {
            if found_ready_now {
                return;
            }
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_special_power(power_type)
            {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }
            let ready_frame = Self::shortcut_ready_frame(object, power, current_frame);
            if ready_frame < current_frame {
                best = Some((id, ready_frame));
                found_ready_now = true;
            } else if best
                .as_ref()
                .is_none_or(|(_, best_frame)| ready_frame < *best_frame)
            {
                best = Some((id, ready_frame));
            }
        })?;
        best.map(|(id, _)| id)
    }

    /// C++ `Player::findAnyExistingObjectWithThingTemplate` for this world's
    /// local player. Equivalence is the template-name equivalence used by the
    /// Rust ThingTemplate implementation; object/template handles stay inside
    /// the logic world.
    pub fn local_player_has_object_template(&self, template_name: &str) -> Option<bool> {
        let index = self.local_player_index()?;
        let template = TheThingFactory::find_template_in(self.stores.common(), template_name)?;
        let roster = self.stores.player_roster();
        let mut found = false;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if found
                || object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
            {
                return;
            }
            if object.get_template().is_equivalent_to(template.as_ref()) {
                found = true;
            }
        })?;
        Some(found)
    }

    /// Object IDs used by C++ `GUI_COMMAND_SELECT_ALL_UNITS_OF_TYPE`, in exact
    /// C++ player/team/member visitation order. C++ accepts any member whose
    /// template is equivalent; it intentionally does not apply the dead /
    /// under-construction / sold filters used by availability scans.
    pub fn local_player_object_ids_with_template(
        &self,
        template_name: &str,
    ) -> Option<Vec<ObjectID>> {
        let index = self.local_player_index()?;
        let template = TheThingFactory::find_template_in(self.stores.common(), template_name)?;
        let roster = self.stores.player_roster();
        let mut ids = Vec::new();
        roster.iterate_player_objects_in_cpp_order(index, |id, object| {
            if object.get_template().is_equivalent_to(template.as_ref()) {
                ids.push(id);
            }
        })?;
        Some(ids)
    }

    fn object_relationship_to_local(&self, object_player_id: Option<UnsignedInt>) -> Option<Relationship> {
        let local_index = self.local_player_index()?;
        let object_index = object_player_id? as crate::player::PlayerIndex;
        let players = self.stores.players().read().ok()?;
        let local = players.get_player(local_index).cloned()?;
        let other = players.get_player(object_index).cloned()?;
        drop(players);
        let local = local.read().ok()?;
        let other = other.read().ok()?;
        Some(local.get_relationship(&other))
    }

    /// Scan one object in exactly this world for control-bar context,
    /// inventory, portrait, and multi-select decisions. Missing objects and
    /// poisoned compatibility locks fail closed; no process-active registry
    /// or object is consulted.
    pub fn control_bar_object_scan(&self, id: ObjectID) -> Option<ClientControlBarObjectScan> {
        let object = self.stores.object_registry().get_object(id)?;
        let object = object.read().ok()?;
        let controlling_player_id = object.get_controlling_player_id();
        let local_index = self.local_player_index();
        let locally_controlled = controlling_player_id
            .map(|controller| Some(controller as crate::player::PlayerIndex) == local_index)
            .unwrap_or(false);
        let neutral_to_local_player = matches!(
            self.object_relationship_to_local(controlling_player_id),
            Some(Relationship::Neutral)
        );
        let contain = object.get_contain().and_then(|contain| {
            contain.lock().ok().map(|guard| {
                let (pip_max, pip_full, _) = guard.get_container_pips_to_show();
                ClientControlBarContainScan {
                    displayed_on_control_bar: guard.is_displayed_on_control_bar(),
                    garrisonable: guard.is_garrisonable(),
                    max_capacity: guard.get_max_capacity(),
                    contain_max: guard.get_contain_max(),
                    contain_count: guard.get_contain_count(),
                    pip_max,
                    pip_full,
                    contained_object_ids: guard.get_contained_objects().into_owned(),
                }
            })
        });
        Some(ClientControlBarObjectScan {
            object_id: id,
            template_name: object.get_template_name().to_string(),
            command_set_name: object.get_command_set_string().to_string(),
            controlling_player_id,
            locally_controlled,
            neutral_to_local_player,
            sold: object.test_status(crate::common::ObjectStatusTypes::Sold),
            under_construction: object
                .test_status(crate::common::ObjectStatusTypes::UnderConstruction),
            ignored_in_gui: object.is_kind_of(KindOf::IgnoredInGui),
            show_portrait_when_controlled: object
                .is_kind_of(KindOf::ShowPortraitWhenControlled),
            disabled_unmanned: object
                .is_disabled_by_type(DisabledType::DisabledUnmanned),
            veterancy_level: object.get_veterancy_level(),
            contain,
        })
    }

    /// True when this exact world has a readable object with `id`.
    pub fn control_bar_object_exists(&self, id: ObjectID) -> bool {
        self.stores.object_registry().with_object(id, |_| ()).is_some()
    }

    /// Occupant portraits resolved in this object's own world. Occupants that
    /// are absent from the same registry keep their ID with empty visual data,
    /// matching the legacy caller's fail-closed placeholder behavior.
    pub fn control_bar_contained_occupants(
        &self,
        container_id: ObjectID,
    ) -> Option<Vec<ClientControlBarOccupantScan>> {
        let scan = self.control_bar_object_scan(container_id)?;
        let ids = scan.contain?.contained_object_ids;
        let mut occupants = Vec::with_capacity(ids.len());
        for id in ids {
            let occupant = self
                .stores
                .object_registry()
                .with_object(id, |object| ClientControlBarOccupantScan {
                    object_id: id,
                    template_name: object.get_template_name().to_string(),
                    // The logic ThingTemplate trait does not expose cached UI art;
                    // GameClient resolves this exact template name through its
                    // immutable image catalog. Keeping the field empty preserves
                    // the legacy fail-closed placeholder when no art resolves.
                    button_image: String::new(),
                    veterancy_level: object.get_veterancy_level(),
                    can_rappel: object.is_kind_of(KindOf::CanRappel),
                })
                .unwrap_or(ClientControlBarOccupantScan {
                    object_id: id,
                    template_name: String::new(),
                    button_image: String::new(),
                    veterancy_level: VeterancyLevel::Regular,
                    can_rappel: false,
                });
            occupants.push(occupant);
        }
        Some(occupants)
    }

    /// Command-set facts for the multi-select intersection scan, resolved in
    /// this world for each requested ID. Missing/unreadable objects are
    /// omitted exactly as the legacy registry scan omitted them.
    pub fn control_bar_command_set_scans(
        &self,
        object_ids: &[ObjectID],
    ) -> Vec<ClientControlBarCommandSetScan> {
        object_ids
            .iter()
            .filter_map(|&id| {
                self.stores.object_registry().with_object(id, |object| {
                    ClientControlBarCommandSetScan {
                        object_id: id,
                        ignored_in_gui: object.is_kind_of(KindOf::IgnoredInGui),
                        sold: object.test_status(crate::common::ObjectStatusTypes::Sold),
                        command_set_name: object.get_command_set_string().to_string(),
                    }
                })
            })
            .collect()
    }

    /// Production-module scan for one object in exactly this world. `None`
    /// means the object itself is missing/unreadable; `has_production_interface`
    /// distinguishes an existing non-producer from a producer.
    pub fn control_bar_production_scan(
        &self,
        id: ObjectID,
    ) -> Option<ClientControlBarProductionScan> {
        self.stores.object_registry().with_object(id, |object| {
            for mut module in object.get_behavior_modules() {
                if let Ok(mut guard) = module.access() {
                    if let Some(production) = guard.get_production_update_interface() {
                        let entries = production
                            .get_queue_entries()
                            .into_iter()
                            .map(|entry| {
                                let progress = entry.progress();
                                ClientControlBarProductionEntry {
                                    template_name: entry.template_name,
                                    production_type: entry.production_type,
                                    progress,
                                    cost: entry.cost,
                                    build_time: entry.build_time,
                                    queue_index: entry.queue_index,
                                }
                            })
                            .collect::<Vec<_>>();
                        return ClientControlBarProductionScan {
                            has_production_interface: true,
                            queue_size: production.get_queue_size(),
                            first_progress: Some(production.get_production_progress()),
                            entries,
                        };
                    }
                }
            }
            ClientControlBarProductionScan::default()
        })
    }

    /// Pause/resume the first production interface on exactly this world's object.
    pub fn control_bar_set_production_paused(&self, id: ObjectID, paused: bool) -> bool {
        self.stores
            .object_registry()
            .with_object(id, |object| {
                for mut module in object.get_behavior_modules() {
                    let Ok(mut guard) = module.access() else {
                        continue;
                    };
                    let Some(production) = guard.get_production_update_interface() else {
                        continue;
                    };
                    if paused {
                        production.pause_production();
                    } else {
                        production.resume_production();
                    }
                    return true;
                }
                false
            })
            .unwrap_or(false)
    }

    /// Cancel one production queue index on exactly this world's object.
    pub fn control_bar_cancel_production(&self, id: ObjectID, production_id: UnsignedInt) -> bool {
        self.stores
            .object_registry()
            .with_object(id, |object| {
                let queue_index = production_id as usize;
                for mut module in object.get_behavior_modules() {
                    let Ok(mut guard) = module.access() else {
                        continue;
                    };
                    let Some(production) = guard.get_production_update_interface() else {
                        continue;
                    };
                    let _ = production.cancel_production(queue_index);
                    return true;
                }
                false
            })
            .unwrap_or(false)
    }

    const CONTROL_BAR_MAX_BUILD_QUEUE_BUTTONS: usize = 9;
    const CONTROL_BAR_NEED_UPGRADE: u32 = 0x00000040;
    const CONTROL_BAR_NOT_QUEUEABLE: u32 = 0x00010000;
    const CONTROL_BAR_IGNORES_UNDERPOWERED: u32 = 0x00100000;
    const CONTROL_BAR_USES_MINE_CLEARING_WEAPONSET: u32 = 0x00200000;
    const CONTROL_BAR_MUST_BE_STOPPED: u32 = 0x00800000;
    const CONTROL_BAR_OPTION_ONE: u32 = 0x00002000;
    const CONTROL_BAR_OPTION_TWO: u32 = 0x00004000;
    const CONTROL_BAR_OPTION_THREE: u32 = 0x00008000;

    fn control_bar_input_upgrade_template(
        input: &ClientControlBarUpgradeInput,
    ) -> crate::upgrade::UpgradeTemplate {
        let mut template = crate::upgrade::UpgradeTemplate::new(AsciiString::from(input.name.as_str()));
        template.set_upgrade_type(input.upgrade_type);
        template.set_cost(input.cost);
        template.friend_set_upgrade_mask(crate::upgrade::UpgradeMask::from_bits_retain(input.mask_bits));
        template
    }


    fn control_bar_resolved_upgrade_template(
        &self,
        input: &ClientControlBarCommandInput,
    ) -> Option<crate::upgrade::UpgradeTemplate> {
        if input.upgrade_name.is_empty() {
            return None;
        }
        if let Some(template) = self
            .stores
            .common()
            .system
            .upgrade_center_lifetime
            .read()
            .ok()
            .and_then(|center| center.find_upgrade(input.upgrade_name.as_str()))
        {
            return Some((*template).clone());
        }
        input
            .upgrade
            .as_ref()
            .map(Self::control_bar_input_upgrade_template)
    }

    fn control_bar_resolved_portrait_upgrade_template(
        &self,
        input: &ClientControlBarUpgradeInput,
    ) -> Option<crate::upgrade::UpgradeTemplate> {
        if input.name.is_empty() {
            return None;
        }
        if let Some(template) = self
            .stores
            .common()
            .system
            .upgrade_center_lifetime
            .read()
            .ok()
            .and_then(|center| center.find_upgrade(input.name.as_str()))
        {
            return Some((*template).clone());
        }
        Some(Self::control_bar_input_upgrade_template(input))
    }

    /// C++ `ControlBar::setPortraitByObject` upgrade completion test for one
    /// authored cameo: object `hasUpgrade` first, then the controlling player's
    /// `hasUpgradeComplete` (ControlBar.cpp:2618-2654). Only the boolean
    /// crosses into GameClient; the object, player, and upgrade template stay
    /// in this owning world. The client-copied mask input is used only when a
    /// minimal owner world has no catalog copy, matching the documented
    /// ownerless harness compatibility pattern.
    pub fn control_bar_portrait_upgrade_complete(
        &self,
        id: ObjectID,
        input: &ClientControlBarUpgradeInput,
    ) -> Option<bool> {
        let object = self.stores.object_registry().get_object(id)?;
        let object = object.read().ok()?;
        let upgrade = self.control_bar_resolved_portrait_upgrade_template(input)?;
        if object.has_upgrade(&upgrade) {
            return Some(true);
        }
        let player_complete = object
            .get_controlling_player()
            .and_then(|player| {
                player
                    .read()
                    .ok()
                    .map(|player| player.has_upgrade_complete(&upgrade))
            })
            .unwrap_or(false);
        Some(player_complete)
    }

    fn control_bar_with_production<R>(
        object: &crate::object::Object,
        f: impl FnOnce(&dyn crate::modules::ProductionUpdateInterface) -> R,
    ) -> Option<R> {
        let mut behavior = object.get_production_update_interface()?;
        let mut guard = behavior.access().ok()?;
        let production = guard.get_production_update_interface()?;
        Some(f(production))
    }

    fn control_bar_command_evaluable_when_disabled(
        command_type: crate::commands::command::CommandType,
    ) -> bool {
        use crate::commands::command::CommandType;
        matches!(
            command_type,
            CommandType::Sell
                | CommandType::Evacuate
                | CommandType::Exit
                | CommandType::RemoveBeacon
                | CommandType::SetRallyPoint
                | CommandType::DoStop
                | CommandType::SwitchWeapons
        )
    }

    fn control_bar_player(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        object: &crate::object::Object,
        fallback_player_index: crate::player::PlayerIndex,
    ) -> Option<Arc<RwLock<crate::player::Player>>> {
        let index = object
            .get_controlling_player_id()
            .map(|id| id as crate::player::PlayerIndex)
            .unwrap_or(fallback_player_index);
        let players = stores.players().read().ok()?;
        players.get_player(index).cloned()
    }

    fn control_bar_player_is_computer(player: &Arc<RwLock<crate::player::Player>>) -> bool {
        player
            .read()
            .map(|player| player.get_player_type() == crate::player::PlayerType::Computer)
            .unwrap_or(false)
    }

    /// C++ ControlBarCommand.cpp:1112-1122 / 1170-1178. The template lookup is
    /// deliberately in this world's Common ThingFactory namespace.
    fn control_bar_buildable_hidden(
        &self,
        object_template_name: &str,
        player: &Arc<RwLock<crate::player::Player>>,
    ) -> bool {
        if object_template_name.is_empty() {
            return false;
        }
        let Some(template) = TheThingFactory::find_template_in(self.stores.common(), object_template_name) else {
            return false;
        };
        let Some(status) = template.get_buildable_status() else {
            return false;
        };
        match status {
            game_engine::common::thing::BuildableStatus::No => true,
            game_engine::common::thing::BuildableStatus::OnlyByAi => {
                !Self::control_bar_player_is_computer(player)
            }
            _ => false,
        }
    }

    fn control_bar_required_sciences_owned(
        player: &Arc<RwLock<crate::player::Player>>,
        sciences: &[crate::common::science::ScienceType],
    ) -> bool {
        let Ok(player) = player.read() else {
            return false;
        };
        sciences.iter().all(|science| player.has_science(*science))
    }

    fn control_bar_active_battle_plan(
        object: &crate::object::Object,
    ) -> Option<crate::object::behavior::battle_plan_update::BattlePlanStatus> {
        for mut module in object.get_behavior_modules() {
            let Ok(guard) = module.access() else {
                continue;
            };
            if let Some(plan) = guard
                .as_any()
                .downcast_ref::<crate::object::behavior::battle_plan_update::BattlePlanUpdateModule>()
            {
                return Some(plan.active_battle_plan());
            }
        }
        None
    }

    fn control_bar_hacking_packing_or_unpacking(object: &crate::object::Object) -> bool {
        let Some(ai) = object.get_ai() else {
            return false;
        };
        let Ok(mut guard) = ai.lock() else {
            return false;
        };
        guard
            .get_hack_internet_ai_update_interface()
            .map(|hack| hack.is_hacking_packing_or_unpacking())
            .unwrap_or(false)
    }


    fn control_bar_dozer_ai_present(object: &crate::object::Object) -> bool {
        let Some(ai) = object.get_ai_update_interface() else {
            return false;
        };
        let Ok(mut guard) = ai.lock() else {
            return false;
        };
        guard.get_dozer_ai_update_interface_mut().is_some()
    }

    /// C++ `getRappellerCount` for `GUI_COMMAND_COMBATDROP`, evaluated wholly
    /// through the already owner-scoped object registry.
    fn control_bar_rappeller_count(&self, object: &crate::object::Object) -> usize {
        let Some(contain) = object.get_contain() else {
            return 0;
        };
        let Ok(guard) = contain.lock() else {
            return 0;
        };
        let ids: Vec<_> = guard.get_contained_objects().into_owned();
        drop(guard);
        ids.into_iter()
            .filter(|&id| {
                self.stores
                    .object_registry()
                    .with_object(id, |inner| inner.is_kind_of(KindOf::CanRappel))
                    .unwrap_or(false)
            })
            .count()
    }

    /// C++ `Weapon::getPercentReadyToFire` evaluated at a frame supplied by
    /// this owning world. This is a pure read; unlike the legacy zero-argument
    /// weapon helper it cannot publish or consult another world's clock.
    fn control_bar_weapon_percent_ready_at(
        weapon: &crate::weapon::Weapon,
        current_frame: UnsignedInt,
    ) -> f32 {
        match weapon.peek_status_at(current_frame) {
            crate::weapon::WeaponStatus::ReadyToFire => 1.0,
            crate::weapon::WeaponStatus::OutOfAmmo | crate::weapon::WeaponStatus::PreAttack => 0.0,
            crate::weapon::WeaponStatus::BetweenFiringShots
            | crate::weapon::WeaponStatus::ReloadingClip => {
                let ready_frame = weapon.get_possible_next_shot_frame();
                if current_frame >= ready_frame {
                    return 1.0;
                }
                let reload_started = weapon.get_last_reload_started_frame();
                let total_time = ready_frame.saturating_sub(reload_started);
                if total_time == 0 {
                    1.0
                } else {
                    current_frame.saturating_sub(reload_started) as f32 / total_time as f32
                }
            }
        }
    }

    fn control_bar_fire_weapon_availability(
        object: &crate::object::Object,
        input: &ClientControlBarCommandInput,
        current_frame: UnsignedInt,
    ) -> ClientControlBarCommandAvailabilityResult {
        use crate::commands::command::CommandType;
        let _ = CommandType::FireWeapon;
        if object.get_ai_update_interface().is_none() {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            };
        }
        let weapon = object.get_weapon_in_weapon_slot(input.weapon_slot);
        if let Some(weapon) = weapon {
            if weapon.get_clip_reload_time(object.get_id()) == 0 {
                return ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::Available,
                    inverse_clock_percent: None,
                };
            }
            let next = weapon.get_possible_next_shot_frame();
            let status = weapon.peek_status_at(current_frame);
            if status != crate::weapon::WeaponStatus::ReadyToFire
                || next == current_frame
                || next == current_frame.saturating_sub(1)
            {
                let inverse_clock_percent = (status == crate::weapon::WeaponStatus::ReloadingClip)
                    .then(|| {
                        (Self::control_bar_weapon_percent_ready_at(&weapon, current_frame) * 100.0)
                            .clamp(0.0, 100.0) as u8
                    });
                return ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::NotReady,
                    inverse_clock_percent,
                };
            }
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        }
        if (input.options & Self::CONTROL_BAR_USES_MINE_CLEARING_WEAPONSET) != 0
            && !object.test_weapon_set_flag(crate::weapon::WeaponSetType::MineClearingDetail)
        {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        }
        ClientControlBarCommandAvailabilityResult {
            availability: ClientControlBarCommandAvailability::Restricted,
            inverse_clock_percent: None,
        }
    }

    fn control_bar_special_power_update_in_use(
        object: &crate::object::Object,
        common_power_type: crate::common::types::SpecialPowerType,
        probe: &crate::command_button::CommandButton,
    ) -> bool {
        for mut module in object.get_behavior_modules() {
            let Ok(mut guard) = module.access() else {
                continue;
            };
            let matches = guard
                .as_any()
                .downcast_ref::<crate::object::behavior::special_ability_update::SpecialAbilityUpdateModule>()
                .and_then(|update| update.special_power_type())
                .map(|power_type| power_type == common_power_type)
                .unwrap_or(false);
            if !matches {
                continue;
            }
            if let Some(update) = guard.get_special_power_update_interface() {
                return update.is_power_currently_in_use(Some(probe));
            }
        }
        false
    }

    fn control_bar_special_power_availability(
        &self,
        object: &crate::object::Object,
        input: &ClientControlBarCommandInput,
    ) -> ClientControlBarCommandAvailabilityResult {
        if input.special_power.is_empty() {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            };
        }
        let current_frame = self.stores.logic_frame();
        let Some((ready, percent, template)) = object.with_special_power_module_interface_by_name(
            input.special_power.as_str(),
            |power| {
                let ready_frame = Self::shortcut_ready_frame(object, power, current_frame);
                let ready = current_frame >= ready_frame;
                let percent = if ready {
                    1.0
                } else {
                    power
                        .get_special_power_template_full()
                        .map(|template| {
                            let reload_time = template.get_reload_time() as f32;
                            if reload_time > 0.0 {
                                1.0 - ready_frame.saturating_sub(current_frame) as f32 / reload_time
                            } else {
                                0.0
                            }
                        })
                        .unwrap_or(0.0)
                };
                (ready, percent, power.get_special_power_template_full())
            },
        ) else {
            // C++ emits DEBUG_CRASH for a missing module and then falls through
            // to COMMAND_AVAILABLE.
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        };
        if !ready {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::NotReady,
                inverse_clock_percent: Some((percent * 100.0).clamp(0.0, 100.0) as u8),
            };
        }
        if let Some(template) = template.clone() {
            let power_type_value = template.get_special_power_type() as u32;
            if let Some(common_power_type) = crate::common::types::SpecialPowerType::from_u32(power_type_value) {
                let probe = crate::command_button::CommandButton::availability_probe(
                    input.options,
                    Some(template.clone()),
                );
                if Self::control_bar_special_power_update_in_use(object, common_power_type, &probe) {
                    return ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Restricted,
                        inverse_clock_percent: None,
                    };
                }
            }
            if template.get_special_power_type()
                == crate::object::special_power_types::SpecialPowerType::ChangeBattlePlans
            {
                // C++ compares the update's desired-plan command option with
                // the button option bits (`getCommandOption() & getOptions()`),
                // not the currently active transition state.
                let command_option = object.get_behavior_modules().into_iter().find_map(|mut module| {
                    let guard = module.access().ok()?;
                    guard
                        .as_any()
                        .downcast_ref::<crate::object::behavior::battle_plan_update::BattlePlanUpdateModule>()
                        .map(|plan| plan.battle_plan_command_option().bits())
                });
                if command_option
                    .map(|bits| bits & input.options != 0)
                    .unwrap_or(false)
                {
                    return ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Active,
                        inverse_clock_percent: None,
                    };
                }
            }
        }
        ClientControlBarCommandAvailabilityResult {
            availability: ClientControlBarCommandAvailability::Available,
            inverse_clock_percent: None,
        }
    }

    fn control_bar_switch_weapon_availability(
        &self,
        input: &ClientControlBarCommandInput,
        selected_object_ids: &[ObjectID],
    ) -> ClientControlBarCommandAvailability {
        let primary_id = selected_object_ids.first().copied().unwrap_or(INVALID_ID);
        let primary_has_slot = self
            .stores
            .object_registry()
            .with_object(primary_id, |object| {
                object.get_weapon_in_weapon_slot(input.weapon_slot).is_some()
            })
            .unwrap_or(false);
        if !primary_has_slot {
            return ClientControlBarCommandAvailability::Restricted;
        }
        for &id in selected_object_ids {
            let locally_controlled_and_other_slot = self
                .stores
                .object_registry()
                .with_object(id, |object| {
                    object.is_locally_controlled()
                        && object
                            .get_current_weapon()
                            .map(|(_, slot)| slot != input.weapon_slot)
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            if locally_controlled_and_other_slot {
                return ClientControlBarCommandAvailability::Available;
            }
        }
        ClientControlBarCommandAvailability::Active
    }

    #[allow(clippy::too_many_arguments)]
    fn control_bar_command_availability_scoped(
        &self,
        object_id: ObjectID,
        fallback_player_index: crate::player::PlayerIndex,
        selected_object_ids: &[ObjectID],
        input: &ClientControlBarCommandInput,
        force_disabled_evaluation: bool,
    ) -> Option<ClientControlBarCommandAvailabilityResult> {
        use crate::commands::command::CommandType;
        // C++ ControlBarCommand.cpp:997-1008: shortcut special-power buttons
        // do not evaluate the initially selected object. They first redirect
        // to the local player's most-ready object carrying that power type;
        // no such object means COMMAND_HIDDEN before every other gate.
        let mut object_id = object_id;
        if input.gui_command.eq_ignore_ascii_case("SPECIAL_POWER_FROM_SHORTCUT")
            || input
                .gui_command
                .eq_ignore_ascii_case("SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT")
        {
            let power_type = self
                .stores
                .special_power_store()
                .read()
                .ok()
                .and_then(|store| {
                    store
                        .find_special_power_template(input.special_power.as_str())
                        .map(|template| template.get_special_power_type())
                })?;
            object_id = self.most_ready_shortcut_object(power_type)?;
        }
        let object_arc = self.stores.object_registry().get_object(object_id)?;
        let object = object_arc.read().ok()?;
        let player = Self::control_bar_player(&self.stores, &object, fallback_player_index)?;

        // C++ ControlBarCommand.cpp:1032-1078 common gates.
        if object.test_script_status_bit(crate::common::ObjectScriptStatusBit::ScriptDisabled)
            || object.test_script_status_bit(crate::common::ObjectScriptStatusBit::ScriptUnderpowered)
        {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Hidden,
                inverse_clock_percent: None,
            });
        }
        if object.is_disabled_by_type(DisabledType::DisabledUnmanned) {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Hidden,
                inverse_clock_percent: None,
            });
        }
        if object.has_single_use_command_been_used() {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }
        if (input.options & Self::CONTROL_BAR_MUST_BE_STOPPED) != 0 && object.is_moving() {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }

        let mut disabled = object.is_disabled();
        if disabled
            && (input.options & Self::CONTROL_BAR_IGNORES_UNDERPOWERED) != 0
            && object
                .get_disabled_flags()
                .test(DisabledType::DisabledUnderpowered)
            && object.get_disabled_flags().bits().count_ones() == 1
        {
            disabled = false;
        }
        if disabled && !force_disabled_evaluation {
            if !Self::control_bar_command_evaluable_when_disabled(input.command_type) {
                if matches!(input.command_type, CommandType::DozerConstruct | CommandType::QueueUnitCreate)
                    && self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player)
                {
                    return Some(ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Hidden,
                        inverse_clock_percent: None,
                    });
                }
                return Some(ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::Restricted,
                    inverse_clock_percent: None,
                });
            }
        }

        if (input.options & Self::CONTROL_BAR_NEED_UPGRADE) != 0 {
            if let Some(upgrade) = self.control_bar_resolved_upgrade_template(input) {
                let has_upgrade = match upgrade.get_upgrade_type() {
                    crate::upgrade::UpgradeType::Player => player
                        .read()
                        .map(|player| player.has_upgrade_complete(&upgrade))
                        .unwrap_or(false),
                    crate::upgrade::UpgradeType::Object => object.has_upgrade(&upgrade),
                };
                if !has_upgrade {
                    return Some(ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Restricted,
                        inverse_clock_percent: None,
                    });
                }
            }
        }

        let production_present = Self::control_bar_with_production(&object, |_| ()).is_some();
        let production_count = Self::control_bar_with_production(&object, |production| {
            production.get_queue_size()
        })
        .unwrap_or(0);
        let first_production = Self::control_bar_with_production(&object, |production| {
            production.is_producing() || production.get_queue_size() > 0
        })
        .unwrap_or(false);
        if production_present
            && first_production
            && (input.options & Self::CONTROL_BAR_NOT_QUEUEABLE) != 0
        {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }
        let queue_maxed = production_present
            && production_count == Self::CONTROL_BAR_MAX_BUILD_QUEUE_BUTTONS;

        let plain = |availability| ClientControlBarCommandAvailabilityResult {
            availability,
            inverse_clock_percent: None,
        };
        let result = match input.command_type {
            CommandType::DozerConstruct => {
                if self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player) {
                    ClientControlBarCommandAvailability::Hidden
                } else if !object.is_kind_of(KindOf::Dozer)
                    || !Self::control_bar_dozer_ai_present(&object)
                    || object.is_dozer_task_pending()
                {
                    ClientControlBarCommandAvailability::Restricted
                } else if input.object_template_name.is_empty() {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    let template = TheThingFactory::find_template_in(
                        self.stores.common(),
                        input.object_template_name.as_str(),
                    );
                    let Some(template) = template else {
                        return Some(plain(ClientControlBarCommandAvailability::Restricted));
                    };
                    let (can_build, can_afford) = player
                        .read()
                        .map(|player| {
                            (
                                player.can_build_template(template.as_ref()),
                                player.get_money().can_afford(
                                    template.calc_cost_to_build(Some(&*player)),
                                ),
                            )
                        })
                        .unwrap_or((false, false));
                    if !can_build || !can_afford {
                        ClientControlBarCommandAvailability::Restricted
                    } else {
                        ClientControlBarCommandAvailability::Available
                    }
                }
            }
            CommandType::QueueUnitCreate => {
                if self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player) {
                    ClientControlBarCommandAvailability::Hidden
                } else if queue_maxed {
                    ClientControlBarCommandAvailability::Restricted
                } else if input.object_template_name.is_empty() {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    let template = TheThingFactory::find_template_in(
                        self.stores.common(),
                        input.object_template_name.as_str(),
                    );
                    let Some(template) = template else {
                        return Some(plain(ClientControlBarCommandAvailability::Restricted));
                    };
                    let (can_build, calc_affordable) = player
                        .read()
                        .map(|player| {
                            (
                                player.can_build_template(template.as_ref()),
                                player.get_money().can_afford(
                                    template.calc_cost_to_build(Some(&*player)),
                                ),
                            )
                        })
                        .unwrap_or((false, false));
                    // C++ also asks BuildAssistant::canMakeUnit for maxed-out,
                    // parking-place, and money denial. Player::canBuild and the
                    // exact template cost cover those same owner-world facts in
                    // the Rust port; a separate backend is not always installed
                    // for headless owner worlds. CommandButton PurchaseCost is
                    // science UI data and is not part of this C++ availability
                    // branch.
                    if !can_build || !calc_affordable {
                        ClientControlBarCommandAvailability::Restricted
                    } else {
                        ClientControlBarCommandAvailability::Available
                    }
                }
            }
            CommandType::QueueUpgrade => {
                if queue_maxed {
                    ClientControlBarCommandAvailability::Restricted
                } else if let Some(upgrade) = self.control_bar_resolved_upgrade_template(input) {
                    let object_upgrade = input.gui_command.eq_ignore_ascii_case("OBJECT_UPGRADE")
                        || (!input.gui_command.eq_ignore_ascii_case("PLAYER_UPGRADE")
                            && upgrade.get_upgrade_type() == crate::upgrade::UpgradeType::Object);
                    if object_upgrade && !production_present {
                        ClientControlBarCommandAvailability::Restricted
                    } else if object_upgrade {
                        let queued = Self::control_bar_with_production(&object, |production| {
                            production.is_upgrade_in_queue(upgrade.get_name().as_str())
                        })
                        .unwrap_or(false);
                        if object.has_upgrade(&upgrade) || queued || !object.affected_by_upgrade(&upgrade) {
                            ClientControlBarCommandAvailability::CantAfford
                        } else {
                            let can_afford = player
                                .read()
                                .map(|player| player.get_money().can_afford(upgrade.get_cost()))
                                .unwrap_or(false);
                            if !can_afford
                                || !Self::control_bar_required_sciences_owned(&player, &input.sciences)
                            {
                                ClientControlBarCommandAvailability::Restricted
                            } else {
                                ClientControlBarCommandAvailability::Available
                            }
                        }
                    } else {
                        let (completed, in_production, can_afford) = player
                            .read()
                            .map(|player| {
                                (
                                    player.has_upgrade_complete(&upgrade),
                                    player.has_upgrade_in_production(&upgrade),
                                    player.get_money().can_afford(upgrade.get_cost()),
                                )
                            })
                            .unwrap_or((false, false, false));
                        if completed || in_production {
                            ClientControlBarCommandAvailability::CantAfford
                        } else if !can_afford
                            || !Self::control_bar_required_sciences_owned(&player, &input.sciences)
                        {
                            ClientControlBarCommandAvailability::Restricted
                        } else {
                            ClientControlBarCommandAvailability::Available
                        }
                    }
                } else {
                    ClientControlBarCommandAvailability::Restricted
                }
            }
            CommandType::Sell => {
                if object.is_script_unsellable() {
                    ClientControlBarCommandAvailability::Hidden
                } else if object.is_disabled_by_type(DisabledType::DisabledSubdued) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::Evacuate => {
                if !object.has_contained_objects()
                    || object.is_disabled_by_type(DisabledType::DisabledSubdued)
                {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::Exit => {
                if object.is_disabled_by_type(DisabledType::DisabledSubdued) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::FireWeapon => {
                return Some(Self::control_bar_fire_weapon_availability(
                    &object,
                    input,
                    self.stores.logic_frame(),
                ));
            }
            CommandType::DoSpecialPower => {
                return Some(self.control_bar_special_power_availability(&object, input));
            }
            CommandType::ToggleOvercharge => {
                if object
                    .with_overcharge_behavior_interface(|overcharge| overcharge.is_overcharge_active())
                    .unwrap_or(false)
                {
                    ClientControlBarCommandAvailability::Active
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::SwitchWeapons => {
                let primary_only = [object_id];
                let scan_ids = if selected_object_ids.is_empty() {
                    &primary_only[..]
                } else {
                    selected_object_ids
                };
                return Some(plain(self.control_bar_switch_weapon_availability(input, scan_ids)));
            }
            CommandType::InternetHack => {
                if Self::control_bar_hacking_packing_or_unpacking(&object) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::CombatDropAtLocation | CommandType::CombatDropAtObject => {
                if self.control_bar_rappeller_count(&object) == 0 {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::ExecuteRailedTransport => {
                let dock_open = object
                    .with_dock_update_interface(|dock| dock.is_dock_open().unwrap_or(false))
                    .unwrap_or(false);
                if dock_open {
                    ClientControlBarCommandAvailability::Available
                } else {
                    ClientControlBarCommandAvailability::Restricted
                }
            }
            CommandType::DoStop => {
                if (input.options & Self::CONTROL_BAR_OPTION_ONE) == 0 {
                    ClientControlBarCommandAvailability::Available
                } else {
                    use crate::object::behavior::battle_plan_update::BattlePlanStatus;
                    match Self::control_bar_active_battle_plan(&object) {
                        Some(BattlePlanStatus::Bombardment) | None => {
                            ClientControlBarCommandAvailability::Available
                        }
                        _ => ClientControlBarCommandAvailability::Restricted,
                    }
                }
            }
            CommandType::MetaSelectMatchingUnits => ClientControlBarCommandAvailability::Available,
            _ => ClientControlBarCommandAvailability::Available,
        };
        Some(plain(result))
    }

    fn control_bar_observer_object_counts(
        &self,
        player_index: crate::player::PlayerIndex,
    ) -> Option<(Int, Int)> {
        const KINDOF_SCORE: u128 = 1u128 << 35;
        const KINDOF_STRUCTURE: u128 = 1u128 << 7;
        const KINDOF_SCORE_CREATE: u128 = 1u128 << 36;
        const KINDOF_SCORE_DESTROY: u128 = 1u128 << 37;
        let roster = self.stores.player_roster();
        let mut units = 0;
        let mut buildings = 0;
        roster.iterate_player_objects_in_cpp_order(player_index, |_id, object| {
            if object.is_kind_of_multi(KINDOF_SCORE, KINDOF_STRUCTURE) {
                units += 1;
            }
            for required in [
                KINDOF_SCORE | KINDOF_STRUCTURE,
                KINDOF_SCORE_CREATE | KINDOF_STRUCTURE,
                KINDOF_SCORE_DESTROY | KINDOF_STRUCTURE,
            ] {
                if object.is_kind_of_multi(required, 0) {
                    buildings += 1;
                }
            }
        })?;
        Some((units, buildings))
    }

    /// C++ `ControlBar::populateObserverList` /
    /// `ControlBar::populateObserverInfoWindow` roster input, evaluated wholly
    /// in this owning world (`ControlBarObserver.cpp:186-319`). Player object
    /// counts follow C++ `Player::countObjects` through the same
    /// team-prototype/team/member roster traversal used by
    /// `Player::iterateObjects` (`Player.cpp:1766-1817`), never the
    /// process-active object registry. Missing players/locks fail closed as
    /// `None`; an empty owner is an authoritative empty roster.
    pub fn control_bar_observer_roster_scan(
        &self,
    ) -> Option<ClientControlBarObserverRosterScan> {
        let player_handles = self
            .stores
            .players()
            .read()
            .ok()?
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let multiplayer = self.is_multiplayer_game().unwrap_or(false);
        let frame = self.logic_frame();
        let mut players = Vec::with_capacity(player_handles.len());
        for handle in player_handles {
            let mut scan = {
                let player = handle.read().ok()?;
                let energy = player.get_energy();
                let score_keeper = player.get_score_keeper();
                ClientControlBarObserverPlayerScan {
                    index: player.get_player_index(),
                    observer: player.is_player_observer(),
                    human: player.get_player_type() == crate::player::PlayerType::Human,
                    display_name: player.get_player_display_name().clone(),
                    color: player.get_player_color(),
                    enabled_image: player
                        .get_player_template()
                        .map(|template| template.get_enabled_image().to_string())
                        .unwrap_or_default(),
                    flag_water_mark: player
                        .get_player_template()
                        .map(|template| template.get_flag_water_mark().to_string())
                        .unwrap_or_default(),
                    money: player.get_money().count_money() as Int,
                    power_produced: energy.production(),
                    power_consumed: energy.consumption(),
                    num_units: 0,
                    num_buildings: 0,
                    units_killed: score_keeper.get_total_units_destroyed(),
                    units_lost: score_keeper.get_total_units_lost(),
                }
            };
            let (units, buildings) = self.control_bar_observer_object_counts(scan.index)?;
            scan.num_units = units;
            scan.num_buildings = buildings;
            players.push(scan);
        }
        Some(ClientControlBarObserverRosterScan {
            players,
            multiplayer,
            frame,
        })
    }

    /// Evaluate C++ `ControlBar::getCommandAvailability` wholly inside this
    /// port's owning world.
    ///
    /// This is the exact-world replacement for GameClient's legacy reads of
    /// `OBJECT_REGISTRY`, `logic_player_list()`, and `TheThingFactory` in
    /// `impl_command_context.rs`. Immutable CommandButton fields arrive as
    /// plain input values; mutable object, player, production, weapon,
    /// special-power, contain, dock, battle-plan, and upgrade state is read
    /// only from `self.stores` while that world is scoped. The return value is
    /// plain presentation data. Missing objects or controlling players fail
    /// closed as `None` rather than consulting a process-active foreign world.
    ///
    /// C++ evidence: `ControlBarCommand.cpp:1032-1514` (common hidden/
    /// restricted gates, disabled graying with the single-flag
    /// `IGNORES_UNDERPOWERED` exception, `NEED_UPGRADE`, `NOT_QUEUEABLE`, and
    /// the per-command switch).
    pub fn control_bar_command_availability(
        &self,
        object_id: ObjectID,
        fallback_player_index: crate::player::PlayerIndex,
        selected_object_ids: &[ObjectID],
        input: &ClientControlBarCommandInput,
    ) -> Option<ClientControlBarCommandAvailabilityResult> {
        crate::system::engine_stores::with_world_services(&self.stores, || {
            self.control_bar_command_availability_scoped(
                object_id,
                fallback_player_index,
                selected_object_ids,
                input,
                false,
            )
        })
    }

    /// Dispatch a command button to each selected object in exactly this
    /// world. Only the count of objects that were resolved and received the
    /// legacy dispatch crosses into GameClient.
    pub fn control_bar_do_command_button_on_objects(
        &self,
        object_ids: &[ObjectID],
        button_id: crate::command_button::CommandButtonId,
        source: crate::common::CommandSourceType,
    ) -> usize {
        let mut applied = 0usize;
        for &id in object_ids {
            let received = self
                .stores
                .object_registry()
                .with_object_mut(id, |object| {
                    let _ = object.do_command_button(button_id, source);
                })
                .is_some();
            if received {
                applied += 1;
            }
        }
        applied
    }
}

/// Plain result of a C++ matching-unit enumeration in one logic world.
///
/// `has_local_seed` distinguishes C++'s `-1` result (no locally controlled
/// selected object usable as a template seed) from a real zero-match pass.
/// Only IDs and booleans cross into GameClient; template identity and object
/// facts remain inside the owning world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientMatchingUnits {
    pub has_local_seed: bool,
    pub object_ids: Vec<ObjectID>,
}

/// Frozen selection-candidate facts for one object in one admitted logic world.
///
/// C++ selection enumerates drawables and immediately reads their backing
/// objects (`SelectionXlat.cpp:104-189` and `453-516`; `InGameUI.cpp:95-140`
/// and `4671-4745`). Rust keeps the
/// object inside the logic world and crosses only the plain values those UI
/// branches consume. `locally_controlled` and `hidden_for_player` are evaluated
/// for the explicit player supplied by the receiving UI; no active player list,
/// object handle, drawable handle, or template handle is consulted or exposed.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSelectionObjectFact {
    pub object_id: ObjectID,
    pub position: Coord3D,
    pub template_name: String,
    pub controlling_player_id: Option<Int>,
    pub locally_controlled: bool,
    pub selectable: bool,
    pub kind_selectable: bool,
    pub force_attackable: bool,
    pub always_selectable: bool,
    pub mine: bool,
    pub shrubbery: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub aircraft: bool,
    pub structure: bool,
    pub crate_object: bool,
    pub garrisonable: bool,
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub unselectable: bool,
    pub masked: bool,
    pub hidden_for_player: bool,
    pub mobile: bool,
    pub contained: bool,
    pub no_select: bool,
    pub dozer: bool,
    pub mass_selectable: bool,
    pub off_map: bool,
}

/// Plain target chosen by select-next/previous cycling in one logic world.
///
/// Only the object ID and frozen position cross into GameClient. The object,
/// selection object, player, and drawable remain inside the owning world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientSelectionCycleTarget {
    pub object_id: ObjectID,
    pub position: Coord3D,
}

/// Semantic voice command input for one exact logic world.
///
/// GameClient owns `GameMessageType`; GameLogic must not depend on that client
/// type. These variants preserve the branches already present in the Rust port
/// of C++ `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`). Only
/// strings and object IDs cross back into GameClient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientVoiceCommand {
    Supply,
    Select,
    Unload,
    Repair,
    CombatDrop,
    Enter,
    Move,
    Salvage,
    Build,
    ForceAttackGround,
    Attack,
    Guard,
    HackInternet,
    SwitchWeapons(u32),
    SpecialPower,
    Unsupported,
}

/// Narrow selection-state operations exposed to GameClient UI for one admitted
/// logic world.
///
/// The selection manager itself is already match-owned. This port pins access to
/// that exact manager instead of resolving whichever world is active at the UI
/// call site. Only object IDs and control-group values cross the boundary; no
/// object, player, roster, or selection object is lent to GameClient. Missing
/// player selections and poisoned compatibility locks fail closed, just as the
/// legacy call sites did when they could not acquire the manager.
#[derive(Clone)]
pub struct ClientSelectionPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientSelectionPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// Selected object IDs for one player in this world. The legacy container
    /// is unordered, so this intentionally does not invent an ordering.
    pub fn selected_objects(&self, player_id: Int) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selected_objects(),
        )
    }

    /// Apply an ID-list selection mutation in this world's manager.
    pub fn select_objects(
        &self,
        player_id: Int,
        object_ids: Vec<ObjectID>,
        selection_type: crate::commands::selection::SelectionType,
    ) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_objects(object_ids, selection_type),
        )
    }

    /// Apply a C++ box-selection mutation in this world's manager. The exact
    /// world object lookup installed on that manager performs the object scan.
    pub fn select_in_region(
        &self,
        player_id: Int,
        region: crate::common::IRegion2D,
        selection_type: crate::commands::selection::SelectionType,
    ) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_in_region(region, selection_type, None),
        )
    }

    /// Clear one player's selection in this world's manager.
    pub fn clear_selection(&self, player_id: Int) -> Option<()> {
        self.stores
            .selection()
            .write()
            .ok()?
            .get_player_selection(player_id)?
            .clear_selection();
        Some(())
    }

    /// Create a numbered control group from this world's current selection.
    pub fn create_control_group(&self, player_id: Int, group: usize) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .create_control_group(group),
        )
    }

    /// Select a numbered control group in this world's manager.
    pub fn select_control_group(&self, player_id: Int, group: usize, add: bool) -> Option<bool> {
        Some(
            self.stores
                .selection()
                .write()
                .ok()?
                .get_player_selection(player_id)?
                .select_control_group(group, add),
        )
    }

    /// Read a numbered control group in this world's manager.
    pub fn control_group_objects(&self, player_id: Int, group: usize) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_control_group_objects(group)
                .to_vec(),
        )
    }

    /// Add one object to a numbered control group in this world's manager.
    /// This preserves the legacy helper's read-modify-write ordering under one
    /// manager lock; only IDs cross the client boundary.
    pub fn add_object_to_control_group(
        &self,
        player_id: Int,
        group: usize,
        object_id: ObjectID,
    ) -> Option<()> {
        let mut manager = self.stores.selection().write().ok()?;
        let selection = manager.get_player_selection(player_id)?;
        let mut objects = selection.get_control_group_objects(group).to_vec();
        if !objects.contains(&object_id) {
            objects.push(object_id);
            selection.set_control_group_objects(group, objects);
        }
        Some(())
    }

    /// C++ `SelectionInfo` counts for the current selection in this world.
    pub fn selection_info(
        &self,
        player_id: Int,
    ) -> Option<crate::commands::selection::SelectionInfo> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selection_info(),
        )
    }

    /// C++ `SelectionInfo` counts for a prospective selection in this world.
    pub fn selection_info_for_new_selection(
        &self,
        player_id: Int,
        newly_selected: &[ObjectID],
    ) -> Option<crate::commands::selection::SelectionInfo> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selection_info_for_new_selection(newly_selected),
        )
    }

    /// C++ `contextCommandForNewSelection` evaluated against this world's
    /// selection facts. The client supplies only the final ID/position command
    /// availability predicate; no object, drawable, player, or selection object
    /// crosses the boundary.
    pub fn context_command_for_new_selection<E>(
        &self,
        player_id: Int,
        newly_selected: &[ObjectID],
        selection_is_point: bool,
        options: crate::commands::selection::SelectionContextOptions,
        evaluate_context_command: E,
    ) -> Option<bool>
    where
        E: Fn(ObjectID, Coord3D) -> bool,
    {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .context_command_for_new_selection(
                    newly_selected,
                    selection_is_point,
                    options,
                    evaluate_context_command,
                ),
        )
    }

    /// Remove an object from every player's selection in exactly this world.
    /// Used when its drawable is disregarded; object destruction order is not
    /// changed by this client-side visibility cleanup.
    pub fn remove_object_for_all_players(&self, object_id: ObjectID) -> Option<()> {
        let mut manager = self.stores.selection().write().ok()?;
        for player_id in 0..crate::common::MAX_PLAYER_COUNT as Int {
            if let Some(selection) = manager.get_player_selection(player_id) {
                selection.select_objects(
                    vec![object_id],
                    crate::commands::selection::SelectionType::Remove,
                );
            }
        }
        Some(())
    }

    /// C++ `InGameUI::selectNextIdleWorker` (`InGameUI.cpp:5481-5552`) cycles
    /// through the receiving client's idle-worker list order. The list itself is
    /// owned by the UI and crosses only as plain IDs; this port resolves the
    /// current selection, contained-by substitution, position, and replacement
    /// selection entirely in the world that owns this port. Missing players or
    /// stale/missing objects fail closed rather than consulting the active world.
    pub fn select_next_idle_worker(
        &self,
        player_id: Int,
        idle_worker_ids: &[ObjectID],
    ) -> Option<ClientSelectionCycleTarget> {
        let first = *idle_worker_ids.first()?;
        let current = self.selected_ids(player_id)?;
        let worker_id = if current.len() == 1 {
            let selected = current[0];
            idle_worker_ids
                .iter()
                .position(|id| *id == selected)
                .map(|index| idle_worker_ids[(index + 1) % idle_worker_ids.len()])
                .unwrap_or(first)
        } else {
            first
        };

        let registry = self.stores.object_registry();
        let (worker_position, contained_by) = registry.with_object(worker_id, |object| {
            (*object.get_position(), object.get_contained_by())
        })?;
        let target = if let Some(container_id) = contained_by {
            registry
                .with_object(container_id, |container| ClientSelectionCycleTarget {
                    object_id: container_id,
                    position: *container.get_position(),
                })
                .unwrap_or(ClientSelectionCycleTarget {
                    object_id: worker_id,
                    position: worker_position,
                })
        } else {
            ClientSelectionCycleTarget {
                object_id: worker_id,
                position: worker_position,
            }
        };

        self.select_objects(
            player_id,
            vec![target.object_id],
            crate::commands::selection::SelectionType::Replace,
        )?;
        Some(target)
    }

    /// C++ `MSG_META_SELECT_NEXT/PREV_UNIT` (`CommandXlat.cpp:2346-2570`) cycles
    /// mobile, locally controlled, uncontained objects. The existing Rust
    /// compatibility path enumerates the object registry in ObjectID order
    /// rather than the client drawable linked list; this port preserves that
    /// ordering while resolving both roster and selection manager in exactly
    /// this world. Only the chosen ID/position cross into GameClient.
    pub fn select_cycled_unit(
        &self,
        player_id: Int,
        next: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        self.select_cycled_object(player_id, next, false)
    }

    /// C++ `MSG_META_SELECT_NEXT/PREV_WORKER` (`CommandXlat.cpp:2573-2798`)
    /// cycles locally controlled uncontained dozers; previous additionally
    /// requires `isMobile()`. As with unit cycling, ObjectID order is the
    /// existing Rust compatibility ordering, now pinned to exactly this world.
    pub fn select_cycled_worker(
        &self,
        player_id: Int,
        next: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        self.select_cycled_object(player_id, next, true)
    }

    fn select_cycled_object(
        &self,
        player_id: Int,
        next: bool,
        worker: bool,
    ) -> Option<ClientSelectionCycleTarget> {
        let current = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let mut ids = registry.get_all_object_ids();
        // Preserve OBJECT_REGISTRY::get_all_objects ordering used by the
        // ownerless compatibility implementation.
        ids.sort_unstable();
        let candidates: Vec<ClientSelectionCycleTarget> = ids
            .into_iter()
            .filter_map(|id| {
                registry
                    .with_object(id, |object| {
                        let locally_controlled =
                            object.get_controlling_player_id().map(|owner| owner as Int)
                                == Some(player_id);
                        let eligible = locally_controlled
                            && !object.is_contained()
                            && if worker {
                                object.is_kind_of(KindOf::Dozer) && (next || object.is_mobile())
                            } else {
                                object.is_mobile()
                                    && !object.is_kind_of(KindOf::NoSelect)
                                    && !object.is_effectively_dead()
                            };
                        eligible.then_some(ClientSelectionCycleTarget {
                            object_id: id,
                            position: *object.get_position(),
                        })
                    })
                    .flatten()
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }

        let len = candidates.len();
        let index = current
            .first()
            .and_then(|current_id| {
                candidates
                    .iter()
                    .position(|target| target.object_id == *current_id)
            })
            .map(|index| {
                if next {
                    (index + len - 1) % len
                } else {
                    (index + 1) % len
                }
            })
            .unwrap_or(if next { len - 1 } else { 0 });
        let target = candidates[index];
        let _ = self.select_objects(
            player_id,
            vec![target.object_id],
            crate::commands::selection::SelectionType::Replace,
        )?;
        Some(target)
    }

    /// Position of one object in exactly this world.
    pub fn object_position(&self, object_id: ObjectID) -> Option<Coord3D> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| *object.get_position())
    }

    /// Whether one object in exactly this world is using an airborne locomotor.
    /// Missing objects fail closed to `None`; callers preserve their legacy
    /// non-airborne default explicitly.
    pub fn object_uses_airborne_locomotor(&self, object_id: ObjectID) -> Option<bool> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| object.is_using_airborne_locomotor())
    }

    /// Pending-command prisoner target kinds in exactly this world.
    pub fn object_is_prisoner_target(&self, object_id: ObjectID) -> Option<bool> {
        self.stores
            .object_registry()
            .with_object(object_id, |object| {
                object.is_kind_of(KindOf::CanSurrender)
                    || object.is_kind_of(KindOf::Prison)
                    || object.is_kind_of(KindOf::PowTruck)
            })
    }

    /// C++ pending-context target relationship (`CommandXlat.cpp:1503-1531`)
    /// resolved from the receiving local player to the target object's team in
    /// exactly this world. Team overrides keep precedence through
    /// `Player::get_relationship_with_team`; missing facts fail closed.
    pub fn player_relationship_to_object(
        &self,
        player_id: Int,
        object_id: ObjectID,
    ) -> Option<Relationship> {
        if player_id < 0 {
            return None;
        }
        let (retained, team_id) = self
            .stores
            .object_registry()
            .with_object(object_id, |object| {
                (object.retained_team(), object.get_team_id())
            })?;
        let team = retained.or_else(|| {
            team_id.and_then(|team_id| {
                self.stores
                    .team_factory()
                    .with_read_without_flushing(|factory| factory.find_team_by_id(team_id))
                    .unwrap_or_else(|error| error.into_inner())
            })
        })?;
        let player = self
            .stores
            .players()
            .read()
            .ok()?
            .get_player(player_id)
            .cloned()?;
        let (Ok(player), Ok(team)) = (player.read(), team.read()) else {
            return None;
        };
        Some(player.get_relationship_with_team(&team))
    }

    /// Validate whether any locally controlled selected object can fire its
    /// weapon at a target object, without lending either object to GameClient.
    ///
    /// C++ `InGameUI::canSelectedObjectsEffectivelyUseWeapon` iterates the
    /// selected drawables and dispatches to
    /// `ActionManager::canFireWeaponAtObject` (`InGameUI.cpp:4584`,
    /// `ActionManager.cpp:1929`). This port performs the object lookup,
    /// ownership filter, and ActionManager evaluation in the owning logic
    /// world. `false` therefore means validation failed; it is not an
    /// absence-of-metadata result. With no locally controlled selected object,
    /// the inherited CommandXlat predicate remains permissive (`true`), just
    /// like the legacy ownerless fallback.
    pub fn pending_fire_weapon_can_target_object(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        slot: crate::weapon::WeaponSlotType,
    ) -> bool {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };

        let mut saw_owned_source = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_fire_weapon_at_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
                slot,
            ) {
                return true;
            }
        }
        !saw_owned_source
    }

    /// Position form of [`Self::pending_fire_weapon_can_target_object`], for
    /// C++ `ActionManager::canFireWeaponAtLocation` (`InGameUI.cpp:4596`,
    /// `ActionManager.cpp:1910`). Object-in-way lookup is also confined to the
    /// owning registry; a missing object-in-way degrades to `None`, matching
    /// the legacy compatibility path.
    pub fn pending_fire_weapon_can_target_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        position: &Coord3D,
        object_in_way_id: Option<ObjectID>,
        slot: crate::weapon::WeaponSlotType,
    ) -> bool {
        let registry = self.stores.object_registry();
        let object_in_way_arc = object_in_way_id.and_then(|id| registry.get_object(id));
        let object_in_way_guard = object_in_way_arc
            .as_ref()
            .and_then(|object| object.read().ok());

        let mut saw_owned_source = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_fire_weapon_at_location(
                &selected_guard,
                position,
                crate::ai::CommandSourceType::FromPlayer,
                slot,
                object_in_way_guard.as_deref(),
            ) {
                return true;
            }
        }
        !saw_owned_source
    }

    /// Validate whether any locally controlled selected object can use the
    /// pending special power on a target object.
    ///
    /// C++ `InGameUI::canSelectedObjectsEffectivelyUseSpecialPower` iterates
    /// the selected drawables and dispatches to
    /// `ActionManager::canDoSpecialPowerAtObject` (`InGameUI.cpp:4465`,
    /// `ActionManager.cpp:1558`). The special-power template is read from this
    /// world's store and the object validation is evaluated in this world's
    /// registry. `None` means this world does not have the template metadata,
    /// the documented legacy no-metadata case for which GameClient keeps its
    /// permissive fallback.
    pub fn pending_special_power_can_target_object(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        power_id: UnsignedInt,
        source_object_id: ObjectID,
        options: UnsignedInt,
    ) -> Option<bool> {
        let template = self
            .stores
            .special_power_store()
            .read()
            .ok()?
            .find_special_power_template_by_id(power_id)?
            .clone();
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return Some(false);
        };
        let Ok(target_guard) = target_arc.read() else {
            return Some(false);
        };

        let mut saw_owned_source = false;
        for selected_id in selection {
            if source_object_id != INVALID_ID && *selected_id != source_object_id {
                continue;
            }
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_do_special_power_at_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
                &template,
                options,
                true,
            ) {
                return Some(true);
            }
        }
        Some(!saw_owned_source)
    }

    /// Position form of [`Self::pending_special_power_can_target_object`], for
    /// C++ `ActionManager::canDoSpecialPowerAtLocation` (`InGameUI.cpp:4477`,
    /// `ActionManager.cpp:1436`). Unlike the ambient compatibility path, the
    /// underwater, shroud, and map-extent queries are evaluated against this
    /// world's own terrain and owning partition manager.
    pub fn pending_special_power_can_target_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        position: &Coord3D,
        power_id: UnsignedInt,
        source_object_id: ObjectID,
        object_in_way_id: Option<ObjectID>,
        options: UnsignedInt,
    ) -> Option<bool> {
        let template = self
            .stores
            .special_power_store()
            .read()
            .ok()?
            .find_special_power_template_by_id(power_id)?
            .clone();
        let registry = self.stores.object_registry();
        let object_in_way_arc = object_in_way_id.and_then(|id| registry.get_object(id));
        let object_in_way_guard = object_in_way_arc
            .as_ref()
            .and_then(|object| object.read().ok());
        let Ok(terrain_guard) = self.stores.terrain().read() else {
            return Some(false);
        };
        let partition_arc = registry.owning_partition();
        let partition_guard = partition_arc
            .as_ref()
            .and_then(|partition| partition.read().ok());
        let partition = partition_guard.as_deref();

        let mut saw_owned_source = false;
        for selected_id in selection {
            if source_object_id != INVALID_ID && *selected_id != source_object_id {
                continue;
            }
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            saw_owned_source = true;
            if crate::action_manager::ActionManager::can_do_special_power_at_location_in_world(
                &selected_guard,
                position,
                crate::ai::CommandSourceType::FromPlayer,
                &template,
                object_in_way_guard.as_deref(),
                options,
                true,
                &terrain_guard,
                partition,
            ) {
                return Some(true);
            }
        }
        Some(!saw_owned_source)
    }

    /// Evaluate one object-target action against exactly this world's objects.
    ///
    /// This preserves the shared Rust compatibility shape used by the
    /// CommandXlat context-action translators: resolve the target once, scan
    /// the caller-supplied selection IDs, skip objects that are missing,
    /// unreadable, or not controlled by the supplied local player, and return
    /// on the first successful action predicate. Objects never leave the
    /// logic world; only the boolean result crosses into GameClient.
    fn any_local_object_can_target<F>(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        mut can_do: F,
    ) -> bool
    where
        F: FnMut(&crate::object::Object, &crate::object::Object) -> bool,
    {
        if selection.is_empty() {
            return false;
        }
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if can_do(&selected_guard, &target_guard) {
                return true;
            }
        }
        false
    }

    /// C++ `InGameUI::canSelectedObjectsDoAction(ACTIONTYPE_ENTER_OBJECT)`
    /// with capacity checking (`InGameUI.cpp:4339`), evaluated in this world.
    pub fn selection_can_enter_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_enter_object_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                crate::action_manager::CanEnterType::CheckCapacity,
                &self.stores,
            )
        })
    }

    /// C++ repair validation including the sole-healing-benefactor override
    /// (`InGameUI.cpp:4323-4329`), evaluated in this world.
    pub fn selection_can_repair_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        if selection.is_empty() {
            return false;
        }
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return false;
        };
        let Ok(target_guard) = target_arc.read() else {
            return false;
        };
        let current_repairer = target_guard.get_sole_healing_benefactor();

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if crate::action_manager::ActionManager::can_repair_object(
                &selected_guard,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
            ) && (current_repairer == INVALID_ID || current_repairer == *selected_id)
            {
                return true;
            }
        }
        false
    }

    /// C++ `ACTIONTYPE_GET_REPAIRED_AT` validation (`InGameUI.cpp:4302`).
    pub fn selection_can_get_repaired_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_get_repaired_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_GET_HEALED_AT` validation plus the heal-contain
    /// exclusion (`InGameUI.cpp:4308-4319`).
    pub fn selection_can_get_healed_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            if !crate::action_manager::ActionManager::can_get_healed_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            ) {
                return false;
            }
            if let Some(contain) = target.get_contain() {
                if let Ok(contain_guard) = contain.lock() {
                    if contain_guard.is_heal_contain() {
                        return false;
                    }
                }
            }
            true
        })
    }

    /// C++ `ACTIONTYPE_HIJACK_VEHICLE` validation (`InGameUI.cpp:4345`).
    pub fn selection_can_hijack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_hijack_vehicle_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `ACTIONTYPE_SABOTAGE_BUILDING` validation (`InGameUI.cpp:4348`).
    pub fn selection_can_sabotage_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_sabotage_building_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `ACTIONTYPE_CAPTURE_BUILDING` validation (`InGameUI.cpp:4354`).
    pub fn selection_can_capture_building_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_capture_building(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DISABLE_VEHICLE_VIA_HACKING` validation
    /// (`InGameUI.cpp:4357`).
    pub fn selection_can_disable_vehicle_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_disable_vehicle_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                true,
            )
        })
    }

    /// C++ `ACTIONTYPE_STEAL_CASH_VIA_HACKING` validation
    /// (`InGameUI.cpp:4365`).
    pub fn selection_can_steal_cash_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_steal_cash_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DISABLE_BUILDING_VIA_HACKING` validation
    /// (`InGameUI.cpp:4368`).
    pub fn selection_can_disable_building_hack_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_disable_building_via_hacking(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// Exact-world crate pickup position. The Rust compatibility rule mirrors
    /// the existing translator behavior: target must be a live non-salvage
    /// crate and at least one locally controlled selected object must be
    /// mobile. Only the frozen target position crosses into GameClient.
    pub fn selection_pickup_crate_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> Option<Coord3D> {
        let registry = self.stores.object_registry();
        let target_arc = registry.get_object(target_id)?;
        let target_guard = target_arc.read().ok()?;
        if !target_guard.is_kind_of(KindOf::Crate)
            || target_guard.is_salvage_crate()
            || target_guard.is_effectively_dead()
        {
            return None;
        }

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if selected_guard.is_mobile() {
                return Some(*target_guard.get_position());
            }
        }
        None
    }

    /// C++ `canSelectionSalvage` target/position resolution
    /// (`CommandXlat.cpp:116-143`): the target must be a salvage crate and at
    /// least one locally controlled selected object must be a salvager.
    pub fn selection_salvage_position(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> Option<Coord3D> {
        let registry = self.stores.object_registry();
        let target_arc = registry.get_object(target_id)?;
        let target_guard = target_arc.read().ok()?;
        if !target_guard.is_salvage_crate() {
            return None;
        }

        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
            {
                continue;
            }
            if selected_guard.is_kind_of(KindOf::Salvager) {
                return Some(*target_guard.get_position());
            }
        }
        None
    }

    /// C++ `ACTIONTYPE_RESUME_CONSTRUCTION` validation (`InGameUI.cpp:4332`).
    pub fn selection_can_resume_construction_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_resume_construction_of(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_DOCK_AT` validation (`InGameUI.cpp:4305`).
    pub fn selection_can_dock_at_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_dock_at(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    /// C++ `ACTIONTYPE_CONVERT_OBJECT_TO_CARBOMB` validation
    /// (`InGameUI.cpp:4351`).
    pub fn selection_can_convert_to_carbomb_target(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> bool {
        self.any_local_object_can_target(local_player, selection, target_id, |selected, target| {
            crate::action_manager::ActionManager::can_convert_object_to_car_bomb_in_world(
                selected,
                target,
                crate::ai::CommandSourceType::FromPlayer,
                &self.stores,
            )
        })
    }

    /// C++ `InGameUI::canSelectedObjectsOverrideSpecialPowerDestination`
    /// (`InGameUI.cpp:4496-4534`, reached from `CommandXlat.cpp:1659`) for the
    /// caller-supplied selection in exactly this world.
    ///
    /// The command path only needs the ANY-selection boolean. Object handles,
    /// behavior modules, and special-power templates remain inside this logic
    /// world; the compatibility caller passes the special-power type as a plain
    /// value, with zero preserving the legacy `SPECIAL_INVALID` wildcard.
    pub fn selection_can_override_special_power_destination(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        special_power_type: u32,
    ) -> bool {
        let registry = self.stores.object_registry();
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || selected_guard.is_effectively_dead()
            {
                continue;
            }

            let mut matches_power = special_power_type == 0;
            if !matches_power {
                for mut behavior_arc in selected_guard.get_behavior_modules() {
                    let Ok(behavior_lock) = behavior_arc.access() else {
                        continue;
                    };
                    let Some(sp_module) = behavior_lock.get_special_power_module_interface_const()
                    else {
                        continue;
                    };
                    let Some(template) = sp_module.get_special_power_template_full() else {
                        continue;
                    };
                    if template.get_special_power_type() as u32 == special_power_type {
                        matches_power = true;
                        break;
                    }
                }
            }
            if !matches_power {
                continue;
            }

            for mut behavior_arc in selected_guard.get_behavior_modules() {
                let Ok(mut behavior_lock) = behavior_arc.access() else {
                    continue;
                };
                let Some(update) = behavior_lock.get_special_power_update_interface() else {
                    continue;
                };
                if update.does_special_power_have_overridable_destination_active()
                    || update.does_special_power_have_overridable_destination()
                {
                    return true;
                }
            }
        }
        false
    }

    /// C++ object-target attack evaluation for the current selection
    /// (`CommandXlat.cpp:1964-1991` dispatching to
    /// `InGameUI.cpp:4166-4245`, backed by `WeaponSet` eligibility), in exactly
    /// this world.
    ///
    /// This preserves the translator aggregation order: immediate `Possible`
    /// wins, otherwise `PossibleAfterMoving`, otherwise `InvalidShot`, then
    /// `NotPossible`. Missing or unreadable objects are skipped precisely as
    /// the compatibility translator skipped them, but no active-world registry
    /// is consulted for those misses.
    pub fn selection_attack_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return CanAttackResult::NotPossible;
        };
        let Ok(target_guard) = target_arc.read() else {
            return CanAttackResult::NotPossible;
        };

        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match selected_guard.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                &target_guard,
                crate::ai::CommandSourceType::FromPlayer,
            ) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    fn closest_spawn_slave_id_for_position(
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        for module in owner.behavior_modules() {
            let closest = module.with_module(|module| {
                module
                    .get_spawn_control_interface()
                    .and_then(|spawn| spawn.closest_slave_id_for_position([pos.x, pos.y, pos.z]))
            });
            if closest.is_some() {
                return closest;
            }
        }
        None
    }

    fn closest_contained_rider_id_for_position(
        &self,
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        let contain = owner.get_contain()?;
        let contain_guard = contain.lock().ok()?;
        let registry = self.stores.object_registry();
        let mut closest = None;
        let mut closest_dist_sq = f32::INFINITY;

        for rider_id in contain_guard.get_contained_objects().iter() {
            let Some(rider_arc) = registry.get_object(*rider_id) else {
                continue;
            };
            let Ok(rider_guard) = rider_arc.read() else {
                continue;
            };
            if rider_guard.is_effectively_dead() {
                continue;
            }
            let rider_pos = rider_guard.get_position();
            let dx = rider_pos.x - pos.x;
            let dy = rider_pos.y - pos.y;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < closest_dist_sq {
                closest_dist_sq = dist_sq;
                closest = Some(*rider_id);
            }
        }
        closest
    }

    /// C++ `canObjectForceAttack(..., victim, NULL)` object branch
    /// (`CommandXlat.cpp:152-190`) with spawn and closest-rider lookup confined
    /// to this exact object registry.
    fn force_attack_object_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        target: &crate::object::Object,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut result = crate::action_manager::ActionManager::get_can_attack_object(
            attacker,
            target,
            crate::ai::CommandSourceType::FromPlayer,
            AbleToAttackType::NewTargetForced,
        );
        if !attacker.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return result;
        }

        let target_pos = target.get_position();
        if !matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, target_pos)
            {
                if let Some(slave_arc) = self.stores.object_registry().get_object(slave_id) {
                    if let Ok(slave_guard) = slave_arc.read() {
                        result = slave_guard.get_able_to_attack_specific_object(
                            AbleToAttackType::NewTargetForced,
                            target,
                            crate::ai::CommandSourceType::FromPlayer,
                        );
                    }
                }
            }
        } else if let Some(rider_id) =
            self.closest_contained_rider_id_for_position(attacker, target_pos)
        {
            if let Some(rider_arc) = self.stores.object_registry().get_object(rider_id) {
                if let Ok(rider_guard) = rider_arc.read() {
                    let rider_result = rider_guard.get_able_to_attack_specific_object(
                        AbleToAttackType::NewTargetForced,
                        target,
                        crate::ai::CommandSourceType::FromPlayer,
                    );
                    if rider_result != CanAttackResult::NotPossible {
                        return rider_result;
                    }
                }
            }
        }
        result
    }

    /// Force-attack object evaluation for the current selection in exactly
    /// this world. This is the object-target half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) using the object branch above.
    pub fn selection_force_attack_object_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let Some(target_arc) = registry.get_object(target_id) else {
            return CanAttackResult::NotPossible;
        };
        let Ok(target_guard) = target_arc.read() else {
            return CanAttackResult::NotPossible;
        };

        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match self.force_attack_object_result_for_attacker(&selected_guard, &target_guard) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    /// C++ `canObjectForceAttack(..., NULL, pos)` position branch
    /// (`CommandXlat.cpp:202-240`) evaluated with the legacy weapon/contain/spawn
    /// callbacks scoped to this exact world by the caller.
    fn force_attack_position_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut test_attacker = attacker.get_id();
        if attacker.is_kind_of(KindOf::Immobile) || attacker.is_kind_of(KindOf::SpawnsAreTheWeapons)
        {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, pos) {
                test_attacker = slave_id;
            } else {
                let result = attacker.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                );
                if result != CanAttackResult::Possible {
                    if let Some(rider_id) =
                        self.closest_contained_rider_id_for_position(attacker, pos)
                    {
                        test_attacker = rider_id;
                    }
                }
            }
        }

        if test_attacker == attacker.get_id() {
            return attacker.get_able_to_use_weapon_against_position(
                AbleToAttackType::NewTarget,
                pos,
                crate::ai::CommandSourceType::FromPlayer,
            );
        }

        self.stores
            .object_registry()
            .with_object(test_attacker, |test_object| {
                test_object.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                )
            })
            .unwrap_or(CanAttackResult::NotPossible)
    }

    /// Force-attack position evaluation for the current selection in exactly
    /// this world. The position half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) still uses legacy weapon eligibility,
    /// containment, and slaver callbacks internally; this port synchronously
    /// scopes those callbacks to the owning world rather than letting them
    /// resolve whichever world is active at the UI boundary. Only the result
    /// enum crosses into GameClient.
    pub fn selection_force_attack_position_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        crate::system::engine_stores::with_world_services(&self.stores, || {
        let registry = self.stores.object_registry();
        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match self.force_attack_position_result_for_attacker(&selected_guard, pos) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
        })
    }

    /// First supplied object controlled by `player_id` in exactly this world.
    /// The input order is the caller's compatibility order; only the chosen ID
    /// crosses the client boundary.
    pub fn first_locally_controlled_object(
        &self,
        player_id: Int,
        object_ids: &[ObjectID],
    ) -> Option<ObjectID> {
        if player_id < 0 {
            return None;
        }
        let registry = self.stores.object_registry();
        object_ids.iter().copied().find(|id| {
            registry
                .with_object(*id, |object| {
                    object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id)
                })
                .unwrap_or(false)
        })
    }

    /// Pick the voice event name for the existing Rust branches of C++
    /// `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`) using only
    /// objects admitted to this world. `selection` preserves the caller's
    /// iteration order. Missing objects are skipped, and an empty exact roster
    /// is authoritative rather than a reason to consult the active world.
    ///
    /// The return value is the event-name string plus the object ID that owns
    /// it. Templates, objects, players, upgrades, and audio events remain
    /// inside the logic world/client owner boundary.
    pub fn voice_response_event(
        &self,
        selection: &[ObjectID],
        command: ClientVoiceCommand,
        target_id: Option<ObjectID>,
        waypoint_mode: bool,
        force_move_mode: bool,
        air: bool,
    ) -> Option<(String, ObjectID)> {
        let registry = self.stores.object_registry();
        let mut chosen: Option<(String, ObjectID)> = None;

        for object_id in selection {
            let Some((voice_name, break_after)) = registry.with_object(*object_id, |object| {
                if object.is_kind_of(KindOf::IgnoredInGui) {
                    return None;
                }

                let voice_name = match command {
                    ClientVoiceCommand::Supply => Some("VoiceSupply"),
                    ClientVoiceCommand::Select => Some("VoiceSelect"),
                    ClientVoiceCommand::Unload => Some("VoiceUnload"),
                    ClientVoiceCommand::Repair => Some("VoiceRepair"),
                    ClientVoiceCommand::CombatDrop => Some("VoiceCombatDrop"),
                    ClientVoiceCommand::Enter => Some(if let Some(target_id) = target_id {
                        registry.with_object(target_id, |target| {
                            if target.is_kind_of(KindOf::HealPad) {
                                "VoiceGetHealed"
                            } else if target.is_kind_of(KindOf::Structure) {
                                if object.relationship_to(target) == Relationship::Enemies {
                                    "VoiceEnterHostile"
                                } else {
                                    "VoiceGarrison"
                                }
                            } else if object.relationship_to(target) != Relationship::Allies {
                                "VoiceEnterHostile"
                            } else {
                                "VoiceEnter"
                            }
                        }).unwrap_or("VoiceEnter")
                    } else {
                        "VoiceEnter"
                    }),
                    ClientVoiceCommand::Move | ClientVoiceCommand::Salvage => {
                        if waypoint_mode && object.is_moving() {
                            return None;
                        }
                        if force_move_mode {
                            if let Some(target_id) = target_id {
                                let can_crush = registry
                                    .with_object(target_id, |target| {
                                        object.can_crush_or_squish(
                                            target,
                                            generals_game_domain::primitives::CrushSquishTestType::TestCrushOrSquish,
                                        )
                                    })
                                    .unwrap_or(false);
                                if can_crush {
                                    Some("VoiceCrush")
                                } else if command == ClientVoiceCommand::Salvage {
                                    Some("VoiceSalvage")
                                } else {
                                    Some("VoiceMove")
                                }
                            } else if command == ClientVoiceCommand::Salvage {
                                Some("VoiceSalvage")
                            } else {
                                Some("VoiceMove")
                            }
                        } else if object.is_kind_of(KindOf::Infantry)
                            && object.is_kind_of(KindOf::Dozer)
                            && object.is_kind_of(KindOf::Harvester)
                            && self.object_or_controller_has_worker_shoes(object)
                        {
                            Some("VoiceMoveUpgraded")
                        } else if command == ClientVoiceCommand::Salvage {
                            Some("VoiceSalvage")
                        } else {
                            Some("VoiceMove")
                        }
                    }
                    ClientVoiceCommand::Build => Some("VoiceBuildResponse"),
                    ClientVoiceCommand::ForceAttackGround => {
                        let bombard = object
                            .get_template()
                            .get_per_unit_sound("VoiceBombard")
                            .filter(|event| !event.get_event_name().is_empty());
                        if bombard.is_some() {
                            Some("VoiceBombard")
                        } else if air {
                            Some("VoiceAttackAir")
                        } else {
                            Some("VoiceAttack")
                        }
                    }
                    ClientVoiceCommand::Attack => Some(if air { "VoiceAttackAir" } else { "VoiceAttack" }),
                    ClientVoiceCommand::Guard => Some("VoiceGuard"),
                    ClientVoiceCommand::HackInternet => Some("VoiceHackInternet"),
                    ClientVoiceCommand::SwitchWeapons(0) => Some("VoicePrimaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(1) => Some("VoiceSecondaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(2) => Some("VoiceTertiaryWeaponMode"),
                    ClientVoiceCommand::SpecialPower => Some("VoiceSpecialPower"),
                    ClientVoiceCommand::SwitchWeapons(_) | ClientVoiceCommand::Unsupported => None,
                }?;

                let template = object.get_template();
                let event_name = template
                    .get_per_unit_sound(voice_name)
                    .filter(|event| !event.get_event_name().is_empty())
                    .or_else(|| match voice_name {
                        "VoiceSelect" => Some(template.get_voice_select()),
                        "VoiceMove" => Some(template.get_voice_move()),
                        "VoiceAttack" => Some(template.get_voice_attack()),
                        "VoiceAttackAir" => Some(template.get_voice_attack_air()),
                        "VoiceGuard" => Some(template.get_voice_guard()),
                        "VoiceEnter" | "VoiceEnterHostile" => Some(template.get_voice_enter()),
                        "VoiceGarrison" => Some(template.get_voice_garrison()),
                        _ => None,
                    })
                    .filter(|event| !event.get_event_name().is_empty())
                    .map(|event| event.get_event_name().to_string())
                    .unwrap_or_else(|| voice_name.to_string());

                let break_after = !matches!(
                    command,
                    ClientVoiceCommand::Move | ClientVoiceCommand::Attack
                );
                Some((event_name, break_after))
            }).flatten() else {
                continue;
            };

            chosen = Some((voice_name, *object_id));
            if break_after {
                break;
            }
        }

        chosen.filter(|(event_name, _)| !event_name.is_empty())
    }

    fn object_or_controller_has_worker_shoes(&self, object: &crate::object::Object) -> bool {
        let Some(upgrade) = crate::upgrade::center::with_upgrade_center(|center| {
            center.find_upgrade("Upgrade_GLAWorkerShoes")
        }) else {
            return false;
        };
        if object.has_upgrade(upgrade.as_ref()) {
            return true;
        }
        object.get_controlling_player().is_some_and(|player_arc| {
            player_arc
                .read()
                .ok()
                .is_some_and(|player| player.has_upgrade_complete(upgrade.as_ref()))
        })
    }

    fn selected_ids(&self, player_id: Int) -> Option<Vec<ObjectID>> {
        Some(
            self.stores
                .selection()
                .read()
                .ok()?
                .get_player_selection_ref(player_id)?
                .get_selected_objects(),
        )
    }

    /// Frozen object facts for selection picking/enumeration in exactly this
    /// world. Each object is read only long enough to copy the plain C++
    /// selection facts. `player_id` is the receiving client's local player
    /// input, not an ambient roster observation.
    pub fn selection_object_facts(&self, player_id: Int) -> Vec<ClientSelectionObjectFact> {
        let registry = self.stores.object_registry();
        let mut ids = registry.get_all_object_ids();
        // Preserve the compatibility enumeration used by OBJECT_REGISTRY::
        // get_all_objects: registry-backed snapshots are ordered by ObjectID.
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| {
                registry.with_object(id, |object| {
                    let status = object.get_status_bits();
                    let controlling_player_id = object
                        .get_controlling_player_id()
                        .map(|controller| controller as Int);
                    let garrisonable = object
                        .get_contain()
                        .and_then(|contain| {
                            contain.lock().ok().map(|guard| guard.is_garrisonable())
                        })
                        .unwrap_or(false);
                    ClientSelectionObjectFact {
                        object_id: id,
                        position: *object.get_position(),
                        template_name: object.get_template_name().to_string(),
                        controlling_player_id,
                        locally_controlled: controlling_player_id == Some(player_id),
                        selectable: object.is_selectable(),
                        kind_selectable: object.is_kind_of(KindOf::Selectable),
                        force_attackable: object.is_kind_of(KindOf::ForceAttackable),
                        always_selectable: object.is_kind_of(KindOf::AlwaysSelectable),
                        mine: object.is_kind_of(KindOf::Mine),
                        shrubbery: object.is_kind_of(KindOf::Shrubbery),
                        infantry: object.is_kind_of(KindOf::Infantry),
                        vehicle: object.is_kind_of(KindOf::Vehicle),
                        aircraft: object.is_kind_of(KindOf::Aircraft),
                        structure: object.is_structure(),
                        crate_object: object.is_kind_of(KindOf::Crate),
                        garrisonable,
                        destroyed: object.is_destroyed(),
                        effectively_dead: object.is_effectively_dead(),
                        unselectable: status
                            .contains(crate::common::ObjectStatusMaskType::UNSELECTABLE),
                        masked: status.contains(crate::common::ObjectStatusMaskType::MASKED),
                        hidden_for_player: matches!(
                            object.get_shrouded_status(player_id),
                            generals_sim::object::ObjectShroudStatus::Fogged
                                | generals_sim::object::ObjectShroudStatus::Shrouded
                                | generals_sim::object::ObjectShroudStatus::InvalidButPreviousValid
                        ),
                        mobile: object.is_mobile(),
                        contained: object.is_contained(),
                        no_select: object.is_kind_of(KindOf::NoSelect),
                        dozer: object.is_kind_of(KindOf::Dozer),
                        mass_selectable: object.is_mass_selectable(),
                        off_map: object.is_off_map(),
                    }
                })
            })
            .collect()
    }

    /// C++ `kindOfUnitSelection` enumeration for select-all, pinned to this
    /// world's object registry. `candidate_ids` is the client-supplied screen
    /// enumeration order; `None` is the C++ across-map pass over this world's
    /// object roster. Selection state is read only to skip already-selected
    /// objects, matching `!object->getDrawable()->isSelected()` without
    /// exposing drawables across the boundary.
    pub fn select_all_unit_ids(
        &self,
        player_id: Int,
        required_kindofs: crate::common::KindOfMaskType,
        disqualifying_kindofs: crate::common::KindOfMaskType,
        candidate_ids: Option<&[ObjectID]>,
    ) -> Option<Vec<ObjectID>> {
        let selected: HashSet<ObjectID> = self.selected_ids(player_id)?.into_iter().collect();
        let registry = self.stores.object_registry();
        let ids = candidate_ids
            .map(|ids| ids.to_vec())
            .unwrap_or_else(|| registry.get_all_object_ids());
        Some(
            ids.into_iter()
                .filter(|id| {
                    if selected.contains(id) {
                        return false;
                    }
                    registry
                        .with_object(*id, |object| {
                            object.get_controlling_player_id().map(|owner| owner as Int)
                                == Some(player_id)
                                && !object.is_contained()
                                && !object.is_effectively_dead()
                                && !object.is_off_map()
                                && object.is_mass_selectable()
                                && object.is_kind_of_multi(required_kindofs, disqualifying_kindofs)
                        })
                        .unwrap_or(false)
                })
                .collect(),
        )
    }

    /// C++ CommandXlat SCUDSTORM exploit guard: whether any current selection
    /// is incompatible with the requested select-all kind bucket.
    pub fn selection_has_select_all_disqualifier(
        &self,
        player_id: Int,
        aircraft_only: bool,
    ) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let disqualifying = KindOf::Dozer.cpp_mask()
            | KindOf::Harvester.cpp_mask()
            | KindOf::IgnoresSelectAll.cpp_mask();
        Some(selected.into_iter().any(|id| {
            registry
                .with_object(id, |object| {
                    let disqualified = object.is_kind_of_mask(disqualifying);
                    if aircraft_only {
                        disqualified || !object.is_kind_of(KindOf::Aircraft)
                    } else {
                        disqualified || object.is_kind_of(KindOf::Structure)
                    }
                })
                .unwrap_or(false)
        }))
    }

    /// C++ `selectMatchingAcrossRegion`: enumerate unselected locally
    /// controlled mass-selectable objects equivalent to the templates of the
    /// current local selection. `region` is the world-space projection of the
    /// tactical screen rectangle; `None` is the across-map pass. Template
    /// equivalence is evaluated inside this world and never crosses into the
    /// client as object/template state.
    pub fn matching_units_for_current_selection(
        &self,
        player_id: Int,
        region: Option<&crate::common::IRegion2D>,
    ) -> Option<ClientMatchingUnits> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let mut templates = Vec::new();
        let mut template_names = HashSet::new();
        let mut is_car_bomb = false;

        for id in &selected {
            let seed = registry.with_object(*id, |object| {
                if object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id) {
                    is_car_bomb |= object.test_status(crate::common::ObjectStatusTypes::IsCarBomb);
                    if template_names.insert(object.get_template_name().to_string()) {
                        templates.push(Arc::clone(object.get_template()));
                    }
                }
            });
            if seed.is_none() {
                continue;
            }
        }

        if templates.is_empty() {
            return Some(ClientMatchingUnits {
                has_local_seed: false,
                object_ids: Vec::new(),
            });
        }

        let selected_set: HashSet<ObjectID> = selected.iter().copied().collect();
        let object_ids = registry
            .get_all_object_ids()
            .into_iter()
            .filter(|id| {
                if selected_set.contains(id) {
                    return false;
                }
                registry
                    .with_object(*id, |object| {
                        if object.get_controlling_player_id().map(|owner| owner as Int)
                            != Some(player_id)
                            || !object.is_selectable()
                            || object.is_contained()
                            || !object.is_mass_selectable()
                            || object.is_off_map()
                        {
                            return false;
                        }
                        if let Some(region) = region {
                            let pos = object.get_position();
                            if pos.x < region.lo.x as Real
                                || pos.x > region.hi.x as Real
                                || pos.y < region.lo.y as Real
                                || pos.y > region.hi.y as Real
                            {
                                return false;
                            }
                        }
                        templates.iter().any(|template| {
                            template.is_equivalent_to(object.get_template().as_ref())
                        }) || (is_car_bomb
                            && object.test_status(crate::common::ObjectStatusTypes::IsCarBomb))
                    })
                    .unwrap_or(false)
            })
            .collect();

        Some(ClientMatchingUnits {
            has_local_seed: true,
            object_ids,
        })
    }

    /// C++ `areSelectedObjectsControllable` using this world's controller
    /// facts. The legacy Rust manager stores IDs unordered; this preserves the
    /// existing first-ID behavior rather than inventing selection ordering.
    pub fn selected_objects_controllable(&self, player_id: Int) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let Some(first) = selected.first() else {
            return Some(false);
        };
        Some(
            self.stores
                .object_registry()
                .with_object(*first, |object| {
                    object.get_controlling_player_id().map(|owner| owner as Int) == Some(player_id)
                })
                .unwrap_or(false),
        )
    }

    /// C++ `isAnySelectedKindOf` / `isAllSelectedKindOf` against this world's
    /// object templates. Missing objects are skipped exactly as the prior
    /// client-side lookup skipped registry misses; empty selections preserve
    /// C++'s false-for-any / true-for-all loop results.
    pub fn selected_objects_kind_of(
        &self,
        player_id: Int,
        kind_of: KindOf,
        require_all: bool,
    ) -> Option<bool> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        let matches = selected.iter().map(|id| {
            registry
                .with_object(*id, |object| object.is_kind_of(kind_of))
                .unwrap_or(false)
        });
        Some(if require_all {
            matches.into_iter().all(|value| value)
        } else {
            matches.into_iter().any(|value| value)
        })
    }

    /// First selected dozer in this world, falling back to the first selected
    /// object as the legacy placement helper did. The outer `None` means the
    /// player selection itself is unavailable; `Some(None)` means no selection.
    pub fn selected_builder_or_first(&self, player_id: Int) -> Option<Option<ObjectID>> {
        let selected = self.selected_ids(player_id)?;
        let registry = self.stores.object_registry();
        for id in &selected {
            let is_dozer = registry
                .with_object(*id, |object| object.is_kind_of(KindOf::Dozer))
                .unwrap_or(false);
            if is_dozer {
                return Some(Some(*id));
            }
        }
        Some(selected.first().copied())
    }
}

/// Narrow local/observer player status input exposed to GameClient UI for one
/// admitted logic world.
///
/// The port returns plain frozen values rather than lending `Player` or the
/// roster across the client boundary. Lookup still follows the legacy order:
/// resolve the player handle in the world's roster, release that roster lock,
/// then read the player. No active-world roster is consulted when a player or
/// value is absent.
#[derive(Clone)]
pub struct ClientPlayerStatusPort {
    players: Arc<RwLock<crate::player::PlayerList>>,
}

impl ClientPlayerStatusPort {
    pub(crate) fn new(players: Arc<RwLock<crate::player::PlayerList>>) -> Self {
        Self { players }
    }

    fn player(
        &self,
        index: crate::player::PlayerIndex,
    ) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players
            .read()
            .ok()
            .and_then(|list| list.get_player(index).cloned())
    }

    fn local_player(&self) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned())
    }

    fn money_and_power(
        player: Option<Arc<RwLock<crate::player::Player>>>,
    ) -> Option<(i32, i32, i32)> {
        let player = player?;
        let player = player.read().ok()?;
        let energy = player.get_energy();
        Some((
            player.get_money().count_money() as i32,
            energy.production(),
            energy.consumption(),
        ))
    }

    /// Money plus produced/consumed power for an explicit observer target.
    pub fn player_money_and_power(
        &self,
        index: crate::player::PlayerIndex,
    ) -> Option<(i32, i32, i32)> {
        Self::money_and_power(self.player(index))
    }

    /// Money plus produced/consumed power for this world's local player.
    pub fn local_money_and_power(&self) -> Option<(i32, i32, i32)> {
        Self::money_and_power(self.local_player())
    }

    /// C++ local `Player::getSciencePurchasePoints` for UI flashing.
    pub fn local_science_purchase_points(&self) -> Option<i32> {
        self.local_player()?
            .read()
            .ok()
            .map(|player| player.get_science_purchase_points() as i32)
    }

    /// C++ local `Player::isPlayerObserver` for control-bar scheme selection.
    pub fn local_player_is_observer(&self) -> Option<bool> {
        self.local_player()?
            .read()
            .ok()
            .map(|player| player.is_player_observer())
    }

    /// C++ `ThePlayerList->getLocalPlayer()->getPlayerIndex()` input for UI
    /// visibility checks. The raw roster index is returned, including the
    /// legacy invalid sentinel, so callers preserve the original comparison.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        self.players
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
    }

    /// Player indicator color for an explicit roster index in this world.
    pub fn player_color(&self, index: crate::player::PlayerIndex) -> Option<Color> {
        self.player(index)?
            .read()
            .ok()
            .map(|player| player.get_player_color())
    }

    /// Local player indicator color, selecting the night color exactly where
    /// the legacy caller did.
    pub fn local_indicator_color(&self, night: bool) -> Option<Color> {
        self.local_player()?.read().ok().map(|player| {
            if night {
                player.get_player_night_color()
            } else {
                player.get_player_color()
            }
        })
    }
}

/// Narrow observer-target state pinned to one admitted logic world.
///
/// The port carries only the frozen player index (`None` for no target); it
/// never lends the ControlBar, UI, roster, or backing `WorldServices` across
/// the client boundary.
#[derive(Clone)]
pub struct ClientObserverTargetPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverTargetPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn observer_look_at(&self) -> Option<i32> {
        *self
            .stores
            .client_visuals()
            .observer_look_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_observer_look_at(&self, target: Option<i32>) {
        *self
            .stores
            .client_visuals()
            .observer_look_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = target;
    }
}

/// Narrow observer audio view state pinned to one admitted logic world.
///
/// The port carries only frozen camera/listener inputs. It never lends the
/// receiving `View`, `GameClient`, or backing `WorldServices` across the
/// client boundary.
#[derive(Clone)]
pub struct ClientObserverAudioViewPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverAudioViewPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn observer_audio_view(&self) -> Option<ObserverAudioViewState> {
        *self
            .stores
            .client_visuals()
            .observer_audio_view
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_observer_audio_view(&self, state: ObserverAudioViewState) {
        *self
            .stores
            .client_visuals()
            .observer_audio_view
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(state);
    }
}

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

/// Game client bridge for drawables/scorch marks and visual effects
pub struct TheGameClient;

impl TheGameClient {
    pub fn get() -> Option<&'static Self> {
        static CLIENT: TheGameClient = TheGameClient;
        Some(&CLIENT)
    }

    /// Synchronize the client frame counter with the logic frame.
    ///
    /// ## C++ Reference: GameLogic.cpp line 3596
    /// C++: TheGameClient->setFrame(now);
    pub fn set_frame(&self, _frame: UnsignedInt) {
        // In the full implementation, this would sync the drawable/camera
        // frame counter so client-side animations and effects advance
        // in lock-step with the simulation. The current Rust client-side
        // does not maintain a separate frame counter.
        let _ = _frame; // suppress unused warning until full implementation
    }

    fn terrain_unit_moved_info(object: &Object, frame: u32) -> TerrainUnitMovedInfo {
        let pos = *object.get_position();
        let (dir_x, dir_y) = object.get_unit_direction_vector_2d();
        let geom = object.get_geometry_info();
        TerrainUnitMovedInfo {
            object_id: object.get_id() as u32,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            dir_x,
            dir_y,
            major_radius: geom.get_major_radius(),
            minor_radius: geom.get_minor_radius(),
            is_box: false,
            crusher_level: object.get_crusher_level() as i32,
            immobile: object.is_kind_of(crate::common::KindOf::Immobile),
            frame,
        }
    }

    fn dispatch_terrain_unit_moved(&self, info: TerrainUnitMovedInfo) {
        if let Some(hook) = get_terrain_unit_moved_hook() {
            hook(info);
        }
    }

    /// Notify the renderer immediately using the object already owned by the
    /// caller. This avoids reacquiring the registry lock when movement occurs
    /// under that object's write guard. The hook remains synchronous and may
    /// run while that guard is held; callbacks must not re-enter the same object.
    pub fn notify_terrain_object_moved_from(&self, object: &Object) {
        let info = Self::terrain_unit_moved_info(object, TheGameLogic::get_frame());
        self.dispatch_terrain_unit_moved(info);
    }

    /// Notify by ID for callers that do not already own the object.
    pub fn notify_terrain_object_moved(&self, object_id: ObjectID) {
        // C++ W3DGameClient.cpp:202 dispatches unitMoved synchronously.
        let Some(info) = OBJECT_REGISTRY.with_object(object_id, |object| {
            Self::terrain_unit_moved_info(object, TheGameLogic::get_frame())
        }) else {
            return;
        };
        self.dispatch_terrain_unit_moved(info);
    }
    /// C++ `W3DGameClient::createRayEffectByTemplate` visuals from W3DLaserDraw.
    pub fn ray_effect_template_visuals(template_name: &str) -> Option<RayEffectTemplateVisuals> {
        let template = TheThingFactory::find_template(template_name)?;
        laser_visuals_from_thing_template(template.as_ref())
    }

    /// C++ `TheThingFactory->newDrawable` + midpoint + `initLaser`.
    pub fn create_ray_effect_drawable(
        &self,
        template_name: &str,
        start: &Coord3D,
        end: &Coord3D,
    ) -> Option<u32> {
        let template = TheThingFactory::find_template(template_name)?;
        let id = self.create_drawable(template.as_ref());
        if id == 0 {
            return None;
        }
        let mid = Coord3D::new(
            (end.x - start.x) * 0.5 + start.x,
            (end.y - start.y) * 0.5 + start.y,
            (end.z - start.z) * 0.5 + start.z,
        );
        self.set_drawable_position(id, &mid);
        self.init_drawable_laser(id, start, end, 0);
        Some(id)
    }

    /// C++ `W3DGameClient::createRayEffectByTemplate` visuals from the
    /// explicit receiving world's ThingFactory namespace.
    pub fn ray_effect_template_visuals_in(
        stores: &crate::system::engine_stores::WorldServices,
        template_name: &str,
    ) -> Option<RayEffectTemplateVisuals> {
        let template = TheThingFactory::find_template_in(stores.common(), template_name)?;
        laser_visuals_from_thing_template(template.as_ref())
    }

    /// C++ `TheThingFactory->newDrawable` + midpoint + `initLaser`, all in
    /// the explicitly supplied receiving world.
    pub fn create_ray_effect_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        template_name: &str,
        start: &Coord3D,
        end: &Coord3D,
    ) -> Option<u32> {
        let template = TheThingFactory::find_template_in(stores.common(), template_name)?;
        let id = Self::create_drawable_in(stores, template.as_ref());
        if id == 0 {
            return None;
        }
        let mid = Coord3D::new(
            (end.x - start.x) * 0.5 + start.x,
            (end.y - start.y) * 0.5 + start.y,
            (end.z - start.z) * 0.5 + start.z,
        );
        Self::set_drawable_position_in(stores, id, &mid);
        Self::init_drawable_laser_in(stores, id, start, end, 0);
        Some(id)
    }

    fn set_drawable_position_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        position: &Coord3D,
    ) {
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.position = *position;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_transform(Matrix3D::from_translation(*position));
                }
            }
        }
    }

    /// C++ `LaserUpdate::initLaser` in the explicit receiving world.
    fn init_drawable_laser_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        start: &Coord3D,
        end: &Coord3D,
        growth_frames: i32,
    ) {
        let visuals = stores.client_visuals();
        {
            let mut map = visuals.drawables.lock().unwrap();
            if let Some(state) = map.get_mut(&id) {
                state.beam_start = Some(*start);
                state.beam_end = Some(*end);
                if growth_frames != 0 {
                    state.laser_growth_frames = Some(growth_frames);
                    state.laser_growth_start_frame = Some(stores.logic_frame());
                }
            }
        }

        let Some(drawable) = Self::get_drawable_arc_in(stores, id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.init_laser(
                        None,
                        None,
                        Some(start.to_array()),
                        Some(end.to_array()),
                        String::new(),
                        growth_frames,
                    );
                }
            });
        }
    }

    pub fn create_drawable(&self, template: &dyn crate::common::ThingTemplate) -> u32 {
        Self::create_drawable_in(&crate::system::engine_stores::active_services(), template)
    }

    pub fn create_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        template: &dyn crate::common::ThingTemplate,
    ) -> u32 {
        let visuals = stores.client_visuals();
        let id = Drawable::allocate_drawable_id_in(stores);
        let beam_width = template
            .as_any()
            .downcast_ref::<EngineThingTemplateAdapter>()
            .and_then(|adapter| {
                adapter.draw_modules.iter().find_map(|entry| {
                    if entry.name.as_str().eq_ignore_ascii_case("W3DLaserDraw") {
                        entry
                            .data
                            .read()
                            .as_any()
                            .downcast_ref::<W3DLaserDrawModuleData>()
                            .map(|data| data.outer_beam_width * 0.5)
                    } else {
                        None
                    }
                })
            });

        let model_name = template.get_model_name().to_string();
        let drawable_type = if template.is_kind_of(KindOf::Structure) {
            DrawableType::Static
        } else {
            DrawableType::Animated
        };
        let mut drawable = Drawable::new(id, INVALID_ID, model_name, drawable_type);
        drawable.bind_visual_owner(ClientVisualHandle::new(Arc::clone(stores)).downgrade());
        let drawable = Arc::new(RwLock::new(drawable));

        let module_thing: Arc<dyn ModuleThing> = Arc::new(DrawableThingHandle::new(&drawable));
        let mut drawable_modules: Vec<(
            ModuleInterfaceType,
            AsciiString,
            AsciiString,
            game_engine::common::thing::module::ModuleDataHandle,
            Box<dyn Module>,
        )> = Vec::new();

        {
            let factory_guard = stores.common().module_factory.lock();
            if let Some(factory) = factory_guard.as_ref() {
                for entry in template.get_draw_module_info().iter() {
                    let module_name = entry.name.clone();
                    let module_data = entry.data.clone();
                    let module_data_for_entry = module_data.clone();
                    let interface_mask = entry.interface_flags();

                    if factory.find_module_interface_mask(&module_name, ModuleType::Draw)
                        == ModuleInterfaceType::NONE
                    {
                        continue;
                    }

                    if let Ok(module) = factory.new_module(
                        module_thing.clone(),
                        &module_name,
                        module_data,
                        ModuleType::Draw,
                    ) {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                }

                for entry in template.get_client_update_module_info().iter() {
                    let module_name = entry.name.clone();
                    let module_data = entry.data.clone();
                    let module_data_for_entry = module_data.clone();
                    let interface_mask = entry.interface_flags();

                    if factory.find_module_interface_mask(&module_name, ModuleType::ClientUpdate)
                        == ModuleInterfaceType::NONE
                    {
                        continue;
                    }

                    if let Ok(module) = factory.new_module(
                        module_thing.clone(),
                        &module_name,
                        module_data,
                        ModuleType::ClientUpdate,
                    ) {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                }
            }
        }

        if !drawable_modules.is_empty() {
            if let Ok(mut guard) = drawable.write() {
                for (interface_mask, name, tag, module_data, module) in drawable_modules {
                    let _ = guard.add_module(interface_mask, name, tag, module_data, module);
                }
            }
        }
        let mut map = visuals.drawables.lock().unwrap();
        map.insert(
            id,
            DrawableState {
                template_name: template.get_name().to_string(),
                indicator_color: Color::default(),
                position: Coord3D::ZERO,
                orientation: 0.0,
                shroud_status_object_id: INVALID_ID,
                beam_start: None,
                beam_end: None,
                beam_width,
                laser_growth_frames: None,
                laser_growth_start_frame: None,
                projectile_stream: None,
                drawable: Some(Arc::clone(&drawable)),
                expiration_frame: None,
            },
        );
        id
    }
}

fn laser_visuals_from_thing_template(
    template: &dyn crate::common::ThingTemplate,
) -> Option<RayEffectTemplateVisuals> {
    template
        .as_any()
        .downcast_ref::<EngineThingTemplateAdapter>()
        .and_then(|adapter| {
            adapter.draw_modules.iter().find_map(|entry| {
                if !entry.name.as_str().eq_ignore_ascii_case("W3DLaserDraw") {
                    return None;
                }
                let guard = entry.data.read();
                let data = guard.as_any().downcast_ref::<W3DLaserDrawModuleData>()?;
                let a = if data.outer_color.a == 0 {
                    1.0
                } else {
                    data.outer_color.a as f32 / 255.0
                };
                Some(RayEffectTemplateVisuals {
                    outer_beam_width: data.outer_beam_width.max(0.05),
                    color: [
                        data.outer_color.r as f32 / 255.0,
                        data.outer_color.g as f32 / 255.0,
                        data.outer_color.b as f32 / 255.0,
                        a,
                    ],
                    texture_name: data.texture_name.to_string(),
                    max_intensity_frames: data.max_intensity_frames,
                    fade_frames: data.fade_frames,
                })
            })
        })
}

impl TheGameClient {
    pub fn destroy_drawable(&self, id: u32) {
        Self::destroy_drawable_in(&crate::system::engine_stores::active_services(), id);
    }

    pub fn destroy_drawable_in(stores: &Arc<crate::system::engine_stores::WorldServices>, id: u32) {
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
            let mut map = visuals.drawables.lock().unwrap();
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

        if let Some(object_id) = removed_drawable {
            if object_id != INVALID_ID {
                visuals.model_draw_frames.lock().unwrap().remove(&object_id);
            }
        }

        let mut tree_map = visuals.terrain_trees.lock().unwrap();
        let removed = tree_map.remove(&id).is_some();
        drop(tree_map);

        if removed {
            let hook = stores
                .terrain_tree_hook()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(hook) = hook {
                hook(TerrainTreeEvent::Remove(id));
            }
        }
    }

    pub fn set_drawable_indicator_color(&self, id: u32, color: Color) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.indicator_color = color;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_indicator_color(color);
                }
            }
        }
    }

    pub fn set_drawable_position(&self, id: u32, position: &Coord3D) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.position = *position;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_transform(Matrix3D::from_translation(*position));
                }
            }
        }
    }

    pub fn set_drawable_orientation(&self, id: u32, orientation: Real) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.orientation = orientation;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    let translation = guard.get_position();
                    let rotation = glam::Quat::from_rotation_z(orientation);
                    let transform = Matrix3D::from_scale_rotation_translation(
                        glam::Vec3::ONE,
                        rotation,
                        glam::Vec3::new(translation.x, translation.y, translation.z),
                    );
                    guard.set_transform(transform);
                }
            }
        }
    }

    pub fn set_drawable_hidden(&self, id: u32, hidden: bool) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    let _ = guard.set_drawable_hidden(hidden);
                }
            }
        }
    }

    pub fn set_drawable_shroud_status_object_id(&self, id: u32, object_id: ObjectID) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.shroud_status_object_id = object_id;
        }
    }

    pub fn set_drawable_beam(&self, id: u32, start: &Coord3D, end: &Coord3D) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.beam_start = Some(*start);
            state.beam_end = Some(*end);
        }
    }

    /// C++ `LaserUpdate::initLaser` on the drawable ClientUpdate module.
    pub fn init_drawable_laser(&self, id: u32, start: &Coord3D, end: &Coord3D, growth_frames: i32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        {
            let mut map = visuals.drawables.lock().unwrap();
            if let Some(state) = map.get_mut(&id) {
                state.beam_start = Some(*start);
                state.beam_end = Some(*end);
                if growth_frames != 0 {
                    state.laser_growth_frames = Some(growth_frames);
                    state.laser_growth_start_frame = Some(TheGameLogic::get_frame());
                }
            }
        }

        let Some(drawable) = self.get_drawable_arc(id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.init_laser(
                        None,
                        None,
                        Some(start.to_array()),
                        Some(end.to_array()),
                        String::new(),
                        growth_frames,
                    );
                }
            });
        }
    }

    /// C++ `LaserUpdate::setDecayFrames` on the drawable ClientUpdate module.
    pub fn set_drawable_laser_decay_frames(&self, id: u32, decay_frames: u32) {
        let Some(drawable) = self.get_drawable_arc(id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.set_decay_frames(decay_frames);
                }
            });
        }
    }

    /// C++ `LaserUpdate::getCurrentLaserRadius`.
    pub fn get_current_laser_radius(&self, id: u32) -> Option<Real> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let (template_width, growth_frames, growth_start) = {
            let map = visuals.drawables.lock().ok()?;
            let state = map.get(&id)?;
            (
                state.beam_width.unwrap_or(1.0),
                state.laser_growth_frames,
                state.laser_growth_start_frame,
            )
        };

        if let Some(drawable) = self.get_drawable_arc(id) {
            if let Ok(guard) = drawable.read() {
                for module in guard.modules() {
                    let mut scale = None;
                    module.with_module(|module| {
                        if let Some(client_update) = module.get_client_update_interface() {
                            client_update.client_update();
                        }
                        if let Some(laser) = module.get_laser_update_interface() {
                            scale = Some(laser.get_width_scale());
                        }
                    });
                    if let Some(scale) = scale {
                        return Some(template_width * scale);
                    }
                }
            }
        }

        Some(template_width * laser_width_scalar(growth_frames, growth_start))
    }

    pub fn set_drawable_projectile_stream(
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
        let mut map = visuals.drawables.lock().unwrap();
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

    pub fn get_drawable_projectile_stream(&self, id: u32) -> Option<ProjectileStreamState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id)
            .and_then(|state| state.projectile_stream.clone())
    }

    /// Begin a new C++ `Drawable::draw()` bridge frame for one bound object.
    ///
    /// This clears the previous committed records before the hidden early-out
    /// in `Drawable::draw`, so stale model output cannot survive a hidden,
    /// stealth, or shroud-suppressed frame.
    pub fn begin_object_model_draw_frame(&self, object_id: ObjectID) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = None;
        frame.active = None;
        frame.committed.clear();
    }

    /// Start one actual DRAW-interface module invocation.  The outer drawable
    /// commits its active record only after that module has returned, allowing
    /// Truck/Police subclasses to refine their own base W3D result without
    /// overwriting an earlier module in the same frame.
    pub fn begin_active_object_model_draw(
        &self,
        object_id: ObjectID,
        source: ModelDrawSourceIdentity,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = Some(source);
        frame.active = None;
    }

    /// Replace the active result of the current draw-module invocation.
    /// Results without an enclosing `begin_active_object_model_draw` are
    /// discarded rather than creating an unbound, guessed association.
    pub fn set_active_object_model_draw(&self, object_id: ObjectID, model_draw: ModelDrawState) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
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
    pub fn with_active_object_model_draw<R>(
        &self,
        object_id: ObjectID,
        func: impl FnOnce(&mut ModelDrawState) -> R,
    ) -> Option<R> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }

        let mut frames = visuals.model_draw_frames.lock().ok()?;
        let frame = frames.get_mut(&object_id)?;
        frame.active.as_mut().map(func)
    }

    pub fn set_object_wheel_info(&self, object_id: ObjectID, info: DrawWheelInfo) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }
        if let Ok(mut map) = visuals.wheel_info.lock() {
            map.insert(object_id, info);
        }
    }

    pub fn get_object_wheel_info(&self, object_id: ObjectID) -> Option<DrawWheelInfo> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }
        visuals
            .wheel_info
            .lock()
            .ok()
            .and_then(|map| map.get(&object_id).copied())
    }

    /// Commit the active output after its enclosing draw module completes.
    pub fn commit_active_object_model_draw(&self, object_id: ObjectID, logic_drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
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
    pub fn object_model_draws(&self, object_id: ObjectID) -> Vec<ModelDrawState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return Vec::new();
        }

        visuals
            .model_draw_frames
            .lock()
            .ok()
            .and_then(|frames| frames.get(&object_id).map(|frame| frame.committed.clone()))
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
                object_guard.get_geometry_info().clone(),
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
    pub fn clear_object_model_draws(&self, object_id: ObjectID) {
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
            visuals.model_draw_frames.lock().unwrap().remove(&object_id);
        }
    }

    pub fn find_drawable_by_id(&self, id: u32) -> Option<DrawableState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id).cloned()
    }

    /// Wave 1006: dual-world residual — count of host drawable state entries.
    pub fn drawable_count(&self) -> usize {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        visuals.drawables.lock().ok().map(|m| m.len()).unwrap_or(0)
    }

    /// Client-only drawables (RallyPointMarker) keyed by leftover drawable state.
    pub fn leftover_drawables_named(&self, template: &str) -> Vec<(u32, DrawableState)> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let Ok(map) = visuals.drawables.lock() else {
            return Vec::new();
        };
        map.iter()
            .filter(|(_, state)| state.template_name.eq_ignore_ascii_case(template))
            .map(|(id, state)| (*id, state.clone()))
            .collect()
    }

    /// C++ `GameClient::xfer` objectless drawables (`objectID == INVALID_ID`).
    /// PUC beams, jet lock-on, Chinook ropes, prison visuals, and FX tracers
    /// live here rather than on a host Object.
    pub fn snapshot_objectless_drawables(&self) -> Vec<(u32, DrawableState)> {
        ClientVisualHandle::new(crate::system::engine_stores::active_services())
            .snapshot_objectless_drawables()
    }

    /// Drop objectless DRAWABLE_STATE rows so load can replace the C++ list.
    pub fn clear_objectless_drawables(&self) {
        let ids: Vec<u32> = self
            .snapshot_objectless_drawables()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            self.destroy_drawable(id);
        }
    }

    fn rekey_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        from: u32,
        to: u32,
    ) {
        let visuals = stores.client_visuals();
        if from == to || to == 0 {
            return;
        }
        let Ok(mut map) = visuals.drawables.lock() else {
            return;
        };
        let Some(mut state) = map.remove(&from) else {
            return;
        };
        if let Some(drawable) = state.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                guard.set_drawable_id(to);
            }
        }
        map.insert(to, state);
        let next = Drawable::get_drawable_id_counter();
        if to >= next {
            Drawable::set_drawable_id_counter(to.saturating_add(1).max(1));
        }
    }

    /// Recreate one objectless drawable at the saved DrawableID so leftover
    /// PUC / Jet / Chinook / Prison IDs rematch after load.
    pub fn restore_objectless_drawable(&self, saved_id: u32, state: &DrawableState) {
        Self::restore_objectless_drawable_in(
            &crate::system::engine_stores::active_services(),
            saved_id,
            state,
        );
    }

    fn restore_objectless_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        saved_id: u32,
        state: &DrawableState,
    ) {
        if saved_id == 0 || state.template_name.trim().is_empty() {
            return;
        }
        let exists = stores
            .client_visuals()
            .drawables
            .lock()
            .ok()
            .is_some_and(|map| map.contains_key(&saved_id));
        if !exists {
            let Some(template) = TheThingFactory::find_template(state.template_name.as_str())
            else {
                return;
            };
            let created = Self::create_drawable_in(stores, template.as_ref());
            if created == 0 {
                return;
            }
            if created != saved_id {
                Self::rekey_drawable_in(stores, created, saved_id);
            }
        }

        // Keep the C++ xfer restoration sequence: position transform first,
        // then orientation transform, followed by shroud/beam/lifetime fields.
        let Ok(mut map) = stores.client_visuals().drawables.lock() else {
            return;
        };
        let Some(restored) = map.get_mut(&saved_id) else {
            return;
        };
        restored.position = state.position;
        if let Some(drawable) = restored.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                guard.set_transform(Matrix3D::from_translation(state.position));
            }
        }
        restored.orientation = state.orientation;
        if let Some(drawable) = restored.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                let translation = guard.get_position();
                let rotation = glam::Quat::from_rotation_z(state.orientation);
                guard.set_transform(Matrix3D::from_scale_rotation_translation(
                    glam::Vec3::ONE,
                    rotation,
                    glam::Vec3::new(translation.x, translation.y, translation.z),
                ));
            }
        }
        restored.shroud_status_object_id = state.shroud_status_object_id;
        if let (Some(start), Some(end)) = (state.beam_start, state.beam_end) {
            restored.beam_start = Some(start);
            restored.beam_end = Some(end);
        }
        if let Some(frame) = state.expiration_frame {
            restored.expiration_frame = Some(frame);
        }
    }

    pub fn restore_objectless_drawables(
        &self,
        entries: impl IntoIterator<Item = (u32, DrawableState)>,
    ) {
        for (id, state) in entries {
            self.restore_objectless_drawable(id, &state);
        }
    }

    pub fn get_drawable_beam_width(&self, id: u32) -> Option<Real> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id).and_then(|state| state.beam_width)
    }

    pub fn get_drawable_arc(&self, id: u32) -> Option<Arc<RwLock<Drawable>>> {
        Self::get_drawable_arc_in(&crate::system::engine_stores::active_services(), id)
    }

    pub fn get_drawable_arc_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
    ) -> Option<Arc<RwLock<Drawable>>> {
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id)
            .and_then(|state| state.drawable.as_ref().cloned())
    }

    pub(crate) fn rekey_restored_drawable(
        stores: &crate::system::engine_stores::WorldServices,
        drawable: &Arc<RwLock<Drawable>>,
        provisional: u32,
    ) -> Result<(), &'static str> {
        let saved = drawable
            .read()
            .map_err(|_| "saved Drawable poisoned")?
            .get_drawable_id();
        if saved == provisional {
            return Ok(());
        }
        let mut drawables = stores
            .client_visuals()
            .drawables
            .lock()
            .map_err(|_| "Drawable index poisoned")?;
        let provisional_is_registered = drawables
            .get(&provisional)
            .and_then(|state| state.drawable.as_ref())
            .is_some_and(|registered| Arc::ptr_eq(registered, drawable));
        if saved == INVALID_ID {
            if provisional_is_registered {
                drawables.remove(&provisional);
            }
            return Ok(());
        }
        if !provisional_is_registered || drawables.contains_key(&saved) {
            drop(drawables);
            drawable
                .write()
                .map_err(|_| "saved Drawable poisoned")?
                .set_drawable_id(provisional);
            return Err("Drawable index cannot replace provisional identity");
        }
        let state = drawables
            .remove(&provisional)
            .expect("validated provisional Drawable");
        drawables.insert(saved, state);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn register_drawable_arc_for_test(&self, id: u32, drawable: Arc<RwLock<Drawable>>) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let position = drawable
            .read()
            .ok()
            .map(|guard| guard.get_position())
            .unwrap_or(Coord3D::ZERO);
        let mut map = visuals.drawables.lock().unwrap();
        map.insert(
            id,
            DrawableState {
                template_name: "TestDrawable".to_string(),
                indicator_color: Color::default(),
                position,
                orientation: 0.0,
                shroud_status_object_id: INVALID_ID,
                beam_start: None,
                beam_end: None,
                beam_width: None,
                laser_growth_frames: None,
                laser_growth_start_frame: None,
                projectile_stream: None,
                drawable: Some(drawable),
                expiration_frame: None,
            },
        );
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` reads `getDrawable()` current
    /// pose (`W3DTreeDraw.cpp:115-127`). Prefer a non-blocking drawable read so
    /// a caller already holding the drawable write lock (set_transform) can
    /// still fall back to the last bridged DRAWABLE_STATE pose.
    pub fn drawable_pose_for_tree(&self, id: u32) -> Option<(Coord3D, Real, Real)> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if id == INVALID_ID {
            return None;
        }
        let map = visuals.drawables.lock().ok()?;
        let state = map.get(&id)?;
        if let Some(drawable) = state.drawable.as_ref() {
            if let Ok(guard) = drawable.try_read() {
                let pos = guard.get_position();
                let transform = guard.get_transform_matrix();
                let (_, rotation, _) = transform.to_scale_rotation_translation();
                let (_, _, angle) = rotation.to_euler(glam::EulerRot::XYZ);
                let scale = guard.get_instance_scale();
                return Some((pos, angle, scale));
            }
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
        let mut map = visuals.drawables.lock().unwrap();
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

    pub fn set_drawable_expiration_date(&self, id: u32, frame: UnsignedInt) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.expiration_frame = Some(frame);
        }
    }

    pub fn set_drawable_expiration_date_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        frame: UnsignedInt,
    ) {
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.expiration_frame = Some(frame);
        }
    }

    pub fn update_drawables(&self, frame: UnsignedInt) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        let expired: Vec<u32> = map
            .iter()
            .filter_map(|(id, state)| {
                if let Some(expiration) = state.expiration_frame {
                    if frame >= expiration {
                        return Some(*id);
                    }
                }
                None
            })
            .collect();

        for id in expired {
            map.remove(&id);
            let removed_tree = {
                let mut tree_map = visuals.terrain_trees.lock().unwrap();
                tree_map.remove(&id).is_some()
            };
            if removed_tree {
                if let Some(hook) = get_terrain_tree_hook() {
                    hook(TerrainTreeEvent::Remove(id));
                }
            }
        }
    }

    pub fn add_scorch(&self, _pos: &Coord3D, _size: Real, _scorch_type: i32) {
        if let Some(hook) = get_scorch_hook() {
            hook(_pos, _size, _scorch_type);
        }
    }

    pub fn get_animation_duration_ms(&self, animation_name: &str) -> Option<Real> {
        let hook = get_animation_metadata_hook()?;
        if animation_name.trim().is_empty() {
            return None;
        }
        hook(animation_name)
    }

    pub fn add_tree(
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

        let mut tree_map = visuals.terrain_trees.lock().unwrap();
        tree_map.insert(drawable_id, registration.clone());
        drop(tree_map);

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Add(registration));
        }
    }

    pub fn remove_tree(&self, drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if drawable_id == INVALID_ID {
            return;
        }

        if let Ok(mut tree_map) = visuals.terrain_trees.lock() {
            tree_map.remove(&drawable_id);
        }

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Remove(drawable_id));
        }
    }

    pub fn get_registered_tree(&self, drawable_id: u32) -> Option<TerrainTreeRegistration> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let tree_map = visuals.terrain_trees.lock().ok()?;
        tree_map.get(&drawable_id).cloned()
    }
}

#[cfg(test)]
mod model_draw_bridge_tests {
    use super::*;

    fn source(ordinal: u32, name: &str) -> ModelDrawSourceIdentity {
        ModelDrawSourceIdentity {
            runtime_draw_ordinal: ordinal,
            module_name: name.to_string(),
            module_tag: format!("{name}Tag"),
            module_tag_name_key: ordinal + 100,
        }
    }

    fn state(model_name: &str) -> ModelDrawState {
        ModelDrawState {
            source: Default::default(),
            logic_drawable_id: 0,
            model_name: model_name.to_string(),
            world_transform: Matrix3D::IDENTITY,
            render_object_scale: Some(1.0),
            render_object_color: Some(0),
            condition_flags_bits: 0,
            bone_overrides: Vec::new(),
            animation_name: None,
            animation_time: 0.0,
            animation_mode: 0,
            mesh_uv_overrides: Vec::new(),
            sub_object_visibility: Vec::new(),
            weapon_bone_bindings: Default::default(),
        }
    }

    #[test]
    fn object_keyed_model_draw_state_never_conflates_drawable_id() {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_001;
        let unrelated_client_drawable_id = 42;
        client.clear_object_model_draws(object_id);

        client.begin_object_model_draw_frame(object_id);
        client.begin_active_object_model_draw(object_id, source(0, "W3DModelDraw"));
        client.set_active_object_model_draw(object_id, state("BridgeTank"));
        client.commit_active_object_model_draw(object_id, 777);

        let committed = client.object_model_draws(object_id);
        assert_eq!(committed.len(), 1);
        assert_eq!(committed[0].model_name, "BridgeTank");
        assert_eq!(committed[0].logic_drawable_id, 777);
        assert_eq!(committed[0].source.runtime_draw_ordinal, 0);
        assert!(
            visuals
                .drawables
                .lock()
                .expect("drawable state")
                .get(&unrelated_client_drawable_id)
                .is_none(),
            "object-keyed W3D output must not manufacture a client-DrawableID entry"
        );

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn draw_modules_commit_in_order_and_wrappers_only_mutate_active_state() {
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_002;
        client.clear_object_model_draws(object_id);
        client.begin_object_model_draw_frame(object_id);

        client.begin_active_object_model_draw(object_id, source(0, "First"));
        client.set_active_object_model_draw(object_id, state("FirstModel"));
        client.commit_active_object_model_draw(object_id, 501);

        client.begin_active_object_model_draw(object_id, source(1, "Second"));
        client.set_active_object_model_draw(object_id, state("SecondModel"));
        let mutated = client.with_active_object_model_draw(object_id, |active| {
            active.animation_time = 0.75;
        });
        assert_eq!(mutated, Some(()));
        client.commit_active_object_model_draw(object_id, 501);

        let committed = client.object_model_draws(object_id);
        assert_eq!(committed.len(), 2);
        assert_eq!(committed[0].model_name, "FirstModel");
        assert_eq!(committed[0].animation_time, 0.0);
        assert_eq!(committed[1].model_name, "SecondModel");
        assert_eq!(committed[1].animation_time, 0.75);
        assert_eq!(committed[1].source.runtime_draw_ordinal, 1);

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn beginning_hidden_or_empty_frame_clears_previous_model_output() {
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_003;
        client.clear_object_model_draws(object_id);

        client.begin_object_model_draw_frame(object_id);
        client.begin_active_object_model_draw(object_id, source(0, "Visible"));
        client.set_active_object_model_draw(object_id, state("VisibleModel"));
        client.commit_active_object_model_draw(object_id, 502);
        assert_eq!(client.object_model_draws(object_id).len(), 1);

        // Drawable::draw invokes this before its hidden/stealth/shroud return.
        client.begin_object_model_draw_frame(object_id);
        assert!(client.object_model_draws(object_id).is_empty());

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn drawable_pose_for_tree_prefers_seeded_bridge_state() {
        // C++ W3DTreeDraw::reactToTransformChange reads getDrawable() pose
        // (W3DTreeDraw.cpp:115-127). The live Rust module looks up this bridge.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7101;
        let location = Coord3D::new(8.0, 9.0, 1.0);
        client.seed_drawable_pose_for_test(drawable_id, location, 1.25);

        let pose = client
            .drawable_pose_for_tree(drawable_id)
            .expect("seeded tree pose");
        assert_eq!(pose.0, location);
        assert_eq!(pose.1, 1.25);
        assert_eq!(pose.2, 1.0);
        assert!(client.drawable_pose_for_tree(INVALID_ID).is_none());
    }
}

#[cfg(test)]
mod radius_cursor_port_tests {
    use super::*;
    use crate::commands::selection::{ObjectInfo, ObjectKind, ObjectLookup, SelectionType};
    use crate::common::{DefaultThingTemplate, KindOf};
    use crate::system::engine_stores::{new_world_services, with_world_services};

    fn add_roster_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        index: crate::player::PlayerIndex,
        color: Color,
    ) {
        let mut player = crate::player::Player::new_for_world(index, world);
        player.set_colors(color, color);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
    }

    fn owned_object(id: ObjectID, controller: UnsignedInt) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new("RadiusCursorPortObject".into());
        template.add_kind_of(KindOf::AlwaysVisible);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("RadiusCursorPortTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.write().unwrap().set_team(Some(team)).unwrap();
        object
    }

    fn admit_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        object: &Arc<RwLock<crate::object::Object>>,
    ) {
        with_world_services(world, || {
            crate::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
        });
    }

    fn controlled_test_object(id: ObjectID, controller: UnsignedInt) -> crate::object::Object {
        let mut object = crate::object::Object::new_test(id, 100.0);
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("PendingValidationTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.set_team(Some(team)).unwrap();
        object
    }

    fn weapon_validation_source(
        id: ObjectID,
        controller: UnsignedInt,
        armed: bool,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut object = controlled_test_object(id, controller);
        if armed {
            let mut template = crate::weapon::WeaponTemplate::new(format!("PendingWeapon{id}"));
            template.primary_damage = 10.0;
            template.attack_range = 100.0;
            let mut set = crate::weapon::WeaponTemplateSet::new();
            set.set_weapon_template(crate::weapon::WeaponSlotType::Primary, Arc::new(template));
            object.weapon_set.add_weapon_template_set(set);
            object
                .refresh_weapon_set()
                .expect("install pending-validation weapon");
        }
        Arc::new(RwLock::new(object))
    }

    struct PendingReadyPowerModule {
        power_type: crate::object::special_power_types::SpecialPowerType,
        template: crate::object::special_power_template::SpecialPowerTemplate,
    }

    impl crate::modules::SpecialPowerModuleInterface for PendingReadyPowerModule {
        fn activate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
        fn can_activate(&self) -> bool {
            true
        }
        fn get_power_type(&self) -> u32 {
            self.power_type as u32
        }
        fn get_ready_frame(&self) -> u32 {
            0
        }
        fn is_ready(&self) -> bool {
            true
        }
        fn get_special_power_template(&self) -> Option<Arc<dyn std::any::Any>> {
            None
        }
        fn is_module_for_power(
            &self,
            template: &crate::object::special_power_template::SpecialPowerTemplate,
        ) -> bool {
            template.get_special_power_type() == self.power_type
        }
        fn get_power_name(&self) -> String {
            self.template.get_name().to_string()
        }
        fn get_percent_ready(&self) -> f32 {
            1.0
        }
        fn pause_countdown(&mut self, _pause: bool) {}
        fn mark_special_power_triggered(&mut self, _location: Option<&Coord3D>) {}
    }

    struct PendingReadyPowerBehavior {
        module: PendingReadyPowerModule,
    }

    impl crate::modules::BehaviorModuleInterface for PendingReadyPowerBehavior {
        fn get_special_power(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&mut self.module)
        }
        fn get_special_power_module_interface(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&mut self.module)
        }
        fn get_special_power_module_interface_const(
            &self,
        ) -> Option<&dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&self.module)
        }
    }

    fn special_power_validation_source(
        id: ObjectID,
        controller: UnsignedInt,
        power_type: crate::object::special_power_types::SpecialPowerType,
        ready: bool,
    ) -> (
        Arc<RwLock<crate::object::Object>>,
        crate::object::special_power_template::SpecialPowerTemplate,
    ) {
        let mut object = controlled_test_object(id, controller);
        let template = crate::object::special_power_template::SpecialPowerTemplate::new(
            format!("PendingValidationPower{power_type:?}"),
            9_700,
        )
        .with_power_type(power_type);
        if ready {
            object.set_special_power_available(power_type, true);
            let behavior: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(Mutex::new(PendingReadyPowerBehavior {
                    module: PendingReadyPowerModule {
                        power_type,
                        template: template.clone(),
                    },
                }));
            object.push_behavior_module_for_test(behavior);
        }
        (Arc::new(RwLock::new(object)), template)
    }

    fn cash_hack_target_object(id: ObjectID) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("PendingValidationTarget{id}"));
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Capturable);
        template.add_kind_of(KindOf::CashGenerator);
        let mut object = crate::object::Object::new_test(id, 100.0);
        object.set_template_for_test(Arc::new(template));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("PendingValidationTargetTeam{id}").into(),
            id.wrapping_add(2),
        )));
        object.set_team(Some(team)).unwrap();
        Arc::new(RwLock::new(object))
    }

    fn mark_enemy_relationship(
        source: &Arc<RwLock<crate::object::Object>>,
        target: &Arc<RwLock<crate::object::Object>>,
    ) {
        let (Some(source_team), Some(target_team)) = (
            source.read().unwrap().get_team(),
            target.read().unwrap().get_team(),
        ) else {
            panic!("validation objects must have teams");
        };
        let target_team_id = target_team.read().unwrap().get_id();
        source_team
            .write()
            .unwrap()
            .set_override_team_relationship(target_team_id, Relationship::Enemies);
    }

    #[test]
    fn pending_target_validation_weapon_position_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00A7_C590;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &weapon_validation_source(SOURCE_ID, 1, true));
        admit_object(&foreign, &weapon_validation_source(SOURCE_ID, 1, false));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_fire_weapon_can_target_position(
                Some(1),
                &selection,
                &Coord3D::ZERO,
                None,
                crate::weapon::WeaponSlotType::Primary,
            )
        });
        assert!(valid);
    }

    #[test]
    fn pending_target_validation_weapon_object_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00A7_C596;
        const TARGET_ID: ObjectID = 0x00A7_C597;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_source = weapon_validation_source(SOURCE_ID, 1, true);
        let foreign_source = weapon_validation_source(SOURCE_ID, 1, false);
        let owner_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&owner_source, &owner_target);
        admit_object(&owner, &owner_source);
        admit_object(&owner, &owner_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &cash_hack_target_object(TARGET_ID));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_fire_weapon_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                crate::weapon::WeaponSlotType::Primary,
            )
        });
        assert!(valid);
    }

    #[test]
    fn pending_target_validation_special_power_object_uses_owner_world_with_same_id_foreign_active()
    {
        const SOURCE_ID: ObjectID = 0x00A7_C591;
        const TARGET_ID: ObjectID = 0x00A7_C592;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::CashHack;
        let (owner_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        let (foreign_source, _) = special_power_validation_source(SOURCE_ID, 1, power_type, false);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        let owner_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&owner_source, &owner_target);
        admit_object(&owner, &owner_source);
        admit_object(&owner, &owner_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &cash_hack_target_object(TARGET_ID));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                template.get_id(),
                INVALID_ID,
                0,
            )
        });
        assert_eq!(valid, Some(true));
    }

    #[test]
    fn pending_target_validation_special_power_position_uses_owner_world_with_same_id_foreign_active()
     {
        const SOURCE_ID: ObjectID = 0x00A7_C593;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::SpySatellite;
        let (owner_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        let (foreign_source, _) = special_power_validation_source(SOURCE_ID, 1, power_type, false);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        admit_object(&owner, &owner_source);
        admit_object(&foreign, &foreign_source);
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_position(
                Some(1),
                &selection,
                &Coord3D::ZERO,
                template.get_id(),
                INVALID_ID,
                None,
                0,
            )
        });
        assert_eq!(valid, Some(true));
    }

    #[test]
    fn pending_target_validation_special_power_object_empty_owner_world_fails_closed() {
        const SOURCE_ID: ObjectID = 0x00A7_C594;
        const TARGET_ID: ObjectID = 0x00A7_C595;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::CashHack;
        let (foreign_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        let foreign_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&foreign_source, &foreign_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &foreign_target);
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                template.get_id(),
                INVALID_ID,
                0,
            )
        });
        assert_eq!(valid, Some(false));
    }

    #[test]
    fn owner_facts_use_the_port_world_with_same_id_in_a_foreign_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C501;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_color = Color::new(0x11, 0x22, 0x33, 0xff);
        let foreign_color = Color::new(0xdd, 0xcc, 0xbb, 0xff);
        add_roster_player(&owner, 1, owner_color);
        add_roster_player(&foreign, 1, foreign_color);

        admit_object(&owner, &owned_object(OBJECT_ID, 1));
        admit_object(&foreign, &owned_object(OBJECT_ID, 1));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let facts = with_world_services(&foreign, || {
            port.owner_facts(OBJECT_ID)
                .expect("owner object controller facts")
        });
        assert_eq!(facts.player_index, 1);
        assert_eq!(facts.player_color, owner_color);
    }

    fn selectable_owned_object(
        id: ObjectID,
        controller: UnsignedInt,
        position: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        cycling_object(
            id,
            controller,
            position,
            &[KindOf::AlwaysVisible, KindOf::Selectable],
        )
    }

    fn cycling_object(
        id: ObjectID,
        controller: UnsignedInt,
        position: Coord3D,
        kinds: &[KindOf],
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ExactSelectionObject{id}").into());
        for kind in kinds {
            template.add_kind_of(*kind);
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ExactSelectionTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        {
            let mut guard = object.write().unwrap();
            guard.set_team(Some(team)).unwrap();
            guard.set_position(&position).unwrap();
        }
        object
    }

    #[test]
    fn selection_region_mutation_uses_the_port_world_with_same_id_in_a_foreign_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C506;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let changed = with_world_services(&foreign, || {
            port.select_in_region(
                1,
                crate::common::IRegion2D::new(
                    crate::common::ICoord2D::new(0, 0),
                    crate::common::ICoord2D::new(20, 20),
                ),
                SelectionType::Replace,
            )
        });
        assert_eq!(changed, Some(true));
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_port_fail_closed_when_player_selection_is_uninitialized() {
        let owner = new_world_services();
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert_eq!(port.selected_objects(1), None);
        assert_eq!(port.clear_selection(1), None);
        assert_eq!(
            port.select_objects(1, vec![1], SelectionType::Replace),
            None
        );
    }

    #[test]
    fn control_group_helpers_use_the_port_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C507;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let added = with_world_services(&foreign, || {
            port.add_object_to_control_group(1, 3, OBJECT_ID)
        });
        assert_eq!(added, Some(()));
        assert_eq!(port.control_group_objects(1, 3), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_control_group_objects(3)
                .is_empty()
        );

        // Mirror InGameUI::select_control_group's narrow ID operations. Even
        // with the foreign world active, both the group read and replacement
        // selection mutation stay in the owner world.
        let changed = with_world_services(&foreign, || {
            let ids = port.control_group_objects(1, 3)?;
            port.select_objects(1, ids, SelectionType::Replace)
        });
        assert_eq!(changed, Some(true));
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_info_uses_owner_world_facts_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C508;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 2, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let info = with_world_services(&foreign, || {
            port.selection_info_for_new_selection(1, &[OBJECT_ID])
        })
        .expect("owner-world selection info");
        assert_eq!(info.new_count_mine, 1);
        assert_eq!(info.new_count_civilians, 0);
        assert_eq!(info.new_count_enemies, 0);
    }

    #[test]
    fn selection_info_fail_closed_without_foreign_initialized_player_fallback() {
        let owner = new_world_services();
        let foreign = new_world_services();
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(port.selection_info(1).is_none());
        assert!(port.selection_info_for_new_selection(1, &[1]).is_none());
        assert!(with_world_services(&foreign, || port.selection_info(1)).is_none());
    }

    fn voice_move_object(
        id: ObjectID,
        controller: UnsignedInt,
        event_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ExactVoiceObject{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.set_per_unit_sound(
            "VoiceMove",
            crate::common::audio::AudioEventRts::with_event_name(event_name),
        );
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ExactVoiceTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.write().unwrap().set_team(Some(team)).unwrap();
        object
    }

    #[test]
    fn voice_response_uses_the_port_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C509;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &voice_move_object(OBJECT_ID, 1, "OwnerVoiceMove"));
        admit_object(
            &foreign,
            &voice_move_object(OBJECT_ID, 1, "ForeignVoiceMove"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let response = with_world_services(&foreign, || {
            port.voice_response_event(
                &[OBJECT_ID],
                ClientVoiceCommand::Move,
                None,
                false,
                false,
                false,
            )
        });
        assert_eq!(
            response,
            Some(("OwnerVoiceMove".to_string(), OBJECT_ID)),
            "the exact owner object must supply the voice template"
        );
    }

    #[test]
    fn voice_response_empty_owner_world_is_authoritative_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50A;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &voice_move_object(OBJECT_ID, 1, "ForeignVoiceMove"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.voice_response_event(
                    &[OBJECT_ID],
                    ClientVoiceCommand::Move,
                    None,
                    false,
                    false,
                    false,
                )
            })
            .is_none()
        );
    }

    #[test]
    fn pending_target_relationship_uses_owner_world_team_facts_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50B;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::new(1, 1, 1, 255));
        add_roster_player(&owner, 2, Color::new(2, 2, 2, 255));
        add_roster_player(&foreign, 1, Color::new(3, 3, 3, 255));
        add_roster_player(&foreign, 2, Color::new(4, 4, 4, 255));
        if let Some(player) = owner.players().read().unwrap().get_player(1) {
            player
                .write()
                .unwrap()
                .set_player_relationship_by_index(2, crate::common::Relationship::Enemies);
        }

        admit_object(&owner, &owned_object(OBJECT_ID, 2));
        admit_object(&foreign, &owned_object(OBJECT_ID, 2));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let relationship = with_world_services(&foreign, || {
            port.player_relationship_to_object(1, OBJECT_ID)
        });
        assert_eq!(relationship, Some(crate::common::Relationship::Enemies));
    }

    #[test]
    fn pending_target_relationship_empty_owner_world_fails_closed_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50C;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::new(3, 3, 3, 255));
        add_roster_player(&foreign, 2, Color::new(4, 4, 4, 255));
        admit_object(&foreign, &owned_object(OBJECT_ID, 2));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.player_relationship_to_object(1, OBJECT_ID)
            })
            .is_none()
        );
    }

    struct SelectedLookup {
        id: ObjectID,
    }

    impl ObjectLookup for SelectedLookup {
        fn get_object_info(&self, id: ObjectID) -> Option<ObjectInfo> {
            (id == self.id).then(|| ObjectInfo {
                id,
                drawable_id: None,
                position: Coord3D::new(0.0, 0.0, 0.0),
                owner_id: 1,
                kind: ObjectKind::Vehicle,
                is_alive: true,
                is_selectable: true,
                is_controllable: true,
                is_crate: false,
                is_garrisonable_building: false,
            })
        }

        fn get_objects_in_region(&self, _: &crate::common::IRegion2D) -> Vec<ObjectID> {
            vec![self.id]
        }

        fn get_all_objects(&self) -> Vec<ObjectID> {
            vec![self.id]
        }

        fn get_object_position(&self, id: ObjectID) -> Option<Coord3D> {
            (id == self.id).then(|| Coord3D::new(0.0, 0.0, 0.0))
        }

        fn is_object_alive(&self, id: ObjectID) -> bool {
            id == self.id
        }

        fn is_object_visible_to_player(&self, _: Int, object_id: ObjectID) -> bool {
            object_id == self.id
        }

        fn is_object_detected_by_player(&self, _: Int, object_id: ObjectID) -> bool {
            object_id == self.id
        }

        fn get_object_owner(&self, id: ObjectID) -> Option<Int> {
            (id == self.id).then_some(1)
        }

        fn get_object_kind(&self, id: ObjectID) -> Option<ObjectKind> {
            (id == self.id).then_some(ObjectKind::Vehicle)
        }

        fn can_player_control(&self, player_id: Int, object_id: ObjectID) -> bool {
            player_id == 1 && object_id == self.id
        }

        fn player_relationship_to_object(
            &self,
            player_id: Int,
            object_id: ObjectID,
        ) -> crate::common::Relationship {
            if player_id == 1 && object_id == self.id {
                crate::common::Relationship::Allies
            } else {
                crate::common::Relationship::Neutral
            }
        }

        fn set_object_selected(&self, _: ObjectID, _: bool) {}
    }

    #[test]
    fn first_selection_uses_the_port_world_with_a_foreign_world_active() {
        const OWNER_OBJECT: ObjectID = 0x00A7_C502;
        const FOREIGN_OBJECT: ObjectID = 0x00A7_C503;
        let owner = new_world_services();
        let foreign = new_world_services();

        for (world, id) in [(&owner, OWNER_OBJECT), (&foreign, FOREIGN_OBJECT)] {
            let mut selection = world.selection().write().unwrap();
            selection.set_object_lookup(Arc::new(SelectedLookup { id }));
            selection.initialize_player(1);
            assert!(
                selection
                    .get_player_selection(1)
                    .unwrap()
                    .select_objects(vec![id], SelectionType::Replace)
            );
        }

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let selected = with_world_services(&foreign, || port.first_selected_object(1));
        assert_eq!(selected, Some(OWNER_OBJECT));
    }

    #[derive(Debug)]
    struct GuardRangeAi;

    impl crate::modules::AIUpdateInterface for GuardRangeAi {
        fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        fn is_moving(&self) -> bool {
            false
        }

        fn is_idle(&self) -> bool {
            true
        }

        fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
            Ok(())
        }
    }

    fn core_guard_object(
        id: ObjectID,
        runtime: &Arc<crate::system::engine_stores::EngineStores>,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, 1);
        {
            let mut guard = object.write().unwrap();
            guard.set_vision_range(100.0);
            guard.set_ai_update_interface(Some(Arc::new(std::sync::Mutex::new(GuardRangeAi))));
            guard.bind_pathfinding_owner(runtime).unwrap();
        }
        runtime
            .services()
            .object_registry()
            .register_object(id, &object);
        object
    }

    #[test]
    fn guard_radius_uses_the_objects_owning_core_ai_with_a_foreign_world_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C504;
        let owner = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        let foreign = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        owner.ai().write().unwrap().update_ai_data(|data| {
            data.guard_inner_modifier_ai = 2.0;
        });
        foreign.ai().write().unwrap().update_ai_data(|data| {
            data.guard_inner_modifier_ai = 7.0;
        });
        core_guard_object(OBJECT_ID, &owner);
        core_guard_object(OBJECT_ID, &foreign);

        let port = ClientVisualHandle::new(Arc::clone(owner.services())).radius_cursor_port();
        let radius = crate::system::engine_stores::with_active_stores(&foreign, || {
            port.guard_radius(OBJECT_ID)
        });
        assert_eq!(radius, Some(200.0));
    }

    #[test]
    fn guard_radius_without_a_core_runtime_fails_closed_for_host_worlds() {
        const OBJECT_ID: ObjectID = 0x00A7_C505;
        let owner = new_world_services();
        admit_object(&owner, &owned_object(OBJECT_ID, 1));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        assert_eq!(port.guard_radius(OBJECT_ID), None);
    }

    const SHORTCUT_TEMPLATE_ID: UnsignedInt = 0x5A01;
    const SHORTCUT_POWER_TYPE: crate::object::special_power_types::SpecialPowerType =
        crate::object::special_power_types::SpecialPowerType::CarpetBomb;

    fn shortcut_template() -> Arc<crate::object::special_power_template::SpecialPowerTemplate> {
        Arc::new(
            crate::object::special_power_template::SpecialPowerTemplate::new(
                "RadiusCursorShortcutPower".into(),
                SHORTCUT_TEMPLATE_ID,
            )
            .with_power_type(SHORTCUT_POWER_TYPE)
            .with_shortcut_power(true),
        )
    }

    fn prepare_shortcut_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        members: &[ObjectID],
    ) -> Arc<crate::object::special_power_template::SpecialPowerTemplate> {
        add_roster_player(world, 1, Color::default());
        world.players().write().unwrap().set_local_player_index(1);
        let template = shortcut_template();
        world
            .special_power_store()
            .write()
            .unwrap()
            .add_template((*template).clone());
        let prototype = world
            .team_factory()
            .lock()
            .unwrap()
            .init_team_owned(
                "ShortcutRoster".into(),
                "Owner".into(),
                false,
                None,
                Some(1),
            )
            .unwrap();
        {
            let players = world.players().read().unwrap();
            let player = players.get_player(1).unwrap();
            player.write().unwrap().add_team_to_list(prototype);
        }
        let team = world
            .team_factory()
            .lock()
            .unwrap()
            .restore_owned_team_instance("ShortcutRoster", 77, Some(1))
            .unwrap();
        team.write().unwrap().restore_owned_members(members);
        template
    }

    fn shortcut_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template: &Arc<crate::object::special_power_template::SpecialPowerTemplate>,
        ready_frame: UnsignedInt,
        script_only: bool,
        status: crate::common::ObjectStatusMaskType,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut thing = DefaultThingTemplate::new(format!("ShortcutObject{id}").into());
        thing.add_kind_of(KindOf::AlwaysVisible);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(thing),
            id,
            status,
            None,
        )));
        {
            let mut guard = object.write().unwrap();
            guard.set_special_power_available(SHORTCUT_POWER_TYPE, true);
            let mut data = crate::object::special_power_module::SpecialPowerModuleData::default();
            data.special_power_template = Some(Arc::clone(template));
            data.scripted_special_power_only = script_only;
            let mut module = crate::object::special_power_module::SpecialPowerModule::new(id, data);
            module.set_ready_frame(ready_frame);
            let module: Arc<std::sync::Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(std::sync::Mutex::new(module));
            guard.push_behavior_module_for_test(module);
        }
        admit_object(world, &object);
        object
    }

    #[test]
    fn most_ready_shortcut_object_uses_exact_world_roster_order_for_ready_objects() {
        const ROSTER_FIRST: ObjectID = 200;
        const ROSTER_SECOND: ObjectID = 100;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::default());
        let template = prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        shortcut_object(
            &owner,
            ROSTER_FIRST,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            ROSTER_SECOND,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let selected = with_world_services(&foreign, || {
            port.most_ready_shortcut_object(SHORTCUT_TEMPLATE_ID)
        });
        assert_eq!(selected, Some(ROSTER_FIRST));
    }

    #[test]
    fn most_ready_shortcut_object_applies_script_only_disabled_and_status_filters() {
        const SCRIPT_ONLY: ObjectID = 300;
        const UNDER_CONSTRUCTION: ObjectID = 310;
        const SOLD: ObjectID = 320;
        const DISABLED: ObjectID = 400;
        const FUTURE_READY: ObjectID = 500;
        let owner = new_world_services();
        let template = prepare_shortcut_world(
            &owner,
            &[
                SCRIPT_ONLY,
                UNDER_CONSTRUCTION,
                SOLD,
                DISABLED,
                FUTURE_READY,
            ],
        );
        shortcut_object(
            &owner,
            SCRIPT_ONLY,
            &template,
            0,
            true,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            UNDER_CONSTRUCTION,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::UNDER_CONSTRUCTION,
        );
        shortcut_object(
            &owner,
            SOLD,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::SOLD,
        );
        let disabled = shortcut_object(
            &owner,
            DISABLED,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        disabled
            .write()
            .unwrap()
            .set_disabled(crate::common::DisabledType::DisabledScriptDisabled);
        shortcut_object(
            &owner,
            FUTURE_READY,
            &template,
            50,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        assert_eq!(
            port.most_ready_shortcut_object(SHORTCUT_TEMPLATE_ID),
            Some(FUTURE_READY)
        );
    }

    #[test]
    fn selection_queries_use_owner_world_facts_with_same_id_foreign_active() {
        const SEED: ObjectID = 0x00A7_C520;
        const MATCH: ObjectID = 0x00A7_C521;
        let owner = new_world_services();
        let foreign = new_world_services();

        fn query_object(
            id: ObjectID,
            controller: UnsignedInt,
            template_name: &str,
            infantry: bool,
        ) -> Arc<RwLock<crate::object::Object>> {
            let mut template = DefaultThingTemplate::new(template_name.into());
            template.add_kind_of(KindOf::AlwaysVisible);
            template.add_kind_of(KindOf::Selectable);
            if infantry {
                template.add_kind_of(KindOf::Infantry);
            }
            let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
                Arc::new(template),
                id,
                crate::common::ObjectStatusMaskType::none(),
                None,
            )));
            let team = Arc::new(RwLock::new(crate::team::Team::new(
                format!("SelectionQueryTeam{id}{controller}").into(),
                id.wrapping_add(controller),
            )));
            team.write()
                .unwrap()
                .set_controlling_player_id(Some(controller));
            object.write().unwrap().set_team(Some(team)).unwrap();
            object
        }

        admit_object(&owner, &query_object(SEED, 1, "OwnerTank", true));
        admit_object(&owner, &query_object(MATCH, 1, "OwnerTank", true));
        admit_object(&foreign, &query_object(SEED, 2, "ForeignTank", false));
        admit_object(&foreign, &query_object(MATCH, 2, "ForeignTank", false));
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let (select_all, matching, controllable, any_infantry, all_infantry) =
            with_world_services(&foreign, || {
                assert_eq!(
                    port.select_objects(1, vec![SEED], SelectionType::Replace),
                    Some(true)
                );
                (
                    port.select_all_unit_ids(1, 0, 0, None),
                    port.matching_units_for_current_selection(1, None),
                    port.selected_objects_controllable(1),
                    port.selected_objects_kind_of(1, KindOf::Infantry, false),
                    port.selected_objects_kind_of(1, KindOf::Infantry, true),
                )
            });

        assert_eq!(select_all, Some(vec![MATCH]));
        let matching = matching.expect("matching result");
        assert!(matching.has_local_seed);
        assert_eq!(matching.object_ids, vec![MATCH]);
        assert_eq!(controllable, Some(true));
        assert_eq!(any_infantry, Some(true));
        assert_eq!(all_infantry, Some(true));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_unit_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C540;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(10.0, 20.0, 0.0);
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, owner_position),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 200.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target = with_world_services(&foreign, || port.select_cycled_unit(1, true))
            .expect("owner-world cycle target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_worker_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C541;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(30.0, 40.0, 0.0);
        let kinds = [KindOf::AlwaysVisible, KindOf::Selectable, KindOf::Dozer];
        admit_object(
            &owner,
            &cycling_object(OBJECT_ID, 1, owner_position, &kinds),
        );
        admit_object(
            &foreign,
            &cycling_object(OBJECT_ID, 1, Coord3D::new(300.0, 400.0, 0.0), &kinds),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target = with_world_services(&foreign, || port.select_cycled_worker(1, true))
            .expect("owner-world worker cycle target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C542;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let (unit, worker) = with_world_services(&foreign, || {
            (
                port.select_cycled_unit(1, true),
                port.select_cycled_worker(1, true),
            )
        });
        assert_eq!(unit, None);
        assert_eq!(worker, None);
        assert_eq!(port.selected_objects(1), Some(Vec::new()));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_next_and_prev_preserve_existing_roster_direction() {
        const FIRST: ObjectID = 0x00A7_C543;
        const SECOND: ObjectID = 0x00A7_C544;
        const THIRD: ObjectID = 0x00A7_C545;
        let owner = new_world_services();
        for id in [FIRST, SECOND, THIRD] {
            admit_object(
                &owner,
                &selectable_owned_object(id, 1, Coord3D::new(id as f32, 0.0, 0.0)),
            );
        }
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        assert_eq!(
            port.select_cycled_unit(1, true)
                .map(|target| target.object_id),
            Some(THIRD)
        );
        assert_eq!(
            port.select_cycled_unit(1, true)
                .map(|target| target.object_id),
            Some(SECOND)
        );
        assert_eq!(
            port.select_cycled_unit(1, false)
                .map(|target| target.object_id),
            Some(THIRD)
        );
    }

    #[test]
    fn selection_cycling_worker_previous_preserves_cpp_mobile_requirement() {
        const OBJECT_ID: ObjectID = 0x00A7_C546;
        let owner = new_world_services();
        admit_object(
            &owner,
            &cycling_object(
                OBJECT_ID,
                1,
                Coord3D::new(50.0, 60.0, 0.0),
                &[
                    KindOf::AlwaysVisible,
                    KindOf::Selectable,
                    KindOf::Dozer,
                    KindOf::Immobile,
                ],
            ),
        );
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        assert_eq!(
            port.select_cycled_worker(1, true)
                .map(|target| target.object_id),
            Some(OBJECT_ID)
        );
        assert_eq!(port.clear_selection(1), Some(()));
        assert_eq!(port.select_cycled_worker(1, false), None);
    }

    #[test]
    fn selection_idle_worker_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C550;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(11.0, 21.0, 0.0);
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, owner_position),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(111.0, 221.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target =
            with_world_services(&foreign, || port.select_next_idle_worker(1, &[OBJECT_ID]))
                .expect("owner-world idle-worker target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_idle_worker_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C551;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.select_next_idle_worker(1, &[OBJECT_ID])
            })
            .is_none()
        );
        assert_eq!(port.selected_objects(1), Some(Vec::new()));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_idle_worker_cycles_in_ui_list_order_and_selects_container() {
        const FIRST: ObjectID = 0x00A7_C552;
        const SECOND: ObjectID = 0x00A7_C553;
        const CONTAINER: ObjectID = 0x00A7_C554;
        let owner = new_world_services();
        let kinds = [KindOf::AlwaysVisible, KindOf::Selectable, KindOf::Dozer];
        let first = cycling_object(FIRST, 1, Coord3D::new(10.0, 0.0, 0.0), &kinds);
        let second = cycling_object(SECOND, 1, Coord3D::new(20.0, 0.0, 0.0), &kinds);
        let container = selectable_owned_object(CONTAINER, 1, Coord3D::new(30.0, 0.0, 0.0));
        admit_object(&owner, &first);
        admit_object(&owner, &second);
        admit_object(&owner, &container);
        second
            .write()
            .unwrap()
            .set_contained_by(Some(CONTAINER))
            .unwrap();
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let idle = [SECOND, FIRST];

        // C++ starts at the first idle-list entry for an empty/unrelated selection.
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("first idle target");
        assert_eq!(target.object_id, CONTAINER);
        assert_eq!(target.position, Coord3D::new(30.0, 0.0, 0.0));
        assert_eq!(port.selected_objects(1), Some(vec![CONTAINER]));

        // The container selection is not the worker's cycle identity, so the
        // next click restarts at the idle-list head exactly as the C++ scan does.
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("container restart target");
        assert_eq!(target.object_id, CONTAINER);

        // Selecting the worker identity itself advances one entry in UI list order.
        assert_eq!(
            port.select_objects(1, vec![SECOND], SelectionType::Replace),
            Some(true)
        );
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("advanced idle target");
        assert_eq!(target.object_id, FIRST);
        assert_eq!(target.position, Coord3D::new(10.0, 0.0, 0.0));
        assert_eq!(port.selected_objects(1), Some(vec![FIRST]));
    }

    #[test]
    fn selection_object_facts_use_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C530;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 20.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 2, Coord3D::new(100.0, 200.0, 0.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let facts = with_world_services(&foreign, || port.selection_object_facts(1));
        let fact = facts
            .iter()
            .find(|fact| fact.object_id == OBJECT_ID)
            .expect("owner-world selection fact");
        assert_eq!(fact.position, Coord3D::new(10.0, 20.0, 0.0));
        assert_eq!(fact.controlling_player_id, Some(1));
        assert!(fact.locally_controlled);
        assert!(fact.selectable);
        assert!(fact.kind_selectable);
        assert!(!fact.hidden_for_player);
        assert_eq!(
            fact.template_name,
            format!("ExactSelectionObject{OBJECT_ID}")
        );
    }

    #[test]
    fn selection_object_facts_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C531;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let facts = with_world_services(&foreign, || port.selection_object_facts(1));
        assert!(facts.is_empty());
    }

    #[derive(Debug)]
    struct ActionAdmissionContain {
        admission: crate::modules::ContainAdmissionTarget,
        valid: bool,
        objects: Vec<ObjectID>,
    }

    impl crate::modules::ContainModuleInterface for ActionAdmissionContain {
        fn can_contain(&self, _object_id: ObjectID) -> bool {
            self.valid
        }
        fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.objects.push(object_id);
            Ok(())
        }
        fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.objects.retain(|id| *id != object_id);
            Ok(())
        }
        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
            std::borrow::Cow::Borrowed(&self.objects)
        }
        fn get_contained_count(&self) -> usize {
            self.objects.len()
        }
        fn get_max_capacity(&self) -> usize {
            1
        }
        fn admission_target(&self) -> crate::modules::ContainAdmissionTarget {
            self.admission
        }
        fn is_valid_container_for_with_owner(
            &self,
            _passenger: &crate::object::Object,
            _owner: &crate::object::Object,
            _check_capacity: bool,
        ) -> bool {
            self.valid
        }
        fn is_passenger_allowed_to_fire(&self, _id: Option<ObjectID>) -> bool {
            self.valid
        }
    }

    fn install_action_contain(
        object: &Arc<RwLock<crate::object::Object>>,
        admission: crate::modules::ContainAdmissionTarget,
        valid: bool,
    ) {
        let contain: Arc<Mutex<dyn crate::modules::ContainModuleInterface>> =
            Arc::new(Mutex::new(ActionAdmissionContain {
                admission,
                valid,
                objects: Vec::new(),
            }));
        object.write().unwrap().set_contain(Some(contain));
    }

    fn action_passenger_object(id: ObjectID, controller: UnsignedInt) -> Arc<RwLock<crate::object::Object>> {
        let object = cycling_object(
            id,
            controller,
            Coord3D::new(1.0, 1.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Infantry],
        );
        let mut template = DefaultThingTemplate::new(format!("ExactActionPassenger{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Infantry);
        template
            .parse_object_fields_from_ini(&std::collections::HashMap::from([(
                "TransportSlotCount".to_string(),
                "1".to_string(),
            )]))
            .expect("passenger transport slots parse");
        object
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(template));
        object
    }

    fn action_container_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        target_id: ObjectID,
        child_id: ObjectID,
        passenger_id: ObjectID,
        child_valid: bool,
    ) {
        let passenger = action_passenger_object(passenger_id, 1);
        let target = cycling_object(
            target_id,
            1,
            Coord3D::new(5.0, 5.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        let child = cycling_object(
            child_id,
            1,
            Coord3D::new(6.0, 6.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        install_action_contain(
            &target,
            crate::modules::ContainAdmissionTarget::ActiveFirstChild(child_id),
            false,
        );
        install_action_contain(
            &child,
            crate::modules::ContainAdmissionTarget::LiteralOwner,
            child_valid,
        );
        child
            .write()
            .unwrap()
            .set_contained_by(Some(target_id))
            .unwrap();
        admit_object(world, &passenger);
        admit_object(world, &target);
        admit_object(world, &child);
    }

    #[test]
    fn context_action_enter_admission_child_uses_owner_world_with_same_id_foreign_active() {
        const PASSENGER_ID: ObjectID = 0x00C7_B001;
        const TARGET_ID: ObjectID = 0x00C7_B002;
        const CHILD_ID: ObjectID = 0x00C7_B003;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_container_world(&owner, TARGET_ID, CHILD_ID, PASSENGER_ID, true);
        action_container_world(&foreign, TARGET_ID, CHILD_ID, PASSENGER_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([PASSENGER_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_enter_target(Some(1), &selection, TARGET_ID)
        });
        assert!(observed);
    }

    #[test]
    fn context_action_enter_admission_child_empty_owner_world_never_uses_foreign_active_world() {
        const PASSENGER_ID: ObjectID = 0x00C7_B101;
        const TARGET_ID: ObjectID = 0x00C7_B102;
        const CHILD_ID: ObjectID = 0x00C7_B103;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_container_world(&foreign, TARGET_ID, CHILD_ID, PASSENGER_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([PASSENGER_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_enter_target(Some(1), &selection, TARGET_ID)
        });
        assert!(!observed);
    }

    #[derive(Debug)]
    struct ExactCollisionProbe;

    impl crate::object::collide::CollideModule for ExactCollisionProbe {
        fn on_collide(
            &mut self,
            _other: Option<&dyn crate::object::collide::GameObject>,
            _loc: &crate::object::collide::Coord3D,
            _normal: &crate::object::collide::Coord3D,
        ) -> Result<(), crate::object::collide::CollisionError> {
            Ok(())
        }
        fn would_like_to_collide_with(&self, other: &dyn crate::object::collide::GameObject) -> bool {
            other.get_position().x < 50.0
        }
        fn is_hijacked_vehicle_crate_collide(&self) -> bool {
            true
        }
        fn is_sabotage_building_crate_collide(&self) -> bool {
            true
        }
        fn is_car_bomb_crate_collide(&self) -> bool {
            true
        }
    }

    fn action_collision_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        target_id: ObjectID,
        target_x: f32,
    ) {
        let source = cycling_object(
            source_id,
            1,
            Coord3D::new(1.0, 1.0, 0.0),
            &[KindOf::AlwaysVisible],
        );
        let target = cycling_object(
            target_id,
            2,
            Coord3D::new(target_x, 1.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        mark_enemy_relationship(&source, &target);
        admit_object(world, &source);
        admit_object(world, &target);
        world
            .logic_managers()
            .collision_manager
            .register_collide_module(source_id, Box::new(ExactCollisionProbe))
            .expect("register exact collision probe");
    }

    #[test]
    fn context_action_collision_leaf_checks_use_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_B201;
        const TARGET_ID: ObjectID = 0x00C7_B202;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_collision_world(&owner, SOURCE_ID, TARGET_ID, 10.0);
        action_collision_world(&foreign, SOURCE_ID, TARGET_ID, 110.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let (hijack, sabotage, carbomb) = with_world_services(&foreign, || {
            (
                port.selection_can_hijack_target(Some(1), &selection, TARGET_ID),
                port.selection_can_sabotage_target(Some(1), &selection, TARGET_ID),
                port.selection_can_convert_to_carbomb_target(Some(1), &selection, TARGET_ID),
            )
        });
        assert!(hijack);
        assert!(sabotage);
        assert!(carbomb);
    }

    #[test]
    fn context_action_collision_leaf_checks_empty_owner_world_never_use_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_B301;
        const TARGET_ID: ObjectID = 0x00C7_B302;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_collision_world(&foreign, SOURCE_ID, TARGET_ID, 10.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let (hijack, sabotage, carbomb) = with_world_services(&foreign, || {
            (
                port.selection_can_hijack_target(Some(1), &selection, TARGET_ID),
                port.selection_can_sabotage_target(Some(1), &selection, TARGET_ID),
                port.selection_can_convert_to_carbomb_target(Some(1), &selection, TARGET_ID),
            )
        });
        assert!(!hijack);
        assert!(!sabotage);
        assert!(!carbomb);
    }

    struct ExactOverridePowerUpdate {
        active: bool,
    }

    impl crate::modules::SpecialPowerUpdateInterface for ExactOverridePowerUpdate {
        fn initiate_intent_to_do_special_power(
            &mut self,
            _special_power_template: &SpecialPowerTemplate,
            _target_obj: Option<ObjectID>,
            _target_pos: Option<&Coord3D>,
            _waypoint: Option<&crate::object::special_power_module::Waypoint>,
            _command_options: crate::modules::SpecialPowerCommandOptions,
        ) -> bool {
            false
        }

        fn is_special_ability(&self) -> bool {
            false
        }

        fn is_special_power(&self) -> bool {
            true
        }

        fn is_active(&self) -> bool {
            self.active
        }

        fn get_command_option(&self) -> crate::modules::SpecialPowerCommandOptions {
            crate::modules::SpecialPowerCommandOptions::NONE
        }

        fn does_special_power_have_overridable_destination_active(&self) -> bool {
            self.active
        }

        fn does_special_power_have_overridable_destination(&self) -> bool {
            true
        }

        fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

        fn is_power_currently_in_use(
            &self,
            _command: Option<&crate::command_button::CommandButton>,
        ) -> bool {
            self.active
        }
    }

    struct ExactOverridePowerBehavior {
        update: ExactOverridePowerUpdate,
    }

    impl crate::modules::BehaviorModuleInterface for ExactOverridePowerBehavior {
        fn get_special_power_update_interface(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerUpdateInterface> {
            Some(&mut self.update)
        }
    }

    fn override_power_source(
        id: ObjectID,
        controller: UnsignedInt,
        active: bool,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut object = controlled_test_object(id, controller);
        let behavior: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
            Arc::new(Mutex::new(ExactOverridePowerBehavior {
                update: ExactOverridePowerUpdate { active },
            }));
        object.push_behavior_module_for_test(behavior);
        Arc::new(RwLock::new(object))
    }

    #[test]
    fn selection_attack_exact_world_override_power_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D401;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &override_power_source(SOURCE_ID, 1, true));
        admit_object(&foreign, &override_power_source(SOURCE_ID, 1, false));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_override_special_power_destination(Some(1), &selection, 0)
        });
        assert!(observed);
    }

    #[test]
    fn selection_attack_exact_world_override_power_empty_owner_world_never_uses_foreign_active_world()
     {
        const SOURCE_ID: ObjectID = 0x00C7_D501;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&foreign, &override_power_source(SOURCE_ID, 1, true));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_override_special_power_destination(Some(1), &selection, 0)
        });
        assert!(!observed);
    }

    fn attack_selection_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        target_id: ObjectID,
        armed: bool,
    ) {
        let source = weapon_validation_source(source_id, 1, armed);
        let mut source_template =
            DefaultThingTemplate::new(format!("ExactAttackSelectionSource{source_id}").into());
        source_template.add_kind_of(KindOf::CanAttack);
        source
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(source_template));
        let target = cash_hack_target_object(target_id);
        if armed {
            mark_enemy_relationship(&source, &target);
        }
        admit_object(world, &source);
        admit_object(world, &target);
    }

    #[test]
    fn selection_attack_exact_world_result_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D001;
        const TARGET_ID: ObjectID = 0x00C7_D002;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_attack_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_result_empty_owner_world_never_uses_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_D101;
        const TARGET_ID: ObjectID = 0x00C7_D102;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_attack_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    #[test]
    fn selection_attack_exact_world_force_object_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D201;
        const TARGET_ID: ObjectID = 0x00C7_D202;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_object_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_object_empty_owner_world_never_uses_foreign_active_world()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D301;
        const TARGET_ID: ObjectID = 0x00C7_D302;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_object_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D601;
        const TARGET_ID: ObjectID = 0x00C7_D602;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_empty_owner_world_never_uses_foreign_active_world()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D701;
        const TARGET_ID: ObjectID = 0x00C7_D702;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    fn contained_force_position_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        container_id: ObjectID,
        passenger_fire_allowed: bool,
    ) {
        let source = weapon_validation_source(source_id, 1, true);
        let mut source_template =
            DefaultThingTemplate::new(format!("ExactContainedForceSource{source_id}").into());
        source_template.add_kind_of(KindOf::CanAttack);
        source
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(source_template));
        source
            .write()
            .unwrap()
            .set_contained_by(Some(container_id))
            .unwrap();
        let container = Arc::new(RwLock::new(controlled_test_object(container_id, 1)));
        install_action_contain(
            &container,
            crate::modules::ContainAdmissionTarget::LiteralOwner,
            passenger_fire_allowed,
        );
        admit_object(world, &container);
        admit_object(world, &source);
    }

    #[test]
    fn selection_attack_exact_world_force_position_contained_fire_rule_uses_owner_world() {
        const SOURCE_ID: ObjectID = 0x00C7_D801;
        const CONTAINER_ID: ObjectID = 0x00C7_D802;
        let owner = new_world_services();
        let foreign = new_world_services();
        contained_force_position_world(&owner, SOURCE_ID, CONTAINER_ID, true);
        contained_force_position_world(&foreign, SOURCE_ID, CONTAINER_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_contained_fire_rule_empty_owner_fails_closed()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D901;
        const CONTAINER_ID: ObjectID = 0x00C7_D902;
        let owner = new_world_services();
        let foreign = new_world_services();
        contained_force_position_world(&foreign, SOURCE_ID, CONTAINER_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    fn context_action_crate_object(
        id: ObjectID,
        pos: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        cycling_object(id, 0, pos, &[KindOf::AlwaysVisible, KindOf::Crate])
    }

    #[test]
    fn context_action_crate_pickup_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_A001;
        const TARGET_ID: ObjectID = 0x00C7_A002;
        let owner_pos = Coord3D::new(31.0, 32.0, 3.0);
        let foreign_pos = Coord3D::new(131.0, 132.0, 13.0);
        let owner = new_world_services();
        let foreign = new_world_services();

        admit_object(
            &owner,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(10.0, 10.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(&owner, &context_action_crate_object(TARGET_ID, owner_pos));
        admit_object(
            &foreign,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(110.0, 110.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(
            &foreign,
            &context_action_crate_object(TARGET_ID, foreign_pos),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_pickup_crate_position(Some(1), &selection, TARGET_ID)
        });

        assert_eq!(observed, Some(owner_pos));
    }

    #[test]
    fn context_action_crate_pickup_empty_owner_world_never_uses_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_A101;
        const TARGET_ID: ObjectID = 0x00C7_A102;
        let owner = new_world_services();
        let foreign = new_world_services();

        admit_object(
            &foreign,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(110.0, 110.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(
            &foreign,
            &context_action_crate_object(TARGET_ID, Coord3D::new(131.0, 132.0, 13.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_pickup_crate_position(Some(1), &selection, TARGET_ID)
        });

        assert_eq!(observed, None);
    }

    fn named_template_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template_name: &str,
    ) {
        {
            let mut factory_guard = world.common().thing_factory.lock();
            if factory_guard.is_none() {
                *factory_guard = Some(
                    game_engine::common::thing::thing_factory::ThingFactory::new(),
                );
            }
            if let Some(factory) = factory_guard.as_mut() {
                if factory.find_template(template_name, false).is_none() {
                    factory.new_template(template_name);
                }
            }
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(DefaultThingTemplate::new(template_name.into())),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        admit_object(world, &object);
    }

    #[test]
    fn control_bar_roster_template_query_uses_owner_world_with_same_id_foreign_active() {
        const ROSTER_FIRST: ObjectID = 0x00C8_A001;
        const ROSTER_SECOND: ObjectID = 0x00C8_A002;
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        prepare_shortcut_world(&foreign, &[ROSTER_SECOND, ROSTER_FIRST]);
        named_template_object(&owner, ROSTER_FIRST, "ControlBarOwnerTemplate");
        named_template_object(&owner, ROSTER_SECOND, "ControlBarOwnerTemplate");
        named_template_object(&foreign, ROSTER_FIRST, "ControlBarOwnerTemplate");
        named_template_object(&foreign, ROSTER_SECOND, "ControlBarOwnerTemplate");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_template, ids) = with_world_services(&foreign, || {
            (
                port.local_player_has_object_template("ControlBarOwnerTemplate"),
                port.local_player_object_ids_with_template("ControlBarOwnerTemplate"),
            )
        });

        assert_eq!(has_template, Some(true));
        assert_eq!(ids, Some(vec![ROSTER_FIRST, ROSTER_SECOND]));
    }

    #[test]
    fn control_bar_roster_shortcut_power_uses_owner_world_with_same_id_foreign_active() {
        const ROSTER_FIRST: ObjectID = 0x00C8_A101;
        const ROSTER_SECOND: ObjectID = 0x00C8_A102;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        let foreign_template = prepare_shortcut_world(&foreign, &[ROSTER_SECOND, ROSTER_FIRST]);
        for (world, template) in [(&owner, owner_template), (&foreign, foreign_template)] {
            shortcut_object(
                world,
                ROSTER_FIRST,
                &template,
                0,
                false,
                crate::common::ObjectStatusMaskType::empty(),
            );
            shortcut_object(
                world,
                ROSTER_SECOND,
                &template,
                0,
                false,
                crate::common::ObjectStatusMaskType::empty(),
            );
        }

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_power, most_ready) = with_world_services(&foreign, || {
            (
                port.has_any_shortcut_special_power(),
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
            )
        });

        assert_eq!(has_power, Some(true));
        assert_eq!(most_ready, Some(ROSTER_FIRST));
    }

    #[test]
    fn control_bar_roster_ready_scan_uses_owner_logic_frame_for_order_and_count() {
        const FUTURE_FIRST: ObjectID = 0x00C8_A301;
        const READY_SECOND: ObjectID = 0x00C8_A302;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[FUTURE_FIRST, READY_SECOND]);
        prepare_shortcut_world(&foreign, &[READY_SECOND, FUTURE_FIRST]);
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(11, std::sync::atomic::Ordering::Relaxed);
        shortcut_object(
            &owner,
            FUTURE_FIRST,
            &owner_template,
            50,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            READY_SECOND,
            &owner_template,
            5,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        assert_eq!(owner.logic_frame(), 10);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (most_ready, ready_count) = with_world_services(&foreign, || {
            (
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
                port.count_ready_shortcut_special_powers(SHORTCUT_POWER_TYPE),
            )
        });
        assert_eq!(most_ready, Some(READY_SECOND));
        assert_eq!(ready_count, Some(1));
    }

    #[test]
    fn control_bar_roster_empty_owner_never_uses_foreign_active_world() {
        const FOREIGN_TEMPLATE_OBJECT: ObjectID = 0x00C8_A201;
        const FOREIGN_POWER_OBJECT: ObjectID = 0x00C8_A202;
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_shortcut_world(&owner, &[]);
        named_template_object(&owner, 0x00C8_A299, "ControlBarOwnerTemplate");
        let foreign_template = prepare_shortcut_world(
            &foreign,
            &[FOREIGN_TEMPLATE_OBJECT, FOREIGN_POWER_OBJECT],
        );
        named_template_object(&foreign, FOREIGN_TEMPLATE_OBJECT, "ControlBarOwnerTemplate");
        shortcut_object(
            &foreign,
            FOREIGN_POWER_OBJECT,
            &foreign_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_template, ids, has_power, most_ready) = with_world_services(&foreign, || {
            (
                port.local_player_has_object_template("ControlBarOwnerTemplate"),
                port.local_player_object_ids_with_template("ControlBarOwnerTemplate"),
                port.has_any_shortcut_special_power(),
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
            )
        });

        assert_eq!(has_template, Some(false));
        assert_eq!(ids, Some(Vec::new()));
        assert_eq!(has_power, Some(false));
        assert_eq!(most_ready, None);
    }

    fn install_control_bar_fact_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        side: &str,
        shortcut_count: i32,
        shortcut_window: &str,
        rank: i32,
        extra_points: i32,
        owned_science: Option<crate::common::science::ScienceType>,
    ) {
        let mut player = crate::player::Player::new_for_world(1, world);
        let mut template = crate::player::PlayerTemplate::new(format!("{side}Template"));
        template.side = side.to_string();
        template.purchase_science_command_set_rank1 = "PurchaseRank1Set".into();
        template.purchase_science_command_set_rank3 = "PurchaseRank3Set".into();
        template.purchase_science_command_set_rank8 = "PurchaseRank8Set".into();
        template.special_power_shortcut_button_count = shortcut_count;
        template.special_power_shortcut_win_name = shortcut_window.into();
        player.init(Arc::new(template));
        player.set_rank_level(rank, 10);
        player.add_science_purchase_points(extra_points);
        if let Some(science) = owned_science {
            player.add_science(science);
        }
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world.players().write().unwrap().set_local_player_index(1);
    }

    fn install_purchase_button(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: u32,
        command_name: &str,
    ) -> crate::common::science::ScienceType {
        let science = crate::common::NameKeyGenerator::name_to_key(command_name)
            as crate::common::science::ScienceType;
        with_world_services(world, || {
            for set in ["PurchaseRank1Set", "PurchaseRank3Set", "PurchaseRank8Set"] {
                let mut button = crate::command_button::CommandButton::new(
                    id,
                    command_name.to_string(),
                    String::new(),
                    crate::common::Money::default(),
                )
                .with_command_type(crate::commands::command::CommandType::PurchaseScience);
                button.add_science_requirement(science);
                crate::control_bar::install_test_command_button(button, set, 0).unwrap();
            }
        });
        let root_name = format!("{command_name}RootScience");
        let root_science = crate::common::NameKeyGenerator::name_to_key(&root_name)
            as crate::common::science::ScienceType;
        let root_info = game_engine::common::rts::science::ScienceInfo::new(root_science, &root_name);
        world.common().ini.rts_science.write().add_science(root_info);
        if let Some(player) = world.players().read().unwrap().get_player(1).cloned() {
            player
                .write()
                .unwrap()
                .add_science_impl_for_world(root_science, Some(world), 0);
        }
        let mut info = game_engine::common::rts::science::ScienceInfo::new(science, command_name);
        info.science_purchase_point_cost = 1;
        info.prereq_sciences = vec![root_science];
        world.common().ini.rts_science.write().add_science(info);
        science
    }

    #[test]
    fn control_bar_roster_player_facts_use_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&owner, "OwnerSide", 5, "OwnerShortcut.wnd", 2, 4, Some(611));
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 0, Some(622));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (side, layout, rank, owner_science, foreign_science) = with_world_services(&foreign, || {
            (
                port.local_player_side_name(),
                port.local_shortcut_layout(),
                port.local_player_rank_experience(),
                port.player_or_local_has_science(1, 611),
                port.player_or_local_has_science(1, 622),
            )
        });

        assert_eq!(side.as_deref(), Some("OwnerSide"));
        assert_eq!(layout, Some((5, "OwnerShortcut.wnd".to_string())));
        let rank = rank.expect("owner rank facts");
        assert_eq!(rank.rank_level, 2);
        assert!(rank.science_purchase_points >= 4);
        assert_eq!(owner_science, Some(true));
        assert_eq!(foreign_science, Some(false));
    }

    #[test]
    fn control_bar_roster_purchase_science_rows_use_owner_catalog_and_player() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&owner, "OwnerSide", 5, "OwnerShortcut.wnd", 2, 4, None);
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 0, None);
        let owner_science = install_purchase_button(&owner, 901, "OwnerPurchasePower");
        install_purchase_button(&foreign, 902, "ForeignPurchasePower");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let presentation = with_world_services(&foreign, || port.purchase_science_presentation())
            .expect("owner purchase-science presentation");

        assert_eq!(presentation.rank1_buttons.len(), 4);
        assert_eq!(presentation.rank1_buttons[0].command_name, "OwnerPurchasePower");
        assert_eq!(presentation.rank1_buttons[0].science_type, owner_science);
        assert!(presentation.rank1_buttons[0].is_enabled);
        assert!(!presentation.rank1_buttons[0].is_hidden);
        assert!(!presentation.rank1_buttons[0].is_purchased);
        assert!(presentation.available_points >= 4);
    }

    #[test]
    fn control_bar_roster_player_facts_empty_owner_never_use_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 3, Some(622));
        install_purchase_button(&foreign, 902, "ForeignPurchasePower");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (side, layout, rank, science, presentation) = with_world_services(&foreign, || {
            (
                port.local_player_side_name(),
                port.local_shortcut_layout(),
                port.local_player_rank_experience(),
                port.player_or_local_has_science(1, 622),
                port.purchase_science_presentation(),
            )
        });

        assert_eq!(side, None);
        assert_eq!(layout, None);
        assert_eq!(rank, None);
        assert_eq!(science, None);
        assert_eq!(presentation, None);
    }

    #[test]
    fn control_bar_roster_world_scalar_facts_use_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(32, std::sync::atomic::Ordering::Relaxed);
        foreign
            .session_flags()
            .in_update_frame_plus_one
            .store(72, std::sync::atomic::Ordering::Relaxed);
        owner
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_SINGLE_PLAYER);
        owner.scripts().initialize_engine(&owner).unwrap();
        foreign.scripts().initialize_engine(&foreign).unwrap();
        owner
            .scripts()
            .engine()
            .read()
            .unwrap()
            .as_ref()
            .expect("owner script engine")
            .start_end_game_timer();

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (frame, mode, replay, multiplayer, ending) = with_world_services(&foreign, || {
            (
                port.logic_frame(),
                port.game_mode(),
                port.is_replay_game(),
                port.is_multiplayer_game(),
                port.script_is_game_ending(),
            )
        });

        assert_eq!(frame, 31);
        assert_eq!(mode, Some(crate::system::game_logic::GAME_LAN));
        assert_eq!(replay, Some(false));
        assert_eq!(multiplayer, Some(true));
        assert!(ending);
    }

    #[test]
    fn control_bar_roster_world_scalar_facts_empty_owner_never_use_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        foreign
            .session_flags()
            .in_update_frame_plus_one
            .store(72, std::sync::atomic::Ordering::Relaxed);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);
        foreign.scripts().initialize_engine(&foreign).unwrap();
        foreign
            .scripts()
            .engine()
            .read()
            .unwrap()
            .as_ref()
            .expect("foreign script engine")
            .start_end_game_timer();

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (frame, mode, multiplayer, ending) = with_world_services(&foreign, || {
            (
                port.logic_frame(),
                port.game_mode(),
                port.is_multiplayer_game(),
                port.script_is_game_ending(),
            )
        });

        assert_eq!(frame, 0);
        assert_eq!(mode, Some(crate::system::game_logic::GAME_NONE));
        assert_eq!(multiplayer, Some(false));
        assert!(!ending);
    }

    fn control_bar_scan_test_object(
        id: ObjectID,
        controller: UnsignedInt,
        command_set: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, controller);
        object
            .write()
            .unwrap()
            .set_command_set_string_override(&AsciiString::from(command_set));
        object
    }

    #[test]
    fn control_bar_object_scan_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D001;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        owner.players().write().unwrap().set_local_player_index(1);
        foreign.players().write().unwrap().set_local_player_index(1);
        admit_object(
            &owner,
            &control_bar_scan_test_object(OBJECT_ID, 1, "OwnerControlBarCommandSet"),
        );
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignControlBarCommandSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, command_sets) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(OBJECT_ID),
                port.control_bar_command_set_scans(&[OBJECT_ID]),
            )
        });
        let scan = scan.expect("owner object scan");
        assert_eq!(scan.command_set_name, "OwnerControlBarCommandSet");
        assert!(scan.locally_controlled);
        assert_eq!(command_sets.len(), 1);
        assert_eq!(command_sets[0].command_set_name, "OwnerControlBarCommandSet");
    }

    #[test]
    fn control_bar_object_scan_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D002;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignControlBarCommandSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, command_sets) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(OBJECT_ID),
                port.control_bar_command_set_scans(&[OBJECT_ID]),
            )
        });
        assert!(scan.is_none());
        assert!(command_sets.is_empty());
    }

    fn control_bar_production_test_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, 1);
        {
            let data = game_engine::common::thing::module::ModuleDataHandle::new(
                crate::object::behavior::production_update::ProductionUpdateModuleData::default(),
            );
            let mut module = crate::object::behavior::production_update::ProductionUpdate::new(
                Arc::clone(&object),
                data,
            )
            .expect("production update module");
            assert!(module.queue_production(
                crate::object::behavior::production_update::ProductionQueueEntry {
                    template_name: template_name.to_string(),
                    build_time: 30,
                    cost: 700,
                },
            ));
            let module: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(Mutex::new(module));
            object.write().unwrap().push_behavior_module_for_test(module);
        }
        admit_object(world, &object);
        object
    }

    #[test]
    fn control_bar_production_scan_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D003;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_production_test_object(&owner, OBJECT_ID, "OwnerQueuedUnit");
        control_bar_production_test_object(&foreign, OBJECT_ID, "ForeignQueuedUnit");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_production_scan(OBJECT_ID))
            .expect("owner production scan");
        assert!(scan.has_production_interface);
        assert_eq!(scan.queue_size, 1);
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].template_name, "OwnerQueuedUnit");
    }

    #[test]
    fn control_bar_production_scan_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D004;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_production_test_object(&foreign, OBJECT_ID, "ForeignQueuedUnit");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        assert!(with_world_services(&foreign, || port
            .control_bar_production_scan(OBJECT_ID))
        .is_none());
    }

    fn control_bar_named_object(
        id: ObjectID,
        template_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(DefaultThingTemplate::new(template_name.into())),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )))
    }

    fn control_bar_install_single_occupant_contain(
        container: &Arc<RwLock<crate::object::Object>>,
        occupant: ObjectID,
    ) {
        let contain: Arc<Mutex<dyn crate::modules::ContainModuleInterface>> =
            Arc::new(Mutex::new(ActionAdmissionContain {
                admission: crate::modules::ContainAdmissionTarget::LiteralOwner,
                valid: true,
                objects: vec![occupant],
            }));
        container.write().unwrap().set_contain(Some(contain));
    }

    fn control_bar_container_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        container_id: ObjectID,
        occupant_id: ObjectID,
        occupant_template: &str,
    ) {
        let occupant = control_bar_named_object(occupant_id, occupant_template);
        admit_object(world, &occupant);
        let container = control_bar_named_object(container_id, "ExactControlBarContainer");
        control_bar_install_single_occupant_contain(&container, occupant_id);
        admit_object(world, &container);
    }

    #[test]
    fn control_bar_inventory_scan_uses_owner_world_with_same_id_foreign_active() {
        const CONTAINER: ObjectID = 0x00A7_D021;
        const OCCUPANT: ObjectID = 0x00A7_D022;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_container_world(&owner, CONTAINER, OCCUPANT, "OwnerInventoryOccupant");
        control_bar_container_world(&foreign, CONTAINER, OCCUPANT, "ForeignInventoryOccupant");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, occupants) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(CONTAINER),
                port.control_bar_contained_occupants(CONTAINER),
            )
        });
        let scan = scan.expect("owner container scan");
        let contain = scan.contain.expect("owner contain scan");
        assert_eq!(contain.max_capacity, 1);
        assert_eq!(contain.contained_object_ids, vec![OCCUPANT]);
        let occupants = occupants.expect("owner occupant scans");
        assert_eq!(occupants.len(), 1);
        assert_eq!(occupants[0].object_id, OCCUPANT);
        assert_eq!(occupants[0].template_name, "OwnerInventoryOccupant");
    }

    #[test]
    fn control_bar_inventory_scan_empty_owner_never_uses_foreign_active_world() {
        const CONTAINER: ObjectID = 0x00A7_D023;
        const OCCUPANT: ObjectID = 0x00A7_D024;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_container_world(&foreign, CONTAINER, OCCUPANT, "ForeignInventoryOccupant");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, occupants) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(CONTAINER),
                port.control_bar_contained_occupants(CONTAINER),
            )
        });
        assert!(scan.is_none());
        assert!(occupants.is_none());
    }

    fn control_bar_portrait_upgrade_input() -> ClientControlBarUpgradeInput {
        ClientControlBarUpgradeInput {
            name: "Upgrade_ControlBarPortraitProbe".to_string(),
            upgrade_type: crate::upgrade::UpgradeType::Object,
            cost: 0,
            mask_bits: 1u128 << 77,
        }
    }

    fn control_bar_portrait_upgrade_template(
        input: &ClientControlBarUpgradeInput,
    ) -> crate::upgrade::UpgradeTemplate {
        let mut template = crate::upgrade::UpgradeTemplate::new(AsciiString::from(input.name.as_str()));
        template.set_upgrade_type(input.upgrade_type);
        template.set_cost(input.cost);
        template.friend_set_upgrade_mask(crate::upgrade::UpgradeMask::from_bits_retain(input.mask_bits));
        template
    }

    #[test]
    fn control_bar_portrait_upgrade_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D025;
        let owner = new_world_services();
        let foreign = new_world_services();
        let input = control_bar_portrait_upgrade_input();
        let template = control_bar_portrait_upgrade_template(&input);
        let owner_object = control_bar_scan_test_object(OBJECT_ID, 1, "OwnerPortraitSet");
        with_world_services(&owner, || {
            owner_object.write().unwrap().give_upgrade(&template);
        });
        admit_object(&owner, &owner_object);
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignPortraitSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let complete = with_world_services(&foreign, || {
            port.control_bar_portrait_upgrade_complete(OBJECT_ID, &input)
        });
        assert_eq!(complete, Some(true));
    }

    #[test]
    fn control_bar_portrait_upgrade_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D026;
        let owner = new_world_services();
        let foreign = new_world_services();
        let input = control_bar_portrait_upgrade_input();
        let template = control_bar_portrait_upgrade_template(&input);
        let foreign_object = control_bar_scan_test_object(OBJECT_ID, 1, "ForeignPortraitSet");
        with_world_services(&foreign, || {
            foreign_object.write().unwrap().give_upgrade(&template);
        });
        admit_object(&foreign, &foreign_object);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let complete = with_world_services(&foreign, || {
            port.control_bar_portrait_upgrade_complete(OBJECT_ID, &input)
        });
        assert_eq!(complete, None);
    }

    fn control_bar_availability_input(
        command_type: crate::commands::command::CommandType,
    ) -> ClientControlBarCommandInput {
        ClientControlBarCommandInput {
            command_type,
            gui_command: String::new(),
            options: 0,
            weapon_slot: crate::weapon::WeaponSlotType::Primary,
            sciences: Vec::new(),
            upgrade_name: String::new(),
            upgrade: None,
            special_power: String::new(),
            object_template_name: String::new(),
            purchase_cost: Vec::new(),
        }
    }

    fn control_bar_availability_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        script_disabled: bool,
    ) {
        let object = owned_object(id, 1);
        if script_disabled {
            object.write().unwrap().set_script_status(
                crate::common::ObjectScriptStatusBit::ScriptDisabled,
                true,
            );
        }
        admit_object(world, &object);
    }

    #[test]
    fn control_bar_command_availability_uses_owner_object_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D011;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&owner, OBJECT_ID, false);
        control_bar_availability_object(&foreign, OBJECT_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available
        );
    }

    #[test]
    fn control_bar_command_availability_hides_owner_script_disabled_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D012;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&owner, OBJECT_ID, true);
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Hidden
        );
    }

    fn control_bar_seed_upgrade_definition(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        name: &str,
        cost: u32,
    ) {
        let source = format!("Upgrade {name}\nType = PLAYER\nBuildCost = {cost}\nBuildTime = 1\nEnd\n");
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&source, |ini| {
            ini.read_line()?;
            world
                .common()
                .system
                .upgrade_center_lifetime
                .write()
                .unwrap()
                .parse_upgrade_definition(ini)
        })
        .expect("seed owner upgrade definition");
    }

    #[test]
    fn control_bar_command_availability_upgrade_money_uses_owner_player_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D013;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        for (world, money) in [(&owner, 100), (&foreign, 100)] {
            let player = world.players().read().unwrap().get_player(1).unwrap().clone();
            player.write().unwrap().get_money_mut().set_money(money);
        }
        control_bar_seed_upgrade_definition(&owner, "Upgrade_OwnerMoneyProbe", 100);
        control_bar_seed_upgrade_definition(&foreign, "Upgrade_OwnerMoneyProbe", 10_000);
        control_bar_availability_object(&owner, OBJECT_ID, false);
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let mut input = control_bar_availability_input(
            crate::commands::command::CommandType::QueueUpgrade,
        );
        input.gui_command = "PLAYER_UPGRADE".to_string();
        input.upgrade_name = "Upgrade_OwnerMoneyProbe".to_string();
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available
        );
    }

    #[test]
    fn control_bar_command_availability_shortcut_redirect_uses_owner_roster_with_foreign_active() {
        const POWER_OBJECT: ObjectID = 0x00A7_D015;
        const SELECTED_OBJECT: ObjectID = 0x00A7_D016;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[POWER_OBJECT]);
        let foreign_template = prepare_shortcut_world(&foreign, &[POWER_OBJECT]);
        shortcut_object(
            &owner,
            POWER_OBJECT,
            &owner_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        let foreign_object = shortcut_object(
            &foreign,
            POWER_OBJECT,
            &foreign_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        foreign_object.write().unwrap().set_script_status(
            crate::common::ObjectScriptStatusBit::ScriptDisabled,
            true,
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let mut input = control_bar_availability_input(
            crate::commands::command::CommandType::DoSpecialPower,
        );
        input.gui_command = "SPECIAL_POWER_FROM_SHORTCUT".to_string();
        input.special_power = "RadiusCursorShortcutPower".to_string();
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(SELECTED_OBJECT, 1, &[SELECTED_OBJECT], &input)
        })
        .expect("owner shortcut availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available,
            "C++ redirects shortcut buttons to the local player's most-ready owner-world object"
        );
    }

    #[test]
    fn control_bar_command_availability_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D014;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        assert!(with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .is_none());
    }
}

#[cfg(test)]
mod scene_point_light_fade_tests {
    use super::{ScenePointLight, ScenePointLightState};

    fn state() -> ScenePointLightState {
        ScenePointLightState {
            light: ScenePointLight {
                id: 7,
                pos: [1.0, 2.0, 3.0],
                ambient: [0.5, 0.25, 0.0],
                diffuse: [1.0, 0.5, 0.25],
                far_start: 3.0,
                far_end: 20.0,
                enabled: true,
                fade_remaining: 0,
            },
            fade: None,
        }
    }

    #[test]
    fn five_frame_fade_scales_from_original_targets_like_cpp() {
        let mut state = state();
        state.begin_fade(5);

        for (remaining, factor) in [(4, 0.8), (3, 0.6), (2, 0.4), (1, 0.2)] {
            assert!(!state.advance_fade());
            assert_eq!(state.light.fade_remaining, remaining);
            assert_eq!(state.light.ambient, [0.5 * factor, 0.25 * factor, 0.0]);
            assert_eq!(
                state.light.diffuse,
                [1.0 * factor, 0.5 * factor, 0.25 * factor]
            );
            assert_eq!(state.light.far_end, (20.0 * factor).max(3.0));
            assert!(state.light.enabled);
        }

        assert!(state.advance_fade());
        assert_eq!(state.light.fade_remaining, 0);
        assert!(!state.light.enabled);
        assert!(state.fade.is_none());
    }

    #[test]
    fn zero_frame_fade_keeps_light_enabled_like_cpp_nondecaying_light() {
        let mut state = state();
        let original = state.light.clone();

        state.begin_fade(0);

        assert!(state.fade.is_none());
        assert_eq!(state.light.fade_remaining, 0);
        for _ in 0..3 {
            assert!(!state.advance_fade());
            assert_eq!(state.light.pos, original.pos);
            assert_eq!(state.light.ambient, original.ambient);
            assert_eq!(state.light.diffuse, original.diffuse);
            assert_eq!(state.light.far_end, original.far_end);
            assert!(state.light.enabled);
        }
    }

    #[test]
    fn update_cancels_fade_and_restores_full_light_under_same_record() {
        let mut state = state();
        state.begin_fade(5);
        assert!(!state.advance_fade());

        state.update([4.0, 5.0, 6.0], [0.2; 3], [0.4; 3], 2.0, 12.0);

        assert!(state.fade.is_none());
        assert_eq!(state.light.fade_remaining, 0);
        assert_eq!(state.light.pos, [4.0, 5.0, 6.0]);
        assert_eq!(state.light.ambient, [0.2; 3]);
        assert_eq!(state.light.diffuse, [0.4; 3]);
        assert_eq!(state.light.far_end, 12.0);
        assert!(state.light.enabled);
    }
}

#[cfg(test)]
mod script_action_port_tests {
    use super::*;
    use crate::commands::selection::SelectionType;
    use crate::common::{DefaultThingTemplate, KindOf};
    use crate::object::drawable::{Drawable, DrawableExt, DrawableType};
    use crate::system::engine_stores::{new_world_services, with_world_services};

    fn add_local_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        index: crate::player::PlayerIndex,
    ) {
        let player = crate::player::Player::new_for_world(index, world);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world
            .players()
            .write()
            .unwrap()
            .set_local_player_index(index);
    }

    fn selectable_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        pos: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ScriptActionSelection{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Selectable);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        object.write().unwrap().set_position(&pos).unwrap();
        let drawable = Arc::new(RwLock::new(Drawable::new(
            id,
            id,
            format!("ScriptActionSelectionDrawable{id}"),
            DrawableType::Static,
        )));
        drawable
            .write()
            .unwrap()
            .set_transform(Matrix3D::from_translation(pos));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ScriptActionSelectionTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write().unwrap().set_controlling_player_id(Some(1));
        with_world_services(world, || {
            let mut guard = object.write().unwrap();
            guard.set_team(Some(Arc::clone(&team))).unwrap();
            guard.set_drawable(Some(drawable));
        });
        world.object_registry().register_object(id, &object);
        object
    }

    fn select_objects(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        ids: Vec<ObjectID>,
    ) {
        world.selection().write().unwrap().initialize_player(1);
        assert!(
            world
                .selection()
                .write()
                .unwrap()
                .get_player_selection(1)
                .unwrap()
                .select_objects(ids, SelectionType::Replace),
            "fixture objects must be selectable"
        );
    }

    #[test]
    fn script_action_exact_world_selection_centroid_uses_owner_world_with_same_id_foreign_active() {
        const FIRST: ObjectID = 0x00D1_A101;
        const SECOND: ObjectID = 0x00D1_A102;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&owner, FIRST, Coord3D::new(10.0, 20.0, 2.0));
        selectable_object(&owner, SECOND, Coord3D::new(30.0, 40.0, 6.0));
        selectable_object(&foreign, FIRST, Coord3D::new(110.0, 120.0, 12.0));
        selectable_object(&foreign, SECOND, Coord3D::new(130.0, 140.0, 16.0));
        select_objects(&owner, vec![FIRST, SECOND]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.selected_drawable_centroid())
            .expect("owner selection centroid");

        assert_eq!(observed, Coord3D::new(20.0, 30.0, 4.0));
    }

    #[test]
    fn script_action_exact_world_selection_centroid_empty_owner_never_uses_foreign_active_world() {
        const FIRST: ObjectID = 0x00D1_A201;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&foreign, FIRST, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&foreign, vec![FIRST]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.selected_drawable_centroid());

        assert_eq!(observed, None);
    }

    fn object_with_drawable(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
    ) -> Arc<RwLock<Drawable>> {
        let drawable = Arc::new(RwLock::new(Drawable::new(
            id,
            id,
            format!("ScriptActionDrawable{id}"),
            DrawableType::Static,
        )));
        let mut object = crate::object::Object::new_test(id, 100.0);
        object.set_drawable(Some(Arc::clone(&drawable)));
        let object = Arc::new(RwLock::new(object));
        world.object_registry().register_object(id, &object);
        drawable
    }

    #[test]
    fn script_action_exact_world_clear_selection_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00D1_A301;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&owner, OBJECT_ID, Coord3D::new(10.0, 20.0, 2.0));
        selectable_object(&foreign, OBJECT_ID, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&owner, vec![OBJECT_ID]);
        select_objects(&foreign, vec![OBJECT_ID]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || port.clear_player_selection(1)));

        assert!(
            owner
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
        assert_eq!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects(),
            vec![OBJECT_ID]
        );
    }

    #[test]
    fn script_action_exact_world_clear_selection_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00D1_A401;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&foreign, OBJECT_ID, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&foreign, vec![OBJECT_ID]);
        owner.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || port.clear_player_selection(1)));
        assert_eq!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects(),
            vec![OBJECT_ID]
        );
    }

    #[test]
    fn script_action_exact_world_local_player_index_uses_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 2);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.local_player_index());

        assert_eq!(observed, Some(1));
    }

    #[test]
    fn script_action_exact_world_object_sound_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00D1_B101;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_drawable = object_with_drawable(&owner, OBJECT_ID);
        let foreign_drawable = object_with_drawable(&foreign, OBJECT_ID);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || {
            port.set_object_script_sound_enabled(OBJECT_ID, false)
        }));

        assert!(
            !owner_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
        assert!(
            foreign_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
    }

    #[test]
    fn script_action_exact_world_object_sound_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00D1_B201;
        let owner = new_world_services();
        let foreign = new_world_services();
        let foreign_drawable = object_with_drawable(&foreign, OBJECT_ID);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(!with_world_services(&foreign, || {
            port.set_object_script_sound_enabled(OBJECT_ID, false)
        }));
        assert!(
            foreign_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
    }

    fn seed_waypoint_chain(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        start_x: f32,
    ) {
        let mut terrain = world.terrain().write().unwrap();
        terrain.admit_waypoint_from_map_for_test(&crate::system::map_loader::MapWaypoint {
            id: 1,
            name: "ScriptActionPathStart".to_string(),
            location: crate::system::map_loader::Coord3D::new(start_x, 5.0, 0.0),
            path_label1: "ScriptActionPath".to_string(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        terrain.admit_waypoint_from_map_for_test(&crate::system::map_loader::MapWaypoint {
            id: 2,
            name: "ScriptActionPathEnd".to_string(),
            location: crate::system::map_loader::Coord3D::new(start_x + 10.0, 15.0, 0.0),
            path_label1: "ScriptActionPath".to_string(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        terrain.admit_waypoint_link_for_test(1, 2);
    }

    #[test]
    fn script_action_exact_world_waypoint_chain_uses_owner_world_with_same_name_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&owner, 20.0);
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.waypoint_chain_by_name("ScriptActionPathStart", 8)
        });

        assert_eq!(observed.len(), 2);
        assert_eq!(observed[0].x, 20.0);
        assert_eq!(observed[1].x, 30.0);
    }

    #[test]
    fn script_action_exact_world_waypoint_chain_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.waypoint_chain_by_name("ScriptActionPathStart", 8)
        });

        assert!(observed.is_empty());
    }

    #[test]
    fn script_action_exact_world_closest_waypoint_uses_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&owner, 20.0);
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.closest_waypoint_on_path(&Coord3D::new(24.0, 5.0, 0.0), "ScriptActionPath")
        })
        .expect("owner closest waypoint");

        assert_eq!(observed.x, 20.0);
    }

    #[test]
    fn script_action_exact_world_closest_waypoint_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.closest_waypoint_on_path(&Coord3D::new(224.0, 5.0, 0.0), "ScriptActionPath")
        });

        assert_eq!(observed, None);
    }

    #[derive(Debug, Default)]
    struct RecordingFx {
        positions: Mutex<Vec<(FXListId, Coord3D)>>,
    }

    impl FXListManagerInterface for RecordingFx {
        fn do_fx_pos(&self, fx_list: FXListId, position: &Coord3D, _matrix: Option<&glam::Mat4>) {
            self.positions.lock().unwrap().push((fx_list, *position));
        }

        fn do_fx_obj(&self, _fx_list: FXListId, _object_id: crate::common::ThingId) {}

        fn do_fx_for_object(&self, _fx_list: FXListId, _object: &crate::object::Object) {}

        fn do_fx_for_host_objects(
            &self,
            _fx_list: FXListId,
            _primary: &crate::helpers::HostFxObjectPose,
            _secondary: Option<&crate::helpers::HostFxObjectPose>,
        ) {
        }
    }

    #[test]
    fn script_action_exact_world_fx_uses_owner_world_manager_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_fx = Arc::new(RecordingFx::default());
        let foreign_fx = Arc::new(RecordingFx::default());
        crate::helpers::register_fx_list_manager_on(&owner, owner_fx.clone());
        crate::helpers::register_fx_list_manager_on(&foreign, foreign_fx.clone());

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let pos = Coord3D::new(7.0, 8.0, 9.0);
        assert!(with_world_services(&foreign, || {
            port.do_fx_at_position("ScriptActionFx", &pos)
        }));

        let owner_positions = owner_fx.positions.lock().unwrap();
        assert_eq!(owner_positions.len(), 1);
        assert_eq!(owner_positions[0].1, pos);
        assert!(foreign_fx.positions.lock().unwrap().is_empty());
    }

    #[test]
    fn script_action_exact_world_fx_empty_owner_never_uses_foreign_active_manager() {
        let owner = new_world_services();
        let foreign = new_world_services();
        let foreign_fx = Arc::new(RecordingFx::default());
        crate::helpers::register_fx_list_manager_on(&foreign, foreign_fx.clone());

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let pos = Coord3D::new(7.0, 8.0, 9.0);
        assert!(!with_world_services(&foreign, || {
            port.do_fx_at_position("ScriptActionFx", &pos)
        }));
        assert!(foreign_fx.positions.lock().unwrap().is_empty());
    }

    fn admit_observer_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        object: &Arc<RwLock<crate::object::Object>>,
    ) {
        with_world_services(world, || {
            crate::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
        });
    }

    fn prepare_observer_roster(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        members: &[ObjectID],
    ) {
        let player = crate::player::Player::new_for_world(1, world);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world.players().write().unwrap().set_local_player_index(1);
        let prototype = world
            .team_factory()
            .lock()
            .unwrap()
            .init_team_owned("ObserverRoster".into(), "Owner".into(), false, None, Some(1))
            .unwrap();
        {
            let players = world.players().read().unwrap();
            let player = players.get_player(1).unwrap();
            player.write().unwrap().add_team_to_list(prototype);
        }
        let team = world
            .team_factory()
            .lock()
            .unwrap()
            .restore_owned_team_instance("ObserverRoster", 77, Some(1))
            .unwrap();
        team.write().unwrap().restore_owned_members(members);
    }

    fn observer_kind_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        kinds: &[KindOf],
    ) {
        let mut template = DefaultThingTemplate::new(format!("ObserverKindObject{id}").into());
        for kind in kinds {
            template.add_kind_of(*kind);
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        admit_observer_object(world, &object);
    }

    fn prepare_observer_scan_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        display_name: &str,
        foreign_shape: bool,
    ) {
        const FIRST: ObjectID = 0x00B5_0001;
        const SECOND: ObjectID = 0x00B5_0002;
        prepare_observer_roster(world, &[FIRST, SECOND]);
        if let Some(player) = world.players().read().unwrap().get_player(1).cloned() {
            let mut player = player.write().unwrap();
            player.set_display_name(display_name);
            player.set_player_type(crate::player::PlayerType::Human, false);
        }
        if foreign_shape {
            observer_kind_object(world, FIRST, &[KindOf::Score, KindOf::Structure]);
            observer_kind_object(world, SECOND, &[KindOf::Score, KindOf::Structure]);
        } else {
            observer_kind_object(world, FIRST, &[KindOf::Score]);
            observer_kind_object(world, SECOND, &[KindOf::Score, KindOf::Structure]);
        }
    }

    #[test]
    fn control_bar_observer_roster_uses_owner_world_with_same_id_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_observer_scan_world(&owner, "OwnerObserverPlayer", false);
        prepare_observer_scan_world(&foreign, "ForeignObserverPlayer", true);
        owner
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_SINGLE_PLAYER);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_observer_roster_scan())
            .expect("owner observer scan");
        let player = scan
            .players
            .iter()
            .find(|player| player.index == 1)
            .expect("owner player");

        assert!(scan.multiplayer);
        assert_eq!(player.display_name, "OwnerObserverPlayer");
        assert_eq!(player.num_units, 1);
        assert_eq!(player.num_buildings, 1);
    }

    #[test]
    fn control_bar_observer_roster_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_observer_scan_world(&foreign, "ForeignObserverPlayer", true);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_observer_roster_scan())
            .expect("empty owner scan is authoritative");

        assert!(scan.players.is_empty());
        assert!(!scan.multiplayer);
    }

}
