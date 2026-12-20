//! Authored module data for `SpectreGunshipUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use game_engine::common::thing::radius_decal_data::{RadiusDecalTemplate, SHADOW_NAMES};
use generals_game_domain::primitives::{Real, UnsignedInt};
use std::any::Any;

/// INI-configurable data for `SpectreGunshipUpdate`.
#[derive(Clone, Debug)]
pub struct SpectreGunshipUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_power_template: Option<AsciiString>,
    pub howitzer_weapon_template: Option<String>,
    pub gattling_template_name: AsciiString,
    pub attack_area_decal_template: RadiusDecalTemplate,
    pub targeting_reticle_decal_template: RadiusDecalTemplate,
    pub orbit_frames: UnsignedInt,
    pub howitzer_firing_rate: UnsignedInt,
    pub howitzer_follow_lag: UnsignedInt,
    pub attack_area_radius: Real,
    pub targeting_reticle_radius: Real,
    pub gunship_orbit_radius: Real,
    pub strafing_increment: Real,
    pub orbit_insertion_slope: Real,
    pub random_offset_for_howitzer: Real,
    pub gattling_strafe_fx_particle_system: AsciiString,
}

impl Default for SpectreGunshipUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            special_power_template: None,
            howitzer_weapon_template: None,
            gattling_template_name: AsciiString::new(),
            attack_area_decal_template: RadiusDecalTemplate::default(),
            targeting_reticle_decal_template: RadiusDecalTemplate::default(),
            orbit_frames: 0,
            howitzer_firing_rate: 10,
            howitzer_follow_lag: 0,
            attack_area_radius: 200.0,
            targeting_reticle_radius: 25.0,
            gunship_orbit_radius: 250.0,
            strafing_increment: 20.0,
            orbit_insertion_slope: 0.7,
            random_offset_for_howitzer: 20.0,
            gattling_strafe_fx_particle_system: AsciiString::new(),
        }
    }
}

impl ModuleData for SpectreGunshipUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SpectreGunshipUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPECTRE_GUNSHIP_UPDATE_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn value_tokens<'a>(tokens: &'a [&'a str]) -> impl Iterator<Item = &'a str> + 'a {
    tokens.iter().copied().filter(|token| *token != "=")
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(required_value(tokens)?)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    INI::parse_real(required_value(tokens)?)
}

fn parse_special_power_template(
    ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = required_value(tokens)?;
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        data.special_power_template = definitions
            .find_template(value)
            .map(|definition| AsciiString::from(definition.name.as_str()));
        return Ok(());
    }
    data.special_power_template = Some(AsciiString::from(value));
    Ok(())
}

fn parse_ascii_string_field(
    _ini: &mut INI,
    target: &mut AsciiString,
    tokens: &[&str],
) -> Result<(), INIError> {
    *target = AsciiString::from(required_value(tokens)?);
    Ok(())
}

fn parse_howitzer_firing_rate(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.howitzer_firing_rate = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_orbit_time(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.orbit_frames = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_howitzer_follow_lag(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.howitzer_follow_lag = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_attack_area_radius(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attack_area_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_strafing_increment(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.strafing_increment = parse_real(tokens)?;
    Ok(())
}

fn parse_orbit_insertion_slope(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.orbit_insertion_slope = parse_real(tokens)?;
    Ok(())
}

fn parse_random_offset_for_howitzer(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.random_offset_for_howitzer = parse_real(tokens)?;
    Ok(())
}

fn parse_targeting_reticle_radius(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.targeting_reticle_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_gunship_orbit_radius(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.gunship_orbit_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_howitzer_weapon_template(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.howitzer_weapon_template = None;
        return Ok(());
    }
    data.howitzer_weapon_template = Some(token.to_string());
    Ok(())
}

fn parse_gattling_template_name(
    ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_ascii_string_field(ini, &mut data.gattling_template_name, tokens)
}

fn parse_gattling_strafe_fx_particle_system(
    _ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.gattling_strafe_fx_particle_system = AsciiString::new();
        return Ok(());
    }
    data.gattling_strafe_fx_particle_system = AsciiString::from(token);
    Ok(())
}

fn parse_radius_decal_texture(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.texture_name = AsciiString::from(required_value(tokens)?);
    Ok(())
}

fn parse_radius_decal_style(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<&str> = value_tokens(tokens).collect();
    if values.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.shadow_type = INI::parse_bit_string_32(&values, &SHADOW_NAMES)?;
    Ok(())
}

fn parse_radius_decal_opacity_min(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_opacity = INI::parse_percent_to_real(required_value(tokens)?)?;
    data.opacity = data.min_opacity;
    Ok(())
}

fn parse_radius_decal_opacity_max(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_opacity = INI::parse_percent_to_real(required_value(tokens)?)?;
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

// Local parser retained because `radius_decal_data::parse_radius_decal_color` uses
// `parse_color_int_ordered` and `str::parse::<u32>`, whereas this module accepts
// `INI::parse_unsigned_int` and unordered/partial `R:/G:/B:/A:` tokens.
fn parse_radius_decal_color(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let values: Vec<&str> = value_tokens(tokens).collect();
    if values.is_empty() {
        return Err(INIError::InvalidData);
    }
    if values.len() == 1 {
        if let Ok(value) = INI::parse_unsigned_int(values[0]) {
            data.color = value;
            return Ok(());
        }
    }

    let mut r: u8 = 0;
    let mut g: u8 = 0;
    let mut b: u8 = 0;
    let mut a: u8 = 255;

    for token in values {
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
    data.only_visible_to_owning_player = INI::parse_bool(required_value(tokens)?)?;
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

fn parse_attack_area_decal(
    ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(
        &mut data.attack_area_decal_template,
        RADIUS_DECAL_TEMPLATE_FIELDS,
    )
}

fn parse_targeting_reticle_decal(
    ini: &mut INI,
    data: &mut SpectreGunshipUpdateModuleData,
    _tokens: &[&str],
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(
        &mut data.targeting_reticle_decal_template,
        RADIUS_DECAL_TEMPLATE_FIELDS,
    )
}

const SPECTRE_GUNSHIP_UPDATE_FIELDS: &[FieldParse<SpectreGunshipUpdateModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template,
    },
    FieldParse {
        token: "GattlingTemplateName",
        parse: parse_gattling_template_name,
    },
    FieldParse {
        token: "HowitzerFiringRate",
        parse: parse_howitzer_firing_rate,
    },
    FieldParse {
        token: "OrbitTime",
        parse: parse_orbit_time,
    },
    FieldParse {
        token: "HowitzerFollowLag",
        parse: parse_howitzer_follow_lag,
    },
    FieldParse {
        token: "AttackAreaRadius",
        parse: parse_attack_area_radius,
    },
    FieldParse {
        token: "StrafingIncrement",
        parse: parse_strafing_increment,
    },
    FieldParse {
        token: "OrbitInsertionSlope",
        parse: parse_orbit_insertion_slope,
    },
    FieldParse {
        token: "RandomOffsetForHowitzer",
        parse: parse_random_offset_for_howitzer,
    },
    FieldParse {
        token: "TargetingReticleRadius",
        parse: parse_targeting_reticle_radius,
    },
    FieldParse {
        token: "GunshipOrbitRadius",
        parse: parse_gunship_orbit_radius,
    },
    FieldParse {
        token: "HowitzerWeaponTemplate",
        parse: parse_howitzer_weapon_template,
    },
    FieldParse {
        token: "GattlingStrafeFXParticleSystem",
        parse: parse_gattling_strafe_fx_particle_system,
    },
    FieldParse {
        token: "AttackAreaDecal",
        parse: parse_attack_area_decal,
    },
    FieldParse {
        token: "TargetingReticleDecal",
        parse: parse_targeting_reticle_decal,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectre_module_fields_use_cpp_ini_token_handling() {
        let mut data = SpectreGunshipUpdateModuleData::default();
        let mut ini = INI::new();

        parse_gattling_template_name(&mut ini, &mut data, &["=", "AmericaVehicleComanche"])
            .expect("gattling template");
        parse_howitzer_firing_rate(&mut ini, &mut data, &["=", "1500ms"]).expect("firing rate");
        parse_orbit_time(&mut ini, &mut data, &["=", "1500ms"]).expect("orbit time");
        parse_howitzer_follow_lag(&mut ini, &mut data, &["=", "300"]).expect("follow lag");
        parse_attack_area_radius(&mut ini, &mut data, &["=", "275.5f"]).expect("attack radius");
        parse_gattling_strafe_fx_particle_system(&mut ini, &mut data, &["=", "FX_GattlingStrafe"])
            .expect("particle system");
        parse_howitzer_weapon_template(&mut ini, &mut data, &["=", "SpectreHowitzerWeapon"])
            .expect("howitzer weapon");

        assert_eq!(
            data.gattling_template_name.as_str(),
            "AmericaVehicleComanche"
        );
        assert_eq!(data.howitzer_firing_rate, 45);
        assert_eq!(data.orbit_frames, 45);
        assert_eq!(data.howitzer_follow_lag, 9);
        assert!((data.attack_area_radius - 275.5).abs() < f32::EPSILON);
        assert_eq!(
            data.gattling_strafe_fx_particle_system.as_str(),
            "FX_GattlingStrafe"
        );
        assert_eq!(
            data.howitzer_weapon_template.as_deref(),
            Some("SpectreHowitzerWeapon")
        );

        parse_howitzer_weapon_template(&mut ini, &mut data, &["=", "NONE"])
            .expect("howitzer weapon none");
        assert!(data.howitzer_weapon_template.is_none());
    }

    #[test]
    fn spectre_radius_decal_fields_use_cpp_ini_token_handling() {
        let mut decal = RadiusDecalTemplate::default();
        let mut ini = INI::new();

        parse_radius_decal_texture(&mut ini, &mut decal, &["=", "EXSpectreRadius"])
            .expect("texture");
        parse_radius_decal_opacity_min(&mut ini, &mut decal, &["=", "25%"]).expect("min");
        parse_radius_decal_opacity_max(&mut ini, &mut decal, &["=", "75%"]).expect("max");
        parse_radius_decal_opacity_throb_time(&mut ini, &mut decal, &["=", "1500ms"]).expect("throb");
        parse_radius_decal_color(&mut ini, &mut decal, &["=", "R:1", "G:2", "B:3", "A:4"])
            .expect("color");
        parse_radius_decal_only_visible(&mut ini, &mut decal, &["=", "Yes"]).expect("visible");

        assert_eq!(decal.texture_name.as_str(), "EXSpectreRadius");
        assert!((decal.min_opacity - 0.25).abs() < f32::EPSILON);
        assert!((decal.max_opacity - 0.75).abs() < f32::EPSILON);
        assert_eq!(decal.opacity_throb_time, 45);
        // C++ Color.h:37-40 GameMakeColor(1, 2, 3, 4) = 0xAARRGGBB.
        assert_eq!(decal.color, 0x04010203);
        assert!(decal.only_visible_to_owning_player);
    }

    #[test]
    fn spectre_parser_rejects_missing_values_and_invalid_bool_like_cpp() {
        let mut decal = RadiusDecalTemplate::default();
        let mut ini = INI::new();

        let err = parse_radius_decal_only_visible(&mut ini, &mut decal, &["maybe"])
            .expect_err("invalid bool");
        assert!(matches!(err, INIError::InvalidData));

        let mut data = SpectreGunshipUpdateModuleData::default();
        let err = parse_attack_area_radius(&mut ini, &mut data, &["="]).expect_err("missing real");
        assert!(matches!(err, INIError::InvalidData));
    }
}
