//! Ordered path requests and per-frame search scheduling for a receiving world.

use generals_game_domain::ObjectId;
use glam::Vec3;
use std::collections::{HashMap, VecDeque};

/// Original Pathfinder ring size (AIPathfind.h).
pub const PATHFIND_QUEUE_LEN: usize = 512;
/// C++ reserves one ring slot to distinguish an empty queue from a full one.
pub const MAX_PENDING_PATH_REQUESTS: usize = PATHFIND_QUEUE_LEN - 1;
/// Modern rules lead armies: nobody's order is dropped for want of a slot.
pub const MODERN_PENDING_PATH_REQUESTS: usize = 1 << 16;
/// Original per-frame search budget (AIPathfind.cpp).
pub const PATHFIND_CELLS_PER_FRAME: usize = 5000;
const ZONE_UPDATE_FREQUENCY: u64 = 300;
// Scans beat building a hash index for ordinary selections on the host.
const LINEAR_QUEUE_LIMIT: usize = 64;

/// Detached path request view used at admission, dispatch, and save/load.
/// The live queue retains only its ID and transitional route continuation.
#[derive(Debug, Clone)]
pub struct PathRequest {
    pub unit_id: ObjectId,
    pub start: Vec3,
    pub destination: Vec3,
    pub waypoints: Vec<Vec3>,
    /// FollowPath orders admitted while this first search is still pending.
    /// They are handed to the actor after the search finishes, in order.
    pub follow_path_appends: Vec<Vec3>,
    pub aircraft: bool,
    pub surfaces: u32,
    /// C++ `obj->getCrusherLevel() > 0` (AIPathfind.cpp:8170).
    pub is_crusher: bool,
    /// C++ `AIUpdateInterface::ignoreObstacle` (DozerAIUpdate.cpp:210).
    pub ignore_obstacle: Option<ObjectId>,
    /// Actor's destination-adjustment setting at observation time.
    pub adjust_destinations: bool,
}

/// Queue-owned ordering and transitional route data. Search inputs belong to
/// the actor and are observed when its ID is dispatched.
#[derive(Debug, Clone)]
pub struct QueuedPath {
    pub unit_id: ObjectId,
    pub waypoints: Vec<Vec3>,
    pub follow_path_appends: Vec<Vec3>,
}

impl From<PathRequest> for QueuedPath {
    fn from(request: PathRequest) -> Self {
        Self {
            unit_id: request.unit_id,
            waypoints: request.waypoints,
            follow_path_appends: request.follow_path_appends,
        }
    }
}

/// The receiving world's path queue, search budget and zone rebuild schedule.
#[derive(Debug)]
pub struct PathSchedule {
    requests: VecDeque<QueuedPath>,
    // Absolute ordinals keep replacements O(1) even as the front advances.
    // Only the deque dictates execution and serialization order.
    positions: HashMap<ObjectId, usize>,
    head: usize,
    logic_frame: u64,
    next_zone_rebuild: u64,
    cells_allocated: i32,
    cell_budget: i32,
    most_pending: usize,
}

impl Default for PathSchedule {
    fn default() -> Self {
        Self {
            requests: VecDeque::new(),
            positions: HashMap::new(),
            head: 0,
            logic_frame: 0,
            next_zone_rebuild: u64::MAX,
            cells_allocated: 0,
            cell_budget: PATHFIND_CELLS_PER_FRAME as i32,
            most_pending: MAX_PENDING_PATH_REQUESTS,
        }
    }
}

impl PathSchedule {
    pub fn logic_frame(&self) -> u64 {
        self.logic_frame
    }

    pub fn note_logic_frame(&mut self, frame: u64) {
        self.logic_frame = frame;
    }

    /// C++ PathfindZoneManager::markZonesDirty coalesces later changes at the
    /// earliest deadline. Fresh maps first rebuild on frame two.
    pub fn mark_zones_dirty(&mut self) {
        if self.logic_frame < 2 {
            self.next_zone_rebuild = 2;
            return;
        }
        self.next_zone_rebuild = self
            .next_zone_rebuild
            .min(self.logic_frame + ZONE_UPDATE_FREQUENCY);
    }

    /// A due rebuild uses the queue phase for this frame.
    pub fn calculate_zones_if_due(&mut self, rebuild: impl FnOnce()) -> bool {
        if self.next_zone_rebuild > self.logic_frame {
            return false;
        }
        rebuild();
        self.clear_zone_deadline();
        true
    }

    pub fn clear_zone_deadline(&mut self) {
        self.next_zone_rebuild = u64::MAX;
    }

    pub fn begin_frame(&mut self) {
        self.cells_allocated = 0;
    }

    pub fn budget_remaining(&self) -> bool {
        self.cells_allocated < self.cell_budget
    }

    pub fn charge(&mut self, cells: usize) {
        self.cells_allocated = self
            .cells_allocated
            .saturating_add(cells.min(i32::MAX as usize) as i32);
    }

    pub fn set_cell_budget(&mut self, cells: i32) {
        self.cell_budget = cells.max(1);
    }

    /// The original drops every order beyond its 511 slots.
    pub fn lead_armies(&mut self, modern: bool) {
        self.most_pending = if modern { MODERN_PENDING_PATH_REQUESTS } else { MAX_PENDING_PATH_REQUESTS };
    }

    pub fn cells_allocated(&self) -> i32 {
        self.cells_allocated
    }

    /// A new order replaces the stored continuation in place. AI request
    /// inputs are observed on dispatch, as in Pathfinder::queueForPath.
    pub fn queue(&mut self, request: PathRequest) -> bool {
        self.admit(request, true)
    }

    /// A retry preserves any continuation already queued for this actor.
    pub fn queue_retry(&mut self, request: PathRequest) -> bool {
        self.admit(request, false)
    }

    fn admit(&mut self, request: PathRequest, replace: bool) -> bool {
        // Avoid hashing ordinary selections. Build the index only
        // for a burst, then keep it until the last request is dispatched.
        if let Some(existing) = self.pending_mut(request.unit_id) {
            if replace {
                *existing = request.into();
            }
            return true;
        }
        if self.requests.len() >= self.most_pending {
            return false;
        }
        if self.positions.is_empty() && self.requests.len() == LINEAR_QUEUE_LIMIT {
            self.positions.extend(
                self.requests
                    .iter()
                    .enumerate()
                    .map(|(i, r)| (r.unit_id, self.head.wrapping_add(i))),
            );
        }
        if !self.positions.is_empty() {
            self.positions
                .insert(request.unit_id, self.head.wrapping_add(self.requests.len()));
        }
        self.requests.push_back(request.into());
        true
    }

    fn pending_mut(&mut self, unit: ObjectId) -> Option<&mut QueuedPath> {
        if self.positions.is_empty() {
            return self.requests.iter_mut().find(|entry| entry.unit_id == unit);
        }
        let index = self.positions.get(&unit)?.wrapping_sub(self.head);
        self.requests.get_mut(index)
    }

    pub fn append_follow_path(&mut self, unit: ObjectId, goal: Vec3) -> bool {
        let Some(request) = self.pending_mut(unit) else {
            return false;
        };
        request.follow_path_appends.push(goal);
        true
    }

    pub fn pop(&mut self) -> Option<QueuedPath> {
        let request = self.requests.pop_front()?;
        if !self.positions.is_empty() {
            self.positions.remove(&request.unit_id);
            self.head = self.head.wrapping_add(1);
        }
        Some(request)
    }

    pub fn drain(&mut self) -> impl Iterator<Item = QueuedPath> + '_ {
        self.positions.clear();
        self.requests.drain(..)
    }

    pub fn clear_requests(&mut self) {
        self.positions.clear();
        self.requests.clear();
    }

    pub fn request_count(&self) -> usize {
        self.requests.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &QueuedPath> {
        self.requests.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u32) -> PathRequest {
        PathRequest {
            unit_id: ObjectId(id),
            start: Vec3::ZERO,
            destination: Vec3::X,
            waypoints: vec![],
            follow_path_appends: vec![],
            aircraft: false,
            surfaces: 1,
            is_crusher: false,
            ignore_obstacle: None,
            adjust_destinations: true,
        }
    }

    #[test]
    fn burst_replacements_preserve_fifo_retries_and_appends() {
        let mut q = PathSchedule {
            head: usize::MAX - 3,
            ..Default::default()
        };
        for id in 1..=MAX_PENDING_PATH_REQUESTS as u32 {
            assert!(q.queue(request(id)));
        }
        assert!(!q.queue(request(999)));
        assert!(q.queue(request(21)));
        for id in 1..20 {
            assert_eq!(q.pop().unwrap().unit_id, ObjectId(id));
        }
        assert!(q.queue(request(1)));
        assert!(q.append_follow_path(ObjectId(20), Vec3::Z));
        assert!(q.queue_retry(request(20)));
        assert_eq!(q.pop().unwrap().follow_path_appends, [Vec3::Z]);
        assert!(q.append_follow_path(ObjectId(21), Vec3::Z));
        assert!(q.queue(request(21)));
        assert!(q.pop().unwrap().follow_path_appends.is_empty());
        assert_eq!(q.drain().last().unwrap().unit_id, ObjectId(1));
        assert!(q.positions.is_empty());
        for id in 1..=LINEAR_QUEUE_LIMIT as u32 + 1 {
            assert!(q.queue(request(id)));
        }
        q.clear_requests();
        assert!(!q.append_follow_path(ObjectId(1), Vec3::X));
        assert!(q.queue(request(1)));
        assert_eq!(q.pop().unwrap().unit_id, ObjectId(1));
    }
}
