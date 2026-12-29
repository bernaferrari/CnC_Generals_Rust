//! Save AI waypoints, pathing state, and orders.
//!
//! C++ `Team::xfer` (`Team.cpp:2666`) writes `m_commonAttackTarget`.
//! The receiving TeamFactory chunk owns that target per Team instance.
//! C++ `AIUpdateInterface::xfer`
//! (`AIUpdate.cpp:4995-5105`) writes waypoint IDs, the waypoint queue,
//! `m_path`, `m_requestedDestination`, `m_currentVictimID`, path flags,
//! `m_lastCommandSource`, `m_ignoreObstacleID`, `m_finalPosition` /
//! `m_doFinalPosition`, and `m_canPathThroughUnits`.
//! The Object snapshot owns movement path, cursor, and target on a complete
//! world restore. The AI record supplies the remaining order fields.

use generals_sim::object::locomotor::FinalPosition;
use crate::game_logic::pathfinding::PendingHostPath;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct PendingPathPersist {
    start: [f32; 3],
    destination: [f32; 3],
    waypoints: Vec<[f32; 3]>,
    aircraft: bool,
    surfaces: u32,
    is_crusher: bool,
    ignore_obstacle: u32,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectAiOrderPersist {
    pub object_id: u32,
    path: Vec<[f32; 3]>,
    /// Cursor ordinal within the remaining path.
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
    /// Absolute logic frame at which the next retry is allowed.
    queue_for_path_frame: u32,
    pub group_speed_factor: f32,
    pending_path: Option<PendingPathPersist>,
    /// C++ `AIUpdateInterface::m_attitude` (Sleep=-2 … Aggressive=2).
    ai_attitude: i8,
    /// C++ `AIUpdateInterface::m_doFinalPosition`.
    do_final_position: bool,
    /// C++ `AIUpdateInterface::m_finalPosition` (host Y-up).
    pub final_position: [f32; 3],
    /// C++ `AIUpdateInterface::m_ignoreObstacleID` (0 = none).
    ignored_obstacle_id: u32,
    /// C++ `AIUpdateInterface::m_pathExtraDistance`, xfer'd right after the obstacle.
    pub path_extra_distance: f32,
    /// C++ `AIUpdateInterface::m_canPathThroughUnits`.
    can_path_through_units: bool,
    /// C++ `AIUpdateInterface::m_lastCommandSource` (CommandSourceType ordinal).
    last_command_source: u32,
    /// Move kept while the unit cannot path yet. Not a locomotor goal.
    pending_move: Option<[f32; 3]>,
    /// C++ `AIUpdateInterface::m_repulsor2` (0 = none).
    safe_path_repulsor2: u32,
    /// C++ `AIUpdateInterface::m_moveOutOfWay1` (0 = none).
    move_away_from: u32,
    /// C++ `m_locomotorGoalType` / `m_locomotorGoalData` angle.
    locomotor_goal_type: u8,
    pub locomotor_goal_angle: f32,
    /// C++ `AIUpdateInterface::m_nextMoodCheckTime`.
    next_mood_check_time: u32,
    /// C++ `AIUpdateInterface::m_crateCreated` (0 = none).
    crate_created: u32,
    /// C++ `AIUpdate::m_desiredSpeed`. `999999` is as fast as possible.
    pub desired_speed: f32,
    /// C++ `AIUpdateInterface::m_moveOutOfWay2` (0 = none).
    move_away_from_2: u32,
    /// Frames left in AI_MOVE_OUT_OF_THE_WAY. 0 means the ids are idle.
    move_away_frames: u32,
    // The sidestep can outlive its route. Without its own destination the
    // expiry tick cannot distinguish a yield from a subsequent player order.
    move_away_destination: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct WaypointIdentityPersist {
    receiver: u32,
    pending: Option<u32>,
    completed: Option<u32>,
    linked: Option<u32>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct PendingFollowPathAppends {
    receiver: u32,
    goals: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct PathGoalCellPersist {
    receiver: u32,
    cell: (i32, i32),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PathGoalLayerPersist {
    pub receiver: u32,
    pub layer: u8,
    pub on_ground: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MovementRuntimePersist {
    pub receiver: u32,
    pub goal_object: Option<u32>,
    pub path_goal_position: Option<[f32; 3]>,
    pub path_timestamp: u32,
    // Guard/panic can override the host's projected template width.
    pub wander_width_override: Option<f32>,
    /// The unit has just gone idle and settles down on its next tick.
    pub settling: bool,
    /// Its next look around is put off by a random delay.
    pub random_first_look: bool,
}

/// World-owned AI orders and pending path requests. Team targets live in TeamFactory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AiTeamRecordSnapshot {
    pub orders: Vec<ObjectAiOrderPersist>,
    pub movement_runtime: Vec<MovementRuntimePersist>,
    waypoints: Vec<WaypointIdentityPersist>,
    pending_appends: Vec<PendingFollowPathAppends>,
    pub pending_order: Vec<u32>,
    pub final_goals: Vec<u32>,
    goal_cells: Vec<PathGoalCellPersist>,
    pub pending_quick_goals: Vec<u32>,
    pub goal_layers: Vec<PathGoalLayerPersist>,
    position_cells: Vec<PathGoalCellPersist>,
    pub(super) cell_claims: super::cell_claims::CellClaims,
    pub(super) parked_hulls: Vec<[glam::Vec2; 3]>,
}

fn finite_arr(value: [f32; 3]) -> bool {
    value.iter().all(|value| value.is_finite())
}

fn finite_opt_arr(value: Option<[f32; 3]>) -> bool {
    value.is_none_or(finite_arr)
}

pub(crate) fn validate_typed_payload(record: &AiTeamRecordSnapshot) -> SaveLoadResult<()> {
    let mut order_receivers = std::collections::HashMap::with_capacity(record.orders.len());
    for order in &record.orders {
        let pending_valid = order.pending_path.as_ref().is_none_or(|pending| {
            finite_arr(pending.start)
                && finite_arr(pending.destination)
                && pending.waypoints.iter().copied().all(finite_arr)
        });
        if order.object_id == 0
            || order_receivers.insert(order.object_id, order).is_some()
            || order.path_cursor_ordinal as usize > order.path.len()
            || !order.path.iter().copied().all(finite_arr)
            || !finite_opt_arr(order.target_position)
            || !finite_opt_arr(order.requested_destination)
            || !order.group_speed_factor.is_finite()
            || !finite_arr(order.final_position)
            || !order.path_extra_distance.is_finite()
            || !finite_opt_arr(order.pending_move)
            || !finite_opt_arr(order.move_away_destination)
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
    for row in &record.movement_runtime {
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
    for row in &record.waypoints {
        let order = order_receivers.get(&row.receiver).copied();
        if row.receiver == 0
            || !seen.insert(row.receiver)
            || row.pending.is_none() && row.completed.is_none() && row.linked.is_none()
            || row.linked.is_some() && row.pending.is_some()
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
    for row in &record.pending_appends {
        let order = order_receivers.get(&row.receiver).copied();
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
    let order = &record.pending_order;
    let expected: std::collections::HashSet<_> = record
        .orders
        .iter()
        .filter(|row| row.pending_path.is_some())
        .map(|row| row.object_id)
        .collect();
    let actual: std::collections::HashSet<_> = order.iter().copied().collect();
    // The queue is bounded by the saved actors, one entry per pending route.
    if actual.len() != order.len() || actual != expected {
        return Err(SaveLoadError::Corrupted(
            "invalid pending path queue order".into(),
        ));
    }
    let final_goals = &record.final_goals;
    let actual: std::collections::HashSet<_> = final_goals.iter().copied().collect();
    if actual.len() != final_goals.len() || actual.iter().any(|id| !order_receivers.contains_key(id)) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI final-goal receivers".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if record.goal_cells.iter().any(|row| {
        row.receiver == 0 || !seen.insert(row.receiver) || row.cell == (-1, -1)
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI path-goal receivers".into(),
        ));
    }
    let ids = &record.pending_quick_goals;
    let mut seen = std::collections::HashSet::new();
    if ids.iter().any(|&id| {
        id == 0
            || !seen.insert(id)
            || !order_receivers.contains_key(&id)
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI quick-path receivers".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if record.goal_layers.iter().any(|row| {
        row.receiver == 0 || !seen.insert(row.receiver) || !(2..=15).contains(&row.layer)
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI path-goal layers".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if record.position_cells.iter().any(|row| {
        row.receiver == 0 || !seen.insert(row.receiver) || row.cell == (-1, -1)
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI path-position receivers".into(),
        ));
    }
    Ok(())
}
fn default_last_command_source() -> u32 {
    crate::game_logic::HUNT_CMD_FROM_AI
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<AiTeamRecordSnapshot>> {
    let orders = capture_orders(game_logic);
    let mut movement_runtime: Vec<_> = game_logic
        .objects
        .registered()
        .map(|(id, object)| MovementRuntimePersist {
            receiver: id.0,
            goal_object: object.movement_goal_object().map(|goal| goal.0),
            path_goal_position: object.motion.navigation.path_goal_position.as_ref().map(vec3_to_arr),
            path_timestamp: object.motion.navigation.path_timestamp,
            wander_width_override: (object.unit_ai_runtime.panic().is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.motion.locomotor.wander_width_factor),
            settling: object.orders.idle_mood_reset_pending,
            random_first_look: object.orders.randomly_offset_mood_check,
        })
        .collect();
    movement_runtime.sort_by_key(|row| row.receiver);
    if movement_runtime.is_empty() {
        return Ok(None);
    }
    let waypoints = game_logic
        .objects
        .registered()
        .filter_map(|(id, object)| {
            let linked = object.unit_ai_runtime.linked_waypoint();
            (object.motion.navigation.pending_waypoint_id.is_some() || object.motion.navigation.completed_waypoint_id.is_some() || linked.is_some())
                .then_some(WaypointIdentityPersist {
                    receiver: id.0,
                    pending: object.motion.navigation.pending_waypoint_id,
                    completed: object.motion.navigation.completed_waypoint_id,
                    linked,
                })
        })
        .collect();
    let pending = game_logic.snapshot_pending_host_paths();
    // The order payload contains only requests with a saved actor order. A
    // stale ID for an already retired object cannot be reconstructed.
    let admitted: std::collections::HashSet<_> = orders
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
    let mut final_goals: Vec<u32> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.motion.navigation.is_final_goal.then_some(id.0))
        .collect();
    final_goals.sort_unstable();
    let mut goal_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.motion.navigation.pathfind_goal_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.motion.navigation.pathfind_goal_cell,
            })
        })
        .collect();
    goal_cells.sort_unstable_by_key(|row| row.receiver);
    let mut pending_quick_goals: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.motion.navigation.pending_quick_path_goal.then_some(id.0))
        .collect();
    pending_quick_goals.sort_unstable();
    let mut goal_layers: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.motion.navigation.pathfind_goal_layer != 1).then_some(PathGoalLayerPersist {
                receiver: id.0,
                layer: object.motion.navigation.pathfind_goal_layer,
                on_ground: object.motion.navigation.pathfind_goal_on_ground,
            })
        })
        .collect();
    goal_layers.sort_unstable_by_key(|row| row.receiver);
    let mut position_cells: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            (object.motion.navigation.pathfind_cur_cell != (-1, -1)).then_some(PathGoalCellPersist {
                receiver: id.0,
                cell: object.motion.navigation.pathfind_cur_cell,
            })
        })
        .collect();
    position_cells.sort_unstable_by_key(|row| row.receiver);
    let record = AiTeamRecordSnapshot {
        orders,
        movement_runtime,
        waypoints,
        pending_appends,
        pending_order,
        final_goals,
        goal_cells,
        pending_quick_goals,
        goal_layers,
        position_cells,
        cell_claims: super::cell_claims::CellClaims::capture(&game_logic.pathfinding_system.grid),
        parked_hulls: game_logic.logistics.parked_hulls.clone(),
    };
    validate_typed_payload(&record)?;
    Ok(Some(record))
}

/// Checked continuation with no actor or Terrain loan.
pub(super) struct PreparedAiTeam(AiTeamRecordSnapshot);

pub(super) fn prepare(
    record: Option<&AiTeamRecordSnapshot>,
    receivers: &std::collections::HashSet<ObjectId>,
    waypoints: &generals_sim::terrain::WaypointGraph<game_engine::common::ascii_string::AsciiString>,
) -> SaveLoadResult<Option<PreparedAiTeam>> {
    let Some(record) = record else {
        return Ok(None);
    };
    validate_typed_payload(record)?;
    let required_receivers = record.orders.iter().map(|row| row.object_id)
        .chain(record.movement_runtime.iter().map(|row| row.receiver))
        .chain(record.goal_cells.iter().map(|row| row.receiver))
        .chain(record.goal_layers.iter().map(|row| row.receiver))
        .chain(record.position_cells.iter().map(|row| row.receiver));
    for receiver in required_receivers {
        if !receivers.contains(&ObjectId(receiver)) {
            return Err(SaveLoadError::Corrupted("unknown TMAI receiver".into()));
        }
    }

    let orders: std::collections::HashMap<_, _> =
        record.orders.iter().map(|row| (row.object_id, row)).collect();
    for row in &record.waypoints {
        let order = orders[&row.receiver];
        for (id, labels) in [
            (row.pending, &order.pending_waypoint_labels),
            (row.completed, &order.completed_waypoint_labels),
        ] {
            if let Some(id) = id {
                let waypoint = waypoints.by_id(id).ok_or_else(|| {
                    SaveLoadError::Corrupted("TMAI waypoint absent from receiving Terrain".into())
                })?;
                let actual = [
                    waypoint.get_path_label1().as_str(),
                    waypoint.get_path_label2().as_str(),
                    waypoint.get_path_label3().as_str(),
                ];
                if labels.iter().map(String::as_str).ne(actual) {
                    return Err(SaveLoadError::Corrupted(
                        "TMAI waypoint slots differ from receiving Terrain".into(),
                    ));
                }
            }
        }
    }
    Ok(Some(PreparedAiTeam(record.clone())))
}

fn clear_ai_order(object: &mut crate::game_logic::Object) {
    object.motion.navigation.requested_destination = None;
    object.motion.navigation.requested_victim_id = None;
    object.motion.navigation.waiting_for_path = false;
    object.motion.navigation.is_final_goal = false;
    object.motion.navigation.is_exact_path = false;
    object.motion.navigation.is_attack_path = false;
    object.motion.navigation.is_approach_path = false;
    object.motion.navigation.is_safe_path = false;
    object.motion.navigation.pending_waypoint_labels.clear();
    object.motion.navigation.completed_waypoint_labels.clear();
    object.motion.navigation.pending_waypoint_id = None;
    object.motion.navigation.completed_waypoint_id = None;
    object.unit_ai_runtime.set_linked_waypoint(None);
    object.motion.navigation.queue_for_path_frame = 0;
    object.motion.locomotor.group_speed_factor = 1.0;
    object.orders.ai_attitude = 0;
    object.motion.navigation.final_position = Default::default();
    object.motion.blocking.ignored_obstacle_id = None;
    object.motion.navigation.path_extra_distance = 0.0;
    object.motion.collision.can_path_through_units = false;
    object.orders.last_command_source = default_last_command_source();
    object.motion.navigation.pending_move = None;
    object.motion.navigation.safe_path_repulsor2 = None;
    object.motion.movement_yield.move_away_from = None;
    object.motion.movement_yield.move_away_from_2 = None;
    object.motion.movement_yield.move_away_frames = 0;
    object.motion.movement_yield.move_away_destination = None;
    object.motion.locomotor.locomotor_goal_type = crate::game_logic::LocoGoalType::None;
    object.motion.locomotor.locomotor_goal_angle = 0.0;
    object.orders.next_mood_check_time = 0;
    object.orders.crate_created = None;
    object.motion.locomotor.desired_speed = 999_999.0;
    object.set_movement_goal_object(None);
    object.motion.navigation.path_goal_position = None;
    object.motion.navigation.path_timestamp = 0;
    object.motion.locomotor.wander_width_factor = 0.0;
    object.motion.navigation.pathfind_goal_cell = (-1, -1);
    object.motion.navigation.pathfind_cur_cell = (-1, -1);
    object.motion.navigation.pathfind_goal_layer = 1;
    object.motion.navigation.pathfind_goal_on_ground = true;
    object.motion.navigation.pending_quick_path_goal = false;
}

pub(super) fn apply_prepared(
    prepared: Option<PreparedAiTeam>,
    game_logic: &mut GameLogic,
    object_records: Option<&std::collections::HashSet<ObjectId>>,
) {
    let Some(PreparedAiTeam(AiTeamRecordSnapshot {
        orders,
        movement_runtime,
        waypoints,
        pending_appends,
        pending_order,
        final_goals,
        goal_cells,
        pending_quick_goals,
        goal_layers,
        position_cells,
        // Applied once every unit and the map are in place.
        cell_claims: _,
        parked_hulls: _,
    })) = prepared
    else {
        // Fail closed when the owner record is absent: reused receivers must not
        // retain stale AI-order residuals or queued path requests. Canonical
        // movement path/target state is left to the complete Object snapshot.
        game_logic.restore_pending_host_paths(Vec::new());
        for object in game_logic.objects.registered_values_mut() {
            clear_ai_order(object);
        }
        return;
    };
    for object in game_logic.objects.registered_values_mut() {
        object.motion.navigation.pathfind_cur_cell = (-1, -1);
    }
    for row in position_cells {
        game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated position receiver")
            .motion.navigation.pathfind_cur_cell = row.cell;
    }
    for object in game_logic.objects.registered_values_mut() {
        object.motion.navigation.pending_waypoint_id = None;
        object.motion.navigation.completed_waypoint_id = None;
        object.unit_ai_runtime.set_linked_waypoint(None);
    }
    for object in game_logic.objects.registered_values_mut() {
        object.motion.navigation.pathfind_goal_cell = (-1, -1);
    }
    for row in goal_cells {
        game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated goal receiver")
            .motion.navigation.pathfind_goal_cell = row.cell;
    }
    for object in game_logic.objects.registered_values_mut() {
        object.motion.navigation.pathfind_goal_layer = 1;
        object.motion.navigation.pathfind_goal_on_ground = true;
    }
    for row in goal_layers {
        let object = game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated goal-layer receiver");
        object.motion.navigation.pathfind_goal_layer = row.layer;
        object.motion.navigation.pathfind_goal_on_ground = row.on_ground;
    }
    let ids = pending_quick_goals;
    for object in game_logic.objects.registered_values_mut() {
        object.motion.navigation.pending_quick_path_goal = false;
    }
    for id in ids {
        game_logic
            .objects
            .get_mut(&ObjectId(id))
            .expect("validated quick-path receiver")
            .motion.navigation.pending_quick_path_goal = true;
    }
    let selected: std::collections::HashSet<_> = final_goals.iter().copied().collect();
    for order in &orders {
        if let Some(object) = game_logic.objects.get_mut(&ObjectId(order.object_id)) {
            object.motion.navigation.is_final_goal = selected.contains(&order.object_id);
        }
    }
    apply_payload(
        game_logic,
        orders,
        pending_appends,
        pending_order,
        object_records,
    );
    for row in waypoints {
        let object = game_logic
            .objects
            .get_mut(&ObjectId(row.receiver))
            .expect("validated waypoint receiver");
        object.motion.navigation.pending_waypoint_id = row.pending;
        object.motion.navigation.completed_waypoint_id = row.completed;
        object.unit_ai_runtime.set_linked_waypoint(row.linked);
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
        object.motion.navigation.path_goal_position = row.path_goal_position.map(arr_to_vec3);
        object.motion.navigation.path_timestamp = row.path_timestamp;
        object.orders.idle_mood_reset_pending = row.settling;
        object.orders.randomly_offset_mood_check = row.random_first_look;
        if let Some(width) = row.wander_width_override {
            object.motion.locomotor.wander_width_factor = width;
        }
    }
}

fn capture_orders(game_logic: &GameLogic) -> Vec<ObjectAiOrderPersist> {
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
            || object.motion.navigation.requested_destination.is_some()
            || object.motion.navigation.requested_victim_id.is_some()
            || object.motion.navigation.waiting_for_path
            || object.motion.navigation.is_final_goal
            || object.motion.navigation.is_exact_path
            || object.motion.navigation.is_attack_path
            || object.motion.navigation.is_approach_path
            || object.motion.navigation.is_safe_path
            || !object.motion.navigation.pending_waypoint_labels.is_empty()
            || !object.motion.navigation.completed_waypoint_labels.is_empty()
            || pending_path.is_some()
            || object.orders.ai_attitude != 0
            || object.motion.navigation.final_position.is_pending()
            || object.motion.blocking.ignored_obstacle_id.is_some()
            || object.motion.navigation.path_extra_distance != 0.0
            || object.motion.navigation.safe_path_repulsor2.is_some()
            || object.motion.movement_yield.move_away_from.is_some()
            || object.motion.movement_yield.move_away_from_2.is_some()
            || object.motion.movement_yield.move_away_frames > 0
            || object.motion.movement_yield.move_away_destination.is_some()
            || object.motion.locomotor.locomotor_goal_type != crate::game_logic::LocoGoalType::None
            || object.motion.locomotor.locomotor_goal_angle != 0.0
            || object.orders.next_mood_check_time != 0
            || object.orders.crate_created.is_some()
            // AIUpdate.cpp:5013,5095 transfers speed and retry time even
            // between routes, when there is no remaining path to save.
            || object.motion.locomotor.desired_speed != 999_999.0
            || object.motion.navigation.queue_for_path_frame != 0
            || object.motion.locomotor.group_speed_factor != 1.0
            || object.motion.collision.can_path_through_units
            || object.orders.last_command_source != default_last_command_source()
            || object.motion.navigation.pending_move.is_some();

        if !interesting {
            continue;
        }
        orders.push(ObjectAiOrderPersist {
            object_id: id.0,
            path: remaining.iter().map(vec3_to_arr).collect(),
            path_cursor_ordinal: 0,
            target_position: object.movement.target_position.as_ref().map(vec3_to_arr),
            requested_destination: object.motion.navigation.requested_destination.as_ref().map(vec3_to_arr),
            requested_victim_id: object.motion.navigation.requested_victim_id.map(|v| v.0).unwrap_or(0),
            waiting_for_path: object.motion.navigation.waiting_for_path,
            is_exact_path: object.motion.navigation.is_exact_path,
            is_attack_path: object.motion.navigation.is_attack_path,
            is_approach_path: object.motion.navigation.is_approach_path,
            is_safe_path: object.motion.navigation.is_safe_path,
            pending_waypoint_labels: object.motion.navigation.pending_waypoint_labels.clone(),
            completed_waypoint_labels: object.motion.navigation.completed_waypoint_labels.clone(),
            queue_for_path_frame: object.motion.navigation.queue_for_path_frame,
            group_speed_factor: object.motion.locomotor.group_speed_factor,
            ai_attitude: object.orders.ai_attitude,
            do_final_position: object.motion.navigation.final_position.is_pending(),
            final_position: vec3_to_arr(&object.motion.navigation.final_position.target()),
            ignored_obstacle_id: object.motion.blocking.ignored_obstacle_id.map(|v| v.0).unwrap_or(0),
            path_extra_distance: object.motion.navigation.path_extra_distance,
            can_path_through_units: object.motion.collision.can_path_through_units,
            last_command_source: object.orders.last_command_source,
            pending_move: object.motion.navigation.pending_move.as_ref().map(vec3_to_arr),
            safe_path_repulsor2: object.motion.navigation.safe_path_repulsor2.map(|v| v.0).unwrap_or(0),
            move_away_from: object.motion.movement_yield.move_away_from.map(|v| v.0).unwrap_or(0),
            move_away_from_2: object.motion.movement_yield.move_away_from_2.map(|v| v.0).unwrap_or(0),
            move_away_frames: object.motion.movement_yield.move_away_frames,
            move_away_destination: object.motion.movement_yield.move_away_destination.as_ref().map(vec3_to_arr),
            locomotor_goal_type: object.motion.locomotor.locomotor_goal_type as u8,
            locomotor_goal_angle: object.motion.locomotor.locomotor_goal_angle,
            next_mood_check_time: object.orders.next_mood_check_time,
            crate_created: object.orders.crate_created.map(|v| v.0).unwrap_or(0),
            desired_speed: object.motion.locomotor.desired_speed,
            pending_path,
        });
    }

    orders
}
fn apply_payload(
    game_logic: &mut GameLogic,
    orders: Vec<ObjectAiOrderPersist>,
    pending_appends: Vec<PendingFollowPathAppends>,
    pending_order: Vec<u32>,
    object_records: Option<&std::collections::HashSet<ObjectId>>,
) {
    let mut pending = Vec::new();
    let mut appends: std::collections::HashMap<_, _> = pending_appends
        .into_iter()
        .map(|row| (row.receiver, row.goals))
        .collect();
    for order in orders {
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
        object.motion.navigation.requested_destination = order.requested_destination.map(arr_to_vec3);
        object.motion.navigation.requested_victim_id =
            (order.requested_victim_id != 0).then_some(ObjectId(order.requested_victim_id));
        object.motion.navigation.waiting_for_path = order.waiting_for_path;
        object.motion.navigation.is_exact_path = order.is_exact_path;
        object.motion.navigation.is_attack_path = order.is_attack_path;
        object.motion.navigation.is_approach_path = order.is_approach_path;
        object.motion.navigation.is_safe_path = order.is_safe_path;
        object.motion.navigation.pending_waypoint_labels = order.pending_waypoint_labels;
        object.motion.navigation.completed_waypoint_labels = order.completed_waypoint_labels;
        object.motion.navigation.queue_for_path_frame = order.queue_for_path_frame;
        object.motion.locomotor.group_speed_factor = order.group_speed_factor;
        object.orders.ai_attitude = order.ai_attitude;
        object.motion.navigation.final_position = FinalPosition::new(
            arr_to_vec3(order.final_position),
            order.do_final_position,
        );
        object.motion.blocking.ignored_obstacle_id =
            (order.ignored_obstacle_id != 0).then_some(ObjectId(order.ignored_obstacle_id));
        object.motion.navigation.path_extra_distance = order.path_extra_distance;
        object.motion.collision.can_path_through_units = order.can_path_through_units;
        object.orders.last_command_source = order.last_command_source;
        object.motion.navigation.pending_move = order.pending_move.map(arr_to_vec3);
        object.motion.navigation.safe_path_repulsor2 =
            (order.safe_path_repulsor2 != 0).then_some(ObjectId(order.safe_path_repulsor2));
        object.motion.movement_yield.move_away_from =
            (order.move_away_from != 0).then_some(ObjectId(order.move_away_from));
        object.motion.movement_yield.move_away_from_2 =
            (order.move_away_from_2 != 0).then_some(ObjectId(order.move_away_from_2));
        object.motion.movement_yield.move_away_frames = order.move_away_frames;
        object.motion.movement_yield.move_away_destination = order.move_away_destination.map(arr_to_vec3);
        object.motion.locomotor.locomotor_goal_type = match order.locomotor_goal_type {
            1 => crate::game_logic::LocoGoalType::PositionOnPath,
            2 => crate::game_logic::LocoGoalType::PositionExplicit,
            3 => crate::game_logic::LocoGoalType::Angle,
            _ => crate::game_logic::LocoGoalType::None,
        };
        object.motion.locomotor.locomotor_goal_angle = order.locomotor_goal_angle;
        object.orders.next_mood_check_time = order.next_mood_check_time;
        object.orders.crate_created = (order.crate_created != 0).then_some(ObjectId(order.crate_created));
        object.motion.locomotor.desired_speed = order.desired_speed;
    }
    let mut by_id: std::collections::HashMap<_, _> = pending
        .into_iter()
        .map(|request| (request.unit_id.0, request))
        .collect();
    pending = pending_order
        .into_iter()
        .map(|id| by_id.remove(&id).expect("validated pending path receiver"))
        .collect();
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

#[cfg(test)]
fn current_tmai_payload(game_logic: &GameLogic) -> AiTeamRecordSnapshot {
    capture_record(game_logic).unwrap().unwrap()
}

#[cfg(test)]
fn restore_test_team_record(
    record: AiTeamRecordSnapshot,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let receivers = game_logic.objects.registered_keys().copied().collect();
    let terrain_owner = game_logic.services.world_services.terrain();
    let prepared = {
        let terrain = terrain_owner
            .read()
            .map_err(|_| SaveLoadError::Corrupted("TMAI receiving Terrain unavailable".into()))?;
        prepare(Some(&record), &receivers, terrain.waypoints())?
    };
    apply_prepared(prepared, game_logic, None);
    Ok(())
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
            queue_for_path_frame: 17,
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
            move_away_destination: Some([9., 3., 5.]),
        }
    }

    #[test]
    fn direct_ai_record_round_trips_exact_values_and_rejects_corruption() {
        let record = AiTeamRecordSnapshot {
            orders: vec![sample_order()],
            pending_order: vec![7],
            ..Default::default()
        };
        let bytes = generals_save::codec::encode(&record).unwrap();
        let mut decoded: AiTeamRecordSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(record, decoded);
        validate_typed_payload(&decoded).unwrap();
        let order = &decoded.orders[0];
        assert_eq!(order.group_speed_factor.to_bits(), (-0.0f32).to_bits());
        assert_eq!(order.final_position[0].to_bits(), (-0.0f32).to_bits());
        assert_eq!(order.final_position[1].to_bits(), f32::MIN_POSITIVE.to_bits());
        assert_eq!(order.final_position[2].to_bits(), 1.0e-42f32.to_bits());

        decoded.orders.push(decoded.orders[0].clone());
        assert!(validate_typed_payload(&decoded).is_err());
        decoded.orders.pop();
        decoded.orders[0].group_speed_factor = f32::NAN;
        assert!(validate_typed_payload(&decoded).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{AIState, Player, Team};
    use crate::save_load::snapshot::SnapshotBuilder;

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
    fn snapshot_round_trips_team_common_attack_target() {
        let mut source = ranger_logic();
        let victim = source
            .create_object("USASupplyDepot", Team::China, Vec3::new(80.0, 0.0, 20.0))
            .expect("victim");
        let attacker = source
            .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("attacker");
        if let Some(obj) = source.host_object_mut(attacker) {
            obj.identity.team_instance_name = "USA_AttackSquad".into();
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
        let frame = source.timing.frame;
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
            obj.motion.navigation.requested_destination = Some(*remaining.last().unwrap());
            obj.motion.navigation.pending_waypoint_labels = vec!["HeroPath".into()];
            obj.motion.navigation.is_exact_path = true;
            obj.motion.navigation.is_attack_path = true;
            obj.set_ai_state(
                AIState::AttackMoving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            obj.set_status_moving(true);
        }

        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        // Exercise both supported world encodings before restoring; neither may
        // flatten the skipped raw node or discard its layer and optimized link.
        use crate::save_load::{ WorldSnapshot};
        let encoded = snapshot.to_bytes().unwrap();
        let mut decoded = WorldSnapshot::from_bytes(&encoded).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let binary: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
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
        // traversed nodes and cursor. TMAI retains the AI-only requests.
        let original = source.host_object(id).expect("source ranger");
        assert_eq!(loaded.movement.path, original.movement.path);
        assert_eq!(loaded.movement.path_cursor, original.movement.path_cursor);
        assert_eq!(
            loaded.movement.target_position,
            original.movement.target_position
        );
        assert_eq!(
            loaded.motion.navigation.requested_destination,
            Some(*remaining.last().unwrap())
        );
        assert_eq!(loaded.motion.navigation.pending_waypoint_labels, vec!["HeroPath".to_string()]);
        assert!(loaded.motion.navigation.is_exact_path);
        assert!(loaded.motion.navigation.is_attack_path);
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
    fn typed_world_route_preserves_an_exhausted_cursor_across_appended_nodes() {
        let mut world = ranger_logic();
        let id = world.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
        let movement = &mut world.host_object_mut(id).unwrap().movement;
        movement.set_path_coords(vec![Vec3::ZERO, Vec3::X]);
        movement.path_cursor = movement.path.cursor_at_ordinal(1);
        movement.path_cursor.advance(&movement.path);
        movement.path.push(Vec3::Y);
        assert_eq!(movement.path_cursor.previous(), Some(1));
        assert_eq!(movement.path_cursor.current(), None);
        let wire = generals_save::codec::encode(&movement.path_cursor).unwrap();
        let indices: (Option<u64>, Option<u64>) = generals_save::codec::decode_exact(&wire).unwrap();
        assert_eq!(indices, (Some(1), None));

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut receiving = ranger_logic();
        builder.restore_from_snapshot(&decoded, &mut receiving).unwrap();
        let restored = &mut receiving.host_object_mut(id).unwrap().movement;
        assert_eq!(restored.path, world.host_object(id).unwrap().movement.path);
        assert_eq!(restored.path_cursor.previous(), Some(1));
        assert_eq!(restored.path_cursor.current(), None);
        restored.path_cursor.advance(&restored.path);
        assert_eq!(restored.path_cursor.current(), Some(2));
    }

    #[test]
    fn malformed_path_links_are_rejected_before_restore_or_transfer() {
        use crate::game_logic::pathfinding::PathRoute;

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
        let wire = generals_save::codec::encode(&snapshot).unwrap();
        for (index, next) in [(0, Some(0)), (0, Some(3)), (1, Some(0)), (0, None), (1, None)] {
            let mut nodes = route.nodes().to_vec();
            let original = generals_save::codec::encode(&nodes[index]).unwrap();
            nodes[index].next_optimized = next;
            let invalid = generals_save::codec::encode(&nodes[index]).unwrap();
            assert!(PathRoute::from_nodes(nodes, false).is_none());
            let offset = wire.windows(original.len()).position(|part| part == original).unwrap();
            let mut bytes = wire.clone();
            bytes.splice(offset..offset + original.len(), invalid);
            assert!(super::super::decode_bincode_world_snapshot(&bytes).is_err());
        }

    }

    #[test]
    fn invalid_raw_cursor_rejects_world_before_receiver_mutation() {
        use crate::game_logic::pathfinding::{PathRoute, PathRouteNode};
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
        let valid_wire = generals_save::codec::encode(&snapshot).unwrap();
        let flat = PathRoute::from_coords(vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z]);
        // Raw node 1 was skipped; raw node 2 with predecessor 1 is nonadjacent.
        for ordinal in [1, 2] {
            let mut malformed: crate::save_load::WorldSnapshot = generals_save::codec::decode_exact(&valid_wire).unwrap();
            malformed.objects.get_mut(&id).unwrap().movement.path_cursor = flat.cursor_at_ordinal(ordinal);
            let bytes = generals_save::codec::encode(&malformed).unwrap();
            assert!(super::super::decode_bincode_world_snapshot(&bytes).is_err());
            assert!(malformed.to_bytes().is_err());

            let mut receiver = ranger_logic();
            let receiver_id = receiver.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
            assert_eq!(id, receiver_id);
            receiver.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(Vec3::splat(77.0));
            let frame = receiver.timing.frame;
            assert!(builder.restore_from_snapshot(&malformed, &mut receiver).is_err());
            assert_eq!(receiver.timing.frame, frame);
            assert_eq!(receiver.host_object(id).unwrap().motion.navigation.requested_destination, Some(Vec3::splat(77.0)));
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
        let frame = source.timing.frame;
        if let Some(obj) = source.host_object_mut(id) {
            obj.motion.navigation.waiting_for_path = true;
            obj.motion.navigation.requested_destination = Some(dest);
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
        assert!(loaded.motion.navigation.waiting_for_path);
        assert_eq!(loaded.motion.navigation.requested_destination, Some(dest));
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
            obj.orders.ai_attitude = -2;
        }

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        assert_eq!(
            loaded.orders.ai_attitude, -2,
            "script Sleep attitude must survive load"
        );
    }

    #[test]
    fn idle_path_retry_and_speed_survive_as_the_only_nondefault_order() {
        let mut source = ranger_logic();
        let id = source
            .create_object("Ranger", Team::USA, Vec3::new(8.0, 0.0, 4.0))
            .expect("ranger");
        for (retry, group_speed, speed) in [
            (31, 1.0, 999_999.0),
            (0, 0.75, 999_999.0),
            (0, 1.0, 999_998.5),
        ] {
            let actor = source.host_object_mut(id).unwrap();
            clear_ai_order(actor);
            actor.motion.navigation.queue_for_path_frame = retry;
            actor.motion.locomotor.group_speed_factor = group_speed;
            actor.motion.locomotor.desired_speed = speed;
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let mut restored = ranger_logic();
            builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
            let loaded = restored.host_object(id).unwrap();
            assert_eq!(loaded.motion.navigation.queue_for_path_frame, retry);
            assert_eq!(loaded.motion.locomotor.group_speed_factor, group_speed);
            assert_eq!(loaded.motion.locomotor.desired_speed, speed);
        }
    }

    #[test]
    fn snapshot_round_trips_ai_update_path() {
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
            obj.motion.navigation.final_position = FinalPosition::new(plant, true);
            obj.motion.blocking.ignored_obstacle_id = Some(depot);
            obj.motion.navigation.path_extra_distance = 80.0;
            obj.motion.navigation.safe_path_repulsor2 = Some(ObjectId(4));
            obj.motion.locomotor.locomotor_goal_angle = 1.25;
            obj.orders.next_mood_check_time = 240;
            obj.orders.crate_created = Some(ObjectId(11));
            obj.motion.locomotor.desired_speed = 5.0;
            obj.motion.movement_yield.move_away_from = Some(ObjectId(7));
            obj.motion.movement_yield.move_away_from_2 = Some(ObjectId(3));
            obj.motion.movement_yield.move_away_frames = 40;
            obj.motion.movement_yield.move_away_destination = Some(plant);
            obj.motion.locomotor.locomotor_goal_type = crate::game_logic::LocoGoalType::Angle;
            obj.motion.locomotor.locomotor_goal_angle = 1.25;
            obj.motion.collision.can_path_through_units = true;
            obj.orders.last_command_source = HUNT_CMD_FROM_PLAYER;
            obj.motion.navigation.pending_move = Some(Vec3::new(12.0, 0.0, 8.0));
        }

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.ai_teams.is_some(),
            "TMAI typed record must capture leftover AIUpdate path residuals"
        );

        let mut restored = ranger_logic();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(id).expect("restored ranger");
        assert!(
            loaded.motion.navigation.final_position.is_pending(),
            "m_doFinalPosition must survive load"
        );
        assert_eq!(loaded.motion.navigation.final_position.target(), plant);
        assert_eq!(loaded.motion.blocking.ignored_obstacle_id, Some(depot));
        assert!((loaded.motion.navigation.path_extra_distance - 80.0).abs() < 0.01);
        assert_eq!(loaded.motion.navigation.safe_path_repulsor2, Some(ObjectId(4)));
        assert!((loaded.motion.locomotor.locomotor_goal_angle - 1.25).abs() < 0.01);
        assert_eq!(loaded.orders.next_mood_check_time, 240);
        assert_eq!(loaded.orders.crate_created, Some(ObjectId(11)));
        assert!((loaded.motion.locomotor.desired_speed - 5.0).abs() < 0.01);
        assert_eq!(loaded.motion.movement_yield.move_away_from, Some(ObjectId(7)));
        assert_eq!(loaded.motion.movement_yield.move_away_from_2, Some(ObjectId(3)));
        assert_eq!(loaded.motion.movement_yield.move_away_frames, 40);
        assert_eq!(loaded.motion.movement_yield.move_away_destination, Some(plant));
        assert_eq!(
            loaded.motion.locomotor.locomotor_goal_type,
            crate::game_logic::LocoGoalType::Angle
        );
        assert!((loaded.motion.locomotor.locomotor_goal_angle - 1.25).abs() < 0.01);
        assert!(
            loaded.motion.collision.can_path_through_units,
            "m_canPathThroughUnits must survive load"
        );
        assert_eq!(
            loaded.orders.last_command_source, HUNT_CMD_FROM_PLAYER,
            "m_lastCommandSource CMD_FROM_PLAYER must survive load"
        );
        assert_eq!(loaded.motion.navigation.pending_move, Some(Vec3::new(12.0, 0.0, 8.0)));
    }
}

#[cfg(test)]
#[path = "movement_goal_tests.rs"]
mod movement_goal_tests;

#[cfg(test)]
#[path = "waypoint_identity_wire_tests.rs"]
mod waypoint_identity_wire_tests;
