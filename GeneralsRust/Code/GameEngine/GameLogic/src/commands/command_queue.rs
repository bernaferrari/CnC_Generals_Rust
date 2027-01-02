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

use crate::common::{AsciiString, Int, UnsignedInt};

/// Command priority levels - matches C++ command system (hoisted to
/// `generals_game_domain::primitives`).
pub(crate) use generals_game_domain::primitives::CommandPriority;

// Priority queue ordering - higher priority commands come first
