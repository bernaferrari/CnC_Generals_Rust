//! Math utility functions for vector, matrix, and quaternion operations.
//!
//! This module provides commonly-used mathematical operations ported from the C++ WW3D codebase.
//! Functions are optimized for game development use cases.

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1e-5;

}
