// FILE: game_state.rs
// Author: Ported from C++ (Colin Day, September 2002)
// Desc: Game state singleton from which to load and save the game state

use chrono::{Datelike, Local, Timelike};
use std::path::{Path, PathBuf};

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

/// C++ save listbox columns (GameState.cpp:1176–1206) use the local calendar.
pub fn format_save_list_date_time(time: std::time::SystemTime) -> (String, String) {
    let local = chrono::DateTime::<Local>::from(time);
    (
        format!("{:02}:{:02}", local.hour(), local.minute()),
        format!("{:04}-{:02}-{:02}", local.year(), local.month(), local.day()),
    )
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
