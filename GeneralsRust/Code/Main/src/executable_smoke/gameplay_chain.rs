// Lifecycle: InGame gameplay command chain driven through the runtime-host
// control file. Mirrors the original `phase 2` match arm verbatim; only the
// loop locals are `st.`-prefixed SmokeRunState fields.

#[path = "gameplay_chain/command_ladder.rs"]
mod command_ladder;
#[path = "gameplay_chain/orders_and_ai.rs"]
mod orders_and_ai;
#[path = "gameplay_chain/save_load.rs"]
mod save_load;
#[path = "gameplay_chain/png_checks.rs"]
mod png_checks;
#[path = "gameplay_chain/present_frame.rs"]
mod present_frame;

use command_ladder::smoke_drive_gameplay_chain;
use orders_and_ai::{smoke_drive_ai_activity_chain, smoke_drive_orders_only_chain};
use png_checks::{
    is_procedural_runtime_fallback_png, png_lower_half_has_texture_variance,
    png_minimap_on_screen_has_terrain, png_terrain_view_has_retail_tile_variance,
};
use present_frame::smoke_drive_present_frame_chain;
use save_load::smoke_drive_save_load_chain;
