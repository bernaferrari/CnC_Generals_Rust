//! Frame-based deterministic networking system
//!
//! This module implements the deterministic networking system used by RTS games
//! to ensure all players stay synchronized. Commands are organized by execution
//! frame and processed in a deterministic order.
//!
//! # Synchronous vs Async Frame Execution
//!
//! The module provides two frame execution models:
//! - **Synchronous** (`sync_manager`): Matches C++ exactly, no async/await, deterministic
//! - **Async** (this file): Legacy async implementation for network I/O
//!
//! For deterministic RTS gameplay, use the synchronous model from `sync_manager`.

use crate::commands::{NetCommand, NetCommandType};
use crate::error::{NetworkError, NetworkResult};
use crate::observability::telemetry;
use crate::time::NetworkInstant;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use tracing::{error, info, trace, warn};

pub mod buffer;
pub mod crc;
pub mod frame_data;
pub mod frame_data_manager;
pub mod frame_metrics;
pub mod metrics;
pub mod sync_manager;
pub mod synchronization;
pub mod validation;

pub use buffer::{FrameBuffer, FrameReadyState};
pub use crc::{CRC, CRCValidator, FrameCRC, GameStateCRC};
pub use metrics::{FrameMetrics, MetricsSnapshot};
pub use sync_manager::{
    FRAME_DATA_LENGTH, FRAME_TIME_MS, FrameData as SyncFrameData,
    FrameDataManager as SyncFrameDataManager, FrameDataReturnType, KEEPALIVE_INTERVAL_FRAMES,
    MAX_FRAMES_AHEAD, SyncFrameExecutor, TARGET_FPS,
};

/// Frame data containing all commands for a specific game frame
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameData {
    /// Frame number
    pub frame_number: u32,
    /// All commands for this frame, organized by player
    pub player_commands: HashMap<u8, Vec<NetCommand>>,
    /// Advertised expected command counts from each player's `FrameInfo` packet
    /// (C++ FrameData.cpp:82-111).
    #[serde(default)]
    pub expected_player_command_counts: HashMap<u8, u16>,
    /// Frame timestamp
    pub timestamp: DateTime<Utc>,
    /// Frame checksum for validation
    pub checksum: u32,
    /// Total number of commands in frame
    pub total_commands: usize,
    /// Frame is complete (all expected players submitted)
    pub is_complete: bool,
    /// Frame has been executed
    pub is_executed: bool,
}

impl FrameData {
    /// Create new frame data
    pub fn new(frame_number: u32) -> Self {
        Self {
            frame_number,
            player_commands: HashMap::new(),
            expected_player_command_counts: HashMap::new(),
            timestamp: Utc::now(),
            checksum: 0,
            total_commands: 0,
            is_complete: false,
            is_executed: false,
        }
    }

    /// Add command to frame
    pub fn add_command(&mut self, command: NetCommand) -> NetworkResult<()> {
        // Validate command frame number matches
        if command.execution_frame != self.frame_number {
            return Err(NetworkError::frame_sync(format!(
                "command frame {} doesn't match frame data {}",
                command.execution_frame, self.frame_number
            )));
        }

        // C++ ConnectionManager.cpp:784-795: FrameInfo advertises the expected
        // command count for this player on this frame; it is not itself a game command.
        if command.command_type == NetCommandType::FrameInfo {
            if let crate::commands::CommandPayload::FrameInfo(info) = &command.payload {
                self.expected_player_command_counts
                    .insert(command.player_id, info.command_count);
                return Ok(());
            }
        }

        // Add to player's command list (dedup only true duplicate IDs)
        let player_commands = self
            .player_commands
            .entry(command.player_id)
            .or_insert_with(Vec::new);
        if !command.id.is_nil()
            && player_commands
                .iter()
                .any(|existing| existing.command_type == command.command_type && existing.id == command.id)
        {
            return Ok(());
        }
        player_commands.push(command);

        // Update totals
        self.total_commands += 1;

        // Sort commands by sequence number for deterministic execution
        player_commands.sort_by_key(|cmd| (cmd.sequence, cmd.id));

        Ok(())
    }

    /// Get all commands for a player in this frame
    pub fn get_player_commands(&self, player_id: u8) -> Vec<NetCommand> {
        self.player_commands
            .get(&player_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Get all commands in C++ canonical NetCommandList order:
    /// `(command_type, player_id, command_id, sequence)` (`NetCommandList.cpp:104-311`).
    pub fn get_all_commands_ordered(&self) -> Vec<NetCommand> {
        let mut all_commands = Vec::new();

        for player_id in 0..crate::config::MAX_PLAYERS {
            if let Some(commands) = self.player_commands.get(&player_id) {
                for command in commands {
                    all_commands.push(command.clone());
                }
            }
        }

        all_commands.sort_by_key(|cmd| {
            (
                cmd.command_type as u8,
                cmd.player_id,
                cmd.id.as_u128(),
                cmd.sequence,
            )
        });

        all_commands
    }

    /// Check if frame is ready for execution
    pub fn is_ready_for_execution(&self, expected_players: &[u8]) -> bool {
        if self.is_executed {
            return false;
        }

        // C++ FrameData.cpp:82-111: every expected player must have advertised
        // its FrameInfo command count for this frame AND delivered the EXACT
        // count (`m_commandCount == m_frameCommandCount`). Excess commands
        // indicate corrupted/stale frame data and trigger FRAMEDATA_RESEND.
        expected_players.iter().all(|&player_id| {
            self.expected_player_command_counts
                .get(&player_id)
                .is_some_and(|&expected_count| {
                    let actual = self.player_commands.get(&player_id).map_or(0, Vec::len);
                    actual == usize::from(expected_count)
                })
        })
    }

    /// C++ FrameData.cpp:95-111: detect when any expected player delivered more
    /// commands than advertised in `FrameInfo` (`m_commandCount > m_frameCommandCount`),
    /// which requires resetting other players' frame data and requesting `FRAMEDATA_RESEND`.
    pub fn has_excess_commands(&self, expected_players: &[u8]) -> bool {
        if self.is_executed {
            return false;
        }
        expected_players.iter().any(|&player_id| {
            self.expected_player_command_counts
                .get(&player_id)
                .is_some_and(|&expected_count| {
                    let actual = self.player_commands.get(&player_id).map_or(0, Vec::len);
                    actual > usize::from(expected_count)
                })
        })
    }

    /// C++ ConnectionManager.cpp:1545-1560 (`requestFrameDataResend`): clear
    /// every other player's commands and expected counts on this frame while
    /// keeping the local player's own commands intact.
    pub fn reset_other_players(&mut self, local_player_id: u8) {
        self.player_commands.retain(|&pid, _| pid == local_player_id);
        self.expected_player_command_counts
            .retain(|&pid, _| pid == local_player_id);
        self.is_complete = false;
    }

    /// Check if player sent at least a keepalive for this frame
    fn has_keepalive_from_player(&self, player_id: u8) -> bool {
        if let Some(commands) = self.player_commands.get(&player_id) {
            commands
                .iter()
                .any(|cmd| matches!(cmd.command_type, NetCommandType::KeepAlive))
        } else {
            false
        }
    }

    /// Mark frame as complete
    pub fn mark_complete(&mut self) {
        self.is_complete = true;
        self.calculate_checksum();
    }

    /// Mark frame as executed
    pub fn mark_executed(&mut self) {
        self.is_executed = true;
    }

    /// Calculate deterministic checksum
    fn calculate_checksum(&mut self) {
        // Create deterministic representation for checksum
        let mut data = Vec::new();

        // Add frame number
        data.extend_from_slice(&self.frame_number.to_le_bytes());

        // Add commands in deterministic order
        for command in self.get_all_commands_ordered() {
            // Add key command data
            data.extend_from_slice(&(command.command_type as u8).to_le_bytes());
            data.extend_from_slice(&command.player_id.to_le_bytes());
            data.extend_from_slice(&command.sequence.to_le_bytes());

            // Add payload hash (simplified)
            let payload_size = command.payload.size();
            data.extend_from_slice(&payload_size.to_le_bytes());
        }

        // Calculate CRC32
        self.checksum = crc32fast::hash(&data);
    }

    /// Validate frame checksum
    pub fn validate_checksum(&self) -> bool {
        let mut temp_frame = self.clone();
        temp_frame.calculate_checksum();
        temp_frame.checksum == self.checksum
    }

    /// Get frame statistics
    pub fn get_stats(&self) -> FrameStats {
        let mut player_command_counts = HashMap::new();
        for (&player_id, commands) in &self.player_commands {
            player_command_counts.insert(player_id, commands.len());
        }

        FrameStats {
            frame_number: self.frame_number,
            total_commands: self.total_commands,
            player_command_counts,
            checksum: self.checksum,
            is_complete: self.is_complete,
            is_executed: self.is_executed,
            timestamp: self.timestamp,
        }
    }
}

/// Frame statistics
#[derive(Debug, Clone, Default)]
pub struct FrameStats {
    pub frame_number: u32,
    pub total_commands: usize,
    pub player_command_counts: HashMap<u8, usize>,
    pub checksum: u32,
    pub is_complete: bool,
    pub is_executed: bool,
    pub timestamp: DateTime<Utc>,
}

/// Mutable frame-tracking state, guarded as one bundle.
#[derive(Debug, Default)]
struct FrameManagerState {
    /// Current game frame
    current_frame: u32,

    /// Local player ID whose frame data is preserved across FRAMEDATA_RESEND resets.
    local_player_id: u8,

    /// Frame data storage (frame_number -> FrameData)
    frames: BTreeMap<u32, FrameData>,

    /// Expected players for frame synchronization
    expected_players: Vec<u8>,

    /// C++ ConnectionManager.cpp:906-940: synchronized quit frame per leaving
    /// player (`execution_frame + FRAMES_TO_KEEP + 1`); in-flight commands before
    /// `quit_frame` continue to be accepted and awaited.
    player_quit_frames: HashMap<u8, u32>,

    /// Frame execution queue
    execution_queue: VecDeque<u32>,

    /// Pending C++ `FRAMEDATA_RESEND` requests queued when `actual > expected`.
    pending_resend_frames: VecDeque<u32>,

    /// Statistics
    stats: FrameManagerStats,

    /// Timestamp of the last executed frame
    last_frame_exec: Option<NetworkInstant>,
}

/// Frame data manager handles frame synchronization and execution
pub struct FrameDataManager {
    /// Configuration
    config: FrameManagerConfig,

    /// THREAD: single bundle for all mutable frame-tracking state. The manager is
    /// published behind the frozen shared-wrapper spelling used by
    /// `connection/mod.rs`, so several tasks can hold the outer read guard and
    /// call the `&self` methods concurrently; this lock serializes those short,
    /// synchronous critical sections. It is never held across an `.await` —
    /// frame execution drops the guard before invoking the executor and
    /// re-locks afterwards.
    state: Mutex<FrameManagerState>,

    /// Callback for frame execution
    frame_executor: Option<Arc<dyn FrameExecutor + Send + Sync>>,

    /// Execution task handle
    execution_task: Option<tokio::task::JoinHandle<()>>,
}

/// Frame manager configuration
#[derive(Debug, Clone)]
pub struct FrameManagerConfig {
    /// Maximum frames to keep in history
    pub max_frames_ahead: u32,
    /// Minimum run-ahead frames
    pub min_runahead: u32,
    /// Maximum frame history to keep
    pub max_frame_history: u32,
    /// Frame timeout in milliseconds
    pub frame_timeout_ms: u64,
    /// Enable frame validation
    pub enable_validation: bool,
    /// Target frames per second
    pub target_fps: u32,
}

impl Default for FrameManagerConfig {
    fn default() -> Self {
        Self {
            max_frames_ahead: 10,
            min_runahead: 2,
            max_frame_history: 100,
            frame_timeout_ms: 5000,
            enable_validation: true,
            target_fps: 30,
        }
    }
}

/// Frame manager statistics
#[derive(Debug, Clone, Default)]
pub struct FrameManagerStats {
    /// Total frames processed
    pub frames_processed: u64,
    /// Frames skipped due to timeout
    pub frames_skipped: u64,
    /// Frame sync errors
    pub sync_errors: u64,
    /// Average frame processing time
    pub avg_frame_time_ms: f64,
    /// Current frame rate
    pub current_fps: f64,
    /// Frames waiting for execution
    pub pending_frames: usize,
}

/// Trait for executing frames (object-safe version)
#[async_trait]
pub trait FrameExecutor: Send + Sync {
    /// Execute a frame with all its commands
    async fn execute_frame(&self, frame_data: &FrameData) -> NetworkResult<()>;

    /// Handle frame execution error
    async fn handle_frame_error(&self, frame_number: u32, error: NetworkError);
}

impl FrameDataManager {
    /// Create new frame data manager
    pub fn new(max_frames_ahead: u32, min_runahead: u32) -> Self {
        let config = FrameManagerConfig {
            max_frames_ahead,
            min_runahead,
            ..Default::default()
        };

        Self {
            config,
            state: Mutex::new(FrameManagerState::default()),
            frame_executor: None,
            execution_task: None,
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, FrameManagerState> {
        self.state
            .lock()
            .expect("FrameDataManager state lock poisoned")
    }

    /// Reset all frame tracking state
    pub async fn reset(&mut self) -> NetworkResult<()> {
        info!("Resetting frame data manager");

        {
            let mut state = self.lock_state();
            state.frames.clear();
            state.execution_queue.clear();
            state.pending_resend_frames.clear();
            state.player_quit_frames.clear();
            state.current_frame = 0;
            state.stats = FrameManagerStats::default();
        }

        if let Some(handle) = self.execution_task.take() {
            if !handle.is_finished() {
                handle.abort();
            }
        }

        Ok(())
    }

    /// Set frame executor
    pub fn set_frame_executor(&mut self, executor: Arc<dyn FrameExecutor + Send + Sync>) {
        self.frame_executor = Some(executor);
    }

    /// Update the target frames-per-second budget used for scheduling.
    pub fn set_target_fps(&mut self, target_fps: u32) {
        self.config.target_fps = target_fps.max(1);
    }

    /// Ensure a frame record exists for the provided number.
    pub async fn ensure_frame(&self, frame_number: u32) {
        let mut state = self.lock_state();
        state
            .frames
            .entry(frame_number)
            .or_insert_with(|| FrameData::new(frame_number));
    }

    /// Ensure a contiguous window of frames exists in the buffer.
    pub async fn ensure_future_window(&self, start: u32, end: u32) {
        if start > end {
            return;
        }

        let mut state = self.lock_state();
        for frame in start..=end {
            state
                .frames
                .entry(frame)
                .or_insert_with(|| FrameData::new(frame));
        }
    }

    /// Set expected players
    pub async fn set_expected_players(&self, players: Vec<u8>) {
        let player_count = players.len();
        let mut state = self.lock_state();
        state.expected_players = players;
        info!("Set expected players: {:?}", state.expected_players);
        if player_count > 0 {
            let current = state.current_frame;
            let expected = Self::expected_players_for_frame(&state, current);
            if let Some(frame_data) = state.frames.get_mut(&current) {
                if !frame_data.is_complete && frame_data.is_ready_for_execution(&expected) {
                    frame_data.mark_complete();
                }
            }
            Self::enqueue_ready_current_frame(&mut state);
        }
        drop(state);
        if let Some(telemetry) = telemetry() {
            telemetry.set_active_players(player_count);
        }
    }

    /// Set local player ID preserved during `FRAMEDATA_RESEND` resets.
    pub fn set_local_player_id(&self, local_player_id: u8) {
        self.lock_state().local_player_id = local_player_id;
    }

    /// Drain pending `FRAMEDATA_RESEND` frame numbers queued on excess command counts.
    pub async fn take_pending_resend_requests(&self) -> Vec<u32> {
        let mut state = self.lock_state();
        state.pending_resend_frames.drain(..).collect()
    }

    /// C++ ConnectionManager.cpp:1545-1560 (`requestFrameDataResend`): reset
    /// every other player's commands on `frame_number` and queue a resend request.
    pub async fn request_frame_data_resend(&self, frame_number: u32) {
        let mut state = self.lock_state();
        let local_id = state.local_player_id;
        if let Some(frame_data) = state.frames.get_mut(&frame_number) {
            frame_data.reset_other_players(local_id);
        }
        state.execution_queue.retain(|&f| f != frame_number);
        if !state.pending_resend_frames.contains(&frame_number) {
            state.pending_resend_frames.push_back(frame_number);
        }
    }

    /// Immediately remove a disconnected player from `expected_players`
    /// (`ConnectionManager.cpp:1672-1712`) and re-evaluate buffered frame readiness
    /// so remaining peers never stall waiting on a departed player.
    pub async fn remove_expected_player(&self, player_id: u8) {
        let mut state = self.lock_state();
        state.expected_players.retain(|&pid| pid != player_id);
        state.player_quit_frames.remove(&player_id);
        let frame_numbers: Vec<u32> = state.frames.keys().copied().collect();
        for frame_num in frame_numbers {
            let expected = Self::expected_players_for_frame(&state, frame_num);
            if !expected.is_empty() {
                if let Some(frame_data) = state.frames.get_mut(&frame_num) {
                    if !frame_data.is_executed && frame_data.is_ready_for_execution(&expected) {
                        frame_data.mark_complete();
                    }
                }
            }
        }
        Self::enqueue_ready_current_frame(&mut state);
    }

    /// Schedule a player's synchronized quit frame (`current_frame + frames_to_keep + 1`,
    /// matching C++ ConnectionManager.cpp:906-940). Commands from this player for
    /// frames `< quit_frame` remain expected and accepted; frames `>= quit_frame`
    /// no longer wait on them.
    pub async fn schedule_player_quit(&self, player_id: u8, frames_to_keep: u32) -> u32 {
        let current = self.lock_state().current_frame;
        self.schedule_player_quit_at_frame(player_id, current, frames_to_keep)
            .await
    }

    /// C++ ConnectionManager.cpp:914-915: schedule `quit_frame` relative to the
    /// synchronized `PLAYERLEAVE` command's execution frame (`execution_frame + FRAMES_TO_KEEP + 1`).
    pub async fn schedule_player_quit_at_frame(
        &self,
        player_id: u8,
        execution_frame: u32,
        frames_to_keep: u32,
    ) -> u32 {
        let mut state = self.lock_state();
        let base_frame = execution_frame.max(state.current_frame);
        let quit_frame = base_frame
            .saturating_add(frames_to_keep)
            .saturating_add(1);
        state.player_quit_frames.insert(player_id, quit_frame);
        let frame_numbers: Vec<u32> = state
            .frames
            .keys()
            .copied()
            .filter(|&f| f >= quit_frame)
            .collect();
        for frame_num in frame_numbers {
            let expected = Self::expected_players_for_frame(&state, frame_num);
            if let Some(frame_data) = state.frames.get_mut(&frame_num) {
                if !frame_data.is_complete && frame_data.is_ready_for_execution(&expected) {
                    frame_data.mark_complete();
                }
            }
        }
        Self::enqueue_ready_current_frame(&mut state);
        quit_frame
    }

    fn expected_players_for_frame(state: &FrameManagerState, frame_number: u32) -> Vec<u8> {
        state
            .expected_players
            .iter()
            .copied()
            .filter(|pid| {
                state
                    .player_quit_frames
                    .get(pid)
                    .map_or(true, |&quit_frame| frame_number < quit_frame)
            })
            .collect()
    }

    /// Add command to appropriate frame
    pub async fn add_command(&self, command: NetCommand) -> NetworkResult<()> {
        let frame_number = command.execution_frame;

        let mut state = self.lock_state();

        // Validate frame number
        let current_frame = state.current_frame;
        if frame_number < current_frame {
            return Err(NetworkError::frame_sync(format!(
                "command frame {} is in the past (current: {})",
                frame_number, current_frame
            )));
        }

        if frame_number > current_frame + self.config.max_frames_ahead {
            return Err(NetworkError::frame_sync(format!(
                "command frame {} is too far in future (max: {})",
                frame_number,
                current_frame + self.config.max_frames_ahead
            )));
        }

        // Get or create frame data
        state
            .frames
            .entry(frame_number)
            .or_insert_with(|| FrameData::new(frame_number));

        let mut needs_resend = false;
        {
            let expected_players = Self::expected_players_for_frame(&state, frame_number);
            let local_id = state.local_player_id;
            let frame_data = state
                .frames
                .get_mut(&frame_number)
                .expect("frame entry was just inserted");

            frame_data.add_command(command)?;

            // C++ FrameData.cpp:82-111 & ConnectionManager.cpp:1545-1560:
            // if a player delivered more commands than advertised in FrameInfo,
            // reset every other player's frame data and request FRAMEDATA_RESEND.
            if frame_data.has_excess_commands(&expected_players) {
                frame_data.reset_other_players(local_id);
                needs_resend = true;
            } else if frame_data.is_ready_for_execution(&expected_players) && !frame_data.is_executed {
                frame_data.mark_complete();
            }
        }

        if needs_resend {
            state.execution_queue.retain(|&f| f != frame_number);
            if !state.pending_resend_frames.contains(&frame_number) {
                state.pending_resend_frames.push_back(frame_number);
            }
        }

        // Enqueue the current frame (and any consecutive already-completed
        // future frames that became current — fixes run-ahead lockstep stall).
        Self::enqueue_ready_current_frame(&mut state);

        trace!("Added command to frame {}", frame_number);
        Ok(())
    }

    /// Push `state.current_frame` onto `execution_queue` whenever it is complete,
    /// unexecuted, and not yet queued (C++ FrameDataManager.cpp:80-92).
    fn enqueue_ready_current_frame(state: &mut FrameManagerState) {
        let current = state.current_frame;
        if let Some(frame_data) = state.frames.get(&current) {
            if frame_data.is_complete
                && !frame_data.is_executed
                && !state.execution_queue.contains(&current)
            {
                state.execution_queue.push_back(current);
            }
        }
    }

    /// Return true when at least one frame is queued for execution.
    pub async fn has_ready_frame(&self) -> bool {
        let mut state = self.lock_state();
        Self::enqueue_ready_current_frame(&mut state);
        !state.execution_queue.is_empty()
    }

    /// Get frame data
    pub async fn get_frame(&self, frame_number: u32) -> Option<FrameData> {
        let state = self.lock_state();
        state.frames.get(&frame_number).cloned()
    }

    /// Update frame manager (call regularly)
    pub async fn update(&self) -> NetworkResult<()> {
        self.update_paced(true).await
    }

    /// Update frame manager while honoring C++ `Network::timeForNewFrame()` pacing.
    /// When `allow_execute` is false (e.g. during cushion-based self-slug),
    /// ready frames stay queued until the scaled frame interval elapses.
    pub async fn update_paced(&self, allow_execute: bool) -> NetworkResult<()> {
        if allow_execute {
            self.execute_ready_frames().await?;
        }

        // Clean up old frames
        self.cleanup_old_frames().await;

        // Update statistics
        self.update_statistics().await;

        Ok(())
    }

    /// Execute frames that are ready
    async fn execute_ready_frames(&self) -> NetworkResult<()> {
        let mut executed_count = 0;

        loop {
            let frame_to_execute = self.lock_state().execution_queue.front().cloned();

            if let Some(frame_number) = frame_to_execute {
                // Get frame data
                let frame_data = self.lock_state().frames.get(&frame_number).cloned();

                if let Some(mut frame_data) = frame_data {
                    if frame_data.is_complete && !frame_data.is_executed {
                        // Execute the frame
                        if let Some(executor) = &self.frame_executor {
                            let execute_start = NetworkInstant::now();
                            match executor.execute_frame(&frame_data).await {
                                Ok(()) => {
                                    if let Some(telemetry) = telemetry() {
                                        telemetry.record_frame_processed(execute_start.elapsed());
                                    }
                                    frame_data.mark_executed();

                                    let mut state = self.lock_state();

                                    // Update frame data in storage
                                    state.frames.insert(frame_number, frame_data);

                                    // Remove from execution queue
                                    state.execution_queue.pop_front();

                                    // Update current frame and promote any future frame that completed ahead
                                    state.current_frame = frame_number + 1;
                                    Self::enqueue_ready_current_frame(&mut state);

                                    let elapsed_ms =
                                        execute_start.elapsed().as_secs_f64() * 1000.0;
                                    state.stats.frames_processed += 1;
                                    let processed = state.stats.frames_processed as f64;
                                    state.stats.avg_frame_time_ms = if processed <= 1.0 {
                                        elapsed_ms
                                    } else {
                                        ((state.stats.avg_frame_time_ms * (processed - 1.0))
                                            + elapsed_ms)
                                            / processed
                                    };
                                    let now = NetworkInstant::now();
                                    let prev_exec = state.last_frame_exec;
                                    if let Some(prev) = prev_exec {
                                        let delta = now.duration_since(prev).as_secs_f64();
                                        if delta > 0.0 {
                                            state.stats.current_fps = 1.0 / delta;
                                        }
                                    }
                                    state.last_frame_exec = Some(now);

                                    executed_count += 1;
                                    trace!("Executed frame {}", frame_number);
                                }
                                Err(e) => {
                                    error!("Failed to execute frame {}: {}", frame_number, e);
                                    executor.handle_frame_error(frame_number, e).await;

                                    // Remove failed frame from queue
                                    self.lock_state().execution_queue.pop_front();
                                }
                            }
                        } else {
                            warn!("No frame executor set, skipping frame {}", frame_number);
                            break;
                        }
                    } else {
                        // Frame not ready yet
                        break;
                    }
                } else {
                    error!("Frame {} not found for execution", frame_number);

                    // Remove missing frame from queue
                    self.lock_state().execution_queue.pop_front();
                }
            } else {
                // No frames to execute
                break;
            }

            // Limit executions per update
            if executed_count >= 10 {
                break;
            }
        }

        Ok(())
    }

    /// Clean up old frame data
    async fn cleanup_old_frames(&self) {
        let mut state = self.lock_state();
        let cutoff_frame = state
            .current_frame
            .saturating_sub(self.config.max_frame_history);

        state
            .frames
            .retain(|&frame_number, _| frame_number >= cutoff_frame);
    }

    /// Update statistics
    async fn update_statistics(&self) {
        let mut state = self.lock_state();

        // Update pending frames count
        state.stats.pending_frames = state.execution_queue.len();
    }

    /// Force frame execution (for timeout situations)
    pub async fn force_execute_frame(&self, frame_number: u32) -> NetworkResult<()> {
        warn!("Force executing frame {} due to timeout", frame_number);

        let mut state = self.lock_state();

        let mut queue_frame = false;
        if let Some(frame_data) = state.frames.get_mut(&frame_number) {
            if !frame_data.is_complete {
                frame_data.mark_complete();
                queue_frame = true;
            }
        }

        if queue_frame {
            // Add to execution queue
            state.execution_queue.push_back(frame_number);
        }

        // Update statistics
        state.stats.frames_skipped += 1;

        Ok(())
    }

    /// Get current frame number
    pub async fn get_current_frame(&self) -> u32 {
        self.lock_state().current_frame
    }

    /// Snapshot command count and checksum for a specific frame, if present.
    pub async fn frame_info(&self, frame_number: u32) -> Option<(u16, u32)> {
        let state = self.lock_state();
        state.frames.get(&frame_number).map(|frame| {
            let command_count = frame.total_commands.min(u16::MAX as usize) as u16;
            (command_count, frame.checksum)
        })
    }

    /// Count of non-FrameInfo commands queued by `player_id` for `frame_number`.
    /// Matches C++ `FrameData::getCommandCount()` used by `sendLocalCommandCount`.
    pub async fn player_command_count(&self, frame_number: u32, player_id: u8) -> u16 {
        let state = self.lock_state();
        state
            .frames
            .get(&frame_number)
            .and_then(|frame| frame.player_commands.get(&player_id))
            .map_or(0, |cmds| cmds.len().min(u16::MAX as usize) as u16)
    }

    /// Current measured frames-per-second value.
    pub async fn current_fps(&self) -> f64 {
        self.lock_state().stats.current_fps
    }

    /// Get frame manager statistics
    pub async fn get_stats(&self) -> FrameManagerStats {
        self.lock_state().stats.clone()
    }

    /// Get frame history for debugging
    pub async fn get_frame_history(&self, count: usize) -> Vec<FrameStats> {
        let state = self.lock_state();
        let current_frame = state.current_frame;

        let mut history = Vec::new();
        for i in 0..count {
            let frame_number = current_frame.saturating_sub(i as u32);
            if let Some(frame_data) = state.frames.get(&frame_number) {
                history.push(frame_data.get_stats());
            }
        }

        history
    }

    /// Validate frame checksums
    pub async fn validate_frame_checksums(&self) -> NetworkResult<()> {
        if !self.config.enable_validation {
            return Ok(());
        }

        let state = self.lock_state();
        let current_frame = state.current_frame;

        // Validate recent frames
        for i in 0..10 {
            let frame_number = current_frame.saturating_sub(i);
            if let Some(frame_data) = state.frames.get(&frame_number) {
                if frame_data.is_complete && !frame_data.validate_checksum() {
                    return Err(NetworkError::frame_sync(format!(
                        "checksum validation failed for frame {}",
                        frame_number
                    )));
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{CommandPayload, GameCommandData};
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_frame_data_creation() {
        let frame = FrameData::new(100);
        assert_eq!(frame.frame_number, 100);
        assert_eq!(frame.total_commands, 0);
        assert!(!frame.is_complete);
        assert!(!frame.is_executed);
    }

    #[tokio::test]
    async fn test_frame_command_addition() {
        let mut frame = FrameData::new(100);

        let command = NetCommand::new(
            NetCommandType::GameCommand,
            0,
            100,
            CommandPayload::GameCommand(GameCommandData {
                command_type: 1,
                target_id: None,
                position: None,
                parameters: HashMap::new(),
                checksum: 0,
            }),
        );

        frame.add_command(command).unwrap();
        assert_eq!(frame.total_commands, 1);
        assert_eq!(frame.get_player_commands(0).len(), 1);
    }

    #[tokio::test]
    async fn test_frame_manager_creation() {
        let manager = FrameDataManager::new(10, 2);
        assert_eq!(manager.config.max_frames_ahead, 10);
        assert_eq!(manager.config.min_runahead, 2);

        let current_frame = manager.get_current_frame().await;
        assert_eq!(current_frame, 0);
    }

    #[tokio::test]
    async fn test_frame_checksum_validation() {
        let mut frame = FrameData::new(100);

        // Add some commands
        for player_id in 0..2 {
            let command = NetCommand::new(
                NetCommandType::KeepAlive,
                player_id,
                100,
                CommandPayload::KeepAlive,
            );
            frame.add_command(command).unwrap();
        }

        frame.mark_complete();

        // Checksum should be valid after calculation
        assert!(frame.validate_checksum());

        // Modify payload and checksum should be invalid
        if let Some(commands) = frame.player_commands.get_mut(&0) {
            if let Some(command) = commands.first_mut() {
                command.sequence = command.sequence.wrapping_add(1);
            }
        }
        assert!(!frame.validate_checksum());
    }

    #[test]
    fn test_frame_manager_config() {
        let config = FrameManagerConfig::default();
        assert_eq!(config.target_fps, 30);
        assert!(config.enable_validation);
        assert_eq!(config.max_frame_history, 100);
    }

    #[tokio::test]
    async fn test_frame_info_command_count_gates_readiness_and_idle_frame() {
        let mut frame = FrameData::new(10);
        // Player 0 advertises 2 commands; player 1 advertises 0 (idle frame).
        frame
            .add_command(NetCommand::new(
                NetCommandType::FrameInfo,
                0,
                10,
                CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                    frame: 10,
                    command_count: 2,
                    checksum: 0,
                }),
            ))
            .unwrap();
        frame
            .add_command(NetCommand::new(
                NetCommandType::FrameInfo,
                1,
                10,
                CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                    frame: 10,
                    command_count: 0,
                    checksum: 0,
                }),
            ))
            .unwrap();
        assert!(!frame.is_ready_for_execution(&[0, 1]));

        // First command from player 0 is NOT enough yet (expected 2).
        frame
            .add_command(NetCommand::game_command(
                0,
                10,
                GameCommandData {
                    command_type: 1,
                    target_id: None,
                    position: None,
                    parameters: HashMap::new(),
                    checksum: 0,
                },
            ))
            .unwrap();
        assert!(!frame.is_ready_for_execution(&[0, 1]));

        // Second command from player 0 satisfies FrameInfo count == 2; player 1 idle (0).
        frame
            .add_command(NetCommand::game_command(
                0,
                10,
                GameCommandData {
                    command_type: 2,
                    target_id: None,
                    position: None,
                    parameters: HashMap::new(),
                    checksum: 0,
                },
            ))
            .unwrap();
        assert!(frame.is_ready_for_execution(&[0, 1]));
    }

    #[tokio::test]
    async fn test_future_frame_completed_ahead_executes_when_current_advances() {
        struct CountingExecutor(Arc<std::sync::atomic::AtomicU32>);
        #[async_trait]
        impl FrameExecutor for CountingExecutor {
            async fn execute_frame(&self, _frame: &FrameData) -> NetworkResult<()> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
            async fn handle_frame_error(&self, _frame_number: u32, _error: NetworkError) {}
        }

        let mut manager = FrameDataManager::new(10, 2);
        manager.set_expected_players(vec![0, 1]).await;
        let executed = Arc::new(std::sync::atomic::AtomicU32::new(0));
        manager.set_frame_executor(Arc::new(CountingExecutor(executed.clone())));

        // Complete future frame 1 BEFORE frame 0 completes (run-ahead case).
        for p in [0u8, 1] {
            manager
                .add_command(NetCommand::new(
                    NetCommandType::FrameInfo,
                    p,
                    1,
                    CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                        frame: 1,
                        command_count: 0,
                        checksum: 0,
                    }),
                ))
                .await
                .unwrap();
        }
        assert!(!manager.has_ready_frame().await);

        // Now complete frame 0: BOTH frame 0 and already-complete frame 1 must execute.
        for p in [0u8, 1] {
            manager
                .add_command(NetCommand::new(
                    NetCommandType::FrameInfo,
                    p,
                    0,
                    CommandPayload::FrameInfo(crate::commands::FrameInfoData {
                        frame: 0,
                        command_count: 0,
                        checksum: 0,
                    }),
                ))
                .await
                .unwrap();
        }
        assert!(manager.has_ready_frame().await);
        manager.update().await.unwrap();
        assert_eq!(executed.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(manager.get_current_frame().await, 2);
    }
}
