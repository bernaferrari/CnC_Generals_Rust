//! Saved LookAt translator state and validation, independent of live input.
use glam::Vec3;

/// C++ `View.h` `ViewLocation`: pos + angle + pitch + zoom.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct CameraViewLocation {
    pub(super) pos: Vec3,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) zoom: f32,
}

/// C++ `LookAtXlat.h` `ScrollType`: one active pan source at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(super) enum LookAtScrollType {
    #[default]
    None,
    Rmb,
    Key,
    ScreenEdge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(in crate::cnc_game_engine) enum ScriptedCameraPlayerCancel {
    #[default]
    None,
    /// C++ setAngle/setPitch/setZoom/setHeightAboveGround.
    Set,
    /// C++ lookAt.
    LookAt,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(all(test, not(feature = "renderer")), derive(Default))]
pub(in crate::cnc_game_engine) struct LookAtContinuation {
    pub(super) prev_cursor: Option<String>,
    pub(super) mouse_locked: bool,
    pub(super) mmb_original_anchor: Option<(f32, f32)>,
    pub(super) mmb_press_frame: u32,
    pub(super) views: [Option<CameraViewLocation>; 8],
    pub(super) scroll_type: LookAtScrollType,
    pub(super) last_mouse_move_frame: u32,
    pub(super) last_mouse_pixel: (f32, f32),
    pub(super) camera_follow_lock_broken: bool,
    pub(super) scripted_camera_player_cancel: ScriptedCameraPlayerCancel,
    pub(super) wheel_stopped_scroll: bool,
    pub(super) letterbox_os_cursor_hidden: bool,
}

impl LookAtContinuation {
    pub(in crate::cnc_game_engine) fn validate(&self) -> Result<(), String> {
        if self.prev_cursor.as_deref().is_some_and(|name| {
            crate::cnc_game_engine::camera_continuation::cursor_name(name).is_none()
        }) || !self.last_mouse_pixel.0.is_finite()
            || !self.last_mouse_pixel.1.is_finite()
            || self
                .mmb_original_anchor
                .is_some_and(|(x, y)| !x.is_finite() || !y.is_finite())
            || self.views.iter().flatten().any(|view| {
                !view.pos.is_finite()
                    || !view.yaw.is_finite()
                    || !view.pitch.is_finite()
                    || !view.zoom.is_finite()
                    || view.zoom <= 0.0
            })
        {
            return Err("invalid LookAt continuation".into());
        }
        Ok(())
    }
}
