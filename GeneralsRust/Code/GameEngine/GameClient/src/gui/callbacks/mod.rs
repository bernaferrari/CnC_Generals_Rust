//! GUI Callbacks System
//!
//! This module contains all the GUI callback functions and menu systems
//! that handle user interface interactions throughout the game.
//!
//! # State Management
//!
//! Main-menu equivalents are owned on MainMenu state.

pub mod control_bar_callbacks;
pub mod diplomacy;
pub mod generals_exp_points;
pub mod ime_candidate;
pub mod in_game_popup_message;
pub mod ingame_callbacks;
/// Whether a challenge-general persona is starting-enabled, read off the
/// immutable authored definition table. Lives outside `online_callback_support`
/// because skirmish setup (non-online) needs it too.
pub fn challenge_general_starts_enabled(template_name: &str) -> bool {
    game_engine::common::ini::get_authored_general_by_template_name(template_name)
        .map(|persona| persona.is_starting_enabled())
        .unwrap_or(true)
}

pub mod menu_callbacks;
pub mod message_box;
pub mod popup_save_load;
pub mod quit_menu;
pub mod replay_controls;
pub mod replay_menu;
pub mod score_screen;

// Re-export main types
pub use control_bar_callbacks::*;
pub use diplomacy::*;
pub use generals_exp_points::*;
pub use ime_candidate::*;
pub use in_game_popup_message::*;
pub use ingame_callbacks::*;
pub use menu_callbacks::*;
pub use message_box::*;
pub use popup_save_load::*;
pub use quit_menu::*;
pub use replay_controls::*;
pub use replay_menu::*;
pub use score_screen::*;

pub mod owned_credits_menu;

pub mod control_bar_observation;
