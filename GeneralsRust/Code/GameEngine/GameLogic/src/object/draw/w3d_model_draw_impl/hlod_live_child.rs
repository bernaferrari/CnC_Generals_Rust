// Live HLOD child snapshot captured at the W3DModelDraw commit boundary.
// C++ W3DGhostObject.cpp:98-128 clones the live RenderObj after this frame's
// anim/bone application. Included into w3d_model_draw; parent already imports
// Matrix3D / ObjectID / bone visibility helpers.

use std::sync::Arc;

/// One HLOD child after this frame's live hierarchy walk.
///
/// `uv_animations_disabled` is ghost-route state only (C++ `disableUVAnimations`
/// `MAPPER_ID_LINEAR_OFFSET` pin). It must not mutate the shared live asset.
#[derive(Clone, Debug, PartialEq)]
pub struct HlodLiveChildState {
    pub name: String,
    pub hidden: bool,
    pub local_transform: Matrix3D,
    pub uv_animations_disabled: bool,
}

/// Which reconstruction served an exact HLOD ghost snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HlodGhostChildCapturePath {
    LiveHierarchy,
    BoneOverridesFallback,
}

/// Inputs the optional renderer-owned capture adapter needs at commit time.
pub struct HlodLiveChildCaptureRequest<'a> {
    pub object_id: ObjectID,
    pub model_name: &'a str,
    pub bone_overrides: &'a [BoneOverrideState],
    pub sub_object_visibility: &'a [SubObjectVisibilityState],
    pub animation_name: Option<&'a str>,
    pub animation_time: f32,
}

pub type HlodLiveChildCaptureHook =
    Arc<dyn Fn(&HlodLiveChildCaptureRequest<'_>) -> Option<Vec<HlodLiveChildState>> + Send + Sync>;

pub fn try_capture_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    request: &HlodLiveChildCaptureRequest<'_>,
) -> Option<Vec<HlodLiveChildState>> {
    let hook = services.hlod_live_child_capture_hook()?;
    hook(request)
}

pub fn publish_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    object_id: ObjectID,
    states: Vec<HlodLiveChildState>,
) {
    if let Ok(mut store) = services.committed_live_states().lock() {
        store.insert(object_id, states);
    }
}

pub fn take_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    object_id: ObjectID,
) -> Option<Vec<HlodLiveChildState>> {
    services
        .committed_live_states()
        .lock()
        .ok()
        .and_then(|mut store| store.remove(&object_id))
}

pub fn peek_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    object_id: ObjectID,
) -> Option<Vec<HlodLiveChildState>> {
    services
        .committed_live_states()
        .lock()
        .ok()
        .and_then(|store| store.get(&object_id).cloned())
}
