use super::*;

/// C++ TurretAI state residual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TurretSubState {
    #[default]
    Idle,
    IdleScan,
    Aim,
    Fire,
    Hold,
    Recenter,
}

impl TurretSubState {
    #[inline]
    pub fn ordinal(self) -> u8 {
        match self {
            TurretSubState::Idle => 0,
            TurretSubState::IdleScan => 1,
            TurretSubState::Aim => 2,
            TurretSubState::Fire => 3,
            TurretSubState::Hold => 4,
            TurretSubState::Recenter => 5,
        }
    }

    #[inline]
    pub fn from_ordinal(v: u8) -> Self {
        match v {
            1 => TurretSubState::IdleScan,
            2 => TurretSubState::Aim,
            3 => TurretSubState::Fire,
            4 => TurretSubState::Hold,
            5 => TurretSubState::Recenter,
            _ => TurretSubState::Idle,
        }
    }
}

/// C++ `AIUpdateInterface::LocoGoalType` (AIUpdate.h). Saved numeric values
/// must not change.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocoGoalType {
    #[default]
    None = 0,
    PositionOnPath = 1,
    PositionExplicit = 2,
    Angle = 3,
}

/// C++ `AIFaceState::update` relative-angle success (`0.035` rad ≈ 2°).
pub const FACE_REL_THRESH_RAD: f32 = 0.035;

/// The durable marker for one actually accepted WeaponSet discharge.
///
/// This is deliberately separate from `last_fire_*` / `fire_intent_count`:
/// those fields also represent GameWorld AI presentation writeback, whereas a
/// W3D recoil/muzzle cue must name the concrete slot and its barrel *before*
/// that Weapon advances. A zero sequence is the only unseen sentinel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeaponDischargeMarker {
    pub sequence: u64,
    pub weapon_slot: u8,
    pub fired_barrel: u8,
    pub logic_frame: u32,
}

impl WeaponDischargeMarker {
    #[inline]
    pub const fn unseen() -> Self {
        Self {
            sequence: 0,
            weapon_slot: 0,
            fired_barrel: 0,
            logic_frame: 0,
        }
    }
}

/// C++ `Drawable::xfer` overlay icon slot (name + keepTillFrame + Anim2D).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DrawableOverlayIcon {
    pub name: String,
    pub keep_till_frame: u32,
    pub template_name: String,
    pub anim_frame: u32,
}

/// Object type classification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectType {
    Infantry,
    Vehicle,
    Aircraft,
    Building,
    Supply,
    Projectile,
    Neutral,
}

/// Frozen post-fire ammo/timer commit for C++ Weapon::privateFireWeapon ordering.
#[derive(Debug, Clone)]
pub(crate) struct PendingWeaponFireCommit {
    pub slot: u8,
    pub weapon_revision: u64,
    pub rule: Option<std::sync::Arc<generals_sim::weapon::WeaponDefinition>>,
    pub current_time: f32,
    pub logic_frame: u32,
    pub target_id: Option<ObjectId>,
    pub shot_rof: f32,
    pub fire_weapon_name: Option<String>,
    pub owned_rof: Option<[f32; 3]>,
    /// C++ Weapon.cpp:2509-2554: DAMAGE_DISARM returns before barrel advance,
    /// scatter-table consumption, and between-shots deadline (only spending
    /// ammo and optional clip auto-reload).
    pub disarm_early_return: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GaitSample {
    pub(super) enhanced: bool,
    pub(super) facing: f32,
    pub(super) feet: glam::Vec2,
    pub(super) previous_feet: glam::Vec2,
    pub(super) stationary: u8,
    pub(super) speed: f32,
    pub(super) walking: bool,
}

/// C++ `SpecialAbilityUpdate::PackingState` subset for capture abilities.
/// `Unpacking` remains distinct from `Preparing`: the SpecialPower charge is
/// not triggered until preparation begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CaptureChannelPhase {
    #[default]
    Unpacking,
    Preparing,
    Packing,
}

/// Persistent capture channel timer in seconds. Object INI stores these
/// values in milliseconds; seconds match the host simulation `dt` without
/// fixed-tick truncation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CaptureChannelState {
    pub phase: CaptureChannelPhase,
    pub remaining_seconds: f32,
}

impl CaptureChannelState {
    pub fn new(phase: CaptureChannelPhase, duration_ms: u32) -> Self {
        let remaining_seconds = if phase == CaptureChannelPhase::Preparing {
            Self::preparation_frames(duration_ms) as f32
                / game_engine::common::game_common::LOGICFRAMES_PER_SECONDS_REAL
        } else {
            duration_ms as f32 / 1_000.0
        };
        Self {
            phase,
            remaining_seconds,
        }
    }

    pub(in crate::game_logic) fn preparation_frames(duration_ms: u32) -> u32 {
        game_engine::common::ini::INI::convert_duration_msecs_to_frames(duration_ms as f32).ceil()
            as u32
    }
}

/// C++ `SpecialAbilityUpdate::PackingState` subset for Hacker Disable
/// Building.  It deliberately does not reuse `CaptureChannelPhase`: the two
/// special powers have distinct authority and HDB's preparation can persist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HackerDisableChannelPhase {
    #[default]
    Unpacking,
    Preparing,
    Packing,
    /// The click has passed C++ ActionManager authority, but the update has
    /// not reached its authored `StartAbilityRange` yet.  Keep this explicit
    /// so a save cannot turn a still-approaching Hacker into an instant
    /// unpack/preparation channel on restore.
    Approaching,
}

/// Save-safe source/target state for one active Hacker Disable Building
/// SpecialAbilityUpdate.  Durations are integrated in seconds, while source
/// INI metadata remains in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HackerDisableChannelState {
    pub target_id: ObjectId,
    pub phase: HackerDisableChannelPhase,
    pub remaining_seconds: f32,
}

impl HackerDisableChannelState {
    pub fn new(target_id: ObjectId, phase: HackerDisableChannelPhase, duration_ms: u32) -> Self {
        Self {
            target_id,
            phase,
            remaining_seconds: duration_ms as f32 / 1_000.0,
        }
    }
}
