//! W3D-specific ghost object snapshot layer — host facade.
//!
//! The ghost-object store, scene-event queue, snapshots, and Snapshotable xfer
//! moved to `generals_sim::w3d_ghost` (C++ `W3DGhostObject.cpp`). This facade
//! keeps the device-facing capture hooks that bind `ModelDrawState` and the
//! per-world `engine_stores` handle, and re-exports the sim owner unchanged.

use std::sync::{Arc, RwLock};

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
    pub object_id: u32,
    pub drawable_id: u32,
    pub drawable_effectively_hidden: bool,
    pub drawable_transform: Matrix3x4,
    pub drawable_scale: [f32; 3],
    pub model_draws: Vec<generals_presentation::draw::ModelDrawState>,
    pub geometry: ParentGeometrySnapshot,
}

pub type W3DGhostSnapshotCaptureSourceHook =
    Arc<dyn Fn(u32) -> Option<W3DGhostSnapshotCaptureSource> + Send + Sync>;

pub type W3DGhostSnapshotCaptureHook =
    Arc<dyn Fn(u32) -> Option<W3DGhostSnapshotCapture> + Send + Sync>;

pub fn register_w3d_ghost_snapshot_capture_hook(hook: Option<W3DGhostSnapshotCaptureHook>) {
    let services = crate::system::engine_stores::active_services();
    if let Ok(mut slot) = services.w3d_ghost_snapshot_capture_hook().write() {
        *slot = hook;
    }
}

pub fn capture_w3d_ghost_snapshot(object_id: u32) -> Option<W3DGhostSnapshotCapture> {
    let services = crate::system::engine_stores::active_services();
    let hook = services
        .w3d_ghost_snapshot_capture_hook()
        .read()
        .ok()?
        .clone()?;
    hook(object_id)
}

/// Register the device-facing source hook.  Unlike the final capture hook,
/// this cannot be consumed by PartitionData until a renderer has materialized
/// exact `RenderObjectState` values from the live W3D object.
pub fn register_w3d_ghost_snapshot_capture_source_hook(
    hook: Option<W3DGhostSnapshotCaptureSourceHook>,
) {
    let services = crate::system::engine_stores::active_services();
    if let Ok(mut slot) = services.w3d_ghost_snapshot_capture_source_hook().write() {
        *slot = hook;
    }
}

pub fn capture_w3d_ghost_snapshot_source(object_id: u32) -> Option<W3DGhostSnapshotCaptureSource> {
    let services = crate::system::engine_stores::active_services();
    let hook = services
        .w3d_ghost_snapshot_capture_source_hook()
        .read()
        .ok()?
        .clone()?;
    hook(object_id)
}

/// Active non-network W3D ghost scene owner used by the runtime hooks and Main
/// render ingress. Keeping its scene queue separate from the generic
/// Snapshotable manager preserves the C++ render payload without downcasts.
pub fn the_w3d_ghost_object_manager() -> Arc<RwLock<W3DGhostObjectManager>> {
    Arc::clone(crate::system::engine_stores::active_services().w3d_ghost_objects())
}
