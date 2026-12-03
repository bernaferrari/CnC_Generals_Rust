//! Host RadarScan / RadarVanScan special-power residual.
//!
//! Residual slice (playability):
//! - `DoSpecialPower(RadarScan)` at a world location temporarily reveals FOW
//!   in a radius (retail SpecialPowerRadarVanScan / RadarVanPing path).
//! - Reveal uses ShroudManager looker counters + queued undo so fog returns
//!   after duration (DeletionUpdate lifetime residual).
//! - OCL `RadarVanPing` DynamicShroudClearingRangeUpdate shrink residual
//!   (VisionRange **150**, ShrinkDelay **7500**ms, ShrinkTime **2500**ms,
//!   ChangeInterval **50**ms; no grow params → instant full range residual).
//! - StealthDetectorUpdate residual (DetectionRate **500**ms; DetectionRange 0 →
//!   uses VisionRange **150**).
//! - Honesty counters/flags for residual gates and tests.
//!
//! Fail-closed honesty:
//! - RadarVanPing object spawn residual closed (grid decal GPU fail-closed)
//! - Not multiplayer shared-synced timer / academy / shortcut UI parity
//! - Not Common `Radar` minimap-cell scan list Xfer tables

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const RADAR_SCAN_LOGIC_FPS: f32 = 30.0;

/// Retail OCL / System.ini object template residual.
pub const RADAR_VAN_PING_TEMPLATE: &str = "RadarVanPing";

/// Retail `SpecialPowerRadarVanScan` / `RadarVanPing` shroud radius residual.
/// Matches SpecialPower.ini RadiusCursorRadius and System.ini VisionRange.
pub const RADAR_SCAN_RADIUS: f32 = 150.0;

/// Alias: native VisionRange residual for RadarVanPing.
pub const RADAR_SCAN_VISION_RANGE: f32 = RADAR_SCAN_RADIUS;

/// Retail RadarVanPing DeletionUpdate Min/MaxLifetime = 10000 ms @ 30 FPS.
pub const RADAR_SCAN_DURATION_MS: u32 = 10000;
/// 10000 ms → 300 frames.
pub const RADAR_SCAN_DURATION_FRAMES: u32 = 300;

/// Activate audio residual (SpecialPower.ini InitiateAtLocationSound).
pub const RADAR_SCAN_ACTIVATE_AUDIO: &str = "RadarVanScan";

// --- DynamicShroudClearingRangeUpdate residual (System.ini RadarVanPing) ---

/// FinalVision residual after shrink completes.
pub const RADAR_SCAN_FINAL_VISION: f32 = 0.0;

/// GrowTime residual msec — RadarVanPing omits grow fields (default 0 → instant full).
pub const RADAR_SCAN_GROW_TIME_MS: u32 = 0;
/// ShrinkDelay residual msec.
pub const RADAR_SCAN_SHRINK_DELAY_MS: u32 = 7500;
/// ShrinkTime residual msec.
pub const RADAR_SCAN_SHRINK_TIME_MS: u32 = 2500;
/// ChangeInterval residual msec.
pub const RADAR_SCAN_CHANGE_INTERVAL_MS: u32 = 50;

/// C++ `ConvertDurationFromMsecsToFrames` residual: ceil(msec * 30 / 1000).
#[inline]
pub fn radar_scan_duration_ms_to_frames(msec: u32) -> u32 {
    if msec == 0 {
        return 0;
    }
    ((msec as u64 * 30 + 999) / 1000) as u32
}

/// GrowTime frames residual (0 → instant full range).
pub const RADAR_SCAN_GROW_TIME_FRAMES: u32 = 0;
/// ShrinkDelay frames residual (7500 ms → 225).
pub const RADAR_SCAN_SHRINK_DELAY_FRAMES: u32 = 225;
/// ShrinkTime frames residual (2500 ms → 75).
pub const RADAR_SCAN_SHRINK_TIME_FRAMES: u32 = 75;
/// ChangeInterval frames residual (50 ms → 2).
pub const RADAR_SCAN_CHANGE_INTERVAL_FRAMES: u32 = 2;

// --- StealthDetectorUpdate residual (RadarVanPing ModuleTag_04) ---

/// DetectionRate residual msec.
pub const RADAR_SCAN_STEALTH_DETECTION_RATE_MS: u32 = 500;
/// DetectionRate frames residual (500 ms → 15).
pub const RADAR_SCAN_STEALTH_DETECTION_RATE_FRAMES: u32 = 15;
/// DetectionRange residual: 0 in INI → uses VisionRange.
pub const RADAR_SCAN_STEALTH_DETECTION_RANGE: f32 = RADAR_SCAN_VISION_RANGE;

/// Dynamic shroud state residual for RadarVanPing (shrink-only curve).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadarScanShroudState {
    Sustaining,
    Shrinking,
    Done,
}

/// Frame-based DynamicShroudClearingRangeUpdate config for RadarVanPing.
pub fn radar_scan_dynamic_shroud_config() -> crate::object::dynamic_shroud::DynamicShroudConfig {
    crate::object::dynamic_shroud::DynamicShroudConfig {
        shrink_delay: RADAR_SCAN_SHRINK_DELAY_FRAMES,
        shrink_time: RADAR_SCAN_SHRINK_TIME_FRAMES,
        grow_delay: 0,
        grow_time: RADAR_SCAN_GROW_TIME_FRAMES,
        final_vision: RADAR_SCAN_FINAL_VISION,
        change_interval: RADAR_SCAN_CHANGE_INTERVAL_FRAMES,
        grow_interval: 0,
    }
}

/// Residual DynamicShroudClearingRangeUpdate radius curve at elapsed logic frames.
///
/// RadarVanPing has no grow params → residual starts at full VisionRange,
/// sustains until ShrinkDelay, then ramps to FinalVision over ShrinkTime.
///
/// The interval gate is simulation-owned; host effects retain only explicit shroud writes.
pub fn radar_scan_dynamic_shroud_radius_at_elapsed(elapsed_frames: u32) -> f32 {
    if elapsed_frames == 0 {
        // Activation performs the initial native/full-radius reveal before the
        // first module update; replayed module applications begin next frame.
        return RADAR_SCAN_VISION_RANGE;
    }
    crate::object::dynamic_shroud::applied_range_after_updates(
        radar_scan_dynamic_shroud_config(),
        RADAR_SCAN_VISION_RANGE,
        elapsed_frames,
    )
}

/// Residual state label at elapsed frames.
pub fn radar_scan_dynamic_shroud_state_at_elapsed(elapsed_frames: u32) -> RadarScanShroudState {
    use crate::object::dynamic_shroud::DynamicShroudState;
    let replay = crate::object::dynamic_shroud::replay_after_updates(
        radar_scan_dynamic_shroud_config(),
        RADAR_SCAN_VISION_RANGE,
        elapsed_frames,
    );
    match replay.runtime.state {
        DynamicShroudState::NotStartedYet
        | DynamicShroudState::Growing
        | DynamicShroudState::Sustaining => RadarScanShroudState::Sustaining,
        DynamicShroudState::Shrinking => RadarScanShroudState::Shrinking,
        DynamicShroudState::DoneForever | DynamicShroudState::Sleeping => {
            RadarScanShroudState::Done
        }
    }
}

/// One active residual radar scan (host-side bookkeeping for honesty / expiry).
#[derive(Debug, Clone, PartialEq)]
pub struct HostRadarScan {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location: Vec3,
    pub radius: f32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    /// True after ShroudManager confirmed center cell visible for player.
    pub fow_reveal_ok: bool,
    /// True when DynamicShroud residual constants were applied on activate.
    pub dynamic_shroud_applied: bool,
    /// True when StealthDetector residual was applied on activate.
    pub stealth_detector_applied: bool,
    /// Last radius actually pushed to ShroudManager looker counters.
    pub last_applied_radius: f32,
}

impl HostRadarScan {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn contains_horizontal(&self, pos: Vec3) -> bool {
        let dx = pos.x - self.location.x;
        let dz = pos.z - self.location.z;
        let r = self.radius.max(self.last_applied_radius);
        dx * dx + dz * dz <= r * r
    }

    pub fn elapsed_frames(&self, current_frame: u32) -> u32 {
        current_frame.saturating_sub(self.activate_frame)
    }

    pub fn dynamic_shroud_radius(&self, current_frame: u32) -> f32 {
        radar_scan_dynamic_shroud_radius_at_elapsed(self.elapsed_frames(current_frame))
    }
}

/// Host residual registry for RadarScan special power activations.
#[derive(Debug, Clone, Default)]
pub struct HostRadarScanRegistry {
    next_id: u32,
    /// Active (not yet expired) residual scans.
    active: Vec<HostRadarScan>,
    /// Total activations (honesty).
    pub activations: u32,
    /// Activations that observably cleared FOW at the scan center.
    pub fow_reveals: u32,
    /// Scans that have expired (undo applied or tracked past expires_frame).
    pub expirations: u32,
    /// DynamicShroud residual applications on activate (honesty).
    pub dynamic_shroud_applications: u32,
    /// StealthDetector residual applications on activate (honesty).
    pub stealth_detector_applications: u32,
    /// Honesty: RadarVanPing objects spawned.
    pub pings_spawned: u32,
}

impl HostRadarScanRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_scans(&self) -> &[HostRadarScan] {
        &self.active
    }

    pub fn active_scans_mut(&mut self) -> &mut [HostRadarScan] {
        &mut self.active
    }

    pub fn activations(&self) -> u32 {
        self.activations
    }

    pub fn fow_reveals(&self) -> u32 {
        self.fow_reveals
    }

    pub fn expirations(&self) -> u32 {
        self.expirations
    }

    pub fn dynamic_shroud_applications(&self) -> u32 {
        self.dynamic_shroud_applications
    }

    pub fn stealth_detector_applications(&self) -> u32 {
        self.stealth_detector_applications
    }

    /// Record a successful residual activation.
    pub fn record_activation(&mut self, mut scan: HostRadarScan) {
        self.activations = self.activations.saturating_add(1);
        if scan.fow_reveal_ok {
            self.fow_reveals = self.fow_reveals.saturating_add(1);
        }
        if !scan.dynamic_shroud_applied {
            scan.dynamic_shroud_applied = true;
        }
        if !scan.stealth_detector_applied {
            scan.stealth_detector_applied = true;
        }
        if scan.dynamic_shroud_applied {
            self.dynamic_shroud_applications = self.dynamic_shroud_applications.saturating_add(1);
        }
        if scan.stealth_detector_applied {
            self.stealth_detector_applications =
                self.stealth_detector_applications.saturating_add(1);
        }
        self.active.push(scan);
    }

    /// Drop expired bookkeeping entries (shroud undo is handled separately).
    pub fn prune_expired(&mut self, current_frame: u32) {
        let before = self.active.len();
        self.active.retain(|s| !s.is_expired(current_frame));
        let removed = before.saturating_sub(self.active.len()) as u32;
        self.expirations = self.expirations.saturating_add(removed);
    }

    /// Allocate the next residual scan id.
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn record_ping_spawn(&mut self) {
        self.pings_spawned = self.pings_spawned.saturating_add(1);
    }

    /// True if any active residual scan covers `pos` for `player_id`.
    pub fn is_position_in_active_scan(&self, player_id: u32, pos: Vec3) -> bool {
        self.active
            .iter()
            .any(|s| s.player_id == player_id && s.contains_horizontal(pos))
    }
}

impl HostRadarScanRegistry {
    pub fn snapshot(&self) -> RadarScanRegistrySnapshot {
        RadarScanRegistrySnapshot {
            next_id: self.next_id,
            active: self.active.iter().map(capture_scan).collect(),
            activations: self.activations,
            fow_reveals: self.fow_reveals,
            expirations: self.expirations,
            dynamic_shroud_applications: self.dynamic_shroud_applications,
            stealth_detector_applications: self.stealth_detector_applications,
            pings_spawned: self.pings_spawned,
        }
    }

    pub fn from_snapshot(snapshot: &RadarScanRegistrySnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            active: snapshot.active.iter().map(restore_scan).collect(),
            activations: snapshot.activations,
            fow_reveals: snapshot.fow_reveals,
            expirations: snapshot.expirations,
            dynamic_shroud_applications: snapshot.dynamic_shroud_applications,
            stealth_detector_applications: snapshot.stealth_detector_applications,
            pings_spawned: snapshot.pings_spawned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RadarScanRegistrySnapshot {
    pub next_id: u32,
    pub active: Vec<RadarScanSnapshot>,
    pub activations: u32,
    pub fow_reveals: u32,
    pub expirations: u32,
    pub dynamic_shroud_applications: u32,
    pub stealth_detector_applications: u32,
    pub pings_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarScanSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    pub last_applied_radius_bits: u32,
}

fn capture_scan(x: &HostRadarScan) -> RadarScanSnapshot {
    RadarScanSnapshot {
        id: x.id,
        player_id: x.player_id,
        player_mask: x.player_mask,
        location_bits: x.location.to_array().map(f32::to_bits),
        radius_bits: x.radius.to_bits(),
        activate_frame: x.activate_frame,
        expires_frame: x.expires_frame,
        caster_id: x.caster_id,
        fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius_bits: x.last_applied_radius.to_bits(),
    }
}

fn restore_scan(x: &RadarScanSnapshot) -> HostRadarScan {
    HostRadarScan {
        id: x.id,
        player_id: x.player_id,
        player_mask: x.player_mask,
        location: Vec3::from_array(x.location_bits.map(f32::from_bits)),
        radius: f32::from_bits(x.radius_bits),
        activate_frame: x.activate_frame,
        expires_frame: x.expires_frame,
        caster_id: x.caster_id,
        fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius: f32::from_bits(x.last_applied_radius_bits),
    }
}
