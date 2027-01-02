use super::*;

/// Residual helper: apply MainMenu button residual **state latches only**.
/// Does not call shell/window-manager transitions (those can block headless peels).
/// Mirrors the C++ GBM_SELECTED latch outcomes used by runtime-host honesty.
pub(super) fn simulate_main_menu_button_gadget_selected(
    cold_name_key: &str,
    resolve_id: impl Fn(&WindowIds) -> u32,
    bind_id: impl Fn(&mut WindowIds, u32),
    apply: impl Fn(&mut MainMenuState),
    success: impl Fn(&MainMenuState) -> bool,
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    effects.with_main_menu(|menu, effects| {
        let ids = build_window_ids();
        let mut control_id = resolve_id(&ids);
        if control_id == 0 {
            control_id = NameKeyGenerator::name_to_key(cold_name_key);
        }
        let _ = control_id;

        let mut state = &mut menu.state;
        // Soft reset: clear one-shot button latch only. Preserve campaign_selected /
        // show_side / drop_down / launch_challenge so difficulty peels can chain after
        // campaign-side residual without re-entering shell transitions.
        state.button_pushed = false;
        state.dont_allow_transitions = false;
        state.pending_actions.clear();
        state.window_ids = ids.clone();
        let bound_id = resolve_id(&state.window_ids).max(control_id);
        bind_id(&mut state.window_ids, bound_id);
        apply(&mut state);
        success(&state)
    })
}

/// Residual: fire retail `MainMenu.wnd:ButtonOptions` via `GBM_SELECTED`.
/// C++ path queues options layout + ShellMainMenuOptionsSelected hook.
pub fn simulate_main_menu_options_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    simulate_main_menu_button_gadget_selected(
        "MainMenu.wnd:ButtonOptions",
        |ids| ids.options_id,
        |ids, v| ids.options_id = v,
        |state| {
            // Options sets dont_allow_transitions; does not latch button_pushed.
            state.dont_allow_transitions = true;
        },
        |state| state.dont_allow_transitions,
        effects,
    )
}
