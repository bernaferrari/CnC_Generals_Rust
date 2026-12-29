//! Queued host strike records, impact plans, and ParticleCannon charge-status apply.
use super::types::*;
use super::*;
/// Lifecycle of a queued host superweapon strike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostStrikePhase {
    /// Queued after DoSpecialPower; waiting for impact frame.
    Queued,
    /// Impact resolved; area damage applied.
    Completed,
    /// Cancelled (source died / invalid) before impact.
    Cancelled,
}

include!("strike_parts.rs");
include!("delivery_owner.rs");

/// One pending or completed host superweapon strike.
#[derive(Debug, Clone, PartialEq)]
pub struct HostSpecialPowerStrike {
    pub id: u32,
    pub kind: HostSuperweaponKind,
    /// Exact per-cannon module data captured from the receiving source Object.
    pub uplink_settings: ParticleUplinkSettings,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub target_position: Vec3,
    pub activate_frame: u32,
    pub impact_frame: u32,
    pub phase: HostStrikePhase,
    pub result: StrikeResult,
    /// ArtilleryBarrage science-tier FormationSize residual (12/24/36).
    /// Ignored for non-artillery kinds. Default Level1.
    pub artillery_tier: ArtilleryBarrageScienceTier,
    /// SpectreGunship science-tier OrbitTime residual (10s / 15s / 20s).
    /// Ignored for non-Spectre kinds. Default Level2 (retail 15s).
    pub spectre_tier: SpectreGunshipScienceTier,
    /// ScudStorm anthrax-upgrade residual (Base / Beta / Gamma).
    /// Ignored for non-ScudStorm kinds. Default Base.
    pub scud_anthrax_tier: ScudStormAnthraxTier,
    /// A10 science-tier FormationSize residual (1/2/3 jets).
    /// Ignored for non-A10 kinds. Default Level1.
    pub a10_tier: A10StrikeScienceTier,
    /// Honesty: A10 FormationSize residual applications at queue.
    pub a10_formation_size_applications: u32,
    pub particle: ParticleCharge,
    pub(super) scud: Option<Box<ScudSalvo>>,
    pub targets: StrikePattern,
    /// CarpetBomb faction residual (USA15 / AirF12 / China10). Default America.
    pub carpet_tier: CarpetBombFactionTier,
    pub carpet: CarpetBombRun,
    pub artillery: ArtillerySalvo,
    pub cruise: CruiseFlight,
    pub delivery: StrikeDelivery,
    pub steering: StrikeSteering,
}

include!("strike_archive.rs");

/// Damage application plan for a single victim (computed before mutable apply).
#[derive(Debug, Clone, Copy)]
pub struct HostStrikeDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
}

/// Result of resolving one strike at impact time (or one multi-strike wave).
#[derive(Debug, Clone)]
pub struct HostStrikeImpactPlan {
    pub strike_id: u32,
    pub kind: HostSuperweaponKind,
    pub target_position: Vec3,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub hits: Vec<HostStrikeDamageHit>,
    /// False when a live projectile or a scheduled blast owns the actual impact.
    pub owns_payload: bool,
    /// Shell/bomb epicenters applied in this wave (presentation residual).
    pub epicenters: Vec<Vec3>,
    /// Formation indices corresponding to `epicenters`, in formation order.
    pub delivery_indices: Vec<u32>,
    /// How many multi-strike shells/bombs this wave covers.
    pub wave_shell_count: u32,
    /// True when this wave finishes the strike (spawn fields / complete honesty).
    pub is_final_wave: bool,
}

/// Apply pre-fire intensity schedule residual onto a ParticleCannon strike.
///
/// C++ ParticleUplinkCannonUpdate.cpp:398-401: the not-attacking countdown
/// staging anchors ready-to-fire at the owning structure's special-power
/// ready frame (`isReady() ? now : getReadyFrame()`), stamped onto
/// `strike.particle_ready_frame` by the host each frame.
pub fn apply_particle_charge_status(
    strike: &mut HostSpecialPowerStrike,
    now: u32,
) -> Option<&'static str> {
    if strike.kind != HostSuperweaponKind::ParticleCannon {
        return None;
    }
    let next = particle_status_for_ready_countdown(now, strike.particle.ready_frame);
    if next == strike.particle.status {
        return None;
    }
    strike.particle.status = next;
    strike.particle.intensity_transitions = strike.particle.intensity_transitions.saturating_add(1);
    if next.as_u8() > strike.particle.status_peak.as_u8() {
        strike.particle.status_peak = next;
    }
    match next {
        ParticleUplinkStatus::Charging => {
            strike.particle.charging_applications =
                strike.particle.charging_applications.saturating_add(1);
            // PoweringUpSoundLoop residual (STATUS_CHARGING).
            strike.particle.powerup_audio_applications =
                strike.particle.powerup_audio_applications.saturating_add(1);
            Some(PARTICLE_POWERUP_AUDIO)
        }
        ParticleUplinkStatus::Preparing => {
            strike.particle.preparing_applications =
                strike.particle.preparing_applications.saturating_add(1);
            strike.particle.model_unpacking_sets =
                strike.particle.model_unpacking_sets.saturating_add(1);
            // UnpackToIdleSoundLoop residual (STATUS_PREPARING).
            strike.particle.unpack_audio_applications =
                strike.particle.unpack_audio_applications.saturating_add(1);
            Some(PARTICLE_UNPACK_AUDIO)
        }
        ParticleUplinkStatus::AlmostReady => {
            strike.particle.almost_ready_applications =
                strike.particle.almost_ready_applications.saturating_add(1);
            strike.particle.model_deployed_sets =
                strike.particle.model_deployed_sets.saturating_add(1);
            None
        }
        ParticleUplinkStatus::ReadyToFire => {
            strike.particle.ready_applications =
                strike.particle.ready_applications.saturating_add(1);
            strike.particle.model_deployed_sets =
                strike.particle.model_deployed_sets.saturating_add(1);
            None
        }
        ParticleUplinkStatus::Packing => {
            strike.particle.model_packing_sets =
                strike.particle.model_packing_sets.saturating_add(1);
            None
        }
        _ => None,
    }
}
