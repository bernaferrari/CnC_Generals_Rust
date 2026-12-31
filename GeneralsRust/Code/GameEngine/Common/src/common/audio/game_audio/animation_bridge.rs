use super::*;

// THE_AUDIO → SystemStores.the_audio

pub(super) struct AnimatedSoundBridge {
    audio: Arc<Mutex<AudioManager>>,
    // THREAD: kept as Mutex - published as `Arc<dyn SoundLibraryBridge>` (Send + Sync).
    active_handles: Mutex<HashMap<String, Vec<AudioHandle>>>,
}

impl AnimatedSoundBridge {
    fn new(audio: Arc<Mutex<AudioManager>>) -> Self {
        Self {
            audio,
            active_handles: Mutex::new(HashMap::new()),
        }
    }

    fn normalized_key(name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_ascii_uppercase())
        }
    }

    fn record_handle(&self, sound_name: &str, handle: AudioHandle) {
        // Match classic engine: track only concrete runtime handles, not sentinel values.
        if handle < AHSV_FIRST_HANDLE
            || handle == AHSV_ERROR
            || handle == AHSV_NOT_FOR_LOCAL
            || handle == AHSV_MUTED
            || handle == AHSV_STOP_THE_MUSIC
            || handle == AHSV_STOP_THE_MUSIC_FADE
        {
            return;
        }

        if let Some(key) = Self::normalized_key(sound_name) {
            if let Ok(mut map) = self.active_handles.lock() {
                map.entry(key).or_default().push(handle);
            }
        }
    }

    fn take_handles(&self, sound_name: &str) -> Vec<AudioHandle> {
        if let Some(key) = Self::normalized_key(sound_name) {
            if let Ok(mut map) = self.active_handles.lock() {
                return map.remove(&key).unwrap_or_default();
            }
        }
        Vec::new()
    }

    fn play_internal(&self, sound_name: &str, position: Option<Coord3D>) -> W3DResult<()> {
        if sound_name.trim().is_empty() {
            return Err(W3DError::InvalidParameter(
                "sound name must not be empty".to_string(),
            ));
        }

        let mut manager = self.audio.lock().map_err(|_| W3DError::Unknown)?;

        let mut event = if let Some(pos) = position {
            AudioEventRts::with_position(sound_name, &pos)
        } else {
            AudioEventRts::with_event_name(sound_name)
        };

        let info = manager
            .find_audio_event_info(sound_name)
            .or_else(|| manager.new_audio_event_info(sound_name.to_string()))
            .ok_or_else(|| {
                W3DError::InvalidParameter(format!("audio event info '{sound_name}' not found"))
            })?;

        event.set_audio_event_info(info.clone());
        event.set_volume(info.volume);

        let handle = manager.add_audio_event(&event);
        if handle == AHSV_ERROR {
            Err(W3DError::Unknown)
        } else {
            self.record_handle(sound_name, handle);
            Ok(())
        }
    }
}

impl SoundLibraryBridge for AnimatedSoundBridge {
    fn play_3d_audio(&self, name: &str, transform: &Mat4) -> W3DResult<()> {
        let translation = transform.w_axis.truncate();
        let position = Coord3D {
            x: translation.x,
            y: translation.y,
            z: translation.z,
        };
        self.play_internal(name, Some(position))
    }

    fn play_2d_audio(&self, name: &str) -> W3DResult<()> {
        self.play_internal(name, None)
    }

    fn stop_audio(&self, name: &str) -> W3DResult<()> {
        let handles = self.take_handles(name);
        let mut manager = self.audio.lock().map_err(|_| W3DError::Unknown)?;
        if !handles.is_empty() {
            for handle in handles {
                manager.remove_audio_event(handle);
            }
        }
        Ok(())
    }
}

/// Register the audio manager with the ww3d animated sound system.
pub fn register_animation_sound_library(manager: Arc<Mutex<AudioManager>>) {
    let anim_mgr = crate::common::common_services::common_services()
        .system
        .animated_sound_mgr
        .clone();
    if let Err(err) = initialize_animated_sound_mgr::<&str>(&anim_mgr, None) {
        log::debug!("Animated sound metadata not available: {err:?}");
    }

    let bridge: Arc<dyn SoundLibraryBridge> = Arc::new(AnimatedSoundBridge::new(manager));
    set_sound_library(&anim_mgr, bridge);
}

/// Initialize this application's audio catalog. Script timing needs the
/// catalog even when the application has no playback device.
pub fn initialize_global_audio_manager() -> Arc<Mutex<AudioManager>> {
    let services = crate::common::common_services::common_services();
    {
        let slot = services
            .system
            .the_audio
            .lock()
            .expect("the_audio mutex poisoned");
        if let Some(existing) = slot.as_ref() {
            return existing
                .clone()
                .downcast::<Mutex<AudioManager>>()
                .expect("the_audio type");
        }
    }

    let mut created = AudioManager::new();
    // C++ `AudioManager::init` (GameAudio.cpp) copies preferred slider volumes.
    // `new()` leaves effective music/sound/speech volumes at 0 until init.
    created.init();
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-playback"))]
    if services.application.audio_output_enabled
        && services.system.runtime_global_data.read().writable.audio_on
    {
        created.movie_pcm_output =
            get_rodio_stream_handle().map(movie_pcm::MoviePcmOutput::from_device);
    }
    let manager = Arc::new(Mutex::new(created));
    {
        let mut slot = services
            .system
            .the_audio
            .lock()
            .expect("the_audio mutex poisoned");
        if let Some(existing) = slot.as_ref() {
            return existing
                .clone()
                .downcast::<Mutex<AudioManager>>()
                .expect("the_audio type");
        }
        *slot = Some(manager.clone());
    }
    #[cfg(any(target_arch = "wasm32", feature = "native-playback"))]
    if services.application.audio_output_enabled {
        #[cfg(not(target_arch = "wasm32"))]
        register_rodio_playback_hook();
        #[cfg(target_arch = "wasm32")]
        register_wasm_playback_hook();
    }
    register_animation_sound_library(manager.clone());
    // Parsers register via THE_AUDIO; load after the singleton is published.
    load_audio_event_inis();
    manager
}

/// Access the global audio manager if it has been initialised.
/// C++ `TheAudio` is null until the engine exists: no published engine means
/// no manager (None), never a panic.
pub fn get_global_audio_manager() -> Option<Arc<Mutex<AudioManager>>> {
    crate::common::common_services::try_common_services()
        .as_deref()
        .and_then(get_audio_manager_in)
}

/// Read the audio manager installed on the receiving services.
pub fn get_audio_manager_in(
    services: &crate::common::common_services::CommonServices,
) -> Option<Arc<Mutex<AudioManager>>> {
    services
        .system
        .the_audio
        .lock()
        .expect("the_audio mutex poisoned")
        .clone()
        .map(|erased| {
            erased
                .downcast::<Mutex<AudioManager>>()
                .expect("the_audio type")
        })
}

const AUDIO_INI_FILES: &[&str] = &[
    "Data/INI/AudioSettings.ini",
    "Data/INI/Default/Music.ini",
    "Data/INI/Music.ini",
    "Data/INI/Default/SoundEffects.ini",
    "Data/INI/SoundEffects.ini",
    "Data/INI/Default/Speech.ini",
    "Data/INI/Speech.ini",
    "Data/INI/Default/Voice.ini",
    "Data/INI/Voice.ini",
    "Data/INI/MiscAudio.ini",
];

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
struct AudioIniSource {
    bytes: Vec<u8>,
    parser_name: String,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct AudioIniInput {
    virtual_path: &'static str,
    source: crate::common::ini::INIResult<AudioIniSource>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
enum AudioIniWorkerOutcome {
    Parsed(crate::common::ini::ini_audio_event_info::AudioIniFileParse),
    CantOpenFile,
    LoadFailed(crate::common::ini::INIError),
    WorkerPanicked,
}

/// C++ `AudioManager::init` (GameAudio.cpp:186-202) loads AudioSettings.ini,
/// then Music / SoundEffects / Speech / Voice (Default then override), then
/// MiscAudio.ini. AudioSettings drive sample counts, volumes, zoom, and cache
/// size; MiscAudio names UI clicks, radar, sabotage, and other global cues.
pub fn load_audio_event_inis() {
    #[cfg(not(target_arch = "wasm32"))]
    if load_audio_event_inis_parallel() {
        return;
    }

    load_audio_event_inis_serial();
}

/// Parse every audio boot INI independently, then admit the owned products in
/// the exact `AUDIO_INI_FILES` order.
///
/// Returns false when the input cannot be handled by the audio-only owned
/// parser (or no manager exists yet); the caller then uses the original serial
/// dispatch unchanged. No worker writes the audio manager or compatibility
/// stores, so this fallback cannot double-apply partial parallel output.
#[cfg(not(target_arch = "wasm32"))]
fn load_audio_event_inis_parallel() -> bool {
    use crate::common::common_services::common_services;
    use crate::common::ini::ini_audio_event_info::AudioIniParseStatus;

    if get_global_audio_manager().is_none() {
        return false;
    }

    let services = common_services();
    let (initial_audio_settings, initial_misc_audio) = {
        let assets = services.ini.asset_defs.read();
        (assets.audio_settings.clone(), assets.misc_audio.clone())
    };
    let mut prefs = crate::common::user_preferences::UserPreferences::new();
    let _ = prefs.load("Options.ini");

    // Resolution, loose/archive policy, archive reads, and truncated-head
    // recovery all remain on the owning thread and in the original file order.
    // Workers receive immutable bytes, so parsing never needs TLS services or
    // shared file-system locks.
    let mut resolver = crate::common::system::install_layout::DataIniResolver::new();
    let recovery_reader = crate::common::ini::INI::new();
    let inputs: Vec<AudioIniInput> = AUDIO_INI_FILES
        .iter()
        .copied()
        .map(|virtual_path| {
            let source = match resolver.resolve(virtual_path) {
                Some(path) => crate::common::ini::INI::read_prepared_source_bytes(&path).map(
                    |bytes| AudioIniSource {
                        bytes,
                        parser_name: path.to_string_lossy().into_owned(),
                    },
                ),
                // Browser and BIG-only installs have mounted archives and no loose paths.
                None => recovery_reader
                    .read_recovering_truncated_head_source(virtual_path)
                    .map(|text| AudioIniSource {
                        bytes: text.into_bytes(),
                        // load_recovering_truncated_head historically parses
                        // through with_inline_source, whose diagnostic name is
                        // `<inline>`.
                        parser_name: "<inline>".to_string(),
                    }),
            };
            AudioIniInput {
                virtual_path,
                source,
            }
        })
        .collect();

    let mut outcomes: Vec<Option<AudioIniWorkerOutcome>> = Vec::new();
    outcomes.resize_with(inputs.len(), || None);

    std::thread::scope(|scope| {
        for (index, slot) in outcomes.iter_mut().enumerate() {
            let input = &inputs[index];
            let prefs = &prefs;
            let initial_audio_settings = &initial_audio_settings;
            let initial_misc_audio = &initial_misc_audio;
            scope.spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    parse_audio_ini_input(
                        input,
                        prefs,
                        initial_audio_settings,
                        initial_misc_audio,
                    )
                }));
                *slot = Some(outcome.unwrap_or(AudioIniWorkerOutcome::WorkerPanicked));
            });
        }
    });

    // AudioSettings and MiscAudio are cumulative singleton blocks. One file
    // containing several blocks is represented exactly by that file's owned
    // cumulative object, but blocks spread across multiple files must merge
    // into one evolving singleton in file order. That cross-file merge cannot
    // be reconstructed from independent final objects, so only that modded
    // shape uses the serial fallback. Named audio events do not have this
    // limitation: their overlays admit in exact file order regardless of which
    // audio file contained them.
    let singleton_spans_files = |settings: bool| {
        outcomes
            .iter()
            .filter(|outcome| match outcome {
                Some(AudioIniWorkerOutcome::Parsed(parsed)) => {
                    if settings {
                        parsed.audio_settings_seen
                    } else {
                        parsed.misc_audio_seen
                    }
                }
                _ => false,
            })
            .count()
            > 1
    };
    let mixed_block_categories = outcomes.iter().any(|outcome| match outcome {
        Some(AudioIniWorkerOutcome::Parsed(parsed)) => {
            usize::from(!parsed.audio_events.is_empty())
                + usize::from(parsed.audio_settings_seen)
                + usize::from(parsed.misc_audio_seen)
                > 1
        }
        _ => false,
    });
    let requires_serial = singleton_spans_files(true)
        || singleton_spans_files(false)
        || mixed_block_categories
        || outcomes.iter().any(|outcome| match outcome {
            None | Some(AudioIniWorkerOutcome::WorkerPanicked) => true,
            Some(AudioIniWorkerOutcome::Parsed(parsed)) => {
                parsed.status == AudioIniParseStatus::UnsupportedBlock
            }
            Some(AudioIniWorkerOutcome::CantOpenFile)
            | Some(AudioIniWorkerOutcome::LoadFailed(_)) => false,
        });
    if requires_serial {
        return false;
    }

    let Some(manager) = get_global_audio_manager() else {
        return false;
    };
    let Ok(mut manager_guard) = manager.lock() else {
        return false;
    };

    for (input, outcome) in inputs.iter().zip(outcomes.into_iter()) {
        let Some(outcome) = outcome else {
            continue;
        };
        match outcome {
            AudioIniWorkerOutcome::Parsed(parsed) => {
                // Compatibility stores mirror the serial parser's singleton
                // writes. The live manager still receives them once at the end.
                if parsed.audio_settings_seen {
                    services.ini.asset_defs.write().audio_settings = parsed.audio_settings.clone();
                }
                for definition in &parsed.audio_events {
                    definition.admit_into(&mut manager_guard);
                }
                if parsed.misc_audio_seen {
                    services.ini.asset_defs.write().misc_audio = parsed.misc_audio.clone();
                }
                if let AudioIniParseStatus::Failed(error) = parsed.status {
                    if let (Some(block), Some(filename)) =
                        (parsed.error_block.as_ref(), parsed.error_filename.as_ref())
                    {
                        eprintln!("Error parsing block '{block}' in INI file '{filename}'");
                    }
                    log::warn!(
                        "Failed to load audio INI '{}': {error}",
                        input.virtual_path
                    );
                }
            }
            AudioIniWorkerOutcome::CantOpenFile => {}
            AudioIniWorkerOutcome::LoadFailed(error) => {
                log::warn!("Failed to load audio INI '{}': {error}", input.virtual_path);
            }
            AudioIniWorkerOutcome::WorkerPanicked => {}
        }
    }
    drop(manager_guard);

    finish_audio_ini_load();
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_audio_ini_input(
    input: &AudioIniInput,
    prefs: &crate::common::user_preferences::UserPreferences,
    initial_audio_settings: &crate::common::ini::ini_audio_settings::AudioSettings,
    initial_misc_audio: &crate::common::ini::ini_misc_audio::MiscAudio,
) -> AudioIniWorkerOutcome {
    use crate::common::ini::ini_audio_event_info::parse_audio_ini_file_owned;

    let source = match input.source.as_ref() {
        Ok(source) => source,
        Err(crate::common::ini::INIError::CantOpenFile) => {
            return AudioIniWorkerOutcome::CantOpenFile;
        }
        Err(error) => return AudioIniWorkerOutcome::LoadFailed(*error),
    };

    let mut ini = crate::common::ini::INI::new();
    let loaded = ini.with_byte_source_and_load_type(
        source.bytes.clone(),
        &source.parser_name,
        crate::common::ini::INILoadType::Overwrite,
        |ini| {
            Ok(parse_audio_ini_file_owned(
                ini,
                prefs,
                initial_audio_settings,
                initial_misc_audio,
            ))
        },
    );

    match loaded {
        Ok(parsed) => AudioIniWorkerOutcome::Parsed(parsed),
        Err(crate::common::ini::INIError::CantOpenFile) => AudioIniWorkerOutcome::CantOpenFile,
        Err(error) => AudioIniWorkerOutcome::LoadFailed(error),
    }
}

/// Original serial dispatch path. Besides being the wasm implementation, this
/// is the exact fallback for malformed audio files containing registered
/// non-audio blocks, whose side effects cannot be represented in an audio-only
/// owned parse product.
fn load_audio_event_inis_serial() {
    let mut ini = crate::common::ini::INI::new();
    let mut resolver = crate::common::system::install_layout::DataIniResolver::new();
    for virtual_path in AUDIO_INI_FILES {
        let loaded = match resolver.resolve(virtual_path) {
            Some(path) => ini.load(path, crate::common::ini::INILoadType::Overwrite),
            // Browser installs have mounted BIG files and no loose paths.
            None => ini.load_recovering_truncated_head(virtual_path),
        };
        match loaded {
            Ok(()) | Err(crate::common::ini::INIError::CantOpenFile) => {}
            Err(err) => log::warn!("Failed to load audio INI '{virtual_path}': {err}"),
        }
    }

    finish_audio_ini_load();
}

fn finish_audio_ini_load() {
    if crate::common::ini::ini_audio_settings::get_audio_settings().is_none() {
        // Retail AudioSettings.ini ships only inside INIZH.big
        // (`Data\INI\AudioSettings.ini`). When the loose extract is absent
        // or fails to parse, re-read the archive copy through the game file
        // system — the real retail mix values (SampleCount3D = 25,
        // Relative2DVolume = -10%, ...) — instead of leaving the compiled
        // `AudioSettings::default()` table active.
        if let Some(settings) = read_audio_settings_from_game_fs() {
            let mut archive_ini = crate::common::ini::INI::new();
            if let Err(err) =
                archive_ini.with_inline_source(&settings, |ini| ini.parse_current_file())
            {
                eprintln!("Failed to parse archived AudioSettings.ini: {err}");
            }
        }
    }

    apply_loaded_audio_settings_to_manager();
}

/// Read `Data/INI/AudioSettings.ini` through the engine file system (loose
/// overrides first, then the mounted `.big` archives).
pub(super) fn read_audio_settings_from_game_fs() -> Option<String> {
    let file_system = get_file_system();
    let mut fs = file_system.lock().ok()?;
    let mut file = fs.open_file(
        "Data/INI/AudioSettings.ini",
        FileAccess::READ.combine(FileAccess::BINARY),
    )?;
    let bytes = file.read_entire_and_close().ok()?;
    String::from_utf8(bytes).ok()
}

/// Copy parsed AudioSettings.ini / MiscAudio.ini into the live AudioManager.
pub(super) fn apply_loaded_audio_settings_to_manager() {
    let Some(manager) = get_global_audio_manager() else {
        return;
    };
    let Ok(mut guard) = manager.lock() else {
        return;
    };

    if let Some(parsed) = crate::common::ini::ini_audio_settings::get_audio_settings() {
        guard.apply_receiving_audio_settings(&parsed.read());
    }

    if let Some(parsed) = crate::common::ini::ini_misc_audio::get_misc_audio() {
        guard.apply_receiving_misc_audio(&parsed.read());
    }
}
