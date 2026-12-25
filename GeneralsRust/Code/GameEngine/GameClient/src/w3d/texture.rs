//! W3D Texture Management System

use super::W3DConfig;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{Device, Queue, Texture, TextureView};

pub struct W3DTexture {
    texture: Texture,
    view: TextureView,
    width: u32,
    height: u32,
}

