//! Generic object pooling for efficient memory management
//!
//! This module provides object pools to minimize allocation overhead for frequently
//! created/destroyed objects. Matches C++ RenderObjectRecycler patterns.

use std::cell::RefCell;
use std::rc::Rc;

/// Pool statistics
#[derive(Debug, Clone, Copy)]
pub struct PoolStats {
    pub available: usize,
    pub in_use: usize,
    pub max_size: usize,
    pub total_allocated: usize,
    pub total_reused: usize,
    pub reuse_rate: f32,
}

/// Specialized pools for common WW3D objects
pub mod specialized_pools {
    use super::*;
    use glam::{Mat4, Vec3};

}

