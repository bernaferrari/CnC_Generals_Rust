//! Attack system enums and helpers.

/// C++ CanAttackResult discriminants, owned by the simulation weapon rules.
pub use generals_sim::weapon::CanAttackResult;

// Re-export canonical AbleToAttackType from Common (C++ bitmask: FORCED=0x01, CONTINUED=0x02, TUNNEL=0x04)
pub use game_engine::common::game_common::{
    AbleToAttackType, is_continued_attack, is_forced_attack,
};

// Attack result constants
pub const ATTACKRESULT_POSSIBLE: CanAttackResult = CanAttackResult::Possible;
pub const ATTACKRESULT_POSSIBLE_AFTER_MOVING: CanAttackResult =
    CanAttackResult::PossibleAfterMoving;
pub const ATTACKRESULT_NOT_POSSIBLE: CanAttackResult = CanAttackResult::NotPossible;
pub const ATTACKRESULT_INVALID_SHOT: CanAttackResult = CanAttackResult::InvalidShot;
