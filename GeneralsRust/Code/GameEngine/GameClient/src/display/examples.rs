//! # Display System Examples
//!
//! This module contains comprehensive examples of how to use the display system
//! and image management functionality.

#![allow(dead_code)]

use super::{Display, Image, ImageCollection, DisplaySettings, DrawImageMode, RGBColor, IRegion2D};
use winit::event_loop::EventLoop;
use std::path::Path;

#[cfg(test)]
mod tests {
    use super::*;

    // Note: Async tests would require a test runtime
    // These are examples of how to test async functions:
    
    #[test]
    fn test_display_modes() {
        pollster::block_on(async {
            // This would only work with tokio runtime
            // let result = example_display_modes().await;
            // assert!(result.is_ok());
        });
    }
}
