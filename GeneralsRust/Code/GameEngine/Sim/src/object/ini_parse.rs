//! Shared module-data boilerplate macro and INI scalar token helpers.

use crate::weapon::WeaponSlotType;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::radius_decal_data::{RadiusDecalTemplate, SHADOW_NAMES};

/// Implements `ModuleData` for types with either a direct `module_tag_name_key`
/// field, a delegating `base` field, or an AI subclass wrapping `AIUpdateModuleData`.
macro_rules! impl_module_data {
    ($ty:ty) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                self.module_tag_name_key = key;
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                self.module_tag_name_key
            }
        }
    };
    ($ty:ty, base: $field:ident) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                game_engine::common::thing::module::ModuleData::set_module_tag_name_key(
                    &mut self.$field,
                    key,
                );
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                game_engine::common::thing::module::ModuleData::get_module_tag_name_key(
                    &self.$field,
                )
            }
        }
    };
    ($ty:ty, ai: $base:ident) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                self.module_tag_name_key = key;
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                self.module_tag_name_key
            }

            fn is_ai_module_data(&self) -> bool {
                true
            }

            fn ai_update_data(
                &self,
            ) -> Option<&game_engine::common::thing::ai_update_data::AIUpdateModuleData> {
                Some(&self.$base)
            }

            fn ai_update_data_mut(
                &mut self,
            ) -> Option<&mut game_engine::common::thing::ai_update_data::AIUpdateModuleData> {
                Some(&mut self.$base)
            }
        }
    };
}

/// Returns the first token that is not `"="`, skipping any number of `"="` tokens.
#[inline]
pub(crate) fn first_non_eq_token<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

/// Returns the value after at most one leading `"="` token.
#[inline]
pub(crate) fn value_after_optional_eq<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

/// Returns the first token verbatim without skipping `"="`.
#[inline]
pub(crate) fn first_raw_token<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    tokens.first().copied().ok_or(INIError::InvalidData)
}

/// Parses a duration in logic frames from the first non-`"="` token via `INI::parse_duration_unsigned_int`.
#[inline]
pub(crate) fn parse_duration_frames_non_eq(tokens: &[&str]) -> Result<u32, INIError> {
    INI::parse_duration_unsigned_int(first_non_eq_token(tokens)?)
}

/// Parses a duration in logic frames from the first raw token via `INI::parse_duration_unsigned_int`.
#[inline]
pub(crate) fn parse_duration_frames_raw(tokens: &[&str]) -> Result<u32, INIError> {
    INI::parse_duration_unsigned_int(first_raw_token(tokens)?)
}

/// Parses a bool from the first non-`"="` token via `INI::parse_bool`.
#[inline]
pub(crate) fn parse_bool_non_eq(tokens: &[&str]) -> Result<bool, INIError> {
    INI::parse_bool(first_non_eq_token(tokens)?)
}

/// Parses a real from the first non-`"="` token via `INI::parse_real`.
#[inline]
pub(crate) fn parse_real_non_eq(tokens: &[&str]) -> Result<f32, INIError> {
    INI::parse_real(first_non_eq_token(tokens)?)
}

/// Parses a real from the first raw token via `INI::parse_real`.
#[inline]
pub(crate) fn parse_real_raw(tokens: &[&str]) -> Result<f32, INIError> {
    INI::parse_real(first_raw_token(tokens)?)
}

/// Parses a signed int from the first non-`"="` token via `INI::parse_int`.
#[inline]
pub(crate) fn parse_int_non_eq(tokens: &[&str]) -> Result<i32, INIError> {
    INI::parse_int(first_non_eq_token(tokens)?)
}

/// Parses a weapon slot token (`PRIMARY[_WEAPON]`, `SECONDARY[_WEAPON]`, `TERTIARY[_WEAPON]`).
pub(crate) fn parse_weapon_slot_str(token: &str) -> Result<WeaponSlotType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "PRIMARY" | "PRIMARY_WEAPON" => Ok(WeaponSlotType::Primary),
        "SECONDARY" | "SECONDARY_WEAPON" => Ok(WeaponSlotType::Secondary),
        "TERTIARY" | "TERTIARY_WEAPON" => Ok(WeaponSlotType::Tertiary),
        _ => Err(INIError::InvalidData),
    }
}

/// Resolves a `SpecialPowerTemplate` token against `ini.receiving_special_power_definitions()`,
/// falling back to `value` verbatim (or `None` when `map_none` is true and `value` is `"none"`).
pub(crate) fn resolve_special_power_template_name<'a>(
    ini: &'a INI,
    value: &'a str,
    map_none: bool,
) -> Option<&'a str> {
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        return definitions
            .find_template(value)
            .map(|definition| definition.name.as_str());
    }
    if map_none && value.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(value)
    }
}

#[inline]
fn radius_decal_token<'a, const SKIP_EQ: bool>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    if SKIP_EQ {
        first_non_eq_token(tokens)
    } else {
        first_raw_token(tokens)
    }
}

pub(crate) fn parse_radius_decal_texture<const SKIP_EQ: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.texture_name = AsciiString::from(radius_decal_token::<SKIP_EQ>(tokens)?);
    Ok(())
}

pub(crate) fn parse_radius_decal_style<const SKIP_EQ: bool, const REJECT_EMPTY: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    if SKIP_EQ {
        let values: Vec<&str> = tokens.iter().copied().filter(|token| *token != "=").collect();
        if REJECT_EMPTY && values.is_empty() {
            return Err(INIError::InvalidData);
        }
        data.shadow_type = INI::parse_bit_string_32(&values, &SHADOW_NAMES)?;
    } else {
        if REJECT_EMPTY && tokens.is_empty() {
            return Err(INIError::InvalidData);
        }
        data.shadow_type = INI::parse_bit_string_32(tokens, &SHADOW_NAMES)?;
    }
    Ok(())
}

pub(crate) fn parse_radius_decal_opacity_min<const SKIP_EQ: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_opacity = INI::parse_percent_to_real(radius_decal_token::<SKIP_EQ>(tokens)?)?;
    data.opacity = data.min_opacity;
    Ok(())
}

pub(crate) fn parse_radius_decal_opacity_max<const SKIP_EQ: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_opacity = INI::parse_percent_to_real(radius_decal_token::<SKIP_EQ>(tokens)?)?;
    data.opacity = data.max_opacity;
    Ok(())
}

pub(crate) fn parse_radius_decal_opacity_throb_time<const SKIP_EQ: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.opacity_throb_time =
        INI::parse_duration_unsigned_int(radius_decal_token::<SKIP_EQ>(tokens)?)?;
    Ok(())
}

pub(crate) fn parse_radius_decal_color_kv<
    const SKIP_EQ: bool,
    const SINGLE_TOKEN_INI_PARSE: bool,
>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    let owned;
    let values: &[&str] = if SKIP_EQ {
        owned = tokens
            .iter()
            .copied()
            .filter(|token| *token != "=")
            .collect::<Vec<_>>();
        owned.as_slice()
    } else {
        tokens
    };
    if values.is_empty() {
        return Err(INIError::InvalidData);
    }
    if values.len() == 1 {
        let single = if SINGLE_TOKEN_INI_PARSE {
            INI::parse_unsigned_int(values[0]).ok()
        } else {
            values[0].parse::<u32>().ok()
        };
        if let Some(value) = single {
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

pub(crate) fn parse_radius_decal_only_visible<const SKIP_EQ: bool>(
    _ini: &mut INI,
    data: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.only_visible_to_owning_player = INI::parse_bool(radius_decal_token::<SKIP_EQ>(tokens)?)?;
    Ok(())
}

/// Builds a `FieldParse<RadiusDecalTemplate>` table with explicit `"="`, empty-style,
/// and single-token color integer handling matching each caller's INI semantics.
macro_rules! radius_decal_template_fields {
    (
        skip_eq: $skip_eq:tt,
        reject_empty_style: $reject_empty_style:tt,
        single_token_ini_parse: $single_token_ini_parse:tt $(,)?
    ) => {
        &[
            game_engine::common::ini::FieldParse {
                token: "Texture",
                parse: $crate::object::ini_parse::parse_radius_decal_texture::<$skip_eq>,
            },
            game_engine::common::ini::FieldParse {
                token: "Style",
                parse: $crate::object::ini_parse::parse_radius_decal_style::<
                    $skip_eq,
                    $reject_empty_style,
                >,
            },
            game_engine::common::ini::FieldParse {
                token: "OpacityMin",
                parse: $crate::object::ini_parse::parse_radius_decal_opacity_min::<$skip_eq>,
            },
            game_engine::common::ini::FieldParse {
                token: "OpacityMax",
                parse: $crate::object::ini_parse::parse_radius_decal_opacity_max::<$skip_eq>,
            },
            game_engine::common::ini::FieldParse {
                token: "OpacityThrobTime",
                parse: $crate::object::ini_parse::parse_radius_decal_opacity_throb_time::<$skip_eq>,
            },
            game_engine::common::ini::FieldParse {
                token: "Color",
                parse: $crate::object::ini_parse::parse_radius_decal_color_kv::<
                    $skip_eq,
                    $single_token_ini_parse,
                >,
            },
            game_engine::common::ini::FieldParse {
                token: "OnlyVisibleToOwningPlayer",
                parse: $crate::object::ini_parse::parse_radius_decal_only_visible::<$skip_eq>,
            },
        ]
    };
}
