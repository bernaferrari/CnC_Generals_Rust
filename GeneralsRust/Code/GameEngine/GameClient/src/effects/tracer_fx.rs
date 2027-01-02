//! C++ `TracerFXNugget` placement and lifetime (FXList.cpp:137).

use glam::{Mat4, Vec3, Vec4};

/// C++ `REAL_TO_INT_CEIL(frames * m_decayAt)` with
/// `frames = (dist >= 0 && speed >= 0) ? dist/speed : 1`.
pub fn tracer_expiration_frames(dist_minus_length: f32, speed: f32, decay_at: f32) -> u32 {
    let frames = if dist_minus_length >= 0.0 && speed >= 0.0 {
        dist_minus_length / speed
    } else {
        1.0
    };
    game_engine::base_type::real_to_int_ceil(frames * decay_at) as u32
}

/// C++ `Matrix3D::buildTransformMatrix(pos, unitDir)`:
/// X axis points along `dir` (must be unitized).
pub fn build_tracer_transform(pos: [f32; 3], dir: [f32; 3]) -> Mat4 {
    let len2 = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
    let sinp = dir[2];
    let cosp = len2;
    let (siny, cosy) = if len2 != 0.0 {
        (dir[1] / len2, dir[0] / len2)
    } else {
        (0.0, 1.0)
    };

    let translate = Mat4::from_translation(Vec3::new(pos[0], pos[1], pos[2]));
    // WWMath post-multiply Rotate_Z(siny, cosy) then Rotate_Y(-sinp, cosp).
    let rotate_z = Mat4::from_cols(
        Vec4::new(cosy, siny, 0.0, 0.0),
        Vec4::new(-siny, cosy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    );
    let s = -sinp;
    let c = cosp;
    let rotate_y = Mat4::from_cols(
        Vec4::new(c, 0.0, -s, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(s, 0.0, c, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    );
    translate * rotate_z * rotate_y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracer_expiration_preserves_cpp_signed_and_zero_speed_arithmetic() {
        assert_eq!(tracer_expiration_frames(30.0, 10.0, 1.0), 4);
        assert_eq!(tracer_expiration_frames(30.0, -10.0, 1.0), 2);
        assert_eq!(tracer_expiration_frames(-1.0, 0.0, 1.0), 2);
        assert_eq!(tracer_expiration_frames(30.0, 0.0, 1.0), i32::MIN as u32);
        assert_eq!(tracer_expiration_frames(0.0, 0.0, 1.0), i32::MIN as u32);
        assert_eq!(tracer_expiration_frames(30.0, 10.0, -1.0), (-3_i32) as u32);
    }
}
