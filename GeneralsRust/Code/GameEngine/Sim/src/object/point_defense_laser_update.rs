//! Authored module data for PointDefenseLaserUpdate.

use crate::kind_of::classic::parse_kind_of_mask;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// Authored targeting/timing parameters for PointDefenseLaserUpdate.
#[derive(Clone, Debug, Default)]
pub struct PointDefenseLaserUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub weapon_template: String,
    pub primary_target_kind_of: u128,
    pub secondary_target_kind_of: u128,
    pub scan_rate: u32,
    pub scan_range: f32,
    pub velocity_factor: f32,
}

impl_module_data!(PointDefenseLaserUpdateModuleData);

impl PointDefenseLaserUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, POINT_DEFENSE_LASER_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

pub const POINT_DEFENSE_LASER_UPDATE_FIELDS: &[FieldParse<PointDefenseLaserUpdateModuleData>] = &[
    FieldParse {
        token: "WeaponTemplate",
        parse: |_ini, data, tokens| {
            data.weapon_template = required_value(tokens)?.to_string();
            Ok(())
        },
    },
    FieldParse {
        token: "PrimaryTargetTypes",
        parse: |_ini, data, tokens| {
            data.primary_target_kind_of = parse_kind_of_mask(tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "SecondaryTargetTypes",
        parse: |_ini, data, tokens| {
            data.secondary_target_kind_of = parse_kind_of_mask(tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRate",
        parse: |_ini, data, tokens| {
            data.scan_rate = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_ini, data, tokens| {
            data.scan_range = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "PredictTargetVelocityFactor",
        parse: |_ini, data, tokens| {
            data.velocity_factor = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
];
