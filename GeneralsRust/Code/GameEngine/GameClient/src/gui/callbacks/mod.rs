//! Player-facing UI operations that act on one receiving client.

pub mod diplomacy;
pub mod in_game_popup_message;
pub mod ingame_callbacks;
pub mod menu_callbacks;
pub mod options_menu;
pub mod owned_credits_menu;
pub mod quit_menu;
pub mod score_screen;

pub use diplomacy::*;
pub use in_game_popup_message::*;
pub use ingame_callbacks::*;
pub use menu_callbacks::*;
pub use options_menu::*;
pub use quit_menu::*;

/// Whether a challenge-general persona is starting-enabled, read off the
/// immutable authored definition table.
pub fn challenge_general_starts_enabled(template_name: &str) -> bool {
    game_engine::common::ini::get_authored_general_by_template_name(template_name)
        .map(|persona| persona.is_starting_enabled())
        .unwrap_or(true)
}
