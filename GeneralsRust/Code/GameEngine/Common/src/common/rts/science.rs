//! Sciences: the abilities, units and upgrades a player unlocks by faction,
//! by rank or with purchase points (`Science.h`, `Science.cpp`).
//!
//! The store holds the definitions from `Science.ini`. What a player owns is
//! on the player.

mod ini;
mod store;
mod subsystem;
#[cfg(test)]
mod tests;

pub use generals_game_domain::primitives::{SCIENCE_INVALID, ScienceType};

/// Vector of science types.
///
/// Matches C++ `typedef std::vector<ScienceType> ScienceVec` from Science.h.
/// Used throughout the codebase for lists of sciences (prerequisites, granted, owned).
pub type ScienceVec = Vec<ScienceType>;

pub use self::ini::parse_science_definition_block;
pub use self::store::{
    ScienceAccess, ScienceDefinition, ScienceInfo, ScienceLoadError, ScienceNameFacts,
    ScienceStore,
};
pub use self::subsystem::{
    ScienceSubsystem, get_science_store, get_science_store_mut, init_science_store,
};
