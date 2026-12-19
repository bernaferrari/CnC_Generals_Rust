#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// Apply an explicitly requested host faction to the actual receiving lobby
/// before Start snapshots GameInfo. Without this the UI's Random selection
/// silently overrides `faction=USA`.
#[cfg(feature = "game_client")]
fn resolve_host_skirmish_faction_index(
    definitions: &game_engine::common::rts::player_template::PlayerTemplateStore,
    faction: &str,
) -> Result<i32, String> {
    let faction = faction.trim();
    let name = if faction.eq_ignore_ascii_case("usa") || faction.eq_ignore_ascii_case("america") {
        "FactionAmerica"
    } else if faction.eq_ignore_ascii_case("china") {
        "FactionChina"
    } else if faction.eq_ignore_ascii_case("gla") {
        "FactionGLA"
    } else {
        return Err(format!("unsupported host skirmish faction: {faction}"));
    };
    definitions.find_template_index(name)
        .and_then(|index| i32::try_from(index).ok())
        .ok_or_else(|| format!("receiving player template is missing: {name}"))
}

#[cfg(feature = "game_client")]
fn set_host_skirmish_faction(
    setup: &mut game_client::gui::skirmish_setup::SkirmishSetup,
    definitions: &game_engine::common::rts::player_template::PlayerTemplateStore,
    faction: &str,
) -> Result<(), String> {
    let index = resolve_host_skirmish_faction_index(definitions, faction)?;
    let info = setup.lobby_mut();
    let local_ip = info.get_local_ip();
    fn unique(mut slots: impl Iterator<Item = usize>) -> Option<usize> {
        let first = slots.next()?;
        slots.next().is_none().then_some(first)
    }
    let slot = unique((0..game_engine::System::CHALLENGE_MAX_SLOTS)
        .filter(|&slot| info.get_slot(slot).is_some_and(|entry| entry.is_player_by_ip(local_ip))))
        .or_else(|| unique((0..game_engine::System::CHALLENGE_MAX_SLOTS)
            .filter(|&slot| info.get_slot(slot).is_some_and(|entry| entry.is_human()))))
        .ok_or("host skirmish local human slot is ambiguous")?;
    info.get_slot_mut(slot).ok_or("host skirmish local slot disappeared")?
        .set_player_template(index);
    Ok(())
}

/// Apply an explicitly requested enemy faction to the first occupied AI
/// slot. `faction=USA` alone left the opponent on the lobby's Random (-1),
/// so two benchmark runs could roll different enemy rosters.
#[cfg(feature = "game_client")]
fn set_host_skirmish_enemy_faction(
    setup: &mut game_client::gui::skirmish_setup::SkirmishSetup,
    definitions: &game_engine::common::rts::player_template::PlayerTemplateStore,
    faction: &str,
) -> Result<(), String> {
    let index = resolve_host_skirmish_faction_index(definitions, faction)?;
    let info = setup.lobby_mut();
    let slot = (0..game_engine::System::CHALLENGE_MAX_SLOTS)
        .find(|&slot| info.get_slot(slot).is_some_and(|entry| entry.is_occupied() && !entry.is_human()))
        .ok_or("host skirmish has no occupied AI slot")?;
    info.get_slot_mut(slot).ok_or("host skirmish enemy slot disappeared")?
        .set_player_template(index);
    Ok(())
}

/// The queued NewGame path's deterministic pin application. Shares one
/// implementation between the command handler and its focused test.
#[cfg(feature = "game_client")]
fn apply_host_skirmish_queue_args(
    setup: &mut game_client::gui::skirmish_setup::SkirmishSetup,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    args: &HashMap<String, String>,
) -> Result<(), String> {
    let require_defs = || definitions.ok_or_else(|| "receiving world has no player template definitions".to_string());
    if let Some(faction) = args.get("faction")
        && !faction.trim().eq_ignore_ascii_case("random")
        && !faction.trim().is_empty()
    {
        set_host_skirmish_faction(setup, require_defs()?, faction)?;
    }
    if let Some(enemy) = args.get("enemy_faction")
        && !enemy.trim().eq_ignore_ascii_case("random")
        && !enemy.trim().is_empty()
    {
        set_host_skirmish_enemy_faction(setup, require_defs()?, enemy)?;
    }
    if let Some(seed) = args.get("seed").and_then(|raw| raw.trim().parse::<u32>().ok()) {
        setup.lobby_mut().set_seed(seed as i32);
    }
    Ok(())
}

// A windowless host may start before any human lobby slot exists. The
// slot's template, not the outer launch label, selects the promotion tree.
fn host_fallback_skirmish(map: &str, requested: Option<&str>) -> crate::skirmish_config::SkirmishMatchConfig {
    let mut config = crate::skirmish_config::golden_skirmish_config(map);
    if let Some(faction) = requested.map(str::trim).filter(|name| {
        ["USA", "America", "China", "GLA"].iter().any(|base| name.eq_ignore_ascii_case(base))
    }) {
        let local = &mut config.slots[0];
        local.player_template = crate::skirmish_config::SkirmishPlayerTemplateSelection::base_faction(faction);
        local.faction = faction.to_owned();
    }
    config
}

impl CnCGameEngine {
    pub(super) fn runtime_host_cmd_open_skirmish_menu(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        // Prefer retail MainMenu.wnd:ButtonSkirmish (GBM_SELECTED) residual when
        // shell/WND push is enabled. Headless smoke can observe the menu latch.
        // Fallback: soft UI override and/or direct SkirmishGameOptionsMenu push.
        //
        // Wave 833: full simulate_main_menu_skirmish_button_gadget_selected() runs
        // execute_pending_actions → parse Menus/SkirmishGameOptionsMenu.wnd (~900KB)
        // and stalls the runtime-host frame forever. Use latch_only + soft override
        // on headless; interactive keeps the full GBM_SELECTED path.
        let soft_ui = !self.command_line.use_runtime_host_wnd();
        let mut main_menu_skirmish_wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            if self.runtime_host_headless || soft_ui {
                // Latch-only residual (C++ ButtonSkirmish GBM_SELECTED outcomes)
                // without pending PushShellScreen / WND parse.
                main_menu_skirmish_wnd_ok = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::simulate_main_menu_skirmish_button_latch_only(effects)
                })?;
                self.set_runtime_host_ui_screen_override(Some("Skirmish"));
                // Best-effort stack push without re-entering MainMenu system().
                // Skip if already on a Skirmish layout to avoid double-parse stalls.
                if !soft_ui {
                    let top = self
                        .game_client
                        .window_manager_owner()
                        .with_shell_ref(|shell| shell.top_filename().map(str::to_owned))
                        .flatten()
                        .unwrap_or_default();
                    let top_l = top.to_ascii_lowercase();
                    if !top_l.contains("skirmish") {
                        // Push only the options menu; MainMenu already active.
                        // create_layout may still be heavy — gate behind explicit env.
                        let allow_heavy = std::env::var("GENERALS_RUNTIME_HOST_SKIRMISH_WND")
                            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                            .unwrap_or(false);
                        if allow_heavy {
                            self.with_receiving_menu_shell(|shell, effects| {
                                shell.push("Menus/SkirmishGameOptionsMenu.wnd", false, effects)
                            })?
                            .ok_or_else(|| {
                                "Skirmish shell push has no receiving Shell".to_string()
                            })?
                            .map_err(|err| format!("Skirmish shell push failed: {err}"))?;
                        }
                    }
                }
            } else {
                // Interactive windowed: WND is the only menu owner.
                // Do not simulate_main_menu_skirmish_button_* and do not
                // transition_to_screen(Screen::Skirmish) on this path.
                // First-run CHAR reveal + OS WND clicks SinglePlayer → Skirmish.
                self.enter_shell_screen_from_runtime_host(Some("MainMenu"), "Menus/MainMenu.wnd")?;
                let _ = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
                })?;
                main_menu_skirmish_wnd_ok = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::drive_os_wnd_open_skirmish_like_cpp(effects)
                })?;
                self.with_receiving_menu_shell(|shell, effects| {
                    shell.push("Menus/SkirmishGameOptionsMenu.wnd", false, effects)
                })?
                .ok_or_else(|| "Skirmish shell push has no receiving Shell".to_string())?
                .map_err(|err| format!("Skirmish shell push failed: {err}"))?;
                self.set_runtime_host_ui_screen_override(Some("Skirmish"));
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = soft_ui;
            self.set_runtime_host_ui_screen_override(Some("Skirmish"));
        }
        // Sticky residual: smoke polls may miss one-frame Skirmish ui_screen
        // before start_game clears the override on InGame entry.
        self.runtime_host_saw_skirmish_menu = true;
        self.runtime_host_last_gameplay_cmd = if main_menu_skirmish_wnd_ok {
            if self.runtime_host_headless || soft_ui {
                "open_skirmish_menu_ok_latched".into()
            } else {
                "open_skirmish_menu_ok_wnd".into()
            }
        } else {
            "open_skirmish_menu_ok".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_skirmish_start(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        // Prefer retail WND ButtonStart (GadgetSelected) when shell push is
        // enabled; fall back to Main SkirmishMenu mouse residual.
        // Not direct start_game — both paths still go through start_game_from_ui
        // (WND via NewGame drain on next Menu tick).
        // Already in a match: ignore shell re-entry (control-file repeats must not
        // bounce InGame → Menu via enter_shell_screen_from_runtime_host).
        if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            self.runtime_host_last_gameplay_cmd = "click_skirmish_start_already_ingame".into();
            return Ok(());
        }
        self.set_runtime_host_ui_screen_override(Some("Skirmish"));
        self.runtime_host_saw_skirmish_menu = true;
        // Windowed + shell active: WND is the only menu owner. Soft
        // transition_to_screen(Screen::Skirmish) only when WND push failed
        // AND we are not claiming wnd_widget_tree_nav (headless keeps latch).
        let allow_soft_skirmish_screen = self.runtime_host_headless || {
            #[cfg(feature = "game_client")]
            {
                {
                    let owner = self.game_client.window_manager_owner_ref();
                    !game_client::gui::os_wnd_widget_tree_nav_ok(owner)
                }
            }
            #[cfg(not(feature = "game_client"))]
            {
                true
            }
        };
        if allow_soft_skirmish_screen && self.ui_manager.current_screen() != Some(Screen::Skirmish)
        {
            self.ui_manager.transition_to_screen(Screen::Skirmish);
        }
        let _ = self.ui_manager.skirmish_menu_mut().initialize();
        if let Some(map) = args.get("map") {
            self.ui_manager
                .skirmish_menu_mut()
                .set_map_name(map.clone());
            // Wave 837: also stamp GameClient skirmish_setup / options state so
            // ButtonStart residual cannot keep ShellMapMD over the control map.
            #[cfg(feature = "game_client")]
            {
                {
                    let setup_handle = self.game_client.skirmish_setup();

                    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                    setup.set_selected_map(map.clone());
                    let info = setup.lobby_mut();
                    info.set_map(map.clone());
                }
                game_client::gui::callbacks::set_skirmish_menu_selected_map_on(
                    Some(self.game_client.window_manager_owner_ref()),
                    map.clone(),
                );
            }
        }
        let _ = self
            .ui_manager
            .skirmish_menu_mut()
            .configure_slot_medium_ai(1);

        if let Some(map) = args.get("map") {
            self.ui_manager
                .skirmish_menu_mut()
                .set_map_name(map.clone());
        }
        let _ = self
            .ui_manager
            .skirmish_menu_mut()
            .configure_slot_medium_ai(1);

        let mut wnd_start_ok = false;
        #[cfg(feature = "game_client")]
        {
            // Wave 833/835: headless default avoids SkirmishGameOptionsMenu.wnd
            // *layout parse* (stalls the frame). Wave 835 still runs map-select /
            // slot / rules / ButtonStart *state latch* residuals without create_layout.
            // Opt into heavy layout push with GENERALS_RUNTIME_HOST_SKIRMISH_WND=1.
            let push_wnd_layout = if self.runtime_host_headless {
                std::env::var("GENERALS_RUNTIME_HOST_SKIRMISH_WND")
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false)
            } else {
                self.command_line.use_runtime_host_wnd()
            };
            // Headless always runs latch peels; interactive needs layout when WND on.
            let run_wnd_latches = push_wnd_layout || self.runtime_host_headless;
            if run_wnd_latches {
                if push_wnd_layout {
                    self.enter_shell_screen_from_runtime_host(
                        Some("Skirmish"),
                        "Menus/SkirmishGameOptionsMenu.wnd",
                    )?;
                }
                // Bind control IDs + selected map into WND state when possible.
                // Prefer retail map-select overlay residual (ButtonSelectMap →
                // Listbox/OK) before Start, matching C++ player map pick.
                let mut map_select_wnd_ok = false;
                if let Some(map) = args.get("map") {
                    map_select_wnd_ok = self.with_receiving_menu_effects(|effects| {
                        game_client::gui::callbacks::drive_os_wnd_skirmish_map_select_like_cpp(
                            map.clone(),
                            effects,
                        )
                    })?;
                    if !map_select_wnd_ok {
                        map_select_wnd_ok =
                            game_client::gui::callbacks::simulate_skirmish_map_select_and_confirm(
                                self.game_client.window_manager_owner_ref(),
                                map.clone(),
                            );
                    }
                    // Wave 837: always force-commit control map into setup after
                    // latch attempt (shell residual must not win).
                    {
                        let setup_handle = self.game_client.skirmish_setup();

                        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                        setup.set_selected_map(map.clone());
                        let info = setup.lobby_mut();
                        info.set_map(map.clone());
                    }
                    game_client::gui::callbacks::set_skirmish_menu_selected_map_on(
                    Some(self.game_client.window_manager_owner_ref()),
                    map.clone(),
                );
                    if map_select_wnd_ok
                        || !self.game_client.skirmish_setup().lock().unwrap_or_else(|e| e.into_inner())
                            .lobby()
                            .get_map()
                            .is_empty()
                    {
                        map_select_wnd_ok = true;
                    }
                }
                // C++ init residual: human+MedAI slots and default rules
                // (cash/SW/speed) before Start.
                let match_options_ok =
                    game_client::gui::callbacks::simulate_skirmish_prepare_match_options(
                        self.game_client.window_manager_owner_ref(),
                    );
                let slot_ai_wnd_ok = match_options_ok;
                // Optional difficulty override from control-file args.
                if let Some(diff) = args.get("ai") {
                    let state = match diff.to_ascii_lowercase().as_str() {
                        "easy" => Some(game_client::gui::skirmish_setup::SlotState::EasyAI),
                        "hard" | "brutal" => Some(game_client::gui::skirmish_setup::SlotState::BrutalAI),
                        "medium" | "med" => Some(game_client::gui::skirmish_setup::SlotState::MedAI),
                        _ => None,
                    };
                    if let Some(state) = state {
                        let _ = game_client::gui::callbacks::simulate_skirmish_configure_slot_ai(
                            self.game_client.window_manager_owner_ref(),
                            1, state, -1, -1, -1,
                        );
                    }
                }
                // Optional starting cash override (retail combo amounts only).
                if let Some(cash) = args.get("cash") {
                    if let Ok(amount) = cash.parse::<u32>() {
                        let _ = game_client::gui::callbacks::simulate_skirmish_set_starting_cash(
                            self.game_client.window_manager_owner_ref(),
                            amount,
                        );
                    }
                }
                if let Some(faction) = args.get("faction") {
                    let definitions = self.game_logic.player_template_definitions.as_ref()
                        .ok_or("receiving world has no player template definitions")?;
                    let setup_handle = self.game_client.skirmish_setup();
                    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                    set_host_skirmish_faction(&mut setup, definitions, faction)?;
                }
                wnd_start_ok = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::callbacks::drive_os_wnd_skirmish_start_like_cpp(effects)
                })?;
                if !wnd_start_ok {
                    wnd_start_ok = self.with_receiving_menu_effects(|effects| {
                        game_client::gui::callbacks::simulate_skirmish_start_button_gadget_selected(
                            effects,
                        )
                    })?;
                }
                if map_select_wnd_ok && wnd_start_ok {
                    // Preserve map-select residual in cmd when both peels fire.
                    // Final cmd is rewritten below after NewGame drain.
                    self.runtime_host_last_gameplay_cmd = "click_skirmish_map_select_ok_wnd".into();
                }
                if wnd_start_ok {
                    // WND path posts NewGame; drain immediately so headless host
                    // does not wait for next Menu tick.
                    let start_cmd = if map_select_wnd_ok && match_options_ok {
                        "click_skirmish_start_ok_wnd_via_map_select_slots_rules"
                    } else if map_select_wnd_ok && slot_ai_wnd_ok {
                        "click_skirmish_start_ok_wnd_via_map_select_slots"
                    } else if map_select_wnd_ok {
                        "click_skirmish_start_ok_wnd_via_map_select"
                    } else if match_options_ok {
                        "click_skirmish_start_ok_wnd_via_slots_rules"
                    } else if slot_ai_wnd_ok {
                        "click_skirmish_start_ok_wnd_via_slots"
                    } else {
                        "click_skirmish_start_ok_wnd"
                    };
                    // Wave 840: control-file map wins over boot ShellMap pending residual.
                    let control_map = args.get("map").cloned().filter(|m| !m.trim().is_empty());
                    if self
                        .game_client
                        .message_stream()
                        .get_messages()
                        .iter()
                        .any(|message| message.skirmish_launch().is_some())
                    {
                        self.pump_native_client_commands()?;
                        self.runtime_host_last_gameplay_cmd = start_cmd.into();
                    } else if let Some(mut request) = self.take_pending_new_game_start_request() {
                        let map = control_map
                            .clone()
                            .filter(|m| !Self::map_name_is_shell_residual(m))
                            .unwrap_or(request.map);
                        let map = if Self::map_name_is_shell_residual(&map) {
                            control_map.clone().unwrap_or(map)
                        } else {
                            map
                        };
                        request.map = map;
                        self.start_game_from_ui(request)?;
                        let _ = Self::take_new_game_dispatch_from_common_stream(
                            self.host_message_stream_mut(),
                        );
                        self.runtime_host_last_gameplay_cmd = start_cmd.into();
                    } else if let Some(map) = control_map.clone() {
                        self.start_game_from_ui(HostStartRequest::without_player_template(
                            GameMode::Skirmish,
                            "USA".into(),
                            map,
                            None,
                        ))?;
                        self.runtime_host_last_gameplay_cmd =
                            "click_skirmish_start_ok_wnd_control_map".into();
                    } else {
                        self.runtime_host_last_gameplay_cmd =
                            "click_skirmish_start_wnd_pending".into();
                    }
                } else if map_select_wnd_ok {
                    // Map committed but Start did not claim — still honest residual.
                    self.runtime_host_last_gameplay_cmd = "click_skirmish_map_select_ok_wnd".into();
                }
            }
        }

        if !wnd_start_ok
            && !self
                .runtime_host_last_gameplay_cmd
                .starts_with("click_skirmish_start_ok")
        {
            match self
                .ui_manager
                .skirmish_menu_mut()
                .simulate_start_button_click()
            {
                Some(crate::ui::UIEvent::StartGame {
                    mode,
                    faction,
                    map,
                    skirmish,
                }) => {
                    // Wave 840: prefer control map over soft menu residual shell map.
                    let map = args
                        .get("map")
                        .cloned()
                        .filter(|m| !m.trim().is_empty())
                        .filter(|m| !Self::map_name_is_shell_residual(m))
                        .unwrap_or(map);
                    self.start_game_from_ui(HostStartRequest::without_player_template(
                        mode, faction, map, skirmish,
                    ))?;
                    self.runtime_host_last_gameplay_cmd = "click_skirmish_start_ok".into();
                }
                Some(other) => {
                    self.ui_manager.queue_event(other);
                    self.runtime_host_last_gameplay_cmd = "click_skirmish_start_event".into();
                }
                None => {
                    self.runtime_host_last_gameplay_cmd = "click_skirmish_start_miss".into();
                }
            }
        }

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_skirmish_options_wnd(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "validate".to_string());
        let ok = match action.as_str() {
            "resolve" => {
                crate::gameplay_layout::resolve_skirmish_options_wnd_path().is_some()
                    || crate::gameplay_layout::skirmish_options_wnd_honesty().assets_unavailable
            }
            "validate" | "prepare" => {
                crate::gameplay_layout::simulate_skirmish_options_wnd_prepare_honesty()
            }
            "start" | "button_start" => false,
            _ => self.host_unknown_action_fail_closed(false),
        };
        self.runtime_host_last_gameplay_cmd = if ok {
            format!("click_skirmish_options_wnd_ok_{action}")
        } else {
            format!("click_skirmish_options_wnd_miss_{action}")
        };
    }

    pub(super) fn runtime_host_cmd_open_load_game(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            wnd_ok = self.with_receiving_menu_effects(|effects| {
                game_client::gui::simulate_main_menu_load_game_button_gadget_selected(effects)
            })?;
            // Also bind SaveLoad LoadOnly residual controls.
            self.with_receiving_menu_effects(|effects| {
                game_client::gui::callbacks::simulate_save_load_menu_bind_layout(
                    false,
                    game_engine::SaveLoadLayoutType::LoadOnly,
                    effects,
                )
            })?;
        }
        self.enter_shell_menu_from_runtime_host(Some("LoadGame"))?;
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            "open_load_game_ok_wnd".into()
        } else {
            "open_load_game_ok".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_save_load(&mut self, args: &HashMap<String, String>) {
        // Retail SaveLoad list select + Load/Save/Delete/Back residual.
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "load".to_string());
        let slot = args
            .get("slot")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::callbacks::{
                simulate_save_load_menu_back_button_gadget_selected,
                simulate_save_load_menu_delete_button_gadget_selected,
                simulate_save_load_menu_prepare_load,
                simulate_save_load_menu_save_button_gadget_selected,
                simulate_save_load_menu_select_slot,
            };
            let outcome = self.with_receiving_menu_effects(|effects| match action.as_str() {
                "save" => {
                    let _ = simulate_save_load_menu_select_slot(slot, effects);
                    simulate_save_load_menu_save_button_gadget_selected(effects)
                }
                "delete" => {
                    let _ = simulate_save_load_menu_select_slot(slot, effects);
                    simulate_save_load_menu_delete_button_gadget_selected(effects)
                }
                "back" => simulate_save_load_menu_back_button_gadget_selected(effects),
                _ => simulate_save_load_menu_prepare_load(slot, effects),
            });
            wnd_ok = match outcome {
                Ok(found) => found,
                Err(error) => {
                    self.runtime_host_last_gameplay_cmd = format!("click_save_load_error:{error}");
                    return;
                }
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_save_load_ok_wnd_{action}")
        } else {
            "click_save_load_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_open_online(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.enter_shell_menu_from_runtime_host(Some("Online"))?;

        Ok(())
    }

    pub(super) fn runtime_host_cmd_open_network(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.enter_shell_screen_from_runtime_host(Some("Network"), "Menus/LanLobbyMenu.wnd")?;

        Ok(())
    }

    pub(super) fn runtime_host_cmd_open_replay(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.enter_shell_screen_from_runtime_host(Some("Replay"), "Menus/ReplayMenu.wnd")?;

        Ok(())
    }

    pub(super) fn runtime_host_cmd_open_challenge_menu(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            self.enter_shell_screen_from_runtime_host(Some("MainMenu"), "Menus/MainMenu.wnd")?;
            let _ = self.with_receiving_menu_effects(|effects| {
                game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
            })?;
            wnd_ok = self.with_receiving_menu_effects(|effects| {
                game_client::gui::drive_os_wnd_open_challenge_menu_like_cpp(effects)
            })?;
            if !wnd_ok {
                wnd_ok = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::simulate_main_menu_challenge_button_gadget_selected(effects)
                })?;
            }
        }
        self.enter_shell_screen_from_runtime_host(Some("Challenge"), "Menus/ChallengeMenu.wnd")?;
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            "open_challenge_menu_ok_wnd".into()
        } else {
            "open_challenge_menu_ok".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_challenge_start(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        // Retail ChallengeMenu general select + ButtonPlay residual.
        let general = args
            .get("general")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            wnd_ok = self.with_receiving_menu_effects(|effects| {
                game_client::gui::callbacks::drive_os_wnd_challenge_start_like_cpp(general, effects)
            })?;
            if !wnd_ok {
                wnd_ok = self.with_receiving_menu_effects(|effects| {
                    game_client::gui::callbacks::simulate_challenge_menu_prepare_start(
                        general, effects,
                    )
                })?;
            }
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            "click_challenge_start_ok_wnd".into()
        } else {
            "click_challenge_start_miss".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_start_game(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let mode = Self::parse_runtime_host_mode(args.get("mode").map(String::as_str));
        let map = args
            .get("map")
            .cloned()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SKIRMISH_MAP.to_string());
        #[cfg(feature = "game_client")]
        if mode == GameMode::Skirmish {
            if let Some(faction) = args.get("faction") {
                let definitions = self.game_logic.player_template_definitions.as_ref()
                    .ok_or("receiving world has no player template definitions")?;
                let setup_handle = self.game_client.skirmish_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if (0..game_engine::System::CHALLENGE_MAX_SLOTS).any(|slot| {
                    setup.lobby().get_slot(slot).is_some_and(|entry| entry.is_human())
                }) {
                    set_host_skirmish_faction(&mut setup, definitions, faction)?;
                }
            }
        }
        // Prefer live client skirmish setup (WND path); else golden 2-slot host config.
        let skirmish = if matches!(mode, GameMode::Skirmish) {
            #[cfg(feature = "game_client")]
            {
                crate::skirmish_config::config_from_client_skirmish_setup_with_definitions(
                    &self
                        .game_client
                        .skirmish_setup()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()),
                    Some(map.as_str()),
                    self.game_logic.player_template_definitions.as_ref(),
                    self.game_logic.multiplayer_definitions.as_deref()
                        .ok_or("receiving world has no multiplayer settings")?,
                )
                .or_else(|| Some(host_fallback_skirmish(&map, args.get("faction").map(String::as_str))))
            }
            #[cfg(not(feature = "game_client"))]
            {
                Some(host_fallback_skirmish(&map, args.get("faction").map(String::as_str)))
            }
        } else {
            None
        };
        let faction = args
            .get("faction")
            .cloned()
            .or_else(|| {
                skirmish
                    .as_ref()
                    .map(crate::skirmish_config::local_faction_from_config)
            })
            .unwrap_or_else(|| "USA".to_string());
        self.set_runtime_host_ui_screen_override(None);
        self.start_game_from_ui(HostStartRequest::without_player_template(
            mode, faction, map, skirmish,
        ))?;
        // start_game_from_ui transitions Loading -> InGame internally
        Ok(())
    }
    // WND parity: enqueue MSG_NEW_GAME on the common stream so Menu drain
    // (take_pending_new_game_start_request) is exercised on the live engine.

    pub(super) fn runtime_host_cmd_queue_new_game(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        use game_engine::common::message_stream::{get_message_stream, GameMessageType};
        let mode_code = args
            .get("mode")
            .and_then(|m| match m.trim().to_ascii_lowercase().as_str() {
                "skirmish" | "2" => Some(2),
                "single" | "sp" | "0" => Some(0),
                "lan" | "1" => Some(1),
                "replay" | "3" => Some(3),
                _ => m.trim().parse::<i32>().ok(),
            })
            .unwrap_or(2);
        let map = args
            .get("map")
            .cloned()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SKIRMISH_MAP.to_string());
        #[cfg(feature = "game_client")]
        {
            // Seed client setup map so config_from_client can resolve.
            let setup_handle = self.game_client.skirmish_setup();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup.set_selected_map(map.clone());
            setup.lobby_mut().set_map(map.clone());
            if setup
                .lobby()
                .get_slot(0)
                .map(|s| !s.is_occupied())
                .unwrap_or(true)
            {
                use game_client::gui::skirmish_setup::SlotState;
                if let Some(slot) = setup.lobby_mut().get_slot_mut(0) {
                    slot.set_state(SlotState::Player, "Player".into(), 1);
                    slot.set_player_template(-1);
                    slot.set_team_number(0);
                    slot.set_start_pos(0);
                }
                if let Some(slot) = setup.lobby_mut().get_slot_mut(1) {
                    slot.set_state(SlotState::MedAI, "AI".into(), 0);
                    slot.set_player_template(-1);
                    slot.set_team_number(1);
                    slot.set_start_pos(1);
                }
            }
            // The queued path freezes GameInfo before the launch label is
            // applied. Resolve the explicit local side after seeding empty
            // slots, just as the direct start path does for a populated lobby.
            if mode_code == 2 {
                apply_host_skirmish_queue_args(
                    &mut setup,
                    self.game_logic.player_template_definitions.as_ref(),
                    args,
                )?;
            }
        }
        let configured_rate = self.fps_limiter.configured_rate();
        let msg = self.host_message_stream_mut().append_message(GameMessageType::NewGame);
        msg.append_integer_argument(mode_code);
        msg.append_integer_argument(1); // DIFFICULTY_NORMAL
        msg.append_integer_argument(0); // rank points
        // Carry the launch rate into MSG_NEW_GAME. A hard-coded 30 here
        // replaced the benchmark's -fps or -nofpslimit at match admission.
        msg.append_integer_argument(configured_rate);

        // Keep the map on this queued request when an earlier Shell command
        // defers its drain.
        msg.set_owned_new_game_map(map.clone());
        info!("Runtime host queued NewGame mode_code={mode_code} map={map}");
        // Peek + host start, then deliver all surviving client messages to
        // the newly installed Main owner before dropping NewGame leftovers.
        if let Some(request) = self.take_pending_new_game_start_request() {
            info!(
                "Runtime host NewGame drain: mode={:?} faction={} map={}",
                request.mode, request.faction, request.map
            );
            self.set_runtime_host_ui_screen_override(None);
            self.start_game_from_ui(request)?;
            #[cfg(feature = "game_client")]
            {
                self.pump_native_client_commands()?;
            }
            let _ = Self::take_new_game_dispatch_from_common_stream(
                self.host_message_stream_mut(),
            );
        } else {
            warn!("Runtime host queued NewGame but drain produced no start request");
            if self.current_state != GameState::Menu {
                self.request_state_change(GameState::Menu);
            }
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "game_client"))]
mod faction_tests {
    use super::*;

    #[test]
    fn fallback_roster_uses_requested_promotion_template() {
        use crate::skirmish_config::SkirmishPlayerTemplateSelection::Exact;
        let config = host_fallback_skirmish("test", Some("China"));
        assert_eq!(config.slots[0].faction, "China");
        assert!(matches!(&config.slots[0].player_template, Exact { template_name, .. } if template_name == "FactionChina"));
        assert_eq!(config.slots[1].faction, "GLA");
    }

    #[test]
    fn explicit_faction_updates_receiving_gameinfo_not_peer() {
        let definitions = crate::skirmish_config::lobby_definition_tests::slot_definitions();
        let expected = definitions.find_template_index("FactionAmerica").unwrap() as i32;
        let mut owner = game_client::gui::skirmish_setup::SkirmishSetup::default();
        let mut peer = game_client::gui::skirmish_setup::SkirmishSetup::default();
        for setup in [&mut owner, &mut peer] {
            let info = setup.lobby_mut();
            let ip = info.get_local_ip();
            let slot = info.get_slot_mut(0).unwrap();
            slot.set_state(game_client::gui::skirmish_setup::SlotState::Player, "Player".into(), ip);
            slot.set_player_template(-1);
        }
        set_host_skirmish_faction(&mut owner, &definitions, "USA").unwrap();
        assert_eq!(owner.lobby().get_slot(0).unwrap().get_player_template(), expected);
        assert_eq!(peer.lobby().get_slot(0).unwrap().get_player_template(), -1);
        assert!(set_host_skirmish_faction(&mut owner, &definitions, "invalid").is_err());
        assert_eq!(owner.lobby().get_slot(0).unwrap().get_player_template(), expected);
    }

    #[test]
    fn queue_new_game_pin_args_target_local_enemy_and_seed() {
        // Self-contained catalog: the slot witnesses have no FactionChina.
        let mut definitions = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
        definitions.apply_source(
            "PlayerTemplate FactionAmerica\n Side = America\n BaseSide = America\n StartingBuilding = AmericaCommandCenter\nEnd\n\
             PlayerTemplate FactionChina\n Side = China\n BaseSide = China\n StartingBuilding = ChinaCommandCenter\nEnd\n",
            game_engine::common::ini::INILoadType::Overwrite,
        ).expect("admit pin test templates");
        let mut setup = game_client::gui::skirmish_setup::SkirmishSetup::default();
        // The same empty-lobby seeding runtime_host_cmd_queue_new_game performs.
        {
            use game_client::gui::skirmish_setup::SlotState;
            let info = setup.lobby_mut();
            if let Some(slot) = info.get_slot_mut(0) {
                slot.set_state(SlotState::Player, "Player".into(), 1);
                slot.set_player_template(-1);
                slot.set_team_number(0);
                slot.set_start_pos(0);
            }
            if let Some(slot) = info.get_slot_mut(1) {
                slot.set_state(SlotState::MedAI, "AI".into(), 0);
                slot.set_player_template(-1);
                slot.set_team_number(1);
                slot.set_start_pos(1);
            }
        }
        let args = HashMap::from([
            ("faction".to_string(), "USA".to_string()),
            ("enemy_faction".to_string(), "China".to_string()),
            ("seed".to_string(), "1337".to_string()),
        ]);
        apply_host_skirmish_queue_args(&mut setup, Some(&definitions), &args).unwrap();
        let usa = definitions.find_template_index("FactionAmerica").unwrap() as i32;
        let china = definitions.find_template_index("FactionChina").unwrap() as i32;
        assert_eq!(setup.lobby().get_slot(0).unwrap().get_player_template(), usa);
        assert_eq!(setup.lobby().get_slot(1).unwrap().get_player_template(), china);
        assert_eq!(setup.lobby().snapshot().seed, 1337);
    }
}
