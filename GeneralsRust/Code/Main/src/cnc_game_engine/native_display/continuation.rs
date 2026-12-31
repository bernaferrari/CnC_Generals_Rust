use crate::cnc_game_engine::display_clock::{DisplayAdmission, VisualClockContinuation};

/// Durable numeric admission history; transient Client tokens/epochs never cross worlds.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::cnc_game_engine) struct NativeDisplayContinuation {
    pub(super) clock: VisualClockContinuation,
    pub(super) saved_client_frame: u32,
    pub(super) completed: Option<DisplayAdmission>,
    pub(super) guardband: [f32; 2],
    pub(super) camera_scroll_amount: f32,
}

impl NativeDisplayContinuation {
    pub(in crate::cnc_game_engine) fn validate(&self) -> Result<(), String> {
        self.clock.validate()?;
        if self.guardband.iter().any(|value| !value.is_finite())
            || !self.camera_scroll_amount.is_finite()
            || self.camera_scroll_amount < 0.0
        {
            return Err("invalid camera display continuation values".into());
        }
        Ok(())
    }
}
