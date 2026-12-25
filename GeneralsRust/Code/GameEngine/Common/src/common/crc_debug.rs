////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// CRCDebug.rs ///////////////////////////////////////////////////////////////
// Macros/functions/etc to help logging values for tracking down sync errors
// Author: Matthew D. Campbell, June 2002

#[cfg(feature = "debug_crc")]
use std::cell::RefCell;
#[cfg(feature = "debug_crc")]
use std::env;
#[cfg(feature = "debug_crc")]
use std::fs::File;
#[cfg(feature = "debug_crc")]
use std::io::Write;
#[cfg(not(feature = "debug_crc"))]
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
#[cfg(feature = "debug_crc")]
use tracing::Subscriber;
#[cfg(feature = "debug_crc")]
use tracing::field::{Field, Visit};
#[cfg(feature = "debug_crc")]
use tracing::{Level, event};
#[cfg(feature = "debug_crc")]
use tracing_subscriber::layer::{Context, Layer};
#[cfg(feature = "debug_crc")]
use tracing_subscriber::registry::LookupSpan;

#[cfg(feature = "debug_crc")]
use crate::common::command_line::CrcDebugSettings;
use crate::common::time;

/// Maximum number of debug strings to store
#[cfg(feature = "debug_crc")]
const MAX_STRINGS: usize = 64000;

#[cfg(feature = "debug_crc")]
#[derive(Debug, Clone)]
pub struct CrcDebugConfig {
    pub enabled: bool,
    pub debug_ignore_sync_errors: bool,
    pub first_frame_to_log: i32,
    pub last_frame_to_log: u32,
    pub keep_crc_saves: bool,
    pub crc_module_data_from_logic: bool,
    pub crc_module_data_from_client: bool,
    pub verify_client_crc: bool,
    pub client_deep_crc: bool,
    pub log_object_crcs: bool,
    pub net_crc_interval: i32,
    pub replay_crc_interval: i32,
}

#[cfg(feature = "debug_crc")]
impl Default for CrcDebugConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            debug_ignore_sync_errors: false,
            first_frame_to_log: -1,
            last_frame_to_log: 0xffffffff,
            keep_crc_saves: false,
            crc_module_data_from_logic: false,
            crc_module_data_from_client: false,
            verify_client_crc: false,
            client_deep_crc: false,
            log_object_crcs: false,
            net_crc_interval: 1,
            replay_crc_interval: 100,
        }
    }
}

#[cfg(feature = "debug_crc")]
#[derive(Debug)]
struct CrcDebugBuffer {
    debug_strings: Vec<String>,
    next_debug_string: usize,
    num_debug_strings: usize,
    /// Separate circular buffer for dump lines (uncommented from C++ DumpStrings).
    dump_strings: Vec<String>,
    next_dump_string: usize,
    num_dump_strings: usize,
    dumped: bool,
    last_crc_debug_frame: i32,
    last_crc_debug_index: i32,
}

#[cfg(feature = "debug_crc")]
impl Default for CrcDebugBuffer {
    fn default() -> Self {
        Self {
            debug_strings: vec![String::new(); MAX_STRINGS],
            next_debug_string: 0,
            num_debug_strings: 0,
            dump_strings: vec![String::new(); MAX_STRINGS],
            next_dump_string: 0,
            num_dump_strings: 0,
            dumped: false,
            last_crc_debug_frame: 0,
            last_crc_debug_index: 0,
        }
    }
}

#[cfg(feature = "debug_crc")]
#[derive(Debug)]
pub(crate) struct CrcDebugState {
    config: RefCell<CrcDebugConfig>,
    buffer: RefCell<CrcDebugBuffer>,
}

#[cfg(feature = "debug_crc")]
impl CrcDebugState {
    pub(crate) fn new() -> Self {
        let mut config = CrcDebugConfig::default();
        config.apply_env_overrides();
        Self {
            config: RefCell::new(config),
            buffer: RefCell::new(CrcDebugBuffer::default()),
        }
    }

    fn config(&self) -> &RefCell<CrcDebugConfig> {
        &self.config
    }

    fn buffer(&self) -> &RefCell<CrcDebugBuffer> {
        &self.buffer
    }

    fn update_config<F>(&self, mut update: F)
    where
        F: FnMut(&mut CrcDebugConfig),
    {
        let (before, after) = {
            let mut guard = self.config.borrow_mut();
            let before = guard.clone();
            update(&mut guard);
            let after = guard.clone();
            (before, after)
        };
        self.after_config_change(&before, &after);
    }

    fn set_config(&self, new_config: CrcDebugConfig) {
        let before = {
            let mut guard = self.config.borrow_mut();
            let before = guard.clone();
            *guard = new_config.clone();
            before
        };
        self.after_config_change(&before, &new_config);
    }

    fn after_config_change(&self, before: &CrcDebugConfig, after: &CrcDebugConfig) {
        if before.enabled != after.enabled {
            self.buffer.borrow_mut().reset_for_enable(after.enabled);
        }

        event!(
            target: "crc_debug",
            Level::INFO,
            enabled = after.enabled,
            first_frame_to_log = after.first_frame_to_log,
            last_frame_to_log = after.last_frame_to_log,
            keep_crc_saves = after.keep_crc_saves,
            crc_module_data_from_logic = after.crc_module_data_from_logic,
            crc_module_data_from_client = after.crc_module_data_from_client,
            verify_client_crc = after.verify_client_crc,
            client_deep_crc = after.client_deep_crc,
            log_object_crcs = after.log_object_crcs,
            net_crc_interval = after.net_crc_interval,
            replay_crc_interval = after.replay_crc_interval,
            "crc_debug_config_updated"
        );
    }
}

#[cfg(feature = "debug_crc")]
impl CrcDebugConfig {
    fn includes_frame(&self, frame: u32) -> bool {
        self.first_frame_to_log >= 0
            && (self.first_frame_to_log as u32..=self.last_frame_to_log).contains(&frame)
    }

    fn apply_env_overrides(&mut self) {
        if let Ok(spec) = env::var("GENRUST_CRC_DEBUG") {
            for token in spec.split(',') {
                let entry = token.trim();
                if entry.is_empty() {
                    continue;
                }
                let mut parts = entry.splitn(2, '=');
                let key = parts
                    .next()
                    .map(|k| k.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let value = parts.next().map(|v| v.trim()).unwrap_or("true");

                match key.as_str() {
                    "enabled" => self.enabled = parse_bool(value).unwrap_or(self.enabled),
                    "ignore_sync_errors" => {
                        self.debug_ignore_sync_errors =
                            parse_bool(value).unwrap_or(self.debug_ignore_sync_errors)
                    }
                    "first_frame" => {
                        if let Ok(v) = value.parse::<i32>() {
                            self.first_frame_to_log = v;
                        }
                    }
                    "last_frame" => {
                        if let Ok(v) = value.parse::<u32>() {
                            self.last_frame_to_log = v;
                        }
                    }
                    "keep_crc_saves" => {
                        self.keep_crc_saves = parse_bool(value).unwrap_or(self.keep_crc_saves)
                    }
                    "module_logic" => {
                        self.crc_module_data_from_logic =
                            parse_bool(value).unwrap_or(self.crc_module_data_from_logic)
                    }
                    "module_client" => {
                        self.crc_module_data_from_client =
                            parse_bool(value).unwrap_or(self.crc_module_data_from_client)
                    }
                    "verify_client" => {
                        self.verify_client_crc = parse_bool(value).unwrap_or(self.verify_client_crc)
                    }
                    "deep_crc" => {
                        self.client_deep_crc = parse_bool(value).unwrap_or(self.client_deep_crc)
                    }
                    "log_object_crcs" => {
                        self.log_object_crcs = parse_bool(value).unwrap_or(self.log_object_crcs)
                    }
                    "net_interval" => {
                        if let Ok(v) = value.parse::<i32>() {
                            self.net_crc_interval = v;
                        }
                    }
                    "replay_interval" => {
                        if let Ok(v) = value.parse::<i32>() {
                            self.replay_crc_interval = v;
                        }
                    }
                    _ => {
                        event!(
                            target: "crc_debug",
                            Level::WARN,
                            entry = entry,
                            "unknown GENRUST_CRC_DEBUG override"
                        );
                    }
                }
            }

            if self.first_frame_to_log >= 0 {
                self.enabled = true;
            }
        }
    }
}

#[cfg(feature = "debug_crc")]
fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(feature = "debug_crc")]
impl CrcDebugBuffer {
    fn reset_for_enable(&mut self, enabled: bool) {
        if enabled {
            self.clear_history();
        } else {
            self.dumped = false;
        }
    }

    fn clear_history(&mut self) {
        for entry in &mut self.debug_strings {
            entry.clear();
        }
        self.next_debug_string = 0;
        self.num_debug_strings = 0;
        for entry in &mut self.dump_strings {
            entry.clear();
        }
        self.next_dump_string = 0;
        self.num_dump_strings = 0;
        self.dumped = false;
        self.last_crc_debug_frame = 0;
        self.last_crc_debug_index = 0;
    }
}

/// CRCDebug.cpp walks from next - capacity after the ring has filled.
#[cfg(feature = "debug_crc")]
fn ordered_crc_lines(lines: &[String], next: usize, written: usize) -> impl Iterator<Item = &str> {
    let (before_next, after_next) = lines.split_at(next);
    let oldest = if written >= lines.len() { after_next } else { &[] };
    oldest.iter().chain(before_next).map(String::as_str)
}

/// The debug CRC trace ring and options live on the owning game instance's
/// [`CommonServices`](crate::common::common_services::CommonServices) bag
/// (`CommonServices::crc_debug`), beside the non-debug `CrcRuntimeFlags`.
/// With no game published there is no owner, so calls no-op rather than mix
/// traces into shared process state (was process `CRC_DEBUG_BAG`).
#[cfg(feature = "debug_crc")]
fn with_crc_state<R>(f: impl FnOnce(&CrcDebugState) -> R) -> Option<R> {
    let services = crate::common::common_services::try_common_services()?;
    let guard = services.crc_debug.lock();
    Some(f(&guard))
}

#[cfg(feature = "debug_crc")]
pub fn current_crc_debug_config() -> CrcDebugConfig {
    with_crc_state(|state| state.config().borrow().clone()).unwrap_or_default()
}

#[cfg(feature = "debug_crc")]
pub fn set_crc_debug_config(config: CrcDebugConfig) {
    let _ = with_crc_state(|state| state.set_config(config));
}

#[cfg(feature = "debug_crc")]
pub fn apply_command_line_settings(settings: &CrcDebugSettings) {
    let _ = with_crc_state(|state| state.update_config(|config| {
        config.first_frame_to_log = settings.first_frame_to_log;
        config.last_frame_to_log = settings.last_frame_to_log;
        config.keep_crc_saves = settings.keep_crc_saves;
        config.crc_module_data_from_logic = settings.crc_module_data_from_logic;
        config.crc_module_data_from_client = settings.crc_module_data_from_client;
        config.verify_client_crc = settings.verify_client_crc;
        config.client_deep_crc = settings.client_deep_crc;
        config.log_object_crcs = settings.log_object_crcs;
        config.net_crc_interval = settings.net_crc_interval;
        config.replay_crc_interval = settings.replay_crc_interval;
        config.enabled = settings.first_frame_to_log >= 0;
    }));
}

/// 3D Vector structure
#[derive(Debug, Clone, Copy)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// 3D Coordinate structure
pub use crate::common::system::geometry::Coord3D;

/// 3D Matrix structure
#[derive(Debug, Clone, Copy)]
pub struct Matrix3D {
    pub data: [[f32; 4]; 3],
}

/// CRC Verification guard - equivalent to the C++ RAII class
#[cfg(feature = "debug_crc")]
pub struct CrcVerification {
    start_crc: u32,
}

#[cfg(feature = "debug_crc")]
impl CrcVerification {
    pub fn new() -> Self {
        let start_crc = if is_frame_ok_to_log() {
            // Would call TheGameLogic->getCRC() here
            get_game_logic_crc(true)
        } else {
            0
        };

        Self { start_crc }
    }
}

#[cfg(feature = "debug_crc")]
impl Drop for CrcVerification {
    fn drop(&mut self) {
        if is_frame_ok_to_log() {
            let end_crc = get_game_logic_crc(true);

            if self.start_crc != end_crc {
                if is_in_multiplayer_game() {
                    // Would show UI message here
                    println!("GameLogic changed outside of GameLogic::update() - call Matt!");
                }
                add_crc_debug_line(&format!(
                    "GameLogic changed outside of GameLogic::update()!!!"
                ));
            }
        }
    }
}

/// Non-debug version of CRC verification (does nothing)
#[cfg(not(feature = "debug_crc"))]
pub struct CrcVerification;

#[cfg(not(feature = "debug_crc"))]
impl CrcVerification {
    pub fn new() -> Self {
        Self
    }
}

/// Check if current frame is ok to log
#[cfg(feature = "debug_crc")]
fn is_frame_ok_to_log() -> bool {
    with_crc_state(|state| {
        let config = state.config().borrow();

        if !config.enabled {
            return false;
        }

        is_in_game()
            && !is_in_shell_game()
            && !config.debug_ignore_sync_errors
            && config.includes_frame(time::frame())
    })
    .unwrap_or(false)
}

/// Placeholder functions that would be implemented elsewhere
#[allow(dead_code)]
fn is_in_game() -> bool {
    // Would check TheGameLogic->isInGame()
    true
}

#[allow(dead_code)]
fn is_in_shell_game() -> bool {
    // Would check TheGameLogic->isInShellGame()
    false
}

#[allow(dead_code)]
fn is_in_multiplayer_game() -> bool {
    // Would check TheGameLogic->isInMultiplayerGame()
    false
}

#[allow(dead_code)]
fn get_current_frame() -> i32 {
    time::frame() as i32
}

#[allow(dead_code)]
fn get_game_logic_crc(_deep: bool) -> u32 {
    // Would call TheGameLogic->getCRC()
    0
}

#[allow(dead_code)]
fn get_machine_name() -> String {
    // Would get machine name from IP enumeration
    "localhost".to_string()
}

/// Get filename from full path
#[allow(dead_code)]
fn get_fname(path: &str) -> &str {
    if let Some(pos) = path.rfind('\\') {
        &path[pos + 1..]
    } else {
        path
    }
}

/// Add CRC debug line
#[cfg(feature = "debug_crc")]
pub fn add_crc_debug_line(message: &str) {
    if !is_frame_ok_to_log() {
        return;
    }

    let _ = with_crc_state(|state| {
        let mut buffer = state.buffer().borrow_mut();

        if buffer.dumped {
            return;
        }

        let current_frame = get_current_frame();
        if buffer.last_crc_debug_frame != current_frame {
            buffer.last_crc_debug_frame = current_frame;
            buffer.last_crc_debug_index = 0;
        }

        let formatted_message = format!(
            "{}:{} {}",
            current_frame, buffer.last_crc_debug_index, message
        );
        buffer.last_crc_debug_index += 1;

        // Clean up newlines and carriage returns
        let cleaned_message = formatted_message.replace('\r', " ").replace('\n', " ");

        let index = buffer.next_debug_string;
        buffer.debug_strings[index] = cleaned_message;
        buffer.next_debug_string = (index + 1) % MAX_STRINGS;
        buffer.num_debug_strings = buffer.num_debug_strings.saturating_add(1);
    });
}

/// Add CRC generation line
#[cfg(feature = "debug_crc")]
pub fn add_crc_gen_line(message: &str) {
    if !is_frame_ok_to_log() {
        return;
    }

    add_crc_debug_line(message);
}

/// Add CRC dump line — writes to the separate dump circular buffer.
/// Mirrors the commented-out C++ `addCRCDumpLine()` body.
#[cfg(feature = "debug_crc")]
pub fn add_crc_dump_line(message: &str) {
    if !is_frame_ok_to_log() {
        return;
    }

    let _ = with_crc_state(|state| {
        let mut buffer = state.buffer().borrow_mut();

        if buffer.dumped {
            return;
        }

        let cleaned = message.replace('\r', " ").replace('\n', " ");
        let index = buffer.next_dump_string;
        buffer.dump_strings[index] = cleaned;
        buffer.next_dump_string = (index + 1) % MAX_STRINGS;
        buffer.num_dump_strings = buffer.num_dump_strings.saturating_add(1);
    });
}

/// Dump Vector3 for CRC debugging
#[cfg(feature = "debug_crc")]
pub fn dump_vector3(v: &Vector3, name: &str, fname: &str, line: i32) {
    if !is_frame_ok_to_log() {
        return;
    }

    let fname_lower = get_fname(fname).to_lowercase();
    let message = format!(
        "dumpVector3() {}:{} {} {:08X} {:08X} {:08X}",
        fname_lower,
        line,
        name,
        v.x.to_bits(),
        v.y.to_bits(),
        v.z.to_bits()
    );
    add_crc_debug_line(&message);
}

/// Dump Coord3D for CRC debugging
#[cfg(feature = "debug_crc")]
pub fn dump_coord3d(c: &Coord3D, name: &str, fname: &str, line: i32) {
    if !is_frame_ok_to_log() {
        return;
    }

    let fname_lower = get_fname(fname).to_lowercase();
    let message = format!(
        "dumpCoord3D() {}:{} {} {:08X} {:08X} {:08X}",
        fname_lower,
        line,
        name,
        c.x.to_bits(),
        c.y.to_bits(),
        c.z.to_bits()
    );
    add_crc_debug_line(&message);
}

/// Dump Matrix3D for CRC debugging
#[cfg(feature = "debug_crc")]
pub fn dump_matrix3d(m: &Matrix3D, name: &str, fname: &str, line: i32) {
    if !is_frame_ok_to_log() {
        return;
    }

    let fname_lower = get_fname(fname).to_lowercase();
    let message = format!("dumpMatrix3D() {}:{} {}", fname_lower, line, name);
    add_crc_debug_line(&message);

    for i in 0..3 {
        let row_message = format!(
            "      0x{:08X} 0x{:08X} 0x{:08X} 0x{:08X}",
            m.data[i][0].to_bits(),
            m.data[i][1].to_bits(),
            m.data[i][2].to_bits(),
            m.data[i][3].to_bits()
        );
        add_crc_debug_line(&row_message);
    }
}

/// Dump Real (float) for CRC debugging
#[cfg(feature = "debug_crc")]
pub fn dump_real(r: f32, name: &str, fname: &str, line: i32) {
    if !is_frame_ok_to_log() {
        return;
    }

    let fname_lower = get_fname(fname).to_lowercase();
    let message = format!(
        "dumpReal() {}:{} {} {:08X} ({})",
        fname_lower,
        line,
        name,
        r.to_bits(),
        r
    );
    add_crc_debug_line(&message);
}

#[cfg(not(feature = "debug_crc"))]
pub fn add_crc_debug_line(_message: &str) {}

#[cfg(not(feature = "debug_crc"))]
pub fn add_crc_gen_line(_message: &str) {}

#[cfg(not(feature = "debug_crc"))]
pub fn add_crc_dump_line(_message: &str) {}

#[cfg(not(feature = "debug_crc"))]
pub fn dump_vector3(_v: &Vector3, _name: &str, _fname: &str, _line: i32) {}

#[cfg(not(feature = "debug_crc"))]
pub fn dump_coord3d(_c: &Coord3D, _name: &str, _fname: &str, _line: i32) {}

#[cfg(not(feature = "debug_crc"))]
pub fn dump_matrix3d(_m: &Matrix3D, _name: &str, _fname: &str, _line: i32) {}

#[cfg(not(feature = "debug_crc"))]
pub fn dump_real(_r: f32, _name: &str, _fname: &str, _line: i32) {}

/// Macros for debug logging (equivalent to C++ macros)
#[macro_export]
macro_rules! crcdebug_log {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug_crc")]
        {
            let message = format!($($arg)*);
            crate::common::crc_debug::add_crc_debug_line(&message);
        }
    };
}

#[macro_export]
macro_rules! crcgen_log {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug_crc")]
        {
            let message = format!($($arg)*);
            crate::common::crc_debug::add_crc_gen_line(&message);
        }
    };
}

#[macro_export]
macro_rules! crcdump_log {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug_crc")]
        {
            let message = format!($($arg)*);
            crate::common::crc_debug::add_crc_dump_line(&message);
        }
    };
}

/// Macro for CRC verification guard
#[macro_export]
macro_rules! verify_crc {
    () => {
        let _crc_verification = crate::common::crc_debug::CrcVerification::new();
    };
}

/// Dump macros for vectors, coordinates, etc.
#[macro_export]
macro_rules! dump_vector3 {
    ($v:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_vector3($v, stringify!($v), file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_vector3_named {
    ($v:expr, $name:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_vector3($v, $name, file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_coord3d {
    ($c:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_coord3d($c, stringify!($c), file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_coord3d_named {
    ($c:expr, $name:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_coord3d($c, $name, file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_matrix3d {
    ($m:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_matrix3d($m, stringify!($m), file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_matrix3d_named {
    ($m:expr, $name:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_matrix3d($m, $name, file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_real {
    ($r:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_real($r, stringify!($r), file!(), line!() as i32);
    };
}

#[macro_export]
macro_rules! dump_real_named {
    ($r:expr, $name:expr) => {
        #[cfg(feature = "debug_crc")]
        crate::common::crc_debug::dump_real($r, $name, file!(), line!() as i32);
    };
}

#[cfg(feature = "debug_crc")]
pub fn debug_ignore_sync_errors() -> bool {
    with_crc_state(|state| state.config().borrow().debug_ignore_sync_errors)
        .unwrap_or(false)
}

#[cfg(not(feature = "debug_crc"))]
#[allow(dead_code)] // Conditional compilation: only compiled when debug_crc feature is OFF
pub fn debug_ignore_sync_errors() -> bool {
    crate::common::common_services::common_services()
        .crc_flags
        .debug_ignore_sync_errors
        .load(Ordering::Relaxed)
}

#[cfg(feature = "debug_crc")]
pub fn set_net_crc_interval(interval: i32) {
    let _ = with_crc_state(|state| {
        state.update_config(|config| {
            config.net_crc_interval = interval;
        });
    });
}

#[cfg(not(feature = "debug_crc"))]
#[allow(dead_code)] // Conditional compilation: only compiled when debug_crc feature is OFF
pub fn set_net_crc_interval(interval: i32) {
    crate::common::common_services::common_services()
        .crc_flags
        .net_crc_interval
        .store(interval, Ordering::Relaxed);
}

#[cfg(feature = "debug_crc")]
pub fn net_crc_interval() -> i32 {
    with_crc_state(|state| state.config().borrow().net_crc_interval).unwrap_or(1)
}

#[cfg(not(feature = "debug_crc"))]
#[allow(dead_code)] // Conditional compilation: only compiled when debug_crc feature is OFF
pub fn net_crc_interval() -> i32 {
    crate::common::common_services::common_services()
        .crc_flags
        .net_crc_interval
        .load(Ordering::Relaxed)
}

#[cfg(feature = "debug_crc")]
pub fn set_replay_crc_interval(interval: i32) {
    let _ = with_crc_state(|state| {
        state.update_config(|config| {
            config.replay_crc_interval = interval;
        });
    });
}

#[cfg(not(feature = "debug_crc"))]
#[allow(dead_code)] // Conditional compilation: only compiled when debug_crc feature is OFF
pub fn set_replay_crc_interval(interval: i32) {
    crate::common::common_services::common_services()
        .crc_flags
        .replay_crc_interval
        .store(interval, Ordering::Relaxed);
}

#[cfg(feature = "debug_crc")]
pub fn replay_crc_interval() -> i32 {
    with_crc_state(|state| state.config().borrow().replay_crc_interval).unwrap_or(100)
}

#[cfg(not(feature = "debug_crc"))]
#[allow(dead_code)] // Conditional compilation: only compiled when debug_crc feature is OFF
pub fn replay_crc_interval() -> i32 {
    crate::common::common_services::common_services()
        .crc_flags
        .replay_crc_interval
        .load(Ordering::Relaxed)
}

#[cfg(all(test, feature = "debug_crc"))]
mod tests {
    use super::{
        CrcDebugConfig, add_crc_debug_line, current_crc_debug_config, net_crc_interval,
        ordered_crc_lines, set_crc_debug_config, set_net_crc_interval,
    };
    use crate::common::common_services::{CommonServices, with_common_services};
    use std::sync::Arc;

    fn recorded_lines(services: &Arc<CommonServices>) -> Vec<String> {
        let guard = services.crc_debug.lock();
        let buffer = guard.buffer().borrow();
        ordered_crc_lines(
            &buffer.debug_strings,
            buffer.next_debug_string,
            buffer.num_debug_strings,
        )
        .map(str::to_owned)
        .collect()
    }

    #[test]
    fn two_instances_keep_separate_crc_traces_and_configs() {
        let a = Arc::new(CommonServices::new());
        let b = Arc::new(CommonServices::new());

        let enable_all_frames = |services: &Arc<CommonServices>| {
            with_common_services(services, || {
                let mut config = current_crc_debug_config();
                config.enabled = true;
                config.first_frame_to_log = 0;
                config.last_frame_to_log = u32::MAX;
                set_crc_debug_config(config);
            });
        };
        enable_all_frames(&a);
        enable_all_frames(&b);

        with_common_services(&a, || {
            set_net_crc_interval(11);
            add_crc_debug_line("alpha-first");
        });
        with_common_services(&b, || {
            set_net_crc_interval(22);
            add_crc_debug_line("beta-only");
        });
        with_common_services(&a, || {
            add_crc_debug_line("alpha-second");
        });

        let a_lines = recorded_lines(&a);
        let b_lines = recorded_lines(&b);
        assert_eq!(a_lines.len(), 2);
        assert_eq!(b_lines.len(), 1);
        assert!(a_lines.iter().all(|line| line.contains("alpha")));
        assert!(b_lines.iter().all(|line| line.contains("beta")));
        // Ring order stays oldest-to-newest within each instance.
        assert!(a_lines[0].contains("alpha-first"));
        assert!(a_lines[1].contains("alpha-second"));

        with_common_services(&a, || assert_eq!(net_crc_interval(), 11));
        with_common_services(&b, || assert_eq!(net_crc_interval(), 22));
    }

    #[test]
    fn crc_logging_uses_inclusive_unsigned_frame_bounds() {
        let mut config = CrcDebugConfig::default();
        assert!(!config.includes_frame(0));
        config.first_frame_to_log = 7;
        assert!(!config.includes_frame(6));
        assert!(config.includes_frame(7));
        assert!(config.includes_frame(u32::MAX));
        config.last_frame_to_log = 11;
        assert!(config.includes_frame(11));
        assert!(!config.includes_frame(12));
    }

    #[test]
    fn crc_dump_keeps_the_latest_lines_in_original_write_order() {
        let lines = ["five", "two", "three", "four"].map(String::from);
        let ordered = |next, count| ordered_crc_lines(&lines, next, count).collect::<Vec<_>>();
        assert!(ordered(0, 0).is_empty());
        assert_eq!(ordered(2, 2), ["five", "two"]);
        assert_eq!(ordered(0, 4), ["five", "two", "three", "four"]);
        assert_eq!(ordered(1, 5), ["two", "three", "four", "five"]);
    }
}
