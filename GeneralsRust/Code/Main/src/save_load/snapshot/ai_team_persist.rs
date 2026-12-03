//! Persist live team common-attack targets and AI waypoint / order state.
//!
//! C++ `Team::xfer` (`Team.cpp:2666`) writes `m_commonAttackTarget`.
//! The receiving TeamFactory chunk owns that target per Team instance.
//! C++ `AIUpdateInterface::xfer`
//! (`AIUpdate.cpp:4995-5105`) writes waypoint IDs, the waypoint queue,
//! `m_path`, `m_requestedDestination`, `m_currentVictimID`, path flags,
//! `m_lastCommandSource`, `m_ignoreObstacleID`, `m_finalPosition` /
//! `m_doFinalPosition`, and `m_canPathThroughUnits`.
//! Live `ObjectSnapshot` clones `movement` (path + index + target) but
//! those AI-order residuals never left the live object.
//! On complete world restore those object records remain authoritative for
//! Movement; the TMAI suffix applies only the AI-order fields not represented
//! there. The standalone tail API keeps its historical path-overlay behavior.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No world snapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::pathfinding::PendingHostPath;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const TMAI_MAGIC: &[u8; 4] = b"TMAI";
/// The only TMAI layout read or written; older Rust-only layouts are not C++
/// save data and are rejected. queue_for_path_frames is the actor's absolute
/// C++ retry frame.
const TMAI_VERSION: u32 = 19;

fn default_fast_as_possible_order() -> f32 {
    999_999.0
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TeamCommonAttackPersist {
    team: String,
    target_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PendingPathPersist {
    start: [f32; 3],
    destination: [f32; 3],
    waypoints: Vec<[f32; 3]>,
    aircraft: bool,
    surfaces: u32,
    is_crusher: bool,
    ignore_obstacle: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ObjectAiOrderPersist {
    object_id: u32,
    path: Vec<[f32; 3]>,
    /// Ordinal in this flattened remaining-only TMAI path, not a raw route index.
    path_cursor_ordinal: u32,
    target_position: Option<[f32; 3]>,
    requested_destination: Option<[f32; 3]>,
    requested_victim_id: u32,
    waiting_for_path: bool,
    is_exact_path: bool,
    is_attack_path: bool,
    is_approach_path: bool,
    is_safe_path: bool,
    pending_waypoint_labels: Vec<String>,
    completed_waypoint_labels: Vec<String>,
    queue_for_path_frames: u32,
    group_speed_factor: f32,
    pending_path: Option<PendingPathPersist>,
    /// C++ `AIUpdateInterface::m_attitude` (Sleep=-2 … Aggressive=2).
    #[serde(default)]
    ai_attitude: i8,
    /// C++ `AIUpdateInterface::m_doFinalPosition`.
    #[serde(default)]
    do_final_position: bool,
    /// C++ `AIUpdateInterface::m_finalPosition` (host Y-up).
    #[serde(default)]
    final_position: [f32; 3],
    /// C++ `AIUpdateInterface::m_ignoreObstacleID` (0 = none).
    #[serde(default)]
    ignored_obstacle_id: u32,
    /// C++ `AIUpdateInterface::m_pathExtraDistance`, xfer'd right after the obstacle.
    #[serde(default)]
    path_extra_distance: f32,
    /// C++ `AIUpdateInterface::m_canPathThroughUnits`.
    #[serde(default)]
    can_path_through_units: bool,
    /// C++ `AIUpdateInterface::m_lastCommandSource` (CommandSourceType ordinal).
    #[serde(default = "default_last_command_source")]
    last_command_source: u32,
    /// Move kept while the unit cannot path yet. Not a locomotor goal.
    #[serde(default)]
    pending_move: Option<[f32; 3]>,
    /// C++ `AIUpdateInterface::m_repulsor2` (0 = none).
    #[serde(default)]
    safe_path_repulsor2: u32,
    /// C++ `AIUpdateInterface::m_moveOutOfWay1` (0 = none).
    #[serde(default)]
    move_away_from: u32,
    /// C++ `m_locomotorGoalType` / `m_locomotorGoalData` angle.
    #[serde(default)]
    locomotor_goal_type: u8,
    #[serde(default)]
    locomotor_goal_angle: f32,
    /// C++ `AIUpdateInterface::m_nextMoodCheckTime`.
    #[serde(default)]
    next_mood_check_time: u32,
    /// C++ `AIUpdateInterface::m_crateCreated` (0 = none).
    #[serde(default)]
    crate_created: u32,
    /// C++ `AIUpdate::m_desiredSpeed`. `999999` is as fast as possible.
    #[serde(default = "default_fast_as_possible_order")]
    desired_speed: f32,
    /// C++ `AIUpdateInterface::m_moveOutOfWay2` (0 = none).
    #[serde(default)]
    move_away_from_2: u32,
    /// Frames left in AI_MOVE_OUT_OF_THE_WAY. 0 means the ids are idle.
    #[serde(default)]
    move_away_frames: u32,
}

// Version 11 appends canonical movement runtime without changing v10 orders.
// AIInternalMoveToState::xfer preserves goal, prior path goal and timestamp;
// deriving the prior goal from a target's current pose changes repath timing.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV11 {
    ai: AiTeamPersistPayload,
    movement_runtime: Vec<MovementRuntimePersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct WaypointIdentityPersist {
    receiver: u32,
    pending: Option<u32>,
    completed: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV12 {
    previous: AiTeamPersistPayloadV11,
    waypoints: Vec<WaypointIdentityPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PendingFollowPathAppends {
    receiver: u32,
    goals: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV13 {
    previous: AiTeamPersistPayloadV12,
    pending_appends: Vec<PendingFollowPathAppends>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV14 {
    previous: AiTeamPersistPayloadV13,
    pending_order: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV16 {
    previous: AiTeamPersistPayloadV14,
    final_goals: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PathGoalCellPersist {
    receiver: u32,
    cell: (i32, i32),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV17 {
    previous: AiTeamPersistPayloadV16,
    goal_cells: Vec<PathGoalCellPersist>,
    pending_quick_goals: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PathGoalLayerPersist {
    receiver: u32,
    layer: u8,
    on_ground: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV18 {
    previous: AiTeamPersistPayloadV17,
    goal_layers: Vec<PathGoalLayerPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayloadV19 {
    previous: AiTeamPersistPayloadV18,
    position_cells: Vec<PathGoalCellPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct MovementRuntimePersist {
    receiver: u32,
    goal_object: Option<u32>,
    path_goal_position: Option<[f32; 3]>,
    path_timestamp: u32,
    // Guard/panic can override the host's projected template width.
    wander_width_override: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AiTeamPersistPayload {
    team_targets: Vec<TeamCommonAttackPersist>,
    orders: Vec<ObjectAiOrderPersist>,
}


/// Bit-exact finite f32 cell in typed TMAI state. It serializes as the same
/// four-byte IEEE-754 value on both the typed serde wire and the legacy
/// bincode payload, while equality compares the exact bits (-0.0 included).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct F32Bits(u32);

impl F32Bits {
    pub fn from_f32(value: f32) -> Self {
        Self(value.to_bits())
    }

    pub fn to_f32(self) -> f32 {
        f32::from_bits(self.0)
    }

    pub fn to_bits(self) -> u32 {
        self.0
    }

    fn is_finite(self) -> bool {
        self.to_f32().is_finite()
    }
}

impl Serialize for F32Bits {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_f32(self.to_f32())
    }
}

impl<'de> Deserialize<'de> for F32Bits {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(Self::from_f32(f32::deserialize(deserializer)?))
    }
}

fn arr_bits(value: [f32; 3]) -> [F32Bits; 3] {
    [
        F32Bits::from_f32(value[0]),
        F32Bits::from_f32(value[1]),
        F32Bits::from_f32(value[2]),
    ]
}

fn arr_legacy(value: [F32Bits; 3]) -> [f32; 3] {
    [value[0].to_f32(), value[1].to_f32(), value[2].to_f32()]
}

fn opt_arr_bits(value: Option<[f32; 3]>) -> Option<[F32Bits; 3]> {
    value.map(arr_bits)
}

fn opt_arr_legacy(value: Option<[F32Bits; 3]>) -> Option<[f32; 3]> {
    value.map(arr_legacy)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TeamCommonAttackSnapshot {
    pub team: String,
    pub target_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PendingPathSnapshot {
    pub start: [F32Bits; 3],
    pub destination: [F32Bits; 3],
    pub waypoints: Vec<[F32Bits; 3]>,
    pub aircraft: bool,
    pub surfaces: u32,
    pub is_crusher: bool,
    pub ignore_obstacle: u32,
}

/// Typed TMAI order row. The field order and names mirror the legacy v10+
/// positional row exactly; float fields compare and re-encode by IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ObjectAiOrderSnapshot {
    pub object_id: u32,
    pub path: Vec<[F32Bits; 3]>,
    pub path_cursor_ordinal: u32,
    pub target_position: Option<[F32Bits; 3]>,
    pub requested_destination: Option<[F32Bits; 3]>,
    pub requested_victim_id: u32,
    pub waiting_for_path: bool,
    pub is_exact_path: bool,
    pub is_attack_path: bool,
    pub is_approach_path: bool,
    pub is_safe_path: bool,
    pub pending_waypoint_labels: Vec<String>,
    pub completed_waypoint_labels: Vec<String>,
    pub queue_for_path_frames: u32,
    pub group_speed_factor: F32Bits,
    pub pending_path: Option<PendingPathSnapshot>,
    pub ai_attitude: i8,
    pub do_final_position: bool,
    pub final_position: [F32Bits; 3],
    pub ignored_obstacle_id: u32,
    pub path_extra_distance: F32Bits,
    pub can_path_through_units: bool,
    pub last_command_source: u32,
    pub pending_move: Option<[F32Bits; 3]>,
    pub safe_path_repulsor2: u32,
    pub move_away_from: u32,
    pub locomotor_goal_type: u8,
    pub locomotor_goal_angle: F32Bits,
    pub next_mood_check_time: u32,
    pub crate_created: u32,
    pub desired_speed: F32Bits,
    pub move_away_from_2: u32,
    pub move_away_frames: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamOrdersSnapshot {
    pub team_targets: Vec<TeamCommonAttackSnapshot>,
    pub orders: Vec<ObjectAiOrderSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MovementRuntimeSnapshot {
    pub receiver: u32,
    pub goal_object: Option<u32>,
    pub path_goal_position: Option<[F32Bits; 3]>,
    pub path_timestamp: u32,
    pub wander_width_override: Option<F32Bits>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV11Snapshot {
    pub ai: AiTeamOrdersSnapshot,
    pub movement_runtime: Vec<MovementRuntimeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WaypointIdentitySnapshot {
    pub receiver: u32,
    pub pending: Option<u32>,
    pub completed: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV12Snapshot {
    pub previous: AiTeamPayloadV11Snapshot,
    pub waypoints: Vec<WaypointIdentitySnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PendingFollowPathAppendsSnapshot {
    pub receiver: u32,
    pub goals: Vec<[F32Bits; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV13Snapshot {
    pub previous: AiTeamPayloadV12Snapshot,
    pub pending_appends: Vec<PendingFollowPathAppendsSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV14Snapshot {
    pub previous: AiTeamPayloadV13Snapshot,
    pub pending_order: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV16Snapshot {
    pub previous: AiTeamPayloadV14Snapshot,
    pub final_goals: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PathGoalCellSnapshot {
    pub receiver: u32,
    pub cell: (i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV17Snapshot {
    pub previous: AiTeamPayloadV16Snapshot,
    pub goal_cells: Vec<PathGoalCellSnapshot>,
    pub pending_quick_goals: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PathGoalLayerSnapshot {
    pub receiver: u32,
    pub layer: u8,
    pub on_ground: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV18Snapshot {
    pub previous: AiTeamPayloadV17Snapshot,
    pub goal_layers: Vec<PathGoalLayerSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AiTeamPayloadV19Snapshot {
    pub previous: AiTeamPayloadV18Snapshot,
    pub position_cells: Vec<PathGoalCellSnapshot>,
}

/// Schema-111 typed TMAI continuation. The enum variant is part of the saved
/// shape because versions 11–19 are additive nested legacy layouts; v15 keeps
/// the v14 byte shape but changes `queue_for_path_frames` from a countdown to
/// an absolute frame. Preserving the variant and outer record version lets a
/// detached legacy record re-encode byte-for-byte without inventing fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiTeamRecordSnapshot {
    V11(AiTeamPayloadV11Snapshot),
    V12(AiTeamPayloadV12Snapshot),
    V13(AiTeamPayloadV13Snapshot),
    V14(AiTeamPayloadV14Snapshot),
    V15(AiTeamPayloadV14Snapshot),
    V16(AiTeamPayloadV16Snapshot),
    V17(AiTeamPayloadV17Snapshot),
    V18(AiTeamPayloadV18Snapshot),
    V19(AiTeamPayloadV19Snapshot),
}

fn team_target_to_typed(row: &TeamCommonAttackPersist) -> TeamCommonAttackSnapshot {
    TeamCommonAttackSnapshot {
        team: row.team.clone(),
        target_id: row.target_id,
    }
}

fn team_target_to_legacy(row: &TeamCommonAttackSnapshot) -> TeamCommonAttackPersist {
    TeamCommonAttackPersist {
        team: row.team.clone(),
        target_id: row.target_id,
    }
}

fn pending_path_to_typed(row: &PendingPathPersist) -> PendingPathSnapshot {
    PendingPathSnapshot {
        start: arr_bits(row.start),
        destination: arr_bits(row.destination),
        waypoints: row.waypoints.iter().copied().map(arr_bits).collect(),
        aircraft: row.aircraft,
        surfaces: row.surfaces,
        is_crusher: row.is_crusher,
        ignore_obstacle: row.ignore_obstacle,
    }
}

fn pending_path_to_legacy(row: &PendingPathSnapshot) -> PendingPathPersist {
    PendingPathPersist {
        start: arr_legacy(row.start),
        destination: arr_legacy(row.destination),
        waypoints: row.waypoints.iter().copied().map(arr_legacy).collect(),
        aircraft: row.aircraft,
        surfaces: row.surfaces,
        is_crusher: row.is_crusher,
        ignore_obstacle: row.ignore_obstacle,
    }
}

fn order_to_typed(row: &ObjectAiOrderPersist) -> ObjectAiOrderSnapshot {
    ObjectAiOrderSnapshot {
        object_id: row.object_id,
        path: row.path.iter().copied().map(arr_bits).collect(),
        path_cursor_ordinal: row.path_cursor_ordinal,
        target_position: opt_arr_bits(row.target_position),
        requested_destination: opt_arr_bits(row.requested_destination),
        requested_victim_id: row.requested_victim_id,
        waiting_for_path: row.waiting_for_path,
        is_exact_path: row.is_exact_path,
        is_attack_path: row.is_attack_path,
        is_approach_path: row.is_approach_path,
        is_safe_path: row.is_safe_path,
        pending_waypoint_labels: row.pending_waypoint_labels.clone(),
        completed_waypoint_labels: row.completed_waypoint_labels.clone(),
        queue_for_path_frames: row.queue_for_path_frames,
        group_speed_factor: F32Bits::from_f32(row.group_speed_factor),
        pending_path: row.pending_path.as_ref().map(pending_path_to_typed),
        ai_attitude: row.ai_attitude,
        do_final_position: row.do_final_position,
        final_position: arr_bits(row.final_position),
        ignored_obstacle_id: row.ignored_obstacle_id,
        path_extra_distance: F32Bits::from_f32(row.path_extra_distance),
        can_path_through_units: row.can_path_through_units,
        last_command_source: row.last_command_source,
        pending_move: opt_arr_bits(row.pending_move),
        safe_path_repulsor2: row.safe_path_repulsor2,
        move_away_from: row.move_away_from,
        locomotor_goal_type: row.locomotor_goal_type,
        locomotor_goal_angle: F32Bits::from_f32(row.locomotor_goal_angle),
        next_mood_check_time: row.next_mood_check_time,
        crate_created: row.crate_created,
        desired_speed: F32Bits::from_f32(row.desired_speed),
        move_away_from_2: row.move_away_from_2,
        move_away_frames: row.move_away_frames,
    }
}

fn order_to_legacy(row: &ObjectAiOrderSnapshot) -> ObjectAiOrderPersist {
    ObjectAiOrderPersist {
        object_id: row.object_id,
        path: row.path.iter().copied().map(arr_legacy).collect(),
        path_cursor_ordinal: row.path_cursor_ordinal,
        target_position: opt_arr_legacy(row.target_position),
        requested_destination: opt_arr_legacy(row.requested_destination),
        requested_victim_id: row.requested_victim_id,
        waiting_for_path: row.waiting_for_path,
        is_exact_path: row.is_exact_path,
        is_attack_path: row.is_attack_path,
        is_approach_path: row.is_approach_path,
        is_safe_path: row.is_safe_path,
        pending_waypoint_labels: row.pending_waypoint_labels.clone(),
        completed_waypoint_labels: row.completed_waypoint_labels.clone(),
        queue_for_path_frames: row.queue_for_path_frames,
        group_speed_factor: row.group_speed_factor.to_f32(),
        pending_path: row.pending_path.as_ref().map(pending_path_to_legacy),
        ai_attitude: row.ai_attitude,
        do_final_position: row.do_final_position,
        final_position: arr_legacy(row.final_position),
        ignored_obstacle_id: row.ignored_obstacle_id,
        path_extra_distance: row.path_extra_distance.to_f32(),
        can_path_through_units: row.can_path_through_units,
        last_command_source: row.last_command_source,
        pending_move: opt_arr_legacy(row.pending_move),
        safe_path_repulsor2: row.safe_path_repulsor2,
        move_away_from: row.move_away_from,
        locomotor_goal_type: row.locomotor_goal_type,
        locomotor_goal_angle: row.locomotor_goal_angle.to_f32(),
        next_mood_check_time: row.next_mood_check_time,
        crate_created: row.crate_created,
        desired_speed: row.desired_speed.to_f32(),
        move_away_from_2: row.move_away_from_2,
        move_away_frames: row.move_away_frames,
    }
}

fn orders_to_typed(row: &AiTeamPersistPayload) -> AiTeamOrdersSnapshot {
    AiTeamOrdersSnapshot {
        team_targets: row.team_targets.iter().map(team_target_to_typed).collect(),
        orders: row.orders.iter().map(order_to_typed).collect(),
    }
}

fn orders_to_legacy(row: &AiTeamOrdersSnapshot) -> AiTeamPersistPayload {
    AiTeamPersistPayload {
        team_targets: row.team_targets.iter().map(team_target_to_legacy).collect(),
        orders: row.orders.iter().map(order_to_legacy).collect(),
    }
}

fn movement_to_typed(row: &MovementRuntimePersist) -> MovementRuntimeSnapshot {
    MovementRuntimeSnapshot {
        receiver: row.receiver,
        goal_object: row.goal_object,
        path_goal_position: opt_arr_bits(row.path_goal_position),
        path_timestamp: row.path_timestamp,
        wander_width_override: row.wander_width_override.map(F32Bits::from_f32),
    }
}

fn movement_to_legacy(row: &MovementRuntimeSnapshot) -> MovementRuntimePersist {
    MovementRuntimePersist {
        receiver: row.receiver,
        goal_object: row.goal_object,
        path_goal_position: opt_arr_legacy(row.path_goal_position),
        path_timestamp: row.path_timestamp,
        wander_width_override: row.wander_width_override.map(F32Bits::to_f32),
    }
}

fn v11_to_typed(row: &AiTeamPersistPayloadV11) -> AiTeamPayloadV11Snapshot {
    AiTeamPayloadV11Snapshot {
        ai: orders_to_typed(&row.ai),
        movement_runtime: row.movement_runtime.iter().map(movement_to_typed).collect(),
    }
}

fn v11_to_legacy(row: &AiTeamPayloadV11Snapshot) -> AiTeamPersistPayloadV11 {
    AiTeamPersistPayloadV11 {
        ai: orders_to_legacy(&row.ai),
        movement_runtime: row.movement_runtime.iter().map(movement_to_legacy).collect(),
    }
}

fn waypoint_to_typed(row: &WaypointIdentityPersist) -> WaypointIdentitySnapshot {
    WaypointIdentitySnapshot {
        receiver: row.receiver,
        pending: row.pending,
        completed: row.completed,
    }
}

fn waypoint_to_legacy(row: &WaypointIdentitySnapshot) -> WaypointIdentityPersist {
    WaypointIdentityPersist {
        receiver: row.receiver,
        pending: row.pending,
        completed: row.completed,
    }
}

fn v12_to_typed(row: &AiTeamPersistPayloadV12) -> AiTeamPayloadV12Snapshot {
    AiTeamPayloadV12Snapshot {
        previous: v11_to_typed(&row.previous),
        waypoints: row.waypoints.iter().map(waypoint_to_typed).collect(),
    }
}

fn v12_to_legacy(row: &AiTeamPayloadV12Snapshot) -> AiTeamPersistPayloadV12 {
    AiTeamPersistPayloadV12 {
        previous: v11_to_legacy(&row.previous),
        waypoints: row.waypoints.iter().map(waypoint_to_legacy).collect(),
    }
}

fn appends_to_typed(row: &PendingFollowPathAppends) -> PendingFollowPathAppendsSnapshot {
    PendingFollowPathAppendsSnapshot {
        receiver: row.receiver,
        goals: row.goals.iter().copied().map(arr_bits).collect(),
    }
}

fn appends_to_legacy(row: &PendingFollowPathAppendsSnapshot) -> PendingFollowPathAppends {
    PendingFollowPathAppends {
        receiver: row.receiver,
        goals: row.goals.iter().copied().map(arr_legacy).collect(),
    }
}

fn v13_to_typed(row: &AiTeamPersistPayloadV13) -> AiTeamPayloadV13Snapshot {
    AiTeamPayloadV13Snapshot {
        previous: v12_to_typed(&row.previous),
        pending_appends: row.pending_appends.iter().map(appends_to_typed).collect(),
    }
}

fn v13_to_legacy(row: &AiTeamPayloadV13Snapshot) -> AiTeamPersistPayloadV13 {
    AiTeamPersistPayloadV13 {
        previous: v12_to_legacy(&row.previous),
        pending_appends: row.pending_appends.iter().map(appends_to_legacy).collect(),
    }
}

fn v14_to_typed(row: &AiTeamPersistPayloadV14) -> AiTeamPayloadV14Snapshot {
    AiTeamPayloadV14Snapshot {
        previous: v13_to_typed(&row.previous),
        pending_order: row.pending_order.clone(),
    }
}

fn v14_to_legacy(row: &AiTeamPayloadV14Snapshot) -> AiTeamPersistPayloadV14 {
    AiTeamPersistPayloadV14 {
        previous: v13_to_legacy(&row.previous),
        pending_order: row.pending_order.clone(),
    }
}

fn v16_to_typed(row: &AiTeamPersistPayloadV16) -> AiTeamPayloadV16Snapshot {
    AiTeamPayloadV16Snapshot {
        previous: v14_to_typed(&row.previous),
        final_goals: row.final_goals.clone(),
    }
}

fn v16_to_legacy(row: &AiTeamPayloadV16Snapshot) -> AiTeamPersistPayloadV16 {
    AiTeamPersistPayloadV16 {
        previous: v14_to_legacy(&row.previous),
        final_goals: row.final_goals.clone(),
    }
}

fn goal_cell_to_typed(row: &PathGoalCellPersist) -> PathGoalCellSnapshot {
    PathGoalCellSnapshot {
        receiver: row.receiver,
        cell: row.cell,
    }
}

fn goal_cell_to_legacy(row: &PathGoalCellSnapshot) -> PathGoalCellPersist {
    PathGoalCellPersist {
        receiver: row.receiver,
        cell: row.cell,
    }
}

fn v17_to_typed(row: &AiTeamPersistPayloadV17) -> AiTeamPayloadV17Snapshot {
    AiTeamPayloadV17Snapshot {
        previous: v16_to_typed(&row.previous),
        goal_cells: row.goal_cells.iter().map(goal_cell_to_typed).collect(),
        pending_quick_goals: row.pending_quick_goals.clone(),
    }
}

fn v17_to_legacy(row: &AiTeamPayloadV17Snapshot) -> AiTeamPersistPayloadV17 {
    AiTeamPersistPayloadV17 {
        previous: v16_to_legacy(&row.previous),
        goal_cells: row.goal_cells.iter().map(goal_cell_to_legacy).collect(),
        pending_quick_goals: row.pending_quick_goals.clone(),
    }
}

fn goal_layer_to_typed(row: &PathGoalLayerPersist) -> PathGoalLayerSnapshot {
    PathGoalLayerSnapshot {
        receiver: row.receiver,
        layer: row.layer,
        on_ground: row.on_ground,
    }
}

fn goal_layer_to_legacy(row: &PathGoalLayerSnapshot) -> PathGoalLayerPersist {
    PathGoalLayerPersist {
        receiver: row.receiver,
        layer: row.layer,
        on_ground: row.on_ground,
    }
}

fn v18_to_typed(row: &AiTeamPersistPayloadV18) -> AiTeamPayloadV18Snapshot {
    AiTeamPayloadV18Snapshot {
        previous: v17_to_typed(&row.previous),
        goal_layers: row.goal_layers.iter().map(goal_layer_to_typed).collect(),
    }
}

fn v18_to_legacy(row: &AiTeamPayloadV18Snapshot) -> AiTeamPersistPayloadV18 {
    AiTeamPersistPayloadV18 {
        previous: v17_to_legacy(&row.previous),
        goal_layers: row.goal_layers.iter().map(goal_layer_to_legacy).collect(),
    }
}

fn v19_to_typed(row: &AiTeamPersistPayloadV19) -> AiTeamPayloadV19Snapshot {
    AiTeamPayloadV19Snapshot {
        previous: v18_to_typed(&row.previous),
        position_cells: row.position_cells.iter().map(goal_cell_to_typed).collect(),
    }
}

fn v19_to_legacy(row: &AiTeamPayloadV19Snapshot) -> AiTeamPersistPayloadV19 {
    AiTeamPersistPayloadV19 {
        previous: v18_to_legacy(&row.previous),
        position_cells: row.position_cells.iter().map(goal_cell_to_legacy).collect(),
    }
}

enum LegacyAiTeamEnvelope {
    V11(AiTeamPersistPayloadV11),
    V12(AiTeamPersistPayloadV12),
    V13(AiTeamPersistPayloadV13),
    V14(AiTeamPersistPayloadV14),
    V15(AiTeamPersistPayloadV14),
    V16(AiTeamPersistPayloadV16),
    V17(AiTeamPersistPayloadV17),
    V18(AiTeamPersistPayloadV18),
    V19(AiTeamPersistPayloadV19),
}

fn typed_to_legacy_envelope(row: &AiTeamRecordSnapshot) -> LegacyAiTeamEnvelope {
    match row {
        AiTeamRecordSnapshot::V11(payload) => LegacyAiTeamEnvelope::V11(v11_to_legacy(payload)),
        AiTeamRecordSnapshot::V12(payload) => LegacyAiTeamEnvelope::V12(v12_to_legacy(payload)),
        AiTeamRecordSnapshot::V13(payload) => LegacyAiTeamEnvelope::V13(v13_to_legacy(payload)),
        AiTeamRecordSnapshot::V14(payload) => LegacyAiTeamEnvelope::V14(v14_to_legacy(payload)),
        AiTeamRecordSnapshot::V15(payload) => LegacyAiTeamEnvelope::V15(v14_to_legacy(payload)),
        AiTeamRecordSnapshot::V16(payload) => LegacyAiTeamEnvelope::V16(v16_to_legacy(payload)),
        AiTeamRecordSnapshot::V17(payload) => LegacyAiTeamEnvelope::V17(v17_to_legacy(payload)),
        AiTeamRecordSnapshot::V18(payload) => LegacyAiTeamEnvelope::V18(v18_to_legacy(payload)),
        AiTeamRecordSnapshot::V19(payload) => LegacyAiTeamEnvelope::V19(v19_to_legacy(payload)),
    }
}

struct NormalizedAiTeamPayload {
    payload: AiTeamPersistPayload,
    movement_runtime: Vec<MovementRuntimePersist>,
    waypoint_identities: Vec<WaypointIdentityPersist>,
    pending_appends: Vec<PendingFollowPathAppends>,
    pending_order: Option<Vec<u32>>,
    final_goals: Option<Vec<u32>>,
    goal_cells: Option<Vec<PathGoalCellPersist>>,
    pending_quick_goals: Option<Vec<u32>>,
    goal_layers: Option<Vec<PathGoalLayerPersist>>,
    position_cells: Option<Vec<PathGoalCellPersist>>,
    absolute_retry_frames: bool,
}

fn normalize_v11(envelope: AiTeamPersistPayloadV11, absolute_retry_frames: bool) -> NormalizedAiTeamPayload {
    NormalizedAiTeamPayload {
        payload: envelope.ai,
        movement_runtime: envelope.movement_runtime,
        waypoint_identities: Vec::new(),
        pending_appends: Vec::new(),
        pending_order: None,
        final_goals: None,
        goal_cells: None,
        pending_quick_goals: None,
        goal_layers: None,
        position_cells: None,
        absolute_retry_frames,
    }
}

fn normalize_v12(current: AiTeamPersistPayloadV12, absolute_retry_frames: bool) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v11(envelope, absolute_retry_frames);
    parts.waypoint_identities = current.waypoints;
    parts
}

fn normalize_v13(current: AiTeamPersistPayloadV13, absolute_retry_frames: bool) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v12(envelope, absolute_retry_frames);
    parts.pending_appends = current.pending_appends;
    parts
}

fn normalize_v14(current: AiTeamPersistPayloadV14, absolute_retry_frames: bool) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v13(envelope, absolute_retry_frames);
    parts.pending_order = Some(current.pending_order);
    parts
}

fn normalize_v16(current: AiTeamPersistPayloadV16) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v14(envelope, true);
    parts.final_goals = Some(current.final_goals);
    parts
}

fn normalize_v17(current: AiTeamPersistPayloadV17) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v16(envelope);
    parts.goal_cells = Some(current.goal_cells);
    parts.pending_quick_goals = Some(current.pending_quick_goals);
    parts
}

fn normalize_v18(current: AiTeamPersistPayloadV18) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v17(envelope);
    parts.goal_layers = Some(current.goal_layers);
    parts
}

fn normalize_v19(current: AiTeamPersistPayloadV19) -> NormalizedAiTeamPayload {
    let envelope = current.previous;
    let mut parts = normalize_v18(envelope);
    parts.position_cells = Some(current.position_cells);
    parts
}

fn normalize_legacy_envelope(envelope: LegacyAiTeamEnvelope) -> NormalizedAiTeamPayload {
    match envelope {
        LegacyAiTeamEnvelope::V11(payload) => normalize_v11(payload, false),
        LegacyAiTeamEnvelope::V12(payload) => normalize_v12(payload, false),
        LegacyAiTeamEnvelope::V13(payload) => normalize_v13(payload, false),
        LegacyAiTeamEnvelope::V14(payload) => normalize_v14(payload, false),
        LegacyAiTeamEnvelope::V15(payload) => normalize_v14(payload, true),
        LegacyAiTeamEnvelope::V16(payload) => normalize_v16(payload),
        LegacyAiTeamEnvelope::V17(payload) => normalize_v17(payload),
        LegacyAiTeamEnvelope::V18(payload) => normalize_v18(payload),
        LegacyAiTeamEnvelope::V19(payload) => normalize_v19(payload),
    }
}

fn decode_exact<T: DeserializeOwned>(bytes: &[u8], version: u32) -> SaveLoadResult<T> {
    let (value, used): (T, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(|error| {
            SaveLoadError::Corrupted(format!("TMAI v{version} decode: {error}"))
        })?;
    if used != bytes.len() {
        return Err(SaveLoadError::Corrupted(
            "TMAI trailing payload or duplicate frame".into(),
        ));
    }
    Ok(value)
}

/// Decode an exact legacy TMAI payload. Versions 11–19 are the additive
/// nested runtime layouts; v15 shares the v14 byte shape and differs only in
/// retry-frame semantics. Trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<AiTeamRecordSnapshot> {
    let typed = match version {
        11 => AiTeamRecordSnapshot::V11(v11_to_typed(&decode_exact::<AiTeamPersistPayloadV11>(bytes, version)?)),
        12 => AiTeamRecordSnapshot::V12(v12_to_typed(&decode_exact::<AiTeamPersistPayloadV12>(bytes, version)?)),
        13 => AiTeamRecordSnapshot::V13(v13_to_typed(&decode_exact::<AiTeamPersistPayloadV13>(bytes, version)?)),
        14 => AiTeamRecordSnapshot::V14(v14_to_typed(&decode_exact::<AiTeamPersistPayloadV14>(bytes, version)?)),
        15 => AiTeamRecordSnapshot::V15(v14_to_typed(&decode_exact::<AiTeamPersistPayloadV14>(bytes, version)?)),
        16 => AiTeamRecordSnapshot::V16(v16_to_typed(&decode_exact::<AiTeamPersistPayloadV16>(bytes, version)?)),
        17 => AiTeamRecordSnapshot::V17(v17_to_typed(&decode_exact::<AiTeamPersistPayloadV17>(bytes, version)?)),
        18 => AiTeamRecordSnapshot::V18(v18_to_typed(&decode_exact::<AiTeamPersistPayloadV18>(bytes, version)?)),
        19 => AiTeamRecordSnapshot::V19(v19_to_typed(&decode_exact::<AiTeamPersistPayloadV19>(bytes, version)?)),
        _ => {
            return Err(SaveLoadError::Corrupted(format!(
                "unknown TMAI suffix version {version}"
            )))
        }
    };
    validate_typed_payload(version, &typed)?;
    Ok(typed)
}

/// Re-encode the exact legacy positional payload for this record's outer
/// version. No missing post-version fields are invented during migration.
pub(crate) fn encode_typed_payload(
    version: u32,
    payload: &AiTeamRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, payload)?;
    match typed_to_legacy_envelope(payload) {
        LegacyAiTeamEnvelope::V11(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V12(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V13(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V14(row) | LegacyAiTeamEnvelope::V15(row) => {
            bincode_legacy::serialize(&row)
        }
        LegacyAiTeamEnvelope::V16(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V17(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V18(row) => bincode_legacy::serialize(&row),
        LegacyAiTeamEnvelope::V19(row) => bincode_legacy::serialize(&row),
    }
    .map_err(|error| SaveLoadError::Corrupted(format!("TMAI typed encode: {error}")))
}

fn finite_arr(value: [f32; 3]) -> bool {
    value.iter().all(|value| value.is_finite())
}

fn finite_opt_arr(value: Option<[f32; 3]>) -> bool {
    value.is_none_or(finite_arr)
}

fn validate_normalized(parts: &NormalizedAiTeamPayload) -> SaveLoadResult<()> {
    if !parts.payload.team_targets.is_empty() {
        return Err(SaveLoadError::Corrupted(
            "Legacy name-keyed Team targets cannot identify a Team instance".into(),
        ));
    }
    let mut order_receivers = std::collections::HashSet::new();
    for order in &parts.payload.orders {
        let pending_valid = order.pending_path.as_ref().is_none_or(|pending| {
            finite_arr(pending.start)
                && finite_arr(pending.destination)
                && pending.waypoints.iter().copied().all(finite_arr)
        });
        if order.object_id == 0
            || !order_receivers.insert(order.object_id)
            || order.path_cursor_ordinal as usize > order.path.len()
            || !order.path.iter().copied().all(finite_arr)
            || !finite_opt_arr(order.target_position)
            || !finite_opt_arr(order.requested_destination)
            || !order.group_speed_factor.is_finite()
            || !finite_arr(order.final_position)
            || !order.path_extra_distance.is_finite()
            || !finite_opt_arr(order.pending_move)
            || !order.locomotor_goal_angle.is_finite()
            || !order.desired_speed.is_finite()
            || !pending_valid
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI order receiver/duplicate/cursor/finite state".into(),
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for row in &parts.movement_runtime {
        if row.receiver == 0
            || row.goal_object == Some(0)
            || !seen.insert(row.receiver)
            || row.wander_width_override.is_some_and(|width| !width.is_finite())
            || !finite_opt_arr(row.path_goal_position)
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI movement runtime receiver/identity/position/width".into(),
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for row in &parts.waypoint_identities {
        let order = parts
            .payload
            .orders
            .iter()
            .find(|order| order.object_id == row.receiver);
        if row.receiver == 0
            || !seen.insert(row.receiver)
            || row.pending.is_none() && row.completed.is_none()
            || order.is_none()
            || row.pending.is_some()
                && order.is_none_or(|order| order.pending_waypoint_labels.len() != 3)
            || row.completed.is_some()
                && order.is_none_or(|order| order.completed_waypoint_labels.len() != 3)
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI waypoint identity/slots".into(),
            ));
        }
    }
    let mut seen_appends = std::collections::HashSet::new();
    for row in &parts.pending_appends {
        let order = parts
            .payload
            .orders
            .iter()
            .find(|order| order.object_id == row.receiver);
        if row.receiver == 0
            || !seen_appends.insert(row.receiver)
            || row.goals.is_empty()
            || row.goals.len() > 65536
            || !row.goals.iter().copied().all(finite_arr)
            || order.is_none_or(|order| order.pending_path.is_none())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid pending FollowPath continuation".into(),
            ));
        }
    }
    if let Some(order) = &parts.pending_order {
        let expected: std::collections::HashSet<_> = parts
            .payload
            .orders
            .iter()
            .filter(|row| row.pending_path.is_some())
            .map(|row| row.object_id)
            .collect();
        let actual: std::collections::HashSet<_> = order.iter().copied().collect();
        if order.len() > crate::game_logic::pathfinding::MAX_PENDING_PATH_REQUESTS
            || actual.len() != order.len()
            || actual != expected
        {
            return Err(SaveLoadError::Corrupted(
                "invalid pending path queue order".into(),
            ));
        }
    }
    if let Some(final_goals) = &parts.final_goals {
        let orders: std::collections::HashSet<_> =
            parts.payload.orders.iter().map(|row| row.object_id).collect();
        let actual: std::collections::HashSet<_> = final_goals.iter().copied().collect();
        if actual.len() != final_goals.len() || !actual.is_subset(&orders) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI final-goal receivers".into(),
            ));
        }
    }
    if let Some(rows) = &parts.goal_cells {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0 || !seen.insert(row.receiver) || row.cell == (-1, -1)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-goal receivers".into(),
            ));
        }
    }
    if let Some(ids) = &parts.pending_quick_goals {
        let mut seen = std::collections::HashSet::new();
        if ids.iter().any(|&id| {
            id == 0
                || !seen.insert(id)
                || !parts.payload.orders.iter().any(|order| order.object_id == id)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI quick-path receivers".into(),
            ));
        }
    }
    if let Some(rows) = &parts.goal_layers {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0 || !seen.insert(row.receiver) || !(2..=15).contains(&row.layer)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-goal layers".into(),
            ));
        }
    }
    if let Some(rows) = &parts.position_cells {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0 || !seen.insert(row.receiver) || row.cell == (-1, -1)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-position receivers".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &AiTeamRecordSnapshot,
) -> SaveLoadResult<()> {
    let shape_matches = matches!(
        (version, payload),
        (11, AiTeamRecordSnapshot::V11(_))
            | (12, AiTeamRecordSnapshot::V12(_))
            | (13, AiTeamRecordSnapshot::V13(_))
            | (14, AiTeamRecordSnapshot::V14(_))
            | (15, AiTeamRecordSnapshot::V15(_))
            | (16, AiTeamRecordSnapshot::V16(_))
            | (17, AiTeamRecordSnapshot::V17(_))
            | (18, AiTeamRecordSnapshot::V18(_))
            | (19, AiTeamRecordSnapshot::V19(_))
    );
    if !(11..=19).contains(&version) || !shape_matches {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown or mismatched TMAI suffix version {version}"
        )));
    }
    validate_normalized(&normalize_legacy_envelope(typed_to_legacy_envelope(payload)))
}

/// TMAI version 3: pending move, no `path_extra_distance`.
/// TMAI version 4: path extra distance, no repulsor.
/// TMAI version 5: repulsor, no move-away unit.
/// TMAI version 6: move-away unit, no locomotor goal.
/// TMAI version 7: locomotor goal, no mood-check time.
/// TMAI version 8: mood-check time, no crate id.
/// TMAI version 9: crate id, no desired speed.
fn default_last_command_source() -> u32 {
    crate::game_logic::HUNT_CMD_FROM_AI
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let ai = capture(game_logic);
    let mut movement_runtime: Vec<_> = game_logic
        .objects
        .registered()
        .map(|(id, object)| MovementRuntimePersist {
            receiver: id.0,
            goal_object: object.movement_goal_object().map(|goal| goal.0),
            path_goal_position: object.path_goal_position.as_ref().map(vec3_to_arr),
            path_timestamp: object.path_timestamp,
            wander_width_override: (object.panic_runtime.is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.wander_width_factor),
        })
        .collect();
    movement_runtime.sort_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV11 {
        ai,
        movement_runtime,
    };
    if payload.ai.team_targets.is_empty()
        && payload.ai.orders.is_empty()
        && payload.movement_runtime.is_empty()
    {
        return Ok(None);
    }
    let waypoints = game_logic
        .objects
        .registered()
        .filter_map(|(id, object)| {
            (object.pending_waypoint_id.is_some() || object.completed_waypoint_id.is_some())
                .then_some(WaypointIdentityPersist {
                    receiver: id.0,
                    pending: object.pending_waypoint_id,
                    completed: object.completed_waypoint_id,
                })
        })
        .collect();
    let payload = AiTeamPersistPayloadV12 {
        previous: payload,
        waypoints,
    };
    let pending = game_logic.snapshot_pending_host_paths();
    // The order payload contains only requests with a saved actor order. A
    // stale ID for an already retired object cannot be reconstructed.
    let admitted: std::collections::HashSet<_> = payload
        .previous
        .ai
        .orders
        .iter()
        .filter(|order| order.pending_path.is_some())
        .map(|order| order.object_id)
        .collect();
    let pending_order = pending
        .iter()
        .filter(|request| admitted.contains(&request.unit_id.0))
        .map(|request| request.unit_id.0)
        .collect();
    let pending_appends = pending
        .into_iter()
        .filter(|request| admitted.contains(&request.unit_id.0))
        .filter(|request| !request.follow_path_appends.is_empty())
        .map(|request| PendingFollowPathAppends {
            receiver: request.unit_id.0,
            goals: request
                .follow_path_appends
                .iter()
                .map(vec3_to_arr)
                .collect(),
        })
        .collect();
    let payload = AiTeamPersistPayloadV13 {
        previous: payload,
        pending_appends,
    };
    let payload = AiTeamPersistPayloadV14 {
        previous: payload,
        pending_order,
    };
    let mut final_goals: Vec<u32> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.is_final_goal.then_some(id.0))
        .collect();
    final_goals.sort_unstable();
    let payload = AiTeamPersistPayloadV16 {
        previous: payload,
        final_goals,
    };
    let mut goal_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_goal_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.pathfind_goal_cell,
            })
        })
        .collect();
    goal_cells.sort_unstable_by_key(|row| row.receiver);
    let mut pending_quick_goals: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.pending_quick_path_goal.then_some(id.0))
        .collect();
    pending_quick_goals.sort_unstable();
    let payload = AiTeamPersistPayloadV17 {
        previous: payload,
        goal_cells,
        pending_quick_goals,
    };
    let mut goal_layers: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_goal_layer != 1).then_some(PathGoalLayerPersist {
                receiver: id.0,
                layer: object.pathfind_goal_layer,
                on_ground: object.pathfind_goal_on_ground,
            })
        })
        .collect();
    goal_layers.sort_unstable_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV18 {
        previous: payload,
        goal_layers,
    };
    let mut position_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_cur_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.pathfind_cur_cell,
            })
        })
        .collect();
    position_cells.sort_unstable_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV19 {
        previous: payload,
        position_cells,
    };
    let payload = AiTeamRecordSnapshot::V19(v19_to_typed(&payload));
    validate_typed_payload(TMAI_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::ai_teams(TMAI_VERSION, payload)))
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let ai = capture(game_logic);
    let mut movement_runtime: Vec<_> = game_logic
        .objects
        .registered()
        .map(|(id, object)| MovementRuntimePersist {
            receiver: id.0,
            goal_object: object.movement_goal_object().map(|goal| goal.0),
            path_goal_position: object.path_goal_position.as_ref().map(vec3_to_arr),
            path_timestamp: object.path_timestamp,
            wander_width_override: (object.panic_runtime.is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.wander_width_factor),
        })
        .collect();
    movement_runtime.sort_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV11 {
        ai,
        movement_runtime,
    };
    if payload.ai.team_targets.is_empty()
        && payload.ai.orders.is_empty()
        && payload.movement_runtime.is_empty()
    {
        return;
    }
    let waypoints = game_logic
        .objects
        .registered()
        .filter_map(|(id, object)| {
            (object.pending_waypoint_id.is_some() || object.completed_waypoint_id.is_some())
                .then_some(WaypointIdentityPersist {
                    receiver: id.0,
                    pending: object.pending_waypoint_id,
                    completed: object.completed_waypoint_id,
                })
        })
        .collect();
    let payload = AiTeamPersistPayloadV12 {
        previous: payload,
        waypoints,
    };
    let pending = game_logic.snapshot_pending_host_paths();
    // The order payload contains only requests with a saved actor order. A
    // stale ID for an already retired object cannot be reconstructed.
    let admitted: std::collections::HashSet<_> = payload
        .previous
        .ai
        .orders
        .iter()
        .filter(|order| order.pending_path.is_some())
        .map(|order| order.object_id)
        .collect();
    let pending_order = pending
        .iter()
        .filter(|request| admitted.contains(&request.unit_id.0))
        .map(|request| request.unit_id.0)
        .collect();
    let pending_appends = pending
        .into_iter()
        .filter(|request| admitted.contains(&request.unit_id.0))
        .filter(|request| !request.follow_path_appends.is_empty())
        .map(|request| PendingFollowPathAppends {
            receiver: request.unit_id.0,
            goals: request
                .follow_path_appends
                .iter()
                .map(vec3_to_arr)
                .collect(),
        })
        .collect();
    let payload = AiTeamPersistPayloadV13 {
        previous: payload,
        pending_appends,
    };
    let payload = AiTeamPersistPayloadV14 {
        previous: payload,
        pending_order,
    };
    let mut final_goals: Vec<u32> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.is_final_goal.then_some(id.0))
        .collect();
    final_goals.sort_unstable();
    let payload = AiTeamPersistPayloadV16 {
        previous: payload,
        final_goals,
    };
    let mut goal_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_goal_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.pathfind_goal_cell,
            })
        })
        .collect();
    goal_cells.sort_unstable_by_key(|row| row.receiver);
    let mut pending_quick_goals: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.pending_quick_path_goal.then_some(id.0))
        .collect();
    pending_quick_goals.sort_unstable();
    let payload = AiTeamPersistPayloadV17 {
        previous: payload,
        goal_cells,
        pending_quick_goals,
    };
    let mut goal_layers: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_goal_layer != 1).then_some(PathGoalLayerPersist {
                receiver: id.0,
                layer: object.pathfind_goal_layer,
                on_ground: object.pathfind_goal_on_ground,
            })
        })
        .collect();
    goal_layers.sort_unstable_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV18 {
        previous: payload,
        goal_layers,
    };
    let mut position_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.pathfind_cur_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.pathfind_cur_cell,
            })
        })
        .collect();
    position_cells.sort_unstable_by_key(|row| row.receiver);
    let payload = AiTeamPersistPayloadV19 {
        previous: payload,
        position_cells,
    };
    let Ok(encoded) = bincode_legacy::serialize(&payload) else {
        return;
    };
    bytes.extend_from_slice(TMAI_MAGIC);
    append_u32(bytes, TMAI_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub fn apply_from_lifecycle_tail(bytes: &[u8], game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    apply_from_lifecycle_tail_with_object_records(bytes, game_logic, None)
}

/// Apply the TMAI residual after a complete world object snapshot has restored.
/// The object records own the canonical Movement values, including an empty
/// path or absent target; TMAI still supplies the AI-only order residuals.
/// `None` preserves the historical standalone lifecycle-tail API semantics.
pub(super) fn apply_from_lifecycle_tail_with_object_records(
    bytes: &[u8],
    game_logic: &mut GameLogic,
    object_records: Option<&std::collections::HashSet<ObjectId>>,
) -> SaveLoadResult<()> {
    let receivers = game_logic.objects.registered_keys().copied().collect();
    let terrain_owner = game_logic.world_services.terrain();
    let prepared = {
        let terrain = terrain_owner
            .read()
            .map_err(|_| SaveLoadError::Corrupted("TMAI receiving Terrain unavailable".into()))?;
        prepare(&LifecycleRecords::parse(bytes)?, &receivers, &terrain)?
    };
    apply_prepared(prepared, game_logic, object_records);
    Ok(())
}

/// Checked owned continuation; no actor or Terrain loan survives decoding.
pub(super) struct PreparedAiTeam {
    payload: AiTeamPersistPayload,
    movement_runtime: Vec<MovementRuntimePersist>,
    waypoint_identities: Vec<WaypointIdentityPersist>,
    pending_appends: Vec<PendingFollowPathAppends>,
    pending_order: Option<Vec<u32>>,
    final_goals: Option<Vec<u32>>,
    goal_cells: Option<Vec<PathGoalCellPersist>>,
    pending_quick_goals: Option<Vec<u32>>,
    goal_layers: Option<Vec<PathGoalLayerPersist>>,
    position_cells: Option<Vec<PathGoalCellPersist>>,
    absolute_retry_frames: bool,
}
pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    receivers: &std::collections::HashSet<ObjectId>,
    terrain: &gamelogic::terrain::TerrainLogic,
) -> SaveLoadResult<Option<PreparedAiTeam>> {
    let Some(record) = records.get(TMAI_MAGIC) else {
        return Ok(None);
    };
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::AiTeams(payload)) => payload.clone(),
        Some(_) => {
            return Err(SaveLoadError::Corrupted(
                "invalid typed TMAI representation".into(),
            ))
        }
        None => decode_legacy_payload(record.version(), record.payload())?,
    };
    validate_typed_payload(record.version(), &typed)?;
    let parts = normalize_legacy_envelope(typed_to_legacy_envelope(&typed));
    let payload = parts.payload;
    let movement_runtime = parts.movement_runtime;
    let waypoint_identities = parts.waypoint_identities;
    let pending_appends = parts.pending_appends;
    let pending_order = parts.pending_order;
    let final_goals = parts.final_goals;
    let goal_cells = parts.goal_cells;
    let pending_quick_goals = parts.pending_quick_goals;
    let goal_layers = parts.goal_layers;
    let position_cells = parts.position_cells;
    let absolute_retry_frames = parts.absolute_retry_frames;

    // Receiver and Terrain identity checks need the receiving world, so they
    // remain in preflight after intrinsic typed validation. The canonical
    // order row must be unique before any row resolves labels through it.
    let mut order_receivers = std::collections::HashSet::new();
    for order in &payload.orders {
        if order.object_id == 0
            || !receivers.contains(&ObjectId(order.object_id))
            || !order_receivers.insert(order.object_id)
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI order receiver/duplicate".into(),
            ));
        }
        if order.path_cursor_ordinal as usize > order.path.len() {
            return Err(SaveLoadError::Corrupted("invalid TMAI path cursor".into()));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for row in &waypoint_identities {
        let order = payload
            .orders
            .iter()
            .find(|order| order.object_id == row.receiver);
        if row.receiver == 0
            || !seen.insert(row.receiver)
            || row.pending.is_none() && row.completed.is_none()
            || order.is_none()
            || !receivers.contains(&ObjectId(row.receiver))
            || row.pending.is_some()
                && order.is_none_or(|order| order.pending_waypoint_labels.len() != 3)
            || row.completed.is_some()
                && order.is_none_or(|order| order.completed_waypoint_labels.len() != 3)
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI waypoint identity/slots".into(),
            ));
        }
        let order = order.expect("validated waypoint order");
        for (id, labels) in [
            (row.pending, &order.pending_waypoint_labels),
            (row.completed, &order.completed_waypoint_labels),
        ] {
            if let Some(id) = id {
                let waypoint = terrain.get_waypoint_by_id(id).ok_or_else(|| {
                    SaveLoadError::Corrupted(
                        "TMAI waypoint absent from receiving Terrain".into(),
                    )
                })?;
                let actual = [
                    waypoint.get_path_label1().to_string(),
                    waypoint.get_path_label2().to_string(),
                    waypoint.get_path_label3().to_string(),
                ];
                if labels.as_slice() != actual.as_slice() {
                    return Err(SaveLoadError::Corrupted(
                        "TMAI waypoint slots differ from receiving Terrain".into(),
                    ));
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for row in &movement_runtime {
        if row
            .wander_width_override
            .is_some_and(|width| !width.is_finite())
            || row.receiver == 0
            || row.goal_object == Some(0)
            || !receivers.contains(&ObjectId(row.receiver))
            || !seen.insert(row.receiver)
            || row
                .path_goal_position
                .is_some_and(|point| !arr_to_vec3(point).is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI movement runtime receiver/identity/position/width".into(),
            ));
        }
    }
    // Missing target is an ordinary checked lookup failure, not corrupt.
    if !payload.team_targets.is_empty() {
        return Err(SaveLoadError::Corrupted(
            "Legacy name-keyed Team targets cannot identify a Team instance".into(),
        ));
    }
    let mut seen_appends = std::collections::HashSet::new();
    for row in &pending_appends {
        let order = payload
            .orders
            .iter()
            .find(|order| order.object_id == row.receiver);
        if row.receiver == 0
            || !receivers.contains(&ObjectId(row.receiver))
            || !seen_appends.insert(row.receiver)
            || row.goals.is_empty()
            || row.goals.len() > 65536
            || row.goals.iter().any(|goal| !arr_to_vec3(*goal).is_finite())
            || order.is_none_or(|order| order.pending_path.is_none())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid pending FollowPath continuation".into(),
            ));
        }
    }
    if let Some(order) = &pending_order {
        let expected: std::collections::HashSet<_> = payload
            .orders
            .iter()
            .filter(|row| row.pending_path.is_some())
            .map(|row| row.object_id)
            .collect();
        let actual: std::collections::HashSet<_> = order.iter().copied().collect();
        if order.len() > crate::game_logic::pathfinding::MAX_PENDING_PATH_REQUESTS
            || actual.len() != order.len()
            || actual != expected
        {
            return Err(SaveLoadError::Corrupted(
                "invalid pending path queue order".into(),
            ));
        }
    }
    if let Some(final_goals) = &final_goals {
        let orders: std::collections::HashSet<_> =
            payload.orders.iter().map(|row| row.object_id).collect();
        let actual: std::collections::HashSet<_> = final_goals.iter().copied().collect();
        if actual.len() != final_goals.len() || !actual.is_subset(&orders) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI final-goal receivers".into(),
            ));
        }
    }
    if let Some(rows) = &goal_cells {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0
                || !receivers.contains(&ObjectId(row.receiver))
                || !seen.insert(row.receiver)
                || row.cell == (-1, -1)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-goal receivers".into(),
            ));
        }
    }
    if let Some(ids) = &pending_quick_goals {
        let mut seen = std::collections::HashSet::new();
        if ids.iter().any(|&id| {
            id == 0
                || !receivers.contains(&ObjectId(id))
                || !seen.insert(id)
                || !payload.orders.iter().any(|order| order.object_id == id)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI quick-path receivers".into(),
            ));
        }
    }
    if let Some(rows) = &goal_layers {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0
                || !receivers.contains(&ObjectId(row.receiver))
                || !seen.insert(row.receiver)
                || !(2..=15).contains(&row.layer)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-goal layers".into(),
            ));
        }
    }
    if let Some(rows) = &position_cells {
        let mut seen = std::collections::HashSet::new();
        if rows.iter().any(|row| {
            row.receiver == 0
                || !receivers.contains(&ObjectId(row.receiver))
                || !seen.insert(row.receiver)
                || row.cell == (-1, -1)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid TMAI path-position receivers".into(),
            ));
        }
    }
    Ok(Some(PreparedAiTeam {
        payload,
        movement_runtime,
        waypoint_identities,
        pending_appends,
        pending_order,
        final_goals,
        goal_cells,
        pending_quick_goals,
        goal_layers,
        position_cells,
        absolute_retry_frames,
    }))
}

fn clear_ai_order_residuals(object: &mut crate::game_logic::Object) {
    object.requested_destination = None;
    object.requested_victim_id = None;
    object.waiting_for_path = false;
    object.is_final_goal = false;
    object.is_exact_path = false;
    object.is_attack_path = false;
    object.is_approach_path = false;
    object.is_safe_path = false;
    object.pending_waypoint_labels.clear();
    object.completed_waypoint_labels.clear();
    object.pending_waypoint_id = None;
    object.completed_waypoint_id = None;
    object.queue_for_path_frame = 0;
    object.group_speed_factor = 1.0;
    object.ai_attitude = 0;
    object.do_final_position = false;
    object.final_position = Vec3::ZERO;
    object.ignored_obstacle_id = None;
    object.path_extra_distance = 0.0;
    object.can_path_through_units = false;
    object.last_command_source = default_last_command_source();
    object.pending_move = None;
    object.safe_path_repulsor2 = None;
    object.move_away_from = None;
    object.move_away_from_2 = None;
    object.move_away_frames = 0;
    object.locomotor_goal_type = crate::game_logic::LocoGoalType::None;
    object.locomotor_goal_angle = 0.0;
    object.next_mood_check_time = 0;
    object.crate_created = None;
    object.desired_speed = 999_999.0;
    object.set_movement_goal_object(None);
    object.path_goal_position = None;
    object.path_timestamp = 0;
    object.wander_width_factor = 0.0;
    object.pathfind_goal_cell = (-1, -1);
    object.pathfind_cur_cell = (-1, -1);
    object.pathfind_goal_layer = 1;
    object.pathfind_goal_on_ground = true;
    object.pending_quick_path_goal = false;
}

pub(super) fn apply_prepared(
    prepared: Option<PreparedAiTeam>,
    game_logic: &mut GameLogic,
    object_records: Option<&std::collections::HashSet<ObjectId>>,
) {
    let Some(PreparedAiTeam {
        payload,
        movement_runtime,
        waypoint_identities,
        pending_appends,
        pending_order,
        final_goals,
        goal_cells,
        pending_quick_goals,
        goal_layers,
        position_cells,
        absolute_retry_frames,
    }) = prepared
    else {
        // Fail closed when the owner record is absent: reused receivers must not
        // retain stale AI-order residuals or queued path requests. Canonical
        // movement path/target state is left to the complete Object snapshot.
        game_logic.restore_pending_host_paths(Vec::new());
        for object in game_logic.objects.registered_values_mut() {
            clear_ai_order_residuals(object);
        }
        return;
    };
    if let Some(rows) = position_cells {
        for object in game_logic.objects.registered_values_mut() {
            object.pathfind_cur_cell = (-1, -1);
        }
        for row in rows {
            game_logic
                .objects
                .get_mut(&ObjectId(row.receiver))
                .expect("validated position receiver")
                .pathfind_cur_cell = row.cell;
        }
    }
    // Historical labels-only capsules retain their known label observations;
    // they cannot recover an ID or an empty completion that old producers lost.
    for object in game_logic.objects.registered_values_mut() {
        object.pending_waypoint_id = None;
        object.completed_waypoint_id = None;
    }
    if let Some(rows) = goal_cells {
        for object in game_logic.objects.registered_values_mut() {
            object.pathfind_goal_cell = (-1, -1);
        }
        for row in rows {
            game_logic
                .objects
                .get_mut(&ObjectId(row.receiver))
                .expect("validated goal receiver")
                .pathfind_goal_cell = row.cell;
        }
    }
    if let Some(rows) = goal_layers {
        for object in game_logic.objects.registered_values_mut() {
            object.pathfind_goal_layer = 1;
            object.pathfind_goal_on_ground = true;
        }
        for row in rows {
            let object = game_logic
                .objects
                .get_mut(&ObjectId(row.receiver))
                .expect("validated goal-layer receiver");
            object.pathfind_goal_layer = row.layer;
            object.pathfind_goal_on_ground = row.on_ground;
        }
    }
    if let Some(ids) = pending_quick_goals {
        for object in game_logic.objects.registered_values_mut() {
            object.pending_quick_path_goal = false;
        }
        for id in ids {
            game_logic
                .objects
                .get_mut(&ObjectId(id))
                .expect("validated quick-path receiver")
                .pending_quick_path_goal = true;
        }
    }
    if let Some(final_goals) = &final_goals {
        let selected: std::collections::HashSet<_> = final_goals.iter().copied().collect();
        for order in &payload.orders {
            if let Some(object) = game_logic.objects.get_mut(&ObjectId(order.object_id)) {
                object.is_final_goal = selected.contains(&order.object_id);
            }
        }
    }
    apply_payload(
        game_logic,
        payload,
        pending_appends,
        pending_order,
        object_records,
        absolute_retry_frames,
    );
    for row in waypoint_identities {
        let object = game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated waypoint receiver");
        object.pending_waypoint_id = row.pending;
        object.completed_waypoint_id = row.completed;
    }
    for object in game_logic.objects.registered_values_mut() {
        object.set_movement_goal_object(None);
    }
    for row in movement_runtime {
        let object = game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated receiver");
        object.set_movement_goal_object(row.goal_object.map(ObjectId));
        object.path_goal_position = row.path_goal_position.map(arr_to_vec3);
        object.path_timestamp = row.path_timestamp;
        if let Some(width) = row.wander_width_override {
            object.wander_width_factor = width;
        }
    }
}

fn capture(game_logic: &GameLogic) -> AiTeamPersistPayload {
    let team_targets = Vec::new();

    let pending: std::collections::HashMap<u32, PendingHostPath> = game_logic
        .snapshot_pending_host_paths()
        .into_iter()
        .map(|req| (req.unit_id.0, req))
        .collect();

    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut orders = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let pending_path = pending.get(&id.0).map(persist_pending_path);
        let remaining = remaining_path(object);
        let interesting = !remaining.is_empty()
            || object.requested_destination.is_some()
            || object.requested_victim_id.is_some()
            || object.waiting_for_path
            || object.is_final_goal
            || object.is_exact_path
            || object.is_attack_path
            || object.is_approach_path
            || object.is_safe_path
            || !object.pending_waypoint_labels.is_empty()
            || !object.completed_waypoint_labels.is_empty()
            || pending_path.is_some()
            || object.ai_attitude != 0
            || object.do_final_position
            || object.ignored_obstacle_id.is_some()
            || object.path_extra_distance != 0.0
            || object.safe_path_repulsor2.is_some()
            || object.move_away_from.is_some()
            || object.move_away_from_2.is_some()
            || object.move_away_frames > 0
            || object.locomotor_goal_type != crate::game_logic::LocoGoalType::None
            || object.locomotor_goal_angle != 0.0
            || object.next_mood_check_time != 0
            || object.crate_created.is_some()
            || (object.desired_speed - 999_999.0).abs() > 1.0
            || object.can_path_through_units
            || object.last_command_source != default_last_command_source()
            || object.pending_move.is_some();

        if !interesting {
            continue;
        }
        orders.push(ObjectAiOrderPersist {
            object_id: id.0,
            path: remaining.iter().map(vec3_to_arr).collect(),
            path_cursor_ordinal: 0,
            target_position: object.movement.target_position.as_ref().map(vec3_to_arr),
            requested_destination: object.requested_destination.as_ref().map(vec3_to_arr),
            requested_victim_id: object.requested_victim_id.map(|v| v.0).unwrap_or(0),
            waiting_for_path: object.waiting_for_path,
            is_exact_path: object.is_exact_path,
            is_attack_path: object.is_attack_path,
            is_approach_path: object.is_approach_path,
            is_safe_path: object.is_safe_path,
            pending_waypoint_labels: object.pending_waypoint_labels.clone(),
            completed_waypoint_labels: object.completed_waypoint_labels.clone(),
            queue_for_path_frames: object.queue_for_path_frame,
            group_speed_factor: object.group_speed_factor,
            ai_attitude: object.ai_attitude,
            do_final_position: object.do_final_position,
            final_position: vec3_to_arr(&object.final_position),
            ignored_obstacle_id: object.ignored_obstacle_id.map(|v| v.0).unwrap_or(0),
            path_extra_distance: object.path_extra_distance,
            can_path_through_units: object.can_path_through_units,
            last_command_source: object.last_command_source,
            pending_move: object.pending_move.as_ref().map(vec3_to_arr),
            safe_path_repulsor2: object.safe_path_repulsor2.map(|v| v.0).unwrap_or(0),
            move_away_from: object.move_away_from.map(|v| v.0).unwrap_or(0),
            move_away_from_2: object.move_away_from_2.map(|v| v.0).unwrap_or(0),
            move_away_frames: object.move_away_frames,
            locomotor_goal_type: object.locomotor_goal_type as u8,
            locomotor_goal_angle: object.locomotor_goal_angle,
            next_mood_check_time: object.next_mood_check_time,
            crate_created: object.crate_created.map(|v| v.0).unwrap_or(0),
            desired_speed: object.desired_speed,
            pending_path,
        });
    }

    AiTeamPersistPayload {
        team_targets,
        orders,
    }
}
fn apply_payload(
    game_logic: &mut GameLogic,
    payload: AiTeamPersistPayload,
    pending_appends: Vec<PendingFollowPathAppends>,
    pending_order: Option<Vec<u32>>,
    object_records: Option<&std::collections::HashSet<ObjectId>>,
    absolute_retry_frames: bool,
) {
    let frame = game_logic.get_current_frame() as u32;
    let mut pending = Vec::new();
    let mut appends: std::collections::HashMap<_, _> = pending_appends
        .into_iter()
        .map(|row| (row.receiver, row.goals))
        .collect();
    for order in payload.orders {
        let id = ObjectId(order.object_id);
        if let Some(mut req) = order
            .pending_path
            .as_ref()
            .map(|p| restore_pending_path(id, p))
        {
            if let Some(goals) = appends.remove(&id.0) {
                req.follow_path_appends = goals.into_iter().map(arr_to_vec3).collect();
            }
            pending.push(req);
        }
        let Some(object) = game_logic.host_objects_mut().get_mut(&id) else {
            continue;
        };
        let object_snapshot_owns_movement = object_records.is_some_and(|ids| ids.contains(&id));
        if !object_snapshot_owns_movement {
            let path: Vec<Vec3> = order.path.iter().copied().map(arr_to_vec3).collect();
            if !path.is_empty() {
                object.movement.path = crate::game_logic::pathfinding::PathRoute::from_coords(path);
                object.movement.path_cursor = object.movement.path.cursor_at_ordinal(order.path_cursor_ordinal as usize);
            }
            if let Some(pos) = order.target_position {
                object.movement.target_position = Some(arr_to_vec3(pos));
            }
        }
        object.requested_destination = order.requested_destination.map(arr_to_vec3);
        object.requested_victim_id =
            (order.requested_victim_id != 0).then_some(ObjectId(order.requested_victim_id));
        object.waiting_for_path = order.waiting_for_path;
        object.is_exact_path = order.is_exact_path;
        object.is_attack_path = order.is_attack_path;
        object.is_approach_path = order.is_approach_path;
        object.is_safe_path = order.is_safe_path;
        object.pending_waypoint_labels = order.pending_waypoint_labels;
        object.completed_waypoint_labels = order.completed_waypoint_labels;
        object.queue_for_path_frame = if absolute_retry_frames || order.queue_for_path_frames == 0 {
            order.queue_for_path_frames
        } else {
            frame.wrapping_add(order.queue_for_path_frames)
        };
        object.group_speed_factor = order.group_speed_factor;
        object.ai_attitude = order.ai_attitude;
        object.do_final_position = order.do_final_position;
        object.final_position = arr_to_vec3(order.final_position);
        object.ignored_obstacle_id =
            (order.ignored_obstacle_id != 0).then_some(ObjectId(order.ignored_obstacle_id));
        object.path_extra_distance = order.path_extra_distance;
        object.can_path_through_units = order.can_path_through_units;
        object.last_command_source = order.last_command_source;
        object.pending_move = order.pending_move.map(arr_to_vec3);
        object.safe_path_repulsor2 =
            (order.safe_path_repulsor2 != 0).then_some(ObjectId(order.safe_path_repulsor2));
        object.move_away_from =
            (order.move_away_from != 0).then_some(ObjectId(order.move_away_from));
        object.move_away_from_2 =
            (order.move_away_from_2 != 0).then_some(ObjectId(order.move_away_from_2));
        object.move_away_frames = order.move_away_frames;
        object.locomotor_goal_type = match order.locomotor_goal_type {
            1 => crate::game_logic::LocoGoalType::PositionOnPath,
            2 => crate::game_logic::LocoGoalType::PositionExplicit,
            3 => crate::game_logic::LocoGoalType::Angle,
            _ => crate::game_logic::LocoGoalType::None,
        };
        object.locomotor_goal_angle = order.locomotor_goal_angle;
        object.next_mood_check_time = order.next_mood_check_time;
        object.crate_created = (order.crate_created != 0).then_some(ObjectId(order.crate_created));
        object.desired_speed = order.desired_speed;
    }
    if let Some(order) = pending_order {
        let mut by_id: std::collections::HashMap<_, _> = pending
            .into_iter()
            .map(|request| (request.unit_id.0, request))
            .collect();
        pending = order
            .into_iter()
            .map(|id| by_id.remove(&id).expect("validated pending path receiver"))
            .collect();
    }
    game_logic.restore_pending_host_paths(pending);
}

fn remaining_path(object: &crate::game_logic::Object) -> Vec<Vec3> {
    object.movement.path.iter_from_raw(object.movement.path_cursor.current())
        .map(|(_, node)| node.position)
        .collect()
}

fn persist_pending_path(req: &PendingHostPath) -> PendingPathPersist {
    PendingPathPersist {
        start: vec3_to_arr(&req.start),
        destination: vec3_to_arr(&req.destination),
        waypoints: req.waypoints.iter().map(vec3_to_arr).collect(),
        aircraft: req.aircraft,
        surfaces: req.surfaces,
        is_crusher: req.is_crusher,
        ignore_obstacle: req.ignore_obstacle.map(|id| id.0).unwrap_or(0),
    }
}

fn restore_pending_path(unit_id: ObjectId, persist: &PendingPathPersist) -> PendingHostPath {
    PendingHostPath {
        unit_id,
        start: arr_to_vec3(persist.start),
        destination: arr_to_vec3(persist.destination),
        waypoints: persist.waypoints.iter().copied().map(arr_to_vec3).collect(),
        follow_path_appends: Vec::new(),
        aircraft: persist.aircraft,
        surfaces: persist.surfaces,
        is_crusher: persist.is_crusher,
        ignore_obstacle: (persist.ignore_obstacle != 0)
            .then_some(ObjectId(persist.ignore_obstacle)),
        adjust_destinations: true,
    }
}

fn vec3_to_arr(v: &Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn arr_to_vec3(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// The current TMAI owner a world writes, decoded (tests corrupt it in place).
#[cfg(test)]
fn current_tmai_payload(game_logic: &GameLogic) -> AiTeamPersistPayloadV19 {
    let mut bytes = Vec::new();
    append_to_lifecycle_tail(&mut bytes, game_logic);
    let suffix = find_tmai_suffix(&bytes).unwrap();
    let mut rest = suffix.as_slice();
    assert_eq!(take_u32(&mut rest).unwrap(), TMAI_VERSION);
    let length = take_u32(&mut rest).unwrap() as usize;
    bincode_legacy::deserialize(&rest[..length]).unwrap()
}

/// One framed current TMAI owner record.
#[cfg(test)]
fn encode_tmai_owner(payload: &AiTeamPersistPayloadV19) -> Vec<u8> {
    let encoded = bincode_legacy::serialize(payload).unwrap();
    let mut owner = TMAI_MAGIC.to_vec();
    append_u32(&mut owner, TMAI_VERSION);
    append_u32(&mut owner, encoded.len() as u32);
    owner.extend(encoded);
    owner
}

#[cfg(test)]
impl AiTeamPersistPayloadV19 {
    /// The orders + waypoint-identity layer inside the current envelope.
    fn orders_mut(&mut self) -> &mut AiTeamPersistPayloadV12 {
        &mut self.previous.previous.previous.previous.previous.previous
    }
}

#[cfg(test)]
fn find_tmai_suffix(bytes: &[u8]) -> Option<Vec<u8>> {
    LifecycleRecords::parse(bytes)
        .ok()?
        .get(TMAI_MAGIC)
        .map(|record| {
            let mut body = record.version().to_le_bytes().to_vec();
            body.extend_from_slice(&(record.payload().len() as u32).to_le_bytes());
            body.extend_from_slice(record.payload());
            body
        })
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take_u32(rest: &mut &[u8]) -> SaveLoadResult<u32> {
    if rest.len() < 4 {
        return Err(SaveLoadError::Corrupted("TMAI u32 truncated".to_string()));
    }
    let value = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
    *rest = &rest[4..];
    Ok(value)
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample_order() -> ObjectAiOrderPersist {
        ObjectAiOrderPersist {
            object_id: 7,
            path: vec![[-0.0, f32::MIN_POSITIVE, 1.0e-42]],
            path_cursor_ordinal: 0,
            target_position: Some([1.0e-42, -0.0, f32::MIN_POSITIVE]),
            requested_destination: Some([4.0, -0.0, 8.0]),
            requested_victim_id: 9,
            waiting_for_path: true,
            is_exact_path: true,
            is_attack_path: false,
            is_approach_path: true,
            is_safe_path: false,
            pending_waypoint_labels: vec!["p1".into(), "p2".into(), "p3".into()],
            completed_waypoint_labels: vec!["c1".into(), "c2".into(), "c3".into()],
            queue_for_path_frames: 17,
            group_speed_factor: -0.0,
            pending_path: Some(PendingPathPersist {
                start: [-0.0, 1.0, 2.0],
                destination: [f32::MIN_POSITIVE, 3.0, 4.0],
                waypoints: vec![[1.0e-42, 5.0, 6.0]],
                aircraft: false,
                surfaces: 3,
                is_crusher: true,
                ignore_obstacle: 8,
            }),
            ai_attitude: -2,
            do_final_position: true,
            final_position: [-0.0, f32::MIN_POSITIVE, 1.0e-42],
            ignored_obstacle_id: 8,
            path_extra_distance: 1.0e-42,
            can_path_through_units: true,
            last_command_source: 2,
            pending_move: Some([f32::MIN_POSITIVE, -0.0, 1.0e-42]),
            safe_path_repulsor2: 4,
            move_away_from: 5,
            locomotor_goal_type: 3,
            locomotor_goal_angle: f32::MIN_POSITIVE,
            next_mood_check_time: 240,
            crate_created: 11,
            desired_speed: 1.0e-42,
            move_away_from_2: 3,
            move_away_frames: 40,
        }
    }

    fn sample_v11() -> AiTeamPersistPayloadV11 {
        AiTeamPersistPayloadV11 {
            ai: AiTeamPersistPayload {
                team_targets: Vec::new(),
                orders: vec![sample_order()],
            },
            movement_runtime: vec![MovementRuntimePersist {
                receiver: 7,
                goal_object: Some(9),
                path_goal_position: Some([-0.0, f32::MIN_POSITIVE, 1.0e-42]),
                path_timestamp: 123,
                wander_width_override: Some(-0.0),
            }],
        }
    }

    fn sample_v12() -> AiTeamPersistPayloadV12 {
        AiTeamPersistPayloadV12 {
            previous: sample_v11(),
            waypoints: vec![WaypointIdentityPersist {
                receiver: 7,
                pending: Some(44),
                completed: Some(45),
            }],
        }
    }

    fn sample_v13() -> AiTeamPersistPayloadV13 {
        AiTeamPersistPayloadV13 {
            previous: sample_v12(),
            pending_appends: vec![PendingFollowPathAppends {
                receiver: 7,
                goals: vec![[1.0e-42, -0.0, f32::MIN_POSITIVE]],
            }],
        }
    }

    fn sample_v14() -> AiTeamPersistPayloadV14 {
        AiTeamPersistPayloadV14 {
            previous: sample_v13(),
            pending_order: vec![7],
        }
    }

    fn sample_v16() -> AiTeamPersistPayloadV16 {
        AiTeamPersistPayloadV16 {
            previous: sample_v14(),
            final_goals: vec![7],
        }
    }

    fn sample_v17() -> AiTeamPersistPayloadV17 {
        AiTeamPersistPayloadV17 {
            previous: sample_v16(),
            goal_cells: vec![PathGoalCellPersist {
                receiver: 7,
                cell: (3, 4),
            }],
            pending_quick_goals: vec![7],
        }
    }

    fn sample_v18() -> AiTeamPersistPayloadV18 {
        AiTeamPersistPayloadV18 {
            previous: sample_v17(),
            goal_layers: vec![PathGoalLayerPersist {
                receiver: 7,
                layer: 3,
                on_ground: false,
            }],
        }
    }

    fn sample_v19() -> AiTeamPersistPayloadV19 {
        AiTeamPersistPayloadV19 {
            previous: sample_v18(),
            position_cells: vec![PathGoalCellPersist {
                receiver: 7,
                cell: (8, 9),
            }],
        }
    }

    #[test]
    fn every_accepted_legacy_shape_reencodes_exactly() {
        for version in 11..=19 {
            let bytes = match version {
                11 => bincode_legacy::serialize(&sample_v11()).unwrap(),
                12 => bincode_legacy::serialize(&sample_v12()).unwrap(),
                13 => bincode_legacy::serialize(&sample_v13()).unwrap(),
                14 | 15 => bincode_legacy::serialize(&sample_v14()).unwrap(),
                16 => bincode_legacy::serialize(&sample_v16()).unwrap(),
                17 => bincode_legacy::serialize(&sample_v17()).unwrap(),
                18 => bincode_legacy::serialize(&sample_v18()).unwrap(),
                19 => bincode_legacy::serialize(&sample_v19()).unwrap(),
                _ => unreachable!(),
            };
            let typed = decode_legacy_payload(version, &bytes).unwrap();
            assert_eq!(encode_typed_payload(version, &typed).unwrap(), bytes);
            let mut trailing = bytes.clone();
            trailing.push(0);
            assert!(decode_legacy_payload(version, &trailing).is_err());
        }
        assert!(decode_legacy_payload(10, &[]).is_err());
        assert!(decode_legacy_payload(20, &[]).is_err());
    }

    #[test]
    fn typed_validation_rejects_shape_duplicate_and_nonfinite_state() {
        let bytes = bincode_legacy::serialize(&sample_v19()).unwrap();
        let typed = decode_legacy_payload(19, &bytes).unwrap();
        let AiTeamRecordSnapshot::V19(v19) = &typed else {
            panic!("v19 shape")
        };
        let order = &v19.previous.previous.previous.previous.previous.previous.previous.ai.orders[0];
        assert_eq!(order.group_speed_factor.to_bits(), (-0.0f32).to_bits());
        assert_eq!(order.final_position[0].to_bits(), (-0.0f32).to_bits());
        assert_eq!(order.final_position[1].to_bits(), f32::MIN_POSITIVE.to_bits());
        assert_eq!(order.final_position[2].to_bits(), 1.0e-42f32.to_bits());

        let wrong_shape = AiTeamRecordSnapshot::V18(v19_to_typed(&sample_v19()).previous);
        assert!(validate_typed_payload(19, &wrong_shape).is_err());
        assert!(validate_typed_payload(18, &typed).is_err());

        let mut duplicate = v19_to_typed(&sample_v19());
        let row = duplicate.previous.previous.previous.previous.previous.previous.previous.ai.orders[0].clone();
        duplicate.previous.previous.previous.previous.previous.previous.previous.ai.orders.push(row);
        assert!(validate_typed_payload(19, &AiTeamRecordSnapshot::V19(duplicate)).is_err());

        let mut nan = v19_to_typed(&sample_v19());
        nan.previous.previous.previous.previous.previous.previous.previous.ai.orders[0].group_speed_factor = F32Bits::from_f32(f32::NAN);
        assert!(validate_typed_payload(19, &AiTeamRecordSnapshot::V19(nan)).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{AIState, Player, Team};
    use crate::save_load::snapshot::{ObjectTypeSnapshot, SnapshotBuilder};

    /// An AI-driven Ranger and a depot authored as INI before NewGame; a
    /// loading game admits the same content before the save is applied.
    fn ranger_logic() -> GameLogic {
        use crate::fixture_content::{admit_fixture_objects, FixtureObject};
        let mut logic = GameLogic::new();
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("Ranger").kind_of("INFANTRY").health(100.0).walker(),
                FixtureObject::new("USASupplyDepot").health(400.0),
            ],
        );
        logic.add_player(Player::new(0, Team::USA, "USA", false));
        logic
    }

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(find_tmai_suffix(b"no-magic-here").is_none());
    }

    #[test]
    fn snapshot_round_trips_team_common_attack_target() {
        let mut source = ranger_logic();
        let victim = source
            .create_object("USASupplyDepot", Team::China, Vec3::new(80.0, 0.0, 20.0))
            .expect("victim");
        let attacker = source
            .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("attacker");
        if let Some(obj) = source.host_object_mut(attacker) {
            obj.team_instance_name = "USA_AttackSquad".into();
            obj.owner_player_id = Some(0);
        }
        source.bind_common_target_fixture(attacker, "USA_AttackSquad");
        source.set_fixture_common_target(attacker, victim);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let teams = super::super::player_team_chunks::stamp_from_live(&source)
            .expect("capture TeamFactory")
            .teams
            .expect("TeamFactory chunk");
        assert!(
            teams
                .teams
                .iter()
                .any(|team| team.team_name == "USA_AttackSquad"
                    && team.common_attack_target == Some(victim.0))
        );

        let mut restored = ranger_logic();
        let restored_victim = restored
            .create_object("USASupplyDepot", Team::China, Vec3::new(80.0, 0.0, 20.0))
            .expect("victim fixture");
        let restored_attacker = restored
            .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("attacker fixture");
        assert_eq!((restored_victim, restored_attacker), (victim, attacker));
        restored
            .host_object_mut(restored_attacker)
            .unwrap()
            .owner_player_id = Some(0);
        restored.bind_common_target_fixture(restored_attacker, "USA_AttackSquad");
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(
            restored.fixture_common_target(attacker),
            Some(victim),
            "team common-attack target must survive load"
        );
    }

    #[test]
    fn snapshot_round_trips_waypoint_queue_and_order() {
        let mut source = ranger_logic();
        let id = source
            .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("ranger");
        let remaining = vec![
            Vec3::new(20.0, 0.0, 0.0),
            Vec3::new(40.0, 0.0, 10.0),
            Vec3::new(80.0, 0.0, 10.0),
        ];
        let frame = source.frame;
        if let Some(obj) = source.host_object_mut(id) {
            use crate::game_logic::pathfinding::{PathRoute, PathRouteNode};
            obj.movement.path = PathRoute::from_nodes(vec![
                    PathRouteNode { position: Vec3::ZERO, layer: Some(0), can_optimize: false, next_optimized: Some(2) },
                    PathRouteNode { position: Vec3::new(10.0, 0.0, 0.0), layer: Some(1), can_optimize: true, next_optimized: Some(2) },
                    PathRouteNode { position: remaining[0], layer: Some(1), can_optimize: false, next_optimized: Some(3) },
                    PathRouteNode { position: remaining[1], layer: None, can_optimize: true, next_optimized: Some(4) },
                    PathRouteNode { position: remaining[2], layer: Some(2), can_optimize: false, next_optimized: None },
                ], true).unwrap();
            obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
            obj.movement.target_position = Some(remaining[0]);
            obj.requested_destination = Some(*remaining.last().unwrap());
            obj.pending_waypoint_labels = vec!["HeroPath".into()];
            obj.is_exact_path = true;
            obj.is_attack_path = true;
            obj.set_ai_state(
                AIState::AttackMoving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            obj.set_status_moving(true);
        }

        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        match snapshot.objects.get(&id).map(|o| &o.object_type) {
            Some(ObjectTypeSnapshot::Unit(unit)) => {
                assert_eq!(
                    unit.waypoints.as_slice(),
                    remaining.as_slice(),
                    "UnitSnapshot.waypoints must keep the remaining route"
                );
            }
            other => panic!("expected unit snapshot, got {other:?}"),
        }
        // Exercise both supported world encodings before restoring; neither may
        // flatten the skipped raw node or discard its layer and optimized link.
        use crate::save_load::{Snapshot, WorldSnapshot, XferLoad, XferSave};
        let mut encoded = std::io::Cursor::new(Vec::new());
        snapshot.xfer(&mut XferSave::new(&mut encoded)).unwrap();
        let mut decoded = WorldSnapshot::default();
        decoded.xfer(&mut XferLoad::new(std::io::Cursor::new(encoded.into_inner()))).unwrap();
        let bytes = bincode_legacy::serialize(&snapshot).unwrap();
        let binary: WorldSnapshot = bincode_legacy::deserialize(&bytes).unwrap();
        let original_route = &source.host_object(id).unwrap().movement.path;
        assert_eq!(&decoded.objects[&id].movement.path, original_route);
        assert_eq!(&binary.objects[&id].movement.path, original_route);
        let original_cursor = source.host_object(id).unwrap().movement.path_cursor;
        assert_eq!(decoded.objects[&id].movement.path_cursor, original_cursor);
        assert_eq!(binary.objects[&id].movement.path_cursor, original_cursor);
        assert_eq!(decoded.objects[&id].movement.path.len(), 4);
        assert_eq!(binary.objects[&id].movement.path.len(), 4);
        assert_eq!(
            decoded.objects[&id].movement.path.raw_predecessor(1).map(|node| node.position),
            Some(Vec3::new(10.0, 0.0, 0.0))
        );
        let mut binary_restored = ranger_logic();
        builder.restore_from_snapshot(&binary, &mut binary_restored).expect("binary restore");
        assert_eq!(binary_restored.host_object(id).unwrap().movement.path_cursor, original_cursor);

        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        // The full Object movement record owns the live route, including
        // traversed nodes and cursor. The remaining-only Unit/TMAI records
        // must not replace it during a complete-world restore.
        let original = source.host_object(id).expect("source ranger");
        assert_eq!(loaded.movement.path, original.movement.path);
        assert_eq!(loaded.movement.path_cursor, original.movement.path_cursor);
        assert_eq!(
            loaded.movement.target_position,
            original.movement.target_position
        );
        assert_eq!(
            loaded.requested_destination,
            Some(*remaining.last().unwrap())
        );
        assert_eq!(loaded.pending_waypoint_labels, vec!["HeroPath".to_string()]);
        assert!(loaded.is_exact_path);
        assert!(loaded.is_attack_path);
        assert_eq!(loaded.ai_state(), AIState::AttackMoving);

        // Reaching the saved target must advance along the optimized chain,
        // not revisit the raw node that optimization skipped.
        restored.set_fixture_object_position(id, remaining[0]);
        let loaded = restored.host_object_mut(id).unwrap();
        loaded.update_movement(
            0.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            frame,
        );
        assert_eq!(loaded.movement.path_cursor.current(), Some(3));
        assert_eq!(loaded.movement.target_position, Some(remaining[1]));
    }

    #[test]
    fn malformed_path_links_are_rejected_before_restore_or_transfer() {
        use crate::game_logic::pathfinding::PathRoute;
        use crate::save_load::{XferData, XferLoad, XferSave};
        use std::io::Cursor;

        let mut source = ranger_logic();
        let id = source.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
        source.host_object_mut(id).unwrap().movement.path =
            PathRoute::from_coords(vec![
                Vec3::new(1234.5, 0.0, 0.0),
                Vec3::new(2345.5, 0.0, 0.0),
                Vec3::new(3456.5, 0.0, 0.0),
            ]);
        let movement = &mut source.host_object_mut(id).unwrap().movement;
        movement.path_cursor = movement.path.cursor_start();
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let route = &snapshot.objects[&id].movement.path;
        let wire = bincode_legacy::serialize(&snapshot).unwrap();
        for (index, next) in [(0, Some(0)), (0, Some(3)), (1, Some(0)), (0, None), (1, None)] {
            let mut nodes = route.nodes().to_vec();
            let original = bincode_legacy::serialize(&nodes[index]).unwrap();
            nodes[index].next_optimized = next;
            let invalid = bincode_legacy::serialize(&nodes[index]).unwrap();
            assert!(PathRoute::from_nodes(nodes, false).is_none());
            let offset = wire.windows(original.len()).position(|part| part == original).unwrap();
            let mut bytes = wire.clone();
            bytes.splice(offset..offset + original.len(), invalid);
            assert!(super::super::decode_bincode_world_snapshot(&bytes).is_err());
        }

        // Corrupt the optimized index in an otherwise valid Movement stream.
        let mut movement = source.host_object(id).unwrap().movement.clone();
        let mut encoded = Cursor::new(Vec::new());
        movement.xfer(&mut XferSave::new(&mut encoded)).unwrap();
        let bytes = encoded.into_inner();
        let marker = 1234.5_f32.to_le_bytes();
        let position = bytes.windows(marker.len()).position(|part| part == marker).unwrap();
        // Vec3 (three f32s), absent layer, can-optimize, has-next, u32 link.
        let link = position + 12 + 3;
        assert_eq!(&bytes[link..link + 4], &1u32.to_le_bytes());
        for invalid in [0u32, 3] {
            let mut corrupted = bytes.clone();
            corrupted[link..link + 4].copy_from_slice(&invalid.to_le_bytes());
            let mut loaded = crate::game_logic::Movement::default();
            assert!(loaded.xfer(&mut XferLoad::new(Cursor::new(corrupted))).is_err());
        }
        let mut truncated_chain = bytes.clone();
        truncated_chain[link - 1] = 0; // first node has no optimized successor
        let mut loaded = crate::game_logic::Movement::default();
        assert!(loaded.xfer(&mut XferLoad::new(Cursor::new(truncated_chain))).is_err());
    }

    #[test]
    fn invalid_raw_cursor_rejects_world_before_receiver_mutation() {
        use crate::game_logic::pathfinding::{PathRoute, PathRouteNode};
        use crate::save_load::{Snapshot, XferSave};
        let mut source = ranger_logic();
        let id = source.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
        let object = source.host_object_mut(id).unwrap();
        object.movement.path = PathRoute::from_nodes(vec![
            PathRouteNode { position: Vec3::ZERO, layer: None, can_optimize: false, next_optimized: Some(2) },
            PathRouteNode { position: Vec3::X, layer: None, can_optimize: true, next_optimized: Some(2) },
            PathRouteNode { position: Vec3::Y, layer: None, can_optimize: false, next_optimized: Some(3) },
            PathRouteNode { position: Vec3::Z, layer: None, can_optimize: false, next_optimized: None },
        ], false).unwrap();
        object.movement.path_cursor = object.movement.path.cursor_start();
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let valid_wire = bincode_legacy::serialize(&snapshot).unwrap();
        let flat = PathRoute::from_coords(vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z]);
        // Raw node 1 was skipped; raw node 2 with predecessor 1 is nonadjacent.
        for ordinal in [1, 2] {
            let mut malformed: crate::save_load::WorldSnapshot = bincode_legacy::deserialize(&valid_wire).unwrap();
            malformed.objects.get_mut(&id).unwrap().movement.path_cursor = flat.cursor_at_ordinal(ordinal);
            let bytes = bincode_legacy::serialize(&malformed).unwrap();
            assert!(super::super::decode_bincode_world_snapshot(&bytes).is_err());
            let mut direct = std::io::Cursor::new(Vec::new());
            assert!(malformed.xfer(&mut XferSave::new(&mut direct)).is_err());
            assert!(direct.into_inner().is_empty());

            let mut receiver = ranger_logic();
            let receiver_id = receiver.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
            assert_eq!(id, receiver_id);
            receiver.host_object_mut(id).unwrap().requested_destination = Some(Vec3::splat(77.0));
            let frame = receiver.frame;
            assert!(builder.restore_from_snapshot(&malformed, &mut receiver).is_err());
            assert_eq!(receiver.frame, frame);
            assert_eq!(receiver.host_object(id).unwrap().requested_destination, Some(Vec3::splat(77.0)));
        }
    }

    #[test]
    fn snapshot_round_trips_deferred_pathfind_queue() {
        let mut source = ranger_logic();
        let id = source
            .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("ranger");
        let dest = Vec3::new(90.0, 0.0, 30.0);
        let via = vec![Vec3::new(30.0, 0.0, 10.0), Vec3::new(60.0, 0.0, 20.0)];
        let frame = source.frame;
        if let Some(obj) = source.host_object_mut(id) {
            obj.waiting_for_path = true;
            obj.requested_destination = Some(dest);
            obj.set_ai_state(
                AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            obj.set_status_moving(true);
        }
        source.restore_pending_host_paths([PendingHostPath {
            unit_id: id,
            start: Vec3::ZERO,
            destination: dest,
            waypoints: via.clone(),
            aircraft: false,
            surfaces: 1,
            is_crusher: false,
            ignore_obstacle: None,
            adjust_destinations: true,
            follow_path_appends: Vec::new(),
        }]);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        assert!(loaded.waiting_for_path);
        assert_eq!(loaded.requested_destination, Some(dest));
        let queued = restored.snapshot_pending_host_paths();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].unit_id, id);
        assert_eq!(queued[0].destination, dest);
        assert_eq!(queued[0].waypoints, via);
    }

    #[test]
    fn snapshot_round_trips_script_sleep_attitude() {
        let mut source = ranger_logic();
        let id = source
            .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("ranger");
        if let Some(obj) = source.host_object_mut(id) {
            // C++ AttitudeType::SLEEP = -2.
            obj.ai_attitude = -2;
        }

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        assert_eq!(
            loaded.ai_attitude, -2,
            "script Sleep attitude must survive load"
        );
    }

    #[test]
    fn snapshot_round_trips_ai_update_path_residuals() {
        use crate::game_logic::HUNT_CMD_FROM_PLAYER;

        let mut source = ranger_logic();
        let depot = source
            .create_object("USASupplyDepot", Team::USA, Vec3::new(40.0, 0.0, 10.0))
            .expect("depot");
        let id = source
            .create_object("Ranger", Team::USA, Vec3::new(8.0, 0.0, 4.0))
            .expect("ranger");
        let plant = Vec3::new(10.25, 0.0, 5.5);
        if let Some(obj) = source.host_object_mut(id) {
            // Mid-settle / mid-exit / mid-enter / mid-hunt: no remaining path.
            obj.do_final_position = true;
            obj.final_position = plant;
            obj.ignored_obstacle_id = Some(depot);
            obj.path_extra_distance = 80.0;
            obj.safe_path_repulsor2 = Some(ObjectId(4));
            obj.locomotor_goal_angle = 1.25;
            obj.next_mood_check_time = 240;
            obj.crate_created = Some(ObjectId(11));
            obj.desired_speed = 5.0;
            obj.move_away_from = Some(ObjectId(7));
            obj.move_away_from_2 = Some(ObjectId(3));
            obj.move_away_frames = 40;
            obj.locomotor_goal_type = crate::game_logic::LocoGoalType::Angle;
            obj.locomotor_goal_angle = 1.25;
            obj.can_path_through_units = true;
            obj.last_command_source = HUNT_CMD_FROM_PLAYER;
            obj.pending_move = Some(Vec3::new(12.0, 0.0, 8.0));
        }

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(TMAI_MAGIC)
                .is_some(),
            "TMAI typed record must capture leftover AIUpdate path residuals"
        );

        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        assert!(
            loaded.do_final_position,
            "m_doFinalPosition must survive load"
        );
        assert_eq!(loaded.final_position, plant);
        assert_eq!(loaded.ignored_obstacle_id, Some(depot));
        assert!((loaded.path_extra_distance - 80.0).abs() < 0.01);
        assert_eq!(loaded.safe_path_repulsor2, Some(ObjectId(4)));
        assert!((loaded.locomotor_goal_angle - 1.25).abs() < 0.01);
        assert_eq!(loaded.next_mood_check_time, 240);
        assert_eq!(loaded.crate_created, Some(ObjectId(11)));
        assert!((loaded.desired_speed - 5.0).abs() < 0.01);
        assert_eq!(loaded.move_away_from, Some(ObjectId(7)));
        assert_eq!(loaded.move_away_from_2, Some(ObjectId(3)));
        assert_eq!(loaded.move_away_frames, 40);
        assert_eq!(
            loaded.locomotor_goal_type,
            crate::game_logic::LocoGoalType::Angle
        );
        assert!((loaded.locomotor_goal_angle - 1.25).abs() < 0.01);
        assert!(
            loaded.can_path_through_units,
            "m_canPathThroughUnits must survive load"
        );
        assert_eq!(
            loaded.last_command_source, HUNT_CMD_FROM_PLAYER,
            "m_lastCommandSource CMD_FROM_PLAYER must survive load"
        );
        assert_eq!(loaded.pending_move, Some(Vec3::new(12.0, 0.0, 8.0)));
    }
}

#[cfg(test)]
#[path = "movement_goal_tests.rs"]
mod movement_goal_tests;

#[cfg(test)]
#[path = "waypoint_identity_wire_tests.rs"]
mod waypoint_identity_wire_tests;
