//! LOD Manager - Integrated into 3D Renderer
//!
//! This module coordinates LOD calculations for the 3D rendering pipeline.

use super::prototype_loader;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use ww3d_assets::{assets::AssetManager, prototypes::LodModelPrototype};

