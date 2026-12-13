//! Optional single-player checkpoints at a completed presentation boundary.
//! Use the same full client + logic archive as GameState::saveGame, never a
//! logic-only snapshot. The per-world timer is local and absent from replays.
use super::*;

#[derive(Default)]
pub(super) struct AutosaveClock {
    anchor: Option<(u32, u32)>,
}

impl AutosaveClock {
    fn due(&mut self, frame: u32, minutes: i32) -> bool {
        if !(1..=60).contains(&minutes) {
            self.anchor = None;
            return false;
        }
        let period = minutes as u32 * 60 * game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
        let (start, previous_period) = self.anchor.get_or_insert((frame, period));
        if *previous_period != period || frame < *start {
            self.anchor = Some((frame, period));
            return false;
        }
        if frame - *start < period {
            return false;
        }
        // Consume the interval before I/O. A full disk must not open a new
        // error dialog on every frame, or immediately after dismissing one.
        *start = frame;
        true
    }
}

impl CnCGameEngine {
    pub(super) fn tick_autosave(&mut self) {
        if self.current_state != GameState::InGame
            || self.pending_state.is_some()
            || self.game_paused
            || self.match_over
            || self.game_logic.is_paused()
            || self.presentation_or_boot_time_frozen()
            || self.presentation_or_boot_in_replay_game()
            || self.host_is_in_multiplayer_game()
            || !matches!(
                self.presentation_or_live_game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
        {
            return;
        }
        let frame = self.presentation_or_boot_logic_frame();
        let preferences = self.ui_manager.options_preferences_mut();
        if !self
            .autosave_clock
            .due(frame, preferences.get_int_or("AutosaveMinutes", 0))
        {
            return;
        }
        let count = preferences.get_int_or("AutosaveSlots", 3).clamp(1, 10);
        let Some(slot) = self.save_file_manager.next_autosave_slot(count) else {
            self.host_push_info_message("Autosave unavailable. All automatic slots are protected.");
            return;
        };
        let label = format!(
            "Autosave · {}",
            self.default_ui_save_description(&self.presentation_or_boot_map_name())
        );
        let info = self.build_save_info(&slot, &label, &label, SaveFileType::AutoSave);
        if let Err(error) = self.host_save_game_authority(&slot, &info) {
            log::warn!("Could not write {slot}: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_clock_follows_logic_frames_without_bursts_or_cross_world_leaks() {
        let mut a = AutosaveClock::default();
        let mut b = AutosaveClock::default();
        assert!(!a.due(30, 1));
        assert!(!b.due(500, 1));
        assert!(!a.due(1829, 1));
        assert!(a.due(1831, 1));
        assert!(!a.due(1831, 1));
        assert!(!b.due(1831, 1));
        assert!(b.due(2300, 1));
        assert!(!a.due(4000, 0));
        assert!(!a.due(4001, 1));
        assert!(!a.due(5801, 2));
        assert!(!a.due(3, 2));
        assert!(a.due(3603, 2));
        assert!(!a.due(8000, -1));
    }
}
