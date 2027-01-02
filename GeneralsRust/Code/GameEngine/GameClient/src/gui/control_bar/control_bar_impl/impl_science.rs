// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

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
