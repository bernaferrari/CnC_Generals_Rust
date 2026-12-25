//! OS Display Integration Module
//!
//! Provides platform-specific display management:
//! - Display mode enumeration and switching
//! - Window management (fullscreen, windowed, borderless)
//! - Multi-monitor support
//! - Display settings persistence
//! - Gamma/brightness control

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Display mode representation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DisplayMode {
    /// Width in pixels
    pub width: u32,
    /// Height in pixels
    pub height: u32,
    /// Bits per pixel (color depth)
    pub bits_per_pixel: u32,
    /// Refresh rate in Hz
    pub refresh_rate: u32,
}

impl DisplayMode {
    pub fn new(width: u32, height: u32, bits_per_pixel: u32, refresh_rate: u32) -> Self {
        Self {
            width,
            height,
            bits_per_pixel,
            refresh_rate,
        }
    }

    /// Get aspect ratio as a float
    pub fn aspect_ratio(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    /// Get total pixel count
    pub fn pixel_count(&self) -> u32 {
        self.width * self.height
    }

}

impl Default for DisplayMode {
    fn default() -> Self {
        Self {
            width: 1024,
            height: 768,
            bits_per_pixel: 32,
            refresh_rate: 60,
        }
    }
}

/// Monitor information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Monitor {
    /// Monitor index
    pub index: usize,
    /// Monitor name
    pub name: String,
    /// Whether this is the primary monitor
    pub is_primary: bool,
    /// Current display mode
    pub current_mode: DisplayMode,
    /// Supported display modes
    pub supported_modes: Vec<DisplayMode>,
    /// Monitor physical position (for multi-monitor setups)
    pub position_x: i32,
    pub position_y: i32,
}

impl Monitor {
    pub fn new(index: usize) -> Self {
        Self {
            index,
            name: format!("Monitor {}", index),
            is_primary: index == 0,
            current_mode: DisplayMode::default(),
            supported_modes: vec![DisplayMode::default()],
            position_x: 0,
            position_y: 0,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_mode_creation() {
        let mode = DisplayMode::new(1920, 1080, 32, 60);
        assert_eq!(mode.width, 1920);
        assert_eq!(mode.height, 1080);
        assert_eq!(mode.bits_per_pixel, 32);
        assert_eq!(mode.refresh_rate, 60);
    }

    #[test]
    fn test_aspect_ratio() {
        let mode_16_9 = DisplayMode::new(1920, 1080, 32, 60);
        assert!(mode_16_9.is_16_9());
        assert!(!mode_16_9.is_4_3());

        let mode_4_3 = DisplayMode::new(1024, 768, 32, 60);
        assert!(!mode_4_3.is_16_9());
        assert!(mode_4_3.is_4_3());
    }

    #[test]
    fn test_monitor_resolutions() {
        let monitor = Monitor::new(0);
        let resolutions = monitor.get_resolutions();
        assert!(!resolutions.is_empty());
    }

}
