// macOS-specific platform implementation

use anyhow::Result;

/// The foreground simulation produces the poses needed for the next draw.
/// Keep its scheduling class independent of the thread that created the game.
pub(crate) fn configure_simulation_thread() {
    #[cfg(feature = "game_client")]
    if let Err(error) = ww3d_engine::request_interactive_thread_qos() {
        log::warn!("Could not set simulation thread QoS ({error})");
    }
}

/// Initialize macOS-specific subsystems
pub fn initialize() -> Result<()> {
    log::info!("Initializing macOS platform");

    // Set up macOS-specific features
    #[cfg(target_os = "macos")]
    {
        // Enable high-resolution timer
        // macOS automatically provides nanosecond precision
    }

    Ok(())
}

/// Shutdown macOS-specific subsystems
pub fn shutdown() {
    log::info!("Shutting down macOS platform");

    #[cfg(target_os = "macos")]
    {
        // Clean up macOS-specific resources
    }
}

