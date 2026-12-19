// FILE: replay_menu.rs
// Author: Chris Huybregts, December 2001 (original C++), Rust port
// Description: Replay Menus - Browse and playback game replays
//
// Ported from: GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/ReplayMenu.cpp

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::game_text::GameText;
use crate::gui::gadgets::{KeyModifiers, ListBox, ListBoxItemData};
use crate::gui::window_manager::WindowManager;
use crate::map_util::get_map_cache_manager;
use chrono::{DateTime, Datelike, Local, Timelike};
use game_engine::common::ini::ini_game_data::get_global_data;
use game_engine::common::recorder::{self, ReplayHeader as CommonReplayHeader};
use game_engine::common::version::get_version;

/// Maximum number of player slots in a game
pub const MAX_SLOTS: usize = 8;

/// Slot state enumeration - matches C++ SlotState
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    Open,
    Closed,
    EasyAI,
    MedAI,
    BrutalAI,
    Player,
}

/// Game slot information - simplified version for replay parsing
///
/// Matches C++ GameSlot structure from GameInfo.h:36-125
#[derive(Debug, Clone)]
pub struct GameSlot {
    state: SlotState,
    name: String,
    color: i32,
    start_pos: i32,
    player_template: i32,
    team_number: i32,
    ip: u32,
    port: u16,
}

impl GameSlot {
    pub fn new() -> Self {
        GameSlot {
            state: SlotState::Open,
            name: String::new(),
            color: -1,
            start_pos: -1,
            player_template: 0,
            team_number: -1,
            ip: 0,
            port: 0,
        }
    }

    pub fn get_state(&self) -> SlotState {
        self.state
    }

    pub fn set_state(&mut self, state: SlotState) {
        self.state = state;
    }

    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: String) {
        self.name = name;
    }

    pub fn is_human(&self) -> bool {
        matches!(self.state, SlotState::Player)
    }

    pub fn is_occupied(&self) -> bool {
        !matches!(self.state, SlotState::Open | SlotState::Closed)
    }
}

impl Default for GameSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// Color for UI rendering
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color { r, g, b, a }
    }

    pub fn white() -> Self {
        Color::new(255, 255, 255, 255)
    }

    pub fn gray() -> Self {
        Color::new(128, 128, 128, 255)
    }
}

/// Represents a system time value
#[derive(Debug, Clone)]
pub struct SystemTimeValue {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl SystemTimeValue {
    pub fn now() -> Self {
        system_time_to_value(SystemTime::now())
    }

    /// ReplayMenu.cpp:149 displays only `getUnicodeTimeBuffer(header.timeVal)`:
    /// the locale-appropriate time of day, with no date or seconds.
    pub fn to_display_string(&self) -> String {
        game_engine::System::SaveGame::format_system_locale_time(self.hour, self.minute)
    }
}

fn system_time_to_value(time: SystemTime) -> SystemTimeValue {
    // C++ ReplayMenu.cpp:149 getUnicodeTimeBuffer(header.timeVal) uses the
    // recorded SYSTEMTIME calendar. Leftover recorder stores Local::now() as
    // SYSTEMTIME and reconstructs SystemTime; convert back in local time so
    // the list date is not frozen at 2001-01-01.
    let local: DateTime<Local> = DateTime::<Local>::from(time);
    SystemTimeValue {
        year: local.year() as u16,
        month: local.month() as u16,
        day: local.day() as u16,
        hour: local.hour() as u16,
        minute: local.minute() as u16,
        second: local.second() as u16,
    }
}

fn map_common_header(header: CommonReplayHeader) -> ReplayHeader {
    ReplayHeader {
        filename: header.filename,
        for_playback: header.for_playback,
        replay_name: header.replay_name,
        time_val: system_time_to_value(header.time_val),
        version_string: header.version_string,
        version_time_string: header.version_time_string,
        version_number: header.version_number,
        exe_crc: header.exe_crc,
        ini_crc: header.ini_crc,
        start_time: header.start_time,
        end_time: header.end_time,
        frame_duration: header.frame_duration,
        quit_early: header.quit_early,
        desync_game: header.desync_game,
        player_discons: header.player_discons,
        game_options: header.game_options,
        local_player_index: header.local_player_index,
    }
}

/// Replay game information - matches C++ ReplayGameInfo
///
/// Matches C++ Recorder.h:10-21
#[derive(Debug, Clone)]
pub struct ReplayGameInfo {
    replay_slots: [GameSlot; MAX_SLOTS],
    map_name: String,
    game_mode: i32,
    difficulty: i32,
}

impl ReplayGameInfo {
    pub fn new() -> Self {
        ReplayGameInfo {
            replay_slots: [
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
                GameSlot::new(),
            ],
            map_name: String::new(),
            game_mode: 0,
            difficulty: 0,
        }
    }

    pub fn get_slot(&self, index: usize) -> Option<&GameSlot> {
        if index < MAX_SLOTS {
            Some(&self.replay_slots[index])
        } else {
            None
        }
    }

    pub fn get_slot_mut(&mut self, index: usize) -> Option<&mut GameSlot> {
        if index < MAX_SLOTS {
            Some(&mut self.replay_slots[index])
        } else {
            None
        }
    }

    pub fn set_slot(&mut self, index: usize, slot: GameSlot) {
        if index < MAX_SLOTS {
            self.replay_slots[index] = slot;
        }
    }

    pub fn get_map(&self) -> &str {
        &self.map_name
    }

    pub fn set_map(&mut self, map: String) {
        self.map_name = map;
    }
}

impl Default for ReplayGameInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// Replay header information - matches C++ RecorderClass::ReplayHeader
///
/// Matches C++ Recorder.h:61-80
#[derive(Debug, Clone)]
pub struct ReplayHeader {
    pub filename: String,
    pub for_playback: bool,
    pub replay_name: String,
    pub time_val: SystemTimeValue,
    pub version_string: String,
    pub version_time_string: String,
    pub version_number: u32,
    pub exe_crc: u32,
    pub ini_crc: u32,
    pub start_time: u64,
    pub end_time: u64,
    pub frame_duration: u32,
    pub quit_early: bool,
    pub desync_game: bool,
    pub player_discons: [bool; MAX_SLOTS],
    pub game_options: String,
    pub local_player_index: i32,
}

impl ReplayHeader {
    pub fn new() -> Self {
        ReplayHeader {
            filename: String::new(),
            for_playback: false,
            replay_name: String::new(),
            time_val: SystemTimeValue::now(),
            version_string: String::new(),
            version_time_string: String::new(),
            version_number: 0,
            exe_crc: 0,
            ini_crc: 0,
            start_time: 0,
            end_time: 0,
            frame_duration: 0,
            quit_early: false,
            desync_game: false,
            player_discons: [false; MAX_SLOTS],
            game_options: String::new(),
            local_player_index: -1,
        }
    }

    /// Check if replay matches current version
    ///
    /// Matches C++ ReplayMenu.cpp:203-231
    pub fn is_version_compatible(
        &self,
        current_version: &str,
        current_version_num: u32,
        current_exe_crc: u32,
        current_ini_crc: u32,
    ) -> bool {
        self.version_string == current_version
            && self.version_number == current_version_num
            && self.exe_crc == current_exe_crc
            && self.ini_crc == current_ini_crc
    }

    /// Determine replay color based on type and version compatibility
    ///
    /// Matches C++ ReplayMenu.cpp:202-231
    pub fn get_display_color(
        &self,
        current_version: &str,
        current_version_num: u32,
        current_exe_crc: u32,
        current_ini_crc: u32,
    ) -> Color {
        if self.is_version_compatible(
            current_version,
            current_version_num,
            current_exe_crc,
            current_ini_crc,
        ) {
            // Good version
            if self.local_player_index >= 0 {
                // Multiplayer
                Color::white()
            } else {
                // Single player
                Color::white()
            }
        } else {
            // Version mismatch
            if self.local_player_index >= 0 {
                // Multiplayer with mismatch
                Color::gray()
            } else {
                // Single player with mismatch
                Color::gray()
            }
        }
    }

    /// Get replay duration in seconds
    pub fn get_duration_seconds(&self) -> u64 {
        self.end_time.saturating_sub(self.start_time)
    }

    /// Format duration as MM:SS
    pub fn format_duration(&self) -> String {
        let total_secs = self.get_duration_seconds();
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{}:{:02}", mins, secs)
    }

    /// Calculate average FPS
    pub fn calculate_fps(&self) -> f64 {
        let duration = self.get_duration_seconds();
        if duration > 0 {
            self.frame_duration as f64 / duration as f64
        } else {
            0.0
        }
    }
}

impl Default for ReplayHeader {
    fn default() -> Self {
        Self::new()
    }
}

/// Listbox entry for replay files
#[derive(Debug, Clone)]
pub struct ReplayListEntry {
    pub name: String,
    pub date: String,
    pub version: String,
    pub map: String,
    pub color: Color,
    pub filename: String,
}

impl ReplayListEntry {
    pub fn new(
        name: String,
        date: String,
        version: String,
        map: String,
        color: Color,
        filename: String,
    ) -> Self {
        ReplayListEntry {
            name,
            date,
            version,
            map,
            color,
            filename,
        }
    }
}

/// Replay menu state management
/// Loaded application observations used by a metadata-only replay menu.
/// No handles into GameNetwork or the receiving live Recorder are retained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayMenuMetadataPolicy {
    pub limits: recorder::ReplayMenuMetadataLimits,
    /// Open, closed, easy AI, medium AI, hard AI — C++ GameSlot::setState.
    pub slot_labels: [String; 5],
    pub map_extension: String,
}

impl ReplayMenuMetadataPolicy {
    /// Application admission/compatibility boundary, never called by owned parsing.
    pub fn capture_application() -> Self {
        let color_count =
            game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|definitions| {
                definitions.get_num_colors()
            });
        let player_template_count =
            game_engine::common::rts::player_template::get_player_template_store()
                .get_player_template_count();
        let map_extension = crate::map_util::MAP_EXTENSION.to_owned();
        Self {
            limits: recorder::ReplayMenuMetadataLimits {
                color_count,
                player_template_count,
            },
            slot_labels: [
                "GUI:Open",
                "GUI:Closed",
                "GUI:EasyAI",
                "GUI:MediumAI",
                "GUI:HardAI",
            ]
            .map(GameText::fetch),
            map_extension,
        }
    }
}

#[cfg(test)]
pub(crate) fn fixture_replay_metadata_policy(
    color_count: i32,
    player_template_count: i32,
) -> ReplayMenuMetadataPolicy {
    ReplayMenuMetadataPolicy {
        limits: recorder::ReplayMenuMetadataLimits {
            color_count,
            player_template_count,
        },
        slot_labels: [
            "FixtureOpen",
            "FixtureClosed",
            "FixtureEasy",
            "FixtureMedium",
            "FixtureHard",
        ]
        .map(str::to_owned),
        map_extension: "map".into(),
    }
}

/// Immutable policy supplied by the application that owns the menu and Recorder.
#[derive(Clone, Debug)]
pub struct ReplayMenuInputs {
    pub replay_directory: PathBuf,
    pub replay_extension: String,
    pub last_replay_filename: String,
    pub current_version: String,
    pub current_version_number: u32,
    pub current_exe_crc: u32,
    pub current_ini_crc: u32,
    pub metadata: ReplayMenuMetadataPolicy,
    /// Map metadata owner supplied by the receiving application. Population
    /// refreshes and reads this cache; it does not select a process cache.
    pub map_cache: Arc<Mutex<crate::map_util::MapCache>>,
}

/// Finish writing in the destination directory before replacing an older replay.
/// A failed read, short write or failed rename must leave the previous file intact.
pub(crate) fn copy_replay_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    let mut input = fs::File::open(source)?;
    let mut staged = tempfile::NamedTempFile::new_in(
        destination.parent().ok_or(std::io::ErrorKind::InvalidInput)?,
    )?;
    std::io::copy(&mut input, &mut staged)?;
    staged.as_file().sync_all()?;
    staged.persist(destination).map_err(|err| err.error)?;
    Ok(())
}

pub struct ReplayMenu {
    // Window IDs
    parent_id: u32,
    button_load_id: u32,
    button_back_id: u32,
    button_delete_id: u32,
    button_copy_id: u32,
    listbox_id: u32,

    // State
    is_shutting_down: bool,
    just_entered: bool,
    initial_gadget_delay: i32,
    call_copy: bool,
    call_delete: bool,

    // Data
    replay_list: Vec<ReplayListEntry>,
    selected_index: i32,
    replay_directory: PathBuf,
    replay_extension: String,
    last_replay_filename: String,

    // Version info for compatibility checking
    current_version: String,
    current_version_number: u32,
    current_exe_crc: u32,
    current_ini_crc: u32,
    metadata: ReplayMenuMetadataPolicy,
    map_cache: Arc<Mutex<crate::map_util::MapCache>>,
}

impl ReplayMenu {
    pub fn new(replay_dir: PathBuf, replay_ext: String) -> Self {
        recorder::init_recorder();
        let last_replay_filename =
            recorder::with_recorder(|rec| rec.last_replay_filename().to_string())
                .unwrap_or_else(|| "00000000".to_string());
        let version = get_version();
        let (current_exe_crc, current_ini_crc) = get_global_data()
            .map(|data| {
                let g = data.read();
                (g.exe_crc, g.ini_crc)
            })
            .unwrap_or((0, 0));
        Self::new_owned(ReplayMenuInputs {
            replay_directory: replay_dir,
            replay_extension: replay_ext,
            last_replay_filename,
            current_version: version.get_unicode_version(),
            current_version_number: version.get_version_number(),
            current_exe_crc,
            current_ini_crc,
            metadata: ReplayMenuMetadataPolicy::capture_application(),
            map_cache: get_map_cache_manager(),
        })
    }

    /// Receiving application policy, captured before opening the authored layout.
    /// The constructor does not publish state or consult another Recorder.
    pub fn new_owned(inputs: ReplayMenuInputs) -> Self {
        let ReplayMenuInputs {
            replay_directory: replay_dir,
            replay_extension: replay_ext,
            last_replay_filename,
            current_version,
            current_version_number,
            current_exe_crc,
            current_ini_crc,
            metadata,
            map_cache,
        } = inputs;
        ReplayMenu {
            parent_id: 0,
            button_load_id: 0,
            button_back_id: 0,
            button_delete_id: 0,
            button_copy_id: 0,
            listbox_id: 0,
            is_shutting_down: false,
            just_entered: false,
            initial_gadget_delay: 2,
            call_copy: false,
            call_delete: false,
            replay_list: Vec::new(),
            selected_index: -1,
            replay_directory: replay_dir,
            replay_extension: replay_ext,
            last_replay_filename,
            current_version,
            current_version_number,
            current_exe_crc,
            current_ini_crc,
            metadata,
            map_cache,
        }
    }

    pub(crate) fn receiving_inputs_match(&self, inputs: &ReplayMenuInputs) -> bool {
        self.replay_directory == inputs.replay_directory
            && self.replay_extension == inputs.replay_extension
            && self.last_replay_filename == inputs.last_replay_filename
            && self.current_version == inputs.current_version
            && self.current_version_number == inputs.current_version_number
            && self.current_exe_crc == inputs.current_exe_crc
            && self.current_ini_crc == inputs.current_ini_crc
            && self.metadata == inputs.metadata
            && Arc::ptr_eq(&self.map_cache, &inputs.map_cache)
    }

    /// Admit final application version/CRC observations without rebuilding an
    /// active WND or changing its filename/selection identity.
    pub(crate) fn refresh_receiving_version_policy(
        &mut self,
        inputs: &ReplayMenuInputs,
    ) -> Result<bool, &'static str> {
        if self.receiving_inputs_match(inputs) {
            return Ok(false);
        }
        if self.replay_directory != inputs.replay_directory
            || self.replay_extension != inputs.replay_extension
            || self.last_replay_filename != inputs.last_replay_filename
            || !Arc::ptr_eq(&self.map_cache, &inputs.map_cache)
        {
            return Err("Replay namespace cannot change while its authored menu owner is retained");
        }
        self.current_version = inputs.current_version.clone();
        self.current_version_number = inputs.current_version_number;
        self.current_exe_crc = inputs.current_exe_crc;
        self.current_ini_crc = inputs.current_ini_crc;
        self.metadata = inputs.metadata.clone();
        // ReplayMenu.cpp202 compares against the current admitted content CRC.
        // Read metadata only; do not reopen or alter the receiving live Recorder.
        let colors: Vec<_> = self
            .replay_list
            .iter()
            .map(|entry| {
                self.read_replay_header(&self.replay_directory.join(&entry.filename))
                    .map(|header| {
                        header.get_display_color(
                            &self.current_version,
                            self.current_version_number,
                            self.current_exe_crc,
                            self.current_ini_crc,
                        )
                    })
            })
            .collect();
        for (entry, color) in self.replay_list.iter_mut().zip(colors) {
            if let Some(color) = color {
                entry.color = color;
            }
        }
        Ok(true)
    }

    /// Initialize the replay menu
    ///
    /// Matches C++ ReplayMenu.cpp:247-295
    pub fn init(&mut self) {
        self.is_shutting_down = false;
        self.just_entered = true;
        self.initial_gadget_delay = 2;
        self.populate_replay_listbox();
    }

    /// Shutdown the replay menu
    ///
    /// Matches C++ ReplayMenu.cpp:300-316
    pub fn shutdown(&mut self, pop_immediate: bool, manager: &mut WindowManager) {
        if pop_immediate {
            // Immediate shutdown
            return;
        }

        // Reverse transition animation
        self.is_shutting_down = true;
        self.transition_reverse("ReplayMenuFade", manager);
    }

    /// Update the replay menu
    ///
    /// Matches C++ ReplayMenu.cpp:321-343
    pub fn update(&mut self, _delta_time: f32, manager: &mut WindowManager) {
        if self.just_entered {
            if self.initial_gadget_delay == 1 {
                self.transition_set_group("ReplayMenuFade", false, manager);
                self.initial_gadget_delay = 2;
                self.just_entered = false;
            } else {
                self.initial_gadget_delay -= 1;
            }
        }

        if self.call_copy {
            self.copy_replay();
        }

        if self.call_delete {
            self.delete_replay();
        }

        // Check if shutdown animation is complete
        if self.is_shutting_down {
            // In actual implementation, check if animation is finished
            if self.transitions_finished(manager) {
                self.is_shutting_down = false;
            }
        }
    }

    fn transition_set_group(&self, group: &str, immediate: bool, manager: &mut WindowManager) {
        manager.transition_set_group(group, immediate, None);
    }

    fn transition_reverse(&self, group: &str, manager: &mut WindowManager) {
        manager.transition_reverse(group, None);
    }

    fn transitions_finished(&self, manager: &WindowManager) -> bool {
        manager.transitions_finished()
    }

    /// Get replay filename from listbox index
    ///
    /// Matches C++ ReplayMenu.cpp:65-79
    pub fn get_replay_filename_from_listbox(&self, index: i32) -> String {
        if index < 0 || index >= self.replay_list.len() as i32 {
            return String::new();
        }

        // A named recording may have the same title as the localized Last Replay.
        // Every scanned row already carries its actual directory filename.
        self.replay_list[index as usize].filename.clone()
    }

    fn replay_display_name_from_filename(filename: &str, replay_extension: &str) -> String {
        filename
            .strip_suffix(replay_extension)
            .unwrap_or(filename)
            .to_string()
    }
    /// C++ ReplayMenu.cpp:157-165 via MapCache::findMap; lookup matches game_info_window.rs.
    fn replay_map_display_name(map_name: &str, cache: &crate::map_util::MapCache) -> String {
        if map_name.is_empty() {
            return String::new();
        }
        let lookup = map_name.to_lowercase();
        if let Some(meta) = cache.find_map(&lookup) {
            let display = meta.display_name.as_str().to_string();
            if !display.is_empty() {
                return display;
            }
        }
        let leaf = map_name.rsplit(['\\', '/']).next().unwrap_or(map_name);
        leaf.to_string()
    }

    /// Populate the listbox with replay files
    ///
    /// Matches C++ ReplayMenu.cpp:85-242
    pub fn populate_replay_listbox(&mut self) {
        self.replay_list.clear();
        self.selected_index = -1;

        // C++ ReplayMenu.cpp:87-88 / :116 — TheMapCache->updateCache() once before the scan.
        let mut cache_guard = match self.map_cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        cache_guard.update_cache();

        // Scan replay directory for files
        let search_pattern = format!("*{}", self.replay_extension);
        let replay_files = self.scan_replay_directory(&search_pattern);

        for filepath in replay_files {
            // Read replay header
            if let Some(header) = self.read_replay_header(&filepath) {
                // Parse game info from header
                if let Some(game_info) = self.parse_game_info(&header.game_options) {
                    // Extract filename without path
                    let filename = filepath
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();

                    // C++ overwrites header.replayName with the directory filename before
                    // stripping the replay extension for display.
                    let mut display_name =
                        Self::replay_display_name_from_filename(&filename, &self.replay_extension);

                    // Check if this is the last replay
                    let last_replay_full =
                        format!("{}{}", self.last_replay_filename, self.replay_extension);
                    if filename.eq_ignore_ascii_case(&last_replay_full) {
                        display_name = GameText::fetch("GUI:LastReplay");
                    }

                    // Format the time-of-day column (ReplayMenu.cpp:149).
                    let date_str = get_unicode_time_buffer(&header.time_val);

                    // Map column: MapCache display name (C++ ReplayMenu.cpp:157-165)
                    let map_str = Self::replay_map_display_name(game_info.get_map(), &cache_guard);

                    // Determine color based on version compatibility
                    let color = header.get_display_color(
                        &self.current_version,
                        self.current_version_number,
                        self.current_exe_crc,
                        self.current_ini_crc,
                    );

                    // Create listbox entry
                    let entry = ReplayListEntry::new(
                        display_name,
                        date_str,
                        header.version_string.clone(),
                        map_str,
                        color,
                        filename,
                    );

                    self.replay_list.push(entry);
                }
            }
        }

        // Select first entry by default
        if !self.replay_list.is_empty() {
            self.selected_index = 0;
        }
    }

    /// Write name/date/version/map columns onto a gadget listbox.
    ///
    /// C++ ReplayMenu.cpp:233-236 (no extra/duration column).
    fn write_entries_to_listbox(&self, list_box: &mut ListBox) {
        if list_box.columns() < 4 {
            list_box.set_columns(4);
        }
        list_box.clear();
        for entry in &self.replay_list {
            let color =
                super::Color::new(entry.color.r, entry.color.g, entry.color.b, entry.color.a);
            let row = list_box.add_item_with_data_and_color(0, &entry.name, None, Some(color));
            let _ =
                list_box.set_item_column_data(row, 1, ListBoxItemData::Text(entry.date.clone()));
            let _ = list_box.set_item_column_color(row, 1, Some(color));
            let _ =
                list_box.set_item_column_data(row, 2, ListBoxItemData::Text(entry.version.clone()));
            let _ = list_box.set_item_column_color(row, 2, Some(color));
            let _ = list_box.set_item_column_data(row, 3, ListBoxItemData::Text(entry.map.clone()));
            let _ = list_box.set_item_column_color(row, 3, Some(color));
        }
        if !self.replay_list.is_empty() {
            let _ = list_box.select_index(0, KeyModifiers::none());
        }
    }

    /// Scan replay directory for files matching pattern
    fn scan_replay_directory(&self, _pattern: &str) -> Vec<PathBuf> {
        let mut files = Vec::new();

        if let Ok(entries) = fs::read_dir(&self.replay_directory) {
            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_file() {
                        let path = entry.path();
                        if let Some(ext) = path.extension() {
                            if ext == &self.replay_extension[1..] {
                                files.push(path);
                            }
                        }
                    }
                }
            }
        }

        files
    }

    /// Read replay header from file
    fn read_replay_header(&self, filepath: &Path) -> Option<ReplayHeader> {
        recorder::inspect_replay_header(filepath)
            .ok()
            .map(map_common_header)
    }

    /// Parse game info from options string
    fn parse_game_info(&self, options: &str) -> Option<ReplayGameInfo> {
        let mut info = ReplayGameInfo::new();
        if parse_ascii_string_to_game_info_with_policy(&mut info, options, &self.metadata) {
            Some(info)
        } else {
            None
        }
    }

    /// Load and playback the selected replay
    ///
    /// Matches C++ ReplayMenu.cpp:396-418 and 519-550
    pub fn load_replay(&self) -> Result<(), String> {
        let filename = self.selected_replay_filename()?;

        // Check version compatibility
        let filepath = self.replay_directory.join(&filename);
        if let Some(header) = self.read_replay_header(&filepath) {
            if !header.is_version_compatible(
                &self.current_version,
                self.current_version_number,
                self.current_exe_crc,
                self.current_ini_crc,
            ) {
                // Show warning dialog for older version
                return Err("GUI:OlderReplayVersion".to_string());
            }
        }

        // Start playback
        self.playback_file(&filename)?;

        Ok(())
    }

    /// Capture one selection before any dialog/reset can change its window.
    /// Version admission belongs to the receiving Recorder's testVersionPlayback.
    pub fn selected_replay_filename(&self) -> Result<String, String> {
        if self.selected_index < 0 {
            return Err("GUI:NoFileSelected".to_string());
        }

        let filename = self.get_replay_filename_from_listbox(self.selected_index);
        if filename.is_empty() {
            return Err("GUI:PleaseSelectAFile".to_string());
        }

        Ok(filename)
    }

    /// Actually start playback of a replay file
    fn playback_file(&self, filename: &str) -> Result<(), String> {
        recorder::init_recorder();
        let ok = recorder::with_recorder_mut(|rec| rec.playback_file(filename.to_string()))
            .ok_or_else(|| "Replay recorder unavailable".to_string())?
            .map_err(|err| err.to_string())?;
        if ok {
            Ok(())
        } else {
            Err("Failed to start replay playback".to_string())
        }
    }

    /// Handle double-click on listbox entry
    ///
    /// Matches C++ ReplayMenu.cpp:459-483
    pub fn handle_listbox_double_click(&mut self, row_selected: i32) -> Result<(), String> {
        if row_selected < 0 {
            return Ok(());
        }

        let filename = self.get_replay_filename_from_listbox(row_selected);
        if filename.is_empty() {
            return Err("Invalid replay file".to_string());
        }

        self.playback_file(&filename)?;

        Ok(())
    }

    /// Apply the file action to the exact directory entry shown at confirmation.
    pub fn apply_file_action(&mut self, filename: &str, delete: bool) -> std::io::Result<()> {
        if filename.is_empty() || !self.replay_list.iter().any(|entry| entry.filename == filename) {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        let source = self.replay_directory.join(filename);
        if delete {
            let result = fs::remove_file(source);
            // ReplayMenu.cpp:593–619 refreshes even when a stale entry is gone.
            self.populate_replay_listbox();
            result
        } else {
            let desktop = self.get_desktop_path().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "Desktop folder unavailable")
            })?;
            copy_replay_file(&source, &desktop.join(filename))
        }
    }

    pub fn delete_replay(&mut self) {
        self.call_delete = false;
        let filename = self.get_replay_filename_from_listbox(self.selected_index);
        if let Err(error) = self.apply_file_action(&filename, true) {
            log::warn!("Could not delete replay {filename}: {error}");
        }
    }

    pub fn copy_replay(&mut self) {
        self.call_copy = false;
        let filename = self.get_replay_filename_from_listbox(self.selected_index);
        if let Err(error) = self.apply_file_action(&filename, false) {
            log::warn!("Could not copy replay {filename}: {error}");
        }
    }

    /// Get desktop directory path
    fn get_desktop_path(&self) -> Option<PathBuf> {
        // Platform-specific desktop path retrieval
        #[cfg(target_os = "windows")]
        {
            // On Windows, get desktop from environment variable
            if let Ok(userprofile) = std::env::var("USERPROFILE") {
                let desktop = PathBuf::from(userprofile).join("Desktop");
                if desktop.exists() {
                    return Some(desktop);
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            // On macOS, desktop is in ~/Desktop
            if let Ok(home) = std::env::var("HOME") {
                let desktop = PathBuf::from(home).join("Desktop");
                if desktop.exists() {
                    return Some(desktop);
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            // On Linux, desktop is typically in ~/Desktop
            if let Ok(home) = std::env::var("HOME") {
                let desktop = PathBuf::from(home).join("Desktop");
                if desktop.exists() {
                    return Some(desktop);
                }
            }
        }

        None
    }

    /// Set flags for deferred operations
    ///
    /// Matches C++ ReplayMenu.cpp:62-63
    pub fn delete_replay_flag(&mut self) {
        self.call_delete = true;
    }

    pub fn copy_replay_flag(&mut self) {
        self.call_copy = true;
    }

    /// Handle button press events
    ///
    /// Matches C++ ReplayMenu.cpp:485-584
    pub fn handle_button_selected(
        &mut self,
        button_id: u32,
        manager: &mut WindowManager,
    ) -> Result<(), String> {
        if button_id == self.button_load_id {
            self.load_replay()?;
        } else if button_id == self.button_back_id {
            // Return to previous menu
            self.shutdown(false, manager);
        } else if button_id == self.button_delete_id {
            if self.selected_index < 0 {
                return Err("GUI:NoFileSelected".to_string());
            }
            // Show confirmation dialog
            self.delete_replay_flag();
        } else if button_id == self.button_copy_id {
            if self.selected_index < 0 {
                return Err("GUI:NoFileSelected".to_string());
            }
            // Show confirmation dialog
            self.copy_replay_flag();
        }

        Ok(())
    }

    /// Handle keyboard input
    ///
    /// Matches C++ ReplayMenu.cpp:349-394
    pub fn handle_key_input(
        &mut self,
        key: KeyCode,
        state: KeyState,
        manager: &mut WindowManager,
    ) -> bool {
        match key {
            KeyCode::Escape => {
                if state == KeyState::Up {
                    // Simulate back button press
                    let _ = self.handle_button_selected(self.button_back_id, manager);
                }
                true
            }
            _ => false,
        }
    }

    /// Get listbox entries for display
    pub fn get_replay_list(&self) -> &Vec<ReplayListEntry> {
        &self.replay_list
    }

    /// Get selected index
    pub fn get_selected_index(&self) -> i32 {
        self.selected_index
    }

    /// Set selected index
    pub fn set_selected_index(&mut self, index: i32) {
        if index >= -1 && index < self.replay_list.len() as i32 {
            self.selected_index = index;
        }
    }
}

/// C++ `PopulateReplayFileListbox` (ReplayMenu.cpp:85-242).
/// Shared by ReplayMenu and PopupReplay: name/date/version/map, compat grey, skip unparseable.
pub fn populate_replay_file_listbox(list_box: &mut ListBox) {
    recorder::init_recorder();
    let (dir, ext) =
        recorder::with_recorder(|rec| (rec.replay_dir(), rec.replay_extension().to_string()))
            .unwrap_or_else(|| (PathBuf::from("Replays"), ".rep".to_string()));
    let mut menu = ReplayMenu::new(dir, ext);
    menu.populate_replay_listbox();
    menu.write_entries_to_listbox(list_box);
}

pub(crate) fn populate_owned_replay_file_listbox(list_box: &mut ListBox, inputs: ReplayMenuInputs) {
    let mut menu = ReplayMenu::new_owned(inputs);
    menu.populate_replay_listbox();
    menu.write_entries_to_listbox(list_box);
}

/// Key codes for keyboard input
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Escape,
    Enter,
    Up,
    Down,
    Other(u8),
}

/// Key states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Down,
    Up,
}

/// Parse ASCII string to game info
///
/// Matches C++ GameInfo parsing logic
pub fn parse_ascii_string_to_game_info(game_info: &mut ReplayGameInfo, options: &str) -> bool {
    let policy = ReplayMenuMetadataPolicy::capture_application();
    parse_ascii_string_to_game_info_with_policy(game_info, options, &policy)
}

pub(crate) fn parse_ascii_string_to_game_info_with_policy(
    game_info: &mut ReplayGameInfo,
    options: &str,
    policy: &ReplayMenuMetadataPolicy,
) -> bool {
    let Some(metadata) = recorder::decode_replay_menu_metadata(options, policy.limits) else {
        return false;
    };
    // `decode_replay_menu_metadata` already reconstructs `dir\leaf\leaf.map`
    // like C++ `ParseAsciiStringToGameInfo`; swap extension only if a custom
    // policy requests one other than `.map`.
    let ext = policy.map_extension.trim_start_matches('.');
    let map = if ext.eq_ignore_ascii_case("map") || ext.is_empty() {
        metadata.map
    } else if let Some(stem) = metadata.map.strip_suffix(".map") {
        format!("{stem}.{ext}")
    } else {
        metadata.map
    };
    let mut candidate = ReplayGameInfo::new();
    candidate.set_map(map);
    for index in 0..MAX_SLOTS {
        let mut slot = GameSlot::new();
        if let Some(decoded) = metadata.slots.get(index) {
            slot.state = if decoded.is_human {
                SlotState::Player
            } else if decoded.is_occupied {
                match decoded.ai_difficulty {
                    1 => SlotState::EasyAI,
                    3 => SlotState::BrutalAI,
                    _ => SlotState::MedAI,
                }
            } else if decoded.is_open {
                SlotState::Open
            } else {
                SlotState::Closed
            };
            slot.name = if decoded.is_human {
                decoded.name.clone()
            } else {
                policy.slot_labels[match slot.state {
                    SlotState::Open => 0,
                    SlotState::Closed => 1,
                    SlotState::EasyAI => 2,
                    SlotState::MedAI => 3,
                    SlotState::BrutalAI => 4,
                    SlotState::Player => 0,
                }]
                .clone()
            };
            slot.color = decoded.color;
            slot.start_pos = decoded.start_pos;
            slot.player_template = decoded.player_template;
            slot.team_number = decoded.team;
            slot.ip = decoded.ip;
            let Ok(port) = u16::try_from(decoded.port) else {
                return false;
            };
            slot.port = port;
        }
        candidate.set_slot(index, slot);
    }
    *game_info = candidate;
    true
}

/// Get Unicode time buffer from system time
///
/// Matches C++ getUnicodeTimeBuffer function
pub fn get_unicode_time_buffer(time_val: &SystemTimeValue) -> String {
    time_val.to_display_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_replay_header_creation() {
        crate::test_support::ensure_ambient_host();
        let header = ReplayHeader::new();
        assert_eq!(header.filename, "");
        assert!(!header.for_playback);
        assert_eq!(header.local_player_index, -1);
        assert_eq!(header.player_discons.len(), MAX_SLOTS);
    }

    #[test]
    fn test_replay_header_duration() {
        crate::test_support::ensure_ambient_host();
        let mut header = ReplayHeader::new();
        header.start_time = 1000;
        header.end_time = 1180;

        assert_eq!(header.get_duration_seconds(), 180);
        assert_eq!(header.format_duration(), "3:00");
    }

    #[test]
    fn test_replay_header_fps() {
        crate::test_support::ensure_ambient_host();
        let mut header = ReplayHeader::new();
        header.start_time = 0;
        header.end_time = 100;
        header.frame_duration = 3000;

        let fps = header.calculate_fps();
        assert_eq!(fps, 30.0);
    }

    #[test]
    fn test_replay_header_version_compatibility() {
        crate::test_support::ensure_ambient_host();
        let mut header = ReplayHeader::new();
        header.version_string = "1.0".to_string();
        header.version_number = 100;
        header.exe_crc = 0x12345678;
        header.ini_crc = 0x87654321;

        assert!(header.is_version_compatible("1.0", 100, 0x12345678, 0x87654321));
        assert!(!header.is_version_compatible("1.1", 100, 0x12345678, 0x87654321));
        assert!(!header.is_version_compatible("1.0", 101, 0x12345678, 0x87654321));
    }

    #[test]
    fn test_replay_header_display_color() {
        crate::test_support::ensure_ambient_host();
        let mut header = ReplayHeader::new();
        header.version_string = "1.0".to_string();
        header.version_number = 100;
        header.exe_crc = 0x12345678;
        header.ini_crc = 0x87654321;
        header.local_player_index = 0; // Multiplayer

        let color = header.get_display_color("1.0", 100, 0x12345678, 0x87654321);
        assert_eq!(color, Color::white());

        let color = header.get_display_color("1.1", 100, 0x12345678, 0x87654321);
        assert_eq!(color, Color::gray());
    }

    #[test]
    fn test_replay_game_info_creation() {
        crate::test_support::ensure_ambient_host();
        let game_info = ReplayGameInfo::new();
        assert_eq!(game_info.map_name, "");
        assert_eq!(game_info.game_mode, 0);
    }

    #[test]
    fn test_replay_game_info_slots() {
        crate::test_support::ensure_ambient_host();
        let mut game_info = ReplayGameInfo::new();

        let slot = game_info.get_slot(0);
        assert!(slot.is_some());

        let slot = game_info.get_slot(MAX_SLOTS);
        assert!(slot.is_none());

        let new_slot = GameSlot::new();
        game_info.set_slot(0, new_slot);
    }

    #[test]
    fn test_replay_menu_creation() {
        crate::test_support::ensure_ambient_host();
        let menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());

        assert_eq!(menu.selected_index, -1);
        assert_eq!(menu.replay_list.len(), 0);
        assert!(!menu.is_shutting_down);
    }

    #[test]
    fn test_replay_menu_flags() {
        crate::test_support::ensure_ambient_host();
        let mut menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());

        assert!(!menu.call_delete);
        assert!(!menu.call_copy);

        menu.delete_replay_flag();
        assert!(menu.call_delete);

        menu.copy_replay_flag();
        assert!(menu.call_copy);
    }

    #[test]
    fn test_replay_list_entry_creation() {
        crate::test_support::ensure_ambient_host();
        let entry = ReplayListEntry::new(
            "Test Replay".to_string(),
            "2024-01-01".to_string(),
            "1.0".to_string(),
            "TestMap".to_string(),
            Color::white(),
            "test.rep".to_string(),
        );

        assert_eq!(entry.name, "Test Replay");
        assert_eq!(entry.map, "TestMap");
        assert_eq!(entry.filename, "test.rep");
    }

    #[test]
    fn replay_filename_lookup_uses_stored_filename_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());
        menu.replay_list.push(ReplayListEntry::new(
            "HeaderReplayName".to_string(),
            "2024-01-01".to_string(),
            "1.0".to_string(),
            "TestMap".to_string(),
            Color::white(),
            "ActualFileName.rep".to_string(),
        ));

        assert_eq!(
            menu.get_replay_filename_from_listbox(0),
            "ActualFileName.rep"
        );
    }

    #[test]
    fn replay_display_name_is_derived_from_filename_like_cpp() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            ReplayMenu::replay_display_name_from_filename("ActualFileName.rep", ".rep"),
            "ActualFileName"
        );
        assert_eq!(
            ReplayMenu::replay_display_name_from_filename("HeaderNameWasDifferent.rep", ".rep"),
            "HeaderNameWasDifferent"
        );
    }

    #[test]
    fn replay_time_display_is_time_of_day_only_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let time = SystemTimeValue {
            year: 2003,
            month: 11,
            day: 20,
            hour: 16,
            minute: 35,
            second: 58,
        };
        let display = time.to_display_string();
        assert!(!display.contains("2003"), "date leaked into replay time: {display}");
        assert!(!display.contains("58"), "seconds leaked into replay time: {display}");
    }

    #[test]
    fn test_color_creation() {
        crate::test_support::ensure_ambient_host();
        let white = Color::white();
        assert_eq!(white.r, 255);
        assert_eq!(white.g, 255);
        assert_eq!(white.b, 255);
        assert_eq!(white.a, 255);

        let gray = Color::gray();
        assert_eq!(gray.r, 128);
        assert_eq!(gray.g, 128);
        assert_eq!(gray.b, 128);
    }

    #[test]
    fn last_replay_filename_defaults_to_00000000() {
        crate::test_support::ensure_ambient_host();
        let menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());
        assert_eq!(menu.last_replay_filename, "00000000");
    }

    #[test]
    fn replay_replacement_preserves_existing_copy_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("source.rep");
        let destination = dir.path().join("saved.rep");
        fs::write(&destination, b"old").unwrap();
        assert!(copy_replay_file(&original, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        fs::write(&original, b"entire new recording").unwrap();
        copy_replay_file(&original, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"entire new recording");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn named_replay_matching_last_label_keeps_its_own_file() {
        crate::test_support::ensure_ambient_host();
        let dir = tempfile::tempdir().unwrap();
        let mut menu = ReplayMenu::new(dir.path().into(), ".rep".into());
        for file in ["Last Replay.rep", "00000000.rep"] {
            fs::write(dir.path().join(file), b"fixture").unwrap();
            menu.replay_list.push(ReplayListEntry::new(
                GameText::fetch("GUI:LastReplay"), String::new(), String::new(),
                String::new(), Color::white(), file.to_owned(),
            ));
        }
        menu.set_selected_index(0);
        let file = menu.selected_replay_filename().unwrap();
        assert_eq!(file, "Last Replay.rep");
        menu.set_selected_index(1);
        menu.apply_file_action(&file, true).unwrap();
        assert!(!dir.path().join(file).exists());
        assert!(dir.path().join("00000000.rep").exists());
        assert_eq!(menu.get_selected_index(), -1);
    }

    #[test]
    fn last_replay_display_and_filename_roundtrip() {
        crate::test_support::ensure_ambient_host();
        let mut menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());
        menu.replay_list.push(ReplayListEntry::new(
            GameText::fetch("GUI:LastReplay"),
            "2026-03-11".to_string(),
            "1.0".to_string(),
            "TestMap".to_string(),
            Color::white(),
            "00000000.rep".to_string(),
        ));
        assert_eq!(menu.get_replay_filename_from_listbox(0), "00000000.rep");
    }

    #[test]
    fn system_time_to_value_uses_real_local_calendar() {
        crate::test_support::ensure_ambient_host();
        let now = SystemTime::now();
        let value = system_time_to_value(now);
        assert_ne!(value.year, 2001, "must not freeze the calendar at 2001");
        assert!(value.year >= 2024);
        assert!((1..=12).contains(&value.month));
        assert!((1..=31).contains(&value.day));
    }

    #[test]
    fn replay_menu_version_matches_the_version_and_global_crc() {
        crate::test_support::ensure_ambient_host();
        let menu = ReplayMenu::new(PathBuf::from("/replays"), ".rep".to_string());
        let version = game_engine::common::version::get_version();
        assert_eq!(menu.current_version, version.get_unicode_version());
        assert_eq!(menu.current_version_number, version.get_version_number());
        assert_ne!(menu.current_version_number, 100);
    }

    #[test]
    fn replay_map_display_name_uses_cache_or_leaf() {
        crate::test_support::ensure_ambient_host();
        let cache = crate::map_util::MapCache::default();
        assert_eq!(
            ReplayMenu::replay_map_display_name(r"maps\alpine_war\alpine_war.map", &cache),
            "alpine_war.map"
        );
        assert_eq!(
            ReplayMenu::replay_map_display_name("Maps/Tournament Desert", &cache),
            "Tournament Desert"
        );
        assert_eq!(ReplayMenu::replay_map_display_name("", &cache), "");
    }

    #[test]
    fn owned_replay_map_caches_keep_same_path_metadata_independent() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::ini::ini_map_cache::UnicodeString;
        let mut owner_cache = crate::map_util::MapCache::new_owned();
        let mut peer_cache = crate::map_util::MapCache::new_owned();
        let path = "maps/owned_peak/owned_peak.map".to_string();
        for (cache, display) in [(&mut owner_cache, "Owner Peak"), (&mut peer_cache, "Peer Peak")] {
            let mut metadata = game_engine::common::ini::ini_map_cache::MapMetaData::default();
            metadata.file_name = path.clone();
            metadata.display_name = UnicodeString::from_string(display.to_string());
            cache.insert_map_metadata_for_tests(path.clone(), metadata);
        }
        assert_eq!(
            ReplayMenu::replay_map_display_name(&path, &owner_cache),
            "Owner Peak"
        );
        assert_eq!(
            ReplayMenu::replay_map_display_name(&path, &peer_cache),
            "Peer Peak"
        );
    }
}

#[cfg(test)]
#[path = "replay_metadata_tests.rs"]
mod replay_metadata_tests;
