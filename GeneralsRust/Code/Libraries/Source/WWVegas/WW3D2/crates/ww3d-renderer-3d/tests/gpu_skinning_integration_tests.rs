//! GPU Skinning Integration Tests
//!
//! Comprehensive tests for GPU skinning pipeline integration with animation evaluation.
//! These tests validate bone matrix generation, inverse bind pose handling, and
//! the complete flow from animation evaluation to GPU skinning data preparation.

use glam::{Mat4, Quat, Vec3};
use ww3d_animation::{HAnimClass, HTreeClass};

