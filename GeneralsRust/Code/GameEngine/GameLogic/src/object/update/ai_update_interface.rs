//! AIUpdateInterface – central bridge between AI state machines and game objects.
//!
//! Ported from C++ `AIUpdate.h` / `AIUpdate.cpp` (5280 lines).
//! Authored data lives in Common; the runtime here reads the installed definition.
//!   - `AIUpdateInterface`: runtime AI state + bridge methods split across
//!     `pathfinding`, `locomotor`, `collision`, and `state` submodules
//!   - `AIUpdateInterfaceModule`: thin module wrapper for the module system

mod collision;
mod locomotor;
mod pathfinding;
mod state;

use std::sync::{Arc, Mutex, RwLock};

use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

use crate::ai::turret::TurretAI;
use crate::common::{
    AsciiString, Coord3D, ICoord2D, INVALID_ID, Int, LOGICFRAMES_PER_SECOND, LocomotorSetType,
    ObjectID, Real, UnsignedInt, WhichTurretType,
};
use crate::locomotor::{Locomotor, LocomotorStore, LocomotorTemplate};
use crate::object::registry::OBJECT_REGISTRY;

/// Wave 282: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

fn current_pathfinder() -> Option<Arc<RwLock<crate::ai::Pathfinder>>> {
    let ai_store = crate::ai::the_ai();
    ai_store.read().ok()?.pathfinder()
}

fn ignore_obstacle_id_opt(id: ObjectID) -> Option<ObjectID> {
    (id != INVALID_ID).then_some(id)
}

fn normalize_relative_angle(mut angle: Real) -> Real {
    let two_pi = std::f32::consts::PI * 2.0;
    while angle > std::f32::consts::PI {
        angle -= two_pi;
    }
    while angle < -std::f32::consts::PI {
        angle += two_pi;
    }
    angle
}

// ---------------------------------------------------------------------------
// Constants from C++ AIUpdate.h
// ---------------------------------------------------------------------------

/// Matches C++ FAST_AS_POSSIBLE in AIUpdate.h.
pub const AI_FAST_AS_POSSIBLE: Real = 999_999.0;

/// Maximum waypoints in the planning-mode queue (C++ MAX_WAYPOINTS = 16).
pub const MAX_WAYPOINTS: usize = 16;

/// Maximum turrets per unit (C++ MAX_TURRETS = 2).
pub const MAX_TURRETS: usize = 2;

// ---------------------------------------------------------------------------
// Auto-acquire bit flags (C++ AutoAcquireStates)
// ---------------------------------------------------------------------------

pub use game_engine::common::thing::ai_update_data::{
    AI_UPDATE_FIELDS, AIUpdateModuleData, AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
    AUTO_ACQUIRE_IDLE_NO, AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
    TurretAIData,
};

// ---------------------------------------------------------------------------
// Locomotor goal type (C++ LocoGoalType in AIUpdate.h, saved in xfer)
// ---------------------------------------------------------------------------

/// Locomotor goal type – written to save files so numeric values must not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LocoGoalType {
    None = 0,
    PositionOnPath = 1,
    PositionExplicit = 2,
    Angle = 3,
}

impl Default for LocoGoalType {
    fn default() -> Self {
        Self::None
    }
}

// ---------------------------------------------------------------------------
// Guard target type (C++ GuardTargetType)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GuardTargetType {
    Location = 0,
    Object = 1,
    Area = 2,
    None_ = 3,
}

impl Default for GuardTargetType {
    fn default() -> Self {
        Self::None_
    }
}

// ---------------------------------------------------------------------------
// Guard mode (C++ GuardMode)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GuardMode {
    Normal = 0,
    GuardNormal = 1,
}

impl Default for GuardMode {
    fn default() -> Self {
        Self::Normal
    }
}

// ---------------------------------------------------------------------------
// AIUpdateInterface – runtime AI state machine + bridge methods
// Ported from C++ AIUpdate.h (AIUpdateInterface class, ~775 lines) and
// AIUpdate.cpp (5280 lines).  State layout mirrors C++ member order.
// ---------------------------------------------------------------------------

pub struct AIUpdateInterface {
    // Waypoint tracking
    prior_waypoint_id: UnsignedInt,
    current_waypoint_id: UnsignedInt,

    // AI scanning
    next_enemy_scan_time: UnsignedInt,
    current_victim_id: ObjectID,

    // Speed / command
    desired_speed: Real,
    last_command_source: u8,

    // Guard
    guard_mode: GuardMode,
    guard_target_type: [GuardTargetType; 2],
    location_to_guard: Coord3D,
    object_to_guard: ObjectID,

    // Attack info
    attack_info_tag: UnsignedInt,

    // Planning-mode waypoint queue
    waypoint_queue: [Coord3D; MAX_WAYPOINTS],
    waypoint_count: usize,
    waypoint_index: usize,
    completed_waypoint_id: UnsignedInt,

    // Pathfinding
    path: Option<Vec<Coord3D>>,
    requested_victim_id: ObjectID,
    requested_destination: Coord3D,
    requested_destination2: Coord3D,
    path_timestamp: UnsignedInt,
    ignore_obstacle_id: ObjectID,
    path_extra_distance: Real,
    pathfind_goal_cell: ICoord2D,
    pathfind_cur_cell: ICoord2D,
    blocked_frames: UnsignedInt,
    cur_max_blocked_speed: Real,
    bump_speed_limit: Real,
    ignore_collisions_until: UnsignedInt,
    queue_for_path_frame: UnsignedInt,
    final_position: Coord3D,
    repulsor1: ObjectID,
    repulsor2: ObjectID,
    next_goal_path_index: Int,
    move_out_of_way1: ObjectID,
    move_out_of_way2: ObjectID,

    // Locomotor
    locomotor_set_tag: UnsignedInt,
    cur_locomotor_tag: UnsignedInt,
    cur_locomotor_template: AsciiString,
    cur_locomotor_surfaces: u32,
    cur_locomotor: Option<Locomotor>,
    cur_locomotor_speed: Real,
    cur_locomotor_set: LocomotorSetType,
    locomotor_goal_type: LocoGoalType,
    locomotor_goal_data: Coord3D,

    // Private turret state belongs to this AI; callers already borrow the AI.
    turret_ai: [Option<TurretAI>; MAX_TURRETS],
    turret_sync_flag: WhichTurretType,

    // Attitude / mood
    attitude: UnsignedInt,
    next_mood_check_time: UnsignedInt,

    // Misc state
    crate_created: ObjectID,
    tmp_int: Int,

    // Boolean flags
    do_final_position: bool,
    waiting_for_path: bool,
    is_attack_path: bool,
    is_final_goal: bool,
    is_approach_path: bool,
    is_safe_path: bool,
    movement_complete: bool,
    is_moving: bool,
    is_blocked: bool,
    is_blocked_and_stuck: bool,
    upgraded_locomotors: bool,
    can_path_through_units: bool,
    randomly_offset_mood_check: bool,
    is_ai_dead: bool,
    is_recruitable: bool,
    executing_waypoint_queue: bool,
    retry_path: bool,
    is_in_update: bool,
    fix_loco_in_post_process: bool,
    allowed_to_chase: bool,

    // Rust adapter state: C++ reaches the owner through getObject().
    owner_object_id: ObjectID,
    // C++ `TheLocomotorStore` of the owning engine; none resolves nothing.
    locomotors: Option<Arc<LocomotorStore>>,

    // Module data reference
    module_data: ModuleDataHandle,
}

impl std::fmt::Debug for AIUpdateInterface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AIUpdateInterface")
            .field("prior_waypoint_id", &self.prior_waypoint_id)
            .field("current_waypoint_id", &self.current_waypoint_id)
            .field("current_victim_id", &self.current_victim_id)
            .field("desired_speed", &self.desired_speed)
            .field("cur_locomotor_set", &self.cur_locomotor_set)
            .field("locomotor_goal_type", &self.locomotor_goal_type)
            .field("is_moving", &self.is_moving)
            .field("is_ai_dead", &self.is_ai_dead)
            .field("waiting_for_path", &self.waiting_for_path)
            .field("is_blocked", &self.is_blocked)
            .field("path", &self.path.is_some())
            .finish()
    }
}

impl AIUpdateInterface {
    pub fn new(module_data: ModuleDataHandle) -> Self {
        Self::new_for_object(module_data, INVALID_ID)
    }

    pub fn new_for_object(module_data: ModuleDataHandle, owner_object_id: ObjectID) -> Self {
        Self {
            prior_waypoint_id: 0xfacade,
            current_waypoint_id: 0xfacade,
            next_enemy_scan_time: 0,
            current_victim_id: INVALID_ID,
            desired_speed: AI_FAST_AS_POSSIBLE,
            last_command_source: 0,
            guard_mode: GuardMode::Normal,
            guard_target_type: [GuardTargetType::None_; 2],
            location_to_guard: Coord3D::ZERO,
            object_to_guard: INVALID_ID,
            attack_info_tag: 0,
            waypoint_queue: [Coord3D::ZERO; MAX_WAYPOINTS],
            waypoint_count: 0,
            waypoint_index: 0,
            completed_waypoint_id: 0,
            path: None,
            requested_victim_id: INVALID_ID,
            requested_destination: Coord3D::ZERO,
            requested_destination2: Coord3D::ZERO,
            path_timestamp: 0,
            ignore_obstacle_id: INVALID_ID,
            path_extra_distance: 0.0,
            pathfind_goal_cell: ICoord2D::new(-1, -1),
            pathfind_cur_cell: ICoord2D::new(-1, -1),
            blocked_frames: 0,
            cur_max_blocked_speed: 0.0,
            bump_speed_limit: AI_FAST_AS_POSSIBLE,
            ignore_collisions_until: 0,
            queue_for_path_frame: 0,
            final_position: Coord3D::ZERO,
            repulsor1: INVALID_ID,
            repulsor2: INVALID_ID,
            next_goal_path_index: -1,
            move_out_of_way1: INVALID_ID,
            move_out_of_way2: INVALID_ID,
            locomotor_set_tag: 0,
            cur_locomotor_tag: 0,
            cur_locomotor_template: AsciiString::new(),
            cur_locomotor_surfaces: 0,
            cur_locomotor: None,
            cur_locomotor_speed: 0.0,
            cur_locomotor_set: LocomotorSetType::Invalid,
            locomotor_goal_type: LocoGoalType::None,
            locomotor_goal_data: Coord3D::ZERO,
            turret_ai: [None, None],
            turret_sync_flag: WhichTurretType::Invalid,
            attitude: 0,
            next_mood_check_time: 0,
            crate_created: INVALID_ID,
            tmp_int: 0,
            do_final_position: false,
            waiting_for_path: false,
            is_attack_path: false,
            is_final_goal: false,
            is_approach_path: false,
            is_safe_path: false,
            movement_complete: false,
            is_moving: false,
            is_blocked: false,
            is_blocked_and_stuck: false,
            upgraded_locomotors: false,
            can_path_through_units: false,
            randomly_offset_mood_check: false,
            is_ai_dead: false,
            is_recruitable: true,
            executing_waypoint_queue: false,
            retry_path: false,
            is_in_update: false,
            fix_loco_in_post_process: false,
            allowed_to_chase: true,
            owner_object_id,
            locomotors: None,
            module_data,
        }
    }

    /// Resolve locomotor templates from the owning engine's store.
    pub fn bind_locomotor_store(&mut self, store: Arc<LocomotorStore>) {
        self.locomotors = Some(store);
    }

    fn locomotor_template(&self, name: &str) -> Option<Arc<LocomotorTemplate>> {
        self.locomotors.as_ref()?.get_template(name)
    }
}

/// Module wrapper for AIUpdateInterface to satisfy module creation parity.
#[derive(Debug)]
pub struct AIUpdateInterfaceModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    runtime_ai: Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>>,
    next_call_frame_and_phase: u32,
}

impl AIUpdateInterfaceModule {
    pub(crate) fn runtime_ai_owned(
        &self,
    ) -> Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>> {
        self.runtime_ai.clone()
    }

    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
            runtime_ai: None,
            next_call_frame_and_phase: 0,
        }
    }

    /// Preserve the module's versioned prefix and full runtime field order;
    /// only immutable locomotor-name resolution comes from the receiving owner.
    #[cfg(test)]
    pub(crate) fn runtime_ai_for_test(
        &self,
    ) -> Option<&Arc<Mutex<dyn crate::modules::AIUpdateInterface>>> {
        self.runtime_ai.as_ref()
    }

    pub fn set_runtime_ai(
        &mut self,
        runtime_ai: Arc<Mutex<dyn crate::modules::AIUpdateInterface>>,
    ) {
        self.runtime_ai = Some(runtime_ai);
    }
}

impl Module for AIUpdateInterfaceModule {
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.next_call_frame_and_phase >> 2)
    }

    fn record_scheduled_wake(
        &mut self,
        frame: u32,
        phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
    ) {
        self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }

    fn on_object_created(&mut self) {
        if let Some(runtime_ai) = &self.runtime_ai {
            let mut runtime = runtime_ai.lock().expect("construction AI runtime poisoned");
            crate::modules::AIUpdateInterface::on_object_created(&mut *runtime);
        }
    }
}

#[cfg(test)]
#[path = "ai_update_interface/turret_owner_tests.rs"]
mod turret_owner_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "ai_update_interface/update_clock_wire_tests.rs"]
mod update_clock_wire_tests;

#[path = "ai_update_owned_path.rs"]
mod owned_path;
