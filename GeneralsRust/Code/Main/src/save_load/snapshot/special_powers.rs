//! Host superweapon / combat-particle / upgrade-research snapshot records.

use crate::game_logic::{CombatParticleSystemEntry, HostSpecialPowerStrike, HostUpgradeResearch};
use serde::{Deserialize, Serialize};

/// Snapshot of [`HostSpecialPowerStrikeRegistry`] for save/load residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialPowerStrikeRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// All strike records (queued / completed / cancelled), sorted by id on capture.
    pub strikes: Vec<HostSpecialPowerStrike>,
    /// Next residual radiation field id (NuclearMissile).
    #[serde(default = "default_next_radiation_id")]
    pub next_radiation_id: u32,
    /// Active residual radiation fields (NuclearMissile impact residual).
    #[serde(default)]
    pub radiation_fields: Vec<crate::game_logic::special_power_strikes::HostRadiationField>,
    /// Lifetime radiation fields spawned (honesty after prune).
    #[serde(default)]
    pub radiation_fields_spawned_total: u32,
    #[serde(default)]
    pub radiation_objects_spawned: u32,
    /// Lifetime radiation damage applications (honesty after prune).
    #[serde(default)]
    pub radiation_damage_applications_total: u32,
    /// Next residual toxin field id (AnthraxBomb).
    #[serde(default = "default_next_toxin_id")]
    pub next_toxin_id: u32,
    /// Active residual toxin fields (AnthraxBomb impact residual).
    #[serde(default)]
    pub toxin_fields: Vec<crate::game_logic::special_power_strikes::HostToxinField>,
    /// Lifetime toxin fields spawned (honesty after prune).
    #[serde(default)]
    pub toxin_fields_spawned_total: u32,
    #[serde(default)]
    pub toxin_objects_spawned: u32,
    /// Lifetime toxin damage applications (honesty after prune).
    #[serde(default)]
    pub toxin_damage_applications_total: u32,
    /// Next residual Spectre orbit field id (SpectreGunship).
    #[serde(default = "default_next_orbit_id")]
    pub next_orbit_id: u32,
    /// Active residual Spectre orbit fields (SpectreGunship residual).
    #[serde(default)]
    pub orbit_fields: Vec<crate::game_logic::special_power_strikes::HostSpectreOrbitField>,
    /// Lifetime orbit fields spawned (honesty after prune).
    #[serde(default)]
    pub orbit_fields_spawned_total: u32,
    /// Lifetime orbit damage applications (honesty after prune).
    #[serde(default)]
    pub orbit_damage_applications_total: u32,
    /// Next residual Particle Uplink beam field id (ParticleCannon).
    #[serde(default = "default_next_beam_id")]
    pub next_beam_id: u32,
    /// Active residual Particle Uplink continuous beam fields.
    #[serde(default)]
    pub beam_fields: Vec<crate::game_logic::special_power_strikes::HostParticleBeamField>,
    /// Lifetime beam fields spawned (honesty after prune).
    #[serde(default)]
    pub beam_fields_spawned_total: u32,
    #[serde(default)]
    pub beam_objects_spawned: u32,
    /// Lifetime beam damage applications (honesty after prune).
    #[serde(default)]
    pub beam_damage_applications_total: u32,
    /// Next residual Particle Uplink remnant field id (DamagePulseRemnant).
    #[serde(default = "default_next_remnant_id")]
    pub next_remnant_id: u32,
    /// Active residual Particle Uplink DamagePulseRemnant trail fields.
    #[serde(default)]
    pub remnant_fields: Vec<crate::game_logic::special_power_strikes::HostParticleRemnantField>,
    /// Lifetime remnant fields spawned (honesty after prune).
    #[serde(default)]
    pub remnant_fields_spawned_total: u32,
    /// Honesty: ParticleUplinkCannonTrailRemnant objects spawned.
    #[serde(default)]
    pub remnant_objects_spawned: u32,
    /// Lifetime remnant damage applications (honesty after prune).
    #[serde(default)]
    pub remnant_damage_applications_total: u32,
}

impl SpecialPowerStrikeRegistrySnapshot {
    pub(super) fn validate_particle_settings(&self) -> crate::save_load::SaveLoadResult<()> {
        use crate::game_logic::special_power_strikes::{
            HostSuperweaponKind, ParticleManualDriveSettings, ParticleSwathSettings,
        };
        use crate::save_load::SaveLoadError;
        use std::collections::HashSet;

        fn finite(manual: ParticleManualDriveSettings, swath: ParticleSwathSettings) -> bool {
            manual.manual_driving_speed.is_finite()
                && manual.manual_fast_driving_speed.is_finite()
                && swath.swath_of_death_distance.is_finite()
                && swath.swath_of_death_amplitude.is_finite()
        }

        let mut strikes = HashSet::with_capacity(self.strikes.len());
        for strike in &self.strikes {
            if !strikes.insert(strike.id)
                || (strike.kind == HostSuperweaponKind::ParticleCannon
                    && !finite(strike.manual_drive_settings, strike.swath_settings))
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid strike identity or Particle Cannon settings".into(),
                ));
            }
        }
        let mut beams = HashSet::with_capacity(self.beam_fields.len());
        for beam in &self.beam_fields {
            if !beams.insert(beam.id) || !finite(beam.manual_drive_settings, beam.swath_settings) {
                return Err(SaveLoadError::Corrupted(
                    "invalid beam identity or Particle Cannon settings".into(),
                ));
            }
        }
        Ok(())
    }
}

fn default_next_radiation_id() -> u32 {
    1
}

fn default_next_toxin_id() -> u32 {
    1
}

fn default_next_orbit_id() -> u32 {
    1
}

fn default_next_beam_id() -> u32 {
    1
}

fn default_next_remnant_id() -> u32 {
    1
}

impl Default for SpecialPowerStrikeRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 1,
            strikes: Vec::new(),
            next_radiation_id: 1,
            radiation_fields: Vec::new(),
            radiation_fields_spawned_total: 0,
            radiation_objects_spawned: 0,
            radiation_damage_applications_total: 0,
            next_toxin_id: 1,
            toxin_fields: Vec::new(),
            toxin_fields_spawned_total: 0,
            toxin_objects_spawned: 0,
            toxin_damage_applications_total: 0,
            next_orbit_id: 1,
            orbit_fields: Vec::new(),
            orbit_fields_spawned_total: 0,
            orbit_damage_applications_total: 0,
            next_beam_id: 1,
            beam_fields: Vec::new(),
            beam_fields_spawned_total: 0,
            beam_objects_spawned: 0,
            beam_damage_applications_total: 0,
            next_remnant_id: 1,
            remnant_fields: Vec::new(),
            remnant_fields_spawned_total: 0,
            remnant_objects_spawned: 0,
            remnant_damage_applications_total: 0,
        }
    }
}

/// Snapshot of [`CombatParticleRegistry`] for save/load residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatParticleRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// Active + inactive host particle system entries (presentation residual).
    pub systems: Vec<CombatParticleSystemEntry>,
}

/// Snapshot of [`HostUpgradeRegistry`] for save/load residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostUpgradeRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// All research records (queued / completed / cancelled), sorted by id on capture.
    pub entries: Vec<HostUpgradeResearch>,
}

impl Default for HostUpgradeRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 0,
            entries: Vec::new(),
        }
    }
}

impl Default for CombatParticleRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 1,
            systems: Vec::new(),
        }
    }
}
