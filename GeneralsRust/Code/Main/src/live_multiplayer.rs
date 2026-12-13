//! Live LAN / UDP lockstep multiplayer session owner for `CnCGameEngine`.
//!
//! Owned directly on `CnCGameEngine` (no process-wide mutable statics). Bridges
//! `Main`'s `GameCommand` / `GameLogic::logic_crc()` / `GameHUD` chat with
//! `game_network::NetworkInterface`.

use crate::command_system::GameCommand;

#[derive(Clone, Copy, Debug)]
pub(crate) struct LoadingStatus {
    pub ready: usize,
    pub loaded_slots: u16,
    pub total: usize,
    pub remaining: std::time::Duration,
    pub timeout: std::time::Duration,
}

/// One chat message received over the live multiplayer session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveIncomingChat {
    pub sender_id: u8,
    pub message: String,
    pub target_mask: i32,
    pub is_disconnect: bool,
}

/// C++ `ConnectionManager.cpp:639-652`: gate incoming in-game chat display on
/// observer/mute rules and `(1 << local_slot) & target_mask != 0`.
pub fn should_display_incoming_chat(
    local_slot: u8,
    local_is_observer: bool,
    sender_is_observer: bool,
    sender_is_muted: bool,
    target_mask: i32,
) -> bool {
    let can_see_chat = local_is_observer || (!sender_is_observer && !sender_is_muted);
    let slot_bit = 1i32.checked_shl(u32::from(local_slot)).unwrap_or(0);
    can_see_chat && (target_mask & slot_bit) != 0
}

/// One synchronized lockstep frame ready to step `GameLogic`.
#[derive(Debug, Clone)]
pub struct ExecutedLockstepFrame {
    pub frame: u32,
    pub commands: Vec<GameCommand>,
    pub destroy_players: Vec<u8>,
    pub logic_crcs: Vec<(u8, u32)>,
}

#[cfg(feature = "network")]
mod enabled {
    use super::{ExecutedLockstepFrame, LiveIncomingChat};
    use crate::command_system::GameCommand;
    use game_network::commands::{CommandParameter, CommandPayload, GameCommandData};
    use game_network::{
        ExecutedFrame, FrameListener, FrameListenerId, NetCommand, NetCommandType, NetworkConfig,
        NetworkInterface, PlayerEndpoint, TransportProtocol,
    };
    use parking_lot::Mutex;
    use std::collections::{HashMap, VecDeque};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    use std::sync::Arc;
    use tokio::runtime::Runtime;
    use tokio::sync::broadcast::error::TryRecvError;

    /// Magic command_type for JSON-encoded `Main` `GameCommand` payloads.
    pub const MAIN_GAME_COMMAND_TYPE: u32 = 0x4D41_494E; // "MAIN"
    /// C++ `GameMessage::MSG_LOGIC_CRC` wire discriminant (mirrors `GameNetwork::broadcast_logic_crc`).
    pub const MSG_LOGIC_CRC: u32 = 1117;
    /// Default C++ `GameInfo::getCRCInterval()` (every 100 logic frames).
    pub const DEFAULT_CRC_INTERVAL: u32 = 100;
    /// Default LAN UDP game port when a slot does not specify an explicit port.
    pub const DEFAULT_LAN_GAME_PORT: u16 = 8088;

    fn fnv1a_32(bytes: &[u8]) -> u32 {
        let mut hash: u32 = 0x811c_9dc5;
        for &byte in bytes {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        hash
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct WireMainGameCommand {
        command_type: crate::command_system::CommandType,
        selected_units: Vec<crate::game_logic::ObjectId>,
        modifier_keys: crate::command_system::ModifierKeys,
    }

    /// Encode a `Main` `GameCommand` into C++ wire-compatible `GameCommandData`
    /// parameters using a single `PixelRegion` argument group (`arg000` header +
    /// 16-byte chunks) so grouped wire encoding preserves exact order.
    pub fn encode_main_game_command(command: &GameCommand) -> Result<GameCommandData, String> {
        let wire = WireMainGameCommand {
            command_type: command.command_type.clone(),
            selected_units: command.selected_units.clone(),
            modifier_keys: command.modifier_keys,
        };
        let bytes = serde_json::to_vec(&wire)
            .map_err(|err| format!("Failed to serialize GameCommand: {err}"))?;
        let chunk_count = bytes.len().div_ceil(16);
        if chunk_count + 1 > 16 {
            return Err(format!(
                "Serialized GameCommand ({} bytes) exceeds 16-parameter wire limit",
                bytes.len()
            ));
        }
        let checksum = fnv1a_32(&bytes);
        let mut parameters = HashMap::with_capacity(chunk_count + 1);
        parameters.insert(
            "arg000".to_string(),
            CommandParameter::PixelRegion(
                bytes.len() as i32,
                checksum as i32,
                chunk_count as i32,
                MAIN_GAME_COMMAND_TYPE as i32,
            ),
        );
        for (idx, chunk) in bytes.chunks(16).enumerate() {
            let mut padded = [0u8; 16];
            padded[..chunk.len()].copy_from_slice(chunk);
            let w0 = i32::from_le_bytes([padded[0], padded[1], padded[2], padded[3]]);
            let w1 = i32::from_le_bytes([padded[4], padded[5], padded[6], padded[7]]);
            let w2 = i32::from_le_bytes([padded[8], padded[9], padded[10], padded[11]]);
            let w3 = i32::from_le_bytes([padded[12], padded[13], padded[14], padded[15]]);
            parameters.insert(
                format!("arg{:03}", idx + 1),
                CommandParameter::PixelRegion(w0, w1, w2, w3),
            );
        }
        Ok(GameCommandData {
            command_type: MAIN_GAME_COMMAND_TYPE,
            target_id: None,
            position: None,
            parameters,
            checksum,
        })
    }

    /// Decode a `GameCommandData` payload into a `Main` `GameCommand`, pinning
    /// `player_id` to the authoritative network sender slot.
    pub fn decode_main_game_command(
        data: &GameCommandData,
        sender_player_id: u8,
    ) -> Option<GameCommand> {
        if data.command_type != MAIN_GAME_COMMAND_TYPE {
            return None;
        }
        let CommandParameter::PixelRegion(byte_len_i32, expected_checksum_i32, chunk_count_i32, magic_i32) =
            *data.parameters.get("arg000")?
        else {
            return None;
        };
        if magic_i32 as u32 != MAIN_GAME_COMMAND_TYPE {
            return None;
        }
        const MAX_MAIN_COMMAND_CHUNKS: usize = 15;
        const MAX_MAIN_COMMAND_BYTES: usize = MAX_MAIN_COMMAND_CHUNKS * 16;
        const MAX_SELECTED_UNITS_PER_COMMAND: usize = 1024;
        let byte_len = usize::try_from(byte_len_i32).ok()?;
        let chunk_count = usize::try_from(chunk_count_i32).ok()?;
        if byte_len == 0
            || byte_len > MAX_MAIN_COMMAND_BYTES
            || chunk_count > MAX_MAIN_COMMAND_CHUNKS
            || chunk_count != byte_len.div_ceil(16)
        {
            log::warn!(
                "Dropping malformed MAIN GameCommand from player {} (len={}, chunks={})",
                sender_player_id,
                byte_len,
                chunk_count
            );
            return None;
        }
        let expected_checksum = expected_checksum_i32 as u32;
        let mut bytes = Vec::with_capacity(chunk_count * 16);
        for idx in 0..chunk_count {
            let key = format!("arg{:03}", idx + 1);
            let CommandParameter::PixelRegion(w0, w1, w2, w3) = *data.parameters.get(&key)? else {
                return None;
            };
            bytes.extend_from_slice(&w0.to_le_bytes());
            bytes.extend_from_slice(&w1.to_le_bytes());
            bytes.extend_from_slice(&w2.to_le_bytes());
            bytes.extend_from_slice(&w3.to_le_bytes());
        }
        bytes.truncate(byte_len);
        if expected_checksum != fnv1a_32(&bytes) {
            log::warn!(
                "Dropping corrupted MAIN GameCommand from player {} (checksum mismatch)",
                sender_player_id
            );
            return None;
        }
        let wire: WireMainGameCommand = serde_json::from_slice(&bytes).ok()?;
        if wire.selected_units.len() > MAX_SELECTED_UNITS_PER_COMMAND {
            log::warn!(
                "Dropping oversized MAIN GameCommand from player {} ({} selected units)",
                sender_player_id,
                wire.selected_units.len()
            );
            return None;
        }
        // Enforce authoritative sender identity so a remote peer cannot spoof
        // commands on behalf of another player slot.
        Some(GameCommand {
            command_type: wire.command_type,
            player_id: u32::from(sender_player_id),
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: wire.selected_units,
            modifier_keys: wire.modifier_keys,
        })
    }

    fn extract_logic_crc(data: &GameCommandData) -> Option<u32> {
        if data.command_type != MSG_LOGIC_CRC {
            return None;
        }
        data.parameters
            .values()
            .find_map(|param| match param {
                CommandParameter::Int(crc) => Some(*crc as u32),
                _ => None,
            })
            .or(Some(data.checksum))
    }

    /// Configuration for starting a live UDP multiplayer session.
    #[derive(Debug, Clone)]
    pub struct LiveMultiplayerConfig {
        pub local_player_id: u8,
        pub bind_addr: SocketAddr,
        pub peers: Vec<PlayerEndpoint>,
        pub crc_interval: u32,
        pub enable_compression: bool,
        pub enable_encryption: bool,
    }

    impl Default for LiveMultiplayerConfig {
        fn default() -> Self {
            Self {
                local_player_id: 0,
                bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), DEFAULT_LAN_GAME_PORT),
                peers: Vec::new(),
                crc_interval: DEFAULT_CRC_INTERVAL,
                enable_compression: false,
                enable_encryption: false,
            }
        }
    }

    /// Instance-owned live UDP lockstep multiplayer session.
    pub struct LiveMultiplayerSession {
        runtime: Runtime,
        network: Arc<NetworkInterface>,
        listener_id: Option<FrameListenerId>,
        chat_rx: tokio::sync::broadcast::Receiver<game_network::ChatEvent>,
        local_player_id: u8,
        local_addr: SocketAddr,
        crc_interval: u32,
        last_crc_frame_sent: Option<u32>,
        last_sealed_frame: Option<u32>,
        executed_frames: Arc<Mutex<VecDeque<ExecutedLockstepFrame>>>,
        incoming_chat: Arc<Mutex<VecDeque<LiveIncomingChat>>>,
        expected_players: Vec<u8>,
        loaded_players: Arc<Mutex<std::collections::HashSet<u8>>>,
        timeout_game_start: Arc<std::sync::atomic::AtomicBool>,
        out_of_sync: bool,
        validated_crc_frames: u32,
        install_in_app_state: bool,
        loading: Option<(std::time::Instant, std::time::Instant, std::time::Duration)>,
    }

    impl LiveMultiplayerSession {
        /// Create and bind a UDP transport immediately (useful when binding an
        /// ephemeral `127.0.0.1:0` port before exchanging peer addresses).
        pub fn bind(
            local_player_id: u8,
            bind_addr: SocketAddr,
            crc_interval: u32,
            install_in_app_state: bool,
        ) -> Result<Self, String> {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|err| format!("Failed to create multiplayer runtime: {err}"))?;

            let mut net_cfg = NetworkConfig::default();
            net_cfg.player_id = local_player_id;
            // Local games use the chosen interface directly. No public address
            // discovery or router mapping is needed for the LAN session.
            net_cfg.nat.stun_servers.clear();
            net_cfg.firewall.enabled = false;
            net_cfg.enable_compression = false;
            net_cfg.enable_encryption = false;
            net_cfg.protocol = TransportProtocol::Udp;

            let (network, bound_addr) = runtime.block_on(async {
                let net = NetworkInterface::new(net_cfg)
                    .await
                    .map_err(|err| format!("Failed to create NetworkInterface: {err}"))?;
                let bound = net
                    .bind_local(bind_addr)
                    .await
                    .map_err(|err| format!("Failed to bind UDP socket {bind_addr}: {err}"))?;
                Ok::<_, String>((Arc::new(net), bound))
            })?;

            let chat_rx = network.subscribe_chat_events();
            Ok(Self {
                runtime,
                network,
                listener_id: None,
                chat_rx,
                local_player_id,
                local_addr: bound_addr,
                crc_interval,
                last_crc_frame_sent: None,
                last_sealed_frame: None,
                executed_frames: Arc::new(Mutex::new(VecDeque::new())),
                incoming_chat: Arc::new(Mutex::new(VecDeque::new())),
                expected_players: vec![local_player_id],
                loaded_players: Arc::new(Mutex::new(std::collections::HashSet::new())),
                timeout_game_start: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                out_of_sync: false,
                validated_crc_frames: 0,
                install_in_app_state,
                loading: None,
            })
        }

        /// Connect to `peers`, prime lockstep run-ahead frames `0..run_ahead`,
        /// and register the executed-frame listener.
        pub fn start_with_peers(&mut self, peers: &[PlayerEndpoint]) -> Result<(), String> {
            let executed_frames = Arc::clone(&self.executed_frames);
            let incoming_chat = Arc::clone(&self.incoming_chat);
            let loaded_players = Arc::clone(&self.loaded_players);
            let timeout_game_start = Arc::clone(&self.timeout_game_start);
            self.expected_players = std::iter::once(self.local_player_id)
                .chain(peers.iter().map(|p| p.player_id))
                .collect();
            self.expected_players.sort_unstable();
            self.expected_players.dedup();

            if let Some(old_id) = self.listener_id.take() {
                self.network.unregister_frame_listener(old_id);
            }

            let listener: FrameListener = Arc::new(move |frame: &ExecutedFrame| {
                let mut commands = Vec::new();
                let mut destroy_players = Vec::new();
                let mut logic_crcs = Vec::new();

                for cmd in &frame.commands {
                    match cmd.command_type {
                        NetCommandType::GameCommand => {
                            if let CommandPayload::GameCommand(data) = &cmd.payload {
                                if let Some(crc) = extract_logic_crc(data) {
                                    logic_crcs.push((cmd.player_id, crc));
                                } else if let Some(game_cmd) =
                                    decode_main_game_command(data, cmd.player_id)
                                {
                                    commands.push(game_cmd);
                                }
                            }
                        }
                        NetCommandType::DestroyPlayer => {
                            if let CommandPayload::DestroyPlayer(data) = &cmd.payload {
                                destroy_players.push(data.player_index as u8);
                            }
                        }
                        NetCommandType::Chat | NetCommandType::DisconnectChat => {
                            if let CommandPayload::Chat(chat) = &cmd.payload {
                                incoming_chat.lock().push_back(LiveIncomingChat {
                                    sender_id: cmd.player_id,
                                    message: chat.message.clone(),
                                    target_mask: chat.target_mask,
                                    is_disconnect: cmd.command_type
                                        == NetCommandType::DisconnectChat,
                                });
                            }
                        }
                        NetCommandType::LoadComplete => {
                            loaded_players.lock().insert(cmd.player_id);
                        }
                        NetCommandType::Progress => {
                            if let CommandPayload::Progress(p) = &cmd.payload {
                                if p.percentage >= 100 {
                                    loaded_players.lock().insert(cmd.player_id);
                                }
                            }
                        }
                        NetCommandType::TimeoutStart => {
                            timeout_game_start.store(true, std::sync::atomic::Ordering::SeqCst);
                            loaded_players.lock().insert(cmd.player_id);
                        }
                        _ => {}
                    }
                }

                executed_frames.lock().push_back(ExecutedLockstepFrame {
                    frame: frame.frame_number,
                    commands,
                    destroy_players,
                    logic_crcs,
                });
            });

            let listener_id = self.network.register_frame_listener(listener);
            self.listener_id = Some(listener_id);

            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                network
                    .parse_user_list(peers)
                    .await
                    .map_err(|err| format!("Failed to configure multiplayer peer list: {err}"))?;
                network
                    .start_game()
                    .await
                    .map_err(|err| format!("Failed to start lockstep network session: {err}"))?;
                Ok::<_, String>(())
            })?;

            if self.install_in_app_state {
                game_network::set_network(Arc::clone(&self.network));
            }
            self.last_crc_frame_sent = None;
            self.last_sealed_frame = None;
            self.out_of_sync = false;
            self.validated_crc_frames = 0;
            Ok(())
        }

        /// One-shot convenience constructor from `LiveMultiplayerConfig`.
        pub fn start(config: LiveMultiplayerConfig) -> Result<Self, String> {
            let mut session = Self::bind(
                config.local_player_id,
                config.bind_addr,
                config.crc_interval,
                true,
            )?;
            session.start_with_peers(&config.peers)?;
            Ok(session)
        }

        /// Build and start a live UDP LAN session directly from `GameClient`'s
        /// synchronized `LanSetup` lobby state.
        #[cfg(feature = "game_client")]
        pub fn start_from_lan_setup(
            setup: &game_client::gui::lan_setup::LanSetup,
            default_port: u16,
        ) -> Result<Option<Self>, String> {
            Self::lan_config(setup, default_port)?
                .map(Self::start)
                .transpose()
        }

        /// Keep the admitted endpoints across client reset. Slot IPs are not
        /// serialized in the common GameInfo snapshot.
        #[cfg(feature = "game_client")]
        pub(crate) fn lan_config(
            setup: &game_client::gui::lan_setup::LanSetup,
            port: u16,
        ) -> Result<Option<LiveMultiplayerConfig>, String> {
            use game_client::gui::skirmish_setup::SlotState;

            let info = setup.game_info();
            let local_player_id = u8::try_from(info.get_local_slot_num())
                .map_err(|_| "The LAN roster does not include this computer.")?;
            let mut peers = Vec::new();
            let mut addresses = std::collections::HashSet::new();
            for index in 0..8 {
                let Some(slot) = info.get_slot(index) else {
                    continue;
                };
                if slot.get_state() != SlotState::Player {
                    continue;
                }
                let ip = Ipv4Addr::from(slot.get_ip());
                if ip.is_unspecified()
                    || ip.is_multicast()
                    || ip.is_broadcast()
                    || !addresses.insert(ip)
                {
                    return Err(format!(
                        "Invalid or duplicate LAN address in slot {}.",
                        index + 1
                    ));
                }
                peers.push(PlayerEndpoint {
                    player_id: index as u8,
                    address: SocketAddr::new(IpAddr::V4(ip), port),
                    display_name: Some(slot.get_name().to_string()),
                    protocol: TransportProtocol::Udp,
                });
            }
            if peers.len() < 2 {
                return Ok(None);
            }
            let bind_addr = peers
                .iter()
                .find(|p| p.player_id == local_player_id)
                .ok_or("The local LAN slot is not a human player.")?
                .address;
            Ok(Some(LiveMultiplayerConfig {
                local_player_id,
                bind_addr,
                peers,
                ..Default::default()
            }))
        }

        pub fn local_player_id(&self) -> u8 {
            self.local_player_id
        }

        pub fn local_addr(&self) -> SocketAddr {
            self.local_addr
        }

        pub fn run_ahead(&self) -> u32 {
            self.network.run_ahead()
        }

        pub fn is_out_of_sync(&self) -> bool {
            self.out_of_sync || self.network.saw_crc_mismatch()
        }

        pub fn validated_crc_frames(&self) -> u32 {
            self.validated_crc_frames
        }

        pub fn has_ready_frame(&self) -> bool {
            !self.executed_frames.lock().is_empty()
        }

        /// Enqueue a local player `GameCommand` to be scheduled at
        /// `current_frame + run_ahead` and broadcast to all peers.
        pub fn send_game_command(&self, command: &GameCommand) -> Result<(), String> {
            let data = encode_main_game_command(command)?;
            let net_cmd = NetCommand::game_command(self.local_player_id, 0, data);
            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                network
                    .send_command(net_cmd)
                    .await
                    .map_err(|err| format!("Failed to send multiplayer GameCommand: {err}"))
            })
        }

        /// Send an in-game chat message to the specified player bitmask.
        pub fn send_chat(&self, message: String, target_mask: u8) -> Result<(), String> {
            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                network
                    .send_chat_message(message, target_mask)
                    .await
                    .map_err(|err| format!("Failed to send multiplayer chat: {err}"))
            })
        }

        /// Report loading progress percentage (0..=100) to peers.
        pub fn update_load_progress(&self, percent: u8) {
            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                network.update_load_progress(percent).await;
            });
        }

        /// Notify all peers that local map loading is complete.
        pub fn mark_load_complete(&self) {
            self.loaded_players.lock().insert(self.local_player_id);
            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                network.load_progress_complete().await;
            });
        }

        /// True when every expected player has reported `LoadComplete` (or 100%
        /// `Progress`), or when `TimeoutStart` fired (`GameLogic.cpp:4250-4322`).
        pub fn is_all_players_loaded(&self) -> bool {
            if self
                .timeout_game_start
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                return true;
            }
            let loaded = self.loaded_players.lock();
            self.expected_players.iter().all(|id| loaded.contains(id))
        }

        // Loading control messages are consumed by the connection layer
        // outside the lockstep frame queue. Send the progress receipt as
        // well as LoadComplete so a late peer can observe it before frame 0.
        fn announce_ready(&self) -> Result<(), String> {
            self.runtime
                .block_on(self.network.send_command(NetCommand::progress(
                    self.local_player_id,
                    game_network::commands::ProgressType::Loading,
                    100,
                )))
                .map_err(|e| format!("Failed to announce map readiness: {e}"))
        }

        pub(crate) fn begin_loading_wait(
            &mut self,
            timeout: std::time::Duration,
        ) -> Result<(), String> {
            self.mark_load_complete();
            self.announce_ready()?;
            let now = std::time::Instant::now();
            self.loading = Some((now + timeout, now, timeout));
            Ok(())
        }

        pub(crate) fn is_waiting_for_players(&self) -> bool {
            self.loading.is_some()
        }

        pub(crate) fn loading_status(&self) -> Option<super::LoadingStatus> {
            let (deadline, _, timeout) = self.loading?;
            let loaded = self.loaded_players.lock();
            let count = self
                .expected_players
                .iter()
                .filter(|id| loaded.contains(*id))
                .count();
            Some(super::LoadingStatus {
                ready: count,
                loaded_slots: loaded.iter().fold(0, |mask, &id| mask | 1u16.checked_shl(id.into()).unwrap_or(0)),
                total: self.expected_players.len(),
                remaining: deadline.saturating_duration_since(std::time::Instant::now()),
                timeout,
            })
        }

        /// Service the loading barrier once. The host continues drawing and
        /// processing input, but cannot advance simulation before all peers load.
        pub(crate) fn poll_loading(&mut self) -> Result<bool, String> {
            let Some((deadline, last, timeout)) = self.loading else {
                return Ok(true);
            };
            self.poll()?;
            self.runtime.block_on(async {
                for &id in &self.expected_players {
                    if self.network.player_load_progress(id).await == Some(100) {
                        self.loaded_players.lock().insert(id);
                    }
                }
            });
            let now = std::time::Instant::now();
            if self.is_all_players_loaded() {
                self.announce_ready()?;
                self.loading = None;
                return Ok(true);
            }
            if now >= deadline {
                return Err("Timed out waiting for the other players to load.".into());
            }
            if now.duration_since(last) >= std::time::Duration::from_millis(500) {
                self.announce_ready()?;
                self.loading = Some((deadline, now, timeout));
            }
            Ok(false)
        }

        pub fn wait_for_all_players_loaded(&mut self, timeout: std::time::Duration) -> bool {
            if self.begin_loading_wait(timeout).is_err() {
                return false;
            }
            loop {
                match self.poll_loading() {
                    Ok(true) => return true,
                    Err(_) => return false,
                    Ok(false) => std::thread::sleep(std::time::Duration::from_millis(10)),
                }
            }
        }

        /// Broadcast our local command count (`FrameInfo`) for every unsealed
        /// future frame up to `executed_frame + run_ahead` so peers always
        /// receive sequential `FrameInfo` seals without skipping frame numbers.
        pub fn seal_future_frame(&mut self, executed_frame: u32) -> Result<(), String> {
            let run_ahead = self.network.run_ahead();
            let target_frame = executed_frame.saturating_add(run_ahead);
            let start_frame = match self.last_sealed_frame {
                Some(last) => last.saturating_add(1),
                None => run_ahead,
            };
            if start_frame > target_frame {
                return Ok(());
            }
            let network = Arc::clone(&self.network);
            self.runtime.block_on(async {
                for frame in start_frame..=target_frame {
                    network
                        .notify_others_of_new_frame(frame)
                        .await
                        .map_err(|err| format!("Failed to send FrameInfo for frame {frame}: {err}"))?;
                }
                Ok::<_, String>(())
            })?;
            self.last_sealed_frame = Some(target_frame);
            Ok(())
        }

        /// Broadcast our local `GameLogic::logic_crc()` if `frame` falls on the
        /// session's CRC interval (C++ `GameLogic.cpp:3627-3654`).
        pub fn submit_logic_crc_if_due(&mut self, frame: u32, crc: u32) -> Result<(), String> {
            if self.crc_interval == 0 || !frame.is_multiple_of(self.crc_interval) {
                return Ok(());
            }
            if self.last_crc_frame_sent == Some(frame) {
                return Ok(());
            }
            let network = Arc::clone(&self.network);
            // Schedule on `frame + run_ahead` (or `0` to use the monotonic scheduler)
            // so both peers execute their LogicCRC commands on the exact same
            // lockstep frame and validate them synchronously!
            let target_frame = frame.saturating_add(self.network.run_ahead());
            self.runtime.block_on(async {
                network
                    .broadcast_logic_crc(target_frame, crc, false)
                    .await
                    .map_err(|err| format!("Failed to broadcast LogicCRC for frame {frame}: {err}"))
            })?;
            self.last_crc_frame_sent = Some(frame);
            Ok(())
        }

        /// Pump UDP transport, connection manager, and frame manager; drain
        /// chat events; and validate any executed peer `LogicCRC`s.
        pub fn poll(&mut self) -> Result<(), String> {
            let network = Arc::clone(&self.network);
            self.runtime
                .block_on(network.update())
                .map_err(|error| format!("LAN session update failed: {error}"))?;

            loop {
                match self.chat_rx.try_recv() {
                    Ok(ev) => {
                        self.incoming_chat.lock().push_back(LiveIncomingChat {
                            sender_id: ev.player_id,
                            message: ev.message,
                            target_mask: ev.player_mask as i32,
                            is_disconnect: ev.is_disconnect_chat,
                        });
                    }
                    Err(TryRecvError::Lagged(_)) => continue,
                    Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                }
            }

            Ok(())
        }

        /// Pop the next executed lockstep frame and validate any `LogicCRC`
        /// commands that executed on that frame across all connected peers.
        pub fn pop_executed_frame(&mut self) -> Option<ExecutedLockstepFrame> {
            let frame = self.executed_frames.lock().pop_front()?;
            if !frame.logic_crcs.is_empty() {
                let network = Arc::clone(&self.network);
                let frame_no = frame.frame;
                let crcs = frame.logic_crcs.clone();
                let local_id = self.local_player_id;
                let (consistent, checked_local) = self.runtime.block_on(async {
                    let mut ok = true;
                    let mut checked_local = false;
                    // Record remote peers first so when local executes on the same
                    // frame, every peer's CRC is already present in the cache.
                    for &(pid, crc) in &crcs {
                        if pid != local_id {
                            ok &= network.record_and_validate_logic_crc(frame_no, pid, crc).await;
                        }
                    }
                    for &(pid, crc) in &crcs {
                        if pid == local_id {
                            checked_local = true;
                            ok &= network.record_and_validate_logic_crc(frame_no, pid, crc).await;
                        }
                    }
                    (ok, checked_local)
                });
                if !consistent {
                    log::error!(
                        "Live multiplayer CRC mismatch on frame {frame_no} (local={local_id}): crcs={crcs:?}"
                    );
                    self.out_of_sync = true;
                } else if checked_local {
                    self.validated_crc_frames = self.validated_crc_frames.saturating_add(1);
                }
            }
            Some(frame)
        }

        /// Drain all incoming chat lines received since the previous call.
        pub fn drain_incoming_chat(&self) -> Vec<LiveIncomingChat> {
            self.incoming_chat.lock().drain(..).collect()
        }

        fn detach_network(&mut self) {
            // A retired session may be dropped after a replacement was
            // installed, or after the host already released its services.
            if std::mem::take(&mut self.install_in_app_state)
                && game_engine::common::common_services::published_common_services().is_some()
                && game_network::get_network().is_some_and(|net| Arc::ptr_eq(&net, &self.network))
            {
                let _ = game_network::clear_network();
            }
        }

        /// Gracefully send `PlayerLeave`, flush disconnect receipts into the
        /// optional replay recorder, unregister listeners, and shut down UDP.
        pub fn quit_and_shutdown(
            &mut self,
            recorder: Option<&mut game_engine::common::recorder::Recorder>,
        ) {
            if let Some(id) = self.listener_id.take() {
                self.network.unregister_frame_listener(id);
            }
            let network = Arc::clone(&self.network);
            let dropped = self.runtime.block_on(async {
                let _ = network.quit_game().await;
                let dropped = network.take_disconnected_players().await;
                let _ = network.shutdown().await;
                dropped
            });
            if let Some(recorder) = recorder {
                for (slot, name) in dropped {
                    recorder.log_player_disconnect(&name, i32::from(slot));
                }
            }
            self.detach_network();
        }
    }

    impl Drop for LiveMultiplayerSession {
        fn drop(&mut self) {
            if let Some(id) = self.listener_id.take() {
                self.network.unregister_frame_listener(id);
            }
            self.detach_network();
        }
    }
}

#[cfg(not(feature = "network"))]
mod disabled {
    use super::{ExecutedLockstepFrame, LiveIncomingChat};
    use crate::command_system::GameCommand;

    pub struct LiveMultiplayerSession;

    impl LiveMultiplayerSession {
        pub fn local_player_id(&self) -> u8 {
            0
        }
        pub fn is_out_of_sync(&self) -> bool {
            false
        }
        pub fn has_ready_frame(&self) -> bool {
            false
        }
        pub fn send_game_command(&self, _command: &GameCommand) -> Result<(), String> {
            Err("network feature not enabled".into())
        }
        pub fn send_chat(&self, _message: String, _target_mask: u8) -> Result<(), String> {
            Err("network feature not enabled".into())
        }
        pub fn seal_future_frame(&mut self, _executed_frame: u32) -> Result<(), String> {
            Ok(())
        }
        pub fn submit_logic_crc_if_due(&mut self, _frame: u32, _crc: u32) -> Result<(), String> {
            Ok(())
        }
        pub fn poll(&mut self) -> Result<(), String> {
            Ok(())
        }
        pub fn pop_executed_frame(&mut self) -> Option<ExecutedLockstepFrame> {
            None
        }
        pub fn drain_incoming_chat(&self) -> Vec<LiveIncomingChat> {
            Vec::new()
        }
        pub fn mark_load_complete(&self) {}
        pub(crate) fn loading_status(&self) -> Option<super::LoadingStatus> {
            None
        }
        pub fn is_all_players_loaded(&self) -> bool {
            true
        }
        pub fn wait_for_all_players_loaded(&mut self, _timeout: std::time::Duration) -> bool {
            true
        }
        pub fn quit_and_shutdown(
            &mut self,
            _recorder: Option<&mut game_engine::common::recorder::Recorder>,
        ) {
        }
    }
}

#[cfg(feature = "network")]
pub use enabled::*;
#[cfg(not(feature = "network"))]
pub use disabled::*;

#[cfg(all(test, feature = "network"))]
mod tests {
    use super::*;
    use crate::command_system::{CommandType, GameCommand, ModifierKeys};
    use crate::game_logic::{GameLogic, GameMode, Player, Team};
    use game_network::{PlayerEndpoint, TransportProtocol};
    use glam::Vec3;
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime};

    fn make_two_player_world() -> (
        GameLogic,
        crate::game_logic::ObjectId,
        crate::game_logic::ObjectId,
    ) {
        let mut world = GameLogic::new();
        world.prepare_native_command_mode(GameMode::Lan);
        world.set_logic_random_seed(0x1234_5678);
        world.clear_all_players();
        world.add_player(Player::new(0, Team::USA, "Host", true));
        world.add_player(Player::new(1, Team::China, "Guest", true));

        let mut tank = crate::game_logic::ThingTemplate::new("LanTank");
        tank.set_health(300.0);
        tank.add_kind_of(crate::game_logic::KindOf::Vehicle);
        tank.add_kind_of(crate::game_logic::KindOf::Selectable);
        world.templates.insert(tank.name.clone(), tank);

        let u0 = world
            .create_object_for_player("LanTank", 0, Vec3::new(100.0, 0.0, 100.0))
            .expect("spawn player 0 tank");
        let u1 = world
            .create_object_for_player("LanTank", 1, Vec3::new(300.0, 0.0, 100.0))
            .expect("spawn player 1 tank");
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("authored locomotor");
        for id in [u0, u1] {
            let obj = world.get_object_mut(id).unwrap();
            obj.locomotor_set_names = vec!["BasicHumanLocomotor".into()];
            obj.cur_locomotor_name = Some("BasicHumanLocomotor".into());
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(obj, &binding);
            obj.movement.max_speed = 60.0;
        }
        (world, u0, u1)
    }

    #[test]
    fn main_game_command_roundtrips_and_enforces_sender_id() {
        let original = GameCommand {
            command_type: CommandType::MoveTo {
                destination: Vec3::new(150.0, 0.0, 225.0),
                waypoints: Vec::new(),
            },
            player_id: 99, // spoofed id must be overwritten by authoritative network sender
            command_id: 42,
            timestamp: SystemTime::UNIX_EPOCH,
            selected_units: vec![crate::game_logic::ObjectId(7)],
            modifier_keys: ModifierKeys::default(),
        };
        let wire = encode_main_game_command(&original).expect("encode");
        let decoded = decode_main_game_command(&wire, 1).expect("decode");
        assert_eq!(decoded.player_id, 1);
        assert_eq!(decoded.selected_units, original.selected_units);
        assert_eq!(decoded.command_type, original.command_type);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn lan_config_uses_the_selected_interface_and_rejects_a_missing_local_slot() {
        use game_client::gui::{lan_setup::LanSetup, skirmish_setup::SlotState};
        use game_engine::common::common_services::{CommonServices, with_common_services};
        let services = Arc::new(CommonServices::new());
        with_common_services(&services, || {
            let mut setup = LanSetup::default();
            let info = setup.game_info_mut();
            info.enter_game();
            info.set_local_ip(0xC0A8_0102);
            info.get_slot_mut(0)
                .unwrap()
                .set_state(SlotState::Player, "Host".into(), 0xC0A8_0101);
            assert!(LiveMultiplayerSession::lan_config(&setup, 8088).is_err());
            setup.game_info_mut().get_slot_mut(3).unwrap().set_state(
                SlotState::Player,
                "Guest".into(),
                0xC0A8_0102,
            );
            let config = LiveMultiplayerSession::lan_config(&setup, 8088)
                .unwrap()
                .unwrap();
            assert_eq!(config.local_player_id, 3);
            assert_eq!(config.bind_addr, "192.168.1.2:8088".parse().unwrap());
            assert_eq!(config.peers.len(), 2);
            setup.game_info_mut().get_slot_mut(4).unwrap().set_state(
                SlotState::Player,
                "Duplicate".into(),
                0xC0A8_0102,
            );
            assert!(LiveMultiplayerSession::lan_config(&setup, 8088).is_err());
        });
    }

    #[test]
    fn loading_control_messages_release_both_udp_peers_without_gameplay_ticks() {
        use game_engine::common::common_services::{CommonServices, with_common_services};
        let services = Arc::new(CommonServices::new());
        with_common_services(&services, || {
            let bind = "127.0.0.1:0".parse().unwrap();
            let mut a = LiveMultiplayerSession::bind(0, bind, 4, false).unwrap();
            let mut b = LiveMultiplayerSession::bind(1, bind, 4, false).unwrap();
            let peers = [a.local_addr(), b.local_addr()]
                .into_iter()
                .enumerate()
                .map(|(id, address)| PlayerEndpoint {
                    player_id: id as u8,
                    address,
                    display_name: None,
                    protocol: TransportProtocol::Udp,
                })
                .collect::<Vec<_>>();
            a.start_with_peers(&peers).unwrap();
            b.start_with_peers(&peers).unwrap();
            a.begin_loading_wait(Duration::from_secs(8)).unwrap();
            assert!(!a.poll_loading().unwrap());
            let status = a.loading_status().unwrap();
            assert_eq!((status.ready, status.total), (1, 2));
            assert!(status.remaining <= status.timeout);
            b.begin_loading_wait(Duration::from_secs(8)).unwrap();
            loop {
                let both_ready = a.poll_loading().unwrap() & b.poll_loading().unwrap();
                if both_ready {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(a.loading_status().is_none());
            assert!(b.loading_status().is_none());
            a.quit_and_shutdown(None);
            b.quit_and_shutdown(None);
        });
    }

    #[test]
    fn two_live_game_logic_worlds_stay_in_udp_lockstep_with_matching_logic_crc_and_chat() {
        use game_engine::common::common_services::{CommonServices, with_common_services};

        let bind_any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        let services0 = Arc::new(CommonServices::new());
        let services1 = Arc::new(CommonServices::new());

        // Bind both peers inside their own isolated CommonServices instances
        // (matching two separate generals processes on LAN).
        let mut net0 = with_common_services(&services0, || {
            LiveMultiplayerSession::bind(0, bind_any, 4, false)
        })
        .unwrap();
        let mut net1 = with_common_services(&services1, || {
            LiveMultiplayerSession::bind(1, bind_any, 4, false)
        })
        .unwrap();
        let addr0 = net0.local_addr();
        let addr1 = net1.local_addr();
        assert_ne!(addr0, addr1);

        let peers = vec![
            PlayerEndpoint {
                player_id: 0,
                address: addr0,
                display_name: Some("Host".into()),
                protocol: TransportProtocol::Udp,
            },
            PlayerEndpoint {
                player_id: 1,
                address: addr1,
                display_name: Some("Guest".into()),
                protocol: TransportProtocol::Udp,
            },
        ];
        with_common_services(&services0, || net0.start_with_peers(&peers)).unwrap();
        with_common_services(&services1, || net1.start_with_peers(&peers)).unwrap();

        let (mut world0, u0_a, u1_a) = with_common_services(&services0, || {
            game_engine::common::random_value::init_game_logic_random(0x1234_5678);
            make_two_player_world()
        });
        let (mut world1, u0_b, u1_b) = with_common_services(&services1, || {
            game_engine::common::random_value::init_game_logic_random(0x1234_5678);
            make_two_player_world()
        });
        assert_eq!(u0_a, u0_b);
        assert_eq!(u1_a, u1_b);
        assert_eq!(world0.logic_crc(), world1.logic_crc());

        // Peer 0 sends live UDP chat + MoveTo command; Peer 1 sends its own MoveTo command.
        with_common_services(&services0, || {
            net0.send_chat("rush mid".into(), 0b11).unwrap();
            net0.send_game_command(&GameCommand {
                command_type: CommandType::MoveTo {
                    destination: Vec3::new(180.0, 0.0, 140.0),
                    waypoints: Vec::new(),
                },
                player_id: 0,
                command_id: 1,
                timestamp: SystemTime::UNIX_EPOCH,
                selected_units: vec![u0_a],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap();
        });
        with_common_services(&services1, || {
            net1.send_game_command(&GameCommand {
                command_type: CommandType::MoveTo {
                    destination: Vec3::new(220.0, 0.0, 140.0),
                    waypoints: Vec::new(),
                },
                player_id: 1,
                command_id: 2,
                timestamp: SystemTime::UNIX_EPOCH,
                selected_units: vec![u1_b],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap();
        });

        let target_frames: u32 = 12;
        let mut stepped0 = 0u32;
        let mut stepped1 = 0u32;
        let mut saw_chat_on_peer1 = false;
        let deadline = Instant::now() + Duration::from_secs(8);

        while Instant::now() < deadline && (stepped0 < target_frames || stepped1 < target_frames) {
            with_common_services(&services0, || {
                net0.poll().unwrap();
                if stepped0 < target_frames {
                    if let Some(exec) = net0.pop_executed_frame() {
                        for cmd in exec.commands {
                            world0.queue_command(cmd);
                        }
                        world0.update();
                        let crc = world0.logic_crc();
                        net0.submit_logic_crc_if_due(exec.frame, crc).unwrap();
                        net0.seal_future_frame(exec.frame).unwrap();
                        stepped0 += 1;
                    }
                }
            });

            with_common_services(&services1, || {
                net1.poll().unwrap();
                for line in net1.drain_incoming_chat() {
                    if line.sender_id == 0 && line.message == "rush mid" {
                        saw_chat_on_peer1 = true;
                    }
                }
                if stepped1 < target_frames {
                    if let Some(exec) = net1.pop_executed_frame() {
                        for cmd in exec.commands {
                            world1.queue_command(cmd);
                        }
                        world1.update();
                        let crc = world1.logic_crc();
                        net1.submit_logic_crc_if_due(exec.frame, crc).unwrap();
                        net1.seal_future_frame(exec.frame).unwrap();
                        stepped1 += 1;
                    }
                }
            });

            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            stepped0, target_frames,
            "peer 0 must advance all lockstep frames (stepped0={stepped0}, stepped1={stepped1}, run_ahead0={}, run_ahead1={}, chat={saw_chat_on_peer1}, oos0={}, oos1={}, crcs0={}, crcs1={})",
            net0.run_ahead(),
            net1.run_ahead(),
            net0.is_out_of_sync(),
            net1.is_out_of_sync(),
            net0.validated_crc_frames(),
            net1.validated_crc_frames(),
        );
        assert_eq!(stepped1, target_frames, "peer 1 must advance all lockstep frames");
        assert!(saw_chat_on_peer1, "peer 1 must receive live UDP chat from peer 0");
        assert!(
            !net0.is_out_of_sync(),
            "peer 0 must remain in CRC sync (crcs0={}, crcs1={}, w0={:#x}, w1={:#x}, p0={:?}, p1={:?})",
            net0.validated_crc_frames(),
            net1.validated_crc_frames(),
            world0.logic_crc(),
            world1.logic_crc(),
            world0.get_object(u0_a).unwrap().get_position(),
            world1.get_object(u0_b).unwrap().get_position(),
        );
        assert!(
            !net1.is_out_of_sync(),
            "peer 1 must remain in CRC sync (crcs0={}, crcs1={}, w0={:#x}, w1={:#x})",
            net0.validated_crc_frames(),
            net1.validated_crc_frames(),
            world0.logic_crc(),
            world1.logic_crc(),
        );
        assert!(
            net0.validated_crc_frames() >= 2 && net1.validated_crc_frames() >= 2,
            "both peers must validate multiple periodic LogicCRCs (got p0={}, p1={})",
            net0.validated_crc_frames(),
            net1.validated_crc_frames()
        );
        assert_eq!(
            world0.logic_crc(),
            world1.logic_crc(),
            "both worlds must have byte-identical GameLogic CRC after lockstep simulation"
        );

        // Verify both units actually moved identically on both peers!
        let pos0_a = world0.get_object(u0_a).unwrap().get_position();
        let pos0_b = world1.get_object(u0_b).unwrap().get_position();
        let pos1_a = world0.get_object(u1_a).unwrap().get_position();
        let pos1_b = world1.get_object(u1_b).unwrap().get_position();
        assert_eq!(pos0_a, pos0_b, "player 0 tank position must match across peers");
        assert_eq!(pos1_a, pos1_b, "player 1 tank position must match across peers");
        assert!(
            pos0_a.distance(Vec3::new(100.0, 0.0, 100.0)) > 1.0,
            "player 0 tank must have moved from its start position (pos0_a={pos0_a:?}, pos1_a={pos1_a:?}, ai_state={:?})",
            world0.get_object(u0_a).unwrap().ai_state()
        );
        assert!(
            pos1_a.distance(Vec3::new(300.0, 0.0, 100.0)) > 1.0,
            "player 1 tank must have moved from its start position"
        );

        net0.quit_and_shutdown(None);
        net1.quit_and_shutdown(None);
    }

    #[test]
    fn decode_main_game_command_rejects_oom_bomb_and_zero_checksum_forgery() {
        use game_network::commands::{CommandParameter, GameCommandData};
        use std::collections::HashMap;

        // 1. OOM allocation bomb: giant byte_len & chunk_count.
        let mut bomb_params = HashMap::new();
        bomb_params.insert(
            "arg000".to_string(),
            CommandParameter::PixelRegion(
                i32::MAX,
                0,
                i32::MAX / 16 + 1,
                MAIN_GAME_COMMAND_TYPE as i32,
            ),
        );
        let bomb = GameCommandData {
            command_type: MAIN_GAME_COMMAND_TYPE,
            target_id: None,
            position: None,
            parameters: bomb_params,
            checksum: 0,
        };
        assert!(
            decode_main_game_command(&bomb, 1).is_none(),
            "oversized MAIN GameCommand chunk bomb must be rejected"
        );

        // 2. Forged zero checksum on a valid encoded command must be rejected.
        let valid_cmd = GameCommand {
            command_id: 1,
            command_type: crate::command_system::CommandType::Stop,
            player_id: 0,
            selected_units: vec![crate::game_logic::ObjectId(1)],
            modifier_keys: Default::default(),
            timestamp: std::time::SystemTime::UNIX_EPOCH,
        };
        let mut forged = encode_main_game_command(&valid_cmd).unwrap();
        if let Some(CommandParameter::PixelRegion(_, checksum, _, _)) =
            forged.parameters.get_mut("arg000")
        {
            *checksum = 0;
        }
        assert!(
            decode_main_game_command(&forged, 1).is_none(),
            "zero-checksum forged MAIN GameCommand must be rejected"
        );
    }
}
