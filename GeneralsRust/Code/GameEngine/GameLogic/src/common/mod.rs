//! Common submodules

pub mod audio;
pub mod science;
pub mod types;

pub(crate) use crate::error::GameLogicError as GameError;
pub use crate::error::GameLogicError;
pub use crate::error::GameLogicResult;

// Re-export types for convenience
pub use types::*;

pub use crate::effects::ObjectCreationList;
pub use crate::player::Player;
pub use crate::weapon::WeaponTemplate;
pub(crate) use game_engine::common::dict::Dict;
pub(crate) use game_engine::common::name_key_generator::NameKeyGenerator;
pub(crate) use game_engine::common::thing::module::NameKeyType;

// Export DamageInfo and DamageTypeFlags from damage module

// Type aliases for compatibility with C++ naming conventions
/// Thing identifier - used for tracking objects in the game world
/// Matches C++ Thing ID system
pub type ThingId = ObjectID;

// Re-export command types from commands module

// Re-export weapon slot type from types module
pub(crate) use types::WeaponSlotType;
