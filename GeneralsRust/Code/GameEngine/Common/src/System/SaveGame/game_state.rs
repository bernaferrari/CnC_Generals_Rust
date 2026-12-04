// FILE: game_state.rs
// Author: Ported from C++ (Colin Day, September 2002)
// Desc: Game state singleton from which to load and save the game state

use chrono::{Datelike, Local, Timelike};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------------------------------------
// Constants
// ------------------------------------------------------------------------------------------------
const PORTABLE_SAVE: &str = "Save\\";
const PORTABLE_MAPS: &str = "Maps\\";
const PORTABLE_USER_MAPS: &str = "UserData\\Maps\\";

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

// ------------------------------------------------------------------------------------------------
// Save Date Structure
// ------------------------------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, Default)]
pub struct SaveDate {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub day_of_week: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

impl SaveDate {
    /// C++ `GetLocalTime` calendar (`GameState.cpp:1562-1582`).
    /// `day_of_week` matches `SYSTEMTIME.wDayOfWeek` (Sunday = 0).
    pub fn from_local_time(time: std::time::SystemTime) -> Self {
        let local = chrono::DateTime::<Local>::from(time);
        Self {
            year: local.year() as u16,
            month: local.month() as u16,
            day: local.day() as u16,
            day_of_week: local.weekday().num_days_from_sunday() as u16,
            hour: local.hour() as u16,
            minute: local.minute() as u16,
            second: local.second() as u16,
            milliseconds: local.timestamp_subsec_millis() as u16,
        }
    }

    pub fn now_local() -> Self {
        Self::from_local_time(std::time::SystemTime::now())
    }

    /// `GameState::xfer` order: year, month, day, dayOfWeek, hour, minute, second, milliseconds.
    pub fn to_xfer_fields(self) -> [u16; 8] {
        [
            self.year,
            self.month,
            self.day,
            self.day_of_week,
            self.hour,
            self.minute,
            self.second,
            self.milliseconds,
        ]
    }

    /// Check if this date is newer than another
    pub fn is_newer_than(&self, other: &SaveDate) -> bool {
        // Year
        if self.year > other.year {
            return true;
        } else if self.year < other.year {
            return false;
        }

        // Month
        if self.month > other.month {
            return true;
        } else if self.month < other.month {
            return false;
        }

        // Day
        if self.day > other.day {
            return true;
        } else if self.day < other.day {
            return false;
        }

        // Hour
        if self.hour > other.hour {
            return true;
        } else if self.hour < other.hour {
            return false;
        }

        // Minute
        if self.minute > other.minute {
            return true;
        } else if self.minute < other.minute {
            return false;
        }

        // Second
        if self.second > other.second {
            return true;
        } else if self.second < other.second {
            return false;
        }

        // Millisecond
        self.milliseconds > other.milliseconds
    }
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

// ------------------------------------------------------------------------------------------------
// Save Game Info
// ------------------------------------------------------------------------------------------------
#[derive(Debug, Clone, Default)]
pub struct SaveGameInfo {
    pub save_game_map_name: String,   // Map name of the "scratch pad" map
    pub pristine_map_name: String,    // Pristine map in the map directory
    pub map_label: String,            // Pretty name of this level
    pub date: SaveDate,               // Date of file save
    pub campaign_side: String,        // Which campaign side we're playing
    pub mission_number: i32,          // Mission number in campaign
    pub description: String,          // User description for save game file
    pub save_file_type: SaveFileType, // Type of save file
    pub mission_map_name: String,     // Used for mission saves
}

// ------------------------------------------------------------------------------------------------
// Save Code (return codes)
// ------------------------------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveCode {
    Invalid = -1,
    Ok,
    NoFileAvailable,
    FileNotFound,
    UnableToOpenFile,
    InvalidXfer,
    UnknownBlock,
    InvalidData,
    Error,
}

/// Application save metadata and path resolution. The offline save archive
/// captures and restores subsystem state explicitly on its receiving owners.
pub struct GameState {
    game_info: SaveGameInfo,
    save_directory: PathBuf,
}

impl GameState {
    pub fn new(save_directory: PathBuf) -> Self {
        Self {
            game_info: SaveGameInfo::default(),
            save_directory,
        }
    }

    /// Reset metadata for a fresh initialization. A match reset keeps it.
    pub fn reset_for_init(&mut self, save_directory: PathBuf) {
        *self = Self::new(save_directory);
    }

    /// Get the active save metadata.
    pub fn get_save_game_info(&self) -> &SaveGameInfo {
        &self.game_info
    }

    /// Get mutable save game info
    pub fn get_save_game_info_mut(&mut self) -> &mut SaveGameInfo {
        &mut self.game_info
    }

    /// Check if currently in load game
    pub fn set_pristine_map_name(&mut self, name: String) {
        self.game_info.pristine_map_name = name;
    }

    /// Get pristine map name
    pub fn get_pristine_map_name(&self) -> &str {
        &self.game_info.pristine_map_name
    }

    /// Get save directory
    pub fn get_save_directory(&self) -> &Path {
        &self.save_directory
    }

    /// Get file path in save directory
    pub fn get_file_path_in_save_directory(&self, leaf: &str) -> PathBuf {
        let mut path = self.save_directory.clone();
        path.push(leaf);
        path
    }

    /// Check if path is in save directory
    pub fn is_in_save_directory(&self, path: &Path) -> bool {
        path.starts_with(&self.save_directory)
    }

    /// Get map leaf name (filename without path)
    pub fn get_map_leaf_name(&self, path: &str) -> String {
        let trimmed = path.trim_end_matches(['\\', '/']);
        let mut last_slash = trimmed.rfind('\\');
        let last_fwd = trimmed.rfind('/');
        if last_slash.is_none() || last_fwd > last_slash {
            last_slash = last_fwd;
        }
        if let Some(pos) = last_slash {
            trimmed[pos + 1..].to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn starts_with_no_case(haystack: &str, prefix: &str) -> bool {
        // C++ AsciiString::startsWithNoCase (GameState.cpp:851, 881).
        haystack.len() >= prefix.len()
            && haystack.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    }

    fn normalize_portable_path(path: &str) -> String {
        path.replace('/', "\\")
    }

    /// C++ `getMapLeafAndDirName` (GameState.cpp:800-826): last two `\` components.
    fn get_map_leaf_and_dir_name(path: &str) -> String {
        let trimmed = path.trim_end_matches('\\');
        if let Some(last) = trimmed.rfind('\\') {
            if last > 0 {
                if let Some(prev) = trimmed[..last].rfind('\\') {
                    return trimmed[prev + 1..].to_string();
                }
            }
            return trimmed.to_string();
        }
        trimmed.to_string()
    }

    /// Directory-boundary match for `dir` (`maps` / `userdata\maps`).
    /// Returns the byte index after `dir\` when `dir` is a path component.
    fn dir_prefix_index(normalized_lower: &str, dir_lower: &str) -> Option<usize> {
        let dir = dir_lower.trim_end_matches('\\');
        if normalized_lower == dir {
            return Some(normalized_lower.len());
        }
        if normalized_lower.starts_with(dir)
            && normalized_lower.as_bytes().get(dir.len()) == Some(&b'\\')
        {
            return Some(dir.len() + 1);
        }
        let pat = format!("\\{dir}\\");
        if let Some(idx) = normalized_lower.find(&pat) {
            return Some(idx + pat.len());
        }
        let suffix = format!("\\{dir}");
        if normalized_lower.ends_with(&suffix) {
            return Some(normalized_lower.len());
        }
        None
    }

    /// Convert real map path to portable map path
    pub fn real_map_path_to_portable_map_path(&self, path: &str) -> String {
        // C++ GameState.cpp:848-875 ordered PREFIX checks: save dir, Maps,
        // UserData\Maps, else passthrough. Pre-fix used find("maps\\") so
        // UserData\Maps was stolen by the official Maps branch.
        let normalized = Self::normalize_portable_path(path);
        let lower = normalized.to_lowercase();
        let save_dir =
            Self::normalize_portable_path(&self.save_directory.to_string_lossy()).to_lowercase();
        let save_dir = save_dir.trim_end_matches('\\').to_string();

        if !save_dir.is_empty()
            && (lower == save_dir || lower.starts_with(&format!("{save_dir}\\")))
        {
            let mut out = String::from(PORTABLE_SAVE);
            out.push_str(&self.get_map_leaf_name(&normalized));
            return out.to_lowercase();
        }

        // User maps before official maps so `\maps\` inside UserData\Maps
        // cannot win. C++ PREFIX on getUserMapDir() vs getMapDir() is
        // unambiguous; we approximate with directory-boundary names.
        if Self::dir_prefix_index(&lower, "userdata\\maps").is_some() {
            let mut out = String::from(PORTABLE_USER_MAPS);
            out.push_str(&Self::get_map_leaf_and_dir_name(&normalized));
            return out.to_lowercase();
        }
        if Self::dir_prefix_index(&lower, "maps").is_some() {
            let mut out = String::from(PORTABLE_MAPS);
            out.push_str(&Self::get_map_leaf_and_dir_name(&normalized));
            return out.to_lowercase();
        }

        lower
    }

    /// Convert portable map path to real map path
    pub fn portable_map_path_to_real_map_path(&self, path: &str) -> String {
        // C++ GameState.cpp:881-900 uses startsWithNoCase on the portable prefix
        // after realMapPathToPortableMapPath lowercased the stored string.
        if Self::starts_with_no_case(path, PORTABLE_SAVE) {
            let leaf = self.get_map_leaf_name(path);
            return self
                .get_file_path_in_save_directory(&leaf)
                .to_string_lossy()
                .to_string();
        }
        if Self::starts_with_no_case(path, PORTABLE_MAPS) {
            let mut out = String::from("Maps\\");
            out.push_str(&path[PORTABLE_MAPS.len()..]);
            return out.to_lowercase();
        }
        if Self::starts_with_no_case(path, PORTABLE_USER_MAPS) {
            let mut out = String::from("UserData\\Maps\\");
            out.push_str(&path[PORTABLE_USER_MAPS.len()..]);
            return out.to_lowercase();
        }

        path.to_lowercase()
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_save_dir(label: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time before UNIX_EPOCH")
            .as_nanos();
        path.push(format!(
            "game_state_save_test_{}_{}_{}",
            label,
            std::process::id(),
            stamp
        ));
        fs::create_dir_all(&path).expect("create temp save dir");
        path
    }

    #[test]
    fn user_data_maps_are_portable_user_maps_not_official_maps() {
        let save_dir = unique_temp_save_dir("portable_user_maps");
        let state = GameState::new(save_dir.clone());

        assert_eq!(
            state.real_map_path_to_portable_map_path(r"C:\Users\me\UserData\Maps\MyMap\MyMap.map"),
            r"userdata\maps\mymap\mymap.map"
        );
        assert_eq!(
            state.real_map_path_to_portable_map_path("UserData/Maps/MyMap/MyMap.map"),
            r"userdata\maps\mymap\mymap.map"
        );
        assert_eq!(
            state.real_map_path_to_portable_map_path(r"Maps\Alpine\Alpine.map"),
            r"maps\alpine\alpine.map"
        );
        assert_eq!(
            state.real_map_path_to_portable_map_path(r"C:\Games\Generals\Maps\Alpine\Alpine.map"),
            r"maps\alpine\alpine.map"
        );

        let _ = fs::remove_dir_all(save_dir);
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
