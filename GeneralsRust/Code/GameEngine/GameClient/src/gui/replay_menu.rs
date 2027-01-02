//! The replay library: which recordings exist, whether this build can play
//! them faithfully, and copying or deleting one (ReplayMenu.cpp).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::game_text::GameText;
use crate::map_util::MapCache;
use chrono::{DateTime, Local, Timelike};
use game_engine::common::recorder::{self, ReplayHeader, ReplayMenuMetadataLimits};

/// One recording in the library.
#[derive(Debug, Clone)]
pub struct ReplayListEntry {
    pub name: String,
    pub date: String,
    pub version: String,
    pub map: String,
    /// False when another build or other game data recorded it.
    pub compatible: bool,
    pub filename: String,
}

/// The host's replay folder, game version and definitions.
#[derive(Clone, Debug)]
pub struct ReplayMenuInputs {
    pub replay_directory: PathBuf,
    pub replay_extension: String,
    pub last_replay_filename: String,
    pub current_version: String,
    pub current_version_number: u32,
    pub current_exe_crc: u32,
    pub current_ini_crc: u32,
    pub limits: ReplayMenuMetadataLimits,
    pub map_cache: Arc<Mutex<MapCache>>,
}

/// The slot values a replay may use with the loaded definitions.
pub fn replay_metadata_limits() -> ReplayMenuMetadataLimits {
    use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
    use game_engine::common::rts::player_template::get_player_template_store;
    ReplayMenuMetadataLimits {
        color_count: with_multiplayer_settings(|settings| settings.get_num_colors()),
        player_template_count: get_player_template_store().get_player_template_count(),
    }
}

/// Finish writing in the destination directory before replacing an older replay.
/// A failed read, short write or failed rename must leave the previous file intact.
pub(crate) fn copy_replay_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    let mut input = fs::File::open(source)?;
    let mut staged = tempfile::NamedTempFile::new_in(
        destination.parent().ok_or(std::io::ErrorKind::InvalidInput)?,
    )?;
    std::io::copy(&mut input, &mut staged)?;
    staged.as_file().sync_all()?;
    staged.persist(destination).map_err(|err| err.error)?;
    Ok(())
}

pub struct ReplayMenu {
    inputs: ReplayMenuInputs,
    entries: Vec<ReplayListEntry>,
    selected: Option<usize>,
}

impl ReplayMenu {
    /// Read the replay folder and select the first recording.
    pub fn open(inputs: ReplayMenuInputs) -> Self {
        let mut menu = Self { inputs, entries: Vec::new(), selected: None };
        menu.refresh();
        menu
    }

    fn refresh(&mut self) {
        let mut maps = self.inputs.map_cache.lock().unwrap_or_else(|error| error.into_inner());
        maps.update_cache();
        let extension = self.inputs.replay_extension.trim_start_matches('.');
        self.entries = fs::read_dir(&self.inputs.replay_directory)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|found| found == extension))
            .filter_map(|path| self.read_entry(&path, &maps))
            .collect();
        self.selected = (!self.entries.is_empty()).then_some(0);
    }

    /// `None` when the file is not a replay this build understands.
    fn read_entry(&self, path: &Path, maps: &MapCache) -> Option<ReplayListEntry> {
        let header = recorder::inspect_replay_header(path).ok()?;
        let map = replay_map(&header.game_options, self.inputs.limits)?;
        let filename = path.file_name()?.to_str()?.to_owned();
        let stem = filename.strip_suffix(&self.inputs.replay_extension).unwrap_or(&filename);
        let name = if stem.eq_ignore_ascii_case(&self.inputs.last_replay_filename) {
            GameText::fetch("GUI:LastReplay")
        } else {
            stem.to_owned()
        };
        // ReplayMenu.cpp:149 shows only the time of day, in the system's format.
        let time = DateTime::<Local>::from(header.time_val);
        let date = game_engine::System::SaveGame::format_system_locale_time(
            time.hour() as u16,
            time.minute() as u16,
        );
        Some(ReplayListEntry {
            name,
            date,
            map: map_display_name(&map, maps),
            compatible: self.is_compatible(&header),
            version: header.version_string,
            filename,
        })
    }

    fn is_compatible(&self, header: &ReplayHeader) -> bool {
        header.version_string == self.inputs.current_version
            && header.version_number == self.inputs.current_version_number
            && header.exe_crc == self.inputs.current_exe_crc
            && header.ini_crc == self.inputs.current_ini_crc
    }

    pub fn entries(&self) -> &[ReplayListEntry] {
        &self.entries
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, index: usize) {
        if index < self.entries.len() {
            self.selected = Some(index);
        }
    }

    pub fn selected_filename(&self) -> Option<&str> {
        Some(&self.entries[self.selected?].filename)
    }

    /// Delete the recording shown at confirmation, or copy it to the desktop.
    pub fn apply_file_action(&mut self, filename: &str, delete: bool) -> std::io::Result<()> {
        if !self.entries.iter().any(|entry| entry.filename == filename) {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        let source = self.inputs.replay_directory.join(filename);
        if delete {
            let result = fs::remove_file(source);
            // ReplayMenu.cpp:593-619 refreshes even when a stale entry is gone.
            self.refresh();
            result
        } else {
            let desktop = desktop_directory().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "Desktop folder unavailable")
            })?;
            copy_replay_file(&source, &desktop.join(filename))
        }
    }
}

/// The recorded map, or `None` when the game options don't decode.
fn replay_map(options: &str, limits: ReplayMenuMetadataLimits) -> Option<String> {
    let metadata = recorder::decode_replay_menu_metadata(options, limits)?;
    let ports_fit = metadata.slots.iter().all(|slot| u16::try_from(slot.port).is_ok());
    ports_fit.then_some(metadata.map)
}

/// C++ ReplayMenu.cpp:157-165: the map's display name, or its file name.
fn map_display_name(map: &str, maps: &MapCache) -> String {
    maps.find_map(&map.to_lowercase())
        .map(|found| found.display_name.as_str().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| map.rsplit(['\\', '/']).next().unwrap_or(map).to_string())
}

fn desktop_directory() -> Option<PathBuf> {
    let home = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    let desktop = PathBuf::from(std::env::var_os(home)?).join("Desktop");
    desktop.exists().then_some(desktop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::ini_map_cache::{MapMetaData, UnicodeString};
    use game_engine::common::recorder::{Recorder, RecorderOwnerInputs};
    use game_engine::common::version::get_version;

    const LIMITS: ReplayMenuMetadataLimits =
        ReplayMenuMetadataLimits { color_count: 4, player_template_count: 5 };

    fn inputs(directory: &Path) -> ReplayMenuInputs {
        let version = get_version();
        ReplayMenuInputs {
            replay_directory: directory.into(),
            replay_extension: ".rep".into(),
            last_replay_filename: "00000000".into(),
            current_version: version.get_unicode_version(),
            current_version_number: version.get_version_number(),
            current_exe_crc: 2,
            current_ini_crc: 3,
            limits: LIMITS,
            map_cache: Arc::new(Mutex::new(MapCache::new_owned())),
        }
    }

    fn entry(filename: &str) -> ReplayListEntry {
        ReplayListEntry {
            name: "Last replay".into(),
            date: String::new(),
            version: String::new(),
            map: String::new(),
            compatible: true,
            filename: filename.into(),
        }
    }

    #[test]
    fn a_recording_is_listed_with_its_compatibility() {
        crate::test_support::ensure_ambient_host();
        if matches!(
            crate::test_process::run_bounded(
                module_path!(),
                "a_recording_is_listed_with_its_compatibility"
            ),
            crate::test_process::TestProcess::ParentVerified
        ) {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // The child owns the map cache's folder; never touch the user's own.
        game_engine::common::global_data::write()
            .set_user_data_dir(dir.path().join("UserData").to_string_lossy().into_owned());
        let replays = dir.path().join("Replays");
        let mut writer = Recorder::new_owned(RecorderOwnerInputs {
            map: "Maps/Listed".into(),
            seed: 59,
            replay_directory: replays.clone(),
            exe_crc: 2,
            ini_crc: 3,
            save_stats: false,
            stats_directory: dir.path().join("Stats"),
        });
        writer.start_recording(0, 1, 0, 30).unwrap();
        writer.stop_recording();
        fs::write(replays.join("broken.rep"), b"not a replay").unwrap();

        let menu = ReplayMenu::open(inputs(&replays));
        assert_eq!(menu.entries().len(), 1);
        assert!(menu.entries()[0].compatible);
        assert_eq!(menu.selected(), Some(0));
        let other = ReplayMenu::open(ReplayMenuInputs { current_ini_crc: 4, ..inputs(&replays) });
        assert!(!other.entries()[0].compatible);
    }

    #[test]
    fn game_options_must_decode_within_the_definitions() {
        let valid = "US=1;M=00Maps/Listed;MC=A;MS=12;SD=7;C=100;SR=0;SC=10000;O=N;S=HOwner,1020304,8086,TT,3,4,5,3,2:CE,1,2,3,0:O:X:X:X:X:X:;";
        assert_eq!(replay_map(valid, LIMITS).as_deref(), Some("Maps\\Listed\\Listed.map"));
        for (from, to) in [(",8086,", ",65536,"), (",8086,", ",bad,"), ("TT,3,4", "TT,9,4"), ("S=H", "UNKNOWN=1;S=H")] {
            assert_eq!(replay_map(&valid.replacen(from, to, 1), LIMITS), None, "{from} -> {to}");
        }
    }

    #[test]
    fn a_replay_named_like_the_last_one_keeps_its_own_file() {
        crate::test_support::ensure_ambient_host();
        let dir = tempfile::tempdir().unwrap();
        let mut menu = ReplayMenu { inputs: inputs(dir.path()), entries: Vec::new(), selected: None };
        assert_eq!(menu.selected_filename(), None);
        for file in ["Last Replay.rep", "00000000.rep"] {
            fs::write(dir.path().join(file), b"fixture").unwrap();
            menu.entries.push(entry(file));
        }
        menu.select(0);
        let file = menu.selected_filename().unwrap().to_owned();
        assert_eq!(file, "Last Replay.rep");
        menu.select(1);
        menu.select(9);
        assert_eq!(menu.selected_filename(), Some("00000000.rep"));
        menu.apply_file_action(&file, true).unwrap();
        assert!(!dir.path().join(&file).exists());
        assert!(dir.path().join("00000000.rep").exists());
        assert!(menu.apply_file_action(&file, true).is_err());
    }

    #[test]
    fn replacing_a_copy_keeps_the_old_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("source.rep");
        let destination = dir.path().join("saved.rep");
        fs::write(&destination, b"old").unwrap();
        assert!(copy_replay_file(&original, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"old");
        fs::write(&original, b"entire new recording").unwrap();
        copy_replay_file(&original, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"entire new recording");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn maps_show_their_cached_name_or_file_name() {
        crate::test_support::ensure_ambient_host();
        let mut maps = MapCache::new_owned();
        let path = "maps/owned_peak/owned_peak.map".to_string();
        let metadata = MapMetaData {
            file_name: path.clone(),
            display_name: UnicodeString::from_string("Owned Peak".into()),
            ..Default::default()
        };
        maps.insert_map_metadata_for_tests(path.clone(), metadata);
        assert_eq!(map_display_name(&path, &maps), "Owned Peak");
        assert_eq!(map_display_name(r"maps\alpine\alpine.map", &maps), "alpine.map");
        assert_eq!(map_display_name("", &maps), "");
    }
}
