//! Animation Blending System
//!
//! This module implements the sophisticated animation blending and state
//! machine system that was a major feature of the original C++ WW3D2.
//! It allows smooth transitions between different animations and complex
//! animation state management.

use crate::combo::{HAnimCombo, HAnimComboData};
use crate::{
    AnimatedSoundMgr, HAnimClass, HTreeClass, embedded_sound_bone, has_embedded_sounds,
    trigger_sound,
};
use glam::Mat4;
// Avoid a circular dep on ww3d-renderer-3d (which depends on this crate).
// MeshClass is a local stub for blend skinning call sites; full mesh GPU path
// lives in ww3d-renderer-3d.
#[derive(Debug)]
pub struct MeshClass;

use std::collections::HashMap;
use std::sync::Arc;

/// Animation blend mode
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlendMode {
    /// Override previous animation completely
    Override,
    /// Additive blending
    Additive,
    /// Multiplicative blending
    Multiplicative,
    /// Lerp between animations
    Lerp,
}

/// Animation state in a state machine
#[derive(Debug, Clone)]
pub struct AnimationState {
    pub name: String,
    pub animation_name: String,
    pub playback_rate: f32,
    pub loop_animation: bool,
    pub transitions: Vec<AnimationTransition>,
}

/// Transition between animation states
#[derive(Debug, Clone)]
pub struct AnimationTransition {
    pub target_state: String,
    pub condition: TransitionCondition,
    pub blend_time: f32,
}

/// Conditions for state transitions
#[derive(Debug, Clone)]
pub enum TransitionCondition {
    /// Transition after time elapsed
    TimeElapsed(f32),
    /// Transition based on parameter value
    ParameterValue(String, f32),
    /// Transition on animation end
    AnimationEnd,
    /// Manual transition trigger
    Manual(String),
}

/// Helper methods for AnimationState
impl AnimationState {
    /// Create a new animation state
    pub fn new(
        name: String,
        animation_name: String,
        playback_rate: f32,
        loop_animation: bool,
    ) -> Self {
        Self {
            name,
            animation_name,
            playback_rate,
            loop_animation,
            transitions: Vec::new(),
        }
    }

}

// Helper functions removed - using glam's built-in methods instead

