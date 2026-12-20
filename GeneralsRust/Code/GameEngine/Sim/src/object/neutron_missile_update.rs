//! Authored module data for `NeutronMissileUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use game_engine::common::thing::radius_decal_data::{RadiusDecalTemplate, SHADOW_NAMES};
use generals_game_domain::primitives::{FXListId, Real, UnsignedInt};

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

impl ModuleData for NeutronMissileUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl NeutronMissileUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, NEUTRON_MISSILE_UPDATE_FIELDS)
    }
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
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

fn parse_radius_decal_texture(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.texture_name = AsciiString::from(*token);
    Ok(())
}

fn parse_radius_decal_style(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.shadow_type = INI::parse_bit_string_32(tokens, &SHADOW_NAMES)?;
    Ok(())
}

fn parse_radius_decal_opacity_min(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.min_opacity = INI::parse_percent_to_real(token)?;
    data.opacity = data.min_opacity;
    Ok(())
}

fn parse_radius_decal_opacity_max(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.max_opacity = INI::parse_percent_to_real(token)?;
    data.opacity = data.max_opacity;
    Ok(())
}

fn parse_radius_decal_opacity_throb_time(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.opacity_throb_time = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_radius_decal_color(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    if tokens.len() == 1 {
        if let Ok(value) = tokens[0].parse::<u32>() {
            data.color = value;
            return Ok(());
        }
    }

    let mut r: u8 = 0;
    let mut g: u8 = 0;
    let mut b: u8 = 0;
    let mut a: u8 = 255;

    for token in tokens {
        let (key, value) = match token.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => ("", token.trim()),
        };
        let parsed = value.parse::<u8>().map_err(|_| INIError::InvalidData)?;
        match key.to_ascii_uppercase().as_str() {
            "R" => r = parsed,
            "G" => g = parsed,
            "B" => b = parsed,
            "A" => a = parsed,
            _ => {}
        }
    }

    data.color = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    Ok(())
}

fn parse_radius_decal_only_visible(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.only_visible_to_owning_player = INI::parse_bool(token)?;
    Ok(())
}

const RADIUS_DECAL_TEMPLATE_FIELDS: &[FieldParse<RadiusDecalTemplate>] = &[
    FieldParse {
        token: "Texture",
        parse: parse_radius_decal_texture,
    },
    FieldParse {
        token: "Style",
        parse: parse_radius_decal_style,
    },
    FieldParse {
        token: "OpacityMin",
        parse: parse_radius_decal_opacity_min,
    },
    FieldParse {
        token: "OpacityMax",
        parse: parse_radius_decal_opacity_max,
    },
    FieldParse {
        token: "OpacityThrobTime",
        parse: parse_radius_decal_opacity_throb_time,
    },
    FieldParse {
        token: "Color",
        parse: parse_radius_decal_color,
    },
    FieldParse {
        token: "OnlyVisibleToOwningPlayer",
        parse: parse_radius_decal_only_visible,
    },
];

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
            data.initial_dist = parse_real(tokens)?;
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
            data.forward_damping = parse_real(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "RelativeSpeed",
        parse: |_, data, tokens| {
            data.relative_speed = parse_real(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TargetFromDirectlyAbove",
        parse: |_, data, tokens| {
            data.target_from_directly_above = parse_real(tokens)?;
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
            data.special_speed_time = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialSpeedHeight",
        parse: |_, data, tokens| {
            data.special_speed_height = parse_real(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialAccelFactor",
        parse: |_, data, tokens| {
            data.special_accel_factor = parse_real(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SpecialJitterDistance",
        parse: |_, data, tokens| {
            data.special_jitter_distance = parse_real(tokens)?;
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
            data.delivery_decal_radius = parse_real(tokens)?;
            Ok(())
        },
    },
];
