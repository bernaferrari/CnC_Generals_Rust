//! Receiving menu bridge: control-bar callback observations, menu world
//! facts, and the shell/effects scopes that complete menu host requests.
//! Split from `input.rs` without behaviour change.
use super::*;
use crate::ui::options_menu::TerrainLodEffect;

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    #[cfg(feature = "game_client")]
    pub(super) fn receiving_control_bar_callback_observation(
        &self,
    ) -> game_client::gui::callbacks::control_bar_observation::ControlBarCallbackObservation {
        use game_client::gui::callbacks::control_bar_observation::{
            ControlBarCallbackObservation, ControlBarMouseObservation, ControlBarPlayerObservation,
        };
        let local_player = self.game_logic.local_player_id().and_then(|id| {
            self.game_logic
                .get_players()
                .get(&id)
                .map(|player| ControlBarPlayerObservation {
                    id,
                    active: player.is_alive && !player.is_observer,
                    selection_count: self.ui_selected_ids(id).len(),
                })
        });
        let local_player_side = self.game_logic.local_player_id().and_then(|id| {
            let player = self.game_logic.get_players().get(&id)?;
            let side = match self.game_logic.player_template_identity(id) {
                Some(identity) => identity
                    .resolve_in(self.game_logic.definitions.player_setup.player_template_definitions.as_ref()?)?
                    .get_side(),
                None => match player.team {
                    crate::game_logic::Team::USA => "America",
                    crate::game_logic::Team::China => "China",
                    crate::game_logic::Team::GLA => "GLA",
                    crate::game_logic::Team::Neutral => "Observer",
                },
            };
            Some(if side.is_empty() {
                "Observer".to_string()
            } else {
                side.to_string()
            })
        });
        let mouse = self
            .control.game_client
            .input_mouse()
            .map(|mouse| ControlBarMouseObservation {
                middle_held: mouse
                    .get_mouse_status()
                    .is_button_down(game_client::input::MouseButton::Middle),
                alternate_mouse: self.pointer.use_alternate_mouse,
            });
        ControlBarCallbackObservation {
            game_ending: self.game_logic.owned_script_game_ending(),
            multiplayer: matches!(
                self.game_logic.game_mode(),
                GameMode::Lan | GameMode::Internet | GameMode::Multiplayer
            ),
            local_player,
            local_player_side,
            mouse,
        }
    }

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
    pub(super) fn with_receiving_menu_effects<R>(
        &mut self,
        operation: impl FnOnce(&mut game_client::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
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
        let result = self.control.game_client.with_window_event_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects.with_diplomacy_facts(diplomacy.as_ref(), operation)
            },
        );
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }
    pub(super) fn with_receiving_menu_effects_and_ui<R>(
        &mut self,
        operation: impl FnOnce(
            &mut crate::ui::UIManager,
            &mut dyn FnMut(TerrainLodEffect),
            &mut game_client::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Result<R, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
        let diplomacy = self.receiving_diplomacy_world_facts().ok();
        let ui = &mut self.control.ui_manager;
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
        let result = self.control.game_client.with_window_event_effects_and_menu_audio(
            Some(facts),
            &mut menu_audio,
            |effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects.with_diplomacy_facts(diplomacy.as_ref(), |effects| {
                    operation(ui, &mut terrain_lod, effects)
                })
            },
        );
        drop(terrain_lod);
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(result)
    }
    pub(super) fn with_receiving_menu_shell<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_client::gui::shell::base::Shell,
            &mut game_client::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Result<Option<R>, String> {
        let facts = self.receiving_menu_world_facts();
        let control_bar_observation = self.receiving_control_bar_callback_observation();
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
        let result = self
            .control.game_client
            .with_receiving_shell_and_menu_audio(Some(facts), &mut menu_audio, |shell, effects| {
                effects.admit_control_bar_callback_observation(control_bar_observation);
                effects
                    .with_diplomacy_facts(diplomacy.as_ref(), |effects| operation(shell, effects))
            })
            .ok_or_else(|| "menu operation requires released receiving Shell".to_string())?;
        drop(menu_audio);
        self.complete_receiving_menu_host_requests()?;
        Ok(Some(result))
    }
    pub(super) fn complete_receiving_menu_event_messages(
        &mut self,
        messages: Vec<game_engine::common::message_stream::GameMessage>,
    ) -> Result<(), String> {
        let facts = self.receiving_menu_world_facts();
        self.control.game_client
            .complete_window_event_messages(messages, Some(facts));
        self.complete_receiving_menu_host_requests()?;
        Ok(())
    }
    fn complete_source_main_menu_update(
        &mut self,
        layout: Option<std::rc::Weak<std::cell::RefCell<game_client::gui::WindowLayout>>>,
    ) -> Result<(), String> {
        let owner = self.control.game_client.window_manager_owner_ref();
        let shell_finished = owner
            .with_manager_ref(|manager| {
                owner.with_shell_ref(|shell| shell.is_anim_finished_with_manager(manager))
            })
            .ok_or_else(|| "source Menu suffix requires released Shell".to_string())?;
        let transition_finished = owner
            .try_with_manager_ref(|manager| manager.transitions_finished())
            .ok_or_else(|| "source Menu suffix requires released WindowManager".to_string())?;
        if !shell_finished || !transition_finished {
            return Ok(());
        }
        let layout = match layout {
            None => None,
            Some(weak) => {
                let Some(layout) = weak.upgrade() else {
                    return Ok(());
                };
                let valid = owner
                    .try_with_manager_ref(|manager| {
                        let Some(window) = layout.borrow().get_first_window() else {
                            return false;
                        };
                        let guard = window.borrow();
                        let Some(registered) = manager.get_window_by_id(guard.get_id()) else {
                            return false;
                        };
                        std::rc::Rc::ptr_eq(&registered, &window)
                            && !guard
                                .get_status()
                                .contains(game_client::gui::WindowStatus::DESTROYED)
                            && guard
                                .get_layout()
                                .is_some_and(|actual| std::rc::Rc::ptr_eq(&actual, &layout))
                    })
                    .ok_or_else(|| {
                        "source Menu suffix requires released WindowManager".to_string()
                    })?;
                if !valid {
                    return Ok(());
                }
                Some(layout)
            }
        };
        // MainMenu.cpp337: the flag changes before hide can release focus.
        self.control.game_client.finish_source_menu_campaign_shutdown();
        if let Some(layout) = layout {
            self.control.game_client
                .window_manager_owner_ref()
                .try_with_manager(|manager| layout.borrow().hide_with_manager(manager, true))
                .ok_or_else(|| "source Menu suffix requires released WindowManager".to_string())?;
        }
        let facts = self.receiving_menu_world_facts();
        self.control.game_client
            .with_receiving_shell(Some(facts), |shell, effects| {
                shell.shutdown_complete(None, false, effects)
            })
            .ok_or_else(|| "source Menu suffix requires released Shell".to_string())?
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Complete source UI lifecycle actions only after all native UI/view loans end.
    /// Returns whether the source reset invalidated the old message-list positions.
    pub(super) fn complete_receiving_menu_host_requests(&mut self) -> Result<bool, String> {
        // Complete queued camera and compatibility preferences before input
        // returns to its caller and the next render boundary.
        #[cfg(feature = "game_client")]
        self.host_tick_options_bridge();
        use game_client::gui::campaign_launch_host_bridge::{
            MenuHostMailbox, MenuHostRequest, MenuLaunchSource, WndMenuCompletion,
        };
        let mut reset = false;
        loop {
            let requests = self.control.game_client.take_menu_host_requests();
            if requests.is_empty() {
                break;
            }
            for request in requests {
                let (request, wnd_completion) = request.into_parts();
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
                        if matches!(source, MenuLaunchSource::MainMenu) {
                            if let Some(map) = self.host.campaign_map_override.take() {
                                descriptor.map_name = map;
                            }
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
                        if let Some(WndMenuCompletion::CampaignLaunch { layout }) = wnd_completion {
                            self.control.game_client.finish_source_menu_campaign_start();
                            self.complete_source_main_menu_update(layout)?;
                        }
                        if cleared_here {
                            // The iterator drops the unconsumed old-session tail.
                            // Post-clear callbacks live in the receiving mailbox instead.
                            break;
                        }
                    }
                    MenuHostRequest::SaveCampaignCheckpoint(checkpoint) => {
                        let saved = self.host_save_campaign_checkpoint(checkpoint);
                        if let Some(WndMenuCompletion::CampaignCheckpoint { parent }) = wnd_completion {
                            let facts = self.receiving_menu_world_facts();
                            self.control.game_client.with_window_event_effects(Some(facts), |effects| {
                                game_client::gui::callbacks::score_screen::complete_mission_checkpoint(
                                    &parent, saved, effects,
                                );
                            });
                        }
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
                        if let Some(interpreter) = self.game_logic.script_interpreter() {
                            interpreter
                                .frame_mut()
                                .ui_interactions
                                .push(hook.to_owned());
                            log::debug!("UI interaction: {hook}");
                        }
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
                        let owner = self.control.game_client.window_manager_owner_ref();
                        owner.with_manager(|manager| {
                            self.control.control_bar.hide_purchase_science(manager)
                        });
                        self.cancel_structure_placement_from_ui();
                        if matches!(
                            self.orders.pending_map_command,
                            Some(
                                PendingMapCommand::SpecialPower(_)
                                    | PendingMapCommand::ShortcutSpecialPower { .. }
                            )
                        ) {
                            self.orders.pending_map_command = None;
                            self.clear_radius_cursor_overlays();
                        }
                        self.control.game_client.reset_receiving_menu_placement();
                    }
                }
            }
        }
        Ok(reset)
    }
}
