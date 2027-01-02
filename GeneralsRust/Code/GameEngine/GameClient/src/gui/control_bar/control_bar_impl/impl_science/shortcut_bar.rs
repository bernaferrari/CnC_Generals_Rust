//! Special power shortcut bar layout, availability, animation, and observer/arrow state.

use super::*;

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Special power shortcut bar
    // C++ ControlBar.cpp:3198-3747
    // ---------------------------------------------------------------------------







    pub fn apply_receiving_shortcuts(&mut self, snapshot: ReceivingShortcutSnapshot) {
        // Replaying a completed tick must not invalidate every command while
        // the camera is rendering between ticks.
        if self.receiving_shortcuts.as_ref() != Some(&snapshot) {
            self.receiving_shortcuts = Some(snapshot);
            self.mark_ui_dirty();
        }
    }






























    // ControlBar.cpp:3692-3716 registers a separate animator for the shortcut
    // parent. SlideRight advances once per ControlBar update, not per draw.




    pub fn get_observer_look_at_player_index(&self) -> Option<i32> {
        if !self.observer_mode {
            return None;
        }
        // A bar-owned target is authoritative for bound native bars. The
        // legacy ingress remains only for ownerless standalone compatibility.
        if let Some(index) = self.context.observer_look_at_player {
            return Some(index);
        }
        super::super::control_bar_observer::observer_look_at_player_index(None)
    }



    /// Feed radar and queued upgrades from PresentationFrame.
    ///
    /// Special-power shortcut buttons are not seeded here: C++
    /// `ControlBar::populateSpecialPowerShortcut` (ControlBar.cpp:3256) builds them only from the
    /// local PlayerTemplate's SpecialPowerShortcutCommandSet
    /// (see `apply_receiving_shortcuts`).
    pub fn sync_radar_and_queues_from_presentation(
        &mut self,
        radar_count: i32,
        radar_disabled: bool,
        queued_upgrades: &[String],
    ) {
        self.presentation_radar_count = radar_count;
        self.presentation_radar_disabled = radar_disabled;
        let mut queued = queued_upgrades.to_vec();
        queued.sort();
        queued.dedup();
        self.presentation_queued_upgrades = queued;
        self.mark_ui_dirty();
    }

    pub fn presentation_radar_count(&self) -> i32 {
        self.presentation_radar_count
    }

    pub fn presentation_radar_disabled(&self) -> bool {
        self.presentation_radar_disabled
    }

    pub fn presentation_queued_upgrades(&self) -> &[String] {
        &self.presentation_queued_upgrades
    }


}
