//! Host SpyDrone special-power residual (SPECIAL_SPY_DRONE).
//!
//! Residual slice (playability):
//! - `DoSpecialPower(SpyDrone)` at a world location spawns `AmericaVehicleSpyDrone`
//!   (OCL `SUPERWEAPON_SpyDrone` CreateObject + CREATE_ABOVE_LOCATION).
//! - Spawn is a selectable stealthed scout (`KindOf::Selectable` + `SpyDroneLocomotor`);
//!   owner vision / shroud-clearing follows the unit, not a timed spawn ping.
//! - SharedSyncedTimer + RequiredScience **SCIENCE_SpyDrone** residual (gated
//!   by `is_special_power_ready_for` / player unlock).
//! - Activate audio residual `SpyDroneCreate`.
//!
//! Fail-closed honesty:
//! - DynamicShroud grow pulse residual closed (0→250 over GrowTime; grid-decal GPU fail-closed)
//! - Not full StealthUpdate continuous rescan matrix / IR FX
//! - Not full SpyDroneLocomotor loft / preferred-height spring path
//! - Shell `playable_claim` stays false; network deferred

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const SPY_DRONE_LOGIC_FPS: f32 = 30.0;

/// Retail OCL SUPERWEAPON_SpyDrone CreateObject residual.
pub const SPY_DRONE_TEMPLATE: &str = "AmericaVehicleSpyDrone";
/// Retail OCL name residual.
pub const SPY_DRONE_OCL: &str = "SUPERWEAPON_SpyDrone";
/// Retail SpecialPower template residual.
pub const SPY_DRONE_SPECIAL_POWER: &str = "SpecialPowerSpyDrone";
/// Retail Enum residual.
pub const SPY_DRONE_SPECIAL_ENUM: &str = "SPECIAL_SPY_DRONE";

/// Retail RequiredScience residual.
pub const SPY_DRONE_REQUIRED_SCIENCE: &str = "SCIENCE_SpyDrone";

/// Retail ReloadTime residual (msec) — SpecialPower.ini = 90000.
pub const SPY_DRONE_RELOAD_MS: u32 = 90_000;
/// 90000 ms → 2700 frames @ 30 FPS.
pub const SPY_DRONE_RELOAD_FRAMES: u32 = 2_700;

/// Retail RadiusCursorRadius / AmericaVehicleSpyDrone VisionRange residual.
pub const SPY_DRONE_VISION_RANGE: f32 = 250.0;
/// Alias for FOW reveal radius residual.
pub const SPY_DRONE_RADIUS: f32 = SPY_DRONE_VISION_RANGE;

/// Retail AmericaVehicleSpyDrone MaxHealth residual.
pub const SPY_DRONE_MAX_HEALTH: f32 = 200.0;

/// Retail SET_NORMAL locomotor residual (`AmericaVehicle.ini` LocomotorSet).
pub const SPY_DRONE_LOCOMOTOR: &str = "SpyDroneLocomotor";
/// Retail SpyDroneLocomotor PreferredHeight residual (host Y-up).
pub const SPY_DRONE_PREFERRED_HEIGHT: f32 = 40.0;
/// Retail SpyDroneLocomotor Speed residual.
pub const SPY_DRONE_LOCOMOTOR_SPEED: f32 = 75.0;

/// DynamicShroudClearingRangeUpdate FinalVision residual.
pub const SPY_DRONE_FINAL_VISION: f32 = 250.0;
/// GrowTime residual msec (instant grow residual).
pub const SPY_DRONE_GROW_TIME_MS: u32 = 1_000;
/// ShrinkDelay residual msec.
pub const SPY_DRONE_SHRINK_DELAY_MS: u32 = 2_000;
/// ShrinkTime residual msec.
pub const SPY_DRONE_SHRINK_TIME_MS: u32 = 1_000;

/// Historical grow+hold+shrink window residual (msec). Living scout vision
/// does not expire on this timer — unit look follows the spawned object.
pub const SPY_DRONE_FOW_DURATION_MS: u32 =
    SPY_DRONE_GROW_TIME_MS + SPY_DRONE_SHRINK_DELAY_MS + SPY_DRONE_SHRINK_TIME_MS;
/// Grow+hold+shrink window frames residual (4000 ms → 120).
pub const SPY_DRONE_FOW_DURATION_FRAMES: u32 = 120;

/// DynamicShroudClearingRangeUpdate StartRadius residual (ShroudClearingRange = 0).
pub const SPY_DRONE_START_RADIUS: f32 = 0.0;
/// GrowTime 1000 ms → 30 frames @ 30 FPS.
pub const SPY_DRONE_GROW_TIME_FRAMES: u32 = 30;
/// GrowInterval 10 ms → 1 frame residual step.
pub const SPY_DRONE_GROW_INTERVAL_FRAMES: u32 = 1;
/// Grow steps to FinalVision (GrowTime/GrowInterval).
pub const SPY_DRONE_GROW_UPDATES_TO_FINAL: u32 = 30;
/// Radius grow rate per residual update toward VisionRange 250.
pub const SPY_DRONE_RADIUS_GROW_RATE: f32 =
    SPY_DRONE_VISION_RANGE / SPY_DRONE_GROW_UPDATES_TO_FINAL as f32;

/// Frame-based DynamicShroudClearingRangeUpdate config for AmericaVehicleSpyDrone.
pub fn spy_drone_dynamic_shroud_config() -> crate::object::dynamic_shroud::DynamicShroudConfig {
    crate::object::dynamic_shroud::DynamicShroudConfig {
        shrink_delay: 60,
        shrink_time: 30,
        grow_delay: 0,
        grow_time: SPY_DRONE_GROW_TIME_FRAMES,
        final_vision: SPY_DRONE_FINAL_VISION,
        change_interval: 0,
        grow_interval: SPY_DRONE_GROW_INTERVAL_FRAMES,
    }
}

/// Scan radius after `update_index` grow pulses (0-based completed updates).
#[inline]
pub fn spy_drone_scan_radius_after_updates(update_index: u32) -> f32 {
    crate::object::dynamic_shroud::applied_range_after_updates(
        spy_drone_dynamic_shroud_config(),
        SPY_DRONE_VISION_RANGE,
        update_index.saturating_add(1),
    )
}

#[inline]
pub fn spy_drone_grow_is_final(update_index: u32) -> bool {
    spy_drone_scan_radius_after_updates(update_index) + 0.001 >= SPY_DRONE_VISION_RANGE
}

/// StealthDetectorUpdate DetectionRate residual msec.
pub const SPY_DRONE_STEALTH_DETECTION_RATE_MS: u32 = 500;

/// Activate audio residual (SpecialPower.ini InitiateAtLocationSound).
pub const SPY_DRONE_ACTIVATE_AUDIO: &str = "SpyDroneCreate";

/// Model residual (W3DModelDraw ConditionState NONE).
pub const SPY_DRONE_MODEL: &str = "AVSpyDrone";

/// Living AmericaVehicleSpyDrone (not slaved Scout/Sentry/Battle drones).
pub fn is_spy_drone_template(template_name: &str) -> bool {
    let n: String = template_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if n.is_empty() {
        return false;
    }
    (n.contains("spydrone") || n.contains("americavehiclespydrone"))
        && !n.contains("scout")
        && !n.contains("sentry")
        && !n.contains("battle")
        && !n.contains("hellfire")
        && !n.contains("hulk")
        && !n.contains("weapon")
        && !n.contains("upgrade")
        && !n.contains("science")
        && !n.contains("specialpower")
}

#[inline]
pub fn spy_drone_duration_ms_to_frames(msec: u32) -> u32 {
    if msec == 0 {
        return 0;
    }
    ((msec as u64 * 30 + 999) / 1000) as u32
}

/// One SpyDrone activation residual record.
#[derive(Debug, Clone)]
pub struct HostSpyDrone {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location: Vec3,
    pub radius: f32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    /// Spawned AmericaVehicleSpyDrone host object id residual.
    pub spawned_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub spawn_ok: bool,
    /// DynamicShroud / stealth-detector residual applied flag.
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    /// DynamicShroudClearingRangeUpdate grow pulse index residual.
    pub grow_index: u32,
    /// Grow pulse still expanding toward VisionRange.
    pub growing: bool,
}

/// Host SpyDrone residual registry.
#[derive(Debug, Default, Clone)]
pub struct HostSpyDroneRegistry {
    next_id: u32,
    activations: Vec<HostSpyDrone>,
    total_activations: u32,
    total_spawns: u32,
    /// DynamicShroud grow pulse applications (honesty).
    pub grow_pulses: u32,
}

impl HostSpyDroneRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn alloc_id(&mut self) -> u32 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    pub fn record_activation(&mut self, act: HostSpyDrone) {
        if act.spawn_ok {
            self.total_spawns = self.total_spawns.saturating_add(1);
        }
        self.total_activations = self.total_activations.saturating_add(1);
        self.activations.push(act);
    }

    pub fn activations(&self) -> u32 {
        self.total_activations
    }

    pub fn spawns(&self) -> u32 {
        self.total_spawns
    }

    pub fn last(&self) -> Option<&HostSpyDrone> {
        self.activations.last()
    }

    pub fn prune_expired(&mut self, frame: u32) {
        self.activations.retain(|a| a.expires_frame > frame);
    }

    pub fn clear(&mut self) {
        self.activations.clear();
        self.next_id = 0;
        self.total_activations = 0;
        self.total_spawns = 0;
        self.grow_pulses = 0;
    }

    pub fn record_grow_pulse(&mut self) {
        self.grow_pulses = self.grow_pulses.saturating_add(1);
    }
    /// Mutable access for grow pulse residual updates.
    pub fn activations_mut(&mut self) -> &mut Vec<HostSpyDrone> {
        &mut self.activations
    }
}

impl HostSpyDroneRegistry {
    pub fn snapshot(&self) -> SpyDroneRegistrySnapshot {
        SpyDroneRegistrySnapshot {
            next_id: self.next_id,
            activations: self.activations.iter().map(capture_scan).collect(),
            total_activations: self.total_activations,
            total_spawns: self.total_spawns,
            grow_pulses: self.grow_pulses,
        }
    }

    pub fn from_snapshot(snapshot: &SpyDroneRegistrySnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            activations: snapshot.activations.iter().map(restore_scan).collect(),
            total_activations: snapshot.total_activations,
            total_spawns: snapshot.total_spawns,
            grow_pulses: snapshot.grow_pulses,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpyDroneRegistrySnapshot {
    pub next_id: u32,
    pub activations: Vec<SpyDroneSnapshot>,
    pub total_activations: u32,
    pub total_spawns: u32,
    pub grow_pulses: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpyDroneSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub spawned_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub spawn_ok: bool,
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    pub grow_index: u32,
    pub growing: bool,
}

fn capture_scan(x: &HostSpyDrone) -> SpyDroneSnapshot {
    SpyDroneSnapshot {
        id: x.id,
        player_id: x.player_id,
        player_mask: x.player_mask,
        location_bits: x.location.to_array().map(f32::to_bits),
        radius_bits: x.radius.to_bits(),
        activate_frame: x.activate_frame,
        expires_frame: x.expires_frame,
        caster_id: x.caster_id,
        spawned_id: x.spawned_id,
        fow_reveal_ok: x.fow_reveal_ok,
        spawn_ok: x.spawn_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        grow_index: x.grow_index,
        growing: x.growing,
    }
}

fn restore_scan(x: &SpyDroneSnapshot) -> HostSpyDrone {
    HostSpyDrone {
        id: x.id,
        player_id: x.player_id,
        player_mask: x.player_mask,
        location: Vec3::from_array(x.location_bits.map(f32::from_bits)),
        radius: f32::from_bits(x.radius_bits),
        activate_frame: x.activate_frame,
        expires_frame: x.expires_frame,
        caster_id: x.caster_id,
        spawned_id: x.spawned_id,
        fow_reveal_ok: x.fow_reveal_ok,
        spawn_ok: x.spawn_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        grow_index: x.grow_index,
        growing: x.growing,
    }
}
