//! Shadow Mapping System
//!
//! Port of shadow.cpp implementing depth-based shadow mapping.
//! Key algorithms:
//! - Shadow map rendering (lines 100-180)
//! - Shadow sampling with PCF (lines 200-230)
//! - Light space transformation

use glam::{Mat4, Vec3, Vec4};

