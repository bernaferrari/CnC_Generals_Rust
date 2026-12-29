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
use crate::game_logic::{GameLogic, Object, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
    validated_orders(record).map(|_| ())
}

type Orders<'a> = HashMap<u32, &'a ObjectAiOrderPersist>;

fn validated_orders(record: &AiTeamRecordSnapshot) -> SaveLoadResult<Orders<'_>> {
    let mut orders = HashMap::with_capacity(record.orders.len());
    for order in &record.orders {
        let pending_valid = order.pending_path.as_ref().is_none_or(|pending| {
            finite_arr(pending.start)
                && finite_arr(pending.destination)
                && pending.waypoints.iter().copied().all(finite_arr)
        });
        if order.object_id == 0
            || orders.insert(order.object_id, order).is_some()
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
    validate_movement(record, &orders)?;
    validate_goals(record, &orders)?;
    Ok(orders)
}

fn validate_movement(record: &AiTeamRecordSnapshot, orders: &Orders<'_>) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(record.movement_runtime.len());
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
    seen.clear();
    for row in &record.waypoints {
        let invalid = || SaveLoadError::Corrupted("invalid TMAI waypoint identity/slots".into());
        let order = orders.get(&row.receiver).ok_or_else(invalid)?;
        if !seen.insert(row.receiver)
            || row.pending.is_none() && row.completed.is_none() && row.linked.is_none()
            || row.linked.is_some() && row.pending.is_some()
            || row.pending.is_some() && order.pending_waypoint_labels.len() != 3
            || row.completed.is_some() && order.completed_waypoint_labels.len() != 3
        {
            return Err(invalid());
        }
    }
    seen.clear();
    for row in &record.pending_appends {
        let order = orders.get(&row.receiver).copied();
        if row.receiver == 0
            || !seen.insert(row.receiver)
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
    // Exactly one queue entry per saved request, in service order.
    let mut pending: HashSet<_> = record
        .orders
        .iter()
        .filter(|row| row.pending_path.is_some())
        .map(|row| row.object_id)
        .collect();
    if pending.len() != record.pending_order.len()
        || !record.pending_order.iter().all(|id| pending.remove(id))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid pending path queue order".into(),
        ));
    }
    Ok(())
}

fn validate_goals(record: &AiTeamRecordSnapshot, orders: &Orders<'_>) -> SaveLoadResult<()> {
    let mut seen = HashSet::new();
    if !record
        .final_goals
        .iter()
        .all(|id| seen.insert(*id) && orders.contains_key(id))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI final-goal receivers".into(),
        ));
    }
    validate_cells(&record.goal_cells, "invalid TMAI path-goal receivers")?;
    seen.clear();
    if !record
        .pending_quick_goals
        .iter()
        .all(|id| seen.insert(*id) && orders.contains_key(id))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI quick-path receivers".into(),
        ));
    }
    seen.clear();
    if record.goal_layers.iter().any(|row| {
        row.receiver == 0 || !seen.insert(row.receiver) || !(2..=15).contains(&row.layer)
    }) {
        return Err(SaveLoadError::Corrupted(
            "invalid TMAI path-goal layers".into(),
        ));
    }
    validate_cells(
        &record.position_cells,
        "invalid TMAI path-position receivers",
    )
}

fn validate_cells(rows: &[PathGoalCellPersist], message: &str) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(rows.len());
    if rows
        .iter()
        .any(|row| row.receiver == 0 || !seen.insert(row.receiver) || row.cell == (-1, -1))
    {
        return Err(SaveLoadError::Corrupted(message.into()));
    }
    Ok(())
}

fn default_last_command_source() -> u32 {
    crate::game_logic::HUNT_CMD_FROM_AI
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<Option<AiTeamRecordSnapshot>> {
    let actors = world.objects.registered();
    if actors.len() == 0 {
        return Ok(None);
    }
    let mut record = AiTeamRecordSnapshot {
        movement_runtime: Vec::with_capacity(actors.len()),
        ..Default::default()
    };
    // Requests execute in queue order, independent of actor or archive order.
    let mut pending = HashMap::with_capacity(world.pathfinding_system.pending_path_count());
    for request in world.snapshot_pending_host_paths() {
        let id = request.unit_id;
        if world.host_object(id).is_none() {
            continue;
        }
        record.pending_order.push(id.0);
        if !request.follow_path_appends.is_empty() {
            record.pending_appends.push(PendingFollowPathAppends {
                receiver: id.0,
                goals: request
                    .follow_path_appends
                    .iter()
                    .map(Vec3::to_array)
                    .collect(),
            });
        }
        pending.insert(id, persist_pending_path(&request));
    }
    for (&id, actor) in actors {
        record.capture_movement(id.0, actor);
        if let Some(order) = capture_order(id, actor, pending.remove(&id)) {
            record.orders.push(order);
        }
    }
    // Waypoint identities keep registration order. All other per-actor
    // sections were historically emitted in ascending receiver order.
    record.orders.sort_unstable_by_key(|row| row.object_id);
    record
        .movement_runtime
        .sort_unstable_by_key(|row| row.receiver);
    record.final_goals.sort_unstable();
    record.goal_cells.sort_unstable_by_key(|row| row.receiver);
    record.pending_quick_goals.sort_unstable();
    record.goal_layers.sort_unstable_by_key(|row| row.receiver);
    record
        .position_cells
        .sort_unstable_by_key(|row| row.receiver);
    record.cell_claims = super::cell_claims::CellClaims::capture(&world.pathfinding_system.grid);
    record.parked_hulls = world.logistics.parked_hulls.clone();
    validate_typed_payload(&record)?;
    Ok(Some(record))
}

impl AiTeamRecordSnapshot {
    fn capture_movement(&mut self, receiver: u32, object: &Object) {
        let nav = &object.motion.navigation;
        self.movement_runtime.push(MovementRuntimePersist {
            receiver,
            goal_object: object.movement_goal_object().map(|goal| goal.0),
            path_goal_position: nav.path_goal_position.as_ref().map(Vec3::to_array),
            path_timestamp: nav.path_timestamp,
            wander_width_override: (object.unit_ai_runtime.panic().is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.motion.locomotor.wander_width_factor),
            settling: object.orders.idle_mood_reset_pending,
            random_first_look: object.orders.randomly_offset_mood_check,
        });
        let linked = object.unit_ai_runtime.linked_waypoint();
        if nav.pending_waypoint_id.is_some()
            || nav.completed_waypoint_id.is_some()
            || linked.is_some()
        {
            self.waypoints.push(WaypointIdentityPersist {
                receiver,
                pending: nav.pending_waypoint_id,
                completed: nav.completed_waypoint_id,
                linked,
            });
        }
        if nav.is_final_goal {
            self.final_goals.push(receiver);
        }
        if nav.pending_quick_path_goal {
            self.pending_quick_goals.push(receiver);
        }
        if nav.pathfind_goal_layer != 1 {
            self.goal_layers.push(PathGoalLayerPersist {
                receiver,
                layer: nav.pathfind_goal_layer,
                on_ground: nav.pathfind_goal_on_ground,
            });
        }
        if nav.pathfind_goal_cell != (-1, -1) {
            self.goal_cells.push(PathGoalCellPersist {
                receiver,
                cell: nav.pathfind_goal_cell,
            });
        }
        if nav.pathfind_cur_cell != (-1, -1) {
            self.position_cells.push(PathGoalCellPersist {
                receiver,
                cell: nav.pathfind_cur_cell,
            });
        }
    }
}

fn has_order(object: &Object) -> bool {
    let nav = &object.motion.navigation;
    let locomotor = &object.motion.locomotor;
    let yielding = &object.motion.movement_yield;
    nav.requested_destination.is_some()
                || nav.requested_victim_id.is_some()
                || nav.waiting_for_path
                || nav.is_final_goal
                || nav.is_exact_path
                || nav.is_attack_path
                || nav.is_approach_path
                || nav.is_safe_path
                || !nav.pending_waypoint_labels.is_empty()
                || !nav.completed_waypoint_labels.is_empty()
                || object.orders.ai_attitude != 0
                || nav.final_position.is_pending()
                || object.motion.blocking.ignored_obstacle_id.is_some()
                || nav.path_extra_distance != 0.0
                || nav.safe_path_repulsor2.is_some()
                || yielding.move_away_from.is_some()
                || yielding.move_away_from_2.is_some()
                || yielding.move_away_frames > 0
                || yielding.move_away_destination.is_some()
                || locomotor.locomotor_goal_type != crate::game_logic::LocoGoalType::None
                || locomotor.locomotor_goal_angle != 0.0
                || object.orders.next_mood_check_time != 0
                || object.orders.crate_created.is_some()
                // AIUpdate.cpp:5013,5095 transfers speed and retry time even
                // between routes, when there is no remaining path to save.
                || locomotor.desired_speed != 999_999.0
                || nav.queue_for_path_frame != 0
                || locomotor.group_speed_factor != 1.0
                || object.motion.collision.can_path_through_units
                || object.orders.last_command_source != default_last_command_source()
                || nav.pending_move.is_some()
}

fn capture_order(
    id: ObjectId,
    object: &Object,
    pending_path: Option<PendingPathPersist>,
) -> Option<ObjectAiOrderPersist> {
    let mut remaining = object
        .movement
        .path
        .iter_from_raw(object.movement.path_cursor.current())
        .peekable();
    if pending_path.is_none() && remaining.peek().is_none() && !has_order(object) {
        return None;
    }
    let nav = &object.motion.navigation;
    let locomotor = &object.motion.locomotor;
    let yielding = &object.motion.movement_yield;
    Some(ObjectAiOrderPersist {
        object_id: id.0,
        path: remaining
            .map(|(_, node)| node.position.to_array())
            .collect(),
        path_cursor_ordinal: 0,
        target_position: object.movement.target_position.as_ref().map(Vec3::to_array),
        requested_destination: nav.requested_destination.as_ref().map(Vec3::to_array),
        requested_victim_id: nav.requested_victim_id.map(|v| v.0).unwrap_or(0),
        waiting_for_path: nav.waiting_for_path,
        is_exact_path: nav.is_exact_path,
        is_attack_path: nav.is_attack_path,
        is_approach_path: nav.is_approach_path,
        is_safe_path: nav.is_safe_path,
        pending_waypoint_labels: nav.pending_waypoint_labels.clone(),
        completed_waypoint_labels: nav.completed_waypoint_labels.clone(),
        queue_for_path_frame: nav.queue_for_path_frame,
        group_speed_factor: locomotor.group_speed_factor,
        ai_attitude: object.orders.ai_attitude,
        do_final_position: nav.final_position.is_pending(),
        final_position: nav.final_position.target().to_array(),
        ignored_obstacle_id: object
            .motion
            .blocking
            .ignored_obstacle_id
            .map(|v| v.0)
            .unwrap_or(0),
        path_extra_distance: nav.path_extra_distance,
        can_path_through_units: object.motion.collision.can_path_through_units,
        last_command_source: object.orders.last_command_source,
        pending_move: nav.pending_move.as_ref().map(Vec3::to_array),
        safe_path_repulsor2: nav.safe_path_repulsor2.map(|v| v.0).unwrap_or(0),
        move_away_from: yielding.move_away_from.map(|v| v.0).unwrap_or(0),
        move_away_from_2: yielding.move_away_from_2.map(|v| v.0).unwrap_or(0),
        move_away_frames: yielding.move_away_frames,
        move_away_destination: yielding.move_away_destination.as_ref().map(Vec3::to_array),
        locomotor_goal_type: locomotor.locomotor_goal_type as u8,
        locomotor_goal_angle: locomotor.locomotor_goal_angle,
        next_mood_check_time: object.orders.next_mood_check_time,
        crate_created: object.orders.crate_created.map(|v| v.0).unwrap_or(0),
        desired_speed: locomotor.desired_speed,
        pending_path,
    })
}

/// Borrow the checked archive. Only queued requests need an owned runtime representation.
pub(super) struct PreparedAiTeam<'a> {
    record: &'a AiTeamRecordSnapshot,
    pending: Vec<PendingHostPath>,
}

pub(super) fn prepare<'a>(
    record: Option<&'a AiTeamRecordSnapshot>,
    receiver_exists: impl Fn(ObjectId) -> bool,
    waypoints: &generals_sim::terrain::WaypointGraph<
        game_engine::common::ascii_string::AsciiString,
    >,
) -> SaveLoadResult<Option<PreparedAiTeam<'a>>> {
    let Some(record) = record else {
        return Ok(None);
    };
    let orders = validated_orders(record)?;
    let required_receivers = record
        .orders
        .iter()
        .map(|row| row.object_id)
        .chain(record.movement_runtime.iter().map(|row| row.receiver))
        .chain(record.goal_cells.iter().map(|row| row.receiver))
        .chain(record.goal_layers.iter().map(|row| row.receiver))
        .chain(record.position_cells.iter().map(|row| row.receiver));
    for receiver in required_receivers {
        if !receiver_exists(ObjectId(receiver)) {
            return Err(SaveLoadError::Corrupted("unknown TMAI receiver".into()));
        }
    }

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
    let appends: HashMap<_, _> = record
        .pending_appends
        .iter()
        .map(|row| (row.receiver, &row.goals))
        .collect();
    let pending = record
        .pending_order
        .iter()
        .map(|id| {
            let path = orders
                .get(id)
                .and_then(|order| order.pending_path.as_ref())
                .ok_or_else(|| {
                    SaveLoadError::Corrupted(format!("missing pending path for {id}"))
                })?;
            let mut request = restore_pending_path(ObjectId(*id), path);
            if let Some(goals) = appends.get(id) {
                request.follow_path_appends = goals.iter().copied().map(Vec3::from_array).collect();
            }
            Ok(request)
        })
        .collect::<SaveLoadResult<_>>()?;
    Ok(Some(PreparedAiTeam { record, pending }))
}

fn clear_navigation_links(object: &mut Object) {
    object.set_movement_goal_object(None);
    object.motion.navigation.pending_waypoint_id = None;
    object.motion.navigation.completed_waypoint_id = None;
    object.unit_ai_runtime.set_linked_waypoint(None);
    object.motion.navigation.pathfind_goal_cell = (-1, -1);
    object.motion.navigation.pathfind_cur_cell = (-1, -1);
    object.motion.navigation.pathfind_goal_layer = 1;
    object.motion.navigation.pathfind_goal_on_ground = true;
    object.motion.navigation.pending_quick_path_goal = false;
}

pub(super) fn apply_prepared(
    prepared: Option<PreparedAiTeam<'_>>,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(PreparedAiTeam { record, pending }) = prepared else {
        // The complete Object snapshot owns the canonical path, cursor and target.
        let idle = ObjectAiOrderPersist {
            group_speed_factor: 1.0,
            desired_speed: 999_999.0,
            last_command_source: default_last_command_source(),
            ..Default::default()
        };
        for object in world.objects.registered_values_mut() {
            apply_order(object, &idle);
            clear_navigation_links(object);
            object.motion.navigation.path_goal_position = None;
            object.motion.navigation.path_timestamp = 0;
            object.motion.locomotor.wander_width_factor = 0.0;
        }
        return Ok(());
    };
    for object in world.objects.registered_values_mut() {
        clear_navigation_links(object);
    }
    for row in &record.position_cells {
        receiver(world, row.receiver)?
            .motion
            .navigation
            .pathfind_cur_cell = row.cell;
    }
    for row in &record.goal_cells {
        receiver(world, row.receiver)?
            .motion
            .navigation
            .pathfind_goal_cell = row.cell;
    }
    for row in &record.goal_layers {
        let nav = &mut receiver(world, row.receiver)?.motion.navigation;
        nav.pathfind_goal_layer = row.layer;
        nav.pathfind_goal_on_ground = row.on_ground;
    }
    for &id in &record.pending_quick_goals {
        receiver(world, id)?
            .motion
            .navigation
            .pending_quick_path_goal = true;
    }
    for order in &record.orders {
        apply_order(receiver(world, order.object_id)?, order);
    }
    for &id in &record.final_goals {
        receiver(world, id)?.motion.navigation.is_final_goal = true;
    }
    world.restore_pending_host_paths(pending);
    for row in &record.waypoints {
        let object = receiver(world, row.receiver)?;
        object.motion.navigation.pending_waypoint_id = row.pending;
        object.motion.navigation.completed_waypoint_id = row.completed;
        object.unit_ai_runtime.set_linked_waypoint(row.linked);
    }
    for row in &record.movement_runtime {
        let object = receiver(world, row.receiver)?;
        object.set_movement_goal_object(row.goal_object.map(ObjectId));
        object.motion.navigation.path_goal_position = row.path_goal_position.map(Vec3::from_array);
        object.motion.navigation.path_timestamp = row.path_timestamp;
        object.orders.idle_mood_reset_pending = row.settling;
        object.orders.randomly_offset_mood_check = row.random_first_look;
        if let Some(width) = row.wander_width_override {
            object.motion.locomotor.wander_width_factor = width;
        }
    }
    Ok(())
}

fn receiver(world: &mut GameLogic, id: u32) -> SaveLoadResult<&mut Object> {
    world
        .objects
        .get_mut(&ObjectId(id))
        .ok_or_else(|| SaveLoadError::Corrupted(format!("missing AI receiver {id}")))
}

fn apply_order(object: &mut Object, order: &ObjectAiOrderPersist) {
    let nav = &mut object.motion.navigation;
    let locomotor = &mut object.motion.locomotor;
    let yielding = &mut object.motion.movement_yield;
    nav.is_final_goal = false;
    nav.requested_destination = order.requested_destination.map(Vec3::from_array);
    nav.requested_victim_id =
        (order.requested_victim_id != 0).then_some(ObjectId(order.requested_victim_id));
    nav.waiting_for_path = order.waiting_for_path;
    nav.is_exact_path = order.is_exact_path;
    nav.is_attack_path = order.is_attack_path;
    nav.is_approach_path = order.is_approach_path;
    nav.is_safe_path = order.is_safe_path;
    nav.pending_waypoint_labels
        .clone_from(&order.pending_waypoint_labels);
    nav.completed_waypoint_labels
        .clone_from(&order.completed_waypoint_labels);
    nav.queue_for_path_frame = order.queue_for_path_frame;
    locomotor.group_speed_factor = order.group_speed_factor;
    object.orders.ai_attitude = order.ai_attitude;
    nav.final_position = FinalPosition::new(
        Vec3::from_array(order.final_position),
        order.do_final_position,
    );
    object.motion.blocking.ignored_obstacle_id =
        (order.ignored_obstacle_id != 0).then_some(ObjectId(order.ignored_obstacle_id));
    nav.path_extra_distance = order.path_extra_distance;
    object.motion.collision.can_path_through_units = order.can_path_through_units;
    object.orders.last_command_source = order.last_command_source;
    nav.pending_move = order.pending_move.map(Vec3::from_array);
    nav.safe_path_repulsor2 =
        (order.safe_path_repulsor2 != 0).then_some(ObjectId(order.safe_path_repulsor2));
    yielding.move_away_from = (order.move_away_from != 0).then_some(ObjectId(order.move_away_from));
    yielding.move_away_from_2 =
        (order.move_away_from_2 != 0).then_some(ObjectId(order.move_away_from_2));
    yielding.move_away_frames = order.move_away_frames;
    yielding.move_away_destination = order.move_away_destination.map(Vec3::from_array);
    locomotor.locomotor_goal_type = match order.locomotor_goal_type {
        1 => crate::game_logic::LocoGoalType::PositionOnPath,
        2 => crate::game_logic::LocoGoalType::PositionExplicit,
        3 => crate::game_logic::LocoGoalType::Angle,
        _ => crate::game_logic::LocoGoalType::None,
    };
    locomotor.locomotor_goal_angle = order.locomotor_goal_angle;
    object.orders.next_mood_check_time = order.next_mood_check_time;
    object.orders.crate_created =
        (order.crate_created != 0).then_some(ObjectId(order.crate_created));
    locomotor.desired_speed = order.desired_speed;
}

fn persist_pending_path(req: &PendingHostPath) -> PendingPathPersist {
    PendingPathPersist {
        start: req.start.to_array(),
        destination: req.destination.to_array(),
        waypoints: req.waypoints.iter().map(Vec3::to_array).collect(),
        aircraft: req.aircraft,
        surfaces: req.surfaces,
        is_crusher: req.is_crusher,
        ignore_obstacle: req.ignore_obstacle.map(|id| id.0).unwrap_or(0),
    }
}

fn restore_pending_path(unit_id: ObjectId, persist: &PendingPathPersist) -> PendingHostPath {
    PendingHostPath {
        unit_id,
        start: Vec3::from_array(persist.start),
        destination: Vec3::from_array(persist.destination),
        waypoints: persist
            .waypoints
            .iter()
            .copied()
            .map(Vec3::from_array)
            .collect(),
        follow_path_appends: Vec::new(),
        aircraft: persist.aircraft,
        surfaces: persist.surfaces,
        is_crusher: persist.is_crusher,
        ignore_obstacle: (persist.ignore_obstacle != 0)
            .then_some(ObjectId(persist.ignore_obstacle)),
        adjust_destinations: true,
    }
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
    let terrain_owner = game_logic.services.world_services.terrain();
    let prepared = {
        let terrain = terrain_owner
            .read()
            .map_err(|_| SaveLoadError::Corrupted("TMAI receiving Terrain unavailable".into()))?;
        prepare(
            Some(&record),
            |id| game_logic.host_object(id).is_some(),
            terrain.waypoints(),
        )?
    };
    apply_prepared(prepared, game_logic)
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
        // Queue the newer actor first. Archive order is by ID, service order
        // is FIFO, and a retired actor in between must not come back on load.
        let first = source
            .create_object("Ranger", Team::USA, Vec3::X * 18.0)
            .unwrap();
        let appended = Vec3::new(105.0, 0.0, 30.0);
        let request = PendingHostPath {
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
        };
        source.restore_pending_host_paths([
            PendingHostPath {
                unit_id: first,
                follow_path_appends: vec![appended],
                ..request.clone()
            },
            PendingHostPath {
                unit_id: ObjectId(9000),
                ..request.clone()
            },
            request,
        ]);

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
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].unit_id, first);
        assert_eq!(queued[0].follow_path_appends, [appended]);
        assert!(queued[1].follow_path_appends.is_empty());
        assert_eq!(queued[1].unit_id, id);
        assert_eq!(queued[1].destination, dest);
        assert_eq!(queued[1].waypoints, via);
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
            apply_prepared(None, &mut source).unwrap();
            let actor = source.host_object_mut(id).unwrap();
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
