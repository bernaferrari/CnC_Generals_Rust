//! Host [`Object`] type, split across focused impl modules. Public paths stay
//! `crate::game_logic::object::Object` (and the small enums/helpers that lived
//! in the original `object.rs`).

// Restricted re-exports so impl submodules can `use super::*;` without
// dumping game_logic's public surface back through `pub use object::*;`.
pub(in crate::game_logic::object) use super::*;
pub(in crate::game_logic::object) use crate::command_system::SpecialPowerType;
pub(in crate::game_logic::object) use glam::{Mat4, Vec3};
pub(in crate::game_logic::object) use serde::{Deserialize, Serialize};
pub(in crate::game_logic::object) use std::collections::{HashMap, HashSet};

mod ai_accessors;
pub(crate) use ai_accessors::initial_spawn_behavior;
mod defaults;
pub(crate) use defaults::{
    default_mood_attack_check_rate, default_turret_recenter_frames, default_turret_turn_rate,
    default_vision_range,
};
pub(in crate::game_logic::object) use defaults::{
    default_airborne_targeting_height, default_braking, default_crushable_level,
    default_donut_timer, default_experience_scalar, default_fall_height_damage_factor,
    default_fast_as_possible, default_forward_friction,
    default_lateral_friction, default_max_shots, default_min_fall_speed_for_damage,
    default_one_f32, default_pathfind_layer_ground, default_physics_mass,
    default_pitch_roll_yaw_factor, default_true, default_unset_pathfind_cell, default_z_friction,
};
mod entity;
mod actor_behavior;
mod actor_combat;
mod actor_motion;
mod actor_presentation;
pub use actor_behavior::{
    CaptureActions, FlightMission, GroupMembership, OrderPolicy, PassengerHandling,
    ProductionState, SightProjection, StealthAccess, StructuralMotion,
};
pub use actor_combat::{
    AppliedUpgrades, DamageResponse, DeathSequence, DischargeHistory, HealingSources,
    PowerActivation, WeaponControl,
};
pub use actor_motion::{
    BlockedMovement, BodyPhysics, CollisionResponse, LocomotorState, RouteIntent, SurfaceContact,
};
pub use actor_presentation::{DrawPublication, DrawableAppearance, SoundPlayback};
mod work;
pub use work::{Construction, Docking, Supply};
mod rare;
pub use rare::{AbsentState, Rare};
mod rare_state;
pub use rare_state::*;
pub use entity::Object;
mod motion_helpers;
pub(crate) use motion_helpers::actual_speed_is_zero;
pub use motion_helpers::{BOUNCE_NORMAL_MASS, BOUNCE_NORMAL_VEL_Z, BOUNCE_SOUND_DEFAULT, DEFAULT_FORWARD_FRICTION_RESIDUAL, DEFAULT_LATERAL_FRICTION_RESIDUAL, DEFAULT_Z_FRICTION_RESIDUAL, MIN_NON_AERO_FRICTION_RESIDUAL, MIN_RECOMPUTE_TIME_RESIDUAL, MOTIVE_FRAMES_RESIDUAL, VERY_SMALL_VEL, bounce_mulaw, bounce_normalize_to_range, bounce_sound_volume, calc_slow_down_dist, is_same_position_residual};
mod types;
pub(crate) use types::{GaitSample, PendingWeaponFireCommit};
pub use types::{
    CaptureChannelPhase, CaptureChannelState, DrawableOverlayIcon, FACE_REL_THRESH_RAD,
    HackerDisableChannelPhase, HackerDisableChannelState, LocoGoalType, ObjectType,
    TurretSubState, WeaponDischargeMarker,
};

mod open_contain_rally;
pub(crate) mod parachute_contain;
pub(crate) mod turret_ai_state;
pub(crate) mod turret_runtime;
pub(crate) mod turret_runtime_persist;
pub(crate) mod alt_turret_persist;
mod turret_spawn;
use generals_sim::object::locomotor::FinalPosition;
pub(crate) use turret_spawn::{
    TurretSpawnSpec, turret_deg_per_sec_to_rad_per_frame, turret_ms_to_frames,
    turret_spawn_for_receiving_definition,
};

pub use generals_sim::object::animation_steering::PhysicsTurningType;

pub use generals_sim::object::locomotor_definition::{LocomotorAppearance, LocomotorBehaviorZ};

pub use generals_sim::weapon::{WeaponFireStatus, WeaponLockType};

pub use generals_sim::command::GuardMode;

pub use generals_sim::object::ai::{
    AIState, AttackSubState, GuardChasePhase, GUARD_CHASE_PHASE_RETALIATE,
};

pub use generals_sim::pathfinding::{
    SURFACE_AIR as LOCO_SURFACE_AIR, SURFACE_CLIFF as LOCO_SURFACE_CLIFF,
    SURFACE_GROUND as LOCO_SURFACE_GROUND, SURFACE_RUBBLE as LOCO_SURFACE_RUBBLE,
    SURFACE_WATER as LOCO_SURFACE_WATER,
};

/// C++ PATHFIND_CELL_SIZE_F (world units).
pub const PATHFIND_CELL_SIZE_F_RESIDUAL: f32 = 10.0;

mod attack;
pub(crate) use attack::{PassiveShot, ShotCommit, ShotContext, ShotVictim};
mod barrels;
mod bonuses;
mod construct;
pub(crate) use construct::{parse_auto_acquire_idle_bits, receiving_ai_policy_data};
mod damage;
pub(in crate::game_logic) use damage::{
    BodyFeedback, BodyHit, BodyOperation, BridgeBodyCallbacks, DamageApplication, KillPilotAction,
};
pub(in crate::game_logic) mod blast;
mod death;
pub(in crate::game_logic) use death::{ToppleImpact, lifetime_msec_range_for_template};
mod entity_behavior_records;
pub(crate) use entity_behavior_records::ObjectBehaviorRecords;
mod object_lifecycle;
mod entity_lifecycle_flight;
mod entity_lifecycle_inventory;
pub(crate) use entity_lifecycle_inventory::ObjectLifecycleComponents;
pub(crate) mod entity_lifecycle_projectiles;
mod entity_lifecycle;
#[cfg(test)]
mod entity_lifecycle_round_trip_tests;
#[cfg(test)]
mod kill_special_reentry_tests;
#[cfg(test)]
mod damage_status_type_owner_tests;
#[cfg(test)]
mod source_template_damage_tests;
mod entity_lifecycle_weapon_slots;
mod fx;
pub(in crate::game_logic) use fx::{BodyStateFx, BodyStateFxReceiver};
#[cfg(feature = "game_client")]
pub(in crate::game_logic) use fx::BodyFxOrigin;
mod install;
pub(in crate::game_logic) use install::{CrewWorld, PilotCrew, TimedDisable};
pub(crate) use install::ScriptDisable;
mod jets;
#[cfg(test)]
#[path = "jet_attack_loco_owner_tests.rs"]
mod jet_attack_loco_owner_tests;

#[cfg(feature = "game_client")]
pub(crate) use jets::NativeJetLockon;
mod orders;
mod containment_door;
mod panic_save;
mod physics;
pub(in crate::game_logic) use physics::ThrustGoal;
mod physics_damage;
mod physics_landing;
pub(in crate::game_logic) use physics_landing::{
    ContactDamage, ContactFrame, ContactStep, MotionContact, StampContact,
};
mod physics_motion;
#[cfg(test)]
pub(in crate::game_logic) use physics_damage::{PhysicsDamageServices, PhysicsDamageSources};
pub(in crate::game_logic) use physics_motion::{
    OverlapCrushDamage, OverlapCrushResume, OverlapCrushStep,
};
mod body_visuals;
pub(crate) use body_visuals::MaxHealthChange;
mod material_commands;
mod partition_scalars;
mod pose;
pub(in crate::game_logic) use pose::PositionReaction;
mod record;
mod rtb;
mod runtime_attachment;
pub(crate) mod selected_weapon_set;
mod status_bits;
mod stealth;
mod stealth_update;
mod structure_topple_filters;
mod update;
pub mod visual;
mod weapons;

pub(crate) use panic_save::PanicSaveState;

pub use barrels::WeaponInstanceState;
mod damage_context;
mod dozer_tasks;
pub(crate) use damage_context::{
    BodyPlayerEffect, DamageHitContext, LastDamageSourceObservation, OnDieInput,
};

pub(crate) use jets::SlowDeathStart;
pub use jets::{
    HostJetAi, HostJetPendingResume, JET_AFTERBURNER_SOUND, JET_AFTERBURNER_SOUND_STOP,
    JET_LOCKON_TICK_SOUND, JET_RTB_PHASE_APPROACH, JET_RTB_PHASE_LANDING, JET_RTB_PHASE_TAXI,
    JET_WHEEL_SCREECH_SOUND, JET_WHEEL_SCREECH_Z_SLOP, JetAiTickAction,
    STEALTH_FIGHTER_LOCKON_TIME_FRAMES,
};
pub(crate) use stealth::DrawableTintEnvelopes;
pub use stealth::{
    DRAWABLE_FADE_IN, DRAWABLE_FADE_OUT, DrawableTintEnvelopePersist,
    SOUND_STEALTH_OFF, SOUND_STEALTH_ON,
    STEALTH_UPDATE_PULSE_PHASE_RATE, TINT_DISABLED_ATTACK_FRAMES, TINT_DISABLED_COLOR,
    TINT_FRENZY_COLOR, TINT_FRENZY_COLOR_INFANTRY, TINT_SUBDUAL_ATTACK_FRAMES, TINT_SUBDUAL_COLOR,
    drawable_explicit_fade_opacity,
    stealth_second_material_pass_opacity, stealth_update_pulse_opacity,
};
pub(crate) use stealth_update::StealthWorldFacts;
pub(crate) use stealth_update::stealth_update_from_module;
pub use generals_game_domain::stealth::{StealthForbiddenConditions, StealthUpdateData};
pub use visual::ObjectVisualInfo;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod damage_state_callback_owner_tests;

#[cfg(test)]
mod healing_state_callback_owner_tests;

pub use generals_sim::object::ai::{BaseAiContinuation, GuardTargetType, TemporaryAiMove};

mod base_ai_exits;
