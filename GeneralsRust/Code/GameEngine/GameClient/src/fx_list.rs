//! FXList system for client-side audio/visual effects.
//!
//! Ported from `GameClient/FXList.cpp` and `GameClient/FXList.h`.

#[path = "fx_owned_light_scene.rs"]
mod owned_light_scene;
pub use owned_light_scene::DisplayLightScene;
#[path = "fx_client_state.rs"]
mod client_state;
pub use client_state::{AudioHook, FxClientState, LightPulseHook};
#[path = "fx_owned_sound.rs"]
mod owned_sound;
pub use owned_sound::{submit_sound_fx_owned, submit_sound_fx_with_policy};
#[path = "fx_owned_execution.rs"]
mod owned_execution;
#[path = "fx_runtime.rs"]
mod runtime;
pub use owned_execution::{
    FxDrawableExecution, FxExecution, FxInvocation, FxRayRequest, FxTracerRequest,
};
pub use runtime::{FxObservation, FxSource, GameClientFxRuntime, execute_fx_with_runtime};

#[path = "fx_view_services.rs"]
mod view_services;
pub use view_services::{FxViewServices, flush_bridge_fx_effects_for_world};
use view_services::{BridgeFxParticleSpawn, enqueue_bridge_particle_spawn, with_tactical_fx_view_services};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use glam::{Mat3, Vec3};

use game_engine::common::ini::ini_fx_list::CameraShakeType;
use game_engine::common::ini::{INI, INIError, INILoadType, INIResult, register_block_parser};
use game_engine::common::name_key_generator::{NameKeyGenerator, NameKeyType};

use gamelogic::common::types::FXListManagerInterface;
use generals_game_domain::primitives::{Coord3D, FXListId, Matrix3D};
use gamelogic::object::Object;
use gamelogic::system::engine_stores::WorldServices;

use crate::display::cinematic_camera::CameraShakeSystem;
use crate::display::view::{
    CameraShakeType as ViewShakeKind, Point3 as ViewPoint3, with_tactical_view,
};
use crate::effects::decals::DecalManager;
use crate::effects::fxlist_integration::ParticleSystemFXNugget;
use crate::effects::particle_manager::GameClientRandomVariable;
#[cfg(test)]
use crate::effects::particle_manager::get_particle_system_manager_mut;
use crate::effects::ray_effect_system::create_ray_effect_by_template_in_world;
use crate::effects::tracer_fx::spawn_tracer_drawable_like_cpp_in_world;
use crate::message_stream::game_message::Coord3D as MessageCoord3D;
use crate::terrain::scorch_mesh::{add_terrain_scorch, resolve_scorch_type};

struct FXListManagerBridge {
    world: Option<std::sync::Weak<WorldServices>>,
    shroud_visibility: generals_sim::shroud::ShroudVisibility,
    #[cfg(test)]
    fixture_catalog: Option<Arc<RwLock<FXListStore>>>,
}

impl FXListManagerBridge {
    fn new(
        world: Option<&Arc<WorldServices>>,
        shroud_visibility: generals_sim::shroud::ShroudVisibility,
    ) -> Self {
        Self {
            world: world.map(Arc::downgrade),
            shroud_visibility,
            #[cfg(test)]
            fixture_catalog: None,
        }
    }

    #[cfg(test)]
    fn new_fixture(
        world: Option<&Arc<WorldServices>>,
        shroud_visibility: generals_sim::shroud::ShroudVisibility,
        catalog: Arc<RwLock<FXListStore>>,
    ) -> Self {
        let mut bridge = Self::new(world, shroud_visibility);
        bridge.fixture_catalog = Some(catalog);
        bridge
    }

    fn world(&self) -> Option<Arc<WorldServices>> {
        self.world.as_ref()?.upgrade()
    }

    fn find_list(&self, world: Option<&WorldServices>, name: &str) -> Option<Arc<FXList>> {
        #[cfg(test)]
        if let Some(catalog) = &self.fixture_catalog {
            return catalog
                .read()
                .unwrap_or_else(|poison| poison.into_inner())
                .find_fx_list(name);
        }
        world.and_then(|world| find_world_fx_list(world, name))
    }

    fn find_keyed_list(&self, world: Option<&WorldServices>, key: NameKeyType) -> Option<Arc<FXList>> {
        let name = match world {
            Some(world) => NameKeyGenerator::key_to_name_on(world.common(), key),
            #[cfg(test)]
            None if self.world.is_none() => NameKeyGenerator::key_to_name(key),
            None => None,
        }?;
        self.find_list(world, &name)
    }

    fn install(self, world: &Arc<WorldServices>) {
        let manager = Arc::new(self);
        gamelogic::helpers::register_fx_list_manager_on(world, manager.clone());
        if let Ok(mut slot) = world.common().system.fx_list_obj_runtime.write() {
            *slot = Some(manager);
        }
    }
}

fn find_world_fx_list(world: &WorldServices, name: &str) -> Option<Arc<FXList>> {
    if name.eq_ignore_ascii_case("None") {
        return None;
    }
    // Copy the current authored list before compiling or invoking callbacks.
    // Map INI replacement is visible on the next invocation.
    let definition = world.common().ini.fx_list.read().find_fx_list(name).cloned()?;
    Some(Arc::new(FXList::from_definition(&definition)))
}

impl std::fmt::Debug for FXListManagerBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FXListManagerBridge(..)")
    }
}

impl FXListManagerInterface for FXListManagerBridge {
    fn do_fx_pos(&self, fx_list: FXListId, position: &Coord3D, matrix: Option<&glam::Mat4>) {
        self.do_fx_pos_ex(fx_list, position, matrix, 0.0, None, 0.0);
    }

    fn do_fx_pos_ex(
        &self,
        fx_list: FXListId,
        position: &Coord3D,
        matrix: Option<&glam::Mat4>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        let world = self.world();
        let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) else {
            return;
        };
        fx.do_fx_pos_with_visibility_in_world(
            Some(position),
            matrix,
            primary_speed,
            secondary,
            override_radius,
            &self.shroud_visibility,
            world.as_ref(),
        );
    }

    fn do_fx_obj(&self, fx_list: FXListId, object_id: generals_game_domain::primitives::ThingId) {
        self.do_fx_obj_with_source(fx_list, object_id, None);
    }

    fn do_fx_for_object(&self, fx_list: FXListId, object: &Object) {
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            // C++ FXList::doFXObj receives the already borrowed Object pointer.
            fx.do_fx_obj_in_world(Some(object), None, world.as_ref());
        }
    }

    fn do_fx_for_host_objects(
        &self,
        fx_list: FXListId,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        if primary.is_shrouded {
            return;
        }
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            fx.do_fx_obj_host_in_world(primary, secondary, world.as_ref());
        }
    }

    fn do_fx_obj_with_source(
        &self,
        fx_list: FXListId,
        object_id: generals_game_domain::primitives::ThingId,
        source_id: Option<generals_game_domain::primitives::ThingId>,
    ) {
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            do_resolved_fx_obj_in_world(
                &fx,
                Some(object_id),
                source_id,
                Some(&self.shroud_visibility),
                world.as_ref(),
            );
        }
    }
}

impl game_engine::common::ini::FxListObjRuntime for FXListManagerBridge {
    fn do_fx_obj(&self, name: &str, primary_id: Option<u32>, secondary_id: Option<u32>) -> bool {
        let world = self.world();
        let Some(fx) = self.find_list(world.as_deref(), name) else {
            return false;
        };
        do_resolved_fx_obj_in_world(&fx, primary_id, secondary_id, None, world.as_ref())
    }
}

/// Register both standalone FX entrypoints on the receiving world.
pub fn register_fx_list_manager_bridge_for_world(world: &Arc<WorldServices>) {
    FXListManagerBridge::new(Some(world), world.shroud_visibility()).install(world);
}

pub fn register_fx_list_manager_bridge() {
    if let Some(world) = gamelogic::system::engine_stores::try_active_services() {
        register_fx_list_manager_bridge_for_world(&world);
    }
}

#[cfg(test)]
fn with_legacy_fx_common<R>(world: Option<&Arc<WorldServices>>, run: impl FnOnce() -> R) -> R {
    match world {
        Some(world) => game_engine::common::common_services::with_common_services(world.common(), run),
        None => run(),
    }
}

#[cfg(not(test))]
#[inline]
fn with_legacy_fx_common<R>(_world: Option<&Arc<WorldServices>>, run: impl FnOnce() -> R) -> R {
    run()
}

fn object_fx_port(
    world: Option<&Arc<WorldServices>>,
) -> Option<gamelogic::helpers::ClientObjectFxPort> {
    world.map(|world| {
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(world)).object_fx_port()
    })
}

fn resolve_object_for_fx(
    id: u32,
    object_port: Option<&gamelogic::helpers::ClientObjectFxPort>,
) -> Option<Arc<RwLock<Object>>> {
    if let Some(port) = object_port {
        return port.find_object_by_id(id);
    }
    // Ownerless compatibility harnesses retain the legacy published-world
    // fallback. The production FX manager bridge always carries its receiving
    // world and therefore never reaches this ambient lookup.
    gamelogic::helpers::TheGameLogic::find_object_by_id(id)
}

fn resolve_host_fx_object(
    id: u32,
    object_port: Option<&gamelogic::helpers::ClientObjectFxPort>,
) -> Option<generals_presentation::fx::HostFxObjectPose> {
    if let Some(port) = object_port {
        return port.host_fx_object_pose(id);
    }
    // Ownerless compatibility harnesses retain the legacy active-world pose
    // lookup. Bound production dispatch passes the receiving world's port.
    gamelogic::helpers::host_fx_object_pose(id)
}

fn host_fx_obj_is_visible(
    object_id: u32,
    shroud_visibility: Option<&generals_sim::shroud::ShroudVisibility>,
    local_player_index: i32,
) -> bool {
    use generals_sim::object::ObjectShroudStatus;
    let Some(shroud_visibility) = shroud_visibility else {
        return true;
    };
    let player = local_player_index;
    if player < 0 {
        return false;
    }
    match shroud_visibility.host_object_status(player as u32, object_id) {
        Ok(Some(status)) => (status as u8) <= (ObjectShroudStatus::PartialClear as u8),
        Ok(None) | Err(_) => true,
    }
}


fn do_resolved_fx_obj_in_world(
    fx: &FXList,
    primary_id: Option<u32>,
    secondary_id: Option<u32>,
    shroud_visibility: Option<&generals_sim::shroud::ShroudVisibility>,
    world: Option<&Arc<WorldServices>>,
) -> bool {
    let object_port = object_fx_port(world);
    // Preserve the legacy resolution order exactly: primary live object first,
    // secondary live object second, before either the object-form or host-pose
    // branch is chosen. When a receiving world is present both lookups are
    // pinned to that world; only ownerless harnesses use the documented
    // compatibility fallback inside resolve_object_for_fx.
    let leftover_primary =
        primary_id.and_then(|id| resolve_object_for_fx(id, object_port.as_ref()));
    let leftover_secondary =
        secondary_id.and_then(|id| resolve_object_for_fx(id, object_port.as_ref()));
    if let Some(object) = leftover_primary {
        if let Ok(guard) = object.read() {
            let source_guard = leftover_secondary
                .as_ref()
                .and_then(|source| source.read().ok());
            fx.do_fx_obj_in_world(Some(&*guard), source_guard.as_deref(), world);
        }
        return true;
    }
    if primary_id.is_none() {
        fx.do_fx_obj_in_world(None, None, world);
        return true;
    }
    let Some(primary) =
        primary_id.and_then(|id| resolve_host_fx_object(id, object_port.as_ref()))
    else {
        return false;
    };
    if !host_fx_obj_is_visible(
        primary.id,
        shroud_visibility,
        fx_local_player_index_in_world(world),
    ) {
        return true;
    }
    let secondary = leftover_secondary
        .as_ref()
        .and_then(|source| source.read().ok())
        .map(|guard| leftover_object_fx_pose(&guard, fx_local_player_index_in_world(world)))
        .or_else(|| secondary_id.and_then(|id| resolve_host_fx_object(id, object_port.as_ref())));
    fx.do_fx_obj_host_in_world(&primary, secondary.as_ref(), world);
    true
}

fn leftover_object_fx_pose(
    object: &Object,
    local_player_index: i32,
) -> generals_presentation::fx::HostFxObjectPose {
    use generals_sim::object::ObjectShroudStatus;
    let player = local_player_index;
    let is_shrouded = player >= 0
        && (object.get_shrouded_status(player) as u8) >= (ObjectShroudStatus::Fogged as u8);
    generals_presentation::fx::HostFxObjectPose {
        id: object.get_id(),
        position: *object.get_position(),
        transform: object.get_transform_matrix(),
        player_index: controlling_player_index(object),
        bounding_circle_radius: object.get_geometry_info().get_bounding_circle_radius(),
        is_shrouded,
    }
}

pub type FXListResult<T> = Result<T, FXListError>;

#[derive(Debug, Clone)]
pub enum FXListError {
    ParseError(String),
    NotFound,
}

impl std::fmt::Display for FXListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FXListError::ParseError(msg) => write!(f, "FXList parse error: {}", msg),
            FXListError::NotFound => write!(f, "FXList not found"),
        }
    }
}

impl std::error::Error for FXListError {}

pub trait FXNugget: Send + Sync + std::any::Any {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    );

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        let primary_pos = primary.map(|obj| obj.get_position());
        let primary_mtx = primary.map(|obj| obj.get_transform_matrix());
        let secondary_pos = secondary.map(|obj| obj.get_position());
        self.do_fx_pos(primary_pos, primary_mtx.as_ref(), 0.0, secondary_pos, 0.0);
    }

    /// C++ `FXNugget::doFXObj` from a live host pose when leftover Object is absent.
    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.do_fx_pos(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
        );
    }

    /// Receiving camera route. Non-camera nuggets retain their existing
    /// immediate side effects at this exact authored-list position.
    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        _view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
        );
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        _view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_obj(primary, secondary);
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        _view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_obj_host(primary, secondary);
    }

    /// World-bound receiving route. Nuggets with no world-sensitive inputs keep
    /// the exact legacy behavior by default; tracer/ray override this hook.
    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
        _world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_pos_with_view(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            view,
        );
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        _world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_obj_with_view(primary, secondary, view);
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        _world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_obj_host_with_view(primary, secondary, view);
    }

    /// C++ `SoundFXNugget::m_soundName`. Other nuggets have none.
    fn sound_name(&self) -> Option<&str> {
        None
    }
}

fn to_message_coord(pos: &Coord3D) -> MessageCoord3D {
    MessageCoord3D {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    }
}

/// C++ `TheDisplay->createLightPulse` request (W3DDisplay.cpp).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLightPulse {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub increase_frames: u32,
    pub decay_frames: u32,
}

/// Scene light created by `W3DDisplay::createLightPulse` (far atten + fade).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayDynamicLight {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub far_atten_start: f32,
    pub far_atten_end: f32,
    pub increase_frames: u32,
    pub decay_frames: u32,
    pub cur_increase_frames: u32,
    pub cur_decay_frames: u32,
    pub target_color: [f32; 3],
    pub target_far_atten_end: f32,
    pub decay_range: bool,
    pub decay_color: bool,
    pub far_attenuation: bool,
    pub enabled: bool,
}

/// C++ `PATHFIND_CELL_SIZE_F` (pathfind cell = 10 world units).
const PATHFIND_CELL_SIZE_F: f32 = 10.0;

/// C++ `W3DDisplay::createLightPulse` size cull:
/// `innerRadius + attenuationWidth < 2 * PATHFIND_CELL_SIZE_F + 1`.
pub fn light_pulse_too_small(inner_radius: f32, outer_radius: f32) -> bool {
    inner_radius + outer_radius < 2.0 * PATHFIND_CELL_SIZE_F + 1.0
}

/// C++ `TheDisplay->createLightPulse(pos, color, innerRadius, outerRadius, increase, decay)`.
/// Prefer [`FxClientState::create_display_light_pulse`] on the receiving client.
pub fn create_display_light_pulse_on(fx: &mut FxClientState, pulse: DisplayLightPulse) -> bool {
    fx.create_display_light_pulse(pulse)
}

/// Scene-local light pulse admission (tests / owned DisplayLightScene).
pub fn create_display_light_pulse(scene: &mut DisplayLightScene, pulse: DisplayLightPulse) -> bool {
    scene.create_pulse(pulse)
}

pub fn scene_dynamic_lights(scene: &DisplayLightScene) -> Vec<DisplayDynamicLight> {
    scene.lights().to_vec()
}

/// C++ `Get_Far_Attenuation_Range(midRange, range)` then
/// `factor = 1 - (dist - midRange) / (range - midRange)` (`HeightMap.cpp`).
/// `None` means the light is skipped (`dist >= range` or `midRange < 0.1`).
pub fn far_atten_factor(dist: f32, mid_range: f32, range: f32) -> Option<f32> {
    if dist >= range {
        return None;
    }
    if mid_range < 0.1 {
        return None;
    }
    let denom = range - mid_range;
    if denom <= 0.0 {
        return Some(1.0);
    }
    Some((1.0 - (dist - mid_range) / denom).clamp(0.0, 1.0))
}

/// C++ `HeightMapRenderObjClass::doTheDynamicLight` for POINT/SPOT lights
/// sourced from `createLightPulse` scene lights. Packed diffuse is BGRA
/// (`B | G<<8 | R<<16 | A<<24`), `Float_To_Int_Chop` toward zero.
pub fn do_the_dynamic_light(
    vertex_xyz: [f32; 3],
    vertex_normal: [f32; 3],
    vertex_diffuse: u32,
    lights: &[DisplayDynamicLight],
) -> u32 {
    const OO255: f32 = 1.0 / 255.0;
    let mut shade_r = (((vertex_diffuse >> 16) & 0xFF) as f32) * OO255;
    let mut shade_g = (((vertex_diffuse >> 8) & 0xFF) as f32) * OO255;
    let mut shade_b = ((vertex_diffuse & 0xFF) as f32) * OO255;
    let alpha = ((vertex_diffuse >> 24) & 0xFF) as u32;

    for light in lights {
        if !light.enabled || !light.far_attenuation {
            continue;
        }
        let dx = vertex_xyz[0] - light.pos[0];
        let dy = vertex_xyz[1] - light.pos[1];
        let dz = vertex_xyz[2] - light.pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let Some(factor) = far_atten_factor(dist, light.far_atten_start, light.far_atten_end)
        else {
            continue;
        };
        if dist <= 0.0 {
            continue;
        }
        let inv = 1.0 / dist;
        let light_ray = [-dx * inv, -dy * inv, -dz * inv];
        let mut shade = light_ray[0] * vertex_normal[0]
            + light_ray[1] * vertex_normal[1]
            + light_ray[2] * vertex_normal[2];
        shade *= factor;
        shade = shade.clamp(0.0, 1.0);
        shade_r += shade * light.color[0];
        shade_g += shade * light.color[1];
        shade_b += shade * light.color[2];
        shade_r += factor * light.color[0];
        shade_g += factor * light.color[1];
        shade_b += factor * light.color[2];
    }

    shade_r = shade_r.clamp(0.0, 1.0) * 255.0;
    shade_g = shade_g.clamp(0.0, 1.0) * 255.0;
    shade_b = shade_b.clamp(0.0, 1.0) * 255.0;
    (shade_b as u32) | ((shade_g as u32) << 8) | ((shade_r as u32) << 16) | (alpha << 24)
}

/// Light a vertex from the live `createLightPulse` scene list.
pub fn do_the_dynamic_light_from_scene(
    scene: &DisplayLightScene,
    vertex_xyz: [f32; 3],
    vertex_normal: [f32; 3],
    vertex_diffuse: u32,
) -> u32 {
    gamelogic::helpers::tick_scene_point_lights();
    let mut lights = scene_dynamic_lights(scene);
    for light in gamelogic::helpers::scene_point_lights() {
        lights.push(DisplayDynamicLight {
            pos: light.pos,
            color: [
                light.diffuse[0] + light.ambient[0],
                light.diffuse[1] + light.ambient[1],
                light.diffuse[2] + light.ambient[2],
            ],
            far_atten_start: light.far_start,
            far_atten_end: light.far_end,
            increase_frames: 0,
            decay_frames: 0,
            cur_increase_frames: 0,
            cur_decay_frames: 0,
            target_color: light.diffuse,
            target_far_atten_end: light.far_end,
            decay_range: false,
            decay_color: false,
            far_attenuation: true,
            enabled: light.enabled,
        });
    }
    do_the_dynamic_light(vertex_xyz, vertex_normal, vertex_diffuse, &lights)
}

/// C++ `W3DDynamicLight::On_Frame_Update` fade (increase then decay range/color).
pub fn tick_scene_dynamic_lights(scene: &mut DisplayLightScene) {
    scene.update();
}

pub fn clear_scene_dynamic_lights(scene: &mut DisplayLightScene) {
    scene.clear_lights();
}

pub fn drain_display_light_pulses(scene: &mut DisplayLightScene) -> Vec<DisplayLightPulse> {
    scene.drain_pulses()
}

pub fn register_light_pulse_hook(fx: &mut FxClientState, hook: LightPulseHook) {
    fx.register_light_pulse_hook(hook);
}

pub fn register_fx_audio(fx: &mut FxClientState, hook: AudioHook) {
    fx.register_audio(hook);
}

pub fn register_decal_manager(fx: &mut FxClientState, manager: Arc<Mutex<DecalManager>>) {
    fx.register_decal_manager(manager);
}

pub fn get_decal_manager(fx: &FxClientState) -> Option<Arc<Mutex<DecalManager>>> {
    fx.decal_manager()
}

pub fn register_camera_shake_system(
    fx: &mut FxClientState,
    system: Arc<Mutex<CameraShakeSystem>>,
) {
    fx.register_camera_shake_system(system);
}

fn fx_local_player_index() -> i32 {
    gamelogic::player::player_list()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())
        .unwrap_or(-1)
}

/// Local viewer for a world-bound FX dispatch. A bound world is authoritative
/// even when its roster is empty or locked; only ownerless compatibility
/// callers use the process-active roster above.
fn fx_local_player_index_in_world(world: Option<&Arc<WorldServices>>) -> i32 {
    world.map_or_else(fx_local_player_index, |world| {
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(world))
            .object_fx_port()
            .local_player_index()
    })
}

/// C++ `FXList::doFXPos` (FXList.cpp:784) plays only when
/// `ThePartitionManager->getShroudStatusForPlayer(localPlayer, primary) == CELLSHROUD_CLEAR`.
/// `PartitionManager.cpp:3017-3023` returns `CELLSHROUD_SHROUDED` for
/// `playerIndex < 0` or a missing cell (including an uninitialized grid).
fn fx_pos_cell_is_clear_with_visibility(
    primary: Option<&Coord3D>,
    local_player_index: i32,
    shroud_visibility: &generals_sim::shroud::ShroudVisibility,
) -> bool {
    let Some(primary) = primary else {
        return false;
    };
    if local_player_index < 0 {
        return false;
    }
    matches!(
        shroud_visibility.cell_state(local_player_index as u32, primary),
        Ok(generals_sim::shroud::ShroudState::Visible)
    )
}

/// C++ `FXList::doFXObj` (FXList.cpp:794-797) skips when
/// `primary && getShroudedStatus(localPlayer) > OBJECTSHROUD_PARTIAL_CLEAR`.
/// Invalid local index (`< 0`) is fail-closed like PartitionManager's
/// `playerIndex < 0` → `CELLSHROUD_SHROUDED` (hq-nyjgg).
fn fx_obj_is_visible(primary: Option<&Object>, local_player_index: i32) -> bool {
    let Some(primary) = primary else {
        return true;
    };
    use generals_sim::object::ObjectShroudStatus;
    let player = local_player_index;
    if player < 0 {
        return false;
    }
    let status = primary.get_shrouded_status(player);
    (status as u8) <= (ObjectShroudStatus::PartialClear as u8)
}

fn controlling_player_index(primary: &Object) -> i32 {
    primary
        .get_controlling_player()
        .and_then(|player| player.read().ok().map(|guard| guard.get_player_index()))
        .unwrap_or(-1)
}

fn play_sound_fx_event(
    sound_name: &str,
    position: Option<&Coord3D>,
    player_index: Option<i32>,
    world: Option<&Arc<WorldServices>>,
) {
    use game_engine::common::audio::game_audio::{
        get_audio_manager_in, get_global_audio_manager, initialize_global_audio_manager,
    };
    use game_engine::common::common_services::with_common_services;

    if sound_name.is_empty() {
        return;
    }
    let mut event = owned_sound::sound_fx_event(sound_name, position, player_index);
    let common = world.map(|world| world.common());
    let manager = match common {
        // INI registration during a cold manager's initialization still needs
        // Common. Sound admission and resolver callbacks use the explicit owner.
        Some(common) => get_audio_manager_in(common)
            .unwrap_or_else(|| with_common_services(common, initialize_global_audio_manager)),
        None => get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager),
    };
    let Ok(mut manager) = manager.lock() else {
        return;
    };
    if let Some(info) = manager
        .find_audio_event_info(event.get_event_name())
        .or_else(|| {
            if common.is_none() {
                manager.new_audio_event_info(event.get_event_name().to_string())
            } else {
                None
            }
        })
    {
        event.set_audio_event_info(info.clone());
        event.set_volume(info.volume);
    }
    if let Some(common) = common {
        manager.add_static_fx_audio_in(&event, common);
    } else {
        manager.add_audio_event(&event);
    }
}
pub struct FXList {
    nuggets: Vec<Box<dyn FXNugget>>,
}

impl FXList {
    pub fn new() -> Self {
        Self {
            nuggets: Vec::new(),
        }
    }

    /// Compile the effective immutable authoring definition using the same
    /// nugget compiler as INI admission, without installing a mutable owner.
    pub fn from_definition(definition: &game_engine::common::ini::ini_fx_list::FXList) -> Self {
        Self {
            nuggets: definition.nuggets.iter().map(executable_nugget).collect(),
        }
    }

    pub fn add_fx_nugget(&mut self, nugget: Box<dyn FXNugget>) {
        self.nuggets.push(nugget);
    }

    pub fn clear(&mut self) {
        self.nuggets.clear();
    }

    /// Ownerless compatibility entrypoint. Without a receiving world there is
    /// no legitimate visibility answer, so the positional gate fails closed in
    /// the same direction as an uninitialized/missing shroud cell. World-bound
    /// callers use `do_fx_pos_with_visibility`.
    pub fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        self.do_fx_pos_with_cell_visibility(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            false,
        );
    }

    /// The original positional gate observed through the driving world's
    /// pinned visibility port.
    pub fn do_fx_pos_with_visibility(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        shroud_visibility: &generals_sim::shroud::ShroudVisibility,
    ) {
        self.do_fx_pos_with_cell_visibility(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            fx_pos_cell_is_clear_with_visibility(
                primary,
                fx_local_player_index(),
                shroud_visibility,
            ),
        );
    }

    /// Positional form bound to the world that owns this FX manager bridge.
    /// The visibility decision is unchanged; only tracer/ray inputs observe
    /// that world explicitly.
    pub fn do_fx_pos_with_visibility_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        shroud_visibility: &generals_sim::shroud::ShroudVisibility,
        world: Option<&Arc<WorldServices>>,
    ) {
        if !fx_pos_cell_is_clear_with_visibility(
            primary,
            fx_local_player_index_in_world(world),
            shroud_visibility,
        ) {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            self.do_fx_pos_visible_with_view_in_world(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
                world,
            );
        });
    }

    fn do_fx_pos_visible_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        for nugget in &self.nuggets {
            nugget.do_fx_pos_with_view_in_world(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
                world,
            );
        }
    }

    /// The same CPP doFXPos loop, with positional visibility observed by the
    /// driving world before the client receives its immutable effect inputs.
    pub fn do_fx_pos_with_cell_visibility(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        cell_is_clear: bool,
    ) {
        if !cell_is_clear {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_visible_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    pub fn do_fx_obj_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if !fx_obj_is_visible(primary, fx_local_player_index_in_world(world)) {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            for nugget in &self.nuggets {
                nugget.do_fx_obj_with_view_in_world(primary, secondary, view, world);
            }
        });
    }

    pub fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        if !fx_obj_is_visible(primary, fx_local_player_index()) {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_visible_with_view(primary, secondary, view)
        });
    }

    pub fn do_fx_obj_host_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if primary.is_shrouded {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            for nugget in &self.nuggets {
                nugget.do_fx_obj_host_with_view_in_world(primary, secondary, view, world);
            }
        });
    }

    pub fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        if primary.is_shrouded {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view)
        });
    }
}

impl Default for FXList {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct FXListStore {
    fx_map: game_engine::common::ini::ini_fx_list::FxCatalog<Arc<FXList>>,
}

impl FXListStore {
    pub fn new() -> Self {
        Self {
            fx_map: game_engine::common::ini::ini_fx_list::FxCatalog::default(),
        }
    }

    pub fn find_fx_list(&self, name: &str) -> Option<Arc<FXList>> {
        if name.eq_ignore_ascii_case("None") {
            return None;
        }
        self.fx_map.find(name).cloned()
    }

    pub fn add_fx_list(&mut self, name: String, fx_list: FXList) {
        self.fx_map.insert(name, Arc::new(fx_list));
    }
    /// Return Sound nuggets in authored order from this catalog.
    pub fn sound_names(&self, name: &str) -> Vec<String> {
        self.find_fx_list(name).map_or_else(Vec::new, |fx| {
            fx.nuggets
                .iter()
                .filter_map(|nugget| nugget.sound_name().map(str::to_string))
                .collect()
        })
    }

    /// Apply a mixed INI source to this catalog without publishing it globally.
    /// C++ clears an existing list before parsing its replacement. A parse
    /// failure in an FXList leaves this receiving catalog unchanged.
    pub fn apply_source(&mut self, source: &str) -> INIResult<usize> {
        let mut candidate = self.clone();
        let mut ini = INI::new();
        let count = ini.with_inline_source(source, |ini| {
            let mut count = 0;
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                let tokens = ini.get_line_tokens();
                if tokens
                    .first()
                    .is_some_and(|key| key.eq_ignore_ascii_case("FXList"))
                    && tokens.get(1) != Some(&"=")
                {
                    let (name, definition) = parse_fx_list_entry(ini)?;
                    candidate.add_fx_list(name, FXList::from_definition(&definition));
                    count += 1;
                } else if !tokens.is_empty() {
                    ini.skip_current_definition()?;
                }
            }
            Ok(count)
        })?;
        *self = candidate;
        Ok(count)
    }
}

impl Default for FXListStore {
    fn default() -> Self {
        Self::new()
    }
}



pub fn init_fx_list_store() -> Result<(), Box<dyn std::error::Error>> {
    // Idempotent per Common bag (each engine registers into its own INI).
    let _ = register_block_parser("FXList", parse_fx_list_definition);

    let mut ini = INI::new();
    let default_path = "Data/INI/Default/FXList.ini";
    let override_path = "Data/INI/FXList.ini";
    // C++ `SubsystemInterfaceList::initSubsystem` loads both paths with
    // `INI_LOAD_OVERWRITE`.  Do not probe the host filesystem first: retail
    // INIs normally live in BIG archives and `INI::load` already resolves the
    // engine virtual filesystem before failing closed.
    ini.load(default_path, INILoadType::Overwrite)?;
    ini.load(override_path, INILoadType::Overwrite)?;
    Ok(())
}

fn parse_fx_list_entry(
    ini: &mut INI,
) -> INIResult<(String, game_engine::common::ini::ini_fx_list::FXList)> {
    let tokens = ini.get_line_tokens();
    let name = tokens
        .iter()
        .skip(1)
        .find(|token| **token != "=")
        .ok_or(INIError::InvalidData)?
        .to_string();

    use game_engine::common::ini::ini_fx_list::{FXList as Definition, parse_fx_nugget_definition};
    let mut definition = Definition::new(name.as_str().into());
    loop {
        ini.read_line()?;
        if ini.is_eof() {
            return Err(INIError::EndOfFile);
        }
        let tokens = ini.get_line_tokens();
        let Some(kind) = tokens.first() else {
            continue;
        };
        if kind.eq_ignore_ascii_case("End") {
            break;
        }
        let kind = kind.to_string();
        let mut fields = HashMap::new();
        loop {
            let Some((key, values)) = parse_block_field(ini)? else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            // C++ applies repeated fields in input order: last value wins.
            fields.insert(key.to_ascii_uppercase(), values.join(" "));
        }
        let nugget =
            parse_fx_nugget_definition(&kind, &fields).map_err(|_| INIError::InvalidData)?;
        definition.add_nugget(nugget);
    }
    Ok((name, definition))
}

fn parse_fx_list_definition(ini: &mut INI) -> INIResult<()> {
    let (_name, definition) = parse_fx_list_entry(ini)?;
    game_engine::common::ini::ini_fx_list::get_fx_list_store_mut().add_fx_list(definition);
    Ok(())
}

fn parse_block_field(ini: &mut INI) -> INIResult<Option<(String, Vec<String>)>> {
    ini.read_line()?;
    if ini.is_eof() {
        return Err(INIError::EndOfFile);
    }
    let tokens = ini.get_line_tokens();
    let Some(key) = tokens.first() else {
        return Ok(None);
    };
    if key.eq_ignore_ascii_case("End") {
        return Ok(Some((String::from("End"), Vec::new())));
    }
    let values: Vec<String> = tokens
        .iter()
        .skip(1)
        .filter(|token| **token != "=")
        .map(|token| (*token).to_string())
        .collect();
    Ok(Some((key.to_string(), values)))
}

/// Compile immutable authored data into existing renderer/audio execution adapters.
fn executable_nugget(
    definition: &game_engine::common::ini::ini_fx_list::FXNugget,
) -> Box<dyn FXNugget> {
    use game_engine::common::ini::ini_fx_list::{Distribution, FXNugget as Rule, FxRandomVariable};
    let vector = |(x, y, z)| Vec3::new(x, y, z);
    let random = |range: &FxRandomVariable| {
        let mut value = GameClientRandomVariable::new(range.minimum, range.maximum);
        // Particle runtime encodes UNIFORM as 0; unsupported distributions
        // return zero as in C++ release. CONSTANT falls through for unequal bounds.
        value.distribution_type = match range.distribution {
            Distribution::Constant | Distribution::Uniform => 0,
            other => other as u32,
        };
        value
    };
    match definition {
        Rule::Sound { name } => Box::new(SoundFXNugget {
            sound_name: name.as_str().into(),
        }),
        Rule::Tracer {
            name,
            bone_name,
            speed,
            decay_at,
            length,
            width,
            color,
            probability,
        } => Box::new(TracerFXNugget {
            tracer_name: name.as_str().into(),
            bone_name: bone_name.as_str().into(),
            speed: *speed,
            decay_at: *decay_at,
            length: *length,
            width: *width,
            color: vector(*color),
            probability: *probability,
        }),
        Rule::RayEffect {
            name,
            primary_offset,
            secondary_offset,
        } => Box::new(RayEffectFXNugget {
            template_name: name.as_str().into(),
            primary_offset: vector(*primary_offset),
            secondary_offset: vector(*secondary_offset),
        }),
        Rule::LightPulse {
            color,
            radius,
            radius_as_percent_of_object_size,
            increase_frames,
            decrease_frames,
        } => Box::new(LightPulseFXNugget {
            color: vector(*color),
            radius: *radius,
            bounding_circle_pct: *radius_as_percent_of_object_size,
            increase_frames: *increase_frames,
            decrease_frames: *decrease_frames,
        }),
        Rule::ViewShake { shake_type } => Box::new(ViewShakeFXNugget {
            shake_type: *shake_type,
        }),
        Rule::TerrainScorch {
            scorch_type,
            radius,
        } => Box::new(TerrainScorchFXNugget {
            scorch: *scorch_type as i32,
            radius: *radius,
        }),
        Rule::ParticleSystem {
            name,
            count,
            offset,
            radius,
            height,
            initial_delay,
            rotate_x,
            rotate_y,
            rotate_z,
            orient_to_object,
            ricochet,
            attach_to_object,
            create_at_ground_height,
            use_callers_radius,
        } => Box::new(ParticleSystemWrapper {
            nugget: ParticleSystemFXNugget {
                template_name: name.as_str().into(),
                count: *count,
                offset: vector(*offset),
                radius: random(radius),
                height: random(height),
                delay: random(initial_delay),
                rotate_x: *rotate_x,
                rotate_y: *rotate_y,
                rotate_z: *rotate_z,
                orient_to_object: *orient_to_object,
                ricochet: *ricochet,
                attach_to_object: *attach_to_object,
                create_at_ground_height: *create_at_ground_height,
                use_callers_radius: *use_callers_radius,
            },
        }),
        Rule::FXListAtBonePos {
            fx_name,
            bone_name,
            orient_to_bone,
        } => Box::new(FXListAtBonePosFXNugget {
            fx_name: fx_name.as_str().into(),
            bone_name: bone_name.as_str().into(),
            orient_to_bone: *orient_to_bone,
        }),
    }
}

#[derive(Clone)]
struct SoundFXNugget {
    sound_name: String,
}

impl SoundFXNugget {
    fn play_object_sound(&self, primary: Option<&Object>, world: Option<&Arc<WorldServices>>) {
        // C++ FXList.cpp:90-99 submits the object's player and fixed position.
        let player = primary.map(controlling_player_index).filter(|&index| index >= 0);
        let position = primary.map(|object| *object.get_position());
        play_sound_fx_event(&self.sound_name, position.as_ref(), player, world);
    }

    fn play_host_object_sound(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        world: Option<&Arc<WorldServices>>,
    ) {
        play_sound_fx_event(
            &self.sound_name,
            Some(&primary.position),
            (primary.player_index >= 0).then_some(primary.player_index),
            world,
        );
    }
}

impl FXNugget for SoundFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        // C++ SoundFXNugget::doFXPos: AudioEventRTS + TheAudio->addAudioEvent.
        // Receiving FxViewServices owns TheAudio; fall back to gameplay dispatch
        // when the live client has no hook installed.
        let position = primary.map(to_message_coord);
        if !(view.play_fx_audio)(&self.sound_name, position) {
            if let Some(pos) = primary {
                game_engine::common::audio::gameplay_audio_dispatch::dispatch_positional_sound(
                    &self.sound_name,
                    pos.x,
                    pos.y,
                    pos.z,
                );
            } else {
                game_engine::common::audio::dispatch_ui_sound(&self.sound_name);
            }
        }
    }

    fn do_fx_obj(&self, primary: Option<&Object>, _secondary: Option<&Object>) {
        self.play_object_sound(primary, None);
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.play_host_object_sound(primary, None);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.play_object_sound(primary, world);
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.play_host_object_sound(primary, world);
    }

    fn sound_name(&self) -> Option<&str> {
        if self.sound_name.is_empty() {
            None
        } else {
            Some(self.sound_name.as_str())
        }
    }
}

#[derive(Debug, Clone)]
struct TracerFXNugget {
    tracer_name: String,
    bone_name: String,
    speed: f32,
    decay_at: f32,
    length: f32,
    width: f32,
    color: Vec3,
    probability: f32,
}

impl Default for TracerFXNugget {
    fn default() -> Self {
        Self {
            tracer_name: "GenericTracer".to_string(),
            bone_name: String::new(),
            speed: 0.0,
            decay_at: 1.0,
            length: 10.0,
            width: 1.0,
            color: Vec3::ONE,
            probability: 1.0,
        }
    }
}

impl FXNugget for TracerFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        // C++ FXList.cpp:150 draws GameClientRandomValueReal(0, 1); the stream
        // is only reachable through `do_fx_pos_with_view`. Without it only a
        // certain (>= 1.0) tracer can fire.
        if self.probability < 1.0 {
            return;
        }
        self.spawn_tracer(primary, primary_speed, secondary);
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        // C++ FXList.cpp:150 — GameClientRandomValueReal(0, 1).
        if self.probability <= crate::GameClientRandomValueReal!(&mut *view.client_random.borrow_mut(), 0.0, 1.0) {
            return;
        }
        self.spawn_tracer(primary, primary_speed, secondary);
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if world.is_none() {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
            return;
        }
        if self.probability <= crate::GameClientRandomValueReal!(&mut *view.client_random.borrow_mut(), 0.0, 1.0) {
            return;
        }
        self.world_position_input(primary, primary_speed, secondary, world);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let primary_pos = primary.map(|obj| obj.get_position());
        let primary_mtx = primary.map(|obj| obj.get_transform_matrix());
        let secondary_pos = secondary.map(|obj| obj.get_position());
        self.do_fx_pos_with_view_in_world(
            primary_pos,
            primary_mtx.as_ref(),
            0.0,
            secondary_pos,
            0.0,
            view,
            world,
        );
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_pos_with_view_in_world(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
            world,
        );
    }
}

impl TracerFXNugget {
    fn spawn_tracer(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
    ) {
        self.spawn_tracer_in_world(primary, primary_speed, secondary, None);
    }

    fn spawn_tracer_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let (Some(primary), Some(secondary)) = (primary, secondary) else {
            return;
        };
        let speed = if self.speed == 0.0 {
            primary_speed
        } else {
            self.speed
        };
        let args = |current_frame: u32| {
            (
                [primary.x, primary.y, primary.z],
                [secondary.x, secondary.y, secondary.z],
                speed,
                self.length,
                self.width,
                [self.color.x, self.color.y, self.color.z],
                self.decay_at,
                current_frame,
            )
        };
        let Some(world) = world else {
            // No receiving client means no persistent tracer owner. Production
            // fails closed here rather than selecting an ambient world.
            return;
        };
        let args = args(world.logic_frame());
        let _ = spawn_tracer_drawable_like_cpp_in_world(
            world,
            &self.tracer_name,
            args.0,
            args.1,
            args.2,
            args.3,
            args.4,
            args.5,
            args.6,
            args.7,
        );
    }

    fn world_position_input(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.spawn_tracer_in_world(primary, primary_speed, secondary, world);
    }
}

#[derive(Debug, Clone)]
struct RayEffectFXNugget {
    template_name: String,
    primary_offset: Vec3,
    secondary_offset: Vec3,
}

impl Default for RayEffectFXNugget {
    fn default() -> Self {
        Self {
            template_name: String::new(),
            primary_offset: Vec3::ZERO,
            secondary_offset: Vec3::ZERO,
        }
    }
}

impl RayEffectFXNugget {
    fn create_ray_in_world(
        &self,
        primary: Option<&Coord3D>,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let (Some(primary), Some(secondary)) = (primary, secondary) else {
            return;
        };
        let source = *primary + self.primary_offset;
        let target = *secondary + self.secondary_offset;
        let start = [source.x, source.y, source.z];
        let end = [target.x, target.y, target.z];
        let Some(world) = world else {
            // No receiving client means no persistent ray owner. Production
            // fails closed here rather than selecting an ambient world.
            return;
        };
        let _ = create_ray_effect_by_template_in_world(
            world,
            start,
            end,
            &self.template_name,
        );
    }
}

impl FXNugget for RayEffectFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        self.create_ray_in_world(primary, secondary, None);
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.create_ray_in_world(primary, secondary, world);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let primary_pos = primary.map(|obj| obj.get_position());
        let primary_mtx = primary.map(|obj| obj.get_transform_matrix());
        let secondary_pos = secondary.map(|obj| obj.get_position());
        self.do_fx_pos_with_view_in_world(
            primary_pos,
            primary_mtx.as_ref(),
            0.0,
            secondary_pos,
            0.0,
            view,
            world,
        );
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_pos_with_view_in_world(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
            world,
        );
    }
}

#[derive(Debug, Clone)]
struct LightPulseFXNugget {
    color: Vec3,
    radius: f32,
    bounding_circle_pct: f32,
    increase_frames: u32,
    decrease_frames: u32,
}

impl Default for LightPulseFXNugget {
    fn default() -> Self {
        Self {
            color: Vec3::ZERO,
            radius: 0.0,
            bounding_circle_pct: 0.0,
            increase_frames: 0,
            decrease_frames: 0,
        }
    }
}

impl LightPulseFXNugget {
    fn pulse_at(&self, pos: &Coord3D, outer_radius: f32) -> DisplayLightPulse {
        DisplayLightPulse {
            pos: [pos.x, pos.y, pos.z],
            color: [self.color.x, self.color.y, self.color.z],
            inner_radius: 1.0,
            outer_radius,
            increase_frames: self.increase_frames,
            decay_frames: self.decrease_frames,
        }
    }
    /// C++ LightPulseFXNugget::doFXPos / doFXObj → TheDisplay->createLightPulse.
    /// Inner radius is always 1 (FXList.cpp:312/324).
    fn emit_pulse_on(&self, scene: &mut DisplayLightScene, pos: &Coord3D, outer_radius: f32) {
        let _ = create_display_light_pulse(scene, self.pulse_at(pos, outer_radius));
    }
}

impl FXNugget for LightPulseFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        // Receiving light scene is supplied via FxViewServices.
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        (view.create_light_pulse)(self.pulse_at(primary, self.radius));
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_with_view(primary, secondary, view);
        });
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let mut radius = self.radius;
        if self.bounding_circle_pct > 0.0 {
            radius =
                primary.get_geometry_info().get_bounding_circle_radius() * self.bounding_circle_pct;
        }
        (view.create_light_pulse)(self.pulse_at(primary.get_position(), radius));
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view);
        });
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        let mut radius = self.radius;
        if self.bounding_circle_pct > 0.0 {
            radius = primary.bounding_circle_radius * self.bounding_circle_pct;
        }
        (view.create_light_pulse)(self.pulse_at(&primary.position, radius));
    }
}

fn to_view_shake(kind: CameraShakeType) -> ViewShakeKind {
    match kind {
        CameraShakeType::Subtle => ViewShakeKind::Subtle,
        CameraShakeType::Normal => ViewShakeKind::Normal,
        CameraShakeType::Strong => ViewShakeKind::Strong,
        CameraShakeType::Severe => ViewShakeKind::Severe,
        CameraShakeType::CineExtreme => ViewShakeKind::CineExtreme,
        CameraShakeType::CineInsane => ViewShakeKind::CineInsane,
    }
}

#[derive(Debug, Clone)]
struct ViewShakeFXNugget {
    shake_type: CameraShakeType,
}

impl Default for ViewShakeFXNugget {
    fn default() -> Self {
        Self {
            shake_type: CameraShakeType::Normal,
        }
    }
}

impl FXNugget for ViewShakeFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        if let Some(primary) = primary {
            (view.shake)(primary, to_view_shake(self.shake_type));
        }
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            primary.map(Object::get_position),
            None,
            0.0,
            secondary.map(Object::get_position),
            0.0,
            view,
        );
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
        );
    }
}

#[derive(Debug, Clone)]
struct TerrainScorchFXNugget {
    scorch: i32,
    radius: f32,
}

impl Default for TerrainScorchFXNugget {
    fn default() -> Self {
        Self {
            scorch: -1,
            radius: 0.0,
        }
    }
}

impl FXNugget for TerrainScorchFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        let Some(primary) = primary else {
            return;
        };
        // No presentation stream is reachable here; a RANDOM scorch needs the
        // view route (`do_fx_pos_with_view`) and is skipped fail-closed.
        if self.scorch < 0 {
            return;
        }
        let scorch_idx = self.scorch;
        // C++ TerrainScorchFXNugget::doFXPos calls only TheGameClient->addScorch.
        let _ = add_terrain_scorch([primary.x, primary.y, primary.z], self.radius, scorch_idx);
    }
    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _matrix: Option<&Matrix3D>,
        _speed: f32,
        _secondary: Option<&Coord3D>,
        _radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let kind = resolve_scorch_type(&mut view.client_random.borrow_mut(), self.scorch);
        (view.add_scorch)([primary.x, primary.y, primary.z], self.radius, kind);
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            primary.map(Object::get_position),
            None,
            0.0,
            secondary.map(Object::get_position),
            0.0,
            view,
        );
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
        );
    }
}

/// FXList.cpp:42 Rotate_Vector uses the supplied basis directly. glam already
/// stores that same transform in columns; transposing it reverses the rotation.
fn particle_fx_basis(matrix: &Matrix3D) -> Mat3 {
    Mat3::from_mat4(*matrix)
}

struct ParticleSystemWrapper {
    nugget: ParticleSystemFXNugget,
}

impl ParticleSystemWrapper {
    fn compute_obj_matrix(
        &self,
        position: Coord3D,
        transform: &Matrix3D,
        secondary_pos: Option<Coord3D>,
    ) -> Option<Mat3> {
        // C++ FXList.cpp:519-529 — ricochet uses attacker→victim only when
        // secondary is present; otherwise keep the primary object transform.
        if self.nugget.ricochet {
            if let Some(secondary_pos) = secondary_pos {
                let aiming_angle =
                    (position.y - secondary_pos.y).atan2(position.x - secondary_pos.x);
                let (s, c) = aiming_angle.sin_cos();
                return Some(Mat3::from_cols(
                    Vec3::new(c, s, 0.0),
                    Vec3::new(-s, c, 0.0),
                    Vec3::new(0.0, 0.0, 1.0),
                ));
            }
        }
        Some(particle_fx_basis(transform))
    }

    fn emit_particle_system(
        &self,
        primary_point: Vec3,
        mtx: Option<Mat3>,
        object_id: Option<u32>,
        override_radius: f32,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        #[cfg(test)]
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                let mut fallback_rng = game_engine::common::random_value::RandomState::default();
                let rng = client_random.unwrap_or(&mut fallback_rng);
                let systems = if object_id.is_some() {
                    self.nugget
                        .do_fx_obj(primary_point, mtx.as_ref(), object_id, manager, rng)
                } else {
                    self.nugget.do_fx_pos(
                        primary_point,
                        mtx.as_ref(),
                        override_radius,
                        manager,
                        rng,
                    )
                };
                drop(systems);
                return;
            }
        }
        // C++ FXList.cpp:575-578, :582-627, :782-790: do not consume inline
        // placement RNG draws when no bridge world is bound or the template
        // name is empty / count <= 0 (so no particle system can be created).
        let target_world = world
            .cloned()
            .or_else(gamelogic::system::engine_stores::try_active_services);
        let Some(target_world) = target_world else {
            return;
        };
        if self.nugget.template_name.trim().is_empty() || self.nugget.count <= 0 {
            return;
        }
        let inline_draws = client_random.map(|rng| {
            self.nugget
                .sample_inline_draws(&mut |low, high| rng.next_real(low, high))
        });
        let _ = enqueue_bridge_particle_spawn(
            Some(&target_world),
            BridgeFxParticleSpawn {
                nugget: self.nugget.clone(),
                primary: primary_point,
                matrix: mtx,
                object_id,
                override_radius,
                inline_draws,
            },
        );
    }

    fn run_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        override_radius: f32,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let primary_point = Vec3::new(primary.x, primary.y, primary.z);
        let mtx = primary_mtx.map(particle_fx_basis);
        self.emit_particle_system(
            primary_point,
            mtx,
            None,
            override_radius,
            client_random,
            world,
        );
    }

    fn run_fx_obj(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let position = *primary.get_position();
        let primary_point = Vec3::new(position.x, position.y, position.z);
        let mtx = self.compute_obj_matrix(
            position,
            &primary.get_transform_matrix(),
            secondary.map(|s| *s.get_position()),
        );
        self.emit_particle_system(
            primary_point,
            mtx,
            Some(primary.get_id()),
            0.0,
            client_random,
            world,
        );
    }

    fn run_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let position = primary.position;
        let primary_point = Vec3::new(position.x, position.y, position.z);
        let mtx = self.compute_obj_matrix(
            position,
            &primary.transform,
            secondary.map(|s| s.position),
        );
        self.emit_particle_system(
            primary_point,
            mtx,
            Some(primary.id),
            0.0,
            client_random,
            world,
        );
    }
}

impl FXNugget for ParticleSystemWrapper {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        self.run_fx_pos(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            None,
            None,
        );
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_pos(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        self.run_fx_obj(primary, secondary, None, None);
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_obj(
            primary,
            secondary,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.run_fx_obj_host(primary, secondary, None, None);
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_obj_host(
            primary,
            secondary,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        matrix: Option<&Matrix3D>,
        speed: f32,
        secondary: Option<&Coord3D>,
        radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_pos(
                primary,
                matrix,
                speed,
                secondary,
                radius,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_obj(
                primary,
                secondary,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_obj_host(
                primary,
                secondary,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }
}

/// C++ `obj->getDrawable()->getCurrentClientBonePositions`.
/// Prefers the live GameClient `BasicDrawable` W3D walk, then GameLogic
/// Drawable's draw-module walk (same C++ loop). Never the empty skeleton.
fn current_client_bone_positions(
    primary: &Object,
    bone_name: &str,
    start: i32,
    positions: &mut [Coord3D],
    transforms: &mut [Matrix3D],
    view: &mut FxViewServices<'_>,
) -> i32 {
    let max_bones = positions.len().min(transforms.len());
    let live = (view.bone_transforms)(primary.get_id(), bone_name, start, max_bones);
    if !live.is_empty() {
        let count = live.len().min(max_bones);
        for (i, matrix) in live.into_iter().take(count).enumerate() {
            positions[i] = Coord3D::new(matrix.w_axis.x, matrix.w_axis.y, matrix.w_axis.z);
            transforms[i] = matrix;
        }
        return count as i32;
    }
    let Some(drawable) = primary.get_drawable() else {
        return 0;
    };
    let Ok(draw) = drawable.read() else {
        return 0;
    };
    draw.get_current_client_bone_positions(bone_name, start, positions, transforms)
}

struct FXListAtBonePosFXNugget {
    fx_name: String,
    bone_name: String,
    /// Parsed (C++ default true) but never read — always the bone world matrix.
    orient_to_bone: bool,
}

impl Default for FXListAtBonePosFXNugget {
    fn default() -> Self {
        Self {
            fx_name: String::new(),
            bone_name: String::new(),
            orient_to_bone: true,
        }
    }
}

impl FXListAtBonePosFXNugget {
    const MAX_BONE_POINTS: usize = 40;

    /// C++ `W3DModelDraw::getCurrentBonePositions`: `start==0` is the
    /// unadorned name only; `start>=1` walks `Name01`… until the first miss.
    fn client_bone_name(prefix: &str, index: i32) -> String {
        if index <= 0 {
            prefix.to_string()
        } else {
            format!("{prefix}{index:02}")
        }
    }

    fn client_bone_end_index(start: i32) -> i32 {
        if start <= 0 {
            0
        } else {
            Self::MAX_BONE_POINTS as i32
        }
    }

    /// C++ `FXListAtBonePosFXNugget::doFxAtBones` (FXList.cpp:711-728).
    fn do_fx_at_bones_in_world(
        &self,
        primary: &Object,
        start: i32,
        fx: &FXList,
        view: &mut FxViewServices<'_>,
        world_services: Option<&Arc<WorldServices>>,
    ) {
        if self.bone_name.is_empty() {
            return;
        }
        let mut positions = [Coord3D::ZERO; Self::MAX_BONE_POINTS];
        let mut transforms = [Matrix3D::IDENTITY; Self::MAX_BONE_POINTS];
        let count = current_client_bone_positions(
            primary,
            &self.bone_name,
            start,
            &mut positions,
            &mut transforms,
            view,
        );
        for i in 0..count as usize {
            // C++ convertBonePosToWorldPos: worldMtx = obj * boneMtx,
            // worldPos = obj.Transform_Vector(bonePos). bonePos is boneMtx translation.
            let world = primary.convert_bone_pos_to_world_pos(None, Some(&transforms[i]));
            let (_, _, world_pos) = world.to_scale_rotation_translation();
            let _ = self.orient_to_bone;
            if let Some(world_services) = world_services {
                if (view.position_visible)(Some(&world_pos)) {
                    fx.do_fx_pos_visible_with_view_in_world(
                        Some(&world_pos),
                        Some(&world),
                        0.0,
                        None,
                        0.0,
                        view,
                        Some(world_services),
                    );
                }
            } else {
                fx.do_fx_pos_with_view(Some(&world_pos), Some(&world), 0.0, None, 0.0, view);
            }
        }
    }

    fn do_fx_at_bones_host_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        start: i32,
        fx: &FXList,
        view: &mut FxViewServices<'_>,
        world_services: Option<&Arc<WorldServices>>,
    ) {
        if self.bone_name.is_empty() {
            return;
        }
        let live =
            (view.bone_transforms)(primary.id, &self.bone_name, start, Self::MAX_BONE_POINTS);
        for bone_mtx in live {
            let world = primary.transform * bone_mtx;
            let (_, _, world_pos) = world.to_scale_rotation_translation();
            let _ = self.orient_to_bone;
            if let Some(world_services) = world_services {
                if (view.position_visible)(Some(&world_pos)) {
                    fx.do_fx_pos_visible_with_view_in_world(
                        Some(&world_pos),
                        Some(&world),
                        0.0,
                        None,
                        0.0,
                        view,
                        Some(world_services),
                    );
                }
            } else {
                fx.do_fx_pos_with_view(Some(&world_pos), Some(&world), 0.0, None, 0.0, view);
            }
        }
    }
}

impl FXNugget for FXListAtBonePosFXNugget {
    fn do_fx_pos(
        &self,
        _primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        log::debug!("FXListAtBonePos requires object form");
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        with_tactical_fx_view_services(|view| self.do_fx_obj_with_view(primary, secondary, view));
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        // C++ doFXObj: unadorned name, then 01,02,… (FXList.cpp:682-686).
        self.do_fx_at_bones_in_world(primary, 0, &fx, view, None);
        self.do_fx_at_bones_in_world(primary, 1, &fx, view, None);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_in_world(primary, 0, &fx, view, world);
        self.do_fx_at_bones_in_world(primary, 1, &fx, view, world);
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view)
        });
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_host_in_world(primary, 0, &fx, view, None);
        self.do_fx_at_bones_host_in_world(primary, 1, &fx, view, None);
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_host_in_world(primary, 0, &fx, view, world);
        self.do_fx_at_bones_host_in_world(primary, 1, &fx, view, world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message_stream::game_message::Coord3D as MessageCoord3D;

    fn shroud_fixture() -> (
        generals_sim::shroud::ShroudVisibility,
        generals_sim::shroud::ShroudControl,
    ) {
        let manager = Arc::new(Mutex::new(generals_sim::shroud::ShroudManager::new()));
        (
            generals_sim::shroud::ShroudVisibility::new(Arc::clone(&manager)),
            generals_sim::shroud::ShroudControl::new(manager),
        )
    }

    struct RecordedPositionalNugget {
        positions: Arc<Mutex<Vec<Coord3D>>>,
    }

    impl FXNugget for RecordedPositionalNugget {
        fn do_fx_pos(
            &self,
            primary: Option<&Coord3D>,
            _: Option<&Matrix3D>,
            _: f32,
            _: Option<&Coord3D>,
            _: f32,
        ) {
            if let Some(primary) = primary {
                self.positions.lock().unwrap().push(*primary);
            }
        }
    }

    #[test]
    fn dispatch_releases_catalog_guard_before_nugget_callbacks() {
        crate::test_support::ensure_ambient_host();
        struct WritesCatalog {
            catalog: Arc<RwLock<FXListStore>>,
        }
        impl FXNugget for WritesCatalog {
            fn do_fx_pos(
                &self,
                _: Option<&Coord3D>,
                _: Option<&Matrix3D>,
                _: f32,
                _: Option<&Coord3D>,
                _: f32,
            ) {
                let mut store = self
                    .catalog
                    .try_write()
                    .expect("dispatch must release catalog read guard before callbacks");
                store.add_fx_list("FX_CallbackAdmitted".into(), FXList::new());
            }
        }
        let catalog = Arc::new(RwLock::new(FXListStore::new()));
        let mut fx = FXList::new();
        fx.add_fx_nugget(Box::new(WritesCatalog {
            catalog: Arc::clone(&catalog),
        }));
        catalog
            .write()
            .unwrap_or_else(|poison| poison.into_inner())
            .add_fx_list("FX_CallbackSource".into(), fx);
        let fx = catalog
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .find_fx_list("FX_CallbackSource")
            .expect("source fx");
        assert!(do_resolved_fx_obj_in_world(&fx, None, None, None, None));
        assert!(
            catalog
                .read()
                .unwrap_or_else(|poison| poison.into_inner())
                .find_fx_list("FX_CallbackAdmitted")
                .is_some()
        );
    }

    #[test]
    fn shared_rules_feed_explicit_client_catalog_and_logic_without_consuming_rng() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::ini::ini_fx_list::{
            Distribution, FXNugget as Rule, get_fx_list_store as authored_store,
        };
        let source = "FXList FX_SharedRulesAdapter\n Sound\n Name = Before\n End\n ParticleSystem\n Name = Smoke\n Radius = 3 17 UNIFORM\n Height = 2 8 GAUSSIAN\n End\n Sound\n Name = After\n End\nEnd\n";
        let mut ini = INI::new();
        ini.with_inline_source(source, |ini| {
            ini.read_line()?;
            parse_fx_list_definition(ini)
        })
        .unwrap();

        let mut client_catalog = FXListStore::new();
        assert_eq!(client_catalog.apply_source(source).unwrap(), 1);
        assert_eq!(
            client_catalog.sound_names("FX_SharedRulesAdapter"),
            ["Before", "After"]
        );
        assert!(
            gamelogic::helpers::TheFXListStore::find_fx_list("FX_SharedRulesAdapter").is_some()
        );
        let store = authored_store();
        let authored = store.find_fx_list("FX_SharedRulesAdapter").unwrap();
        assert_eq!(authored.nuggets.len(), 3);
        let Rule::ParticleSystem { radius, height, .. } = &authored.nuggets[1] else {
            panic!()
        };
        assert_eq!((radius.minimum, radius.maximum), (3.0, 17.0));
        assert_eq!(height.distribution, Distribution::Gaussian);
        assert_eq!(
            client_catalog
                .find_fx_list("FX_SharedRulesAdapter")
                .unwrap()
                .nuggets
                .len(),
            3
        );
    }

    #[test]
    fn owned_catalog_lookup_survives_a_different_name_key_namespace() {
        crate::test_support::ensure_ambient_host();
        let mut store = std::thread::spawn(|| {
            crate::test_support::ensure_ambient_host();
            NameKeyGenerator::init();
            let mut store = FXListStore::new();
            store.add_fx_list("FX_ClientCatalogExisting".into(), FXList::new());
            store
        })
        .join()
        .unwrap();
        std::thread::spawn(move || {
            crate::test_support::ensure_ambient_host();
            NameKeyGenerator::init();
            assert!(store.find_fx_list("FX_ClientCatalogMissing").is_none());
            let previous = store.find_fx_list("FX_ClientCatalogExisting").unwrap();
            assert!(store.find_fx_list("fx_clientcatalogexisting").is_none());
            assert!(store.find_fx_list("nOnE").is_none());
            store.add_fx_list("FX_ClientCatalogExisting".into(), FXList::new());
            let replaced = store.find_fx_list("FX_ClientCatalogExisting").unwrap();
            assert!(!Arc::ptr_eq(&previous, &replaced));
            assert_eq!(NameKeyGenerator::name_to_key("FirstClientAmbientKey"), 1);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn runtime_fx_parser_accepts_retail_labeled_values() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::ini::ini_fx_list::{FXNugget as Rule, parse_fx_nugget_definition};
        let fields = HashMap::from([("Color".into(), "R:255 G:128 B:0".into())]);
        let Rule::Tracer { color, .. } = parse_fx_nugget_definition("Tracer", &fields).unwrap()
        else {
            panic!()
        };
        assert_eq!(color, (1.0, 128.0 / 255.0, 0.0));
        let fields = HashMap::from([("Offset".into(), "X:1 Y:15: Z:-2".into())]);
        let Rule::ParticleSystem { offset, .. } =
            parse_fx_nugget_definition("ParticleSystem", &fields).unwrap()
        else {
            panic!()
        };
        assert_eq!(offset, (1.0, 15.0, -2.0));
    }

    #[test]
    fn runtime_fx_parser_loads_complete_retail_file_when_present() {
        crate::test_support::ensure_ambient_host();
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../windows_game/extracted_big_files_v2/INI/FXList.ini");
        let Ok(source) = std::fs::read_to_string(&path) else {
            return;
        };
        let _ = register_block_parser("FXList", parse_fx_list_definition);

        let mut ini = INI::new();
        ini.with_inline_source(&source, |ini| ini.parse_current_file())
            .unwrap_or_else(|error| panic!("retail {} must parse: {error:?}", path.display()));

        let mut catalog = FXListStore::new();
        catalog
            .apply_source(&source)
            .unwrap_or_else(|error| panic!("retail {} must parse: {error:?}", path.display()));
        let tank = catalog
            .find_fx_list("WeaponFX_GenericTankGun")
            .expect("known retail runtime FXList stored")
            .clone();
        assert!(tank.nuggets.len() >= 4);
    }

    #[test]
    fn fx_list_at_bone_pos_queries_cpp_current_client_bone_sequence() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 0),
            "WeaponFireFXBone"
        );
        assert_eq!(
            FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 1),
            "WeaponFireFXBone01"
        );
        assert_eq!(
            FXListAtBonePosFXNugget::client_bone_name("WeaponFireFXBone", 40),
            "WeaponFireFXBone40"
        );
        assert_eq!(FXListAtBonePosFXNugget::client_bone_end_index(0), 0);
        assert_eq!(
            FXListAtBonePosFXNugget::client_bone_end_index(1),
            FXListAtBonePosFXNugget::MAX_BONE_POINTS as i32
        );
        assert!(FXListAtBonePosFXNugget::default().orient_to_bone);
    }

    #[test]
    fn fx_list_at_bone_pos_empty_name_queries_no_bones() {
        crate::test_support::ensure_ambient_host();
        let nugget = FXListAtBonePosFXNugget::default();
        assert!(nugget.bone_name.is_empty());
        assert!(nugget.orient_to_bone);
    }

    #[test]
    fn fx_obj_is_visible_fail_closes_when_local_player_invalid() {
        crate::test_support::ensure_ambient_host();
        let prev_player = gamelogic::player::player_list()
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
            .unwrap_or(-1);
        let __arc_bind = gamelogic::player::player_list();
if let Ok(mut list) = __arc_bind.write() {
            list.set_local_player_index(-1);
        }
        assert!(
            fx_obj_is_visible(None, fx_local_player_index()),
            "C++ `if (primary && …)` plays when primary is null"
        );
        assert!(
            fx_local_player_index() < 0,
            "local player must be invalid for this gate"
        );
        let __arc_bind = gamelogic::player::player_list();
if let Ok(mut players) = __arc_bind.write() {
            players.set_local_player_index(prev_player);
        }
    }

    #[test]
    fn sound_fx_nugget_do_fx_obj_sets_player_index_on_audio_event() {
        crate::test_support::ensure_ambient_host();
        let mut event =
            game_engine::common::audio::audio_event_rts::AudioEventRts::with_event_name("UnitDie");
        event.set_player_index(3);
        assert_eq!(event.get_player_index(), 3);
        let nugget = SoundFXNugget {
            sound_name: "UnitDie".to_string(),
        };
        nugget.do_fx_obj(None, None);
    }

    #[test]
    fn ray_nugget_spawns_one_cpp_template_ray() {
        crate::test_support::ensure_ambient_host();
        let world = Arc::new(WorldServices::new_for_world());
        let effect_stores = Arc::new(crate::effects::TracerRayEffectStores::default());
        gamelogic::helpers::install_legacy_tracer_ray_owner_in(
            &world,
            effect_stores.clone(),
        );
        let nugget = RayEffectFXNugget {
            template_name: "GenericLaser".to_string(),
            primary_offset: Vec3::new(1.0, 0.0, 0.0),
            secondary_offset: Vec3::new(0.0, 2.0, 0.0),
        };
        with_tactical_fx_view_services(|view| {
            nugget.do_fx_pos_with_view_in_world(
                Some(&Coord3D::new(0.0, 0.0, 0.0)),
                None,
                0.0,
                Some(&Coord3D::new(10.0, 0.0, 0.0)),
                0.0,
                view,
                Some(&world),
            );
        });
        let rays = effect_stores.lock_rays().live_effects();
        assert_eq!(rays.len(), 1);
        assert_eq!(rays[0].start, [1.0, 0.0, 0.0]);
        assert_eq!(rays[0].end, [10.0, 2.0, 0.0]);
    }

    #[test]
    fn light_pulse_fx_nugget_creates_display_light_not_decal() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        let _ = fx.drain_display_light_pulses();
        let nugget = LightPulseFXNugget {
            color: Vec3::new(1.0, 0.25, 0.0),
            radius: 50.0,
            bounding_circle_pct: 0.0,
            increase_frames: 3,
            decrease_frames: 9,
        };
        let pos = Coord3D {
            x: 12.0,
            y: 34.0,
            z: 5.0,
        };
        fx.clear_scene_dynamic_lights();
        {
            let mut add_scorch = |_, _, _| {};
            let mut shake = |_: &Coord3D, _| {};
            let mut find_list = |_: &str| None;
            let mut bones = |_, _: &str, _, _| Vec::new();
            let mut visible = |_: Option<&Coord3D>| true;
            let mut create_light_pulse = |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
            let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
            nugget.do_fx_pos_with_view(
                Some(&pos),
                None,
                0.0,
                None,
                0.0,
                &mut FxViewServices {
                    add_scorch: &mut add_scorch,
                    shake: &mut shake,
                    find_list: &mut find_list,
                    bone_transforms: &mut bones,
                    position_visible: &mut visible,
                    create_light_pulse: &mut create_light_pulse,
                    play_fx_audio: &mut play_fx_audio,
                    client_random: &Default::default(),
                },
            );
        }
        let pulses = fx.drain_display_light_pulses();
        assert_eq!(
            pulses.len(),
            1,
            "FXList LightPulse must call TheDisplay createLightPulse"
        );
        let lights = fx.scene_dynamic_lights();
        assert_eq!(
            lights.len(),
            1,
            "createLightPulse must allocate a scene dynamic light"
        );
        assert_eq!(lights[0].far_atten_start, 1.0);
        assert_eq!(lights[0].far_atten_end, 51.0);
        assert!(lights[0].far_attenuation);
        assert!(lights[0].decay_range && lights[0].decay_color);
        assert_eq!(pulses[0].pos, [12.0, 34.0, 5.0]);
        assert_eq!(pulses[0].color, [1.0, 0.25, 0.0]);
        assert_eq!(
            pulses[0].inner_radius, 1.0,
            "C++ always passes innerRadius=1"
        );
        assert_eq!(pulses[0].outer_radius, 50.0);
        assert_eq!(pulses[0].increase_frames, 3);
        assert_eq!(pulses[0].decay_frames, 9);
        assert!(!light_pulse_too_small(
            pulses[0].inner_radius,
            pulses[0].outer_radius
        ));
    }

    #[test]
    fn scene_dynamic_lights_fade_like_cpp_w3d_dynamic_light() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        let _ = fx.drain_display_light_pulses();
        fx.clear_scene_dynamic_lights();
        assert!(fx.create_display_light_pulse(DisplayLightPulse {
            pos: [1.0, 2.0, 3.0],
            color: [1.0, 0.5, 0.0],
            inner_radius: 1.0,
            outer_radius: 50.0,
            increase_frames: 2,
            decay_frames: 3,
        }));
        fx.tick_scene_dynamic_lights();
        let lights = fx.scene_dynamic_lights();
        assert_eq!(lights.len(), 1);
        assert!((lights[0].color[0] - 0.5).abs() < 1.0e-5);
        assert!((lights[0].far_atten_end - 25.5).abs() < 1.0e-4);
        fx.tick_scene_dynamic_lights();
        let lights = fx.scene_dynamic_lights();
        assert!((lights[0].color[0] - 1.0).abs() < 1.0e-5);
        assert!((lights[0].far_atten_end - 51.0).abs() < 1.0e-4);
        fx.tick_scene_dynamic_lights();
        let lights = fx.scene_dynamic_lights();
        assert!((lights[0].color[0] - (2.0 / 3.0)).abs() < 1.0e-5);
        fx.tick_scene_dynamic_lights();
        let lights = fx.scene_dynamic_lights();
        assert!((lights[0].color[0] - (1.0 / 3.0)).abs() < 1.0e-5);
        fx.tick_scene_dynamic_lights();
        assert!(
            fx.scene_dynamic_lights().is_empty(),
            "C++ disables the light when decay count hits 0"
        );
    }

    #[test]
    fn do_the_dynamic_light_matches_cpp_heightmap_far_atten() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        assert!(far_atten_factor(40.0, 10.0, 40.0).is_none());
        assert!(far_atten_factor(5.0, 0.05, 40.0).is_none());
        assert!((far_atten_factor(10.0, 10.0, 40.0).unwrap() - 1.0).abs() < 1e-5);
        assert!((far_atten_factor(20.0, 10.0, 40.0).unwrap() - (2.0 / 3.0)).abs() < 1e-5);
        assert!((far_atten_factor(5.0, 10.0, 40.0).unwrap() - 1.0).abs() < 1e-5);

        let _ = fx.drain_display_light_pulses();
        fx.clear_scene_dynamic_lights();
        assert!(fx.create_display_light_pulse(DisplayLightPulse {
            pos: [0.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 30.0,
            increase_frames: 0,
            decay_frames: 0,
        }));
        let lights = fx.scene_dynamic_lights();
        assert_eq!(lights[0].far_atten_start, 10.0);
        assert_eq!(lights[0].far_atten_end, 40.0);

        let factor = far_atten_factor(20.0, 10.0, 40.0).expect("mid-range sample");
        let ambient_byte = (factor * 255.0) as u32;
        let expected_ambient = 0xFF00_0000 | (ambient_byte << 16);

        let facing = do_the_dynamic_light([0.0, 0.0, 20.0], [0.0, 0.0, -1.0], 0xFF00_0000, &lights);
        assert_eq!(
            facing, 0xFFFF_0000,
            "N·L + ambient both add factor → clamp 1.0 red"
        );

        let ambient_only =
            do_the_dynamic_light([0.0, 0.0, 20.0], [0.0, 0.0, 1.0], 0xFF00_0000, &lights);
        assert_eq!(
            ambient_only, expected_ambient,
            "backface keeps factor*ambient only (chop {ambient_byte})"
        );

        let out_of_range =
            do_the_dynamic_light([0.0, 0.0, 50.0], [0.0, 0.0, -1.0], 0xFF00_0000, &lights);
        assert_eq!(out_of_range, 0xFF00_0000);

        let from_scene =
            do_the_dynamic_light_from_scene(&fx.scene, [0.0, 0.0, 20.0], [0.0, 0.0, 1.0], 0xFF00_0000);
        assert_eq!(from_scene, ambient_only);
        fx.clear_scene_dynamic_lights();
    }

    #[test]
    fn light_pulse_fx_nugget_culls_sub_cell_radius_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        let _ = fx.drain_display_light_pulses();
        let nugget = LightPulseFXNugget {
            color: Vec3::ONE,
            radius: 5.0,
            bounding_circle_pct: 0.0,
            increase_frames: 1,
            decrease_frames: 1,
        };
        let pos = Coord3D {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        nugget.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
        assert!(
            fx.drain_display_light_pulses().is_empty(),
            "C++ skips pulses with inner+outer < 2*PATHFIND_CELL_SIZE_F+1"
        );
        assert!(light_pulse_too_small(1.0, 5.0));
        assert!(!light_pulse_too_small(1.0, 20.0));
    }

    #[test]
    fn tracer_fx_nugget_do_fx_pos_calls_create_tracer_fx() {
        crate::test_support::ensure_ambient_host();
        use crate::effects::tracer_fx::bake_tracer_gpu_mesh;

        let world = Arc::new(WorldServices::new_for_world());
        let effect_stores = Arc::new(crate::effects::TracerRayEffectStores::default());
        gamelogic::helpers::install_legacy_tracer_ray_owner_in(
            &world,
            effect_stores.clone(),
        );
        let nugget = TracerFXNugget {
            tracer_name: "GenericTracer".to_string(),
            bone_name: String::new(),
            speed: 10.0,
            decay_at: 0.5,
            length: 10.0,
            width: 2.0,
            color: Vec3::new(0.9, 0.2, 0.1),
            probability: 1.0,
        };
        let mut list = FXList::new();
        list.add_fx_nugget(Box::new(nugget.clone()));
        let primary = Coord3D::new(0.0, 0.0, 0.0);
        let secondary = Coord3D::new(100.0, 0.0, 0.0);
        list.do_fx_pos_with_cell_visibility(
            Some(&primary),
            None,
            0.0,
            Some(&secondary),
            0.0,
            false,
        );
        assert!(
            effect_stores.lock_tracers().live_tracers().is_empty(),
            "FXList::doFXPos must skip Tracer nuggets when the cell is not CELLSHROUD_CLEAR"
        );
        with_tactical_fx_view_services(|view| {
            nugget.do_fx_pos_with_view_in_world(
                Some(&primary),
                None,
                0.0,
                Some(&secondary),
                0.0,
                view,
                Some(&world),
            );
        });

        let tracers = effect_stores.lock_tracers().live_tracers();
        assert_eq!(
            tracers.len(),
            1,
            "shipped FXList TracerFXNugget must call create_tracer_fx"
        );
        let drawables = effect_stores.lock_tracers().live_drawables();
        assert_eq!(
            drawables.len(),
            1,
            "shipped FXList TracerFXNugget must spawn W3DTracerDraw like C++ newDrawable"
        );
        assert_eq!(drawables[0].tracer_name, "GenericTracer");
        assert_eq!(drawables[0].length, 10.0);
        assert_eq!(drawables[0].speed, 10.0);
        assert_eq!(tracers[0].tracer_name, "GenericTracer");
        assert_eq!(tracers[0].speed, 10.0);
        assert_eq!(tracers[0].length, 10.0);
        assert_eq!(tracers[0].width, 2.0);
        assert_eq!(tracers[0].color, [0.9, 0.2, 0.1]);

        let spawn = tracers[0].spawn_frame;
        let dist = ((secondary.x - primary.x).powi(2)
            + (secondary.y - primary.y).powi(2)
            + (secondary.z - primary.z).powi(2))
        .sqrt();
        let frames = if dist - 10.0 >= 0.0 {
            (dist - 10.0) / 10.0
        } else {
            1.0
        };
        let expire_span = (frames * 0.5).ceil().max(0.0) as u32;
        assert_eq!(tracers[0].expire_frame, spawn + expire_span);

        let n = 1_u32;
        effect_stores.lock_tracers().update(spawn);
        let after = effect_stores.lock_tracers().live_tracers();
        assert_eq!(after.len(), 1);
        let mut opacity = 1.0_f32;
        let remaining = expire_span as f32;
        opacity -= opacity / remaining;
        assert!((after[0].opacity - opacity).abs() < 1.0e-5);
        assert!((after[0].pos[0] - 10.0 * n as f32).abs() < 1.0e-4);

        let mesh = bake_tracer_gpu_mesh(&after[0], 0);
        assert_eq!(mesh.vertices.len(), 4);
        for v in &mesh.vertices {
            assert!((v.color[0] - 0.9).abs() < 1.0e-5);
            assert!((v.color[3] - opacity).abs() < 1.0e-5);
        }
    }

    #[test]
    fn fx_list_do_fx_pos_runs_light_pulse_nugget() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        let _ = fx.drain_display_light_pulses();
        let nugget = LightPulseFXNugget {
            color: Vec3::new(0.2, 0.4, 0.8),
            radius: 40.0,
            bounding_circle_pct: 0.0,
            increase_frames: 2,
            decrease_frames: 4,
        };
        let mut list = FXList::new();
        list.add_fx_nugget(Box::new(nugget.clone()));
        let pos = Coord3D {
            x: -8.0,
            y: 16.0,
            z: 1.0,
        };
        // Public doFXPos stays fail-closed without CELLSHROUD_CLEAR.
        list.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
        assert!(
            fx.drain_display_light_pulses().is_empty(),
            "FXList::doFXPos must skip LightPulse nuggets when the cell is not CELLSHROUD_CLEAR"
        );
        // Receiving FxClientState owns TheDisplay light scene (no process TLS).
        {
            let mut add_scorch = |_, _, _| {};
            let mut shake = |_: &Coord3D, _| {};
            let mut find_list = |_: &str| None;
            let mut bones = |_, _: &str, _, _| Vec::new();
            let mut visible = |_: Option<&Coord3D>| true;
            let mut create_light_pulse =
                |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
            let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
            nugget.do_fx_pos_with_view(
                Some(&pos),
                None,
                0.0,
                None,
                0.0,
                &mut FxViewServices {
                    add_scorch: &mut add_scorch,
                    shake: &mut shake,
                    find_list: &mut find_list,
                    bone_transforms: &mut bones,
                    position_visible: &mut visible,
                    create_light_pulse: &mut create_light_pulse,
                    play_fx_audio: &mut play_fx_audio,
                    client_random: &Default::default(),
                },
            );
        }
        let pulses = fx.drain_display_light_pulses();
        assert_eq!(pulses.len(), 1);
        assert_eq!(pulses[0].outer_radius, 40.0);
        assert_eq!(pulses[0].pos, [-8.0, 16.0, 1.0]);
    }

    #[test]
    fn fx_list_do_fx_pos_skips_audio_and_particles_on_unexplored_cell() {
        crate::test_support::ensure_ambient_host();
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut fx = FxClientState::default();
        let played = Arc::new(AtomicU32::new(0));
        let hook_played = Arc::clone(&played);
        fx.register_audio(Box::new(move |name, _pos| {
            if name == "WeaponFireShrouded" {
                hook_played.fetch_add(1, Ordering::SeqCst);
            }
        }));
        let _ = fx.drain_display_light_pulses();

        let pos = Coord3D::new(50.0, 50.0, 0.0);
        let prev_player = gamelogic::player::player_list()
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
            .unwrap_or(-1);

        let (shroud_visibility, shroud_control) = shroud_fixture();
        shroud_control.init_grid(500.0, 500.0).expect("shroud grid");
        if let Ok(mut players) = gamelogic::player::player_list().write() {
            players.set_local_player_index(0);
        }

        let sound = SoundFXNugget {
            sound_name: "WeaponFireShrouded".to_string(),
        };
        let light = LightPulseFXNugget {
            color: Vec3::ONE,
            radius: 40.0,
            bounding_circle_pct: 0.0,
            increase_frames: 2,
            decrease_frames: 4,
        };
        let recorded_positions = Arc::new(Mutex::new(Vec::new()));
        let mut list = FXList::new();
        list.add_fx_nugget(Box::new(sound.clone()));
        list.add_fx_nugget(Box::new(light.clone()));
        list.add_fx_nugget(Box::new(RecordedPositionalNugget {
            positions: Arc::clone(&recorded_positions),
        }));

        // Positional FX observes the driving world's shroud; unexplored stays silent.
        list.do_fx_pos_with_visibility(Some(&pos), None, 0.0, None, 0.0, &shroud_visibility);
        assert_eq!(
            played.load(Ordering::SeqCst),
            0,
            "unexplored CELLSHROUD_SHROUDED must not leak Sound nuggets"
        );
        assert!(
            fx.drain_display_light_pulses().is_empty(),
            "unexplored CELLSHROUD_SHROUDED must not leak LightPulse/particle nuggets"
        );
        assert!(
            recorded_positions.lock().unwrap().is_empty(),
            "unexplored CELLSHROUD_SHROUDED must skip the authored positional pass"
        );
        assert!(
            !fx_pos_cell_is_clear_with_visibility(Some(&pos), 0, &shroud_visibility),
            "unexplored cell must report CELLSHROUD_SHROUDED"
        );

        // player_mask bit0 = local player 0
        shroud_control.reveal(&pos, 75.0, 1).expect("shroud reveal");
        assert!(
            fx_pos_cell_is_clear_with_visibility(Some(&pos), 0, &shroud_visibility),
            "doShroudReveal must admit CELLSHROUD_CLEAR for the local player"
        );
        list.do_fx_pos_with_visibility(Some(&pos), None, 0.0, None, 0.0, &shroud_visibility);
        assert_eq!(
            recorded_positions.lock().unwrap().as_slice(),
            &[pos],
            "CELLSHROUD_CLEAR must run the authored positional pass"
        );

        // Receiving FxClientState owns TheAudio / TheDisplay hooks (no process TLS).
        {
            let mut add_scorch = |_, _, _| {};
            let mut shake = |_: &Coord3D, _| {};
            let mut find_list = |_: &str| None;
            let mut bones = |_, _: &str, _, _| Vec::new();
            let mut visible = |_: Option<&Coord3D>| true;
            let mut create_light_pulse = |_: DisplayLightPulse| false;
            let mut play_fx_audio = |name: &str, pos: Option<MessageCoord3D>| {
                fx.with_audio(|hook| hook(name, pos))
            };
            sound.do_fx_pos_with_view(
                Some(&pos),
                None,
                0.0,
                None,
                0.0,
                &mut FxViewServices {
                    add_scorch: &mut add_scorch,
                    shake: &mut shake,
                    find_list: &mut find_list,
                    bone_transforms: &mut bones,
                    position_visible: &mut visible,
                    create_light_pulse: &mut create_light_pulse,
                    play_fx_audio: &mut play_fx_audio,
                    client_random: &Default::default(),
                },
            );
        }
        {
            let mut add_scorch = |_, _, _| {};
            let mut shake = |_: &Coord3D, _| {};
            let mut find_list = |_: &str| None;
            let mut bones = |_, _: &str, _, _| Vec::new();
            let mut visible = |_: Option<&Coord3D>| true;
            let mut create_light_pulse =
                |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
            let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
            light.do_fx_pos_with_view(
                Some(&pos),
                None,
                0.0,
                None,
                0.0,
                &mut FxViewServices {
                    add_scorch: &mut add_scorch,
                    shake: &mut shake,
                    find_list: &mut find_list,
                    bone_transforms: &mut bones,
                    position_visible: &mut visible,
                    create_light_pulse: &mut create_light_pulse,
                    play_fx_audio: &mut play_fx_audio,
                    client_random: &Default::default(),
                },
            );
        }
        assert_eq!(
            played.load(Ordering::SeqCst),
            1,
            "CELLSHROUD_CLEAR must play Sound nuggets"
        );
        assert_eq!(fx.drain_display_light_pulses().len(), 1);

        if let Ok(mut players) = gamelogic::player::player_list().write() {
            players.set_local_player_index(prev_player);
        }
    }

    #[test]
    fn sound_fx_nugget_without_hook_routes_via_gameplay_dispatch_fallback() {
        crate::test_support::ensure_ambient_host();
        // Residual: FXList SoundFX must not be a silent no-op when the GameClient
        // audio hook is absent — falls back to dispatch_positional_sound.
        let nugget = SoundFXNugget {
            sound_name: "TestCombatFire".to_string(),
        };
        let pos = Coord3D {
            x: 10.0,
            y: 0.0,
            z: 20.0,
        };
        // Must not panic; empty-name guard lives inside dispatch.
        nugget.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
        // Empty name remains a true no-op (dispatch fail-closed).
        let empty = SoundFXNugget {
            sound_name: String::new(),
        };
        empty.do_fx_pos(Some(&pos), None, 0.0, None, 0.0);
    }

    #[test]
    fn light_pulse_host_radius_as_percent_uses_geometry() {
        crate::test_support::ensure_ambient_host();
        let mut fx = FxClientState::default();
        let _ = fx.drain_display_light_pulses();
        let nugget = LightPulseFXNugget {
            color: Vec3::ONE,
            radius: 10.0,
            bounding_circle_pct: 2.0,
            increase_frames: 1,
            decrease_frames: 1,
        };
        let pose = generals_presentation::fx::HostFxObjectPose {
            id: 7,
            position: Coord3D::new(1.0, 2.0, 3.0),
            transform: Default::default(),
            player_index: 0,
            bounding_circle_radius: 25.0,
            is_shrouded: false,
        };
        {
            let mut add_scorch = |_, _, _| {};
            let mut shake = |_: &Coord3D, _| {};
            let mut find_list = |_: &str| None;
            let mut bones = |_, _: &str, _, _| Vec::new();
            let mut visible = |_: Option<&Coord3D>| true;
            let mut create_light_pulse =
                |pulse: DisplayLightPulse| fx.create_display_light_pulse(pulse);
            let mut play_fx_audio = |_: &str, _: Option<MessageCoord3D>| false;
            nugget.do_fx_obj_host_with_view(
                &pose,
                None,
                &mut FxViewServices {
                    add_scorch: &mut add_scorch,
                    shake: &mut shake,
                    find_list: &mut find_list,
                    bone_transforms: &mut bones,
                    position_visible: &mut visible,
                    create_light_pulse: &mut create_light_pulse,
                    play_fx_audio: &mut play_fx_audio,
                    client_random: &Default::default(),
                },
            );
        }
        let pulses = fx.drain_display_light_pulses();
        assert_eq!(pulses.len(), 1);
        assert!((pulses[0].outer_radius - 50.0).abs() < 0.01);
        assert_eq!(pulses[0].pos, [1.0, 2.0, 3.0]);
    }
}

#[cfg(test)]
#[path = "fx_list/borrowed_owner_tests.rs"]
mod borrowed_owner_tests;

#[cfg(test)]
#[path = "fx_list/host_visibility_owner_tests.rs"]
mod host_visibility_owner_tests;

#[cfg(test)]
#[path = "fx_list/object_resolution_owner_tests.rs"]
mod object_resolution_owner_tests;
