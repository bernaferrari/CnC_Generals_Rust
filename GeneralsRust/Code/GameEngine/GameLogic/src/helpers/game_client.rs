// The client bridge shares the surrounding helpers module with its callers.
// Group its state, ports, operations, and tests by responsibility.

include!("game_client/draw_state.rs");
include!("game_client/visual_hooks.rs");
include!("game_client/drawable_operations.rs");
