//! # Particle System Performance Optimization
//!
//! Advanced performance optimization and LOD system for particles,
//! matching C++ behavior while adding modern GPU optimizations.

use std::collections::{BTreeMap, VecDeque};
use crate::ClientInstant as Instant;

use super::particle_manager::*;
use super::particle_system::*;
use glam::Vec3;

// Extension trait to add optimization methods to ParticleSystem
pub trait ParticleSystemOptimization {
    fn set_burst_count_multiplier(&mut self, multiplier: f32);
    fn set_burst_delay_multiplier(&mut self, multiplier: f32);
    fn set_size_multiplier(&mut self, multiplier: f32);
    fn start_timestamp(&self) -> u32;
}

// This would be implemented as part of the ParticleSystem impl
// For now, just declare the interface
impl ParticleSystemOptimization for ParticleSystem {
    fn set_burst_count_multiplier(&mut self, multiplier: f32) {
        self.count_coeff = multiplier;
    }

    fn set_burst_delay_multiplier(&mut self, multiplier: f32) {
        self.delay_coeff = multiplier;
    }

    fn set_size_multiplier(&mut self, multiplier: f32) {
        self.size_coeff = multiplier;
    }

    fn start_timestamp(&self) -> u32 {
        self.start_timestamp
    }
}

