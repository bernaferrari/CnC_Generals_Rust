// Sleep conversion, dummy module, SleepyUpdatePhase
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Update sleep time type - re-export from object::helper
pub(crate) use crate::object::helper::UpdateSleepTime;

/// Update module pointer type
pub(crate) use game_engine::common::thing::update_module::UpdateModulePtr;

