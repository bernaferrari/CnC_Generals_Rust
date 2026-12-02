// The client bridge shares the surrounding helpers module with its callers.
// Group its state, ports, operations, and tests by responsibility.

include!("game_client/draw_state.rs");
include!("game_client/world_ports.rs");
include!("game_client/control_bar.rs");
include!("game_client/meta_event_port.rs");
include!("game_client/selection.rs");
include!("game_client/player_status.rs");
include!("game_client/visual_hooks.rs");
include!("game_client/drawable_operations.rs");
include!("game_client/draw_bridge_tests.rs");
include!("game_client/client_port_tests.rs");
include!("game_client/point_light_tests.rs");
include!("game_client/script_port_tests.rs");
