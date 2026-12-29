//! C++ `TurretAI` pose / state-machine.
//!
//! The primary and alternate turret each retain their own pose and timers.

use serde::{Deserialize, Serialize};

use super::TurretSubState;
use crate::game_logic::ObjectId;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurretAiState {
    /// Host residual: TurretAI yaw (deg). Defaults **0**; Strategy Center
    /// authors NaturalTurretAngle **-90**.
    #[serde(default)]
    pub turret_angle_deg: f32,
    /// Host residual: TurretAI pitch (deg). Defaults **0**; Strategy Center
    /// authors NaturalTurretPitch **45**.
    #[serde(default)]
    pub turret_pitch_deg: f32,
    /// TurretAI idle-scan: absolute frame when next idle scan may start.
    /// 0 = not scheduled (or just completed without reschedule).
    #[serde(default)]
    pub turret_idle_scan_next_frame: u32,
    /// TurretAI idle-scan: true while rotating toward desired angle.
    #[serde(default)]
    pub turret_idle_scanning: bool,
    /// TurretAI idle-scan: desired absolute yaw while scanning.
    #[serde(default)]
    pub turret_idle_scan_desired_angle_deg: f32,
    /// TurretAI idle-scan: deterministic scan index (interval/offset seed).
    #[serde(default)]
    pub turret_idle_scan_index: u32,
    /// TurretAI HoldTurret: true while holding after idle-scan complete.
    #[serde(default)]
    pub turret_holding: bool,
    /// TurretAI HoldTurret: absolute frame when hold ends (0 = none).
    #[serde(default)]
    pub turret_hold_until_frame: u32,
    /// TurretAI idle-recenter: true while recentering after Hold (not pack).
    #[serde(default)]
    pub turret_idle_recentering: bool,
    /// TurretAI idle mood-target: target was set by friend_checkForIdleMoodTarget.
    /// Cleared when mood target leaves range / dies (C++ m_targetWasSetByIdleMood).
    #[serde(default)]
    pub turret_mood_target: bool,
    /// C++ TurretAI goal object.
    #[serde(default)]
    pub turret_target_id: Option<ObjectId>,
    /// C++ TurretAI m_target forceAttacking.
    #[serde(default)]
    pub turret_force_attacking: bool,
    /// C++ TurretAI enabled (false until unit has a turret slot).
    #[serde(default)]
    pub turret_enabled: bool,
    /// C++ TurretAIData::m_turnRate (radians per logic frame).
    #[serde(default = "super::default_turret_turn_rate")]
    pub turret_turn_rate_rad: f32,
    /// C++ TurretAI state machine.
    #[serde(default)]
    pub turret_substate: TurretSubState,
    /// C++ MODELCONDITION_TURRET_ROTATE.
    #[serde(default)]
    pub turret_rotating: bool,
    /// C++ TurretAIData NaturalTurretAngle (deg).
    #[serde(default)]
    pub turret_natural_angle_deg: f32,
    /// C++ TurretAIData NaturalTurretPitch (deg).
    #[serde(default)]
    pub turret_natural_pitch_deg: f32,
    /// C++ TurretAIData::m_recenterTime (logic frames).
    #[serde(default = "super::default_turret_recenter_frames")]
    pub turret_recenter_frames: u32,
}

impl TurretAiState {
    pub(in crate::game_logic) fn enter_hold(&mut self, frame: u32) {
        self.turret_substate = TurretSubState::Hold;
        self.turret_holding = true;
        self.turret_hold_until_frame = frame.saturating_add(self.turret_recenter_frames.max(1));
    }

    pub(in crate::game_logic) fn finish_idle_scan(&mut self, frame: u32) {
        self.enter_hold(frame);
        self.turret_idle_scanning = false;
        self.turret_idle_scan_index = self.turret_idle_scan_index.saturating_add(1);
    }

    /// Seed a fresh TurretAI pose/SM from a spawn spec (primary or AltTurret).
    pub(crate) fn from_spawn(turret: &super::TurretSpawnSpec) -> Self {
        Self {
            turret_angle_deg: turret.angle_deg,
            turret_pitch_deg: turret.pitch_deg,
            turret_enabled: turret.enabled,
            turret_turn_rate_rad: turret.turn_rate_rad,
            turret_substate: TurretSubState::Idle,
            turret_natural_angle_deg: turret.natural_angle_deg,
            turret_natural_pitch_deg: turret.natural_pitch_deg,
            turret_recenter_frames: turret.recenter_frames,
            ..Self::default()
        }
    }
}

impl Default for TurretAiState {
    fn default() -> Self {
        Self {
            turret_angle_deg: Default::default(),
            turret_pitch_deg: Default::default(),
            turret_idle_scan_next_frame: Default::default(),
            turret_idle_scanning: Default::default(),
            turret_idle_scan_desired_angle_deg: Default::default(),
            turret_idle_scan_index: Default::default(),
            turret_holding: Default::default(),
            turret_hold_until_frame: Default::default(),
            turret_idle_recentering: Default::default(),
            turret_mood_target: Default::default(),
            turret_target_id: Default::default(),
            turret_force_attacking: Default::default(),
            turret_enabled: Default::default(),
            turret_turn_rate_rad: super::default_turret_turn_rate(),
            turret_substate: Default::default(),
            turret_rotating: Default::default(),
            turret_natural_angle_deg: Default::default(),
            turret_natural_pitch_deg: Default::default(),
            turret_recenter_frames: super::default_turret_recenter_frames(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::object::TurretSpawnSpec;

    /// AltTurret slot owns an independent TurretAiState
    /// seeded from its own spawn spec (C++ m_turretAI[TURRET_ALT]).
    #[test]
    fn alt_slot_owns_independent_turret_ai_state() {
        let mut primary = TurretSpawnSpec::absent();
        primary.turn_rate_rad = 0.1;
        primary.natural_angle_deg = -90.0;
        let mut alt = primary.clone();
        alt.turn_rate_rad = 0.25;
        alt.natural_angle_deg = 30.0;
        alt.natural_pitch_deg = 10.0;

        let p = TurretAiState::from_spawn(&primary);
        let a = TurretAiState::from_spawn(&alt);
        assert_eq!(p.turret_turn_rate_rad, 0.1);
        assert_eq!(a.turret_turn_rate_rad, 0.25);
        assert_eq!(a.turret_natural_angle_deg, 30.0);
        assert_eq!(a.turret_natural_pitch_deg, 10.0);
        assert_eq!(a.turret_substate, TurretSubState::Idle);
        assert_ne!(p, a, "alt pose/SM memory is independent of primary");
    }
}
