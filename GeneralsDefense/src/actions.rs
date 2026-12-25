//! Skirmish command policy for the shared three_bridge session module.
//! The defense client can only issue Switchback orders through /api/turn.
//! Never offer or accept the RTS command strip, even for an owned building.
use anyhow::{Result, bail};
use generals_main::{
    command_system::CommandType, game_logic::GameLogic, presentation_frame::PresentationFrame,
};

#[derive(Clone, Debug, serde::Serialize)]
pub enum Action {}

pub fn actions(_: &PresentationFrame, _: &GameLogic) -> Vec<Action> {
    vec![]
}

pub fn resolve(
    _: &PresentationFrame,
    _: &GameLogic,
    _: u32,
    _: &str,
    _: Option<[f32; 3]>,
    _: Option<u32>,
) -> Result<CommandType> {
    bail!("Skirmish commands are disabled in Generals Defense")
}
