//! Scripted movement state belongs to the same SessionView as native pose.
//! Transport queues and positional save records remain separate adapters.
use super::waypoint::WaypointMotion;
use crate::game_logic::ObjectId;

#[derive(Debug)]
pub(crate) struct ScriptCameraState {
    pub(crate) motion: WaypointMotion,
    pub(crate) path_arrived: bool,
    pub(crate) camera_follow_target: Option<ObjectId>,
    pub(crate) camera_tether_play: Option<f32>,
    pub(crate) script_default_camera_pitch: f32,
    pub(crate) script_default_camera_angle: f32,
    pub(crate) script_default_camera_max_height: f32,
    pub(crate) script_camera_freeze_time: bool,
}

impl Default for ScriptCameraState {
    fn default() -> Self {
        Self {
            motion: WaypointMotion::default(),
            path_arrived: false,
            camera_follow_target: None,
            camera_tether_play: None,
            script_default_camera_pitch: 0.0,
            script_default_camera_angle: 0.0,
            script_default_camera_max_height: 1.0,
            script_camera_freeze_time: false,
        }
    }
}
