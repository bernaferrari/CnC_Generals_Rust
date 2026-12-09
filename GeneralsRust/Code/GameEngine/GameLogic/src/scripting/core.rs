//! Script program re-exports and original save continuation.

pub use super::chunk_codec::{ScriptListReadInfo, parse_player_scripts_list_chunk};
pub use game_engine::common::script_templates::{ActionTemplate, ConditionTemplate, Template};
pub use generals_sim::scripting::program::*;

/// C++ ScriptEngine.cpp:5810 / 5935 — THE_PLAYER and teamThePlayer are
/// Challenge-only aliases. Regular single-player maps author a real side
/// named ThePlayer that must not be remapped to the local general.
pub fn is_generals_challenge_campaign(context: &crate::scripting::HostTriggerWorld) -> bool {
    context.is_generals_challenge_campaign()
}

/// Allocate a default group name through the receiving compatibility session.
pub fn new_script_group() -> ScriptGroup {
    crate::system::engine_stores::active_services().allocate_script_group()
}



