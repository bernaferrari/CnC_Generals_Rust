//! Presentation callbacks and window tracking for one script interpreter.

use std::cell::RefCell;

#[derive(Default)]
struct ScriptPresentationState {
    suppress_new_windows: bool,
    win_lose_window_layout: Option<String>,
    campaign_victorious: bool,
    shown_mp_local_defeat_window: bool,
}

/// The interpreter tracks each window change before invoking the receiving UI.
/// Callback registration survives an interpreter reset.
#[derive(Default)]
pub struct ScriptPresentation {
    state: RefCell<ScriptPresentationState>,
}

impl ScriptPresentation {
    pub(super) fn reset(&mut self) {
        *self.state.get_mut() = ScriptPresentationState::default();
    }

    pub fn record_window_close(&self, suppress_new_windows: bool) {
        let mut state = self.state.borrow_mut();
        state.suppress_new_windows = suppress_new_windows;
        state.win_lose_window_layout = None;
    }

    /// Record a creation attempt before dispatching to the UI.
    pub fn record_window_open(&self, layout: &str) -> bool {
        let mut state = self.state.borrow_mut();
        if state.suppress_new_windows {
            return false;
        }
        state.win_lose_window_layout = Some(layout.to_owned());
        true
    }

    pub fn win_lose_window(&self) -> Option<String> {
        self.state.borrow().win_lose_window_layout.clone()
    }

    pub fn set_campaign_victorious(&self, victorious: bool) {
        self.state.borrow_mut().campaign_victorious = victorious;
    }

    pub fn set_shown_mp_local_defeat_window(&self, shown: bool) {
        self.state.borrow_mut().shown_mp_local_defeat_window = shown;
    }

    pub fn has_shown_mp_local_defeat_window(&self) -> bool {
        self.state.borrow().shown_mp_local_defeat_window
    }

    pub fn campaign_victorious(&self) -> bool {
        self.state.borrow().campaign_victorious
    }
}
