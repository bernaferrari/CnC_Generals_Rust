//! Static scalar, coordinate, color, flag, and unit-conversion INI token parsers.

use crate::common::game_common;

use super::{INI, INIError, INIResult, LookupListRec};

impl INI {
    /// Parse basic data types
    pub fn parse_unsigned_byte(token: &str) -> INIResult<u8> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < 0 || value > 255 {
            return Err(INIError::InvalidData);
        }
        Ok(value as u8)
    }

    pub fn parse_short(token: &str) -> INIResult<i16> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < -32768 || value > 32767 {
            return Err(INIError::InvalidData);
        }
        Ok(value as i16)
    }

    pub fn parse_unsigned_short(token: &str) -> INIResult<u16> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < 0 || value > 65535 {
            return Err(INIError::InvalidData);
        }
        Ok(value as u16)
    }

    pub fn parse_int(token: &str) -> INIResult<i32> {
        // C++ INI::scanInt uses sscanf("%d"): leading whitespace, optional sign,
        // decimal prefix, stopping at trailing non-digit characters.
        let bytes = token.as_bytes();
        let mut at = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let digits_start = at;
        let mut value = 0i64;
        while let Some(byte @ b'0'..=b'9') = bytes.get(at).copied() {
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(i64::from(byte - b'0')))
                .ok_or(INIError::InvalidData)?;
            at += 1;
        }
        if at == digits_start {
            return Err(INIError::InvalidData);
        }
        let signed = if negative { -value } else { value };
        i32::try_from(signed).map_err(|_| INIError::InvalidData)
    }

    pub fn parse_unsigned_int(token: &str) -> INIResult<u32> {
        // C++ INI::scanUnsignedInt uses sscanf("%u"): decimal conversion,
        // optional sign, and successful numeric prefixes are accepted. Keep
        // overflow/no-conversion failures explicit instead of defaulting.
        let bytes = token.as_bytes();
        let mut at = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let digits_start = at;
        let mut value = 0u32;
        while let Some(byte @ b'0'..=b'9') = bytes.get(at).copied() {
            value = value
                .checked_mul(10)
                .and_then(|value| value.checked_add(u32::from(byte - b'0')))
                .ok_or(INIError::InvalidData)?;
            at += 1;
        }
        if at == digits_start {
            return Err(INIError::InvalidData);
        }
        Ok(if negative {
            value.wrapping_neg()
        } else {
            value
        })
    }

    pub fn parse_real(token: &str) -> INIResult<f32> {
        // C++ INI::scanReal uses sscanf("%f"): leading whitespace, optional sign,
        // decimal significand with optional exponent (or IEEE inf/nan prefix),
        // stopping at trailing junk.
        let bytes = token.as_bytes();
        let start = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let mut at = start;
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let rest = &token[at..];
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("nan") {
            return Ok(if negative { -f32::NAN } else { f32::NAN });
        }
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("inf") {
            return Ok(if negative {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
        let int_start = at;
        while matches!(bytes.get(at), Some(b'0'..=b'9')) {
            at += 1;
        }
        let has_int_digits = at > int_start;
        let mut has_frac_digits = false;
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            let frac_start = at;
            while matches!(bytes.get(at), Some(b'0'..=b'9')) {
                at += 1;
            }
            has_frac_digits = at > frac_start;
        }
        if !has_int_digits && !has_frac_digits {
            return Err(INIError::InvalidData);
        }
        let mut end = at;
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            let mut exp_at = at + 1;
            if matches!(bytes.get(exp_at), Some(b'+' | b'-')) {
                exp_at += 1;
            }
            let exp_digits_start = exp_at;
            while matches!(bytes.get(exp_at), Some(b'0'..=b'9')) {
                exp_at += 1;
            }
            if exp_at > exp_digits_start {
                end = exp_at;
            }
        }
        token[start..end].parse().map_err(|_| INIError::InvalidData)
    }

    pub fn parse_bool(token: &str) -> INIResult<bool> {
        // C++ INI::scanBool (INI.cpp:610-624): only Yes/No (case-insensitive).
        if token.eq_ignore_ascii_case("yes") {
            Ok(true)
        } else if token.eq_ignore_ascii_case("no") {
            Ok(false)
        } else {
            Err(INIError::InvalidData)
        }
    }

    pub fn parse_ascii_string(token: &str) -> INIResult<String> {
        // C++ removes the opening quote even when no closing quote follows.
        let value = token
            .strip_prefix('"')
            .map_or(token, |quoted| quoted.strip_suffix('"').unwrap_or(quoted));
        Ok(value.to_owned())
    }

    pub fn parse_percent_to_real(token: &str) -> INIResult<f32> {
        let value: f32 = token
            .trim_end_matches('%')
            .parse()
            .map_err(|_| INIError::InvalidData)?;
        Ok(value / 100.0)
    }

    /// Parse angle in degrees and convert to radians
    pub fn parse_angle_real(token: &str) -> INIResult<f32> {
        let degrees: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        // C++ rounds RADS_PER_DEGREE before multiplying the authored angle.
        const RADS_PER_DEGREE: f32 = std::f32::consts::PI / 180.0;
        Ok(degrees * RADS_PER_DEGREE)
    }

    /// Parse angular velocity in degrees per second and convert to radians per frame
    pub fn parse_angular_velocity_real(token: &str) -> INIResult<f32> {
        let degrees_per_sec: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        Ok(
            game_common::convert_angular_velocity_in_degrees_per_sec_to_rads_per_frame(
                degrees_per_sec,
            ),
        )
    }

    /// Parse velocity in distance/second and convert to distance/frame.
    pub fn parse_velocity_real(token: &str) -> INIResult<f32> {
        let units_per_sec: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        Ok(Self::convert_velocity_secs_to_frames(units_per_sec))
    }

    // C++ getNextSubToken consumes names in a fixed order and leaves later
    // tokens to the caller. A name and its value may be split across tokens.
    fn ordered_subtokens<'a, const N: usize>(
        tokens: &[&'a str],
        names: [&str; N],
    ) -> INIResult<[&'a str; N]> {
        let mut tokens = tokens.iter().copied();
        let mut values = [""; N];
        for (expected, result) in names.into_iter().zip(&mut values) {
            let token = tokens.next().ok_or(INIError::InvalidData)?;
            let (key, value) = if let Some((left, right)) = token.split_once(':') {
                if right.is_empty() {
                    (left, tokens.next().ok_or(INIError::InvalidData)?)
                } else {
                    (left, right)
                }
            } else {
                (token, tokens.next().ok_or(INIError::InvalidData)?)
            };

            if !key.eq_ignore_ascii_case(expected) {
                return Err(INIError::InvalidData);
            }
            *result = value;
        }
        Ok(values)
    }

    /// Parse a color in R:100 G:114 B:245 format
    pub fn parse_rgb_color(tokens: &[&str]) -> INIResult<(f32, f32, f32)> {
        let values = Self::ordered_subtokens(tokens, ["R", "G", "B"])?;
        let mut colors = [0.0; 3];
        for (value, color) in values.into_iter().zip(&mut colors) {
            let value: i32 = value.parse().map_err(|_| INIError::InvalidData)?;
            if !(0..=255).contains(&value) {
                return Err(INIError::InvalidData);
            }
            *color = value as f32 / 255.0;
        }
        Ok((colors[0], colors[1], colors[2]))
    }

    /// Parse a 3D coordinate in X:400 Y:-214.3 Z:8.6 format
    pub fn parse_coord_3d(tokens: &[&str]) -> INIResult<(f32, f32, f32)> {
        let [x, y, z] = Self::ordered_subtokens(tokens, ["X", "Y", "Z"])?;
        Ok((
            Self::parse_real(x)?,
            Self::parse_real(y)?,
            Self::parse_real(z)?,
        ))
    }

    /// Parse a 2D coordinate in X:400 Y:-214.3 format
    pub fn parse_coord_2d(tokens: &[&str]) -> INIResult<(f32, f32)> {
        let [x, y] = Self::ordered_subtokens(tokens, ["X", "Y"])?;
        Ok((Self::parse_real(x)?, Self::parse_real(y)?))
    }

    /// Parse index list - find token in name list and return index
    pub fn parse_index_list(token: &str, name_list: &[&str]) -> INIResult<usize> {
        name_list
            .iter()
            .position(|&name| name.eq_ignore_ascii_case(token))
            .ok_or(INIError::InvalidData)
    }

    /// Parse lookup list - find token in lookup list and return associated value
    pub fn parse_lookup_list(token: &str, lookup_list: &[LookupListRec]) -> INIResult<i32> {
        lookup_list
            .iter()
            .find(|rec| rec.name.eq_ignore_ascii_case(token))
            .map(|rec| rec.value)
            .ok_or(INIError::InvalidData)
    }

    /// Parse bit string with support for flags
    pub fn parse_bit_string_32(tokens: &[&str], flag_list: &[&str]) -> INIResult<u32> {
        let mut bits = 0u32;
        let mut found_normal = false;
        let mut found_add_or_sub = false;

        for token in tokens {
            if token.eq_ignore_ascii_case("NONE") {
                if found_normal || found_add_or_sub {
                    return Err(INIError::InvalidData);
                }
                bits = 0;
                break;
            }

            if token.starts_with('+') {
                if found_normal {
                    return Err(INIError::InvalidData);
                }
                let bit_index = Self::parse_index_list(&token[1..], flag_list)?;
                bits |= 1 << bit_index;
                found_add_or_sub = true;
            } else if token.starts_with('-') {
                if found_normal {
                    return Err(INIError::InvalidData);
                }
                let bit_index = Self::parse_index_list(&token[1..], flag_list)?;
                bits &= !(1 << bit_index);
                found_add_or_sub = true;
            } else {
                if found_add_or_sub {
                    return Err(INIError::InvalidData);
                }

                if !found_normal {
                    bits = 0;
                }

                let bit_index = Self::parse_index_list(token, flag_list)?;
                bits |= 1 << bit_index;
                found_normal = true;
            }
        }

        Ok(bits)
    }

    /// Convert duration from milliseconds to frames.
    /// C++ GameCommon.h:51 `ConvertDurationFromMsecsToFrames`:
    /// `msec * LOGICFRAMES_PER_MSEC_REAL` with
    /// `LOGICFRAMES_PER_MSEC_REAL = 30.0f / 1000.0f` — a multiply, not a
    /// divide. In f32, `1000 / (1000 / 30)` = 1000 / 33.333332 rounds to
    /// 30.000001 whose ceil is 31; the C++ product `1000 * 0.03f` is
    /// 29.999999 whose ceil is 30 (retail `TimeBetweenDrawableSounds =
    /// 1000` ⇒ 30 frames, exactly 1 s at 30 Hz).
    pub fn convert_duration_msecs_to_frames(msecs: f32) -> f32 {
        msecs * (30.0 / 1000.0)
    }

    /// Convert velocity from units per second to units per frame (assuming 30 FPS)
    pub fn convert_velocity_secs_to_frames(velocity: f32) -> f32 {
        game_common::convert_velocity_in_secs_to_frames(velocity)
    }

    /// Convert acceleration from units per second squared to units per frame squared (assuming 30 FPS)
    pub fn convert_acceleration_secs_to_frames(acceleration: f32) -> f32 {
        game_common::convert_acceleration_in_secs_to_frames(acceleration)
    }

    /// Parse unsigned milliseconds into rounded-up logic frames.
    /// Matches C++ `INI::parseDurationUnsignedInt` (`INI.cpp:1693-1697`):
    /// `scanUnsignedInt(token)` followed by `ceilf(ConvertDurationFromMsecsToFrames((Real)val))`.
    pub fn parse_duration_unsigned_int(token: &str) -> INIResult<u32> {
        let msecs = Self::parse_unsigned_int(token)? as f32;
        let frames = Self::convert_duration_msecs_to_frames(msecs);
        Ok(frames.ceil().max(0.0) as u32)
    }

    /// Parse milliseconds into logic frames (real).
    /// Matches C++ `INI::parseDurationReal` (`INI.cpp:1685-1689`):
    /// `scanReal(token)` followed by `ConvertDurationFromMsecsToFrames(val)`.
    pub fn parse_duration_real(token: &str) -> INIResult<f32> {
        let msecs = Self::parse_real(token)?;
        Ok(Self::convert_duration_msecs_to_frames(msecs))
    }

    /// Translate a label key to its localized string.
    ///
    /// This is a helper function that performs the actual translation lookup.
    pub fn translate_label(label: &str) -> INIResult<String> {
        // Try to get the translated string using the Language system
        // The Language::get_localized_string function returns the key itself if no translation found
        let translated = crate::common::language::Language::get_localized_string(label);

        if translated.is_empty() {
            // In C++, an empty translation throws INI_INVALID_DATA
            // However, for flexibility, we return the key itself
            if label.is_empty() {
                return Err(INIError::InvalidData);
            }
            return Ok(label.to_string());
        }

        Ok(translated)
    }
}
