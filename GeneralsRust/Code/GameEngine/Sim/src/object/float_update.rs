//! Authored boat flotation and rocking, from FloatUpdate.cpp.

use generals_game_domain::math::PortableMath as _;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;
use generals_game_domain::primitives::Bool;
use glam::Mat4;
use serde::{Deserialize, Serialize};

/// Module data for FloatUpdate.
#[derive(Clone, Debug, Default)]
pub struct FloatUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub enabled: Bool,
}

impl_module_data!(FloatUpdateModuleData);

impl FloatUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FLOAT_UPDATE_FIELDS)
    }
}

fn parse_enabled(
    _ini: &mut INI,
    data: &mut FloatUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.enabled = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

const FLOAT_UPDATE_FIELDS: &[FieldParse<FloatUpdateModuleData>] = &[FieldParse {
    token: "Enabled",
    parse: parse_enabled,
}];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct FloatUpdateState {
    pub enabled: bool,
    pub yaw: f32,
    pub pitch: f32,
}

impl FloatUpdateState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub fn tick_sway(&mut self, frame: u32) {
        (self.yaw, self.pitch) = sway_angles(frame);
    }
}

/// FloatUpdate.cpp:102–105 computes sway from the current logic frame.
pub fn sway_angles(frame: u32) -> (f32, f32) {
    let angle = frame as f32;
    ((angle * 0.0291).p_sin() * 0.05, (angle * 0.0515).p_sin() * 0.05)
}

/// FloatUpdate.cpp:107–116 preserves the previous instance's Z rotation.
pub fn rocked_instance_z_up(previous: Mat4, yaw: f32, pitch: f32) -> Mat4 {
    let z = previous.x_axis.y.p_atan2(previous.x_axis.x);
    Mat4::from_rotation_z(z) * Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_parser_uses_cpp_ini_token_handling() {
        let mut ini = INI::new();
        let mut data = FloatUpdateModuleData::default();

        parse_enabled(&mut ini, &mut data, &["=", "yes"]).unwrap();

        assert!(data.enabled);
    }

    #[test]
    fn enabled_parser_rejects_missing_value() {
        let mut ini = INI::new();
        let mut data = FloatUpdateModuleData::default();

        let err = parse_enabled(&mut ini, &mut data, &["="]).unwrap_err();

        assert!(matches!(err, INIError::InvalidData));
    }
}
