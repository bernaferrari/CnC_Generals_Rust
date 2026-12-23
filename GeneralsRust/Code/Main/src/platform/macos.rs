// macOS-specific platform implementation

use anyhow::Result;

/// The foreground simulation produces the poses needed for the next draw.
/// Keep its scheduling class independent of the thread that created the game.
pub(crate) fn configure_simulation_thread() {
    // SAFETY: this call takes no pointers, affects only the calling thread,
    // and zero is a valid relative priority for this QoS class.
    let result = unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0)
    };
    if result != 0 {
        log::warn!("Could not set simulation thread QoS ({result})");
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

/// Get macOS-specific system information
pub fn get_system_info() -> String {
    #[cfg(target_os = "macos")]
    {
        // Get macOS version using system_profiler or similar
        "macOS".to_string()
    }

    #[cfg(not(target_os = "macos"))]
    {
        "Unknown".to_string()
    }
}
