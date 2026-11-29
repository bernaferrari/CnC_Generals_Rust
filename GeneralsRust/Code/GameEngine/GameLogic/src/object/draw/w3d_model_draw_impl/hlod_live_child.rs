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

pub fn register_hlod_live_child_capture_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: Option<HlodLiveChildCaptureHook>,
) {
    if let Ok(mut slot) = services.hlod_live_child_capture_hook().write() {
        *slot = hook;
    }
}

/// Ownerless compatibility registration. Production installers must use the
/// explicit `_in` form so a foreign active world is never selected.
pub fn register_hlod_live_child_capture_hook(hook: Option<HlodLiveChildCaptureHook>) {
    let services = crate::system::engine_stores::active_services();
    register_hlod_live_child_capture_hook_in(&services, hook);
}

pub fn try_capture_hlod_live_child_states_in(
    services: &crate::system::engine_stores::WorldServices,
    request: &HlodLiveChildCaptureRequest<'_>,
) -> Option<Vec<HlodLiveChildState>> {
    let hook = services.hlod_live_child_capture_hook().read().ok()?.clone()?;
    hook(request)
}

/// Ownerless compatibility capture. Bound production modules use the narrow
/// owner port instead of this active-service lookup.
pub fn try_capture_hlod_live_child_states(
    request: &HlodLiveChildCaptureRequest<'_>,
) -> Option<Vec<HlodLiveChildState>> {
    let services = crate::system::engine_stores::active_services();
    try_capture_hlod_live_child_states_in(&services, request)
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

/// Ownerless compatibility publication for harnesses that have no bound
/// Drawable visual owner.
pub fn publish_hlod_live_child_states(object_id: ObjectID, states: Vec<HlodLiveChildState>) {
    let services = crate::system::engine_stores::active_services();
    publish_hlod_live_child_states_in(&services, object_id, states);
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

/// Ownerless compatibility take for harnesses that have no bound Drawable
/// visual owner.
pub fn take_hlod_live_child_states(object_id: ObjectID) -> Option<Vec<HlodLiveChildState>> {
    let services = crate::system::engine_stores::active_services();
    take_hlod_live_child_states_in(&services, object_id)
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

/// Ownerless compatibility peek for harnesses that have no bound Drawable
/// visual owner.
pub fn peek_hlod_live_child_states(object_id: ObjectID) -> Option<Vec<HlodLiveChildState>> {
    let services = crate::system::engine_stores::active_services();
    peek_hlod_live_child_states_in(&services, object_id)
}

#[cfg(test)]
mod hlod_live_child_tests {
    use super::*;

    #[test]
    fn store_round_trips_committed_live_states() {
        let object_id = 4242;
        let live = HlodLiveChildState {
            name: "Body".to_string(),
            hidden: false,
            local_transform: Matrix3D::from_translation(glam::Vec3::new(4.0, 5.0, 6.0)),
            uv_animations_disabled: false,
        };
        publish_hlod_live_child_states(object_id, vec![live.clone()]);
        let taken = take_hlod_live_child_states(object_id).expect("published states");
        assert_eq!(taken, vec![live]);
        assert!(take_hlod_live_child_states(object_id).is_none());
    }

    #[test]
    fn explicit_world_store_does_not_use_foreign_active_world() {
        let _serial = crate::test_sync::lock();
        let owner = crate::system::engine_stores::new_world_services();
        let foreign = crate::system::engine_stores::new_world_services();
        let object_id = 4243;
        let owner_state = HlodLiveChildState {
            name: "Owner.Body".to_string(),
            hidden: false,
            local_transform: Matrix3D::IDENTITY,
            uv_animations_disabled: false,
        };
        let foreign_state = HlodLiveChildState {
            name: "Foreign.Body".to_string(),
            hidden: true,
            local_transform: Matrix3D::IDENTITY,
            uv_animations_disabled: true,
        };
        crate::system::engine_stores::with_world_services(&foreign, || {
            publish_hlod_live_child_states_in(&foreign, object_id, vec![foreign_state.clone()]);
            publish_hlod_live_child_states_in(&owner, object_id, vec![owner_state.clone()]);
            assert_eq!(
                peek_hlod_live_child_states_in(&owner, object_id),
                Some(vec![owner_state.clone()])
            );
            assert_eq!(take_hlod_live_child_states_in(&owner, object_id), Some(vec![owner_state]));
            assert_eq!(
                peek_hlod_live_child_states_in(&foreign, object_id),
                Some(vec![foreign_state])
            );
            let _ = take_hlod_live_child_states_in(&foreign, object_id);
        });
    }
}
