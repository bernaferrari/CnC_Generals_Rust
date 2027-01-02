//! W3DModelDraw - Main 3D model drawing module
//!
//! Port of C++ W3DModelDraw.h/cpp
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DModelDraw.h
//!
//! This is the primary draw module for rendering 3D models with:
//! - Model condition-based state switching
//! - Skeletal animation
//! - Weapon fire effects
//! - Particle systems
//! - Turret positioning
//! - Weapon recoil
//! - Shadows and decals
//!
//! Split from the former monolithic `object/draw/w3d_model_draw.rs`.
//! Public types and impls remain identical. Live module is `w3d_model_draw_impl/`
//! via `#[path = "w3d_model_draw_impl/mod.rs"]`.

#![allow(clippy::too_many_arguments)]

use super::draw_module::*;
use crate::common::*;
use crate::helpers::{
    BoneOverrideState, DrawableVisualOwner, MeshUvOverrideState,
    SubObjectVisibilityState, TheGameClient, TheGameLogic,
    TheGlobalData, TheParticleSystemManager,
    };
use generals_presentation::draw::{ModelDrawState, ModelDrawWeaponBoneBindings};
use crate::object::draw::client_visual::{
    TerrainDecalDesc, leftover_default_shadow_texture, object_should_animate, terrain_decal_texture_name,
};
use generals_presentation::drawable_state::{BarrelRecoil as WeaponRecoilInfo, BarrelRecoilPhase as RecoilState};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleDataHandle, ModuleDataRead, TimeOfDay,
};
use std::any::Any;

include!("types.rs");
include!("module_data.rs");
include!("recoil.rs");
include!("draw.rs");
include!("particles.rs");
include!("hlod_live_child.rs");
include!("impl_anim.rs");
include!("carrying.rs");
include!("hide_show.rs");
include!("anim_playback.rs");
include!("shadow_bind.rs");

include!("projectile.rs");
include!("trait_impl.rs");
include!("snapshot.rs");
include!("parse.rs");
include!("constants.rs");
