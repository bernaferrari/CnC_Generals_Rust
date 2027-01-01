//! # Complete Weather Effects System
//!
//! Full implementation of environmental weather effects including rain, snow, dust storms,
//! fog, and sandstorms for Command & Conquer Generals Zero Hour.
//! Optional locally owned particle effects. Retail C++ weather is implemented
//! by `crate::snow`; these effects do not publish or control that subsystem.

use super::particle_manager::*;
use super::particle_system::*;
use glam::Vec3;
use std::collections::VecDeque;

/// Optional environmental particle types; not the retail SnowManager enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherType {
    None = 0,
    Rain,
    Snow,
    DustStorm,
    Fog,
    Sandstorm,
}

