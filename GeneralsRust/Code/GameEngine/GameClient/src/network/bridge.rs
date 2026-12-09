use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use game_network::{
    ExecutedFrame, FrameListener, NetCommandType, commands::CommandPayload, get_network,
};
use log::{debug, warn};

use crate::gui::load_screen::{
    clear_map_transfer_liteupdate_hook, register_map_transfer_liteupdate_hook,
};
use crate::message_stream::command_list::get_command_list;
use crate::message_stream::game_message::{GameMessage, GameMessageType};

use super::command_conversion::{decode_game_command, log_unsupported_command};

#[derive(Debug, Clone)]
pub struct NetworkProgressState {
    pub progress_type: game_network::commands::ProgressType,
    pub percentage: u8,
    pub last_command: NetCommandType,
}

/// One chat line received from the network, queued for the GUI thread (the
/// in-game chat lives on the window manager owner, which the network frame
/// listener cannot reach from its own thread).
#[derive(Debug, Clone)]
pub struct IncomingChat {
    pub sender_id: u8,
    pub message: String,
    pub target_mask: i32,
    pub is_disconnect: bool,
}

/// Bound on undelivered chat lines (oldest dropped first).
const MAX_PENDING_CHAT: usize = 256;

type ChatInbox = Arc<Mutex<VecDeque<IncomingChat>>>;

/// Progress map owned by the installed bridge (shared with the frame listener).
fn empty_progress() -> Arc<Mutex<HashMap<u8, NetworkProgressState>>> {
    Arc::new(Mutex::new(HashMap::new()))
}


/// Handle returned when the bridge is installed.  Dropping this handle will
/// automatically unregister the frame listener from the networking layer.
pub struct NetworkBridgeHandle {
    network: Arc<game_network::NetworkInterface>,
    listener_id: game_network::FrameListenerId,
    progress: Arc<Mutex<HashMap<u8, NetworkProgressState>>>,
    timeout_game_start: Arc<AtomicBool>,
    chat: ChatInbox,
}

impl NetworkBridgeHandle {
    /// Chat lines received since the last call, oldest first. The GUI thread
    /// owns delivery into the in-game chat.
    pub fn take_incoming_chat(&self) -> Vec<IncomingChat> {
        self.chat
            .lock()
            .map(|mut inbox| inbox.drain(..).collect())
            .unwrap_or_default()
    }

    /// Snapshot of per-player loading progress (C++ GameLogic::processProgress).
    pub fn player_load_progress(&self) -> HashMap<u8, NetworkProgressState> {
        self.progress
            .lock()
            .map(|map| map.clone())
            .unwrap_or_default()
    }

    /// True when every expected player has reported LoadComplete (100%) or a
    /// TimeoutStart force-start arrived (C++ GameLogic.cpp:4250-4322).
    pub fn is_all_players_loaded(&self, expected_players: &[u8]) -> bool {
        if self.timeout_game_start.load(Ordering::SeqCst) {
            return true;
        }
        let Ok(map) = self.progress.lock() else {
            return false;
        };
        expected_players.iter().all(|pid| {
            map.get(pid).is_some_and(|state| {
                state.last_command == NetCommandType::LoadComplete || state.percentage >= 100
            })
        })
    }

    /// Attempt to install the bridge. Returns `None` when the networking layer
    /// has not been initialised (e.g. single-player or early startup).
    pub fn install(runtime: &mut crate::gui::load_screen::LoadScreenRuntime) -> Option<Self> {
        let network = get_network()?;
        let progress = empty_progress();
        let progress_for_listener = Arc::clone(&progress);
        let timeout_game_start = Arc::new(AtomicBool::new(false));
        let timeout_for_listener = Arc::clone(&timeout_game_start);
        let chat = ChatInbox::default();
        let chat_for_listener = Arc::clone(&chat);

        let listener: FrameListener = Arc::new(move |frame: &ExecutedFrame| {
            handle_executed_frame(
                frame,
                &progress_for_listener,
                &timeout_for_listener,
                &chat_for_listener,
            );
        });

        let listener_id = network.register_frame_listener(listener);
        debug!("Registered network frame listener with id {}", listener_id);

        let liteupdate_network = Arc::clone(&network);
        register_map_transfer_liteupdate_hook(runtime, move |_mouse| {
            if let Err(err) = pollster::block_on(liteupdate_network.update()) {
                warn!("Map transfer liteupdate failed: {err}");
            }
        });
        debug!("Registered map-transfer liteupdate hook");

        Some(Self {
            network,
            listener_id,
            progress,
            timeout_game_start,
            chat,
        })
    }

    /// Clear the map-transfer liteupdate hook owned by `runtime` (call before drop).
    pub fn uninstall_hooks(runtime: &mut crate::gui::load_screen::LoadScreenRuntime) {
        clear_map_transfer_liteupdate_hook(runtime);
        debug!("Cleared map-transfer liteupdate hook");
    }
}

impl Drop for NetworkBridgeHandle {
    fn drop(&mut self) {
        if self.network.unregister_frame_listener(self.listener_id) {
            debug!(
                "Unregistered network frame listener with id {}",
                self.listener_id
            );
        } else {
            warn!(
                "Failed to unregister network frame listener with id {}",
                self.listener_id
            );
        }
    }
}

fn handle_executed_frame(
    frame: &ExecutedFrame,
    progress_map: &Arc<Mutex<HashMap<u8, NetworkProgressState>>>,
    timeout_game_start: &Arc<AtomicBool>,
    chat_inbox: &ChatInbox,
) {
    for command in &frame.commands {
        match command.command_type {
            NetCommandType::GameCommand => {
                if let CommandPayload::GameCommand(data) = &command.payload {
                    match decode_game_command(data, command.player_id) {
                        Some(message) => append_to_command_list(message),
                        None => log_unsupported_command(data),
                    }
                }
            }
            NetCommandType::DestroyPlayer => {
                // C++ Network.cpp:635-655: enqueue MSG_SELF_DESTRUCT for the
                // target player index in GameLogic on every peer.
                if let CommandPayload::DestroyPlayer(data) = &command.payload {
                    let mut msg = GameMessage::new(GameMessageType::SelfDestruct(data.player_index));
                    msg.set_player_index(data.player_index as i32);
                    append_to_command_list(msg);
                }
            }
            NetCommandType::Chat | NetCommandType::DisconnectChat => {
                if let CommandPayload::Chat(chat) = &command.payload {
                    if let Ok(mut inbox) = chat_inbox.lock() {
                        if inbox.len() >= MAX_PENDING_CHAT {
                            inbox.pop_front();
                        }
                        inbox.push_back(IncomingChat {
                            sender_id: command.player_id,
                            message: chat.message.clone(),
                            target_mask: chat.target_mask,
                            is_disconnect: command.command_type == NetCommandType::DisconnectChat,
                        });
                    }
                }
            }
            NetCommandType::Progress => {
                if let CommandPayload::Progress(progress) = &command.payload {
                    if let Ok(mut map) = progress_map.lock() {
                        map.insert(
                            command.player_id,
                            NetworkProgressState {
                                progress_type: progress.progress_type,
                                percentage: progress.percentage,
                                last_command: command.command_type,
                            },
                        );
                    }
                }
            }
            NetCommandType::LoadComplete => {
                // C++ ConnectionManager.cpp:766-779: LoadComplete has no payload
                // and marks this slot 100% loaded for isProgressComplete.
                if let Ok(mut map) = progress_map.lock() {
                    map.insert(
                        command.player_id,
                        NetworkProgressState {
                            progress_type: game_network::commands::ProgressType::Loading,
                            percentage: 100,
                            last_command: NetCommandType::LoadComplete,
                        },
                    );
                }
            }
            NetCommandType::TimeoutStart => {
                // C++ GameLogic.cpp:4296-4322: force-start when load timeout fires.
                timeout_game_start.store(true, Ordering::SeqCst);
                if let Ok(mut map) = progress_map.lock() {
                    map.insert(
                        command.player_id,
                        NetworkProgressState {
                            progress_type: game_network::commands::ProgressType::Loading,
                            percentage: 100,
                            last_command: NetCommandType::TimeoutStart,
                        },
                    );
                }
            }
            _ => {
                // For now ignore other command types (keep-alives, acks, etc.).
            }
        }
    }
}

fn append_to_command_list(message: GameMessage) {
    match get_command_list().write() {
        Ok(mut list) => list.append_message(message),
        Err(err) => warn!("Failed to lock command list for network command: {err}"),
    }
}
