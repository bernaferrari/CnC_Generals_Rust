////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Command Queue System - Command queuing and prioritization
//!
//! This module provides the command queuing system that manages command
//! execution order, priorities, and network synchronization.
//! Matches C++ CommandList and GameMessageList functionality.

use std::any::Any;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::Arc;

use super::command::Command;
use super::rts_command::RtsCommand;
use crate::common::{AsciiString, Int, UnsignedInt};

/// Command execution states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandExecutionState {
    Queued,
    Executing,
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}

/// Command priority levels - matches C++ command system (hoisted to
/// `generals_game_domain::primitives`).
pub(crate) use generals_game_domain::primitives::CommandPriority;

/// Queued command wrapper with metadata
#[derive(Debug, Clone)]
pub(crate) struct QueuedCommand {
    /// The actual command
    pub(crate) command: Command,

    /// Optional RTS-specific data
    pub(crate) rts_data: Option<RtsCommand>,

    /// Command priority for execution ordering
    pub(crate) priority: CommandPriority,

    /// Current execution state
    pub(crate) state: CommandExecutionState,

    /// Frame when command was queued
    pub(crate) queued_frame: UnsignedInt,

    /// Frame when command should execute (for delayed commands)
    pub(crate) execute_frame: UnsignedInt,

    /// Number of execution attempts
    pub(crate) retry_count: u8,

    /// Maximum retries allowed
    pub(crate) max_retries: u8,

    /// Execution timeout in frames
    pub(crate) timeout_frames: UnsignedInt,

    /// Last error message if execution failed
    pub(crate) error_message: Option<AsciiString>,

    /// User data for callbacks
    pub(crate) user_data: Option<Arc<dyn Any + Send + Sync>>,
}

impl QueuedCommand {
}

// Priority queue ordering - higher priority commands come first
impl PartialEq for QueuedCommand {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.execute_frame == other.execute_frame
    }
}

impl Eq for QueuedCommand {}

impl PartialOrd for QueuedCommand {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueuedCommand {
    fn cmp(&self, other: &Self) -> Ordering {
        // `BinaryHeap` pops the greatest element first.
        // Higher priority should therefore compare as "greater", and earlier execute frames
        // should also compare as "greater" when priorities are equal.
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.execute_frame.cmp(&self.execute_frame))
            .then_with(|| other.queued_frame.cmp(&self.queued_frame))
    }
}

/// Command queue for a single player - matches C++ CommandList behavior
#[derive(Debug)]
pub(crate) struct PlayerCommandQueue {
    /// Priority queue of commands waiting to execute
    pending_commands: BinaryHeap<QueuedCommand>,

    /// Commands currently being executed
    executing_commands: HashMap<UnsignedInt, QueuedCommand>,

    /// Recently completed commands (for debugging/undo)
    completed_commands: VecDeque<QueuedCommand>,

    /// Current game frame
    current_frame: UnsignedInt,

    /// Statistics
    total_queued: u64,
    total_executed: u64,
    total_failed: u64,

    /// Queue settings
    max_completed_history: usize,
    enabled: bool,
}

impl PlayerCommandQueue {
    /// Create new player command queue
    pub(crate) fn new(_player_id: Int) -> Self {
        Self {
            pending_commands: BinaryHeap::new(),
            executing_commands: HashMap::new(),
            completed_commands: VecDeque::new(),
            current_frame: 0,
            total_queued: 0,
            total_executed: 0,
            total_failed: 0,
            max_completed_history: 100,
            enabled: true,
        }
    }
}

/// Global command queue manager - manages all player queues
#[derive(Debug)]
pub(crate) struct CommandQueueManager {
    /// Command queues for each player
    player_queues: HashMap<Int, PlayerCommandQueue>,

    /// System command queue (no player association)
    system_queue: PlayerCommandQueue,

    /// Current game frame
    current_frame: UnsignedInt,

    /// Global settings
    enabled: bool,
    max_players: Int,
}

impl CommandQueueManager {
    /// Create new command queue manager
    pub(crate) fn new(max_players: Int) -> Self {
        Self {
            player_queues: HashMap::new(),
            system_queue: PlayerCommandQueue::new(-1), // -1 for system
            current_frame: 0,
            enabled: true,
            max_players,
        }
    }
}

