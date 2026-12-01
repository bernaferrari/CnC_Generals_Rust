//! Persist session-owned AI queues, condition caches, and authored construction state.
//!
//! C++ `AIPlayer::xfer` (`AI/AIPlayer.cpp:3278-3446`) writes TeamBuildQueue +
//! TeamReadyQueue `TeamInQueue` snapshots (work orders numRequired/numCompleted),
//! readyToBuild flags, teamTimer/structureTimer/buildDelay/teamDelay, warehouse
//! ID, repair-dozer, and structuresToRepair. Leftover `team_in_queue.rs` /
//! `work_order.rs` already match that table. C++ / leftover `Player::xfer` also
//! writes each `BuildListInfo.num_rebuilds` remaining count,
//! `BuildListInfo.object_timestamp` rebuild-delay clock, `m_objectID`,
//! `m_underConstruction`, and `m_priorityBuild`. Live spends remaining rebuilds
//! as `AIBuildingInfo.rebuild_count`, the clock as `destroyed_at_time`, and the
//! pad binding as `object_id` / `is_built` / `is_priority`. Ordinary campaign
//! rows also keep the original raw frame and solo BuildList state, along with
//! the controller's signed countdowns and readiness flags.
//!
//! Append an EOF-located owner frame after historical tagged extensions
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore writes queues/clocks, remaining rebuild counts, rebuild-delay
//! timestamps, and pad object bindings; it never re-runs selectTeamToBuild or
//! rebuilds the INI layout.

use crate::ai::{AITeamQueue, AIWorkOrder, OrdinaryAiTiming, OrdinaryBuildListFields};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const AITQ_MAGIC: &[u8; 4] = b"AITQ";
const AITQ_VERSION: u32 = 9;
const AITQ_VERSION_V8: u32 = 8;
const AITQ_VERSION_V7: u32 = 7;
const AITQ_VERSION_V6: u32 = 6;
const FRAME_MAGIC: &[u8; 4] = b"AIQF";
#[cfg(test)]
const AITQ_VERSION_V5: u32 = 5;
const AITQ_VERSION_V4: u32 = 4;
const AITQ_VERSION_V3: u32 = 3;
const AITQ_VERSION_V2: u32 = 2;
const AITQ_VERSION_V1: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct AIPlayerQueuePersistPayload {
    players: Vec<AIPlayerQueuePersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistPayloadV6 {
    queues: AIPlayerQueuePersistPayload,
    // Complete owned pads, including authored callback and supply continuation.
    buildings: Vec<(u32, Vec<crate::ai::AIBuildingInfo>)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistPayloadV7 {
    queues: AIPlayerQueuePersistPayload,
    buildings: Vec<(u32, Vec<crate::ai::AIBuildingInfo>)>,
    production_conditions: Vec<(
        u32,
        std::collections::BTreeMap<String, crate::ai::OwnedProductionConditionState>,
    )>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistPayloadV8 {
    shared: AIPlayerQueuePersistPayloadV7,
    ordinary: Vec<(u32, OrdinaryAiContinuation)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistPayloadV9 {
    queues: AIPlayerQueuePersistPayloadV8,
    // Saved-map foundation skips Player::newMap. A live AI must keep its
    // completed initialization so the next tick cannot recreate its base.
    initialized_on_map: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OrdinaryAiContinuation {
    timing: OrdinaryAiTiming,
    // Indexed by the complete saved owner list above, including IDs
    // that the ordinary base-building pass has not observed missing yet.
    rows: Vec<Option<Box<OrdinaryBuildListFields>>>,
}

/// Schema-114 semantic AITQ payload. Variants preserve the exact v1-v9 legacy
/// body shapes so detached legacy migration can re-encode byte-for-byte; the
/// AITQ tag, payload length, and bincode framing are compatibility details,
/// not typed wire state. Floating-point values remain exact IEEE binary32
/// values in serde and are rejected when non-finite before restore.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum AiPlayerQueuePayloadSnapshot {
    V1(AIPlayerQueuePersistPayloadV1),
    V2(AIPlayerQueuePersistPayloadV2),
    V3(AIPlayerQueuePersistPayloadV3),
    V4(AIPlayerQueuePersistPayloadV4),
    V5(AIPlayerQueuePersistPayload),
    V6(AIPlayerQueuePersistPayloadV6),
    V7(AIPlayerQueuePersistPayloadV7),
    V8(AIPlayerQueuePersistPayloadV8),
    V9(AIPlayerQueuePersistPayloadV9),
}

// Lifecycle equality is bit equality, not partial floating-point equality.
// Compare exact serde encodings so -0.0 and subnormals remain distinct.
impl PartialEq for AiPlayerQueuePayloadSnapshot {
    fn eq(&self, other: &Self) -> bool {
        bincode_legacy::serialize(self).ok() == bincode_legacy::serialize(other).ok()
    }
}
impl Eq for AiPlayerQueuePayloadSnapshot {}

impl AiPlayerQueuePayloadSnapshot {
    fn version(&self) -> u32 {
        match self {
            Self::V1(_) => AITQ_VERSION_V1,
            Self::V2(_) => AITQ_VERSION_V2,
            Self::V3(_) => AITQ_VERSION_V3,
            Self::V4(_) => AITQ_VERSION_V4,
            Self::V5(_) => 5,
            Self::V6(_) => AITQ_VERSION_V6,
            Self::V7(_) => AITQ_VERSION_V7,
            Self::V8(_) => AITQ_VERSION_V8,
            Self::V9(_) => AITQ_VERSION,
        }
    }
}

fn decode_exact<T: serde::de::DeserializeOwned + Serialize>(
    bytes: &[u8],
    context: &str,
) -> SaveLoadResult<T> {
    use bincode_legacy::Options;
    let value: T = bincode_legacy::DefaultOptions::new()
        .allow_trailing_bytes()
        .deserialize(bytes)
        .map_err(|error| SaveLoadError::Corrupted(format!("{context}: {error}")))?;
    let encoded = bincode_legacy::serialize(&value)
        .map_err(|error| SaveLoadError::Corrupted(format!("{context} re-encode: {error}")))?;
    if encoded != bytes {
        return Err(SaveLoadError::Corrupted(format!(
            "{context}: trailing payload bytes"
        )));
    }
    Ok(value)
}

/// Decode one exact legacy AITQ payload body into its semantic shape. The
/// outer record version selects the shape; trailing bytes are corruption.
pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<AiPlayerQueuePayloadSnapshot> {
    let payload = match version {
        AITQ_VERSION_V1 => {
            AiPlayerQueuePayloadSnapshot::V1(decode_exact(bytes, "AITQ v1 payload decode")?)
        }
        AITQ_VERSION_V2 => {
            AiPlayerQueuePayloadSnapshot::V2(decode_exact(bytes, "AITQ v2 payload decode")?)
        }
        AITQ_VERSION_V3 => {
            AiPlayerQueuePayloadSnapshot::V3(decode_exact(bytes, "AITQ v3 payload decode")?)
        }
        AITQ_VERSION_V4 => {
            AiPlayerQueuePayloadSnapshot::V4(decode_exact(bytes, "AITQ v4 payload decode")?)
        }
        5 => AiPlayerQueuePayloadSnapshot::V5(decode_exact(bytes, "AITQ v5 payload decode")?),
        AITQ_VERSION_V6 => {
            AiPlayerQueuePayloadSnapshot::V6(decode_exact(bytes, "AITQ v6 payload decode")?)
        }
        AITQ_VERSION_V7 => {
            AiPlayerQueuePayloadSnapshot::V7(decode_exact(bytes, "AITQ v7 payload decode")?)
        }
        AITQ_VERSION_V8 => {
            AiPlayerQueuePayloadSnapshot::V8(decode_exact(bytes, "AITQ v8 payload decode")?)
        }
        AITQ_VERSION => {
            AiPlayerQueuePayloadSnapshot::V9(decode_exact(bytes, "AITQ v9 payload decode")?)
        }
        _ => {
            return Err(SaveLoadError::Corrupted(format!(
                "unknown AITQ suffix version {version}"
            )));
        }
    };
    validate_typed_payload(&payload)?;
    Ok(payload)
}

/// Re-encode the exact legacy module payload for migration compatibility.
pub(crate) fn encode_legacy_payload(
    payload: &AiPlayerQueuePayloadSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(payload)?;
    let result = match payload {
        AiPlayerQueuePayloadSnapshot::V1(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V2(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V3(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V4(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V5(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V6(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V7(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V8(row) => bincode_legacy::serialize(row),
        AiPlayerQueuePayloadSnapshot::V9(row) => bincode_legacy::serialize(row),
    };
    result.map_err(|error| SaveLoadError::Corrupted(format!("encoding AITQ payload: {error}")))
}

fn finite_player_row(row: &AIPlayerQueuePersist) -> bool {
    [
        row.next_building_time,
        row.next_team_queue_time,
        row.next_team_time,
        row.team_seconds,
        row.last_update_time,
        row.last_bridge_repair_time,
        row.cur_front_left_defense_angle,
        row.cur_front_right_defense_angle,
        row.cur_left_flank_left_defense_angle,
        row.cur_left_flank_right_defense_angle,
        row.cur_right_flank_left_defense_angle,
        row.cur_right_flank_right_defense_angle,
    ]
    .into_iter()
    .all(f32::is_finite)
        && row
            .repair_dozer_origin
            .iter()
            .all(|value| value.is_finite())
        && row
            .building_destroyed_at_times
            .iter()
            .all(|time| time.is_none_or(|time| time.is_finite()))
}

fn validate_players(rows: &[AIPlayerQueuePersist]) -> SaveLoadResult<()> {
    if !rows.iter().all(finite_player_row) {
        return Err(SaveLoadError::Corrupted(
            "non-finite AI queue scalar".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if !rows.iter().all(|row| seen.insert(row.player_id)) {
        return Err(SaveLoadError::Corrupted(
            "duplicate AI queue player row".into(),
        ));
    }
    Ok(())
}

fn validate_owned_pads(
    players: &[AIPlayerQueuePersist],
    buildings: &[(u32, Vec<crate::ai::AIBuildingInfo>)],
) -> SaveLoadResult<()> {
    let queue_ids: std::collections::HashSet<_> =
        players.iter().map(|player| player.player_id).collect();
    if buildings.len() != queue_ids.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete AITQ v6 owned pads".into(),
        ));
    }
    let mut ids = std::collections::HashSet::new();
    for (id, pads) in buildings {
        if !ids.insert(*id)
            || !queue_ids.contains(id)
            || pads.iter().any(|pad| {
                !pad.position.is_finite()
                    || pad.destroyed_at_time.is_some_and(|time| !time.is_finite())
            })
        {
            return Err(SaveLoadError::Corrupted(
                "invalid AITQ v6 owned pads".into(),
            ));
        }
    }
    Ok(())
}

fn validate_v7_conditions(
    players: &[AIPlayerQueuePersist],
    conditions: &[(
        u32,
        std::collections::BTreeMap<String, crate::ai::OwnedProductionConditionState>,
    )],
) -> SaveLoadResult<()> {
    let ids: std::collections::HashSet<_> = players.iter().map(|player| player.player_id).collect();
    let mut seen = std::collections::HashSet::new();
    if conditions.len() != ids.len()
        || conditions
            .iter()
            .any(|(id, _)| !ids.contains(id) || !seen.insert(*id))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid AITQ v7 condition owners".into(),
        ));
    }
    Ok(())
}

fn validate_ordinary_rows(
    buildings: &[(u32, Vec<crate::ai::AIBuildingInfo>)],
    ordinary: &[(u32, OrdinaryAiContinuation)],
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for (id, continuation) in ordinary {
        let Some((_, pads)) = buildings.iter().find(|(owner, _)| owner == id) else {
            return Err(SaveLoadError::Corrupted(format!(
                "missing AITQ ordinary BuildList owner {id}"
            )));
        };
        if !seen.insert(*id)
            || continuation.rows.len() != pads.len()
            || continuation.rows.iter().flatten().any(|row| {
                !row.angle.is_finite() || row.rally_point_offset.iter().any(|v| !v.is_finite())
            })
        {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid AITQ ordinary BuildList continuation for {id}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn invalid_initialized_owner_payload_for_tests() -> AiPlayerQueuePayloadSnapshot {
    AiPlayerQueuePayloadSnapshot::V9(AIPlayerQueuePersistPayloadV9 {
        queues: AIPlayerQueuePersistPayloadV8 {
            shared: AIPlayerQueuePersistPayloadV7 {
                queues: AIPlayerQueuePersistPayload::default(),
                buildings: Vec::new(),
                production_conditions: Vec::new(),
            },
            ordinary: Vec::new(),
        },
        initialized_on_map: vec![1],
    })
}

/// Validate receiver-independent typed semantics before a restore can mutate
/// the receiving world. Ownership against the receiving world remains checked
/// at the existing no-mutation boundary in the apply path.
pub(crate) fn validate_typed_payload(payload: &AiPlayerQueuePayloadSnapshot) -> SaveLoadResult<()> {
    match payload {
        AiPlayerQueuePayloadSnapshot::V1(rows) => validate_players(
            &rows
                .players
                .iter()
                .cloned()
                .map(AIPlayerQueuePersist::from)
                .collect::<Vec<_>>(),
        ),
        AiPlayerQueuePayloadSnapshot::V2(rows) => validate_players(
            &rows
                .players
                .iter()
                .cloned()
                .map(AIPlayerQueuePersist::from)
                .collect::<Vec<_>>(),
        ),
        AiPlayerQueuePayloadSnapshot::V3(rows) => validate_players(
            &rows
                .players
                .iter()
                .cloned()
                .map(AIPlayerQueuePersist::from)
                .collect::<Vec<_>>(),
        ),
        AiPlayerQueuePayloadSnapshot::V4(rows) => validate_players(
            &rows
                .players
                .iter()
                .cloned()
                .map(AIPlayerQueuePersist::from)
                .collect::<Vec<_>>(),
        ),
        AiPlayerQueuePayloadSnapshot::V5(rows) => validate_players(&rows.players),
        AiPlayerQueuePayloadSnapshot::V6(rows) => {
            validate_players(&rows.queues.players)?;
            validate_owned_pads(&rows.queues.players, &rows.buildings)
        }
        AiPlayerQueuePayloadSnapshot::V7(rows) => {
            validate_players(&rows.queues.players)?;
            validate_owned_pads(&rows.queues.players, &rows.buildings)?;
            validate_v7_conditions(&rows.queues.players, &rows.production_conditions)
        }
        AiPlayerQueuePayloadSnapshot::V8(rows) => {
            validate_players(&rows.shared.queues.players)?;
            validate_owned_pads(&rows.shared.queues.players, &rows.shared.buildings)?;
            validate_v7_conditions(
                &rows.shared.queues.players,
                &rows.shared.production_conditions,
            )?;
            validate_ordinary_rows(&rows.shared.buildings, &rows.ordinary)
        }
        AiPlayerQueuePayloadSnapshot::V9(rows) => {
            validate_players(&rows.queues.shared.queues.players)?;
            validate_owned_pads(
                &rows.queues.shared.queues.players,
                &rows.queues.shared.buildings,
            )?;
            validate_v7_conditions(
                &rows.queues.shared.queues.players,
                &rows.queues.shared.production_conditions,
            )?;
            validate_ordinary_rows(&rows.queues.shared.buildings, &rows.queues.ordinary)?;
            let player_ids: std::collections::HashSet<_> = rows
                .queues
                .shared
                .queues
                .players
                .iter()
                .map(|player| player.player_id)
                .collect();
            let mut initialized = std::collections::HashSet::new();
            if rows
                .initialized_on_map
                .iter()
                .any(|id| !player_ids.contains(id) || !initialized.insert(*id))
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid AITQ map initialization owners".into(),
                ));
            }
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct AIPlayerQueuePersistPayloadV1 {
    players: Vec<AIPlayerQueuePersistV1>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct AIPlayerQueuePersistPayloadV2 {
    players: Vec<AIPlayerQueuePersistV2>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct AIPlayerQueuePersistPayloadV3 {
    players: Vec<AIPlayerQueuePersistV3>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct AIPlayerQueuePersistPayloadV4 {
    players: Vec<AIPlayerQueuePersistV4>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIPlayerQueuePersist {
    pub player_id: u32,
    pub team_queue: Vec<AITeamQueuePersist>,
    pub team_ready_queue: Vec<AITeamQueuePersist>,
    pub next_building_time: f32,
    pub next_team_queue_time: f32,
    pub next_team_time: f32,
    pub team_seconds: f32,
    pub last_update_time: f32,
    pub current_warehouse_id: Option<u32>,
    pub repair_dozer: Option<u32>,
    pub repair_dozer_origin: [f32; 3],
    pub structures_to_repair: Vec<u32>,
    pub dozer_queued_for_repair: bool,
    pub dozer_is_repairing: bool,
    pub last_bridge_repair_time: f32,
    pub skillset_selector: i32,
    pub cur_front_base_defense: i32,
    pub cur_flank_base_defense: i32,
    pub cur_front_left_defense_angle: f32,
    pub cur_front_right_defense_angle: f32,
    pub cur_left_flank_left_defense_angle: f32,
    pub cur_left_flank_right_defense_angle: f32,
    pub cur_right_flank_left_defense_angle: f32,
    pub cur_right_flank_right_defense_angle: f32,
    /// Live `AIBuildingInfo.rebuild_count` per pad, leftover remaining spend.
    pub building_rebuild_counts: Vec<u32>,
    /// Live `AIBuildingInfo.destroyed_at_time` per pad, leftover object_timestamp.
    pub building_destroyed_at_times: Vec<Option<f32>>,
    /// Live `AIBuildingInfo.object_id` per pad, leftover `BuildListInfo.object_id`.
    pub building_object_ids: Vec<Option<u32>>,
    /// Live `AIBuildingInfo.is_built` per pad, leftover `!under_construction` when bound.
    pub building_is_built: Vec<bool>,
    /// Live `AIBuildingInfo.is_priority` per pad, leftover `priority_build`.
    pub building_is_priority: Vec<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistV1 {
    player_id: u32,
    team_queue: Vec<AITeamQueuePersist>,
    team_ready_queue: Vec<AITeamQueuePersist>,
    next_building_time: f32,
    next_team_queue_time: f32,
    next_team_time: f32,
    team_seconds: f32,
    last_update_time: f32,
    current_warehouse_id: Option<u32>,
    repair_dozer: Option<u32>,
    repair_dozer_origin: [f32; 3],
    structures_to_repair: Vec<u32>,
    dozer_queued_for_repair: bool,
    dozer_is_repairing: bool,
    last_bridge_repair_time: f32,
    skillset_selector: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistV2 {
    player_id: u32,
    team_queue: Vec<AITeamQueuePersist>,
    team_ready_queue: Vec<AITeamQueuePersist>,
    next_building_time: f32,
    next_team_queue_time: f32,
    next_team_time: f32,
    team_seconds: f32,
    last_update_time: f32,
    current_warehouse_id: Option<u32>,
    repair_dozer: Option<u32>,
    repair_dozer_origin: [f32; 3],
    structures_to_repair: Vec<u32>,
    dozer_queued_for_repair: bool,
    dozer_is_repairing: bool,
    last_bridge_repair_time: f32,
    skillset_selector: i32,
    cur_front_base_defense: i32,
    cur_flank_base_defense: i32,
    cur_front_left_defense_angle: f32,
    cur_front_right_defense_angle: f32,
    cur_left_flank_left_defense_angle: f32,
    cur_left_flank_right_defense_angle: f32,
    cur_right_flank_left_defense_angle: f32,
    cur_right_flank_right_defense_angle: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistV3 {
    player_id: u32,
    team_queue: Vec<AITeamQueuePersist>,
    team_ready_queue: Vec<AITeamQueuePersist>,
    next_building_time: f32,
    next_team_queue_time: f32,
    next_team_time: f32,
    team_seconds: f32,
    last_update_time: f32,
    current_warehouse_id: Option<u32>,
    repair_dozer: Option<u32>,
    repair_dozer_origin: [f32; 3],
    structures_to_repair: Vec<u32>,
    dozer_queued_for_repair: bool,
    dozer_is_repairing: bool,
    last_bridge_repair_time: f32,
    skillset_selector: i32,
    cur_front_base_defense: i32,
    cur_flank_base_defense: i32,
    cur_front_left_defense_angle: f32,
    cur_front_right_defense_angle: f32,
    cur_left_flank_left_defense_angle: f32,
    cur_left_flank_right_defense_angle: f32,
    cur_right_flank_left_defense_angle: f32,
    cur_right_flank_right_defense_angle: f32,
    building_rebuild_counts: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AIPlayerQueuePersistV4 {
    player_id: u32,
    team_queue: Vec<AITeamQueuePersist>,
    team_ready_queue: Vec<AITeamQueuePersist>,
    next_building_time: f32,
    next_team_queue_time: f32,
    next_team_time: f32,
    team_seconds: f32,
    last_update_time: f32,
    current_warehouse_id: Option<u32>,
    repair_dozer: Option<u32>,
    repair_dozer_origin: [f32; 3],
    structures_to_repair: Vec<u32>,
    dozer_queued_for_repair: bool,
    dozer_is_repairing: bool,
    last_bridge_repair_time: f32,
    skillset_selector: i32,
    cur_front_base_defense: i32,
    cur_flank_base_defense: i32,
    cur_front_left_defense_angle: f32,
    cur_front_right_defense_angle: f32,
    cur_left_flank_left_defense_angle: f32,
    cur_left_flank_right_defense_angle: f32,
    cur_right_flank_left_defense_angle: f32,
    cur_right_flank_right_defense_angle: f32,
    building_rebuild_counts: Vec<u32>,
    building_destroyed_at_times: Vec<Option<f32>>,
}

impl From<AIPlayerQueuePersistV1> for AIPlayerQueuePersist {
    fn from(old: AIPlayerQueuePersistV1) -> Self {
        Self {
            player_id: old.player_id,
            team_queue: old.team_queue,
            team_ready_queue: old.team_ready_queue,
            next_building_time: old.next_building_time,
            next_team_queue_time: old.next_team_queue_time,
            next_team_time: old.next_team_time,
            team_seconds: old.team_seconds,
            last_update_time: old.last_update_time,
            current_warehouse_id: old.current_warehouse_id,
            repair_dozer: old.repair_dozer,
            repair_dozer_origin: old.repair_dozer_origin,
            structures_to_repair: old.structures_to_repair,
            dozer_queued_for_repair: old.dozer_queued_for_repair,
            dozer_is_repairing: old.dozer_is_repairing,
            last_bridge_repair_time: old.last_bridge_repair_time,
            skillset_selector: old.skillset_selector,
            cur_front_base_defense: 0,
            cur_flank_base_defense: 0,
            cur_front_left_defense_angle: 0.0,
            cur_front_right_defense_angle: 0.0,
            cur_left_flank_left_defense_angle: 0.0,
            cur_left_flank_right_defense_angle: 0.0,
            cur_right_flank_left_defense_angle: 0.0,
            cur_right_flank_right_defense_angle: 0.0,
            building_rebuild_counts: Vec::new(),
            building_destroyed_at_times: Vec::new(),
            building_object_ids: Vec::new(),
            building_is_built: Vec::new(),
            building_is_priority: Vec::new(),
        }
    }
}

impl From<AIPlayerQueuePersistV2> for AIPlayerQueuePersist {
    fn from(old: AIPlayerQueuePersistV2) -> Self {
        Self {
            player_id: old.player_id,
            team_queue: old.team_queue,
            team_ready_queue: old.team_ready_queue,
            next_building_time: old.next_building_time,
            next_team_queue_time: old.next_team_queue_time,
            next_team_time: old.next_team_time,
            team_seconds: old.team_seconds,
            last_update_time: old.last_update_time,
            current_warehouse_id: old.current_warehouse_id,
            repair_dozer: old.repair_dozer,
            repair_dozer_origin: old.repair_dozer_origin,
            structures_to_repair: old.structures_to_repair,
            dozer_queued_for_repair: old.dozer_queued_for_repair,
            dozer_is_repairing: old.dozer_is_repairing,
            last_bridge_repair_time: old.last_bridge_repair_time,
            skillset_selector: old.skillset_selector,
            cur_front_base_defense: old.cur_front_base_defense,
            cur_flank_base_defense: old.cur_flank_base_defense,
            cur_front_left_defense_angle: old.cur_front_left_defense_angle,
            cur_front_right_defense_angle: old.cur_front_right_defense_angle,
            cur_left_flank_left_defense_angle: old.cur_left_flank_left_defense_angle,
            cur_left_flank_right_defense_angle: old.cur_left_flank_right_defense_angle,
            cur_right_flank_left_defense_angle: old.cur_right_flank_left_defense_angle,
            cur_right_flank_right_defense_angle: old.cur_right_flank_right_defense_angle,
            building_rebuild_counts: Vec::new(),
            building_destroyed_at_times: Vec::new(),
            building_object_ids: Vec::new(),
            building_is_built: Vec::new(),
            building_is_priority: Vec::new(),
        }
    }
}

impl From<AIPlayerQueuePersistV3> for AIPlayerQueuePersist {
    fn from(old: AIPlayerQueuePersistV3) -> Self {
        Self {
            player_id: old.player_id,
            team_queue: old.team_queue,
            team_ready_queue: old.team_ready_queue,
            next_building_time: old.next_building_time,
            next_team_queue_time: old.next_team_queue_time,
            next_team_time: old.next_team_time,
            team_seconds: old.team_seconds,
            last_update_time: old.last_update_time,
            current_warehouse_id: old.current_warehouse_id,
            repair_dozer: old.repair_dozer,
            repair_dozer_origin: old.repair_dozer_origin,
            structures_to_repair: old.structures_to_repair,
            dozer_queued_for_repair: old.dozer_queued_for_repair,
            dozer_is_repairing: old.dozer_is_repairing,
            last_bridge_repair_time: old.last_bridge_repair_time,
            skillset_selector: old.skillset_selector,
            cur_front_base_defense: old.cur_front_base_defense,
            cur_flank_base_defense: old.cur_flank_base_defense,
            cur_front_left_defense_angle: old.cur_front_left_defense_angle,
            cur_front_right_defense_angle: old.cur_front_right_defense_angle,
            cur_left_flank_left_defense_angle: old.cur_left_flank_left_defense_angle,
            cur_left_flank_right_defense_angle: old.cur_left_flank_right_defense_angle,
            cur_right_flank_left_defense_angle: old.cur_right_flank_left_defense_angle,
            cur_right_flank_right_defense_angle: old.cur_right_flank_right_defense_angle,
            building_rebuild_counts: old.building_rebuild_counts,
            building_destroyed_at_times: Vec::new(),
            building_object_ids: Vec::new(),
            building_is_built: Vec::new(),
            building_is_priority: Vec::new(),
        }
    }
}

impl From<AIPlayerQueuePersistV4> for AIPlayerQueuePersist {
    fn from(old: AIPlayerQueuePersistV4) -> Self {
        Self {
            player_id: old.player_id,
            team_queue: old.team_queue,
            team_ready_queue: old.team_ready_queue,
            next_building_time: old.next_building_time,
            next_team_queue_time: old.next_team_queue_time,
            next_team_time: old.next_team_time,
            team_seconds: old.team_seconds,
            last_update_time: old.last_update_time,
            current_warehouse_id: old.current_warehouse_id,
            repair_dozer: old.repair_dozer,
            repair_dozer_origin: old.repair_dozer_origin,
            structures_to_repair: old.structures_to_repair,
            dozer_queued_for_repair: old.dozer_queued_for_repair,
            dozer_is_repairing: old.dozer_is_repairing,
            last_bridge_repair_time: old.last_bridge_repair_time,
            skillset_selector: old.skillset_selector,
            cur_front_base_defense: old.cur_front_base_defense,
            cur_flank_base_defense: old.cur_flank_base_defense,
            cur_front_left_defense_angle: old.cur_front_left_defense_angle,
            cur_front_right_defense_angle: old.cur_front_right_defense_angle,
            cur_left_flank_left_defense_angle: old.cur_left_flank_left_defense_angle,
            cur_left_flank_right_defense_angle: old.cur_left_flank_right_defense_angle,
            cur_right_flank_left_defense_angle: old.cur_right_flank_left_defense_angle,
            cur_right_flank_right_defense_angle: old.cur_right_flank_right_defense_angle,
            building_rebuild_counts: old.building_rebuild_counts,
            building_destroyed_at_times: old.building_destroyed_at_times,
            building_object_ids: Vec::new(),
            building_is_built: Vec::new(),
            building_is_priority: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AITeamQueuePersist {
    pub name: String,
    pub team_id: Option<u32>,
    pub work_orders: Vec<AIWorkOrderPersist>,
    pub priority_build: bool,
    pub frame_started: u32,
    pub completed: bool,
    pub execute_actions: bool,
    pub sent_to_start_location: bool,
    pub activated: bool,
    pub reinforcement: bool,
    pub reinforcement_id: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIWorkOrderPersist {
    pub template_name: String,
    pub factory_id: Option<u32>,
    pub queued_count: u32,
    pub num_completed: u32,
    pub num_required: u32,
    pub is_required: bool,
    pub priority: u32,
    pub observed_unit_ids: Vec<u32>,
    pub is_resource_gatherer: bool,
    pub supply_center_id: Option<u32>,
}

impl AITeamQueuePersist {
    pub fn from_live(team: &AITeamQueue) -> Self {
        Self {
            name: team.name.clone(),
            team_id: team.team_id,
            work_orders: team
                .work_orders
                .iter()
                .map(AIWorkOrderPersist::from_live)
                .collect(),
            priority_build: team.priority_build,
            frame_started: team.frame_started,
            completed: team.completed,
            execute_actions: team.execute_actions,
            sent_to_start_location: team.sent_to_start_location,
            activated: team.activated,
            reinforcement: team.reinforcement,
            reinforcement_id: team.reinforcement_id.map(|id| id.0),
        }
    }

    pub fn into_live(self) -> AITeamQueue {
        AITeamQueue {
            visit_token: 0,
            name: self.name,
            team_id: self.team_id,
            work_orders: self
                .work_orders
                .into_iter()
                .map(AIWorkOrderPersist::into_live)
                .collect(),
            priority_build: self.priority_build,
            frame_started: self.frame_started,
            completed: self.completed,
            execute_actions: self.execute_actions,
            sent_to_start_location: self.sent_to_start_location,
            activated: self.activated,
            reinforcement: self.reinforcement,
            reinforcement_id: self.reinforcement_id.map(ObjectId),
        }
    }
}

impl AIWorkOrderPersist {
    pub fn from_live(order: &AIWorkOrder) -> Self {
        Self {
            template_name: order.template_name.clone(),
            factory_id: order.factory_id.map(|id| id.0),
            queued_count: order.queued_count,
            num_completed: order.num_completed,
            num_required: order.num_required,
            is_required: order.is_required,
            priority: order.priority,
            observed_unit_ids: order.observed_unit_ids.iter().map(|id| id.0).collect(),
            is_resource_gatherer: order.is_resource_gatherer,
            supply_center_id: order.supply_center_id.map(|id| id.0),
        }
    }

    pub fn into_live(self) -> AIWorkOrder {
        AIWorkOrder {
            template_name: self.template_name,
            factory_id: self.factory_id.map(ObjectId),
            queued_count: self.queued_count,
            num_completed: self.num_completed,
            num_required: self.num_required,
            is_required: self.is_required,
            priority: self.priority,
            observed_unit_ids: self.observed_unit_ids.into_iter().map(ObjectId).collect(),
            is_resource_gatherer: self.is_resource_gatherer,
            supply_center_id: self.supply_center_id.map(ObjectId),
        }
    }
}

fn capture_v9(game_logic: &GameLogic) -> AIPlayerQueuePersistPayloadV9 {
    let payload = capture(game_logic);
    let shared = AIPlayerQueuePersistPayloadV7 {
        queues: payload,
        buildings: game_logic
            .ai_manager
            .ai_players
            .iter()
            .map(|(&id, ai)| (id, ai.building_queue.clone()))
            .collect(),
        production_conditions: game_logic
            .ai_manager
            .ai_players
            .iter()
            .map(|(&id, ai)| (id, ai.production_condition_states.clone()))
            .collect(),
    };
    let ordinary: Vec<_> = game_logic
        .ai_manager
        .ai_players
        .iter()
        .filter_map(|(&id, ai)| {
            Some((
                id,
                OrdinaryAiContinuation {
                    timing: ai.ordinary_timing?,
                    rows: ai
                        .building_queue
                        .iter()
                        .map(|row| row.ordinary.clone())
                        .collect(),
                },
            ))
        })
        .collect();
    let initialized_on_map = game_logic
        .ai_manager
        .ai_players
        .iter()
        .filter_map(|(&id, ai)| ai.initialized_on_map().then_some(id))
        .collect();
    AIPlayerQueuePersistPayloadV9 {
        queues: AIPlayerQueuePersistPayloadV8 { shared, ordinary },
        initialized_on_map,
    }
}

pub(super) fn capture_footer(world: &GameLogic) -> SaveLoadResult<super::AiPlayerQueueFooterSnapshot> {
    let aitq = AiPlayerQueuePayloadSnapshot::V9(capture_v9(world));
    validate_typed_payload(&aitq)?;
    Ok(super::AiPlayerQueueFooterSnapshot { frame_version: 1, aitq })
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture_v9(game_logic);
    let Ok(encoded) = bincode_legacy::serialize(&payload) else {
        return;
    };
    let start = bytes.len();
    bytes.extend_from_slice(AITQ_MAGIC);
    append_u32(bytes, AITQ_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
    let length = bytes.len() - start;
    append_u32(bytes, 1);
    append_u32(bytes, length as u32);
    bytes.extend_from_slice(FRAME_MAGIC);
}

pub fn apply_from_lifecycle_tail(bytes: &[u8], game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    let Some(suffix) = find_aitq_suffix(bytes)? else {
        return Ok(());
    };
    apply_aitq_body(&suffix, game_logic)
}

/// Apply the schema-62 typed continuation when present. Legacy byte input is
/// still accepted as a migration aid for detached/in-memory values, but both
/// representations together are ambiguous and rejected before mutation.
pub fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let legacy = find_aitq_suffix(&snapshot.lifecycle_tail)?;
    if let Some(typed) = snapshot
        .lifecycle_footers
        .ai_player_queue
        .as_ref()
    {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed AI queue footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_ai_player_queue(typed)?;
        let encoded = encode_legacy_payload(&typed.aitq)?;
        let mut body = typed.aitq.version().to_le_bytes().to_vec();
        body.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
        body.extend_from_slice(&encoded);
        return apply_aitq_body(&body, game_logic);
    }
    let Some(suffix) = legacy else {
        return Ok(());
    };
    apply_aitq_body(&suffix, game_logic)
}

fn apply_aitq_body(suffix: &[u8], game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    let mut rest = suffix;
    let version = take_u32(&mut rest)?;
    if !(AITQ_VERSION_V1..=AITQ_VERSION).contains(&version) {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown AITQ suffix version {version}"
        )));
    }
    let payload_len = take_u32(&mut rest)? as usize;
    if rest.len() < payload_len {
        return Err(SaveLoadError::Corrupted(
            "AITQ payload truncated".to_string(),
        ));
    }
    let encoded = &rest[..payload_len];
    let mut buildings = None;
    let mut conditions = None;
    let (shared, ordinary, initialized_on_map) = match version {
        AITQ_VERSION => {
            let current: AIPlayerQueuePersistPayloadV9 = bincode_legacy::deserialize(encoded)
                .map_err(|err| {
                    SaveLoadError::Corrupted(format!("AITQ v9 payload decode: {err}"))
                })?;
            (
                Some(current.queues.shared),
                current.queues.ordinary,
                Some(current.initialized_on_map),
            )
        }
        AITQ_VERSION_V8 => {
            let current: AIPlayerQueuePersistPayloadV8 = bincode_legacy::deserialize(encoded)
                .map_err(|err| {
                    SaveLoadError::Corrupted(format!("AITQ v8 payload decode: {err}"))
                })?;
            (Some(current.shared), current.ordinary, None)
        }
        AITQ_VERSION_V7 => {
            let current: AIPlayerQueuePersistPayloadV7 = bincode_legacy::deserialize(encoded)
                .map_err(|err| {
                    SaveLoadError::Corrupted(format!("AITQ v7 payload decode: {err}"))
                })?;
            (Some(current), Vec::new(), None)
        }
        _ => (None, Vec::new(), None),
    };
    let mut ordinary_timing = std::collections::HashMap::new();
    let payload = if version >= AITQ_VERSION_V6 {
        let mut current: AIPlayerQueuePersistPayloadV6 = if let Some(current) = shared {
            let ids: std::collections::HashSet<_> = current
                .queues
                .players
                .iter()
                .map(|player| player.player_id)
                .collect();
            let mut seen = std::collections::HashSet::new();
            if current.production_conditions.len() != ids.len()
                || current
                    .production_conditions
                    .iter()
                    .any(|(id, _)| !ids.contains(id) || !seen.insert(*id))
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid AITQ v7 condition owners".into(),
                ));
            }
            conditions = Some(current.production_conditions);
            AIPlayerQueuePersistPayloadV6 {
                queues: current.queues,
                buildings: current.buildings,
            }
        } else {
            bincode_legacy::deserialize(encoded)
                .map_err(|err| SaveLoadError::Corrupted(format!("AITQ v6 payload decode: {err}")))?
        };
        let queue_ids: std::collections::HashSet<_> = current
            .queues
            .players
            .iter()
            .map(|player| player.player_id)
            .collect();
        if queue_ids.len() != current.queues.players.len()
            || current.buildings.len() != queue_ids.len()
        {
            return Err(SaveLoadError::Corrupted(
                "incomplete AITQ v6 owned pads".into(),
            ));
        }
        let mut ids = std::collections::HashSet::new();
        for (id, pads) in &current.buildings {
            if !ids.insert(*id)
                || !current
                    .queues
                    .players
                    .iter()
                    .any(|player| player.player_id == *id)
                || pads.iter().any(|pad| {
                    !pad.position.is_finite()
                        || pad.destroyed_at_time.is_some_and(|time| !time.is_finite())
                })
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid AITQ v6 owned pads".into(),
                ));
            }
        }
        for (id, continuation) in ordinary {
            let Some((_, pads)) = current.buildings.iter_mut().find(|(owner, _)| *owner == id)
            else {
                return Err(SaveLoadError::Corrupted(format!(
                    "missing AITQ ordinary BuildList owner {id}"
                )));
            };
            if !game_logic.ai_manager.ai_players.contains_key(&id)
                || game_logic
                    .get_player(id)
                    .is_none_or(|player| player.map_side.is_skirmish_ai)
                || ordinary_timing.insert(id, continuation.timing).is_some()
                || continuation.rows.len() != pads.len()
                || continuation.rows.iter().flatten().any(|row| {
                    !row.angle.is_finite() || row.rally_point_offset.iter().any(|v| !v.is_finite())
                })
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid AITQ ordinary BuildList continuation for {id}"
                )));
            }
            for (pad, fields) in pads.iter_mut().zip(continuation.rows) {
                pad.ordinary = fields;
            }
        }
        buildings = Some(current.buildings);
        current.queues
    } else if version == AITQ_VERSION_V1 {
        let old: AIPlayerQueuePersistPayloadV1 = bincode_legacy::deserialize(encoded)
            .map_err(|err| SaveLoadError::Corrupted(format!("AITQ v1 payload decode: {err}")))?;
        AIPlayerQueuePersistPayload {
            players: old
                .players
                .into_iter()
                .map(AIPlayerQueuePersist::from)
                .collect(),
        }
    } else if version == AITQ_VERSION_V2 {
        let old: AIPlayerQueuePersistPayloadV2 = bincode_legacy::deserialize(encoded)
            .map_err(|err| SaveLoadError::Corrupted(format!("AITQ v2 payload decode: {err}")))?;
        AIPlayerQueuePersistPayload {
            players: old
                .players
                .into_iter()
                .map(AIPlayerQueuePersist::from)
                .collect(),
        }
    } else if version == AITQ_VERSION_V3 {
        let old: AIPlayerQueuePersistPayloadV3 = bincode_legacy::deserialize(encoded)
            .map_err(|err| SaveLoadError::Corrupted(format!("AITQ v3 payload decode: {err}")))?;
        AIPlayerQueuePersistPayload {
            players: old
                .players
                .into_iter()
                .map(AIPlayerQueuePersist::from)
                .collect(),
        }
    } else if version == AITQ_VERSION_V4 {
        let old: AIPlayerQueuePersistPayloadV4 = bincode_legacy::deserialize(encoded)
            .map_err(|err| SaveLoadError::Corrupted(format!("AITQ v4 payload decode: {err}")))?;
        AIPlayerQueuePersistPayload {
            players: old
                .players
                .into_iter()
                .map(AIPlayerQueuePersist::from)
                .collect(),
        }
    } else {
        bincode_legacy::deserialize(encoded)
            .map_err(|err| SaveLoadError::Corrupted(format!("AITQ payload decode: {err}")))?
    };
    let mut initialized = std::collections::HashSet::new();
    if initialized_on_map.is_some_and(|players| {
        players.into_iter().any(|id| {
            !payload.players.iter().any(|entry| entry.player_id == id)
                || !game_logic.ai_manager.ai_players.contains_key(&id)
                || !initialized.insert(id)
        })
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid AITQ map initialization owners".into(),
        ));
    }
    if version == AITQ_VERSION {
        for (&id, ai) in &mut game_logic.ai_manager.ai_players {
            ai.restore_map_initialization(initialized.contains(&id));
        }
    }

    // Older versions have no continuation evidence for this cache. Clear it
    // only after every supplied owner row has been decoded and validated.
    for ai in game_logic.ai_manager.ai_players.values_mut() {
        ai.production_condition_states.clear();
    }
    game_logic.clear_ai_player_queue_persist();
    game_logic.apply_ai_player_queue_persist(payload.players);
    if let Some(buildings) = buildings {
        for (id, pads) in buildings {
            if let Some(ai) = game_logic.ai_manager.ai_players.get_mut(&id) {
                // Player::xfer replaces the ordered list. An ordinary
                // missing object still needs its first base-building visit.
                ai.building_queue = pads;
                ai.ordinary_timing = ordinary_timing.remove(&id);
            }
        }
    }
    if let Some(conditions) = conditions {
        for (id, state) in conditions {
            if let Some(ai) = game_logic.ai_manager.ai_players.get_mut(&id) {
                ai.production_condition_states = state;
            }
        }
    }
    Ok(())
}

fn capture(game_logic: &GameLogic) -> AIPlayerQueuePersistPayload {
    AIPlayerQueuePersistPayload {
        players: game_logic.capture_ai_player_queue_persist(),
    }
}

fn find_aitq_suffix(bytes: &[u8]) -> SaveLoadResult<Option<Vec<u8>>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    if let Some(footer_frame) = footers.get(FRAME_MAGIC) {
        let payload = footer_frame.payload;
        if payload.len() < 12 || !payload.starts_with(AITQ_MAGIC) {
            return Err(SaveLoadError::Corrupted("invalid AI queue frame".into()));
        }
        let length = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;
        if length.checked_add(12) != Some(payload.len()) {
            return Err(SaveLoadError::Corrupted(
                "invalid AI queue frame length".into(),
            ));
        }
        return Ok(Some(payload[4..].to_vec()));
    }
    // Detached and historical continuations can also use the ordinary
    // tagged record sequence without an AIQF footer.
    let records = super::lifecycle_records::LifecycleRecords::parse(
        &bytes[..footers.region_start()],
    )?;
    Ok(records.get(AITQ_MAGIC).map(|record| {
        let mut body = record.version().to_le_bytes().to_vec();
        body.extend_from_slice(&(record.payload().len() as u32).to_le_bytes());
        body.extend_from_slice(record.payload());
        body
    }))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take_u32(rest: &mut &[u8]) -> SaveLoadResult<u32> {
    if rest.len() < 4 {
        return Err(SaveLoadError::Corrupted("AITQ u32 truncated".to_string()));
    }
    let (head, tail) = rest.split_at(4);
    *rest = tail;
    Ok(u32::from_le_bytes([head[0], head[1], head[2], head[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_legacy_version_reencodes_exactly_and_rejects_trailing_bytes() {
        let payloads = [
            (
                AITQ_VERSION_V1,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV1::default()).unwrap(),
            ),
            (
                AITQ_VERSION_V2,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV2::default()).unwrap(),
            ),
            (
                AITQ_VERSION_V3,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV3::default()).unwrap(),
            ),
            (
                AITQ_VERSION_V4,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV4::default()).unwrap(),
            ),
            (
                AITQ_VERSION_V5,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayload::default()).unwrap(),
            ),
            (
                AITQ_VERSION_V6,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV6 {
                    queues: AIPlayerQueuePersistPayload::default(),
                    buildings: Vec::new(),
                })
                .unwrap(),
            ),
            (
                AITQ_VERSION_V7,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV7 {
                    queues: AIPlayerQueuePersistPayload::default(),
                    buildings: Vec::new(),
                    production_conditions: Vec::new(),
                })
                .unwrap(),
            ),
            (
                AITQ_VERSION_V8,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV8 {
                    shared: AIPlayerQueuePersistPayloadV7 {
                        queues: AIPlayerQueuePersistPayload::default(),
                        buildings: Vec::new(),
                        production_conditions: Vec::new(),
                    },
                    ordinary: Vec::new(),
                })
                .unwrap(),
            ),
            (
                AITQ_VERSION,
                bincode_legacy::serialize(&AIPlayerQueuePersistPayloadV9 {
                    queues: AIPlayerQueuePersistPayloadV8 {
                        shared: AIPlayerQueuePersistPayloadV7 {
                            queues: AIPlayerQueuePersistPayload::default(),
                            buildings: Vec::new(),
                            production_conditions: Vec::new(),
                        },
                        ordinary: Vec::new(),
                    },
                    initialized_on_map: Vec::new(),
                })
                .unwrap(),
            ),
        ];
        for (version, encoded) in payloads {
            let typed = decode_legacy_payload(version, &encoded).expect("decode exact");
            assert_eq!(encode_legacy_payload(&typed).unwrap(), encoded);
            let mut trailing = encode_legacy_payload(&typed).unwrap();
            trailing.push(0);
            let error = decode_legacy_payload(version, &trailing).unwrap_err();
            assert!(error.to_string().contains("trailing payload bytes"));
        }
    }
    use crate::ai::AIDifficulty;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use crate::save_load::snapshot::SnapshotBuilder;
    use glam::Vec3;

    fn china_ai_logic() -> GameLogic {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "ChinaTankBattleMaster".into(),
            ThingTemplate::new("ChinaTankBattleMaster"),
        );
        logic
            .templates
            .insert("ChinaDozer".into(), ThingTemplate::new("ChinaDozer"));
        logic.templates.insert(
            "ChinaSupplyWarehouse".into(),
            ThingTemplate::new("ChinaSupplyWarehouse"),
        );
        logic.add_player(Player::new(1, Team::China, "China AI", false));
        logic.add_ai_opponent(1, Team::China, AIDifficulty::Hard);
        logic
    }

    /// A resumed ordinary campaign map admits an ordinary controller, not an
    /// AISkirmishPlayer. Keep the same template/prototype seeding as the
    /// skirmish fixture without marking the receiving Player as skirmish AI.
    fn china_ordinary_receiving_logic() -> GameLogic {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "ChinaTankBattleMaster".into(),
            ThingTemplate::new("ChinaTankBattleMaster"),
        );
        logic
            .templates
            .insert("ChinaDozer".into(), ThingTemplate::new("ChinaDozer"));
        logic.templates.insert(
            "ChinaSupplyWarehouse".into(),
            ThingTemplate::new("ChinaSupplyWarehouse"),
        );
        let mut player = Player::new(1, Team::China, "China AI", false);
        player.can_build_base = false;
        player.can_build_units = false;
        logic.add_player(player);
        logic.admit_direct_map_ai_controllers(Some(generals_game_domain::AIDifficulty::Hard));
        logic
    }

    #[test]
    fn encoded_snapshot_restores_ordinary_ai_paused_timers_and_ordered_build_list() {
        let mut source = GameLogic::new();
        let mut player = Player::new(1, Team::China, "Campaign builder", false);
        player.can_build_base = false;
        player.can_build_units = false;
        source.add_player(player);
        let civilian = || {
            let mut player =
                Player::new(2, Team::Neutral, "Civilian", false).with_script_identity("PlyrCivilian");
            player.map_side.role = crate::game_logic::PlayerSideRole::Participant;
            player
        };
        source.add_player(civilian());
        source.admit_direct_map_ai_controllers(Some(generals_game_domain::AIDifficulty::Hard));

        let timing = OrdinaryAiTiming {
            ready_to_build_team: true,
            ready_to_build_structure: false,
            team_timer: -3,
            structure_timer: 37,
            build_delay: 19,
            team_delay: 21,
            team_seconds: 11,
            frame_last_building_built: 219,
            bridge_timer: 1401,
        };
        let mut gatherers = [None; generals_sim::build_list::BuildListInfo::MAX_RESOURCE_GATHERERS];
        gatherers[1] = Some(ObjectId(74));
        gatherers[8] = Some(ObjectId(3));
        let former = OrdinaryBuildListFields {
            rally_point_offset: [9.0, -7.5],
            angle: 0.375,
            initially_built: true,
            whiner: true,
            repairable: false,
            object_timestamp: 0xf123_4567,
            under_construction: false,
            resource_gatherers: gatherers,
        };
        let next = OrdinaryBuildListFields {
            rally_point_offset: [-11.0, 6.0],
            angle: -0.625,
            initially_built: false,
            object_timestamp: 0,
            under_construction: true,
            ..former.clone()
        };
        let missing = ObjectId(600);
        let mut first = crate::ai::AIBuildingInfo::new(
            "ChinaSupplyCenter".into(),
            Vec3::new(9.0, 0.0, -5.0),
            4,
        );
        first.object_id = Some(missing);
        first.is_built = true;
        first.rebuild_count = 2;
        first.supply_building = true;
        first.current_gatherers = -1;
        first.desired_gatherers = 8;
        first.ordinary = Some(Box::new(former.clone()));
        let mut second = crate::ai::AIBuildingInfo::new(
            "ChinaSupplyCenter".into(),
            Vec3::new(-3.0, 0.0, 1.0),
            2,
        );
        second.is_priority = true;
        second.automatic_build = false;
        second.ordinary = Some(Box::new(next.clone()));
        let ai = source.ai_manager.ai_players.get_mut(&1).unwrap();
        ai.is_active = false;
        ai.ordinary_timing = Some(timing);
        ai.building_queue = vec![first, second];
        let empty = source.ai_manager.ai_players.get_mut(&2).unwrap();
        empty.is_active = false;
        empty.ordinary_timing = Some(OrdinaryAiTiming {
            structure_timer: 7,
            ..timing
        });
        empty.building_queue.clear();

        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let bytes = bincode_legacy::serialize(&saved).unwrap();
        let decoded = bincode_legacy::deserialize(&bytes).unwrap();
        let mut receiving = china_ordinary_receiving_logic();
        // As with a real resumed map, the receiving TeamFactory already has
        // each authored default prototype before the save applies the roster.
        receiving.add_player(civilian());
        let mut peer = china_ai_logic();
        let peer_ai = peer.ai_manager.ai_players.get_mut(&1).unwrap();
        let peer_timing = OrdinaryAiTiming {
            team_timer: 76,
            ..timing
        };
        peer_ai.ordinary_timing = Some(peer_timing);
        let peer_layout_len = peer_ai.building_queue.len();
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();

        let player = receiving.get_player(1).unwrap();
        assert!(!player.can_build_base && !player.can_build_units);
        let ai = &receiving.ai_manager.ai_players[&1];
        assert!(!ai.is_active);
        assert_eq!(ai.ordinary_timing, Some(timing));
        let [first, second] = ai.building_queue.as_slice() else {
            panic!("receiving list must match the two saved rows");
        };
        assert_eq!(first.template_name, second.template_name);
        assert_eq!(first.position, Vec3::new(9.0, 0.0, -5.0));
        assert_eq!(second.position, Vec3::new(-3.0, 0.0, 1.0));
        assert_eq!(first.object_id, Some(missing));
        assert!(first.is_built);
        assert_eq!(first.max_rebuilds - first.rebuild_count, 2);
        assert_eq!((first.current_gatherers, first.desired_gatherers), (-1, 8));
        assert!(second.is_priority && !second.automatic_build);
        assert_eq!(first.ordinary.as_deref(), Some(&former));
        assert_eq!(second.ordinary.as_deref(), Some(&next));
        assert!(
            receiving.ai_manager.ai_players[&2]
                .building_queue
                .is_empty()
        );
        assert_eq!(
            receiving.ai_manager.ai_players[&2]
                .ordinary_timing
                .unwrap()
                .structure_timer,
            7
        );
        let peer_ai = &peer.ai_manager.ai_players[&1];
        assert_eq!(peer_ai.ordinary_timing, Some(peer_timing));
        assert_eq!(peer_ai.building_queue.len(), peer_layout_len);
    }

    #[test]
    fn framed_queue_restores_authored_pad_callback_and_supply_continuation() {
        let mut source = china_ai_logic();
        let ai = source.ai_manager.ai_players.get_mut(&1).unwrap();
        ai.building_queue.clear();
        let mut pad =
            crate::ai::AIBuildingInfo::new("ChinaSupplyCenter".into(), Vec3::new(1.0, 0.0, 3.0), 4);
        pad.completion = Some(crate::ai::AuthoredStructureCompletion {
            name: "AuthoredAITQDepot".into(),
            script: "AttachedAITQSupply".into(),
            health_percent: 65,
            unsellable: true,
        });
        pad.supply_building = true;
        pad.current_gatherers = -1;
        pad.desired_gatherers = 8;
        ai.building_queue.push(pad);
        ai.restore_map_initialization(true);
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        let mut target = china_ai_logic();
        apply_from_lifecycle_tail(&bytes, &mut target).unwrap();
        assert!(target.ai_manager.ai_players[&1].initialized_on_map());
        let pad = &target.ai_manager.ai_players[&1].building_queue[0];
        assert_eq!(pad.template_name, "ChinaSupplyCenter");
        assert_eq!(pad.position, Vec3::new(1.0, 0.0, 3.0));
        assert_eq!(
            pad.completion,
            source.ai_manager.ai_players[&1].building_queue[0].completion
        );
        assert!(pad.supply_building);
        assert_eq!((pad.current_gatherers, pad.desired_gatherers), (-1, 8));
    }

    #[test]
    fn framed_queue_ignores_payload_markers_and_rejects_bad_lengths_transactionally() {
        let source = china_ai_logic();
        let mut bytes = b"earlierAITQname".to_vec();
        append_to_lifecycle_tail(&mut bytes, &source);
        let frame_end = bytes.len();
        super::super::construction_completion_persist::append_to_lifecycle_tail(
            &mut bytes, &source,
        );
        let mut target = china_ai_logic();
        apply_from_lifecycle_tail(&bytes, &mut target).unwrap();
        target
            .ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .next_building_time = 987.0;
        let before = bincode_legacy::serialize(&capture(&target)).unwrap();
        bytes[frame_end - 8..frame_end - 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(apply_from_lifecycle_tail(&bytes, &mut target).is_err());
        assert_eq!(
            before,
            bincode_legacy::serialize(&capture(&target)).unwrap()
        );
    }

    #[test]
    fn v7_restores_owned_condition_delay_and_v6_clears_unproven_cache() {
        let mut source = china_ai_logic();
        let mut script = generals_sim::scripting::program::Script::new();
        script.frame_to_evaluate_at = 600;
        script.delay_evaluation_seconds = 2;
        source
            .ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .production_condition_states
            .insert(
                "CachedTeam".into(),
                crate::ai::OwnedProductionConditionState {
                    condition_name: "AITQCondition".into(),
                    always_false: false,
                    script: Some(script),
                },
            );
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        let mut target = china_ai_logic();
        apply_from_lifecycle_tail(&bytes, &mut target).unwrap();
        let state = &target.ai_manager.ai_players[&1].production_condition_states["CachedTeam"];
        assert_eq!(state.condition_name, "AITQCondition");
        assert_eq!(state.script.as_ref().unwrap().frame_to_evaluate_at, 600);
        assert_eq!(state.script.as_ref().unwrap().delay_evaluation_seconds, 2);
        let v6 = AIPlayerQueuePersistPayloadV6 {
            queues: capture(&source),
            buildings: vec![(1, source.ai_manager.ai_players[&1].building_queue.clone())],
        };
        let encoded = bincode_legacy::serialize(&v6).unwrap();
        let mut old = AITQ_MAGIC.to_vec();
        append_u32(&mut old, AITQ_VERSION_V6);
        append_u32(&mut old, encoded.len() as u32);
        old.extend_from_slice(&encoded);
        apply_from_lifecycle_tail(&old, &mut target).unwrap();
        assert!(
            target.ai_manager.ai_players[&1]
                .production_condition_states
                .is_empty()
        );
    }

    #[test]
    fn invalid_v7_condition_owners_leave_the_live_cache_and_queues_unchanged() {
        let source = china_ai_logic();
        for rows in [
            Vec::new(),
            vec![(1, Default::default()), (1, Default::default())],
        ] {
            let payload = AIPlayerQueuePersistPayloadV7 {
                queues: capture(&source),
                buildings: vec![(1, source.ai_manager.ai_players[&1].building_queue.clone())],
                production_conditions: rows,
            };
            let encoded = bincode_legacy::serialize(&payload).unwrap();
            let mut bytes = AITQ_MAGIC.to_vec();
            append_u32(&mut bytes, AITQ_VERSION_V7);
            append_u32(&mut bytes, encoded.len() as u32);
            bytes.extend_from_slice(&encoded);
            let mut target = china_ai_logic();
            target
                .ai_manager
                .ai_players
                .get_mut(&1)
                .unwrap()
                .production_condition_states
                .insert(
                    "Retained".into(),
                    crate::ai::OwnedProductionConditionState {
                        condition_name: "Before".into(),
                        always_false: true,
                        script: None,
                    },
                );
            let before = bincode_legacy::serialize(&capture(&target)).unwrap();
            let cache = bincode_legacy::serialize(
                &target.ai_manager.ai_players[&1].production_condition_states,
            )
            .unwrap();
            assert!(apply_from_lifecycle_tail(&bytes, &mut target).is_err());
            assert_eq!(
                before,
                bincode_legacy::serialize(&capture(&target)).unwrap()
            );
            assert_eq!(
                cache,
                bincode_legacy::serialize(
                    &target.ai_manager.ai_players[&1].production_condition_states
                )
                .unwrap()
            );
        }
    }

    #[test]
    fn v6_incomplete_or_duplicate_owner_rows_do_not_mutate_live_state() {
        let source = china_ai_logic();
        for duplicate in [false, true] {
            let mut queues = capture(&source);
            if duplicate {
                queues.players.push(queues.players[0].clone());
            }
            let payload = AIPlayerQueuePersistPayloadV6 {
                queues,
                buildings: if duplicate {
                    vec![(1, source.ai_manager.ai_players[&1].building_queue.clone())]
                } else {
                    Vec::new()
                },
            };
            let encoded = bincode_legacy::serialize(&payload).unwrap();
            let mut bytes = AITQ_MAGIC.to_vec();
            append_u32(&mut bytes, AITQ_VERSION_V6);
            append_u32(&mut bytes, encoded.len() as u32);
            bytes.extend_from_slice(&encoded);
            let mut target = china_ai_logic();
            target
                .ai_manager
                .ai_players
                .get_mut(&1)
                .unwrap()
                .next_building_time = 987.0;
            let before = bincode_legacy::serialize(&capture(&target)).unwrap();
            let pads = bincode_legacy::serialize(&target.ai_manager.ai_players[&1].building_queue)
                .unwrap();
            assert!(apply_from_lifecycle_tail(&bytes, &mut target).is_err());
            assert_eq!(
                before,
                bincode_legacy::serialize(&capture(&target)).unwrap()
            );
            assert_eq!(
                pads,
                bincode_legacy::serialize(&target.ai_manager.ai_players[&1].building_queue)
                    .unwrap()
            );
        }
    }

    #[test]
    fn v5_queue_encoding_remains_decodable_without_inventing_metadata() {
        let source = china_ai_logic();
        let mut bytes = AITQ_MAGIC.to_vec();
        append_u32(&mut bytes, AITQ_VERSION_V5);
        let payload = bincode_legacy::serialize(&capture(&source)).unwrap();
        append_u32(&mut bytes, payload.len() as u32);
        bytes.extend_from_slice(&payload);
        let mut target = china_ai_logic();
        apply_from_lifecycle_tail(&bytes, &mut target).unwrap();
        assert_eq!(
            target.ai_manager.ai_players[&1].next_building_time,
            source.ai_manager.ai_players[&1].next_building_time
        );
        assert!(
            target.ai_manager.ai_players[&1]
                .building_queue
                .iter()
                .all(|pad| pad.completion.is_none())
        );
    }

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(find_aitq_suffix(&[]).unwrap().is_none());
    }

    #[test]
    fn snapshot_round_trips_team_build_queue_and_timers() {
        let mut source = china_ai_logic();
        let factory = source
            .create_object(
                "ChinaTankBattleMaster",
                Team::China,
                Vec3::new(40.0, 0.0, 10.0),
            )
            .expect("factory");
        let dozer = source
            .create_object("ChinaDozer", Team::China, Vec3::new(8.0, 0.0, 8.0))
            .expect("dozer");
        let warehouse = source
            .create_object(
                "ChinaSupplyWarehouse",
                Team::China,
                Vec3::new(80.0, 0.0, 20.0),
            )
            .expect("warehouse");
        source.apply_ai_player_queue_persist(vec![AIPlayerQueuePersist {
            player_id: 1,
            team_queue: vec![AITeamQueuePersist {
                name: "China_TankSquad".into(),
                team_id: Some(7),
                work_orders: vec![AIWorkOrderPersist {
                    template_name: "ChinaTankBattleMaster".into(),
                    factory_id: Some(factory.0),
                    queued_count: 1,
                    num_completed: 1,
                    num_required: 3,
                    is_required: true,
                    priority: 50,
                    observed_unit_ids: Vec::new(),
                    is_resource_gatherer: false,
                    supply_center_id: None,
                }],
                priority_build: true,
                frame_started: 120,
                completed: false,
                execute_actions: true,
                sent_to_start_location: true,
                activated: false,
                reinforcement: false,
                reinforcement_id: None,
            }],
            team_ready_queue: vec![AITeamQueuePersist {
                name: "China_ReadyDozer".into(),
                team_id: Some(8),
                work_orders: vec![AIWorkOrderPersist {
                    template_name: "ChinaDozer".into(),
                    factory_id: None,
                    queued_count: 0,
                    num_completed: 1,
                    num_required: 1,
                    is_required: true,
                    priority: 10,
                    observed_unit_ids: Vec::new(),
                    is_resource_gatherer: false,
                    supply_center_id: None,
                }],
                priority_build: false,
                frame_started: 30,
                completed: true,
                execute_actions: false,
                sent_to_start_location: true,
                activated: true,
                reinforcement: false,
                reinforcement_id: None,
            }],
            next_building_time: 8.5,
            next_team_queue_time: 3.0,
            next_team_time: 11.0,
            team_seconds: 10.0,
            cur_front_base_defense: 3,
            cur_flank_base_defense: 2,
            cur_front_left_defense_angle: 0.5,
            cur_front_right_defense_angle: -0.25,
            cur_left_flank_left_defense_angle: 1.1,
            cur_left_flank_right_defense_angle: -1.2,
            cur_right_flank_left_defense_angle: 0.75,
            cur_right_flank_right_defense_angle: -0.8,
            last_update_time: 40.0,
            current_warehouse_id: Some(warehouse.0),
            repair_dozer: Some(dozer.0),
            repair_dozer_origin: [1.0, 0.0, 2.0],
            structures_to_repair: vec![factory.0],
            dozer_queued_for_repair: true,
            dozer_is_repairing: true,
            last_bridge_repair_time: 22.0,
            skillset_selector: 2,
            building_rebuild_counts: vec![2, 1, 0],
            building_destroyed_at_times: vec![Some(12.5), None, Some(3.0)],
            building_object_ids: vec![Some(factory.0), None, Some(dozer.0)],
            building_is_built: vec![true, false, false],
            building_is_priority: vec![false, true, false],
        }]);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot
                .lifecycle_footers
                .ai_player_queue
                .as_ref()
                .is_some_and(|footer| encode_legacy_payload(&footer.aitq)
                    .is_ok_and(|payload| !payload.is_empty())),
            "typed AITQ continuation must be captured when AI queues are live"
        );
        assert!(
            find_aitq_suffix(&snapshot.lifecycle_tail)
                .unwrap()
                .is_none(),
            "schema-62 lifecycle tail must not contain a legacy AIQF/AITQ record"
        );

        let mut restored = china_ai_logic();
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let persisted = restored.capture_ai_player_queue_persist();
        let row = persisted
            .iter()
            .find(|row| row.player_id == 1)
            .expect("persisted row");
        assert_eq!(row.team_queue.len(), 1);
        assert_eq!(row.team_queue[0].name, "China_TankSquad");
        assert_eq!(row.team_queue[0].team_id, Some(7));
        assert!(row.team_queue[0].priority_build);
        assert_eq!(row.team_queue[0].work_orders.len(), 1);
        assert_eq!(row.team_queue[0].work_orders[0].num_completed, 1);
        assert_eq!(row.team_queue[0].work_orders[0].num_required, 3);
        assert_eq!(row.team_queue[0].work_orders[0].factory_id, Some(factory.0));
        assert_eq!(row.team_ready_queue.len(), 1);
        assert_eq!(row.team_ready_queue[0].name, "China_ReadyDozer");
        assert!(row.team_ready_queue[0].completed);
        assert!((row.next_building_time - 8.5).abs() < 1e-4);
        assert!((row.next_team_queue_time - 3.0).abs() < 1e-4);
        assert_eq!(row.cur_front_base_defense, 3);
        assert_eq!(row.cur_flank_base_defense, 2);
        assert!((row.cur_front_left_defense_angle - 0.5).abs() < 1e-4);
        assert!((row.cur_front_right_defense_angle + 0.25).abs() < 1e-4);
        assert!((row.cur_left_flank_left_defense_angle - 1.1).abs() < 1e-4);
        assert!((row.cur_left_flank_right_defense_angle + 1.2).abs() < 1e-4);
        assert!((row.cur_right_flank_left_defense_angle - 0.75).abs() < 1e-4);
        assert!((row.cur_right_flank_right_defense_angle + 0.8).abs() < 1e-4);
        assert!((row.next_team_time - 11.0).abs() < 1e-4);
        assert!((row.team_seconds - 10.0).abs() < 1e-4);
        assert_eq!(row.repair_dozer, Some(dozer.0));
        assert_eq!(row.current_warehouse_id, Some(warehouse.0));
        assert_eq!(row.structures_to_repair, vec![factory.0]);
        assert!(row.dozer_queued_for_repair);
        assert!(row.dozer_is_repairing);
        assert!((row.last_bridge_repair_time - 22.0).abs() < 1e-4);
        assert_eq!(row.skillset_selector, 2);
        assert!(row.building_rebuild_counts.len() >= 3);
        assert_eq!(&row.building_rebuild_counts[..3], &[2, 1, 0]);
        assert!(row.building_destroyed_at_times.len() >= 3);
        assert_eq!(
            &row.building_destroyed_at_times[..3],
            &[Some(12.5), None, Some(3.0)]
        );
        assert!(row.building_object_ids.len() >= 3);
        assert_eq!(
            &row.building_object_ids[..3],
            &[Some(factory.0), None, Some(dozer.0)]
        );
        assert!(row.building_is_built.len() >= 3);
        assert_eq!(&row.building_is_built[..3], &[true, false, false]);
        assert!(row.building_is_priority.len() >= 3);
        assert_eq!(&row.building_is_priority[..3], &[false, true, false]);
    }

    #[test]
    fn v1_suffix_loads_queues_and_leaves_defense_fan_at_zero() {
        let mut logic = china_ai_logic();
        let v1 = AIPlayerQueuePersistPayloadV1 {
            players: vec![AIPlayerQueuePersistV1 {
                player_id: 1,
                team_queue: vec![AITeamQueuePersist {
                    name: "LegacyTeam".into(),
                    team_id: Some(4),
                    work_orders: Vec::new(),
                    priority_build: false,
                    frame_started: 0,
                    completed: false,
                    execute_actions: false,
                    sent_to_start_location: false,
                    activated: false,
                    reinforcement: false,
                    reinforcement_id: None,
                }],
                team_ready_queue: Vec::new(),
                next_building_time: 4.0,
                next_team_queue_time: 1.0,
                next_team_time: 2.0,
                team_seconds: 10.0,
                last_update_time: 0.0,
                current_warehouse_id: None,
                repair_dozer: None,
                repair_dozer_origin: [0.0, 0.0, 0.0],
                structures_to_repair: Vec::new(),
                dozer_queued_for_repair: false,
                dozer_is_repairing: false,
                last_bridge_repair_time: -1.0,
                skillset_selector: 0,
            }],
        };
        let encoded = bincode_legacy::serialize(&v1).expect("encode v1");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(AITQ_MAGIC);
        append_u32(&mut bytes, AITQ_VERSION_V1);
        append_u32(&mut bytes, encoded.len() as u32);
        bytes.extend_from_slice(&encoded);
        apply_from_lifecycle_tail(&bytes, &mut logic).expect("apply v1");
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert_eq!(row.team_queue[0].name, "LegacyTeam");
        assert!((row.next_building_time - 4.0).abs() < 1e-4);
        assert_eq!(row.cur_front_base_defense, 0);
        assert_eq!(row.cur_flank_base_defense, 0);
    }

    #[test]
    fn snapshot_round_trips_spent_rebuild_counts() {
        let mut source = china_ai_logic();
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_rebuild_counts.len() >= 2,
                "layout pads exist to spend rebuilds"
            );
            row.building_rebuild_counts[0] = 3;
            row.building_rebuild_counts[1] = 1;
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_rebuild_counts[0], 3);
        assert_eq!(row.building_rebuild_counts[1], 1);
        assert!(
            row.building_rebuild_counts
                .iter()
                .skip(2)
                .all(|count| *count == 0),
            "unspent pads stay at INI remaining"
        );
    }

    #[test]
    fn snapshot_round_trips_rebuild_delay_timestamps() {
        let mut source = china_ai_logic();
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_destroyed_at_times.len() >= 2,
                "layout pads exist to stamp rebuild delay"
            );
            row.building_destroyed_at_times[0] = Some(18.0);
            row.building_destroyed_at_times[1] = Some(4.5);
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_destroyed_at_times[0], Some(18.0));
        assert_eq!(row.building_destroyed_at_times[1], Some(4.5));
        assert!(
            row.building_destroyed_at_times
                .iter()
                .skip(2)
                .all(|stamp| stamp.is_none()),
            "unstamped pads stay without a rebuild-delay clock"
        );
    }

    #[test]
    fn v2_suffix_loads_queues_and_leaves_rebuild_counts_empty() {
        let mut logic = china_ai_logic();
        let v2 = AIPlayerQueuePersistPayloadV2 {
            players: vec![AIPlayerQueuePersistV2 {
                player_id: 1,
                team_queue: vec![AITeamQueuePersist {
                    name: "LegacyV2".into(),
                    team_id: Some(5),
                    work_orders: Vec::new(),
                    priority_build: false,
                    frame_started: 0,
                    completed: false,
                    execute_actions: false,
                    sent_to_start_location: false,
                    activated: false,
                    reinforcement: false,
                    reinforcement_id: None,
                }],
                team_ready_queue: Vec::new(),
                next_building_time: 4.0,
                next_team_queue_time: 1.0,
                next_team_time: 2.0,
                team_seconds: 10.0,
                last_update_time: 0.0,
                current_warehouse_id: None,
                repair_dozer: None,
                repair_dozer_origin: [0.0, 0.0, 0.0],
                structures_to_repair: Vec::new(),
                dozer_queued_for_repair: false,
                dozer_is_repairing: false,
                last_bridge_repair_time: -1.0,
                skillset_selector: 0,
                cur_front_base_defense: 1,
                cur_flank_base_defense: 0,
                cur_front_left_defense_angle: 0.0,
                cur_front_right_defense_angle: 0.0,
                cur_left_flank_left_defense_angle: 0.0,
                cur_left_flank_right_defense_angle: 0.0,
                cur_right_flank_left_defense_angle: 0.0,
                cur_right_flank_right_defense_angle: 0.0,
            }],
        };
        let encoded = bincode_legacy::serialize(&v2).expect("encode v2");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(AITQ_MAGIC);
        append_u32(&mut bytes, AITQ_VERSION_V2);
        append_u32(&mut bytes, encoded.len() as u32);
        bytes.extend_from_slice(&encoded);
        apply_from_lifecycle_tail(&bytes, &mut logic).expect("apply v2");
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert_eq!(row.team_queue[0].name, "LegacyV2");
        assert_eq!(row.cur_front_base_defense, 1);
        assert!(
            row.building_rebuild_counts.iter().all(|count| *count == 0),
            "v2 saves have no remaining-rebuild table"
        );
        assert!(
            row.building_destroyed_at_times
                .iter()
                .all(|stamp| stamp.is_none()),
            "v2 saves have no rebuild-delay clock table"
        );
        assert!(
            row.building_object_ids.iter().all(|id| id.is_none()),
            "v2 saves have no pad object-id table"
        );
    }

    #[test]
    fn v3_suffix_loads_rebuild_counts_and_leaves_timestamps_empty() {
        let mut logic = china_ai_logic();
        let v3 = AIPlayerQueuePersistPayloadV3 {
            players: vec![AIPlayerQueuePersistV3 {
                player_id: 1,
                team_queue: vec![AITeamQueuePersist {
                    name: "LegacyV3".into(),
                    team_id: Some(6),
                    work_orders: Vec::new(),
                    priority_build: false,
                    frame_started: 0,
                    completed: false,
                    execute_actions: false,
                    sent_to_start_location: false,
                    activated: false,
                    reinforcement: false,
                    reinforcement_id: None,
                }],
                team_ready_queue: Vec::new(),
                next_building_time: 4.0,
                next_team_queue_time: 1.0,
                next_team_time: 2.0,
                team_seconds: 10.0,
                last_update_time: 0.0,
                current_warehouse_id: None,
                repair_dozer: None,
                repair_dozer_origin: [0.0, 0.0, 0.0],
                structures_to_repair: Vec::new(),
                dozer_queued_for_repair: false,
                dozer_is_repairing: false,
                last_bridge_repair_time: -1.0,
                skillset_selector: 0,
                cur_front_base_defense: 1,
                cur_flank_base_defense: 0,
                cur_front_left_defense_angle: 0.0,
                cur_front_right_defense_angle: 0.0,
                cur_left_flank_left_defense_angle: 0.0,
                cur_left_flank_right_defense_angle: 0.0,
                cur_right_flank_left_defense_angle: 0.0,
                cur_right_flank_right_defense_angle: 0.0,
                building_rebuild_counts: vec![2, 1],
            }],
        };
        let encoded = bincode_legacy::serialize(&v3).expect("encode v3");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(AITQ_MAGIC);
        append_u32(&mut bytes, AITQ_VERSION_V3);
        append_u32(&mut bytes, encoded.len() as u32);
        bytes.extend_from_slice(&encoded);
        apply_from_lifecycle_tail(&bytes, &mut logic).expect("apply v3");
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert_eq!(row.team_queue[0].name, "LegacyV3");
        assert_eq!(&row.building_rebuild_counts[..2], &[2, 1]);
        assert!(
            row.building_destroyed_at_times
                .iter()
                .all(|stamp| stamp.is_none()),
            "v3 saves have no rebuild-delay clock table"
        );
        assert!(
            row.building_object_ids.iter().all(|id| id.is_none()),
            "v3 saves have no pad object-id table"
        );
    }

    #[test]
    fn snapshot_round_trips_build_list_object_binding() {
        let mut source = china_ai_logic();
        source.templates.insert(
            "ChinaPowerPlant".into(),
            ThingTemplate::new("ChinaPowerPlant"),
        );
        let plant = source
            .create_object("ChinaPowerPlant", Team::China, Vec3::new(-50.0, 0.0, 0.0))
            .expect("power plant");
        if let Some(object) = source.host_object_mut(plant) {
            object.status.under_construction = true;
        }
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_object_ids.len() >= 3,
                "layout pads exist to bind"
            );
            // China layout: [CC, Supply, Power, Barracks, Factory, Propaganda, Airfield]
            row.building_object_ids[2] = Some(plant.0);
            row.building_is_built[2] = false;
            row.building_is_priority[1] = true;
            row.building_is_built[0] = true;
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_object_ids[2], Some(plant.0));
        assert!(!row.building_is_built[2]);
        assert!(row.building_is_priority[1]);
        assert!(row.building_is_built[0]);
        assert!(
            restored
                .host_object(plant)
                .is_some_and(|object| object.status.under_construction),
            "scaffold status must survive so resume_interrupted_construction can find it"
        );
    }

    #[test]
    fn v4_suffix_loads_timestamps_and_leaves_bindings_empty() {
        let mut logic = china_ai_logic();
        let v4 = AIPlayerQueuePersistPayloadV4 {
            players: vec![AIPlayerQueuePersistV4 {
                player_id: 1,
                team_queue: vec![AITeamQueuePersist {
                    name: "LegacyV4".into(),
                    team_id: Some(7),
                    work_orders: Vec::new(),
                    priority_build: false,
                    frame_started: 0,
                    completed: false,
                    execute_actions: false,
                    sent_to_start_location: false,
                    activated: false,
                    reinforcement: false,
                    reinforcement_id: None,
                }],
                team_ready_queue: Vec::new(),
                next_building_time: 4.0,
                next_team_queue_time: 1.0,
                next_team_time: 2.0,
                team_seconds: 10.0,
                last_update_time: 0.0,
                current_warehouse_id: None,
                repair_dozer: None,
                repair_dozer_origin: [0.0, 0.0, 0.0],
                structures_to_repair: Vec::new(),
                dozer_queued_for_repair: false,
                dozer_is_repairing: false,
                last_bridge_repair_time: -1.0,
                skillset_selector: 0,
                cur_front_base_defense: 1,
                cur_flank_base_defense: 0,
                cur_front_left_defense_angle: 0.0,
                cur_front_right_defense_angle: 0.0,
                cur_left_flank_left_defense_angle: 0.0,
                cur_left_flank_right_defense_angle: 0.0,
                cur_right_flank_left_defense_angle: 0.0,
                cur_right_flank_right_defense_angle: 0.0,
                building_rebuild_counts: vec![2, 1],
                building_destroyed_at_times: vec![Some(9.0), None],
            }],
        };
        let encoded = bincode_legacy::serialize(&v4).expect("encode v4");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(AITQ_MAGIC);
        append_u32(&mut bytes, AITQ_VERSION_V4);
        append_u32(&mut bytes, encoded.len() as u32);
        bytes.extend_from_slice(&encoded);
        apply_from_lifecycle_tail(&bytes, &mut logic).expect("apply v4");
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert_eq!(row.team_queue[0].name, "LegacyV4");
        assert_eq!(&row.building_rebuild_counts[..2], &[2, 1]);
        assert_eq!(row.building_destroyed_at_times[0], Some(9.0));
        assert!(
            row.building_object_ids.iter().all(|id| id.is_none()),
            "v4 saves have no pad object-id table"
        );
        assert!(
            row.building_is_built.iter().all(|built| !*built),
            "v4 saves have no is_built table"
        );
        assert!(
            row.building_is_priority.iter().all(|priority| !*priority),
            "v4 saves have no priority stamp table"
        );
    }

    #[test]
    fn retain_drops_stale_pad_object_ids() {
        let mut logic = china_ai_logic();
        let mut rows = logic.capture_ai_player_queue_persist();
        {
            let row = rows.iter_mut().find(|row| row.player_id == 1).expect("row");
            row.building_object_ids[0] = Some(9999);
            row.building_is_built[0] = true;
        }
        logic.apply_ai_player_queue_persist(rows);
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert!(
            row.building_object_ids[0].is_none(),
            "missing world objects must not stay bound after retain"
        );
        assert!(
            !row.building_is_built[0],
            "stale binding must not keep is_built"
        );
    }
}
