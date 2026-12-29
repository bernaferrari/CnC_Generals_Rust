//! Retail `m_iniCRC` spanning the GameEngine::init subsystem table.
//!
//! C++ `GameEngine.cpp:314-530` wraps every `initSubsystem` INI load in one
//! `XferCRC`. GameData-only hashing is not the MP/replay identity.

use game_engine::common::ini::{INI, INILoadType, INIResult};
use game_engine::common::crc::WordCrc;
use log::debug;
use std::path::Path;

/// Set to any value other than `0`/`false` to emit one stable stderr row per
/// CRC-fed INI source. The rows are deliberately machine-diffable; logging
/// configuration does not filter this explicit diagnostic.
const INI_CRC_TRACE_ENV: &str = "GENERALS_INI_CRC_TRACE";

#[derive(Clone, Copy)]
struct SourceTraceCapture {
    byte_len: Option<usize>,
    /// Number of `read_line` chunks in this prepared source. For a successful
    /// full consume this is the line count relevant to the line CRC, including
    /// the EOF empty-line behavior inherited from C++ rather than a raw
    /// text-line count.
    crc_lines: u32,
}

struct IniCrcTrace {
    enabled: bool,
    sequence: usize,
}

impl IniCrcTrace {
    fn from_env() -> Self {
        let enabled = std::env::var(INI_CRC_TRACE_ENV)
            .map(|value| {
                let value = value.trim();
                !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
            })
            .unwrap_or(false);
        Self {
            enabled,
            sequence: 0,
        }
    }

    fn enabled(&self) -> bool {
        self.enabled
    }

    fn record_source(
        &mut self,
        ini: &INI,
        kind: &str,
        path: &str,
        capture: Option<SourceTraceCapture>,
        status: &str,
    ) {
        if !self.enabled {
            return;
        }
        self.sequence += 1;
        let bytes = capture
            .and_then(|capture| capture.byte_len)
            .map_or_else(|| "unknown".to_owned(), |bytes| bytes.to_string());
        let lines = capture.map_or_else(
            || "unknown".to_owned(),
            |capture| capture.crc_lines.to_string(),
        );
        let running_crc = ini
            .line_crc_digest()
            .map_or_else(|| "unavailable".to_owned(), |crc| format!("{crc:08X}"));
        eprintln!(
            "INI_CRC_TRACE seq={:03} kind={kind} path={path} bytes={bytes} crc_lines={lines} running_crc={running_crc} status={status}",
            self.sequence
        );
    }

    fn finish(&self, crc: u32) {
        if self.enabled {
            eprintln!(
                "INI_CRC_TRACE_FINAL sources={} crc={crc:08X}",
                self.sequence
            );
        }
    }
}

/// Consume exactly the same normalized line stream as `INI::consume_remaining_lines`.
/// Trace capture is read-only and happens only when explicitly enabled.
fn consume_crc_lines(
    ini: &mut INI,
    trace_enabled: bool,
    capture: &mut Option<SourceTraceCapture>,
) -> INIResult<()> {
    let result = INI::consume_remaining_lines(ini);
    if trace_enabled {
        *capture = Some(SourceTraceCapture {
            byte_len: ini.prepared_source_byte_len(),
            crc_lines: ini.get_line_num(),
        });
    }
    result
}

/// C++ GameEngine.cpp initSubsystem / ini.load order that feeds XferCRC.
pub const GAME_ENGINE_INI_CRC_PATHS: &[&str] = &[
    "Data/INI/Default/GameData.ini",
    "Data/INI/GameData.ini",
    "Data/INI/Default/Water.ini",
    "Data/INI/Water.ini",
    "Data/INI/Default/Weather.ini",
    "Data/INI/Weather.ini",
    "Data/INI/Default/Science.ini",
    "Data/INI/Science.ini",
    "Data/INI/Default/Multiplayer.ini",
    "Data/INI/Multiplayer.ini",
    "Data/INI/Default/Terrain.ini",
    "Data/INI/Terrain.ini",
    "Data/INI/Default/Roads.ini",
    "Data/INI/Roads.ini",
    "Data/INI/Rank.ini",
    "Data/INI/Default/PlayerTemplate.ini",
    "Data/INI/PlayerTemplate.ini",
    "Data/INI/Default/FXList.ini",
    "Data/INI/FXList.ini",
    "Data/INI/Weapon.ini",
    "Data/INI/Default/ObjectCreationList.ini",
    "Data/INI/ObjectCreationList.ini",
    "Data/INI/Locomotor.ini",
    "Data/INI/Default/SpecialPower.ini",
    "Data/INI/SpecialPower.ini",
    "Data/INI/DamageFX.ini",
    "Data/INI/Armor.ini",
    "Data/INI/Default/Object.ini",
    "Data/INI/Default/Upgrade.ini",
    "Data/INI/Upgrade.ini",
    "Data/INI/Default/AIData.ini",
    "Data/INI/AIData.ini",
    "Data/INI/Default/Crate.ini",
    "Data/INI/Crate.ini",
];

/// Hash the retail init table (plus Object directory after Default/Object.ini).
pub fn calculate_game_engine_ini_crc(load_text: impl FnMut(&str) -> Option<String>) -> u32 {
    calculate_ini_crc(load_text, None)
}

/// Production Object CRC uses the same captured stream as strict admission.
pub(super) fn calculate_game_engine_ini_crc_with_object_sources(
    load_text: impl FnMut(&str) -> Option<String>,
    object_sources: &[(String, String)],
) -> u32 {
    calculate_ini_crc(load_text, Some(object_sources))
}

fn calculate_ini_crc(
    mut load_text: impl FnMut(&str) -> Option<String>,
    object_sources: Option<&[(String, String)]>,
) -> u32 {
    let mut ini = INI::new();
    ini.set_line_crc(WordCrc::default());
    let mut trace = IniCrcTrace::from_env();

    for path in GAME_ENGINE_INI_CRC_PATHS {
        if *path == "Data/INI/Default/Object.ini" {
            if let Some(sources) = object_sources {
                for (source_path, text) in sources {
                    let trace_enabled = trace.enabled();
                    let mut capture = None;
                    let result = ini.with_inline_source(text, |ini| {
                        consume_crc_lines(ini, trace_enabled, &mut capture)
                    });
                    let status = if result.is_ok() { "ok" } else { "error" };
                    match &result {
                        Ok(()) => debug!("XferCRC captured Object source: {source_path}"),
                        Err(err) => {
                            debug!("XferCRC captured Object source failed '{source_path}': {err}")
                        }
                    }
                    trace.record_source(&ini, "object-capture", source_path, capture, status);
                }
                continue;
            }
        }
        feed_ini_path(&mut ini, path, &mut load_text, &mut trace);
        if *path == "Data/INI/Default/Object.ini" {
            for object_path in super::object_ini_boot::collect_object_ini_virtual_paths() {
                if object_path.eq_ignore_ascii_case("Data/INI/Default/Object.ini") {
                    continue;
                }
                feed_ini_path(&mut ini, &object_path, &mut load_text, &mut trace);
            }
        }
    }

    #[cfg(any(debug_assertions, feature = "internal"))]
    {
        feed_ini_path(
            &mut ini,
            "Data/INI/GameDataDebug.ini",
            &mut load_text,
            &mut trace,
        );
    }

    let crc = ini.take_line_crc().map_or(0, |crc| crc.digest());
    trace.finish(crc);
    crc
}

fn feed_ini_path(
    ini: &mut INI,
    path: &str,
    load_text: &mut impl FnMut(&str) -> Option<String>,
    trace: &mut IniCrcTrace,
) {
    let trace_enabled = trace.enabled();
    if Path::new(path).exists() {
        let mut capture = None;
        let result = ini.with_file_source(path, INILoadType::Overwrite, |ini| {
            consume_crc_lines(ini, trace_enabled, &mut capture)
        });
        let status = if result.is_ok() { "ok" } else { "error" };
        match &result {
            Ok(()) => debug!("XferCRC INI loaded: {path}"),
            Err(err) => debug!("XferCRC INI skipped '{path}': {err}"),
        }
        trace.record_source(ini, "file-source", path, capture, status);
        return;
    }
    let Some(text) = load_text(path) else {
        return;
    };
    let mut capture = None;
    let result = ini.with_inline_source(&text, |ini| {
        consume_crc_lines(ini, trace_enabled, &mut capture)
    });
    let status = if result.is_ok() { "ok" } else { "error" };
    match &result {
        Ok(()) => debug!("XferCRC INI loaded from extract: {path}"),
        Err(err) => debug!("XferCRC extract skipped '{path}': {err}"),
    }
    trace.record_source(ini, "inline-extract", path, capture, status);
}

/// Store the completed CRC on the runtime GlobalData view.
pub fn publish_ini_crc(crc: u32) {
    let mut data = game_engine::common::global_data::write();
    data.files.ini_crc = crc;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "ini_crc_owner_tests.rs"]
mod ini_crc_owner_tests;
