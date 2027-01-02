//! # Display Module
//!
//! Modern graphics display system providing cross-platform rendering capabilities.
//!
//! This module contains the main display management system and image/texture handling
//! for the Command & Conquer Generals Zero Hour game client. It provides:
//!
//! - Cross-platform rendering using wgpu
//! - Image loading and management with various format support
//! - Display mode management (resolution, fullscreen/windowed)
//! - Drawing primitives (lines, rectangles, images)
//! - GPU resource management
//! - Error handling for graphics operations
//!
//! ## Key Components
//!
//! - [`Display`] - Main display management and rendering system
//! - [`Image`] - High-level image representation and texture management
//! - [`ImageCollection`] - Asset management for collections of images

use crate::system::SubsystemInterface;
use std::error::Error;

// Public modules
pub mod cinematic_camera;
pub mod client_draw_schedule;
pub mod display;
pub mod display_fx;
pub(crate) mod fullscreen_movie;
pub mod image;
pub mod shader_filter;
pub mod shadow_pass;
pub mod status_circle;
pub mod texture_system;
pub mod view;
pub mod view_filter;

pub use display::Display;
pub use display_fx::DrawImageMode;
pub use image::{Image, ImageCollection};

/// Legacy Display interface for compatibility
pub trait DisplayInterface: SubsystemInterface {
    fn draw(
        &mut self,
        fx: &mut display_fx::DisplayFxState,
        renderer: Option<&mut crate::gui::ui_renderer::UIRenderer>,
        owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
        ui: Option<&crate::core::subsystems::InGameUISubsystem>,
        client_frame: u32,
        client_fx: &crate::fx_list::FxClientState,
        projected_decals: &crate::radius_decal::ProjectedShadowManager,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<(), Box<dyn Error>>;
    fn draw_owned(
        &mut self,
        fx: &mut display_fx::DisplayFxState,
        renderer: Option<&mut crate::gui::ui_renderer::UIRenderer>,
        owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
        ui: Option<&crate::core::subsystems::InGameUISubsystem>,
        client_frame: u32,
        drawable_manager: &mut crate::drawable::DrawableManager,
        render_bridge: &mut crate::render_bridge::RenderBridge,
        client_fx: &crate::fx_list::FxClientState,
        projected_decals: &crate::radius_decal::ProjectedShadowManager,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<(), Box<dyn Error>>;
    fn preload_common_textures(&self) -> Result<(), Box<dyn Error>>;
}

/// Font library interface  
pub trait FontLibrary: SubsystemInterface {
    // Font operations
}

