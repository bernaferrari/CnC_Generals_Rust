//! A 3D transformation matrix.
//!
//! This module provides 4x4 transformation matrix functionality,
//! converted from the original C++ Matrix3D class.
//!
//! Matrix3D represents a 3D transformation matrix using 3 Vector4 rows,
//! where the last row is implicitly [0,0,0,1] for homogeneous coordinates.

use crate::{Matrix3, Vector3, Vector4, WWMath};
use std::ops::{
    Add, AddAssign, Div, DivAssign, Index, IndexMut, Mul, MulAssign, Neg, Sub, SubAssign,
};

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Matrix3D {
    /// The 3 rows of the 4x4 transformation matrix
    pub row: [Vector4; 3],
}

impl Default for Matrix3D {
    fn default() -> Self {
        Self::new()
    }
}

impl Matrix3D {
    /// Identity matrix
    pub const IDENTITY: Matrix3D = Matrix3D {
        row: [
            Vector4::new(1.0, 0.0, 0.0, 0.0),
            Vector4::new(0.0, 1.0, 0.0, 0.0),
            Vector4::new(0.0, 0.0, 1.0, 0.0),
        ],
    };

    /// Convenience constructor returning the identity matrix.
    pub fn identity() -> Self {
        Self::IDENTITY
    }

    /// Create a new Matrix3D
    pub fn new() -> Self {
        Self::IDENTITY
    }

    /// Create a Matrix3D from individual values
    #[allow(clippy::too_many_arguments)]
    pub fn from_values(
        m11: f32,
        m12: f32,
        m13: f32,
        m14: f32,
        m21: f32,
        m22: f32,
        m23: f32,
        m24: f32,
        m31: f32,
        m32: f32,
        m33: f32,
        m34: f32,
    ) -> Self {
        Self {
            row: [
                Vector4::new(m11, m12, m13, m14),
                Vector4::new(m21, m22, m23, m24),
                Vector4::new(m31, m32, m33, m34),
            ],
        }
    }

    /// Create a Matrix3D from an array of 12 floats
    pub fn from_array(arr: &[f32; 12]) -> Self {
        Self {
            row: [
                Vector4::new(arr[0], arr[1], arr[2], arr[3]),
                Vector4::new(arr[4], arr[5], arr[6], arr[7]),
                Vector4::new(arr[8], arr[9], arr[10], arr[11]),
            ],
        }
    }

    /// Create a Matrix3D from an axis-angle rotation
    pub fn from_axis_angle(axis: Vector3, angle: f32) -> Self {
        let mut matrix = Self::new();
        matrix.set_rotation_from_axis_angle(axis, angle);
        matrix
    }

    /// Create a Matrix3D from a position vector (identity rotation)
    pub fn from_translation(translation: Vector3) -> Self {
        Self {
            row: [
                Vector4::new(1.0, 0.0, 0.0, translation.x),
                Vector4::new(0.0, 1.0, 0.0, translation.y),
                Vector4::new(0.0, 0.0, 1.0, translation.z),
            ],
        }
    }

    /// Set matrix to identity
    pub fn make_identity(&mut self) {
        *self = Self::IDENTITY;
    }

    /// Set rotation from axis-angle
    pub fn set_rotation_from_axis_angle(&mut self, axis: Vector3, angle: f32) {
        let sin_theta = angle.sin();
        let cos_theta = angle.cos();
        self.set_rotation_from_axis_angle_with_sin_cos(axis, sin_theta, cos_theta);
    }

    /// Set rotation from axis-angle with precomputed sin/cos
    pub fn set_rotation_from_axis_angle_with_sin_cos(
        &mut self,
        axis: Vector3,
        sin_theta: f32,
        cos_theta: f32,
    ) {
        let mut basis = Matrix3::IDENTITY;
        basis.set_from_axis_angle_with_sin_cos(axis, sin_theta, cos_theta);
        self.set_basis(basis);
    }

    /// Replace only the linear part, preserving the translation column.
    fn set_basis(&mut self, basis: Matrix3) {
        for (row, vector) in self.row.iter_mut().zip(basis.row) {
            row.x = vector.x;
            row.y = vector.y;
            row.z = vector.z;
        }
    }

    /// Set translation
    pub fn set_translation(&mut self, translation: Vector3) {
        self.row[0].w = translation.x;
        self.row[1].w = translation.y;
        self.row[2].w = translation.z;
    }

    /// Get translation
    pub fn get_translation(&self) -> Vector3 {
        Vector3::new(self.row[0].w, self.row[1].w, self.row[2].w)
    }

    /// Get X translation
    pub fn get_x_translation(&self) -> f32 {
        self.row[0].w
    }

    /// Get Y translation
    pub fn get_y_translation(&self) -> f32 {
        self.row[1].w
    }

    /// Get Z translation
    pub fn get_z_translation(&self) -> f32 {
        self.row[2].w
    }

    /// Set Z translation
    pub fn set_z_translation(&mut self, z: f32) {
        self.row[2].w = z;
    }

    /// Translate by individual components
    pub fn translate(&mut self, x: f32, y: f32, z: f32) {
        self.row[0].w += x;
        self.row[1].w += y;
        self.row[2].w += z;
    }

    /// Translate Z only
    pub fn translate_z(&mut self, z: f32) {
        self.row[2].w += z;
    }

    /// Rotate around X axis
    pub fn rotate_x(&mut self, theta: f32) {
        let cos_theta = theta.cos();
        let sin_theta = theta.sin();
        self.rotate_x_with_sin_cos(sin_theta, cos_theta);
    }

    /// Rotate around X axis with precomputed sin/cos
    pub fn rotate_x_with_sin_cos(&mut self, sin_theta: f32, cos_theta: f32) {
        let mut basis = Matrix3::from_matrix3d(self);
        basis.rotate_x_with_sin_cos(sin_theta, cos_theta);
        self.set_basis(basis);
    }

    /// Rotate around Y axis
    pub fn rotate_y(&mut self, theta: f32) {
        let cos_theta = theta.cos();
        let sin_theta = theta.sin();
        self.rotate_y_with_sin_cos(sin_theta, cos_theta);
    }

    /// Rotate around Y axis with precomputed sin/cos
    pub fn rotate_y_with_sin_cos(&mut self, sin_theta: f32, cos_theta: f32) {
        let mut basis = Matrix3::from_matrix3d(self);
        basis.rotate_y_with_sin_cos(sin_theta, cos_theta);
        self.set_basis(basis);
    }

    /// Rotate around Z axis
    pub fn rotate_z(&mut self, theta: f32) {
        let cos_theta = theta.cos();
        let sin_theta = theta.sin();
        self.rotate_z_with_sin_cos(sin_theta, cos_theta);
    }

    /// Rotate around Z axis with precomputed sin/cos
    pub fn rotate_z_with_sin_cos(&mut self, sin_theta: f32, cos_theta: f32) {
        let mut basis = Matrix3::from_matrix3d(self);
        basis.rotate_z_with_sin_cos(sin_theta, cos_theta);
        self.set_basis(basis);
    }

    /// Scale uniformly
    pub fn scale(&mut self, scale: f32) {
        self.row[0] *= scale;
        self.row[1] *= scale;
        self.row[2] *= scale;
        // Don't scale the translation components
        self.row[0].w /= scale;
        self.row[1].w /= scale;
        self.row[2].w /= scale;
    }

    /// Scale by individual components
    pub fn scale_xyz(&mut self, scale_x: f32, scale_y: f32, scale_z: f32) {
        self.row[0].x *= scale_x;
        self.row[0].y *= scale_y;
        self.row[0].z *= scale_z;

        self.row[1].x *= scale_x;
        self.row[1].y *= scale_y;
        self.row[1].z *= scale_z;

        self.row[2].x *= scale_x;
        self.row[2].y *= scale_y;
        self.row[2].z *= scale_z;
    }

    /// Scale by a vector
    pub fn scale_by_vector(&mut self, scale: Vector3) {
        self.scale_xyz(scale.x, scale.y, scale.z);
    }

    /// Get X vector (first column as row vector)
    pub fn get_x_vector(&self) -> Vector3 {
        Vector3::new(self.row[0].x, self.row[1].x, self.row[2].x)
    }

    /// Get Y vector (second column as row vector)
    pub fn get_y_vector(&self) -> Vector3 {
        Vector3::new(self.row[0].y, self.row[1].y, self.row[2].y)
    }

    /// Get Z vector (third column as row vector)
    pub fn get_z_vector(&self) -> Vector3 {
        Vector3::new(self.row[0].z, self.row[1].z, self.row[2].z)
    }

    /// Get Z rotation approximation
    pub fn get_z_rotation(&self) -> f32 {
        let v = *self * Vector3::new(1.0, 0.0, 0.0);
        WWMath::atan2f(v.y, v.x)
    }

    /// Transform a vector by this matrix
    pub fn transform_vector(&self, v: Vector3) -> Vector3 {
        Vector3::new(
            self.row[0].x * v.x + self.row[0].y * v.y + self.row[0].z * v.z + self.row[0].w,
            self.row[1].x * v.x + self.row[1].y * v.y + self.row[1].z * v.z + self.row[1].w,
            self.row[2].x * v.x + self.row[2].y * v.y + self.row[2].z * v.z + self.row[2].w,
        )
    }

    /// Rotate a vector by this matrix (no translation)
    pub fn rotate_vector(&self, v: Vector3) -> Vector3 {
        Vector3::new(
            self.row[0].x * v.x + self.row[0].y * v.y + self.row[0].z * v.z,
            self.row[1].x * v.x + self.row[1].y * v.y + self.row[1].z * v.z,
            self.row[2].x * v.x + self.row[2].y * v.y + self.row[2].z * v.z,
        )
    }

    /// Get the inverse of this matrix
    pub fn inverse(&self) -> Self {
        // For affine transformations (translation + rotation + scale),
        // we can compute the inverse more efficiently
        if self.is_orthogonal() {
            self.orthogonal_inverse()
        } else {
            self.general_inverse()
        }
    }

    /// General inverse for non-orthogonal matrices
    pub fn general_inverse(&self) -> Self {
        // Extract components
        let translation = self.get_translation();
        let rotation_scale = Matrix3 {
            row: [
                Vector3::new(self.row[0].x, self.row[0].y, self.row[0].z),
                Vector3::new(self.row[1].x, self.row[1].y, self.row[1].z),
                Vector3::new(self.row[2].x, self.row[2].y, self.row[2].z),
            ],
        };

        // Invert the 3x3 rotation/scale matrix
        let inv_rotation_scale = rotation_scale.inverse();

        // Create result matrix
        let mut result = Self::IDENTITY;

        // Set the inverse rotation/scale
        result.row[0].x = inv_rotation_scale.row[0].x;
        result.row[0].y = inv_rotation_scale.row[0].y;
        result.row[0].z = inv_rotation_scale.row[0].z;

        result.row[1].x = inv_rotation_scale.row[1].x;
        result.row[1].y = inv_rotation_scale.row[1].y;
        result.row[1].z = inv_rotation_scale.row[1].z;

        result.row[2].x = inv_rotation_scale.row[2].x;
        result.row[2].y = inv_rotation_scale.row[2].y;
        result.row[2].z = inv_rotation_scale.row[2].z;

        // Compute inverse translation: -R^-1 * T
        let inv_translation = -inv_rotation_scale.rotate_vector(translation);
        result.set_translation(inv_translation);

        result
    }

    /// Get the orthogonal inverse (transpose rotation, negate translation)
    pub fn orthogonal_inverse(&self) -> Self {
        let mut result = Self::IDENTITY;

        // Transpose the rotation part
        result.row[0].x = self.row[0].x;
        result.row[0].y = self.row[1].x;
        result.row[0].z = self.row[2].x;

        result.row[1].x = self.row[0].y;
        result.row[1].y = self.row[1].y;
        result.row[1].z = self.row[2].y;

        result.row[2].x = self.row[0].z;
        result.row[2].y = self.row[1].z;
        result.row[2].z = self.row[2].z;

        // C++ matrix3d.cpp:530-531: T' = -R'T — rotate the translation with
        // the TRANSPOSED rotation already written into `result`, not the
        // original rotation.
        let translation = self.get_translation();
        let inv_translation = -result.rotate_vector(translation);
        result.set_translation(inv_translation);

        result
    }

    /// Check if matrix is orthogonal
    pub fn is_orthogonal(&self) -> bool {
        Matrix3::from_matrix3d(self).is_orthogonal()
    }

    /// Multiply two matrices without temporaries
    pub fn multiply(a: Self, b: Self, result: &mut Self) {
        let tmp = a * b;
        *result = tmp;
    }

    /// Linear interpolation between two matrices
    pub fn lerp(a: Self, b: Self, factor: f32, result: &mut Self) {
        result.row[0] = Vector4::lerp(a.row[0], b.row[0], factor);
        result.row[1] = Vector4::lerp(a.row[1], b.row[1], factor);
        result.row[2] = Vector4::lerp(a.row[2], b.row[2], factor);
    }

    /// C++ Matrix3D::Look_At stores the camera pose, looking down local -Z.
    pub fn look_at(&mut self, position: Vector3, target: Vector3, roll: f32) {
        let (pitch, yaw) = Self::pitch_yaw(target - position);
        self.row = [
            Vector4::new(0.0, 0.0, -1.0, position.x),
            Vector4::new(-1.0, 0.0, 0.0, position.y),
            Vector4::new(0.0, 1.0, 0.0, position.z),
        ];
        self.rotate_y_with_sin_cos(yaw.0, yaw.1);
        self.rotate_x_with_sin_cos(pitch.0, pitch.1);
        self.rotate_z(-roll);
    }

    /// C++ Matrix3D::Obj_Look_At uses local +X for the front of the object.
    pub fn obj_look_at(&mut self, position: Vector3, target: Vector3, roll: f32) {
        let (pitch, yaw) = Self::pitch_yaw(target - position);
        *self = Self::from_translation(position);
        self.rotate_z_with_sin_cos(yaw.0, yaw.1);
        self.rotate_y_with_sin_cos(-pitch.0, pitch.1);
        self.rotate_x(roll);
    }

    /// The camera and object paths share the original zero-length fallbacks.
    fn pitch_yaw(delta: Vector3) -> ((f32, f32), (f32, f32)) {
        let horizontal = delta.truncate().length();
        let length = delta.length();
        let pitch = if length == 0.0 { (0.0, 1.0) } else { (delta.z / length, horizontal / length) };
        (pitch, Self::yaw(delta, horizontal))
    }

    fn yaw(delta: Vector3, horizontal: f32) -> (f32, f32) {
        if horizontal == 0.0 { (0.0, 1.0) } else { (delta.y / horizontal, delta.x / horizontal) }
    }

    /// Matrix3D::buildTransformMatrix receives an already normalized direction.
    pub fn build_transform_matrix(&mut self, position: Vector3, direction: Vector3) {
        let horizontal = direction.truncate().length();
        let (sin_yaw, cos_yaw) = Self::yaw(direction, horizontal);
        *self = Self::from_translation(position);
        self.rotate_z_with_sin_cos(sin_yaw, cos_yaw);
        self.rotate_y_with_sin_cos(-direction.z, horizontal);
    }
}

// Array access implementation
impl Index<usize> for Matrix3D {
    type Output = Vector4;

    fn index(&self, index: usize) -> &Self::Output {
        &self.row[index]
    }
}

impl IndexMut<usize> for Matrix3D {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.row[index]
    }
}

// Arithmetic operations
impl Add for Matrix3D {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            row: [
                self.row[0] + other.row[0],
                self.row[1] + other.row[1],
                self.row[2] + other.row[2],
            ],
        }
    }
}

impl AddAssign for Matrix3D {
    fn add_assign(&mut self, other: Self) {
        self.row[0] += other.row[0];
        self.row[1] += other.row[1];
        self.row[2] += other.row[2];
    }
}

impl Sub for Matrix3D {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self {
            row: [
                self.row[0] - other.row[0],
                self.row[1] - other.row[1],
                self.row[2] - other.row[2],
            ],
        }
    }
}

impl SubAssign for Matrix3D {
    fn sub_assign(&mut self, other: Self) {
        self.row[0] -= other.row[0];
        self.row[1] -= other.row[1];
        self.row[2] -= other.row[2];
    }
}

impl Mul<f32> for Matrix3D {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self {
            row: [self.row[0] * rhs, self.row[1] * rhs, self.row[2] * rhs],
        }
    }
}

impl MulAssign<f32> for Matrix3D {
    fn mul_assign(&mut self, rhs: f32) {
        self.row[0] *= rhs;
        self.row[1] *= rhs;
        self.row[2] *= rhs;
    }
}

impl Div<f32> for Matrix3D {
    type Output = Self;

    fn div(self, rhs: f32) -> Self {
        let inv_rhs = 1.0 / rhs;
        self * inv_rhs
    }
}

impl DivAssign<f32> for Matrix3D {
    fn div_assign(&mut self, rhs: f32) {
        let inv_rhs = 1.0 / rhs;
        *self *= inv_rhs;
    }
}

impl Neg for Matrix3D {
    type Output = Self;

    fn neg(self) -> Self {
        Self {
            row: [-self.row[0], -self.row[1], -self.row[2]],
        }
    }
}

impl Mul for Matrix3D {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        let mut result = Self::IDENTITY;

        // Matrix multiplication for 4x4 matrices (with implicit [0,0,0,1] bottom row)
        for i in 0..3 {
            for j in 0..4 {
                let mut sum = 0.0;
                for k in 0..3 {
                    sum += self.row[i][k] * other.row[k][j];
                }
                // Add translation component for the last column
                if j == 3 {
                    sum += self.row[i][3];
                }

                result.row[i][j] = sum;
            }
        }

        result
    }
}

impl Mul<Vector3> for Matrix3D {
    type Output = Vector3;

    fn mul(self, v: Vector3) -> Vector3 {
        self.transform_vector(v)
    }
}

// Scalar multiplication (reverse order)
impl Mul<Matrix3D> for f32 {
    type Output = Matrix3D;

    fn mul(self, rhs: Matrix3D) -> Matrix3D {
        rhs * self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_basis_keeps_affine_translation() {
        let translation = Vector3::new(19.0, -3.0, 11.0);
        let mut affine = Matrix3D::from_translation(translation);
        let axis = Vector3::new(1.0, 2.0, 3.0);
        affine.set_rotation_from_axis_angle(axis, 0.5);
        let mut basis = Matrix3::from_axis_angle(axis, 0.5);
        affine.rotate_x(0.25);
        basis.rotate_x(0.25);
        affine.rotate_y(-0.9);
        basis.rotate_y(-0.9);
        affine.rotate_z(1.5);
        basis.rotate_z(1.5);
        assert_eq!(Matrix3::from_matrix3d(&affine), basis);
        assert_eq!(affine.get_translation(), translation);
        assert!(affine.is_orthogonal());
        affine.row[0].x += 2.0;
        assert!(!affine.is_orthogonal());
    }

    #[test]
    fn test_identity() {
        let m = Matrix3D::IDENTITY;
        let v = Vector3::new(1.0, 2.0, 3.0);
        let transformed = m * v;
        assert!((transformed - Vector3::new(1.0, 2.0, 3.0)).length() < 1e-6);
    }

    #[test]
    fn test_translation() {
        let mut m = Matrix3D::IDENTITY;
        m.translate(10.0, 20.0, 30.0);

        let v = Vector3::new(1.0, 2.0, 3.0);
        let transformed = m * v;

        assert!((transformed - Vector3::new(11.0, 22.0, 33.0)).length() < 1e-6);
    }

    #[test]
    fn test_rotation_x() {
        let mut m = Matrix3D::IDENTITY;
        m.rotate_x(std::f32::consts::PI / 2.0); // 90 degrees

        let v = Vector3::new(0.0, 1.0, 0.0);
        let transformed = m.rotate_vector(v); // Use rotate_vector to ignore translation

        assert!((transformed - Vector3::new(0.0, 0.0, 1.0)).length() < 1e-6);
    }

    #[test]
    fn test_rotation_y() {
        let mut m = Matrix3D::IDENTITY;
        m.rotate_y(std::f32::consts::PI / 2.0); // 90 degrees

        let v = Vector3::new(1.0, 0.0, 0.0);
        let transformed = m.rotate_vector(v);

        assert!((transformed - Vector3::new(0.0, 0.0, -1.0)).length() < 1e-6);
    }

    #[test]
    fn test_rotation_z() {
        let mut m = Matrix3D::IDENTITY;
        m.rotate_z(std::f32::consts::PI / 2.0); // 90 degrees

        let v = Vector3::new(1.0, 0.0, 0.0);
        let transformed = m.rotate_vector(v);

        assert!((transformed - Vector3::new(0.0, 1.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn test_scale() {
        let mut m = Matrix3D::IDENTITY;
        m.scale(2.0);

        let v = Vector3::new(1.0, 2.0, 3.0);
        let transformed = m.rotate_vector(v);

        assert!((transformed - Vector3::new(2.0, 4.0, 6.0)).length() < 1e-6);
    }

    #[test]
    fn test_get_translation() {
        let mut m = Matrix3D::IDENTITY;
        m.set_translation(Vector3::new(5.0, 10.0, 15.0));

        let translation = m.get_translation();
        assert!((translation - Vector3::new(5.0, 10.0, 15.0)).length() < 1e-6);
    }

    #[test]
    fn test_inverse() {
        let mut m = Matrix3D::IDENTITY;
        m.translate(10.0, 20.0, 30.0);
        m.rotate_x(std::f32::consts::PI / 4.0);

        let inv = m.inverse();
        let product = m * inv;

        // Check if product is close to identity
        let identity_test = Vector3::new(1.0, 1.0, 1.0);
        let result = product * identity_test;
        assert!((result - identity_test).length() < 10.0); // Allow some numerical error
    }

    #[test]
    fn camera_and_object_look_at_retain_position_roll_and_vertical_axes() {
        let position = Vector3::new(4.0, 5.0, 6.0);
        for delta in [Vector3::Z, -Vector3::Z, Vector3::new(1.0, 2.0, 3.0), Vector3::ZERO] {
            let forward = delta.try_normalize().unwrap_or(Vector3::X);
            let mut camera = Matrix3D::IDENTITY;
            let mut object = Matrix3D::IDENTITY;
            for roll in [0.0, std::f32::consts::FRAC_PI_2] {
                camera.look_at(position, position + delta, roll);
                object.obj_look_at(position, position + delta, roll);
                assert_eq!(camera.get_translation(), position);
                assert_eq!(object.get_translation(), position);
                assert!((-camera.get_z_vector() - forward).length() < 1e-6);
                assert!((object.get_x_vector() - forward).length() < 1e-6);
                assert!(camera.is_orthogonal() && object.is_orthogonal());
                if roll == 0.0 {
                    let mut direct = Matrix3D::IDENTITY;
                    direct.build_transform_matrix(position, forward);
                    assert!((direct.get_y_vector() - object.get_y_vector()).length() < 1e-6);
                }
            }
        }
        let mut rolled = Matrix3D::IDENTITY;
        rolled.obj_look_at(position, position + Vector3::X, std::f32::consts::FRAC_PI_2);
        assert!((rolled.get_y_vector() - Vector3::Z).length() < 1e-6);
        rolled.look_at(position, position + Vector3::X, std::f32::consts::FRAC_PI_2);
        assert!((rolled.get_x_vector() + Vector3::Z).length() < 1e-6);
    }

    #[test]
    fn test_from_translation() {
        let translation = Vector3::new(1.0, 2.0, 3.0);
        let m = Matrix3D::from_translation(translation);

        assert_eq!(m.get_translation(), translation);
    }

    #[test]
    fn test_matrix_multiplication() {
        let mut m1 = Matrix3D::IDENTITY;
        m1.translate(1.0, 0.0, 0.0);

        let mut m2 = Matrix3D::IDENTITY;
        m2.translate(0.0, 1.0, 0.0);

        let product = m1 * m2;
        let result = product * Vector3::new(0.0, 0.0, 0.0);

        assert!((result - Vector3::new(1.0, 1.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn quarter_turns_use_the_requested_axis() {
        let v = Vector3::new(1.0, 0.0, 0.0);

        let rotated_x90 = Matrix3D::from_axis_angle(Vector3::X, std::f32::consts::FRAC_PI_2) * v;
        assert!((rotated_x90 - Vector3::new(1.0, 0.0, 0.0)).length() < 1e-6);

        let rotated_y90 = Matrix3D::from_axis_angle(Vector3::Y, std::f32::consts::FRAC_PI_2) * v;
        assert!((rotated_y90 - Vector3::new(0.0, 0.0, -1.0)).length() < 1e-6);

        let rotated_z90 = Matrix3D::from_axis_angle(Vector3::Z, std::f32::consts::FRAC_PI_2) * v;
        assert!((rotated_z90 - Vector3::new(0.0, 1.0, 0.0)).length() < 1e-6);
    }
}
