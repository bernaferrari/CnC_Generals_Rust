// Sleep conversion, dummy module, SleepyUpdatePhase
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Update sleep time type - re-export from object::helper
pub use crate::object::helper::UpdateSleepTime;

/// Update module pointer type
pub use game_engine::common::thing::update_module::UpdateModulePtr;

/// Minimal no-op update module used in scaffolding and tests.
#[derive(Debug, Default)]
pub struct UpdateModuleDummy;

impl UpdateModuleInterface for UpdateModuleDummy {}

/// Phase ordering for sleepy updates (mirrors C++ SleepyUpdatePhase).
///
/// Hoisted into `Common` (re-exported here) so the Common `Module` trait can
/// expose the typed `get_update_module_interface()` accessor.
pub use game_engine::common::thing::update_module::SleepyUpdatePhase;
