//! Particle Loader Implementation
//!
//! This module implements loading particle systems from W3D files,
//! corresponding to the part_ldr.h/cpp functionality in the C++ version.

use super::buffer::{FrameMode, RenderMode};
use super::emitter::ParticleEmitter;
use super::properties::*;
use binrw::{BinRead, BinReaderExt};
use glam::Vec3;
use std::io::{Read, Seek};

#[derive(Debug, Clone, BinRead, binrw::BinWrite)]
#[brw(little)]
pub struct W3dEmitterPropertyStruct {
    pub color_keyframes: u32,
    pub opacity_keyframes: u32,
    pub size_keyframes: u32,
    pub velocity_keyframes: u32,
    pub rotation_keyframes: u32,
    pub frame_keyframes: u32,
    pub blur_time_keyframes: u32,
    pub lifetime: f32,
    pub emission_rate: f32,
    pub max_emissions: u32,
    pub velocity: [f32; 3],
    pub acceleration: [f32; 3],
    pub min_tint: [f32; 3],
    pub max_tint: [f32; 3],
    pub start_size: f32,
    pub end_size: f32,
    pub mass: f32,
    pub bounce: f32,
    pub friction: f32,
    pub elasticity: f32,
    pub wind_influence: f32,
    pub particle_up_vector: [f32; 3],
    pub position_random: [f32; 3],
    pub velocity_random: [f32; 3],
    pub position_random_is_local: u32,
    pub velocity_random_is_local: u32,
    pub gravity: f32,
    pub particle_lifetime: f32,
    pub texture_checksum: u32,
    pub shader_checksum: u32,
}

