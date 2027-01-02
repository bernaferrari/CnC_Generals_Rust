//! In-Game UI Callback Functions
//!
//! This module contains callback functions for in-game UI elements
//! such as chat, replay controls, diplomacy, etc.

use crate::display::view::{Point3, with_tactical_view};
use crate::game_text::GameText;
use crate::gui::control_bar::publish_host_select_next_idle_worker;
use crate::message_stream::{GameMessage, GameMessageType};
use crate::gui::{
    GameWindow, WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled,
    write_input_focus_response,
};

use crate::language_filter::get_language_filter;
use game_engine::common::ini::get_global_data;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::game_common::Relationship;
use gamelogic::helpers::TheGameLogic;
use generals_game_domain::primitives::PlayerIndex;
use gamelogic::player::ThePlayerList;
use log::{debug, info, warn};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use std::time::SystemTime;

const KEY_ESC: usize = 0x1B;

/// In-game chat types
#[derive(Debug, Clone, PartialEq)]
pub enum InGameChatType {
    Allies,
    Everyone,
    Players,
}

/// In-game chat system
pub struct InGameChatCallbacks {
    active: bool,
    chat_type: InGameChatType,
    history: VecDeque<ChatEntry>,
    /// C++ ConnectionManager.cpp:599-612: disconnect chat is routed to the
    /// disconnect screen, kept separate from in-game chat history.
    disconnect_history: VecDeque<ChatEntry>,
    max_history: usize,
    ui: InGameChatUiState,
    last_action: ResidualInGameChatAction,
    last_text: String,
}

/// Chat message entry stored by the in-game UI system.
#[derive(Debug, Clone)]
pub struct ChatEntry {
    pub sender_id: u8,
    pub message: String,
    pub target_mask: i32,
    pub is_disconnect: bool,
    pub timestamp: SystemTime,
    pub chat_type: InGameChatType,
}

#[derive(Clone)]
struct ChatWindows {
    layout: Rc<RefCell<WindowLayout>>,
    parent: Rc<RefCell<GameWindow>>,
    text_entry: Rc<RefCell<GameWindow>>,
    chat_type_text: Rc<RefCell<GameWindow>>,
}
#[derive(Default)]
enum ChatLayoutPhase {
    #[default]
    Absent,
    Live(ChatWindows),
    Retiring(ChatWindows),
}
impl ChatLayoutPhase {
    fn windows(&self) -> Option<&ChatWindows> {
        match self {
            Self::Absent => None,
            Self::Live(windows) | Self::Retiring(windows) => Some(windows),
        }
    }
}
#[derive(Default)]
struct InGameChatUiState {
    phase: ChatLayoutPhase,
    generation: u64,
    saved_text: String,
    just_hid: bool,
}
mod chat_owner;
pub use chat_owner::*;

fn handle_slash_commands(
    message: &str,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let trimmed = message.trim();
    if !trimmed.starts_with('/') {
        return false;
    }

    let mut parts = trimmed[1..].split_whitespace();
    let Some(cmd) = parts.next() else {
        return false;
    };

    if cmd.eq_ignore_ascii_case("host") {
        effects.message("Hosting qr2:0 thread:0");
        return true;
    }

    false
}

impl InGameChatCallbacks {
    pub fn new() -> Self {
        Self {
            active: false,
            chat_type: InGameChatType::Allies,
            history: VecDeque::new(),
            disconnect_history: VecDeque::new(),
            max_history: 200,
            ui: Default::default(),
            last_action: ResidualInGameChatAction::None,
            last_text: String::new(),
        }
    }
    pub fn get_chat_type(&self) -> &InGameChatType {
        &self.chat_type
    }
    pub fn get_history(&self) -> Vec<ChatEntry> {
        self.history.iter().cloned().collect()
    }

    /// C++ ConnectionManager.cpp:614-653: filter incoming chat by target mask,
    /// mute, and observer rules; format `[name] text`; route disconnect chat
    /// separately for the disconnect voting screen.
    #[allow(clippy::too_many_arguments)]
    pub fn receive_network_message_filtered(
        &mut self,
        sender_id: u8,
        sender_name: &str,
        message: String,
        target_mask: i32,
        is_disconnect: bool,
        local_slot: u8,
        local_is_observer: bool,
        sender_is_observer: bool,
        sender_is_muted: bool,
    ) -> Option<String> {
        let can_see = (local_is_observer || !sender_is_observer) && !sender_is_muted;
        if !can_see {
            return None;
        }
        let local_bit = 1i32.checked_shl(u32::from(local_slot)).unwrap_or(0);
        if !is_disconnect && (target_mask & local_bit) == 0 {
            return None;
        }

        let chat_type = map_target_mask(target_mask);
        let display_name = if sender_name.trim().is_empty() {
            format!("P{sender_id}")
        } else {
            sender_name.to_string()
        };
        let ui_line = format!("[{display_name}] {message}");
        let entry = ChatEntry {
            sender_id,
            message,
            target_mask,
            is_disconnect,
            timestamp: game_engine::common::clock::wall_time(),
            chat_type,
        };
        if is_disconnect {
            self.disconnect_history.push_back(entry);
            while self.disconnect_history.len() > self.max_history {
                self.disconnect_history.pop_front();
            }
        } else {
            self.history.push_back(entry);
            while self.history.len() > self.max_history {
                self.history.pop_front();
            }
        }
        Some(ui_line)
    }

    pub fn receive_network_message(
        &mut self,
        sender_id: u8,
        message: String,
        target_mask: i32,
        is_disconnect: bool,
    ) -> String {
        let chat_type = map_target_mask(target_mask);

        self.history.push_back(ChatEntry {
            sender_id,
            message,
            target_mask,
            is_disconnect,
            timestamp: game_engine::common::clock::wall_time(),
            chat_type: chat_type.clone(),
        });

        while self.history.len() > self.max_history {
            self.history.pop_front();
        }

        let ui_line = self
            .history
            .back()
            .map(|entry| {
                if is_disconnect {
                    format!("[DISCONNECT] P{}: {}", sender_id, entry.message)
                } else {
                    format!("P{}: {}", sender_id, entry.message)
                }
            })
            .expect("just-admitted chat entry");

        if is_disconnect {
            warn!(
                "Chat disconnect event from player {} (mask {})",
                sender_id, target_mask
            );
        } else {
            debug!(
                "Chat message from player {}: {}",
                sender_id,
                self.history
                    .back()
                    .map(|entry| entry.message.as_str())
                    .unwrap_or("")
            );
        }
        ui_line
    }
}

impl Default for InGameChatCallbacks {
    fn default() -> Self {
        Self::new()
    }
}

/// Replay control system
pub struct ReplayControlCallbacks {
    playing: bool,
    paused: bool,
    fast_forward: bool,
    position: f64,
    last_action: ResidualReplayControlAction,
}

impl ReplayControlCallbacks {
    pub fn new() -> Self {
        Self {
            playing: false,
            paused: false,
            fast_forward: false,
            position: 0.0,
            last_action: ResidualReplayControlAction::None,
        }
    }

    /// Handle replay control system messages
    pub fn system(
        &mut self,
        window: &mut GameWindow,
        msg: WindowMessage,
        _data1: WindowMsgData,
        _data2: WindowMsgData,
    ) -> WindowMsgHandled {
        debug!(
            "Replay control system message: {:?} for window: {}",
            msg,
            window.get_name()
        );

        match msg {
            WindowMessage::GadgetSelected => WindowMsgHandled::Handled,
            _ => WindowMsgHandled::Ignored,
        }
    }

    /// Handle replay control input messages
    pub fn input(
        &mut self,
        window: &mut GameWindow,
        msg: WindowMessage,
        _data1: WindowMsgData,
        _data2: WindowMsgData,
    ) -> WindowMsgHandled {
        debug!(
            "Replay control input message: {:?} for window: {}",
            msg,
            window.get_name()
        );
        WindowMsgHandled::Ignored
    }

    /// Get current replay state
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn get_position(&self) -> f64 {
        self.position
    }

    /// Start playback without gadget wiring.
    pub fn play(&mut self) {
        self.playing = true;
        self.paused = false;
    }

    /// Pause playback.
    pub fn pause(&mut self) {
        self.playing = false;
        self.paused = true;
    }

    /// Stop and reset position.
    pub fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
        self.position = 0.0;
        self.fast_forward = false;
    }

    /// Seek normalized position 0.0..=1.0.
    pub fn seek(&mut self, position: f64) {
        self.position = position.clamp(0.0, 1.0);
    }
}
impl Default for ReplayControlCallbacks {
    fn default() -> Self {
        Self::new()
    }
}

/// Idle worker system
pub struct IdleWorkerCallbacks {
    worker_count: i32,
    idle_workers: Vec<generals_game_domain::primitives::ObjectID>,
    next_index: usize,
}

impl IdleWorkerCallbacks {
    pub fn new() -> Self {
        Self {
            worker_count: 0,
            idle_workers: Vec::new(),
            next_index: 0,
        }
    }

    /// C++ InGameUI.cpp5444-5480 performs each list mutation immediately.
    /// Consume the completed callbacks in that same order for this receiver.
    pub fn apply_idle_worker_events(
        &mut self,
        local_player: i32,
        events: impl IntoIterator<Item = generals_presentation::draw::IdleWorkerEvent>,
    ) {
        use generals_presentation::draw::IdleWorkerEvent;
        for event in events {
            match event {
                IdleWorkerEvent::Add { object, player } if player == local_player => {
                    if !self.idle_workers.contains(&object) {
                        self.idle_workers.push(object);
                    }
                }
                IdleWorkerEvent::Remove { object, player } if player == local_player => {
                    self.idle_workers.retain(|id| *id != object);
                }
                _ => {}
            }
        }
        self.worker_count = self.idle_workers.len() as i32;
    }

}

impl Default for IdleWorkerCallbacks {
    fn default() -> Self {
        Self::new()
    }
}

/// Mutable callbacks belong to exactly one GameClient's MenuManager.
#[derive(Default)]
pub struct InGameUISystem {
    chat: InGameChatCallbacks,
    replay: ReplayControlCallbacks,
    idle_worker: IdleWorkerCallbacks,
}
impl InGameUISystem {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn chat(&self) -> &InGameChatCallbacks {
        &self.chat
    }
    pub fn chat_mut(&mut self) -> &mut InGameChatCallbacks {
        &mut self.chat
    }
    pub fn replay(&self) -> &ReplayControlCallbacks {
        &self.replay
    }
    pub fn idle_worker(&self) -> &IdleWorkerCallbacks {
        &self.idle_worker
    }
    pub(crate) fn assign_chat_type(
        &mut self,
        chat_type: InGameChatType,
    ) -> Option<Rc<RefCell<GameWindow>>> {
        self.chat.chat_type = chat_type;
        self.chat
            .ui
            .phase
            .windows()
            .map(|windows| windows.chat_type_text.clone())
    }
}

fn map_target_mask(target_mask: i32) -> InGameChatType {
    if target_mask == -1 || target_mask == 0 {
        InGameChatType::Everyone
    } else {
        InGameChatType::Players
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_control_input_is_always_ignored_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut replay = ReplayControlCallbacks::new();
        let mut window = GameWindow::new();

        assert_eq!(
            replay.input(&mut window, WindowMessage::GadgetSelected, 0, 0),
            WindowMsgHandled::Ignored
        );
        assert_eq!(
            replay.input(
                &mut window,
                WindowMessage::Char,
                KEY_ESC as WindowMsgData,
                0
            ),
            WindowMsgHandled::Ignored
        );
        assert_eq!(
            replay.system(&mut window, WindowMessage::GadgetSelected, 0, 0),
            WindowMsgHandled::Handled
        );
    }

    #[test]
    fn idle_worker_popup_publishes_typed_host_request_when_bridge_enabled() {
        crate::test_support::ensure_ambient_host();
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        transport_ui.admit_native_control_bar_transport();

        let mut owner = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut messages = Vec::new();
        let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        effects.ui = Some(&mut transport_ui);
        effects.menus = Some(
            owner.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        let mut window = GameWindow::new();
        let button_id = NameKeyGenerator::name_to_key("IdleWorker.wnd:ButtonSelectNextIdleWorker")
            as WindowMsgData;
        assert_eq!(
            idle_worker_system_receiving(
                &mut window,
                WindowMessage::GadgetSelected,
                button_id,
                0,
                &mut effects
            ),
            WindowMsgHandled::Handled
        );
        assert!(matches!(
            crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui).as_slice(),
            [crate::gui::control_bar::HostControlBarRequest::SelectNextIdleWorker]
        ));
    }
}

/// Last InGameChat action recorded on this UI state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualInGameChatAction {
    None = 0,
    Show = 1,
    Hide = 2,
    Toggle = 3,
    Clear = 4,
    SetTypeEveryone = 5,
    SetTypeAllies = 6,
    SetTypePlayers = 7,
    Submit = 8,
    Reset = 9,
}

#[cfg(test)]
mod os_wnd_tests {
    use super::*;
    fn install_named_button(
        client: &mut crate::core::game_client::GameClient,
        name: &str,
        x: i32,
        y: i32,
    ) {
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                let button = manager
                    .create_window(None, x, y, 80, 24, effects)
                    .expect(name);
                button.borrow_mut().set_name(name);
                let _ = button.borrow_mut().hide_without_manager_side_effects(false);
            });
        });
    }

}

// ---------------------------------------------------------------------------
// IdleWorker control helpers
// ---------------------------------------------------------------------------

/// Last ReplayControl action recorded on this UI state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualReplayControlAction {
    None = 0,
    Play = 1,
    Pause = 2,
    Stop = 3,
    FastForward = 4,
    Seek = 5,
}

#[cfg(test)]
mod replay_control_os_wnd_tests {
    use super::*;
    fn install_named_button(
        client: &mut crate::core::game_client::GameClient,
        name: &str,
        x: i32,
        y: i32,
    ) {
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                let button = manager
                    .create_window(None, x, y, 80, 24, effects)
                    .expect(name);
                button.borrow_mut().set_name(name);
                let _ = button.borrow_mut().hide_without_manager_side_effects(false);
            });
        });
    }
}

#[cfg(test)]
mod owned_idle_worker_event_tests {
    use super::*;
    use generals_presentation::draw::{IdleWorkerEvent, IdleWorkerEvents};
}

/// ReplayControls.cpp intentionally has no playback mutations in these callbacks.
/// The actual native Recorder remains driven by its existing receiving host route.
pub fn replay_control_system_receiving(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_ingame_ui(|owner| owner.replay.system(window, msg, data1, data2))
}
pub fn replay_control_input_receiving(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_ingame_ui(|owner| owner.replay.input(window, msg, data1, data2))
}
fn legacy_select_next_idle_worker(
    idle_worker_ids: &[generals_game_domain::primitives::ObjectID],
    local_player: i32,
) -> Option<generals_presentation::client_dto::ClientSelectionCycleTarget> {
    // Ownerless compatibility harness: preserve the documented process-active
    // OBJECT_REGISTRY/get_selection_manager fallback. Bound receiving UIs never
    // enter this path, even when their exact world is empty.
    let first = *idle_worker_ids.first()?;
    let selection_manager = gamelogic::commands::selection::get_selection_manager();
    let current = selection_manager
        .read()
        .ok()
        .and_then(|manager| {
            manager
                .get_player_selection_ref(local_player)
                .map(|selection| selection.get_selected_objects())
        })
        .unwrap_or_default();
    let worker_id = if current.len() == 1 {
        let selected = current[0];
        idle_worker_ids
            .iter()
            .position(|id| *id == selected)
            .map(|index| idle_worker_ids[(index + 1) % idle_worker_ids.len()])
            .unwrap_or(first)
    } else {
        first
    };

    let registry = &gamelogic::object::registry::OBJECT_REGISTRY;
    let worker = registry.get_object(worker_id)?;
    let (worker_position, contained_by) = worker
        .read()
        .ok()
        .map(|object| (*object.get_position(), object.get_contained_by()))?;
    let target = if let Some(container_id) = contained_by {
        registry
            .with_object(container_id, |container| {
                generals_presentation::client_dto::ClientSelectionCycleTarget {
                    object_id: container_id,
                    position: *container.get_position(),
                }
            })
            .unwrap_or(generals_presentation::client_dto::ClientSelectionCycleTarget {
                object_id: worker_id,
                position: worker_position,
            })
    } else {
        generals_presentation::client_dto::ClientSelectionCycleTarget {
            object_id: worker_id,
            position: worker_position,
        }
    };

    if let Ok(mut manager) = selection_manager.write() {
        if let Some(selection) = manager.get_player_selection(local_player) {
            selection.select_objects(
                vec![target.object_id],
                generals_game_domain::primitives::SelectionType::Replace,
            );
        }
    }
    Some(target)
}

/// Shared retail `InGameUI::selectNextIdleWorker` action for both idle-worker
/// controls. Exact bound worlds resolve and mutate through ClientSelectionPort;
/// ownerless harnesses use the documented process-active fallback above.
pub(crate) fn select_next_idle_worker_receiving(
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let idle_worker_ids = effects.with_ingame_ui(|owner| owner.idle_worker.idle_workers.clone());
    if idle_worker_ids.is_empty() {
        return false;
    }

    let bound_world = effects.ui().logic_world();
    let target = if let Some(world) = bound_world {
        let handle = gamelogic::helpers::ClientVisualHandle::new(world);
        let player_status = handle.player_status_port();
        let Some(player_id) =
            generals_presentation::client_ports::ClientPlayerStatusQueryPort::local_player_index(
                &player_status,
            )
        else {
            return false;
        };
        if player_id < 0 {
            return false;
        }
        let selection = handle.selection_port();
        generals_presentation::client_ports::ClientSelectionStatePort::select_next_idle_worker(
            &selection,
            player_id,
            &idle_worker_ids,
        )
    } else {
        let Some(local) = ThePlayerList()
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
        else {
            return false;
        };
        legacy_select_next_idle_worker(&idle_worker_ids, local)
    };
    let Some(target) = target else {
        return false;
    };

    // C++ both issues the selected-group message and centers the tactical view
    // on the final object (the worker's container when contained).
    effects
        .emitted_messages
        .push(GameMessage::new(GameMessageType::CreateSelectedGroup(
            true,
            vec![target.object_id],
        )));
    with_tactical_view(|view| {
        view.look_at(&Point3::new(
            target.position.x,
            target.position.y,
            target.position.z,
        ));
    });
    true
}

fn idle_worker_local_player_index(
    ui: &crate::core::subsystems::InGameUISubsystem,
) -> Option<PlayerIndex> {
    if let Some(world) = ui.logic_world() {
        let port = gamelogic::helpers::ClientVisualHandle::new(world).player_status_port();
        return generals_presentation::client_ports::ClientPlayerStatusQueryPort::local_player_index(
            &port,
        );
    }
    // Ownerless compatibility harness: preserve the legacy active-roster input.
    ThePlayerList()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())
}

pub fn idle_worker_system_receiving(
    _window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    use crate::core::game_client::ClientInputAuthority;
    match msg {
        WindowMessage::InputFocus => write_input_focus_response(data1, data2, true),
        WindowMessage::GadgetSelected => {
            if data1 as u32
                == NameKeyGenerator::name_to_key("IdleWorker.wnd:ButtonSelectNextIdleWorker")
            {
                if effects.input_authority() == ClientInputAuthority::NativeHosted {
                    if !publish_host_select_next_idle_worker(
                        effects.input_provenance(),
                        effects.ui_mut(),
                    ) {
                        log::error!(
                            "native idle worker callback has no receiving host request route"
                        );
                        return WindowMsgHandled::Ignored;
                    }
                } else {
                    select_next_idle_worker_receiving(effects);
                }
            }
            WindowMsgHandled::Handled
        }
        WindowMessage::None => {
            if effects.input_authority() == ClientInputAuthority::StandaloneCore {
                let world = effects.ui().logic_world();
                let events =
                    gamelogic::helpers::TheInGameUI::take_idle_worker_events(world.as_deref());
                let local = idle_worker_local_player_index(effects.ui())
                    .unwrap_or(generals_game_domain::primitives::PLAYER_INDEX_INVALID);
                let count = effects.with_ingame_ui(|owner| {
                    owner
                        .idle_worker
                        .apply_idle_worker_events(local as i32, events);
                    owner.idle_worker.worker_count
                });
                let enabled = count > 0 && effects.ui().get_input_enabled();
                effects.with_manager(|manager, _| {
                    if let Some(button) = manager.get_window_by_id(NameKeyGenerator::name_to_key(
                        "ControlBar.wnd:ButtonIdleWorker",
                    ) as i32)
                    {
                        let _ = button.borrow_mut().enable(enabled);
                    }
                });
            }
            // Native already presents its actual Main idle roster; never consume
            // the separate Core queue or overwrite that owner's button state.
            WindowMsgHandled::Handled
        }
        _ => WindowMsgHandled::Ignored,
    }
}
