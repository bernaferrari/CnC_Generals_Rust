//! W3D-specific ghost object snapshot layer — host facade.
//!
//! The ghost-object store, scene-event queue, snapshots, and Snapshotable xfer
//! moved to `generals_sim::w3d_ghost` (C++ `W3DGhostObject.cpp`). This facade
//! keeps the device-facing capture hooks that bind `ModelDrawState` and the
//! per-world `engine_stores` handle, and re-exports the sim owner unchanged.

use std::sync::Arc;

pub use generals_sim::w3d_ghost::*;
