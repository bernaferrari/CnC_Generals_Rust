//! Optional single-player checkpoints at a completed presentation boundary.
//! Use the same full client + logic archive as GameState::saveGame, never a
//! logic-only snapshot. The per-world timer is local and absent from replays.
use super::*;

#[derive(Default)]
pub(super) struct AutosaveClock {
    anchor: Option<(u32, u32)>,
    recovery: Option<RecoveryMarker>,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<native::PendingCheckpoint>,
}

/// A clean world exit retires the marker. An interrupted process leaves
/// the last completed checkpoint discoverable without changing save bytes.
struct RecoveryMarker {
    path: std::path::PathBuf,
    receipt: String,
}

impl RecoveryMarker {
    fn for_save(save: &std::path::Path) -> std::io::Result<Self> {
        Self::for_metadata(save, save.metadata()?)
    }

    fn for_metadata(save: &std::path::Path, metadata: std::fs::Metadata) -> std::io::Result<Self> {
        let modified = metadata
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos();
        let name = save.file_name().unwrap_or_default().to_string_lossy();
        Ok(Self {
            path: save.with_file_name(".generals-recovery"),
            receipt: format!("{name} {} {modified}", metadata.len()),
        })
    }

    fn matches(&self) -> bool {
        std::fs::read_to_string(&self.path).is_ok_and(|v| v == self.receipt)
    }

    #[cfg(any(test, target_arch = "wasm32"))]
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
        if std::thread::panicking() {
            // A detached writer owns only temporary files. Keep the last
            // completed marker available for recovery after a crash.
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pending) = self.pending.take() {
            // A world transition must not leave a writer publishing into
            // its successor's profile. Drain it without entering the old UI.
            if let Err(error) = pending.publish(false) {
                log::warn!("Could not finish retiring world's checkpoint: {error}");
            }
        }
        if let Some(marker) = &self.recovery {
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
        if let Ok(marker) = RecoveryMarker::for_save(save)
            && marker.matches()
        {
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pending) = &self.autosave_clock.pending {
            if !pending.finished() {
                return;
            }
            self.finish_pending_checkpoint();
        }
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
        let default_minutes = self
            .gpui_menu
            .as_ref()
            .filter(|h| h.in_process_mode)
            .map_or(0, |host| host.play_value("AutosaveMinutes"));
        #[cfg(not(gpui_menu_native))]
        let default_minutes = 0;
        let preferences = self.ui_manager.options_preferences_mut();
        if !self.autosave_clock.due(
            frame,
            preferences.get_int_or("AutosaveMinutes", default_minutes),
        ) {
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.start_checkpoint(&slot, &info) {
            #[cfg(feature = "game_client")]
            self.save_capture.finish_checkpoint(false);
            log::warn!("Could not start {slot}: {error}");
            self.host_push_info_message("Could not save the automatic checkpoint.");
        }
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = self.host_save_game_authority(&slot, &info) {
            log::warn!("Could not write {slot}: {error}");
            self.host_push_info_message("Could not save the automatic checkpoint.");
        } else if let Ok(marker) =
            RecoveryMarker::for_save(&self.save_file_manager.get_save_path(&slot))
        {
            if let Err(error) = marker.publish() {
                log::warn!("Could not mark recovery checkpoint: {error}");
            } else {
                self.autosave_clock.recovery = Some(marker);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{CnCGameEngine, RecoveryMarker, SaveFileType, SaveGameInfo};
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};
    use std::thread::JoinHandle;
    use std::time::{Instant, SystemTime};
    use tempfile::NamedTempFile;

    /// A save may have been renamed, deleted or promoted from an automatic
    /// slot while compression was running. Never publish over that change.
    #[derive(PartialEq)]
    struct SlotVersion {
        date: SystemTime,
        modified: SystemTime,
        length: u64,
        #[cfg(unix)]
        inode: u64,
    }

    impl SlotVersion {
        fn read(path: &Path) -> Result<Option<Self>, String> {
            let metadata = match path.symlink_metadata() {
                Ok(metadata) if metadata.is_file() => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                _ => return Err("checkpoint slot is not a regular file".into()),
            };
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let info: SaveGameInfo =
                generals_save::read_metadata(file).map_err(|e| e.to_string())?;
            if info.save_type != SaveFileType::AutoSave {
                return Err("checkpoint slot is protected".into());
            }
            Ok(Some(Self {
                date: info.save_date,
                modified: metadata.modified().map_err(|e| e.to_string())?,
                length: metadata.len(),
                #[cfg(unix)]
                inode: std::os::unix::fs::MetadataExt::ino(&metadata),
            }))
        }
    }

    fn stage(directory: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
        let mut file = NamedTempFile::new_in(directory)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    struct StagedCheckpoint {
        archive: NamedTempFile,
        companions: Vec<(NamedTempFile, PathBuf)>,
        recovery: Option<(NamedTempFile, RecoveryMarker)>,
    }

    impl StagedCheckpoint {
        fn prepare(
            path: &Path,
            bytes: &[u8],
            preview: Option<Vec<u8>>,
            plans: Option<Vec<u8>>,
        ) -> io::Result<Self> {
            let directory = path.parent().unwrap_or_else(|| Path::new("."));
            let archive = stage(directory, bytes)?;
            let mut companions = Vec::new();
            for (extension, bytes) in [("preview.json", preview), ("plans.json", plans)] {
                if let Some(bytes) = bytes {
                    match stage(directory, &bytes) {
                        Ok(file) => companions.push((file, path.with_extension(extension))),
                        Err(error) => log::warn!("Could not stage {extension}: {error}"),
                    }
                }
            }
            // The atomic rename preserves the staged file's modification time.
            let recovery = archive
                .as_file()
                .metadata()
                .and_then(|metadata| RecoveryMarker::for_metadata(path, metadata))
                .and_then(|marker| Ok((stage(directory, marker.receipt.as_bytes())?, marker)))
                .map_err(|error| log::warn!("Cannot stage checkpoint marker: {error}"))
                .ok();
            Ok(Self {
                archive,
                companions,
                recovery,
            })
        }

        fn publish(
            self,
            path: &Path,
            expected: Option<SlotVersion>,
            mark: bool,
        ) -> Result<Option<RecoveryMarker>, String> {
            if SlotVersion::read(path)? != expected {
                return Err("checkpoint slot changed while saving".into());
            }
            if expected.is_none() {
                self.archive.persist_noclobber(path)
            } else {
                self.archive.persist(path)
            }
            .map_err(|error| error.error.to_string())?;
            crate::cnc_game_engine::save_preview::remove(path);
            for (file, destination) in self.companions {
                if let Err(error) = file.persist(&destination) {
                    log::warn!("Could not publish {}: {error}", destination.display());
                }
            }
            if mark && let Some((file, marker)) = self.recovery {
                match file.persist(&marker.path) {
                    Ok(_) => return Ok(Some(marker)),
                    Err(error) => log::warn!("Cannot publish checkpoint marker: {error}"),
                }
            }
            Ok(None)
        }
    }

    /// The worker never replaces a slot or publishes a marker. A host holds
    /// at most one frozen archive, and orders all final renames with user I/O.
    pub(super) struct PendingCheckpoint {
        path: PathBuf,
        expected: Option<SlotVersion>,
        writer: JoinHandle<Result<StagedCheckpoint, String>>,
    }

    impl PendingCheckpoint {
        pub(super) fn finished(&self) -> bool {
            self.writer.is_finished()
        }

        pub(super) fn publish(self, mark: bool) -> Result<Option<RecoveryMarker>, String> {
            let staged = self
                .writer
                .join()
                .map_err(|_| "checkpoint writer panicked")??;
            staged.publish(&self.path, self.expected, mark)
        }
    }

    impl CnCGameEngine {
        pub(super) fn start_checkpoint(
            &mut self,
            slot: &str,
            info: &SaveGameInfo,
        ) -> Result<(), String> {
            let started = Instant::now();
            let path = self.save_file_manager.get_save_path(slot);
            let expected = SlotVersion::read(&path)?;
            let save = self.capture_host_save(slot, info)?;
            #[cfg(feature = "game_client")]
            let preview = self.capture_checkpoint_preview(&path, info.save_date);
            #[cfg(not(feature = "game_client"))]
            let preview = None;
            #[cfg(gpui_menu_native)]
            let plans = self.capture_pending_plans(info.save_date);
            let writer = std::thread::Builder::new()
                .name("checkpoint-writer".into())
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    let started = Instant::now();
                    let bytes = save.encode().map_err(|error| error.to_string())?;
                    let encoding = started.elapsed();
                    #[cfg(gpui_menu_native)]
                    let plans = plans.and_then(|plans| {
                        plans
                            .encode_for_archive(&bytes)
                            .map_err(|error| log::warn!("Cannot encode checkpoint plans: {error}"))
                            .ok()
                    });
                    #[cfg(not(gpui_menu_native))]
                    let plans = None;
                    let staged = StagedCheckpoint::prepare(&save.path, &bytes, preview, plans)
                        .map_err(|error| error.to_string())?;
                    log::info!(
                        "Automatic checkpoint encoding={encoding:?} staging={:?} bytes={}",
                        started.elapsed() - encoding,
                        bytes.len()
                    );
                    Ok(staged)
                })
                .map_err(|error| error.to_string())?;
            self.autosave_clock.pending = Some(PendingCheckpoint {
                path,
                expected,
                writer,
            });
            log::info!("Automatic checkpoint host capture={:?}", started.elapsed());
            Ok(())
        }

        pub(in crate::cnc_game_engine) fn finish_pending_checkpoint(&mut self) {
            let Some(pending) = self.autosave_clock.pending.take() else {
                return;
            };
            let path = pending.path.clone();
            let result = pending.publish(true).map(|marker| {
                if let Some(marker) = marker {
                    self.autosave_clock.recovery = Some(marker);
                }
            });
            #[cfg(feature = "game_client")]
            self.save_capture.finish_checkpoint(result.is_ok());
            if let Err(error) = &result {
                log::warn!("Could not finish {}: {error}", path.display());
                self.host_push_info_message("Could not save the automatic checkpoint.");
            }
            self.surface_save_game_ui_feedback(&path, &result);
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::save_load::GameDifficulty;
        use std::time::{Duration, UNIX_EPOCH};

        fn archive(kind: SaveFileType, serial: u64) -> Vec<u8> {
            let info = SaveGameInfo {
                filename: "autosave_01".into(),
                display_name: "Checkpoint".into(),
                description: String::new(),
                map_name: "Map".into(),
                pristine_map_name: None,
                campaign_side: None,
                mission_number: None,
                save_date: UNIX_EPOCH + Duration::from_secs(serial),
                game_version: "test".into(),
                play_time: Duration::ZERO,
                difficulty: GameDifficulty::Medium,
                save_type: kind,
            };
            generals_save::encode_with_metadata(&serial, &info).unwrap()
        }

        fn pending(path: &Path, bytes: Vec<u8>) -> PendingCheckpoint {
            let expected = SlotVersion::read(path).unwrap();
            let destination = path.to_owned();
            let writer = std::thread::spawn(move || {
                StagedCheckpoint::prepare(
                    &destination,
                    &bytes,
                    Some(b"preview".to_vec()),
                    Some(b"plans".to_vec()),
                )
                .map_err(|error| error.to_string())
            });
            PendingCheckpoint {
                path: path.to_owned(),
                expected,
                writer,
            }
        }

        #[test]
        fn checkpoint_worker_stages_only_and_retirement_never_leaves_a_marker() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("autosave_01.sav");
            let original = archive(SaveFileType::AutoSave, 1);
            let staged = StagedCheckpoint::prepare(&path, &original, None, None).unwrap();
            assert!(!path.exists());
            assert!(!dir.path().join(".generals-recovery").exists());
            let marker = staged.publish(&path, None, true).unwrap().unwrap();
            assert!(RecoveryMarker::for_save(&path).unwrap().matches());
            let next = archive(SaveFileType::AutoSave, 2);
            let mut clock = super::super::AutosaveClock::default();
            clock.recovery = Some(marker);
            clock.pending = Some(pending(&path, next.clone()));
            drop(clock);
            assert_eq!(std::fs::read(&path).unwrap(), next);
            assert_eq!(
                std::fs::read(path.with_extension("preview.json")).unwrap(),
                b"preview"
            );
            assert_eq!(
                std::fs::read(path.with_extension("plans.json")).unwrap(),
                b"plans"
            );
            assert!(!dir.path().join(".generals-recovery").exists());
        }

        #[test]
        fn checkpoint_does_not_replace_newer_manual_deleted_or_corrupt_slots() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("autosave_01.sav");
            for replacement in [
                Some(archive(SaveFileType::Normal, 1)),
                Some(archive(SaveFileType::AutoSave, 3)),
                Some(b"corrupt".to_vec()),
                None,
            ] {
                std::fs::write(&path, archive(SaveFileType::AutoSave, 1)).unwrap();
                let attempt = pending(&path, archive(SaveFileType::AutoSave, 2));
                if let Some(bytes) = &replacement {
                    std::fs::write(&path, bytes).unwrap();
                } else {
                    std::fs::remove_file(&path).unwrap();
                }
                assert!(attempt.publish(true).is_err());
                assert_eq!(std::fs::read(&path).ok(), replacement);
                assert!(!path.with_extension("preview.json").exists());
                assert!(!dir.path().join(".generals-recovery").exists());
            }
            let attempt = pending(&path, archive(SaveFileType::AutoSave, 4));
            let manual = archive(SaveFileType::Normal, 5);
            std::fs::write(&path, &manual).unwrap();
            assert!(attempt.publish(true).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), manual);
            assert_eq!(dir.path().read_dir().unwrap().count(), 1);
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
