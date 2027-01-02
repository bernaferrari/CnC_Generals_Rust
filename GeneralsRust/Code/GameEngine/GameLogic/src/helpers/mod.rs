//! Helper modules for game logic system
//!
//! This module provides helper functionality for various game systems,
//! matching the C++ helper architecture.
//!
//! Split into focused submodules by helper theme.

use crate::common::Matrix3D;
use crate::common::audio::TimeOfDay;
use crate::common::types::{
    FXListManagerInterface, ParticleSystemManagerInterface,
};
use crate::common::{
    AsciiString, Bool, Color, Coord3D, GeometryInfo, INVALID_ID, Int, KindOf, ObjectID, PathfindLayerEnum, Real, Relationship,
    UnsignedInt,
};
use crate::error::GameLogicError as GameError;
use crate::modules::UpdateModulePtr;
use crate::object::draw::w3d_laser_draw::W3DLaserDrawModuleData;
use crate::object::draw::w3d_tree_draw::W3DTreeDrawModuleData;
use crate::object::drawable::{Drawable, DrawableArcExt, DrawableThingHandle, DrawableType};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::{Object,};
use game_engine::common::audio::audio_event_rts::{
    AudioEventOwnerResolver, register_audio_event_owner_resolver,
};
use game_engine::common::audio::game_audio::{
    AudioLocalityRelationship, AudioLocalityResolver, AudioViewResolver, get_global_audio_manager,
    initialize_global_audio_manager, register_audio_locality_resolver,
    register_audio_view_resolver,
};
use game_engine::common::audio::game_sounds::{
    AudioShroudResolver, register_audio_shroud_resolver,
};
use game_engine::common::audio::{AudioEventRts, Coord3D as EngineCoord3D};
use generals_game_domain::audio::AudioAffect as EngineAudioAffect;
use game_engine::common::game_engine::get_game_engine;
use game_engine::common::ini::ini_game_data::ensure_global_data as ensure_engine_global_data;
use game_engine::common::ini::{
    TimeOfDay as IniTimeOfDay, get_global_data as get_engine_global_data,
};
use game_engine::common::system::radar::get_radar_system;
use game_engine::common::thing::module::{
    Module, ModuleInterfaceType,
    ModuleType, Thing as ModuleThing,
};
use game_engine::common::thing::thing_template::ThingTemplate as EngineThingTemplate;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::sync::RwLock;

/// Wave 281: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

#[macro_use]
mod random;
pub use random::*;

include!("lookup.rs");
include!("math.rs");
include!("audio.rs");
include!("object_queries.rs");
include!("game_logic.rs");
include!("particles.rs");
include!("game_client.rs");
include!("object_helpers.rs");
include!("globals.rs");
pub(crate) use generals_presentation::draw::IdleWorkerEvents;

include!("leftover.rs");

pub(crate) use generals_presentation::draw::DrawTimeObservation;
