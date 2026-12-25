//! W3D Bone Hierarchy — delegates to ww3d-animation's HTreeClass.
//!
//! This module provides the GameClient-facing skeleton type used by the
//! rendering pipeline. It wraps `HTreeClass` from the `ww3d-animation`
//! crate and exposes bone transforms to the rest of the GameClient W3D layer.
//!
//! C++ Reference: HTreeClass in htree.h / htree.cpp

use glam::{Mat4, Quat, Vec3};
use ww3d_animation::HTreeClass;

