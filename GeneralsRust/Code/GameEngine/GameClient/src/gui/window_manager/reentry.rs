//! Receiving owner callback queues and explicit OS input dispatch.
#![allow(unused_imports)]

use crate::gui::game_window::*;
use crate::gui::load_screen::{LoadScreenPreludeOutcome, LoadScreenPreludeStep};
use crate::gui::shell::{ResidualShellMapAction, Shell};
use crate::gui::w3d_gadget_draw::{
    w3d_main_menu_button_drop_shadow_draw, w3d_main_menu_random_text_draw,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use crate::ClientInstant as Instant;

use super::*;

enum WindowManagerOperation {
    WithEffects(
        Box<
            dyn for<'a> FnOnce(
                    &mut WindowManager,
                    &mut crate::gui::game_window::WindowEventEffects<'a>,
                ) + 'static,
        >,
    ),
}
enum ShellOperation {
    WithEffects(
        Box<
            dyn for<'a> FnOnce(&mut Shell, &mut crate::gui::game_window::WindowEventEffects<'a>)
                + 'static,
        >,
    ),
}

struct WindowManagerOwnerState {
    manager: RefCell<WindowManager>,
    operations: RefCell<Vec<WindowManagerOperation>>,
    replay_steps: RefCell<VecDeque<crate::gui::callbacks::replay_menu::ingress::ReplayMenuStep>>,
    shell: RefCell<Shell>,
    shell_operations: RefCell<VecDeque<ShellOperation>>,
    pending_shell_scheme: RefCell<Option<String>>,
    shell_anim_finished: Cell<bool>,
    residual_shell_map_action: Cell<ResidualShellMapAction>,
    residual_shell_map_on: Cell<bool>,
    deferred_shell_pushes: RefCell<Vec<String>>,
    last_widget_tree_click_used: Cell<bool>,
    widget_tree_navigation_observed: Cell<bool>,
    /// LAN / Skirmish shell transition flags (C++ file-statics on those menus).
    menu_shell_flags: super::menu_shell_flags::MenuShellFlags,
    /// Keyboard options menu + residual peels (was process TLS/atomics).
    keyboard_options: std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::keyboard_options_menu::KeyboardOptionsMenuState>,
    >,
    /// PopupCommunicator menu + residual peels (was process TLS/atomics).
    popup_communicator: RefCell<crate::gui::callbacks::popup_communicator::PopupCommunicatorState>,
    /// GeneralsExpPoints residual peels (was process atomics).
    generals_exp_residual: std::cell::Cell<
        crate::gui::callbacks::generals_exp_points::GeneralsExpResidualState,
    >,
    /// ReplayMenu residual peels (was process atomics).
    replay_menu_residual: std::cell::Cell<
        crate::gui::callbacks::replay_menu::ReplayMenuResidualState,
    >,
    /// ControlBar print-positions residual peels (was process atomics).
    control_bar_print_residual: std::cell::Cell<
        crate::gui::control_bar::control_bar_print_positions::ControlBarPrintPositionsResidualState,
    >,
    /// Skirmish game options menu state (was process TLS).
    skirmish_game_options: RefCell<
        crate::gui::callbacks::skirmish_game_options_menu::SkirmishGameOptionsState,
    >,
    /// C++ `TheSkirmishGameInfo` (SkirmishGameOptionsMenu.cpp / GameInfo.cpp):
    /// the lobby the options menu edits and `startSkirmishGame` launches.
    /// One per client UI tree; shared with the save hook via `Arc`.
    skirmish_setup: std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>,
    /// C++ `TheLANGameInfo`: the lobby the LAN options/map-select menus edit.
    /// One per client UI tree.
    lan_setup: std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>>,
    /// Skirmish map-select layout slot (was process TLS).
    skirmish_map_select_layout: RefCell<Option<Rc<RefCell<crate::gui::WindowLayout>>>>,
    /// Skirmish map-select menu state (was process TLS).
    skirmish_map_select_state: std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::skirmish_map_select_menu::SkirmishMapSelectState>,
    >,
    /// LAN game options menu state (was process TLS).
    lan_game_options: RefCell<crate::gui::callbacks::lan_game_options_menu::LanGameOptionsState>,
    /// LAN map-select layout slot (was process TLS).
    lan_map_select_layout: RefCell<Option<Rc<RefCell<crate::gui::WindowLayout>>>>,
    /// LAN map-select menu state (was process TLS).
    lan_map_select_state: std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::lan_map_select_menu::LanMapSelectState>,
    >,
    /// MOTD close-button id (was process TLS Cell).
    motd_close_button_id: Cell<u32>,
    /// GameInfoWindow state (was process TLS).
    game_info_window_state: RefCell<crate::gui::callbacks::game_info_window::GameInfoWindowState>,
    /// DownloadMenu state (was process TLS).
    download_menu_state: Rc<RefCell<crate::gui::callbacks::download_menu::DownloadMenuState>>,
    /// LAN lobby menu state (was process TLS).
    #[cfg(feature = "online_ui")]
    lan_lobby_state: Rc<RefCell<crate::gui::callbacks::lan_lobby_menu::LanLobbyState>>,
    /// LAN event queue (tokio producer → GUI consumer).
    #[cfg(feature = "online_ui")]
    lan_events: std::sync::Arc<
        std::sync::Mutex<std::collections::VecDeque<game_network::lan_api::LanEvent>>,
    >,
    /// Client-owned network state (offline stub queues, or the real crate's services).
    network_compat: crate::NetworkState,
    /// Push-button audio hook (was process TLS BUTTON_AUDIO).
    button_audio: RefCell<Option<crate::gui::gadgets::ButtonAudioHook>>,
    /// DisplayStringManager (was process TLS DISPLAY_STRING_MANAGER).
    display_string_manager: RefCell<crate::gui::display_string::DisplayStringManager>,
    /// PopupJoinGame state (was process TLS).
    #[cfg(feature = "online_ui")]
    popup_join_state: Rc<RefCell<crate::gui::callbacks::popup_join_game::PopupJoinState>>,
    /// PopupHostGame state (was process TLS).
    #[cfg(feature = "online_ui")]
    popup_host_state: Rc<RefCell<crate::gui::callbacks::popup_host_game::PopupHostState>>,
    /// PopupPlayerInfo state (was process TLS).
    #[cfg(feature = "online_ui")]
    popup_player_info_state: Rc<RefCell<crate::gui::callbacks::popup_player_info::PopupPlayerInfoState>>,
    /// PopupLadderSelectState (was process TLS).
    #[cfg(feature = "online_ui")]
    popup_ladder_select_state: Rc<RefCell<crate::gui::callbacks::popup_ladder_select::PopupLadderSelectState>>,
    /// WolStatusState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_status_state: Rc<RefCell<crate::gui::callbacks::wol_status_menu::WolStatusState>>,
    /// WolMessageWindowState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_message_window_state: Rc<RefCell<crate::gui::callbacks::wol_message_window::WolMessageWindowState>>,
    /// WolQmScoreState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_qm_score_state: Rc<RefCell<crate::gui::callbacks::wolqm_score_screen::WolQmScoreState>>,
    /// WolCustomScoreState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_custom_score_state: Rc<RefCell<crate::gui::callbacks::wol_custom_score_screen::WolCustomScoreState>>,
    /// WolLocaleSelectState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_locale_select_state: Rc<RefCell<crate::gui::callbacks::wol_locale_select_popup::WolLocaleSelectState>>,
    /// WolMapSelectState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_map_select_state: Rc<RefCell<crate::gui::callbacks::wol_map_select_menu::WolMapSelectState>>,
    /// WolLobbyState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_lobby_menu_state: Rc<RefCell<crate::gui::callbacks::wol_lobby_menu::WolLobbyState>>,
    /// WolGameSetupState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_game_setup_state: Rc<RefCell<crate::gui::callbacks::wol_game_setup_menu::WolGameSetupState>>,
    /// WolQuickMatchState (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_quick_match_state: Rc<RefCell<crate::gui::callbacks::wol_quick_match_menu::WolQuickMatchState>>,
    /// NetworkDirectConnectState (was process TLS).
    #[cfg(feature = "online_ui")]
    network_direct_connect_state: Rc<RefCell<crate::gui::callbacks::network_direct_connect::NetworkDirectConnectState>>,
    /// WOL ladder menu state (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_ladder_state: Rc<RefCell<crate::gui::callbacks::wol_ladder_screen::WolLadderState>>,
    /// WOL ladder web browser (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_ladder_browser: RefCell<crate::w3d_web_browser::W3DWebBrowser>,
    /// WOL ladder Webpages.ini loaded latch (was process OnceLock).
    #[cfg(feature = "online_ui")]
    wol_ladder_webpages_loaded: Cell<bool>,
    /// WOL buddy overlay state (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_buddy_overlay_state: Rc<RefCell<crate::gui::callbacks::wol_buddy_overlay::WolBuddyOverlayState>>,
    /// Buddy controls residual (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_buddy_controls: Rc<RefCell<crate::gui::callbacks::wol_buddy_overlay::BuddyControls>>,
    /// WOL welcome menu state (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_welcome_state: Rc<RefCell<crate::gui::callbacks::wol_welcome_menu::WolWelcomeState>>,
    /// WOL welcome look-at player residual (was process OnceLock).
    #[cfg(feature = "online_ui")]
    wol_welcome_look_at_player: RefCell<(i32, String)>,
    /// WOL login menu state (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_login_state: Rc<RefCell<crate::gui::callbacks::wol_login_menu::WolLoginState>>,
    /// WOL login TOS browser (was process TLS).
    #[cfg(feature = "online_ui")]
    wol_login_tos_browser: RefCell<crate::w3d_web_browser::W3DWebBrowser>,
    /// GameSpy overlay state (was process TLS).
    #[cfg(feature = "online_ui")]
    gamespy_overlay_state: Rc<RefCell<crate::gamespy_overlay::GameSpyOverlayState>>,
    /// GameSpy GameInfo residual (was process TLS).
    #[cfg(feature = "online_ui")]
    gamespy_game_info: Rc<RefCell<game_network::GameInfo>>,
}

/// Persistent owner for one native client's WND tree and its re-entry queues.
/// The handle is single-threaded because WindowManager owns Rc-backed windows.
#[derive(Clone)]
pub struct WindowManagerOwner {
    state: Rc<WindowManagerOwnerState>,
}

/// Weak identity of one original UI tree, retained by an owned replay step.
#[derive(Clone, Debug)]
pub struct WindowManagerReceipt {
    state: Weak<WindowManagerOwnerState>,
}
impl WindowManagerReceipt {
    pub(crate) fn hide_registered_window(&self, window: Weak<RefCell<GameWindow>>) {
        let Some(window) = window.upgrade() else {
            return;
        };
        // The admitted replay step runs only after callback and WM loans end.
        // Prefer the receiving manager hide (layout side effects). When the
        // captured parent is not in that tree — C++ still winHides the pointer —
        // fall back to the window flag so playback residual matches ReplayMenu.cpp.
        if let Some(state) = self.state.upgrade() {
            let mut manager = state.manager.borrow_mut();
            let id = window.borrow().get_id();
            if let Some(current) = manager.get_window_by_id(id) {
                if Rc::ptr_eq(&current, &window) {
                    let _ = manager.hide_window(&window, true);
                    return;
                }
            }
        }
        let _ = window.borrow_mut().hide_without_manager_side_effects(true);
    }
}

impl WindowManagerOwner {
    pub fn downgrade(&self) -> WindowManagerReceipt {
        WindowManagerReceipt {
            state: Rc::downgrade(&self.state),
        }
    }
    pub(crate) fn queue_replay_step(
        &self,
        step: crate::gui::callbacks::replay_menu::ingress::ReplayMenuStep,
    ) {
        self.state.replay_steps.borrow_mut().push_back(step);
    }
    pub(crate) fn clear_replay_steps(&self) {
        self.state.replay_steps.borrow_mut().clear();
    }

    pub fn new() -> Self {
        let skirmish_setup = std::sync::Arc::new(std::sync::Mutex::new(
            crate::gui::skirmish_setup::SkirmishSetup::default(),
        ));
        let lan_setup = std::sync::Arc::new(std::sync::Mutex::new(
            crate::gui::lan_setup::LanSetup::default(),
        ));
        let mut manager = WindowManager::new();
        manager.attach_observer_lobbies(
            std::sync::Arc::clone(&skirmish_setup),
            std::sync::Arc::clone(&lan_setup),
        );
        Self {
            state: Rc::new(WindowManagerOwnerState {
                manager: RefCell::new(manager),
                operations: RefCell::new(Vec::new()),
                replay_steps: RefCell::new(VecDeque::new()),
                shell: RefCell::new(Shell::new()),
                shell_operations: RefCell::new(VecDeque::new()),
                pending_shell_scheme: RefCell::new(None),
                shell_anim_finished: Cell::new(true),
                residual_shell_map_action: Cell::new(ResidualShellMapAction::None),
                residual_shell_map_on: Cell::new(false),
                deferred_shell_pushes: RefCell::new(Vec::new()),
                last_widget_tree_click_used: Cell::new(false),
                widget_tree_navigation_observed: Cell::new(false),
                menu_shell_flags: super::menu_shell_flags::MenuShellFlags::new(),
                keyboard_options: std::sync::Arc::new(std::sync::Mutex::new(
                    crate::gui::callbacks::keyboard_options_menu::KeyboardOptionsMenuState::default(),
                )),
                popup_communicator: RefCell::new(
                    crate::gui::callbacks::popup_communicator::PopupCommunicatorState::default(),
                ),
                generals_exp_residual: std::cell::Cell::new(
                    crate::gui::callbacks::generals_exp_points::GeneralsExpResidualState::default(),
                ),
                replay_menu_residual: std::cell::Cell::new(
                    crate::gui::callbacks::replay_menu::ReplayMenuResidualState::default(),
                ),
                control_bar_print_residual: std::cell::Cell::new(
                    crate::gui::control_bar::control_bar_print_positions::ControlBarPrintPositionsResidualState::default(),
                ),
                skirmish_game_options: RefCell::new(
                    crate::gui::callbacks::skirmish_game_options_menu::SkirmishGameOptionsState::for_setup(
                        std::sync::Arc::clone(&skirmish_setup),
                    ),
                ),
                skirmish_setup,
                skirmish_map_select_layout: RefCell::new(None),
                skirmish_map_select_state: std::sync::Arc::new(std::sync::Mutex::new(
                    crate::gui::callbacks::skirmish_map_select_menu::SkirmishMapSelectState::default(),
                )),
                lan_game_options: RefCell::new(
                    crate::gui::callbacks::lan_game_options_menu::LanGameOptionsState::for_setup(
                        std::sync::Arc::clone(&lan_setup),
                    ),
                ),
                lan_setup,
                lan_map_select_layout: RefCell::new(None),
                lan_map_select_state: std::sync::Arc::new(std::sync::Mutex::new(
                    crate::gui::callbacks::lan_map_select_menu::LanMapSelectState::default(),
                )),
                motd_close_button_id: Cell::new(0),
                game_info_window_state: RefCell::new(
                    crate::gui::callbacks::game_info_window::GameInfoWindowState::default(),
                ),
                download_menu_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::download_menu::DownloadMenuState::default(),
                )),
                #[cfg(feature = "online_ui")]
                lan_lobby_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::lan_lobby_menu::LanLobbyState::default(),
                )),
                #[cfg(feature = "online_ui")]
                lan_events: std::sync::Arc::new(std::sync::Mutex::new(
                    std::collections::VecDeque::new(),
                )),
                network_compat: crate::NetworkState::new(),
                button_audio: RefCell::new(None),
                display_string_manager: RefCell::new(crate::gui::display_string::DisplayStringManager::new()),
                #[cfg(feature = "online_ui")]
                popup_join_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::popup_join_game::PopupJoinState::default(),
                )),
                #[cfg(feature = "online_ui")]
                popup_host_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::popup_host_game::PopupHostState::default(),
                )),
                #[cfg(feature = "online_ui")]
                popup_player_info_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::popup_player_info::PopupPlayerInfoState::default(),
                )),
                #[cfg(feature = "online_ui")]
                popup_ladder_select_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::popup_ladder_select::PopupLadderSelectState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_status_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_status_menu::WolStatusState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_message_window_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_message_window::WolMessageWindowState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_qm_score_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wolqm_score_screen::WolQmScoreState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_custom_score_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_custom_score_screen::WolCustomScoreState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_locale_select_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_locale_select_popup::WolLocaleSelectState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_map_select_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_map_select_menu::WolMapSelectState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_lobby_menu_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_lobby_menu::WolLobbyState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_game_setup_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_game_setup_menu::WolGameSetupState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_quick_match_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_quick_match_menu::WolQuickMatchState::default(),
                )),
                #[cfg(feature = "online_ui")]
                network_direct_connect_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::network_direct_connect::NetworkDirectConnectState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_ladder_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_ladder_screen::WolLadderState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_ladder_browser: RefCell::new(crate::w3d_web_browser::W3DWebBrowser::new()),
                #[cfg(feature = "online_ui")]
                wol_ladder_webpages_loaded: Cell::new(false),
                #[cfg(feature = "online_ui")]
                wol_buddy_overlay_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_buddy_overlay::WolBuddyOverlayState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_buddy_controls: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_buddy_overlay::BuddyControls::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_welcome_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_welcome_menu::WolWelcomeState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_welcome_look_at_player: RefCell::new((0, String::new())),
                #[cfg(feature = "online_ui")]
                wol_login_state: Rc::new(RefCell::new(
                    crate::gui::callbacks::wol_login_menu::WolLoginState::default(),
                )),
                #[cfg(feature = "online_ui")]
                wol_login_tos_browser: RefCell::new(crate::w3d_web_browser::W3DWebBrowser::new()),
                #[cfg(feature = "online_ui")]
                gamespy_overlay_state: Rc::new(RefCell::new(
                    crate::gamespy_overlay::GameSpyOverlayState::default(),
                )),
                #[cfg(feature = "online_ui")]
                gamespy_game_info: Rc::new(RefCell::new(game_network::GameInfo::new())),
            }),
        }
    }

    pub fn last_widget_tree_click_used(&self) -> bool {
        self.state.last_widget_tree_click_used.get()
    }
    pub fn widget_tree_navigation_observed(&self) -> bool {
        self.state.widget_tree_navigation_observed.get()
    }

    /// LAN/Skirmish shell transition flags for this client.
    pub fn menu_shell_flags(&self) -> &super::menu_shell_flags::MenuShellFlags {
        &self.state.menu_shell_flags
    }

    pub(crate) fn register_button_audio_hook(
        &self,
        hook: crate::gui::gadgets::ButtonAudioHook,
    ) {
        *self.state.button_audio.borrow_mut() = Some(hook);
    }

    /// C++ `TheAudio->addAudioEvent` of a GUI sound, in this client's engine.
    pub(crate) fn play_gui_sound(&self, name: &str) {
        let _ = self.with_button_audio_mut(|hook| hook(name));
    }

    pub(crate) fn take_button_audio_hook(&self) -> Option<crate::gui::gadgets::ButtonAudioHook> {
        self.state.button_audio.borrow_mut().take()
    }

    pub(crate) fn with_button_audio_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::gui::gadgets::ButtonAudioHook) -> R,
    ) -> Option<R> {
        let mut slot = self.state.button_audio.borrow_mut();
        slot.as_mut().map(f)
    }

    pub(crate) fn with_display_string_manager_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::gui::display_string::DisplayStringManager) -> R,
    ) -> R {
        f(&mut self.state.display_string_manager.borrow_mut())
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn popup_join_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::popup_join_game::PopupJoinState>> {
        Rc::clone(&self.state.popup_join_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn popup_host_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::popup_host_game::PopupHostState>> {
        Rc::clone(&self.state.popup_host_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn popup_player_info_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::popup_player_info::PopupPlayerInfoState>> {
        Rc::clone(&self.state.popup_player_info_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn popup_ladder_select_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::popup_ladder_select::PopupLadderSelectState>> {
        Rc::clone(&self.state.popup_ladder_select_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_status_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_status_menu::WolStatusState>> {
        Rc::clone(&self.state.wol_status_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_message_window_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_message_window::WolMessageWindowState>> {
        Rc::clone(&self.state.wol_message_window_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_qm_score_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wolqm_score_screen::WolQmScoreState>> {
        Rc::clone(&self.state.wol_qm_score_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_custom_score_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_custom_score_screen::WolCustomScoreState>> {
        Rc::clone(&self.state.wol_custom_score_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_locale_select_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_locale_select_popup::WolLocaleSelectState>> {
        Rc::clone(&self.state.wol_locale_select_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_map_select_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_map_select_menu::WolMapSelectState>> {
        Rc::clone(&self.state.wol_map_select_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_lobby_menu_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_lobby_menu::WolLobbyState>> {
        Rc::clone(&self.state.wol_lobby_menu_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_game_setup_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_game_setup_menu::WolGameSetupState>> {
        Rc::clone(&self.state.wol_game_setup_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_quick_match_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_quick_match_menu::WolQuickMatchState>> {
        Rc::clone(&self.state.wol_quick_match_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn network_direct_connect_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::network_direct_connect::NetworkDirectConnectState>> {
        Rc::clone(&self.state.network_direct_connect_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_ladder_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_ladder_screen::WolLadderState>> {
        Rc::clone(&self.state.wol_ladder_state)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn with_wol_ladder_browser_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::w3d_web_browser::W3DWebBrowser) -> R,
    ) -> R {
        f(&mut self.state.wol_ladder_browser.borrow_mut())
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_ladder_webpages_loaded(&self) -> bool {
        self.state.wol_ladder_webpages_loaded.get()
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn set_wol_ladder_webpages_loaded(&self, loaded: bool) {
        self.state.wol_ladder_webpages_loaded.set(loaded);
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_buddy_overlay_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_buddy_overlay::WolBuddyOverlayState>> {
        Rc::clone(&self.state.wol_buddy_overlay_state)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_buddy_controls_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_buddy_overlay::BuddyControls>> {
        Rc::clone(&self.state.wol_buddy_controls)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_welcome_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_welcome_menu::WolWelcomeState>> {
        Rc::clone(&self.state.wol_welcome_state)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn with_wol_welcome_look_at_player_mut<R>(
        &self,
        f: impl FnOnce(&mut (i32, String)) -> R,
    ) -> R {
        f(&mut self.state.wol_welcome_look_at_player.borrow_mut())
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn wol_login_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::wol_login_menu::WolLoginState>> {
        Rc::clone(&self.state.wol_login_state)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn with_wol_login_tos_browser_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::w3d_web_browser::W3DWebBrowser) -> R,
    ) -> R {
        f(&mut self.state.wol_login_tos_browser.borrow_mut())
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn gamespy_overlay_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gamespy_overlay::GameSpyOverlayState>> {
        Rc::clone(&self.state.gamespy_overlay_state)
    }
    #[cfg(feature = "online_ui")]
    pub(crate) fn gamespy_game_info_handle(
        &self,
    ) -> Rc<RefCell<game_network::GameInfo>> {
        Rc::clone(&self.state.gamespy_game_info)
    }

    pub(crate) fn keyboard_options_handle(
        &self,
    ) -> std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::keyboard_options_menu::KeyboardOptionsMenuState>,
    > {
        self.state.keyboard_options.clone()
    }

    pub(crate) fn with_popup_communicator_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::gui::callbacks::popup_communicator::PopupCommunicatorState) -> R,
    ) -> R {
        f(&mut self.state.popup_communicator.borrow_mut())
    }

    pub(crate) fn with_generals_exp_residual_mut<R>(
        &self,
        f: impl FnOnce(
            &mut crate::gui::callbacks::generals_exp_points::GeneralsExpResidualState,
        ) -> R,
    ) -> R {
        let mut state = self.state.generals_exp_residual.get();
        let out = f(&mut state);
        self.state.generals_exp_residual.set(state);
        out
    }

    pub(crate) fn with_replay_menu_residual_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::gui::callbacks::replay_menu::ReplayMenuResidualState) -> R,
    ) -> R {
        let mut state = self.state.replay_menu_residual.get();
        let out = f(&mut state);
        self.state.replay_menu_residual.set(state);
        out
    }

    pub(crate) fn with_control_bar_print_residual_mut<R>(
        &self,
        f: impl FnOnce(
            &mut crate::gui::control_bar::control_bar_print_positions::ControlBarPrintPositionsResidualState,
        ) -> R,
    ) -> R {
        let mut state = self.state.control_bar_print_residual.get();
        let out = f(&mut state);
        self.state.control_bar_print_residual.set(state);
        out
    }

    /// Both skirmish layouts read the same TheMapCache updated at client startup.
    pub(crate) fn bind_skirmish_map_cache(
        &self,
        cache: &std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>>,
    ) {
        self.state.skirmish_game_options.borrow_mut().map_cache = Some(cache.clone());
        match self.state.skirmish_map_select_state.lock() {
            Ok(mut guard) => guard.map_cache = Some(cache.clone()),
            Err(poisoned) => poisoned.into_inner().map_cache = Some(cache.clone()),
        }
    }

    pub(crate) fn with_skirmish_game_options_mut<R>(
        &self,
        f: impl FnOnce(&RefCell<crate::gui::callbacks::skirmish_game_options_menu::SkirmishGameOptionsState>) -> R,
    ) -> R {
        f(&self.state.skirmish_game_options)
    }

    /// This UI tree's `TheSkirmishGameInfo` lobby.
    pub fn skirmish_setup(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>> {
        std::sync::Arc::clone(&self.state.skirmish_setup)
    }

    /// This UI tree's `TheLANGameInfo` lobby.
    pub fn lan_setup(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>> {
        std::sync::Arc::clone(&self.state.lan_setup)
    }

    pub(crate) fn with_skirmish_map_select_layout_mut<R>(
        &self,
        f: impl FnOnce(&mut Option<Rc<RefCell<crate::gui::WindowLayout>>>) -> R,
    ) -> R {
        f(&mut self.state.skirmish_map_select_layout.borrow_mut())
    }

    pub(crate) fn skirmish_map_select_state_handle(
        &self,
    ) -> std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::skirmish_map_select_menu::SkirmishMapSelectState>,
    > {
        self.state.skirmish_map_select_state.clone()
    }

    pub(crate) fn with_lan_game_options_mut<R>(
        &self,
        f: impl FnOnce(&RefCell<crate::gui::callbacks::lan_game_options_menu::LanGameOptionsState>) -> R,
    ) -> R {
        f(&self.state.lan_game_options)
    }

    pub(crate) fn with_lan_map_select_layout_mut<R>(
        &self,
        f: impl FnOnce(&mut Option<Rc<RefCell<crate::gui::WindowLayout>>>) -> R,
    ) -> R {
        f(&mut self.state.lan_map_select_layout.borrow_mut())
    }

    pub(crate) fn lan_map_select_state_handle(
        &self,
    ) -> std::sync::Arc<
        std::sync::Mutex<crate::gui::callbacks::lan_map_select_menu::LanMapSelectState>,
    > {
        self.state.lan_map_select_state.clone()
    }

    pub(crate) fn motd_close_button_id(&self) -> u32 {
        self.state.motd_close_button_id.get()
    }

    pub(crate) fn set_motd_close_button_id(&self, id: u32) {
        self.state.motd_close_button_id.set(id);
    }

    pub(crate) fn with_game_info_window_state_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::gui::callbacks::game_info_window::GameInfoWindowState) -> R,
    ) -> R {
        f(&mut self.state.game_info_window_state.borrow_mut())
    }

    pub(crate) fn download_menu_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::download_menu::DownloadMenuState>> {
        Rc::clone(&self.state.download_menu_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn lan_lobby_state_handle(
        &self,
    ) -> Rc<RefCell<crate::gui::callbacks::lan_lobby_menu::LanLobbyState>> {
        Rc::clone(&self.state.lan_lobby_state)
    }

    #[cfg(feature = "online_ui")]
    pub(crate) fn lan_events_handle(
        &self,
    ) -> std::sync::Arc<
        std::sync::Mutex<std::collections::VecDeque<game_network::lan_api::LanEvent>>,
    > {
        std::sync::Arc::clone(&self.state.lan_events)
    }

    /// Network state owned by this client.
    pub fn network_compat(&self) -> &crate::NetworkState {
        &self.state.network_compat
    }

    pub(crate) fn record_widget_tree_click_used(&self, used: bool) {
        self.state.last_widget_tree_click_used.set(used);
    }
    pub(crate) fn record_widget_tree_navigation(&self) {
        self.state.widget_tree_navigation_observed.set(true);
    }
    #[cfg(test)]
    pub(crate) fn reset_widget_tree_observations(&self) {
        self.state.last_widget_tree_click_used.set(false);
        self.state.widget_tree_navigation_observed.set(false);
    }

    /// Called only after the driving host released all input/lifecycle loans.
    /// Old-session continuations must not mutate a replacement world or WND tree.
    pub(crate) fn discard_pending_event_operations_for_world_boundary(&self) {
        self.state.operations.borrow_mut().clear();
        self.state.shell_operations.borrow_mut().clear();
        self.state.deferred_shell_pushes.borrow_mut().clear();
    }

    /// Borrow this exact owner's manager for one synchronous operation.
    pub fn with_manager<R>(&self, f: impl FnOnce(&mut WindowManager) -> R) -> R {
        let mut manager = self.state.manager.borrow_mut();
        f(&mut manager)
    }

    /// Attempt a shared read of this owner's manager without selecting an
    /// ambient callback owner. `None` means the manager is currently mutably
    /// borrowed by a synchronous operation.
    pub fn try_with_manager_ref<R>(&self, f: impl FnOnce(&WindowManager) -> R) -> Option<R> {
        let owner = &self.state;
        let borrow = owner.manager.try_borrow().ok()?;
        Some(f(&borrow))
    }

    /// Attempt one owner-scoped mutable operation without a re-entry fallback.
    /// A live borrow means the callback must retry at its owning boundary.
    pub fn try_with_manager<R>(&self, f: impl FnOnce(&mut WindowManager) -> R) -> Option<R> {
        let mut manager = self.state.manager.try_borrow_mut().ok()?;
        Some(f(&mut manager))
    }

    pub(crate) fn queue_window_operation_with_effects(
        &self,
        operation: impl for<'a> FnOnce(
            &mut WindowManager,
            &mut crate::gui::game_window::WindowEventEffects<'a>,
        ) + 'static,
    ) {
        self.state
            .operations
            .borrow_mut()
            .push(WindowManagerOperation::WithEffects(Box::new(operation)));
    }

    pub(crate) fn drain_driving_shell(
        &self,
        shell: &mut Shell,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        drain_shell_operations_with_effects(&self.state, shell, effects);
    }

    pub(crate) fn complete_event_callbacks(
        &self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        loop {
            effects.complete_window_callbacks();
            self.complete_window_callbacks(effects);
            effects.complete_window_callbacks();
            self.with_shell_effects_mut(effects, |_, _| ())
                .expect("WND event must release receiving Shell before callback replay");
            // Core replay admission is a specific owned continuation. Release
            // every Window/WM/Shell loan before Recorder or UI service calls.
            let replay_step = self.state.replay_steps.borrow_mut().pop_front();
            if let Some(step) = replay_step {
                step.complete_compatibility(effects);
                continue;
            }
            if self.state.operations.borrow().is_empty()
                && self.state.shell_operations.borrow().is_empty()
                && !effects.has_pending_window_callbacks()
            {
                return;
            }
        }
    }

    pub(crate) fn complete_window_callbacks(
        &self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let mut manager = self
            .state
            .manager
            .try_borrow_mut()
            .expect("WND callback replay requires outer manager loan released");
        drain_window_manager_ops_with_effects(&self.state, &mut manager, effects);
    }

    /// Read this exact owner's manager for one synchronous operation.
    pub fn with_manager_ref<R>(&self, f: impl FnOnce(&WindowManager) -> R) -> R {
        let manager = self.state.manager.borrow();
        f(&manager)
    }

    /// Mutate this client's Shell for one synchronous lifecycle operation.
    /// Nested callback work is drained before the sole mutable borrow ends.
    pub fn with_shell_mut<R>(&self, f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
        let mut shell = self.state.shell.try_borrow_mut().ok()?;
        Some(f(&mut shell))
    }

    /// Complete the receiving client's queued lifecycle effects in their original event phase.
    pub(crate) fn with_shell_effects_mut<R>(
        &self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
        f: impl FnOnce(&mut Shell, &mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> Option<R> {
        let mut shell = self.state.shell.try_borrow_mut().ok()?;
        drain_shell_operations_with_effects(&self.state, &mut shell, effects);
        let result = f(&mut shell, effects);
        drain_shell_operations_with_effects(&self.state, &mut shell, effects);
        Some(result)
    }

    pub(crate) fn queue_shell_operation_with_effects(
        &self,
        operation: impl for<'a> FnOnce(&mut Shell, &mut crate::gui::game_window::WindowEventEffects<'a>)
        + 'static,
    ) {
        self.state
            .shell_operations
            .borrow_mut()
            .push_back(ShellOperation::WithEffects(Box::new(operation)));
    }

    /// Observe this owner's Shell without publishing a compatibility selector.
    pub fn shell_is_active(&self) -> Option<bool> {
        self.state
            .shell
            .try_borrow()
            .ok()
            .map(|shell| shell.is_shell_active())
    }

    /// Read this client's Shell when no mutable lifecycle operation is active.
    pub fn with_shell_ref<R>(&self, f: impl FnOnce(&Shell) -> R) -> Option<R> {
        let shell = self.state.shell.try_borrow().ok()?;
        Some(f(&shell))
    }

    /// Run or queue work on this owner's Shell, preserving the same re-entry boundary.

    /// Owner-local value read by layout callbacks during the Shell update borrow.
    pub(crate) fn shell_anim_finished(&self) -> bool {
        self.state.shell_anim_finished.get()
    }

    pub(crate) fn record_shell_anim_finished(&self, finished: bool) {
        self.state.shell_anim_finished.set(finished);
    }

    pub(crate) fn take_pending_shell_scheme(&self) -> Option<String> {
        self.state.pending_shell_scheme.borrow_mut().take()
    }

    pub(crate) fn set_residual_shell_map(
        &self,
        action: ResidualShellMapAction,
        shell_map_on: bool,
    ) {
        self.state.residual_shell_map_action.set(action);
        self.state.residual_shell_map_on.set(shell_map_on);
    }

    pub(crate) fn residual_shell_map_action(&self) -> ResidualShellMapAction {
        self.state.residual_shell_map_action.get()
    }

    pub(crate) fn residual_shell_map_on(&self) -> bool {
        self.state.residual_shell_map_on.get()
    }

    pub(crate) fn queue_deferred_shell_push(&self, screen: &str) -> bool {
        let mut queue = self.state.deferred_shell_pushes.borrow_mut();
        if queue.iter().any(|existing| existing == screen) {
            return false;
        }
        queue.push(screen.to_string());
        true
    }

    pub(crate) fn drain_deferred_shell_pushes(&self) -> Vec<String> {
        std::mem::take(&mut *self.state.deferred_shell_pushes.borrow_mut())
    }

    pub(crate) fn clear_deferred_shell_pushes(&self) -> usize {
        let mut queue = self.state.deferred_shell_pushes.borrow_mut();
        let count = queue.len();
        queue.clear();
        count
    }
}

impl Default for WindowManagerOwner {
    fn default() -> Self {
        Self::new()
    }
}

fn drain_shell_operations_with_effects(
    owner: &Rc<WindowManagerOwnerState>,
    shell: &mut Shell,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    loop {
        let operation = owner.shell_operations.borrow_mut().pop_front();
        match operation {
            Some(ShellOperation::WithEffects(operation)) => operation(shell, effects),
            None => return,
        }
    }
}

fn drain_window_manager_ops_with_effects(
    owner: &WindowManagerOwnerState,
    manager: &mut WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    loop {
        let op = {
            let mut operations = owner.operations.borrow_mut();
            if operations.is_empty() {
                return;
            }
            operations.remove(0)
        };
        match op {
            WindowManagerOperation::WithEffects(operation) => operation(manager, effects),
        }
    }
}

/// OS mouse → `TheWindowManager` hit-test + gadget input.
///
/// C++ `WindowXlat` turns `RAW_MOUSE_*` into `winSendInputMsg`. Shell active
/// consumes the click (LookAt/world command must not also fire).
///
/// Mouse-lock + scrolling LMB pass-through is the unused WindowXlat helper
/// (`WindowXlat.cpp:147-167` / `os_mouse_blocked_by_mouse_lock`): locked
/// view skips WM except LMB down/up while `TheInGameUI` is scrolling.
/// Immutable facts from the input owner for this operation. No active-view
/// selection occurs when Main dispatches its native WindowEvent stream.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowMouseFacts {
    pub mouse_locked: bool,
    pub scrolling: bool,
}

/// Dispatch a native mouse event to the explicitly receiving client's WND
/// tree. The owner is passed by Main at the OS-event boundary; the scoped
/// compatibility selection exists only while nested legacy gadget callbacks run.
pub fn dispatch_os_mouse_to_window_manager_for_owner(
    owner: &WindowManagerOwner,
    msg: WindowMessage,
    x: i32,
    y: i32,
    facts: WindowMouseFacts,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowInputReturnCode {
    dispatch_mouse_with_facts(
        msg,
        x,
        y,
        facts,
        |msg, x, y, data| {
            owner.with_manager(|manager| manager.process_mouse_event(msg, x, y, data, effects))
        },
        || {
            owner
                .with_shell_ref(Shell::is_shell_active)
                .unwrap_or(false)
        },
    )
}

pub(crate) fn opaque_window_at_screen(manager: &WindowManager, x: i32, y: i32) -> bool {
    let mut window = manager.get_window_under_cursor(x, y, false);
    while let Some(current) = window {
        let current = current.borrow();
        if !current.get_status().contains(WindowStatus::SEE_THRU) {
            return true;
        }
        window = current.get_parent();
    }
    false
}

/// Registered WindowTranslator input uses the same receiving UI owners as physical input.
pub fn dispatch_translated_window_input_for_owner(
    owner: &WindowManagerOwner,
    request: game_engine::common::message_stream::WindowInputDispatch,
    context: &mut super::ControlBarInputContext<'_>,
) -> Option<game_engine::common::message_stream::WindowInputDispatchResult> {
    if matches!(request, game_engine::common::message_stream::WindowInputDispatch::RankScience(_)) {
        return None;
    }
    if let game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen { x, y } =
        request
    {
        return owner.try_with_manager_ref(|manager| {
            game_engine::common::message_stream::WindowInputDispatchResult::OpaqueWindow(
                opaque_window_at_screen(manager, x, y),
            )
        });
    }
    if let game_engine::common::message_stream::WindowInputDispatch::Display(action) = request {
        let display = context.script_display.as_deref_mut()?;
        return crate::message_stream::meta_event::execute_display_input_action(
            action,
            display,
            owner,
            context.in_game_movies.as_deref_mut(),
        )
        .map(game_engine::common::message_stream::WindowInputDispatchResult::Display);
    }
    if let game_engine::common::message_stream::WindowInputDispatch::Camera(action) = request {
        return context
            .viewport
            .camera_input(action)
            .map(game_engine::common::message_stream::WindowInputDispatchResult::Camera);
    }
    let ui_operation = matches!(
        request,
        game_engine::common::message_stream::WindowInputDispatch::Ui(_)
    );
    let game_ending = context.game_ending;
    let result = owner.try_with_manager(|manager| match request {
        game_engine::common::message_stream::WindowInputDispatch::RankScience(_) => unreachable!(),
        game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen {
            ..
        }
        | game_engine::common::message_stream::WindowInputDispatch::Display(_)
        | game_engine::common::message_stream::WindowInputDispatch::Camera(_) => {
            unreachable!("display dispatch completed above")
        }
        game_engine::common::message_stream::WindowInputDispatch::Ui(action) => {
            let handled = context.with_effects(manager, |manager, effects| {
                crate::message_stream::meta_event::execute_ui_input_action(
                    action,
                    manager,
                    effects,
                    game_ending,
                )
            });
            if handled {
                WindowInputReturnCode::Used
            } else {
                WindowInputReturnCode::NotUsed
            }
        }
        game_engine::common::message_stream::WindowInputDispatch::Mouse {
            message,
            x,
            y,
            data,
            delta,
        } => manager.process_mouse_event_with_delta_and_control_bar(
            WindowMessage::from(message),
            x,
            y,
            data as WindowMsgData,
            delta,
            context,
        ),
        game_engine::common::message_stream::WindowInputDispatch::Key { key, state } => {
            manager.process_key_event_with_control_bar(key, state, context)
        }
    });
    {
        let messages = context
            .emitted_messages
            .as_deref_mut()
            .expect("native translator requires receiving stream");
        owner.with_manager(|manager| {
            context.control_bar.replay_pending_command_clicks_receiving(
                owner,
                messages,
                manager,
                context.ui.as_deref_mut().expect("receiving UI"),
            )
        });
    }
    owner.with_manager(|manager| context.complete_options_accept(manager));
    {
        let mut effects = crate::gui::game_window::WindowEventEffects {
            cursor_mouse: context.cursor_mouse.as_deref_mut(),
            control_bar_observation: context.control_bar_observation.clone(),
            menu_audio: context
                .menu_audio
                .as_mut()
                .map(|audio| &mut **audio as &mut dyn crate::gui::menu_audio::MenuAudioEffects),
            input_provenance: context.input_provenance,
            standalone_view: None,
            ui: context.ui.as_deref_mut(),
            logic_frame: context.logic_frame,
            client_frame: context.client_frame,
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: context.menus.as_mut().map(|menus| menus.reborrow()),
            ime: context.ime.as_deref_mut(),
            manager: None,
            window_manager_owner: Some(owner),
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: context
                .emitted_messages
                .as_deref_mut()
                .expect("native translator requires receiving stream"),
            pending_control_bar_clicks: Some(&mut context.control_bar.pending_command_clicks),
            campaign_manager: context.campaign_manager.as_deref_mut(),
            main_menu: context.main_menu.as_deref_mut(),
            menu_world: context.menu_world,
            menu_host: context.menu_host.as_deref_mut(),
            script_display: context.script_display.as_deref_mut(),
            window_videos: context.window_videos.as_deref_mut(),
            pending_main_menu_actions: Vec::new(),
        };
        owner.complete_event_callbacks(&mut effects);
    }
    owner.with_manager(|manager| {
        context.control_bar.replay_pending_command_clicks_receiving(
            owner,
            context
                .emitted_messages
                .as_deref_mut()
                .expect("native input requires receiving stream"),
            manager,
            context.ui.as_deref_mut().expect("receiving UI"),
        )
    });
    result.map(|code| {
        if ui_operation {
            return game_engine::common::message_stream::WindowInputDispatchResult::Ui(
                code == WindowInputReturnCode::Used,
            );
        }

        if code == WindowInputReturnCode::Used {
            game_engine::common::message_stream::WindowInputDispatchResult::Used
        } else {
            game_engine::common::message_stream::WindowInputDispatchResult::NotUsed
        }
    })
}

/// Native mouse dispatch with Main's receiving ControlBar context.
pub fn dispatch_os_mouse_to_window_manager_with_control_bar_for_owner(
    owner: &WindowManagerOwner,
    msg: WindowMessage,
    x: i32,
    y: i32,
    facts: WindowMouseFacts,
    context: &mut super::ControlBarInputContext<'_>,
) -> WindowInputReturnCode {
    let result = dispatch_mouse_with_facts(
        msg,
        x,
        y,
        facts,
        |msg, x, y, data| {
            owner.with_manager(|manager| {
                manager.process_mouse_event_with_control_bar(msg, x, y, data, context)
            })
        },
        || {
            owner
                .with_shell_ref(Shell::is_shell_active)
                .unwrap_or(false)
        },
    );
    complete_control_input(owner, context);
    result
}

impl WindowManagerOwner {
    /// Send a toolkit activation to the original widget and its receiving
    /// Options, replay or restart owner. No WND coordinates or grab needed.
    pub fn activate_projected_menu_button(
        &self,
        name: &str,
        context: &mut super::ControlBarInputContext<'_>,
    ) -> bool {
        if !context
            .window_manager_owner
            .is_some_and(|owner| Rc::ptr_eq(&self.state, &owner.state))
            || context
                .menu_host
                .as_deref()
                .is_some_and(|host| host.has_lifecycle_request())
        {
            return false;
        }
        let Some(window) = self.with_manager_ref(|manager| projected_menu_target(manager, name))
        else {
            return false;
        };
        if !matches!(
            window.borrow().widget(),
            Some(WindowWidget::PushButton(_) | WindowWidget::CheckBox(_))
        ) {
            return false;
        }
        self.record_widget_tree_navigation();
        let handled = with_projected_hover(&window, || {
            self.with_manager(|manager| {
                let mut handled = false;
                for phase in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
                    handled |= manager
                        .send_input_selected(&window, phase, 0, 0, false, context)
                        .is_handled();
                }
                handled
            })
        });
        complete_control_input(self, context);
        handled
    }
}

fn complete_control_input(
    owner: &WindowManagerOwner,
    context: &mut super::ControlBarInputContext<'_>,
) {
    if let Some(messages) = context.emitted_messages.as_deref_mut() {
        owner.with_manager(|manager| {
            context.control_bar.replay_pending_command_clicks_receiving(
                owner,
                messages,
                manager,
                context.ui.as_deref_mut().expect("receiving UI"),
            )
        });
    } else {
        assert!(
            context.control_bar.pending_command_clicks.is_empty(),
            "native command input requires receiving stream"
        );
    }
    owner.with_manager(|manager| context.complete_options_accept(manager));
}

/// Native receiving route. The manager callback/re-entry and shell policy are
/// the same as ordinary Core dispatch; only camera fact discovery differs.

/// Native selected WND actions receive the actual bar and view for this call.

fn dispatch_mouse_with_facts(
    msg: WindowMessage,
    x: i32,
    y: i32,
    facts: WindowMouseFacts,
    dispatch: impl FnOnce(WindowMessage, i32, i32, WindowMsgData) -> WindowInputReturnCode,
    shell_active: impl FnOnce() -> bool,
) -> WindowInputReturnCode {
    if facts.mouse_locked
        && crate::message_stream::window_xlat::should_skip_os_window_manager_while_mouse_locked(
            msg,
            facts.scrolling,
        )
    {
        return WindowInputReturnCode::NotUsed;
    }
    let data = (((y as u32) << 16) | ((x as u32) & 0xFFFF)) as WindowMsgData;
    let rc = dispatch(msg, x, y, data);
    if shell_active() {
        WindowInputReturnCode::Used
    } else {
        rc
    }
}

#[cfg(test)]
#[path = "mouse_facts_tests.rs"]
mod mouse_facts_tests;

/// OS key → focused window `GWM_CHAR` (C++ `WindowXlat` RAW_KEY_DOWN/UP).
///
/// `state` is the C++ key-state byte (`KEY_STATE_DOWN=0x02`, `KEY_STATE_UP=0x01`).
/// Shell active consumes the key so world hotkeys do not also fire.

/// Dispatch a native keyboard event to the explicitly receiving client's WND
/// tree. Focus and callback order belong to that owner.
pub fn dispatch_os_key_to_window_manager_for_owner(
    owner: &WindowManagerOwner,
    key: u8,
    state: u8,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowInputReturnCode {
    // C++ WindowXlat.cpp RAW_KEY_DOWN/UP consumes only the focused WND result
    // (plus its separate Escape fallbacks); unlike mouse input, Shell-active
    // alone does not consume an otherwise-unhandled key.
    owner.with_manager(|manager| manager.process_key_event(key, state, effects))
}

/// Native keyboard dispatch with Main's receiving ControlBar context.
pub fn dispatch_os_key_to_window_manager_with_control_bar_for_owner(
    owner: &WindowManagerOwner,
    key: u8,
    state: u8,
    context: &mut super::ControlBarInputContext<'_>,
) -> WindowInputReturnCode {
    let result = owner
        .with_manager(|manager| manager.process_key_event_with_control_bar(key, state, context));
    if let Some(messages) = context.emitted_messages.as_deref_mut() {
        owner.with_manager(|manager| {
            context.control_bar.replay_pending_command_clicks_receiving(
                owner,
                messages,
                manager,
                context.ui.as_deref_mut().expect("receiving UI"),
            )
        });
    } else {
        assert!(
            context.control_bar.pending_command_clicks.is_empty(),
            "native command input requires receiving stream"
        );
    }
    owner.with_manager(|manager| context.complete_options_accept(manager));
    result
}

pub(crate) fn apply_draw_callback_override(
    manager: &mut WindowManager,
    window_name: &str,
    draw: fn(
        &GameWindow,
        &WindowInstanceData,
        &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
    ),
) {
    if let Some(window) = manager.find_window_by_name(window_name) {
        window.borrow_mut().set_draw_callback(draw);
    }
}

pub(crate) fn apply_w3d_main_menu_runtime_draw_overrides(manager: &mut WindowManager) {
    for window_name in [
        "MainMenu.wnd:ButtonSkirmish",
        "MainMenu.wnd:ButtonOnline",
        "MainMenu.wnd:ButtonNetwork",
        "MainMenu.wnd:ButtonUSA",
        "MainMenu.wnd:ButtonGLA",
        "MainMenu.wnd:ButtonChina",
        "MainMenu.wnd:ButtonMultiBack",
        "MainMenu.wnd:ButtonSingleBack",
        "MainMenu.wnd:ButtonExit",
        "MainMenu.wnd:ButtonOptions",
        "MainMenu.wnd:ButtonMultiplayer",
        "MainMenu.wnd:ButtonSinglePlayer",
        "MainMenu.wnd:ButtonReplay",
        "MainMenu.wnd:ButtonLoadGame",
        "MainMenu.wnd:ButtonLoadReplay",
        "MainMenu.wnd:ButtonLoadReplayBack",
        "MainMenu.wnd:ButtonTRAINING",
        "MainMenu.wnd:ButtonCredits",
    ] {
        apply_draw_callback_override(manager, window_name, w3d_main_menu_button_drop_shadow_draw);
    }

    for window_name in [
        "MainMenu.wnd:StaticTextRandom1",
        "MainMenu.wnd:StaticTextRandom2",
    ] {
        apply_draw_callback_override(manager, window_name, w3d_main_menu_random_text_draw);
    }
}

#[cfg(test)]
mod owner_tests {
    use super::WindowManagerOwner;
    use crate::system::SubsystemInterface as _;
    use std::rc::Rc;

    #[test]
    fn receiving_owner_keeps_same_id_windows_in_distinct_client_trees() {
        crate::test_support::ensure_ambient_host();
        let first = WindowManagerOwner::new();
        let second = WindowManagerOwner::new();
        let first_window =
            first.with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        let second_window =
            second.with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        assert_eq!(first_window.borrow().id, second_window.borrow().id);
        assert!(!Rc::ptr_eq(&first_window, &second_window));
        first.with_manager(|manager| {
            manager.destroy_window(first_window.clone()).unwrap();
            manager.test_flush_destroy_queue();
            assert!(manager.get_window_by_id(first_window.borrow().id).is_none());
        });
        second.with_manager_ref(|manager| {
            assert!(Rc::ptr_eq(
                &manager.get_window_by_id(second_window.borrow().id).unwrap(),
                &second_window
            ))
        });
    }

    #[test]
    fn nested_explicit_owner_borrows_never_select_a_peer() {
        crate::test_support::ensure_ambient_host();
        let first = WindowManagerOwner::new();
        let second = WindowManagerOwner::new();
        first.with_manager(|manager| {
            let window = manager.test_create_window(None, 0, 0, 20, 20).unwrap();
            second.with_manager(|peer| {
                peer.test_create_window(None, 0, 0, 20, 20).unwrap();
            });
            assert!(
                manager
                    .get_window_by_id(window.borrow().id)
                    .is_some_and(|found| Rc::ptr_eq(&found, &window))
            );
        });
    }

    #[test]
    fn shell_stack_and_late_owner_handle_survive_equal_id_peer_reset() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "shell_stack_and_late_owner_handle_survive_equal_id_peer_reset",
        ) {
            return;
        }
        let mut first = crate::core::game_client::GameClient::new().unwrap();
        let mut second = crate::core::game_client::GameClient::new().unwrap();
        let first_owner = first.window_manager_owner();
        let second_owner = second.window_manager_owner();
        let first_window =
            first_owner.with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        let second_window =
            second_owner.with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        assert_eq!(first_window.borrow().id, second_window.borrow().id);
        assert!(!Rc::ptr_eq(&first_window, &second_window));
        first
            .with_receiving_shell(None, |shell, effects| {
                shell.init().unwrap();
                shell.push("Menus/MainMenu.wnd", false, effects).unwrap();
            })
            .unwrap();
        second
            .with_receiving_shell(None, |shell, effects| {
                shell.init().unwrap();
                shell.push("Menus/MainMenu.wnd", false, effects).unwrap();
            })
            .unwrap();
        assert_eq!(
            first_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(1)
        );
        assert_eq!(
            second_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(1)
        );
        let late_first_owner = first_owner.clone();
        second
            .with_receiving_shell(None, |shell, effects| {
                shell.reset_receiving(effects).unwrap()
            })
            .unwrap();
        assert_eq!(
            second_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(0)
        );
        assert_eq!(
            late_first_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(1)
        );
        assert!(first_owner.with_manager_ref(|manager| {
            manager.get_window_by_id(first_window.borrow().id).is_some()
        }));
        assert!(second_owner.with_manager_ref(|manager| {
            manager
                .get_window_by_id(second_window.borrow().id)
                .is_some()
        }));
        late_first_owner.queue_shell_operation_with_effects(|shell, effects| {
            assert_eq!(shell.top_filename(), Some("Menus/MainMenu.wnd"));
            shell.pop(effects).unwrap();
        });
        first.with_window_event_effects(None, |_| {});
        assert_eq!(
            late_first_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(1)
        );
        assert_eq!(
            late_first_owner.with_shell_ref(|shell| shell.top_filename().map(str::to_owned)),
            Some(Some("Menus/MainMenu.wnd".into()))
        );
        first
            .with_receiving_shell(None, |shell, effects| {
                shell.shutdown_complete(None, false, effects).unwrap()
            })
            .unwrap();
        assert_eq!(
            late_first_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(0)
        );
        first
            .with_receiving_shell(None, |shell, effects| {
                shell.push("Menus/MainMenu.wnd", false, effects).unwrap()
            })
            .unwrap();
        assert_eq!(
            late_first_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(1)
        );
        assert_eq!(
            second_owner.with_shell_ref(|shell| shell.get_screen_count()),
            Some(0)
        );
    }

    #[test]
    fn shell_residuals_and_deferred_pushes_are_receiving_owner_state() {
        crate::test_support::ensure_ambient_host();
        use crate::gui::shell::ResidualShellMapAction;
        let first = WindowManagerOwner::new();
        let second = WindowManagerOwner::new();
        assert!(first.queue_deferred_shell_push("Menus/MainMenu.wnd"));
        assert!(!first.queue_deferred_shell_push("Menus/MainMenu.wnd"));
        assert!(second.queue_deferred_shell_push("Menus/OptionsMenu.wnd"));
        assert_eq!(
            first.drain_deferred_shell_pushes(),
            vec!["Menus/MainMenu.wnd".to_string()]
        );
        assert_eq!(second.clear_deferred_shell_pushes(), 1);
        assert!(second.drain_deferred_shell_pushes().is_empty());
        first.set_residual_shell_map(ResidualShellMapAction::Show, true);
        second.set_residual_shell_map(ResidualShellMapAction::Hide, false);
        assert!(first.residual_shell_map_on());
        assert!(!second.residual_shell_map_on());
        assert_eq!(
            first.residual_shell_map_action(),
            ResidualShellMapAction::Show
        );
        assert_eq!(
            second.residual_shell_map_action(),
            ResidualShellMapAction::Hide
        );
    }

    #[test]
    fn owner_borrow_unwinds_and_keeps_callback_queues_separate() {
        crate::test_support::ensure_ambient_host();
        use std::cell::RefCell;
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let mut first = crate::core::game_client::GameClient::new().unwrap();
        let mut second = crate::core::game_client::GameClient::new().unwrap();
        let first_owner = first.window_manager_owner();
        let second_owner = second.window_manager_owner();
        let first_log = Rc::new(RefCell::new(Vec::new()));
        let second_log = Rc::new(RefCell::new(Vec::new()));
        let result = Rc::clone(&first_log);
        first_owner
            .queue_window_operation_with_effects(move |_, _| result.borrow_mut().push("first"));
        first.with_window_event_effects(None, |_| {});
        let result = Rc::clone(&second_log);
        second_owner
            .queue_window_operation_with_effects(move |_, _| result.borrow_mut().push("second"));
        second.with_window_event_effects(None, |_| {});
        assert_eq!(&*first_log.borrow(), &["first"]);
        assert_eq!(&*second_log.borrow(), &["second"]);
        let _ = catch_unwind(AssertUnwindSafe(|| {
            first_owner.with_manager(|_| {
                second_owner.with_manager(|_| panic!("exercise actual owner borrow unwind"))
            })
        }));
        first_owner.with_manager(|_| first_log.borrow_mut().push("after unwind"));
        assert_eq!(&*first_log.borrow(), &["first", "after unwind"]);
    }
}
