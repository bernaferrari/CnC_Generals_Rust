pub mod armor_definitions;
mod block_parsers;
mod field_parsing;
mod file_source;
mod owner_targets;
mod token_stream;
mod value_parsers;

pub(crate) use block_parsers::{consume_block_with_nesting, parse_locomotor_block_into};
pub(super) use block_parsers::parse_field_line;

use std::fmt;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::sync::{Arc, RwLock};

use crate::common::crc::WordCrc;
#[cfg(test)]
use crate::common::system::file_system::get_file_system;

/// INI constant defines
pub const INI_MAX_CHARS_PER_LINE: usize = 1028;
pub const INI_READ_BUFFER: usize = 8192;

/// INI Load Type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum INILoadType {
    Invalid,
    Overwrite,       // create new or load over existing data instance
    CreateOverrides, // create new or load into new override data instance
    MultiFile,       // create new or continue loading into existing data instance
}

/// INI Error codes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum INIError {
    CantSearchDir,
    InvalidDirectory,
    InvalidParams,
    InvalidNameList,
    InvalidData,
    InvalidValue,
    MissingEndToken,
    UnknownToken,
    BufferTooSmall,
    FileNotOpen,
    FileAlreadyOpen,
    CantOpenFile,
    UnexpectedEndOfFile,
    UnknownError,
    EndOfFile,
}

pub type INIResult<T> = Result<T, INIError>;

impl fmt::Display for INIError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            INIError::CantSearchDir => write!(f, "Cannot search directory"),
            INIError::InvalidDirectory => write!(f, "Invalid directory"),
            INIError::InvalidParams => write!(f, "Invalid parameters"),
            INIError::InvalidNameList => write!(f, "Invalid name list"),
            INIError::InvalidData => write!(f, "Invalid data"),
            INIError::InvalidValue => write!(f, "Invalid value"),
            INIError::MissingEndToken => write!(f, "Missing end token"),
            INIError::UnknownToken => write!(f, "Unknown token"),
            INIError::BufferTooSmall => write!(f, "Buffer too small"),
            INIError::FileNotOpen => write!(f, "File not open"),
            INIError::FileAlreadyOpen => write!(f, "File already open"),
            INIError::CantOpenFile => write!(f, "Cannot open file"),
            INIError::UnexpectedEndOfFile => write!(f, "Unexpected end of file"),
            INIError::UnknownError => write!(f, "Unknown error"),
            INIError::EndOfFile => write!(f, "End of file"),
        }
    }
}

impl std::error::Error for INIError {}

impl From<INIError> for String {
    fn from(error: INIError) -> String {
        error.to_string()
    }
}

/// Function type for parsing data block fields
pub type INIFieldParseProc<T> = fn(&mut INI, &mut T, &[&str]) -> INIResult<()>;

/// Function type for parsing INI block types
pub type INIBlockParse = fn(&mut INI) -> INIResult<()>;

/// Field parse structure for defining parsing table
pub struct FieldParse<T> {
    pub token: &'static str,
    pub parse: INIFieldParseProc<T>,
}

/// Lookup list record for mapping names to values
pub struct LookupListRec {
    pub name: &'static str,
    pub value: i32,
}

/// Block parse structure for mapping tokens to parser functions
pub struct BlockParse {
    pub token: &'static str,
    pub parse: INIBlockParse,
}

/// Register an additional INI block parser at runtime (used by client-side modules).
pub fn register_block_parser(token: &'static str, parse: INIBlockParse) -> bool {
    let services = crate::common::common_services::common_services();
    let mut guard = services
        .ini
        .extra_block_parsers
        .write()
        .expect("INI block parser registry poisoned");
    if guard
        .iter()
        .any(|entry| entry.token.eq_ignore_ascii_case(token))
    {
        return false;
    }
    guard.push(BlockParse { token, parse });
    true
}

fn get_extra_block_parser(token: &str) -> Option<INIBlockParse> {
    let services = crate::common::common_services::common_services();
    services
        .ini
        .extra_block_parsers
        .read()
        .ok()
        .and_then(|guard| {
            guard
                .iter()
                .find(|entry| entry.token.eq_ignore_ascii_case(token))
                .map(|entry| entry.parse)
        })
}

/// Prepared input belongs to this INI operation. Archive and inline bytes
/// are read in memory while loose files retain their buffered reader.
enum IniInput {
    File(BufReader<File>),
    Bytes(Cursor<Vec<u8>>),
}

impl Read for IniInput {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(reader) => reader.read(buffer),
            Self::Bytes(reader) => reader.read(buffer),
        }
    }
}

/// INI Reader interface
pub struct INI {
    // Temporarily owned by this exact parser operation, never published.
    name_key_namespace: Option<crate::common::name_key_generator::NameKeyNamespace>,
    receiving_command_names: Option<Arc<std::collections::HashSet<String>>>,
    receiving_special_powers: Option<Arc<crate::common::rts::special_power::SpecialPowerStore>>,
    receiving_science_names: Option<Arc<crate::common::rts::science::ScienceNameFacts>>,
    /// C++ `INI::load` writes into the owning engine's stores: the
    /// CommonServices this parse fills (Locomotor, EvaEvent, ...). None
    /// fills nothing: such blocks fail closed.
    receiving_common: Option<Arc<crate::common::common_services::CommonServices>>,
    file: Option<IniInput>,
    read_buffer: [u8; INI_READ_BUFFER],
    read_buffer_next: usize,
    read_buffer_used: usize,
    filename: String,
    load_type: INILoadType,
    line_num: u32,
    buffer: String,
    /// Position tracking within the current buffer for strtok-style advancement.
    /// When `read_line()` is called, this resets to 0. Each call to `get_next_token()`
    /// advances past the returned token so the next call returns the following one.
    /// C++ Reference: `strtok(NULL, seps)` advancing across `m_buffer`.
    buffer_token_offset: usize,
    seps: &'static str,
    seps_percent: &'static str,
    seps_colon: &'static str,
    seps_quote: &'static str,
    block_end_token: &'static str,
    end_of_file: bool,
    /// The last `read_line` returned a partial line and then hit EOF.
    /// C++ still delivers that line; EOF is reported on the following read.
    eof_pending: bool,
    /// Skip corrupt blocks/lines instead of failing the file. Repacked
    /// archives interleave binary fragments mid-file; plain [`Self::load`]
    /// stays strict — only asset loaders that opt in get recovery.
    tolerant_blocks: bool,
    // This operation receives Object definitions already admitted by its owner.
    object_definitions_admitted: bool,
    // The receiving session already parsed CommandButton, CommandSet, and SpecialPower.
    action_definitions_admitted: bool,
    // The receiving session already parsed Science and its own name identities.
    science_definitions_admitted: bool,
    // The receiving session has already admitted PlayerTemplate blocks.
    player_templates_admitted: bool,
    locomotor_definitions_admitted: bool,
    particle_definitions_admitted: bool,
    /// C++ INI.cpp:458-463 feeds the active load's CRC, in line order.
    /// This parser already has exclusive access through `&mut self`.
    line_crc: Option<WordCrc>,
    script_template_definitions: Vec<super::ini_script::ScriptTemplateDefinition>,
    // Explicit engine-owner target for AIData content loading.
    ai_data_store_target: Option<Arc<RwLock<super::ini_ai_data::AIDataStore>>>,
    // A synchronous parser owns this draft without shared mutable access.
    owned_ai_data_store_target: Option<super::ini_ai_data::AIDataStore>,
    // One operation-owned Terrain catalogue. None retains the standalone
    // application compatibility parser; Some(empty) is explicitly authoritative.
    terrain_types_target: Option<super::ini_terrain::TerrainTypes>,
    // Road and Bridge declarations belong to the receiving content draft.
    terrain_roads_target: Option<super::ini_road::TerrainRoadCollection>,
    armor_definitions_target: Option<armor_definitions::ArmorDefinitions>,
    // ChallengeMode is parsed into this operation-owned draft and published only after validation.
    challenge_generals_target: Option<super::ini_challenge_generals::ChallengeGenerals>,
    // Explicit engine-owner target for `Upgrade` block parsing.
    upgrade_center_target: Option<Arc<RwLock<crate::common::system::upgrade::UpgradeCenter>>>,
    owned_upgrade_center_target: Option<crate::common::system::upgrade::UpgradeCenter>,
    // Water blocks parsed by this operation belong to this parser until moved
    // into the receiving session; no process-wide water registry is selected.
    water_definitions: Option<super::ini_water::WaterDefinitions>,
    #[cfg(debug_assertions)]
    cur_block_start: String,
}

impl INI {
    pub fn new() -> Self {
        Self {
            name_key_namespace: None,
            receiving_command_names: None,
            receiving_special_powers: None,
            receiving_science_names: None,
            receiving_common: None,
            file: None,
            read_buffer: [0; INI_READ_BUFFER],
            read_buffer_next: 0,
            read_buffer_used: 0,
            filename: "None".to_string(),
            load_type: INILoadType::Invalid,
            line_num: 0,
            buffer: String::with_capacity(INI_MAX_CHARS_PER_LINE),
            buffer_token_offset: 0,
            seps: " \n\r\t=",
            seps_percent: " \n\r\t=%",
            seps_colon: " \n\r\t=:",
            seps_quote: "\"\n=",
            block_end_token: "END",
            end_of_file: false,
            eof_pending: false,
            tolerant_blocks: false,
            object_definitions_admitted: false,
            action_definitions_admitted: false,
            science_definitions_admitted: false,
            player_templates_admitted: false,
            locomotor_definitions_admitted: false,
            particle_definitions_admitted: false,
            line_crc: None,
            script_template_definitions: Vec::new(),
            ai_data_store_target: None,
            owned_ai_data_store_target: None,
            upgrade_center_target: None,
            owned_upgrade_center_target: None,
            water_definitions: None,
            terrain_types_target: None,
            terrain_roads_target: None,
            armor_definitions_target: None,
            challenge_generals_target: None,
            #[cfg(debug_assertions)]
            cur_block_start: String::new(),
        }
    }

    pub(super) fn ai_data_store_target(
        &self,
    ) -> Option<Arc<RwLock<super::ini_ai_data::AIDataStore>>> {
        self.ai_data_store_target.as_ref().map(Arc::clone)
    }

    pub(super) fn push_script_template_definition(
        &mut self,
        definition: super::ini_script::ScriptTemplateDefinition,
    ) {
        self.script_template_definitions.push(definition);
    }
}

impl Default for INI {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "inline_source_owner_tests.rs"]
mod inline_source_owner_boundary_tests;

#[cfg(test)]
#[path = "ini_crc_owner_tests.rs"]
mod ini_crc_owner_tests;

#[cfg(test)]
#[path = "ini/receiving_science_scope_tests.rs"]
mod receiving_science_scope_tests;

#[path = "ini/coordinate.rs"]
mod coordinate;
