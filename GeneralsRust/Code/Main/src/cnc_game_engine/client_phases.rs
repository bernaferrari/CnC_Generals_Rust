//! What the native client borrows while the subsystems update in order.
use super::menu_audio::NativeMenuAudio;

pub(super) struct NativeClientPhases<'a> {
    pub(super) audio: NativeMenuAudio<'a>,
    /// A replay supplies the orders, so the client's own are dropped.
    pub(super) playback: bool,
}

impl crate::subsystem_manager::ReceivingClientPhases for NativeClientPhases<'_> {
    fn menu_audio(&mut self) -> &mut dyn game_client::gui::menu_audio::MenuAudioEffects {
        &mut self.audio
    }

    fn is_playback(&self) -> bool {
        self.playback
    }

    fn update_audio(
        &mut self,
        audio: &mut crate::subsystem_manager::AudioManagerSubsystem,
        timing: Option<&ww3d_engine::FrameTiming>,
    ) -> anyhow::Result<()> {
        audio.update_receiving_audio(timing, self.audio.random_mut())
    }
}
