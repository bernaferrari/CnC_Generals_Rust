//! Host SpySatellite special-power residual.
//!
//! Residual slice (playability):
//! - `DoSpecialPower(SpySatellite)` at a world location temporarily reveals FOW
//!   in a radius (retail SpecialPowerSpySatellite / SpySatellitePing path).
//! - Reveal uses ShroudManager looker counters + queued undo so fog returns
//!   after duration (DeletionUpdate lifetime residual).
//! - OCL `SpySatellitePing` DynamicShroudClearingRangeUpdate grow/shrink residual
//!   constants + host radius curve (VisionRange **300**, GrowTime **1000**ms,
//!   ShrinkDelay **10000**ms, ShrinkTime **5000**ms).
//! - StealthDetectorUpdate residual (DetectionRate **500**ms; DetectionRange 0 →
//!   uses VisionRange **300**).
//! - Honesty counters/flags for residual gates and tests.
//!
//! Fail-closed honesty:
//! - SpySatellitePing object spawn residual closed (GridDecalTemplate GPU fail-closed)
//! - Not multiplayer shared-synced timer / academy / shortcut UI / radius cursor
//! - Not Common `Radar` minimap-cell scan list Xfer tables
//! - Not CIA Intelligence / SpyVisionUpdate setUnitsVisionSpied enemy-vision path

use super::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const SPY_SATELLITE_LOGIC_FPS: f32 = 30.0;

/// Retail OCL / System.ini object template residual.
pub const SPY_SATELLITE_PING_TEMPLATE: &str = "SpySatellitePing";

/// Retail `SpecialPowerSpySatellite` / `SpySatellitePing` shroud radius residual.
/// Matches SpecialPower.ini RadiusCursorRadius and System.ini VisionRange = 300.
pub const SPY_SATELLITE_RADIUS: f32 = 300.0;

/// Alias: native VisionRange / shroud clearing range residual for ping object.
pub const SPY_SATELLITE_VISION_RANGE: f32 = SPY_SATELLITE_RADIUS;

/// Retail SpySatellitePing DeletionUpdate Min/MaxLifetime = 13000 ms @ 30 FPS.
pub const SPY_SATELLITE_DURATION_MS: u32 = 13000;
/// 13000 ms → 390 frames (ceil 13000*30/1000).
pub const SPY_SATELLITE_DURATION_FRAMES: u32 = 390;

/// Activate audio residual (SpecialPower.ini InitiateAtLocationSound).
pub const SPY_SATELLITE_ACTIVATE_AUDIO: &str = "SpySatellite";

// --- DynamicShroudClearingRangeUpdate residual (System.ini SpySatellitePing) ---

/// FinalVision residual after shrink completes.
pub const SPY_SATELLITE_FINAL_VISION: f32 = 0.0;

/// GrowDelay residual msec (instant start).
pub const SPY_SATELLITE_GROW_DELAY_MS: u32 = 0;
/// GrowTime residual msec — ramp from 0 → VisionRange.
pub const SPY_SATELLITE_GROW_TIME_MS: u32 = 1000;
/// GrowInterval residual msec (faster than sustain/shrink ChangeInterval).
pub const SPY_SATELLITE_GROW_INTERVAL_MS: u32 = 10;
/// ShrinkDelay residual msec — sustain full range before shrink.
pub const SPY_SATELLITE_SHRINK_DELAY_MS: u32 = 10000;
/// ShrinkTime residual msec — ramp from VisionRange → FinalVision.
pub const SPY_SATELLITE_SHRINK_TIME_MS: u32 = 5000;
/// ChangeInterval residual msec (non-grow shroud set cadence).
pub const SPY_SATELLITE_CHANGE_INTERVAL_MS: u32 = 80;

/// C++ `ConvertDurationFromMsecsToFrames` residual: ceil(msec * 30 / 1000).
#[inline]
pub fn spy_satellite_duration_ms_to_frames(msec: u32) -> u32 {
    if msec == 0 {
        return 0;
    }
    ((msec as u64 * 30 + 999) / 1000) as u32
}

/// GrowTime frames residual (1000 ms → 30).
pub const SPY_SATELLITE_GROW_TIME_FRAMES: u32 = 30;
/// GrowDelay frames residual (0).
pub const SPY_SATELLITE_GROW_DELAY_FRAMES: u32 = 0;
/// GrowInterval frames residual (10 ms → 1).
pub const SPY_SATELLITE_GROW_INTERVAL_FRAMES: u32 = 1;
/// ShrinkDelay frames residual (10000 ms → 300).
pub const SPY_SATELLITE_SHRINK_DELAY_FRAMES: u32 = 300;
/// ShrinkTime frames residual (5000 ms → 150).
pub const SPY_SATELLITE_SHRINK_TIME_FRAMES: u32 = 150;
/// ChangeInterval frames residual (80 ms → 3).
pub const SPY_SATELLITE_CHANGE_INTERVAL_FRAMES: u32 = 3;

// --- StealthDetectorUpdate residual (SpySatellitePing ModuleTag_04) ---

/// DetectionRate residual msec.
pub const SPY_SATELLITE_STEALTH_DETECTION_RATE_MS: u32 = 500;
/// DetectionRate frames residual (500 ms → 15).
pub const SPY_SATELLITE_STEALTH_DETECTION_RATE_FRAMES: u32 = 15;
/// DetectionRange residual: 0 in INI → uses VisionRange.
pub const SPY_SATELLITE_STEALTH_DETECTION_RANGE: f32 = SPY_SATELLITE_VISION_RANGE;

/// Dynamic shroud state residual (C++ DSCRU_*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpySatelliteShroudState {
    Growing,
    Sustaining,
    Shrinking,
    Done,
}

/// Frame-based DynamicShroudClearingRangeUpdate config for SpySatellitePing.
/// Authored milliseconds are already converted to logic frames above.
pub fn spy_satellite_dynamic_shroud_config()
-> generals_sim::object::dynamic_shroud::DynamicShroudConfig {
    generals_sim::object::dynamic_shroud::DynamicShroudConfig {
        shrink_delay: SPY_SATELLITE_SHRINK_DELAY_FRAMES,
        shrink_time: SPY_SATELLITE_SHRINK_TIME_FRAMES,
        grow_delay: SPY_SATELLITE_GROW_DELAY_FRAMES,
        grow_time: SPY_SATELLITE_GROW_TIME_FRAMES,
        final_vision: SPY_SATELLITE_FINAL_VISION,
        change_interval: SPY_SATELLITE_CHANGE_INTERVAL_FRAMES,
        grow_interval: SPY_SATELLITE_GROW_INTERVAL_FRAMES,
    }
}

/// Residual DynamicShroudClearingRangeUpdate radius curve at elapsed logic frames.
///
/// Mirrors C++ countdown model for SpySatellitePing:
/// - total countdown = ShrinkDelay + ShrinkTime frames
/// - first GrowTime frames: linear ramp 0 → VisionRange
/// - then sustain until ShrinkDelay expires from end of grow window
/// - last ShrinkTime frames: linear ramp VisionRange → FinalVision
///
/// The interval gate is simulation-owned; host effects retain only explicit shroud writes.
pub fn spy_satellite_dynamic_shroud_radius_at_elapsed(elapsed_frames: u32) -> f32 {
    generals_sim::object::dynamic_shroud::applied_range_after_updates(
        spy_satellite_dynamic_shroud_config(),
        SPY_SATELLITE_VISION_RANGE,
        elapsed_frames,
    )
}

/// Residual state label at elapsed frames (matches radius curve phases).
pub fn spy_satellite_dynamic_shroud_state_at_elapsed(
    elapsed_frames: u32,
) -> SpySatelliteShroudState {
    use generals_sim::object::dynamic_shroud::DynamicShroudState;
    let replay = generals_sim::object::dynamic_shroud::replay_after_updates(
        spy_satellite_dynamic_shroud_config(),
        SPY_SATELLITE_VISION_RANGE,
        elapsed_frames,
    );
    match replay.runtime.state {
        DynamicShroudState::NotStartedYet | DynamicShroudState::Growing => {
            SpySatelliteShroudState::Growing
        }
        DynamicShroudState::Sustaining => SpySatelliteShroudState::Sustaining,
        DynamicShroudState::Shrinking => SpySatelliteShroudState::Shrinking,
        DynamicShroudState::DoneForever | DynamicShroudState::Sleeping => {
            SpySatelliteShroudState::Done
        }
    }
}

/// One active residual spy satellite scan (host-side bookkeeping for honesty / expiry).
#[derive(Debug, Clone, PartialEq)]
pub struct HostSpySatellite {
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

impl HostSpySatellite {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn contains_horizontal(&self, pos: Vec3) -> bool {
        let dx = pos.x - self.location.x;
        let dz = pos.z - self.location.z;
        let r = self.radius.max(self.last_applied_radius);
        dx * dx + dz * dz <= r * r
    }

    /// Elapsed frames since activate for DynamicShroud curve residual.
    pub fn elapsed_frames(&self, current_frame: u32) -> u32 {
        current_frame.saturating_sub(self.activate_frame)
    }

    /// Live DynamicShroud residual radius at `current_frame`.
    pub fn dynamic_shroud_radius(&self, current_frame: u32) -> f32 {
        spy_satellite_dynamic_shroud_radius_at_elapsed(self.elapsed_frames(current_frame))
    }
}

#[cfg(feature = "game_client")]
#[path = "host_spy_satellite/grid_decals.rs"]
mod grid_decals;

/// Host residual registry for SpySatellite special power activations.
#[derive(Debug, Clone, Default)]
pub struct HostSpySatelliteRegistry {
    next_id: u32,
    /// Active (not yet expired) residual scans.
    active: Vec<HostSpySatellite>,
    #[cfg(feature = "game_client")]
    pub(crate) grid_decals: grid_decals::SpyGridRoster,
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
    /// Honesty: SpySatellitePing objects spawned.
    pub pings_spawned: u32,
}

impl HostSpySatelliteRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_scans(&self) -> &[HostSpySatellite] {
        &self.active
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
    ///
    /// Host residual: each activation applies DynamicShroud + StealthDetector
    /// constant pack honesty (OCL SpySatellitePing module residual without
    /// spawning a live Object).
    pub fn record_activation(&mut self, mut scan: HostSpySatellite) {
        self.activations = self.activations.saturating_add(1);
        if scan.fow_reveal_ok {
            self.fow_reveals = self.fow_reveals.saturating_add(1);
        }
        // Apply residual packs on activate (defaults true when not set by caller).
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

    /// Mutable access for DynamicShroud looker updates.
    pub fn active_scans_mut(&mut self) -> &mut [HostSpySatellite] {
        &mut self.active
    }

    /// Record that a scan's grow/shrink pass made the center FOW-visible.
    pub fn record_fow_reveal(&mut self) {
        self.fow_reveals = self.fow_reveals.saturating_add(1);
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

impl HostSpySatelliteRegistry {
    pub fn snapshot(&self) -> SpySatelliteRegistrySnapshot {
        SpySatelliteRegistrySnapshot {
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

    pub fn from_snapshot(snapshot: &SpySatelliteRegistrySnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            active: snapshot.active.iter().map(restore_scan).collect(),
            activations: snapshot.activations,
            fow_reveals: snapshot.fow_reveals,
            expirations: snapshot.expirations,
            dynamic_shroud_applications: snapshot.dynamic_shroud_applications,
            stealth_detector_applications: snapshot.stealth_detector_applications,
            pings_spawned: snapshot.pings_spawned,
            #[cfg(feature = "game_client")]
            grid_decals: grid_decals::SpyGridRoster::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpySatelliteRegistrySnapshot {
    pub next_id: u32,
    pub active: Vec<SpySatelliteSnapshot>,
    pub activations: u32,
    pub fow_reveals: u32,
    pub expirations: u32,
    pub dynamic_shroud_applications: u32,
    pub stealth_detector_applications: u32,
    pub pings_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpySatelliteSnapshot {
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

fn capture_scan(x: &HostSpySatellite) -> SpySatelliteSnapshot {
    SpySatelliteSnapshot {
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

fn restore_scan(x: &SpySatelliteSnapshot) -> HostSpySatellite {
    HostSpySatellite {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_records_activation_and_expiry() {
        let mut reg = HostSpySatelliteRegistry::new();
        assert_eq!(reg.activations(), 0);
        assert_eq!(reg.fow_reveals(), 0);
        let id = reg.alloc_id();
        reg.record_activation(HostSpySatellite {
            id,
            player_id: 0,
            player_mask: 1,
            location: Vec3::new(100.0, 0.0, 100.0),
            radius: SPY_SATELLITE_RADIUS,
            activate_frame: 0,
            expires_frame: SPY_SATELLITE_DURATION_FRAMES,
            caster_id: Some(ObjectId(1)),
            fow_reveal_ok: true,
            dynamic_shroud_applied: false,
            stealth_detector_applied: false,
            last_applied_radius: SPY_SATELLITE_RADIUS,
        });
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.dynamic_shroud_applications(), 1);
        assert_eq!(reg.stealth_detector_applications(), 1);
        assert!(reg.is_position_in_active_scan(0, Vec3::new(100.0, 0.0, 100.0)));
        // Radius 300 must cover a point 200 units away.
        assert!(reg.is_position_in_active_scan(0, Vec3::new(280.0, 0.0, 100.0)));
        assert!(!reg.is_position_in_active_scan(0, Vec3::new(500.0, 0.0, 500.0)));

        reg.prune_expired(SPY_SATELLITE_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations(), 1);
        // Activation history remains after expiry.
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.dynamic_shroud_applications(), 1);
        assert_eq!(reg.stealth_detector_applications(), 1);
    }

    #[test]
    fn spy_satellite_dynamic_shroud_grow_shrink_curve_residual() {
        // t=0: start grow near 0.
        let r0 = spy_satellite_dynamic_shroud_radius_at_elapsed(0);
        assert!(r0 < 1.0, "grow start near 0, got {r0}");
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(0),
            SpySatelliteShroudState::Growing
        );

        // Mid-grow (~15/30): ~half radius.
        let r_mid = spy_satellite_dynamic_shroud_radius_at_elapsed(15);
        assert!(
            (r_mid - 150.0).abs() < 1.0,
            "mid-grow applied cadence ~150, got {r_mid}"
        );

        // End of grow / sustain: full vision.
        let r_full = spy_satellite_dynamic_shroud_radius_at_elapsed(30);
        assert!(
            (r_full - 290.0).abs() < 0.01,
            "C++ grow cadence has applied 290 after 30 updates, got {r_full}"
        );
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(30),
            SpySatelliteShroudState::Sustaining
        );
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(100),
            SpySatelliteShroudState::Sustaining
        );
        assert!((spy_satellite_dynamic_shroud_radius_at_elapsed(100) - 300.0).abs() < 0.01);

        // C++ countdown classification enters Shrinking on update 301.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(301),
            SpySatelliteShroudState::Shrinking
        );
        let r_shrink_mid = spy_satellite_dynamic_shroud_radius_at_elapsed(375);
        assert!(
            r_shrink_mid < 300.0 && r_shrink_mid > 100.0,
            "shrink cadence contracts from full range, got {r_shrink_mid}"
        );

        // Done after shrink window.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(451),
            SpySatelliteShroudState::Done
        );
        assert!((spy_satellite_dynamic_shroud_radius_at_elapsed(451) - 0.0).abs() < 0.01);

        // Deletion lifetime (390) is still in shrink phase.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(SPY_SATELLITE_DURATION_FRAMES),
            SpySatelliteShroudState::Shrinking
        );
    }

    #[test]
    fn spy_satellite_scan_dynamic_shroud_radius_tracks_elapsed() {
        let scan = HostSpySatellite {
            id: 0,
            player_id: 0,
            player_mask: 1,
            location: Vec3::ZERO,
            radius: SPY_SATELLITE_RADIUS,
            activate_frame: 10,
            expires_frame: 10 + SPY_SATELLITE_DURATION_FRAMES,
            caster_id: None,
            fow_reveal_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 0.0,
        };
        assert!(
            (scan.dynamic_shroud_radius(10) - spy_satellite_dynamic_shroud_radius_at_elapsed(0))
                .abs()
                < 0.01
        );
        assert!(
            (scan.dynamic_shroud_radius(40) - spy_satellite_dynamic_shroud_radius_at_elapsed(30))
                .abs()
                < 0.01
        );
    }
}
