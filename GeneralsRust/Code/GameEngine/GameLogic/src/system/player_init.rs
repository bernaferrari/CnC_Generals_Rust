//! PLAYER INITIALIZATION SYSTEM
//!
//! Complete player initialization from map data based on:
//! - /GeneralsMD/Code/GameEngine/Include/Common/PlayerList.h
//! - /GeneralsMD/Code/GameEngine/Include/Common/PlayerTemplate.h
//! - /GeneralsMD/Code/GameEngine/Source/GameLogic/GameLogic.cpp
//!
//! This module handles creating players from map data, setting colors,
//! resources, alliances, and handicaps.
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface.

pub use generals_sim::player_init::*;
