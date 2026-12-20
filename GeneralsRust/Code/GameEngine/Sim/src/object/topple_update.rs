//! Authored module data for `ToppleUpdate` moved from
//! `GameLogic/src/object/behavior/topple_update.rs`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;
use generals_game_domain::primitives::Real;

/// Authored configuration data for `ToppleUpdate`.
#[derive(Clone, Debug)]
pub struct ToppleUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub topple_fx: Option<AsciiString>,
    pub bounce_fx: Option<AsciiString>,
    pub stump_name: AsciiString,
    pub initial_velocity_percent: Real,
    pub initial_accel_percent: Real,
    pub bounce_velocity_percent: Real,
    pub kill_when_toppled: bool,
    pub kill_when_start_toppled: bool,
    pub kill_stump_when_toppled: bool,
    pub topple_left_or_right_only: bool,
    pub reorient_toppled_rubble: bool,
}

impl Default for ToppleUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            topple_fx: None,
            bounce_fx: None,
            stump_name: AsciiString::new(),
            initial_velocity_percent: 0.2,
            initial_accel_percent: 0.01,
            bounce_velocity_percent: 0.3,
            kill_when_toppled: true,
            kill_when_start_toppled: false,
            kill_stump_when_toppled: false,
            topple_left_or_right_only: false,
            reorient_toppled_rubble: false,
        }
    }
}

impl_module_data!(ToppleUpdateModuleData);

impl ToppleUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, TOPPLE_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::first_non_eq_token as required_value;

pub fn parse_fx_list(data_field: &mut Option<AsciiString>, tokens: &[&str]) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        *data_field = None;
        return Ok(());
    }
    *data_field = get_fx_list_store()
        .find_fx_list(token)
        .map(|definition| definition.name.clone());
    Ok(())
}

fn parse_topple_fx(
    _ini: &mut INI,
    data: &mut ToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.topple_fx, tokens)
}

fn parse_bounce_fx(
    _ini: &mut INI,
    data: &mut ToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_fx_list(&mut data.bounce_fx, tokens)
}

pub fn parse_stump_name(
    _ini: &mut INI,
    data: &mut ToppleUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.stump_name = AsciiString::from(token);
    Ok(())
}

pub fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(crate::object::ini_parse::parse_bool_non_eq(tokens)?);
    Ok(())
}

pub fn parse_percent_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    setter(INI::parse_percent_to_real(token)?);
    Ok(())
}

pub const TOPPLE_UPDATE_FIELDS: &[FieldParse<ToppleUpdateModuleData>] = &[
    FieldParse {
        token: "ToppleFX",
        parse: parse_topple_fx,
    },
    FieldParse {
        token: "BounceFX",
        parse: parse_bounce_fx,
    },
    FieldParse {
        token: "StumpName",
        parse: parse_stump_name,
    },
    FieldParse {
        token: "KillWhenStartToppling",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |value| data.kill_when_start_toppled = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "KillWhenFinishedToppling",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |value| data.kill_when_toppled = value, tokens)
        },
    },
    FieldParse {
        token: "KillStumpWhenToppled",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |value| data.kill_stump_when_toppled = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "ToppleLeftOrRightOnly",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |value| data.topple_left_or_right_only = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "ReorientToppledRubble",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |value| data.reorient_toppled_rubble = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "InitialVelocityPercent",
        parse: |ini, data, tokens| {
            parse_percent_field(
                ini,
                &mut |value| data.initial_velocity_percent = value,
                tokens,
            )
        },
    },
    FieldParse {
        token: "InitialAccelPercent",
        parse: |ini, data, tokens| {
            parse_percent_field(ini, &mut |value| data.initial_accel_percent = value, tokens)
        },
    },
    FieldParse {
        token: "BounceVelocityPercent",
        parse: |ini, data, tokens| {
            parse_percent_field(
                ini,
                &mut |value| data.bounce_velocity_percent = value,
                tokens,
            )
        },
    },
];
