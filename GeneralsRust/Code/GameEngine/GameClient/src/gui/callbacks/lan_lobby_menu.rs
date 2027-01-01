//! LanLobbyMenu.cpp — discover, join, host, and chat on TheLAN.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::rc::Rc;
use std::sync::Mutex;

use crate::game_text::GameText;
use crate::gui::callbacks::{
    lan_button_pushed, lan_is_shutting_down, set_lan_button_pushed, set_lan_is_shutting_down,
};
use crate::gui::gadgets::ListBoxItemData;
use crate::gui::{
    GLM_DOUBLE_CLICKED, GameWindow, LanPreferences, WindowLayout, WindowMessage, WindowMsgData,
    WindowMsgHandled, show_shell_map_if_available, write_input_focus_response,
};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_network::lan_api::{
    ChatType, LanEvent, LanGameInfo, LanResult, ensure_the_lan, reset_the_lan, the_lan,
};
use gamelogic::helpers::TheGameLogic;
use generals_game_domain::primitives::GAME_LAN;
use log::warn;

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const LAN_PLAYER_NAME_LENGTH: usize = 12;

#[derive(Default)]
pub(crate) struct LanLobbyState {
    parent_id: i32,
    button_back_id: i32,
    button_clear_id: i32,
    button_host_id: i32,
    button_join_id: i32,
    button_direct_connect_id: i32,
    button_emote_id: i32,
    text_entry_player_name_id: i32,
    text_entry_chat_id: i32,
    listbox_players_id: i32,
    listbox_chat_id: i32,
    listbox_games_id: i32,
    parent: Option<Rc<RefCell<GameWindow>>>,
    button_back: Option<Rc<RefCell<GameWindow>>>,
    button_clear: Option<Rc<RefCell<GameWindow>>>,
    button_host: Option<Rc<RefCell<GameWindow>>>,
    button_join: Option<Rc<RefCell<GameWindow>>>,
    button_direct_connect: Option<Rc<RefCell<GameWindow>>>,
    button_emote: Option<Rc<RefCell<GameWindow>>>,
    text_entry_player_name: Option<Rc<RefCell<GameWindow>>>,
    text_entry_chat: Option<Rc<RefCell<GameWindow>>>,
    listbox_players: Option<Rc<RefCell<GameWindow>>>,
    listbox_chat: Option<Rc<RefCell<GameWindow>>>,
    listbox_games: Option<Rc<RefCell<GameWindow>>>,
    default_name: String,
    just_entered: bool,
    initial_gadget_delay: i32,
    next_screen: Option<String>,
    socket_error: bool,
    /// Tracks whether an active LAN map transfer failed or hit the 120s timeout
    /// (`FileTransfer.cpp:24-28, 89-97`) so `LanEvent::GameStart` aborts with
    /// `GUI:CouldNotTransferMap` (`LANAPICallbacks.cpp:210-226`).
    map_transfer_failed: bool,
}

/// Outcome of C++ `DoAnyMapTransfers` on LAN game start (`LANAPICallbacks.cpp:210-226`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanMapTransferOutcome {
    Ready,
    MissingMapAbort,
    TransferFailedAbort,
}

/// Consume a live `FileProgressEvent` from `GameNetwork` so failed or 120s-timed-out
/// transfers (`expire_stalled_file_transfers`) abort LAN game start.
pub(crate) fn record_lan_file_transfer_progress(
    state: &mut LanLobbyState,
    event: &crate::game_network_crate::connection::FileProgressEvent,
) {
    match &event.status {
        crate::game_network_crate::connection::FileProgressStatus::Failed { .. } => {
            state.map_transfer_failed = true;
            add_chat_line(state, &GameText::fetch("GUI:CouldNotTransferMap"));
        }
        crate::game_network_crate::connection::FileProgressStatus::Completed => {
            state.map_transfer_failed = false;
        }
        _ => {}
    }
}

/// C++ `DoAnyMapTransfers` check (`LANAPICallbacks.cpp:210-226`):
/// verify the local client has the map (via `MapCache`, filesystem, or verified
/// slot flag) and no transfer failed/timed out before allowing game entry.
pub(crate) fn evaluate_lan_map_transfer_for_start(
    _map_name: &str,
    local_slot_has_map: bool,
    map_in_cache_or_fs: bool,
    transfer_failed: bool,
) -> LanMapTransferOutcome {
    if transfer_failed {
        return LanMapTransferOutcome::TransferFailedAbort;
    }
    if local_slot_has_map || map_in_cache_or_fs {
        LanMapTransferOutcome::Ready
    } else {
        LanMapTransferOutcome::MissingMapAbort
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LAN_LOBBY: Rc<RefCell<LanLobbyState>> =
        Rc::new(RefCell::new(LanLobbyState::default()));
    static TEST_LAN_EVENTS: std::cell::OnceCell<std::sync::Arc<Mutex<VecDeque<LanEvent>>>> =
        std::cell::OnceCell::new();
}

/// THREAD: producer -> consumer handoff. The tokio task spawned by
/// `pump_lan_events` pushes LAN events from the async runtime while the GUI
/// thread drains them; the queue lives on WindowManagerOwner.
fn events() -> std::sync::Arc<Mutex<VecDeque<LanEvent>>> {
    #[cfg(test)]
    {
        return TEST_LAN_EVENTS
            .with(|slot| slot.get_or_init(|| std::sync::Arc::new(Mutex::new(VecDeque::new()))).clone());
    }
    #[cfg(not(test))]
    {
        std::sync::Arc::new(Mutex::new(VecDeque::new()))
    }
}

fn state() -> Rc<RefCell<LanLobbyState>> {
    #[cfg(test)]
    {
        return TEST_LAN_LOBBY.with(Rc::clone);
    }
    #[cfg(not(test))]
    {
        Rc::new(RefCell::new(LanLobbyState::default()))
    }
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn local_ipv4() -> Ipv4Addr {
    let socket = UdpSocket::bind("0.0.0.0:0").ok();
    if let Some(socket) = socket {
        let _ = socket.connect("8.8.8.8:80");
        if let Ok(addr) = socket.local_addr() {
            if let IpAddr::V4(v4) = addr.ip() {
                return v4;
            }
        }
    }
    Ipv4Addr::LOCALHOST
}

fn set_text(window: &Option<Rc<RefCell<GameWindow>>>, value: &str) {
    let Some(window) = window else {
        return;
    };
    if let Some(entry) = window.borrow_mut().text_entry_mut() {
        entry.set_text(value);
    }
}

fn get_text(window: &Option<Rc<RefCell<GameWindow>>>) -> String {
    let Some(window) = window else {
        return String::new();
    };
    window
        .borrow_mut()
        .text_entry_mut()
        .map(|e| e.text().to_string())
        .unwrap_or_default()
}

fn add_chat_line(state: &LanLobbyState, text: &str) {
    let Some(list) = state.listbox_chat.as_ref() else {
        return;
    };
    if let Some(mut box_) = list.borrow_mut().list_box_mut() {
        box_.add_item(text);
    }
}

fn reset_list(window: &Option<Rc<RefCell<GameWindow>>>) {
    let Some(window) = window else {
        return;
    };
    if let Some(mut box_) = window.borrow_mut().list_box_mut() {
        box_.clear();
    }
}

fn spawn_lan<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(fut);
}

fn pump_lan_events() {
    // Capture the queue on the GUI thread; the async task must not peel live
    // GameClient (non-Send) from the tokio worker.
    let queue = events();
    spawn_lan(async move {
        let mut guard = the_lan().lock().await;
        if let Some(api) = guard.as_mut() {
            match api.update().await {
                Ok(Some(event)) => {
                    if let Ok(mut q) = queue.lock() {
                        q.push_back(event);
                    }
                }
                Ok(None) => {}
                Err(err) => warn!("TheLAN update failed: {err}"),
            }
        }
    });
}

fn handle_lan_event(
    state: &mut LanLobbyState,
    event: LanEvent,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    match event {
        LanEvent::GameList(games) => {
            reset_list(&state.listbox_games);
            let Some(list) = state.listbox_games.as_ref() else {
                return;
            };
            if let Some(mut box_) = list.borrow_mut().list_box_mut() {
                for (idx, game) in games.iter().enumerate() {
                    let host = game
                        .get_host()
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| game.name.clone());
                    let label =
                        if matches!(game.state, game_network::lan_api::LanGameState::InProgress) {
                            format!("[{host}]")
                        } else {
                            host
                        };
                    box_.add_item_with_data(
                        idx as i32,
                        &label,
                        Some(ListBoxItemData::Integer(idx as i32)),
                    );
                }
            }
        }
        LanEvent::PlayerList(players) => {
            reset_list(&state.listbox_players);
            let Some(list) = state.listbox_players.as_ref() else {
                return;
            };
            if let Some(mut box_) = list.borrow_mut().list_box_mut() {
                for player in players {
                    box_.add_item(&player.name);
                }
            }
        }
        LanEvent::Chat(player, _ip, message, chat_type) => {
            let line = match chat_type {
                ChatType::System => message,
                ChatType::Emote => format!("{player} {message}"),
                ChatType::Normal => format!("[{player}] {message}"),
            };
            add_chat_line(state, &line);
        }
        LanEvent::GameJoin(LanResult::Ok, maybe_game) => {
            let owner = effects
                .window_manager_owner
                .expect("menu shell flags require WindowManagerOwner");
            if let Some(game) = maybe_game {
                sync_lan_game_info_to_setup(&game, owner);
            }
            set_lan_button_pushed(owner, true);
            state.next_screen = Some("Menus/LanGameOptionsMenu.wnd".to_string());
            let _ = crate::gui::shell::base::queue_shell_pop(effects);
        }
        LanEvent::GameOptionsUpdated(options) => {
            if let Some(owner) = effects.window_manager_owner.as_deref() {
                let setup_handle = owner.lan_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.game_info_mut();
                if !options.map_name.is_empty() {
                    info.set_map(options.map_name);
                }
                info.set_seed(options.seed as i32);
            }
        }
        LanEvent::PlayerJoin(name, slot_idx) => {
            if let Some(owner) = effects.window_manager_owner.as_deref() {
                let setup_handle = owner.lan_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.game_info_mut();
                if let Some(slot) = info.get_slot_mut(usize::from(slot_idx)) {
                    slot.set_state(crate::gui::skirmish_setup::SlotState::Player, name, 0);
                }
            }
        }
        LanEvent::AcceptStatus(ip, accepted) => {
            if let (Some(owner), IpAddr::V4(v4)) = (effects.window_manager_owner.as_deref(), ip) {
                let ip_u32 = u32::from(v4);
                let setup_handle = owner.lan_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.game_info_mut();
                for idx in 0..8 {
                    if let Some(slot) = info.get_slot_mut(idx) {
                        if slot.is_player_by_ip(ip_u32) {
                            if accepted {
                                slot.set_accept();
                            } else {
                                slot.un_accept();
                            }
                        }
                    }
                }
            }
        }
        LanEvent::MapStatus(ip, has_map) => {
            if let (Some(owner), IpAddr::V4(v4)) = (effects.window_manager_owner.as_deref(), ip) {
                let ip_u32 = u32::from(v4);
                let setup_handle = owner.lan_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.game_info_mut();
                for idx in 0..8 {
                    if let Some(slot) = info.get_slot_mut(idx) {
                        if slot.is_player_by_ip(ip_u32) {
                            slot.set_map_availability(has_map);
                        }
                    }
                }
            }
        }
        LanEvent::GameJoin(result, _) if result != LanResult::Busy => {
            add_chat_line(state, &GameText::fetch("LAN:JoinFailed"));
        }
        LanEvent::GameCreate(LanResult::Ok) => {
            set_lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
            spawn_lan(async move {
                let mut guard = the_lan().lock().await;
                if let Some(api) = guard.as_mut() {
                    let _ = api.request_lobby_leave(false).await;
                }
            });
            state.next_screen = Some("Menus/LanGameOptionsMenu.wnd".to_string());
            let _ = crate::gui::shell::base::queue_shell_pop(effects);
        }
        LanEvent::GameCreate(LanResult::GameExists) => {
            add_chat_line(state, &GameText::fetch("LAN:ErrorGameExists"));
        }
        LanEvent::GameCreate(LanResult::Busy) => {
            add_chat_line(state, &GameText::fetch("LAN:ErrorBusy"));
        }
        LanEvent::GameCreate(_) => {
            add_chat_line(state, &GameText::fetch("LAN:ErrorUnknown"));
        }
        LanEvent::HostLeave => add_chat_line(state, &GameText::fetch("LAN:HostLeft")),
        LanEvent::PlayerLeave(name) => add_chat_line(state, &format!("{name} left")),
        LanEvent::GameStartTimer(seconds) => {
            let key = if seconds == 1 {
                "LAN:GameStartTimerSingular"
            } else {
                "LAN:GameStartTimerPlural"
            };
            add_chat_line(
                state,
                &GameText::fetch(key).replace("%d", &seconds.to_string()),
            );
        }
        LanEvent::GameStart => {
            // C++ LANAPICallbacks.cpp:166-246: verify map availability / perform
            // DoAnyMapTransfers, aborting with GUI:CouldNotTransferMap on missing
            // map or failed/timed-out transfer instead of starting with a missing map.
            let owner = effects
                .window_manager_owner
                .expect("menu shell flags require WindowManagerOwner");
            set_lan_button_pushed(owner, true);
            let local_ip_u32 = u32::from(local_ipv4());
            let (map_name, local_has_map, missing_player_mask, is_host, map_contents_mask) = {
                let setup_handle = owner.lan_setup();
                let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.game_info();
                let map = info.get_map().to_string();
                let contents_mask = info.get_map_contents_mask();
                let mut has_map = false;
                let mut missing_mask: u8 = 0;
                let mut host = false;
                for idx in 0..8 {
                    if let Some(slot) = info.get_slot(idx) {
                        if slot.is_player_by_ip(local_ip_u32) {
                            has_map = slot.has_map();
                            host = idx == 0;
                        }
                        if idx > 0 && slot.is_human() && !slot.has_map() {
                            missing_mask |= 1u8 << idx;
                        }
                    }
                }
                if !map.is_empty() && map != "NOMAP" {
                    (Some(map), has_map, missing_mask, host, contents_mask)
                } else {
                    (None, false, 0, false, 0)
                }
            };
            if let Some(map_name) = map_name {
                // C++ LANAPICallbacks.cpp:210-226 & FileTransfer.cpp:220-260:
                // run DoAnyMapTransfers when any human slot lacks the map and
                // check live GameNetwork transfer failures/timeouts before start.
                if let Some(net) = crate::game_network_crate::get_network() {
                    if missing_player_mask != 0 {
                        let files_ok = pollster::block_on(net.do_any_map_transfers(
                            &map_name,
                            map_contents_mask,
                            missing_player_mask,
                            is_host,
                            crate::game_network_crate::connection::FILE_TRANSFER_TIMEOUT,
                        ));
                        if !files_ok {
                            state.map_transfer_failed = true;
                        }
                    }
                    if pollster::block_on(net.has_failed_file_transfers()) {
                        state.map_transfer_failed = true;
                    }
                }
                let map_in_cache_or_fs = crate::map_util::get_map_cache_manager()
                    .lock()
                    .ok()
                    .and_then(|cache| cache.find_map(&map_name))
                    .is_some()
                    || std::path::Path::new(&map_name).exists();
                let outcome = evaluate_lan_map_transfer_for_start(
                    &map_name,
                    local_has_map,
                    map_in_cache_or_fs,
                    state.map_transfer_failed,
                );
                if outcome != LanMapTransferOutcome::Ready {
                    add_chat_line(state, &GameText::fetch("GUI:CouldNotTransferMap"));
                    set_lan_button_pushed(owner, false);
                    state.map_transfer_failed = false;
                    return;
                }
                {
                    let setup_handle = owner.lan_setup();
                    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                    setup.game_info_mut().start_game(0);
                }
                if let Some(data) = game_engine::common::ini::get_global_data() {
                    let mut data = data.write();
                    data.pending_file = map_name;
                }
                crate::gui::shell::base::queue_shell_operation_with_effects(
                    effects,
                    |shell, effects| {
                        let _ = shell.pop(effects);
                        let _ = shell.hide_shell(effects);
                    },
                );
                if let Some(port) = effects.session_port() {
                    port.prepare_new_game(GAME_LAN, 1, 0);
                } else {
                    TheGameLogic::prepare_new_game(GAME_LAN, 1, 0);
                }
            }
        }
        LanEvent::NetworkError(err) => {
            warn!("LAN socket error: {err}");
            state.socket_error = true;
        }
        _ => {}
    }
}

fn sync_lan_game_info_to_setup(
    game: &LanGameInfo,
    owner: &crate::gui::window_manager::WindowManagerOwner,
) {
    use crate::gui::skirmish_setup::SlotState;
    use game_network::lan_api::GameDifficulty;

    let setup_handle = owner.lan_setup();
    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.game_info_mut();
    info.reset();
    info.set_in_game();
    info.set_local_ip(u32::from(local_ipv4()));
    if !game.options.map_name.is_empty() {
        info.set_map(game.options.map_name.clone());
    }
    if let Some(crc) = game.map_crc {
        info.set_map_crc(crc);
    }
    info.set_seed(game.options.seed as i32);

    for (index, net_slot) in game.slots.iter().enumerate() {
        let Some(ui_slot) = info.get_slot_mut(index) else {
            break;
        };
        if let Some(player) = &net_slot.player {
            let ip_u32 = match player.ip {
                IpAddr::V4(v4) => u32::from(v4),
                IpAddr::V6(_) => 0,
            };
            ui_slot.set_state(SlotState::Player, player.name.clone(), ip_u32);
            ui_slot.set_map_availability(net_slot.has_map && player.has_map);
            if net_slot.has_accepted || player.has_accepted {
                ui_slot.set_accept();
            } else {
                ui_slot.un_accept();
            }
            if let Some(color) = net_slot.color {
                ui_slot.set_color(color as i32);
            }
            ui_slot.set_team_number(i32::from(net_slot.team));
        } else if net_slot.is_ai {
            let ai_state = match net_slot.ai_difficulty {
                Some(GameDifficulty::Easy) => SlotState::EasyAI,
                Some(GameDifficulty::Hard) => SlotState::BrutalAI,
                _ => SlotState::MedAI,
            };
            ui_slot.set_state(ai_state, String::new(), 0);
        } else if net_slot.is_open {
            ui_slot.set_state(SlotState::Open, String::new(), 0);
        } else {
            ui_slot.set_state(SlotState::Closed, String::new(), 0);
        }
    }
}

fn selected_game_offset(state: &LanLobbyState) -> Option<usize> {
    let list = state.listbox_games.as_ref()?;
    let mut box_ = list.borrow_mut();
    let listbox = box_.list_box_mut()?;
    listbox.selected_indices().first().copied()
}

fn request_join_selected(state: &LanLobbyState) {
    let Some(offset) = selected_game_offset(state) else {
        add_chat_line(state, &GameText::fetch("LAN:ErrorNoGameSelected"));
        return;
    };
    spawn_lan(async move {
        let mut guard = the_lan().lock().await;
        if let Some(api) = guard.as_mut() {
            if let Some(game) = api.lookup_game_by_offset(offset).await {
                if let Err(err) = api.request_game_join(&game, None).await {
                    warn!("LAN join failed: {err}");
                }
            }
        }
    });
}

pub fn lan_lobby_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    set_lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    if let Ok(mut q) = events().lock() {
        q.clear();
    }

    let slot = state();
    let mut state = slot.borrow_mut();
    *state = LanLobbyState::default();
    state.just_entered = true;
    state.initial_gadget_delay = 2;

    state.parent_id = name_to_id("LanLobbyMenu.wnd:LanLobbyMenuParent");
    state.button_back_id = name_to_id("LanLobbyMenu.wnd:ButtonBack");
    state.button_clear_id = name_to_id("LanLobbyMenu.wnd:ButtonClear");
    state.button_host_id = name_to_id("LanLobbyMenu.wnd:ButtonHost");
    state.button_join_id = name_to_id("LanLobbyMenu.wnd:ButtonJoin");
    state.button_direct_connect_id = name_to_id("LanLobbyMenu.wnd:ButtonDirectConnect");
    state.button_emote_id = name_to_id("LanLobbyMenu.wnd:ButtonEmote");
    state.text_entry_player_name_id = name_to_id("LanLobbyMenu.wnd:TextEntryPlayerName");
    state.text_entry_chat_id = name_to_id("LanLobbyMenu.wnd:TextEntryChat");
    state.listbox_players_id = name_to_id("LanLobbyMenu.wnd:ListboxPlayers");
    state.listbox_chat_id = name_to_id("LanLobbyMenu.wnd:ListboxChatWindowLanLobby");
    state.listbox_games_id = name_to_id("LanLobbyMenu.wnd:ListboxGames");

    effects.with_manager(|manager, effects| {
        state.parent = manager.get_window_by_id(state.parent_id);
        state.button_back = manager.get_window_by_id(state.button_back_id);
        state.button_clear = manager.get_window_by_id(state.button_clear_id);
        state.button_host = manager.get_window_by_id(state.button_host_id);
        state.button_join = manager.get_window_by_id(state.button_join_id);
        state.button_direct_connect = manager.get_window_by_id(state.button_direct_connect_id);
        state.button_emote = manager.get_window_by_id(state.button_emote_id);
        state.text_entry_player_name = manager.get_window_by_id(state.text_entry_player_name_id);
        state.text_entry_chat = manager.get_window_by_id(state.text_entry_chat_id);
        state.listbox_players = manager.get_window_by_id(state.listbox_players_id);
        state.listbox_chat = manager.get_window_by_id(state.listbox_chat_id);
        state.listbox_games = manager.get_window_by_id(state.listbox_games_id);
    });

    let prefs = LanPreferences::new();
    let mut name = prefs.get_user_name();
    while name.chars().count() > LAN_PLAYER_NAME_LENGTH {
        name.pop();
    }
    if name.is_empty() {
        name = "Player".to_string();
    }
    state.default_name = name.clone();
    set_text(&state.text_entry_player_name, &name);
    set_text(&state.text_entry_chat, "");
    reset_list(&state.listbox_players);
    reset_list(&state.listbox_games);

    let ip = local_ipv4();
    spawn_lan(async move {
        if let Err(err) = ensure_the_lan(&name).await {
            warn!("Failed to init TheLAN: {err}");
            if let Ok(mut q) = events().lock() {
                q.push_back(LanEvent::NetworkError(err.to_string()));
            }
            return;
        }
        let mut guard = the_lan().lock().await;
        if let Some(api) = guard.as_mut() {
            if api.set_local_ip(IpAddr::V4(ip)).await.is_err() {
                if let Ok(mut q) = events().lock() {
                    q.push_back(LanEvent::NetworkError("socket".into()));
                }
            }
            let _ = api.request_set_name(name.clone()).await;
            let _ = api.request_locations().await;
        }
    });

    if let Some(chat) = state.text_entry_chat.as_ref() {
        let _ = effects.with_manager(|manager, effects| manager.set_focus(Some(chat), effects));
    }
    show_shell_map_if_available(true, effects);
    layout.hide(false);
    if let Some(gadget) = effects.with_manager(|manager, effects| {
        manager.get_window_by_id(name_to_id("LanLobbyMenu.wnd:GadgetParent"))
    }) {
        let _ = gadget.borrow_mut().hide_without_manager_side_effects(true);
    }
}

pub fn lan_lobby_shutdown(
    layout: &WindowLayout,
    immediate: bool,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let name = {
        let slot = state();
        let state = slot.borrow();
        get_text(&state.text_entry_player_name)
    };
    let mut prefs = LanPreferences::new();
    prefs.set_user_name(name);
    prefs.write();

    spawn_lan(async move {
        let mut guard = the_lan().lock().await;
        if let Some(api) = guard.as_mut() {
            let _ = api.request_lobby_leave(true).await;
        }
    });

    set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
    if immediate {
        layout.hide(true);
        let _ = crate::gui::shell::base::queue_shell_shutdown_complete(effects, false);
        return;
    }
    crate::gui::shell::base::queue_shell_reverse_animate_window(effects);
    effects.with_manager(|manager, effects| manager.transition_reverse("LanLobbyFade", None));
}

pub fn lan_lobby_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let slot = state();
    let mut state = slot.borrow_mut();
    if state.just_entered {
        if state.initial_gadget_delay == 1 {
            effects.with_manager(|manager, effects| {
                manager.transition_set_group("LanLobbyFade", false, None)
            });
            state.initial_gadget_delay = 2;
            state.just_entered = false;
        } else {
            state.initial_gadget_delay -= 1;
        }
    }

    if lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
        && crate::gui::shell::base::shell_anim_finished_for_layout(effects)
        && effects.with_manager(|manager, effects| manager.transitions_finished())
    {
        layout.hide(true);
        let next = state.next_screen.clone();
        let _ = crate::gui::shell::base::queue_shell_shutdown_complete(effects, next.is_some());
        if let Some(screen) = next {
            let _ = crate::gui::shell::base::queue_shell_push(effects, &screen, false);
        }
        set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        return;
    }

    if !lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
        pump_lan_events();
        let drained: Vec<LanEvent> = events()
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        for event in drained {
            handle_lan_event(&mut state, event, effects);
        }
    }

    if state.socket_error {
        state.socket_error = false;
        let parent_id = state.parent_id;
        let id = state.button_back_id;
        drop(state);
        let _ = effects.with_manager(|manager, effects| {
            if let Some(parent) = manager.get_window_by_id(parent_id) {
                let _ = effects.with_receiving_manager(manager, |effects| {
                    parent.borrow_mut().send_system_message(
                        WindowMessage::GadgetSelected,
                        id as WindowMsgData,
                        id as WindowMsgData,
                        effects,
                    )
                });
            }
        });
    }
}

pub fn lan_lobby_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }
    if lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) || (data2 & KEY_STATE_UP) == 0 {
        return WindowMsgHandled::Handled;
    }
    let slot = state();
    let state = slot.borrow();
    if let Some(parent) = state.parent.as_ref() {
        let _ = parent.borrow_mut().send_system_message(
            WindowMessage::GadgetSelected,
            state.button_back_id as WindowMsgData,
            state.button_back_id as WindowMsgData,
            effects,
        );
    }
    WindowMsgHandled::Handled
}

pub fn lan_lobby_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match msg {
        WindowMessage::Create => WindowMsgHandled::Handled,
        WindowMessage::Destroy => {
            spawn_lan(async move {
                reset_the_lan().await;
            });
            WindowMsgHandled::Handled
        }
        WindowMessage::InputFocus => write_input_focus_response(data1, data2, true),
        WindowMessage::User(code) if code == GLM_DOUBLE_CLICKED => {
            if lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
                return WindowMsgHandled::Handled;
            }
            let slot = state();
            let st = slot.borrow();
            if data1 as i32 == st.listbox_games_id {
                request_join_selected(&st);
            }
            WindowMsgHandled::Handled
        }
        WindowMessage::GadgetSelected => {
            if lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
                return WindowMsgHandled::Handled;
            }
            let slot = state();
            let st = slot.borrow();
            let id = data1 as i32;
            if id == st.button_back_id {
                set_lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
                drop(st);
                spawn_lan(async move {
                    reset_the_lan().await;
                });
                let _ = crate::gui::shell::base::queue_shell_pop(effects);
            } else if id == st.button_host_id {
                spawn_lan(async move {
                    let mut guard = the_lan().lock().await;
                    if let Some(api) = guard.as_mut() {
                        let _ = api.request_game_create(String::new(), false).await;
                    }
                });
            } else if id == st.button_clear_id {
                set_text(&st.text_entry_player_name, "");
            } else if id == st.button_join_id {
                request_join_selected(&st);
            } else if id == st.button_emote_id {
                let mut text = get_text(&st.text_entry_chat);
                set_text(&st.text_entry_chat, "");
                text = text.trim().to_string();
                if !text.is_empty() {
                    spawn_lan(async move {
                        let mut guard = the_lan().lock().await;
                        if let Some(api) = guard.as_mut() {
                            let _ = api.request_chat(text, ChatType::Normal).await;
                        }
                    });
                }
            } else if id == st.button_direct_connect_id {
                spawn_lan(async move {
                    let mut guard = the_lan().lock().await;
                    if let Some(api) = guard.as_mut() {
                        let _ = api.request_lobby_leave(false).await;
                    }
                });
                let _ = crate::gui::shell::base::queue_shell_push(
                    effects,
                    "Menus/NetworkDirectConnect.wnd",
                    false,
                );
            }
            WindowMsgHandled::Handled
        }
        WindowMessage::GadgetEditDone | WindowMessage::GadgetValueChanged => {
            if lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
                return WindowMsgHandled::Handled;
            }
            let slot = state();
            let st = slot.borrow();
            if data1 as i32 == st.text_entry_player_name_id {
                let mut name = get_text(&st.text_entry_player_name);
                name = name.trim().to_string();
                while name.chars().count() > LAN_PLAYER_NAME_LENGTH {
                    name.pop();
                }
                for ch in [',', ':', ';'] {
                    if name.ends_with(ch) {
                        name.pop();
                    }
                }
                if name.is_empty() {
                    name = st.default_name.clone();
                }
                set_text(&st.text_entry_player_name, &name);
                spawn_lan(async move {
                    let mut guard = the_lan().lock().await;
                    if let Some(api) = guard.as_mut() {
                        let _ = api.request_set_name(name).await;
                    }
                });
            } else if data1 as i32 == st.text_entry_chat_id
                && matches!(msg, WindowMessage::GadgetEditDone)
            {
                let mut text = get_text(&st.text_entry_chat);
                set_text(&st.text_entry_chat, "");
                text = text.trim().to_string();
                if !text.is_empty() {
                    spawn_lan(async move {
                        let mut guard = the_lan().lock().await;
                        if let Some(api) = guard.as_mut() {
                            let _ = api.request_chat(text, ChatType::Normal).await;
                        }
                    });
                }
            }
            WindowMsgHandled::Handled
        }
        _ => WindowMsgHandled::Ignored,
    }
}

#[cfg(test)]
mod lan_map_transfer_tests {
    use super::*;
    use crate::game_network_crate::connection::{FileProgressEvent, FileProgressStatus};

    #[test]
    fn lan_game_start_aborts_on_missing_map_or_failed_transfer() {
        assert_eq!(
            evaluate_lan_map_transfer_for_start("Maps/Custom.map", false, false, false),
            LanMapTransferOutcome::MissingMapAbort
        );
        assert_eq!(
            evaluate_lan_map_transfer_for_start("Maps/Custom.map", true, true, true),
            LanMapTransferOutcome::TransferFailedAbort
        );
        assert_eq!(
            evaluate_lan_map_transfer_for_start("Maps/Custom.map", false, true, false),
            LanMapTransferOutcome::Ready
        );
        assert_eq!(
            evaluate_lan_map_transfer_for_start("Maps/Custom.map", true, false, false),
            LanMapTransferOutcome::Ready
        );

        let mut state = LanLobbyState::default();
        assert!(!state.map_transfer_failed);
        record_lan_file_transfer_progress(
            &mut state,
            &FileProgressEvent {
                command_id: 7,
                player_id: 1,
                status: FileProgressStatus::Failed {
                    reason: "timed out after 120s".to_string(),
                },
            },
        );
        assert!(state.map_transfer_failed);
        assert_eq!(
            evaluate_lan_map_transfer_for_start("Maps/Custom.map", true, true, state.map_transfer_failed),
            LanMapTransferOutcome::TransferFailedAbort
        );

        record_lan_file_transfer_progress(
            &mut state,
            &FileProgressEvent {
                command_id: 7,
                player_id: 1,
                status: FileProgressStatus::Completed,
            },
        );
        assert!(!state.map_transfer_failed);
    }
}
