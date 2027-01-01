//! Clocks that also run in a browser, where the standard ones panic.

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

use std::time::SystemTime;

/// The current date in the standard type, which saves and replays store.
pub fn wall_time() -> SystemTime {
    #[cfg(not(target_arch = "wasm32"))]
    return SystemTime::now();
    #[cfg(target_arch = "wasm32")]
    match web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH) {
        Ok(elapsed) => SystemTime::UNIX_EPOCH + elapsed,
        Err(before_epoch) => SystemTime::UNIX_EPOCH - before_epoch.duration(),
    }
}
