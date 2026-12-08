use generals_presentation::drawable_state::DrawableModuleState;

/// Narrow continuation contract implemented by drawable-owned modules.
///
/// The trait is public so the GameClient archive owner can dispatch across
/// modules implemented in either crate; concrete type dispatch intentionally
/// does not live in GameLogic.
pub trait DrawableContinuation {
    fn capture(&self) -> Result<DrawableModuleState, String>;
    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String>;
}

macro_rules! delegate_model_continuation {
    ($ty:ty) => {
        impl super::drawable_archive::DrawableContinuation for $ty {
            fn capture(
                &self,
            ) -> Result<generals_presentation::drawable_state::DrawableModuleState, String> {
                self.base.capture()
            }

            fn restore(
                &mut self,
                state: &generals_presentation::drawable_state::DrawableModuleState,
            ) -> Result<(), String> {
                self.base.restore(state)
            }
        }
    };
}

pub(crate) use delegate_model_continuation;
