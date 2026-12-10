pub mod armor_definitions;
mod field_parsing;

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, LazyLock, OnceLock, RwLock};
#[cfg(test)]
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::ascii_string::AsciiString;
use crate::common::game_common;
use crate::common::rts::player_template::PlayerTemplateStore;
use crate::common::system::file::FileAccess;
use crate::common::system::file_system::get_file_system;
use crate::common::crc::WordCrc;
use std::io::Cursor;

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

fn parse_block_result(result: Result<(), String>) -> INIResult<()> {
    result.map_err(|_| INIError::InvalidData)
}

fn parse_field_line(line: &str) -> Option<(&str, Vec<&str>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let key_end = trimmed
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(trimmed.len());
    let key = &trimmed[..key_end];
    if key.is_empty() {
        return None;
    }

    Some((key, split_field_values(&trimmed[key_end..])))
}

/// Split the value side of an INI field. `=` and whitespace separate tokens,
/// but a quoted string stays one token (`"2 Speakers"`, `"Creative Labs EAX (TM)"`).
fn split_field_values(rest: &str) -> Vec<&str> {
    let bytes = rest.as_bytes();
    let mut values = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'=') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'"' {
            let start = index + 1;
            index += 1;
            while index < bytes.len() && bytes[index] != b'"' {
                index += 1;
            }
            values.push(&rest[start..index]);
            if index < bytes.len() {
                index += 1;
            }
        } else {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() && bytes[index] != b'='
            {
                index += 1;
            }
            values.push(&rest[start..index]);
        }
    }
    values
}

fn parse_game_data_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_data::parse_game_data_definition(ini))
}

fn parse_damage_fx_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_damage_fx::parse_damage_fx_definition(ini))
}

fn parse_map_cache_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_map_cache::parse_map_cache_definition(ini))
}

fn parse_map_data_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_map_data::parse_map_data_definition(ini))
}

fn parse_mapped_image_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_mapped_image::parse_mapped_image_definition(ini))
}

fn parse_object_block(ini: &mut INI) -> INIResult<()> {
    super::ini_object::IniObject::parse_object_definition_from_ini(ini)
}

fn parse_object_reskin_block(ini: &mut INI) -> INIResult<()> {
    super::ini_object::IniObject::parse_object_reskin_definition_from_ini(ini)
}

fn parse_webpage_url_block(ini: &mut INI) -> INIResult<()> {
    super::ini_webpage_url::IniWebpageUrl::parse_webpage_url_definition_from_ini(ini)
}

fn parse_road_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut target) = ini.terrain_roads_target.take() {
        let result = super::ini_road::parse_terrain_road_definition_into(ini, &mut target);
        ini.terrain_roads_target = Some(target);
        return result;
    }
    super::ini_road::parse_terrain_road_definition_from_ini(ini)
}

fn parse_bridge_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut target) = ini.terrain_roads_target.take() {
        let result = super::ini_road::parse_terrain_bridge_definition_into(ini, &mut target);
        ini.terrain_roads_target = Some(target);
        return result;
    }
    super::ini_road::parse_terrain_bridge_definition_from_ini(ini)
}

fn parse_science_block(ini: &mut INI) -> INIResult<()> {
    crate::common::rts::science::parse_science_definition_block(ini)
}

pub(crate) fn consume_block_with_nesting(ini: &mut INI) -> INIResult<Vec<String>> {
    let mut nested_depth = 0usize;
    let mut lines = Vec::new();

    loop {
        let ended = read_block_line(ini)?;
        if ended {
            if nested_depth == 0 {
                break;
            }
            nested_depth -= 1;
            lines.push(ini.buffer.clone());
            continue;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        let line = ini.buffer.clone();
        if !line.contains('=') {
            nested_depth += 1;
        }

        lines.push(line);
    }

    Ok(lines)
}

/// Read one block line. A final `End` with no trailing newline is still the
/// terminator; EOF is an error only when that read produced an empty buffer.
fn read_block_line(ini: &mut INI) -> INIResult<bool> {
    ini.read_line()?;
    if ini
        .buffer
        .split_whitespace()
        .next()
        .is_some_and(|token| token.eq_ignore_ascii_case("End"))
    {
        return Ok(true);
    }
    if ini.end_of_file && ini.buffer.trim().is_empty() {
        return Err(INIError::MissingEndToken);
    }
    Ok(false)
}

fn parse_passthrough_block(ini: &mut INI) -> INIResult<()> {
    let _ = consume_block_with_nesting(ini)?;
    Ok(())
}

fn parse_armor_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut ordered_rows = Vec::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.armor_definitions_target.is_some() {
            let row = armor_definitions::parse_coefficient_row(&ini.buffer)
                .map_err(|_| INIError::InvalidData)?;
            ordered_rows.push(row);
        }
    }

    if let Some(target) = ini.armor_definitions_target.as_mut() {
        target.register_definition(&name, ordered_rows);
    }
    Ok(())
}

fn parse_object_creation_list_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    // Typed lists are admitted by the receiving GameLogic owner. This generic
    // pass only needs to consume the nested block; its former raw registry had
    // no readers and made parsing one map mutate process-wide state.
    consume_block_with_nesting(ini)?;
    Ok(())
}

fn parse_key_value_line(line: &str) -> Option<(String, String)> {
    if let Some((key, value)) = line.split_once('=') {
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        return Some((key.to_string(), value.trim().to_string()));
    }

    let mut tokens = line.split_whitespace();
    let key = tokens.next()?;
    let value = tokens.collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        return None;
    }
    Some((key.to_string(), value))
}

fn named_property_is_repeatable(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "weaponbonus" | "scattertarget"
    )
}

/// C++ WeaponTemplate field tables append repeated `WeaponBonus` / `ScatterTarget`.
/// HashMap last-wins would drop Ranger ACR's RATE_OF_FIRE/RANGE lines.
fn insert_repeatable_named_property(
    properties: &mut HashMap<String, String>,
    key: String,
    value: String,
) {
    if !named_property_is_repeatable(&key) {
        properties.insert(key, value);
        return;
    }
    if !properties.contains_key(&key) {
        properties.insert(key, value);
        return;
    }
    for index in 1.. {
        let repeated_key = format!("{}#{}", key, index);
        if !properties.contains_key(&repeated_key) {
            properties.insert(repeated_key, value);
            return;
        }
    }
}

fn weapon_slot_key(key: &str) -> bool {
    matches!(
        key,
        "FireFX"
            | "ProjectileDetonationFX"
            | "FireOCL"
            | "ProjectileDetonationOCL"
            | "ProjectileExhaust"
            | "VeterancyFireFX"
            | "VeterancyProjectileDetonationFX"
            | "VeterancyFireOCL"
            | "VeterancyProjectileDetonationOCL"
            | "VeterancyProjectileExhaust"
    )
}

fn parse_named_property_block(ini: &mut INI) -> INIResult<(String, HashMap<String, String>)> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut properties = HashMap::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }

        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            insert_repeatable_named_property(&mut properties, key, value);
        }
    }

    Ok((name, properties))
}

fn parse_weapon_property_block(ini: &mut INI) -> INIResult<(String, HashMap<String, String>)> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut properties = HashMap::new();
    let mut line: u32 = 0;
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }
        if ini.buffer.trim().is_empty() {
            continue;
        }
        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }
        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            line = line.saturating_add(1);
            if weapon_slot_key(&key) {
                properties.insert(format!("{key}#{line}"), value);
            } else {
                insert_repeatable_named_property(&mut properties, key, value);
            }
        }
    }
    Ok((name, properties))
}

fn parse_unnamed_property_block(ini: &mut INI) -> INIResult<HashMap<String, String>> {
    let mut properties = HashMap::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }

        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            properties.insert(key, value);
        }
    }

    Ok(properties)
}

/// C++ parses FXList blocks through exactly one parser (`Source/Common/INI/
/// INI.cpp:82` -> `Source/GameClient/FXList.cpp:850-858`,
/// `INI::parseFXListDefinition` -> `FXListStore::parseFXListDefinition`: name
/// token, NAMEKEY-keyed slot, `fxl.clear()` + `TheFXListFieldParse` re-parse
/// of the eight nugget kinds). Both Rust block adapters use the shared generals_fx nugget parser; resolves
/// precedence at runtime in [`INI::find_block_parser`]:
/// `EXTRA_BLOCK_PARSERS` win over `BLOCK_PARSE_TABLE`.
///
/// - Client runs: `GameClient::fx_list::init_fx_list_store` registers
///   `parse_fx_list_definition` under `"FXList"` (GameClient
///   `fx_list.rs:829-832`) before loading `Data/INI/{Default/,}FXList.ini`,
///   so the GameClient parser handles every FXList block from then on and
///   fills the canonical Common definitions and a derived client execution cache.
/// - Headless runs (no GameClient init; e.g. Main `ini_crc_boot` loading
///   `Data/INI/FXList.ini`): this table entry is the only parser and feeds
///   the Common `ini_fx_list` store consumed by `thing_template` per-unit FX,
///   `ini_damage_fx`, and Main `host_fx_list_dispatch`. Removing it would
///   turn those loads into hard "Unknown block" errors (non-tolerant
///   dispatch in `INI::parse_file`), so it must stay.
///
/// Keep this loop's grammar equal to the GameClient parser: name token
/// skipping `=` (via `get_next_value_token`), `End`-terminated property
/// blocks, unknown nugget kind -> `INIError::InvalidData`.
fn parse_fx_list_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    let mut fx_list = super::ini_fx_list::FXList::new(AsciiString::from(name.as_str()));

    loop {
        if read_block_line(ini)? {
            break;
        }

        // Client parity: the nugget kind is the FIRST token of the line
        // (C++ `initFromINI` field lookup), not the whole trimmed line.
        let nugget_kind = ini.buffer.trim().split_whitespace().next().unwrap_or("");
        if nugget_kind.is_empty() {
            continue;
        }
        if nugget_kind.eq_ignore_ascii_case("End") {
            break;
        }

        let nugget_kind = nugget_kind.to_string();
        let mut properties = HashMap::new();
        loop {
            if read_block_line(ini)? {
                break;
            }
            if ini.buffer.trim().is_empty() {
                continue;
            }
            if ini.buffer.trim().eq_ignore_ascii_case("End") {
                break;
            }
            let (key, value) = parse_key_value_line(&ini.buffer).ok_or(INIError::InvalidData)?;
            properties.insert(key.to_ascii_uppercase(), value);
        }

        let nugget = super::ini_fx_list::parse_fx_nugget_definition(&nugget_kind, &properties)
            .map_err(|error| {
                eprintln!(
                    "FXList '{}' nugget '{}' failed near line {}: {}",
                    name,
                    nugget_kind,
                    ini.get_line_num(),
                    error
                );
                log::warn!(
                    "FXList '{}' nugget '{}' failed near line {}: {}",
                    name,
                    nugget_kind,
                    ini.get_line_num(),
                    error
                );
                INIError::InvalidData
            })?;
        fx_list.add_nugget(nugget);
    }

    let mut store = super::ini_fx_list::get_fx_list_store_mut();
    store.add_fx_list(fx_list);
    Ok(())
}

/// C++ `LocomotorStore::parseLocomotorTemplateDefinition` into the receiving
/// engine's `TheLocomotorStore`; a parse that fills no engine fails closed.
fn parse_locomotor_block(ini: &mut INI) -> INIResult<()> {
    let Some(common) = ini.receiving_common().cloned() else {
        log::warn!("Locomotor block outside an INI that fills a CommonServices");
        return Err(INIError::InvalidData);
    };
    let mut store = common.ini.locomotor.write();
    parse_locomotor_block_into(ini, &mut store)
}

pub(crate) fn parse_locomotor_block_into(
    ini: &mut INI,
    store: &mut super::ini_locomotor::LocomotorStore,
) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    store
        .apply_definition(&name, &properties)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_rank_block(ini: &mut INI) -> INIResult<()> {
    super::ini_rank::parse_rank_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_credits_block(ini: &mut INI) -> INIResult<()> {
    super::ini_credits::parse_credits_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_eva_event_block(ini: &mut INI) -> INIResult<()> {
    super::ini_eva_event::parse_eva_event_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_particle_system_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    if ini.particle_definitions_admitted {
        return Ok(());
    }
    // C++ INIParticleSys.cpp:24-32 — find-or-create on TheParticleSystemManager.
    let template = super::ini_particle_sys::IniParticleSys::parse_particle_system_block(
        AsciiString::from(name.as_str()),
        properties,
    )
    .map_err(|_| INIError::InvalidData)?;
    super::ini_particle_sys::IniParticleSys::register_template(template)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_special_power_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    crate::common::rts::special_power::get_special_power_store_mut()
        .parse_special_power_definition_with_load_type(
            name.as_str(),
            &properties,
            ini.get_load_type(),
        )
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_terrain_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    if let Some(target) = ini.terrain_types_target.as_mut() {
        return target
            .register_terrain_properties(AsciiString::from(name.as_str()), &properties)
            .map_err(|_| INIError::InvalidData);
    }
    let terrain = super::ini_terrain::IniTerrain::parse_terrain_block(
        AsciiString::from(name.as_str()),
        properties,
    )
    .map_err(|_| INIError::InvalidData)?;
    super::ini_terrain::IniTerrain::register_terrain_type(terrain)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

/// C++ `INI::parseUpgradeDefinition` -> `UpgradeCenter::parseUpgradeDefinition`
/// (Upgrade.cpp:451-473): the one load path for every `Upgrade` block.
fn parse_upgrade_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut center) = ini.owned_upgrade_center_target.take() {
        let result = center.parse_upgrade_definition(ini);
        ini.owned_upgrade_center_target = Some(center);
        return result;
    }
    let center = ini.upgrade_center_target();
    let mut center = center
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    center.parse_upgrade_definition(ini)
}

fn parse_video_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    let video =
        super::ini_video::IniVideo::parse_video_block(AsciiString::from(name.as_str()), properties)
            .map_err(|_| INIError::InvalidData)?;
    super::ini_video::IniVideo::register_video(video).map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_water_set_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    ini.water_definitions
        .get_or_insert_with(Default::default)
        .apply_setting(&name, properties)
        .map_err(|_| INIError::InvalidData)
}

fn parse_water_transparency_block(ini: &mut INI) -> INIResult<()> {
    let properties = parse_unnamed_property_block(ini)?;
    let load_type = ini.get_load_type();
    ini.water_definitions
        .get_or_insert_with(Default::default)
        .apply_transparency(load_type, properties)
        .map_err(|_| INIError::InvalidData)
}

fn parse_weapon_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_weapon_property_block(ini)?;
    super::ini_weapon::IniWeapon::register_definition(
        AsciiString::from(name.as_str()),
        properties,
        ini.get_load_type(),
    )
    .map_err(|error| {
        eprintln!(
            "Weapon '{}' failed near line {}: {}",
            name,
            ini.get_line_num(),
            error
        );
        log::warn!(
            "Weapon '{}' failed near line {}: {}",
            name,
            ini.get_line_num(),
            error
        );
        INIError::InvalidData
    })?;
    Ok(())
}

// GameLOD wrapper functions - convert Result<(), String> to INIResult<()>
fn parse_static_game_lod_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_lod::parse_static_game_lod_definition(ini))
}

fn parse_dynamic_game_lod_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_lod::parse_dynamic_game_lod_definition(ini))
}

fn parse_lod_preset_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_lod::parse_lod_preset(ini))
}

fn parse_bench_profile_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_lod::parse_bench_profile(ini))
}

fn parse_really_low_mhz_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::ini_game_lod::parse_really_low_mhz(ini))
}

const BLOCK_PARSE_TABLE: &[BlockParse] = &[
    BlockParse {
        token: "AIData",
        parse: super::ini_ai_data::parse_ai_data_definition,
    },
    BlockParse {
        token: "Animation",
        parse: super::ini_animation::parse_anim2d_definition,
    },
    BlockParse {
        token: "Armor",
        parse: parse_armor_block,
    },
    BlockParse {
        token: "AudioEvent",
        parse: super::ini_audio_event_info::parse_audio_event_definition,
    },
    BlockParse {
        token: "AudioSettings",
        parse: super::ini_audio_settings::parse_audio_settings_definition,
    },
    BlockParse {
        token: "BeaconButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "BuddyButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "ButtonSet",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "Campaign",
        parse: super::ini_campaign::parse_campaign_definition,
    },
    BlockParse {
        token: "ChallengeGenerals",
        parse: super::ini_challenge_generals::parse_challenge_generals_definition,
    },
    BlockParse {
        token: "CommandButton",
        parse: super::ini_command_button::parse_command_button_definition,
    },
    BlockParse {
        token: "CommandMap",
        parse: super::ini_command_map::parse_meta_map_definition,
    },
    BlockParse {
        token: "CommandSet",
        parse: super::ini_command_set::parse_command_set_definition,
    },
    BlockParse {
        token: "ControlBarResizer",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "ControlBarScheme",
        parse: super::ini_control_bar_scheme::parse_control_bar_scheme_definition,
    },
    BlockParse {
        token: "Crate",
        parse: super::ini_crate::parse_crate_template_definition,
    },
    BlockParse {
        token: "CrateData",
        parse: super::ini_crate::parse_crate_template_definition,
    },
    BlockParse {
        token: "DamageFX",
        parse: parse_damage_fx_block,
    },
    BlockParse {
        token: "DialogEvent",
        parse: super::ini_audio_event_info::parse_dialog_definition,
    },
    BlockParse {
        token: "Credits",
        parse: parse_credits_block,
    },
    BlockParse {
        token: "EvaEvent",
        parse: parse_eva_event_block,
    },
    BlockParse {
        token: "DrawGroupInfo",
        parse: super::ini_draw_group_info::parse_draw_group_number_definition,
    },
    BlockParse {
        token: "GameData",
        parse: parse_game_data_block,
    },
    // Client runs: GameClient `fx_list::init_fx_list_store` registers the
    // winning "FXList" parser via `register_block_parser`, which
    // `find_block_parser` prefers over this entry. This entry stays as the
    // headless fallback feeding the Common `ini_fx_list` store — see
    // `parse_fx_list_block` for the full precedence analysis.
    BlockParse {
        token: "FXList",
        parse: parse_fx_list_block,
    },
    BlockParse {
        token: "HeaderTemplate",
        parse: super::ini_header_template::parse_header_template_definition,
    },
    BlockParse {
        token: "InGameUI",
        parse: super::ini_in_game_ui::parse_in_game_ui_definition,
    },
    BlockParse {
        token: "Locomotor",
        parse: parse_locomotor_block,
    },
    BlockParse {
        token: "Language",
        parse: super::ini_language::parse_language_definition,
    },
    BlockParse {
        token: "MapCache",
        parse: parse_map_cache_block,
    },
    BlockParse {
        token: "MapData",
        parse: parse_map_data_block,
    },
    BlockParse {
        token: "MappedImage",
        parse: parse_mapped_image_block,
    },
    BlockParse {
        token: "MiscAudio",
        parse: super::ini_misc_audio::parse_misc_audio,
    },
    BlockParse {
        token: "Mouse",
        parse: super::ini_mouse::parse_mouse_definition,
    },
    BlockParse {
        token: "MouseCursor",
        parse: super::ini_mouse::parse_mouse_cursor_definition,
    },
    BlockParse {
        token: "MultiplayerColor",
        parse: super::ini_multiplayer::parse_multiplayer_color_definition,
    },
    BlockParse {
        token: "MultiplayerSettings",
        parse: super::ini_multiplayer::parse_multiplayer_settings_definition,
    },
    BlockParse {
        token: "MultiplayerStartingMoneyChoice",
        parse: super::ini_multiplayer::parse_multiplayer_starting_money_choice_definition,
    },
    BlockParse {
        token: "OnlineChatColors",
        parse: super::ini_online_chat_colors::parse_online_chat_color_definition,
    },
    BlockParse {
        token: "PlayerTemplate",
        parse: super::ini_player_template::parse_player_template_definition,
    },
    BlockParse {
        token: "ParticleSystem",
        parse: parse_particle_system_block,
    },
    BlockParse {
        token: "MusicTrack",
        parse: super::ini_audio_event_info::parse_music_track_definition,
    },
    BlockParse {
        token: "Object",
        parse: parse_object_block,
    },
    BlockParse {
        token: "ObjectReskin",
        parse: parse_object_reskin_block,
    },
    BlockParse {
        token: "ObjectCreationList",
        parse: parse_object_creation_list_block,
    },
    BlockParse {
        token: "OptionsButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "WebpageURL",
        parse: parse_webpage_url_block,
    },
    BlockParse {
        token: "Road",
        parse: parse_road_block,
    },
    BlockParse {
        token: "Rank",
        parse: parse_rank_block,
    },
    BlockParse {
        token: "SpecialPower",
        parse: parse_special_power_block,
    },
    BlockParse {
        token: "Terrain",
        parse: parse_terrain_block,
    },
    BlockParse {
        token: "Bridge",
        parse: parse_bridge_block,
    },
    BlockParse {
        token: "Upgrade",
        parse: parse_upgrade_block,
    },
    BlockParse {
        token: "Video",
        parse: parse_video_block,
    },
    BlockParse {
        token: "WaterSet",
        parse: parse_water_set_block,
    },
    BlockParse {
        token: "WaterTransparency",
        parse: parse_water_transparency_block,
    },
    BlockParse {
        token: "Weapon",
        parse: parse_weapon_block,
    },
    BlockParse {
        token: "WindowTransition",
        parse: super::ini_window_transition::parse_window_transition_block,
    },
    BlockParse {
        token: "Science",
        parse: parse_science_block,
    },
    BlockParse {
        token: "Weather",
        parse: super::ini_weather::parse_weather_definition,
    },
    // GameLOD block parsers
    BlockParse {
        token: "StaticGameLOD",
        parse: parse_static_game_lod_block,
    },
    BlockParse {
        token: "DynamicGameLOD",
        parse: parse_dynamic_game_lod_block,
    },
    BlockParse {
        token: "LODPreset",
        parse: parse_lod_preset_block,
    },
    BlockParse {
        token: "BenchProfile",
        parse: parse_bench_profile_block,
    },
    BlockParse {
        token: "ReallyLowMHz",
        parse: parse_really_low_mhz_block,
    },
    // Script parsers
    BlockParse {
        token: "ScriptAction",
        parse: super::ini_script::parse_script_action_definition,
    },
    BlockParse {
        token: "ScriptCondition",
        parse: super::ini_script::parse_script_condition_definition,
    },
];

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
    /// Skip an unrelated top-level definition while parsing a mixed source
    /// into one explicit content owner.
    pub fn skip_current_definition(&mut self) -> INIResult<()> {
        let is_object = self.get_line_tokens().first().is_some_and(|kind| {
            ["Object", "ObjectReskin", "ChildObject"]
                .iter()
                .any(|candidate| kind.eq_ignore_ascii_case(candidate))
        });
        if is_object {
            let _ = crate::common::thing::thing_factory::consume_ini_properties(self);
            Ok(())
        } else {
            consume_block_with_nesting(self).map(|_| ())
        }
    }
    /// Create a new INI reader
    /// Resolve an authored name in this receiving parse's namespace.
    /// Standalone INI entry points preserve their existing compatibility registry.
    pub fn name_to_key(&mut self, name: &str) -> crate::common::name_key_generator::NameKeyType {
        match self.name_key_namespace.as_mut() {
            Some(keys) => keys.name_to_key(name),
            None => crate::common::name_key_generator::NameKeyGenerator::name_to_key(name),
        }
    }

    /// Immutable facts supplied by this exact receiving catalog. Some(empty)
    /// remains authoritative; None selects only the standalone compatibility path.
    pub fn receiving_science_names(
        &self,
    ) -> Option<&crate::common::rts::science::ScienceNameFacts> {
        self.receiving_science_names.as_deref()
    }

    /// Supply the immutable science catalog belonging to this parse owner.
    /// An INI parse that fills `common`'s stores.
    pub fn for_common(common: Arc<crate::common::common_services::CommonServices>) -> Self {
        let mut ini = Self::new();
        ini.receiving_common = Some(common);
        ini
    }

    pub fn set_receiving_common(
        &mut self,
        common: Option<Arc<crate::common::common_services::CommonServices>>,
    ) {
        self.receiving_common = common;
    }

    /// The CommonServices this parse fills, if any.
    pub fn receiving_common(&self) -> Option<&Arc<crate::common::common_services::CommonServices>> {
        self.receiving_common.as_ref()
    }

    pub fn set_receiving_science_names(
        &mut self,
        sciences: Arc<crate::common::rts::science::ScienceNameFacts>,
    ) {
        self.receiving_science_names = Some(sciences);
    }

    pub(crate) fn with_receiving_science_names<T>(
        &mut self,
        sciences: Arc<crate::common::rts::science::ScienceNameFacts>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.receiving_science_names.replace(sciences);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self)));
        self.receiving_science_names = previous;
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    pub(crate) fn with_name_key_namespace<T>(
        &mut self,
        keys: crate::common::name_key_generator::NameKeyNamespace,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (crate::common::name_key_generator::NameKeyNamespace, T) {
        let previous = self.name_key_namespace.replace(keys);
        let result = run(self);
        let keys = self
            .name_key_namespace
            .take()
            .expect("parse retains its owned name namespace");
        self.name_key_namespace = previous;
        (keys, result)
    }

    /// The receiving content producer has already validated and committed these
    /// Object blocks. Consume their grammar without re-parsing ModuleData or
    /// publishing a compatibility factory/override registry.
    /// The driving map decoder retained these definitions for its receiving
    /// particle owner. Still parse the block, but never publish a peer overlay.
    pub fn set_particle_definitions_admitted(&mut self) {
        self.particle_definitions_admitted = true;
    }

    pub fn set_object_definitions_admitted(&mut self) {
        self.object_definitions_admitted = true;
    }

    pub fn set_action_definitions_admitted(&mut self) {
        self.action_definitions_admitted = true;
    }

    pub fn set_science_definitions_admitted(&mut self) {
        self.science_definitions_admitted = true;
    }

    /// The receiving world has applied its map and solo locomotor overrides.
    pub fn set_locomotor_definitions_admitted(&mut self) {
        self.locomotor_definitions_admitted = true;
    }

    pub fn set_player_templates_admitted(&mut self) {
        self.player_templates_admitted = true;
    }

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

    /// Bind AIData parsing in this INI operation to an explicit engine store.
    /// This does not publish or mutate Common's active-store selector.
    pub fn set_ai_data_store_target(
        &mut self,
        store: Arc<RwLock<super::ini_ai_data::AIDataStore>>,
    ) {
        self.ai_data_store_target = Some(store);
    }

    pub(super) fn ai_data_store_target(
        &self,
    ) -> Option<Arc<RwLock<super::ini_ai_data::AIDataStore>>> {
        self.ai_data_store_target.as_ref().map(Arc::clone)
    }

    /// Transfer an AIData draft into this parser for one ordered operation.
    pub fn set_owned_ai_data_store_target(&mut self, store: super::ini_ai_data::AIDataStore) {
        self.owned_ai_data_store_target = Some(store);
    }

    pub fn take_owned_ai_data_store_target(&mut self) -> Option<super::ini_ai_data::AIDataStore> {
        self.owned_ai_data_store_target.take()
    }

    /// Keep ChallengeMode parsing state on this individual INI operation.
    pub(crate) fn set_challenge_generals_target(
        &mut self,
        target: super::ini_challenge_generals::ChallengeGenerals,
    ) {
        self.challenge_generals_target = Some(target);
    }

    pub(crate) fn take_challenge_generals_target(
        &mut self,
    ) -> Option<super::ini_challenge_generals::ChallengeGenerals> {
        self.challenge_generals_target.take()
    }

    pub fn set_armor_definitions_target(&mut self, target: armor_definitions::ArmorDefinitions) {
        self.armor_definitions_target = Some(target);
    }
    pub fn take_armor_definitions_target(&mut self) -> Option<armor_definitions::ArmorDefinitions> {
        self.armor_definitions_target.take()
    }

    /// Bind Terrain blocks to an owned definition draft for this parser only.
    /// No mutable registry or borrowed owner is published or retained externally.
    pub fn set_terrain_types_target(&mut self, target: super::ini_terrain::TerrainTypes) {
        self.terrain_types_target = Some(target);
    }
    pub fn take_terrain_types_target(&mut self) -> Option<super::ini_terrain::TerrainTypes> {
        self.terrain_types_target.take()
    }

    /// Bind Road and Bridge blocks to this operation's receiving draft.
    pub fn set_terrain_roads_target(&mut self, target: super::ini_road::TerrainRoadCollection) {
        self.terrain_roads_target = Some(target);
    }
    pub fn take_terrain_roads_target(&mut self) -> Option<super::ini_road::TerrainRoadCollection> {
        self.terrain_roads_target.take()
    }

    /// Transfer one receiving definition draft through this parse operation.
    /// The allocator and authored override order stay on this single value.
    pub fn set_owned_upgrade_center_target(
        &mut self,
        center: crate::common::system::upgrade::UpgradeCenter,
    ) {
        self.owned_upgrade_center_target = Some(center);
    }
    pub fn take_owned_upgrade_center_target(
        &mut self,
    ) -> Option<crate::common::system::upgrade::UpgradeCenter> {
        self.owned_upgrade_center_target.take()
    }

    /// Bind or transfer the definitions parsed by this individual INI owner.
    pub fn set_water_definitions(&mut self, definitions: super::ini_water::WaterDefinitions) {
        self.water_definitions = Some(definitions);
    }
    pub fn water_definitions(&self) -> Option<&super::ini_water::WaterDefinitions> {
        self.water_definitions.as_ref()
    }
    pub fn take_water_definitions(&mut self) -> Option<super::ini_water::WaterDefinitions> {
        self.water_definitions.take()
    }

    /// Bind `Upgrade` block parsing in this INI operation to an explicit
    /// UpgradeCenter (e.g. the engine-lifetime center at engine boot). This
    /// does not publish or mutate Common's active-center selector.
    pub fn set_upgrade_center_target(
        &mut self,
        center: Arc<RwLock<crate::common::system::upgrade::UpgradeCenter>>,
    ) {
        self.upgrade_center_target = Some(center);
    }

    /// The UpgradeCenter `Upgrade` blocks parse into: the explicit target,
    /// else the active center (C++ `TheUpgradeCenter`).
    pub fn upgrade_center_target(
        &self,
    ) -> Arc<RwLock<crate::common::system::upgrade::UpgradeCenter>> {
        self.upgrade_center_target
            .as_ref()
            .map(Arc::clone)
            .unwrap_or_else(crate::common::system::upgrade::get_upgrade_center)
    }

    /// Opt this INI instance into corrupt-block skipping (see the field doc).
    pub fn set_tolerant_blocks(&mut self, tolerant: bool) {
        self.tolerant_blocks = tolerant;
    }

    /// Attach the driving load's accumulator, including any previous sources.
    pub fn set_line_crc(&mut self, crc: WordCrc) {
        self.line_crc = Some(crc);
    }

    /// Detach the accumulator to finish or resume it on another parser.
    pub fn take_line_crc(&mut self) -> Option<WordCrc> {
        self.line_crc.take()
    }

    /// Snapshot the attached accumulator without consuming or detaching it.
    ///
    /// Boot-time INI identity diagnostics need the running digest between
    /// sources while the same accumulator continues through later sources.
    pub fn line_crc_digest(&self) -> Option<u32> {
        self.line_crc.as_ref().map(WordCrc::digest)
    }

    /// Byte length of the currently prepared source, when it is knowable.
    ///
    /// This is a diagnostic snapshot only. It performs no source read or
    /// normalization; byte-input length is exact, while file-input length is
    /// queried from filesystem metadata. The method returns `None` outside a
    /// prepared `with_*_source` operation or if file metadata is unavailable.
    pub fn prepared_source_byte_len(&self) -> Option<usize> {
        match self.file.as_ref()? {
            IniInput::File(reader) => reader
                .get_ref()
                .metadata()
                .ok()
                .and_then(|metadata| usize::try_from(metadata.len()).ok()),
            IniInput::Bytes(reader) => Some(reader.get_ref().len()),
        }
    }

    /// Move completed script-label blocks to the driving engine, in source order.
    /// Completed blocks remain available even if a later block fails to parse.
    pub fn take_script_template_definitions(
        &mut self,
    ) -> Vec<super::ini_script::ScriptTemplateDefinition> {
        std::mem::take(&mut self.script_template_definitions)
    }

    pub(super) fn push_script_template_definition(
        &mut self,
        definition: super::ini_script::ScriptTemplateDefinition,
    ) {
        self.script_template_definitions.push(definition);
    }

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

    /// Parse selected text through an input owned by this INI operation.
    /// External loose-file and archive policy does not apply to these bytes.
    pub(crate) fn receiving_command_names(&self) -> Option<&std::collections::HashSet<String>> {
        self.receiving_command_names.as_deref()
    }
    pub(crate) fn with_receiving_command_names<T>(
        &mut self,
        names: Arc<std::collections::HashSet<String>>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.receiving_command_names.replace(names);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.receiving_command_names = previous;
        match result {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
    /// Same strict named-field reader, without publishing a process definition.
    pub fn read_receiving_named_properties(
        &mut self,
    ) -> INIResult<(String, HashMap<String, String>)> {
        parse_named_property_block(self)
    }

    pub fn receiving_special_power_definitions(
        &self,
    ) -> Option<&crate::common::rts::special_power::SpecialPowerStore> {
        self.receiving_special_powers.as_deref()
    }
    pub(crate) fn with_receiving_special_power_definitions<T>(
        &mut self,
        powers: Option<Arc<crate::common::rts::special_power::SpecialPowerStore>>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.receiving_special_powers, powers);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.receiving_special_powers = previous;
        match result {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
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
        settings: &mut super::ini_multiplayer::MultiplayerSettings,
    ) -> INIResult<()> {
        while !self.end_of_file {
            self.read_line()?;
            let Some(token) = self.get_first_token() else {
                continue;
            };
            if token.eq_ignore_ascii_case("MultiplayerSettings") {
                super::ini_multiplayer::parse_multiplayer_settings_definition_into(self, settings)?;
            } else if token.eq_ignore_ascii_case("MultiplayerColor") {
                super::ini_multiplayer::parse_multiplayer_color_definition_into(self, settings)?;
            } else if token.eq_ignore_ascii_case("MultiplayerStartingMoneyChoice") {
                super::ini_multiplayer::parse_multiplayer_starting_money_choice_definition_into(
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
        target: &mut super::ini_water::WaterDefinitions,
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
        store: &mut Option<super::ini_weather::WeatherSetting>,
        updates: &mut Vec<super::ini_weather::WeatherSetting>,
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
        sink: &mut dyn FnMut(String, super::ini_map_cache::MapMetaData),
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
        sink: &mut dyn FnMut(String, super::ini_map_cache::MapMetaData),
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
        sink: &mut dyn FnMut(String, super::ini_map_cache::MapMetaData),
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
        sink: &mut dyn FnMut(String, super::ini_map_cache::MapMetaData),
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
        self.parse_file_with_owned_definitions(None, None, None, None, Some(manager), None, None, None)
    }

    /// Parse AudioSettings into this instance with its own user preferences.
    /// Other blocks are skipped rather than dispatched through legacy globals.
    pub fn parse_current_file_into_audio_settings(
        &mut self,
        settings: &mut super::ini_audio_settings::AudioSettings,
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
        audio: &mut super::ini_misc_audio::MiscAudio,
    ) -> INIResult<()> {
        self.parse_file_with_owned_definitions(None, None, None, None, None, None, Some(audio), None)
    }

    fn parse_file_with_owned_definitions(
        &mut self,
        mut player_templates: Option<&mut PlayerTemplateStore>,
        mut weather: Option<&mut Option<super::ini_weather::WeatherSetting>>,
        mut weather_updates: Option<&mut Vec<super::ini_weather::WeatherSetting>>,
        mut map_cache_sink: Option<&mut dyn FnMut(String, super::ini_map_cache::MapMetaData)>,
        mut audio_manager: Option<&mut crate::common::audio::game_audio::AudioManager>,
        mut audio_settings: Option<(
            &mut super::ini_audio_settings::AudioSettings,
            &crate::common::user_preferences::UserPreferences,
        )>,
        mut misc_audio: Option<&mut super::ini_misc_audio::MiscAudio>,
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
                    super::ini_misc_audio::parse_misc_audio_into(self, audio)?;
                } else {
                    consume_block_with_nesting(self)?;
                }
                continue;
            }
            if let Some((settings, prefs)) = audio_settings.as_mut() {
                if first_token.eq_ignore_ascii_case("AudioSettings") {
                    super::ini_audio_settings::parse_audio_settings_definition_into(
                        self, settings, prefs,
                    )?;
                } else {
                    consume_block_with_nesting(self)?;
                }
                continue;
            }
            if let Some(manager) = audio_manager.as_deref_mut() {
                use super::ini_audio_event_info::{AudioType, parse_named_audio_definition_into};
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
                    super::ini_player_template::parse_player_template_definition_into(self, store)
                } else if first_token.eq_ignore_ascii_case("Weather")
                    && let Some(store) = weather.as_deref_mut()
                {
                    let result = super::ini_weather::parse_weather_definition_into(self, store);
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
                        super::ini_map_cache::parse_map_cache_definition_with_sink_and_lookup(
                            self,
                            sink,
                            text_lookup,
                        )
                        .map_err(|_| INIError::InvalidData)
                    } else {
                        super::ini_map_cache::parse_map_cache_definition_with_sink(self, sink)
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

    /// Parse basic data types
    pub fn parse_unsigned_byte(token: &str) -> INIResult<u8> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < 0 || value > 255 {
            return Err(INIError::InvalidData);
        }
        Ok(value as u8)
    }

    pub fn parse_short(token: &str) -> INIResult<i16> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < -32768 || value > 32767 {
            return Err(INIError::InvalidData);
        }
        Ok(value as i16)
    }

    pub fn parse_unsigned_short(token: &str) -> INIResult<u16> {
        let value: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
        if value < 0 || value > 65535 {
            return Err(INIError::InvalidData);
        }
        Ok(value as u16)
    }

    pub fn parse_int(token: &str) -> INIResult<i32> {
        // C++ INI::scanInt uses sscanf("%d"): leading whitespace, optional sign,
        // decimal prefix, stopping at trailing non-digit characters.
        let bytes = token.as_bytes();
        let mut at = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let digits_start = at;
        let mut value = 0i64;
        while let Some(byte @ b'0'..=b'9') = bytes.get(at).copied() {
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(i64::from(byte - b'0')))
                .ok_or(INIError::InvalidData)?;
            at += 1;
        }
        if at == digits_start {
            return Err(INIError::InvalidData);
        }
        let signed = if negative { -value } else { value };
        i32::try_from(signed).map_err(|_| INIError::InvalidData)
    }

    pub fn parse_unsigned_int(token: &str) -> INIResult<u32> {
        // C++ INI::scanUnsignedInt uses sscanf("%u"): decimal conversion,
        // optional sign, and successful numeric prefixes are accepted. Keep
        // overflow/no-conversion failures explicit instead of defaulting.
        let bytes = token.as_bytes();
        let mut at = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let digits_start = at;
        let mut value = 0u32;
        while let Some(byte @ b'0'..=b'9') = bytes.get(at).copied() {
            value = value
                .checked_mul(10)
                .and_then(|value| value.checked_add(u32::from(byte - b'0')))
                .ok_or(INIError::InvalidData)?;
            at += 1;
        }
        if at == digits_start {
            return Err(INIError::InvalidData);
        }
        Ok(if negative {
            value.wrapping_neg()
        } else {
            value
        })
    }

    pub fn parse_real(token: &str) -> INIResult<f32> {
        // C++ INI::scanReal uses sscanf("%f"): leading whitespace, optional sign,
        // decimal significand with optional exponent (or IEEE inf/nan prefix),
        // stopping at trailing junk.
        let bytes = token.as_bytes();
        let start = bytes
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        let mut at = start;
        let negative = match bytes.get(at) {
            Some(b'+') => {
                at += 1;
                false
            }
            Some(b'-') => {
                at += 1;
                true
            }
            _ => false,
        };
        let rest = &token[at..];
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("nan") {
            return Ok(if negative { -f32::NAN } else { f32::NAN });
        }
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("inf") {
            return Ok(if negative {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
        let int_start = at;
        while matches!(bytes.get(at), Some(b'0'..=b'9')) {
            at += 1;
        }
        let has_int_digits = at > int_start;
        let mut has_frac_digits = false;
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            let frac_start = at;
            while matches!(bytes.get(at), Some(b'0'..=b'9')) {
                at += 1;
            }
            has_frac_digits = at > frac_start;
        }
        if !has_int_digits && !has_frac_digits {
            return Err(INIError::InvalidData);
        }
        let mut end = at;
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            let mut exp_at = at + 1;
            if matches!(bytes.get(exp_at), Some(b'+' | b'-')) {
                exp_at += 1;
            }
            let exp_digits_start = exp_at;
            while matches!(bytes.get(exp_at), Some(b'0'..=b'9')) {
                exp_at += 1;
            }
            if exp_at > exp_digits_start {
                end = exp_at;
            }
        }
        token[start..end].parse().map_err(|_| INIError::InvalidData)
    }

    pub fn parse_bool(token: &str) -> INIResult<bool> {
        // C++ INI::scanBool (INI.cpp:610-624): only Yes/No (case-insensitive).
        if token.eq_ignore_ascii_case("yes") {
            Ok(true)
        } else if token.eq_ignore_ascii_case("no") {
            Ok(false)
        } else {
            Err(INIError::InvalidData)
        }
    }

    pub fn parse_ascii_string(token: &str) -> INIResult<String> {
        // C++ removes the opening quote even when no closing quote follows.
        let value = token
            .strip_prefix('"')
            .map_or(token, |quoted| quoted.strip_suffix('"').unwrap_or(quoted));
        Ok(value.to_owned())
    }

    pub fn parse_percent_to_real(token: &str) -> INIResult<f32> {
        let value: f32 = token
            .trim_end_matches('%')
            .parse()
            .map_err(|_| INIError::InvalidData)?;
        Ok(value / 100.0)
    }

    /// Parse angle in degrees and convert to radians
    pub fn parse_angle_real(token: &str) -> INIResult<f32> {
        let degrees: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        // C++ rounds RADS_PER_DEGREE before multiplying the authored angle.
        const RADS_PER_DEGREE: f32 = std::f32::consts::PI / 180.0;
        Ok(degrees * RADS_PER_DEGREE)
    }

    /// Parse angular velocity in degrees per second and convert to radians per frame
    pub fn parse_angular_velocity_real(token: &str) -> INIResult<f32> {
        let degrees_per_sec: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        Ok(
            game_common::convert_angular_velocity_in_degrees_per_sec_to_rads_per_frame(
                degrees_per_sec,
            ),
        )
    }

    /// Parse velocity in distance/second and convert to distance/frame.
    pub fn parse_velocity_real(token: &str) -> INIResult<f32> {
        let units_per_sec: f32 = token.parse().map_err(|_| INIError::InvalidData)?;
        Ok(Self::convert_velocity_secs_to_frames(units_per_sec))
    }

    // C++ getNextSubToken consumes names in a fixed order and leaves later
    // tokens to the caller. A name and its value may be split across tokens.
    fn ordered_subtokens<'a, const N: usize>(
        tokens: &[&'a str],
        names: [&str; N],
    ) -> INIResult<[&'a str; N]> {
        let mut tokens = tokens.iter().copied();
        let mut values = [""; N];
        for (expected, result) in names.into_iter().zip(&mut values) {
            let token = tokens.next().ok_or(INIError::InvalidData)?;
            let (key, value) = if let Some((left, right)) = token.split_once(':') {
                if right.is_empty() {
                    (left, tokens.next().ok_or(INIError::InvalidData)?)
                } else {
                    (left, right)
                }
            } else {
                (token, tokens.next().ok_or(INIError::InvalidData)?)
            };

            if !key.eq_ignore_ascii_case(expected) {
                return Err(INIError::InvalidData);
            }
            *result = value;
        }
        Ok(values)
    }

    /// Parse a color in R:100 G:114 B:245 format
    pub fn parse_rgb_color(tokens: &[&str]) -> INIResult<(f32, f32, f32)> {
        let values = Self::ordered_subtokens(tokens, ["R", "G", "B"])?;
        let mut colors = [0.0; 3];
        for (value, color) in values.into_iter().zip(&mut colors) {
            let value: i32 = value.parse().map_err(|_| INIError::InvalidData)?;
            if !(0..=255).contains(&value) {
                return Err(INIError::InvalidData);
            }
            *color = value as f32 / 255.0;
        }
        Ok((colors[0], colors[1], colors[2]))
    }

    /// Parse a 3D coordinate in X:400 Y:-214.3 Z:8.6 format
    pub fn parse_coord_3d(tokens: &[&str]) -> INIResult<(f32, f32, f32)> {
        let [x, y, z] = Self::ordered_subtokens(tokens, ["X", "Y", "Z"])?;
        Ok((
            Self::parse_real(x)?,
            Self::parse_real(y)?,
            Self::parse_real(z)?,
        ))
    }

    /// Parse a 2D coordinate in X:400 Y:-214.3 format
    pub fn parse_coord_2d(tokens: &[&str]) -> INIResult<(f32, f32)> {
        let [x, y] = Self::ordered_subtokens(tokens, ["X", "Y"])?;
        Ok((Self::parse_real(x)?, Self::parse_real(y)?))
    }

    /// Parse index list - find token in name list and return index
    pub fn parse_index_list(token: &str, name_list: &[&str]) -> INIResult<usize> {
        name_list
            .iter()
            .position(|&name| name.eq_ignore_ascii_case(token))
            .ok_or(INIError::InvalidData)
    }

    /// Parse lookup list - find token in lookup list and return associated value
    pub fn parse_lookup_list(token: &str, lookup_list: &[LookupListRec]) -> INIResult<i32> {
        lookup_list
            .iter()
            .find(|rec| rec.name.eq_ignore_ascii_case(token))
            .map(|rec| rec.value)
            .ok_or(INIError::InvalidData)
    }

    /// Parse bit string with support for flags
    pub fn parse_bit_string_32(tokens: &[&str], flag_list: &[&str]) -> INIResult<u32> {
        let mut bits = 0u32;
        let mut found_normal = false;
        let mut found_add_or_sub = false;

        for token in tokens {
            if token.eq_ignore_ascii_case("NONE") {
                if found_normal || found_add_or_sub {
                    return Err(INIError::InvalidData);
                }
                bits = 0;
                break;
            }

            if token.starts_with('+') {
                if found_normal {
                    return Err(INIError::InvalidData);
                }
                let bit_index = Self::parse_index_list(&token[1..], flag_list)?;
                bits |= 1 << bit_index;
                found_add_or_sub = true;
            } else if token.starts_with('-') {
                if found_normal {
                    return Err(INIError::InvalidData);
                }
                let bit_index = Self::parse_index_list(&token[1..], flag_list)?;
                bits &= !(1 << bit_index);
                found_add_or_sub = true;
            } else {
                if found_add_or_sub {
                    return Err(INIError::InvalidData);
                }

                if !found_normal {
                    bits = 0;
                }

                let bit_index = Self::parse_index_list(token, flag_list)?;
                bits |= 1 << bit_index;
                found_normal = true;
            }
        }

        Ok(bits)
    }

    /// Convert duration from milliseconds to frames.
    /// C++ GameCommon.h:51 `ConvertDurationFromMsecsToFrames`:
    /// `msec * LOGICFRAMES_PER_MSEC_REAL` with
    /// `LOGICFRAMES_PER_MSEC_REAL = 30.0f / 1000.0f` — a multiply, not a
    /// divide. In f32, `1000 / (1000 / 30)` = 1000 / 33.333332 rounds to
    /// 30.000001 whose ceil is 31; the C++ product `1000 * 0.03f` is
    /// 29.999999 whose ceil is 30 (retail `TimeBetweenDrawableSounds =
    /// 1000` ⇒ 30 frames, exactly 1 s at 30 Hz).
    pub fn convert_duration_msecs_to_frames(msecs: f32) -> f32 {
        msecs * (30.0 / 1000.0)
    }

    /// Convert velocity from units per second to units per frame (assuming 30 FPS)
    pub fn convert_velocity_secs_to_frames(velocity: f32) -> f32 {
        game_common::convert_velocity_in_secs_to_frames(velocity)
    }

    /// Convert acceleration from units per second squared to units per frame squared (assuming 30 FPS)
    pub fn convert_acceleration_secs_to_frames(acceleration: f32) -> f32 {
        game_common::convert_acceleration_in_secs_to_frames(acceleration)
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

    // Instance methods for parsing from current token stream

    /// Get next token from the current line, advancing the internal position.
    ///
    /// C++ Reference: `INI::getNextToken()` (INI.cpp line 1535-1542)
    /// Uses `strtok(NULL, seps)` which is stateful — each call advances past
    /// the previously returned token. This Rust implementation mirrors that
    /// behavior by tracking `buffer_token_offset`.
    ///
    /// Returns `Err(INIError::InvalidData)` if no more tokens are available,
    /// matching the C++ throw behavior.
    pub fn get_next_token(&mut self) -> INIResult<String> {
        self.get_next_token_with_seps(self.seps)
            .ok_or(INIError::InvalidData)
    }

    /// Get next token or None if no more tokens available.
    /// C++ Reference: `INI::getNextTokenOrNull()` (INI.cpp line 1545-1550)
    pub fn get_next_token_or_null(&mut self) -> Option<String> {
        self.get_next_token_with_seps(self.seps)
    }

    /// Internal: advance through buffer from `buffer_token_offset` using the
    /// given separator set, returning the next token and updating position.
    fn get_next_token_with_seps(&mut self, seps: &str) -> Option<String> {
        let bytes = self.buffer.as_bytes();
        let len = bytes.len();
        let mut pos = self.buffer_token_offset;

        // Skip leading separators (strtok behavior)
        while pos < len && seps.contains(bytes[pos] as char) {
            pos += 1;
        }

        if pos >= len {
            self.buffer_token_offset = len;
            return None;
        }

        // Find end of token
        let start = pos;
        while pos < len && !seps.contains(bytes[pos] as char) {
            pos += 1;
        }

        self.buffer_token_offset = pos;
        Some(self.buffer[start..pos].to_string())
    }

    /// Return all tokens in the current line.
    pub fn get_line_tokens(&self) -> Vec<&str> {
        self.buffer.split_whitespace().collect()
    }

    /// Get the current token from the buffer.
    ///
    /// C++ Reference: `INI::getCurrentToken()` — returns the first token of the
    /// current line, typically the block/section name after a block header.
    pub fn get_current_token(&self) -> Option<String> {
        self.buffer.split_whitespace().next().map(|s| s.to_string())
    }

    /// Read the next line and return the field name (first token).
    ///
    /// Used by field-based INI parsers that iterate over `Field = Value` lines
    /// inside a block. Returns `None` on EOF or when an `End` token is reached.
    ///
    /// C++ Reference: the common pattern in C++ particle system and similar
    /// parsers that loop over fields within a named block.
    pub fn get_next_field(&mut self) -> Option<String> {
        loop {
            if self.end_of_file {
                return None;
            }
            // Read the next line
            if self.read_line().is_err() {
                return None;
            }
            if self.end_of_file {
                return None;
            }
            let trimmed = self.buffer.trim();
            // Skip empty lines and comments
            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with("//") {
                continue;
            }
            // Check for End block token
            let first = trimmed.split_whitespace().next().unwrap_or("");
            if first.eq_ignore_ascii_case("end") {
                return None;
            }
            return Some(first.to_string());
        }
    }

    /// Get the value portion of the current `Field = Value` line.
    ///
    /// After `get_next_field()` positions the cursor on a line like
    /// `Shader = ADDITIVE`, this returns everything after the `=` sign,
    /// trimmed. The `_field_name` parameter is accepted for API parity
    /// with C++ but the value is extracted from the current buffer line.
    ///
    /// C++ Reference: `INI::getFieldValue()` in field-parse table usage.
    pub fn get_field_value(&mut self, _field_name: &str) -> INIResult<String> {
        // Find '=' and return everything after it, trimmed
        if let Some(eq_pos) = self.buffer.find('=') {
            let value = self.buffer[eq_pos + 1..].trim();
            if value.is_empty() {
                Err(INIError::InvalidValue)
            } else {
                Ok(value.to_string())
            }
        } else {
            // Some INI fields use space-separated tokens without '='
            // Fall back to second token
            let mut tokens = self.buffer.split_whitespace();
            tokens.next(); // skip field name
            tokens
                .next()
                .map(|s| s.to_string())
                .ok_or(INIError::InvalidValue)
        }
    }

    /// Check whether the INI stream has reached end-of-file.
    pub fn is_end_of_file(&self) -> bool {
        self.end_of_file
    }

    /// Get a reference to the current line buffer (already trimmed, comments removed).
    pub fn get_buffer(&self) -> &str {
        &self.buffer
    }

    /// Parse coordinate from tokens in the line
    pub fn parse_coord3d(&mut self) -> INIResult<(f32, f32, f32)> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        Self::parse_coord_3d(&tokens)
    }

    /// Parse boolean from next token
    pub fn parse_next_bool(&mut self) -> INIResult<bool> {
        let token = self.get_next_token()?;
        Self::parse_bool(&token)
    }

    /// Parse integer from next token
    pub fn parse_next_int(&mut self) -> INIResult<i32> {
        let token = self.get_next_token()?;
        Self::parse_int(&token)
    }

    /// Parse unsigned integer from next token
    pub fn parse_next_unsigned_int(&mut self) -> INIResult<u32> {
        let token = self.get_next_token()?;
        Self::parse_unsigned_int(&token)
    }

    /// Parse ASCII string from next token
    pub fn parse_next_ascii_string(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;
        Self::parse_ascii_string(&token)
    }

    /// Parse 2D region from tokens
    pub fn parse_region2d(&mut self) -> INIResult<(f32, f32, f32, f32)> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        if tokens.len() < 8 {
            return Err(INIError::InvalidData);
        }

        let mut left = 0.0;
        let mut top = 0.0;
        let mut right = 0.0;
        let mut bottom = 0.0;

        for i in (0..tokens.len()).step_by(2) {
            if i + 1 >= tokens.len() {
                break;
            }

            let component = tokens[i];
            let value_str = tokens[i + 1];
            let value: f32 = value_str.parse().map_err(|_| INIError::InvalidData)?;

            match component.to_uppercase().as_str() {
                "LEFT:" => left = value,
                "TOP:" => top = value,
                "RIGHT:" => right = value,
                "BOTTOM:" => bottom = value,
                _ => continue,
            }
        }

        Ok((left, top, right, bottom))
    }

    /// Parse flags from tokens with flag list
    pub fn parse_flags_with_list(&mut self, flag_list: &[&str]) -> INIResult<u32> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        Self::parse_bit_string_32(&tokens, flag_list)
    }

    /// Parse flags as integer value (for compatibility)
    pub fn parse_flags(&mut self) -> INIResult<u32> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        // Return parsed integer or 0 for empty
        if tokens.is_empty() {
            Ok(0)
        } else {
            tokens[0].parse().map_err(|_| INIError::InvalidData)
        }
    }

    /// Parse audio event token from the current line.
    pub fn parse_audio_event_rts(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;
        Self::parse_ascii_string(&token)
    }

    /// Parse percent value to real number  
    pub fn parse_next_percent_to_real(&mut self) -> INIResult<f32> {
        let token = self.get_next_token()?;
        Self::parse_percent_to_real(&token)
    }

    /// Parse unsigned milliseconds into rounded-up logic frames.
    /// Matches C++ `INI::parseDurationUnsignedInt` (`INI.cpp:1693-1697`):
    /// `scanUnsignedInt(token)` followed by `ceilf(ConvertDurationFromMsecsToFrames((Real)val))`.
    pub fn parse_duration_unsigned_int(token: &str) -> INIResult<u32> {
        let msecs = Self::parse_unsigned_int(token)? as f32;
        let frames = Self::convert_duration_msecs_to_frames(msecs);
        Ok(frames.ceil().max(0.0) as u32)
    }

    /// Parse duration string into frames (real).
    /// Accepts raw milliseconds or suffixes "ms" / "s".
    pub fn parse_duration_real(token: &str) -> INIResult<f32> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(INIError::InvalidData);
        }

        let lower = trimmed.to_ascii_lowercase();
        let (value_str, multiplier) = if let Some(stripped) = lower.strip_suffix("ms") {
            (stripped, 1.0)
        } else if let Some(stripped) = lower.strip_suffix('s') {
            (stripped, 1000.0)
        } else {
            (lower.as_str(), 1.0)
        };

        let value = Self::parse_real(value_str)?;
        if value.is_sign_negative() {
            return Err(INIError::InvalidData);
        }

        let msecs = value * multiplier;
        Ok(Self::convert_duration_msecs_to_frames(msecs))
    }

    /// Parse color value as integer
    pub fn parse_color_int(&mut self) -> INIResult<u32> {
        let token = self.get_next_token()?;
        token.parse().map_err(|_| INIError::InvalidData)
    }

    /// Parse quoted ASCII string
    pub fn parse_quoted_ascii_string(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;
        Self::parse_ascii_string(&token)
    }

    /// Get the next sub-token in "Tag:Value" format.
    ///
    /// This is called when the next thing you expect is something like:
    ///   `Tag:value`
    ///
    /// Pass "Tag" (without the colon) for `expected`, and you will have the
    /// 'value' token returned.
    ///
    /// If "Tag" is not the next token, an error is returned.
    /// Matches C++ INI::getSubToken
    pub fn get_next_sub_token(&mut self, expected: &str) -> INIResult<String> {
        let token = self.get_next_token()?;

        let (tag, value) = token.split_once(':').ok_or(INIError::InvalidData)?;

        if !tag.eq_ignore_ascii_case(expected) {
            return Err(INIError::InvalidData);
        }

        Ok(value.to_string())
    }

    /// Parse a string label and translate it using the localization system.
    ///
    /// This fetches the localized text for the given label key and returns it.
    /// If the translation is empty or the key is not found, an error is returned.
    ///
    /// C++ equivalent: `INI::parseAndTranslateLabel`
    pub fn parse_and_translate_label(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;

        // Translate using GameText (if available) or return the key itself
        let translated = Self::translate_label(&token)?;

        Ok(translated)
    }

    /// Translate a label key to its localized string.
    ///
    /// This is a helper function that performs the actual translation lookup.
    pub fn translate_label(label: &str) -> INIResult<String> {
        // Try to get the translated string using the Language system
        // The Language::get_localized_string function returns the key itself if no translation found
        let translated = crate::common::language::Language::get_localized_string(label);

        if translated.is_empty() {
            // In C++, an empty translation throws INI_INVALID_DATA
            // However, for flexibility, we return the key itself
            if label.is_empty() {
                return Err(INIError::InvalidData);
            }
            return Ok(label.to_string());
        }

        Ok(translated)
    }

    /// Scan a real value from a sub-token (helper for coordinate parsing)
    pub fn scan_real_from_sub_token(&mut self, expected: &str) -> INIResult<f32> {
        let token = self.get_next_sub_token(expected)?;
        Self::parse_real(&token)
    }

    /// Scan an int value from a sub-token (helper for coordinate parsing)
    pub fn scan_int_from_sub_token(&mut self, expected: &str) -> INIResult<i32> {
        let token = self.get_next_sub_token(expected)?;
        Self::parse_int(&token)
    }
}

impl Default for INI {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::rts::special_power::{
        SpecialPowerType, get_special_power_store, reset_special_power_store,
    };

    #[test]
    fn unsigned_duration_wraps_the_retail_deletion_lifetime() {
        assert_eq!(INI::parse_duration_unsigned_int("-1").unwrap(), 128_849_016);
        assert_eq!(INI::parse_duration_unsigned_int("-0").unwrap(), 0);
        assert_eq!(INI::parse_duration_unsigned_int("1000").unwrap(), 30);
        // C++ INI::parseDurationUnsignedInt uses scanUnsignedInt ("%u"):
        // "1s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(INI::parse_duration_unsigned_int("1s").unwrap(), 1);
        assert_eq!(INI::parse_duration_unsigned_int("2s").unwrap(), 1);
        assert!(INI::parse_duration_unsigned_int("-").is_err());
    }

    #[test]
    fn scalar_token_parsers_match_cpp_sscanf_and_scan_bool() {
        // scanBool: only Yes/No (case-insensitive)
        assert_eq!(INI::parse_bool("Yes"), Ok(true));
        assert_eq!(INI::parse_bool("YES"), Ok(true));
        assert_eq!(INI::parse_bool("no"), Ok(false));
        assert_eq!(INI::parse_bool("true"), Err(INIError::InvalidData));
        assert_eq!(INI::parse_bool("false"), Err(INIError::InvalidData));
        assert_eq!(INI::parse_bool("1"), Err(INIError::InvalidData));
        assert_eq!(INI::parse_bool("0"), Err(INIError::InvalidData));

        // scanInt: sscanf("%d") prefix parsing
        assert_eq!(INI::parse_int("12abc"), Ok(12));
        assert_eq!(INI::parse_int("0x10"), Ok(0));
        assert_eq!(INI::parse_int(" -42tail"), Ok(-42));
        assert_eq!(INI::parse_int("1.5"), Ok(1));
        assert_eq!(INI::parse_int("abc"), Err(INIError::InvalidData));

        // scanReal: sscanf("%f") prefix parsing
        assert_eq!(INI::parse_real("12.5f"), Ok(12.5));
        assert_eq!(INI::parse_real("3.25abc"), Ok(3.25));
        assert_eq!(INI::parse_real(" -0.5e2rest"), Ok(-50.0));
        assert_eq!(INI::parse_real("1e+"), Ok(1.0));
        assert_eq!(INI::parse_real("."), Err(INIError::InvalidData));
    }

    #[test]
    fn unsigned_scan_matches_cpp_decimal_prefix_and_sign_cases() {
        for (token, expected) in [
            ("123", 123),
            ("  +42rest", 42),
            ("-1", u32::MAX),
            ("-4294967295suffix", 1),
            ("0x10", 0),
            ("4294967295", u32::MAX),
        ] {
            assert_eq!(
                INI::parse_unsigned_int(token).unwrap(),
                expected,
                "{token:?}"
            );
        }
        for token in ["", "text", "+", "-", "4294967296", "-4294967296"] {
            assert_eq!(
                INI::parse_unsigned_int(token),
                Err(INIError::InvalidData),
                "{token:?}"
            );
        }
    }

    #[test]
    fn strict_loader_rejects_model_top_level_token() {
        let input = tempfile::NamedTempFile::new().unwrap();
        fs::write(input.path(), "Model\n  Name = invented\nEnd\n").unwrap();

        let result = INI::new().load(input.path(), INILoadType::Overwrite);

        assert_eq!(result, Err(INIError::UnknownToken));
    }

    #[test]
    fn truncated_head_loader_accepts_comment_only_defaults() {
        let input = tempfile::NamedTempFile::new().unwrap();
        fs::write(input.path(), "; Default/Voice.ini\r\n\r\n  ; No defaults here.").unwrap();
        let mut ini = INI::new();

        assert_eq!(ini.load_recovering_truncated_head(input.path()), Ok(()));

        fs::write(input.path(), "; Header\r\nunknown data\r\n; End").unwrap();
        assert_eq!(
            ini.load_recovering_truncated_head(input.path()),
            Err(INIError::UnknownToken)
        );

        let intact = "AudioEvent TestCue\r\nEnd";
        fs::write(input.path(), format!("damaged header\r\n{intact}")).unwrap();
        assert_eq!(
            ini.read_recovering_truncated_head_source(input.path()).unwrap(),
            intact
        );
    }

    #[test]
    fn ascii_string_lone_quote_is_empty_without_panicking() {
        assert_eq!(INI::parse_ascii_string("\"").unwrap(), "");
        assert_eq!(INI::parse_ascii_string("\"\"").unwrap(), "");
        assert_eq!(INI::parse_ascii_string("\"héllo\"").unwrap(), "héllo");
        assert_eq!(
            INI::parse_ascii_string("\"unfinished").unwrap(),
            "unfinished"
        );
        assert_eq!(INI::parse_ascii_string("\"two words").unwrap(), "two words");
        assert_eq!(INI::parse_ascii_string("plain").unwrap(), "plain");
    }

    #[test]
    fn rgb_color_consumes_components_in_cpp_order() {
        let expected = (64.0 / 255.0, 128.0 / 255.0, 1.0);
        assert_eq!(
            INI::parse_rgb_color(&["R:64", "g:128", "B:255"]).unwrap(),
            expected
        );
        assert_eq!(
            INI::parse_rgb_color(&["R:", "64", "G", "128", "B:", "255"]).unwrap(),
            expected
        );
        assert_eq!(
            INI::parse_rgb_color(&["R:64", "G:128", "B:255", "ignored"]).unwrap(),
            expected
        );
        for tokens in [
            &["G:128", "R:64", "B:255"][..],
            &["R:64", "R:128", "G:128", "B:255"][..],
            &["R:64", "G:128"][..],
            &["R:256", "G:128", "B:255"][..],
        ] {
            assert!(INI::parse_rgb_color(tokens).is_err(), "accepted {tokens:?}");
        }
    }

    #[test]
    fn coordinates_consume_components_in_cpp_order() {
        assert_eq!(
            INI::parse_coord_2d(&["X:1.5", "y:-2", "ignored"]).unwrap(),
            (1.5, -2.0)
        );
        assert_eq!(
            INI::parse_coord_3d(&["X:", "1", "Y", "-2", "z:3.5f"]).unwrap(),
            (1.0, -2.0, 3.5)
        );
        assert!(INI::parse_coord_2d(&["Y:2", "X:1"]).is_err());
        assert!(INI::parse_coord_3d(&["X:1", "Y:2", "Y:3", "Z:4"]).is_err());
        assert!(INI::parse_coord_3d(&["X:1", "Y:2"]).is_err());
    }

    #[test]
    fn field_line_uses_equals_as_separator() {
        assert_eq!(
            parse_field_line("TauntSound1 =Taunts_Grainger061"),
            Some(("TauntSound1", vec!["Taunts_Grainger061"]))
        );
        assert_eq!(
            parse_field_line("Key=Value Other"),
            Some(("Key", vec!["Value", "Other"]))
        );
        assert_eq!(
            parse_field_line("  StartsEnabled = yes"),
            Some(("StartsEnabled", vec!["yes"]))
        );
    }

    #[test]
    fn special_power_block_populates_rts_store() {
        if crate::common::ini::global_fixture::run(
            module_path!(),
            "special_power_block_populates_rts_store",
            "GENERALS_COMMON_SPECIAL_POWER_FIXTURE_CHILD",
            "SpecialPower",
        ) {
            return;
        }
        reset_special_power_store();

        let mut ini = INI::new();
        ini.with_inline_source(
            "\
SpecialPower TestClusterMines
  Enum = SPECIAL_CLUSTER_MINES
  ReloadTime = 5000
  PublicTimer = Yes
  ViewObjectRange = 225.5
End
",
            |ini| ini.parse_current_file(),
        )
        .unwrap();

        let store = get_special_power_store();
        let template = store
            .find_template("TestClusterMines")
            .expect("SpecialPower block should register in RTS store");
        assert_eq!(template.id, 1);
        assert_eq!(template.power_type, SpecialPowerType::ClusterMines);
        assert_eq!(template.reload_time, 150);
        assert!(template.public_timer);
        assert_eq!(template.view_object_range, 225.5);
    }

    #[test]
    fn special_power_block_rejects_duplicate_without_override_load() {
        if crate::common::ini::global_fixture::run(
            module_path!(),
            "special_power_block_rejects_duplicate_without_override_load",
            "GENERALS_COMMON_SPECIAL_POWER_FIXTURE_CHILD",
            "SpecialPower",
        ) {
            return;
        }
        reset_special_power_store();

        let mut ini = INI::new();
        let result = ini.with_inline_source(
            "\
SpecialPower DuplicatePower
  Enum = SPECIAL_DAISY_CUTTER
End

SpecialPower DuplicatePower
  Enum = SPECIAL_SCUD_STORM
End
",
            |ini| ini.parse_current_file(),
        );

        assert_eq!(result, Err(INIError::InvalidData));

        let store = get_special_power_store();
        assert_eq!(store.get_num_special_powers(), 1);
        assert_eq!(
            store.find_template("DuplicatePower").unwrap().power_type,
            SpecialPowerType::DaisyCutter
        );
    }

    #[test]
    fn named_blocks_keep_repeated_weapon_bonus_keys() {
        let mut ini = INI::new();
        ini.with_inline_source(
            "\
Weapon RangerACR
  PrimaryDamage = 20
  WeaponBonus = DRONE_SPOTTING RATE_OF_FIRE 200%
  WeaponBonus = DRONE_SPOTTING RANGE 200%
  WeaponBonus = DRONE_SPOTTING DAMAGE 200%
  ScatterTarget = 0.0 0.0
  ScatterTarget = 1.0 0.5
End
",
            |ini| {
                ini.read_line()?;
                let (_name, properties) = parse_named_property_block(ini)?;
                assert!(properties.contains_key("WeaponBonus"));
                assert!(properties.contains_key("WeaponBonus#1"));
                assert!(properties.contains_key("WeaponBonus#2"));
                assert!(properties.contains_key("ScatterTarget"));
                assert!(properties.contains_key("ScatterTarget#1"));
                assert!(
                    properties
                        .get("WeaponBonus")
                        .unwrap()
                        .contains("RATE_OF_FIRE")
                );
                assert!(properties.get("WeaponBonus#2").unwrap().contains("DAMAGE"));
                Ok(())
            },
        )
        .expect("parse weapon bonuses");
    }

    #[test]
    fn retail_comanche_scatter_targets_admit_from_ini_in_authored_order() {
        use crate::common::ini::ini_weapon::{WeaponStore, WeaponTemplate};
        let source = r#"Weapon ComancheRocketPodWeapon
  PrimaryDamage = 30.0
  ScatterTargetScalar = 50
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
  ScatterTarget           = X:-0.067 Y: 0.667
  ScatterTarget           = X: 0.300 Y: 0.300
  ScatterTarget           = X: 0.767 Y: 0.000
  ScatterTarget           = X: 0.500 Y:-0.567
  ScatterTarget           = X:-0.333 Y:-0.800
  ScatterTarget           = X:-0.600 Y:-0.1333
  ScatterTarget           = X:-0.567 Y: 0.433
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
  ScatterTarget           = X:-0.067 Y: 0.667
  ScatterTarget           = X: 0.300 Y: 0.300
  ScatterTarget           = X: 0.767 Y: 0.000
  ScatterTarget           = X: 0.500 Y:-0.567
  ScatterTarget           = X:-0.333 Y:-0.800
  ScatterTarget           = X:-0.600 Y:-0.1333
  ScatterTarget           = X:-0.567 Y: 0.433
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
End
"#;
        let mut ini = INI::new();
        let (name, properties) = ini
            .with_inline_source(source, |ini| {
                ini.read_line()?;
                parse_weapon_property_block(ini)
            })
            .expect("actual retail weapon INI/property reader");
        assert_eq!(name, "ComancheRocketPodWeapon");
        assert_eq!(
            properties.get("ScatterTarget").unwrap(),
            "X: 0.000 Y: 0.133"
        );
        assert_eq!(
            properties.get("ScatterTarget#19").unwrap(),
            "X: 0.133 Y:-0.200"
        );
        let defaults = WeaponTemplate::new(AsciiString::from("UnspecifiedScatter"));
        assert!(defaults.scatter_targets.is_empty());
        assert_eq!(defaults.scatter_target_scalar, 0.);
        let mut store = WeaponStore::new();
        let name = AsciiString::from(name.as_str());
        store
            .register_definition(name.clone(), &properties, INILoadType::Overwrite)
            .expect("retail ScatterTarget whitespace must not reject the weapon");
        let expected = vec![
            (0., 0.133),
            (0.133, -0.200),
            (-0.067, 0.667),
            (0.300, 0.300),
            (0.767, 0.),
            (0.500, -0.567),
            (-0.333, -0.800),
            (-0.600, -0.1333),
            (-0.567, 0.433),
            (0., 0.133),
            (0.133, -0.200),
            (-0.067, 0.667),
            (0.300, 0.300),
            (0.767, 0.),
            (0.500, -0.567),
            (-0.333, -0.800),
            (-0.600, -0.1333),
            (-0.567, 0.433),
            (0., 0.133),
            (0.133, -0.200),
        ];
        let template = store.find_template(&name).unwrap();
        assert_eq!(
            template.scatter_targets, expected,
            "duplicates and #10+ order must survive"
        );
        assert_eq!(template.scatter_target_scalar, 50.);
        assert_eq!(template.primary_damage, 30.);
        // C++ newOverride copies the template before repeated lines append.
        let mut extension = HashMap::new();
        extension.insert("ScatterTarget".into(), "X: -0.25 Y: 0.75".into());
        store
            .register_definition(name.clone(), &extension, INILoadType::CreateOverrides)
            .expect("override retains existing target order");
        let template = store.find_template(&name).unwrap();
        assert_eq!(&template.scatter_targets[..20], expected.as_slice());
        assert_eq!(template.scatter_targets[20], (-0.25, 0.75));
        assert_eq!(template.scatter_targets.len(), 21);
        assert_eq!(template.scatter_target_scalar, 50.);
    }

    #[test]
    fn load_directory_loads_current_dir_before_subdirs() {
        match crate::test_process::run_bounded(
            module_path!(),
            "load_directory_loads_current_dir_before_subdirs",
        ) {
            crate::test_process::TestProcess::ParentVerified => return,
            crate::test_process::TestProcess::Child => {}
        }
        pollster::block_on(async {
            // C++ INI::loadDirectory (INI.cpp:188-237): current-dir files first,
            // then subdirectory files. Last write wins for the same Weapon name.
            use crate::common::ini::ini_weapon::{get_weapon_store, reset_weapon_store};

            let root = std::env::temp_dir().join(format!(
                "ini_load_dir_{}_{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            let sub = root.join("nested");
            fs::create_dir_all(&sub).expect("temp ini tree");
            fs::write(
                root.join("base.ini"),
                "Weapon CurrentDirProbe\n  PrimaryDamage = 1\nEnd\n",
            )
            .unwrap();
            fs::write(
                sub.join("override.ini"),
                "Weapon SubDirProbe\n  PrimaryDamage = 99\nEnd\n",
            )
            .unwrap();

            reset_weapon_store();
            let mut ini = INI::new();
            ini.load_directory(&root, true, INILoadType::Overwrite)
                .await
                .expect("load_directory");

            let store = get_weapon_store().expect("weapon store");
            let names: Vec<&str> = store
                .get_template_names()
                .into_iter()
                .map(String::as_str)
                .collect();
            assert_eq!(
                names,
                vec!["CurrentDirProbe", "SubDirProbe"],
                "current-dir files must register before subdirectory files"
            );

            let _ = fs::remove_dir_all(&root);
        });
    }

    #[test]
    fn read_line_keeps_trailing_whitespace_and_caps_at_1028() {
        // C++ INI::readLine (INI.cpp:397-464)
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("ini_readline_{}_{}.ini", std::process::id(), nanos));
        let mut long = "A".repeat(INI_MAX_CHARS_PER_LINE + 40);
        long.push('\n');
        let contents = format!("Key = Value  \n{long}Tail\n");
        fs::write(&path, contents).unwrap();

        let mut ini = INI::new();
        ini.with_file_source(&path, INILoadType::Overwrite, |ini| {
            ini.read_line()?;
            assert_eq!(ini.get_buffer(), "Key = Value  ");
            assert_eq!(ini.get_first_token().as_deref(), Some("Key"));

            ini.read_line()?;
            assert_eq!(ini.get_buffer().len(), INI_MAX_CHARS_PER_LINE);
            assert!(ini.get_buffer().chars().all(|c| c == 'A'));

            ini.read_line()?;
            assert_eq!(ini.get_buffer(), "A".repeat(40));

            ini.read_line()?;
            assert_eq!(ini.get_buffer(), "Tail");
            Ok(())
        })
        .expect("read_line");

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn particle_system_block_registers_authored_properties() {
        match crate::test_process::run_bounded(
            module_path!(),
            "particle_system_block_registers_authored_properties",
        ) {
            crate::test_process::TestProcess::ParentVerified => return,
            crate::test_process::TestProcess::Child => {}
        }
        let src = "ParticleSystem MapOverrideSmoke\n  Priority = NONE\n  IsOneShot = Yes\nEnd\n";
        let mut ini = INI::new();
        ini.with_inline_source(src, |ini| ini.parse_current_file())
            .expect("ParticleSystem NONE must parse");
        let template = super::super::ini_particle_sys::IniParticleSys::find_template_by_name(
            &AsciiString::from("MapOverrideSmoke"),
        )
        .expect("registered particle template");
        assert_eq!(template.priority, 0);
        assert!(template.is_one_shot);
    }
}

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
