//! LAN lobby management for game sessions
//!
//! This module handles lobby coordination, player management, and game state
//! transitions for LAN games. It provides the core functionality for hosting
//! and joining games.

use crate::connection::ConnectionManager;
use crate::error::{NetworkError, NetworkResult};
use crate::lan_api::crypto::LanCrypto;
use crate::lan_api::discovery::GameAnnouncement;
use crate::lan_api::game_info::GameState;
use crate::lan_api::messages::{
    LanMessageType, LobbyRoster, MAX_DATAGRAM, MessagePayload, PlayerInfo, RosterPlayer,
};
use crate::lan_api::{
    ChatMessage, ChatType, GameDiscovery, GameOptions, LanBridgeEvent, LanConfig, LanEventSender,
    LanGameInfo, LanMessage, LanPlayer,
};
use crate::security::SecurityManager;
use crate::time::NetworkInstant;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::net::UdpSocket as AsyncUdpSocket;
use tokio::sync::{Notify, RwLock};
use tokio::time::interval;
use tracing::{debug, info, trace, warn};
use uuid::Uuid;

/// Lobby state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyState {
    /// Not in any lobby
    None,
    /// In the main lobby (list of games)
    MainLobby,
    /// In a game lobby (game setup)
    GameLobby,
    /// Game is starting
    Starting,
    /// Game is in progress
    InGame,
}

impl Default for LobbyState {
    fn default() -> Self {
        Self::None
    }
}

/// Lobby events that can occur
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LobbyEvent {
    /// Player joined the lobby/game
    PlayerJoined(LanPlayer),
    /// Player left the lobby/game
    PlayerLeft(IpAddr, String), // ip, name
    /// Game was created
    GameCreated(LanGameInfo),
    /// Game was joined
    GameJoined(LanGameInfo, u8), // game, slot
    /// Game options were updated
    GameOptionsUpdated(GameOptions),
    /// Player accepted game settings
    PlayerAccepted(IpAddr, bool),
    /// Player map status updated
    PlayerMapStatus(IpAddr, bool),
    /// Player changed name
    NameChange(IpAddr, String),
    /// Game start countdown
    GameStartTimer(u32), // seconds
    /// Game is starting
    GameStarting,
    /// Host left the game
    HostLeft,
    /// Local player inactive status changed
    PlayerInactive(IpAddr),
    /// Error occurred
    Error(String),
}

/// Join request information
#[derive(Debug, Clone)]
struct JoinRequest {
    game: LanGameInfo,
    target_ip: Option<IpAddr>,
    requested_at: NetworkInstant,
}

#[derive(Debug, Clone)]
struct DirectConnectState {
    target_ip: IpAddr,
    requested_at: NetworkInstant,
}

/// Runtime state shared between [`LanLobby`]'s owner methods and the background
/// tasks it spawns (countdown timer, socket receiver).
struct LobbyRuntime {
    /// THREAD: polled by both spawned loops, flipped by the owner in
    /// `init`/`shutdown`.
    is_active: AtomicBool,
    /// THREAD: countdown deadline written by the owner
    /// (`set_game_start_timer_internal`) and polled/cleared by the timer task.
    /// Guard is never held across an `.await`.
    game_start_timer: Mutex<Option<NetworkInstant>>,
}

/// LAN lobby management
pub struct LanLobby {
    /// Static configuration derived from the LAN API settings.
    config: LanConfig,
    /// Discovery service used to announce and discover games.
    discovery: Arc<GameDiscovery>,
    /// Encryption helper for securing LAN datagrams.
    crypto: LanCrypto,
    /// Current lobby state (owner task only; lives behind the `Arc<RwLock<LanLobby>>`)
    state: LobbyState,
    /// THREAD: UDP socket swapped by the owner task (`init_socket`/`shutdown`)
    /// and polled every iteration by the spawned socket receiver loop.
    socket: Arc<RwLock<Option<Arc<AsyncUdpSocket>>>>,
    /// Local endpoint (ip+port) used for announcements (owner task only)
    local_endpoint: Option<SocketAddr>,
    /// Preferred local IP set before sockets are initialised (owner task only)
    preferred_local_ip: Option<IpAddr>,
    /// Publicly reachable endpoint discovered via NAT traversal (owner task only)
    public_endpoint: Option<SocketAddr>,
    /// Current game we're in (if any; owner task only)
    current_game: Option<LanGameInfo>,
    roster_sequence: u32,
    last_roster: NetworkInstant,
    /// Whether we're hosting (owner task only)
    is_hosting: bool,
    /// Game identifier currently advertised via discovery (if any; owner task only)
    hosted_game_id: Option<Uuid>,
    /// Local player information (owner task only)
    local_player: Option<LanPlayer>,
    /// Bridge back into the high-level [`LanApi`].
    bridge_tx: LanEventSender,
    /// Background tasks (owner task only)
    tasks: Vec<tokio::task::JoinHandle<()>>,
    /// THREAD: flags/deadline shared with the spawned background tasks.
    runtime: Arc<LobbyRuntime>,
    /// Current join request (if any; owner task only)
    join_request: Option<JoinRequest>,
    /// Pending direct connect handshake (owner task only)
    pending_direct_connect: Option<DirectConnectState>,
    /// Shutdown notifier for background tasks
    shutdown_notify: Arc<Notify>,
    /// Whether real network IO should be used
    networking_enabled: bool,
}

impl LanLobby {
    fn build(
        config: LanConfig,
        discovery: Arc<GameDiscovery>,
        bridge_tx: LanEventSender,
        networking_enabled: bool,
        crypto: LanCrypto,
    ) -> Self {
        Self {
            config,
            discovery,
            crypto,
            state: LobbyState::default(),
            socket: Arc::new(RwLock::new(None)),
            local_endpoint: None,
            preferred_local_ip: None,
            public_endpoint: None,
            current_game: None,
            roster_sequence: 0,
            last_roster: NetworkInstant::now(),
            is_hosting: false,
            hosted_game_id: None,
            local_player: None,
            bridge_tx,
            tasks: Vec::new(),
            runtime: Arc::new(LobbyRuntime {
                is_active: AtomicBool::new(false),
                game_start_timer: Mutex::new(None),
            }),
            join_request: None,
            pending_direct_connect: None,
            shutdown_notify: Arc::new(Notify::new()),
            networking_enabled,
        }
    }

    /// Create a new LAN lobby
    /// Create a new LAN lobby
    pub async fn new(
        config: LanConfig,
        discovery: Arc<GameDiscovery>,
        bridge_tx: LanEventSender,
    ) -> NetworkResult<Self> {
        Ok(Self::build(
            config,
            discovery,
            bridge_tx,
            true,
            LanCrypto::default(),
        ))
    }

    /// Create a lobby with explicit security and connection context.
    pub async fn with_dependencies(
        config: LanConfig,
        discovery: Arc<GameDiscovery>,
        bridge_tx: LanEventSender,
        security: Option<Arc<SecurityManager>>,
        connections: Option<Arc<RwLock<ConnectionManager>>>,
    ) -> NetworkResult<Self> {
        Ok(Self::build(
            config,
            discovery,
            bridge_tx,
            true,
            LanCrypto::new(security, connections),
        ))
    }

    #[cfg(test)]
    pub(super) async fn new_test(
        config: LanConfig,
        discovery: Arc<GameDiscovery>,
        bridge_tx: LanEventSender,
    ) -> NetworkResult<Self> {
        Ok(Self::build(
            config,
            discovery,
            bridge_tx,
            false,
            LanCrypto::default(),
        ))
    }

    /// Initialize the lobby
    pub async fn init(&mut self) -> NetworkResult<()> {
        info!("Initializing LAN lobby");

        self.runtime.is_active.store(true, Ordering::Relaxed);
        self.state = LobbyState::MainLobby;
        self.shutdown_notify = Arc::new(Notify::new());

        if self.networking_enabled {
            self.init_socket().await?;
        } else {
            // Ensure we have a usable endpoint even when skipping IO.
            if self.local_endpoint.is_none() {
                if let Some(ip) = self.preferred_local_ip {
                    let addr = SocketAddr::new(ip, self.config.base_port);
                    self.local_endpoint = Some(addr);
                }
            }
        }

        // Start background tasks
        self.start_background_tasks().await;

        info!("LAN lobby initialized successfully");
        Ok(())
    }

    /// Initialize UDP socket
    async fn init_socket(&mut self) -> NetworkResult<()> {
        // Direct-connect requests always target the advertised lobby port.
        // Binding an ephemeral port here would create an unreachable host.
        let ip = self
            .preferred_local_ip
            .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        let socket = Arc::new(
            AsyncUdpSocket::bind(SocketAddr::new(ip, self.config.base_port))
                .await
                .map_err(|error| {
                    NetworkError::transport(format!(
                        "Could not open LAN lobby at {ip}:{}: {error}",
                        self.config.base_port
                    ))
                })?,
        );
        socket
            .set_broadcast(true)
            .map_err(|e| NetworkError::transport(format!("Failed to enable broadcast: {}", e)))?;
        let addr = socket.local_addr().map_err(|e| {
            NetworkError::transport(format!("Failed to query socket address: {}", e))
        })?;

        let port = addr.port();
        let preferred_ip = self.preferred_local_ip.unwrap_or(addr.ip());
        let endpoint = SocketAddr::new(preferred_ip, port);

        *self.socket.write().await = Some(socket);
        self.local_endpoint = Some(endpoint);
        debug!("UDP socket initialised on {}", endpoint);
        Ok(())
    }

    /// Update the local announcement endpoint with the resolved external IP.
    pub async fn set_local_ip(&mut self, ip: IpAddr) {
        self.preferred_local_ip = Some(ip);

        let port = self
            .local_endpoint
            .as_ref()
            .map(|addr| addr.port())
            .unwrap_or(self.config.base_port);
        let endpoint = SocketAddr::new(ip, port);
        self.local_endpoint = Some(endpoint);

        let hosted_game = self.current_game.as_mut().map(|game| {
            game.host_ip = ip;
            game.port = port;
            for slot in &mut game.slots {
                if let Some(player) = slot.player.as_mut() {
                    if player.is_host() {
                        player.ip = ip;
                        player.port = port;
                        break;
                    }
                }
            }
            game.game_id
        });

        if let Some(player) = self.local_player.as_mut() {
            player.ip = ip;
            player.port = port;
        }

        if self.networking_enabled {
            self.discovery.set_local_ip(ip).await;

            if let Some(game_id) = hosted_game {
                if let Err(err) = self.discovery.refresh_local(game_id).await {
                    warn!(
                        "Failed to refresh announcement after local IP update: {}",
                        err
                    );
                }
            }
        }
    }

    /// Update the public endpoint used for advertisements and direct connect.
    pub async fn set_public_endpoint(&mut self, endpoint: Option<SocketAddr>) {
        self.public_endpoint = endpoint;

        if !self.is_hosting {
            return;
        }

        let snapshot = self.current_game.as_mut().map(|game| {
            game.public_host = endpoint.map(|addr| addr.ip());
            game.public_port = endpoint.map(|addr| addr.port());
            game.clone()
        });

        if self.networking_enabled {
            if let Some(game) = snapshot {
                let announcement = self.build_announcement(&game);
                if let Err(err) = self.discovery.publish_local(announcement).await {
                    warn!(
                        "Failed to update discovery announcement after public endpoint change: {}",
                        err
                    );
                }
                if let Err(err) = self.discovery.refresh_local(game.game_id).await {
                    warn!(
                        "Failed to refresh discovery announcement after public endpoint change: {}",
                        err
                    );
                }
            }
        }
    }

    pub(super) async fn player_info(&self) -> Option<PlayerInfo> {
        let endpoint = self.local_endpoint?;

        let mut info = PlayerInfo::new(
            self.config.player_name.clone(),
            endpoint.ip(),
            endpoint.port(),
        );
        info.login_name = self.config.login_name.clone();
        info.host_name = self.config.host_name.clone();
        Some(info)
    }

    pub(super) async fn send_to(
        &self,
        message: &LanMessage,
        target: SocketAddr,
    ) -> NetworkResult<()> {
        if !self.networking_enabled {
            return Ok(());
        }

        let socket = {
            let guard = self.socket.read().await;
            guard.clone()
        };
        let socket = socket.ok_or_else(|| {
            NetworkError::transport("LAN lobby socket not initialised".to_string())
        })?;
        let bytes = message.to_bytes().map_err(|err| {
            NetworkError::transport(format!("Failed to serialize LAN message: {}", err))
        })?;
        let payload = self.crypto.encode(&bytes, target).await;
        if payload.len() > MAX_DATAGRAM {
            return Err(NetworkError::invalid_command(
                "LAN message exceeds datagram limit",
            ));
        }
        socket.send_to(&payload, target).await.map_err(|err| {
            NetworkError::transport(format!("Failed to send LAN message: {}", err))
        })?;
        Ok(())
    }

    async fn broadcast_message(&self, message: &LanMessage) -> NetworkResult<()> {
        let target = SocketAddr::from((self.config.broadcast_addr, self.config.base_port));
        self.send_to(message, target).await
    }

    async fn host_endpoint(&self) -> Option<SocketAddr> {
        self.current_game
            .as_ref()
            .map(|game| SocketAddr::new(game.host_ip, game.port))
    }

    async fn remote_participants(&self) -> Vec<SocketAddr> {
        self.current_game
            .as_ref()
            .map(|game| {
                game.slots
                    .iter()
                    .filter_map(|slot| slot.player.as_ref())
                    .filter_map(|player| {
                        if player.is_host() {
                            None
                        } else {
                            Some(SocketAddr::new(player.ip, player.port))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn send_to_host(&self, message: &LanMessage) -> NetworkResult<()> {
        let addr = self.host_endpoint().await.ok_or_else(|| {
            NetworkError::invalid_command("Host endpoint unavailable".to_string())
        })?;
        self.send_to(message, addr).await
    }

    async fn send_to_remote_players(&self, message: &LanMessage) -> NetworkResult<()> {
        for addr in self.remote_participants().await {
            self.send_to(message, addr).await?;
        }
        Ok(())
    }

    async fn send_to_game_participants(&self, message: &LanMessage) -> NetworkResult<()> {
        if self.is_hosting {
            self.send_to_remote_players(message).await
        } else {
            self.send_to_host(message).await
        }
    }

    async fn emit_lobby_event(&self, event: LobbyEvent) {
        let _ = self.bridge_tx.send(LanBridgeEvent::LobbyEvent(event));
    }

    async fn local_player_ip(&self) -> Option<IpAddr> {
        self.local_player.as_ref().map(|player| player.ip)
    }

    pub(super) fn from_host(&self, sender: SocketAddr) -> bool {
        !self.is_hosting
            && self
                .current_game
                .as_ref()
                .is_some_and(|g| SocketAddr::new(g.host_ip, g.port) == sender)
    }

    pub(super) fn member(&self, sender: SocketAddr, game_name: &str) -> bool {
        self.current_game.as_ref().is_some_and(|g| {
            g.name == game_name
                && g.get_player_by_ip(sender.ip())
                    .is_some_and(|p| p.port == sender.port())
        })
    }

    pub(super) fn host_left(&mut self) {
        self.current_game = None;
        self.local_player = None;
        self.state = LobbyState::MainLobby;
        self.roster_sequence = 0;
        *self.runtime.game_start_timer.lock() = None;
    }

    pub(super) fn mark_started(&mut self) {
        if let Some(game) = &mut self.current_game {
            game.state = GameState::InProgress;
            self.state = LobbyState::Starting;
        }
    }

    // The C++ game-options payload includes the slot list. Keep the slots and
    // their ready flags together with the map so guests never combine two maps.
    pub(super) async fn publish_roster(&mut self) -> NetworkResult<()> {
        if !self.is_hosting {
            return Ok(());
        }
        self.last_roster = NetworkInstant::now();
        let Some(game) = &self.current_game else {
            return Ok(());
        };
        if game.player_count < 2 {
            return Ok(());
        }
        let Some(info) = self.player_info().await else {
            return Ok(());
        };
        let players = game
            .slots
            .iter()
            .filter_map(|s| {
                let player = s.player.as_ref()?;
                Some(RosterPlayer {
                    slot: s.slot_number,
                    name: player.name.clone(),
                    endpoint: SocketAddr::new(player.ip, player.port),
                    accepted: s.has_accepted,
                    has_map: s.has_map,
                    color: s.color,
                    faction: s.faction.clone(),
                    team: s.team,
                })
            })
            .collect();
        let roster = LobbyRoster {
            game_id: game.game_id,
            players,
            options: game.options.clone(),
            map_crc: game.map_crc,
            starting: game.has_started(),
        };
        let mut packet = LanMessage::new(
            LanMessageType::GameOptions,
            info,
            MessagePayload::LobbyRoster(roster),
        );
        self.roster_sequence = self.roster_sequence.wrapping_add(1).max(1);
        packet.set_sequence(self.roster_sequence);
        self.send_to_remote_players(&packet).await
    }

    pub(super) fn apply_roster(
        &mut self,
        sender: SocketAddr,
        seq: u32,
        roster: &LobbyRoster,
    ) -> Option<(LanGameInfo, bool)> {
        if self.is_hosting || seq == 0 {
            return None;
        }
        let local = self.local_endpoint?;
        let joining = self.current_game.is_none();
        let previous = if joining {
            &self.join_request.as_ref()?.game
        } else {
            if seq <= self.roster_sequence {
                return None;
            }
            self.current_game.as_ref()?
        };
        if previous.game_id != roster.game_id
            || sender != SocketAddr::new(previous.host_ip, previous.port)
            || roster.players.len() > previous.slots.len()
            || roster.players.len() > previous.max_players as usize
            || roster.options.to_string().ok()?.len() > super::messages::MAX_OPTIONS_LENGTH
        {
            return None;
        }
        let mut game = previous.clone();
        for slot in &mut game.slots {
            slot.clear_player();
        }
        game.player_count = 0;
        game.options = roster.options.clone();
        game.map_crc = roster.map_crc;
        if roster.starting {
            game.state = GameState::InProgress;
        }
        for row in &roster.players {
            if row.name.trim().is_empty()
                || row.name.len() > super::messages::MAX_PLAYER_NAME_LENGTH
                || row.endpoint.port() == 0
                || row.endpoint.ip().is_unspecified()
                || row.endpoint.ip().is_multicast()
                || game.get_player_by_ip(row.endpoint.ip()).is_some()
                || (row.slot == 0) != (row.endpoint == sender)
            {
                return None;
            }
            let slot = game.slots.get_mut(usize::from(row.slot))?;
            if slot.player.is_some() {
                return None;
            }
            let mut player = if row.slot == 0 {
                LanPlayer::new_host(row.name.clone(), sender.ip(), sender.port())
            } else {
                LanPlayer::new(row.name.clone(), row.endpoint.ip(), row.endpoint.port())
            };
            player.set_state(super::PlayerState::InGameSetup);
            player.set_accepted(row.accepted);
            player.set_has_map(row.has_map);
            slot.set_player(player);
            slot.color = row.color;
            slot.faction = row.faction.clone();
            slot.team = row.team;
            game.player_count += 1;
        }
        game.get_host()?;
        let me = game.get_player_by_ip(local.ip())?;
        if me.port != local.port() || me.is_host() {
            return None;
        }
        self.local_player = Some(me.clone());
        self.join_request = None;
        self.pending_direct_connect = None;
        self.state = if game.has_started() {
            LobbyState::Starting
        } else {
            LobbyState::GameLobby
        };
        self.roster_sequence = seq;
        self.current_game = Some(game.clone());
        Some((game, joining))
    }

    pub(super) async fn update_player_acceptance(&mut self, ip: IpAddr, accepted: bool) {
        if let Some(game) = self.current_game.as_mut() {
            if game.set_player_accepted(ip, accepted) {
                if let Some(player) = game
                    .slots
                    .iter_mut()
                    .filter_map(|s| s.player.as_mut())
                    .find(|p| p.ip == ip)
                {
                    player.set_accepted(accepted);
                }
                game.update_player_last_heard(ip);
            }
        }
    }

    pub(super) async fn update_player_map_status(&mut self, ip: IpAddr, has_map: bool) {
        if let Some(game) = self.current_game.as_mut() {
            if game.set_player_has_map(ip, has_map) {
                if let Some(player) = game
                    .slots
                    .iter_mut()
                    .filter_map(|s| s.player.as_mut())
                    .find(|p| p.ip == ip)
                {
                    player.set_has_map(has_map);
                }
                game.update_player_last_heard(ip);
            }
        }
    }

    pub(super) async fn apply_remote_game_options(
        &mut self,
        options: &GameOptions,
        is_public: bool,
    ) {
        if let Some(game) = self.current_game.as_mut() {
            let new_map = game.options.map_name != options.map_name
                || game.options.custom_rules.get("map_crc") != options.custom_rules.get("map_crc");
            game.map_crc = options
                .custom_rules
                .get("map_crc")
                .and_then(|value| value.parse().ok());
            game.options = options.clone();
            game.is_public = is_public;
            for slot in &mut game.slots {
                if let Some(player) = slot.player.as_mut() {
                    if !player.is_host() {
                        slot.has_accepted = false;
                        player.set_accepted(false);
                        if new_map {
                            slot.has_map = false;
                            player.set_has_map(false);
                        }
                    }
                }
            }
        }
    }

    pub(super) async fn update_player_name(&mut self, ip: IpAddr, new_name: &str) {
        if let Some(game) = self.current_game.as_mut() {
            if let Some(slot) = game
                .slots
                .iter_mut()
                .find(|slot| slot.player.as_ref().map(|p| p.ip) == Some(ip))
            {
                if let Some(player) = slot.player.as_mut() {
                    player.name = new_name.to_string();
                }
            }
        }
    }

    pub(super) async fn set_game_start_timer_internal(&mut self, seconds: Option<u32>) {
        match seconds {
            Some(delay) if delay == 0 => {
                *self.runtime.game_start_timer.lock() = None;
                self.state = LobbyState::GameLobby;
                self.emit_lobby_event(LobbyEvent::GameStartTimer(0)).await;
            }
            Some(delay) => {
                let timer_end = NetworkInstant::now() + Duration::from_secs(delay as u64);
                *self.runtime.game_start_timer.lock() = Some(timer_end);
                self.state = LobbyState::Starting;
                self.emit_lobby_event(LobbyEvent::GameStartTimer(delay))
                    .await;
            }
            None => {
                *self.runtime.game_start_timer.lock() = None;
                self.state = LobbyState::Starting;
                self.emit_lobby_event(LobbyEvent::GameStarting).await;
            }
        }
    }

    fn build_announcement(&self, game: &LanGameInfo) -> GameAnnouncement {
        GameAnnouncement {
            game_id: game.game_id,
            name: game.name.clone(),
            host: game.host_ip,
            port: game.port,
            player_count: game.player_count,
            max_players: game.max_players,
            has_password: game.has_password,
            is_public: game.is_public,
            is_direct_connect: game.is_direct_connect,
            version_hash: game.version_hash,
            map_crc: game.map_crc,
            options: game.options.clone(),
            public_host: game.public_host,
            public_port: game.public_port,
        }
    }

    pub async fn current_game_snapshot(&self) -> Option<LanGameInfo> {
        self.current_game.clone()
    }

    pub async fn add_player_to_current_game(
        &mut self,
        mut player: LanPlayer,
    ) -> NetworkResult<(LanGameInfo, u8)> {
        player.joined_at = Utc::now();
        let (snapshot, slot) = {
            let game = self.current_game.as_mut().ok_or_else(|| {
                NetworkError::invalid_command("No active game to add players".to_string())
            })?;

            if game.has_started() || game.is_full() {
                return Err(NetworkError::invalid_command("Game unavailable"));
            }
            let slot = game
                .add_player(player)
                .map_err(|err| NetworkError::invalid_command(err))?;
            (game.clone(), slot)
        };

        if self.networking_enabled {
            let announcement = self.build_announcement(&snapshot);
            if let Err(err) = self.discovery.publish_local(announcement).await {
                warn!("Failed to republish discovery announcement: {}", err);
            }
            if let Err(err) = self.discovery.refresh_local(snapshot.game_id).await {
                warn!("Failed to refresh discovery announcement: {}", err);
            }
        }

        if let Some(player) = snapshot.slots[slot as usize].player.clone() {
            self.emit_lobby_event(LobbyEvent::PlayerJoined(player))
                .await;
        }

        Ok((snapshot, slot))
    }

    pub async fn remove_player_from_current_game(&mut self, ip: IpAddr) -> Option<LanGameInfo> {
        let (snapshot, player_name) = {
            let game = self.current_game.as_mut()?;
            let player_name = game
                .get_player_by_ip(ip)
                .map(|p| p.name.clone())
                .unwrap_or_default();

            if !game.remove_player(ip) {
                return None;
            }
            (game.clone(), player_name)
        };

        if self.networking_enabled {
            let announcement = self.build_announcement(&snapshot);
            if let Err(err) = self.discovery.publish_local(announcement).await {
                warn!("Failed to republish discovery announcement: {}", err);
            }
            if let Err(err) = self.discovery.refresh_local(snapshot.game_id).await {
                warn!("Failed to refresh discovery announcement: {}", err);
            }
        }

        self.emit_lobby_event(LobbyEvent::PlayerLeft(ip, player_name))
            .await;
        Some(snapshot)
    }

    pub async fn request_locations(&self) -> NetworkResult<()> {
        if let Some(info) = self.player_info().await {
            let message = LanMessage::request_locations(info);
            self.broadcast_message(&message).await?;
        }
        Ok(())
    }

    /// Start background tasks
    async fn start_background_tasks(&mut self) {
        // Start timer task
        self.start_timer_task().await;

        if self.networking_enabled {
            self.start_socket_receiver().await;
        }
    }

    /// Start timer task for countdowns
    async fn start_timer_task(&mut self) {
        let runtime = Arc::clone(&self.runtime);
        let bridge_tx = self.bridge_tx.clone();
        let shutdown = Arc::clone(&self.shutdown_notify);

        let handle = tokio::spawn(async move {
            let mut check_interval = interval(Duration::from_millis(100));

            loop {
                tokio::select! {
                    _ = shutdown.notified() => {
                        break;
                    }
                    _ = check_interval.tick() => {
                        if !runtime.is_active.load(Ordering::Relaxed) {
                            continue;
                        }

                        let timer_end = *runtime.game_start_timer.lock();
                        if let Some(timer_end) = timer_end {
                            let now = NetworkInstant::now();
                            if now >= timer_end {
                                let _ = bridge_tx
                                    .send(LanBridgeEvent::LobbyEvent(LobbyEvent::GameStarting));
                                *runtime.game_start_timer.lock() = None;
                            } else {
                                let remaining = timer_end
                                    .duration_since(now)
                                    .as_secs()
                                    .clamp(0, u64::from(u32::MAX)) as u32;
                                let _ = bridge_tx.send(LanBridgeEvent::LobbyEvent(
                                    LobbyEvent::GameStartTimer(remaining),
                                ));
                            }
                        }
                    }
                }
            }

            debug!("Timer task stopped");
        });

        self.tasks.push(handle);
    }

    /// Start socket receiver task
    async fn start_socket_receiver(&mut self) {
        let socket = Arc::clone(&self.socket);
        let bridge_tx = self.bridge_tx.clone();
        let runtime = Arc::clone(&self.runtime);
        let shutdown = Arc::clone(&self.shutdown_notify);
        let crypto = self.crypto.clone();

        let handle = tokio::spawn(async move {
            let mut buffer = vec![0u8; MAX_DATAGRAM + 1];

            loop {
                let socket_instance = {
                    let guard = socket.read().await;
                    guard.clone()
                };

                let Some(sock) = socket_instance else {
                    if tokio::select! {
                        _ = shutdown.notified() => true,
                        _ = tokio::time::sleep(Duration::from_millis(100)) => false,
                    } {
                        break;
                    } else {
                        continue;
                    }
                };

                let recv_result = match tokio::select! {
                    _ = shutdown.notified() => None,
                    res = sock.recv_from(&mut buffer) => Some(res),
                } {
                    Some(res) => res,
                    None => break,
                };

                if !runtime.is_active.load(Ordering::Relaxed) {
                    continue;
                }

                match recv_result {
                    Ok((len, sender)) => {
                        trace!("Received lobby message from {} ({} bytes)", sender, len);
                        if len == 0 || len > MAX_DATAGRAM {
                            continue;
                        }

                        match crypto.decode(&buffer[..len], sender).await {
                            Ok(plaintext) => match LanMessage::from_bytes(&plaintext) {
                                Ok(message) => {
                                    if bridge_tx
                                        .send(LanBridgeEvent::NetworkMessage(message, sender))
                                        .is_err()
                                    {
                                        warn!("LAN bridge closed while forwarding lobby message");
                                        break;
                                    }
                                }
                                Err(err) => {
                                    warn!("Failed to decode LAN message from {}: {}", sender, err);
                                }
                            },
                            Err(err) => {
                                warn!("Failed to decrypt LAN message from {}: {}", sender, err);
                            }
                        }
                    }
                    Err(err) => {
                        warn!("Socket receive error: {}", err);
                    }
                }
            }

            debug!("Socket receiver task stopped");
        });

        self.tasks.push(handle);
    }

    /// Request to create a new game
    pub async fn request_create_game(
        &mut self,
        game_name: String,
        is_direct_connect: bool,
    ) -> NetworkResult<()> {
        info!(
            "Creating game: {} (direct_connect: {})",
            game_name, is_direct_connect
        );

        if game_name.len() > self.config.max_game_name_length {
            return Err(NetworkError::invalid_command(format!(
                "Game name too long: {} > {}",
                game_name.len(),
                self.config.max_game_name_length
            )));
        }

        let endpoint = self.local_endpoint.ok_or_else(|| {
            NetworkError::configuration("Local endpoint not initialised".to_string())
        })?;

        if endpoint.ip().is_unspecified() {
            return Err(NetworkError::configuration(
                "Local IP unknown – set it via set_local_ip before hosting".to_string(),
            ));
        }

        let host_ip = endpoint.ip();
        let port = endpoint.port();

        let mut game = LanGameInfo::new(game_name.clone(), host_ip, port);
        game.is_direct_connect = is_direct_connect;
        game.is_public = !is_direct_connect;
        game.max_players = self.config.max_players;

        if let Some(public) = self.public_endpoint {
            game.public_host = Some(public.ip());
            game.public_port = Some(public.port());
        }

        let mut host_player = LanPlayer::new_host(self.config.player_name.clone(), host_ip, port);
        host_player.login_name = self.config.login_name.clone();
        host_player.host_name = self.config.host_name.clone();

        game.add_player(host_player.clone())
            .map_err(|e| NetworkError::generic(format!("Failed to add host to game: {}", e)))?;

        self.roster_sequence = 0;
        self.current_game = Some(game.clone());
        self.local_player = Some(host_player);
        self.is_hosting = true;
        self.state = LobbyState::GameLobby;

        if self.networking_enabled {
            let announcement = self.build_announcement(&game);
            if let Err(err) = self.discovery.publish_local(announcement).await {
                warn!("Failed to publish discovery announcement: {}", err);
            }
            if let Err(err) = self.discovery.refresh_local(game.game_id).await {
                warn!("Failed to refresh discovery announcement: {}", err);
            }
        }
        self.hosted_game_id = Some(game.game_id);

        if let Some(sender_info) = self.player_info().await {
            let lobby_announce = LanMessage::lobby_announce(sender_info.clone());
            self.broadcast_message(&lobby_announce).await?;

            let game_announce = LanMessage::game_announce(
                sender_info,
                game.game_id,
                game.name.clone(),
                matches!(game.state, GameState::Starting | GameState::InProgress),
                game.options.clone(),
                game.is_direct_connect,
                game.player_count,
                game.max_players,
                game.is_public,
                game.has_password,
                game.version_hash,
                game.map_crc,
            )
            .map_err(NetworkError::invalid_command)?;
            self.broadcast_message(&game_announce).await?;
        }

        let _ = self
            .bridge_tx
            .send(LanBridgeEvent::LobbyEvent(LobbyEvent::GameCreated(game)));

        info!("Game created successfully: {}", game_name);
        Ok(())
    }

    /// Request to join a game
    pub async fn request_join(
        &mut self,
        game: &LanGameInfo,
        target_ip: Option<IpAddr>,
    ) -> NetworkResult<()> {
        info!("Requesting to join game: {}", game.name);

        // Check if game is full
        if game.is_full() {
            return Err(NetworkError::invalid_command("Game is full".to_string()));
        }

        // Check if game has started
        if game.has_started() {
            return Err(NetworkError::invalid_command(
                "Game has already started".to_string(),
            ));
        }

        // Store join request
        let join_request = JoinRequest {
            game: game.clone(),
            target_ip,
            requested_at: NetworkInstant::now(),
        };
        self.join_request = Some(join_request);

        if let Some(info) = self.player_info().await {
            let host_ip = target_ip.unwrap_or(game.host_ip);
            let request = LanMessage::request_join(info, host_ip, 0, 0, String::new())
                .map_err(NetworkError::invalid_command)?;
            let target_addr = SocketAddr::new(host_ip, game.port);
            self.send_to(&request, target_addr).await?;
            debug!("Join request sent for game: {}", game.name);
        } else {
            warn!("Join request ignored; local player info unavailable");
        }
        Ok(())
    }

    /// Request direct connect to an IP
    pub async fn request_direct_connect(&mut self, ip_address: IpAddr) -> NetworkResult<()> {
        info!("Requesting direct connect to: {}", ip_address);

        self.pending_direct_connect = Some(DirectConnectState {
            target_ip: ip_address,
            requested_at: NetworkInstant::now(),
        });

        if let Some(info) = self.player_info().await {
            let message = LanMessage::request_game_info(info, ip_address);
            let target = SocketAddr::new(ip_address, self.config.base_port);
            self.send_to(&message, target).await?;
            debug!("Direct connect info requested from {}", target);
        } else {
            warn!("Direct connect request skipped; no local player info");
        }

        Ok(())
    }

    /// Handle a direct-connect game announcement from a host.
    pub async fn maybe_handle_direct_connect(
        &mut self,
        game: &LanGameInfo,
        host_ip: IpAddr,
    ) -> NetworkResult<()> {
        let should_join = match self.pending_direct_connect.as_ref() {
            Some(state) => state.target_ip == host_ip || state.target_ip == game.host_ip,
            None => false,
        };

        if should_join {
            self.pending_direct_connect = None;
            info!(
                "Direct connect offer received from {}; requesting join",
                host_ip
            );
            self.request_join(game, Some(host_ip)).await?;
        }

        Ok(())
    }

    /// Request to leave current game/lobby
    pub async fn request_leave(&mut self) -> NetworkResult<()> {
        info!("Requesting to leave");

        let current_state = self.state;
        match current_state {
            LobbyState::GameLobby | LobbyState::Starting | LobbyState::InGame => {
                let game_snapshot = self.current_game.clone();

                if let Some(game) = game_snapshot {
                    info!("Leaving game: {}", game.name);

                    if let Some(info) = self.player_info().await {
                        let leave = LanMessage::request_game_leave(info, game.name.clone())
                            .map_err(NetworkError::invalid_command)?;
                        if self.is_hosting {
                            let _ = self.send_to_remote_players(&leave).await;
                        } else {
                            let target = SocketAddr::new(game.host_ip, game.port);
                            let _ = self.send_to(&leave, target).await;
                        }
                    }

                    self.host_left();
                    self.is_hosting = false;
                    if let Some(game_id) = self.hosted_game_id.take() {
                        if self.networking_enabled {
                            let _ = self.discovery.retract_local(game_id).await;
                        }
                    }
                    self.join_request = None;
                    *self.runtime.game_start_timer.lock() = None;
                    self.state = LobbyState::MainLobby;

                    info!("Left game successfully");
                }
            }
            LobbyState::MainLobby => {
                info!("Leaving main lobby");
                self.state = LobbyState::None;
            }
            LobbyState::None => {
                debug!("Already not in lobby");
            }
        }

        Ok(())
    }

    /// Request lobby leave (different from game leave)
    pub async fn request_lobby_leave(&mut self, forced: bool) -> NetworkResult<()> {
        info!("Requesting lobby leave (forced: {})", forced);

        if forced {
            // Force leave everything
            self.current_game = None;
            self.is_hosting = false;
            if let Some(game_id) = self.hosted_game_id.take() {
                if self.networking_enabled {
                    let _ = self.discovery.retract_local(game_id).await;
                }
            }
            self.join_request = None;
            *self.runtime.game_start_timer.lock() = None;
            self.state = LobbyState::None;
        } else {
            // Normal leave
            self.request_leave().await?;
        }

        if let Some(info) = self.player_info().await {
            let message = LanMessage::request_lobby_leave(info);
            let _ = self.broadcast_message(&message).await;
        }

        Ok(())
    }

    /// Update acceptance of current game options
    pub async fn request_accept(&mut self, accepted: bool) -> NetworkResult<()> {
        info!("Setting accept state to {}", accepted);

        let Some(local_player) = self.local_player.as_mut() else {
            return Ok(());
        };
        local_player.set_accepted(accepted);
        let local_ip = local_player.ip;

        self.update_player_acceptance(local_ip, accepted).await;
        self.publish_roster().await?;

        if !self.is_hosting
            && let Some(game) = &self.current_game
            && let Some(info) = self.player_info().await
        {
            let mut message = LanMessage::set_accept(info, game.name.clone(), accepted)
                .map_err(NetworkError::invalid_command)?;
            // A delayed acknowledgement for an old map cannot ready the guest.
            message.set_sequence(game.map_crc.unwrap_or_default());
            self.send_to_host(&message).await?;
        }

        self.emit_lobby_event(LobbyEvent::PlayerAccepted(local_ip, accepted))
            .await;
        debug!("Accept status sent");

        Ok(())
    }

    /// Announce map availability state
    pub async fn request_map_status(&mut self, has_map: bool) -> NetworkResult<()> {
        info!("Announcing map availability: {}", has_map);

        let Some(local_player) = self.local_player.as_mut() else {
            return Ok(());
        };
        local_player.set_has_map(has_map);
        let local_ip = local_player.ip;

        self.update_player_map_status(local_ip, has_map).await;
        self.publish_roster().await?;

        if !self.is_hosting
            && let Some(game) = &self.current_game
            && let Some(info) = self.player_info().await
        {
            let message = LanMessage::map_availability(
                info,
                game.name.clone(),
                game.map_crc.unwrap_or_default(),
                has_map,
            )
            .map_err(NetworkError::invalid_command)?;
            self.send_to_host(&message).await?;
        }

        self.emit_lobby_event(LobbyEvent::PlayerMapStatus(local_ip, has_map))
            .await;
        debug!("Map status sent");

        Ok(())
    }

    /// Request to start the game
    pub async fn request_game_start(&mut self) -> NetworkResult<()> {
        info!("Requesting game start");

        // Check if we're hosting
        if !self.is_hosting {
            return Err(NetworkError::invalid_command(
                "Only host can start the game".to_string(),
            ));
        }

        // Check if all players are ready
        if let Some(game) = self.current_game.as_ref() {
            if !game.all_players_accepted() {
                return Err(NetworkError::invalid_command(
                    "Not all players have accepted".to_string(),
                ));
            }

            if !game.all_players_have_map() {
                return Err(NetworkError::invalid_command(
                    "Not all players have the map".to_string(),
                ));
            }
        }

        // Update state
        self.mark_started();
        self.publish_roster().await?;
        if let Some(info) = self.player_info().await {
            let message = LanMessage::game_start(info);
            self.send_to_remote_players(&message).await?;
        }

        self.set_game_start_timer_internal(None).await;
        info!("Game start initiated");
        Ok(())
    }

    /// Request game start with timer
    pub async fn request_game_start_timer(&mut self, seconds: u32) -> NetworkResult<()> {
        info!("Requesting game start timer: {} seconds", seconds);

        // Check if we're hosting
        if !self.is_hosting {
            return Err(NetworkError::invalid_command(
                "Only host can start countdown".to_string(),
            ));
        }

        if let Some(info) = self.player_info().await {
            let message = LanMessage::game_start_timer(info, seconds);
            self.send_to_remote_players(&message).await?;
        }

        self.set_game_start_timer_internal(Some(seconds)).await;
        debug!("Game start timer set for {} seconds", seconds);
        Ok(())
    }

    /// Reset game start timer
    pub async fn reset_game_start_timer(&mut self) -> NetworkResult<()> {
        info!("Resetting game start timer");

        self.set_game_start_timer_internal(Some(0)).await;

        if self.is_hosting {
            if let Some(info) = self.player_info().await {
                if self.current_game.is_some() {
                    let message = LanMessage::game_start_timer(info, 0);
                    self.send_to_remote_players(&message).await?;
                }
            }
        }

        debug!("Game start timer reset");
        Ok(())
    }

    /// Send a chat message to current participants
    pub async fn request_chat(&self, chat_type: ChatType, message: String) -> NetworkResult<()> {
        if message.trim().is_empty() {
            return Ok(());
        }

        if message.len() > self.config.max_chat_length {
            return Err(NetworkError::invalid_command(format!(
                "Chat message too long: {} > {}",
                message.len(),
                self.config.max_chat_length
            )));
        }

        let game = self.current_game.clone().ok_or_else(|| {
            NetworkError::invalid_command("No active game to send chat".to_string())
        })?;

        let info = self.player_info().await.ok_or_else(|| {
            NetworkError::invalid_command("Local player information unavailable".to_string())
        })?;

        let chat_message =
            LanMessage::chat(info.clone(), game.name.clone(), message.clone(), chat_type)
                .map_err(NetworkError::invalid_command)?;
        for player in game.get_players() {
            if player.ip != info.ip {
                self.send_to(&chat_message, SocketAddr::new(player.ip, player.port))
                    .await?;
            }
        }

        let mut chat_log = ChatMessage::new(info.name.clone(), info.ip, message.clone(), chat_type);
        chat_log.game_context = Some(game.name.clone());
        let _ = self.bridge_tx.send(LanBridgeEvent::ChatEvent(chat_log));

        debug!("Chat message sent: {}", message);
        Ok(())
    }

    /// Notify peers that the local player became inactive/active.
    pub async fn set_inactive(&self, inactive: bool) -> NetworkResult<()> {
        if inactive {
            if let Some(info) = self.player_info().await {
                let message = LanMessage::inactive(info);
                self.send_to_game_participants(&message).await?;
            }
            if let Some(ip) = self.local_player_ip().await {
                self.emit_lobby_event(LobbyEvent::PlayerInactive(ip)).await;
            }
        }
        Ok(())
    }

    /// Request to update game options
    pub async fn request_game_options(
        &mut self,
        options: GameOptions,
        is_public: bool,
        _target_ip: Option<IpAddr>,
    ) -> NetworkResult<()> {
        info!("Requesting game options update");

        // Check if we're hosting
        if !self.is_hosting {
            return Err(NetworkError::invalid_command(
                "Only host can change game options".to_string(),
            ));
        }

        if options
            .to_string()
            .map_err(|e| NetworkError::invalid_command(e.to_string()))?
            .len()
            > super::messages::MAX_OPTIONS_LENGTH
        {
            return Err(NetworkError::invalid_command("LAN game options too long"));
        }
        let announce_after = {
            let game = self
                .current_game
                .as_mut()
                .ok_or_else(|| NetworkError::invalid_command("No active game".to_string()))?;
            let new_map = game.options.map_name != options.map_name
                || game.options.custom_rules.get("map_crc") != options.custom_rules.get("map_crc");
            game.map_crc = options
                .custom_rules
                .get("map_crc")
                .and_then(|value| value.parse().ok());
            game.options = options.clone();
            game.is_public = is_public;

            // Reset all non-host acceptance state when options change
            for slot in &mut game.slots {
                if let Some(player) = slot.player.as_mut() {
                    if !player.is_host() {
                        slot.has_accepted = false;
                        player.set_accepted(false);
                        if new_map {
                            slot.has_map = false;
                            player.set_has_map(false);
                        }
                    }
                }
            }

            Some(game.clone())
        };

        // A map change invalidates every guest's readiness, so every guest
        // needs the complete new state even for a targeted refresh.
        self.publish_roster().await?;

        if self.networking_enabled {
            if let Some(game) = announce_after {
                let announcement = self.build_announcement(&game);
                if let Err(err) = self.discovery.publish_local(announcement).await {
                    warn!("Failed to update discovery announcement: {}", err);
                }
            }
        }

        self.emit_lobby_event(LobbyEvent::GameOptionsUpdated(options))
            .await;
        info!("Game options updated");
        Ok(())
    }

    /// Request to announce current game
    pub async fn request_announce(&self) -> NetworkResult<()> {
        info!("Requesting game announcement");

        if self.is_hosting {
            if let Some(game) = self.current_game_snapshot().await {
                if let Some(info) = self.player_info().await {
                    let announce = LanMessage::game_announce(
                        info,
                        game.game_id,
                        game.name.clone(),
                        matches!(game.state, GameState::Starting | GameState::InProgress),
                        game.options.clone(),
                        game.is_direct_connect,
                        game.player_count,
                        game.max_players,
                        game.is_public,
                        game.has_password,
                        game.version_hash,
                        game.map_crc,
                    )
                    .map_err(NetworkError::invalid_command)?;
                    self.broadcast_message(&announce).await?;
                    if self.networking_enabled {
                        self.discovery.refresh_local(game.game_id).await?;
                    }
                }
            }
        }

        Ok(())
    }

    /// Request name change
    pub async fn request_name_change(&mut self, new_name: String) -> NetworkResult<()> {
        info!("Requesting name change to: {}", new_name);

        let Some(local_player) = self.local_player.as_mut() else {
            return Ok(());
        };
        let old_name = local_player.name.clone();
        local_player.name = new_name.clone();
        let local_ip = local_player.ip;

        if let Some(info) = self.player_info().await {
            let message = LanMessage::name_change(info, old_name.clone(), new_name.clone());
            let _ = self.send_to_game_participants(&message).await;
        }

        self.update_player_name(local_ip, &new_name).await;
        self.emit_lobby_event(LobbyEvent::NameChange(local_ip, new_name.clone()))
            .await;
        info!("Name changed from {} to {}", old_name, new_name);

        Ok(())
    }

    /// Get current lobby state
    pub async fn get_state(&self) -> LobbyState {
        self.state
    }

    /// Get current game
    pub async fn get_current_game(&self) -> Option<LanGameInfo> {
        self.current_game.clone()
    }

    /// Check if we're hosting
    pub async fn is_hosting(&self) -> bool {
        self.is_hosting
    }

    /// Update lobby state
    pub async fn update(&mut self) -> NetworkResult<()> {
        // Check for timed out join requests
        let join_timeout = {
            let mut expired = None;
            if let Some(request) = self.join_request.as_ref() {
                if request.requested_at.elapsed() > Duration::from_secs(10) {
                    let game_name = request.game.name.clone();
                    let target = request.target_ip.or(Some(request.game.host_ip));
                    let target_repr = target
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "unknown".to_string());
                    warn!(
                        "Join request timed out for game: {} (target: {})",
                        game_name, target_repr
                    );
                    expired = Some((game_name, target));
                }
            }
            if expired.is_some() {
                self.join_request = None;
            }
            expired
        };

        if let Some((game_name, target)) = join_timeout {
            let message = if let Some(ip) = target {
                format!("Join request for {} at {} timed out", game_name, ip)
            } else {
                format!("Join request for {} timed out", game_name)
            };

            self.emit_lobby_event(LobbyEvent::Error(message)).await;
        }

        let direct_connect_timeout = {
            let mut expired = None;
            if let Some(state) = self.pending_direct_connect.as_ref() {
                if state.requested_at.elapsed() > Duration::from_secs(10) {
                    let target = state.target_ip;
                    warn!("Direct connect request to {} timed out", target);
                    expired = Some(target);
                }
            }
            if expired.is_some() {
                self.pending_direct_connect = None;
            }
            expired
        };

        if let Some(target) = direct_connect_timeout {
            self.emit_lobby_event(LobbyEvent::Error(format!(
                "Direct connect attempt to {} timed out",
                target
            )))
            .await;
        }

        // Refresh snapshots so a dropped UDP roster cannot leave a guest stuck.
        if self.is_hosting && self.last_roster.elapsed() >= Duration::from_secs(1) {
            self.publish_roster().await?;
        }
        // Update current game if we have one
        if let Some(game) = self.current_game.as_mut() {
            game.update_last_heard();
        }

        Ok(())
    }

    /// Shutdown the lobby
    pub async fn shutdown(&mut self) -> NetworkResult<()> {
        info!("Shutting down LAN lobby");

        self.runtime.is_active.store(false, Ordering::Relaxed);
        self.shutdown_notify.notify_waiters();

        // Wait for all tasks to complete
        for handle in self.tasks.drain(..) {
            handle.abort();
            let _ = handle.await;
        }

        // Close socket
        *self.socket.write().await = None;

        // Clear state
        self.current_game = None;
        self.local_player = None;
        self.is_hosting = false;
        if let Some(game_id) = self.hosted_game_id.take() {
            if self.networking_enabled {
                let _ = self.discovery.retract_local(game_id).await;
            }
        }
        self.state = LobbyState::None;
        self.shutdown_notify = Arc::new(Notify::new());

        info!("LAN lobby shut down successfully");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DiscoveryConfig;
    use crate::connection::ConnectionManager;
    use crate::error::{NetworkError, NetworkResult};
    use crate::lan_api::{LanEventReceiver, LanEventSender, LanMessageType, lan_event_channel};
    use crate::security::SecurityManager;
    use crate::security::encryption::{self, EncryptedPacket};
    use rustls::crypto::ring;
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Arc;
    use tokio::net::UdpSocket;
    use tokio::sync::RwLock;
    use tokio::time::Duration;

    async fn build_lobby(base_port: u16) -> (LanLobby, LanEventReceiver) {
        let (tx, rx) = lan_event_channel();
        let discovery = Arc::new(
            GameDiscovery::new(
                DiscoveryConfig {
                    enable_mdns: false,
                    enable_broadcast: false,
                    broadcast_addr: Ipv4Addr::LOCALHOST,
                    mdns_service: "_test._udp.local".into(),
                    base_port,
                    resend_interval: Duration::from_secs(5),
                    stale_after: Duration::from_secs(30),
                },
                tx.clone(),
            )
            .await
            .unwrap(),
        );

        let mut config = LanConfig::default();
        config.base_port = base_port;
        config.broadcast_addr = Ipv4Addr::LOCALHOST;
        config.enable_broadcast = false;

        let lobby = LanLobby::new_test(config, discovery, tx).await.unwrap();
        (lobby, rx)
    }

    const HOST_ID: u8 = 0;
    const CLIENT_ID: u8 = 1;
    const HOST_NAME: &str = "EncryptedHost";
    const CLIENT_NAME: &str = "EncryptedClient";

    async fn setup_security_pair(
        host_id: u8,
        host_name: &str,
        client_id: u8,
        client_name: &str,
    ) -> NetworkResult<(Arc<SecurityManager>, Arc<SecurityManager>)> {
        let host_security = Arc::new(SecurityManager::new()?);
        let client_security = Arc::new(SecurityManager::new()?);

        let client_token = host_security.generate_auth_token(client_name);
        host_security
            .authenticate_player(
                client_id,
                client_name,
                client_token,
                client_security.identity_public_key().as_bytes().to_vec(),
            )
            .await?;

        let host_token = client_security.generate_auth_token(host_name);
        client_security
            .authenticate_player(
                host_id,
                host_name,
                host_token,
                host_security.identity_public_key().as_bytes().to_vec(),
            )
            .await?;

        let initiate = host_security.initiate_key_exchange(client_id).await?;
        let response = client_security
            .handle_key_exchange_initiate(initiate, host_id)
            .await?;
        let confirm = host_security.handle_key_exchange_response(response).await?;
        client_security.confirm_key_exchange(confirm).await?;

        host_security.secure_session_key(client_id).await?;
        client_security.secure_session_key(host_id).await?;

        Ok((host_security, client_security))
    }

    async fn build_connection_manager(
        security: Arc<SecurityManager>,
        local_id: u8,
    ) -> NetworkResult<Arc<RwLock<ConnectionManager>>> {
        let mut manager = ConnectionManager::new().await?;
        manager.set_security_manager(security);
        manager.configure_local_endpoint(local_id, true, true);
        Ok(Arc::new(RwLock::new(manager)))
    }

    fn discovery_config(base_port: u16) -> DiscoveryConfig {
        DiscoveryConfig {
            enable_mdns: false,
            enable_broadcast: true,
            broadcast_addr: Ipv4Addr::LOCALHOST,
            mdns_service: format!("_encrypted_{}._udp.local", base_port),
            base_port: base_port.checked_add(1).unwrap_or(base_port - 1),
            resend_interval: Duration::from_secs(1),
            stale_after: Duration::from_secs(3),
        }
    }

    fn make_lan_config(name: &str, port: u16) -> LanConfig {
        let mut config = LanConfig::default();
        config.player_name = name.to_string();
        config.login_name = format!("{}_login", name);
        config.host_name = format!("{}_host", name);
        config.base_port = port;
        config.broadcast_addr = Ipv4Addr::LOCALHOST;
        config.enable_broadcast = true;
        config
    }

    async fn build_secure_lobby_instance(
        config: LanConfig,
        discovery_config: DiscoveryConfig,
        security: Arc<SecurityManager>,
        connections: Arc<RwLock<ConnectionManager>>,
    ) -> NetworkResult<(
        LanLobby,
        Arc<GameDiscovery>,
        LanEventSender,
        LanEventReceiver,
    )> {
        let (bridge_tx, bridge_rx) = lan_event_channel();
        let discovery = Arc::new(
            GameDiscovery::with_dependencies(
                discovery_config,
                bridge_tx.clone(),
                Some(security.clone()),
                Some(connections.clone()),
            )
            .await?,
        );
        discovery.init().await?;

        let mut lobby = LanLobby::with_dependencies(
            config,
            discovery.clone(),
            bridge_tx.clone(),
            Some(security),
            Some(connections),
        )
        .await?;
        lobby.set_local_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
        lobby.init().await?;

        Ok((lobby, discovery, bridge_tx, bridge_rx))
    }

    #[tokio::test]
    async fn test_lobby_creation() {
        let (lobby, _rx) = build_lobby(9300).await;
        assert_eq!(lobby.get_state().await, LobbyState::None);
        assert!(!lobby.is_hosting().await);
        assert!(lobby.get_current_game().await.is_none());
    }

    #[tokio::test]
    async fn test_game_creation() {
        let (mut lobby, _rx) = build_lobby(9301).await;
        lobby.set_local_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
        lobby.init().await.unwrap();
        lobby
            .request_create_game("Test Game".into(), false)
            .await
            .unwrap();

        assert_eq!(lobby.get_state().await, LobbyState::GameLobby);
        assert!(lobby.is_hosting().await);
        let game = lobby.get_current_game().await.unwrap();
        assert_eq!(game.name, "Test Game");
        assert_eq!(game.player_count, 1);

        lobby.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_lobby_state_transitions() {
        let (mut lobby, _rx) = build_lobby(9302).await;
        lobby.set_local_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;

        assert_eq!(lobby.get_state().await, LobbyState::None);
        lobby.init().await.unwrap();
        assert_eq!(lobby.get_state().await, LobbyState::MainLobby);

        lobby
            .request_create_game("Test".into(), false)
            .await
            .unwrap();
        assert_eq!(lobby.get_state().await, LobbyState::GameLobby);

        lobby.request_leave().await.unwrap();
        assert_eq!(lobby.get_state().await, LobbyState::MainLobby);

        lobby.request_lobby_leave(false).await.unwrap();
        assert_eq!(lobby.get_state().await, LobbyState::None);

        lobby.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_game_start_validation() {
        let (mut lobby, _rx) = build_lobby(9303).await;
        lobby.set_local_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;

        lobby.init().await.unwrap();
        assert!(lobby.request_game_start().await.is_err());

        lobby
            .request_create_game("Test".into(), false)
            .await
            .unwrap();
        assert!(lobby.request_game_start().await.is_ok());
        assert_eq!(lobby.get_state().await, LobbyState::Starting);

        lobby.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn lobby_encrypts_outbound_payload_with_session_key() -> NetworkResult<()> {
        let _ = ring::default_provider().install_default();

        let capture_socket = UdpSocket::bind("127.0.0.1:0").await?;
        let capture_addr = capture_socket.local_addr()?;

        let (host_security, client_security) =
            setup_security_pair(HOST_ID, HOST_NAME, CLIENT_ID, CLIENT_NAME).await?;
        let host_connections = build_connection_manager(host_security.clone(), HOST_ID).await?;

        {
            let guard = host_connections.read().await;
            guard.register_test_peer(CLIENT_ID, capture_addr).await;
        }

        let host_port = std::net::UdpSocket::bind("127.0.0.1:0")
            .expect("ephemeral port")
            .local_addr()
            .unwrap()
            .port();
        let lan_config = make_lan_config(HOST_NAME, host_port);
        let discovery_config = discovery_config(lan_config.base_port);

        let (mut lobby, discovery, _bridge_tx, _bridge_rx) = build_secure_lobby_instance(
            lan_config,
            discovery_config,
            host_security.clone(),
            host_connections.clone(),
        )
        .await?;

        let lobby_endpoint = lobby.local_endpoint.expect("lobby local endpoint");

        let player_info = PlayerInfo::new(
            HOST_NAME.to_string(),
            lobby_endpoint.ip(),
            lobby_endpoint.port(),
        );
        let message = LanMessage::request_locations(player_info);
        let plaintext = message.to_bytes().expect("serialize message");

        lobby.send_to(&message, capture_addr).await?;

        let mut buffer = vec![0u8; 2048];
        let (len, sender) = tokio::time::timeout(
            Duration::from_secs(1),
            capture_socket.recv_from(&mut buffer),
        )
        .await
        .expect("datagram timeout")?;
        assert_eq!(sender, lobby_endpoint);

        let envelope = encryption::decode_envelope(&buffer[..len])?;
        let packet = match envelope {
            encryption::Envelope::Encrypted {
                key_id,
                nonce,
                payload,
            } => {
                assert_eq!(key_id, 0, "session keys should map to key id 0");
                EncryptedPacket {
                    key_id,
                    nonce,
                    payload: payload.to_vec(),
                }
            }
            encryption::Envelope::Plain(_) => {
                panic!("expected encrypted envelope, got plain payload")
            }
        };

        let session_key = client_security.secure_session_key(HOST_ID).await?;
        let decrypted = client_security
            .encryption_provider()
            .decrypt_with_session(&packet, &session_key)
            .await?;
        assert_eq!(decrypted, plaintext);

        lobby.shutdown().await?;
        discovery.shutdown().await?;
        {
            let mut guard = host_connections.write().await;
            guard.shutdown_all().await?;
        }

        Ok(())
    }

    #[tokio::test]
    async fn lobby_decrypts_inbound_payload_with_session_key() -> NetworkResult<()> {
        let _ = ring::default_provider().install_default();

        let (host_security, client_security) =
            setup_security_pair(HOST_ID, HOST_NAME, CLIENT_ID, CLIENT_NAME).await?;
        let host_connections = build_connection_manager(host_security.clone(), HOST_ID).await?;

        let client_socket = UdpSocket::bind("127.0.0.1:0").await?;
        let client_addr = client_socket.local_addr()?;

        {
            let guard = host_connections.read().await;
            guard.register_test_peer(CLIENT_ID, client_addr).await;
        }

        let host_port = std::net::UdpSocket::bind("127.0.0.1:0")
            .expect("ephemeral port")
            .local_addr()
            .unwrap()
            .port();
        let lan_config = make_lan_config(HOST_NAME, host_port);
        let discovery_config = discovery_config(lan_config.base_port);

        let (mut lobby, discovery, _bridge_tx, mut bridge_rx) = build_secure_lobby_instance(
            lan_config,
            discovery_config,
            host_security.clone(),
            host_connections.clone(),
        )
        .await?;

        let lobby_addr = lobby.local_endpoint.expect("lobby endpoint");

        let player_info = PlayerInfo::new(
            CLIENT_NAME.to_string(),
            client_addr.ip(),
            client_addr.port(),
        );
        let message = LanMessage::request_locations(player_info);
        let plaintext = message
            .to_bytes()
            .map_err(|err| NetworkError::generic(format!("serialize LAN message: {}", err)))?;

        let session_key = client_security.secure_session_key(HOST_ID).await?;
        let packet = client_security
            .encryption_provider()
            .encrypt(&plaintext, Some(session_key))
            .await?;
        let payload = encryption::encode_encrypted_envelope(&packet);

        client_socket.send_to(&payload, lobby_addr).await?;

        let (received_message, sender) = tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                match bridge_rx.recv().await {
                    Some(LanBridgeEvent::NetworkMessage(message, sender)) => {
                        break (message, sender);
                    }
                    Some(_) => continue,
                    None => panic!("LAN bridge closed before message received"),
                }
            }
        })
        .await
        .map_err(|_| NetworkError::generic("timed out waiting for inbound message".to_string()))?;

        assert_eq!(sender, client_addr);
        assert!(matches!(
            received_message.message_type,
            LanMessageType::RequestLocations
        ));

        lobby.shutdown().await?;
        discovery.shutdown().await?;
        {
            let mut guard = host_connections.write().await;
            guard.shutdown_all().await?;
        }

        Ok(())
    }

    #[tokio::test]
    async fn test_game_start_timer() {
        let (mut lobby, mut rx) = build_lobby(9304).await;
        lobby.set_local_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;

        lobby.init().await.unwrap();
        lobby
            .request_create_game("Test".into(), false)
            .await
            .unwrap();
        lobby.request_game_start_timer(1).await.unwrap();

        tokio::time::sleep(Duration::from_millis(1100)).await;

        let mut saw_timer = false;
        let mut saw_start = false;
        while let Ok(message) = rx.try_recv() {
            if let LanBridgeEvent::LobbyEvent(event) = message {
                match event {
                    LobbyEvent::GameStartTimer(_) => saw_timer = true,
                    LobbyEvent::GameStarting => saw_start = true,
                    _ => {}
                }
            }
        }

        assert!(saw_timer);
        assert!(saw_start);

        lobby.shutdown().await.unwrap();
    }
}
