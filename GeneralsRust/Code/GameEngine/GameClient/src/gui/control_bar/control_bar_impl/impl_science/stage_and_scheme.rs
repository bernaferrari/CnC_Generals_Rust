//! Bar stage, local player changes and rank or point notifications.

use super::*;

impl ControlBar {
    pub fn get_control_bar_stage(&self) -> ControlBarStage {
        self.control_bar_stage
    }

    /// C++ ControlBar.cpp:2740-2765: a new local player starts without a context.
    pub fn reset_for_local_player(&mut self, observer: bool, effects: &mut UiEffects<'_>) {
        self.observer_mode = observer;
        self.clear_observer_target_owned();
        let state = if observer {
            ControlBarState::Observer
        } else {
            ControlBarState::None
        };
        let _ = self.switch_to_context(state, effects);
        self.mark_ui_dirty();
    }

    /// Callbacks can precede this tick's frozen presentation, so the value is
    /// kept until the next one arrives.
    pub fn on_rank_or_points_changed(&mut self, purchase_points: i32) {
        self.science_state.live_science_purchase_points = Some(purchase_points);
        self.mark_ui_dirty();
    }
}
