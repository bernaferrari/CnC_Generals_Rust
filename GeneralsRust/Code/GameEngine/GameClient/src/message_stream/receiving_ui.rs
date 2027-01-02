//! The in-game UI with the frame numbers of the client and world that drive it.
use crate::core::subsystems::InGameUISubsystem;

pub struct ReceivingUi<'a> {
    pub(crate) state: &'a mut InGameUISubsystem,
    drawable_manager: Option<&'a mut crate::drawable::DrawableManager>,
    pub logic_frame: u32,
    pub client_frame: u32,
}

impl<'a> ReceivingUi<'a> {
    /// Local player index of the client owning this UI.
    pub fn local_player_id(&self) -> i32 {
        self.state.local_player_id()
    }
    pub fn new(state: &'a mut InGameUISubsystem, logic_frame: u32, client_frame: u32) -> Self {
        Self {
            state,
            drawable_manager: None,
            logic_frame,
            client_frame,
        }
    }
    pub(crate) fn new_for_owner(
        state: &'a mut InGameUISubsystem,
        drawable_manager: &'a mut crate::drawable::DrawableManager,
        logic_frame: u32,
        client_frame: u32,
    ) -> Self {
        Self {
            state,
            drawable_manager: Some(drawable_manager),
            logic_frame,
            client_frame,
        }
    }

    pub fn with_drawable_manager<R>(
        &mut self,
        f: impl FnOnce(&mut crate::drawable::DrawableManager, &mut ReceivingUi<'_>) -> R,
    ) -> Option<R> {
        let manager = self.drawable_manager.as_deref_mut()?;
        let mut split = ReceivingUi {
            state: &mut *self.state,
            drawable_manager: None,
            logic_frame: self.logic_frame,
            client_frame: self.client_frame,
        };
        Some(f(manager, &mut split))
    }

    pub fn create_move_hint(
        &mut self,
        start: crate::message_stream::Coord3D,
        end: crate::message_stream::Coord3D,
        source_id: u32,
    ) {
        self.state
            .create_move_hint(start, end, source_id, self.client_frame);
    }
    pub fn recorder_playback_active(&self) -> bool {
        self.state.recorder_playback_active
    }
    pub fn military_subtitle(
        &mut self,
        label: &str,
        duration_ms: i32,
        manager: &mut crate::gui::window_manager::WindowManager,
        diplomacy: &mut crate::gui::callbacks::diplomacy::DiplomacyCallbacks,
    ) {
        crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text(
            label, false, manager, diplomacy,
        );
        self.state
            .push_military_subtitle(label, duration_ms, self.logic_frame, manager);
    }
    pub fn display_cant_build_message(&mut self, text: &str) {
        self.state
            .display_cant_build_message(text, self.logic_frame);
    }
    pub fn message(&mut self, text: &str) {
        self.state.message(text, self.logic_frame);
    }
    pub fn set_hint_text(&mut self, text: &str) {
        self.state.set_hint_text(text, self.logic_frame);
    }
}
impl std::ops::Deref for ReceivingUi<'_> {
    type Target = InGameUISubsystem;
    fn deref(&self) -> &Self::Target {
        self.state
    }
}
impl std::ops::DerefMut for ReceivingUi<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.state
    }
}
