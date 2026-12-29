//! Shared Object INI field parsers for authored template metadata.
//!
//! Keep comment-stripping, prefix-scanning, and strict full-string variants
//! separate so each behavior parser retains its exact C++ / legacy boundary.

use super::*;
use crate::assets::BehaviorModuleDefinition;

/// Preserve declaration order for interfaces that select the first provider.
pub(super) fn behaviors<'a>(
    definition: &'a ObjectDefinition,
    class: &'a str,
) -> impl Iterator<Item = &'a BehaviorModuleDefinition> {
    definition
        .behavior_modules
        .iter()
        .filter(move |module| module.class_name.eq_ignore_ascii_case(class))
}

/// A single-provider interface is unavailable if its declaration is ambiguous.
pub(super) fn exactly_one<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// Strip an inline `;` comment and trim surrounding ASCII/Unicode whitespace.
pub(super) fn strip_comment(value: &str) -> &str {
    value.split(';').next().unwrap_or_default().trim()
}

/// Parse an unstripped `yes`/`true`/`1` or `no`/`false`/`0` boolean token.
pub(super) fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// Parse a comment-stripped `yes`/`true`/`1` or `no`/`false`/`0` boolean token.
pub(super) fn parse_stripped_bool(value: &str) -> Option<bool> {
    parse_bool(strip_comment(value))
}

/// Parse a comment-stripped `yes`/`true` or `no`/`false` token (no `1`/`0`).
pub(super) fn parse_yes_no_bool(value: &str) -> Option<bool> {
    match strip_comment(value) {
        value if value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("true") => {
            Some(true)
        }
        value if value.eq_ignore_ascii_case("no") || value.eq_ignore_ascii_case("false") => {
            Some(false)
        }
        _ => None,
    }
}

/// Trim `value` and parse it strictly with `FromStr`.
pub(super) fn parse_trimmed<T: std::str::FromStr>(value: &str) -> Option<T> {
    value.trim().parse::<T>().ok()
}

/// Parse an optional module attribute, preserving `default` when absent and
/// failing closed (`None`) when present but malformed.
pub(super) fn parse_optional_attr<T>(
    module: &BehaviorModuleDefinition,
    key: &str,
    parser: impl FnOnce(&str) -> Option<T>,
    default: T,
) -> Option<T> {
    match module.attribute(key) {
        Some(value) => parser(value),
        None => Some(default),
    }
}

fn leading_ascii_digits(value: &str) -> &str {
    let trimmed = value.trim_start();
    let end = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    &trimmed[..end]
}

fn duration_ms_to_frames(milliseconds: u64) -> Option<u32> {
    let frames = milliseconds.checked_mul(30)?.checked_add(999)? / 1_000;
    u32::try_from(frames).ok()
}

/// C++ `INI::parseUnsignedInt`: consume a leading unsigned decimal prefix.
pub(super) fn parse_unsigned_prefix(value: &str) -> Option<u32> {
    leading_ascii_digits(value).parse::<u32>().ok()
}

/// Comment-stripped variant of [`parse_unsigned_prefix`].
pub(super) fn parse_stripped_unsigned_prefix(value: &str) -> Option<u32> {
    parse_unsigned_prefix(strip_comment(value))
}

/// C++ `INI::parseDurationUnsignedInt`: scan the unsigned numeric prefix as
/// milliseconds, then round up to 30 Hz logic frames.  Do not adopt Rust
/// duration suffix semantics: C++ treats `1s` as one millisecond because
/// `sscanf("%u")` stops at the suffix.
pub(super) fn parse_duration_frames_prefix(value: &str) -> Option<u32> {
    let milliseconds = leading_ascii_digits(value).parse::<u64>().ok()?;
    duration_ms_to_frames(milliseconds)
}

/// Comment-stripped variant of [`parse_duration_frames_prefix`].
pub(super) fn parse_stripped_duration_frames_prefix(value: &str) -> Option<u32> {
    parse_duration_frames_prefix(strip_comment(value))
}

/// Strictly parse milliseconds as `u32`, then round up to 30 Hz logic frames.
pub(super) fn parse_strict_duration_frames(value: &str) -> Option<u32> {
    let milliseconds = value.trim().parse::<u32>().ok()? as u64;
    duration_ms_to_frames(milliseconds)
}

/// Strictly parse a signed integer token and convert non-negative values to `usize`.
pub(super) fn parse_strict_usize(value: &str) -> Option<usize> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .and_then(|value| usize::try_from(value).ok())
}

/// Strictly parse a signed integer token and convert non-negative values to `u32`.
pub(super) fn parse_strict_u32(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .and_then(|value| u32::try_from(value).ok())
}

/// Parse a comment-stripped finite `f32`.
pub(super) fn parse_stripped_real(value: &str) -> Option<f32> {
    strip_comment(value)
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Parse a comment-stripped finite non-negative `f32`.
pub(super) fn parse_stripped_nonnegative_real(value: &str) -> Option<f32> {
    parse_stripped_real(value).filter(|value| *value >= 0.0)
}

/// Parse an unstripped trimmed finite non-negative `f32`.
pub(super) fn parse_strict_nonnegative_real(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

/// Parse a comment-stripped finite `f32`, accepting trailing `'f'` suffixes.
pub(super) fn parse_real_f_suffix(value: &str) -> Option<f32> {
    strip_comment(value)
        .trim_end_matches('f')
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Parse a comment-stripped strictly positive finite `f32`, accepting trailing `'f'`.
pub(super) fn parse_positive_f_suffix(value: &str) -> Option<f32> {
    parse_real_f_suffix(value).filter(|value| *value > 0.0)
}

/// C++ `INI::parsePercentToReal`: accept a bare numeric or one ending in `%`,
/// then divide by 100. Reject NaN/Infinity.
pub(super) fn parse_percent_to_real(value: &str) -> Option<f32> {
    strip_comment(value)
        .trim_end_matches('%')
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| value / 100.0)
}

/// C++ `INI::parseInt` (`sscanf("%d")`): accept a signed integer prefix so
/// `5.0` retains `5`, while rejecting fields that do not start with a digit.
pub(super) fn parse_cxx_int(value: &str) -> Option<i32> {
    let value = strip_comment(value).trim_start();
    let sign_len = usize::from(value.starts_with('+') || value.starts_with('-'));
    let digits_len = value[sign_len..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits_len > 0)
        .then(|| &value[..sign_len + digits_len])
        .and_then(|integer| integer.parse::<i32>().ok())
}

/// Parse C++ `INI::parseCoord3D`'s `X: ... Y: ... Z: ...` spelling without
/// accepting a partial/malformed vector.  Semicolon comments are already
/// retained in the raw value, so stop each numeric scan at the first non-float token.
pub(super) fn parse_coord3(value: &str) -> Option<[f32; 3]> {
    fn axis(value: &str, wanted: u8) -> Option<f32> {
        let bytes = value.as_bytes();
        let mut index = 0usize;
        while index + 1 < bytes.len() {
            if bytes[index].eq_ignore_ascii_case(&wanted) && bytes[index + 1] == b':' {
                let mut start = index + 2;
                while start < bytes.len() && bytes[start].is_ascii_whitespace() {
                    start += 1;
                }
                let end = bytes[start..]
                    .iter()
                    .position(|byte| {
                        !matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E')
                    })
                    .map(|offset| start + offset)
                    .unwrap_or(bytes.len());
                let parsed = value.get(start..end)?.parse::<f32>().ok()?;
                return parsed.is_finite().then_some(parsed);
            }
            index += 1;
        }
        None
    }

    Some([axis(value, b'X')?, axis(value, b'Y')?, axis(value, b'Z')?])
}

/// Split a `KindOf` token list on ASCII whitespace, `,`, or `|`, omitting empties.
pub(super) fn tokenize_kind_of(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(|ch: char| ch.is_ascii_whitespace() || matches!(ch, ',' | '|'))
        .filter(|token| !token.is_empty())
}

/// Return whether `kind_of` contains `wanted` (ASCII case-insensitive).
pub(super) fn has_kind_token(kind_of: &str, wanted: &str) -> bool {
    tokenize_kind_of(kind_of).any(|candidate| candidate.eq_ignore_ascii_case(wanted))
}

/// Split a comment-stripped flag mask on `,` or whitespace into non-empty tokens.
pub(super) fn split_flag_tokens(value: &str) -> Vec<&str> {
    strip_comment(value)
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Trim `value`, returning `None` if empty.
pub(super) fn trimmed_nonempty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Trim `value`, returning `None` if empty or `"NONE"` (ASCII case-insensitive).
pub(super) fn trimmed_non_none(value: &str) -> Option<String> {
    trimmed_nonempty(value).filter(|name| !name.eq_ignore_ascii_case("none"))
}

/// Parse a C++ veterancy level name (`REGULAR` maps to host `Rookie`).
pub(super) fn parse_starting_level(value: &str) -> Option<VeterancyLevel> {
    match value.trim().to_ascii_uppercase().as_str() {
        "REGULAR" | "ROOKIE" => Some(VeterancyLevel::Rookie),
        "VETERAN" => Some(VeterancyLevel::Veteran),
        "ELITE" => Some(VeterancyLevel::Elite),
        "HEROIC" => Some(VeterancyLevel::Heroic),
        _ => None,
    }
}
