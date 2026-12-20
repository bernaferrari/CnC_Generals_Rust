//! Host USA Strategy Center battle-plan residual
//! (Bombardment / HoldTheLine / SearchAndDestroy).
//!
//! Residual slice (playability):
//! - `AmericaStrategyCenter` / *StrategyCenter selects a battle plan via
//!   `SpecialAbilityChangeBattlePlans` residual (`BattlePlanUpdate`).
//! - Selecting a plan applies army-wide residual bonuses to same-team
//!   legal members (ValidMemberKindOf = INFANTRY | CAN_ATTACK | VEHICLE;
//!   InvalidMemberKindOf = DOZER | STRUCTURE | AIRCRAFT | DRONE):
//!   - **Bombardment**: WeaponBonus BATTLEPLAN_BOMBARDMENT DAMAGE **120%**
//!   - **HoldTheLine**: HoldTheLinePlanArmorDamageScalar **0.9** (take 90% damage)
//!   - **SearchAndDestroy**: WeaponBonus RANGE **120%** + SightRangeScalar **1.2**
//! - Strategy Center building residuals (when plan active on the center):
//!   - HoldTheLine max-health scalar **2.0** (PRESERVE_RATIO residual)
//!   - SearchAndDestroy building sight scalar **2.0** + stealth detect residual
//!
//! - **BattlePlanChangeParalyzeTime residual**: on plan change (including first
//!   residual select), legal army members receive DISABLED_PARALYZED for
//!   **5000 ms → 150 frames** (retail BattlePlanChangeParalyzeTime).
//!
//! - **Bombardment turret residual**: when Bombardment plan is active, Strategy
//!   Center PRIMARY `StrategyCenterGun` residual auto-fires
//!   (PrimaryDamage **200** / r**25**, range **400**, min **100**,
//!   Delay **7000**ms → 210 frames). C++ `enableTurret(true)` residual path.
//!
//! - **StealthDetectorUpdate residual** (Strategy Center ModuleTag_16):
//!   DetectionRange **500**, DetectionRate **500**ms → **15** frames,
//!   InitiallyDisabled **Yes**. Enabled only while SearchAndDestroy is active
//!   (`setSDEnabled(true)` residual). DetectionRate residual: first scan
//!   immediate, then sleep **15** frames; `markAsDetected(rate+1=**16**)`.
//!   VisionObjectName createVisionObject is disabled in retail C++
//!   (ShroudRevealToAllRange path) — fail-closed.
//!
//! - **Pack/unpack door model-condition residual**: retail AnimationTime
//!   **7000**ms → **210** frames for all three plans; TransitionIdleTime **0**.
//!   Host tracks door residual OPENING → WAITING_TO_CLOSE → CLOSING per plan
//!   (DOOR_1 Bombardment / DOOR_2 HoldTheLine / DOOR_3 SearchAndDestroy).
//!
//! - **Delayed ACTIVE-after-unpack setBattlePlan residual**: army buffs,
//!   building bonuses, StealthDetector enable, and Bombardment turret equip
//!   apply only when door residual reaches ACTIVE (WAITING_TO_CLOSE). Plan
//!   switch begins PACKING → `setBattlePlan(NONE)` clears effects + paralyzes
//!   troops; new plan applies after pack+unpack completes.
//!
//! - **Bombardment turret recenter residual**: when leaving Bombardment while
//!   the gun residual is not "natural" (attacking / has target / recently
//!   fired / angles off natural), host delays pack by **TurretRecenterFrames**
//!   (or angle-based frames) before CLOSING.
//!
//! - **Turret natural-position pitch/yaw residual** (AIUpdateInterface Turret):
//!   NaturalTurretAngle **-90**, NaturalTurretPitch **45**, Turn/Pitch rate
//!   **60** deg/s → **2** deg/frame, FirePitch **45**. Fire aims residual
//!   angles at target; recenter steps toward natural each frame.
//!
//! - **TurretAI idle-scan residual** (Bombardment ACTIVE idle gun):
//!   MinIdleScanInterval **500**ms → **15** frames, MaxIdleScanInterval
//!   **1000**ms → **30** frames, MinIdleScanAngle **0**, MaxIdleScanAngle
//!   **60** deg off NaturalTurretAngle. Idle residual schedules scan, rotates
//!   toward natural ± leftover `GameLogicRandomValue` / `GameLogicRandomValueReal`
//!   offset (not a scan-index min/max mix).
//!
//! - **TurretAI HoldTurret + idle-recenter residual**: after idle-scan completes,
//!   HOLD for RecenterTime (default **2** logic seconds → **60** frames; Strategy
//!   Center does not override RecenterTime) then RECENTER to natural pitch/yaw
//!   before scheduling the next idle scan (C++ IDLESCAN → HOLD → RECENTER → IDLE).
//!
//! - **TurretAI idle mood-target residual** (Bombardment ACTIVE idle gun):
//!   C++ `friend_checkForIdleMoodTarget` acquires an enemy in StrategyCenterGun
//!   range band (min **100** / max **400**), sets the turret target and flags
//!   `m_targetWasSetByIdleMood`; the next turret AIM update owns yaw/FirePitch.
//!   Mood target leaving range / dying clears
//!   the target so IDLESCAN can resume.
//!
//! - **TurretAI mood matrix Sleep/Passive residual** (AttitudeType):
//!   - Sleep → MAA_Affect_Range_IgnoreAll (no idle mood-target acquire)
//!   - Passive → MAA_Affect_Range_WaitForAttack (only last-damage retaliate)
//!   - Normal/Alert/Aggressive → free idle acquire residual
//!
//! - **Turret bone pitch/yaw drawable residual**: host exposes TurretAI
//!   pitch/yaw for presentation consumers (not full W3D Turret/TurretPitch bones).
//!
//! - **VisionObjectName residual**: createVisionObject is **disabled in retail
//!   C++** — host honesty documents the dead path (no spawn claim).
//!
//! - **Partition / AI vision mood range residual**: idle mood-target acquire is
//!   gated by Strategy Center VisionRange **400** (SearchAndDestroy × **2.0**
//!   scalar when ACTIVE). Host residual of getNextMoodTarget vision filter +
//!   weapon range band. Fail-closed: not full PartitionManager filter stack.
//!
//! Wave 62 residual pack (retail FactionBuilding / Weapon / BattlePlanUpdate honesty):
//! - Battle plan army residuals: Bombardment DAMAGE **120%**, HoldTheLine armor
//!   scalar **0.9**, SearchAndDestroy RANGE **120%** + Sight **1.2**
//! - Building residuals: HoldTheLine MaxHealth **2.0** PRESERVE_RATIO, S&D Sight
//!   **2.0** + DetectsStealth **Yes**
//! - Pack/unpack AnimationTime **7000**ms → **210**f all plans; TransitionIdle **0**
//! - BattlePlanChangeParalyzeTime **5000**ms → **150**f
//! - Strategy Center body residual: BuildCost **2500**, BuildTime **60**s → **1800**f,
//!   MaxHealth **1500**, Vision/Shroud **400**, EnergyProduction **-2**
//! - Message labels + ValidMemberKindOf residual tokens honesty
//!
//! Fail-closed honesty:
//! - Not full PartitionManager filter stack / AI pathfinder mood matrix
//!   (vision range + weapon band host residual closed)
//! - Not full W3D Turret/TurretPitch bone hierarchy GPU draw
//! - Not full VisionObjectName spawn residual (createVisionObject disabled retail)
//! - Not full ScatterRadius / ScaleWeaponSpeed artillery lob matrix
//! - Not network battle-plan replication (network deferred)

use super::{ObjectId, Weapon};
use generals_sim::battle_plan::BattlePlanBonuses;
use serde::{Deserialize, Serialize};

#[path = "host_strategy_center/battle_plan.rs"]
mod battle_plan;
#[path = "host_strategy_center/doors.rs"]
mod doors;
#[path = "host_strategy_center/mood.rs"]
mod mood;
#[path = "host_strategy_center/registry.rs"]
mod registry;
#[path = "host_strategy_center/snapshot.rs"]
mod snapshot;
#[cfg(test)]
#[path = "host_strategy_center/tests.rs"]
mod tests;
#[path = "host_strategy_center/turret.rs"]
mod turret;

pub use battle_plan::{
    BATTLE_PLAN_BOMBARDMENT_AUDIO, BATTLE_PLAN_BOMBARDMENT_MESSAGE,
    BATTLE_PLAN_BOMBARDMENT_PACK_AUDIO, BATTLE_PLAN_BOMBARDMENT_UNPACK_AUDIO,
    BATTLE_PLAN_HOLD_THE_LINE_AUDIO, BATTLE_PLAN_HOLD_THE_LINE_MESSAGE,
    BATTLE_PLAN_HOLD_THE_LINE_PACK_AUDIO, BATTLE_PLAN_HOLD_THE_LINE_UNPACK_AUDIO,
    BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK, BATTLE_PLAN_LOGIC_FPS, BATTLE_PLAN_PARALYZE_FRAMES,
    BATTLE_PLAN_PARALYZE_TIME_MS, BATTLE_PLAN_SEARCH_AND_DESTROY_AUDIO,
    BATTLE_PLAN_SEARCH_AND_DESTROY_IDLE_AUDIO, BATTLE_PLAN_SEARCH_AND_DESTROY_MESSAGE,
    BATTLE_PLAN_SEARCH_AND_DESTROY_PACK_AUDIO, BATTLE_PLAN_SEARCH_AND_DESTROY_UNPACK_AUDIO,
    BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK, BOMBARDMENT_DAMAGE_MULT,
    HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR, HostBattlePlan, SEARCH_AND_DESTROY_RANGE_MULT,
    SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR, STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR,
    STRATEGY_CENTER_SEARCH_AND_DESTROY_DETECTS_STEALTH,
    STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR, STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES,
    STRATEGY_CENTER_STEALTH_DETECTION_RANGE, STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
    STRATEGY_CENTER_STEALTH_DETECTION_RATE_MS, STRATEGY_CENTER_VISION_OBJECT_NAME,
    battle_plan_paralyze_frames_from_ms, battle_plan_paralyze_until_frame,
    is_legal_battle_plan_member, is_legal_battle_plan_member_cpp_mask,
    is_strategy_center_template, strategy_center_stealth_detection_range_when_enabled,
    strategy_center_stealth_detector_enabled_for_plan,
    strategy_center_vision_object_spawn_enabled_in_retail,
};
pub use doors::{
    BATTLE_PLAN_ANIMATION_FRAMES, BATTLE_PLAN_ANIMATION_TIME_MS,
    BATTLE_PLAN_TRANSITION_IDLE_FRAMES, HostBattlePlanDoor, HostBattlePlanDoorEvent,
    HostBattlePlanDoorState, HostBattlePlanTransition, battle_plan_animation_frames_from_ms,
    battle_plan_animation_ready_frame,
};
pub use mood::{
    HostAiAttitude, MAA_ACTION_OK, MAA_AFFECT_RANGE_IGNORE_ALL, MAA_AFFECT_RANGE_WAIT_FOR_ATTACK,
    STRATEGY_CENTER_BASE_VISION_RANGE, apply_strategy_center_search_and_destroy_sight,
    remove_strategy_center_search_and_destroy_sight, strategy_center_idle_mood_adjustment,
    strategy_center_mood_target_eligible, strategy_center_mood_target_eligible_with_attitude,
    strategy_center_mood_target_enemy_legal, strategy_center_mood_target_enemy_legal_with_vision,
    strategy_center_mood_target_in_vision, strategy_center_mood_target_should_clear,
    strategy_center_mood_target_should_clear_with_vision, strategy_center_mood_vision_range,
};
pub use registry::HostBattlePlanSelection;
pub(crate) use turret::{
    idle_scan_desired_angle_deg, idle_scan_desired_offset_deg, idle_scan_interval_frames,
};
pub use turret::{
    BATTLE_PLAN_TURRET_RECENTER_FRAMES, HostTurretBoneDrawable, STRATEGY_CENTER_FIRE_PITCH_DEG,
    STRATEGY_CENTER_GUN_DAMAGE, STRATEGY_CENTER_GUN_DELAY_FRAMES, STRATEGY_CENTER_GUN_MIN_RANGE,
    STRATEGY_CENTER_GUN_PRIMARY_RADIUS, STRATEGY_CENTER_GUN_PROJECTILE_SPEED,
    STRATEGY_CENTER_GUN_RANGE, STRATEGY_CENTER_GUN_SCATTER,
    STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY, STRATEGY_CENTER_GUN_WEAPON,
    STRATEGY_CENTER_MAX_IDLE_SCAN_ANGLE_DEG, STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES,
    STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG, STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES,
    STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
    STRATEGY_CENTER_RECENTER_TIME_FRAMES, STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG,
    STRATEGY_CENTER_TURRET_PITCH_DEG_PER_FRAME, STRATEGY_CENTER_TURRET_PITCH_RATE_DEG_PER_SEC,
    STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME, STRATEGY_CENTER_TURRET_TURN_RATE_DEG_PER_SEC,
    hold_turret_elapsed, hold_turret_until_frame, is_legal_strategy_center_gun_target,
    normalize_angle_deg, shortest_angle_delta_deg, step_turret_toward_angles,
    step_turret_toward_natural, strategy_center_gun_damage_at, strategy_center_gun_in_range,
    strategy_center_gun_reload_secs, strategy_center_gun_scatter_aim,
    strategy_center_gun_scatter_misses, strategy_center_gun_weapon, strategy_center_turret_aim_at,
    strategy_center_turret_bone_drawable, strategy_center_turret_is_natural,
    strategy_center_turret_is_natural_with_angles, strategy_center_turret_recenter_frames,
    turret_angles_are_natural, turret_angles_at, turret_recenter_frames_for_angles,
};

/// Host residual registry for Strategy Center battle plans.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostBattlePlanRegistry {
    next_id: u32,
    /// Per-player currently active residual plan (player_id → plan).
    active_by_player: Vec<(u32, HostBattlePlan)>,
    /// Recent selections (bookkeeping; unit flags live on objects).
    selections: Vec<HostBattlePlanSelection>,
    /// Per-center pack/unpack door residual states.
    #[serde(default)]
    door_states: Vec<HostBattlePlanDoorState>,
    /// Total plan selections (honesty).
    pub selection_count: u32,
    /// Total army member residual grants.
    pub buff_count: u32,
    /// Total building residual grants.
    pub building_bonus_count: u32,
    /// Total army members hit by BattlePlanChangeParalyze residual.
    #[serde(default)]
    pub paralyze_count: u32,
    /// Bombardment turret residual fires (StrategyCenterGun).
    #[serde(default)]
    pub turret_fire_count: u32,
    /// Units hit by StrategyCenterGun residual splash/intended.
    #[serde(default)]
    pub turret_units_hit: u32,
    /// StealthDetectorUpdate residual enables (SearchAndDestroy setSDEnabled).
    #[serde(default)]
    pub stealth_detector_enable_count: u32,
    /// StealthDetectorUpdate residual disables.
    #[serde(default)]
    pub stealth_detector_disable_count: u32,
    /// Pack/unpack door residual transitions started (OPENING or CLOSING).
    #[serde(default)]
    pub door_transition_count: u32,
    /// Door residual reached WAITING_TO_CLOSE (unpack complete residual).
    #[serde(default)]
    pub door_active_count: u32,
    /// Delayed setBattlePlan apply residuals (BecameActive → army/building buffs).
    #[serde(default)]
    pub delayed_active_apply_count: u32,
    /// setBattlePlan(NONE) clear residuals (BeganPacking).
    #[serde(default)]
    pub pack_clear_count: u32,
    /// Bombardment turret recenter residual starts before pack.
    #[serde(default)]
    pub turret_recenter_count: u32,
    /// TurretAI idle-scan residual starts (Bombardment ACTIVE idle).
    #[serde(default)]
    pub turret_idle_scan_start_count: u32,
    /// TurretAI idle-scan residual completions (angles reached desired).
    #[serde(default)]
    pub turret_idle_scan_complete_count: u32,
    /// TurretAI HoldTurret residual starts (after idle-scan complete).
    #[serde(default)]
    pub turret_hold_start_count: u32,
    /// TurretAI HoldTurret residual completions (elapsed → idle recenter).
    #[serde(default)]
    pub turret_hold_complete_count: u32,
    /// TurretAI idle-recenter residual starts (after Hold → RECENTER).
    #[serde(default)]
    pub turret_idle_recenter_start_count: u32,
    /// TurretAI idle-recenter residual completions (angles back to natural).
    #[serde(default)]
    pub turret_idle_recenter_complete_count: u32,
    /// TurretAI idle mood-target residual acquisitions.
    #[serde(default)]
    pub turret_mood_target_acquire_count: u32,
    /// TurretAI idle mood-target residual clears (out of range / dead).
    #[serde(default)]
    pub turret_mood_target_clear_count: u32,
}
