//! Network Command Bridge
#![cfg(feature = "network")]
//!
//! Translates GameNetwork::NetCommand to GameLogic::Command
//!
//! ## C++ Reference
//!
//! This ports the command translation logic from:
//! - `/GeneralsMD/Code/GameEngine/Source/GameClient/GUICommandTranslator.cpp` (lines 93-183)
//! - `/GeneralsMD/Code/GameEngine/Source/GameNetwork/NetCommandList.cpp` (lines 104-311)
//! - `/GeneralsMD/Code/GameEngine/Source/GameLogic/GameLogic.cpp` (line 3608)
//!
//! ## Architecture
//!
//! The bridge performs these key functions:
//! 1. Validates incoming network commands
//! 2. Translates NetCommand payload to GameLogic Command format
//! 3. Validates frame synchronization (execution frame must be valid)
//! 4. Queues commands for execution at the correct frame
//!
//! ## Usage
//!
//! ```rust
//! use crate::system::network_bridge::NetworkCommandBridge;
//! use game_network::commands::NetCommand;
//!
//! // Translate a network command
//! let game_command = NetworkCommandBridge::translate(&net_cmd)?;
//!
//! // Queue for execution
//! let bridge = NetworkCommandBridge::new();
//! bridge.queue_network_command(net_cmd)?;
//! ```

use crate::commands::{Command, CommandArgumentType, CommandType};
use crate::common::{AsciiString, Coord3D, Int, ObjectID};
use crate::system::game_logic_dispatch::{
    Command as DispatchCommand, CommandExecutionContext, CommandKind,
};
use glam::Vec3;
use log::{debug, error, warn};
use std::collections::HashMap;

// Import game_network types
// Note: This requires game_network to be added as a dependency in Cargo.toml
use game_network::commands::{CommandParameter, CommandPayload, GameCommandData, NetCommand};
use game_network::error::{NetworkError, NetworkResult};

