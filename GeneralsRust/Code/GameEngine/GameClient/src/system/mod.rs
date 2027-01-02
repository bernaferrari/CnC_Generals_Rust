//! # System Module
//!
//! Core system types and interfaces for the GameClient

use std::error::Error;

pub mod anim2_d;
pub mod particle_sys;
pub mod smudge;

pub use anim2_d::{Anim2D, Anim2DCollection, Anim2DStatus};
pub use particle_sys::{
    Particle, ParticleRenderer, ParticleSystem, ParticleSystemId, ParticleSystemManager,
    ParticleSystemTemplate,
};
pub use smudge::{
    Smudge, SmudgeManager, SmudgeSet, SmudgeSetMut, get_smudge_manager,
    residual_smudge_count,
};

pub use crate::message_stream::{
    game_message::{Coord3D, GameMessage, GameMessageType},
    message_stream::MessageStream,
};

/// Time of day enumeration
pub use game_engine::common::thing::module::TimeOfDay;

/// Subsystem interface trait
pub trait SubsystemInterface {
    fn init(&mut self) -> Result<(), Box<dyn Error>>;
    fn update(&mut self) -> Result<(), Box<dyn Error>>;
    fn reset(&mut self) -> Result<(), Box<dyn Error>>;
}
