//! Level of Detail (LOD) system implementation
//!
//! This module provides LOD calculation and management for meshes
//! based on distance, screen size, and other factors.

use crate::rendering::mesh_system::MeshClass;
use glam::Vec3;
use std::sync::Arc;

/// LOD level enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LODLevel {
    Highest = 0,
    High = 1,
    Medium = 2,
    Low = 3,
    Lowest = 4,
}

