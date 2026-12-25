//! Curve and spline implementation
//!
//! This module provides a comprehensive set of curve and spline types for 3D and 1D interpolation.
//! Based on the original C&C Generals Zero Hour WWMath library.

use crate::Vector3;

/// Trait for 1D curve evaluation and manipulation
pub trait Curve1D {
    /// Evaluate the curve at a given time
    fn evaluate(&mut self, time: f32) -> f32;

    /// Check if the curve is looping
    fn is_looping(&self) -> bool;

    /// Set whether the curve should loop
    fn set_looping(&mut self, looping: bool);

    /// Get the number of keyframes
    fn key_count(&self) -> usize;

    /// Get a keyframe at the specified index
    fn get_key(&self, index: usize) -> Option<(f32, f32, u32)>;

    /// Set the value of a keyframe at the specified index
    fn set_key(&mut self, index: usize, point: f32, extra: u32);

    /// Add a new keyframe, returns the index where it was inserted
    fn add_key(&mut self, point: f32, time: f32, extra: u32) -> usize;

    /// Remove a keyframe at the specified index
    fn remove_key(&mut self, index: usize);

    /// Clear all keyframes
    fn clear_keys(&mut self);

    /// Get the start time of the curve
    fn get_start_time(&self) -> f32;

    /// Get the end time of the curve
    fn get_end_time(&self) -> f32;
}

