//! Timed fog reveals for RadarVanPing and SpySatellitePing.
//! Each power owns an independent registry and supplies its own radius curve.

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Retail OCL / System.ini object template residual.
pub const RADAR_VAN_PING_TEMPLATE: &str = "RadarVanPing";

/// Retail `SpecialPowerRadarVanScan` / `RadarVanPing` shroud radius residual.
/// Matches SpecialPower.ini RadiusCursorRadius and System.ini VisionRange.
pub const RADAR_SCAN_RADIUS: f32 = 150.0;

/// Alias: native VisionRange residual for RadarVanPing.
pub const RADAR_SCAN_VISION_RANGE: f32 = RADAR_SCAN_RADIUS;

/// 10000 ms → 300 frames.
pub const RADAR_SCAN_DURATION_FRAMES: u32 = 300;

/// Activate audio residual (SpecialPower.ini InitiateAtLocationSound).
pub const RADAR_SCAN_ACTIVATE_AUDIO: &str = "RadarVanScan";

// --- DynamicShroudClearingRangeUpdate residual (System.ini RadarVanPing) ---

/// FinalVision residual after shrink completes.
pub const RADAR_SCAN_FINAL_VISION: f32 = 0.0;

/// GrowTime frames residual (0 → instant full range).
pub const RADAR_SCAN_GROW_TIME_FRAMES: u32 = 0;
/// ShrinkDelay frames residual (7500 ms → 225).
pub const RADAR_SCAN_SHRINK_DELAY_FRAMES: u32 = 225;
/// ShrinkTime frames residual (2500 ms → 75).
pub const RADAR_SCAN_SHRINK_TIME_FRAMES: u32 = 75;
/// ChangeInterval frames residual (50 ms → 2).
pub const RADAR_SCAN_CHANGE_INTERVAL_FRAMES: u32 = 2;

// --- StealthDetectorUpdate residual (RadarVanPing ModuleTag_04) ---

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

/// A reveal is visible to the issuing player or any player in the shared mask.
pub fn scan_center_visible(
    shroud: &super::ShroudManager,
    player_id: u32,
    mask: u32,
    center: &Vec3,
) -> bool {
    let mut remaining = mask | (1 << player_id.min(31));
    while remaining != 0 {
        if shroud.is_position_visible(remaining.trailing_zeros(), center) {
            return true;
        }
        remaining &= remaining - 1;
    }
    false
}

#[derive(Debug, Clone, PartialEq)]
pub struct RevealScan {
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

impl RevealScan {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn contains_horizontal(&self, pos: Vec3) -> bool {
        let dx = pos.x - self.location.x;
        let dz = pos.z - self.location.z;
        let radius = self.radius.max(self.last_applied_radius);
        dx * dx + dz * dz <= radius * radius
    }

    pub fn elapsed_frames(&self, current_frame: u32) -> u32 {
        current_frame.saturating_sub(self.activate_frame)
    }

    pub fn dynamic_shroud_radius(&self, frame: u32, curve: impl FnOnce(u32) -> f32) -> f32 {
        curve(self.elapsed_frames(frame))
    }

    fn center(&self) -> Vec3 {
        Vec3::new(self.location.x, self.location.z, self.location.y)
    }
}

/// Owns the scans and counters for one power in one match.
#[derive(Debug, Clone, Default)]
pub struct RevealScanRegistry {
    next_id: u32,
    /// Active scans in activation order.
    active: Vec<RevealScan>,
    /// Total activations.
    pub activations: u32,
    /// Activations that observably cleared FOW at the scan center.
    pub fow_reveals: u32,
    /// Scans that have expired (undo applied or tracked past expires_frame).
    pub expirations: u32,
    /// DynamicShroud residual applications on activate.
    pub dynamic_shroud_applications: u32,
    /// StealthDetector residual applications on activate.
    pub stealth_detector_applications: u32,
    /// Ping objects spawned.
    pub pings_spawned: u32,
}

impl RevealScanRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_scans(&self) -> &[RevealScan] {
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

    pub fn record_activation(&mut self, mut scan: RevealScan) {
        self.activations = self.activations.saturating_add(1);
        if scan.fow_reveal_ok {
            self.fow_reveals = self.fow_reveals.saturating_add(1);
        }
        scan.dynamic_shroud_applied = true;
        scan.stealth_detector_applied = true;
        self.dynamic_shroud_applications = self.dynamic_shroud_applications.saturating_add(1);
        self.stealth_detector_applications = self.stealth_detector_applications.saturating_add(1);
        self.active.push(scan);
    }

    /// DynamicShroudClearingRangeUpdate::update changes the looker counts only
    /// when the radius changes. Keep the authored order for overlapping scans.
    pub fn apply_radii(
        &mut self,
        shroud: &mut super::ShroudManager,
        frame: u32,
        curve: fn(u32) -> f32,
    ) {
        for scan in &mut self.active {
            let old = scan.last_applied_radius;
            let new = scan.dynamic_shroud_radius(frame, curve);
            if (new - old).abs() > 0.01 {
                let center = scan.center();
                if old > 0.01 {
                    shroud.undo_shroud_reveal(&center, old, scan.player_mask);
                }
                if new > 0.01 {
                    shroud.do_shroud_reveal(&center, new, scan.player_mask);
                }
            }
            scan.last_applied_radius = new;
            scan.radius = new;
        }
    }

    /// Satellites start at radius zero. Observe all centers after the growth
    /// pass, before removing expired scans, and count a reveal only once.
    pub fn confirm_reveals(&mut self, shroud: &super::ShroudManager) {
        for scan in &mut self.active {
            if !scan.fow_reveal_ok
                && scan.radius > 0.01
                && scan_center_visible(shroud, scan.player_id, scan.player_mask, &scan.center())
            {
                scan.fow_reveal_ok = true;
                self.fow_reveals = self.fow_reveals.saturating_add(1);
            }
        }
    }

    pub fn expire(&mut self, shroud: &mut super::ShroudManager, frame: u32) {
        for scan in &self.active {
            if scan.is_expired(frame) && scan.last_applied_radius > 0.01 {
                shroud.undo_shroud_reveal(
                    &scan.center(),
                    scan.last_applied_radius,
                    scan.player_mask,
                );
            }
        }
        self.prune_expired(frame);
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

impl RevealScanRegistry {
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

fn capture_scan(x: &RevealScan) -> RadarScanSnapshot {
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

fn restore_scan(x: &RadarScanSnapshot) -> RevealScan {
    RevealScan {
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
    fn overlapping_scans_reveal_once_and_release_only_the_expired_footprint() {
        let mut shroud = crate::shroud::ShroudManager::new();
        shroud
            .init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 10.)
            .unwrap();
        let mut scans = RevealScanRegistry::new();
        let center = Vec3::new(75., 85., 0.);
        for id in 0..2 {
            scans.record_activation(RevealScan {
                id,
                player_id: 0,
                player_mask: 1 << 3,
                location: Vec3::new(65. + 30. * id as f32, 0., 85.),
                radius: 0.,
                activate_frame: 0,
                expires_frame: 2 + id,
                caster_id: None,
                fow_reveal_ok: false,
                dynamic_shroud_applied: false,
                stealth_detector_applied: false,
                last_applied_radius: 0.,
            });
        }
        for frame in 1..=3 {
            scans.apply_radii(&mut shroud, frame, |_| 25.);
            scans.confirm_reveals(&shroud);
            scans.expire(&mut shroud, frame);
            assert_eq!(scans.fow_reveals(), 2);
            assert_eq!(scans.expirations(), frame - 1);
            let visible = |x| shroud.is_position_visible(3, &Vec3::new(x, 85., 0.));
            assert_eq!(visible(45.), frame < 2, "first scan only");
            assert_eq!(visible(center.x), frame < 3, "overlapping region");
            assert_eq!(visible(115.), frame < 3, "second scan only");
            assert!(!shroud.is_position_visible(0, &center));
        }
    }

    #[test]
    fn scan_without_reveal_applies_both_effects_and_preserves_saturated_counts() {
        let mut registry = RevealScanRegistry::new();
        registry.activations = u32::MAX;
        registry.dynamic_shroud_applications = u32::MAX;
        registry.record_activation(RevealScan {
            id: 0,
            player_id: 0,
            player_mask: 1,
            location: Vec3::ZERO,
            radius: RADAR_SCAN_RADIUS,
            activate_frame: 0,
            expires_frame: RADAR_SCAN_DURATION_FRAMES,
            caster_id: None,
            fow_reveal_ok: false,
            dynamic_shroud_applied: false,
            stealth_detector_applied: true,
            last_applied_radius: RADAR_SCAN_RADIUS + 1.0,
        });
        let scan = &registry.active_scans()[0];
        assert!(scan.dynamic_shroud_applied && scan.stealth_detector_applied);
        assert!(scan.contains_horizontal(Vec3::new(scan.last_applied_radius, 500.0, 0.0)));
        assert_eq!(registry.activations(), u32::MAX);
        assert_eq!(registry.fow_reveals(), 0);
        assert_eq!(registry.dynamic_shroud_applications(), u32::MAX);
        assert_eq!(registry.stealth_detector_applications(), 1);
        let saved = registry.snapshot();
        assert_eq!(RevealScanRegistry::from_snapshot(&saved).snapshot(), saved);
    }
}
