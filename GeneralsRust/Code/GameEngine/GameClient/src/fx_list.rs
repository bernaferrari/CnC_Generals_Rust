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

mod bridge;
mod dynamic_lights;
mod nuggets;
mod store;

pub use bridge::{register_fx_list_manager_bridge, register_fx_list_manager_bridge_for_world};
use bridge::{
    controlling_player_index, find_world_fx_list, fx_local_player_index,
    fx_local_player_index_in_world, fx_obj_is_visible, fx_pos_cell_is_clear_with_visibility,
    play_sound_fx_event,
};
#[cfg(test)]
use bridge::{FXListManagerBridge, do_resolved_fx_obj_in_world};

pub use dynamic_lights::{
    DisplayDynamicLight, DisplayLightPulse, clear_scene_dynamic_lights,
    create_display_light_pulse, create_display_light_pulse_on, do_the_dynamic_light,
    do_the_dynamic_light_from_scene, drain_display_light_pulses, far_atten_factor,
    get_decal_manager, light_pulse_too_small, register_camera_shake_system,
    register_decal_manager, register_fx_audio, register_light_pulse_hook, scene_dynamic_lights,
    tick_scene_dynamic_lights,
};

use nuggets::{
    FXListAtBonePosFXNugget, LightPulseFXNugget, ParticleSystemWrapper, RayEffectFXNugget,
    SoundFXNugget, TerrainScorchFXNugget, TracerFXNugget, ViewShakeFXNugget, particle_fx_basis,
    to_view_shake,
};

pub use store::{FXList, FXListStore, init_fx_list_store};
#[cfg(test)]
use store::{executable_nugget, parse_fx_list_definition};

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

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "fx_list/borrowed_owner_tests.rs"]
mod borrowed_owner_tests;

#[cfg(test)]
#[path = "fx_list/host_visibility_owner_tests.rs"]
mod host_visibility_owner_tests;

#[cfg(test)]
#[path = "fx_list/object_resolution_owner_tests.rs"]
mod object_resolution_owner_tests;
