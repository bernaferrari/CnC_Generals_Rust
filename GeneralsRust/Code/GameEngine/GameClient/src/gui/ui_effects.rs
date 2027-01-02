//! Services lent to one synchronous UI operation.
//!
//! The receiving `GameClient` lends its UI state, audio, text and message
//! queue for a single call. Nothing here outlives that call.

use crate::core::script_action_handler::ScriptDisplayReceiver;
use crate::core::subsystems::InGameUISubsystem;
use crate::gui::callbacks::diplomacy::{DiplomacyCallbacks, DiplomacyWorldFacts};
use crate::gui::callbacks::menu_callbacks::MenuCallbackRecipients;
use crate::gui::callbacks::quit_menu::QuitMenuState;
use crate::gui::callbacks::score_screen::ScoreScreenState;
use crate::gui::campaign_launch_host_bridge::{
    MenuHostMailbox, MenuHostRequest, MenuWorldFacts, ShellMapSettings,
};
use crate::gui::campaign_manager::CampaignManager;
use crate::gui::challenge_generals::ChallengeGenerals;
use crate::gui::menu_audio::{MenuAudioEffects, MenuAudioHandle, MenuAudioStop};
use crate::gui::ui_state::{UiOwner, UiState};
use crate::helpers::PopupMessageData;
use crate::input::Mouse;
use crate::message_stream::MessageStream;
use crate::message_stream::game_message::{GameMessage, GameMessageType};

pub struct UiEffects<'a> {
    pub(crate) cursor_mouse: Option<&'a mut Mouse>,
    pub(crate) menu_audio: Option<&'a mut dyn MenuAudioEffects>,
    pub(crate) client_frame: Option<u32>,
    pub(crate) logic_frame: Option<u32>,
    pub(crate) ui: Option<&'a mut InGameUISubsystem>,
    pub(crate) menus: Option<MenuCallbackRecipients<'a>>,
    pub(crate) ui_owner: Option<&'a UiOwner>,
    pub(crate) emitted_messages: &'a mut Vec<GameMessage>,
    pub(crate) campaign_manager: Option<&'a mut CampaignManager>,
    pub(crate) menu_world: Option<MenuWorldFacts>,
    pub diplomacy_world: Option<&'a DiplomacyWorldFacts>,
    pub(crate) menu_host: Option<&'a mut MenuHostMailbox>,
    pub(crate) script_display: Option<&'a mut ScriptDisplayReceiver>,
}

impl<'effects> UiEffects<'effects> {
    /// Begin an operation with its own message storage. The receiving client
    /// fills in the services it lends.
    pub fn new(emitted_messages: &'effects mut Vec<GameMessage>) -> Self {
        Self {
            cursor_mouse: None,
            menu_audio: None,
            client_frame: None,
            logic_frame: None,
            ui: None,
            menus: None,
            ui_owner: None,
            emitted_messages,
            campaign_manager: None,
            menu_world: None,
            diplomacy_world: None,
            menu_host: None,
            script_display: None,
        }
    }

    /// Stack-local effects for tests that do not drive a whole GameClient.
    pub fn with_standalone<R>(operation: impl FnOnce(&mut UiEffects<'_>) -> R) -> R {
        let owner = UiOwner::new();
        let mut messages = Vec::new();
        let mut ui = InGameUISubsystem::default();
        let mut menu_manager = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut menu_host = MenuHostMailbox::default();
        let mut script_display = ScriptDisplayReceiver::default();
        operation(&mut UiEffects {
            ui_owner: Some(&owner),
            ui: Some(&mut ui),
            menus: Some(menu_manager.receiving_menus()),
            menu_host: Some(&mut menu_host),
            menu_world: Some(MenuWorldFacts::default()),
            script_display: Some(&mut script_display),
            ..UiEffects::new(&mut messages)
        })
    }

    fn menus(&self) -> &MenuCallbackRecipients<'effects> {
        self.menus.as_ref().expect("operation requires the client's menus")
    }

    fn menus_mut(&mut self) -> &mut MenuCallbackRecipients<'effects> {
        self.menus.as_mut().expect("operation requires the client's menus")
    }

    pub(crate) fn challenge_generals(&self) -> &ChallengeGenerals {
        self.menus().challenge_generals
    }

    pub(crate) fn score_screen(&self) -> &ScoreScreenState {
        &*self.menus().score
    }

    pub(crate) fn score_screen_mut(&mut self) -> &mut ScoreScreenState {
        &mut *self.menus_mut().score
    }

    pub(crate) fn popup_mut(&mut self) -> &mut Option<PopupMessageData> {
        &mut *self.menus_mut().popup
    }

    pub fn with_diplomacy<R>(
        &mut self,
        operation: impl FnOnce(&mut DiplomacyCallbacks) -> R,
    ) -> R {
        operation(self.menus_mut().diplomacy)
    }

    pub fn with_quit_menu<R>(&mut self, operation: impl FnOnce(&mut QuitMenuState) -> R) -> R {
        operation(self.menus_mut().quit)
    }

    pub(crate) fn script_display_and_mouse(
        &mut self,
    ) -> (&mut ScriptDisplayReceiver, Option<&mut Mouse>) {
        (
            self.script_display
                .as_deref_mut()
                .expect("operation requires the client's display"),
            self.cursor_mouse.as_deref_mut(),
        )
    }

    pub(crate) fn script_display(&mut self) -> &mut ScriptDisplayReceiver {
        self.script_display_and_mouse().0
    }

    pub fn cursor_mouse_mut(&mut self) -> Option<&mut Mouse> {
        self.cursor_mouse.as_deref_mut()
    }

    pub fn receiving_campaign_manager_mut(&mut self) -> Option<&mut CampaignManager> {
        self.campaign_manager.as_deref_mut()
    }

    /// Move the messages of this operation into the client's stream.
    pub fn complete_into(&mut self, stream: &mut MessageStream) {
        for message in self.emitted_messages.drain(..) {
            stream.append_message_value(message);
        }
    }

    pub fn logic_frame(&self) -> u32 {
        self.logic_frame
            .expect("UI operation requires its receiving logic frame")
    }

    pub fn military_subtitle(&mut self, label: &str, duration_ms: i32) {
        self.with_diplomacy(|owner| owner.update_briefing_text(label, false));
        let frame = self.logic_frame();
        self.with_manager(|manager, effects| {
            effects.ui_mut().push_military_subtitle(label, duration_ms, frame, manager);
        });
    }

    pub fn message(&mut self, text: &str) {
        let frame = self.logic_frame();
        self.ui_mut().message(text, frame);
    }

    pub fn has_ui(&self) -> bool {
        self.ui.is_some()
    }

    pub fn ui(&self) -> &InGameUISubsystem {
        self.ui.as_deref().expect("operation requires the client's UI")
    }

    pub fn ui_mut(&mut self) -> &mut InGameUISubsystem {
        self.ui.as_deref_mut().expect("operation requires the client's UI")
    }

    pub fn require_menu_audio(&self) -> Result<(), String> {
        match self.menu_audio.as_deref() {
            Some(audio) if audio.is_bound() => Ok(()),
            _ => Err("menu operation requires a bound receiving audio service".into()),
        }
    }
    pub fn has_menu_audio(&self) -> bool {
        self.require_menu_audio().is_ok()
    }
    pub fn play_menu_audio(
        &mut self,
        name: &str,
    ) -> Option<MenuAudioHandle> {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .play(name)
    }
    pub fn play_fading_menu_audio(
        &mut self,
        name: &str,
    ) -> Option<MenuAudioHandle> {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .play_fading(name)
    }
    pub fn stop_menu_audio(
        &mut self,
        handle: MenuAudioHandle,
    ) -> MenuAudioStop {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .stop(handle)
    }
    pub fn pump_menu_audio(&mut self) {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .pump();
    }
    /// C++ `removeAudioEvent(AHSV_StopTheMusicFade)` on this client's device.
    pub fn stop_the_music_fade(&mut self) {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .stop_the_music_fade();
    }
    /// C++ `TheAudio->setVolume(..., AudioAffect_SystemSetting)` on this
    /// client's device.
    pub fn set_system_volume(&mut self, volume: f32, affect: generals_game_domain::audio::AudioAffect) {
        self.menu_audio
            .as_deref_mut()
            .expect("menu audio admission must be checked before callback")
            .set_system_volume(volume, affect);
    }
    pub fn with_diplomacy_facts<R>(
        &mut self,
        facts: Option<&DiplomacyWorldFacts>,
        operation: impl FnOnce(&mut UiEffects<'_>) -> R,
    ) -> R {
        operation(&mut UiEffects {
            cursor_mouse: self.cursor_mouse.as_deref_mut(),
            menu_audio: self
                .menu_audio
                .as_mut()
                .map(|audio| &mut **audio as &mut dyn MenuAudioEffects),
            client_frame: self.client_frame,
            logic_frame: self.logic_frame,
            ui: self.ui.as_deref_mut(),
            menus: self.menus.as_mut().map(|menus| menus.reborrow()),
            ui_owner: self.ui_owner,
            emitted_messages: &mut *self.emitted_messages,
            campaign_manager: self.campaign_manager.as_deref_mut(),
            menu_world: self.menu_world,
            diplomacy_world: facts,
            menu_host: self.menu_host.as_deref_mut(),
            script_display: self.script_display.as_deref_mut(),
        })
    }

    /// Read this client's text, screen and lobby state during an operation.
    pub fn with_manager<R>(
        &mut self,
        operation: impl FnOnce(&UiState, &mut UiEffects<'effects>) -> R,
    ) -> R {
        let owner = self.ui_owner.expect("operation requires the client's UI state");
        owner.with_manager(|manager| operation(manager, self))
    }

    pub(crate) fn menu_world(&self) -> MenuWorldFacts {
        self.menu_world
            .expect("menu operation requires the running world's facts")
    }

    pub(crate) fn request_menu_host(&mut self, request: MenuHostRequest) {
        self.menu_host
            .as_deref_mut()
            .expect("menu operation requires its host mailbox")
            .request(request);
    }

    pub(crate) fn menu_lifecycle_pending(&self) -> bool {
        self.menu_host
            .as_deref()
            .is_some_and(|host| host.has_lifecycle_request())
    }

    /// C++ `Shell::showShellMap`: queue ClearGameData and then NewGame for the
    /// shell battle. Without a running world C++ does nothing.
    pub fn request_shell_map(&mut self, on: bool) {
        let Some(facts) = self.menu_world else {
            return;
        };
        let host = self
            .menu_host
            .as_deref_mut()
            .expect("Shell map requires the client's host");
        let ShellMapSettings { initial_file, enabled, map } = host.shell_map_settings().clone();
        let enabled = on && enabled;
        if !initial_file.is_empty() || (enabled && facts.in_shell_game) {
            return;
        }
        if (enabled && facts.in_game) || (!enabled && facts.in_shell_game) {
            self.emitted_messages
                .push(GameMessage::new(GameMessageType::ClearGameData));
        }
        if enabled {
            host.request(MenuHostRequest::SeedLogic(0));
            let mut message = GameMessage::new(GameMessageType::NewGame);
            message.append_integer_argument(generals_game_domain::primitives::GAME_SHELL);
            message.set_shell_map_launch(
                game_engine::common::message_stream::ClientShellMapLaunch { map, seed: 0 },
            );
            self.emitted_messages.push(message);
        }
    }
}
