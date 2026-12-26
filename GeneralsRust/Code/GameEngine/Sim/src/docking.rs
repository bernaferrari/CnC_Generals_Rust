//! Per-world C++ DockUpdate approach slots and AIDock clearance transitions.

use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use generals_game_domain::ObjectId;
use glam::{Vec3, Vec3Swizzles};
use std::collections::HashMap;

/// C++ RepairDockUpdate's cached docker ID and rate for the current repair.
/// Completing a repair clears the ID but leaves the rate intact for Xfer.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct RepairDockCache {
    pub last_repair: Option<ObjectId>,
    pub health_per_frame: f32,
}

impl RepairDockCache {
    pub fn rate_for(
        &mut self,
        docker: ObjectId,
        maximum: f32,
        current: f32,
        frames_for_full_heal: impl FnOnce() -> Option<f32>,
    ) -> f32 {
        if self.last_repair.is_none() {
            let Some(frames) = frames_for_full_heal() else {
                return 0.0;
            };
            self.last_repair = Some(docker);
            self.health_per_frame = (maximum - current) / frames;
        }
        self.health_per_frame
    }
}

/// Approach reservations for every dock in a simulation instance.
/// The world supplies cancellation epochs and retains each active docker.
#[derive(Debug, Clone, Default)]
pub struct DockApproachQueues {
    queues: FxHashMap<ObjectId, DockApproachQueue>,
    observed_cancel_epochs: FxHashMap<ObjectId, u64>,
    pending_cancel_effects: FxHashSet<(ObjectId, ObjectId)>,
}

impl DockApproachQueues {
    /// C++ `DockUpdate::reserveApproachPosition` + `update` promote first arriver.
    /// Returns `PathTo` until the docker reaches its `DockWaiting` / boneless slot.
    /// With no Draw answer, keep the cached poses, including poses restored from a save.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        docker_cancel_epoch: u64,
        number_approach_positions: i32,
        docker_alive: bool,
        current_active: Option<ObjectId>,
        current_active_alive: bool,
        docker_pos: Vec3,
        dock_pos: Vec3,
        dock_major_radius: f32,
        waiting_bones: Option<&[Vec3]>,
        current_frame: u32,
        crippled: bool,
        arrival: DockApproachArrival,
        is_alive: impl FnMut(ObjectId) -> bool,
        mut has_active_owner: impl FnMut(ObjectId) -> bool,
    ) -> DockApproachTick {
        let queue = self
            .queues
            .entry(dock_id)
            .or_insert_with(|| DockApproachQueue::new(number_approach_positions));
        let mut prev_stack = [ObjectId(0); 16];
        let mut prev_len = 0usize;
        let mut prev_overflow: Vec<ObjectId> = Vec::new();
        for owner in queue.owned_dockers() {
            if prev_len < prev_stack.len() {
                prev_stack[prev_len] = owner;
                prev_len += 1;
            } else {
                prev_overflow.push(owner);
            }
        }
        let result = tick_dock_approach(
            queue,
            docker_id,
            docker_alive,
            current_active,
            current_active_alive,
            docker_pos,
            dock_pos,
            dock_major_radius,
            waiting_bones,
            current_frame,
            crippled,
            arrival,
            is_alive,
        );
        for &previous in prev_stack[..prev_len].iter().chain(prev_overflow.iter()) {
            let still_owned = self
                .queues
                .get(&dock_id)
                .is_some_and(|q| q.owned_dockers().any(|id| id == previous));
            if !still_owned {
                self.forget_if_unowned(previous, has_active_owner(previous));
            }
        }
        if matches!(&result, DockApproachTick::ClearToAct) {
            // C++ onEnterReached releases its approach slot but keeps
            // DockUpdate::m_activeDocker until onExitReached. The canonical
            // active owner lives on the receiving dock Object; retain only
            // its cancellation epoch here, not a second active-owner map.
            self.observed_cancel_epochs
                .insert(docker_id, docker_cancel_epoch);
        } else if let Some(stale) = current_active.filter(|_| !current_active_alive) {
            self.forget_if_unowned(stale, has_active_owner(stale));
        }
        if self
            .queues
            .get(&dock_id)
            .is_some_and(|q| q.owned_dockers().any(|id| id == docker_id))
        {
            self.observed_cancel_epochs
                .insert(docker_id, docker_cancel_epoch);
        }
        result
    }

    pub fn on_enter_reached(&mut self, dock_id: ObjectId, docker_id: ObjectId) {
        if let Some(queue) = self.queues.get_mut(&dock_id) {
            queue.on_enter_reached(docker_id);
        }
    }
    pub fn on_approach_reached(&mut self, dock_id: ObjectId, docker_id: ObjectId) {
        if let Some(queue) = self.queues.get_mut(&dock_id) {
            queue.on_approach_reached(docker_id);
        }
    }
    pub fn owns_approach(&self, dock_id: ObjectId, docker_id: ObjectId) -> bool {
        self.queues
            .get(&dock_id)
            .is_some_and(|queue| queue.index_of(docker_id).is_some())
    }

    pub fn cancel_dock(&mut self, dock_id: ObjectId, docker_id: ObjectId, active_elsewhere: bool) {
        if let Some(queue) = self.queues.get_mut(&dock_id) {
            queue.cancel_docker(docker_id);
        }
        self.pending_cancel_effects.remove(&(dock_id, docker_id));
        self.forget_if_unowned(docker_id, active_elsewhere);
    }

    /// C++ `DockUpdate::cancelDock` for every live queue this docker reserved.
    pub fn cancel_docker(&mut self, docker_id: ObjectId) {
        for queue in self.queues.values_mut() {
            queue.cancel_docker(docker_id);
        }
        self.pending_cancel_effects
            .retain(|(_, active_docker)| *active_docker != docker_id);
        self.observed_cancel_epochs.remove(&docker_id);
    }

    /// A dock module's queue has the same lifetime as its owning Object.
    pub fn remove_dock(
        &mut self,
        dock_id: ObjectId,
        removed_active_docker: Option<ObjectId>,
        active_elsewhere: &[ObjectId],
    ) {
        let mut owners: Vec<_> = self
            .queues
            .remove(&dock_id)
            .into_iter()
            .flat_map(|queue| queue.owned_dockers().collect::<Vec<_>>())
            .collect();
        if let Some(active) = removed_active_docker
            && !owners.contains(&active)
        {
            owners.push(active);
        }
        for owner in owners {
            self.forget_if_unowned(owner, active_elsewhere.contains(&owner));
        }
    }

    /// Reconcile only tracked docker IDs. The owner resolves canonical active
    /// dock Objects lazily, and only for epochs that actually changed.
    pub fn reconcile_cancel_epochs(
        &mut self,
        current_epochs: &[(ObjectId, Option<u64>)],
        mut active_docks_for_docker: impl FnMut(ObjectId) -> Vec<ObjectId>,
    ) {
        for &(docker_id, current) in current_epochs {
            let Some(previous) = self.observed_cancel_epochs.get(&docker_id).copied() else {
                continue;
            };
            if current != Some(previous) {
                let active_docks = active_docks_for_docker(docker_id);
                self.reconcile_cancelled_docker(docker_id, &active_docks);
            }
        }
    }

    pub fn reconcile_dock_cancel_epochs(
        &mut self,
        current_epochs: &[(ObjectId, Option<u64>)],
        mut active_docks_for_docker: impl FnMut(ObjectId) -> Vec<ObjectId>,
    ) {
        let changed: Vec<_> = current_epochs
            .iter()
            .filter_map(|&(docker_id, current)| {
                self.observed_cancel_epochs
                    .get(&docker_id)
                    .is_some_and(|previous| current != Some(*previous))
                    .then_some(docker_id)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        // C++ cancelDock releases this docker from every dock module. Once a
        // referenced dock notices the callback epoch, remove it world-wide.
        for docker_id in changed {
            let active_docks = active_docks_for_docker(docker_id);
            self.reconcile_cancelled_docker(docker_id, &active_docks);
        }
    }

    pub fn tracked_docker_ids_for_dock(
        &self,
        dock_id: ObjectId,
        active_docker: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self
            .queues
            .get(&dock_id)
            .into_iter()
            .flat_map(DockApproachQueue::owned_dockers)
            .collect();
        if let Some(active) = active_docker
            && !ids.contains(&active)
        {
            ids.push(active);
        }
        ids
    }

    pub fn tracked_docker_ids(&self) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self.observed_cancel_epochs.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Zero-allocation fast check: true iff any tracked docker is missing or
    /// its current cancel epoch differs from the last observed value.
    #[inline]
    pub fn any_cancel_epoch_changed(
        &self,
        mut current_epoch: impl FnMut(ObjectId) -> Option<u64>,
    ) -> bool {
        self.observed_cancel_epochs
            .iter()
            .any(|(&docker_id, &observed)| current_epoch(docker_id) != Some(observed))
    }

    pub fn tracks_docker(&self, docker_id: ObjectId) -> bool {
        self.observed_cancel_epochs.contains_key(&docker_id)
    }

    pub fn has_dock(&self, dock_id: ObjectId) -> bool {
        self.queues.contains_key(&dock_id)
    }

    pub fn is_clear_to_approach(&self, dock_id: ObjectId, docker_id: ObjectId) -> bool {
        self.queues
            .get(&dock_id)
            .map(|queue| queue.is_clear_to_approach(docker_id))
            .unwrap_or(true)
    }

    pub fn clear(&mut self) {
        self.queues.clear();
        self.observed_cancel_epochs.clear();
        self.pending_cancel_effects.clear();
    }

    pub fn track_restored_active_docker(&mut self, docker_id: ObjectId, docker_cancel_epoch: u64) {
        self.observed_cancel_epochs
            .insert(docker_id, docker_cancel_epoch);
    }

    pub fn take_pending_cancel_effects(&mut self) -> Vec<(ObjectId, ObjectId)> {
        let mut pending: Vec<_> = self.pending_cancel_effects.drain().collect();
        pending.sort_by_key(|(dock_id, docker_id)| (dock_id.0, docker_id.0));
        pending
    }

    /// C++ `DockUpdate::xfer` approach-slot vectors for snapshot persist.
    pub fn snapshot(&self) -> Vec<(ObjectId, DockApproachQueue)> {
        let mut entries: Vec<_> = self
            .queues
            .iter()
            .map(|(id, queue)| (*id, queue.clone()))
            .collect();
        entries.sort_by_key(|(id, _)| id.0);
        entries
    }

    /// Restore this world's module queues and seed callback epochs from its
    /// already-admitted objects, without touching another world's store.
    pub fn restore(
        &mut self,
        entries: Vec<(ObjectId, DockApproachQueue)>,
        object_epochs: &HashMap<ObjectId, u64>,
    ) {
        self.clear();
        for (dock_id, queue) in entries {
            for docker_id in queue.owned_dockers() {
                if let Some(&epoch) = object_epochs.get(&docker_id) {
                    self.observed_cancel_epochs.insert(docker_id, epoch);
                }
            }
            self.queues.insert(dock_id, queue);
        }
    }

    fn forget_if_unowned(&mut self, docker_id: ObjectId, active_elsewhere: bool) {
        if !active_elsewhere
            && !self
                .queues
                .values()
                .any(|queue| queue.index_of(docker_id).is_some())
        {
            self.observed_cancel_epochs.remove(&docker_id);
        }
    }

    fn reconcile_cancelled_docker(&mut self, docker_id: ObjectId, active_docks: &[ObjectId]) {
        // Main supplies this operation-local projection from canonical dock
        // Object fields at the same cancellation-observation boundary.
        for &dock_id in active_docks {
            self.pending_cancel_effects.insert((dock_id, docker_id));
        }
        for queue in self.queues.values_mut() {
            queue.cancel_docker(docker_id);
        }
        self.observed_cancel_epochs.remove(&docker_id);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum DockApproachArrival {
    /// Enhanced supply docks accept the reserved spot or a nearby hull in the ground plane.
    Alongside(f32),
    /// A helicopter over a free dock, within this planar distance. The marked
    /// places around it are only for waiting while another one unloads.
    Overhead(f32),
    AtPosition,
    AtCruiseHeight,
    Railed,
}

#[allow(clippy::too_many_arguments)]
fn tick_dock_approach(
    queue: &mut DockApproachQueue,
    docker_id: ObjectId,
    docker_alive: bool,
    current_active: Option<ObjectId>,
    current_active_alive: bool,
    docker_pos: Vec3,
    dock_pos: Vec3,
    dock_major_radius: f32,
    waiting_bones: Option<&[Vec3]>,
    current_frame: u32,
    crippled: bool,
    arrival: DockApproachArrival,
    is_alive: impl FnMut(ObjectId) -> bool,
) -> DockApproachTick {
    queue.evict_dead(is_alive);
    if let Some(bones) = waiting_bones {
        queue.set_waiting_bones(bones.to_vec());
    }
    if !docker_alive {
        queue.cancel_docker(docker_id);
        return DockApproachTick::Blocked;
    }
    if current_active == Some(docker_id) && current_active_alive && !crippled {
        if arrival != DockApproachArrival::Railed {
            queue.on_enter_reached(docker_id);
        }
        queue.clear_wait_started(docker_id);
        return DockApproachTick::ClearToAct;
    }
    if !queue.is_clear_to_approach(docker_id) {
        return DockApproachTick::Blocked;
    }
    let Some(slot) = queue.reserve_approach_position(docker_id) else {
        return DockApproachTick::Blocked;
    };
    let mut goal =
        queue.approach_world_position(slot as usize, docker_pos, dock_pos, dock_major_radius);
    if let DockApproachArrival::Overhead(_) = arrival {
        let free = !current_active_alive && !crippled;
        if free {
            goal = dock_pos;
        } else if docker_pos.xz().distance(goal.xz()) <= DOCK_APPROACH_ARRIVAL_SLOP {
            return DockApproachTick::Blocked;
        }
    }
    let reached = match arrival {
        DockApproachArrival::Railed => queue
            .index_of(docker_id)
            .and_then(|index| queue.reached.get(index as usize))
            .copied()
            .unwrap_or(false),
        DockApproachArrival::AtPosition => docker_pos.distance(goal) <= DOCK_APPROACH_ARRIVAL_SLOP,
        DockApproachArrival::Alongside(reach) => {
            // Supply centers can place DockWaiting outside the footprint,
            // at ground level. A hovering carrier reaches it from above.
            docker_pos.xz().distance(goal.xz()) <= DOCK_APPROACH_ARRIVAL_SLOP
                || docker_pos.xz().distance(dock_pos.xz()) <= reach
        }
        // Never by height: at cruising altitude a distance in space to a spot
        // on the ground stays out of reach for ever.
        DockApproachArrival::Overhead(reach) => {
            !current_active_alive && docker_pos.xz().distance(dock_pos.xz()) <= reach
        }
        // AIUpdateInterface::getLocomotorDistanceToGoal uses a planar
        // flight distance unless the locomotor requires CloseEnoughDist3D.
        DockApproachArrival::AtCruiseHeight => {
            docker_pos.xz().distance(goal.xz()) <= DOCK_APPROACH_ARRIVAL_SLOP
        }
    };
    if !reached {
        queue.clear_wait_started(docker_id);
        return DockApproachTick::PathTo(goal);
    }
    queue.on_approach_reached(docker_id);
    if queue.promote_active(current_active, current_active_alive, crippled) == Some(docker_id) {
        if arrival != DockApproachArrival::Railed {
            queue.on_enter_reached(docker_id);
        }
        queue.clear_wait_started(docker_id);
        DockApproachTick::ClearToAct
    } else if let Some(index) = queue.index_of(docker_id) {
        // C++ AIDockAdvancePositionState: scoot into a freed closer slot.
        if queue.is_clear_to_advance(docker_id, index)
            && let Some(new_index) = queue.advance_approach_position(docker_id, index)
        {
            queue.clear_wait_started(docker_id);
            let goal = queue.approach_world_position(
                new_index as usize,
                docker_pos,
                dock_pos,
                dock_major_radius,
            );
            return DockApproachTick::PathTo(goal);
        }
        if queue.wait_for_clearance_timed_out(docker_id, current_frame) {
            queue.cancel_docker(docker_id);
            DockApproachTick::TimedOut
        } else {
            DockApproachTick::Blocked
        }
    } else if queue.wait_for_clearance_timed_out(docker_id, current_frame) {
        queue.cancel_docker(docker_id);
        DockApproachTick::TimedOut
    } else {
        DockApproachTick::Blocked
    }
}

/// C++ `DYNAMIC_APPROACH_VECTOR_FLAG` (`DockUpdate.h:24`).
pub const DYNAMIC_APPROACH_VECTOR_FLAG: i32 = -1;
/// C++ `DEFAULT_APPROACH_VECTOR_SIZE` (`DockUpdate.h:19`).
const DEFAULT_APPROACH_VECTOR_SIZE: usize = 10;
/// Host arrival slop at a reserved approach point (`PATHFIND_CELL_SIZE_F`).
const DOCK_APPROACH_ARRIVAL_SLOP: f32 = PATHFIND_CELL_SIZE_F;
/// C++ `AIDockWaitForClearanceState` timeout: `30 * LOGICFRAMES_PER_SECOND`.
const WAIT_FOR_CLEARANCE_FRAMES: u32 = 900;

/// C++ `DockUpdate` approach-slot vectors (`m_approachPositionOwners` / `Reached`).
#[derive(Debug, Clone)]
pub struct DockApproachQueue {
    /// C++ `m_numberApproachPositions` (`-1` = dynamic / boneless infinite).
    pub number_approach_positions: i32,
    /// C++ `m_numberApproachPositionBones` (`0` = boneless bias).
    pub number_approach_position_bones: i32,
    /// `DockWaiting` positions in the owning adapter's coordinate space, one per authored bone.
    pub waiting_bones: Vec<Vec3>,
    pub owners: Vec<Option<ObjectId>>,
    pub reached: Vec<bool>,
    /// C++ `AIDockWaitForClearanceState::m_enterFrame` per reserved docker.
    pub wait_started: HashMap<ObjectId, u32>,
}

impl DockApproachQueue {
    pub fn new(number_approach_positions: i32) -> Self {
        let len = if number_approach_positions == DYNAMIC_APPROACH_VECTOR_FLAG {
            DEFAULT_APPROACH_VECTOR_SIZE
        } else {
            number_approach_positions.max(0) as usize
        };
        Self {
            number_approach_positions,
            number_approach_position_bones: 0,
            waiting_bones: Vec::new(),
            owners: vec![None; len],
            reached: vec![false; len],
            wait_started: HashMap::new(),
        }
    }

    /// Install pristine `DockWaiting` bones. Empty keeps the boneless bias path.
    pub fn set_waiting_bones(&mut self, bones: Vec<Vec3>) {
        self.waiting_bones = bones;
        self.number_approach_position_bones = self.waiting_bones.len() as i32;
    }

    pub fn evict_dead(&mut self, mut is_alive: impl FnMut(ObjectId) -> bool) {
        for (owner, reached) in self.owners.iter_mut().zip(self.reached.iter_mut()) {
            if owner.is_some_and(|id| !is_alive(id)) {
                if let Some(id) = *owner {
                    self.wait_started.remove(&id);
                }
                *owner = None;
                *reached = false;
            }
        }
    }

    /// C++ `DockUpdate::isClearToApproach`.
    pub fn is_clear_to_approach(&self, docker: ObjectId) -> bool {
        if self.number_approach_positions == DYNAMIC_APPROACH_VECTOR_FLAG {
            return true;
        }
        self.owners
            .iter()
            .any(|owner| owner.is_none() || *owner == Some(docker))
    }

    pub fn owned_dockers(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.owners.iter().flatten().copied()
    }

    /// Reserve a slot for a host tick, reusing this docker's existing slot.
    pub fn reserve_approach_position(&mut self, docker: ObjectId) -> Option<i32> {
        if let Some(index) = self.index_of(docker) {
            return Some(index);
        }
        let index = self.reserve_approach_in_slot_order(docker)?;
        self.reached[index] = false;
        Some(index as i32)
    }

    /// C++ `DockUpdate::reserveApproachPosition` uses the first slot that is
    /// either vacant or already owned by the docker.
    pub fn reserve_approach_in_slot_order(&mut self, docker: ObjectId) -> Option<usize> {
        if let Some(index) = self
            .owners
            .iter()
            .position(|owner| owner.is_none() || *owner == Some(docker))
        {
            self.owners[index] = Some(docker);
            return Some(index);
        }
        if self.number_approach_positions == DYNAMIC_APPROACH_VECTOR_FLAG {
            let index = self.owners.len();
            self.owners.push(Some(docker));
            self.reached.push(false);
            return Some(index);
        }
        None
    }

    /// Advance a host docker when it still owns the supplied slot.
    pub fn advance_approach_position(&mut self, docker: ObjectId, index: i32) -> Option<i32> {
        if self.owners.get(index as usize) != Some(&Some(docker)) {
            return None;
        }
        self.advance_into_previous_slot(docker, index)
    }

    /// C++ `DockUpdate::advanceApproachPosition` uses the previous vacancy.
    pub fn advance_into_previous_slot(&mut self, docker: ObjectId, index: i32) -> Option<i32> {
        let index = usize::try_from(index).ok()?;
        let previous = index.checked_sub(1)?;
        if index >= self.owners.len() || self.owners[previous].is_some() {
            return None;
        }
        self.owners[previous] = Some(docker);
        self.reached[previous] = false;
        self.owners[index] = None;
        self.reached[index] = false;
        Some(previous as i32)
    }

    /// C++ `DockUpdate::isClearToAdvance`.
    pub fn is_clear_to_advance(&self, docker: ObjectId, index: i32) -> bool {
        if index <= 0 {
            return false;
        }
        let i = index as usize;
        let correct = self.owners.get(i) == Some(&Some(docker));
        let reached = self.reached.get(i).copied().unwrap_or(false);
        let next_free = self.owners.get(i - 1) == Some(&None);
        correct && reached && next_free
    }

    /// C++ `DockUpdate::onApproachReached`.
    pub fn on_approach_reached(&mut self, docker: ObjectId) {
        if let Some(index) = self.index_of(docker)
            && let Some(reached) = self.reached.get_mut(index as usize)
        {
            *reached = true;
        }
    }

    /// C++ `onEnterReached` — free the approach slot so the line can advance.
    pub fn on_enter_reached(&mut self, docker: ObjectId) {
        if let Some(index) = self.index_of(docker) {
            let i = index as usize;
            if let Some(owner) = self.owners.get_mut(i) {
                *owner = None;
            }
            if let Some(reached) = self.reached.get_mut(i) {
                *reached = false;
            }
        }
    }

    /// C++ `DockUpdate::cancelDock` slot half.
    pub fn cancel_docker(&mut self, docker: ObjectId) {
        for (owner, reached) in self.owners.iter_mut().zip(self.reached.iter_mut()) {
            if *owner == Some(docker) {
                *owner = None;
                *reached = false;
            }
        }
        self.wait_started.remove(&docker);
    }

    pub fn clear_wait_started(&mut self, docker: ObjectId) {
        self.wait_started.remove(&docker);
    }

    /// C++ `AIDockWaitForClearanceState::update` 30s deadline.
    pub fn wait_for_clearance_timed_out(&mut self, docker: ObjectId, current_frame: u32) -> bool {
        let start = *self.wait_started.entry(docker).or_insert(current_frame);
        current_frame.saturating_sub(start) >= WAIT_FOR_CLEARANCE_FRAMES
    }

    /// C++ `DockUpdate::computeApproachPosition`.
    pub fn approach_world_position(
        &self,
        slot: usize,
        docker_pos: Vec3,
        dock_pos: Vec3,
        dock_major_radius: f32,
    ) -> Vec3 {
        if self.number_approach_position_bones > 0 {
            return self.waiting_bones.get(slot).copied().unwrap_or(dock_pos);
        }
        let mut offset = docker_pos - dock_pos;
        if offset.length_squared() > 0.0001 {
            offset = offset.normalize() * (dock_major_radius.max(0.0) * 0.5);
        }
        dock_pos + offset
    }

    pub fn index_of(&self, docker: ObjectId) -> Option<i32> {
        self.owners
            .iter()
            .position(|owner| *owner == Some(docker))
            .map(|i| i as i32)
    }

    /// C++ `DockUpdate::update` — first arrived docker becomes `m_activeDocker`.
    pub fn promote_active(
        &self,
        current_active: Option<ObjectId>,
        current_active_alive: bool,
        crippled: bool,
    ) -> Option<ObjectId> {
        if current_active.is_some() && current_active_alive {
            return current_active;
        }
        if crippled {
            return None;
        }
        for (reached, owner) in self.reached.iter().zip(self.owners.iter()) {
            if *reached {
                return *owner;
            }
        }
        None
    }
}

/// Result of one live `AIDock` tick against a host dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockApproachTick {
    /// Queue full, or waiting for the docker ahead. Do not act at the center.
    Blocked,
    /// Path to this reserved approach / enter point.
    PathTo(Vec3),
    /// C++ `isClearToEnter` — this docker is `m_activeDocker` and may act.
    ClearToAct,
    /// C++ `AIDockWaitForClearanceState` 30s failure — reservation cancelled.
    TimedOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_slot_scan_uses_an_earlier_vacancy_before_a_later_owned_slot() {
        let mut queue = DockApproachQueue::new(2);
        let front = ObjectId(10);
        let rear = ObjectId(11);
        assert_eq!(queue.reserve_approach_in_slot_order(front), Some(0));
        assert_eq!(queue.reserve_approach_in_slot_order(rear), Some(1));
        queue.on_enter_reached(front);

        assert_eq!(queue.reserve_approach_position(rear), Some(1));
        assert_eq!(queue.reserve_approach_in_slot_order(rear), Some(0));
        assert_eq!(queue.owners, [Some(rear), Some(rear)]);
        queue.on_approach_reached(rear);
        assert_eq!(queue.reached, [true, false]);
        assert_eq!(queue.promote_active(None, false, false), Some(rear));
        queue.cancel_docker(rear);
        assert_eq!(queue.owners, [None, None]);
        assert_eq!(queue.reached, [false, false]);
    }

    #[test]
    fn promote_active_never_assigns_when_crippled() {
        let mut q = DockApproachQueue::new(5);
        let docker = ObjectId(11);
        assert_eq!(q.reserve_approach_position(docker), Some(0));
        q.on_approach_reached(docker);
        assert_eq!(q.promote_active(None, false, false), Some(docker));
        assert_eq!(q.promote_active(None, false, true), None);
    }

    #[test]
    fn crippled_warehouse_never_clears_to_act() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(21);
        let a = ObjectId(22);
        let bone = Vec3::new(10.0, 0.0, 0.0);
        let tick = queues.tick(
            dock,
            a,
            0,
            5,
            true,
            None,
            false,
            bone,
            Vec3::ZERO,
            20.0,
            Some(&[bone]),
            0,
            true,
            DockApproachArrival::AtPosition,
            |_| true,
            |_| false,
        );
        assert_eq!(tick, DockApproachTick::Blocked);
    }

    #[test]
    fn evict_dead_clears_ghost_reservation() {
        let mut q = DockApproachQueue::new(5);
        let ghost = ObjectId(9);
        assert_eq!(q.reserve_approach_position(ghost), Some(0));
        q.on_approach_reached(ghost);
        q.evict_dead(|_| true);
        assert_eq!(
            q.owners[0],
            Some(ghost),
            "alive predicate must keep the slot"
        );
        q.evict_dead(|_| false);
        assert_eq!(q.owners[0], None);
        assert!(!q.reached[0]);
        assert!(q.promote_active(None, false, false).is_none());
    }

    #[test]
    fn waiting_bones_drive_path_to_not_instant_act() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(1);
        let a = ObjectId(2);
        let bone = Vec3::new(40.0, 0.0, 0.0);
        let tick = queues.tick(
            dock,
            a,
            0,
            5,
            true,
            None,
            false,
            Vec3::new(200.0, 0.0, 0.0),
            Vec3::ZERO,
            20.0,
            Some(&[bone]),
            0,
            false,
            DockApproachArrival::AtPosition,
            |_| true,
            |_| false,
        );
        assert_eq!(tick, DockApproachTick::PathTo(bone));
        let arrived = queues.tick(
            dock,
            a,
            0,
            5,
            true,
            None,
            false,
            bone,
            Vec3::ZERO,
            20.0,
            None,
            1,
            false,
            DockApproachArrival::AtPosition,
            |_| true,
            |_| false,
        );
        assert_eq!(arrived, DockApproachTick::ClearToAct);
    }

    #[test]
    fn evicting_queue_slot_preserves_epoch_for_docker_active_at_another_dock() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(30);
        let active_dock = ObjectId(31);
        let former_waiter = ObjectId(32);
        let new_waiter = ObjectId(33);
        let point = Vec3::ZERO;

        assert_eq!(
            queues.tick(
                dock,
                former_waiter,
                7,
                2,
                true,
                None,
                false,
                Vec3::new(100.0, 0.0, 0.0),
                point,
                20.0,
                Some(&[point]),
                0,
                false,
                DockApproachArrival::AtPosition,
                |_| true,
                |_| false,
            ),
            DockApproachTick::PathTo(point)
        );
        assert!(queues.tracks_docker(former_waiter));

        // The former waiter is no longer live in this queue, but the receiving
        // owner's canonical dock fields still identify it as active elsewhere.
        let result = queues.tick(
            dock,
            new_waiter,
            2,
            2,
            true,
            None,
            false,
            point,
            point,
            20.0,
            Some(&[point]),
            1,
            false,
            DockApproachArrival::AtPosition,
            |id| id == new_waiter,
            |id| id == former_waiter,
        );
        assert_eq!(result, DockApproachTick::ClearToAct);
        assert!(queues.tracks_docker(former_waiter));

        queues.reconcile_cancel_epochs(&[(former_waiter, None)], |_| vec![active_dock]);
        assert_eq!(
            queues.take_pending_cancel_effects(),
            vec![(active_dock, former_waiter)]
        );
    }

    #[test]
    fn active_identity_is_observed_from_dock_owner_after_approach_slot_frees() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(31);
        let docker = ObjectId(32);
        let point = Vec3::ZERO;
        assert_eq!(
            queues.tick(
                dock,
                docker,
                4,
                1,
                true,
                None,
                false,
                point,
                point,
                20.0,
                Some(&[point]),
                10,
                false,
                DockApproachArrival::AtPosition,
                |_| true,
                |_| false,
            ),
            DockApproachTick::ClearToAct
        );
        assert_eq!(queues.queues[&dock].owners, vec![None]);
        assert!(queues.tracked_docker_ids().contains(&docker));

        // The receiving GameLogic supplies the canonical Object field here at
        // its existing cancellation observation point, matching C++ where the
        // approach slot is released but DockUpdate::m_activeDocker remains.
        queues.reconcile_cancel_epochs(&[(docker, None)], |_| vec![dock]);
        assert_eq!(queues.take_pending_cancel_effects(), vec![(dock, docker)]);
        assert!(!queues.tracks_docker(docker));
    }

    #[test]
    fn boneless_bias_is_half_major_radius_toward_docker() {
        let q = DockApproachQueue::new(5);
        let goal = q.approach_world_position(0, Vec3::new(100.0, 0.0, 0.0), Vec3::ZERO, 40.0);
        assert!((goal.x - 20.0).abs() < 0.01);
        assert!(goal.z.abs() < 0.01);
    }

    #[test]
    fn wait_for_clearance_times_out_after_900_frames() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(3);
        let a = ObjectId(4);
        let b = ObjectId(5);
        let bone_a = Vec3::new(10.0, 0.0, 0.0);
        let bone_b = Vec3::new(20.0, 0.0, 0.0);
        assert_eq!(
            queues.tick(
                dock,
                a,
                0,
                5,
                true,
                None,
                false,
                bone_a,
                Vec3::ZERO,
                10.0,
                Some(&[bone_a, bone_b]),
                0,
                false,
                DockApproachArrival::AtPosition,
                |_| true,
                |_| false,
            ),
            DockApproachTick::ClearToAct
        );
        assert_eq!(
            queues.tick(
                dock,
                b,
                0,
                5,
                true,
                Some(a),
                true,
                bone_b,
                Vec3::ZERO,
                10.0,
                Some(&[bone_a, bone_b]),
                10,
                false,
                DockApproachArrival::AtPosition,
                |_| true,
                |_| false,
            ),
            DockApproachTick::Blocked
        );
        assert_eq!(
            queues.tick(
                dock,
                b,
                0,
                5,
                true,
                Some(a),
                true,
                bone_b,
                Vec3::ZERO,
                10.0,
                Some(&[bone_a, bone_b]),
                10 + WAIT_FOR_CLEARANCE_FRAMES,
                false,
                DockApproachArrival::AtPosition,
                |_| true,
                |_| false,
            ),
            DockApproachTick::TimedOut
        );
        assert!(queues.is_clear_to_approach(dock, b));
    }

    #[test]
    fn death_or_retask_cancels_all_reservations() {
        let mut queues = DockApproachQueues::default();
        let dock = ObjectId(6);
        let a = ObjectId(7);
        let _ = queues.tick(
            dock,
            a,
            0,
            5,
            true,
            Some(ObjectId(8)),
            true,
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::ZERO,
            20.0,
            Some(&[]),
            0,
            false,
            DockApproachArrival::AtPosition,
            |_| true,
            |_| false,
        );
        queues.cancel_docker(a);
        assert!(queues.is_clear_to_approach(dock, ObjectId(9)));
    }

    #[test]
    fn tracked_docker_ids_returns_sorted_ids_regardless_of_insert_order() {
        let mut forward = DockApproachQueues::default();
        let mut reverse = DockApproachQueues::default();
        let ids = [42, 7, 19, 3, 100, 12];
        for id in ids {
            forward.track_restored_active_docker(ObjectId(id), 1);
        }
        for id in ids.into_iter().rev() {
            reverse.track_restored_active_docker(ObjectId(id), 1);
        }
        let expected = vec![
            ObjectId(3),
            ObjectId(7),
            ObjectId(12),
            ObjectId(19),
            ObjectId(42),
            ObjectId(100),
        ];
        assert_eq!(forward.tracked_docker_ids(), expected);
        assert_eq!(reverse.tracked_docker_ids(), expected);
    }

    /// A helicopter keeps its height, so it can never stand on the ground
    /// beside the dock. It flies over the dock itself and waits only for
    /// another one that is unloading.
    #[test]
    fn a_helicopter_unloads_from_above_wherever_the_waiting_places_are() {
        let (dock, first, second) = (ObjectId(3), ObjectId(4), ObjectId(5));
        let bones = [Vec3::new(120.0, 0.0, 0.0), Vec3::new(140.0, 0.0, 0.0)];
        let mut queues = DockApproachQueues::default();
        let mut ask = |id, at, active: Option<ObjectId>| {
            queues.tick(dock, id, 0, 2, true, active, active.is_some(), at, Vec3::ZERO, 60.0, Some(&bones), 1, false,
                DockApproachArrival::Overhead(48.0), |_| true, |_| false)
        };
        assert!(matches!(ask(first, Vec3::new(400.0, 100.0, 0.0), None), DockApproachTick::PathTo(goal) if goal == Vec3::ZERO));
        assert!(matches!(ask(first, Vec3::new(40.0, 100.0, 0.0), None), DockApproachTick::ClearToAct));
        let waiting = match ask(second, Vec3::new(400.0, 100.0, 0.0), Some(first)) {
            DockApproachTick::PathTo(goal) => goal,
            other => panic!("{other:?}"),
        };
        assert!(bones.contains(&waiting));
        let above = waiting + Vec3::new(0.0, 100.0, 0.0);
        assert!(matches!(ask(second, above, Some(first)), DockApproachTick::Blocked));
        assert!(matches!(ask(second, above, None), DockApproachTick::PathTo(goal) if goal == Vec3::ZERO));
    }
}
