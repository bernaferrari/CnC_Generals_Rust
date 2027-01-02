#![allow(non_upper_case_globals)]
////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Base Command System - Core command types and functionality
//!
//! This module provides the fundamental command system that exactly matches
//! the C++ GameMessage and Command system from the original game.
//! All RTS player commands, AI commands, and script commands flow through this system.


// Import common types - these should match C++ exactly
use crate::common::{
    AsciiString, Bool, Coord3D, DrawableID, ICoord2D, IRegion2D, Int, ObjectID,
    Real, UnsignedInt, WideChar,
};
pub(crate) use game_engine::common::message_stream::CommandType;

/// Command argument type union - matches C++ GameMessageArgumentType exactly
#[derive(Debug, Clone)]
pub(crate) enum CommandArgumentType {
    Integer(Int),
    Real(Real),
    Boolean(Bool),
    ObjectID(ObjectID),
    DrawableId(DrawableID),
    TeamId(UnsignedInt),
    SquadId(UnsignedInt),
    Location(Coord3D),
    Pixel(ICoord2D),
    PixelRegion(IRegion2D),
    Timestamp(UnsignedInt),
    WideChar(WideChar),
    AsciiString(AsciiString),
}

/// Base Command class - matches C++ GameMessage exactly
#[derive(Debug, Clone)]
pub(crate) struct Command {
    /// Message type - what kind of command this is
    command_type: CommandType,

    /// Arguments for this command
    arguments: Vec<CommandArgumentType>,

    /// Player who issued this command
    player_index: Int,

    /// Unique command ID for tracking
    id: UnsignedInt,

    /// Execution frame (for network synchronization)
    execution_frame: UnsignedInt,

    /// Command priority
    priority: Int,
}

impl Command {

    // Argument methods - match C++ GameMessage methods exactly
}

/// Common command creation utilities
pub mod command_builder {
    
}
