//! Host bridge for FloatUpdate's drawable matrix and counters.

use serde::{Deserialize, Serialize};

/// Translate the receiving Y-up matrix to FloatUpdate's Z-up convention.
pub(crate) fn rebuild_receiving_instance(previous: glam::Mat4, yaw: f32, pitch: f32) -> glam::Mat4 {
    let basis = glam::Mat4::from_cols(glam::Vec4::X, glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::W);
    basis
        * generals_sim::object::float_update::rocked_instance_z_up(
            basis * previous * basis,
            yaw,
            pitch,
        )
        * basis
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostFloatUpdateRegistry {
    pub installed: u32,
    pub sway_ticks: u32,
    pub snaps: u32,
}

impl HostFloatUpdateRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_install(&mut self) {
        self.installed = self.installed.saturating_add(1);
    }
    pub fn record_sway(&mut self) {
        self.sway_ticks = self.sway_ticks.saturating_add(1);
    }
    pub fn record_snap(&mut self) {
        self.snaps = self.snaps.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_float_retains_prior_instance_z_rotation_not_object_heading() {
        let basis =
            glam::Mat4::from_cols(glam::Vec4::X, glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::W);
        let cpp = glam::Mat4::from_rotation_z(0.37) * glam::Mat4::from_rotation_y(0.2);
        let result = rebuild_receiving_instance(basis * cpp * basis, 0.12, -0.08);
        let expected = basis
            * (glam::Mat4::from_rotation_z(0.37)
                * glam::Mat4::from_rotation_y(0.12)
                * glam::Mat4::from_rotation_x(-0.08))
            * basis;
        assert!(
            result
                .to_cols_array()
                .iter()
                .zip(expected.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
    }
}
