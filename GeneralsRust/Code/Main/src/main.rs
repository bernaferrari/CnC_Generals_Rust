#![allow(clippy::pedantic)]
#![allow(clippy::nursery)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![allow(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
////////////////////////////////////////////////////////////////////////////////
//
//  (c) 2001-2003 Electronic Arts Inc.
//
////////////////////////////////////////////////////////////////////////////////

// Parallel boot phases (object INI parse, inheritance resolution) are
// allocation-dense; the platform malloc serializes them.  mimalloc's
// thread-local heaps keep the worker scaling the hardware allows.
#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

// FILE: main.rs
//
// Main entry point for game application (equivalent to WinMain.cpp)
//
// This file provides the cross-platform Rust entry point that matches the
// initialization sequence from the C++ WinMain.cpp, including:
//   1. Command line parsing
//   2. Logging initialization
//   3. Localization setup
//   4. Window creation (winit)
//   5. Graphics context setup (wgpu)
//   6. Audio system initialization
//   7. Debug system initialization
//   8. Version info initialization
//   9. Single instance check (mutex)
//  10. Subsystem initialization
//  11. Game loop execution
//  12. Proper shutdown sequence
//
// Author: Colin Day, April 2001 (Converted to Rust)
//
///////////////////////////////////////////////////////////////////////////////

use game_engine::common::game_engine::clear_game_engine;
use game_engine::common::common_services::CommonServicesScope;
use generals_main::command_line::{self, CommandLineArgs};
use log::{LevelFilter, debug, error, info, warn};
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::EventLoop,
    window::{Fullscreen, Window, WindowAttributes},
};

/// Frame timing state - matches C++ GameEngine frame limiter
/// Tracks timing information for frame rate limiting and delta time calculation
pub struct FrameTimer {
    /// Target frames per second (matches m_maxFPS in C++ GameEngine)
    target_fps: u32,

    /// Target frame duration in milliseconds
    frame_duration_ms: u32,

    /// Last frame timestamp
    last_frame_time: Instant,

    /// Frame counter for statistics
    frame_count: u64,

    /// Accumulated time for FPS calculation
    fps_accumulator: Duration,

    /// Current FPS reading
    current_fps: f32,

    /// Whether frame limiting is enabled (matches TheGlobalData->m_useFpsLimit)
    limit_enabled: bool,
}

impl FrameTimer {
    /// Create new frame timer with target FPS
    /// Matches C++ GameEngine::setFramesPerSecondLimit()
    pub fn new(target_fps: u32) -> Self {
        let frame_duration_ms = if target_fps > 0 {
            1000 / target_fps
        } else {
            16 // Default to ~60 FPS
        };

        Self {
            target_fps,
            frame_duration_ms,
            last_frame_time: Instant::now(),
            frame_count: 0,
            fps_accumulator: Duration::ZERO,
            current_fps: 0.0,
            limit_enabled: true,
        }
    }

    /// Begin new frame, returns delta time since last frame
    /// Matches C++ GameEngine::execute() frame timing logic
    pub fn begin_frame(&mut self) -> Duration {
        let now = Instant::now();
        let delta = now.duration_since(self.last_frame_time);
        self.last_frame_time = now;
        self.frame_count += 1;

        // Update FPS counter
        self.fps_accumulator += delta;
        if self.fps_accumulator.as_secs() >= 1 {
            self.current_fps = self.frame_count as f32 / self.fps_accumulator.as_secs_f32();
            self.frame_count = 0;
            self.fps_accumulator = Duration::ZERO;
        }

        delta
    }

    /// Wait to maintain target frame rate
    /// Matches C++ GameEngine::execute() frame limiting with Sleep(0) and timeGetTime()
    pub fn limit_frame_rate(&self) {
        if !self.limit_enabled || self.target_fps == 0 {
            return;
        }

        let elapsed = self.last_frame_time.elapsed();
        let target_duration = Duration::from_millis(self.frame_duration_ms as u64);

        if elapsed < target_duration {
            let deadline = self.last_frame_time + target_duration;
            // Sleep away the bulk of the idle frame time, then use a short spin only for
            // sub-millisecond scheduling precision. A pure yield spin burns a full core.
            loop {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let remaining = deadline - now;
                if remaining > Duration::from_millis(2) {
                    std::thread::sleep(remaining - Duration::from_millis(1));
                } else {
                    std::thread::yield_now();
                }
            }
        }
    }

    /// Get current FPS reading
    pub fn get_fps(&self) -> f32 {
        self.current_fps
    }

    /// Enable or disable frame limiting
    pub fn set_limit_enabled(&mut self, enabled: bool) {
        self.limit_enabled = enabled;
    }
}

#[cfg(target_arch = "wasm32")]
struct BrowserConsole;

#[cfg(target_arch = "wasm32")]
impl Write for BrowserConsole {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let message = String::from_utf8_lossy(bytes);
        web_sys::console::log_1(&message.trim_end().into());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Parse log level string to LevelFilter
/// Matches C++ debug levels: ERROR, WARN, INFO, DEBUG, TRACE
fn parse_level(level: &str) -> LevelFilter {
    match level.to_lowercase().as_str() {
        "error" => LevelFilter::Error,
        "warn" | "warning" => LevelFilter::Warn,
        "debug" => LevelFilter::Debug,
        "trace" => LevelFilter::Trace,
        _ => LevelFilter::Info,
    }
}

/// Main entry point - equivalent to WinMain() in C++ version
///
/// Initialization sequence (matches C++ WinMain.cpp lines 850-1043):
/// 1. Parse command line arguments
/// 2. Initialize logging system (DEBUG_INIT)
/// 3. Setup version information
/// 4. Create single instance mutex
/// 5. Create window and event loop
/// 6. Initialize subsystems in correct order
/// 7. Run game loop (GameMain)
/// 8. Clean shutdown
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    #[cfg(gpui_menu_native)]
    if generals_main::gpui_menu::run_child_if_requested() {
        return;
    }
    run_desktop(run_application(Vec::new()));
}

#[cfg(not(target_arch = "wasm32"))]
fn run_desktop<T>(application: impl std::future::Future<Output = T>) -> T {
    // Synchronous callbacks run on the UI thread. Expose a handle for network
    // tasks without driving Tokio on this thread, where LAN setup and live
    // sessions must be able to call Handle::block_on and Runtime::block_on.
    #[cfg(feature = "network")]
    let runtime = tokio::runtime::Runtime::new().expect("create network runtime");
    #[cfg(feature = "network")]
    let _entered = runtime.enter();
    pollster::block_on(application)
}

#[cfg(all(test, feature = "network", not(target_arch = "wasm32")))]
#[test]
fn desktop_callbacks_can_drive_both_network_runtimes() {
    run_desktop(async {
        let handle = tokio::runtime::Handle::current();
        let worker = tokio::spawn(async { 42 });
        assert_eq!(handle.block_on(worker).unwrap(), 42);
        let session = tokio::runtime::Builder::new_current_thread().build().unwrap();
        assert_eq!(session.block_on(async { 7 }), 7);
    });
}

#[cfg(all(feature = "network", target_arch = "wasm32"))]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    run_application(Vec::new()).await;
}

#[cfg(all(not(feature = "network"), target_arch = "wasm32"))]
fn main() {
    std::panic::set_hook(Box::new(|panic| {
        web_sys::console::error_1(&panic.to_string().into());
    }));
    wasm_bindgen_futures::spawn_local(async {
        match browser_assets::load_archives().await {
            Ok(archives) => run_application(archives).await,
            Err(error) => web_sys::console::error_1(&error.into()),
        }
    });
}

#[cfg(all(not(feature = "network"), target_arch = "wasm32"))]
mod browser_assets;

async fn run_application(archive_images: Vec<generals_main::assets::archive::ArchiveImage>) {
    let _main_services_scope = generals_main::main_services::MainServicesScope::new();
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(err) = set_working_directory_to_executable() {
        warn!(
            "Failed to set working directory to executable path: {}",
            err
        );
    }

    // =========================================================================
    // PHASE 1: COMMAND LINE PARSING (matches WinMain.cpp:893-906)
    // =========================================================================
    let startup_args = command_line::CommandLineArgs::startup_args();
    if command_line::CommandLineArgs::wants_dx_stack_dump_from_args(&startup_args) {
        command_line::CommandLineArgs::emit_dx_stack_dump_from_args(&startup_args);
        return;
    }

    let cmd_args = match command_line::initialize_command_line() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("Failed to parse command line: {err:?}");
            std::process::exit(1);
        }
    };

    // Check for help flag
    if cmd_args.wants_help() {
        CommandLineArgs::print_help();
        return;
    }

    // =========================================================================
    // PHASE 2: LOCALIZATION SETUP
    // =========================================================================
    let initial_language = cmd_args
        .language
        .clone()
        .unwrap_or_else(|| "English".to_string());
    generals_main::localization::init(&initial_language);
    info!("Language set to: {}", initial_language);

    // =========================================================================
    // PHASE 3: LOGGING INITIALIZATION (matches DEBUG_INIT, WinMain.cpp:978)
    // =========================================================================
    let level = parse_level(&cmd_args.get_log_level());
    let mut logger = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info"),
    );
    // env_logger's timestamp uses the native SystemTime clock.
    #[cfg(target_arch = "wasm32")]
    logger
        .format_timestamp(None)
        .target(env_logger::Target::Pipe(Box::new(BrowserConsole)));
    logger
        .filter_level(level)
        .filter_module("generals_main::graphics", log::LevelFilter::Warn) // Reduce graphics noise
        .filter_module("generals_main::assets::models", log::LevelFilter::Info)
        .filter_module(
            "game_engine::common::system::big_file_system",
            log::LevelFilter::Warn,
        )
        .filter_module("wgpu_core", log::LevelFilter::Warn) // Reduce wgpu verbosity
        .filter_module("wgpu_hal", log::LevelFilter::Warn)
        .init();

    // =========================================================================
    // PHASE 4: BANNER AND VERSION INFO
    // =========================================================================
    println!("================================================================================");
    println!("  Command & Conquer Generals Zero Hour");
    println!("  Rust Port - Version 0.1.0");
    println!("  (c) 2001-2003 Electronic Arts Inc.");
    println!("  GPL v3 License");
    println!("================================================================================");
    let _ = std::io::stdout().flush();

    info!("Starting game initialization sequence...");

    // Publish CommonServices for subsystem initialization. Engine later pushes
    // its own WorldServices common on TLS.
    let _boot_common = CommonServicesScope::new();

    // =========================================================================
    // PHASE 6: VERSION SYSTEM INITIALIZATION (matches WinMain.cpp:982-986)
    // =========================================================================
    generals_main::version::initialize_version_system();
    debug!("Version system initialized");

    // =========================================================================
    // PHASE 7: SINGLE INSTANCE CHECK (matches WinMain.cpp:1001-1026)
    // =========================================================================
    #[cfg(not(target_arch = "wasm32"))]
    let _instance_guard = match generals_main::single_instance::create_startup_instance_guard(
        &cmd_args,
    ) {
        Ok(guard) => guard,
        Err(err) => {
            warn!("Could not acquire Generals single-instance lock: {err}");
            cleanup_and_exit();
            return;
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    debug!("Single instance mutex created");

    // =========================================================================
    // PHASE 9: EVENT LOOP AND WINDOW CREATION (matches initializeAppWindows)
    // =========================================================================
    info!("Creating event loop and window...");

    // Create EventLoop (only one allowed per application).
    // Windowed macOS must be Regular so the OS window actually appears.
    let runtime_host_headless = cmd_args
        .get_option_value("runtime_host")
        .map(|mode| mode.trim().eq_ignore_ascii_case("headless"))
        .unwrap_or(false);

    // GPUI owns the desktop window and event loop. The host chooses the
    // platform compositor before the engine creates its render target.
    #[cfg(gpui_menu_native)]
    if !runtime_host_headless
        && cmd_args.get_option_value("menu_backend").map(String::as_str) == Some("gpui")
    {
        let (width, height) = resolve_startup_resolution(&cmd_args);
        let cmd_args = Arc::new(cmd_args);
        if let Err(e) = generals_main::cnc_game_engine::run_cnc_game_in_gpui(
            width,
            height,
            cmd_args,
            archive_images,
        ) {
            error!("Game failed: {}", e);
            cleanup_and_exit();
            std::process::exit(1);
        }
        info!("Game exited successfully");
        cleanup_and_exit();
        return;
    }

    let event_loop = match generals_main::win_main::create_host_event_loop(runtime_host_headless) {
        Ok(event_loop) => event_loop,
        Err(e) => {
            error!("Failed to create event loop: {}", e);
            cleanup_and_exit();
            std::process::exit(1);
        }
    };

    let (width, height) = resolve_startup_resolution(&cmd_args);
    #[cfg(not(target_arch = "wasm32"))]
    let window_attributes = if runtime_host_headless {
        generals_main::win_main::startup_headless_window_attributes(width, height)
    } else {
        let (is_windowed, is_fullscreen) = resolve_window_mode(&cmd_args);
        // Centering runs inside Event::Resumed once ActiveEventLoop::primary_monitor()
        // is available, avoiding platform FFI before the event loop starts.
        generals_main::win_main::startup_window_attributes(
            width,
            height,
            is_windowed,
            is_fullscreen,
            None,
        )
    };

    #[cfg(target_arch = "wasm32")]
    let window_attributes = {
        use winit::platform::web::WindowAttributesExtWebSys;
        generals_main::win_main::startup_window_attributes(width, height, true, false, None)
            .with_append(true)
    };

    // =========================================================================
    // PHASE 11: GAME MAIN LOOP (matches GameMain call, WinMain.cpp:1043)
    // Subsystem initialization is owned by CnCGameEngine::new(), matching C++ ordering.
    // =========================================================================
    info!("Starting game main loop...");
    let _ = std::io::stdout().flush();

    // Call GameMain (matching C++ pattern: WinMain -> GameMain)
    let cmd_args = Arc::new(cmd_args);
    if let Err(e) = game_main(cmd_args, event_loop, window_attributes, archive_images).await {
        error!("Game failed: {}", e);
        cleanup_and_exit();
        std::process::exit(1);
    }

    // =========================================================================
    // PHASE 12: CLEAN SHUTDOWN
    // =========================================================================
    #[cfg(not(target_arch = "wasm32"))]
    {
        info!("Game exited successfully");
        cleanup_and_exit();
    }
}

/// GameMain - equivalent to GameMain() in C++ GameMain.cpp
///
/// Creates the game engine, initializes it, runs it, then cleans up.
/// This is the main game loop that handles all rendering, input, and logic updates.
///
/// # Arguments
/// * `cmd_args` - Parsed command line arguments
/// * `window` - The main application window (winit)
/// * `event_loop` - The event loop for handling OS events
///
/// # Returns
/// * `Ok(())` on successful execution and clean shutdown
/// * `Err(e)` on any error during game execution
async fn game_main(
    cmd_args: Arc<CommandLineArgs>,
    event_loop: EventLoop<()>,
    window_attributes: WindowAttributes,
    archive_images: Vec<generals_main::assets::archive::ArchiveImage>,
) -> anyhow::Result<()> {
    info!("Entering game main loop...");

    // Run the main CNC game engine (which handles all initialization including assets)
    // This runs the complete game loop including:
    // - Asset loading from BIG files
    // - Graphics rendering (wgpu)
    // - Audio playback (rodio)
    // - Input handling (winit events)
    // - Game logic updates
    // - UI rendering
    // - Network synchronization
    // - Save/Load system
    generals_main::cnc_game_engine::run_cnc_game_with_archive_images(
        event_loop,
        window_attributes,
        cmd_args,
        archive_images,
    )
    .await?;

    // Cleanup happens automatically with Rust RAII
    info!("Game main loop completed");
    Ok(())
}

/// Cleanup and exit - equivalent to C++ cleanup in WinMain
///
/// Performs orderly shutdown of all systems:
/// 1. Close single instance mutex
/// 2. Shutdown subsystems
/// 3. Close debug log
///
/// This function ensures all resources are properly released before exit.
fn cleanup_and_exit() {
    debug!("Starting cleanup sequence...");

    // =========================================================================
    // STEP 2: Close Single Instance Mutex
    // =========================================================================
    // The entry point keeps its guard through cleanup, then drops it.
    debug!("Single instance mutex remains held through cleanup");

    // The native engine's owned subsystem manager shuts down with its engine.

    // =========================================================================
    // STEP 4: Reset the shared GameEngine slot (matches C++ TheGameEngine = NULL)
    // =========================================================================
    clear_game_engine();
    debug!("Common GameEngine slot cleared");

    // =========================================================================
    // STEP 5: Version System Cleanup (matches delete TheVersion)
    // =========================================================================
    // Version system cleanup happens automatically in Rust

    // =========================================================================
    // STEP 6: Memory Manager Shutdown (matches shutdownMemoryManager())
    // =========================================================================
    // Rust's memory management handles this automatically

    // =========================================================================
    // STEP 7: Debug System Shutdown (matches DEBUG_SHUTDOWN())
    // =========================================================================
    debug!("Cleanup sequence completed");

    // Flush any remaining log messages
    log::logger().flush();
}

#[cfg(not(target_arch = "wasm32"))]
fn set_working_directory_to_executable() -> anyhow::Result<()> {
    let exe_path = std::env::current_exe()?;
    let exe_dir = exe_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Executable path has no parent"))?;
    let current = std::env::current_dir()?;
    if current != exe_dir {
        std::env::set_current_dir(exe_dir)?;
    }

    if Path::new(".").canonicalize()? != exe_dir.canonicalize()? {
        return Err(anyhow::anyhow!(
            "Failed to normalize working directory to {}",
            exe_dir.display()
        ));
    }
    Ok(())
}

fn resolve_window_mode(cmd_args: &CommandLineArgs) -> (bool, bool) {
    // Match C++ parser behavior: last explicit mode flag wins by argument order.
    match cmd_args.last_window_mode_override() {
        Some(true) => (true, false),
        Some(false) => (false, true),
        None => {
            // C++ WinMain defaults to fullscreen-style startup unless -win is supplied.
            (false, true)
        }
    }
}

fn parse_u32_option(cmd_args: &CommandLineArgs, option: &str) -> Option<u32> {
    let Some(value) = cmd_args.get_option_value(option) else {
        return None;
    };

    match value.parse::<u32>() {
        Ok(0) => None,
        Ok(value) => Some(value),
        Err(err) => {
            warn!("Ignoring invalid {} value '{}': {err}", option, value);
            None
        }
    }
}

fn resolve_startup_resolution(cmd_args: &CommandLineArgs) -> (u32, u32) {
    const DEFAULT_XRESOLUTION: u32 = 800;
    const DEFAULT_YRESOLUTION: u32 = 600;

    let explicit_width = cmd_args
        .width
        .or_else(|| parse_u32_option(cmd_args, "xres"));
    let explicit_height = cmd_args
        .height
        .or_else(|| parse_u32_option(cmd_args, "yres"));

    match (explicit_width, explicit_height) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, DEFAULT_YRESOLUTION),
        (None, Some(height)) => (DEFAULT_XRESOLUTION, height),
        (None, None) => (DEFAULT_XRESOLUTION, DEFAULT_YRESOLUTION),
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandLineArgs, resolve_window_mode};

    #[test]
    fn last_explicit_window_mode_wins_for_startup_mode() {
        let args = vec![
            "generals".to_string(),
            "-fullscreen".to_string(),
            "-win".to_string(),
        ];

        let parsed = CommandLineArgs::parse_from_args(args).unwrap();
        assert_eq!(resolve_window_mode(&parsed), (true, false));

        let reverse = vec![
            "generals".to_string(),
            "-win".to_string(),
            "-fullscreen".to_string(),
        ];
        let parsed_reverse = CommandLineArgs::parse_from_args(reverse).unwrap();
        assert_eq!(resolve_window_mode(&parsed_reverse), (false, true));
    }
}
