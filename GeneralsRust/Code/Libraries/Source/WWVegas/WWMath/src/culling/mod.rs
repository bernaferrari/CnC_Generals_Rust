// Command & Conquer Generals Zero Hour
// Copyright 2025 Electronic Arts Inc.
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.

//! Culling system module for spatial partitioning and object culling.

mod aab_tree_cull;
mod grid_cull;
#[cfg(test)]
mod tests;

pub use aab_tree_cull::AABTreeNode;

use crate::{AABox, Frustum, Sphere, Vector3};
use std::sync::Arc;

/// Statistics for culling operations
#[derive(Debug, Clone, Copy, Default)]
pub struct CullStats {
    /// Total number of nodes in the culling structure
    pub node_count: usize,
    /// Number of nodes accepted during culling
    pub nodes_accepted: usize,
    /// Number of nodes trivially accepted (fully inside)
    pub nodes_trivially_accepted: usize,
    /// Number of nodes rejected during culling
    pub nodes_rejected: usize,
}

impl CullStats {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn reset(&mut self) {
        self.nodes_accepted = 0;
        self.nodes_trivially_accepted = 0;
        self.nodes_rejected = 0;
    }
}

/// Trait for objects that can be inserted into culling systems
pub trait Cullable: Send + Sync {
    /// Get the axis-aligned bounding box for this object
    fn get_cull_box(&self) -> AABox;

    /// Set the bounding box for this object (triggers culling system update)
    fn set_cull_box(&mut self, box_: AABox, just_loaded: bool);

    /// Get a unique identifier for this object (for debugging)
    fn get_id(&self) -> u64 {
        // Default implementation using pointer address
        (self as *const Self as *const ()).addr() as u64
    }
}

/// Collision math utilities for culling operations
pub struct CollisionMath;

