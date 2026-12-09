//! Host CIA Intelligence / SpyVision special-power residual.
//!
//! Residual slice (playability):
//! - `DoSpecialPower(CiaIntelligence)` temporarily spies on all enemy units
//!   (retail SuperweaponCIAIntelligence / SpyVisionUpdate setUnitsVisionSpied).
//! - For each enemy unit: mark vision-spied and temporarily reveal FOW at
//!   the unit's current position using residual vision radius (sight_range).
//!   Does **not** mark DETECTED / destalth (C++ setUnitsVisionSpied).
//! - Fog returns after BaseDuration (undo lookers); vision-spied marks clear.
//! - Honesty counters/flags for residual gates and tests.
//!
//! Wave 66 residual pack (retail SpecialPower.ini / FactionBuilding.ini):
//! - SuperweaponCIAIntelligence ReloadTime **300000**ms → **9000**f,
//!   Enum SPECIAL_CIA_INTELLIGENCE, ShortcutPower **Yes**,
//!   AcademyClassify ACT_SUPERPOWER, InitiateSound CIAIntelligenceActivate.
//! - SpyVisionSpecialPower BaseDuration **30000**ms → **900**f,
//!   BonusDurationPerCaptured **10000**ms → **300**f,
//!   MaxDuration **240000**ms → **7200**f.
//! - Default FOW vision radius residual **150**.
//!
//! Fail-closed honesty:
//! - BonusDurationPerCaptured from caster ContainModule count residual closed
//! - Not full SpyVisionUpdate module timers / upgrade mux / self-powered path
//! - Not per-kindof SpyOnKindof filter / sabotage-disable matrix
//! - Not multiplayer shared-synced timer / academy / shortcut UI parity
//! - Not Common Player::setUnitsVisionSpied full OBJECT_REGISTRY iteration

use super::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const CIA_INTELLIGENCE_LOGIC_FPS: f32 = 30.0;

/// Retail SuperweaponCIAIntelligence template residual.
pub const CIA_INTELLIGENCE_SPECIAL_POWER: &str = "SuperweaponCIAIntelligence";
/// Retail SpecialPower enum residual.
pub const CIA_INTELLIGENCE_ENUM: &str = "SPECIAL_CIA_INTELLIGENCE";
/// Retail AcademyClassify residual.
pub const CIA_INTELLIGENCE_ACADEMY_CLASSIFY: &str = "ACT_SUPERPOWER";
/// Retail ShortcutPower residual.
pub const CIA_INTELLIGENCE_SHORTCUT_POWER: bool = true;

/// Retail SuperweaponCIAIntelligence ReloadTime residual (msec).
pub const CIA_INTELLIGENCE_RELOAD_MS: u32 = 300_000;
/// ReloadTime 300000ms → 9000 frames @ 30 FPS.
pub const CIA_INTELLIGENCE_RELOAD_FRAMES: u32 = 9000;

/// Retail SpyVisionSpecialPower BaseDuration residual (msec).
pub const CIA_INTELLIGENCE_BASE_DURATION_MS: u32 = 30_000;
/// Retail SpyVisionSpecialPower BaseDuration = 30000 ms @ 30 FPS → 900 frames.
pub const CIA_INTELLIGENCE_DURATION_FRAMES: u32 = 900;
/// Retail BonusDurationPerCaptured residual (msec).
pub const CIA_INTELLIGENCE_BONUS_DURATION_PER_CAPTURED_MS: u32 = 10_000;
/// BonusDurationPerCaptured 10000ms → 300 frames @ 30 FPS.
pub const CIA_INTELLIGENCE_BONUS_DURATION_PER_CAPTURED_FRAMES: u32 = 300;
/// Retail MaxDuration residual (msec).
pub const CIA_INTELLIGENCE_MAX_DURATION_MS: u32 = 240_000;
/// MaxDuration 240000ms → 7200 frames @ 30 FPS.
pub const CIA_INTELLIGENCE_MAX_DURATION_FRAMES: u32 = 7200;

/// Residual FOW reveal radius when an enemy unit's sight_range is unset/0.
/// Matches default ThingTemplate::sight_range residual.
pub const CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS: f32 = 150.0;

/// Activate audio residual (SpecialPower.ini InitiateSound).
pub const CIA_INTELLIGENCE_ACTIVATE_AUDIO: &str = "CIAIntelligenceActivate";
/// Retail SpecialPowerCommunicationsDownload name residual.
pub const COMMUNICATIONS_DOWNLOAD_SPECIAL_POWER: &str = "SpecialPowerCommunicationsDownload";
/// Retail Enum residual.
pub const COMMUNICATIONS_DOWNLOAD_SPECIAL_ENUM: &str = "SPECIAL_COMMUNICATIONS_DOWNLOAD";
/// Retail CommunicationsDownload ReloadTime residual (msec).
pub const COMMUNICATIONS_DOWNLOAD_RELOAD_MS: u32 = 10_000;
/// ReloadTime 10000ms → 300 frames @ 30 FPS.
pub const COMMUNICATIONS_DOWNLOAD_RELOAD_FRAMES: u32 = 300;

/// Convert residual milliseconds to logic frames @ 30 FPS (round half-up).
pub fn cia_intelligence_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * CIA_INTELLIGENCE_LOGIC_FPS / 1000.0).round() as u32
}

/// Effective spy duration frames: base + bonus * captures, capped at max.
pub fn cia_intelligence_duration_frames(captured_count: u32) -> u32 {
    let raw = CIA_INTELLIGENCE_DURATION_FRAMES.saturating_add(
        CIA_INTELLIGENCE_BONUS_DURATION_PER_CAPTURED_FRAMES.saturating_mul(captured_count),
    );
    raw.min(CIA_INTELLIGENCE_MAX_DURATION_FRAMES)
}

/// One enemy unit temporarily vision-spied by an activation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostCiaIntelligenceSpiedUnit {
    pub object_id: ObjectId,
    pub location: Vec3,
    pub radius: f32,
    /// True after ShroudManager confirmed unit cell visible for spy player.
    pub fow_reveal_ok: bool,
    /// True if unit was stealthed and mark_detected was applied.
    pub detected_ok: bool,
}

/// One active residual CIA Intelligence activation (host-side bookkeeping).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostCiaIntelligence {
    /// Caster ContainModule getContainCount residual (BonusDurationPerCaptured).
    #[serde(default)]
    pub captured_count: u32,
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub spying_team: super::Team,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub spied_units: Vec<HostCiaIntelligenceSpiedUnit>,
    /// True if at least one enemy unit was vision-spied this activation.
    pub vision_spied_ok: bool,
    /// True if at least one FOW reveal at an enemy unit was observed.
    pub fow_reveal_ok: bool,
    /// True if at least one stealthed enemy was marked DETECTED.
    pub detect_ok: bool,
}

impl HostCiaIntelligence {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn spied_object_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.spied_units.iter().map(|u| u.object_id)
    }

    pub fn is_object_spied(&self, object_id: ObjectId) -> bool {
        self.spied_units.iter().any(|u| u.object_id == object_id)
    }
}

/// Host residual registry for CIA Intelligence special power activations.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostCiaIntelligenceRegistry {
    pub next_id: u32,
    /// Active (not yet expired) residual activations.
    pub active: Vec<HostCiaIntelligence>,
    /// Total activations (honesty).
    pub activations: u32,
    /// Activations that vision-spied at least one enemy unit.
    pub vision_spied: u32,
    /// Activations that observably cleared FOW at an enemy unit position.
    pub fow_reveals: u32,
    /// Activations that marked at least one stealthed enemy DETECTED.
    pub detects: u32,
    /// Activations that applied BonusDurationPerCaptured (contain count > 0).
    pub bonus_duration_applications: u32,
    /// Total enemy units vision-spied across activations (honesty counter).
    pub units_spied: u32,
    /// Activations that have expired (undo applied / bookkeeping pruned).
    pub expirations: u32,
}

impl HostCiaIntelligenceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_scans(&self) -> &[HostCiaIntelligence] {
        &self.active
    }

    pub fn activations(&self) -> u32 {
        self.activations
    }

    pub fn vision_spied(&self) -> u32 {
        self.vision_spied
    }

    pub fn fow_reveals(&self) -> u32 {
        self.fow_reveals
    }

    pub fn detects(&self) -> u32 {
        self.detects
    }

    pub fn units_spied(&self) -> u32 {
        self.units_spied
    }

    pub fn expirations(&self) -> u32 {
        self.expirations
    }

    /// Record a successful residual activation.
    pub fn record_activation(&mut self, act: HostCiaIntelligence) {
        self.activations = self.activations.saturating_add(1);
        if act.vision_spied_ok {
            self.vision_spied = self.vision_spied.saturating_add(1);
        }
        if act.fow_reveal_ok {
            self.fow_reveals = self.fow_reveals.saturating_add(1);
        }
        if act.detect_ok {
            self.detects = self.detects.saturating_add(1);
        }
        if act.captured_count > 0 {
            self.bonus_duration_applications = self.bonus_duration_applications.saturating_add(1);
        }
        self.units_spied = self
            .units_spied
            .saturating_add(act.spied_units.len() as u32);
        self.active.push(act);
    }

    /// Drop expired bookkeeping entries. Returns `(object_id, player_id)`
    /// pairs spied by just-expired activations, so expiry clears only the
    /// expiring spy's own per-player vision bit (C++
    /// SpyVisionUpdate::doActivationWork(FALSE), SpyVisionUpdate.cpp:176-183).
    pub fn prune_expired(&mut self, current_frame: u32) -> Vec<(ObjectId, u32)> {
        let mut cleared = Vec::new();
        let mut kept = Vec::with_capacity(self.active.len());
        for act in self.active.drain(..) {
            if act.is_expired(current_frame) {
                for u in &act.spied_units {
                    cleared.push((u.object_id, act.player_id));
                }
                self.expirations = self.expirations.saturating_add(1);
            } else {
                kept.push(act);
            }
        }
        self.active = kept;
        cleared
    }

    /// Allocate the next residual activation id.
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// True if any active residual still spies `object_id` for `player_id`.
    pub fn is_object_vision_spied(&self, player_id: u32, object_id: ObjectId) -> bool {
        self.active
            .iter()
            .any(|a| a.player_id == player_id && a.is_object_spied(object_id))
    }

    /// True if any active residual for `player_id` covers horizontal `pos`
    /// (FOW residual footprint around a spied unit).
    pub fn is_position_in_active_spy(&self, player_id: u32, pos: Vec3) -> bool {
        self.active.iter().any(|a| {
            if a.player_id != player_id {
                return false;
            }
            a.spied_units.iter().any(|u| {
                let dx = pos.x - u.location.x;
                let dz = pos.z - u.location.z;
                dx * dx + dz * dz <= u.radius * u.radius
            })
        })
    }

    /// Replace live registry state from a save snapshot.
    pub fn restore(&mut self, snapshot: Self) {
        *self = snapshot;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;

    #[test]
    fn registry_records_activation_and_expiry() {
        let mut reg = HostCiaIntelligenceRegistry::new();
        assert_eq!(reg.activations(), 0);
        assert_eq!(reg.vision_spied(), 0);
        assert_eq!(reg.fow_reveals(), 0);
        assert_eq!(reg.units_spied(), 0);
        let id = reg.alloc_id();
        reg.record_activation(HostCiaIntelligence {
            captured_count: 0,
            id,
            player_id: 0,
            player_mask: 1,
            spying_team: Team::USA,
            activate_frame: 0,
            expires_frame: CIA_INTELLIGENCE_DURATION_FRAMES,
            caster_id: Some(ObjectId(1)),
            spied_units: vec![HostCiaIntelligenceSpiedUnit {
                object_id: ObjectId(42),
                location: Vec3::new(200.0, 0.0, 200.0),
                radius: CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS,
                fow_reveal_ok: true,
                detected_ok: true,
            }],
            vision_spied_ok: true,
            fow_reveal_ok: true,
            detect_ok: true,
        });
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.vision_spied(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.detects(), 1);
        assert_eq!(reg.units_spied(), 1);
        assert_eq!(reg.active_count(), 1);
        assert!(reg.is_object_vision_spied(0, ObjectId(42)));
        assert!(reg.is_position_in_active_spy(0, Vec3::new(200.0, 0.0, 200.0)));
        assert!(!reg.is_object_vision_spied(0, ObjectId(99)));

        let cleared = reg.prune_expired(CIA_INTELLIGENCE_DURATION_FRAMES);
        assert_eq!(cleared, vec![(ObjectId(42), 0)]);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations(), 1);
        // Activation history remains after expiry.
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.vision_spied(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.units_spied(), 1);
        assert!(!reg.is_object_vision_spied(0, ObjectId(42)));
    }

    #[test]
    fn cia_intelligence_duration_conversion() {
        assert_eq!(cia_intelligence_ms_to_frames(30_000), 900);
        assert_eq!(cia_intelligence_ms_to_frames(300_000), 9000);
        assert_eq!(cia_intelligence_ms_to_frames(10_000), 300);
        assert_eq!(cia_intelligence_ms_to_frames(240_000), 7200);
        assert_eq!(cia_intelligence_duration_frames(0), 900);
        assert_eq!(cia_intelligence_duration_frames(2), 1500);
        assert_eq!(cia_intelligence_duration_frames(50), 7200);
    }
}
