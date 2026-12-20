//! Vector, matrix, and skinning math operations for performance-critical code paths
//!
//! Uses safe, portable Rust and `glam` (LLVM auto-vectorizes the batch loops and
//! `glam` uses native SIMD instructions where available).

use glam::{Mat4, Vec3};

/// Vector batch operations
pub mod vector_ops {
    use super::*;

    pub(super) fn vec3_dot_scalar_batch(a: &[Vec3], b: &[Vec3], output: &mut [f32]) {
        assert_eq!(a.len(), b.len());
        assert_eq!(a.len(), output.len());

        for ((va, vb), out) in a.iter().zip(b.iter()).zip(output.iter_mut()) {
            *out = va.dot(*vb);
        }
    }

    pub(super) fn vec3_cross_scalar_batch(a: &[Vec3], b: &[Vec3], output: &mut [Vec3]) {
        assert_eq!(a.len(), b.len());
        assert_eq!(a.len(), output.len());

        for ((va, vb), out) in a.iter().zip(b.iter()).zip(output.iter_mut()) {
            *out = va.cross(*vb);
        }
    }

    pub(super) fn vec3_normalize_scalar_batch(vectors: &mut [Vec3]) {
        for vector in vectors {
            *vector = vector.normalize_or_zero();
        }
    }

    /// Compute dot products for multiple vector pairs.
    pub fn vec3_dot_simd_batch(a: &[Vec3], b: &[Vec3], output: &mut [f32]) {
        vec3_dot_scalar_batch(a, b, output);
    }

    /// Compute cross products for multiple vector pairs.
    pub fn vec3_cross_simd_batch(a: &[Vec3], b: &[Vec3], output: &mut [Vec3]) {
        vec3_cross_scalar_batch(a, b, output);
    }

    /// Normalize multiple vectors in place, returning `Vec3::ZERO` for zero-length vectors.
    pub fn vec3_normalize_simd_batch(vectors: &mut [Vec3]) {
        vec3_normalize_scalar_batch(vectors);
    }

    /// Safe wrapper for batch dot product
    pub fn batch_dot_product(a: &[Vec3], b: &[Vec3], output: &mut [f32]) {
        vec3_dot_simd_batch(a, b, output);
    }

    /// Safe wrapper for batch cross product
    pub fn batch_cross_product(a: &[Vec3], b: &[Vec3], output: &mut [Vec3]) {
        vec3_cross_simd_batch(a, b, output);
    }

    /// Safe wrapper for batch normalization
    pub fn batch_normalize(vectors: &mut [Vec3]) {
        vec3_normalize_simd_batch(vectors);
    }
}

/// Matrix operations
pub mod matrix_ops {
    use super::*;

    /// Multiply two 4x4 matrices.
    pub fn mat4_mul_simd(a: &Mat4, b: &Mat4) -> Mat4 {
        *a * *b
    }

    /// Transform multiple points by a 4x4 affine matrix.
    pub fn mat4_transform_points_simd(matrix: &Mat4, points: &[Vec3], output: &mut [Vec3]) {
        assert_eq!(points.len(), output.len());

        for (point, out) in points.iter().zip(output.iter_mut()) {
            *out = matrix.transform_point3(*point);
        }
    }

    /// Safe wrapper for matrix multiplication
    pub fn multiply_matrices(a: &Mat4, b: &Mat4) -> Mat4 {
        mat4_mul_simd(a, b)
    }

    /// Safe wrapper for batch transformation
    pub fn transform_points(matrix: &Mat4, points: &[Vec3], output: &mut [Vec3]) {
        mat4_transform_points_simd(matrix, points, output);
    }
}

/// Skinning for skeletal animation
pub mod skinning {
    use super::*;

    /// Skinning vertex data
    #[derive(Clone, Copy)]
    pub struct SkinnedVertex {
        pub position: Vec3,
        pub normal: Vec3,
        pub bone_indices: [u8; 4],
        pub bone_weights: [f32; 4],
    }

    /// Transform vertices by their weighted bone matrices.
    pub fn skin_vertices(
        vertices: &[SkinnedVertex],
        bone_matrices: &[Mat4],
        output_positions: &mut [Vec3],
        output_normals: &mut [Vec3],
    ) {
        assert_eq!(vertices.len(), output_positions.len());
        assert_eq!(vertices.len(), output_normals.len());

        for (i, vertex) in vertices.iter().enumerate() {
            let mut final_pos = Vec3::ZERO;
            let mut final_normal = Vec3::ZERO;

            for j in 0..4 {
                let bone_idx = vertex.bone_indices[j] as usize;
                let weight = vertex.bone_weights[j];

                if weight > 0.0001 && bone_idx < bone_matrices.len() {
                    let matrix = &bone_matrices[bone_idx];
                    final_pos += matrix.transform_point3(vertex.position) * weight;
                    final_normal += matrix.transform_vector3(vertex.normal) * weight;
                }
            }

            output_positions[i] = final_pos;
            output_normals[i] = final_normal.normalize_or_zero();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_vector_fallback_matches_production_dispatch() {
        let a = [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(-4.0, 0.5, 2.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(0.25, 0.75, -1.5),
            Vec3::ZERO,
        ];
        let b = [
            Vec3::new(3.0, -2.0, 1.0),
            Vec3::new(0.25, 4.0, -0.5),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-2.0, 0.5, 2.0),
            Vec3::new(0.5, 1.0, -2.0),
        ];

        let mut scalar_dots = [0.0; 5];
        let mut simd_dots = [0.0; 5];
        vector_ops::vec3_dot_scalar_batch(&a, &b, &mut scalar_dots);
        vector_ops::batch_dot_product(&a, &b, &mut simd_dots);
        for (scalar, simd) in scalar_dots.iter().zip(simd_dots) {
            assert!((*scalar - simd).abs() < 1e-5);
        }

        let mut scalar_crosses = [Vec3::ZERO; 5];
        let mut simd_crosses = [Vec3::ZERO; 5];
        vector_ops::vec3_cross_scalar_batch(&a, &b, &mut scalar_crosses);
        vector_ops::batch_cross_product(&a, &b, &mut simd_crosses);
        for (scalar, simd) in scalar_crosses.iter().zip(simd_crosses) {
            assert!((*scalar - simd).length() < 1e-5);
        }

        let mut scalar_normalized = a;
        let mut simd_normalized = a;
        vector_ops::vec3_normalize_scalar_batch(&mut scalar_normalized);
        vector_ops::batch_normalize(&mut simd_normalized);
        for (scalar, simd) in scalar_normalized.iter().zip(simd_normalized) {
            assert!((*scalar - simd).length() < 1e-6);
        }
    }

    #[test]
    fn normalize_zero_vectors_produce_zero() {
        let input = [
            Vec3::ZERO,
            Vec3::new(3.0, 4.0, 0.0),
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -2.0),
            Vec3::ZERO,
            Vec3::new(1.0, 2.0, 3.0),
        ];

        let mut via_wrapper = input;
        let mut via_direct = input;
        vector_ops::batch_normalize(&mut via_wrapper);
        vector_ops::vec3_normalize_simd_batch(&mut via_direct);

        let mut expected = input;
        vector_ops::vec3_normalize_scalar_batch(&mut expected);

        for (i, ((got_wrap, got_dir), exp)) in via_wrapper
            .iter()
            .zip(via_direct.iter())
            .zip(expected.iter())
            .enumerate()
        {
            assert!(
                got_wrap.is_finite(),
                "wrapper lane {i} not finite: {got_wrap:?}"
            );
            assert!(
                got_dir.is_finite(),
                "direct lane {i} not finite: {got_dir:?}"
            );
            assert_eq!(*got_wrap, *exp, "wrapper lane {i} mismatch");
            assert_eq!(*got_dir, *exp, "direct lane {i} mismatch");
        }

        assert_eq!(via_wrapper[0], Vec3::ZERO);
        assert_eq!(via_wrapper[2], Vec3::ZERO);
        assert_eq!(via_wrapper[4], Vec3::ZERO);
        assert!((via_wrapper[1] - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6);
        assert!((via_wrapper[3] - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);

        let mut all_zero = [Vec3::ZERO; 4];
        vector_ops::batch_normalize(&mut all_zero);
        assert_eq!(all_zero, [Vec3::ZERO; 4]);
    }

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
    fn mat4_transform_points_matches_scalar_reference() {
        let matrix = Mat4::from_cols_array_2d(&[
            [1.0, 2.0, -0.5, 0.0],
            [0.0, 3.0, 1.0, 0.0],
            [-2.0, 0.5, 1.5, 0.0],
            [4.0, -2.0, 5.0, 1.0],
        ]);
        let points = [
            Vec3::ZERO,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(-2.5, 0.5, 4.0),
            Vec3::new(3.0, -1.5, 0.25),
            Vec3::new(0.5, -3.0, -2.0),
        ];

        let mut via_wrapper = [Vec3::ZERO; 5];
        let mut via_direct = [Vec3::ZERO; 5];
        matrix_ops::transform_points(&matrix, &points, &mut via_wrapper);
        matrix_ops::mat4_transform_points_simd(&matrix, &points, &mut via_direct);

        for (i, p) in points.iter().enumerate() {
            let expected = Vec3::new(
                matrix.col(0)[0] * p.x
                    + matrix.col(1)[0] * p.y
                    + matrix.col(2)[0] * p.z
                    + matrix.col(3)[0],
                matrix.col(0)[1] * p.x
                    + matrix.col(1)[1] * p.y
                    + matrix.col(2)[1] * p.z
                    + matrix.col(3)[1],
                matrix.col(0)[2] * p.x
                    + matrix.col(1)[2] * p.y
                    + matrix.col(2)[2] * p.z
                    + matrix.col(3)[2],
            );
            assert!(
                (via_wrapper[i] - expected).length() < 1e-6,
                "wrapper point {i} mismatch: got {:?}, expected {:?}",
                via_wrapper[i],
                expected
            );
            assert!(
                (via_direct[i] - expected).length() < 1e-6,
                "direct point {i} mismatch: got {:?}, expected {:?}",
                via_direct[i],
                expected
            );
        }
    }

    #[test]
    fn test_batch_dot_product() {
        let a = vec![
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 1.0, 1.0),
        ];

        let b = vec![
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 1.0, 1.0),
        ];

        let mut output = vec![0.0; 4];
        vector_ops::batch_dot_product(&a, &b, &mut output);

        assert!((output[0] - 1.0).abs() < 0.001);
        assert!((output[1] - 1.0).abs() < 0.001);
        assert!((output[2] - 1.0).abs() < 0.001);
        assert!((output[3] - 3.0).abs() < 0.001);
    }

    #[test]
    fn test_batch_cross_product() {
        let a = vec![Vec3::X, Vec3::Y, Vec3::Z, Vec3::X];
        let b = vec![Vec3::Y, Vec3::Z, Vec3::X, Vec3::Z];
        let mut output = vec![Vec3::ZERO; 4];

        vector_ops::batch_cross_product(&a, &b, &mut output);

        assert!((output[0] - Vec3::Z).length() < 0.001);
        assert!((output[1] - Vec3::X).length() < 0.001);
        assert!((output[2] - Vec3::Y).length() < 0.001);
        assert!((output[3] - (-Vec3::Y)).length() < 0.001);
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

    #[test]
    fn skinning_applies_valid_weighted_bones() {
        let vertices = [
            skinning::SkinnedVertex {
                position: Vec3::new(1.0, 2.0, 3.0),
                normal: Vec3::Y,
                bone_indices: [0, 1, 9, 0],
                bone_weights: [0.25, 0.75, 1.0, 0.00001],
            },
            skinning::SkinnedVertex {
                position: Vec3::new(-2.0, 0.5, 4.0),
                normal: Vec3::new(1.0, 1.0, 0.0),
                bone_indices: [1, 0, 0, 0],
                bone_weights: [0.5, 0.5, 0.0, 0.0],
            },
        ];
        let bones = [
            Mat4::from_translation(Vec3::new(2.0, 0.0, -1.0)),
            Mat4::from_scale(Vec3::new(2.0, 1.0, 0.5)),
        ];
        let mut positions = [Vec3::ZERO; 2];
        let mut normals = [Vec3::ZERO; 2];
        skinning::skin_vertices(&vertices, &bones, &mut positions, &mut normals);

        assert_eq!(positions[0], Vec3::new(2.25, 2.0, 1.625));
        assert_eq!(positions[1], Vec3::new(-2.0, 0.5, 2.5));
        assert_eq!(normals[0], Vec3::Y);
        assert!((normals[1] - Vec3::new(1.5, 1.0, 0.0).normalize()).length() < 1e-6);
    }
}
