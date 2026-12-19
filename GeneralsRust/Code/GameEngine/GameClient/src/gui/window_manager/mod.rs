//! WindowManager Implementation
//!
//! This module provides the `WindowManager` struct, which serves as the central coordinator
//! for the entire windowing system. It manages window creation, destruction, event routing,
//! focus handling, modal dialogs, and drawing operations.

#![allow(unused_imports)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::gui::gadgets::{
    CheckBox, ComboBox, HorizontalSlider, ListBox, ProgressBar, PushButton, RadioButton,
    RadioButtonGroup, StaticText, TabControl, TextEntry, VerticalSlider,
};

use crate::gui::game_window::*;

use crate::gui::game_window_transitions::GameWindowTransitionsHandler;
use crate::gui::w3d_gadget_draw::{
    w3d_cameo_movie_draw, w3d_clock_draw, w3d_command_bar_background_draw,
    w3d_command_bar_foreground_draw, w3d_command_bar_gen_exp_draw, w3d_command_bar_grid_draw,
    w3d_command_bar_help_popup_draw, w3d_command_bar_top_draw, w3d_credits_menu_draw,
    w3d_draw_map_preview, w3d_gadget_check_box_draw, w3d_gadget_check_box_image_draw,
    w3d_gadget_combo_box_draw, w3d_gadget_combo_box_image_draw, w3d_gadget_horizontal_slider_draw,
    w3d_gadget_horizontal_slider_image_draw, w3d_gadget_horizontal_slider_image_draw_a,
    w3d_gadget_horizontal_slider_image_draw_b, w3d_gadget_list_box_draw,
    w3d_gadget_list_box_image_draw, w3d_gadget_progress_bar_draw,
    w3d_gadget_progress_bar_image_draw, w3d_gadget_progress_bar_image_draw_a,
    w3d_gadget_push_button_draw, w3d_gadget_push_button_image_draw, w3d_gadget_radio_button_draw,
    w3d_gadget_radio_button_image_draw, w3d_gadget_static_text_draw,
    w3d_gadget_static_text_image_draw, w3d_gadget_tab_control_draw,
    w3d_gadget_tab_control_image_draw, w3d_gadget_text_entry_draw,
    w3d_gadget_text_entry_image_draw, w3d_gadget_vertical_slider_draw,
    w3d_gadget_vertical_slider_image_draw, w3d_left_hud_draw,
    w3d_main_menu_button_drop_shadow_draw, w3d_main_menu_draw, w3d_main_menu_four_draw,
    w3d_main_menu_map_border, w3d_main_menu_random_text_draw, w3d_metal_bar_menu_draw, w3d_no_draw,
    w3d_power_draw, w3d_power_draw_a, w3d_right_hud_draw, w3d_shell_menu_scheme_draw,
    w3d_thin_border_draw,
};

use crate::gui::window_script::{
    TabControlData as ScriptTabControlData, WindowDefinition, WindowLayoutDefinition,
    parse_window_script,
};

use crate::game_text::GameText;
use crate::gui::callbacks::menu_callbacks::MenuCallbacks;
use crate::gui::callbacks::{
    beacon_window_input, challenge_menu_init, challenge_menu_input, challenge_menu_shutdown,
    challenge_menu_system, challenge_menu_update, difficulty_select_init, difficulty_select_input,
    difficulty_select_system, download_menu_init, download_menu_input, download_menu_shutdown,
    download_menu_system, download_menu_update, game_info_window_init, game_info_window_system,
    generals_exp_points_input, generals_exp_points_system, ime_candidate_main_draw,
    ime_candidate_text_area_draw, ime_candidate_window_input, ime_candidate_window_system,
    in_game_popup_message_init, in_game_popup_message_input,
    in_game_popup_message_system_with_sink, keyboard_options_menu_init,
    keyboard_options_menu_input, keyboard_options_menu_shutdown, keyboard_options_menu_system,
    keyboard_options_menu_update, lan_game_options_menu_init, lan_game_options_menu_input,
    lan_game_options_menu_shutdown, lan_game_options_menu_system, lan_game_options_menu_update,
    lan_map_select_menu_init, lan_map_select_menu_input, lan_map_select_menu_shutdown,
    lan_map_select_menu_system, lan_map_select_menu_update, network_direct_connect_init,
    network_direct_connect_input, network_direct_connect_shutdown, network_direct_connect_system,
    network_direct_connect_update, popup_buddy_notification_system, popup_communicator_init,
    popup_communicator_input, popup_communicator_shutdown, popup_communicator_system,
    popup_communicator_update, popup_host_game_init, popup_host_game_input, popup_host_game_system,
    popup_host_game_update, popup_join_game_init, popup_join_game_input, popup_join_game_system,
    popup_ladder_select_init, popup_ladder_select_input, popup_ladder_select_shutdown,
    popup_ladder_select_system, popup_ladder_select_update, popup_player_info_init,
    popup_player_info_input, popup_player_info_shutdown, popup_player_info_system,
    popup_player_info_update, popup_replay_init, popup_replay_input, popup_replay_shutdown,
    popup_replay_system, popup_replay_update, quit_menu_system, rc_game_details_menu_init,
    rc_game_details_menu_system, replay_menu_init, replay_menu_input, replay_menu_shutdown,
    replay_menu_system, replay_menu_update, save_load_menu_full_screen_init, save_load_menu_init,
    save_load_menu_input, save_load_menu_shutdown, save_load_menu_system, save_load_menu_update,
    score_screen_init, score_screen_input, score_screen_shutdown, score_screen_system,
    score_screen_update, skirmish_game_options_menu_init, skirmish_game_options_menu_input,
    skirmish_game_options_menu_shutdown, skirmish_game_options_menu_system,
    skirmish_game_options_menu_update, skirmish_map_select_menu_init,
    skirmish_map_select_menu_input, skirmish_map_select_menu_shutdown,
    skirmish_map_select_menu_system, skirmish_map_select_menu_update, wol_buddy_overlay_init,
    wol_buddy_overlay_input, wol_buddy_overlay_rc_menu_init, wol_buddy_overlay_rc_menu_system,
    wol_buddy_overlay_shutdown, wol_buddy_overlay_system, wol_buddy_overlay_update,
    wol_custom_score_screen_init, wol_custom_score_screen_input, wol_custom_score_screen_shutdown,
    wol_custom_score_screen_system, wol_custom_score_screen_update, wol_game_setup_menu_init,
    wol_game_setup_menu_input, wol_game_setup_menu_shutdown, wol_game_setup_menu_system,
    wol_game_setup_menu_update, wol_ladder_screen_init, wol_ladder_screen_input,
    wol_ladder_screen_shutdown, wol_ladder_screen_system, wol_ladder_screen_update,
    wol_lobby_menu_init, wol_lobby_menu_input, wol_lobby_menu_shutdown, wol_lobby_menu_system,
    wol_lobby_menu_update, wol_locale_select_init, wol_locale_select_input,
    wol_locale_select_shutdown, wol_locale_select_system, wol_locale_select_update,
    wol_login_menu_init, wol_login_menu_input, wol_login_menu_shutdown, wol_login_menu_system,
    wol_login_menu_update, wol_map_select_menu_init, wol_map_select_menu_input,
    wol_map_select_menu_shutdown, wol_map_select_menu_system, wol_map_select_menu_update,
    wol_message_window_init, wol_message_window_input, wol_message_window_shutdown,
    wol_message_window_system, wol_message_window_update, wol_qm_score_screen_init,
    wol_qm_score_screen_input, wol_qm_score_screen_shutdown, wol_qm_score_screen_system,
    wol_qm_score_screen_update, wol_quick_match_menu_init, wol_quick_match_menu_input,
    wol_quick_match_menu_shutdown, wol_quick_match_menu_system, wol_quick_match_menu_update,
    wol_status_menu_init, wol_status_menu_input, wol_status_menu_shutdown, wol_status_menu_system,
    wol_status_menu_update, wol_welcome_menu_init, wol_welcome_menu_input,
    wol_welcome_menu_shutdown, wol_welcome_menu_system, wol_welcome_menu_update,
};
use crate::gui::MAX_DRAW_DATA;

use crate::gui::header_template::get_header_template_manager;
use game_engine::common::name_key_generator::{NAMEKEY_MAX, NameKeyGenerator};
use game_engine::common::system::{file::FileAccess, file_system::get_file_system};
use log::warn;

mod control_bar_dispatch;
mod create_destroy;
mod draw;
mod focus_tab;
mod gadgets;
mod hierarchy;
pub(crate) use hierarchy::lookup_window_chain;
mod input;
mod layout;
mod layout_load;
mod messages;
mod modal;
mod reentry;
mod menu_shell_flags;
mod script_callbacks;
mod script_message_window;
pub use script_message_window::OutcomeBanner;
mod transition_access;
mod types;
pub(crate) use transition_access::TransitionWindowAccess;
mod wnd_parse;

pub use control_bar_dispatch::{CameraOptionsInputContext, ControlBarInputContext};
pub use layout::{WindowLayout, WindowLayoutInfo};
pub use menu_shell_flags::MenuShellFlags;
pub use reentry::{
    WindowManagerOwner, WindowManagerReceipt, WindowMouseFacts,
    dispatch_os_key_to_window_manager_for_owner,
    dispatch_os_key_to_window_manager_with_control_bar_for_owner,
    dispatch_os_mouse_to_window_manager_for_owner,
    dispatch_os_mouse_to_window_manager_with_control_bar_for_owner,
};
pub use types::{CaptureFlags, ModalWindow, TabDirection};

pub(crate) use reentry::apply_w3d_main_menu_runtime_draw_overrides;
pub(crate) use wnd_parse::{
    apply_window_status_to_widget, apply_window_widget_data, create_widget_for_style, is_none_callback_name,
    map_window_message_to_main_menu, resolve_window_script_path, style_for_window_type,
};

pub(crate) fn with_arc_write<T, R>(
    lock: &Arc<std::sync::RwLock<T>>,
    f: impl FnOnce(&mut T) -> R,
) -> R {
    let mut guard = match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    f(&mut *guard)
}

pub(crate) fn as_any_ref(user_data: Option<&mut dyn std::any::Any>) -> Option<&dyn std::any::Any> {
    user_data.map(|data| data as &dyn std::any::Any)
}

impl WindowManager {
    /// Returns the previous caret-blink phase and advances it (wrapping `u8`).
    pub(crate) fn next_text_entry_draw_count(&self) -> u8 {
        let current = self.text_entry_draw_cnt.get();
        self.text_entry_draw_cnt.set(current.wrapping_add(1));
        current
    }
}

type WindowLayoutSource = dyn Fn(&str) -> Result<Option<String>, String>;

/// Main WindowManager struct
pub struct WindowManager {
    pub(crate) hot_keys: crate::message_stream::hot_key::HotKeyManager,
    pub(crate) replay_menu:
        Option<Rc<RefCell<crate::gui::callbacks::replay_menu::ReplayMenuState>>>,
    /// Non-owning C++ `ScriptActions::m_messageWindow` equivalent. The actual
    /// target remains owned by this manager's window registry/layout.
    script_message_window: Option<Weak<RefCell<GameWindow>>>,
    native_layouts_only: bool,
    host_draws_outcomes: bool,
    script_banner: Option<Box<script_message_window::ScriptBanner>>,
    /// C++ `TheGameText` of the GameClient that owns this manager.
    game_text: Option<std::sync::Arc<std::sync::RwLock<GameText>>>,
    /// Owning client's Skirmish / LAN `GameInfo` lobbies for C++ `TheGameInfo`
    /// lookups (e.g. `ControlBar::populateObserverList`).
    skirmish_setup:
        Option<std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>>,
    lan_setup: Option<std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>>>,
    /// C++ W3DTextEntry `static Byte drawCnt` caret-blink phase, per manager.
    text_entry_draw_cnt: Cell<u8>,
    // Window lists
    root_windows: Vec<Rc<RefCell<GameWindow>>>,
    window_by_id: HashMap<WindowId, Weak<RefCell<GameWindow>>>,
    destroy_queue: VecDeque<Rc<RefCell<GameWindow>>>,

    // Focus and input handling
    keyboard_focus: Option<Weak<RefCell<GameWindow>>>,
    pending_focus: Option<WindowId>,
    mouse_capture: Option<Weak<RefCell<GameWindow>>>,
    current_mouse_region: Option<Weak<RefCell<GameWindow>>>,
    grab_window: Option<Weak<RefCell<GameWindow>>>,
    lone_window: Option<Weak<RefCell<GameWindow>>>,

    // Modal windows
    modal_stack: Option<Box<ModalWindow>>,

    // Tab handling
    tab_list: Vec<Weak<RefCell<GameWindow>>>,

    // Capture state
    capture_flags: CaptureFlags,
    /// GUI sounds the transitions stepped by [`Self::update`] asked for; that
    /// same update plays them in this manager's client engine (transitions
    /// only advance frames there).
    transition_sounds: Vec<&'static str>,

    // Layouts
    layouts: Vec<Rc<RefCell<WindowLayout>>>,
    layout_source: Option<Box<WindowLayoutSource>>,

    // Statistics
    window_count: usize,
    #[cfg(test)]
    test_window_limit: Option<usize>,
    next_window_id: WindowId,

    // Screen size for layout scaling (defaults to 800x600)
    screen_size: (i32, i32),

    // Radio button groups keyed by .wnd group id
    radio_groups: HashMap<u32, RadioButtonGroup>,

    // Window transition handler (WindowTransitions.ini)
    transitions: GameWindowTransitionsHandler,
}

impl WindowManager {
    fn generate_window_id(&mut self) -> WindowId {
        let id = self.next_window_id;
        self.next_window_id = id.checked_add(1).expect("generated window IDs exhausted");
        id
    }

    pub(crate) fn attach_observer_lobbies(
        &mut self,
        skirmish_setup: std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>,
        lan_setup: std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>>,
    ) {
        self.skirmish_setup = Some(skirmish_setup);
        self.lan_setup = Some(lan_setup);
    }

    /// C++ `TheGameInfo->getConstSlot(button_index)` team lookup for observer
    /// player lists (`ControlBarObserver.cpp:211-219`). Returns `(is_ai, team_number)`
    /// from the owning client's active LAN or Skirmish lobby slot when occupied.
    pub(crate) fn observer_slot_team(&self, slot_index: usize) -> Option<(bool, i32)> {
        if let Some(lan) = &self.lan_setup
            && let Ok(guard) = lan.lock()
        {
            let info = guard.game_info();
            if info.is_in_game()
                && let Some(slot) = info.get_slot(slot_index)
                && slot.is_occupied()
            {
                return Some((slot.is_ai(), slot.get_team_number()));
            }
        }
        if let Some(skirmish) = &self.skirmish_setup
            && let Ok(guard) = skirmish.lock()
            && let Some(slot) = guard.lobby().get_slot(slot_index)
            && slot.is_occupied()
        {
            return Some((slot.is_ai(), slot.get_team_number()));
        }
        None
    }

    /// Install the receiving menu policy before loading ReplayMenu.wnd. No
    /// Recorder handle or borrowed owner is retained by the window tree.
    pub fn configure_replay_menu_owned(
        &mut self,
        inputs: crate::gui::shell::replay_menu::ReplayMenuInputs,
    ) {
        if let Some(state) = self.replay_menu.as_ref() {
            if let Err(error) = state.borrow_mut().refresh_receiving_policy(&inputs) {
                log::warn!("Cannot re-admit ReplayMenu policy: {error}");
            }
            return;
        }
        self.replay_menu = Some(Rc::new(RefCell::new(
            crate::gui::callbacks::replay_menu::ReplayMenuState::new_owned(inputs),
        )));
    }

    pub(crate) fn replay_menu_state(
        &mut self,
    ) -> Rc<RefCell<crate::gui::callbacks::replay_menu::ReplayMenuState>> {
        self.replay_menu
            .get_or_insert_with(|| {
                Rc::new(RefCell::new(
                    crate::gui::callbacks::replay_menu::ReplayMenuState::new(),
                ))
            })
            .clone()
    }

    /// Create a new WindowManager
    pub(crate) fn owns_window_identity(&self, target: &Rc<RefCell<GameWindow>>) -> bool {
        fn contains(windows: &[Rc<RefCell<GameWindow>>], target: &Rc<RefCell<GameWindow>>) -> bool {
            windows.iter().any(|window| {
                Rc::ptr_eq(window, target) || contains(window.borrow().children(), target)
            })
        }
        contains(&self.root_windows, target)
    }

    /// Bind the owning client's text catalog (C++ `TheGameText`).
    pub fn admit_game_text(&mut self, store: std::sync::Arc<std::sync::RwLock<GameText>>) {
        self.game_text = Some(store);
    }

    /// Read a WND script or a companion definition from this client's mounts.
    pub(crate) fn read_ui_definition(&self, path: &str) -> Result<Option<String>, String> {
        self.layout_source.as_ref().map_or(Ok(None), |read| read(path))
    }

    /// Bind the receiving client's virtual file reader for authored UI definitions.
    pub fn bind_layout_source(
        &mut self,
        source: impl Fn(&str) -> Result<Option<String>, String> + 'static,
    ) {
        self.layout_source = Some(Box::new(source));
    }

    /// C++ `TheGameText->fetch(key)` of the owning client; a manager bound to
    /// no client has no strings (GameText.cpp missing-label text).
    pub fn fetch_game_text(&self, key: &str) -> String {
        match self.game_text.as_deref() {
            Some(store) => {
                let mut guard = match store.write() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.fetch_owned(key)
            }
            None => format!("MISSING: '{}'", key.trim()),
        }
    }

    pub fn new() -> Self {
        Self {
            hot_keys: Default::default(),
            replay_menu: None,
            script_message_window: None,
            native_layouts_only: false,
            host_draws_outcomes: false,
            script_banner: None,
            game_text: None,
            skirmish_setup: None,
            lan_setup: None,
            text_entry_draw_cnt: Cell::new(0),
            root_windows: Vec::new(),
            window_by_id: HashMap::new(),
            destroy_queue: VecDeque::new(),
            keyboard_focus: None,
            pending_focus: None,
            mouse_capture: None,
            current_mouse_region: None,
            grab_window: None,
            lone_window: None,
            modal_stack: None,
            tab_list: Vec::new(),
            capture_flags: CaptureFlags::empty(),
            transition_sounds: Vec::new(),
            layouts: Vec::new(),
            layout_source: None,
            window_count: 0,
            #[cfg(test)]
            test_window_limit: None,
            // Authored WND names use NameKeyGenerator's lower range.
            next_window_id: NAMEKEY_MAX as WindowId,
            screen_size: (800, 600),
            radio_groups: HashMap::new(),
            transitions: GameWindowTransitionsHandler::new(),
        }
    }

    fn read_mounted_window_transitions() -> Option<String> {
        let file_system = get_file_system();
        let mut file_system = file_system.lock().ok()?;

        for candidate in ["Data/INI/WindowTransitions.ini", "WindowTransitions.ini"] {
            let Some(mut file) =
                file_system.open_file(candidate, FileAccess::READ.combine(FileAccess::BINARY))
            else {
                continue;
            };
            if let Ok(contents) = file.read_entire_and_close().and_then(|bytes| {
                String::from_utf8(bytes).map_err(std::io::Error::other)
            }) {
                return Some(contents);
            }
        }

        None
    }

    /// Set the current screen size for layout scaling.
    pub fn set_screen_size(&mut self, width: i32, height: i32) {
        if width > 0 && height > 0 {
            self.screen_size = (width, height);
            self.transitions.set_screen_size(width, height);
        }
    }

    /// Get the current screen size used for layout scaling.
    pub fn screen_size(&self) -> (i32, i32) {
        self.screen_size
    }

    /// Give isolated unit fixtures the authored transitions without relying on
    /// Cargo's temporary process CWD or asset-archive state.
    #[cfg(test)]
    pub(crate) fn init_with_transition_ini_for_test(&mut self, contents: &str) {
        self.transitions.init_with_contents_for_test(contents);
    }

    /// Initialize the window manager
    pub fn init(&mut self) {
        self.transitions.init();
        let default_path = "Data/INI/WindowTransitions.ini";
        if Path::new(default_path).exists() {
            self.transitions.load(default_path);
            return;
        }

        let fallback_paths = [
            "windows_game/extracted_big_files_v2/INI/WindowTransitions.ini",
            "windows_game/extracted_big_files/INIZH/Data/INI/WindowTransitions.ini",
            "../windows_game/extracted_big_files_v2/INI/WindowTransitions.ini",
            "../windows_game/extracted_big_files/INIZH/Data/INI/WindowTransitions.ini",
        ];
        for path in fallback_paths {
            if Path::new(path).exists() {
                log::info!(
                    "WindowTransitions.ini not found at {}; using fallback {}",
                    default_path,
                    path
                );
                self.transitions.load(path);
                return;
            }

            if let Ok(cwd) = std::env::current_dir() {
                for ancestor in cwd.ancestors() {
                    let candidate = ancestor.join(path);
                    if candidate.exists() {
                        log::info!(
                            "WindowTransitions.ini not found at {}; using fallback {}",
                            default_path,
                            candidate.display()
                        );
                        self.transitions.load(candidate.to_string_lossy().as_ref());
                        return;
                    }
                }
            }
        }

        if let Some(contents) = Self::read_mounted_window_transitions() {
            log::info!("Loading WindowTransitions.ini from the mounted filesystem");
            self.transitions.load_contents(&contents);
            return;
        }

        log::warn!(
            "WindowTransitions.ini not found (searched {}, fallback paths unavailable)",
            default_path
        );
    }

    /// Reset the window manager (destroy all windows)
    pub fn reset(&mut self, effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
        self.destroy_all_windows(effects);
        self.hot_keys.reset();
        self.layouts.clear();
        self.tab_list.clear();
        self.modal_stack = None;
        self.keyboard_focus = None;
        self.mouse_capture = None;
        self.current_mouse_region = None;
        self.grab_window = None;
        self.lone_window = None;
        self.capture_flags = CaptureFlags::empty();
        self.transitions.reset();
    }

    /// Update the window manager (process destroy queue, etc.)
    pub fn update(&mut self, effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
        self.process_destroy_queue(effects);
        if let Some(id) = self.pending_focus.take() {
            if let Some(window) = self.get_window_by_id(id) {
                let _ = self.set_focus(Some(&window), effects);
            }
        }
        {
            let (transitions, mut window_access) = self.transition_parts(None);
            transitions.update(&mut window_access);
        }
        for sound in std::mem::take(&mut self.transition_sounds) {
            effects.play_gui_sound(sound);
        }
        self.sync_widget_states();
    }

    fn sync_widget_states(&mut self) {
        for window in &self.root_windows {
            Self::sync_widget_states_recursive(window);
        }
    }

    fn sync_widget_states_recursive(window: &Rc<RefCell<GameWindow>>) {
        {
            let mut win = window.borrow_mut();
            if win.needs_periodic_widget_state_sync() {
                win.sync_state_from_widget();
            }
        }
        let children = window.borrow().children().to_vec();
        for child in children {
            Self::sync_widget_states_recursive(&child);
        }
    }
}

impl Default for WindowManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod control_bar_dispatch_tests;

#[cfg(test)]
#[path = "replay_menu_input_tests.rs"]
mod replay_menu_input_tests;

#[cfg(test)]
mod receiving_key_delivery_tests;

pub use reentry::dispatch_translated_window_input_for_owner;

pub(crate) use reentry::opaque_window_at_screen;

impl WindowManager {
    /// Test-only create that owns a temporary WindowEventEffects on the stack.
    pub fn test_create_window(
        &mut self,
        parent: Option<&Rc<RefCell<GameWindow>>>,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> WindowResult<Rc<RefCell<GameWindow>>> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.create_window(parent, x, y, width, height, effects)
        })
    }

    pub fn test_destroy_all_windows(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.destroy_all_windows(effects);
        });
    }

    pub fn test_update(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.update(effects);
        });
    }

    pub fn test_reset(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.reset(effects);
        });
    }

    pub fn test_set_focus(
        &mut self,
        window: Option<&Rc<RefCell<GameWindow>>>,
    ) -> WindowResult<()> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| self.set_focus(window, effects))
    }



    pub(crate) fn test_create_window_from_definition(
        &mut self,
        window_def: &crate::gui::window_script::WindowDefinition,
        parent: Option<&Rc<RefCell<GameWindow>>>,
        layout: &Rc<RefCell<WindowLayout>>,
        layout_def: &crate::gui::window_script::WindowLayoutDefinition,
        info: &mut WindowLayoutInfo,
    ) -> WindowResult<Rc<RefCell<GameWindow>>> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.create_window_from_definition(
                window_def, parent, layout, layout_def, info, effects,
            )
        })
    }

    pub(crate) fn test_create_slider_thumb_child(
        &mut self,
        slider: &Rc<RefCell<GameWindow>>,
        layout: &crate::gui::window_script::WindowLayoutDefinition,
    ) -> WindowResult<()> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.create_slider_thumb_child(slider, layout, effects)
        })
    }


    pub fn test_flush_destroy_queue(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.flush_destroy_queue(effects);
        });
    }

    pub fn test_create_windows_from_script(
        &mut self,
        filename: &str,
    ) -> WindowResult<WindowLayoutInfo> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.create_windows_from_script(filename, effects)
        })
    }

    pub fn test_destroy_script_message_window(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.destroy_script_message_window(effects);
        });
    }

    pub fn test_process_key_event(
        &mut self,
        key: u8,
        state: u8,
    ) -> WindowInputReturnCode {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| self.process_key_event(key, state, effects))
    }

    pub fn test_process_mouse_event_with_delta(
        &mut self,
        msg: WindowMessage,
        x: i32,
        y: i32,
        data: WindowMsgData,
        mouse_delta: Option<(i32, i32)>,
    ) -> WindowInputReturnCode {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.process_mouse_event_with_delta(msg, x, y, data, mouse_delta, effects)
        })
    }

    pub fn test_set_lone_window(
        &mut self,
        window: Option<&Rc<RefCell<GameWindow>>>,
    ) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.set_lone_window(window, effects);
        });
    }

    pub fn test_navigate_tab(&mut self, direction: TabDirection) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.navigate_tab(direction, effects);
        });
    }

    pub fn test_create_window_with_id(
        &mut self,
        parent: Option<&Rc<RefCell<GameWindow>>>,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        window_id: WindowId,
    ) -> WindowResult<Rc<RefCell<GameWindow>>> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.create_window_with_id(parent, x, y, width, height, window_id, effects)
        })
    }

    pub fn test_process_mouse_event(
        &mut self,
        msg: WindowMessage,
        x: i32,
        y: i32,
        data: WindowMsgData,
    ) -> WindowInputReturnCode {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.process_mouse_event(msg, x, y, data, effects)
        })
    }
}
