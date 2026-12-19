#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[cfg(feature = "game_client")]
use crate::lock_or_recover;

#[cfg(feature = "game_client")]
#[path = "shell/saved_load_screen.rs"]
pub(super) mod saved_load_screen;

include!("shell/menu_and_loading_overlay.rs");
include!("shell/shell_map_and_camera.rs");
include!("shell/startup_worker.rs");
include!("shell/startup_admission.rs");
