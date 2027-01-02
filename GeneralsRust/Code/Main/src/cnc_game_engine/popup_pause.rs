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

/// A popup is known by its generation; zero means that there is none.
fn popup_acknowledgement_matches_active_generation(
    active_popup_generation: Option<usize>,
    popup_generation: usize,
) -> bool {
    popup_generation != 0 && active_popup_generation == Some(popup_generation)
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

    /// Close the script popup that the player acknowledged, unless another one
    /// has replaced it since.
    pub(super) fn host_dismiss_in_game_popup_message(&mut self, popup_generation: usize) {
        if popup_acknowledgement_matches_active_generation(
            self.game_logic.active_popup_message_generation(),
            popup_generation,
        ) {
            self.retire_active_popup();
        }
    }

    /// A popup never outlives the world that showed it.
    pub(super) fn host_invalidate_active_popup_for_world_boundary(&mut self) {
        self.retire_active_popup();
    }

    fn retire_active_popup(&mut self) {
        self.game_logic.take_popup_message_requests();
        if let Some(pres) = self.render.render_pipeline.presentation_frame_mut() {
            pres.messages.pending_popup_messages.clear();
        }
        if let Some(pres) = self
            .last_presentation_frame
            .as_mut()
            .map(std::sync::Arc::make_mut)
        {
            pres.messages.pending_popup_messages.clear();
        }
        // The host record is retired first. Destroy callbacks still observe
        // the paused outgoing world, as in clearPopupMessageData in C++.
        self.control.game_client.clear_owned_popup_message();
        // Preserve independent pause owners when releasing this popup's pause.
        self.host_reconcile_active_popup_pause(None);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_pause_ownership_releases_only_the_pause_it_created() {
        // pause -> nonpause: replacement releases the popup-owned pause.
        let paused_popup = resolve_popup_pause_transition(false, false, true, false);
        assert_eq!(
            paused_popup,
            PopupPauseTransition {
                popup_pause_owned: true,
                set_paused: Some(true),
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(true, true, false, false),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: Some(false),
            }
        );

        // nonpause -> pause: only the newer pause becomes host-owned.
        assert_eq!(
            resolve_popup_pause_transition(false, false, false, false),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(false, false, true, false),
            paused_popup
        );

        // An acknowledgement/replacement while another owner has paused the
        // match clears Main's stale popup marker but never resumes that owner.
        assert_eq!(
            resolve_popup_pause_transition(true, true, false, true),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(false, true, false, true),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
    }

    #[test]
    fn popup_acknowledgements_require_the_current_live_generation() {
        const POPUP_A: usize = 71;
        const POPUP_B: usize = 72;

        assert!(popup_acknowledgement_matches_active_generation(
            Some(POPUP_B),
            POPUP_B
        ));
        assert!(
            !popup_acknowledgement_matches_active_generation(Some(POPUP_B), POPUP_A),
            "a delayed acknowledgement for replacement A must not consume B"
        );
        assert!(
            !popup_acknowledgement_matches_active_generation(Some(POPUP_B), 0),
            "zero is an explicit fail-closed no-popup identity"
        );
        assert!(
            !popup_acknowledgement_matches_active_generation(None, POPUP_B),
            "a world reset/replacement has no retained popup to dismiss"
        );
    }
}
