//! W3D Animation File Loader Integration
//!
//! This module provides animation playback infrastructure that works with
//! the rendering pipeline and AnimationFrameCoordinator.
//!
//! Supports:
//! - Animation file loading from W3D format
//! - Skeletal animation playback with frame-accurate evaluation
//! - Animation playback modes (Loop, Once, PingPong)
//! - Bone transform queries at current frame
//! - Animation caching for efficient asset management

use glam::{Mat4, Quat, Vec3};
use std::io::Cursor;
use std::sync::Arc;
use ww3d_animation::{
    HAnimClass, HCompressedAnimClass, HTreeClass, load_w3d_animation, w3d_animation_to_hanim,
};

/// Cache statistics
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub animation_count: usize,
    pub total_memory_bytes: usize,
}

