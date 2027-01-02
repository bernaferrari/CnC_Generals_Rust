//! Receiving script UI helpers and the standalone Core test driver.
use super::*;
use crate::gui::ui_effects::UiEffects;
#[cfg(test)]
use gamelogic::scripting::engine::ScriptEngine;
#[cfg(test)]
use generals_sim::scripting::driver::ScriptExecutionDriver;

/// C++ GameLogic::closeWindows.
pub fn close_receiving_game_windows(
    bar: &mut crate::gui::control_bar::ControlBar,
    effects: &mut UiEffects<'_>,
) {
    crate::gui::callbacks::diplomacy::hide_diplomacy(effects);
    effects.with_diplomacy(|owner| owner.update_briefing_text("", true));
    bar.hide_purchase_science();
    crate::gui::callbacks::quit_menu::hide_quit_menu(effects);
}
#[cfg(test)]
struct ReceivingClientScriptDriver<'a, 'effects> {
    effects: UiEffects<'effects>,
    world: &'a mut gamelogic::system::game_logic::GameLogic,
    bar: &'a mut crate::gui::control_bar::ControlBar,
    stream: &'a mut crate::message_stream::message_stream::MessageStream,
    text: &'a std::sync::RwLock<crate::game_text::GameText>,
}
#[cfg(test)]
impl ScriptExecutionDriver for ReceivingClientScriptDriver<'_, '_> {
    fn display(
        &mut self,
        request: generals_sim::scripting::world::ScriptDisplayRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let frame = self.world.get_frame();
        match request {
            generals_sim::scripting::world::ScriptDisplayRequest::Text(text)
            | generals_sim::scripting::world::ScriptDisplayRequest::Cinematic { text, .. } => {
                if !self.effects.has_ui() {
                    return Some(Err(generals_sim::GameLogicError::Configuration(
                        "display text requires receiving InGameUI".into(),
                    )));
                }
                self.effects
                    .ui_mut()
                    .push_hud_message_at(text.to_owned(), frame);
                Some(Ok(()))
            }
            generals_sim::scripting::world::ScriptDisplayRequest::MilitaryCaption {
                text,
                duration_ms,
            } => {
                if !self.effects.has_ui() {
                    return Some(Err(generals_sim::GameLogicError::Configuration(
                        "military caption requires receiving InGameUI".into(),
                    )));
                };
                self.effects.military_subtitle(text, duration_ms);
                Some(Ok(()))
            }
        }
    }
    fn speech_play(
        &mut self,
        name: &str,
        allow_overlap: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if !self.effects.has_ui() {
            return Some(Err(generals_sim::GameLogicError::Configuration(
                "speech subtitles require receiving InGameUI".into(),
            )));
        };
        let frame = self.world.get_frame();
        Some(self.effects.with_manager(|manager, effects| {
            crate::core::script_action_handler::GameClientScriptActionHandler::speech_play_receiving(name, allow_overlap, effects.ui.as_deref_mut().expect("receiving UI"), frame, manager, effects.menus.as_mut().expect("receiving menus").diplomacy)
        }))
    }

    fn popup_message(
        &mut self,
        message: &str,
        _x: i32,
        _y: i32,
        _width: i32,
        pause: bool,
        pause_music: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let old = crate::gui::callbacks::in_game_popup_message::clear_popup_message(&mut self.effects);
        // clearPopupMessageData destroys the prior WND before resuming logic.
        if let Err(error) = self.after_action() {
            return Some(Err(error));
        }
        if let Some(old) = old.filter(|data| data.pause) {
            self.world.set_game_paused(false, old.pause_music);
        }
        // C++ pauses before WND construction and init callbacks can observe it.
        if pause {
            self.world.set_game_paused(true, pause_music);
        }
        let mut text = write_or_recover(self.text);
        crate::gui::callbacks::in_game_popup_message::show_popup_message(
            &mut text,
            message,
            pause,
            pause_music,
            0,
            &mut self.effects,
        );
        drop(text);
        Some(self.after_action())
    }

    fn create_win_lose_window(&mut self, layout: &str) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(owner) = self.effects.ui_owner {
            owner.update(|ui| ui.show_outcome_banner(layout));
        }
        Some(Ok(()))
    }
    fn destroy_win_lose_window(&mut self) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(owner) = self.effects.ui_owner {
            owner.update(|ui| ui.clear_outcome_banner());
        }
        Some(Ok(()))
    }
    fn close_game_windows(&mut self) -> Option<generals_sim::GameLogicResult<()>> {
        let bar = &mut *self.bar;
        close_receiving_game_windows(bar, &mut self.effects);
        Some(Ok(()))
    }
    fn set_campaign_victorious(
        &mut self,
        victorious: bool,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(match self.effects.campaign_manager.as_deref_mut() {
            Some(manager) => {
                manager.set_victorious(victorious);
                Ok(())
            }
            None => Err(generals_sim::GameLogicError::Configuration(
                "script victory requires the receiving CampaignManager".into(),
            )),
        })
    }
    fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
        self.effects.complete_into(self.stream);
        Ok(())
    }
}
impl GameClient {
    pub fn native_popup_message(&self) -> Option<(usize, &str)> {
        let popup = self.shell.menu_manager.popup_message()?;
        Some((popup.generation, popup.message.as_str()))
    }

    pub fn quit_menu_visible(&self) -> bool {
        self.shell.menu_manager.quit_menu_visible()
    }

    /// Retire this client's popup before resetting a standalone Core session.
    /// C++ InGameUI::clearPopupMessageData destroys its layout before resuming
    /// logic. The paired borrow identifies which world is allowed to resume;
    /// constructing, resetting or dropping another client cannot select it.
    #[cfg(test)]
    pub fn reset_core(
        &mut self,
        world: &mut gamelogic::system::game_logic::GameLogic,
    ) -> GameClientResult<()> {
        self.reset_with_popup_retirement(|client| client.clear_core_popup_message(world))
    }

    /// Clear at the current operation boundary, including queued Destroy
    /// callbacks, and only then release this popup's pause on its world.
    #[cfg(test)]
    pub fn clear_core_popup_message(
        &mut self,
        world: &mut gamelogic::system::game_logic::GameLogic,
    ) {
        let old = self.clear_owned_popup_message();
        // with_ui_effects completes the receiving owner's callbacks
        // before returning. Never resume through a global GameLogic adapter.
        if let Some((true, pause_music)) = old {
            world.set_game_paused(false, pause_music);
        }
    }
    #[cfg(test)]
    fn with_receiving_core_script_driver<R>(
        &mut self,
        bar: &mut crate::gui::control_bar::ControlBar,
        world: &mut gamelogic::system::game_logic::GameLogic,
        operation: impl FnOnce(&mut dyn ScriptExecutionDriver) -> generals_sim::GameLogicResult<R>,
    ) -> generals_sim::GameLogicResult<R> {
        let mut messages = Vec::new();
        let logic_frame = world.get_frame();
        let text = &*self.localization.game_text_store;
        let mut driver = ReceivingClientScriptDriver {
            world,
            effects: UiEffects {
                cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
                client_frame: Some(self.frame),
                logic_frame: Some(logic_frame),
                ui: self.subsystem_manager.in_game_ui.as_mut(),
                menus: Some(
                    self.shell
                        .menu_manager
                        .receiving_menus(),
                ),
                ui_owner: Some(&self.ui.ui_owner),
                                campaign_manager: Some(&mut self.shell.campaign_manager),
                menu_host: Some(&mut self.shell.menu_host),
                script_display: Some(&mut self.scripts.display),
                ..crate::gui::ui_effects::UiEffects::new(&mut messages)
            },
            bar,
            stream: &mut self.input.message_stream,
            text,
        };
        let result = operation(&mut driver);
        let completed = driver.after_action();
        match result {
            Ok(value) => {
                completed?;
                Ok(value)
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod popup_owner_tests {
    use super::*;
    use generals_sim::scripting::presentation::ScriptActionHandler as _;

    fn popup(client: &mut GameClient, pause: bool) {
        let mut text = crate::game_text::GameText::default();
        client.with_ui_effects(None, |effects| {
            crate::gui::callbacks::in_game_popup_message::show_popup_message(
                &mut text,
                "OwnershipPopup",
                pause,
                false,
                1,
                effects,
            );
        });
    }

    fn has_popup(client: &mut GameClient) -> bool {
        client.with_ui_effects(None, |effects| effects.popup_mut().is_some())
    }

    #[test]
    fn resetting_peer_popup_only_resumes_the_borrowed_world() {
        crate::test_support::ensure_ambient_host();
        let mut first = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        let mut first_world = gamelogic::system::game_logic::GameLogic::new();
        let mut peer_world = gamelogic::system::game_logic::GameLogic::new();
        popup(&mut first, true);
        popup(&mut peer, true);
        first_world.set_game_paused(true, false);
        peer_world.set_game_paused(true, false);

        peer.reset_core(&mut peer_world).unwrap();
        assert!(!peer_world.is_game_paused());
        assert!(!has_popup(&mut peer));
        assert!(first_world.is_game_paused());
        assert!(has_popup(&mut first));
        drop(peer);
        drop(peer_world);
        assert!(first_world.is_game_paused());
        assert!(has_popup(&mut first));

        first.clear_core_popup_message(&mut first_world);
        assert!(!first_world.is_game_paused());
        assert!(!has_popup(&mut first));
    }

    #[test]
    fn client_only_reset_preserves_a_paused_popup_resume_receipt() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        popup(&mut client, true);
        assert!(client.reset().is_err());
        assert!(has_popup(&mut client));
    }

    #[test]
    fn script_display_text_reaches_only_the_receiving_client() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        client.set_in_game_ui_subsystem(InGameUISubsystem::default());
        peer.set_in_game_ui_subsystem(InGameUISubsystem::default());
        let mut world = gamelogic::system::game_logic::GameLogic::new();
        let mut bar = crate::gui::control_bar::ControlBar::new();
        client
            .with_receiving_core_script_driver(&mut bar, &mut world, |driver| {
                driver
                    .display(generals_sim::scripting::world::ScriptDisplayRequest::Text(
                        "Owned text",
                    ))
                    .expect("receiving text action is implemented")
            })
            .unwrap();
        assert_eq!(
            client
                .in_game_ui_subsystem_mut()
                .unwrap()
                .drain_hud_messages(),
            ["Owned text"]
        );
        assert!(
            peer.in_game_ui_subsystem_mut()
                .unwrap()
                .drain_hud_messages()
                .is_empty()
        );
        assert!(
            GameClientScriptActionHandler::new()
                .display_text("Unowned")
                .is_err()
        );
        assert!(
            client
                .in_game_ui_subsystem_mut()
                .unwrap()
                .drain_hud_messages()
                .is_empty()
        );
        assert!(
            peer.in_game_ui_subsystem_mut()
                .unwrap()
                .drain_hud_messages()
                .is_empty()
        );
    }

    #[test]
    fn clearing_nonpausing_popup_preserves_an_independent_pause() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        let mut world = gamelogic::system::game_logic::GameLogic::new();
        popup(&mut client, false);
        world.set_game_paused(true, false);
        client.clear_core_popup_message(&mut world);
        assert!(world.is_game_paused());
        assert!(!has_popup(&mut client));
    }
}
