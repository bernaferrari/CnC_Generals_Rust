// Live HLOD child snapshot captured at the W3DModelDraw commit boundary.
// C++ W3DGhostObject.cpp:98-128 clones the live RenderObj after this frame's
// anim/bone application. Included into w3d_model_draw; parent already imports
// Matrix3D / ObjectID / bone visibility helpers.

use std::sync::Arc;

/// One HLOD child after this frame's live hierarchy walk (hoisted to
/// `generals_presentation::client_dto`).
pub(crate) use generals_presentation::client_dto::HlodLiveChildState;

/// Inputs the optional renderer-owned capture adapter needs at commit time.
pub(crate) struct HlodLiveChildCaptureRequest<'a> {
    pub(crate) object_id: ObjectID,
    pub(crate) model_name: &'a str,
    pub(crate) bone_overrides: &'a [BoneOverrideState],
    pub(crate) sub_object_visibility: &'a [SubObjectVisibilityState],
    pub(crate) animation_name: Option<&'a str>,
    pub(crate) animation_time: f32,
}

pub(crate) type HlodLiveChildCaptureHook =
    Arc<dyn Fn(&HlodLiveChildCaptureRequest<'_>) -> Option<Vec<HlodLiveChildState>> + Send + Sync>;

pub(crate) fn try_capture_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    request: &HlodLiveChildCaptureRequest<'_>,
) -> Option<Vec<HlodLiveChildState>> {
    let hook = services.hlod_live_child_capture_hook()?;
    hook(request)
}

pub(crate) fn publish_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    object_id: ObjectID,
    states: Vec<HlodLiveChildState>,
) {
    if let Ok(mut store) = services.committed_live_states().lock() {
        store.insert(object_id, states);
    }
}

pub(crate) fn peek_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    object_id: ObjectID,
) -> Option<Vec<HlodLiveChildState>> {
    services
        .committed_live_states()
        .lock()
        .ok()
        .and_then(|store| store.get(&object_id).cloned())
}
