//! Authored module data for EMPUpdate.

use crate::kind_of::classic::parse_kind_of_mask;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Color, Int, Real, UnsignedInt};

const WEAPON_AFFECTS_MASK_NAMES: &[&str] = &[
    "SELF",
    "ALLIES",
    "ENEMIES",
    "NEUTRALS",
    "SUICIDE",
    "NOT_SIMILAR",
    "NOT_AIRBORNE",
];

/// Authored parameters for EMPUpdate.
#[derive(Clone, Debug)]
pub struct EMPUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub life_frames: UnsignedInt,
    pub start_fade_frame: UnsignedInt,
    pub disabled_duration: UnsignedInt,
    pub start_scale: Real,
    pub target_scale_min: Real,
    pub target_scale_max: Real,
    pub start_color: Color,
    pub end_color: Color,
    pub disable_fx_particle_system: Option<AsciiString>,
    pub sparks_per_cubic_foot: Real,
    pub effect_radius: Real,
    pub reject_mask: Int,
    pub victim_kind_of: u128,
    pub victim_kind_of_not: u128,
    pub does_not_affect_my_own_buildings: Bool,
}

impl Default for EMPUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            life_frames: 1,
            start_fade_frame: 0,
            disabled_duration: 0,
            start_scale: 1.0,
            target_scale_min: 1.0,
            target_scale_max: 1.0,
            start_color: Color::white(),
            end_color: Color::black(),
            disable_fx_particle_system: None,
            sparks_per_cubic_foot: 0.001,
            effect_radius: 200.0,
            reject_mask: 0,
            victim_kind_of: 0,
            victim_kind_of_not: 0,
            does_not_affect_my_own_buildings: false,
        }
    }
}

impl ModuleData for EMPUpdateModuleData {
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

impl EMPUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, EMP_UPDATE_FIELDS)
    }
}

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)?);
    Ok(())
}

fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_duration_unsigned_int(value)?);
    Ok(())
}

fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_bool(value)?);
    Ok(())
}

fn parse_start_color(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let filtered: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    let (r, g, b) = INI::parse_rgb_color(&filtered)?;
    data.start_color = Color::rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
    Ok(())
}

fn parse_end_color(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let filtered: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    let (r, g, b) = INI::parse_rgb_color(&filtered)?;
    data.end_color = Color::rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
    Ok(())
}

fn parse_disable_fx_particle_system(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("NONE") {
        data.disable_fx_particle_system = None;
    } else {
        data.disable_fx_particle_system = Some(AsciiString::from(value));
    }
    Ok(())
}

fn parse_reject_mask(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let filtered: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    data.reject_mask = INI::parse_bit_string_32(&filtered, WEAPON_AFFECTS_MASK_NAMES)? as Int;
    Ok(())
}

fn parse_victim_kind_of(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let filtered: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    data.victim_kind_of = parse_kind_of_mask(&filtered);
    Ok(())
}

fn parse_victim_kind_of_not(
    _ini: &mut INI,
    data: &mut EMPUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let filtered: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    data.victim_kind_of_not = parse_kind_of_mask(&filtered);
    Ok(())
}

const EMP_UPDATE_FIELDS: &[FieldParse<EMPUpdateModuleData>] = &[
    FieldParse {
        token: "Lifetime",
        parse: |ini, data, tokens| parse_duration_field(ini, &mut |v| data.life_frames = v, tokens),
    },
    FieldParse {
        token: "StartFadeTime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.start_fade_frame = v, tokens)
        },
    },
    FieldParse {
        token: "StartScale",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.start_scale = v, tokens),
    },
    FieldParse {
        token: "DisabledDuration",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.disabled_duration = v, tokens)
        },
    },
    FieldParse {
        token: "TargetScaleMax",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.target_scale_max = v, tokens)
        },
    },
    FieldParse {
        token: "TargetScaleMin",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.target_scale_min = v, tokens)
        },
    },
    FieldParse {
        token: "StartColor",
        parse: parse_start_color,
    },
    FieldParse {
        token: "EndColor",
        parse: parse_end_color,
    },
    FieldParse {
        token: "DisableFXParticleSystem",
        parse: parse_disable_fx_particle_system,
    },
    FieldParse {
        token: "SparksPerCubicFoot",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.sparks_per_cubic_foot = v, tokens)
        },
    },
    FieldParse {
        token: "EffectRadius",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.effect_radius = v, tokens),
    },
    FieldParse {
        token: "DoesNotAffect",
        parse: parse_reject_mask,
    },
    FieldParse {
        token: "DoesNotAffectMyOwnBuildings",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |v| data.does_not_affect_my_own_buildings = v,
                tokens,
            )
        },
    },
    FieldParse {
        token: "VictimRequiredKindOf",
        parse: parse_victim_kind_of,
    },
    FieldParse {
        token: "VictimForbiddenKindOf",
        parse: parse_victim_kind_of_not,
    },
];
