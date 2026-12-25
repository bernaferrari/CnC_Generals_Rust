//! Vector processing utilities for bulk operations on vector arrays.
//!
//! This module provides optimized functions for common vector array operations
//! including transforms, copying, indexing, normalization, and mathematical operations.
//!
//! The original C++ implementation used SIMD optimizations for Intel SSE,
//! but this Rust version relies on the compiler's auto-vectorization and
//! explicit SIMD could be added in the future for performance-critical paths.

use crate::{Matrix3D, Matrix4, Vector3, Vector4};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Matrix3D, Matrix4, Vector3, Vector4};

    fn assert_vec3_approx_eq(actual: Vector3, expected: Vector3) {
        let diff = actual - expected;
        assert!(
            diff.length() <= 1e-5,
            "expected {:?}, got {:?}",
            expected,
            actual
        );
    }

}
