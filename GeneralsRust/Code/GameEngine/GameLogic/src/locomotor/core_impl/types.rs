/// Wave 423: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

// ============================================================================
// ENUMS AND CONSTANTS
// ============================================================================

/// Logic frames per second — canonical constant from Common (C++ TheGlobalData::m_framesPerSecond)
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;

/// Donut timer delay in seconds. Matches C++ Locomotor.cpp:31 DONUT_TIME_DELAY_SECONDS
const DONUT_TIME_DELAY_SECONDS: Real = 2.5;

/// Donut distance threshold. Matches C++ Locomotor.cpp:32 DONUT_DISTANCE
const DONUT_DISTANCE: Real = 4.0 * PATHFIND_CELL_SIZE_F;

/// Maximum braking factor clamp. Matches C++ Locomotor.cpp:35 MAX_BRAKING_FACTOR
const MAX_BRAKING_FACTOR: Real = 5.0;

/// C++ `BIGNUM` used for omitted Braking / MinTurnSpeed.
const LOCO_BIGNUM: Real = 99999.0;

/// C++ LocomotorTemplate::m_speedLimitZ default.
const LOCO_DEFAULT_SPEED_LIMIT_Z: Real = 999999.0;

/// C++ `IS_CONDITION_BETTER` on locomotor BodyDamageType (Pristine < Damaged < ReallyDamaged < Rubble).
fn loco_is_condition_better(a: BodyDamageType, b: BodyDamageType) -> bool {
    (a as u8) < (b as u8)
}

/// Damaged maxima of -1 mean "same as undamaged" (C++ LocomotorTemplate::validate).
fn heal_damaged_stat(damaged: Real, undamaged: Real) -> Real {
    if damaged < 0.0 {
        undamaged
    } else {
        damaged
    }
}

/// C++ `TheGlobalData->m_movementPenaltyDamageState` (default BODY_REALLYDAMAGED).
fn movement_penalty_damage_state() -> BodyDamageType {
    use game_engine::common::ini::get_global_data;
    get_global_data()
        .map(|data| data.read().movement_penalty_damage_state)
        .unwrap_or(BodyDamageType::ReallyDamaged)
}

/// C++ `TheGlobalData->m_gravity`.
fn loco_gravity() -> Real {
    game_engine::common::ini::get_global_data()
        .map(|data| data.read().gravity)
        .unwrap_or(-1.0)
}

/// Locomotor surface type mask - bitmask for allowed terrain types
pub type LocomotorSurfaceTypeMask = u32;

// Surface type constants matching C++ implementation
pub use generals_sim::pathfinding::{
    SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
};

pub use generals_sim::object::locomotor_definition::{LocomotorAppearance, LocomotorBehaviorZ};

/// Locomotor priority for group movement
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocomotorPriority {
    /// Moves to back of group
    Back = 0,
    /// Stays in middle of group
    Middle = 1,
    /// Moves to front of group
    Front = 2,
}

pub use generals_sim::object::BodyDamageType;

