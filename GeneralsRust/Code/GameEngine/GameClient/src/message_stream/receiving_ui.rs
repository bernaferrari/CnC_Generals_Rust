//! The UI and authoritative logic frame borrowed for one translator operation.
//! No client state or clock is discovered outside the receiving driver.
use crate::core::subsystems::InGameUISubsystem;

pub struct ReceivingUi<'a> {
    emitted_messages: Option<&'a mut Vec<super::GameMessage>>,
    pub(crate) state: &'a mut InGameUISubsystem,
    drawable_manager: Option<&'a mut crate::drawable::DrawableManager>,
    pick_objects: Option<&'a game_engine::common::message_stream::TranslatorPickObjectView>,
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
            emitted_messages: None,
            state,
            drawable_manager: None,
            pick_objects: None,
            logic_frame,
            client_frame,
        }
    }
    pub(crate) fn new_for_owner(
        state: &'a mut InGameUISubsystem,
        drawable_manager: &'a mut crate::drawable::DrawableManager,
        pick_objects: Option<&'a game_engine::common::message_stream::TranslatorPickObjectView>,
        logic_frame: u32,
        client_frame: u32,
    ) -> Self {
        Self {
            emitted_messages: None,
            state,
            drawable_manager: Some(drawable_manager),
            pick_objects,
            logic_frame,
            client_frame,
        }
    }
    pub(crate) fn new_with_owner(
        client_ui: &'a mut dyn std::any::Any,
        drawable_owner: Option<&'a mut dyn std::any::Any>,
        pick_objects: Option<&'a game_engine::common::message_stream::TranslatorPickObjectView>,
        logic_frame: u32,
        client_frame: u32,
    ) -> Self {
        let state = client_ui
            .downcast_mut::<InGameUISubsystem>()
            .expect("message translator requires its receiving UI");
        let drawable_manager = drawable_owner.map(|owner| {
            owner
                .downcast_mut::<crate::drawable::DrawableManager>()
                .expect("receiving drawable owner has the wrong type")
        });
        Self {
            emitted_messages: None,
            state,
            drawable_manager,
            pick_objects,
            logic_frame,
            client_frame,
        }
    }

    pub(crate) fn for_translation(
        client: game_engine::common::message_stream::TranslatorClientObservation,
        client_ui: &'a mut dyn std::any::Any,
        drawable_owner: Option<&'a mut dyn std::any::Any>,
        pick_view: Option<&'a game_engine::common::message_stream::TranslatorPickObjectView>,
        emitted: &'a mut Vec<super::GameMessage>,
    ) -> Self {
        Self::new_with_owner(client_ui, drawable_owner, pick_view, client.logic_frame, client.frame)
            .with_emitter(emitted)
    }

    pub fn with_drawable_manager<R>(
        &mut self,
        f: impl FnOnce(&mut crate::drawable::DrawableManager, &mut ReceivingUi<'_>) -> R,
    ) -> Option<R> {
        let manager = self.drawable_manager.as_deref_mut()?;
        let mut split = ReceivingUi {
            emitted_messages: self.emitted_messages.as_deref_mut(),
            state: &mut *self.state,
            drawable_manager: None,
            pick_objects: self.pick_objects,
            logic_frame: self.logic_frame,
            client_frame: self.client_frame,
        };
        Some(f(manager, &mut split))
    }
    pub fn pick_object_view(
        &self,
    ) -> Option<&'a game_engine::common::message_stream::TranslatorPickObjectView> {
        self.pick_objects
    }
    pub fn with_emitter(mut self, emitted: &'a mut Vec<super::GameMessage>) -> Self {
        self.emitted_messages = Some(emitted);
        self
    }
    pub fn emit(&mut self, message: super::GameMessage) {
        self.emitted_messages
            .as_deref_mut()
            .expect("translator requires its receiving emission sink")
            .push(message);
    }
    /// The two translators must agree whether the pointer is over an opaque window.
    pub(crate) fn opaque_window_at(
        &mut self,
        dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        x: i32,
        y: i32,
    ) -> bool {
        use game_engine::common::message_stream::{WindowInputDispatch, WindowInputDispatchResult};
        match self.dispatch(dispatch, WindowInputDispatch::OpaqueWindowAtScreen { x, y }) {
            Some(WindowInputDispatchResult::OpaqueWindow(blocked)) => blocked,
            _ => panic!("receiving input driver did not supply its opaque-window query"),
        }
    }

    pub fn dispatch(
        &mut self,
        dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        action: game_engine::common::message_stream::WindowInputDispatch,
    ) -> Option<game_engine::common::message_stream::WindowInputDispatchResult> {
        let emitted = self
            .emitted_messages
            .as_deref_mut()
            .expect("translator requires its receiving emission sink");
        dispatch(action, emitted, self.state)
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
