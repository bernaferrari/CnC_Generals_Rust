//! Per-unit path-following state (goal, repath timestamps, blocked counters).
//!
//! Matches the C++ AIStates.cpp::AIInternalMoveToState members used by
//! AIInternalMoveToState::update() lines 1743-1920.

use crate::common::Coord3D;

