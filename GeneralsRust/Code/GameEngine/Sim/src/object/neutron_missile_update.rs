//! Authored module data for `NeutronMissileUpdate`.

use crate::object::ini_parse::{parse_duration_frames_raw, parse_real_raw};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::NameKeyType;
use game_engine::common::thing::radius_decal_data::RadiusDecalTemplate;
use generals_game_domain::primitives::{FXListId, Real};

/// INI-configurable module data for `NeutronMissileUpdate`.
#[derive(Debug, Clone)]
pub struct NeutronMissileUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub initial_dist: f32,
    pub max_turn_rate: f32,
    pub forward_damping: f32,
    pub relative_speed: f32,
    pub target_from_directly_above: f32,
    pub ignition_fx: Option<FXListId>,
    pub launch_fx: Option<FXListId>,
    pub special_accel_factor: f32,
    pub special_speed_time: u32,
    pub special_speed_height: f32,
    pub special_jitter_distance: f32,
    pub delivery_decal_radius: f32,
    pub delivery_decal_template: RadiusDecalTemplate,
}

impl Default for NeutronMissileUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            initial_dist: 0.0,
            max_turn_rate: 999.0,
            forward_damping: 0.0,
            relative_speed: 1.0,
            target_from_directly_above: 0.0,
            ignition_fx: None,
            launch_fx: None,
            special_accel_factor: 1.0,
            special_speed_time: 0,
            special_speed_height: 0.0,
            special_jitter_distance: 0.0,
            delivery_decal_radius: 0.0,
            delivery_decal_template: RadiusDecalTemplate::default(),
        }
    }
}

impl_module_data!(NeutronMissileUpdateModuleData);

impl NeutronMissileUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, NEUTRON_MISSILE_UPDATE_FIELDS)
    }
}

fn parse_angular_velocity(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_angular_velocity_real(token)
}

fn parse_fx_list_id(tokens: &[&str]) -> Result<Option<FXListId>, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    if token.eq_ignore_ascii_case("NONE") {
        return Ok(None);
    }
    Ok(Some(NameKeyGenerator::name_to_key(token) as FXListId))
}

const RADIUS_DECAL_TEMPLATE_FIELDS: &[FieldParse<RadiusDecalTemplate>] =
    radius_decal_template_fields!(
        skip_eq: false,
        reject_empty_style: false,
        single_token_ini_parse: false,
    );

fn parse_delivery_decal(
    ini: &mut INI,
    data: &mut NeutronMissileUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(
        &mut data.delivery_decal_template,
        RADIUS_DECAL_TEMPLATE_FIELDS,
    )
}

const NEUTRON_MISSILE_UPDATE_FIELDS: &[FieldParse<NeutronMissileUpdateModuleData>] = &[
    FieldParse {
        token: "DistanceToTravelBeforeTurning",
        parse: |_, data, tokens| {
            data.initial_dist = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "MaxTurnRate",
        parse: |_, data, tokens| {
            data.max_turn_rate = parse_angular_velocity(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ForwardDamping",
        parse: |_, data, tokens| {
            data.forward_damping = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "RelativeSpeed",
        parse: |_, data, tokens| {
            data.relative_speed = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TargetFromDirectlyAbove",
        parse: |_, data, tokens| {
            data.target_from_directly_above = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LaunchFX",
        parse: |_, data, tokens| {
            data.launch_fx = parse_fx_list_id(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialSpeedTime",
        parse: |_, data, tokens| {
            data.special_speed_time = parse_duration_frames_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialSpeedHeight",
        parse: |_, data, tokens| {
            data.special_speed_height = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialAccelFactor",
        parse: |_, data, tokens| {
            data.special_accel_factor = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialJitterDistance",
        parse: |_, data, tokens| {
            data.special_jitter_distance = parse_real_raw(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IgnitionFX",
        parse: |_, data, tokens| {
            data.ignition_fx = parse_fx_list_id(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DeliveryDecal",
        parse: parse_delivery_decal,
    },
    FieldParse {
        token: "DeliveryDecalRadius",
        parse: |_, data, tokens| {
            data.delivery_decal_radius = parse_real_raw(tokens)?;
            Ok(())
        },
    },
];
