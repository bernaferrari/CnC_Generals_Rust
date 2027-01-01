//! Timing shared by gameplay subsystems and the rendering host.

use std::time::Duration;
/// A clock that also runs in a browser, where the standard one panics.
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

/// Frame timing information for game logic updates
/// Matches C++ WW3D::Sync() timing system from ww3d.cpp:1097-1101
#[derive(Debug, Clone, Copy)]
pub struct FrameTiming {
    /// Current frame number (matches WW3D::FrameCount)
    pub frame_number: u64,
    /// Time elapsed since last frame (delta time)
    pub delta_time: Duration,
    /// Total elapsed time since engine start
    pub total_time: Duration,
    /// Current frames per second
    pub fps: f32,
    /// Time when this frame started
    pub frame_start: Instant,
    /// Current sync time in milliseconds (matches WW3D::SyncTime)
    /// Reference: ww3d.h:291
    pub sync_time: u32,
    /// Previous sync time in milliseconds (matches WW3D::PreviousSyncTime)
    /// Reference: ww3d.h:297
    pub previous_sync_time: u32,
}

impl FrameTiming {
    /// Get delta time as seconds (f32)
    pub fn delta_seconds(&self) -> f32 {
        self.delta_time.as_secs_f32()
    }

    /// Get total time as seconds (f32)
    pub fn total_seconds(&self) -> f32 {
        self.total_time.as_secs_f32()
    }

    /// Get frame time in milliseconds (matches WW3D::Get_Frame_Time())
    /// Reference: ww3d.h:136
    pub fn frame_time_ms(&self) -> u32 {
        self.sync_time.wrapping_sub(self.previous_sync_time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_time_uses_wrapping_sync_ticks_independent_of_wall_time() {
        let timing = FrameTiming {
            frame_number: 5,
            delta_time: Duration::from_millis(16),
            total_time: Duration::from_secs(2),
            fps: 60.0,
            frame_start: Instant::now(),
            previous_sync_time: u32::MAX - 20,
            sync_time: 12,
        };
        assert_eq!(timing.frame_time_ms(), 33);
        assert_eq!(timing.delta_seconds(), 0.016);
        assert_eq!(timing.total_seconds(), 2.0);
    }
}
