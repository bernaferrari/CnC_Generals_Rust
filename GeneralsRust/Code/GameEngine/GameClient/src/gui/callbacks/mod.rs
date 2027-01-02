//! GUI Callbacks System
//!
//! This module contains all the GUI callback functions and menu systems
//! that handle user interface interactions throughout the game.
//!
//! # State Management
//!
//! LAN/Skirmish shell transition flags live on WindowManagerOwner (MenuShellFlags).
//! Main-menu equivalents are owned on MainMenu state.


pub mod challenge_menu;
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
pub mod skirmish_game_options_menu;

// Re-export main types
pub use challenge_menu::*;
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
pub use skirmish_game_options_menu::*;

// ============================================================================
// Menu shell flags (LAN / Skirmish) — owned on WindowManagerOwner.
// C++ kept these as file-static bools per menu; Rust keeps them on the
// receiving client owner so multiple GameClients never share TLS Cells.
// Main-menu / popup equivalents already live on MainMenu / popup state.
// ============================================================================

use crate::gui::window_manager::WindowManagerOwner;
pub use crate::gui::window_manager::MenuShellFlags;

fn flags(owner: &WindowManagerOwner) -> &MenuShellFlags {
    owner.menu_shell_flags()
}


// LAN state accessors
#[inline]
pub fn lan_button_pushed(owner: &WindowManagerOwner) -> bool {
    flags(owner).lan_button_pushed.get()
}
#[inline]
pub fn set_lan_button_pushed(owner: &WindowManagerOwner, v: bool) {
    flags(owner).lan_button_pushed.set(v);
}
#[inline]
pub fn lan_is_shutting_down(owner: &WindowManagerOwner) -> bool {
    flags(owner).lan_is_shutting_down.get()
}
#[inline]
pub fn set_lan_is_shutting_down(owner: &WindowManagerOwner, v: bool) {
    flags(owner).lan_is_shutting_down.set(v);
}
#[inline]
pub fn lan_is_initing(owner: &WindowManagerOwner) -> bool {
    flags(owner).lan_is_initing.get()
}
#[inline]
pub fn set_lan_is_initing(owner: &WindowManagerOwner, v: bool) {
    flags(owner).lan_is_initing.set(v);
}
#[inline]
pub fn lan_slot_updates_enabled(owner: &WindowManagerOwner) -> bool {
    flags(owner).lan_slot_list_updates_enabled.get()
}
#[inline]
pub fn set_lan_slot_updates_enabled(owner: &WindowManagerOwner, v: bool) {
    flags(owner).lan_slot_list_updates_enabled.set(v);
}

// Skirmish state accessors
#[inline]
pub fn skirmish_button_pushed(owner: &WindowManagerOwner) -> bool {
    flags(owner).skirmish_button_pushed.get()
}
#[inline]
pub fn set_skirmish_button_pushed(owner: &WindowManagerOwner, v: bool) {
    flags(owner).skirmish_button_pushed.set(v);
}
#[inline]
pub fn skirmish_is_shutting_down(owner: &WindowManagerOwner) -> bool {
    flags(owner).skirmish_is_shutting_down.get()
}
#[inline]
pub fn set_skirmish_is_shutting_down(owner: &WindowManagerOwner, v: bool) {
    flags(owner).skirmish_is_shutting_down.set(v);
}
#[inline]
pub fn skirmish_is_initing(owner: &WindowManagerOwner) -> bool {
    flags(owner).skirmish_is_initing.get()
}
#[inline]
pub fn set_skirmish_is_initing(owner: &WindowManagerOwner, v: bool) {
    flags(owner).skirmish_is_initing.set(v);
}
#[inline]
pub fn skirmish_slot_updates_enabled(owner: &WindowManagerOwner) -> bool {
    flags(owner).skirmish_slot_list_updates_enabled.get()
}
#[inline]
pub fn set_skirmish_slot_updates_enabled(owner: &WindowManagerOwner, v: bool) {
    flags(owner).skirmish_slot_list_updates_enabled.set(v);
}

pub mod owned_credits_menu;

pub mod control_bar_observation;
