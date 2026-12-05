//! INI Audio Event Info parsing module
//! Author: Colin Day, July 2002
//! Desc: Parsing AudioEvent, MusicTrack and DialogEvent INI entries

use super::ini::{INI, INIError, INIResult};
use super::ini_audio_settings::AudioSettings;
use super::ini_misc_audio::MiscAudio;
use crate::common::audio::audio_event_rts::{
    AudioEventInfo as EngineAudioEventInfo, AudioPriority as EngineAudioPriority,
    AudioType as EngineAudioType,
};
use crate::common::audio::game_audio::{get_global_audio_manager, initialize_global_audio_manager};
use crate::common::user_preferences::UserPreferences;

/// Audio type enumeration
/// C++ `AT_Music=0`, `AT_Streaming=1`, `AT_SoundEffect=2`. `Voice` is Rust-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioType {
    Music = 0,
    Streaming = 1,
    SoundEffect = 2,
    Voice = 3,
}

impl Default for AudioType {
    fn default() -> Self {
        AudioType::SoundEffect
    }
}

/// Audio priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPriority {
    Lowest = 0,
    Low = 1,
    Normal = 2,
    High = 3,
    Critical = 4,
}

impl Default for AudioPriority {
    fn default() -> Self {
        AudioPriority::Normal
    }
}

/// Audio control flags
#[derive(Debug, Clone, Copy)]
pub struct AudioControlFlags {
    pub loop_audio: bool,
    pub random: bool,
    pub all: bool,
    pub post_delay: bool,
    pub interrupt: bool,
}

impl Default for AudioControlFlags {
    fn default() -> Self {
        Self {
            loop_audio: false,
            random: false,
            all: false,
            post_delay: false,
            interrupt: false,
        }
    }
}

const AC_LOOP: u32 = 0x00000001;
const AC_RANDOM: u32 = 0x00000002;
const AC_ALL: u32 = 0x00000004;
const AC_POSTDELAY: u32 = 0x00000008;
const AC_INTERRUPT: u32 = 0x00000010;

fn map_audio_type(sound_type: AudioType) -> EngineAudioType {
    match sound_type {
        AudioType::Music => EngineAudioType::Music,
        AudioType::Streaming | AudioType::Voice => EngineAudioType::Streaming,
        AudioType::SoundEffect => EngineAudioType::SoundEffect,
    }
}

fn map_audio_priority(priority: AudioPriority) -> EngineAudioPriority {
    match priority {
        AudioPriority::Lowest => EngineAudioPriority::Lowest,
        AudioPriority::Low => EngineAudioPriority::Low,
        AudioPriority::Normal => EngineAudioPriority::Normal,
        AudioPriority::High => EngineAudioPriority::High,
        AudioPriority::Critical => EngineAudioPriority::Critical,
    }
}

fn control_flags_to_bits(flags: AudioControlFlags) -> u32 {
    let mut bits = 0;
    if flags.loop_audio {
        bits |= AC_LOOP;
    }
    if flags.random {
        bits |= AC_RANDOM;
    }
    if flags.all {
        bits |= AC_ALL;
    }
    if flags.post_delay {
        bits |= AC_POSTDELAY;
    }
    if flags.interrupt {
        bits |= AC_INTERRUPT;
    }
    bits
}

fn bits_to_control_flags(bits: u32) -> AudioControlFlags {
    AudioControlFlags {
        loop_audio: (bits & AC_LOOP) != 0,
        random: (bits & AC_RANDOM) != 0,
        all: (bits & AC_ALL) != 0,
        post_delay: (bits & AC_POSTDELAY) != 0,
        interrupt: (bits & AC_INTERRUPT) != 0,
    }
}

fn engine_type_to_ini(sound_type: EngineAudioType) -> AudioType {
    match sound_type {
        EngineAudioType::Music => AudioType::Music,
        EngineAudioType::Streaming => AudioType::Streaming,
        EngineAudioType::SoundEffect => AudioType::SoundEffect,
    }
}

fn engine_priority_to_ini(priority: EngineAudioPriority) -> AudioPriority {
    match priority {
        EngineAudioPriority::Lowest => AudioPriority::Lowest,
        EngineAudioPriority::Low => AudioPriority::Low,
        EngineAudioPriority::Normal => AudioPriority::Normal,
        EngineAudioPriority::High => AudioPriority::High,
        EngineAudioPriority::Critical => AudioPriority::Critical,
    }
}

fn engine_info_to_ini(info: &EngineAudioEventInfo) -> AudioEventInfo {
    AudioEventInfo {
        audio_name: info.audio_name.clone(),
        sound_type: engine_type_to_ini(info.sound_type),
        filename: info.filename.clone(),
        volume: info.volume,
        volume_shift: info.volume_shift,
        min_volume: info.min_volume,
        pitch_shift_min: info.pitch_shift_min,
        pitch_shift_max: info.pitch_shift_max,
        delay_min: info.delay_min as i32,
        delay_max: info.delay_max as i32,
        limit: info.limit,
        loop_count: info.loop_count,
        priority: engine_priority_to_ini(info.priority),
        audio_type: info.type_field,
        control: bits_to_control_flags(info.control),
        sounds: info.sounds.clone(),
        sounds_authored: info.sounds_authored,
        sounds_night: info.sounds_night.clone(),
        sounds_evening: info.sounds_evening.clone(),
        sounds_morning: info.sounds_morning.clone(),
        attack_sounds: info.attack_sounds.clone(),
        decay_sounds: info.decay_sounds.clone(),
        min_distance: info.min_distance,
        max_distance: info.max_distance,
        low_pass_freq: info.low_pass_freq,
    }
}

/// C++ `INI::parseMusicTrackDefinition` / `parseAudioEventDefinition` / `parseDialogDefinition`.
fn parse_named_audio_definition(
    ini: &mut INI,
    sound_type: AudioType,
    default_name: &'static str,
    add_track: bool,
) -> INIResult<()> {
    let manager = get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
    let Ok(mut guard) = manager.lock() else {
        return Err(INIError::UnknownError);
    };
    parse_named_audio_definition_into(ini, &mut guard, sound_type, default_name, add_track)
}

/// Parse one named definition into the receiving manager without a singleton.
pub(crate) fn parse_named_audio_definition_into(
    ini: &mut INI,
    manager: &mut crate::common::audio::game_audio::AudioManager,
    sound_type: AudioType,
    default_name: &'static str,
    add_track: bool,
) -> INIResult<()> {
    let (definition, result) =
        parse_named_audio_definition_overlay(ini, sound_type, default_name, add_track);
    // C++ inserts/reuses the manager object before parsing fields. Even when a
    // later field throws, the default clone and all fields completed before it
    // remain observable in that object.
    if let Some(definition) = definition {
        definition.admit_into(manager);
    }
    result
}

// Field indices in FIELD_PARSE_TABLE. Parallel workers cannot clone the
// current Default* object while parsing because admission order crosses file
// boundaries. They therefore remember exactly which fields each block authored
// and replay only those fields after the ordered admission clone is made.
const FIELD_FILENAME: usize = 0;
const FIELD_VOLUME: usize = 1;
const FIELD_VOLUME_SHIFT: usize = 2;
const FIELD_MIN_VOLUME: usize = 3;
const FIELD_PITCH_SHIFT: usize = 4;
const FIELD_DELAY: usize = 5;
const FIELD_LIMIT: usize = 6;
const FIELD_LOOP_COUNT: usize = 7;
const FIELD_PRIORITY: usize = 8;
const FIELD_TYPE: usize = 9;
const FIELD_CONTROL: usize = 10;
const FIELD_SOUNDS: usize = 11;
const FIELD_SOUNDS_NIGHT: usize = 12;
const FIELD_SOUNDS_EVENING: usize = 13;
const FIELD_SOUNDS_MORNING: usize = 14;
const FIELD_ATTACK: usize = 15;
const FIELD_DECAY: usize = 16;
const FIELD_MIN_RANGE: usize = 17;
const FIELD_MAX_RANGE: usize = 18;
const FIELD_LOW_PASS_CUTOFF: usize = 19;

fn authored_field_bit(index: usize) -> u32 {
    1u32 << (index as u32)
}

/// One named audio block with only its authored fields captured.
///
/// C++ clones `DefaultMusicTrack`, `DefaultSoundEffect`, or `DefaultDialog`
/// from the manager at the instant the block is parsed. In the boot chain that
/// instant depends on earlier files, so independent per-file parses must not
/// bake the clone into their private result. This overlay defers the clone
/// until the owning thread admits files in the original order.
#[derive(Debug, Clone)]
pub(crate) struct AudioEventDefinitionOverlay {
    name: String,
    sound_type: AudioType,
    default_name: &'static str,
    add_track: bool,
    authored_fields: u32,
    values: AudioEventInfo,
}

impl AudioEventDefinitionOverlay {
    fn authored(&self, index: usize) -> bool {
        self.authored_fields & authored_field_bit(index) != 0
    }

    fn apply_authored_values(&self, target: &mut AudioEventInfo) {
        let source = &self.values;
        if self.authored(FIELD_FILENAME) {
            target.filename.clone_from(&source.filename);
        }
        if self.authored(FIELD_VOLUME) {
            target.volume = source.volume;
        }
        if self.authored(FIELD_VOLUME_SHIFT) {
            target.volume_shift = source.volume_shift;
        }
        if self.authored(FIELD_MIN_VOLUME) {
            target.min_volume = source.min_volume;
        }
        if self.authored(FIELD_PITCH_SHIFT) {
            target.pitch_shift_min = source.pitch_shift_min;
            target.pitch_shift_max = source.pitch_shift_max;
        }
        if self.authored(FIELD_DELAY) {
            target.delay_min = source.delay_min;
            target.delay_max = source.delay_max;
        }
        if self.authored(FIELD_LIMIT) {
            target.limit = source.limit;
        }
        if self.authored(FIELD_LOOP_COUNT) {
            target.loop_count = source.loop_count;
        }
        if self.authored(FIELD_PRIORITY) {
            target.priority = source.priority;
        }
        if self.authored(FIELD_TYPE) {
            target.audio_type = source.audio_type;
        }
        if self.authored(FIELD_CONTROL) {
            target.control = source.control;
        }
        if self.authored(FIELD_SOUNDS) {
            target.sounds.clone_from(&source.sounds);
            target.sounds_authored = source.sounds_authored;
        }
        if self.authored(FIELD_SOUNDS_NIGHT) {
            target.sounds_night.clone_from(&source.sounds_night);
        }
        if self.authored(FIELD_SOUNDS_EVENING) {
            target.sounds_evening.clone_from(&source.sounds_evening);
        }
        if self.authored(FIELD_SOUNDS_MORNING) {
            target.sounds_morning.clone_from(&source.sounds_morning);
        }
        if self.authored(FIELD_ATTACK) {
            target.attack_sounds.clone_from(&source.attack_sounds);
        }
        if self.authored(FIELD_DECAY) {
            target.decay_sounds.clone_from(&source.decay_sounds);
        }
        if self.authored(FIELD_MIN_RANGE) {
            target.min_distance = source.min_distance;
        }
        if self.authored(FIELD_MAX_RANGE) {
            target.max_distance = source.max_distance;
        }
        if self.authored(FIELD_LOW_PASS_CUTOFF) {
            target.low_pass_freq = source.low_pass_freq;
        }
    }

    /// Admit this block into `manager` using the same clone-then-register
    /// sequence as `parse_named_audio_definition_into`.
    pub(crate) fn admit_into(&self, manager: &mut crate::common::audio::game_audio::AudioManager) {
        // C++ inserts/reuses the object before choosing the default clone. A
        // duplicate definition with no matching default therefore keeps the
        // prior object as its baseline rather than field-merging or resetting
        // to INI-facing defaults.
        let existed_before_insert = manager.find_audio_event_info(&self.name).is_some();
        let placeholder = manager.new_audio_event_info(self.name.clone());
        let mut event = if let Some(default_info) = manager.find_audio_event_info(self.default_name)
        {
            if self.add_track {
                manager.add_track_name(self.name.clone());
            }
            engine_info_to_ini(default_info.as_ref())
        } else if existed_before_insert {
            placeholder
                .as_ref()
                .map(|info| engine_info_to_ini(info.as_ref()))
                .unwrap_or_else(|| AudioEventInfo::new(self.name.clone(), self.sound_type))
        } else {
            AudioEventInfo::new(self.name.clone(), self.sound_type)
        };
        event.audio_name = self.name.clone();
        event.sound_type = self.sound_type;
        self.apply_authored_values(&mut event);
        manager.register_audio_event_info(event.to_engine_info());
    }
}

fn parse_named_audio_definition_overlay(
    ini: &mut INI,
    sound_type: AudioType,
    default_name: &'static str,
    add_track: bool,
) -> (Option<AudioEventDefinitionOverlay>, INIResult<()>) {
    let Some(name) = ini.get_next_value_token().or_else(|| ini.get_first_token()) else {
        return (None, Err(INIError::InvalidData));
    };
    let mut values = AudioEventInfo::new(name.clone(), sound_type);
    let mut authored_fields = 0u32;
    let result = ini.init_from_ini_with_fields_intercept(
        &mut values,
        AudioEventInfo::get_field_parse(),
        |ini, target, key, args| {
            for (index, field) in AudioEventInfo::get_field_parse().iter().enumerate() {
                if field.token.eq_ignore_ascii_case(key) {
                    // Mark a field only after its parser completes. A throwing
                    // field must not erase the inherited value with the capture
                    // object's initial value when the partial C++ object is
                    // admitted.
                    (field.parse)(ini, target, args)?;
                    authored_fields |= authored_field_bit(index);
                    return Ok(true);
                }
            }
            Ok(false)
        },
    );

    (
        Some(AudioEventDefinitionOverlay {
            name,
            sound_type,
            default_name,
            add_track,
            authored_fields,
            values,
        }),
        result,
    )
}

/// How far an operation-owned audio-file parse progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioIniParseStatus {
    Complete,
    /// The file failed, but blocks and singleton fields completed before that
    /// point remain observable, exactly as in the serial parser.
    Failed(INIError),
    /// A top-level block outside this file's audio-only product was found. It
    /// may be a registered non-audio block with external side effects or simply
    /// malformed input; either way the caller must use the original serial
    /// dispatch chain for exact behavior.
    UnsupportedBlock,
}

/// Operation-owned product of one audio boot INI.
///
/// This structure deliberately has no reference to the global manager. In
/// particular, event entries are overlays rather than fully resolved clones;
/// resolving them before admission would lose cross-file Default* precedence.
#[derive(Debug)]
pub(crate) struct AudioIniFileParse {
    pub(crate) audio_events: Vec<AudioEventDefinitionOverlay>,
    pub(crate) audio_settings: AudioSettings,
    pub(crate) audio_settings_seen: bool,
    pub(crate) misc_audio: MiscAudio,
    pub(crate) misc_audio_seen: bool,
    pub(crate) status: AudioIniParseStatus,
    /// Block context for the first parse failure. Workers cannot print without
    /// making multi-file diagnostics nondeterministic; ordered admission
    /// replays this in the original file order.
    pub(crate) error_block: Option<String>,
    pub(crate) error_filename: Option<String>,
}

impl AudioIniFileParse {
    fn new(initial_settings: &AudioSettings, initial_misc_audio: &MiscAudio) -> Self {
        Self {
            audio_events: Vec::new(),
            audio_settings: initial_settings.clone(),
            audio_settings_seen: false,
            misc_audio: initial_misc_audio.clone(),
            misc_audio_seen: false,
            status: AudioIniParseStatus::Complete,
            error_block: None,
            error_filename: None,
        }
    }
}

/// Parse one audio boot INI without writing any audio registry or singleton.
///
/// `initial_settings` and `initial_misc_audio` reproduce the serial loader's
/// cumulative singleton state for repeated/duplicate blocks. Event blocks are
/// intentionally captured as authored-field overlays; ordered admission later
/// supplies the correct Default* baseline.
pub(crate) fn parse_audio_ini_file_owned(
    ini: &mut INI,
    prefs: &UserPreferences,
    initial_settings: &AudioSettings,
    initial_misc_audio: &MiscAudio,
) -> AudioIniFileParse {
    let mut parsed = AudioIniFileParse::new(initial_settings, initial_misc_audio);

    while !ini.is_eof() {
        if let Err(error) = ini.read_line() {
            parsed.status = AudioIniParseStatus::Failed(error);
            break;
        }
        let Some(first_token) = ini.get_first_token() else {
            continue;
        };

        let block_error = if first_token.eq_ignore_ascii_case("MusicTrack") {
            let (definition, result) = parse_named_audio_definition_overlay(
                ini,
                AudioType::Music,
                "DefaultMusicTrack",
                true,
            );
            if let Some(definition) = definition {
                parsed.audio_events.push(definition);
            }
            result.err()
        } else if first_token.eq_ignore_ascii_case("AudioEvent") {
            let (definition, result) = parse_named_audio_definition_overlay(
                ini,
                AudioType::SoundEffect,
                "DefaultSoundEffect",
                false,
            );
            if let Some(definition) = definition {
                parsed.audio_events.push(definition);
            }
            result.err()
        } else if first_token.eq_ignore_ascii_case("DialogEvent") {
            let (definition, result) = parse_named_audio_definition_overlay(
                ini,
                AudioType::Streaming,
                "DefaultDialog",
                false,
            );
            if let Some(definition) = definition {
                parsed.audio_events.push(definition);
            }
            result.err()
        } else if first_token.eq_ignore_ascii_case("AudioSettings") {
            parsed.audio_settings_seen = true;
            super::ini_audio_settings::parse_audio_settings_definition_into(
                ini,
                &mut parsed.audio_settings,
                prefs,
            )
            .err()
        } else if first_token.eq_ignore_ascii_case("MiscAudio") {
            parsed.misc_audio_seen = true;
            super::ini_misc_audio::parse_misc_audio_into(ini, &mut parsed.misc_audio).err()
        } else {
            // This worker parser has no service access and therefore cannot
            // distinguish a registered non-audio block from genuinely unknown
            // input. Both cases use the exact serial fallback; valid boot INI
            // files never contain either one.
            parsed.status = AudioIniParseStatus::UnsupportedBlock;
            break;
        };

        if let Some(error) = block_error {
            parsed.error_block = Some(first_token.clone());
            parsed.error_filename = Some(ini.get_filename().to_string());
            parsed.status = AudioIniParseStatus::Failed(error);
            break;
        }
    }

    parsed
}

/// Audio Event Information structure
#[derive(Debug, Clone)]
pub struct AudioEventInfo {
    pub audio_name: String,
    pub sound_type: AudioType,
    pub filename: String,
    pub volume: f32,
    pub volume_shift: f32,
    pub min_volume: f32,
    pub pitch_shift_min: f32,
    pub pitch_shift_max: f32,
    pub delay_min: i32,
    pub delay_max: i32,
    pub limit: i32,
    pub loop_count: i32,
    pub priority: AudioPriority,
    pub audio_type: u32, // Bit flags for sound types
    pub control: AudioControlFlags,
    pub sounds: Vec<String>,
    sounds_authored: bool,
    pub sounds_night: Vec<String>,
    pub sounds_evening: Vec<String>,
    pub sounds_morning: Vec<String>,
    pub attack_sounds: Vec<String>,
    pub decay_sounds: Vec<String>,
    pub min_distance: f32,
    pub max_distance: f32,
    pub low_pass_freq: f32,
}

impl Default for AudioEventInfo {
    fn default() -> Self {
        Self {
            audio_name: String::new(),
            sound_type: AudioType::default(),
            filename: String::new(),
            volume: 1.0,
            volume_shift: 0.0,
            min_volume: 0.0,
            pitch_shift_min: 1.0,
            pitch_shift_max: 1.0,
            delay_min: 0,
            delay_max: 0,
            limit: 0, // Miles treats zero as unlimited.
            loop_count: 1,
            priority: AudioPriority::default(),
            audio_type: 0,
            control: AudioControlFlags::default(),
            sounds: Vec::new(),
            sounds_authored: false,
            sounds_night: Vec::new(),
            sounds_evening: Vec::new(),
            sounds_morning: Vec::new(),
            attack_sounds: Vec::new(),
            decay_sounds: Vec::new(),
            min_distance: 0.0,
            max_distance: 1000.0,
            low_pass_freq: 1.0,
        }
    }
}

impl AudioEventInfo {
    /// Create a new audio event info with the given name
    pub fn new(name: String, sound_type: AudioType) -> Self {
        Self {
            audio_name: name,
            sound_type,
            ..Default::default()
        }
    }

    /// Parse audio event info from INI
    pub fn parse_from_ini(ini: &mut INI, name: String, sound_type: AudioType) -> INIResult<Self> {
        let mut info = Self::new(name, sound_type);
        info.parse_audio_fields(ini)?;
        Ok(info)
    }

    /// Parse audio-specific fields
    fn parse_audio_fields(&mut self, ini: &mut INI) -> INIResult<()> {
        // Mirror C++ initFromINI behavior: unknown keys throw INI_UNKNOWN_TOKEN.
        ini.init_from_ini_with_fields(self, Self::get_field_parse())
    }

    /// Parse delay values (min and max)
    pub fn parse_delay(tokens: &[&str]) -> INIResult<(i32, i32)> {
        if tokens.len() < 2 {
            return Err(INIError::InvalidData);
        }

        let min: i32 = tokens[0].parse().map_err(|_| INIError::InvalidData)?;
        let max: i32 = tokens[1].parse().map_err(|_| INIError::InvalidData)?;

        // C++ `parseDelay` DEBUG_ASSERTCRASH then always stores.
        Ok((min, max))
    }

    /// Parse pitch shift values (min and max percentages)
    pub fn parse_pitch_shift(tokens: &[&str]) -> INIResult<(f32, f32)> {
        if tokens.len() < 2 {
            return Err(INIError::InvalidData);
        }

        let min_percent: f32 = tokens[0].parse().map_err(|_| INIError::InvalidData)?;
        let max_percent: f32 = tokens[1].parse().map_err(|_| INIError::InvalidData)?;

        // C++ `parsePitchShift` DEBUG_ASSERTCRASH then always stores
        // `1 + percent/100`.
        let min_multiplier = 1.0 + min_percent / 100.0;
        let max_multiplier = 1.0 + max_percent / 100.0;

        Ok((min_multiplier, max_multiplier))
    }

    /// Parse sounds list from tokens
    pub fn parse_sounds_list(tokens: &[&str]) -> Vec<String> {
        tokens
            .iter()
            .filter(|&&token| !token.is_empty())
            .map(|&token| token.to_string())
            .collect()
    }

    /// Get the field parsing table for audio event info
    pub fn get_field_parse() -> &'static [super::ini::FieldParse<Self>] {
        FIELD_PARSE_TABLE
    }

    /// Check if this audio event should loop
    pub fn should_loop(&self) -> bool {
        self.control.loop_audio || self.loop_count != 1
    }

    /// Get random pitch shift value
    pub fn get_random_pitch_shift(&self, audio_random: &mut crate::common::random_value::RandomState) -> f32 {
        if self.pitch_shift_min == self.pitch_shift_max {
            self.pitch_shift_min
        } else {
            audio_random.next_real(self.pitch_shift_min, self.pitch_shift_max)
        }
    }

    /// Get random delay value
    pub fn get_random_delay(&self, audio_random: &mut crate::common::random_value::RandomState) -> i32 {
        if self.delay_min == self.delay_max {
            self.delay_min
        } else {
            audio_random.next_int(self.delay_min, self.delay_max)
        }
    }

    fn to_engine_info(&self) -> EngineAudioEventInfo {
        EngineAudioEventInfo {
            sound_type: map_audio_type(self.sound_type),
            control: control_flags_to_bits(self.control),
            audio_name: self.audio_name.clone(),
            volume: self.volume,
            sounds_morning: self.sounds_morning.clone(),
            sounds: self.sounds.clone(),
            sounds_night: self.sounds_night.clone(),
            sounds_evening: self.sounds_evening.clone(),
            attack_sounds: self.attack_sounds.clone(),
            decay_sounds: self.decay_sounds.clone(),
            pitch_shift_min: self.pitch_shift_min,
            pitch_shift_max: self.pitch_shift_max,
            volume_shift: self.volume_shift,
            min_volume: self.min_volume,
            limit: self.limit,
            loop_count: self.loop_count,
            delay_min: self.delay_min as f32,
            delay_max: self.delay_max as f32,
            filename: self.filename.clone(),
            sound_type_field: map_audio_type(self.sound_type),
            type_field: self.audio_type,
            priority: map_audio_priority(self.priority),
            min_distance: self.min_distance,
            max_distance: self.max_distance,
            low_pass_freq: self.low_pass_freq,
            is_level_specific: false,
            sounds_authored: self.sounds_authored,
        }
    }
}

/// Audio priority name mappings
pub const AUDIO_PRIORITY_NAMES: &[&str] = &["LOWEST", "LOW", "NORMAL", "HIGH", "CRITICAL"];

/// Sound type name mappings
pub const SOUND_TYPE_NAMES: &[&str] = &[
    "UI", "WORLD", "SHROUDED", "GLOBAL", "VOICE", "PLAYER", "ALLIES", "ENEMIES", "EVERYONE",
];

/// Audio control name mappings
pub const AUDIO_CONTROL_NAMES: &[&str] = &["LOOP", "RANDOM", "ALL", "POSTDELAY", "INTERRUPT"];

fn parse_filename_field(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    info.filename = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_percent_field(_ini: &mut INI, target: &mut f32, args: &[&str]) -> INIResult<()> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    *target = INI::parse_percent_to_real(token)?;
    Ok(())
}

fn parse_real_field(_ini: &mut INI, target: &mut f32, args: &[&str]) -> INIResult<()> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    *target = INI::parse_real(token)?;
    Ok(())
}

fn parse_int_field(_ini: &mut INI, target: &mut i32, args: &[&str]) -> INIResult<()> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    *target = INI::parse_int(token)?;
    Ok(())
}

fn parse_volume(ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_percent_field(ini, &mut info.volume, args)
}

fn parse_volume_shift(ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_percent_field(ini, &mut info.volume_shift, args)
}

fn parse_min_volume(ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_percent_field(ini, &mut info.min_volume, args)
}

fn parse_pitch_shift_field(
    _ini: &mut INI,
    info: &mut AudioEventInfo,
    args: &[&str],
) -> INIResult<()> {
    let (min, max) = AudioEventInfo::parse_pitch_shift(args)?;
    info.pitch_shift_min = min;
    info.pitch_shift_max = max;
    Ok(())
}

fn parse_delay_field(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    let (min, max) = AudioEventInfo::parse_delay(args)?;
    info.delay_min = min;
    info.delay_max = max;
    Ok(())
}

fn parse_limit(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_int_field(_ini, &mut info.limit, args)
}

fn parse_loop_count(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_int_field(_ini, &mut info.loop_count, args)
}

fn parse_priority(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    let index = INI::parse_index_list(token, AUDIO_PRIORITY_NAMES)?;
    info.priority = match index {
        0 => AudioPriority::Lowest,
        1 => AudioPriority::Low,
        2 => AudioPriority::Normal,
        3 => AudioPriority::High,
        4 => AudioPriority::Critical,
        _ => return Err(INIError::InvalidData),
    };
    Ok(())
}

fn parse_audio_type_bits(
    _ini: &mut INI,
    info: &mut AudioEventInfo,
    args: &[&str],
) -> INIResult<()> {
    info.audio_type = INI::parse_bit_string_32(args, SOUND_TYPE_NAMES)?;
    Ok(())
}

fn parse_control_bits(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    let bits = INI::parse_bit_string_32(args, AUDIO_CONTROL_NAMES)?;
    info.control.loop_audio = bits & AC_LOOP != 0;
    info.control.random = bits & AC_RANDOM != 0;
    info.control.all = bits & AC_ALL != 0;
    info.control.post_delay = bits & AC_POSTDELAY != 0;
    info.control.interrupt = bits & AC_INTERRUPT != 0;
    Ok(())
}

fn parse_sounds(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.sounds = AudioEventInfo::parse_sounds_list(args);
    info.sounds_authored = true;
    Ok(())
}

fn parse_sounds_night(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.sounds_night = AudioEventInfo::parse_sounds_list(args);
    Ok(())
}

fn parse_sounds_evening(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.sounds_evening = AudioEventInfo::parse_sounds_list(args);
    Ok(())
}

fn parse_sounds_morning(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.sounds_morning = AudioEventInfo::parse_sounds_list(args);
    Ok(())
}

fn parse_attack_sounds(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.attack_sounds = AudioEventInfo::parse_sounds_list(args);
    Ok(())
}

fn parse_decay_sounds(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    info.decay_sounds = AudioEventInfo::parse_sounds_list(args);
    Ok(())
}

fn parse_min_range(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_real_field(_ini, &mut info.min_distance, args)
}

fn parse_max_range(_ini: &mut INI, info: &mut AudioEventInfo, args: &[&str]) -> INIResult<()> {
    parse_real_field(_ini, &mut info.max_distance, args)
}

fn parse_low_pass_cutoff(
    _ini: &mut INI,
    info: &mut AudioEventInfo,
    args: &[&str],
) -> INIResult<()> {
    parse_percent_field(_ini, &mut info.low_pass_freq, args)
}

const FIELD_PARSE_TABLE: &[super::ini::FieldParse<AudioEventInfo>] = &[
    super::ini::FieldParse {
        token: "Filename",
        parse: parse_filename_field,
    },
    super::ini::FieldParse {
        token: "Volume",
        parse: parse_volume,
    },
    super::ini::FieldParse {
        token: "VolumeShift",
        parse: parse_volume_shift,
    },
    super::ini::FieldParse {
        token: "MinVolume",
        parse: parse_min_volume,
    },
    super::ini::FieldParse {
        token: "PitchShift",
        parse: parse_pitch_shift_field,
    },
    super::ini::FieldParse {
        token: "Delay",
        parse: parse_delay_field,
    },
    super::ini::FieldParse {
        token: "Limit",
        parse: parse_limit,
    },
    super::ini::FieldParse {
        token: "LoopCount",
        parse: parse_loop_count,
    },
    super::ini::FieldParse {
        token: "Priority",
        parse: parse_priority,
    },
    super::ini::FieldParse {
        token: "Type",
        parse: parse_audio_type_bits,
    },
    super::ini::FieldParse {
        token: "Control",
        parse: parse_control_bits,
    },
    super::ini::FieldParse {
        token: "Sounds",
        parse: parse_sounds,
    },
    super::ini::FieldParse {
        token: "SoundsNight",
        parse: parse_sounds_night,
    },
    super::ini::FieldParse {
        token: "SoundsEvening",
        parse: parse_sounds_evening,
    },
    super::ini::FieldParse {
        token: "SoundsMorning",
        parse: parse_sounds_morning,
    },
    super::ini::FieldParse {
        token: "Attack",
        parse: parse_attack_sounds,
    },
    super::ini::FieldParse {
        token: "Decay",
        parse: parse_decay_sounds,
    },
    super::ini::FieldParse {
        token: "MinRange",
        parse: parse_min_range,
    },
    super::ini::FieldParse {
        token: "MaxRange",
        parse: parse_max_range,
    },
    super::ini::FieldParse {
        token: "LowPassCutoff",
        parse: parse_low_pass_cutoff,
    },
];

/// Parse music track definition from INI file
pub fn parse_music_track_definition(ini: &mut INI) -> INIResult<()> {
    parse_named_audio_definition(ini, AudioType::Music, "DefaultMusicTrack", true)
}

/// Parse audio event definition from INI file
pub fn parse_audio_event_definition(ini: &mut INI) -> INIResult<()> {
    parse_named_audio_definition(ini, AudioType::SoundEffect, "DefaultSoundEffect", false)
}

/// Parse dialog event definition from INI file
pub fn parse_dialog_definition(ini: &mut INI) -> INIResult<()> {
    parse_named_audio_definition(ini, AudioType::Streaming, "DefaultDialog", false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_event_info_creation() {
        let info = AudioEventInfo::new("TestSound".to_string(), AudioType::SoundEffect);
        assert_eq!(info.audio_name, "TestSound");
        assert_eq!(info.sound_type, AudioType::SoundEffect);
        assert_eq!(info.volume, 1.0);
        assert_eq!(info.loop_count, 1);
    }

    #[test]
    fn test_parse_delay() {
        let tokens = vec!["100", "500"];
        let result = AudioEventInfo::parse_delay(&tokens);
        assert!(result.is_ok());

        let (min, max) = result.unwrap();
        assert_eq!(min, 100);
        assert_eq!(max, 500);
    }

    #[test]
    fn test_parse_delay_invalid_still_stores_like_cpp() {
        let tokens = vec!["-50", "100"];
        let result = AudioEventInfo::parse_delay(&tokens);
        assert_eq!(result.unwrap(), (-50, 100));
    }

    #[test]
    fn test_parse_pitch_shift() {
        let tokens = vec!["-10", "20"];
        let result = AudioEventInfo::parse_pitch_shift(&tokens);
        assert!(result.is_ok());

        let (min, max) = result.unwrap();
        assert_eq!(min, 0.9); // 1 + (-10/100)
        assert_eq!(max, 1.2); // 1 + (20/100)
    }

    #[test]
    fn test_parse_sounds_list() {
        let tokens = vec!["sound1.wav", "sound2.wav", "sound3.wav"];
        let sounds = AudioEventInfo::parse_sounds_list(&tokens);

        assert_eq!(sounds.len(), 3);
        assert_eq!(sounds[0], "sound1.wav");
        assert_eq!(sounds[1], "sound2.wav");
        assert_eq!(sounds[2], "sound3.wav");
    }

    #[test]
    fn test_should_loop() {
        let mut info = AudioEventInfo::new("TestSound".to_string(), AudioType::SoundEffect);
        assert!(!info.should_loop());

        info.loop_count = 5;
        assert!(info.should_loop());

        info.loop_count = 1;
        info.control.loop_audio = true;
        assert!(info.should_loop());
    }

    #[test]
    fn test_audio_control_flags() {
        let flags = AudioControlFlags::default();
        assert!(!flags.loop_audio);
        assert!(!flags.random);
        assert!(!flags.all);
        assert!(!flags.post_delay);
        assert!(!flags.interrupt);
    }

    #[test]
    fn audio_event_block_accepts_cpp_field_table_fields() {
        let mut ini = INI::new();

        ini.with_inline_source(
            "\
AudioEvent TestExplosion
  Filename = explosion.wav
  Volume = 75
  Priority = HIGH
  Control = LOOP RANDOM
  Sounds = explosion1.wav explosion2.wav
End
",
            |ini| ini.parse_current_file(),
        )
        .expect("C++ audio event fields should parse");
    }

    #[test]
    fn audio_event_block_rejects_unknown_fields() {
        let mut ini = INI::new();

        let result = ini.with_inline_source(
            "\
AudioEvent BadExplosion
  Filename = explosion.wav
  BogusField = 1
End
",
            |ini| ini.parse_current_file(),
        );

        assert_eq!(result, Err(INIError::UnknownToken));
    }

    fn parse_owned_source(source: &str) -> AudioIniFileParse {
        let prefs = UserPreferences::new();
        let initial_settings = AudioSettings::new();
        let initial_misc_audio = MiscAudio::new();
        let mut ini = INI::new();
        ini.with_inline_source(source, |ini| {
            Ok(parse_audio_ini_file_owned(
                ini,
                &prefs,
                &initial_settings,
                &initial_misc_audio,
            ))
        })
        .expect("owned source parser must return its partial-parse product")
    }

    fn admit_owned_source(
        manager: &mut crate::common::audio::game_audio::AudioManager,
        parsed: &AudioIniFileParse,
    ) {
        for definition in &parsed.audio_events {
            definition.admit_into(manager);
        }
    }

    #[test]
    fn ordered_overlay_admission_uses_the_current_cross_file_default() {
        let default_file = parse_owned_source(
            "\
AudioEvent DefaultSoundEffect
  Volume = 80
  MinVolume = 40
  Control = random
End
",
        );
        let override_file = parse_owned_source(
            "\
AudioEvent DefaultSoundEffect
  Volume = 35
End
AudioEvent InheritedOverride
  Limit = 7
End
",
        );
        assert_eq!(default_file.status, AudioIniParseStatus::Complete);
        assert_eq!(override_file.status, AudioIniParseStatus::Complete);

        let mut manager = crate::common::audio::game_audio::AudioManager::new();
        admit_owned_source(&mut manager, &default_file);
        admit_owned_source(&mut manager, &override_file);

        let inherited = manager
            .find_audio_event_info("InheritedOverride")
            .expect("override event admitted");
        assert!(
            (inherited.volume - 0.35).abs() < f32::EPSILON,
            "the event must clone the redefined DefaultSoundEffect, not the first file's copy"
        );
        assert!(
            (inherited.min_volume - 0.40).abs() < f32::EPSILON,
            "unspecified fields of the duplicate default survive field-wise"
        );
        assert_eq!(inherited.limit, 7);
    }

    #[test]
    fn duplicate_event_override_restarts_from_the_default_like_cpp() {
        let default_file = parse_owned_source(
            "\
AudioEvent DefaultSoundEffect
  Volume = 80
End
AudioEvent ReusedEvent
  Volume = 10
  Sounds = first.wav
End
",
        );
        let override_file = parse_owned_source(
            "\
AudioEvent ReusedEvent
  Limit = 2
End
",
        );

        let mut manager = crate::common::audio::game_audio::AudioManager::new();
        admit_owned_source(&mut manager, &default_file);
        admit_owned_source(&mut manager, &override_file);

        let reused = manager
            .find_audio_event_info("ReusedEvent")
            .expect("duplicate event admitted");
        assert!(
            (reused.volume - 0.80).abs() < f32::EPSILON,
            "C++ assigns DefaultSoundEffect over the existing duplicate before parsing new fields"
        );
        assert!(reused.sounds.is_empty());
        assert_eq!(reused.limit, 2);
    }

    #[test]
    fn duplicate_event_without_a_default_keeps_the_prior_object_baseline() {
        let first_file = parse_owned_source(
            "\
AudioEvent ReusedWithoutDefault
  Volume = 10
  Limit = 5
End
",
        );
        let override_file = parse_owned_source(
            "\
AudioEvent ReusedWithoutDefault
  Limit = 2
End
",
        );

        let mut manager = crate::common::audio::game_audio::AudioManager::new();
        admit_owned_source(&mut manager, &first_file);
        admit_owned_source(&mut manager, &override_file);

        let reused = manager
            .find_audio_event_info("ReusedWithoutDefault")
            .expect("duplicate event admitted");
        assert!(
            (reused.volume - 0.10).abs() < f32::EPSILON,
            "newAudioEventInfo returns the prior object when no default assignment occurs"
        );
        assert_eq!(reused.limit, 2);
    }

    #[test]
    fn failed_event_block_keeps_completed_fields_like_cpp() {
        let parsed = parse_owned_source(
            "\
AudioEvent PartialEvent
  Volume = 25
  BogusField = 1
End
AudioEvent NeverReached
  Volume = 10
End
",
        );
        assert_eq!(
            parsed.status,
            AudioIniParseStatus::Failed(INIError::UnknownToken)
        );
        assert_eq!(parsed.audio_events.len(), 1);

        let mut manager = crate::common::audio::game_audio::AudioManager::new();
        admit_owned_source(&mut manager, &parsed);
        let partial = manager
            .find_audio_event_info("PartialEvent")
            .expect("C++ inserts the object before the failing field");
        assert!((partial.volume - 0.25).abs() < f32::EPSILON);
        assert!(manager.find_audio_event_info("NeverReached").is_none());
    }
}
