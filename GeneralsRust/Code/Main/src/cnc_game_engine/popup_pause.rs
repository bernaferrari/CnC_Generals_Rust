use super::*;

/// Result of reconciling C++'s single active popup with Main's independent
/// pause owners.  A popup is allowed to release only a pause that Main marked
/// as its own; a pre-existing pause is deliberately left untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PopupPauseTransition {
    pub(super) popup_pause_owned: bool,
    pub(super) set_paused: Option<bool>,
}

#[inline]
pub(super) fn resolve_popup_pause_transition(
    popup_pause_owned: bool,
    game_paused: bool,
    active_popup_pauses: bool,
    independent_pause_owner: bool,
) -> PopupPauseTransition {
    if independent_pause_owner {
        return PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: None,
        };
    }

    if active_popup_pauses {
        if popup_pause_owned {
            return PopupPauseTransition {
                popup_pause_owned: true,
                set_paused: (!game_paused).then_some(true),
            };
        }

        // A host world that was already paused has an owner Main cannot prove
        // belongs to this popup.  Preserve it instead of claiming/releasing it
        // on a later acknowledgement.
        if game_paused {
            return PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            };
        }

        return PopupPauseTransition {
            popup_pause_owned: true,
            set_paused: Some(true),
        };
    }

    if popup_pause_owned {
        return PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: Some(false),
        };
    }

    PopupPauseTransition {
        popup_pause_owned: false,
        set_paused: None,
    }
}

impl CnCGameEngine {
    /// Keep one active presentation popup's pause separate from Main's other
    /// pause owners.  `None` means the active popup was dismissed.
    pub(crate) fn host_reconcile_active_popup_pause(
        &mut self,
        active_popup: Option<(bool, bool)>,
    ) {
        let transition = resolve_popup_pause_transition(
            self.pause.popup_host_pause_owned,
            self.pause.game_paused,
            active_popup.is_some_and(|(pause, _)| pause),
            self.host_popup_has_independent_pause_owner(),
        );
        self.pause.popup_host_pause_owned = transition.popup_pause_owned;
        if transition.set_paused == Some(true)
            && let Some((_, pause_music)) = active_popup
        {
            self.pause.popup_host_pause_music = pause_music;
        }
        if let Some(paused) = transition.set_paused {
            self.host_set_paused_with_music(paused, self.pause.popup_host_pause_music);
        }
    }

    fn host_popup_has_independent_pause_owner(&self) -> bool {
        self.pause.quit_menu_host_active
            || self.outcome.match_over
            || matches!(
                self.transition.current_state,
                GameState::Menu
                    | GameState::Loading
                    | GameState::Victory
                    | GameState::Defeat
                    | GameState::Exiting
            )
            || matches!(
                self.control.ui_manager.current_screen(),
                Some(Screen::PauseMenu | Screen::Victory)
            )
    }
}
