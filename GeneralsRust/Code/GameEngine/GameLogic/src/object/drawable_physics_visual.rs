//! GameLogic `Drawable::draw` physics-visual apply seam.
//!
//! C++ `applyPhysicsXform` runs here (after instance, before draw modules).
//! The exact `calcPhysicsXform` port lives in `game-client-rust` and cannot
//! be imported (GameClient depends on GameLogic). This module applies the
//! C++ gate on `show_client_physics` and leaves the matrix unchanged when
//! no frozen calc result is available. The Main host present path runs the
//! full calc.

use crate::common::Matrix3D;
use game_engine::common::ini::get_global_data;
use glam::{Mat4, Vec3};

/// Apply C++ `applyPhysicsXform` gates. Without a GameClient calc result the
/// matrix is unchanged (fail-closed, not an approximation from saved loco).
#[must_use]
pub fn apply_if_gated(base: Matrix3D) -> Matrix3D {
    if !show_client_physics() {
        return base;
    }
    base
}

fn show_client_physics() -> bool {
    get_global_data()
        .map(|data| data.read().show_client_physics)
        .unwrap_or(true)
}
