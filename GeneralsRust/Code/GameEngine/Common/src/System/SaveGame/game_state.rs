// FILE: game_state.rs
// Author: Ported from C++ (Colin Day, September 2002)
// Desc: Game state singleton from which to load and save the game state

use chrono::{Datelike, Local, Timelike};
use std::path::{Path, PathBuf};
use icu_datetime::fieldsets;
use icu_datetime::input::{Date as IcuDate, Time as IcuTime};
use icu_datetime::options::YearStyle;
use icu_datetime::{DateTimeFormatter, NoCalendarFormatter};
use icu_locale::{Locale, locale};


// ------------------------------------------------------------------------------------------------
// Constants
// ------------------------------------------------------------------------------------------------
/// C++ CampaignManager.h:111 `INVALID_MISSION_NUMBER`.
const INVALID_MISSION_NUMBER: i32 = -1;

// ------------------------------------------------------------------------------------------------
// Save/Load Layout Type
// ------------------------------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveLoadLayoutType {
    Invalid = 0,
    SaveAndLoad,
    LoadOnly,
    SaveOnly,
}

// ------------------------------------------------------------------------------------------------
// Save File Type
// ------------------------------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFileType {
    Normal,  // Regular save game at any arbitrary point
    Mission, // Save game in between missions
}

impl Default for SaveFileType {
    fn default() -> Self {
        SaveFileType::Normal
    }
}

fn system_locale() -> Locale {
    sys_locale::get_locale()
        .and_then(|tag| tag.parse().ok())
        .unwrap_or_else(|| locale!("en-US"))
}

fn win32_time_string(string: String) -> String {
    // GetTimeFormatW expands the locale's `tt` marker with an ordinary space in
    // the legacy Windows locale data this game was written against. ICU4X/CLDR
    // uses no-break spaces there on modern data; normalize only those spacing
    // code points while retaining the locale's ordering, symbols, and cycle.
    string.replace(['\u{00a0}', '\u{202f}'], " ")
}

fn format_date_in_locale(
    locale: &Locale,
    year: i32,
    month: u16,
    day: u16,
) -> Option<String> {
    let date = IcuDate::try_new_iso(
        year,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    )
    .ok()?;
    // DATE_SHORTDATE in the Win32 locale data uses a four-digit year. ICU's
    // short skeleton uses two digits for several locales, so request the same
    // short ordering/separators with a full year.
    let fieldset = fieldsets::YMD::short().with_year_style(YearStyle::Full);
    let formatter = DateTimeFormatter::try_new(locale.clone().into(), fieldset).ok()?;
    Some(formatter.format(&date).to_string())
}

fn format_time_in_locale(locale: &Locale, hour: u16, minute: u16) -> Option<String> {
    let time = IcuTime::try_new(
        u8::try_from(hour).ok()?,
        u8::try_from(minute).ok()?,
        0,
        0,
    )
    .ok()?;
    // `T::hm()` is the locale-appropriate hour/minute presentation and, like
    // Win32 TIME_NOSECONDS, never emits seconds.
    let formatter = NoCalendarFormatter::try_new(locale.clone().into(), fieldsets::T::hm()).ok()?;
    Some(win32_time_string(formatter.format(&time).to_string()))
}

/// C++ `getUnicodeDateBuffer` (GameState.cpp:189-219): short date in the
/// system locale. `sys-locale` supplies the platform locale as a BCP-47 tag and
/// ICU4X applies that locale's short-date ordering/separators cross-platform.
pub fn format_system_locale_date(year: i32, month: u16, day: u16) -> String {
    let locale = system_locale();
    format_date_in_locale(&locale, year, month, day)
        .unwrap_or_else(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// C++ `getUnicodeTimeBuffer` (GameState.cpp:221-252): hour/minute time in the
/// system locale, without seconds.
pub fn format_system_locale_time(hour: u16, minute: u16) -> String {
    let locale = system_locale();
    format_time_in_locale(&locale, hour, minute)
        .unwrap_or_else(|| format!("{hour:02}:{minute:02}"))
}

/// C++ save listbox columns (GameState.cpp:1176–1206) use the local calendar.
pub fn format_save_list_date_time(time: std::time::SystemTime) -> (String, String) {
    let local = chrono::DateTime::<Local>::from(time);
    let locale = system_locale();
    let time = format_time_in_locale(&locale, local.hour() as u16, local.minute() as u16)
        .unwrap_or_else(|| format!("{:02}:{:02}", local.hour(), local.minute()));
    let date = format_date_in_locale(
        &locale,
        local.year(),
        local.month() as u16,
        local.day() as u16,
    )
    .unwrap_or_else(|| format!("{:04}-{:02}-{:02}", local.year(), local.month(), local.day()));
    (time, date)
}

/// C++ `UnicodeString::format(TheGameText->fetch("GUI:MissionSave"), label, n)`.
pub fn format_mission_save_description(
    format: &str,
    campaign_label: &str,
    mission_number: i32,
) -> String {
    let mut out = String::with_capacity(format.len() + campaign_label.len() + 8);
    let mut chars = format.chars().peekable();
    let mut used_s = false;
    let mut used_d = false;
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some('s') | Some('S') => {
                chars.next();
                out.push_str(campaign_label);
                used_s = true;
            }
            Some('d') | Some('i') | Some('u') => {
                chars.next();
                out.push_str(&mission_number.to_string());
                used_d = true;
            }
            Some('l') => {
                chars.next();
                if matches!(chars.peek().copied(), Some('s') | Some('S')) {
                    chars.next();
                    out.push_str(campaign_label);
                    used_s = true;
                } else {
                    out.push('%');
                    out.push('l');
                }
            }
            Some(_) | None => out.push('%'),
        }
    }
    if !used_s && !used_d {
        if !campaign_label.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(campaign_label);
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&mission_number.to_string());
    }
    out
}

/// Receiving map identity and save directory. The offline save archive
/// captures and restores subsystem state explicitly on its receiving owners.
pub struct GameState {
    pristine_map_name: String,
    save_directory: PathBuf,
}

impl GameState {
    pub fn new(save_directory: PathBuf) -> Self {
        Self {
            pristine_map_name: String::new(),
            save_directory,
        }
    }

    /// Reset metadata for a fresh initialization. A match reset keeps it.
    pub fn reset_for_init(&mut self, save_directory: PathBuf) {
        *self = Self::new(save_directory);
    }

    /// Remember the pristine map identity for restart.
    pub fn set_pristine_map_name(&mut self, name: String) {
        self.pristine_map_name = name;
    }

    /// Get pristine map name
    pub fn get_pristine_map_name(&self) -> &str {
        &self.pristine_map_name
    }

    /// Get save directory
    pub fn get_save_directory(&self) -> &Path {
        &self.save_directory
    }

    /// Check if path is in save directory
    pub fn is_in_save_directory(&self, path: &Path) -> bool {
        path.starts_with(&self.save_directory)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locale_short_date_time_matches_cpp_examples() {
        let en_us: Locale = "en-US".parse().unwrap();
        assert_eq!(
            format_date_in_locale(&en_us, 2003, 11, 20).as_deref(),
            Some("11/20/2003")
        );
        assert_eq!(
            format_time_in_locale(&en_us, 16, 35).as_deref(),
            Some("4:35 PM")
        );
    }

    #[test]
    fn locale_short_date_time_uses_locale_ordering_and_hour_cycle() {
        let en_gb: Locale = "en-GB".parse().unwrap();
        assert_eq!(
            format_date_in_locale(&en_gb, 2003, 11, 20).as_deref(),
            Some("20/11/2003")
        );
        assert_eq!(
            format_time_in_locale(&en_gb, 16, 35).as_deref(),
            Some("16:35")
        );
    }

    #[test]
    fn mission_save_description_formats_gui_mission_save_like_cpp() {
        // C++ GameState.cpp:616-618 UnicodeString::format(GUI:MissionSave, label, n).
        assert_eq!(
            format_mission_save_description("%s Mission %d", "USA Campaign", 2),
            "USA Campaign Mission 2"
        );
        assert_eq!(
            format_mission_save_description("GUI:AutoSave", "China", 1),
            "GUI:AutoSave China 1"
        );
    }
}
