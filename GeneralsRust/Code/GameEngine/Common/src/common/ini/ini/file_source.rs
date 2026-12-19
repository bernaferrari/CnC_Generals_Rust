//! File/directory loading, source preparation, block dispatch loop, and line reader.

use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use crate::common::rts::player_template::PlayerTemplateStore;
use crate::common::system::file::FileAccess;
use crate::common::system::file_system::get_file_system;

use super::block_parsers::{
    BLOCK_PARSE_TABLE, consume_block_with_nesting, parse_named_property_block,
    parse_unnamed_property_block,
};
use super::{
    INI, INI_MAX_CHARS_PER_LINE, INIBlockParse, INIError, INILoadType, INIResult, IniInput,
    get_extra_block_parser,
};

async fn collect_ini_files_current_then_nested(
    dir_path: &Path,
    subdirs: bool,
) -> INIResult<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut current_dir_files = Vec::new();
    let mut nested_files = Vec::new();
    let mut pending = vec![dir_path.to_path_buf()];
    let mut first = true;

    while let Some(current) = pending.pop() {
        let mut child_dirs = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries {
                let Ok(entry) = entry else {
                    continue;
                };
                let path = entry.path();
                if path.is_file() {
                    if path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
                    {
                        if first {
                            current_dir_files.push(path);
                        } else {
                            nested_files.push(path);
                        }
                    }
                } else if subdirs && path.is_dir() {
                    child_dirs.push(path);
                }
            }
        }
        if subdirs {
            child_dirs.sort();
            // DFS after sort so nested directories stay machine-consistent.
            for child in child_dirs.into_iter().rev() {
                pending.push(child);
            }
        }
        first = false;
    }

    current_dir_files.sort();
    nested_files.sort();
    Ok((current_dir_files, nested_files))
}

/// Loose extracts keep `Data/INI/...` under a repo folder. Archive members use
/// that virtual suffix, not the absolute loose path.
fn archive_virtual_ini_name(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let lower = raw.to_ascii_lowercase();
    for marker in ["data/ini/", "data/english/"] {
        if let Some(index) = lower.rfind(marker) {
            return raw[index..].to_string();
        }
    }
    raw
}

impl INI {
    /// Check if a filename is a valid INI filename
    pub fn is_valid_ini_filename(filename: &str) -> bool {
        if filename.len() < 3 {
            return false;
        }

        let chars: Vec<char> = filename.chars().collect();
        let len = chars.len();

        // Check for .ini extension (case insensitive)
        chars[len - 1].to_ascii_lowercase() == 'i'
            && chars[len - 2].to_ascii_lowercase() == 'n'
            && chars[len - 3].to_ascii_lowercase() == 'i'
            && (len == 3 || chars[len - 4] == '.')
    }

    /// Load all INI files in the specified directory.
    ///
    /// C++ `INI::loadDirectory` (INI.cpp:188-237) loads every current-directory
    /// file first, then subdirectory files, so nested override precedence matches
    /// retail and stays machine-consistent for network play.
    pub async fn load_directory<P: AsRef<Path>>(
        &mut self,
        dir_name: P,
        subdirs: bool,
        load_type: INILoadType,
    ) -> INIResult<()> {
        let dir_path = dir_name.as_ref();
        if !dir_path.exists() || !dir_path.is_dir() {
            return Err(INIError::InvalidDirectory);
        }

        let (current_dir_files, nested_files) =
            collect_ini_files_current_then_nested(dir_path, subdirs).await?;

        for file_path in current_dir_files {
            self.load(&file_path, load_type)?;
        }
        for file_path in nested_files {
            self.load(&file_path, load_type)?;
        }

        Ok(())
    }

    /// Load and parse an INI file
    pub fn load<P: AsRef<Path>>(&mut self, filename: P, load_type: INILoadType) -> INIResult<()> {
        self.prep_file(&filename, load_type)?;

        let result = self.parse_file();
        self.un_prep_file();

        result
    }

    /// Read the same input bytes [`Self::prep_file`] would choose: a loose file
    /// when it is an authoritative INI override, otherwise the virtual/archive
    /// member. This lets an owning thread perform all filesystem access before
    /// delegating purely in-memory parsing to a worker.
    pub(crate) fn read_prepared_source_bytes<P: AsRef<Path>>(filename: P) -> INIResult<Vec<u8>> {
        let filename_ref = filename.as_ref();
        let loose_authoritative =
            crate::common::system::install_layout::ini_loose_override_is_authoritative(
                filename_ref,
            );
        match File::open(filename_ref) {
            Ok(mut file) if loose_authoritative => {
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)
                    .map_err(|_| INIError::UnknownError)?;
                Ok(bytes)
            }
            _ => Self::read_virtual_file(filename_ref).ok_or(INIError::CantOpenFile),
        }
    }

    /// Read and recover the same source text used by
    /// [`Self::load_recovering_truncated_head`], without parsing it.
    pub(crate) fn read_recovering_truncated_head_source<P: AsRef<Path>>(
        &self,
        filename: P,
    ) -> INIResult<String> {
        let path = filename.as_ref();
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => Self::read_virtual_file(path).ok_or(INIError::CantOpenFile)?,
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut has_data = false;
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let data = line.split(';').next().unwrap_or_default();
            if let Some(token) = data.split_whitespace().next() {
                has_data = true;
                if self.find_block_parser(token).is_some() {
                    return Ok(text[offset..].to_owned());
                }
            }
            offset += line.len();
        }
        if has_data {
            Err(INIError::UnknownToken)
        } else {
            Ok(text.into_owned())
        }
    }

    /// Load an INI whose leading bytes are truncated.
    ///
    /// Repacked `INIZH.big` artifacts store some entries head-cut (entry data
    /// begins mid-file), so the first parsed line is binary garbage or a
    /// partial token and the plain [`Self::load`] aborts on `UnknownToken`,
    /// losing every intact block that follows. This variant skips straight to
    /// the first line whose first token names a registered block parser and
    /// parses the intact remainder.
    pub fn load_recovering_truncated_head<P: AsRef<Path>>(&mut self, filename: P) -> INIResult<()> {
        let text = self.read_recovering_truncated_head_source(filename)?;
        self.with_inline_source(&text, |ini| ini.parse_current_file())
    }

    /// Give a caller controlled, sequential access to one INI source.
    ///
    /// Most callers should use [`Self::load`], which dispatches registered
    /// global block parsers.  A few client-side systems own an independent
    /// registry and must parse the same retail source without replacing those
    /// global parsers.  This preserves the normal virtual-file/BIG lookup and
    /// always releases the prepared source before returning.
    pub fn with_file_source<P, F, R>(
        &mut self,
        filename: P,
        load_type: INILoadType,
        f: F,
    ) -> INIResult<R>
    where
        P: AsRef<Path>,
        F: FnOnce(&mut INI) -> INIResult<R>,
    {
        self.prep_file(filename, load_type)?;
        let result = f(self);
        self.un_prep_file();
        result
    }

    pub fn with_inline_source<F, R>(&mut self, contents: &str, f: F) -> INIResult<R>
    where
        F: FnOnce(&mut INI) -> INIResult<R>,
    {
        self.with_inline_source_and_load_type(contents, INILoadType::Overwrite, f)
    }

    /// Detached content admission uses the same tokenizer with explicit override semantics.
    pub fn with_inline_source_and_load_type<F, R>(
        &mut self,
        contents: &str,
        load_type: INILoadType,
        f: F,
    ) -> INIResult<R>
    where
        F: FnOnce(&mut INI) -> INIResult<R>,
    {
        self.with_byte_source_and_load_type(
            contents.as_bytes().to_vec(),
            "<inline>",
            load_type,
            f,
        )
    }

    /// Give a caller controlled access to in-memory INI bytes while retaining
    /// the real source name in diagnostics. Unlike [`Self::with_file_source`],
    /// this performs no filesystem or service lookup, so it is safe on a worker
    /// thread after the owning thread has resolved and read the input.
    pub(crate) fn with_byte_source_and_load_type<F, R>(
        &mut self,
        contents: Vec<u8>,
        filename: &str,
        load_type: INILoadType,
        f: F,
    ) -> INIResult<R>
    where
        F: FnOnce(&mut INI) -> INIResult<R>,
    {
        if self.file.is_some() {
            return Err(INIError::FileAlreadyOpen);
        }

        self.file = Some(IniInput::Bytes(Cursor::new(contents)));
        self.filename = filename.to_string();
        self.load_type = load_type;
        self.read_buffer_next = 0;
        self.read_buffer_used = 0;

        // C++ INI::load catches, unPreps, then propagates an exception. Clean
        // up this owned input before resuming an unwind; caller effects and the
        // original panic payload are retained, not converted into an INI error.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.un_prep_file();
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// Parse the currently prepared INI source.
    ///
    /// This is used by callers that prepare inline bytes via `with_inline_source`.
    pub fn parse_current_file(&mut self) -> INIResult<()> {
        self.parse_file()
    }

    /// Read multiplayer definitions into the receiving settings without
    /// dispatching unrelated blocks into process-wide compatibility state.
    pub fn parse_current_file_into_multiplayer_settings(
        &mut self,
        settings: &mut super::super::ini_multiplayer::MultiplayerSettings,
    ) -> INIResult<()> {
        while !self.end_of_file {
            self.read_line()?;
            let Some(token) = self.get_first_token() else {
                continue;
            };
            if token.eq_ignore_ascii_case("MultiplayerSettings") {
                super::super::ini_multiplayer::parse_multiplayer_settings_definition_into(
                    self, settings,
                )?;
            } else if token.eq_ignore_ascii_case("MultiplayerColor") {
                super::super::ini_multiplayer::parse_multiplayer_color_definition_into(
                    self, settings,
                )?;
            } else if token.eq_ignore_ascii_case("MultiplayerStartingMoneyChoice") {
                super::super::ini_multiplayer::parse_multiplayer_starting_money_choice_definition_into(
                    self, settings,
                )?;
            } else if token.eq_ignore_ascii_case("OnlineChatColors") {
                // Retail Multiplayer.ini also contains chat presentation colors.
                // This receiving owner has no need to publish those definitions.
                consume_block_with_nesting(self)?;
            } else {
                return Err(INIError::UnknownToken);
            }
        }
        Ok(())
    }

    /// Read water definitions into the receiving content owner without
    /// dispatching other blocks or publishing compatibility globals.
    pub fn parse_water_definitions_into(
        &mut self,
        target: &mut super::super::ini_water::WaterDefinitions,
    ) -> INIResult<()> {
        while !self.is_eof() {
            self.read_line()?;
            let Some(token) = self.get_first_token() else {
                continue;
            };
            if token.eq_ignore_ascii_case("WaterSet") {
                let (name, properties) = parse_named_property_block(self)?;
                target
                    .apply_setting(&name, properties)
                    .map_err(|_| INIError::InvalidData)?;
            } else if token.eq_ignore_ascii_case("WaterTransparency")
                && self.buffer.split_whitespace().count() == 1
            {
                let properties = parse_unnamed_property_block(self)?;
                target
                    .apply_transparency(self.get_load_type(), properties)
                    .map_err(|_| INIError::InvalidData)?;
            }
        }
        Ok(())
    }

    /// Parse PlayerTemplate blocks into the catalog owned by this load.
    /// Other registered blocks retain their ordinary dispatch behavior.
    pub(crate) fn parse_current_file_into_player_templates(
        &mut self,
        store: &mut PlayerTemplateStore,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(Some(store), None, None, None, None, None, None, None)
    }

    /// Parse Weather blocks into this load's detached definition chain.
    pub fn parse_current_file_into_weather(
        &mut self,
        store: &mut Option<super::super::ini_weather::WeatherSetting>,
        updates: &mut Vec<super::super::ini_weather::WeatherSetting>,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(
            None,
            Some(store),
            Some(updates),
            None,
            None,
            None,
            None,
            None,
        )
    }

    /// Parse a file and deliver each MapCache block to a borrowed insertion sink.
    /// The sink is called once per completed block; it must not retain INI state.
    pub fn load_with_map_cache_sink<P: AsRef<Path>>(
        &mut self,
        filename: P,
        load_type: INILoadType,
        sink: &mut dyn FnMut(String, super::super::ini_map_cache::MapMetaData),
    ) -> INIResult<()> {
        self.prep_file(&filename, load_type)?;
        let result = self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            Some(sink),
            None,
            None,
            None,
            None,
        );
        self.un_prep_file();
        result
    }

    /// Parse a file and deliver MapCache blocks using the receiving owner's
    /// localized-text lookup rather than any compatibility provider.
    pub fn load_with_map_cache_sink_and_lookup<P: AsRef<Path>>(
        &mut self,
        filename: P,
        load_type: INILoadType,
        sink: &mut dyn FnMut(String, super::super::ini_map_cache::MapMetaData),
        text_lookup: &dyn Fn(&str) -> Option<String>,
    ) -> INIResult<()> {
        self.prep_file(&filename, load_type)?;
        let result = self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            Some(sink),
            None,
            None,
            None,
            Some(text_lookup),
        );
        self.un_prep_file();
        result
    }

    /// Parse the prepared source and deliver each MapCache block to a borrowed sink.
    pub fn parse_current_file_with_map_cache_sink(
        &mut self,
        sink: &mut dyn FnMut(String, super::super::ini_map_cache::MapMetaData),
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            Some(sink),
            None,
            None,
            None,
            None,
        )
    }

    /// Parse the prepared source with the receiving owner's localized-text lookup.
    pub fn parse_current_file_with_map_cache_sink_and_lookup(
        &mut self,
        sink: &mut dyn FnMut(String, super::super::ini_map_cache::MapMetaData),
        text_lookup: &dyn Fn(&str) -> Option<String>,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            Some(sink),
            None,
            None,
            None,
            Some(text_lookup),
        )
    }

    /// Prepare file for reading
    fn prep_file<P: AsRef<Path>>(&mut self, filename: P, load_type: INILoadType) -> INIResult<()> {
        if self.file.is_some() {
            return Err(INIError::FileAlreadyOpen);
        }

        let filename_ref = filename.as_ref();
        let loose_authoritative =
            crate::common::system::install_layout::ini_loose_override_is_authoritative(
                filename_ref,
            );
        let input = match File::open(filename_ref) {
            Ok(file) if loose_authoritative => IniInput::File(BufReader::new(file)),
            _ => {
                let bytes = Self::read_virtual_file(filename_ref).ok_or(INIError::CantOpenFile)?;
                IniInput::Bytes(Cursor::new(bytes))
            }
        };
        self.file = Some(input);
        self.filename = filename.as_ref().to_string_lossy().to_string();
        self.load_type = load_type;
        self.read_buffer_next = 0;
        self.read_buffer_used = 0;

        Ok(())
    }

    /// Clean up after file reading
    fn un_prep_file(&mut self) {
        self.file = None;
        self.read_buffer_used = 0;
        self.read_buffer_next = 0;
        self.filename = "None".to_string();
        self.load_type = INILoadType::Invalid;
        self.line_num = 0;
        self.end_of_file = false;
        self.eof_pending = false;
    }

    fn read_virtual_file(filename: &Path) -> Option<Vec<u8>> {
        let virtual_name = archive_virtual_ini_name(filename);
        let file_system = get_file_system();
        let mut fs_guard = file_system.lock().ok()?;
        let mut file =
            fs_guard.open_file(&virtual_name, FileAccess::READ.combine(FileAccess::BINARY))?;
        file.read_entire_and_close().ok()
    }

    /// Parse the entire file
    fn parse_file(&mut self) -> INIResult<()> {
        self.parse_file_with_owned_definitions(None, None, None, None, None, None, None, None)
    }

    /// Admit MusicTrack, AudioEvent and DialogEvent blocks to this manager.
    /// Other blocks are skipped, so this operation never publishes definitions
    /// through the legacy process-wide parser. AudioSettings is separate.
    pub fn parse_current_file_into_audio(
        &mut self,
        manager: &mut crate::common::audio::game_audio::AudioManager,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            None,
            Some(manager),
            None,
            None,
            None,
        )
    }

    /// Parse AudioSettings into this instance with its own user preferences.
    /// Other blocks are skipped rather than dispatched through legacy globals.
    pub fn parse_current_file_into_audio_settings(
        &mut self,
        settings: &mut super::super::ini_audio_settings::AudioSettings,
        prefs: &crate::common::user_preferences::UserPreferences,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(
            None,
            None,
            None,
            None,
            None,
            Some((settings, prefs)),
            None,
            None,
        )
    }

    /// Parse MiscAudio into a caller-owned object, skipping other block types.
    pub fn parse_current_file_into_misc_audio(
        &mut self,
        audio: &mut super::super::ini_misc_audio::MiscAudio,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(None, None, None, None, None, None, Some(audio), None)
    }

    fn parse_file_with_owned_definitions(
        &mut self,
        mut player_templates: Option<&mut PlayerTemplateStore>,
        mut weather: Option<&mut Option<super::super::ini_weather::WeatherSetting>>,
        mut weather_updates: Option<&mut Vec<super::super::ini_weather::WeatherSetting>>,
        mut map_cache_sink: Option<&mut dyn FnMut(String, super::super::ini_map_cache::MapMetaData)>,
        mut audio_manager: Option<&mut crate::common::audio::game_audio::AudioManager>,
        mut audio_settings: Option<(
            &mut super::super::ini_audio_settings::AudioSettings,
            &crate::common::user_preferences::UserPreferences,
        )>,
        mut misc_audio: Option<&mut super::super::ini_misc_audio::MiscAudio>,
        map_cache_text_lookup: Option<&dyn Fn(&str) -> Option<String>>,
    ) -> INIResult<()> {
        let mut skipping_corrupt_block = false;
        while !self.end_of_file {
            self.read_line()?;

            let Some(first_token) = self.get_first_token() else {
                continue;
            };
            if let Some(audio) = misc_audio.as_deref_mut() {
                if first_token.eq_ignore_ascii_case("MiscAudio") {
                    super::super::ini_misc_audio::parse_misc_audio_into(self, audio)?;
                } else {
                    consume_block_with_nesting(self)?;
                }
                continue;
            }
            if let Some((settings, prefs)) = audio_settings.as_mut() {
                if first_token.eq_ignore_ascii_case("AudioSettings") {
                    super::super::ini_audio_settings::parse_audio_settings_definition_into(
                        self, settings, prefs,
                    )?;
                } else {
                    consume_block_with_nesting(self)?;
                }
                continue;
            }
            if let Some(manager) = audio_manager.as_deref_mut() {
                use super::super::ini_audio_event_info::{
                    AudioType, parse_named_audio_definition_into,
                };
                if first_token.eq_ignore_ascii_case("MusicTrack") {
                    parse_named_audio_definition_into(
                        self,
                        manager,
                        AudioType::Music,
                        "DefaultMusicTrack",
                        true,
                    )?;
                } else if first_token.eq_ignore_ascii_case("AudioEvent") {
                    parse_named_audio_definition_into(
                        self,
                        manager,
                        AudioType::SoundEffect,
                        "DefaultSoundEffect",
                        false,
                    )?;
                } else if first_token.eq_ignore_ascii_case("DialogEvent") {
                    parse_named_audio_definition_into(
                        self,
                        manager,
                        AudioType::Streaming,
                        "DefaultDialog",
                        false,
                    )?;
                } else {
                    consume_block_with_nesting(self)?;
                }
                continue;
            }
            if skipping_corrupt_block {
                if first_token.eq_ignore_ascii_case(self.block_end_token) {
                    skipping_corrupt_block = false;
                } else if self.find_block_parser(&first_token).is_none() {
                    continue;
                }
                // A new block header ends the skip region and is dispatched
                // below like any other block.
                skipping_corrupt_block = false;
            }

            if self.object_definitions_admitted
                && matches!(
                    first_token.to_ascii_lowercase().as_str(),
                    "object" | "objectreskin" | "childobject"
                )
            {
                let _ = crate::common::thing::thing_factory::consume_ini_properties(self);
                continue;
            }
            if self.action_definitions_admitted
                && matches!(
                    first_token.to_ascii_lowercase().as_str(),
                    "commandbutton" | "commandset" | "specialpower"
                )
            {
                consume_block_with_nesting(self)?;
                continue;
            }
            if self.science_definitions_admitted && first_token.eq_ignore_ascii_case("Science") {
                consume_block_with_nesting(self)?;
                continue;
            }
            if self.player_templates_admitted && first_token.eq_ignore_ascii_case("PlayerTemplate")
            {
                consume_block_with_nesting(self)?;
                continue;
            }

            if self.locomotor_definitions_admitted && first_token.eq_ignore_ascii_case("Locomotor") {
                consume_block_with_nesting(self)?;
                continue;
            }

            // Look up the block parser for this token type
            if let Some(parser) = self.find_block_parser(&first_token) {
                #[cfg(debug_assertions)]
                {
                    self.cur_block_start = first_token.clone();
                }

                let result = if first_token.eq_ignore_ascii_case("PlayerTemplate")
                    && let Some(store) = player_templates.as_deref_mut()
                {
                    super::super::ini_player_template::parse_player_template_definition_into(
                        self, store,
                    )
                } else if first_token.eq_ignore_ascii_case("Weather")
                    && let Some(store) = weather.as_deref_mut()
                {
                    let result =
                        super::super::ini_weather::parse_weather_definition_into(self, store);
                    if result.is_ok()
                        && let Some(updates) = weather_updates.as_deref_mut()
                        && let Some(definition) = store.as_ref()
                    {
                        updates.push(definition.final_override().clone_without_chain());
                    }
                    result
                } else if first_token.eq_ignore_ascii_case("MapCache")
                    && let Some(sink) = map_cache_sink.as_deref_mut()
                {
                    if let Some(text_lookup) = map_cache_text_lookup {
                        super::super::ini_map_cache::parse_map_cache_definition_with_sink_and_lookup(
                            self,
                            sink,
                            text_lookup,
                        )
                        .map_err(|_| INIError::InvalidData)
                    } else {
                        super::super::ini_map_cache::parse_map_cache_definition_with_sink(self, sink)
                            .map_err(|_| INIError::InvalidData)
                    }
                } else {
                    parser(self)
                };
                if let Err(e) = result {
                    if !self.tolerant_blocks {
                        eprintln!(
                            "Error parsing block '{}' in INI file '{}'",
                            first_token, self.filename
                        );
                        return Err(e);
                    }
                    log::warn!(
                        "INI: skipping corrupt block '{}' in '{}' at line {} ({e:?})",
                        first_token,
                        self.filename,
                        self.line_num
                    );
                    skipping_corrupt_block = true;
                    continue;
                }

                #[cfg(debug_assertions)]
                {
                    self.cur_block_start.clear();
                }
            } else if self.tolerant_blocks {
                // Binary junk between blocks: drop the line and keep going.
                continue;
            } else {
                eprintln!(
                    "Unknown block '{}' in file '{}' at line {}",
                    first_token, self.filename, self.line_num
                );
                return Err(INIError::UnknownToken);
            }
        }

        Ok(())
    }

    /// Read a line from the file.
    ///
    /// C++ `INI::readLine` (INI.cpp:397-464): strip `;` comments, map control
    /// chars (`>0 && <32`) to spaces, keep trailing whitespace, hard-cap at
    /// `INI_MAX_CHARS_PER_LINE` (1028), then CRC the raw buffer via `xferUser`.
    pub fn read_line(&mut self) -> INIResult<()> {
        if self.eof_pending {
            self.eof_pending = false;
            self.end_of_file = true;
            self.buffer.clear();
            self.buffer_token_offset = 0;
            return Ok(());
        }
        if self.end_of_file {
            self.buffer.clear();
            return Ok(());
        }

        self.buffer.clear();
        self.buffer_token_offset = 0;
        self.line_num += 1;

        let Some(reader) = &mut self.file else {
            return Err(INIError::FileNotOpen);
        };

        let mut processed = 0usize;
        let mut in_comment = false;
        loop {
            if processed >= INI_MAX_CHARS_PER_LINE {
                break;
            }
            if self.read_buffer_next == self.read_buffer_used {
                match reader.read(&mut self.read_buffer) {
                    Ok(0) => {
                        if self.buffer.is_empty() {
                            self.end_of_file = true;
                        } else {
                            self.eof_pending = true;
                        }
                        break;
                    }
                    Ok(n) => {
                        self.read_buffer_next = 0;
                        self.read_buffer_used = n;
                    }
                    Err(_) => return Err(INIError::UnknownError),
                }
            }
            let ch = self.read_buffer[self.read_buffer_next];
            self.read_buffer_next += 1;
            if ch == b'\n' {
                break;
            }
            processed += 1;
            if in_comment {
                continue;
            }
            if ch == b';' {
                in_comment = true;
                continue;
            }
            if ch > 0 && ch < 32 {
                self.buffer.push(' ');
            } else {
                self.buffer.push(ch as char);
            }
        }

        // C++ INI.cpp:458-463 transfers each normalized line separately.
        if let Some(crc) = self.line_crc.as_mut() {
            crc.update(self.buffer.as_bytes());
        }

        Ok(())
    }

    /// Consume this prepared source through the original normalized line reader
    /// without dispatching content parsers. An attached CRC receives exactly
    /// those line buffers; definitions and other runtime owners are untouched.
    pub fn consume_remaining_lines(&mut self) -> INIResult<()> {
        while !self.is_eof() {
            self.read_line()?;
        }
        Ok(())
    }

    /// Get the first token from the current line
    pub fn get_first_token(&self) -> Option<String> {
        self.buffer.split_whitespace().next().map(|s| s.to_string())
    }

    /// Find the block parser for a given token
    fn find_block_parser(&self, token: &str) -> Option<INIBlockParse> {
        if let Some(parser) = get_extra_block_parser(token) {
            return Some(parser);
        }
        BLOCK_PARSE_TABLE
            .iter()
            .find(|entry| entry.token.eq_ignore_ascii_case(token))
            .map(|entry| entry.parse)
    }

    /// Advance to the next value token on the current line.
    ///
    /// C++ `INI::getNextToken` (`m_seps` includes `=`). The block name is
    /// already the first token; later calls return the following values, so
    /// `BenchProfile = P4 2189 6.1 15.1 9.4` does not reuse `P4` for every field.
    pub fn get_next_value_token(&mut self) -> Option<String> {
        if self.buffer_token_offset == 0 {
            let _ = self.get_next_token_with_seps(self.seps);
        }
        self.get_next_token_with_seps(self.seps)
    }

    // Getter methods
    pub fn get_filename(&self) -> &str {
        &self.filename
    }

    pub fn get_load_type(&self) -> INILoadType {
        self.load_type
    }

    pub fn get_line_num(&self) -> u32 {
        self.line_num
    }

    pub fn is_eof(&self) -> bool {
        self.end_of_file
    }
}
