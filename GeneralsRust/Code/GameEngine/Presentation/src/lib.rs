//! Backend-independent presentation state and contracts shared by the game and clients.
//!
//! Presentation transitions use explicit observations and effects. Simulation adapters,
//! frame builders, UI, and renderer backends live in their driving crates.

#![cfg_attr(not(test), deny(dead_code, clippy::unwrap_used))]

pub mod client_dto;
pub mod client_ports;
pub mod combat;
pub mod command;
pub mod draw;
pub mod drawable_archive;
pub mod drawable_state;
pub mod events;
pub mod fade;
pub mod fx;
pub mod hooks;
pub mod hud;
pub mod laser_update;
pub mod minimap;
pub mod objective;
pub mod shroud;
pub mod supply_draw;
pub mod tint_envelope;
pub mod viewport_filter;
pub mod weapon_visual_dispatch;

pub use command::{SpecialPowerModulePresentationState, UnitCommandAvailability, UnitCommandButton};
pub use events::PresentationEvent;
pub use generals_game_domain::{AIDifficulty, CombatParticleKind, ObjectId, Team};
pub use hud::{
    PresentationHudFrame, PresentationPlayerInfo, PresentationPopupMessage,
    PresentationSuperweaponTimer,
};
pub use objective::{ObjectiveCategory, ObjectiveDisplay, ObjectiveStatus};

use serde::{Deserialize, Serialize};

/// Logic-frame index (30 Hz authority).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LogicFrame(pub u32);
