//! Object module - Rust conversion of C++ Object class
//!
//! Simple base object for all game entities. Objects are manipulated via the GameLogic singleton.
//! Author: Michael S. Booth, October 2000 (C++ version)
//! Rust conversion: 2025


pub mod armor;
pub mod behavior;
pub mod body;
pub mod collide;
pub mod contain;
pub mod crate_system;
pub mod damage;
pub mod destroy;
pub mod die;
pub mod draw;
pub mod production;
pub mod special_power_interface_cast;
pub mod special_power_module;
pub mod special_power_template;
pub mod special_power_types;
pub mod special_powers;
pub mod update;
pub mod upgrade;
pub mod weapon;
// pub mod update_modules;
// pub mod concrete_update_modules;
pub mod drawable;
pub mod ghost_object;
pub mod locomotor;
pub mod object_creation_list;
pub mod object_types;
pub mod partition_manager;

pub mod types;
pub mod w3d_ghost_object;
pub mod weapon_set;
pub(crate) use crate::common::types::ObjectStatusTypes;

use crate::common::{Coord3D, DisabledType, ObjectID, PlayerMaskType, Real, UnsignedInt};

// Constants
pub(crate) const MAX_PLAYER_COUNT: usize = crate::common::MAX_PLAYER_COUNT;
pub(crate) const DISABLED_COUNT: usize = DisabledType::CONCRETE.len();
pub(crate) use crate::common::CONSTRUCTION_COMPLETE;
pub(crate) const NEVER: UnsignedInt = 0xFFFFFFFF;
pub(crate) const INVALID_ID: ObjectID = 0;

// Enumerations (moved to generals_game_domain::primitives under hq-z1ahpj.1;
// re-exported so `gamelogic::object::X` keeps resolving for logic-side users)
pub(crate) use generals_game_domain::primitives::ObjectScriptStatusBit;

/// Radar object data (shared with the Common radar system).
pub(crate) type RadarObject = game_engine::common::system::radar::RadarObject;

// PartitionData lives in `partition_data.rs` (C++ PartitionData::getShroudedStatus).

/// Polygon trigger for area detection.
pub(crate) use crate::polygon_trigger::PolygonTrigger;

/// Waypoint for movement and targeting.

/// Command button for UI interaction.
pub use crate::command_button::CommandButton;

pub(crate) use special_power_template::SpecialPowerTemplate;

/// Errors that can occur during Object operations
#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum ObjectError {
    #[error("Object is already dead")]
    AlreadyDead,

    #[error("Invalid damage amount: {0}")]
    InvalidDamage(f32),

    #[error("Object is invulnerable to this damage")]
    Invulnerable,

    #[error("Object has no body module")]
    NoBodyModule,

    #[error("Body module has indestructible body")]
    IndestructibleBody,

    #[error("Lock was poisoned")]
    LockPoisoned,

    #[error("Body module error: {0}")]
    BodyModuleError(String),

    #[error("No weapon available")]
    NoWeapon,

    #[error("Weapon is not ready to fire")]
    WeaponNotReady,

    #[error("Target is invalid or destroyed")]
    TargetInvalid,

    #[error("A weapon impact is waiting for an object borrow")]
    WeaponImpactBusy,

    #[error("Weapon fire failed: {0}")]
    WeaponFireFailed(String),

    #[error("Physics system not available")]
    NoPhysicsSystem,

    #[error("Invalid object state")]
    InvalidState,
}
