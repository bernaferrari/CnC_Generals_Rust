//! Attack system enums and helpers.

/// C++ CanAttackResult discriminants, owned by the simulation weapon rules.
pub use generals_sim::weapon::CanAttackResult;

// Re-export canonical AbleToAttackType from Common (C++ bitmask: FORCED=0x01, CONTINUED=0x02, TUNNEL=0x04)
pub use game_engine::common::game_common::{
    AbleToAttackType, is_continued_attack, is_forced_attack,
};

pub const ATTACKRESULT_NOT_POSSIBLE: CanAttackResult = CanAttackResult::NotPossible;
