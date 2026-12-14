pub mod campaign;
pub mod game_state;
mod map_paths;
pub mod replay;
pub mod save_file;
pub mod snapshot;

// Re-export core functionality
pub use campaign::*;
pub use game_state::*;
pub use replay::*;
pub use save_file::*;
pub use snapshot::*;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

/// Capture a wall-clock timestamp in the unchanged archive representation.
pub(crate) fn save_wall_time() -> SystemTime {
    #[cfg(not(target_arch = "wasm32"))]
    {
        SystemTime::now()
    }
    #[cfg(target_arch = "wasm32")]
    {
        use std::time::UNIX_EPOCH;
        match web_time::SystemTime::now().duration_since(web_time::SystemTime::UNIX_EPOCH) {
            Ok(elapsed) => UNIX_EPOCH + elapsed,
            Err(before_epoch) => UNIX_EPOCH - before_epoch.duration(),
        }
    }
}

/// Publish complete bytes in one rename. Each writer owns its staging file,
/// even when multiple sessions share a save directory and slot.
pub(crate) fn replace_save_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Save/Load error types
#[derive(Debug, thiserror::Error)]
pub enum SaveLoadError {
    #[error("File not found: {0}")]
    FileNotFound(String),

    #[error("Invalid save file format")]
    InvalidFormat,

    #[error("Save file version mismatch: expected {expected}, got {actual}")]
    VersionMismatch { expected: u32, actual: u32 },

    #[error("Save continuation is unsupported: {0}")]
    IncompatibleSave(String),

    #[error("Compression error: {0}")]
    Compression(String),

    #[error("Serialization error: {0}")]
    Serialization(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Permission denied: {0}")]
    Permission(String),

    #[error("Corrupted save file: {0}")]
    Corrupted(String),

    #[error("Insufficient disk space")]
    InsufficientSpace,

    #[error("Unknown error: {0}")]
    Unknown(String),
}

/// Result type for save/load operations
pub type SaveLoadResult<T> = Result<T, SaveLoadError>;

/// Envelope errors from the `generals_save` archive codec map onto the same
/// failure classes save/load already reports.
impl From<generals_save::SaveError> for SaveLoadError {
    fn from(error: generals_save::SaveError) -> Self {
        use generals_save::SaveError as E;
        match error {
            E::InvalidFormat => Self::InvalidFormat,
            E::VersionMismatch { expected, actual } => Self::VersionMismatch { expected, actual },
            E::Corrupted(msg) => Self::Corrupted(msg),
            E::Compression(msg) => Self::Compression(msg),
            E::Serialization(msg) => Self::Serialization(msg),
            E::Io(error) => Self::Io(error),
        }
    }
}

/// Save file version for compatibility checking
pub const SAVE_FILE_VERSION: u32 = 1;

/// Maximum save file slots
pub const MAX_SAVE_SLOTS: usize = 10;

/// Extension for the versioned GeneralsRust save archive.
pub const SAVE_EXTENSION: &str = "sav";
pub const REPLAY_EXTENSION: &str = "rep";
pub const CAMPAIGN_EXTENSION: &str = "cam";

/// Save file metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveGameInfo {
    pub filename: String,
    pub display_name: String,
    pub description: String,
    pub map_name: String,
    /// Decoded GameStateMap companion identity, separate from extracted geometry.
    pub pristine_map_name: Option<String>,
    pub campaign_side: Option<String>,
    pub mission_number: Option<u32>,
    pub save_date: SystemTime,
    pub game_version: String,
    pub play_time: std::time::Duration,
    pub difficulty: GameDifficulty,
    pub save_type: SaveFileType,
}

/// Save file types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveFileType {
    Normal,    // Regular in-game save
    Mission,   // Mission transition save
    QuickSave, // Quick save slot
    AutoSave,  // Auto-save
}

/// Game difficulty levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameDifficulty {
    Easy,
    Medium,
    Hard,
}

/// C++ `UnicodeString::format(TheGameText->fetch("GUI:MissionSave"), label, n)`.
pub fn format_mission_save_description(
    format: &str,
    campaign_label: &str,
    mission_number: i32,
) -> String {
    game_engine::System::SaveGame::format_mission_save_description(
        format,
        campaign_label,
        mission_number,
    )
}

/// C++ `GameState::xfer` v2 header refresh (`GameState.cpp:1614-1640`).
/// Campaign side is `TheCampaignManager` campaign `m_name`; mission number is
/// 0-based `getCurrentMissionNumber()`. No campaign → empty + INVALID.
pub fn campaign_header_from_campaign_manager(
    state: Option<&game_engine::System::CampaignManagerXferState>,
) -> (Option<String>, Option<u32>) {
    let Some(state) = state else {
        return (None, None);
    };
    if state.campaign.trim().is_empty() {
        return (None, None);
    }
    let side = state.campaign.clone();
    let number = state
        .mission_number
        .filter(|&number| number >= 0)
        .map(|number| number as u32);
    (Some(side), number)
}

/// C++ `PopupSaveLoad::setEditDescription` map-leaf strip (`PopupSaveLoad.cpp:438-452`).
pub fn normalize_default_save_description_from_map_name(mut default_desc: String) -> String {
    if let Some(pos) = default_desc.rfind('\\') {
        default_desc = default_desc[pos + 1..].to_string();
    }
    let char_len = default_desc.chars().count();
    if char_len >= 4 && default_desc.chars().nth(char_len - 4) == Some('.') {
        for _ in 0..4 {
            let _ = default_desc.pop();
        }
    }
    default_desc
}

// Campaign.ini gives us a text key. Older saves and mods may supply a literal
// display name instead. Resolve in the receiving client's language at display time.
fn campaign_save_label(
    state: &game_engine::System::CampaignManagerXferState,
    fetch: impl FnOnce(&str) -> (String, bool),
) -> String {
    let label = state.campaign_label.trim();
    if label.is_empty() {
        return state.campaign.clone();
    }
    let (translated, found) = fetch(label);
    if found && !translated.trim().is_empty() {
        translated
    } else if label.contains(':') {
        state.campaign.clone()
    } else {
        label.into()
    }
}

/// Localized between-mission save description (`GameState.cpp:616-618`).
pub fn current_mission_save_description(
    state: Option<&game_engine::System::CampaignManagerXferState>,
    mut fetch: impl FnMut(&str) -> (String, bool),
) -> String {
    let Some(state) = state.filter(|state| !state.campaign.trim().is_empty()) else {
        return String::new();
    };
    let label = campaign_save_label(state, &mut fetch);
    let (format, exists) = fetch("GUI:MissionSave");
    let format = if exists && format.contains('%') {
        format
    } else {
        "%s Mission %d".to_string()
    };
    format_mission_save_description(
        &format,
        &label,
        state.mission_number.unwrap_or(0).max(0).saturating_add(1),
    )
}

/// C++ `setEditDescription` (`PopupSaveLoad.cpp:422-457`): campaign +
/// `missionNumber+1`, else the map leaf without a four-char extension.
pub fn default_save_edit_description(
    map_name: &str,
    state: Option<&game_engine::System::CampaignManagerXferState>,
) -> String {
    localized_save_edit_description(map_name, state, |_| (String::new(), false))
}

pub(crate) fn localized_save_edit_description(
    map_name: &str,
    state: Option<&game_engine::System::CampaignManagerXferState>,
    fetch: impl FnOnce(&str) -> (String, bool),
) -> String {
    if let Some(state) = state.filter(|state| !state.campaign.trim().is_empty())
        && let Some(number) = state.mission_number.filter(|n| *n >= 0)
    {
        let label = campaign_save_label(state, fetch);
        return format!("{label} {}", number.saturating_add(1));
    }
    let map = map_name.trim();
    if map.is_empty() {
        #[cfg(feature = "game_client")]
        {
            if let Some(data) = game_engine::common::ini::ini_game_data::get_global_data() {
                let name = data.read().map_name.clone();
                if !name.trim().is_empty() {
                    return normalize_default_save_description_from_map_name(name);
                }
            }
        }
        return String::new();
    }
    normalize_default_save_description_from_map_name(map.to_string())
}

/// C++ `MessageBoxOk(GUI:Error, format(GUI:ErrorLoadingGame, filepath))`.
/// `fetch` is the receiving GameClient's `TheGameText->fetch(key)`.
pub fn format_error_loading_game(
    filepath: &str,
    mut fetch: impl FnMut(&str) -> String,
) -> (String, String) {
    let template = fetch("GUI:ErrorLoadingGame");
    let body = if template.contains("%s") {
        template.replacen("%s", filepath, 1)
    } else if template.is_empty() {
        filepath.to_string()
    } else {
        format!("{template} {filepath}")
    };
    (fetch("GUI:Error"), body)
}

/// Available save game information
#[derive(Debug, Clone)]
pub struct AvailableGameInfo {
    pub filename: String,
    pub save_info: SaveGameInfo,
}

/// GameState.cpp populateSaveGameListbox uses the description and creation
/// time. Reuse the gallery's inventory so WND row indices name the same slots.
#[cfg(feature = "game_client")]
pub(crate) fn popup_save_load_entries(
    saves: &[AvailableGameInfo],
) -> Vec<game_client::gui::callbacks::PopupSaveLoadEntry> {
    use game_client::gui::callbacks::PopupSaveLoadEntry;
    saves
        .iter()
        .map(|save| {
            let info = &save.save_info;
            let description = if info.description.trim().is_empty() {
                info.display_name.clone()
            } else {
                info.description.clone()
            };
            let (display_time, display_date) =
                game_engine::System::SaveGame::format_save_list_date_time(info.save_date);
            PopupSaveLoadEntry {
                filename: save.filename.clone(),
                description,
                display_time,
                display_date,
                is_mission: info.save_type == SaveFileType::Mission,
            }
        })
        .collect()
}

/// Main save/load manager singleton
pub struct SaveLoadManager {
    save_directory: PathBuf,
    available_saves: Vec<AvailableGameInfo>,
    current_save_info: Option<SaveGameInfo>,
    in_load_operation: bool,
}

impl Default for SaveLoadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SaveLoadManager {
    pub fn new() -> Self {
        let save_directory = Self::default_save_directory();

        Self {
            save_directory,
            available_saves: Vec::new(),
            current_save_info: None,
            in_load_operation: false,
        }
    }

    /// Shared host + Popup save directory (`UserData/Save`, same as Common TheGameState).
    ///
    /// Previously the host listed `Save Games` next to the exe while Popup wrote
    /// `UserData/Save`. One directory so `SaveFileManager::list_saves` sees both.
    pub fn default_save_directory() -> PathBuf {
        crate::subsystem_manager::resolve_save_directory()
    }

    /// Initialize save directory
    pub fn init(&mut self) -> SaveLoadResult<()> {
        // Create save directory if it doesn't exist
        if !self.save_directory.exists() {
            std::fs::create_dir_all(&self.save_directory)?;
        }

        // Scan for available save games
        self.refresh_save_list()?;

        Ok(())
    }

    /// Refresh list of available save games
    pub fn refresh_save_list(&mut self) -> SaveLoadResult<()> {
        self.available_saves.clear();

        let entries = std::fs::read_dir(&self.save_directory)?;

        for entry in entries {
            let entry = entry?;
            let path = entry.path();

            if path.extension().is_some_and(|ext| ext == SAVE_EXTENSION) {
                if let Some(filename) = path.file_stem().and_then(|s| s.to_str()) {
                    match self.get_save_info_from_file(&path) {
                        Ok(save_info) => {
                            self.available_saves.push(AvailableGameInfo {
                                filename: filename.to_string(),
                                save_info,
                            });
                        }
                        Err(e) => {
                            log::warn!("Failed to read save info from {}: {}", path.display(), e);
                        }
                    }
                }
            }
        }

        // Sort by save date, newest first
        self.available_saves
            .sort_by(|a, b| b.save_info.save_date.cmp(&a.save_info.save_date));

        Ok(())
    }

    /// Read the archive's bounded save-list metadata when present.
    pub fn get_save_info_from_file(&self, path: &std::path::Path) -> SaveLoadResult<SaveGameInfo> {
        SaveFileManager::get_save_info_from_path(path)
    }

    /// Check if save file exists
    pub fn save_exists(&self, filename: &str) -> bool {
        self.get_save_path(filename).exists()
    }

    /// Get full path for save file
    pub fn get_save_path(&self, filename: &str) -> PathBuf {
        let mut path = self.save_directory.clone();
        path.push(format!("{}.{}", filename, SAVE_EXTENSION));
        path
    }

    /// Get available save games
    pub fn get_available_saves(&self) -> &[AvailableGameInfo] {
        &self.available_saves
    }

    /// Set current save info
    pub fn set_current_save_info(&mut self, info: SaveGameInfo) {
        self.current_save_info = Some(info);
    }

    /// Get current save info
    pub fn get_current_save_info(&self) -> Option<&SaveGameInfo> {
        self.current_save_info.as_ref()
    }

    /// Check if currently in load operation
    pub fn is_in_load(&self) -> bool {
        self.in_load_operation
    }

    /// Set load operation state
    pub fn set_load_state(&mut self, loading: bool) {
        self.in_load_operation = loading;
    }
}

/// Global save/load manager instance
use std::sync::{Arc, Mutex, OnceLock};

/// Initialize the global save/load system
pub fn init_save_load_system() -> SaveLoadResult<()> {
    let services = crate::main_services::main_services();
    let mut slot = services
        .save_load_manager
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if slot.is_none() {
        *slot = Some(Arc::new(Mutex::new(SaveLoadManager::new())));
    }
    let manager_arc = slot.as_ref().expect("save_load").clone();
    drop(slot);
    let mut manager = manager_arc.lock().unwrap_or_else(|e| e.into_inner());
    manager.init()
}

/// Get the global save/load manager
pub fn get_save_load_manager() -> Option<Arc<Mutex<SaveLoadManager>>> {
    crate::main_services::main_services()
        .save_load_manager
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}



#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn concurrent_slot_replacements_only_publish_complete_saves() {
        let profile = tempfile::tempdir().unwrap();
        let slot = profile.path().join("quick.sav");
        let payloads = [vec![1; 65536], vec![2; 98304]];
        replace_save_file(&slot, &payloads[0]).unwrap();
        let start = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for payload in &payloads {
                scope.spawn(|| {
                    start.wait();
                    for _ in 0..8 {
                        replace_save_file(&slot, payload).unwrap();
                    }
                });
            }
            start.wait();
            for _ in 0..64 {
                let saved = std::fs::read(&slot).unwrap();
                assert!(payloads.contains(&saved));
            }
        });
        assert!(payloads.contains(&std::fs::read(&slot).unwrap()));
        assert_eq!(std::fs::read_dir(profile.path()).unwrap().count(), 1);
    }

    #[test]
    fn save_load_menu_lists_current_archive_metadata() {
        use crate::save_load::save_file::SaveFileManager;
        let dir = std::env::temp_dir().join(format!(
            "menu_v2_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut files = SaveFileManager::with_save_directory(&dir);
        let save_info = SaveGameInfo {
            pristine_map_name: None,
            filename: "menu_v2".into(),
            display_name: "Host V2".into(),
            description: "Host V2".into(),
            map_name: "Maps\\Alpine Assault.map".into(),
            campaign_side: Some("America".into()),
            mission_number: Some(2),
            save_date: UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
            game_version: String::new(),
            play_time: std::time::Duration::from_secs(0),
            difficulty: GameDifficulty::Medium,
            save_type: SaveFileType::Normal,
        };
        files
            .save_game("menu_v2", &crate::game_logic::GameLogic::new(), &save_info)
            .expect("write host v2 sav");
        let path = dir.join("menu_v2.sav");
        let manager = SaveLoadManager::new();
        let info = manager
            .get_save_info_from_file(&path)
            .expect("SaveLoadMenu must list the current archive");
        assert_eq!(info.description, "Host V2");
        assert_eq!(info.save_type, SaveFileType::Normal);
        assert_eq!(info.campaign_side.as_deref(), Some("America"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn campaign_header_reads_the_explicit_campaign_snapshot_or_invalid() {
        let mut state = game_engine::System::CampaignManagerXferState::default();
        assert_eq!(
            campaign_header_from_campaign_manager(Some(&state)),
            (None, None),
            "no campaign must write empty side + INVALID_MISSION_NUMBER"
        );

        state.campaign = "w31savedamerica".to_string();
        state.mission_number = Some(1);
        assert_eq!(
            campaign_header_from_campaign_manager(Some(&state)),
            (Some("w31savedamerica".to_string()), Some(1)),
            "the detached owner snapshot supplies campaign side and its 0-based mission index"
        );
        assert_eq!(campaign_header_from_campaign_manager(None), (None, None));
    }
    #[test]
    fn campaign_save_descriptions_localize_the_campaign_and_keep_literal_names() {
        let mut state = game_engine::System::CampaignManagerXferState {
            campaign: "usa".into(),
            campaign_label: "CAMPAIGN:USA".into(),
            mission_number: Some(2),
            ..Default::default()
        };
        let fetch = |key: &str| match key {
            "GUI:MissionSave" => ("Missão %d · %s".into(), true),
            "CAMPAIGN:USA" => ("Estados Unidos".into(), true),
            _ => (format!("MISSING: {key}"), false),
        };
        assert_eq!(current_mission_save_description(Some(&state), fetch), "Missão 3 · Estados Unidos");
        assert_eq!(localized_save_edit_description("", Some(&state), fetch), "Estados Unidos 3");
        state.campaign_label = "CAMPAIGN:Missing".into();
        assert_eq!(current_mission_save_description(Some(&state), fetch), "Missão 3 · usa");
        state.campaign_label = "Generals Challenge".into();
        assert_eq!(localized_save_edit_description("", Some(&state), fetch), "Generals Challenge 3");
    }

    #[test]
    fn mission_save_description_formats_gui_mission_save_like_cpp() {
        assert_eq!(
            format_mission_save_description("%s Mission %d", "USA Campaign", 2),
            "USA Campaign Mission 2"
        );
        assert_eq!(
            normalize_default_save_description_from_map_name(
                "Maps\\USA\\Mission01.map".to_string()
            ),
            "Mission01"
        );
        let (time, date) = game_engine::System::SaveGame::format_save_list_date_time(UNIX_EPOCH);
        assert!(time.contains(':'), "list time column: {time}");
        // C++ GameState.cpp:189-255 formats with the system locale short date
        // (e.g. 12/31/1969 en-US, 31.12.1969 de-DE) — assert locale shape, not ISO.
        assert!(
            date.len() >= 6 && date.chars().any(|ch| !ch.is_ascii_digit()) && date.chars().any(|ch| ch.is_ascii_digit()),
            "list date column: {date}"
        );
        let (title, body) = format_error_loading_game("Save\\00000001.sav", |key| match key {
            "GUI:Error" => "Error".to_string(),
            "GUI:ErrorLoadingGame" => "Error loading %s".to_string(),
            other => format!("MISSING: '{other}'"),
        });
        assert_eq!(title, "Error");
        assert_eq!(body, "Error loading Save\\00000001.sav");
    }
}
