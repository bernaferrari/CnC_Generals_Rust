//! Receiving menu bridge: control-bar callback observations, menu world
//! facts, and the shell/effects scopes that complete menu host requests.
//! Split from `input.rs` without behaviour change.
use super::*;

impl CnCGameEngine {
    pub(super) fn receiving_menu_world_facts(
        &self,
    ) -> game_client::gui::campaign_launch_host_bridge::MenuWorldFacts {
        let mode = self.game_logic.game_mode();
        game_client::gui::campaign_launch_host_bridge::MenuWorldFacts {
            script_engine_available: self.game_logic.script_interpreter().is_some(),
            chat: self.receiving_chat_world_facts(),
            client_frame: self.control.game_client.get_frame(),
            logic_frame: self.game_logic.get_frame(),
            game_mode: match mode {
                GameMode::SinglePlayer => gamelogic::system::game_logic::GAME_SINGLE_PLAYER,
                GameMode::Skirmish => gamelogic::system::game_logic::GAME_SKIRMISH,
                GameMode::Replay => gamelogic::system::game_logic::GAME_REPLAY,
                GameMode::Shell => gamelogic::system::game_logic::GAME_SHELL,
                GameMode::Internet => gamelogic::system::game_logic::GAME_INTERNET,
                GameMode::Lan | GameMode::Multiplayer => gamelogic::system::game_logic::GAME_LAN,
                GameMode::None => gamelogic::system::game_logic::GAME_NONE,
            },
            in_game: mode != GameMode::None,
            in_shell_game: mode == GameMode::Shell,
        }
    }
    /// Tell the running scripts that the player used a menu, as C++
    /// `ScriptEngine::signalUIInteract` does for the shell map.
    pub(super) fn signal_ui_interaction(&self, hook: &str) {
        if let Some(interpreter) = self.game_logic.script_interpreter() {
            interpreter.frame_mut().ui_interactions.push(hook.to_owned());
            log::debug!("UI interaction: {hook}");
        }
    }

    pub(super) fn with_receiving_menu_effects<R>(
        &mut self,
        operation: impl FnOnce(&mut game_client::gui::ui_effects::UiEffects<'_>) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        self.sound.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let logic = self.game_logic.host_mut();
        let mut menu_audio = self.sound.menu_audio.lend(
            &mut logic.view.session_view.audio_random,
            logic.queued_audio_events.policy(),
            locality,
            audio_view,
        );
        let result = self.control.game_client.with_ui_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.with_diplomacy_facts(diplomacy.as_ref(), operation)
            },
        );
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }
    pub(super) fn with_receiving_menu_effects_and_preferences<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_engine::common::user_preferences::UserPreferences,
            &mut dyn FnMut(game_client::gui::options_host_bridge::TerrainLodEffect),
            &mut game_client::gui::ui_effects::UiEffects<'_>,
        ) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        let preferences = &mut self.control.preferences;
        self.sound.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let logic = self.game_logic.host_mut();
        let mut menu_audio = self.sound.menu_audio.lend(
            &mut logic.view.session_view.audio_random,
            logic.queued_audio_events.policy(),
            locality,
            audio_view,
        );
        let mut terrain_lod = super::options_bridge::receiving_terrain_lod(
            &mut logic.rules.combat_rules.lighting_definitions,
            &mut self.render.render_pipeline,
        );
        let result = self.control.game_client.with_ui_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.with_diplomacy_facts(diplomacy.as_ref(), |effects| {
                    operation(preferences, &mut terrain_lod, effects)
                })
            },
        );
        drop(terrain_lod);
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }



    /// Complete source UI lifecycle actions only after all native UI/view loans end.
    /// Returns whether the source reset invalidated the old message-list positions.
    pub(super) fn complete_receiving_menu_host_requests(&mut self) -> Result<bool, String> {
        // Complete queued camera and compatibility preferences before input
        // returns to its caller and the next render boundary.
        self.host_tick_options_bridge();
        use game_client::gui::campaign_launch_host_bridge::{
            MenuHostMailbox, MenuHostRequest, MenuLaunchSource,
        };
        let mut reset = false;
        loop {
            let requests = self.control.game_client.take_menu_host_requests();
            if requests.is_empty() {
                break;
            }
            for request in requests {
                match request {
                    MenuHostRequest::ClearSelection { player_id } => {
                        self.host_set_selection(player_id, Vec::new());
                    }
                    MenuHostRequest::AcknowledgePopup { generation } => {
                        self.host_dismiss_in_game_popup_message(generation);
                    }
                    MenuHostRequest::StartCampaign {
                        mut descriptor,
                        clear_previous,
                        source,
                    } => {
                        if matches!(source, MenuLaunchSource::MainMenu)
                            && let Some(map) = self.host.campaign_map_override.take()
                        {
                            descriptor.map_name = map;
                        }
                        let mut cleared_here = false;
                        if clear_previous && self.game_logic.game_mode() != GameMode::None {
                            self.require_native_world_boundary("Menu source campaign clear")
                                .map_err(|error| format!("{error:?}"))?;
                            let cleared = self.clear_receiving_game_data(false)?;
                            if !cleared {
                                return Err(
                                    "Source campaign clear failed on its receiving native world"
                                        .into(),
                                );
                            }
                            reset |= cleared;
                            cleared_here = cleared;
                        }
                        // The immutable descriptor remains owned locally across reset.
                        // Its message is published only after the original clear phase.
                        self.control.game_client
                            .message_stream_mut()
                            .append_message_value(MenuHostMailbox::campaign_message(descriptor));
                        self.game_logic.seed_fx_random(0);
                        self.control.game_client
                            .particle_systems_mut()
                            .seed_presentation_random(0);
                        self.game_logic.set_logic_random_seed(0);
                        if cleared_here {
                            // The iterator drops the unconsumed old-session tail.
                            // Post-clear callbacks live in the receiving mailbox instead.
                            break;
                        }
                    }
                    MenuHostRequest::SaveCampaignCheckpoint(checkpoint) => {
                        self.host_save_campaign_checkpoint(checkpoint);
                    }
                    MenuHostRequest::SeedLogic(seed) => {
                        self.game_logic.set_logic_random_seed(seed);
                    }
                    MenuHostRequest::Quit => {
                        self.transition.pending_state = None;
                        self.transition_to_state(GameState::Exiting)?;
                        return Ok(reset);
                    }
                    MenuHostRequest::SignalUiInteract(hook) => {
                        self.signal_ui_interaction(hook);
                    }
                    MenuHostRequest::SetDifficulty(code) => {
                        self.game_logic.prepare_native_command_difficulty(code)
                    }
                    MenuHostRequest::SetCursorVisibility(visible) => {
                        self.control.game_client
                            .set_receiving_menu_cursor_visibility(visible);
                        self.application.window.set_cursor_visible(visible);
                    }
                    MenuHostRequest::ResetPlacement => {
                        self.control.control_bar.hide_purchase_science();
                        self.cancel_structure_placement_from_ui();
                        if matches!(
                            self.orders.pending_map_command,
                            Some(
                                PendingMapCommand::SpecialPower(_)
                                    | PendingMapCommand::ShortcutSpecialPower { .. }
                            )
                        ) {
                            self.orders.pending_map_command = None;
                            self.orders.radius_cursor = None;
                        }
                        self.control.game_client.reset_receiving_menu_placement();
                    }
                }
            }
        }
        Ok(reset)
    }
}
