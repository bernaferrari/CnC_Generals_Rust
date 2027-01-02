//! Camera views, screen effects, mapped images and fullscreen movies.
//!
//! Main owns the GPU surface and presents; this module holds the state and the
//! passes it draws from.

pub mod cinematic_camera;
pub mod display_fx;
pub(crate) mod fullscreen_movie;
pub mod image;
pub mod shader_filter;
pub mod shadow_pass;
pub mod status_circle;
pub mod view;
pub mod view_aabb;
pub mod view_filter;

pub use display_fx::DrawImageMode;
pub use image::{Image, ImageCollection};
