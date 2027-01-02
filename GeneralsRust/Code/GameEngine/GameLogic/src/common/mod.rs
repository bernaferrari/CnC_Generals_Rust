//! Common submodules

pub mod audio;
pub mod science;
pub mod types;

pub(crate) use crate::error::GameLogicError as GameError;
pub use crate::error::GameLogicError;
pub(crate) use crate::error::GameLogicResult;

// Re-export types for convenience
pub use types::*;

pub use crate::effects::ObjectCreationList;
pub(crate) use crate::object::Object;
pub use crate::player::Player;
pub use crate::weapon::WeaponTemplate;
pub(crate) use game_engine::common::dict::Dict;
pub(crate) use game_engine::common::name_key_generator::NameKeyGenerator;
pub(crate) use game_engine::common::thing::module::NameKeyType;

/// Generate a name key from a string (convenience wrapper for NameKeyGenerator)
pub(crate) fn name_key_generate(name: &str) -> NameKeyType {
    NameKeyGenerator::name_to_key(name)
}





// Export DamageInfo and DamageTypeFlags from damage module

// Type aliases for compatibility with C++ naming conventions
/// Thing identifier - used for tracking objects in the game world
/// Matches C++ Thing ID system
pub type ThingId = ObjectID;

/// Invalid object ID constant - matches C++ INVALID_OBJECT_ID
/// Use this to represent null/invalid object references
pub(crate) const INVALID_OBJECT_ID: ObjectID = types::INVALID_ID;

// Re-export command types from commands module

// Re-export weapon slot type from types module
pub(crate) use types::WeaponSlotType;
