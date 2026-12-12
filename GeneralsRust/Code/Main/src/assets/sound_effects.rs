use std::collections::HashMap;
use std::path::Path;

/// Parsed `SoundEffects.ini` lookup table (`AudioEvent` -> concrete sound variants).
#[derive(Debug, Clone, Default)]
pub struct SoundEffectsTable {
    events: HashMap<String, Vec<String>>,
}

impl SoundEffectsTable {
    pub fn load_default() -> Option<Self> {
        // A running application owns its mounted loose files and BIG members.
        // Only standalone tools need discovery outside that application.
        if let Some(table) = read_published_filesystem() {
            return Some(table);
        }
        // C++ AudioManager::init (GameAudio.cpp:192-193) loads Default then
        // Data\\INI\\SoundEffects.ini. Search cwd plus extracted INIZH trees so
        // cargo-test / live-boot cwd still finds the retail file.
        let mut paths = Vec::new();
        if let Some(path) = game_engine::common::system::install_layout::resolve_data_ini_file(
            "Data/INI/SoundEffects.ini",
        ) {
            paths.push(path);
        }
        if let Some(path) = game_engine::common::system::install_layout::resolve_data_ini_file(
            "Data/INI/Default/SoundEffects.ini",
        ) {
            paths.push(path);
        }

        for path in paths {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let table = Self::from_text(&text);
                if !table.events.is_empty() {
                    return Some(table);
                }
            }
        }

        // C++ reads this INI through TheFileSystem: an authoritative loose
        // file wins, otherwise the mounted INIZH.big member is the source.
        // Loose extraction trees on developer machines can contain a pasted
        // catalog-shaped artifact under this name; install_layout correctly
        // refuses it as an override, so the archive fallback is part of the
        // same lookup rather than a test convenience.
        fn read_archived(
            files: &mut crate::assets::ArchiveFileSystem,
        ) -> Option<SoundEffectsTable> {
            for name in [
                "Data/INI/SoundEffects.ini",
                "Data/INI/Default/SoundEffects.ini",
            ] {
                if let Ok(Some(bytes)) = files.read_optional_definition_source(name) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        let table = SoundEffectsTable::from_text(&text);
                        if !table.events.is_empty() {
                            return Some(table);
                        }
                    }
                }
            }
            None
        }
        // Standalone probes can load definitions before an app installs its archive.
        let mounted_archive = crate::main_services::try_main_services().and_then(|services| {
            services
                .archive_system
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        });
        if let Some(archive) = mounted_archive {
            let mut files = archive.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(table) = read_archived(&mut files) {
                return Some(table);
            }
        }
        let mut files = crate::assets::ArchiveFileSystem::new();
        if files.init().is_ok() {
            return read_archived(&mut files);
        }
        None
    }

    pub fn from_text(text: &str) -> Self {
        let mut table = Self::default();

        let mut current_event: Option<String> = None;
        let mut sounds: Vec<String> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.split(';').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }

            if let Some(rest) = line.strip_prefix("AudioEvent") {
                if let Some(name) = rest.split_whitespace().next() {
                    current_event = Some(name.to_string());
                    sounds.clear();
                }
                continue;
            }

            if line.eq_ignore_ascii_case("End") {
                if let Some(event) = current_event.take() {
                    if !sounds.is_empty() {
                        table.events.insert(event, sounds.clone());
                    }
                }
                continue;
            }

            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();

            match key {
                "Sounds" | "Attack" | "Decay" => {
                    for token in value.split_whitespace() {
                        let token = token.trim();
                        if !token.is_empty() {
                            sounds.push(token.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        table
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn resolve_sound_path(
        &self,
        event_type: &str,
        random: &mut game_engine::common::random_value::RandomState,
    ) -> Option<String> {
        let variants = self.events.get(event_type)?;
        if variants.is_empty() {
            return None;
        }
        // Equal bounds never advance the receiving stream.
        let index = if variants.len() == 1 {
            0
        } else {
            (random.next_u32() as usize) % variants.len()
        };
        let pick = variants[index].as_str();
        Some(format!("Data/Audio/Sounds/{pick}.wav"))
    }

    pub fn resolve_sound_path_from_ini_path(
        &self,
        event_type: &str,
        ini_path: &Path,
        random: &mut game_engine::common::random_value::RandomState,
    ) -> Option<String> {
        let _ = ini_path;
        self.resolve_sound_path(event_type, random)
    }
}

/// Read through this application's already-mounted C++ `TheFileSystem` equivalent.
///
/// C++ initializes the archive file system before `AudioManager::init`, and the
/// Rust subsystem roster likewise initializes FileSystem before AudioManager.
/// Using that mounted loose+BIG view keeps the boot-time table load from
/// constructing and indexing a second archive system solely for one INI member.
fn read_published_filesystem() -> Option<SoundEffectsTable> {
    let services = game_engine::common::common_services::try_common_services()?;
    SoundEffectsTable::from_file_system(&services.application.file_system)
}

impl SoundEffectsTable {
    /// GameAudio.cpp loads default events first, then overrides by name.
    pub(crate) fn from_file_system(
        files: &std::sync::Mutex<game_engine::common::system::file_system::FileSystem>,
    ) -> Option<Self> {
        let mut files = files.lock().unwrap_or_else(|error| error.into_inner());
        let mut combined = Self::default();
        for name in [
            "Data/INI/Default/SoundEffects.ini",
            "Data/INI/SoundEffects.ini",
        ] {
            let Some(mut file) = files.open_file(
                name,
                game_engine::common::system::file::FileAccess::READ,
            ) else {
                continue;
            };
            let Ok(bytes) = file.read_entire_and_close() else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            let table = SoundEffectsTable::from_text(&text);
            combined.events.extend(table.events);
        }
        (!combined.is_empty()).then_some(combined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound_effects_big_image(event_name: &str, sound_name: &str) -> std::sync::Arc<[u8]> {
        let virtual_name = "Data/INI/SoundEffects.ini";
        let payload =
            format!("AudioEvent {event_name}\n  Sounds = {sound_name}\nEnd\n").into_bytes();
        let data_offset = 0x10 + 8 + virtual_name.len() + 1;
        let archive_size = data_offset + payload.len();

        let mut image = Vec::new();
        image.extend_from_slice(b"BIGF");
        image.extend_from_slice(&(archive_size as u32).to_le_bytes());
        image.extend_from_slice(&1u32.to_be_bytes());
        image.extend_from_slice(&(data_offset as u32).to_be_bytes());
        image.extend_from_slice(&(data_offset as u32).to_be_bytes());
        image.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        image.extend_from_slice(virtual_name.as_bytes());
        image.push(0);
        image.extend_from_slice(&payload);
        image.into()
    }

    #[test]
    fn published_filesystem_supplies_sound_effects_without_a_fresh_archive() {
        let common = game_engine::common::common_services::CommonServicesScope::new();
        let mut backend = game_engine::common::system::big_file_system::BigArchiveBackend::new();
        backend
            .mount_archive_bytes(
                "SoundEffectsProbe.big",
                sound_effects_big_image("SharedArchiveProbe", "sharedprobe01"),
            )
            .unwrap();
        {
            let mut files = common
                .services()
                .application
                .file_system
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            files.register_backend(Box::new(backend));
        }

        let table = read_published_filesystem()
            .expect("published BIG filesystem must provide SoundEffects.ini");
        assert_eq!(
            table.resolve_sound_path("SharedArchiveProbe", &mut Default::default()),
            Some("Data/Audio/Sounds/sharedprobe01.wav".to_string())
        );
    }

    #[test]
    fn identical_event_names_resolve_in_their_own_application() {
        let make = |name| {
            let mut files = game_engine::common::system::file_system::FileSystem::new();
            let mut backend = game_engine::common::system::big_file_system::BigArchiveBackend::new();
            backend.mount_archive_bytes("Audio.big", sound_effects_big_image("GUIClick", name)).unwrap();
            files.register_backend(Box::new(backend));
            std::sync::Mutex::new(files)
        };
        let first = make("first");
        let second = make("second");
        for (files, expected) in [(&first, "first"), (&second, "second"), (&first, "first")] {
            let table = SoundEffectsTable::from_file_system(files).unwrap();
            assert_eq!(table.resolve_sound_path("GUIClick", &mut Default::default()),
                Some(format!("Data/Audio/Sounds/{expected}.wav")));
        }
    }

    #[test]
    fn standalone_load_resolves_retail_guiclick_without_installing_main_services() {
        // C++ AudioManager::init (GameAudio.cpp:192-193) loads SoundEffects.ini.
        // Pre-fix load_default only checked cwd-relative windows_game paths, so
        // cargo-test cwd missed the extracted INIZH file and the gameplay queue
        // dropped every event.
        assert!(crate::main_services::try_main_services().is_none());
        let table =
            SoundEffectsTable::load_default().expect("retail SoundEffects.ini must resolve");
        assert!(crate::main_services::try_main_services().is_none());
        assert!(
            table
                .resolve_sound_path("GUIClick", &mut Default::default())
                .is_some(),
            "retail GUIClick must resolve after boot-equivalent load"
        );
    }
}
