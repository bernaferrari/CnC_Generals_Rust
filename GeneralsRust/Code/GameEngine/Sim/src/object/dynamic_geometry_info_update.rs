//! Authored module data for DynamicGeometryInfoUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// INI-configurable data for DynamicGeometryInfoUpdate.
#[derive(Clone, Debug)]
pub struct DynamicGeometryInfoUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Delay before starting transition (frames)
    pub initial_delay: u32,
    /// Initial geometry dimensions
    pub initial_height: f32,
    pub initial_major_radius: f32,
    pub initial_minor_radius: f32,
    /// Final geometry dimensions
    pub final_height: f32,
    pub final_major_radius: f32,
    pub final_minor_radius: f32,
    /// Transition time in frames
    pub transition_time: u32,
    /// Whether to reverse direction at end of transition
    pub reverse_at_transition_time: bool,
}

impl Default for DynamicGeometryInfoUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            initial_delay: 0,
            initial_height: 0.0,
            initial_major_radius: 0.0,
            initial_minor_radius: 0.0,
            final_height: 0.0,
            final_major_radius: 0.0,
            final_minor_radius: 0.0,
            transition_time: 1,
            reverse_at_transition_time: false,
        }
    }
}

impl_module_data!(DynamicGeometryInfoUpdateModuleData);

impl DynamicGeometryInfoUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

pub const DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS: &[FieldParse<
    DynamicGeometryInfoUpdateModuleData,
>] = &[
    FieldParse {
        token: "InitialDelay",
        parse: |_, data, tokens| {
            data.initial_delay = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialHeight",
        parse: |_, data, tokens| {
            data.initial_height = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialMajorRadius",
        parse: |_, data, tokens| {
            data.initial_major_radius = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitialMinorRadius",
        parse: |_, data, tokens| {
            data.initial_minor_radius = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FinalHeight",
        parse: |_, data, tokens| {
            data.final_height = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FinalMajorRadius",
        parse: |_, data, tokens| {
            data.final_major_radius = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FinalMinorRadius",
        parse: |_, data, tokens| {
            data.final_minor_radius = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TransitionTime",
        parse: |_, data, tokens| {
            data.transition_time = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ReverseAtTransitionTime",
        parse: |_, data, tokens| {
            data.reverse_at_transition_time = INI::parse_bool(required_value(tokens)?)?;
            Ok(())
        },
    },
];
