//! W3D Mathematical Utilities

use glam::{Mat4, Quat, Vec3, Vec4};

/// W3D Matrix type (compatible with original W3D format)
pub type W3DMatrix = Mat4;

/// W3D Vector type
pub type W3DVector = Vec3;

/// W3D Vector4 type
pub type W3DVector4 = Vec4;

/// W3D Quaternion type
pub type W3DQuaternion = Quat;

/// W3D Transform
pub struct W3DTransform {
    pub translation: W3DVector,
    pub rotation: W3DQuaternion,
    pub scale: W3DVector,
}

impl W3DTransform {
    pub fn identity() -> Self {
        Self {
            translation: W3DVector::ZERO,
            rotation: W3DQuaternion::IDENTITY,
            scale: W3DVector::ONE,
        }
    }

    pub fn to_matrix(&self) -> W3DMatrix {
        W3DMatrix::from_translation(self.translation)
            * W3DMatrix::from_quat(self.rotation)
            * W3DMatrix::from_scale(self.scale)
    }
}
