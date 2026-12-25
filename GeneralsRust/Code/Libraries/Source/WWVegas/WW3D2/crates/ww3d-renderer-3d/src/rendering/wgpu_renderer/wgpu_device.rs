//! WGPU Device Management
//!
//! This module provides device management functionality for WGPU,
//! replacing DirectX8 device management.

use crate::core::error::{Error, RendererResult};
use std::sync::Arc;
use wgpu::{Adapter, Device, Instance, Queue, Surface};

