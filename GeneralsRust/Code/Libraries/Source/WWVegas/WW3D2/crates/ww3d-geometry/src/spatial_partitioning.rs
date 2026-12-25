//! Spatial Partitioning Systems
//!
//! This module provides spatial partitioning data structures for efficient
//! spatial queries and culling. Includes octrees, BSP trees, and portal systems.

use crate::*;
use glam::Vec3;
use std::collections::HashMap;

/// Sector in portal system
#[derive(Debug, Clone)]
pub struct Sector {
    pub id: usize,
    pub bounds: AABox,
    pub objects: Vec<SpatialObject>,
}

/// Generic spatial object
#[derive(Debug)]
pub struct SpatialObject {
    pub id: usize,
    pub position: Vec3,
    pub bounds: AABox,
    pub user_data: Option<Box<dyn std::any::Any>>,
}

impl Clone for SpatialObject {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            position: self.position,
            bounds: self.bounds,
            user_data: None, // Don't clone user data as it may not be cloneable
        }
    }
}

impl SpatialObject {
    /// Create a new spatial object
    pub fn new(id: usize, position: Vec3, bounds: AABox) -> Self {
        Self {
            id,
            position,
            bounds,
            user_data: None,
        }
    }

}

