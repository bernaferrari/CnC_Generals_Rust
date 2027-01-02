//! # System Module
//!
//! Core system types and interfaces for the GameClient

use std::error::Error;
use thiserror::Error;

pub mod anim2_d;
pub mod beacon_display;
pub mod campaign_manager;
pub mod debug_display;
pub mod debug_displayers;
pub mod image;
pub mod particle_sys;
pub mod ray_effect;
pub mod smudge;

pub use anim2_d::{Anim2D, Anim2DCollection, Anim2DStatus};
pub use beacon_display::{
    BeaconDisplayState, BeaconMarker, BeaconNotification, ResidualBeaconAction, 
    
    
};
pub use debug_display::{DebugDisplay, DebugTextSink};
pub use particle_sys::{
    Particle, ParticleRenderer, ParticleSystem, ParticleSystemId, ParticleSystemManager,
    ParticleSystemTemplate,
};
pub use ray_effect::{RayEffect, RayEffectConfig, RayEffectId, RayEffectManager, RayType};
pub use smudge::{
    ResidualSmudgeAction, Smudge, SmudgeManager, SmudgeSet, SmudgeSetMut, get_smudge_manager,
    residual_smudge_count, 
    
    
    
};

pub use crate::message_stream::{
    game_message::{Coord3D, GameMessage, GameMessageType},
    message_stream::{GameMessageDisposition, MessageStream},
};

/// Time of day enumeration
pub use game_engine::common::thing::module::TimeOfDay;

/// Result type for game message operations
pub type GameMessageResult<T> = Result<T, Box<dyn Error>>;

/// Subsystem interface trait
pub trait SubsystemInterface {
    fn init(&mut self) -> Result<(), Box<dyn Error>>;
    fn update(&mut self) -> Result<(), Box<dyn Error>>;
    fn reset(&mut self) -> Result<(), Box<dyn Error>>;
}

/// Generic subsystem lifecycle states used by higher level components
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubsystemState {
    Uninitialized,
    Initializing,
    Running,
    ShuttingDown,
    Shutdown,
}

/// Generic subsystem error type used when a dedicated error is unavailable
#[derive(Debug, Error)]
pub enum SubsystemError {
    #[error("{0}")]
    Message(String),
}

impl From<Box<dyn std::error::Error>> for SubsystemError {
    fn from(value: Box<dyn std::error::Error>) -> Self {
        SubsystemError::Message(value.to_string())
    }
}
