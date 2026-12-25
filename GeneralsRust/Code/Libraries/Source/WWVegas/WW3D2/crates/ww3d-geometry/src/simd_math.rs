//! Vector, matrix, and skinning math operations for performance-critical code paths
//!
//! Uses safe, portable Rust and `glam` (LLVM auto-vectorizes the batch loops and
//! `glam` uses native SIMD instructions where available).

use glam::{Mat4, Vec3};

/// Vector batch operations
pub mod vector_ops {
    use super::*;

}

/// Matrix operations
pub mod matrix_ops {
    use super::*;

    /// Multiply two 4x4 matrices.
    pub fn mat4_mul_simd(a: &Mat4, b: &Mat4) -> Mat4 {
        *a * *b
    }

    /// Safe wrapper for matrix multiplication
    pub fn multiply_matrices(a: &Mat4, b: &Mat4) -> Mat4 {
        mat4_mul_simd(a, b)
    }

}

/// Skinning for skeletal animation
pub mod skinning {
    use super::*;

}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat4_mul_scalar_ref(a: &Mat4, b: &Mat4) -> Mat4 {
        let mut cols = [[0.0f32; 4]; 4];
        for (c, col) in cols.iter_mut().enumerate() {
            for (r, cell) in col.iter_mut().enumerate() {
                let mut sum = 0.0f32;
                for k in 0..4 {
                    sum += a.col(k)[r] * b.col(c)[k];
                }
                *cell = sum;
            }
        }
        Mat4::from_cols_array_2d(&cols)
    }

    #[test]
    fn mat4_mul_matches_scalar_reference() {
        let cases = [
            (
                Mat4::from_cols_array_2d(&[
                    [1.0, 2.0, 0.0, 0.0],
                    [0.0, 3.0, -1.0, 0.0],
                    [2.0, 0.0, 1.5, 0.0],
                    [4.0, -2.0, 5.0, 1.0],
                ]),
                Mat4::from_cols_array_2d(&[
                    [2.0, 0.5, 0.0, 0.0],
                    [-1.0, 1.0, 3.0, 0.0],
                    [0.0, -2.0, 1.0, 0.0],
                    [-3.0, 4.0, 0.5, 1.0],
                ]),
            ),
            (
                Mat4::from_cols_array_2d(&[
                    [1.0, -0.5, 2.0, 0.25],
                    [3.0, 0.0, -1.0, -0.5],
                    [-2.0, 1.5, 0.5, 0.75],
                    [0.5, -2.5, 1.25, 1.0],
                ]),
                Mat4::from_cols_array_2d(&[
                    [0.5, 1.0, -1.5, 0.25],
                    [-2.0, 0.25, 2.0, -0.5],
                    [1.25, -3.0, 0.5, 0.0],
                    [4.0, -1.0, 0.75, 1.5],
                ]),
            ),
        ];

        for (case_idx, (a, b)) in cases.iter().enumerate() {
            let expected = mat4_mul_scalar_ref(a, b);
            let via_wrapper = matrix_ops::multiply_matrices(a, b);
            let via_direct = matrix_ops::mat4_mul_simd(a, b);

            for c in 0..4 {
                for r in 0..4 {
                    let exp = expected.col(c)[r];
                    let diff_wrap = (via_wrapper.col(c)[r] - exp).abs();
                    let diff_dir = (via_direct.col(c)[r] - exp).abs();
                    assert!(
                        diff_wrap < 1e-6,
                        "case {case_idx} wrapper ({c}, {r}) diff {diff_wrap}"
                    );
                    assert!(
                        diff_dir < 1e-6,
                        "case {case_idx} direct ({c}, {r}) diff {diff_dir}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_matrix_multiplication() {
        let a = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
        let b = Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0));

        let result = matrix_ops::multiply_matrices(&a, &b);
        let expected = a * b;

        // Compare with small epsilon
        for i in 0..4 {
            for j in 0..4 {
                let diff = (result.col(i)[j] - expected.col(i)[j]).abs();
                assert!(
                    diff < 0.001,
                    "Matrix element ({}, {}) differs by {}",
                    i,
                    j,
                    diff
                );
            }
        }
    }

}
