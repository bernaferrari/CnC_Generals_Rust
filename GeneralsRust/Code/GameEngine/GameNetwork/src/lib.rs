#![allow(clippy::all)]
#![allow(clippy::pedantic)]
#![allow(clippy::nursery)]
#![allow(clippy::cargo)]
#![allow(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
#![allow(unused_mut)]
#![allow(unused_assignments)]
#![allow(deprecated)]
#![allow(nonstandard_style)]
#![allow(mismatched_lifetime_syntaxes)]
#![allow(unexpected_cfgs)]
#![allow(private_interfaces)]
#![allow(missing_docs)]
#![allow(unused_parens)]
#![allow(unreachable_patterns)]
#![allow(rust_2018_idioms)]

//! # GameNetwork - Modern Networking for Command & Conquer Generals Zero Hour
//!
//! This module provides a complete, modern networking system for multiplayer gaming,
//! replacing the legacy GameSpy-based networking with secure, high-performance
//! async Rust implementations.
//!
//! ## Features
//!
//! - **Async Transport Layer**: Built on tokio for high-performance async networking
//! - **Multi-Protocol Support**: TCP, UDP, WebSocket, and QUIC protocols
//! - **Secure Communication**: End-to-end encryption and authentication
//! - **Deterministic Networking**: Frame-based synchronization for RTS gameplay
//! - **Modern Matchmaking**: Replace GameSpy with cloud-based services
//! - **File Transfer**: Async map and mod distribution with resume support
//! - **Anti-Cheat**: Command validation and cheat detection
//! - **Cross-Platform**: Support for modern gaming platforms
//!
//! ## Architecture
//!
//! The networking system is built around several core components:
//!
//! - [`Transport`]: Low-level packet transport layer
//! - [`Connection`]: Per-player connection management
//! - [`NetCommand`]: Game command serialization and validation  
//! - [`FrameData`]: Deterministic frame synchronization
//! - [`FileTransfer`]: Async file distribution system
//! - [`Matchmaking`]: Modern lobby and matchmaking services

#![allow(missing_docs)]
#![allow(unused_parens)]
#![allow(unreachable_patterns)]
#![allow(rust_2018_idioms)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc
)]

use async_trait::async_trait;
use game_engine::common::system::compression::{
    CompressionLevel, compress_data, get_preferred_compression,
};
use game_engine::get_game_state;
use parking_lot::{Mutex, RwLock as ParkingRwLock};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::fs;
use tokio::sync::{Mutex as AsyncMutex, OnceCell, RwLock, broadcast, watch};
use tokio::task::JoinHandle;
use tracing::{debug, error, info, trace, warn};
use uuid::Uuid;

use crate::commands::{CommandPayload, FrameInfoData, ProgressType};
use crate::connection::{
    ConnectionManager as ConnManager,
    disconnect_voting::{
        DisconnectReason, DisconnectVotingCoordinator, VoteDecision, VoteEvent, VoteEvidence,
    },
};
use crate::error::{NetworkError as NetError, NetworkResult as NetResult};
use crate::frame_data::{
    FrameData as SyncFrameData, FrameDataManager as FrameManager, FrameExecutor,
};
use crate::nat::{NatBinding as NatBind, NatConfig as NatCfg, NatService as NatSvc};
use crate::observability::telemetry;
use crate::security::SecurityManager as SecManager;
use crate::security::firewall::{FirewallConfig as FwConfig, FirewallHelper as FwHelper};
use crate::transport_unified::UnifiedTransport as NetTransport;
use crate::utils::NetworkUtils;

// Public modules
pub mod bridge; // Network bridge connecting transport to GameLogic
pub mod command_types;
pub mod commands;
pub mod connection;
pub mod connection_state; // Connection state machine matching C++ NetLocalStatus lifecycle
pub mod desync_manager;
pub mod download_manager;
pub mod error;
pub mod file_transfer;
pub mod firewall_helper;
pub mod frame_data;
pub mod frame_manager; // Frame synchronization and runahead tracking
pub mod frame_resend; // Frame resend request handling for missing frame recovery
pub mod game_info; // Game setup state information (slots, settings, serialization)
pub mod game_message_parser;
pub mod gamespy;
pub mod gui_util;
pub mod integration; // Game logic integration layer
pub mod ip_enumeration;
pub mod keep_alive; // Keep-alive system for NAT mapping and connection health
pub mod lan_api;
pub mod matchmaking;
pub(crate) mod map_paths;
pub mod nat;
pub mod nat_traversal;
pub mod net_command_list;
pub mod net_command_messages;
pub mod net_command_msg;
pub mod net_command_ref;
pub mod net_command_wrapper_list;
pub mod net_message_stream;
pub mod net_packet;
pub mod network; // C++-style Network singleton wrapper
pub mod network_defs; // Network definitions and constants
pub mod network_metrics; // Network metrics and monitoring
pub mod network_util;
pub mod observability;
pub mod rank_point_value;
pub mod security;
pub mod sync;
pub mod time;
pub mod transport;
pub mod transport_udp; // Raw UDP transport matching C++ exactly
pub mod transport_unified; // Unified transport supporting both UDP and QUIC
pub mod udp; // Legacy UDP wrapper compatibility
pub mod utils;
pub mod wol_browser; // Deterministic lockstep game synchronization

// Re-exports
pub mod game_spy_thread;
pub mod gamespy_thread;
pub mod lan_player;
pub mod network_interface;
pub mod networkutil;
pub use command_types::NetCommandType as NetCommandTypeI32;
pub use commands::{NetCommand, NetCommandType};
pub use connection::{
    ChatEvent, Connection, ConnectionManager, FileAnnouncementEvent, FileAnnouncementState,
    FileProgressEvent, FileProgressState, FileProgressStatus, ManagedTransfer, TimeoutEvent,
};
pub use connection_state::{
    ConnectionInfo, ConnectionState, ConnectionStateMachine, ConnectionStatistics, StateTransition,
};
pub use desync_manager::{DesyncInfo, DesyncManager, DesyncMetrics};
pub use download_manager::{
    DOWNLOADEVENT_COULDNOTCONNECT, DOWNLOADEVENT_DISCONNECTERROR,
    DOWNLOADEVENT_LOCALFILEOPENFAILED, DOWNLOADEVENT_LOGINFAILED, DOWNLOADEVENT_NOSUCHFILE,
    DOWNLOADEVENT_NOSUCHSERVER, DOWNLOADEVENT_TCPERROR, DOWNLOADSTATUS_CONNECTING,
    DOWNLOADSTATUS_DISCONNECTING, DOWNLOADSTATUS_DONE, DOWNLOADSTATUS_DOWNLOADING,
    DOWNLOADSTATUS_FINDINGFILE, DOWNLOADSTATUS_FINISHING, DOWNLOADSTATUS_GO,
    DOWNLOADSTATUS_LOGGINGIN, DOWNLOADSTATUS_NONE, DOWNLOADSTATUS_QUERYINGRESUME, DownloadEvent,
    DownloadManager, DownloadProgress, NetworkServices, QueuedDownload,
};
pub use error::{NetworkError, NetworkResult};
pub use file_transfer::FileMetadata;
pub use file_transfer::{
    TransferType,
    bandwidth::{BandwidthManager, BandwidthThrottle},
};
pub use frame_data::{FrameData, FrameDataManager};
pub use frame_manager::{
    FRAME_DATA_LENGTH, FRAMES_TO_KEEP, FrameData as SyncFrame,
    FrameDataManager as SyncFrameManager, FrameManagerStats, MAX_FRAMES_AHEAD, MIN_RUNAHEAD,
};
pub use frame_resend::{
    FrameResendCommand, FrameResendManager, FrameResendRequest, SerializableFrameResendRequest,
};
pub use game_info::{
    FirewallBehaviorType, GameInfo, GameInfoSnapshot, GameSlot, GameSlotSnapshot, Money,
    PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_OBSERVER, PLAYERTEMPLATE_RANDOM, SkirmishGameInfo,
    SlotState, game_info_to_ascii_string, parse_ascii_string_to_game_info,
};
pub use gamespy::{GameSpyCommand, GameSpyEvent, GameSpyInterface, GameSpyStatus};
pub use keep_alive::{
    IDLE_TIMEOUT_SECS, KEEP_ALIVE_INTERVAL_SECS, KeepAliveConfig, KeepAliveManager,
    KeepAliveMetrics, KeepAliveState,
};
pub use lan_api::{DiscoveryConfig, GameDiscovery, LanApi, LanConfig, LanEvent, LanResult};
pub use matchmaking::lobby::Lobby;
pub use matchmaking::{GameMode, LobbyFilter, MatchmakingService};
pub use nat::{
    NatBinding, NatConfig, NatService, PortMapping, StunClient, StunConfig, StunNatType,
    UPnPClient, UPnPConfig, UPnPGateway,
};
pub use nat_traversal::{NatBehavior, NatTraversalManager, NatType, PortAllocationPattern};
pub use rank_point_value::{
    MAX_RANKS, RANK_BRIGADIER_GENERAL, RANK_CAPTAIN, RANK_COLONEL, RANK_COMMANDER_IN_CHIEF,
    RANK_CORPORAL, RANK_GENERAL, RANK_LIEUTENANT, RANK_MAJOR, RANK_PRIVATE, RANK_SERGEANT,
    RankPoints, calculate_rank, get_favorite_side, get_rank_point_values,
};
// PacketType removed - C++ has no transport-layer packet type
// All command differentiation happens at application layer via NetCommandType
pub use net_packet::{NetPacket, NetPacketHeader, PacketPayload};
pub use security::SecurityManager;
pub use security::firewall::{FirewallConfig, FirewallHelper};
pub use time::{NetworkClock, NetworkInstant};
pub use transport::{Transport, TransportMessage, TransportMetrics, TransportProtocol};
pub use transport_udp::{
    GENERALS_MAGIC_NUMBER, MAX_PACKET_SIZE, Transport as UdpTransport,
    TransportConfig as UdpConfig, calculate_crc32, xor_decrypt, xor_encrypt,
};
pub use wol_browser::{WolBrowser, WolBrowserCommand, WolBrowserEvent};

/// Network configuration constants
pub mod config {
    /// Maximum player index (0-based, matches C++ MAX_PLAYER)
    /// C++ defines MAX_PLAYER = 7 (0-7 inclusive)
    pub const MAX_PLAYER_INDEX: u8 = 7;

    /// Maximum number of player slots (matches C++ MAX_SLOTS = MAX_PLAYER + 1)
    /// C++ defines MAX_SLOTS = 8 (total slots 0-7)
    pub const MAX_SLOTS: usize = 8;

    /// Maximum number of players supported in a game (alias for MAX_SLOTS)
    pub const MAX_PLAYERS: u8 = 8;

    /// Maximum number of commands per frame
    pub const MAX_COMMANDS_PER_FRAME: usize = 256;

    /// Maximum packet size (accounting for UDP + IP headers)
    pub const MAX_PACKET_SIZE: usize = 476;

    /// Base port number for game networking
    pub const BASE_PORT: u16 = 8088;

    /// Magic number for identifying game packets
    pub const GENERALS_MAGIC: u16 = 0xF00D;

    /// Default timeout for network operations
    pub const DEFAULT_TIMEOUT_MS: u64 = 5000;

    /// Keep-alive interval in milliseconds
    /// MUST match C++ NAT.cpp: 15000ms (15 seconds)
    pub const KEEPALIVE_INTERVAL_MS: u64 = 15000;

    // Frame synchronization constants (matching C++ NetworkDefs.h)

    /// Maximum frames ahead that can be buffered for commands
    /// This determines how far in the future players can send commands
    /// MUST match C++ NetworkUtil.cpp: Int MAX_FRAMES_AHEAD = 128;
    pub const MAX_FRAMES_AHEAD: u32 = 128;

    /// Minimum run-ahead frames to maintain between command submission and execution
    /// Must match C++ NetworkUtil.cpp: Int MIN_RUNAHEAD = 10;
    pub const MIN_RUNAHEAD: u32 = 10;

    /// Frame data buffer length (circular buffer size)
    /// CRITICAL: C++ comment explains: "needs to be MAX_FRAMES_AHEAD+1 because a player can send
    /// commands one beyond twice max runahead"
    /// Must match C++ NetworkUtil.cpp: Int FRAME_DATA_LENGTH = (128+1)*2 = 258
    pub const FRAME_DATA_LENGTH: usize = (MAX_FRAMES_AHEAD as usize + 1) * 2;

    /// Number of frames to keep in history for debugging and rollback
    /// MUST match C++ NetworkUtil.cpp: Int FRAMES_TO_KEEP = (128/2) + 1 = 65;
    pub const FRAMES_TO_KEEP: u32 = 65;

    /// Default target frames per second for game logic
    pub const TARGET_FPS: u32 = 30;

    /// Frame timeout in milliseconds (how long to wait for all player commands)
    pub const FRAME_TIMEOUT_MS: u64 = 5000;

    // Frame metrics tracking

    /// Number of FPS history samples to maintain for averaging
    pub const FPS_HISTORY_LENGTH: usize = 30;

    /// Number of latency history samples to maintain for averaging
    pub const LATENCY_HISTORY_LENGTH: usize = 200;

    /// Number of cushion history samples to track minimum cushion
    pub const CUSHION_HISTORY_LENGTH: usize = 10;

    /// Interval between run-ahead metrics calculations (milliseconds)
    pub const RUNAHEAD_METRICS_INTERVAL_MS: u64 = 5000;

    /// Percentage of slack to add to calculated run-ahead value
    pub const RUNAHEAD_SLACK_PERCENT: u32 = 20;

    /// Disconnect timeout in milliseconds (network stall before disconnect dialog)
    pub const DISCONNECT_TIMEOUT_MS: u64 = 5000;

    /// Player timeout in milliseconds (time without keep-alive before considered disconnected)
    pub const PLAYER_TIMEOUT_MS: u64 = 60000;
}

/// Network interface providing the main entry point for all networking operations
pub struct NetworkInterface {
    transport: Arc<NetTransport>,
    connection_manager: Arc<RwLock<ConnManager>>,
    frame_manager: Arc<RwLock<FrameManager>>,
    local_ip: AtomicU32,
    local_port: AtomicU16,
    local_player_id: u8,
    local_connected: std::sync::atomic::AtomicBool,
    frame_sync: FrameSyncHandle,
    metrics_cache: Mutex<Option<MetricsSnapshot>>,
    nat: NatSvc,
    config: NetworkConfig,
    nat_monitor: Mutex<Option<JoinHandle<()>>>,
    security_manager: Option<Arc<SecManager>>,
    firewall: Option<Arc<FwHelper>>,
    disconnect_voting: Arc<AsyncMutex<DisconnectVotingCoordinator>>,
    /// THREAD: see `connection::CommandProcessorState` - the same bundle is shared
    /// with the connection manager's routing task, which executes incoming commands.
    command_state: Arc<AsyncMutex<connection::CommandProcessorState>>,
    load_progress_watch: watch::Sender<HashMap<u8, u8>>,
    file_announcement_tx: broadcast::Sender<FileAnnouncementEvent>,
    file_progress_tx: broadcast::Sender<connection::FileProgressEvent>,
    chat_tx: broadcast::Sender<connection::ChatEvent>,
    timeout_tx: broadcast::Sender<connection::TimeoutEvent>,
    command_tx: broadcast::Sender<ExecutedFrame>,
    frame_listeners: Arc<ParkingRwLock<HashMap<usize, FrameListener>>>,
    frame_listener_counter: AtomicUsize,
    executed_frames: Arc<Mutex<VecDeque<ExecutedFrame>>>,
    load_progress: Mutex<Option<u8>>,
    /// Per-frame lockstep CRCs keyed by `(frame -> (player_id -> crc))`
    /// (C++ GameLogic.cpp:2531-2581 `m_cachedCRCs`).
    cached_frame_crcs: Mutex<HashMap<u32, HashMap<u8, u32>>>,
}

/// Configuration for the network interface
#[derive(Debug, Clone)]
pub struct NetworkConfig {
    /// Local player ID
    pub player_id: u8,
    /// Maximum frames to keep in history
    pub max_frames_ahead: u32,
    /// Minimum run-ahead frames
    pub min_runahead: u32,
    /// Maximum run-ahead frames
    pub max_run_ahead: u32,
    /// Target frame rate for deterministic lockstep
    pub target_frame_rate: u32,
    /// Enable packet compression
    pub enable_compression: bool,
    /// Enable encryption
    pub enable_encryption: bool,
    /// Debug mode for development
    pub debug_mode: bool,
    /// In-game transport. C++ uses UDP XOR/CRC; QUIC remains optional.
    pub protocol: TransportProtocol,
    /// NAT traversal settings
    pub nat: NatCfg,
    /// Firewall/UPnP configuration
    pub firewall: FwConfig,
}

#[derive(Clone, Copy)]
struct MetricsSnapshot {
    metrics: TransportMetrics,
    timestamp: NetworkInstant,
}

type FrameSyncHandle = Arc<Mutex<FrameSyncState>>;
pub type FrameListener = Arc<dyn Fn(&ExecutedFrame) + Send + Sync + 'static>;
pub type FrameListenerId = usize;

/// Description of a remote player discovered through lobby/user list parsing.
#[derive(Debug, Clone)]
pub struct PlayerEndpoint {
    /// Remote player identifier (0-7).
    pub player_id: u8,
    /// Network address for the remote player.
    pub address: SocketAddr,
    /// Optional human friendly display name.
    pub display_name: Option<String>,
    /// Preferred transport protocol.
    pub protocol: TransportProtocol,
}

impl PlayerEndpoint {
    /// Create a UDP endpoint with no display name.
    pub fn new(player_id: u8, address: SocketAddr) -> Self {
        Self {
            player_id,
            address,
            display_name: None,
            protocol: TransportProtocol::Udp,
        }
    }
}

/// Snapshot of the frame synchronization state exposed via [`NetworkStats`].
#[derive(Debug, Clone, Copy)]
pub struct FrameSyncSnapshot {
    pub game_frame: u32,
    pub execution_frame: u32,
    pub run_ahead: u32,
    pub min_run_ahead: u32,
    pub max_run_ahead: u32,
    pub frame_rate: u32,
    pub average_cushion_frames: f32,
    pub frames_ahead: u32,
    pub pending_frames: usize,
    pub saw_crc_mismatch: bool,
    pub pings_sent: i32,
    pub pings_received: i32,
}

/// Payload describing all commands executed for a given frame.
#[derive(Debug, Clone)]
pub struct ExecutedFrame {
    pub frame_number: u32,
    pub commands: Vec<NetCommand>,
}

#[derive(Debug)]
struct RollingAverage {
    window: VecDeque<f32>,
    max_len: usize,
    sum: f32,
}

impl RollingAverage {
    fn new(max_len: usize) -> Self {
        Self {
            window: VecDeque::with_capacity(max_len.max(1)),
            max_len: max_len.max(1),
            sum: 0.0,
        }
    }

    fn reset(&mut self) {
        self.window.clear();
        self.sum = 0.0;
    }

    fn push(&mut self, value: f32) {
        if self.window.len() == self.max_len {
            if let Some(old) = self.window.pop_front() {
                self.sum -= old;
            }
        }
        self.window.push_back(value);
        self.sum += value;
    }

    fn average(&self) -> f32 {
        if self.window.is_empty() {
            0.0
        } else {
            self.sum / self.window.len() as f32
        }
    }
}

#[derive(Debug)]
struct FrameSyncState {
    enabled: bool,
    frame_rate: u32,
    run_ahead: u32,
    min_run_ahead: u32,
    max_run_ahead: u32,
    game_frame: u32,
    execution_frame: u32,
    last_scheduled_frame: u32,
    last_tick: NetworkInstant,
    target_frame_duration: Duration,
    cushion: RollingAverage,
    pings_sent: i32,
    pings_received: i32,
    saw_crc_mismatch: bool,
    min_cushion_since_last: Option<f32>,
}

impl FrameSyncState {
    fn new(frame_rate: u32, min_run_ahead: u32, max_run_ahead: u32) -> Self {
        let frame_rate = frame_rate.max(1);
        let min_run_ahead = min_run_ahead.max(1);
        let max_run_ahead = max_run_ahead.max(min_run_ahead);
        let run_ahead = min_run_ahead;
        let target_frame_duration = Duration::from_secs_f64(1.0 / frame_rate as f64);

        Self {
            enabled: true,
            frame_rate,
            run_ahead,
            min_run_ahead,
            max_run_ahead,
            game_frame: 0,
            execution_frame: 0,
            last_scheduled_frame: 0,
            last_tick: NetworkInstant::now(),
            target_frame_duration,
            cushion: RollingAverage::new(120),
            pings_sent: 0,
            pings_received: 0,
            saw_crc_mismatch: false,
            min_cushion_since_last: None,
        }
    }

    fn set_bounds(&mut self, min_run_ahead: u32, max_run_ahead: u32) {
        let min = min_run_ahead.max(1);
        let max = max_run_ahead.max(min);
        self.min_run_ahead = min;
        self.max_run_ahead = max;
        self.run_ahead = self.run_ahead.clamp(min, max);
    }

    /// C++ Network.cpp:620-633, 736-778 & GlobalData.cpp:914:
    /// `runAheadPercentage = m_runAhead * m_networkRunAheadSlack / 100` (10%);
    /// when minimum packet-arrival cushion falls below it, `frameDelay += frameDelay / 10`.
    fn effective_frame_duration(&self) -> Duration {
        const NETWORK_RUN_AHEAD_SLACK_PERCENT: f32 = 10.0;
        let run_ahead_percentage =
            (self.run_ahead as f32 * NETWORK_RUN_AHEAD_SLACK_PERCENT) / 100.0;
        let Some(cushion) = self.min_cushion_since_last else {
            return self.target_frame_duration;
        };
        if !cushion.is_nan() && cushion < run_ahead_percentage {
            self.target_frame_duration + self.target_frame_duration / 10
        } else {
            self.target_frame_duration
        }
    }

    fn time_for_new_frame(&self, now: NetworkInstant) -> bool {
        self.enabled && now.duration_since(self.last_tick) >= self.effective_frame_duration()
    }

    fn advance_frames(&mut self, now: NetworkInstant) -> Vec<u32> {
        if !self.enabled {
            return Vec::new();
        }

        let step = self.effective_frame_duration();
        let mut advanced = Vec::new();
        while now.duration_since(self.last_tick) >= step {
            self.last_tick += step;
            self.game_frame = self.game_frame.wrapping_add(1);
            advanced.push(self.game_frame);
        }
        advanced
    }

    fn record_execution(&mut self, frame: u32, checksum_ok: bool) {
        self.execution_frame = frame;
        if !checksum_ok {
            self.saw_crc_mismatch = true;
        }
    }

    fn record_cushion(&mut self, cushion: f32) -> Option<u32> {
        self.cushion.push(cushion);
        self.min_cushion_since_last = Some(
            self.min_cushion_since_last
                .map(|current| current.min(cushion))
                .unwrap_or(cushion),
        );
        // C++ Network.cpp: run_ahead is a synchronized lockstep constant across
        // all peers and must only change when a synchronized NetCommandType::RunAhead
        // executes on every peer — never unilaterally from local cushion samples.
        None
    }

    fn adjust_run_ahead(&mut self) -> Option<u32> {
        let average = self.cushion.average();
        if average.is_nan() {
            return None;
        }

        let low_threshold = (self.run_ahead as f32 * 0.25).max(0.5);
        let high_threshold = (self.run_ahead as f32 * 0.75).max(1.0);

        if average < low_threshold && self.run_ahead < self.max_run_ahead {
            self.run_ahead += 1;
            Some(self.run_ahead)
        } else if average > high_threshold && self.run_ahead > self.min_run_ahead {
            self.run_ahead -= 1;
            Some(self.run_ahead)
        } else {
            None
        }
    }

    fn snapshot(&self, pending_frames: usize) -> FrameSyncSnapshot {
        let frames_ahead = self.game_frame.saturating_sub(self.execution_frame);
        FrameSyncSnapshot {
            game_frame: self.game_frame,
            execution_frame: self.execution_frame,
            run_ahead: self.run_ahead,
            min_run_ahead: self.min_run_ahead,
            max_run_ahead: self.max_run_ahead,
            frame_rate: self.frame_rate,
            average_cushion_frames: self.cushion.average(),
            frames_ahead,
            pending_frames,
            saw_crc_mismatch: self.saw_crc_mismatch,
            pings_sent: self.pings_sent,
            pings_received: self.pings_received,
        }
    }

    fn take_min_cushion(&mut self) -> f32 {
        self.min_cushion_since_last
            .take()
            .unwrap_or_else(|| self.cushion.average())
    }

    fn reset(&mut self) {
        self.enabled = true;
        self.game_frame = 0;
        self.execution_frame = 0;
        self.last_tick = NetworkInstant::now();
        self.cushion.reset();
        self.pings_sent = 0;
        self.pings_received = 0;
        self.saw_crc_mismatch = false;
        self.min_cushion_since_last = None;
    }
}

struct FrameExecutionTap {
    sync: FrameSyncHandle,
    command_tx: broadcast::Sender<ExecutedFrame>,
    listeners: Arc<ParkingRwLock<HashMap<usize, FrameListener>>>,
    executed_frames: Arc<Mutex<VecDeque<ExecutedFrame>>>,
}

impl FrameExecutionTap {
    fn new(
        sync: FrameSyncHandle,
        command_tx: broadcast::Sender<ExecutedFrame>,
        listeners: Arc<ParkingRwLock<HashMap<usize, FrameListener>>>,
        executed_frames: Arc<Mutex<VecDeque<ExecutedFrame>>>,
    ) -> Self {
        Self {
            sync,
            command_tx,
            listeners,
            executed_frames,
        }
    }
}

#[async_trait]
impl FrameExecutor for FrameExecutionTap {
    async fn execute_frame(&self, frame_data: &SyncFrameData) -> NetResult<()> {
        let commands = frame_data.get_all_commands_ordered();
        let executed = ExecutedFrame {
            frame_number: frame_data.frame_number,
            commands,
        };

        let _ = self.command_tx.send(executed.clone());

        {
            let listeners = self.listeners.read();
            for listener in listeners.values() {
                listener(&executed);
            }
        }

        {
            let mut queue = self.executed_frames.lock();
            if queue.len() >= 512 {
                queue.pop_front();
            }
            queue.push_back(executed);
        }

        let checksum_ok = frame_data.validate_checksum();
        let (run_ahead_change, run_ahead_value, average_cushion, frames_ahead_value, min_cushion) = {
            let mut guard = self.sync.lock();
            let frames_ahead = guard.game_frame.saturating_sub(frame_data.frame_number);
            let cushion = guard.run_ahead as f32 - frames_ahead as f32;
            let run_ahead_change = guard.record_cushion(cushion);
            guard.record_execution(frame_data.frame_number, checksum_ok);
            (
                run_ahead_change,
                guard.run_ahead,
                guard.cushion.average(),
                frames_ahead,
                guard.min_cushion_since_last.unwrap_or(cushion),
            )
        };

        if !checksum_ok {
            warn!(
                "Frame {} failed checksum validation during execution",
                frame_data.frame_number
            );
        }

        let telemetry_handle = telemetry();

        if let Some(ref telemetry) = telemetry_handle {
            telemetry.record_frame_processed(Duration::default());
            if average_cushion.is_finite() {
                telemetry.set_packet_cushion(average_cushion);
            }
            if min_cushion.is_finite() {
                telemetry.set_min_packet_cushion(min_cushion);
            }
            telemetry.set_frames_ahead(frames_ahead_value);
        }

        if let Some(new_run_ahead) = run_ahead_change {
            info!(
                run_ahead = new_run_ahead,
                "Adjusted run-ahead based on cushion analysis"
            );
            if let Some(ref telemetry) = telemetry_handle {
                telemetry.set_run_ahead(new_run_ahead);
            }
        } else if let Some(ref telemetry) = telemetry_handle {
            telemetry.set_run_ahead(run_ahead_value);
        }

        Ok(())
    }

    async fn handle_frame_error(&self, frame_number: u32, error: NetworkError) {
        warn!("Error executing frame {}: {}", frame_number, error);
        let mut guard = self.sync.lock();
        guard.saw_crc_mismatch = true;
        guard.execution_frame = frame_number;
    }
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            player_id: 0,
            max_frames_ahead: 10,
            min_runahead: 2,
            max_run_ahead: 5,
            target_frame_rate: 30,
            enable_compression: true,
            enable_encryption: true,
            debug_mode: false,
            protocol: TransportProtocol::Udp,
            nat: NatCfg::default(),
            firewall: FwConfig::default(),
        }
    }
}

impl NetworkInterface {
    async fn sync_expected_players(&self) -> NetResult<()> {
        let manager = self.connection_manager.read().await;
        let mut players = manager.player_ids().await;
        drop(manager);

        if !players.contains(&self.local_player_id) {
            players.push(self.local_player_id);
        }
        players.sort_unstable();

        {
            let frame_manager = self.frame_manager.read().await;
            frame_manager.set_expected_players(players.clone()).await;
        }

        let active_players: HashSet<u8> = players.iter().copied().collect();
        {
            let coordinator = self.disconnect_voting.lock().await;
            coordinator.update_players(active_players).await;
        }
        Ok(())
    }

    fn spawn_nat_monitor(&self) {
        let mut guard = self.nat_monitor.lock();
        if guard.is_some() {
            return;
        }

        let mut updates = self.nat.subscribe();
        let connections = Arc::clone(&self.connection_manager);
        let firewall = self.firewall.clone();
        let internal_port = self.local_port.load(Ordering::SeqCst);

        let handle = tokio::spawn(async move {
            let mut last_endpoint = None;
            loop {
                let binding = updates.borrow().clone();
                let current_endpoint = binding.as_ref().map(|entry| entry.address);
                if current_endpoint != last_endpoint {
                    NetworkInterface::handle_nat_update(
                        Arc::clone(&connections),
                        firewall.clone(),
                        internal_port,
                        binding.clone(),
                    )
                    .await;
                    last_endpoint = current_endpoint;
                }

                if updates.changed().await.is_err() {
                    break;
                }
            }
        });

        *guard = Some(handle);
    }

    async fn handle_nat_update(
        connections: Arc<RwLock<ConnManager>>,
        firewall: Option<Arc<FwHelper>>,
        internal_port: u16,
        binding: Option<NatBind>,
    ) {
        let peers = ConnectionManager::player_ids_for(&connections).await;

        match (&binding, peers.is_empty()) {
            (Some(entry), false) => {
                info!(
                    address = %entry.address,
                    server = %entry.server,
                    peer_count = peers.len(),
                    peer_ids = ?peers,
                    "Public address updated; sending keep-alives to maintain peer sessions"
                );
                ConnectionManager::broadcast_keepalive_for(&connections).await;
            }
            (Some(entry), true) => {
                info!(
                    address = %entry.address,
                    server = %entry.server,
                    "Public address updated; no active peers to notify"
                );
            }
            (None, false) => {
                warn!(
                    peer_count = peers.len(),
                    peer_ids = ?peers,
                    "Public address lost; sending keep-alives to keep NAT bindings alive"
                );
                ConnectionManager::broadcast_keepalive_for(&connections).await;
            }
            (None, true) => {
                info!("Public address unavailable; no active connections");
            }
        }

        if let Some(helper) = firewall {
            match &binding {
                Some(entry) => {
                    if let Some(IpAddr::V4(local_v4)) = NetworkUtils::get_local_ip() {
                        if let Err(err) = helper
                            .ensure_mapping(
                                crate::transport::TransportProtocol::Udp,
                                local_v4,
                                internal_port,
                            )
                            .await
                        {
                            warn!("Firewall mapping refresh failed: {}", err);
                        }
                        info!(
                            external = %entry.address,
                            "Refreshed firewall mapping for updated NAT binding"
                        );
                    } else {
                        warn!("No local IPv4 address available for firewall mapping refresh");
                    }
                }
                None => helper.remove_mapping().await,
            }
        }
    }

    async fn rate_for<F>(&self, accessor: F) -> f32
    where
        F: Fn(TransportMetrics) -> u64,
    {
        let metrics = self.transport.metrics().await;
        let now = NetworkInstant::now();

        let mut cache = self.metrics_cache.lock();
        let rate = if let Some(previous) = *cache {
            let elapsed = previous.timestamp.elapsed().as_secs_f32();
            if elapsed > 0.0 {
                let delta = accessor(metrics).saturating_sub(accessor(previous.metrics));
                delta as f32 / elapsed
            } else {
                0.0
            }
        } else {
            0.0
        };

        *cache = Some(MetricsSnapshot {
            metrics,
            timestamp: now,
        });
        rate
    }
}

impl NetworkInterface {
    /// Create a new network interface
    pub async fn new(config: NetworkConfig) -> NetResult<Self> {
        Self::with_security(config, None).await
    }

    /// Create a new interface with an optional shared security manager.
    pub async fn with_security(
        config: NetworkConfig,
        security_manager: Option<Arc<SecManager>>,
    ) -> NetResult<Self> {
        info!("Initializing GameNetwork with config: {:?}", config);

        let command_state = Arc::new(AsyncMutex::new(
            connection::CommandProcessorState::default(),
        ));
        let (load_progress_watch, _) = watch::channel(HashMap::new());
        let (file_announcement_tx, _) = broadcast::channel(64);
        let (file_progress_tx, _) = broadcast::channel(128);
        let (chat_tx, _) = broadcast::channel(256);
        let (timeout_tx, _) = broadcast::channel(64);
        let (command_tx, _) = broadcast::channel(256);
        let frame_listeners = Arc::new(ParkingRwLock::new(HashMap::new()));
        let frame_listener_counter = AtomicUsize::new(0);
        let executed_frames = Arc::new(Mutex::new(VecDeque::with_capacity(128)));

        let transport = Arc::new(match config.protocol {
            TransportProtocol::Udp => NetTransport::new_udp().await?,
            _ => NetTransport::new_quic().await?,
        });
        let connection_manager = Arc::new(RwLock::new(
            ConnManager::new_with_transport(transport.clone()).await?,
        ));
        {
            let mut manager = connection_manager.write().await;
            manager.configure_local_endpoint(
                config.player_id,
                config.enable_compression,
                config.enable_encryption,
            );
            manager.set_command_context(connection::CommandProcessorContext {
                local_player_id: config.player_id,
                connection_manager: connection_manager.clone(),
                state: command_state.clone(),
                load_progress_tx: load_progress_watch.clone(),
                file_announcement_tx: file_announcement_tx.clone(),
                file_progress_tx: file_progress_tx.clone(),
                chat_tx: chat_tx.clone(),
                timeout_tx: timeout_tx.clone(),
                frame_manager: None,
            });
            if let Some(security) = security_manager.clone() {
                manager.set_security_manager(security);
            }
        }
        // File transfer integration placeholder
        // File transfer coordination happens through the connection manager

        let min_run_ahead = config.min_runahead.max(1);
        let max_run_ahead = config
            .max_run_ahead
            .max(min_run_ahead)
            .min(config.max_frames_ahead.max(min_run_ahead));

        let frame_sync = Arc::new(Mutex::new(FrameSyncState::new(
            config.target_frame_rate,
            min_run_ahead,
            max_run_ahead,
        )));

        let frame_manager = Arc::new(RwLock::new(FrameManager::new(
            config.max_frames_ahead,
            config.min_runahead,
        )));
        {
            let mut guard = frame_manager.write().await;
            guard.set_local_player_id(config.player_id);
            guard.set_target_fps(config.target_frame_rate);
            guard.set_frame_executor(Arc::new(FrameExecutionTap::new(
                Arc::clone(&frame_sync),
                command_tx.clone(),
                frame_listeners.clone(),
                executed_frames.clone(),
            )));
        }
        {
            let mut manager = connection_manager.write().await;
            manager.attach_frame_manager(frame_manager.clone());
        }
        let nat = NatSvc::new(config.nat.clone());
        nat.start_auto_refresh(transport.clone()).await;
        let firewall_helper = if config.firewall.enabled {
            Some(Arc::new(FwHelper::new(config.firewall.clone())))
        } else {
            None
        };

        let mut disconnect_voting = DisconnectVotingCoordinator::new();
        disconnect_voting.start().await?;
        let disconnect_voting = Arc::new(AsyncMutex::new(disconnect_voting));

        let interface = Self {
            transport,
            connection_manager,
            frame_manager,
            local_ip: AtomicU32::new(u32::from(Ipv4Addr::new(127, 0, 0, 1))),
            local_port: AtomicU16::new(config::BASE_PORT),
            local_player_id: config.player_id,
            local_connected: std::sync::atomic::AtomicBool::new(true),
            frame_sync,
            metrics_cache: Mutex::new(None),
            nat,
            config,
            nat_monitor: Mutex::new(None),
            security_manager,
            firewall: firewall_helper,
            disconnect_voting,
            command_state: command_state.clone(),
            load_progress_watch: load_progress_watch.clone(),
            file_announcement_tx: file_announcement_tx.clone(),
            file_progress_tx: file_progress_tx.clone(),
            chat_tx: chat_tx.clone(),
            timeout_tx: timeout_tx.clone(),
            command_tx: command_tx.clone(),
            frame_listeners: frame_listeners.clone(),
            frame_listener_counter,
            executed_frames: executed_frames.clone(),
            load_progress: Mutex::new(Some(0)),
            cached_frame_crcs: Mutex::new(HashMap::new()),
        };

        {
            let mut state = command_state.lock().await;
            state.player_names.insert(
                interface.local_player_id,
                format!("Player{}", interface.local_player_id),
            );
            state
                .player_load_progress
                .insert(interface.local_player_id, 0);
        }

        interface.spawn_nat_monitor();
        interface.sync_expected_players().await?;
        Ok(interface)
    }

    /// Subscribe to NAT binding updates with metadata.
    pub fn nat_updates(&self) -> tokio::sync::watch::Receiver<Option<NatBind>> {
        self.nat.subscribe()
    }

    /// Obtain the current NAT binding snapshot if one is known.
    pub async fn nat_binding(&self) -> Option<NatBind> {
        self.nat.current_binding().await
    }

    /// Access the shared security manager, if one is attached.
    pub fn security_manager(&self) -> Option<Arc<SecManager>> {
        self.security_manager.clone()
    }

    /// Subscribe to new file transfer announcements.
    pub fn subscribe_file_announcements(
        &self,
    ) -> broadcast::Receiver<connection::FileAnnouncementEvent> {
        self.file_announcement_tx.subscribe()
    }

    /// Subscribe to per-command file progress updates.
    pub fn subscribe_file_progress(&self) -> broadcast::Receiver<connection::FileProgressEvent> {
        self.file_progress_tx.subscribe()
    }

    /// Subscribe to aggregated load progress snapshots (per player percentage).
    pub fn subscribe_load_progress(&self) -> watch::Receiver<HashMap<u8, u8>> {
        self.load_progress_watch.subscribe()
    }

    /// Subscribe to chat messages emitted by the networking layer.
    pub fn subscribe_chat_events(&self) -> broadcast::Receiver<connection::ChatEvent> {
        self.chat_tx.subscribe()
    }

    /// Subscribe to timeout start events broadcast during loading watchdog.
    pub fn subscribe_timeout_events(&self) -> broadcast::Receiver<connection::TimeoutEvent> {
        self.timeout_tx.subscribe()
    }

    /// Subscribe to executed frame notifications for gameplay integration.
    pub fn subscribe_executed_frames(&self) -> broadcast::Receiver<ExecutedFrame> {
        self.command_tx.subscribe()
    }

    /// Register an in-process listener that is invoked whenever a frame executes.
    pub fn register_frame_listener(&self, listener: FrameListener) -> FrameListenerId {
        let id = self.frame_listener_counter.fetch_add(1, Ordering::SeqCst);
        self.frame_listeners.write().insert(id, listener);
        id
    }

    /// Remove a previously registered frame listener.
    pub fn unregister_frame_listener(&self, id: FrameListenerId) -> bool {
        self.frame_listeners.write().remove(&id).is_some()
    }

    /// Drain any recorded executed frames accumulated since the last call.
    pub fn drain_executed_frames(&self) -> Vec<ExecutedFrame> {
        let mut queue = self.executed_frames.lock();
        queue.drain(..).collect()
    }

    /// Return the actual bound socket address of the underlying transport, if bound.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.transport.local_addr()
    }

    /// Bind the local transport directly to `addr` (fast path for LAN/localhost
    /// without external UPnP/STUN discovery) and sync expected players.
    pub async fn bind_local(&self, addr: SocketAddr) -> NetResult<SocketAddr> {
        if !self.transport.is_ready() {
            self.transport.set_bind_address(addr)?;
            self.transport.bind().await?;
        }
        let bound = self.transport.local_addr().unwrap_or(addr);
        if let IpAddr::V4(v4) = bound.ip() {
            self.local_ip.store(u32::from(v4), Ordering::SeqCst);
        }
        self.local_port.store(bound.port(), Ordering::SeqCst);
        self.sync_expected_players().await?;
        Ok(bound)
    }

    /// Initialize networking for a local game
    pub async fn init_local(&mut self, port: u16) -> NetResult<()> {
        info!("Initializing local networking on port {}", port);

        if !self.transport.is_ready() {
            let local_ip = Ipv4Addr::from(self.local_ip.load(Ordering::SeqCst));
            let bind_address = SocketAddr::new(IpAddr::V4(local_ip), port);
            self.transport.set_bind_address(bind_address)?;
            self.transport.bind().await?;
        }

        let bound_port = self
            .transport
            .local_addr()
            .map(|addr| addr.port())
            .unwrap_or(port);
        self.local_port.store(bound_port, Ordering::SeqCst);
        self.nat.refresh(&self.transport).await?;
        if let Some(helper) = &self.firewall {
            match NetworkUtils::get_local_ip() {
                Some(IpAddr::V4(ipv4)) => {
                    if let Err(err) = helper
                        .ensure_mapping(crate::transport::TransportProtocol::Udp, ipv4, port)
                        .await
                    {
                        warn!("Firewall mapping failed: {}", err);
                    }
                }
                Some(IpAddr::V6(_)) => {
                    warn!("Local interface reports IPv6 only; skipping firewall mapping");
                }
                None => warn!("Unable to determine local IPv4 address for firewall mapping"),
            }
        }
        self.sync_expected_players().await?;
        Ok(())
    }

    /// Initialize networking for multiplayer
    pub async fn init_multiplayer(&self, host: &str, port: u16) -> NetResult<()> {
        info!("Initializing multiplayer networking to {}:{}", host, port);
        let addr = format!("{}:{}", host, port).parse().map_err(|err| {
            NetError::transport(format!("Invalid address {}:{} ({})", host, port, err))
        })?;
        self.transport.connect(addr).await?;
        self.nat.refresh(&self.transport).await?;
        self.sync_expected_players().await?;
        Ok(())
    }

    /// Configure the local bind address prior to initialization.
    pub async fn set_local_address(&self, ip: Ipv4Addr, port: u16) -> NetResult<()> {
        if self.transport.is_ready() {
            return Err(NetError::transport(
                "Cannot change local address after transport is bound",
            ));
        }

        let bind_address = SocketAddr::new(IpAddr::V4(ip), port);
        self.transport.set_bind_address(bind_address)?;
        self.local_ip.store(u32::from(ip), Ordering::SeqCst);
        self.local_port.store(port, Ordering::SeqCst);
        Ok(())
    }

    /// Current run-ahead value used by the deterministic lockstep.
    pub fn run_ahead(&self) -> u32 {
        self.frame_sync.lock().run_ahead
    }

    /// Target frame rate for deterministic networking.
    pub fn frame_rate(&self) -> u32 {
        self.frame_sync.lock().frame_rate
    }

    /// Smallest packet arrival cushion observed since the previous query.
    pub fn packet_arrival_cushion(&self) -> f32 {
        self.frame_sync.lock().take_min_cushion()
    }

    /// Returns true when the next frame is ready for execution AND C++
    /// `Network::timeForNewFrame()` pacing (including cushion-based self-slug)
    /// permits advancing to the next logic frame (`Network.cpp:736-778`).
    pub async fn is_frame_data_ready(&self) -> bool {
        if !self.time_for_new_frame() {
            return false;
        }
        let manager = self.frame_manager.read().await;
        manager.has_ready_frame().await
    }

    /// Reset networking state for a new session.
    pub async fn reset_session(&self) -> NetResult<()> {
        {
            let mut manager = self.connection_manager.write().await;
            manager.reset().await?;
        }

        self.start_game().await?;
        Ok(())
    }

    /// Reset frame synchronization state and prepare for a new game session.
    pub async fn start_game(&self) -> NetResult<()> {
        {
            let mut manager = self.frame_manager.write().await;
            manager.reset().await?;
        }

        {
            let mut sync = self.frame_sync.lock();
            sync.reset();
        }

        *self.metrics_cache.lock() = None;
        *self.load_progress.lock() = Some(0);

        {
            let mut state = self.command_state.lock().await;
            state.player_load_progress.clear();
            state
                .player_load_progress
                .insert(self.local_player_id, 0);
            state.file_transfer_map.clear();
            state.file_announcements.clear();
            state.file_progress.clear();
        }

        if let Some(telemetry) = telemetry() {
            telemetry.set_load_progress(0);
            telemetry.set_run_ahead(self.run_ahead());
        }

        self.sync_expected_players().await?;

        // C++ Network::startGame -> FrameDataManager::zeroFrames(0, runAhead - 1):
        // Prime initial run-ahead frames with empty FrameInfo counts for all
        // expected players so lockstep execution advances cleanly to the first
        // scheduled command frame (`current_frame + run_ahead`).
        let run_ahead = self.run_ahead();
        let players = self.player_ids().await;
        if run_ahead > 0 && !players.is_empty() {
            let manager = self.frame_manager.read().await;
            for frame in 0..run_ahead {
                for &pid in &players {
                    let _ = manager
                        .add_command(NetCommand::new(
                            NetCommandType::FrameInfo,
                            pid,
                            frame,
                            CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                                frame,
                                command_count: 0,
                                checksum: 0,
                            }),
                        ))
                        .await;
                }
            }
        }
        Ok(())
    }

    /// Current average FPS observed by the frame manager.
    pub async fn average_fps(&self) -> i32 {
        let manager = self.frame_manager.read().await;
        manager.current_fps().await.round() as i32
    }

    /// Average FPS for a specific slot (currently global).
    pub async fn slot_average_fps(&self, _slot: u8) -> i32 {
        self.average_fps().await
    }

    /// Update the known players with lobby/user-list information and connect to new peers.
    pub async fn parse_user_list(&self, players: &[PlayerEndpoint]) -> NetResult<()> {
        let mut discovered: HashSet<u8> = HashSet::new();
        {
            let mut state = self.command_state.lock().await;
            let names = &mut state.player_names;
            for endpoint in players.iter() {
                discovered.insert(endpoint.player_id);
                if let Some(name) = &endpoint.display_name {
                    names.insert(endpoint.player_id, name.clone());
                } else {
                    names
                        .entry(endpoint.player_id)
                        .or_insert_with(|| format!("Player{}", endpoint.player_id));
                }
            }
            discovered.insert(self.local_player_id);
            names.retain(|player, _| discovered.contains(player));
        }

        {
            let mut state = self.command_state.lock().await;
            let progress = &mut state.player_load_progress;
            for player_id in discovered.iter().copied() {
                if player_id == self.local_player_id {
                    continue;
                }
                progress.entry(player_id).or_insert(0);
            }
            progress.retain(|player, _| discovered.contains(player));
        }

        let mut existing: HashSet<u8> = {
            let manager = self.connection_manager.read().await;
            manager.player_ids().await.into_iter().collect()
        };

        for endpoint in players.iter() {
            if endpoint.player_id == self.local_player_id {
                continue;
            }

            if existing.contains(&endpoint.player_id) {
                continue;
            }

            if endpoint.protocol != TransportProtocol::Quic
                && endpoint.protocol != TransportProtocol::Udp
            {
                warn!(
                    "Skipping player {} with unsupported protocol {:?}",
                    endpoint.player_id, endpoint.protocol
                );
                continue;
            }

            if let Err(err) = self
                .connect_player(endpoint.player_id, endpoint.address)
                .await
            {
                match &err {
                    NetError::Connection { message } if message.contains("already connected") => {
                        debug!(
                            "Player {} already connected when parsing user list",
                            endpoint.player_id
                        );
                    }
                    _ => return Err(err),
                }
            } else {
                existing.insert(endpoint.player_id);
            }
        }

        self.sync_expected_players().await
    }

    /// Local player identifier.
    pub fn local_player_id(&self) -> u8 {
        self.local_player_id
    }

    /// Resolve a stored display name for the given player.
    pub async fn player_name(&self, player_id: u8) -> String {
        let state = self.command_state.lock().await;
        state
            .player_names
            .get(&player_id)
            .cloned()
            .unwrap_or_else(|| format!("Player{}", player_id))
    }

    /// Enumerate the known player identifiers including the local participant.
    pub async fn player_ids(&self) -> Vec<u8> {
        let manager = self.connection_manager.read().await;
        let mut ids = manager.player_ids().await;
        drop(manager);

        if !ids.contains(&self.local_player_id) {
            ids.push(self.local_player_id);
        }
        ids.sort_unstable();
        ids
    }

    /// Retrieve the last reported loading progress for a player, if known.
    pub async fn player_load_progress(&self, player_id: u8) -> Option<u8> {
        let state = self.command_state.lock().await;
        state.player_load_progress.get(&player_id).copied()
    }

    /// Retrieve transfer identifiers associated with a command id.
    pub async fn file_transfers_for_command(&self, command_id: u16) -> Option<Vec<(u8, Uuid)>> {
        let state = self.command_state.lock().await;
        state.file_transfer_map.get(&command_id).cloned()
    }

    /// Retrieve announced metadata for a given command id.
    pub async fn file_metadata_for_command(&self, command_id: u16) -> Option<FileMetadata> {
        let state = self.command_state.lock().await;
        state
            .file_announcements
            .get(&command_id)
            .map(|entry| entry.metadata.clone())
    }

    /// Snapshot the current file progress (percentage per player) keyed by command id.
    pub async fn file_progress_snapshot(&self) -> HashMap<u16, HashMap<u8, u8>> {
        let state = self.command_state.lock().await;
        state
            .file_progress
            .iter()
            .map(|(command_id, entry)| (*command_id, entry.progress.clone()))
            .collect()
    }

    /// Assign a display name to a player slot.
    pub async fn set_player_name(&self, player_id: u8, name: impl Into<String>) {
        let mut state = self.command_state.lock().await;
        state.player_names.insert(player_id, name.into());
    }

    /// Total number of players in the current session including the local player.
    pub async fn num_players(&self) -> usize {
        self.player_ids().await.len()
    }

    /// Record loading progress for UI/telemetry consumers.
    pub async fn update_load_progress(&self, percent: u8) {
        let clamped = percent.min(100);
        let should_broadcast = {
            let mut guard = self.load_progress.lock();
            let changed = guard.map_or(true, |prev| prev != clamped);
            *guard = Some(clamped);
            changed
        };

        {
            let mut state = self.command_state.lock().await;
            state.player_load_progress.insert(self.local_player_id, clamped);
        }

        if let Some(telemetry) = telemetry() {
            telemetry.set_load_progress(clamped);
        }

        if should_broadcast {
            let command =
                NetCommand::progress(self.local_player_id, ProgressType::Loading, clamped);
            if let Err(err) = self.send_command(command).await {
                warn!("Failed to broadcast load progress {}: {}", clamped, err);
            }
        }
    }

    /// Indicate that loading is complete.
    pub async fn load_progress_complete(&self) {
        *self.load_progress.lock() = Some(100);
        {
            let mut state = self.command_state.lock().await;
            state
                .player_load_progress
                .insert(self.local_player_id, 100);
        }
        if let Some(telemetry) = telemetry() {
            telemetry.set_load_progress(100);
            telemetry.mark_load_complete();
        }

        let command = NetCommand::load_complete(self.local_player_id);
        if let Err(err) = self.send_command(command).await {
            warn!("Failed to broadcast load completion: {}", err);
        }
    }

    /// Broadcast a timeout-start command to all peers.
    pub async fn send_timeout_game_start(&self) -> NetResult<()> {
        let command = NetCommand::timeout_start(self.local_player_id);
        self.send_command(command).await
    }

    /// Announce a pending file transfer and return a short-lived identifier.
    pub async fn send_file_announce<P: AsRef<Path>>(
        &self,
        path: P,
        player_mask: u8,
    ) -> NetResult<u16> {
        let path_ref = path.as_ref();
        let metadata = match fs::metadata(path_ref).await {
            Ok(meta) if meta.len() > 0 => meta,
            _ => {
                warn!(
                    "Not sending file announce for {:?} to mask {:X}",
                    path_ref, player_mask
                );
                return Ok(0);
            }
        };

        let command_id = self.connection_manager.read().await.command_ids().next_id();
        let portable_name = {
            let game_state = get_game_state();
            let global_data = game_engine::common::global_data::read();
            crate::map_paths::to_portable(
                &path_ref.to_string_lossy(),
                game_state.get_save_directory(),
                global_data.get_user_data_dir(),
            )
        };

        let file_metadata = FileMetadata {
            filename: portable_name.clone(),
            file_size: metadata.len(),
            checksum: [0u8; 32],
            transfer_type: TransferType::Generic,
        };

        {
            let mut state = self.command_state.lock().await;
            state.file_announcements.insert(
                command_id,
                FileAnnouncementState {
                    metadata: file_metadata.clone(),
                    player_mask,
                    last_activity: NetworkInstant::now(),
                },
            );
        }

        {
            let mut state = self.command_state.lock().await;
            let entry = state.file_progress.entry(command_id).or_default();
            entry.progress.clear();
            entry.failures.clear();

            for slot in 0..config::MAX_PLAYERS as usize {
                let player = slot as u8;
                if (player_mask & (1u8 << player)) != 0 {
                    entry.progress.insert(player, 0);
                } else {
                    entry.progress.insert(player, 100);
                }
            }
        }

        let command =
            NetCommand::file_announce(self.local_player_id, command_id, player_mask, file_metadata);
        let manager = self.connection_manager.read().await;
        let announce_mask = 0xffu32 ^ (1u32 << self.local_player_id);
        manager.send_command_to_mask(command, announce_mask).await?;

        Ok(command_id)
    }

    /// Send a file payload to the specified player mask.
    pub async fn send_file<P: AsRef<Path>>(
        &self,
        path: P,
        player_mask: u8,
        command_id: u16,
    ) -> NetResult<()> {
        let path_ref = path.as_ref();
        let metadata = match fs::metadata(path_ref).await {
            Ok(meta) if meta.len() > 0 => meta,
            _ => {
                warn!("Not sending file {:?} to mask {:X}", path_ref, player_mask);
                return Ok(());
            }
        };
        let portable_name = {
            let game_state = get_game_state();
            let global_data = game_engine::common::global_data::read();
            crate::map_paths::to_portable(
                &path_ref.to_string_lossy(),
                game_state.get_save_directory(),
                global_data.get_user_data_dir(),
            )
        };

        let mut data = fs::read(path_ref).await.map_err(|err| {
            NetError::file_transfer(format!("failed to read file {:?}: {}", path_ref, err))
        })?;
        if data.len() as u64 != metadata.len() {
            warn!(
                "File size changed while sending {:?} (expected {}, read {})",
                path_ref,
                metadata.len(),
                data.len()
            );
        }

        if let Some(ext) = path_ref.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("tga") {
                let compression = get_preferred_compression();
                match compress_data(&data, compression, CompressionLevel::Default) {
                    Ok(compressed) => {
                        if !compressed.is_empty() {
                            debug!(
                                "Compressed '{}' from {} to {} bytes for transfer",
                                path_ref.display(),
                                data.len(),
                                compressed.len()
                            );
                            data = compressed;
                        }
                    }
                    Err(err) => {
                        warn!(
                            "Failed to compress '{}' for transfer: {}",
                            path_ref.display(),
                            err
                        );
                    }
                }
            }
        }

        let command =
            NetCommand::file_transfer(self.local_player_id, portable_name, data, command_id);
        let manager = self.connection_manager.read().await;
        manager
            .send_command_to_mask(command, player_mask as u32)
            .await
    }

    /// Query the progress of a file transfer for the specified player.
    pub async fn get_file_transfer_progress<P: AsRef<Path>>(&self, player_id: u8, path: P) -> i32 {
        self.file_transfer_progress_for(player_id, path).await
    }

    /// Approximate incoming packets per second.
    pub async fn incoming_packets_per_second(&self) -> f32 {
        self.rate_for(|metrics| metrics.packets_received).await
    }

    /// Approximate outgoing packets per second.
    pub async fn outgoing_packets_per_second(&self) -> f32 {
        self.rate_for(|metrics| metrics.packets_sent).await
    }

    /// Placeholder for legacy unknown-byte accounting.
    pub fn unknown_bytes_per_second(&self) -> f32 {
        0.0_f32
    }

    /// Placeholder for legacy unknown-packet accounting.
    pub fn unknown_packets_per_second(&self) -> f32 {
        0.0_f32
    }

    /// Returns true if this peer is acting as a packet router.
    pub fn is_packet_router(&self) -> bool {
        false
    }

    /// Whether a CRC mismatch was observed during synchronization.
    pub fn saw_crc_mismatch(&self) -> bool {
        self.frame_sync.lock().saw_crc_mismatch
    }

    /// Flag the current session as having observed a CRC mismatch.
    pub fn set_saw_crc_mismatch(&self) {
        self.frame_sync.lock().saw_crc_mismatch = true;
    }

    /// Broadcast a periodic logic CRC to all connected peers (C++ GameLogic.cpp:3627-3654).
    pub async fn broadcast_logic_crc(
        &self,
        frame: u32,
        crc: u32,
        is_playback: bool,
    ) -> NetResult<()> {
        const MSG_LOGIC_CRC: u32 = 1117; // C++ GameMessage::MSG_LOGIC_CRC
        let mut parameters = HashMap::new();
        parameters.insert(
            "0".to_string(),
            crate::commands::CommandParameter::Int(crc as i32),
        );
        parameters.insert(
            "1".to_string(),
            crate::commands::CommandParameter::Bool(is_playback),
        );
        let cmd = NetCommand::game_command(
            self.local_player_id,
            frame,
            crate::commands::GameCommandData {
                command_type: MSG_LOGIC_CRC,
                target_id: None,
                position: None,
                parameters,
                checksum: crc,
            },
        );
        self.send_command(cmd).await
    }

    /// Record an executed `LogicCRC` for `player_id` at `frame` and, when the
    /// local player's CRC executes, validate every connected player's CRC
    /// (C++ GameLogicDispatch.cpp:1904-1948, GameLogic.cpp:2531-2581).
    ///
    /// Returns `true` if consistent (or still awaiting local execution), `false`
    /// on the first mismatch or missing connected-player CRC.
    pub async fn record_and_validate_logic_crc(
        &self,
        frame: u32,
        player_id: u8,
        crc: u32,
    ) -> bool {
        {
            let mut cache = self.cached_frame_crcs.lock();
            cache.entry(frame).or_default().insert(player_id, crc);
            let min_keep = frame.saturating_sub(16);
            cache.retain(|&f, _| f >= min_keep);
        }

        if player_id != self.local_player_id {
            return true;
        }

        let player_ids = self.player_ids().await;
        let mut connected = Vec::with_capacity(player_ids.len());
        for pid in player_ids {
            if self.is_player_connected(pid).await {
                connected.push(pid);
            }
        }

        let mismatch = {
            let cache = self.cached_frame_crcs.lock();
            let frame_crcs = cache.get(&frame);
            let any_recorded_differs = frame_crcs
                .map(|map| map.values().any(|&peer_crc| peer_crc != crc))
                .unwrap_or(false);
            let any_connected_missing_or_differs = connected.iter().any(|pid| {
                match frame_crcs.and_then(|map| map.get(pid)) {
                    Some(&peer_crc) => peer_crc != crc,
                    None => true, // C++ treats missing connected peer CRC as mismatch
                }
            });
            any_recorded_differs || any_connected_missing_or_differs
        };

        if mismatch {
            self.set_saw_crc_mismatch();
            error!(
                frame = frame,
                local_player = self.local_player_id,
                local_crc = format_args!("{:#010x}", crc),
                "Multiplayer CRC mismatch detected across connected peers"
            );
            return false;
        }
        true
    }

    /// Highest frame that has been executed locally.
    pub fn execution_frame(&self) -> u32 {
        self.frame_sync.lock().execution_frame
    }

    /// C++ Network.cpp:736-778: whether enough wall time (including cushion-based
    /// self-slug scaling) has elapsed to advance to a new logic frame.
    pub fn time_for_new_frame(&self) -> bool {
        self.frame_sync
            .lock()
            .time_for_new_frame(NetworkInstant::now())
    }

    /// Drain disconnected `(player_id, player_name)` receipts for replay header
    /// disconnect flags (`DisconnectManager.cpp:521-545` -> `Recorder::logPlayerDisconnect`).
    pub async fn take_disconnected_players(&self) -> Vec<(u8, String)> {
        let mut state = self.command_state.lock().await;
        std::mem::take(&mut state.disconnected_players)
    }

    /// Expire any live file transfer that has been stalled for >= 120s
    /// (C++ FileTransfer.cpp:26-28, 89-97) and emit failure progress events.
    pub async fn expire_stalled_file_transfers(&self) -> Vec<(u16, String)> {
        self.expire_stalled_file_transfers_at(NetworkInstant::now())
            .await
    }

    pub async fn expire_stalled_file_transfers_at(
        &self,
        now: NetworkInstant,
    ) -> Vec<(u16, String)> {
        let mut expired = Vec::new();
        {
            let mut state = self.command_state.lock().await;
            let stalled_ids: Vec<u16> = state
                .file_announcements
                .iter()
                .filter(|(cmd_id, ann)| {
                    let completed = state
                        .file_progress
                        .get(cmd_id)
                        .is_some_and(|p| p.progress.values().all(|&pct| pct >= 100));
                    !completed && now.duration_since(ann.last_activity) >= connection::FILE_TRANSFER_TIMEOUT
                })
                .map(|(&id, _)| id)
                .collect();
            for cmd_id in stalled_ids {
                if let Some(ann) = state.file_announcements.remove(&cmd_id) {
                    state.file_transfer_map.remove(&cmd_id);
                    let reason = format!(
                        "file transfer '{}' timed out after {}s",
                        ann.metadata.filename,
                        connection::FILE_TRANSFER_TIMEOUT.as_secs()
                    );
                    state
                        .file_progress
                        .entry(cmd_id)
                        .or_default()
                        .failures
                        .insert(self.local_player_id, reason.clone());
                    let _ = self.file_progress_tx.send(connection::FileProgressEvent {
                        command_id: cmd_id,
                        player_id: self.local_player_id,
                        status: connection::FileProgressStatus::Failed { reason },
                    });
                    expired.push((cmd_id, ann.metadata.filename));
                }
            }
        }
        expired
    }

    /// True if any file transfer has recorded a failure or 120s timeout
    /// (C++ FileTransfer.cpp:24-28, 89-97; LANAPICallbacks.cpp:210-226).
    pub async fn has_failed_file_transfers(&self) -> bool {
        let state = self.command_state.lock().await;
        state.file_progress.values().any(|p| !p.failures.is_empty())
    }

    /// C++ `DoAnyMapTransfers` + `doFileTransfer` (`FileTransfer.cpp:17-108, 220-260`):
    /// transfer companion map files selected by `map_contents_mask` and the map
    /// itself to all peers in `missing_player_mask`, returning `false` on any
    /// transfer failure or timeout (`FILE_TRANSFER_TIMEOUT` = 120s in retail).
    pub async fn do_any_map_transfers(
        &self,
        map_path: &str,
        map_contents_mask: i32,
        missing_player_mask: u8,
        is_host: bool,
        timeout: Duration,
    ) -> bool {
        if missing_player_mask == 0 {
            return true;
        }

        let companion = |leaf: &str| -> String {
            let p = Path::new(map_path);
            match p.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => {
                    parent.join(leaf).to_string_lossy().into_owned()
                }
                _ => leaf.to_string(),
            }
        };

        let mut files = Vec::new();
        if (map_contents_mask & 2) != 0 {
            if let Some(stem) = Path::new(map_path).file_stem().and_then(|s| s.to_str()) {
                files.push(companion(&format!("{stem}.tga")));
            }
        }
        if (map_contents_mask & 4) != 0 {
            files.push(companion("map.ini"));
        }
        if (map_contents_mask & 8) != 0 {
            files.push(companion("map.str"));
        }
        if (map_contents_mask & 16) != 0 {
            files.push(companion("solo.ini"));
        }
        if (map_contents_mask & 32) != 0 {
            files.push(companion("assetusage.txt"));
        }
        if (map_contents_mask & 64) != 0 {
            files.push(companion("readme.txt"));
        }
        files.push(map_path.to_string());

        for file in files {
            let start = NetworkInstant::now();
            if is_host {
                match self.send_file_announce(&file, missing_player_mask).await {
                    Ok(cmd_id) if cmd_id != 0 => {
                        if let Err(err) = self.send_file(&file, missing_player_mask, cmd_id).await {
                            warn!("Map transfer send_file failed for '{}': {}", file, err);
                            return false;
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        warn!("Map transfer send_file_announce failed for '{}': {}", file, err);
                        return false;
                    }
                }
            }

            loop {
                let _ = self.update().await;
                if self.has_failed_file_transfers().await {
                    return false;
                }

                let mut min_percent = 100i32;
                for slot in 1..config::MAX_PLAYERS as u8 {
                    if (missing_player_mask & (1u8 << slot)) != 0 {
                        let pct = self.get_file_transfer_progress(slot, &file).await;
                        if pct < 0 {
                            return false;
                        }
                        min_percent = min_percent.min(pct);
                    }
                }
                if min_percent >= 100 {
                    break;
                }

                if start.elapsed() >= timeout {
                    warn!(
                        "Map transfer '{}' timed out after {}s (C++ FileTransfer.cpp:89-97)",
                        file,
                        timeout.as_secs()
                    );
                    let _ = self.file_progress_tx.send(connection::FileProgressEvent {
                        command_id: 0,
                        player_id: self.local_player_id,
                        status: connection::FileProgressStatus::Failed {
                            reason: format!(
                                "file transfer '{}' timed out after {}s",
                                file,
                                timeout.as_secs()
                            ),
                        },
                    });
                    return false;
                }

                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        true
    }

    /// Current network frame used for ping accountability.
    pub fn ping_frame(&self) -> u32 {
        self.frame_sync.lock().game_frame
    }

    /// Count of pings sent since last snapshot.
    pub fn pings_sent(&self) -> i32 {
        self.frame_sync.lock().pings_sent
    }

    /// Count of pings received since last snapshot.
    pub fn pings_received(&self) -> i32 {
        self.frame_sync.lock().pings_received
    }

    /// Check if a specific player is connected.
    /// C++ Network.cpp:218-223: the local player is connected whenever the
    /// session is active/in-game (never looked up in remote connections).
    pub async fn is_player_connected(&self, player_id: u8) -> bool {
        if player_id == self.local_player_id {
            return self.local_connected.load(Ordering::SeqCst);
        }
        let manager = self.connection_manager.read().await;
        if let Some(connection) = manager.get_connection(player_id).await {
            connection.is_active().await
        } else {
            false
        }
    }

    /// Notify peers of the current frame we are on.
    pub async fn notify_others_of_current_frame(&self) -> NetResult<()> {
        let manager = self.frame_manager.read().await;
        let frame = manager.get_current_frame().await;
        drop(manager);
        self.notify_others_of_new_frame(frame).await
    }

    /// Notify peers that we are on a new frame (C++ `ConnectionManager::sendLocalCommandCount`).
    pub async fn notify_others_of_new_frame(&self, frame: u32) -> NetResult<()> {
        let (command_count, checksum) = {
            let manager = self.frame_manager.read().await;
            let local_count = manager.player_command_count(frame, self.local_player_id).await;
            let checksum = manager.frame_info(frame).await.map_or(0, |(_, c)| c);
            (local_count, checksum)
        };

        let command = NetCommand::new(
            NetCommandType::FrameInfo,
            self.local_player_id,
            frame,
            CommandPayload::FrameInfo(FrameInfoData {
                frame,
                command_count,
                checksum,
            }),
        );
        self.send_command(command).await
    }

    /// Broadcast an in-game chat message to connected peers.
    pub async fn send_chat_message(
        &self,
        message: impl Into<String>,
        player_mask: u8,
    ) -> NetResult<()> {
        let text = message.into();
        if text.trim().is_empty() {
            return Err(NetError::invalid_command("chat message cannot be empty"));
        }

        // C++ ConnectionManager.cpp:646 / InGameChat.cpp:207-209:
        // pass player_mask verbatim; 0 matches no slot rather than broadcasting.
        let command = NetCommand::chat(self.local_player_id, text, player_mask as i32);
        self.send_command(command).await
    }

    /// Broadcast a disconnect-screen chat message.
    pub async fn send_disconnect_chat_message(
        &self,
        message: impl Into<String>,
        player_mask: u8,
    ) -> NetResult<()> {
        let text = message.into();
        if text.trim().is_empty() {
            return Err(NetError::invalid_command(
                "disconnect chat message cannot be empty",
            ));
        }

        // C++ ConnectionManager.cpp:646: pass player_mask verbatim (0 = no slot).
        let command = NetCommand::disconnect_chat(self.local_player_id, text, player_mask as i32);
        self.send_command(command).await
    }

    /// Return the current progress (0-100) for a peer receiving the specified file.
    /// A return value of `-1` indicates that the transfer failed.
    pub async fn file_transfer_progress_for<P: AsRef<Path>>(&self, player_id: u8, path: P) -> i32 {
        let file_name = path
            .as_ref()
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_ascii_lowercase());

        let announcements_snapshot = {
            let state = self.command_state.lock().await;
            state.file_announcements.clone()
        };

        {
            let state = self.command_state.lock().await;
            for (command_id, entry) in state.file_progress.iter() {
                if let Some(announcement) = announcements_snapshot.get(command_id) {
                    let metadata_name = announcement.metadata.filename.to_ascii_lowercase();
                    if let Some(target_name) = &file_name {
                        if metadata_name != *target_name {
                            continue;
                        }
                    } else if metadata_name != path.as_ref().to_string_lossy().to_ascii_lowercase()
                    {
                        continue;
                    }

                    if let Some(reason) = entry.failures.get(&player_id) {
                        warn!(
                            "File transfer command {} failed for player {}: {}",
                            command_id, player_id, reason
                        );
                        return -1;
                    }

                    if let Some(progress_value) = entry.progress.get(&player_id) {
                        return *progress_value as i32;
                    }
                }
            }
        }

        let transfers = ConnManager::active_transfers_for(&self.connection_manager).await;
        for record in transfers {
            let metadata_name = record.progress.metadata.filename.to_ascii_lowercase();

            if let Some(target_name) = &file_name {
                if metadata_name != *target_name {
                    continue;
                }
            } else if metadata_name != path.as_ref().to_string_lossy().to_ascii_lowercase() {
                continue;
            }

            if !record.participants.is_empty() && !record.participants.contains(&player_id) {
                continue;
            }

            if let Some(reason) = &record.failure_reason {
                warn!(
                    "File transfer {} failed for player {}: {}",
                    record.progress.transfer_id, player_id, reason
                );
                return -1;
            }

            if let Some(status) = record.completion_status.get(&player_id) {
                if *status {
                    return 100;
                }
            }

            if record.progress.complete {
                return 100;
            }

            let total = record.progress.metadata.file_size.max(1);
            let pct = ((record.progress.bytes_transferred as f64 / total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as i32;
            return pct;
        }

        0
    }

    /// Determine whether all send/receive queues across connections are empty.
    pub async fn are_all_queues_empty(&self) -> bool {
        let manager = self.connection_manager.read().await;
        manager.queues_empty().await
    }

    /// Initiate a disconnect vote against the specified player slot.
    pub async fn initiate_disconnect_vote(
        &self,
        target_player: u8,
        reason: DisconnectReason,
        evidence: Vec<VoteEvidence>,
    ) -> NetResult<Uuid> {
        let coordinator = self.disconnect_voting.clone();
        let guard = coordinator.lock().await;
        guard
            .initiate_vote(target_player, reason, self.local_player_id, evidence)
            .await
    }

    /// Convenience wrapper that mirrors the legacy "vote for player disconnect" behaviour.
    pub async fn vote_for_player_disconnect(&self, target_player: u8) -> NetResult<Uuid> {
        self.initiate_disconnect_vote(
            target_player,
            DisconnectReason::PlayerRequest {
                reason: "Manual vote".to_string(),
            },
            Vec::new(),
        )
        .await
    }

    /// Cast a decision on an active disconnect vote.
    pub async fn cast_disconnect_vote(
        &self,
        vote_id: Uuid,
        decision: VoteDecision,
        comment: Option<String>,
    ) -> NetResult<()> {
        let coordinator = self.disconnect_voting.clone();
        let guard = coordinator.lock().await;
        guard
            .cast_vote(vote_id, self.local_player_id, decision, comment)
            .await
    }

    /// Get the currently active disconnect votes.
    pub async fn active_disconnect_votes(
        &self,
    ) -> Vec<connection::disconnect_voting::DisconnectVote> {
        let coordinator = self.disconnect_voting.clone();
        let guard = coordinator.lock().await;
        guard.get_active_votes().await
    }

    /// Subscribe to disconnect vote events.
    pub async fn subscribe_disconnect_vote_events(
        &self,
    ) -> tokio::sync::broadcast::Receiver<VoteEvent> {
        let coordinator = self.disconnect_voting.clone();
        let receiver = {
            let guard = coordinator.lock().await;
            guard.subscribe_events()
        };
        receiver
    }

    /// Gracefully leave the networked game, broadcasting a synchronized
    /// `PLAYERLEAVE` command scheduled at `current_frame + run_ahead` so peers
    /// apply the `FRAMES_TO_KEEP` (65) grace period at the synchronized frame
    /// (`ConnectionManager.cpp:906-940`).
    pub async fn quit_game(&self) -> NetResult<()> {
        let exec_frame = {
            let manager = self.frame_manager.read().await;
            manager
                .get_current_frame()
                .await
                .saturating_add(self.run_ahead())
        };
        let leave_cmd = NetCommand::new(
            NetCommandType::PlayerLeave,
            self.local_player_id,
            exec_frame,
            CommandPayload::PlayerLeave(crate::commands::PlayerLeaveData {
                leaving_player_id: self.local_player_id,
            }),
        );
        let _ = self.send_command(leave_cmd).await;
        self.shutdown().await
    }

    /// Broadcast synchronized `DestroyPlayer` for `player_id` and disconnect
    /// them (C++ Network.cpp:635-655).
    pub async fn self_destruct_player(&self, player_id: u8) -> NetResult<()> {
        let cmd = NetCommand::new(
            NetCommandType::DestroyPlayer,
            self.local_player_id,
            0,
            CommandPayload::DestroyPlayer(crate::commands::DestroyPlayerData {
                player_index: u32::from(player_id),
            }),
        );
        let _ = self.send_command(cmd).await;
        self.disconnect_player(player_id).await
    }

    /// Process incoming network packets with concurrent operations
    pub async fn update(&self) -> NetResult<()> {
        // Use tokio::select! to handle multiple operations concurrently
        tokio::select! {
            // Process transport layer - highest priority for packet processing
            result = self.transport.update() => {
                if let Err(e) = result {
                    error!("Transport update error: {}", e);
                    return Err(e);
                }
            }

            // Process connections concurrently
            result = async {
                let connection_manager = self.connection_manager.write().await;
                connection_manager.update().await
            } => {
                if let Err(e) = result {
                    error!("Connection manager update error: {}", e);
                    return Err(e);
                }
            }

            // Process frame data concurrently (paced by C++ timeForNewFrame / self-slug)
            result = async {
                let allow_execute = self.time_for_new_frame();
                let frame_manager = self.frame_manager.write().await;
                frame_manager.update_paced(allow_execute).await
            } => {
                if let Err(e) = result {
                    error!("Frame manager update error: {}", e);
                    return Err(e);
                }
            }

            // Add timeout to prevent blocking indefinitely
            _ = tokio::time::sleep(tokio::time::Duration::from_millis(10)) => {
                // Timeout occurred - continue with other operations
                trace!("Network update timeout reached");
            }
        }

        // C++ ConnectionManager.cpp:1545-1560: broadcast any queued FRAMEDATA_RESEND requests.
        let resend_frames = {
            let frame_manager = self.frame_manager.read().await;
            frame_manager.take_pending_resend_requests().await
        };
        for frame_number in resend_frames {
            let resend_cmd = NetCommand::new(
                NetCommandType::FrameResendRequest,
                self.local_player_id,
                frame_number,
                CommandPayload::FrameResendRequest(crate::commands::FrameResendRequestData {
                    frame_number,
                }),
            );
            let _ = self.send_command(resend_cmd).await;
        }

        // C++ DisconnectManager.cpp:205-227, :521-556: apply passed disconnect votes
        // and 60s player silence timeouts so departed peers shrink expected_players.
        let mut departed = {
            let coordinator = self.disconnect_voting.lock().await;
            coordinator.take_passed_disconnect_targets().await
        };
        {
            let manager = self.connection_manager.read().await;
            for timed_out in manager
                .collect_timed_out_players(Duration::from_secs(60))
                .await
            {
                if !departed.contains(&timed_out) {
                    departed.push(timed_out);
                }
            }
        }
        for player_id in departed {
            if player_id != self.local_player_id {
                let _ = self.disconnect_player(player_id).await;
            }
        }

        let _ = self.expire_stalled_file_transfers().await;
        self.advance_game_clock().await
    }

    async fn advance_game_clock(&self) -> NetResult<()> {
        let (advanced_frames, run_ahead) = {
            let mut sync = self.frame_sync.lock();
            let frames = sync.advance_frames(NetworkInstant::now());
            (frames, sync.run_ahead)
        };

        if advanced_frames.is_empty() {
            return Ok(());
        }

        let earliest = advanced_frames[0];
        let latest = *advanced_frames.last().unwrap();
        let future_limit = latest.saturating_add(run_ahead);

        let manager = self.frame_manager.read().await;
        manager.ensure_future_window(earliest, future_limit).await;

        Ok(())
    }

    /// Perform comprehensive network update with all concurrent operations
    pub async fn update_concurrent(&self) -> NetResult<()> {
        // Spawn concurrent tasks for all major network operations
        let transport_future = self.transport.update();
        let connection_future = async {
            let connection_manager = self.connection_manager.write().await;
            connection_manager.update().await
        };
        let frame_future = async {
            let frame_manager = self.frame_manager.write().await;
            frame_manager.update().await
        };

        // Await all network components concurrently
        let (_trans_res, _conn_res, _frame_res) =
            tokio::try_join!(transport_future, connection_future, frame_future)?;

        debug!("All network updates completed successfully");

        Ok(())
    }

    /// Send a command to all players
    pub async fn send_command(&self, command: NetCommand) -> NetResult<()> {
        let mut command = command;
        if command.execution_frame == 0 {
            // C++ Network.cpp:465-472 / ConnectionManager.cpp:1429-1443:
            // schedule local commands at current logic frame + run-ahead,
            // monotonically non-decreasing so every peer sees them in the future.
            let current_frame = self.frame_manager.read().await.get_current_frame().await;
            let scheduled = {
                let mut sync = self.frame_sync.lock();
                let target = current_frame
                    .saturating_add(sync.run_ahead)
                    .max(sync.last_scheduled_frame);
                sync.last_scheduled_frame = target;
                target
            };
            command.execution_frame = scheduled;
        }
        // The local FrameData copy and every remote copy carry the same id.
        command.stamp_command_id(&self.connection_manager.read().await.command_ids());
        if matches!(
            command.command_type,
            NetCommandType::GameCommand
                | NetCommandType::FrameInfo
                | NetCommandType::PlayerLeave
                | NetCommandType::DestroyPlayer
                | NetCommandType::RunAhead
        ) {
            let frame_manager = self.frame_manager.read().await;
            if let Err(err) = frame_manager.add_command(command.clone()).await {
                debug!("Local command not buffered in FrameData: {}", err);
            }
        }
        let connection_manager = self.connection_manager.read().await;
        let result = connection_manager.broadcast_command(command).await;
        drop(connection_manager);

        if result.is_ok() {
            if let Some(telemetry) = telemetry() {
                telemetry.record_command_processed();
            }
        }

        result
    }

    /// Approximate incoming byte rate.
    pub async fn incoming_bytes_per_second(&self) -> f32 {
        self.rate_for(|metrics| metrics.bytes_received).await
    }

    /// Approximate outgoing byte rate.
    pub async fn outgoing_bytes_per_second(&self) -> f32 {
        self.rate_for(|metrics| metrics.bytes_sent).await
    }

    /// Connect to a remote player and integrate them into synchronization.
    pub async fn connect_player(&self, player_id: u8, addr: SocketAddr) -> NetResult<()> {
        let manager = self.connection_manager.read().await;
        manager
            .add_connection(player_id, addr, self.config.protocol)
            .await?;
        drop(manager);

        self.sync_expected_players().await?;
        Ok(())
    }

    /// Disconnect a remote player.
    /// C++ ConnectionManager.cpp:1672-1712 & DisconnectManager.cpp:521-556:
    /// delete the peer's connection, shrink `expected_players`, and record the
    /// disconnect for replay/UI logging.
    pub async fn disconnect_player(&self, player_id: u8) -> NetResult<()> {
        if player_id == self.config.player_id {
            return Err(NetError::connection("cannot disconnect local player"));
        }

        let current_frame = {
            let fm = self.frame_manager.read().await;
            fm.get_current_frame().await
        };

        let manager = self.connection_manager.read().await;
        if let Some(conn) = manager.get_connection(player_id).await {
            let _ = conn.disconnect_at_frame(current_frame).await;
        }
        let _ = manager.remove_connection(player_id).await;
        drop(manager);

        {
            let fm = self.frame_manager.read().await;
            // C++ DisconnectManager.cpp:208-215 & ConnectionManager.cpp:914-915:
            // mid-game departures keep expecting in-flight commands until
            // current_frame + FRAMES_TO_KEEP + 1 so all peers shrink on the same
            // synchronized frame; frame-0 disconnects remove immediately.
            if current_frame > 0 {
                let frames_to_keep = crate::network_defs::FRAMES_TO_KEEP as u32;
                let _ = fm
                    .schedule_player_quit_at_frame(player_id, current_frame, frames_to_keep)
                    .await;
            } else {
                fm.remove_expected_player(player_id).await;
            }
        }
        {
            let mut state = self.command_state.lock().await;
            let name = state
                .player_names
                .remove(&player_id)
                .unwrap_or_else(|| format!("Player{}", player_id));
            if !state.disconnected_players.iter().any(|(id, _)| *id == player_id) {
                state.disconnected_players.push((player_id, name));
            }
        }

        self.sync_expected_players().await?;
        Ok(())
    }

    /// Reconfigure the run-ahead bounds used by the deterministic lockstep loop.
    pub fn configure_run_ahead(&mut self, min: u32, max: u32) {
        let min = min.max(1);
        let max = max.max(min).min(self.config.max_frames_ahead.max(min));

        {
            let mut sync = self.frame_sync.lock();
            sync.set_bounds(min, max);
        }

        self.config.min_runahead = min;
        self.config.max_run_ahead = max;
    }

    /// Shutdown the network interface
    pub async fn shutdown(&self) -> NetResult<()> {
        info!("Shutting down GameNetwork");
        self.local_connected.store(false, Ordering::SeqCst);

        // Gracefully disconnect all connections
        {
            let mut connection_manager = self.connection_manager.write().await;
            connection_manager.shutdown_all().await?;
        }

        // Shutdown transport
        self.transport.shutdown().await?;

        let mut state = self.command_state.lock().await;
        state
            .player_names
            .retain(|player, _| *player == self.local_player_id);
        state
            .player_load_progress
            .retain(|player, _| *player == self.local_player_id);
        state.file_transfer_map.clear();
        state.file_announcements.clear();
        state.file_progress.clear();

        {
            let mut coordinator = self.disconnect_voting.lock().await;
            coordinator.shutdown().await?;
        }

        if let Some(handle) = self.nat_monitor.lock().take() {
            handle.abort();
        }

        if let Some(helper) = &self.firewall {
            helper.remove_mapping().await;
        }

        Ok(())
    }

    /// Get network statistics
    pub async fn get_stats(&self) -> NetworkStats {
        let connection_manager = self.connection_manager.read().await;
        let connected_players = connection_manager.active_connections().await;
        drop(connection_manager);

        if let Some(telemetry) = telemetry() {
            telemetry.set_active_connections(connected_players);
        }

        let frame_stats = {
            let manager = self.frame_manager.read().await;
            manager.get_stats().await
        };

        let frame_sync_snapshot = {
            let sync = self.frame_sync.lock();
            sync.snapshot(frame_stats.pending_frames)
        };

        let metrics = self.transport.metrics().await;
        NetworkStats {
            connected_players,
            packets_sent: metrics.packets_sent,
            packets_received: metrics.packets_received,
            bytes_sent: metrics.bytes_sent,
            bytes_received: metrics.bytes_received,
            public_address: self.transport.public_address(),
            frame_sync: frame_sync_snapshot,
        }
    }

    /// Public address discovered via NAT traversal (if any).
    pub fn public_address(&self) -> Option<SocketAddr> {
        self.transport.public_address()
    }

    /// Force a refresh of the public address via NAT traversal.
    pub async fn refresh_public_address(&self) -> NetResult<Option<SocketAddr>> {
        self.nat.refresh(&self.transport).await
    }
}

// File transfer progress bridge removed - coordination handled through connection manager

/// Network statistics
#[derive(Debug, Clone)]
pub struct NetworkStats {
    /// Number of currently connected players
    pub connected_players: usize,
    /// Total packets sent
    pub packets_sent: u64,
    /// Total packets received  
    pub packets_received: u64,
    /// Total bytes sent
    pub bytes_sent: u64,
    /// Total bytes received
    pub bytes_received: u64,
    /// Advertised public address if known
    pub public_address: Option<SocketAddr>,
    /// Snapshot of frame synchronization state
    pub frame_sync: FrameSyncSnapshot,
}

#[derive(Default)]
struct NetworkAppState(Mutex<Option<Arc<NetworkInterface>>>);

fn network_app_state() -> Arc<NetworkAppState> {
    game_engine::common::common_services::common_services()
        .application
        .extension(NetworkAppState::default)
}

/// Initialize the per-application network interface
pub async fn init_network(config: NetworkConfig) -> NetResult<()> {
    let interface = Arc::new(NetworkInterface::new(config).await?);
    let state = network_app_state();
    let mut guard = state.0.lock();
    if guard.is_some() {
        return Err(NetError::generic(
            "Network interface already initialized".to_string(),
        ));
    }
    *guard = Some(interface);
    Ok(())
}

/// Install an already-created per-application network interface.
pub fn set_network(interface: Arc<NetworkInterface>) {
    *network_app_state().0.lock() = Some(interface);
}

/// Clear the installed per-application network interface without blocking.
pub fn clear_network() -> Option<Arc<NetworkInterface>> {
    network_app_state().0.lock().take()
}

/// Get the per-application network interface
pub fn get_network() -> Option<Arc<NetworkInterface>> {
    network_app_state().0.lock().clone()
}

/// Shutdown and clear the per-application network interface
pub async fn shutdown_network() -> NetResult<()> {
    let existing = network_app_state().0.lock().take();
    if let Some(network) = existing {
        network.shutdown().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_network_interface_creation() {
        let config = NetworkConfig::default();
        let interface = NetworkInterface::new(config).await.unwrap();

        let stats = interface.get_stats().await;
        assert_eq!(stats.connected_players, 0);
        assert_eq!(stats.packets_sent, 0);
        assert_eq!(stats.packets_received, 0);
        assert!(stats.public_address.is_none());
    }

    #[tokio::test]
    async fn test_global_network_init() {
        let config = NetworkConfig::default();
        init_network(config).await.unwrap();

        let network = get_network().unwrap();
        let stats = network.get_stats().await;
        assert_eq!(stats.connected_players, 0);
        assert!(stats.public_address.is_none());

        shutdown_network().await.unwrap();
    }

    #[tokio::test]
    async fn test_nat_monitor_starts() {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let config = NetworkConfig::default();
        let interface = NetworkInterface::new(config).await.unwrap();

        assert!(interface.nat_monitor.lock().is_some());

        interface.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_two_peer_lockstep_crc_validation_and_self_slug() {
        let _ = rustls::crypto::ring::default_provider().install_default();

        // 1. Cushion-based self-slug pacing (C++ Network.cpp:620-633, 736-778)
        let mut sync = FrameSyncState::new(30, 4, 10);
        let nominal = sync.effective_frame_duration();
        // Low cushion (< 25% of run_ahead = 1.0) extends frame delay up to 2x.
        sync.record_cushion(0.0);
        let slugged = sync.effective_frame_duration();
        assert!(
            slugged > nominal,
            "low cushion must lengthen effective frame duration (nominal={nominal:?}, slugged={slugged:?})"
        );

        // 2. Local player connectivity + CRC validation (match, mismatch, missing peer)
        let mut cfg = NetworkConfig::default();
        cfg.player_id = 0;
        let peer0 = NetworkInterface::new(cfg).await.unwrap();
        assert!(peer0.is_player_connected(0).await);

        // Matching CRCs for local player on frame 0 -> ok
        assert!(peer0.record_and_validate_logic_crc(0, 0, 0xDEAD_BEEF).await);
        assert!(!peer0.saw_crc_mismatch());

        // Add peer 1 as connected endpoint and test mismatch vs match
        let peer1_addr: SocketAddr = "127.0.0.1:19881".parse().unwrap();
        peer0.connect_player(1, peer1_addr).await.unwrap();

        // Both peers report identical CRC on frame 10 -> consistent
        assert!(peer0.record_and_validate_logic_crc(10, 1, 0xCAFE_1234).await);
        assert!(peer0.record_and_validate_logic_crc(10, 0, 0xCAFE_1234).await);
        assert!(!peer0.saw_crc_mismatch());

        // Peer 1 diverges on frame 20 -> immediate desync on first mismatch!
        assert!(peer0.record_and_validate_logic_crc(20, 1, 0xBAD0_0001).await);
        assert!(!peer0.record_and_validate_logic_crc(20, 0, 0xC00D_0001).await);
        assert!(peer0.saw_crc_mismatch());

        // 3. Synchronized PlayerLeave quit-frame grace period
        {
            let fm = peer0.frame_manager.read().await;
            fm.set_expected_players(vec![0, 1]).await;
            let quit_frame = fm.schedule_player_quit(1, 2).await;
            assert!(quit_frame >= 3);
            // Frame 0 (< quit_frame) still expects player 1; player 0 alone is NOT ready
            fm.add_command(NetCommand::new(
                NetCommandType::FrameInfo,
                0,
                0,
                CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                    frame: 0,
                    command_count: 0,
                    checksum: 0,
                }),
            ))
            .await
            .unwrap();
            assert!(!fm.has_ready_frame().await);
            // Frame `quit_frame` (>= quit_frame) completes with player 0 alone
            fm.add_command(NetCommand::new(
                NetCommandType::FrameInfo,
                0,
                quit_frame,
                CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                    frame: quit_frame,
                    command_count: 0,
                    checksum: 0,
                }),
            ))
            .await
            .unwrap();
            let qf = fm.get_frame(quit_frame).await.unwrap();
            assert!(qf.is_complete);
        }

        // 4. Live file transfer 120s stall timeout
        let started_at = NetworkInstant::now();
        {
            let mut state = peer0.command_state.lock().await;
            state.file_announcements.insert(
                42,
                connection::FileAnnouncementState {
                    metadata: file_transfer::FileMetadata {
                        filename: "Maps/Test/Test.map".into(),
                        file_size: 1024,
                        checksum: [0u8; 32],
                        transfer_type: file_transfer::TransferType::Map,
                    },
                    player_mask: 0b11,
                    last_activity: started_at,
                },
            );
        }
        assert!(peer0.expire_stalled_file_transfers_at(started_at).await.is_empty());
        let expired = peer0
            .expire_stalled_file_transfers_at(
                started_at + connection::FILE_TRANSFER_TIMEOUT + Duration::from_secs(1),
            )
            .await;
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].0, 42);

        peer0.shutdown().await.unwrap();
        assert!(!peer0.is_player_connected(0).await);
    }

    #[tokio::test]
    async fn test_exact_frame_info_resend_quit_keep_65_and_disconnect_shrink() {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let mut cfg = NetworkConfig::default();
        cfg.player_id = 0;
        let net = NetworkInterface::new(cfg).await.unwrap();

        let fm = net.frame_manager.read().await;
        fm.set_expected_players(vec![0, 1]).await;

        // 1. cnc-diq5: FrameInfo requires exact count == actual; excess triggers FRAMEDATA_RESEND.
        fm.add_command(NetCommand::new(
            NetCommandType::FrameInfo,
            0,
            5,
            CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                frame: 5,
                command_count: 0,
                checksum: 0,
            }),
        ))
        .await
        .unwrap();
        fm.add_command(NetCommand::new(
            NetCommandType::FrameInfo,
            1,
            5,
            CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                frame: 5,
                command_count: 1,
                checksum: 0,
            }),
        ))
        .await
        .unwrap();
        // 0 commands delivered vs 1 expected -> not ready
        assert!(!fm.get_frame(5).await.unwrap().is_complete);
        // Deliver 2 commands for player 1 (> expected 1) -> excess triggers FRAMEDATA_RESEND & resets peer 1
        for seq in 1..=2 {
            let mut cmd =
                NetCommand::new(NetCommandType::KeepAlive, 1, 5, CommandPayload::KeepAlive);
            cmd.sequence = seq;
            fm.add_command(cmd).await.unwrap();
        }
        assert!(!fm.get_frame(5).await.unwrap().is_complete);
        let resends = fm.take_pending_resend_requests().await;
        assert_eq!(resends, vec![5]);
        // Local player 0's FrameInfo survived the reset; peer 1 was cleared.
        assert_eq!(fm.player_command_count(5, 1).await, 0);

        // 2. cnc-bfx1: schedule_player_quit_at_frame uses execution_frame + FRAMES_TO_KEEP + 1.
        let quit_frame = fm
            .schedule_player_quit_at_frame(1, 10, crate::network_defs::FRAMES_TO_KEEP as u32)
            .await;
        assert_eq!(quit_frame, 10 + 65 + 1);

        // 3. cnc-r7nd: disconnecting peer 1 immediately shrinks expected_players and completes frame 5.
        drop(fm);
        net.disconnect_player(1).await.unwrap();
        {
            let fm = net.frame_manager.read().await;
            assert!(fm.get_frame(5).await.unwrap().is_complete);
        }

        // 4. cnc-7o5j & cnc-ricn: DoAnyMapTransfers succeeds immediately when mask == 0
        // and aborts with false + FileProgressEvent::Failed on transfer timeout.
        assert!(
            net.do_any_map_transfers("Maps/Test.map", 0, 0, false, Duration::from_millis(25))
                .await
        );
        let mut progress_rx = net.subscribe_file_progress();
        assert!(
            !net.do_any_map_transfers("Maps/Test.map", 0, 0b10, false, Duration::from_millis(25))
                .await
        );
        let failed_evt = progress_rx.try_recv().expect("timeout emits FileProgressEvent::Failed");
        assert!(matches!(
            failed_evt.status,
            connection::FileProgressStatus::Failed { .. }
        ));

        net.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_live_two_peer_udp_lockstep_and_chat() {
        let _ = rustls::crypto::ring::default_provider().install_default();

        // Two distinct peers on localhost UDP sockets exchanging real commands & chat.
        let mut cfg0 = NetworkConfig::default();
        cfg0.player_id = 0;
        cfg0.enable_encryption = false;
        cfg0.enable_compression = false;

        let mut cfg1 = NetworkConfig::default();
        cfg1.player_id = 1;
        cfg1.enable_encryption = false;
        cfg1.enable_compression = false;

        let peer0 = NetworkInterface::new(cfg0).await.unwrap();
        let peer1 = NetworkInterface::new(cfg1).await.unwrap();

        peer0
            .transport
            .set_bind_address("127.0.0.1:0".parse().unwrap())
            .unwrap();
        peer1
            .transport
            .set_bind_address("127.0.0.1:0".parse().unwrap())
            .unwrap();
        peer0.transport.bind().await.unwrap();
        peer1.transport.bind().await.unwrap();

        let addr0 = peer0
            .transport
            .local_addr()
            .expect("peer0 bound local address");
        let addr1 = peer1
            .transport
            .local_addr()
            .expect("peer1 bound local address");
        assert_ne!(addr0, addr1);

        peer0.connect_player(1, addr1).await.unwrap();
        peer1.connect_player(0, addr0).await.unwrap();
        peer0.start_game().await.unwrap();
        peer1.start_game().await.unwrap();

        let mut chat_rx1 = peer1.subscribe_chat_events();

        // Peer 0 sends a chat line to peer 1 over live UDP!
        peer0
            .send_chat_message("gg glhf".to_string(), 0b11)
            .await
            .unwrap();

        // Peer 0 and Peer 1 both send synchronized commands (scheduled at 0 + run_ahead = frame 2)
        let target_frame = peer0.run_ahead();
        let cmd0 = NetCommand::game_command(
            0,
            0,
            crate::commands::GameCommandData {
                command_type: 1001,
                target_id: Some(42),
                position: Some((10.0, 0.0, 20.0)),
                parameters: HashMap::new(),
                checksum: 0,
            },
        );
        let cmd1 = NetCommand::game_command(
            1,
            0,
            crate::commands::GameCommandData {
                command_type: 1002,
                target_id: Some(99),
                position: Some((30.0, 0.0, 40.0)),
                parameters: HashMap::new(),
                checksum: 0,
            },
        );
        peer0.send_command(cmd0).await.unwrap();
        peer1.send_command(cmd1).await.unwrap();
        peer0.notify_others_of_new_frame(target_frame).await.unwrap();
        peer1.notify_others_of_new_frame(target_frame).await.unwrap();

        let mut saw_chat = false;
        let mut peer0_frame_cmds = None;
        let mut peer1_frame_cmds = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline
            && !(saw_chat && peer0_frame_cmds.is_some() && peer1_frame_cmds.is_some())
        {
            let _ = peer0.update().await;
            let _ = peer1.update().await;
            if let Ok(ev) = chat_rx1.try_recv() {
                if ev.message == "gg glhf" && ev.player_id == 0 {
                    saw_chat = true;
                }
            }
            for executed in peer0.drain_executed_frames() {
                if executed.frame_number == target_frame {
                    peer0_frame_cmds = Some(
                        executed
                            .commands
                            .iter()
                            .map(|c| (c.player_id, c.command_type))
                            .collect::<Vec<_>>(),
                    );
                }
            }
            for executed in peer1.drain_executed_frames() {
                if executed.frame_number == target_frame {
                    peer1_frame_cmds = Some(
                        executed
                            .commands
                            .iter()
                            .map(|c| (c.player_id, c.command_type))
                            .collect::<Vec<_>>(),
                    );
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert!(saw_chat, "peer1 must receive live UDP chat from peer0");
        let cmds0 = peer0_frame_cmds.expect("peer0 must execute lockstep command frame");
        let cmds1 = peer1_frame_cmds.expect("peer1 must execute lockstep command frame");
        assert_eq!(
            cmds0, cmds1,
            "both peers must execute identical commands in identical canonical order"
        );
        let game_cmds: Vec<_> = cmds0
            .iter()
            .copied()
            .filter(|&(_, ty)| ty == NetCommandType::GameCommand)
            .collect();
        assert_eq!(
            game_cmds,
            vec![
                (0, NetCommandType::GameCommand),
                (1, NetCommandType::GameCommand),
            ]
        );

        peer0.shutdown().await.unwrap();
        peer1.shutdown().await.unwrap();
    }
}
