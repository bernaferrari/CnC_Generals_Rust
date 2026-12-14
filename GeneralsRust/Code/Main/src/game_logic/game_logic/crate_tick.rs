//! Mechanical split from `game_logic/game_logic.rs`. No behavior change.
#![allow(non_snake_case, unused_imports, dead_code)]
use super::authority::*;
use super::construct::*;
use super::host::*;
use super::player::*;
use super::prelude::*;
use super::script_camera::*;
use super::*;

/// AI command structure for parallel processing
#[derive(Debug)]
pub enum AICommand {
    AttackTarget {
        object_id: ObjectId,
        target_id: ObjectId,
    },
    StopAttack {
        object_id: ObjectId,
    },
    MoveTo {
        object_id: ObjectId,
        position: Vec3,
    },
    SetAIState {
        object_id: ObjectId,
        state: AIState,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingSpecialAbility {
    /// GLA Hijacker: transfer team + HIJACKED; ride-hide (drawable+partition)
    /// when the vehicle can eject, else consume the hijacker.
    Hijack {
        target_id: ObjectId,
    },
    Sabotage {
        target_id: ObjectId,
    },
    /// GLA Terrorist ConvertToCarBomb residual: vehicle → IS_CARBOMB (not instant kill).
    CarBomb {
        target_id: ObjectId,
    },
    /// Jarmen Kell residual: DAMAGE_KILLPILOT → unmanned Neutral vehicle.
    SnipeVehicle {
        target_id: ObjectId,
    },
    /// Colonel Burton residual: plant timed demo charge on structure/vehicle.
    PlantTimedDemoCharge {
        target_id: ObjectId,
    },
    /// Colonel Burton residual: plant remote demo charge on structure/vehicle
    /// (SPECIAL_REMOTE_CHARGES — no auto-timer).
    PlantRemoteDemoCharge {
        target_id: ObjectId,
    },
    /// Black Lotus residual: steal cash from enemy supply/cash building.
    StealCashHack {
        target_id: ObjectId,
    },
    /// Black Lotus residual: DISABLED_HACKED on enemy ground vehicle for EffectDuration.
    DisableVehicleHack {
        target_id: ObjectId,
    },
    /// China Hacker residual: DISABLED_HACKED on enemy structure for EffectDuration.
    /// SpecialAbilityHackerDisableBuilding.
    HackerDisableBuilding {
        target_id: ObjectId,
    },
    /// GLA Bomb Truck residual: disguise as target vehicle template/team
    /// (SpecialAbilityDisguiseAsVehicle / StealthUpdate::disguiseAsTemplate).
    DisguiseAsVehicle {
        target_id: ObjectId,
    },
    /// GLA Rebel residual: plant BoobyTrap on structure (SpecialAbilityBoobyTrap).
    PlantBoobyTrap {
        target_id: ObjectId,
    },
    /// China Helix Napalm/Nuke bomb: fly to StartAbilityRange 3, then drop.
    /// Location target stored as world*1000 so the enum stays `Eq`.
    HelixNapalmBomb {
        target_x_milli: i32,
        target_y_milli: i32,
        target_z_milli: i32,
    },
}

impl PendingSpecialAbility {
    pub(crate) fn target_id(self) -> ObjectId {
        match self {
            PendingSpecialAbility::HelixNapalmBomb { .. } => ObjectId(u32::MAX),
            PendingSpecialAbility::Hijack { target_id }
            | PendingSpecialAbility::Sabotage { target_id }
            | PendingSpecialAbility::CarBomb { target_id }
            | PendingSpecialAbility::SnipeVehicle { target_id }
            | PendingSpecialAbility::PlantTimedDemoCharge { target_id }
            | PendingSpecialAbility::PlantRemoteDemoCharge { target_id }
            | PendingSpecialAbility::StealCashHack { target_id }
            | PendingSpecialAbility::DisableVehicleHack { target_id }
            | PendingSpecialAbility::HackerDisableBuilding { target_id }
            | PendingSpecialAbility::DisguiseAsVehicle { target_id }
            | PendingSpecialAbility::PlantBoobyTrap { target_id } => target_id,
        }
    }

    pub(crate) fn helix_napalm_at(pos: Vec3) -> Self {
        Self::HelixNapalmBomb {
            target_x_milli: (pos.x * 1000.0).round() as i32,
            target_y_milli: (pos.y * 1000.0).round() as i32,
            target_z_milli: (pos.z * 1000.0).round() as i32,
        }
    }

    pub(crate) fn helix_napalm_target(self) -> Option<Vec3> {
        match self {
            PendingSpecialAbility::HelixNapalmBomb {
                target_x_milli,
                target_y_milli,
                target_z_milli,
            } => Some(Vec3::new(
                target_x_milli as f32 / 1000.0,
                target_y_milli as f32 / 1000.0,
                target_z_milli as f32 / 1000.0,
            )),
            _ => None,
        }
    }
}

/// Audio event request (mirrors C++ AudioEventRTS pattern)
/// These events are queued each frame and processed by the audio system
#[derive(Debug, Clone)]
pub struct AudioEventRequest {
    /// A Sound nugget has already resolved this name to an audio event.
    pub(crate) resolved_sound_event: bool,
    pub(crate) script_audio_policy:
        Option<game_engine::common::audio::script_policy::ScriptAudioPolicy>,
    pub event_type: String, // e.g., "WeaponFire", "UnitDie", "Explosion"
    pub object_id: Option<ObjectId>, // Source object
    pub position: Option<Vec3>, // 3D world position
    pub(crate) volume: Option<f32>,
    pub priority: u8,       // 0-255 (higher = more important)
    pub is_looping: bool,   // false = fire-and-forget, true = continuous
    /// C++ `TheAudio->removeAudioEvent` — stop a previously queued looping event.
    pub stop: bool,
    /// Exact-object stop: when this object's loop has no tracked receipt, the
    /// subsystem must not fall back to canceling same-name loops of others.
    pub(crate) object_loop_stop_only: bool,
    /// C++ `AudioEventRTS::setPlayerIndex` — VoiceEject and other owner-local voices.
    pub player_index: Option<i32>,
    /// C++ `CommandXlat.cpp:687-688` voice variation writeback: identifies the
    /// persistent template-owned `AudioEventRTS` memory (`template\x1fslot`).
    /// The drain seeds the fresh playback copy from this memory and writes the
    /// chosen index back, so consecutive plays avoid immediate repeats.
    pub(crate) variation_memory_key: Option<String>,
    /// Local selection/order response. Production and scripted voices bypass pacing.
    pub(crate) unit_response: bool,
}

impl AudioEventRequest {
    pub fn new(event_type: &str) -> Self {
        Self {
            event_type: event_type.to_string(),
            script_audio_policy: None,
            resolved_sound_event: false,
            object_id: None,
            position: None,
            priority: 128,
            volume: None,
            is_looping: false,
            stop: false,
            object_loop_stop_only: false,
            player_index: None,
            variation_memory_key: None,
            unit_response: false,
        }
    }

    pub(crate) fn with_unit_response(mut self, slot: crate::game_logic::audio_dispatch_impl::UnitVoiceSlot) -> Self {
        use crate::game_logic::audio_dispatch_impl::UnitVoiceSlot;
        self.unit_response = !matches!(
            slot,
            UnitVoiceSlot::Create | UnitVoiceSlot::Created | UnitVoiceSlot::TaskComplete
        );
        self
    }

    pub fn with_object(mut self, object_id: ObjectId) -> Self {
        self.object_id = Some(object_id);
        self
    }

    pub fn with_position(mut self, position: Vec3) -> Self {
        self.position = Some(position);
        self
    }

    pub(crate) fn with_volume(mut self, volume: f32) -> Self {
        self.volume = Some(volume);
        self
    }

    pub fn with_priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_player_index(mut self, player_index: i32) -> Self {
        self.player_index = Some(player_index);
        self
    }

    /// Bind the persistent template-slot variation memory this voice plays from.
    pub(crate) fn with_variation_memory(mut self, template: &str, slot_key: &str) -> Self {
        self.variation_memory_key = Some(format!("{template}\u{1f}{slot_key}"));
        self
    }

    pub fn looping(mut self) -> Self {
        self.is_looping = true;
        self
    }

    pub fn stopping(mut self) -> Self {
        self.stop = true;
        self
    }

    /// Stop the producing object's tracked loop without falling back to a name lookup.
    pub(crate) fn stopping_object_loop(mut self) -> Self {
        self.stop = true;
        self.object_loop_stop_only = true;
        self
    }
}

/// Game mode types
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GameMode {
    SinglePlayer,
    Skirmish,
    Multiplayer,
    Replay,
    Internet,
    Lan,
    Shell,
    None,
}

pub use generals_sim::step::{FixedStepDiagnostics, SimTimingSnapshot};

#[path = "player_statistics.rs"]
mod player_statistics;
pub(crate) use player_statistics::score_kind_of;

/// Match-owned score history and independent Academy/economy observations.
#[derive(Debug, Clone, Default)]
pub struct PlayerStatistics {
    score: game_engine::common::rts::score_keeper::ScoreKeeper,
    pub resources_collected: u32,
    /// C++ AcademyStats::m_structuresCaptured residual.
    pub structures_captured: u32,
    /// Alias honesty counter for academy capture residual.
    pub academy_building_captures: u32,
    /// C++ AcademyStats::m_structuresGarrisoned residual.
    pub structures_garrisoned: u32,
    /// Alias honesty counter for academy garrison residual.
    pub academy_buildings_garrisoned: u32,
    /// C++ EVA UnitLost residual fires attributed to this player.
    pub eva_unit_lost: u32,
    /// C++ EVA BuildingLost residual fires attributed to this player.
    pub eva_building_lost: u32,
}
