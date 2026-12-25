//! # Input Bridge Module
//!
//! Converts raw input events from the `input` subsystem into game commands that the
//! `GameLogic` command system can process. This sits between the low-level device input
//! and the high-level game logic, translating mouse/keyboard events into RTS commands
//! (move, attack, select, guard, etc.) matching the C++ GameClient input flow.
//!
//! ## C++ Reference
//!
//! The C++ game client translates raw input through `Mouse::createStreamMessages()` and
//! `Keyboard::createStreamMessages()` which emit `GameMessage` types (MSG_RAW_MOUSE_*,
//! MSG_RAW_KEY_*). The `InGameUI` class then interprets those messages, taking into account
//! the current selection state, cursor mode, and active context to produce network-ready
//! commands (MSG_DO_MOVETO, MSG_DO_ATTACK_OBJECT, etc.).
//!
//! ## Architecture
//!
//! ```text
//!  winit events  ->  input::{Keyboard, Mouse}  ->  InputEvent (from events.rs)
//!                                                    |
//!                                          GameInputHandler::process_input_event()
//!                                                    |
//!                                          SelectionSystem (box-select, click, group)
//!                                                    |
//!                                         Vec<GameCommand>  (CommandType + args)
//!                                                    |
//!                                        GameLogic command queue / dispatch
//! ```
//!
//! ## Example
//!
//! ```ignore
//! use game_client_rust::input_bridge::{GameInputHandler, GameCommand};
//!
//! let mut handler = GameInputHandler::new(0); // player 0
//! let commands = handler.process_input_event(&my_input_event);
//! for cmd in commands {
//!     // submit cmd to the dispatch system
//! }
//! ```

use std::collections::HashMap;
use crate::ClientInstant as Instant;

use crate::input::{InputEvent, KeyCode, KeyModifiers, MouseButton};
use game_engine::common::message_stream::CommandType;

// ---------------------------------------------------------------------------
// GameCommand -- what the bridge produces for the game logic layer
// ---------------------------------------------------------------------------

/// A command produced by the input bridge, ready to be submitted to the
/// game logic dispatch / command queue.
#[derive(Debug, Clone)]
pub struct GameCommand {
    /// The high-level command type (mirrors C++ GameMessage::Type).
    pub command_type: CommandType,
    /// Ordered arguments attached to the command.
    pub arguments: Vec<GameCommandArg>,
    /// The player that issued the command.
    pub player_index: i32,
}

/// Argument values that can be attached to a `GameCommand`.
#[derive(Debug, Clone, Copy)]
pub enum GameCommandArg {
    Integer(i32),
    Real(f32),
    ObjectID(u32),
    Location(f32, f32, f32),
    Pixel(i32, i32),
    PixelRegion {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    },
}

impl GameCommand {
    /// Convenience: create a move-to-position command.
    pub fn move_to(objects: Vec<u32>, x: f32, y: f32, z: f32, player: i32) -> Self {
        let mut args = vec![GameCommandArg::Location(x, y, z)];
        for id in objects {
            args.push(GameCommandArg::ObjectID(id));
        }
        Self {
            command_type: CommandType::DoMoveTo,
            arguments: args,
            player_index: player,
        }
    }

    /// Convenience: create a stop command.
    pub fn stop(objects: Vec<u32>, player: i32) -> Self {
        let args: Vec<GameCommandArg> = objects
            .iter()
            .map(|&id| GameCommandArg::ObjectID(id))
            .collect();
        Self {
            command_type: CommandType::DoStop,
            arguments: args,
            player_index: player,
        }
    }

    /// Convenience: create a scatter command.
    pub fn scatter(objects: Vec<u32>, player: i32) -> Self {
        let args: Vec<GameCommandArg> = objects
            .iter()
            .map(|&id| GameCommandArg::ObjectID(id))
            .collect();
        Self {
            command_type: CommandType::DoScatter,
            arguments: args,
            player_index: player,
        }
    }

    /// Convenience: create a guard-position command.
    pub fn guard_position(objects: Vec<u32>, x: f32, y: f32, z: f32, player: i32) -> Self {
        let mut args = vec![GameCommandArg::Location(x, y, z)];
        for id in objects {
            args.push(GameCommandArg::ObjectID(id));
        }
        Self {
            command_type: CommandType::DoGuardPosition,
            arguments: args,
            player_index: player,
        }
    }

    /// Convenience: create a waypoint add command.
    pub fn add_waypoint(objects: Vec<u32>, x: f32, y: f32, z: f32, player: i32) -> Self {
        let mut args = vec![GameCommandArg::Location(x, y, z)];
        for id in objects {
            args.push(GameCommandArg::ObjectID(id));
        }
        Self {
            command_type: CommandType::AddWaypoint,
            arguments: args,
            player_index: player,
        }
    }
}

// ---------------------------------------------------------------------------
// CursorMode -- what the cursor represents (from the C++ InGameUI)
// ---------------------------------------------------------------------------

/// Mirrors the C++ InGameUI cursor mode. Determines how right-clicks are
/// interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorMode {
    /// Default -- left-click selects, right-click issues context action.
    #[default]
    Normal,
    /// Left-click issues the special power at the target location.
    SpecialPowerAtLocation,
    /// Left-click targets a specific object with the special power.
    SpecialPowerAtObject,
    /// Force-attack mode (Ctrl key held or special ability).
    ForceAttack,
    /// Force-move mode (Alt key held).
    ForceMove,
    /// Waypoint placement mode.
    Waypoint,
    /// Attack-move mode (A key toggled).
    AttackMove,
    /// Set rally point for a production structure.
    SetRallyPoint,
    /// Place beacon mode.
    PlaceBeacon,
}

// ---------------------------------------------------------------------------
// GameInputHandler -- the main bridge
// ---------------------------------------------------------------------------

/// Minimum drag distance (in pixels) to distinguish a drag from a click.
/// Matches C++ `Mouse::m_dragTolerance`.
const DRAG_TOLERANCE_PX: i32 = 5;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A test context that pretends the world origin is at (0,0,0) and the
    /// ground object with ID 42 lives at pixel (100, 200).
    #[derive(Debug, Clone)]
    struct TestContext {
        ground_object_id: Option<u32>,
    }

    impl TestContext {
        fn new() -> Self {
            Self {
                ground_object_id: Some(42),
            }
        }
        fn without_objects() -> Self {
            Self {
                ground_object_id: None,
            }
        }
    }

}
