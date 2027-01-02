//! Tunnel tracker system - Rust port of C++ TunnelTracker
//!
//! Manages tunnel network systems for GLA faction.
//! Author: Graham Smallwood, March 2002 (C++ version)
//! Rust conversion: 2025
//!
//! Matches C++ TunnelTracker.cpp from GeneralsMD/Code/GameEngine/Source/Common/RTS/

use crate::common::{ObjectID, INVALID_ID};

/// Tracks the objects associated with a single tunnel network.
/// This system allows units to move between tunnel entrances across the map.
#[derive(Debug, Clone)]
pub(crate) struct TunnelTracker {
    /// List of tunnel entrance object IDs
    tunnel_ids: Vec<ObjectID>,
    /// Number of active tunnels
    tunnel_count: u32,
    /// Objects currently in the tunnel network (stable IDs; resolve for op duration).
    contained_ids: Vec<ObjectID>,
    /// Current nemesis (enemy unit being tracked)
    cur_nemesis_id: ObjectID,
    /// Frame when nemesis was last updated (expires after 4 seconds)
    nemesis_timestamp: u32,
}

impl TunnelTracker {
    /// Create a new tunnel tracker.
    /// Matches C++ TunnelTracker::TunnelTracker()
    pub(crate) fn new() -> Self {
        Self {
            tunnel_ids: Vec::new(),
            tunnel_count: 0,
            contained_ids: Vec::new(),
            cur_nemesis_id: INVALID_ID,
            nemesis_timestamp: 0,
        }
    }
}

impl Default for TunnelTracker {
    fn default() -> Self {
        Self::new()
    }
}

