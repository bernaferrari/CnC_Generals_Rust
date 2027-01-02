//! W3D-specific ghost object snapshot layer — host facade.
//!
//! The ghost-object store, scene-event queue, snapshots, and Snapshotable xfer
//! moved to `generals_sim::w3d_ghost` (C++ `W3DGhostObject.cpp`). This facade
//! keeps the device-facing capture hooks that bind `ModelDrawState` and the
//! per-world `engine_stores` handle, and re-exports the sim owner unchanged.

use std::sync::Arc;

pub use generals_sim::w3d_ghost::*;

/// Exact logic-owned inputs available before a renderer-side W3D clone exists.
///
/// `W3DGhostSnapshotCapture` deliberately remains the only type accepted by
/// the PartitionData transition.  This source record exists so a device layer
/// can consume the real Drawable/W3DModelDraw output and materialize the
/// missing render-object fields later.  Keeping `model_draws` as the original
/// `ModelDrawState` prevents this seam from silently inventing a class, scale,
/// color, or sub-object transform from an asset name.
#[derive(Debug, Clone)]
pub struct W3DGhostSnapshotCaptureSource {
    pub(crate) object_id: u32,
    pub(crate) drawable_id: u32,
    pub(crate) drawable_effectively_hidden: bool,
    pub(crate) drawable_transform: Matrix3x4,
    pub(crate) drawable_scale: [f32; 3],
    pub(crate) model_draws: Vec<generals_presentation::draw::ModelDrawState>,
    pub(crate) geometry: ParentGeometrySnapshot,
}

pub(crate) type W3DGhostSnapshotCaptureSourceHook =
    Arc<dyn Fn(u32) -> Option<W3DGhostSnapshotCaptureSource> + Send + Sync>;

pub(crate) type W3DGhostSnapshotCaptureHook =
    Arc<dyn Fn(u32) -> Option<W3DGhostSnapshotCapture> + Send + Sync>;

pub fn register_w3d_ghost_snapshot_capture_hook(hook: Option<W3DGhostSnapshotCaptureHook>) {
    let services = crate::system::engine_stores::active_services();
    services.set_w3d_ghost_snapshot_capture_hook(hook);
}

/// Register the device-facing source hook.  Unlike the final capture hook,
/// this cannot be consumed by PartitionData until a renderer has materialized
/// exact `RenderObjectState` values from the live W3D object.
pub fn register_w3d_ghost_snapshot_capture_source_hook(
    hook: Option<W3DGhostSnapshotCaptureSourceHook>,
) {
    let services = crate::system::engine_stores::active_services();
    services.set_w3d_ghost_snapshot_capture_source_hook(hook);
}

