//! C++ `RailedTransportAIUpdate` and `RailedTransportDockUpdate` per-object
//! runtime state (`RailedTransportAIUpdate.cpp`, `RailedTransportDockUpdate.cpp`).
//!
//! The AI update scans the map once for `<prefix>StartNN`/`<prefix>EndNN`
//! waypoint pairs, parks at the closest end waypoint, and then cycles paths on
//! each execute command; the dock update pulls riders in and pushes them out
//! over several frames. Waypoint lookup, movement, bone transforms, and object
//! birth resolution stay with the host; this module owns the scalar
//! continuation and the exact arithmetic/guards from the source modules.

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

/// C++ `RailedTransportAIUpdate::MAX_WAYPOINT_PATHS`.
pub const RAILED_MAX_WAYPOINT_PATHS: usize = 32;
/// C++ `INVALID_PATH` (`RailedTransportAIUpdate.cpp:17`).
pub const RAILED_INVALID_PATH: i32 = -1;
/// C++ arrival threshold in `RailedTransportAIUpdate::update` (`dist <= 5.0f`).
pub const RAILED_ARRIVE_DISTANCE: f32 = 5.0;
/// C++ `UNLOAD_ALL` (`RailedTransportDockUpdate.cpp:22`).
pub const RAILED_UNLOAD_ALL: i32 = -1;

/// Authored distance and timing for one RailedTransportDockUpdate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailedDockConfig {
    pub pull_frames: u32,
    pub push_frames: u32,
    pub tolerance: f32,
}

impl Default for RailedDockConfig {
    fn default() -> Self {
        Self {
            pull_frames: 0,
            push_frames: 0,
            tolerance: 50.0,
        }
    }
}

impl RailedDockConfig {
    /// The original divides by the authored duration, including zero.
    pub fn pull_per_frame(self, distance: f32) -> f32 {
        distance / self.pull_frames as f32
    }

    pub fn push_per_frame(self, distance: f32) -> f32 {
        distance / self.push_frames as f32
    }
}

/// Effective dock setup after INI overrides and module replacement.
#[derive(Debug, Clone, Copy)]
pub struct RailedDockDefinition {
    pub motion: RailedDockConfig,
    pub approach_positions: i32,
    pub allows_passthrough: bool,
}

/// TransportContain values read by the rail boarding and unloading callbacks.
#[derive(Debug, Clone)]
pub struct RailedContainDefinition {
    pub passengers_in_turret: bool,
    pub armed_riders_upgrade_weapon_set: bool,
    pub exit_bone: String,
    pub go_aggressive_on_exit: bool,
    pub keep_container_velocity_on_exit: bool,
    pub exit_delay: u32,
    pub reset_mood_check_time_on_exit: bool,
    pub orient_like_container_on_exit: bool,
    pub exit_pitch_rate: f32,
}

/// C++ `RailedTransportAIUpdate` instance state owned by one object.
///
/// `paths` is the C++ `m_path[0..m_numPaths]` window: the scan writes valid
/// pairs at their authored index and increments `m_numPaths` per hit, so the
/// `0..m_numPaths` prefix the original iterates can keep zero entries when an
/// early pair is missing. The host's scan reproduces that window exactly;
/// this vector's length is the C++ `m_numPaths`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RailedTransitState {
    /// C++ `RailedTransportAIUpdate::m_inTransit` (ctor `FALSE`).
    #[serde(default)]
    pub in_transit: bool,
    /// C++ `RailedTransportAIUpdate::m_waypointDataLoaded` (ctor `FALSE`).
    #[serde(default)]
    pub waypoint_data_loaded: bool,
    /// C++ `RailedTransportAIUpdate::m_currentPath` (ctor `INVALID_PATH`).
    #[serde(default = "railed_invalid_path")]
    pub current_path: i32,
    /// C++ `m_path[0..m_numPaths]` Start/End waypoint ID pairs.
    #[serde(default)]
    pub paths: Vec<(u32, u32)>,
}

const fn railed_invalid_path() -> i32 {
    RAILED_INVALID_PATH
}

impl Default for RailedTransitState {
    /// C++ `RailedTransportAIUpdate::RailedTransportAIUpdate`: not in transit,
    /// no paths scanned, current path invalid, waypoint data not loaded.
    fn default() -> Self {
        Self {
            in_transit: false,
            waypoint_data_loaded: false,
            current_path: RAILED_INVALID_PATH,
            paths: Vec::new(),
        }
    }
}

impl RailedTransitState {
    /// C++ `m_numPaths`: the iterated window length, not the array capacity.
    pub fn num_paths(&self) -> i32 {
        self.paths.len() as i32
    }

    /// C++ `update` initial-position gate:
    /// `m_currentPath == INVALID_PATH && m_numPaths > 0`.
    pub fn needs_initial_pick(&self) -> bool {
        self.current_path == RAILED_INVALID_PATH && !self.paths.is_empty()
    }

    /// C++ `privateExecuteRailedTransport` path advance:
    /// `if (++m_currentPath >= m_numPaths) m_currentPath = 0;`
    pub fn advance_path(&mut self) {
        self.current_path += 1;
        if self.current_path >= self.num_paths() {
            self.current_path = 0;
        }
    }

    /// C++ `update` arrival predicate: `dist <= 5.0f || isIdle()`.
    pub fn has_arrived(distance: f32, idle: bool) -> bool {
        distance <= RAILED_ARRIVE_DISTANCE || idle
    }

    /// C++ `loadWaypointData` tail: once the scanned window is stored the
    /// loaded flag latches `TRUE` and the scan never runs again.
    pub fn install_waypoint_data(&mut self, paths: Vec<(u32, u32)>) {
        self.paths = paths;
        self.waypoint_data_loaded = true;
    }
}

/// C++ `RailedTransportAIUpdate::setInTransit`: the dock closes while the
/// transport is in transit and reopens when it arrives. The source writes the
/// dock interface first and then latches the transit flag.
pub fn apply_in_transit(
    transit: &mut RailedTransitState,
    dock: &mut RailedDockState,
    in_transit: bool,
) {
    dock.dock_open = !in_transit;
    transit.in_transit = in_transit;
}

/// State of one `RailedTransportDockUpdate`. Store this on the ferry, not on
/// the world scheduler: the two object references are independent of the base
/// dock's approach queue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RailedDockState {
    /// Base DockUpdate's `m_dockOpen` (C++ ctor `TRUE`).
    pub dock_open: bool,
    /// C++ `m_dockingObjectID` with the runtime generation of the docker.
    pub docking: Option<RailedDockObject>,
    /// C++ `m_pullInsideDistancePerFrame` (ctor `0.0f`).
    pub pull_per_frame: f32,
    /// C++ `m_unloadingObjectID` with the runtime generation of the unloader.
    pub unloading: Option<RailedDockObject>,
    /// C++ `m_pushOutsideDistancePerFrame` (ctor `0.0f`).
    pub push_per_frame: f32,
    /// C++ `m_unloadCount` (ctor `UNLOAD_ALL`).
    pub unload_count: i32,
    /// Base DockUpdate approach staging toward DockStart/DockAction.
    pub approach: Option<RailedDockApproach>,
    /// DockUpdate::xfer persists the pristine local coordinates and loaded flag.
    pub positions: Option<RailedDockPositions>,
    /// Waiting-slot move bookkeeping for dockers walking the approach queue.
    pub queue_moves: HashMap<ObjectId, RailedQueueMove, BuildHasherDefault<DefaultHasher>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RailedDockPositions {
    pub enter: Vec3,
    pub action: Vec3,
    pub exit: Vec3,
    pub waiting: Vec<Vec3>,
    /// m_numberApproachPositionBones is not transferred by DockUpdate::xfer.
    #[serde(skip)]
    pub restored: bool,
}
impl RailedDockPositions {
    /// DockUpdate zero positions before any drawable supplies pristine bones.
    pub fn empty() -> Self {
        Self {
            enter: Vec3::ZERO,
            action: Vec3::ZERO,
            exit: Vec3::ZERO,
            waiting: Vec::new(),
            restored: false,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct RailedQueueMove {
    pub docker: RailedDockObject,
    pub goal: Vec3,
    pub started: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct RailedDockApproach {
    pub docker: RailedDockObject,
    pub phase: RailedApproachPhase,
    pub goal: Vec3,
    pub enter_bone: Vec3,
    pub action_bone: Vec3,
    pub started: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RailedApproachPhase {
    Entry,
    Dock,
    Action,
}

/// A reference to an admitted object birth. Restore must rebind `generation`
/// after all snapshot objects have been admitted to the receiving world.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct RailedDockObject {
    pub id: ObjectId,
    #[serde(skip)]
    pub generation: u64,
}

impl RailedDockState {
    /// C++ `RailedTransportDockUpdate` + base `DockUpdate` constructors: dock
    /// open, no docking or unloading object, zero pull/push rates, and the
    /// unload count armed at `UNLOAD_ALL`.
    pub const INITIAL: Self = Self {
        dock_open: true,
        docking: None,
        pull_per_frame: 0.0,
        unloading: None,
        push_per_frame: 0.0,
        unload_count: RAILED_UNLOAD_ALL,
        approach: None,
        positions: None,
        queue_moves: HashMap::with_hasher(BuildHasherDefault::new()),
    };
}

impl Default for RailedDockState {
    fn default() -> Self {
        Self::INITIAL
    }
}

impl RailedDockState {
    /// A snapshot carries object IDs, with runtime generations rebound after admission.
    pub fn snapshot(&self) -> Self {
        let mut state = self.clone();
        for reference in state.docking.iter_mut().chain(state.unloading.iter_mut()) {
            reference.generation = 0;
        }
        if let Some(approach) = &mut state.approach {
            approach.docker.generation = 0;
        }
        for queued in state.queue_moves.values_mut() {
            queued.docker.generation = 0;
        }
        if let Some(positions) = &mut state.positions {
            positions.restored = false;
        }
        state
    }

    /// C++ `RailedTransportDockUpdate::isLoadingOrUnloading`: either object id
    /// slot is occupied.
    pub fn busy(&self) -> bool {
        self.docking.is_some() || self.unloading.is_some()
    }

    pub fn cancel_approach(&mut self, docker: ObjectId) {
        self.queue_moves.remove(&docker);
        if self.approach.is_some_and(|stage| stage.docker.id == docker) {
            self.approach = None;
        }
    }

    /// C++ `RailedTransportDockUpdate::unloadAll`: ignored while an unloader
    /// is active; otherwise the count arms at `UNLOAD_ALL` and the caller
    /// starts unloading the next rider. Returns whether to proceed.
    pub fn begin_unload_all(&mut self) -> bool {
        if self.unloading.is_some() {
            return false;
        }
        self.unload_count = RAILED_UNLOAD_ALL;
        true
    }

    /// C++ `RailedTransportDockUpdate::unloadSingleObject`: arms a single
    /// count unconditionally; the caller starts unloading the next rider.
    pub fn begin_unload_single(&mut self) {
        self.unload_count = 1;
    }

    /// C++ `unloadNext` opening: the active unloader slot always clears; a
    /// zero count stops the sequence before a new rider is chosen.
    pub fn prepare_unload_next(&mut self) -> bool {
        self.unloading = None;
        self.unload_count != 0
    }

    /// C++ `unloadNext` tail once a rider is moving out: single-exit counts
    /// consume one use; `UNLOAD_ALL` never decrements.
    pub fn consume_unload_count(&mut self) {
        if self.unload_count != RAILED_UNLOAD_ALL {
            self.unload_count -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transit_defaults_match_cpp_constructor() {
        let state = RailedTransitState::default();
        assert!(!state.in_transit);
        assert!(!state.waypoint_data_loaded);
        assert_eq!(state.current_path, RAILED_INVALID_PATH);
        assert!(state.paths.is_empty());
        assert_eq!(state.num_paths(), 0);
    }

    #[test]
    fn advance_path_preincrements_and_wraps_at_num_paths() {
        let mut state = RailedTransitState {
            paths: vec![(1, 2), (3, 4)],
            ..Default::default()
        };
        // C++ `if (++m_currentPath >= m_numPaths) m_currentPath = 0;`
        state.advance_path();
        assert_eq!(state.current_path, 0);
        state.advance_path();
        assert_eq!(state.current_path, 1);
        state.advance_path();
        assert_eq!(state.current_path, 0);
    }

    #[test]
    fn needs_initial_pick_only_when_path_invalid_and_paths_exist() {
        let mut state = RailedTransitState::default();
        assert!(!state.needs_initial_pick(), "no paths scanned yet");
        state.install_waypoint_data(vec![(1, 2)]);
        assert!(state.needs_initial_pick());
        state.advance_path();
        assert!(!state.needs_initial_pick(), "a current path is selected");
    }

    #[test]
    fn waypoint_data_install_latches_loaded_flag() {
        let mut state = RailedTransitState::default();
        state.install_waypoint_data(vec![(11, 12), (13, 14)]);
        assert!(state.waypoint_data_loaded);
        assert_eq!(state.paths, vec![(11, 12), (13, 14)]);
        assert_eq!(state.num_paths(), 2);
    }

    #[test]
    fn arrival_predicate_matches_cpp_distance_or_idle() {
        assert!(RailedTransitState::has_arrived(RAILED_ARRIVE_DISTANCE, false));
        assert!(RailedTransitState::has_arrived(RAILED_ARRIVE_DISTANCE - 0.5, false));
        assert!(RailedTransitState::has_arrived(100.0, true));
        assert!(!RailedTransitState::has_arrived(RAILED_ARRIVE_DISTANCE + 0.5, false));
    }

    #[test]
    fn in_transit_couples_dock_open_inversion() {
        let mut transit = RailedTransitState::default();
        let mut dock = RailedDockState::default();
        assert!(dock.dock_open);
        apply_in_transit(&mut transit, &mut dock, true);
        assert!(transit.in_transit);
        assert!(!dock.dock_open, "dock closes while in transit");
        apply_in_transit(&mut transit, &mut dock, false);
        assert!(!transit.in_transit);
        assert!(dock.dock_open, "arrival reopens the dock");
    }

    #[test]
    fn dock_defaults_match_cpp_constructor() {
        let dock = RailedDockState::default();
        assert!(dock.dock_open, "base DockUpdate ctor m_dockOpen = TRUE");
        assert_eq!(dock.docking, None, "m_dockingObjectID = INVALID_ID");
        assert_eq!(dock.pull_per_frame, 0.0);
        assert_eq!(dock.unloading, None, "m_unloadingObjectID = INVALID_ID");
        assert_eq!(dock.push_per_frame, 0.0);
        assert_eq!(dock.unload_count, RAILED_UNLOAD_ALL);
    }

    #[test]
    fn busy_matches_is_loading_or_unloading() {
        let mut dock = RailedDockState::default();
        assert!(!dock.busy());
        dock.docking = Some(RailedDockObject { id: ObjectId(7), generation: 1 });
        assert!(dock.busy());
        dock.docking = None;
        dock.unloading = Some(RailedDockObject { id: ObjectId(8), generation: 1 });
        assert!(dock.busy());
    }

    #[test]
    fn unload_all_is_refused_while_unloader_active() {
        let mut dock = RailedDockState::default();
        dock.unload_count = 0;
        assert!(dock.begin_unload_all());
        assert_eq!(dock.unload_count, RAILED_UNLOAD_ALL);
        dock.unloading = Some(RailedDockObject { id: ObjectId(7), generation: 1 });
        dock.unload_count = 3;
        assert!(!dock.begin_unload_all(), "C++ ignores the command mid-unload");
        assert_eq!(dock.unload_count, 3, "active unloader keeps the count");
    }

    #[test]
    fn unload_single_arms_count_one_even_while_unloading() {
        let mut dock = RailedDockState::default();
        dock.unloading = Some(RailedDockObject { id: ObjectId(7), generation: 1 });
        dock.begin_unload_single();
        assert_eq!(dock.unload_count, 1);
    }

    #[test]
    fn prepare_unload_next_clears_slot_then_gates_on_zero_count() {
        let mut dock = RailedDockState::default();
        dock.unloading = Some(RailedDockObject { id: ObjectId(7), generation: 1 });
        dock.unload_count = 0;
        assert!(!dock.prepare_unload_next());
        assert_eq!(dock.unloading, None, "slot clears even when the count stops");
        dock.unload_count = RAILED_UNLOAD_ALL;
        assert!(dock.prepare_unload_next());
    }

    #[test]
    fn consume_unload_count_never_decrements_unload_all() {
        let mut dock = RailedDockState::default();
        dock.consume_unload_count();
        assert_eq!(dock.unload_count, RAILED_UNLOAD_ALL);
        dock.unload_count = 1;
        dock.consume_unload_count();
        assert_eq!(dock.unload_count, 0);
    }

    #[test]
    fn snapshot_zeroes_generations_and_restored_flag() {
        let mut dock = RailedDockState::default();
        dock.docking = Some(RailedDockObject { id: ObjectId(7), generation: 44 });
        dock.unloading = Some(RailedDockObject { id: ObjectId(8), generation: 45 });
        dock.approach = Some(RailedDockApproach {
            docker: RailedDockObject { id: ObjectId(9), generation: 46 },
            phase: RailedApproachPhase::Entry,
            goal: Vec3::ZERO,
            enter_bone: Vec3::ZERO,
            action_bone: Vec3::ZERO,
            started: true,
        });
        dock.queue_moves.insert(
            ObjectId(10),
            RailedQueueMove {
                docker: RailedDockObject { id: ObjectId(10), generation: 47 },
                goal: Vec3::ZERO,
                started: false,
            },
        );
        dock.positions = Some(RailedDockPositions {
            restored: true,
            ..RailedDockPositions::empty()
        });
        let snapshot = dock.snapshot();
        assert_eq!(snapshot.docking.unwrap().generation, 0);
        assert_eq!(snapshot.unloading.unwrap().generation, 0);
        assert_eq!(snapshot.approach.unwrap().docker.generation, 0);
        assert_eq!(snapshot.queue_moves[&ObjectId(10)].docker.generation, 0);
        assert!(!snapshot.positions.unwrap().restored);
        // Identities survive; only runtime generations are rebound.
        assert_eq!(snapshot.docking.unwrap().id, ObjectId(7));
        assert_eq!(snapshot.approach.unwrap().phase, RailedApproachPhase::Entry);
    }

    #[test]
    fn cancel_approach_drops_queue_move_and_matching_stage_only() {
        let mut dock = RailedDockState::default();
        dock.queue_moves.insert(
            ObjectId(7),
            RailedQueueMove {
                docker: RailedDockObject { id: ObjectId(7), generation: 1 },
                goal: Vec3::ZERO,
                started: false,
            },
        );
        dock.approach = Some(RailedDockApproach {
            docker: RailedDockObject { id: ObjectId(9), generation: 1 },
            phase: RailedApproachPhase::Dock,
            goal: Vec3::ZERO,
            enter_bone: Vec3::ZERO,
            action_bone: Vec3::ZERO,
            started: false,
        });
        dock.cancel_approach(ObjectId(7));
        assert!(dock.queue_moves.is_empty());
        assert!(dock.approach.is_some(), "a different docker's stage survives");
        dock.cancel_approach(ObjectId(9));
        assert!(dock.approach.is_none());
    }
}
