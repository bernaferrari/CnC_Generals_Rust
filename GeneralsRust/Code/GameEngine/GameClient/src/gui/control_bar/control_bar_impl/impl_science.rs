// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

#[path = "impl_science/window_helpers.rs"]
mod window_helpers;
#[path = "impl_science/purchase_science.rs"]
mod purchase_science;
#[path = "impl_science/stage_and_scheme.rs"]
mod stage_and_scheme;
#[path = "impl_science/shortcut_bar.rs"]
mod shortcut_bar;
#[path = "impl_science/presentation_state.rs"]
mod presentation_state;

#[cfg(test)]
#[path = "impl_science/science_vec_gate_tests.rs"]
mod science_vec_gate_tests;
#[cfg(test)]
#[path = "impl_science/receiving_script_ending_tests.rs"]
mod receiving_script_ending_tests;

pub use self::purchase_science::command_button_science_vec_owned;
pub(crate) use self::stage_and_scheme::{
    COMMAND_BAR_SIZE_OFFSET, apply_scheme_right_hud_image, scheme_slot_size,
};
use self::purchase_science::{apply_purchase_science_art, purchase_science_windows};
use self::window_helpers::{
    BUTTON_GENERAL, BUTTON_LARGE, CONTROL_BAR_PARENT, GEN_EXP_PARENT,
    GEN_EXP_POINTS_AVAILABLE, GEN_EXP_PROGRESS, GEN_EXP_TITLE, WIN_U_ATTACK,
    apply_none_context_hide, leftover_authored_rect, leftover_display_size,
    leftover_enable_window, leftover_ensure_named_window, leftover_find_window,
    leftover_hide_window, leftover_mapped_image, leftover_set_button_text,
    leftover_set_enabled_image, leftover_set_progress, leftover_transition_group,
    leftover_window_is_hidden, reveal_ingame_command_window,
};
