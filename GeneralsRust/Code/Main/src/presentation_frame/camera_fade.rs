//! Sample the receiving interpreter's completed camera-fade state.
use super::{GameLogic, PresentationCameraFade};

pub(super) fn freeze_camera_fade(logic: &GameLogic) -> Result<PresentationCameraFade, String> {
    let engine = logic
        .script_interpreter()
        .ok_or("Cannot freeze native camera fade: receiving interpreter is unavailable or lent")?;
    let frame = engine.frame();
    Ok(
        PresentationCameraFade::from_observation(frame.fade.mode as u8, frame.fade.value)
            .unwrap_or_default(),
    )
}
