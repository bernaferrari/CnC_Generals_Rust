//! Optional single-player checkpoints at a completed presentation boundary.
//! Use the same full client + logic archive as GameState::saveGame, never a
//! logic-only snapshot. The per-world timer is local and absent from replays.
use super::*;

#[derive(Default)]
pub(super) struct AutosaveClock {
    anchor: Option<(u32, u32)>,
    recovery: Option<RecoveryMarker>,
}

/// A clean world exit retires the marker. An interrupted process leaves
/// the last completed checkpoint discoverable without changing save bytes.
struct RecoveryMarker {
    path: std::path::PathBuf,
    receipt: String,
}

impl RecoveryMarker {
    fn for_save(save: &std::path::Path) -> std::io::Result<Self> {
        let metadata = save.metadata()?;
        let modified = metadata.modified()?.duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?.as_nanos();
        let name = save.file_name().unwrap_or_default().to_string_lossy();
        Ok(Self {
            path: save.with_file_name(".generals-recovery"),
            receipt: format!("{name} {} {modified}", metadata.len()),
        })
    }

    fn matches(&self) -> bool {
        std::fs::read_to_string(&self.path).is_ok_and(|v| v == self.receipt)
    }

    fn publish(&self) -> std::io::Result<()> {
        use std::io::Write;
        let parent = self.path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "recovery path has no parent",
            )
        })?;
        let mut pending = tempfile::NamedTempFile::new_in(parent)?;
        pending.write_all(self.receipt.as_bytes())?;
        pending.as_file().sync_all()?;
        pending.persist(&self.path)?;
        Ok(())
    }

    fn retire(&self) {
        if self.matches() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Drop for AutosaveClock {
    fn drop(&mut self) {
        if !std::thread::panicking() && let Some(marker) = &self.recovery {
            marker.retire();
        }
    }
}

#[cfg(gpui_menu_native)]
pub(super) fn interrupted_checkpoint(save: &std::path::Path) -> bool {
    RecoveryMarker::for_save(save).is_ok_and(|marker| marker.matches())
}

impl AutosaveClock {
    pub(super) fn resumed(&mut self, save: &std::path::Path) {
        if let Ok(marker) = RecoveryMarker::for_save(save) && marker.matches() {
            self.recovery = Some(marker);
        }
    }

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
        #[cfg(gpui_menu_native)]
        let default_minutes = self.gpui_menu.as_ref().filter(|h| h.in_process_mode)
            .map_or(0, |host| host.play_value("AutosaveMinutes"));
        #[cfg(not(gpui_menu_native))]
        let default_minutes = 0;
        let preferences = self.ui_manager.options_preferences_mut();
        if !self
            .autosave_clock
            .due(frame, preferences.get_int_or("AutosaveMinutes", default_minutes))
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
            self.host_push_info_message("Could not save the automatic checkpoint.");
        } else if let Ok(marker) = RecoveryMarker::for_save(&self.save_file_manager.get_save_path(&slot)) {
            if let Err(error) = marker.publish() {
                log::warn!("Could not mark recovery checkpoint: {error}");
            } else {
                self.autosave_clock.recovery = Some(marker);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_recovery_identifies_only_the_latest_intact_slot() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("autosave_01.sav");
        let b = dir.path().join("autosave_02.sav");
        std::fs::write(&a, "first").unwrap();
        std::fs::write(&b, "second").unwrap();
        let old = RecoveryMarker::for_save(&a).unwrap();
        let last = RecoveryMarker::for_save(&b).unwrap();
        old.publish().unwrap();
        assert!(old.matches());
        last.publish().unwrap();
        old.retire();
        assert!(last.matches());
        std::fs::write(&b, "manual replacement").unwrap();
        assert!(!RecoveryMarker::for_save(&b).unwrap().matches());
        let mut clock = AutosaveClock::default();
        clock.recovery = Some(last);
        drop(clock);
        assert!(!dir.path().join(".generals-recovery").exists());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "manual replacement");
    }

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
