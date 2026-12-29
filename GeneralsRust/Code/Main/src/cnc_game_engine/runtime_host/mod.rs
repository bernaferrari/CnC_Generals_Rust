#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unreachable_patterns
)]
use super::*;

mod campaign_menus;
mod dialogs;
mod gameplay;
mod gameplay_orders;
mod gameplay_select;
mod hud_bar;
mod overlay_clicks;
mod shell_core;
mod skirmish;

// Command values are explicit opt-ins. For compatibility the environment
// switches accept anything except the empty string, 0, false and no.
fn argument<'a>(args: &'a HashMap<String, String>, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| args.get(*name)).map(|v| v.trim())
}

fn affirmative(value: &str) -> bool {
    value == "1" || value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("true")
}

fn enabled_environment_value(value: &str) -> bool {
    !matches!(value, "" | "0") && !value.eq_ignore_ascii_case("no") && !value.eq_ignore_ascii_case("false")
}

fn opted_in(args: &HashMap<String, String>, names: &[&str], variable: &str) -> bool {
    argument(args, names).is_some_and(affirmative)
        || std::env::var_os(variable).is_some_and(|v| enabled_environment_value(&v.to_string_lossy()))
}

fn auto_target(args: &HashMap<String, String>) -> bool {
    opted_in(args, &["auto_target", "pick_any"], "GENERALS_RUNTIME_HOST_AUTO_TARGET")
}

fn default_template(args: &HashMap<String, String>) -> bool {
    opted_in(args, &["default_template"], "GENERALS_RUNTIME_HOST_DEFAULT_TEMPLATE")
}

fn alias_fallback(args: &HashMap<String, String>) -> bool {
    opted_in(args, &["alias_fallback", "soft_alias"], "GENERALS_RUNTIME_HOST_ALIAS_FALLBACK")
}

fn supply_floor(args: &HashMap<String, String>) -> Option<u32> {
    let requested = argument(args, &["grant_supplies", "min_supplies"]);
    let environment = std::env::var_os("GENERALS_RUNTIME_HOST_GRANT_MIN_SUPPLIES");
    let value = environment.as_deref().map(std::ffi::OsStr::to_string_lossy);
    requested_floor(requested, value.as_deref())
}

// 1 enables the default grant. Larger numbers set an explicit minimum.
fn requested_floor(requested: Option<&str>, environment: Option<&str>) -> Option<u32> {
    let number = requested.and_then(|v| v.parse::<u32>().ok());
    if !requested.is_some_and(affirmative)
        && number.unwrap_or_default() == 0
        && !environment.is_some_and(enabled_environment_value)
    {
        return None;
    }
    number.filter(|&n| n > 1)
        .or_else(|| environment?.trim().parse().ok().filter(|&n| n > 1))
        .or(Some(25_000))
}

impl CnCGameEngine {
    fn auto_select_for_order(
        &mut self,
        args: &HashMap<String, String>,
        pick: impl FnOnce(&crate::presentation_frame::PresentationFrame) -> Option<crate::game_logic::ObjectId>,
    ) {
        if self.selection.selected_objects.is_empty()
            && auto_target(args)
            && let Some(frame) = self.last_presentation_frame.as_deref()
            && let Some(id) = pick(frame)
        {
            self.host_set_selection(self.current_player_id, vec![id]);
        }
    }

    pub(super) fn apply_runtime_host_command(&mut self, raw_command: &str) -> Result<(), String> {
        let mut parts = raw_command.split('|');
        let command = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
        if command.is_empty() {
            return Ok(());
        }

        // Both windowed and multi-instance drivers drain commands before
        // polling the frame. Only commands need ownership; status uses the
        // displayed match while its next tick is running.
        self.acquire_host_world("runtime command")?;

        let mut args = HashMap::<String, String>::new();
        for part in parts {
            if let Some((key, value)) = part.split_once('=') {
                args.insert(
                    key.trim().to_ascii_lowercase(),
                    value.trim().trim_matches('"').to_string(),
                );
            }
        }

        match command.as_str() {
            #[cfg(feature = "game_client")]
            "camera_shake_save_continuation_gate" => {
                self.host.last_gameplay_cmd = match self.run_camera_window_continuation_gate() {
                    Ok(report) => format!("camera_owner_gate_ok:{}", report.display()),
                    Err(reason) => format!("camera_owner_gate_fail:{reason}"),
                };
            }
            "exit" => self.runtime_host_cmd_exit(&args),
            "menu" | "quit_to_menu" | "exit_to_menu" => self.runtime_host_cmd_menu(&args)?,
            "toggle_pause" | "pause" => self.runtime_host_cmd_toggle_pause(&args)?,
            "open_message_of_the_day" | "open_motd" => self.runtime_host_cmd_open_message_of_the_day(&args)?,
            "open_get_updates" | "open_updates" => self.runtime_host_cmd_open_get_updates(&args)?,
            "open_world_builder" | "launch_world_builder" => self.runtime_host_cmd_open_world_builder(&args)?,
            "options_probe" => self.runtime_host_cmd_options_probe(&args),
            "open_options" | "options" => self.runtime_host_cmd_open_options(&args)?,
            "open_credits" => self.runtime_host_cmd_open_credits(&args)?,
            "click_credits_menu" => self.runtime_host_cmd_click_credits_menu(&args)?,
            "show_message_box" => self.runtime_host_cmd_show_message_box(&args),
            "click_message_box" => self.runtime_host_cmd_click_message_box(&args)?,
            "toggle_diplomacy" => self.runtime_host_cmd_toggle_diplomacy(&args)?,
            "click_diplomacy" => self.runtime_host_cmd_click_diplomacy(&args)?,
            "open_popup_replay" => self.runtime_host_cmd_open_popup_replay(&args)?,
            "click_popup_replay" => self.runtime_host_cmd_click_popup_replay(&args),
            "open_single_player_menu" => self.runtime_host_cmd_open_single_player_menu(&args)?,
            "click_single_player_menu" => self.runtime_host_cmd_click_single_player_menu(&args)?,
            "open_map_select_menu" => self.runtime_host_cmd_open_map_select_menu(&args)?,
            "click_map_select_menu" => self.runtime_host_cmd_click_map_select_menu(&args)?,
            "toggle_control_bar" => self.runtime_host_cmd_toggle_control_bar(&args),
            "click_control_bar" => self.runtime_host_cmd_click_control_bar(&args)?,
            "open_single_player_menu" => self.runtime_host_cmd_open_single_player_menu_2(&args)?,
            "open_multiplayer_menu" => self.runtime_host_cmd_open_multiplayer_menu(&args)?,
            "open_load_replay_menu" => self.runtime_host_cmd_open_load_replay_menu(&args)?,
            "click_replay_menu" => self.runtime_host_cmd_click_replay_menu(&args)?,
            "toggle_quit_menu" => self.runtime_host_cmd_toggle_quit_menu(&args)?,
            "click_quit_menu" => self.runtime_host_cmd_click_quit_menu(&args)?,
            "open_keyboard_options" => self.runtime_host_cmd_open_keyboard_options(&args)?,
            "click_keyboard_options" => self.runtime_host_cmd_click_keyboard_options(&args)?,
            "open_score_screen" => self.runtime_host_cmd_open_score_screen(&args)?,
            "click_score_screen" => self.runtime_host_cmd_click_score_screen(&args)?,
            "open_options_menu" => self.runtime_host_cmd_open_options_menu(&args)?,
            "click_options_menu" => self.runtime_host_cmd_click_options_menu(&args)?,
            "open_difficulty_menu" => self.runtime_host_cmd_open_difficulty_menu(&args)?,
            "click_difficulty_select" => self.runtime_host_cmd_click_difficulty_select(&args)?,
            "show_loading_screen" => self.runtime_host_cmd_show_loading_screen(&args)?,
            "click_loading_screen" => self.runtime_host_cmd_click_loading_screen(&args)?,
            "toggle_in_game_chat" => self.runtime_host_cmd_toggle_in_game_chat(&args)?,
            "click_in_game_chat" => self.runtime_host_cmd_click_in_game_chat(&args)?,
            "click_idle_worker" => self.runtime_host_cmd_click_idle_worker(&args),
            "open_generals_exp" => self.runtime_host_cmd_open_generals_exp(&args),
            "click_generals_exp" => self.runtime_host_cmd_click_generals_exp(&args),
            "open_popup_communicator" => self.runtime_host_cmd_open_popup_communicator(&args),
            "click_popup_communicator" => self.runtime_host_cmd_click_popup_communicator(&args),
            "click_replay_control" => self.runtime_host_cmd_click_replay_control(&args)?,
            "toggle_shell_map" => self.runtime_host_cmd_toggle_shell_map(&args),
            "click_shell_map" => self.runtime_host_cmd_click_shell_map(&args),
            "click_beacon" => self.runtime_host_cmd_click_beacon(&args),
            "click_eva" => self.runtime_host_cmd_click_eva(&args),
            "click_ime" => self.runtime_host_cmd_click_ime(&args)?,
            "click_smudge" => self.runtime_host_cmd_click_smudge(&args),
            "click_ocl_timer" => self.runtime_host_cmd_click_ocl_timer(&args),
            "click_control_bar_resizer" => self.runtime_host_cmd_click_control_bar_resizer(&args),
            "click_under_construction" => self.runtime_host_cmd_click_under_construction(&args),
            "click_structure_inventory" => self.runtime_host_cmd_click_structure_inventory(&args),
            "click_multi_select" => self.runtime_host_cmd_click_multi_select(&args),
            "click_credits_roll" => self.runtime_host_cmd_click_credits_roll(&args)?,
            "click_challenge_generals" => self.runtime_host_cmd_click_challenge_generals(&args),
            "click_window_video" => self.runtime_host_cmd_click_window_video(&args),
            "click_main_menu_layout" => self.runtime_host_cmd_click_main_menu_layout(&args),
            "click_control_bar_scheme" => self.runtime_host_cmd_click_control_bar_scheme(&args),
            "click_control_bar_print_positions" => self.runtime_host_cmd_click_control_bar_print_positions(&args),
            "click_main_menu_wnd" => self.runtime_host_cmd_click_main_menu_wnd(&args),
            "click_shell_skirmish_nav" => self.runtime_host_cmd_click_shell_skirmish_nav(&args),
            "click_campaign_start" => self.runtime_host_cmd_click_campaign_start(&args)?,
            "open_skirmish_menu" => self.runtime_host_cmd_open_skirmish_menu(&args)?,
            "click_skirmish_start" => self.runtime_host_cmd_click_skirmish_start(&args)?,
            "click_skirmish_options_wnd" => self.runtime_host_cmd_click_skirmish_options_wnd(&args),
            "open_load_game" => self.runtime_host_cmd_open_load_game(&args)?,
            "click_save_load" => self.runtime_host_cmd_click_save_load(&args),
            "open_online" => self.runtime_host_cmd_open_online(&args)?,
            "open_network" => self.runtime_host_cmd_open_network(&args)?,
            "open_replay" => self.runtime_host_cmd_open_replay(&args)?,
            "open_challenge_menu" => self.runtime_host_cmd_open_challenge_menu(&args)?,
            "click_challenge_start" => self.runtime_host_cmd_click_challenge_start(&args)?,
            "start_game" => self.runtime_host_cmd_start_game(&args)?,
            "queue_new_game" => self.runtime_host_cmd_queue_new_game(&args)?,
            "save_game" | "quicksave" => self.runtime_host_cmd_save_game(&args),
            "quickload" => self.runtime_host_cmd_quickload(&args),
            "load_game" => self.runtime_host_cmd_load_game(&args),
            "pause_save" => self.runtime_host_cmd_pause_save(&args)?,
            "pause_load" => self.runtime_host_cmd_pause_load(&args)?,
            "replay" => self.runtime_host_cmd_replay(&args)?,
            "enqueue_production" | "train_unit" => self.runtime_host_cmd_enqueue_production(&args),
            "select_local_unit" => self.runtime_host_cmd_select_local_unit(&args),
            "report_ai_activity" => self.runtime_host_cmd_report_ai_activity(&args),
            "report_world_snapshot" | "world_snapshot" => {
                self.runtime_host_cmd_report_world_snapshot(&args)
            },
            "move" | "move_selected" => self.runtime_host_cmd_move(&args),
            "attack_nearest_enemy" => self.runtime_host_cmd_attack_nearest_enemy(&args),
            "stop_all" | "stop_selected" => self.runtime_host_cmd_stop_all(&args),
            "sell" | "sell_selected" => self.runtime_host_cmd_sell(&args),
            "upgrade" | "queue_upgrade" => self.runtime_host_cmd_upgrade(&args),
            "guard" | "guard_position" => self.runtime_host_cmd_guard(&args),
            "attack_move" | "attackmove" => self.runtime_host_cmd_attack_move(&args),
            "scatter" => self.runtime_host_cmd_scatter(&args),
            "patrol" => self.runtime_host_cmd_patrol(&args),
            "deploy" => self.runtime_host_cmd_deploy(&args),
            "cheer" => self.runtime_host_cmd_cheer(&args),
            "formation" | "create_formation" => self.runtime_host_cmd_formation(&args),
            "capture" | "capture_building" => self.runtime_host_cmd_capture(&args),
            "return_supplies" | "return_to_supply" => self.runtime_host_cmd_return_supplies(&args),
            "evacuate" => self.runtime_host_cmd_evacuate(&args),
            "repair" => self.runtime_host_cmd_repair(&args),
            "return_to_base" => self.runtime_host_cmd_return_to_base(&args),
            "attitude_aggressive" | "aggressive" => self.runtime_host_cmd_attitude_aggressive(&args),
            "attitude_passive" | "passive" => self.runtime_host_cmd_attitude_passive(&args),
            "attitude_sleep" | "sleep" => self.runtime_host_cmd_attitude_sleep(&args),
            "set_rally" | "rally" => self.runtime_host_cmd_set_rally(&args),
            "switch_weapons" => self.runtime_host_cmd_switch_weapons(&args),
            "view_command_center" | "view_cc" => self.runtime_host_cmd_view_command_center(&args),
            "clear_mines" => self.runtime_host_cmd_clear_mines(&args),
            "place_beacon" => self.runtime_host_cmd_place_beacon(&args),
            "hack_internet" | "hack" => self.runtime_host_cmd_hack_internet(&args),
            "cleanup_area" | "cleanup" => self.runtime_host_cmd_cleanup_area(&args),
            "combat_drop" => self.runtime_host_cmd_combat_drop(&args),
            "toggle_overcharge" | "overcharge" => self.runtime_host_cmd_toggle_overcharge(&args),
            "special_power" | "do_special_power" => self.runtime_host_cmd_special_power(&args),
            "remove_beacon" => self.runtime_host_cmd_remove_beacon(&args),
            "demo_suicide" | "detonate_demo" => self.runtime_host_cmd_demo_suicide(&args),
            "detonate_remote" => self.runtime_host_cmd_detonate_remote(&args),
            "view_last_radar" | "view_radar" => self.runtime_host_cmd_view_last_radar(&args),
            "force_attack" | "force_attack_ground" => self.runtime_host_cmd_force_attack(&args),
            "force_attack_object" | "force_attack_target" => self.runtime_host_cmd_force_attack_object(&args),
            "select_all" | "select_all_units" => self.runtime_host_cmd_select_all(&args),
            "select_all_combat" => self.runtime_host_cmd_select_all_combat(&args),
            "assign_control_group" | "set_control_group" => self.runtime_host_cmd_assign_control_group(&args),
            "recall_control_group" | "select_control_group" => self.runtime_host_cmd_recall_control_group(&args),
            "waypoint_mode" | "toggle_waypoint" => self.runtime_host_cmd_waypoint_mode(&args),
            "add_waypoint" | "waypoint" => self.runtime_host_cmd_add_waypoint(&args),
            "box_select" => self.runtime_host_cmd_box_select(&args),
            "select_similar" | "double_click_select" => self.runtime_host_cmd_select_similar(&args),
            "select_on_screen" => self.runtime_host_cmd_select_on_screen(&args),
            "select_aircraft" => self.runtime_host_cmd_select_aircraft(&args),
            "select_idle_harvesters" | "select_idle" => self.runtime_host_cmd_select_idle_harvesters(&args),
            "select_structures" => self.runtime_host_cmd_select_structures(&args),
            "select_moving" => self.runtime_host_cmd_select_moving(&args),
            "camera_reset" | "reset_camera" => self.runtime_host_cmd_camera_reset(&args),
            "camera_look_at" | "look_at" => self.runtime_host_cmd_camera_look_at(&args),
            "camera_zoom" | "zoom" => self.runtime_host_cmd_camera_zoom(&args),
            "camera_track" | "toggle_camera_track" => self.runtime_host_cmd_camera_track(&args),
            "cancel_production" | "cancel_queue" => self.runtime_host_cmd_cancel_production(&args),
            "open_diplomacy" | "diplomacy" => self.runtime_host_cmd_open_diplomacy(&args),
            "auto_attack" | "sticky_auto_attack" | "toggle_auto_attack" => self.runtime_host_cmd_auto_attack(&args),
            // Opt-in visual review in an isolated, running developer session.
            // Use the same terrain, particles and lighting as a live frame.
            #[cfg(all(feature = "game_client", any(debug_assertions, feature = "dev-tools")))]
            "inspect_fx" if std::env::var_os("GENERALS_FX_REVIEW").is_some() => {
                let point = |axis: &str| args.get(axis)?.parse::<f32>().ok().filter(|v| v.is_finite());
                let name = args.get("name").map(String::as_str).unwrap_or_default();
                self.host.last_gameplay_cmd = match (self.transition.current_state, point("x"), point("z")) {
                    (GameState::InGame, Some(x), Some(z))
                        if matches!(name, "FX_StructureCollapseFinal" | "FX_Nuke") => {
                        let result = self.with_native_camera_effects(|world, effects| {
                            let mut pos = glam::Vec3::new(x, 0., z);
                            pos.y = world.raw_terrain_ground_height_at(pos);
                            world.dispatch_fx_list_at_host_position_with_effects(name, pos, effects)
                                .then_some(()).ok_or_else(|| "missing FX or receiver".to_owned())
                        });
                        match result {
                            Ok(()) => format!("inspect_fx_ok:{name}"),
                            Err(error) => format!("inspect_fx_fail:{error}"),
                        }
                    }
                    _ => "inspect_fx_fail_invalid_request".into(),
                };
            }
            "request_capture" | "screenshot" => self.runtime_host_cmd_request_capture(&args),
            "construct" | "dozer_construct" | "place_structure" => self.runtime_host_cmd_construct(&args),
            // Windowed sit-through inject: shared WM path, Injected origin
            // (does not latch playable_claim evidence).
            // Headless always fails closed; drive_os_wnd_* is deliberately NOT used.
            "winit_click_named" => self.runtime_host_cmd_winit_click_named(&args)?,
            "winit_menu_nav" => self.runtime_host_cmd_winit_menu_nav(&args)?,
            "winit_gameplay_order" => self.runtime_host_cmd_winit_gameplay_order(&args),
            "winit_click_at" => self.runtime_host_cmd_winit_click_at(&args),
            "press_key" => self.runtime_host_cmd_press_key(&args)?,
            "window_move" | "move_window" => self.runtime_host_cmd_window_move(&args),
            // Physical drive aids: advance Menu FLASH/BUTTONFLASH transitions
            // (C++ plays them at 60 fps; windowed Menu frames are ~4 s, so the
            // SP dropdown is unhittable for 7+ frames without this) and commit
            // the retail UseAlternateMouse option (C++ OptionsMenu.cpp:1157
            // checkbox → CommandXlat.cpp:3656 RMB-context-command mode).
            "tick_main_menu_transitions" => {
                self.runtime_host_cmd_tick_main_menu_transitions(&args)?
            }
            "alternate_mouse" | "use_alternate_mouse" => {
                self.runtime_host_cmd_alternate_mouse(&args)
            }
            _ => {
                debug!(
                    "Ignoring unknown runtime host command '{}'",
                    raw_command.trim()
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod command_options {
    use super::*;

    #[test]
    fn primary_argument_precedes_alias_even_when_disabled() {
        let mut args = HashMap::from([("pick_any".into(), " YeS ".into())]);
        let names = ["auto_target", "pick_any"];
        assert!(argument(&args, &names).is_some_and(affirmative));
        args.insert("auto_target".into(), "0".into());
        assert!(!argument(&args, &names).is_some_and(affirmative));
        assert!(!affirmative("enabled"));
        assert!(enabled_environment_value("enabled"));
    }

    #[test]
    fn grants_preserve_explicit_amounts_and_use_the_default_only_when_enabled() {
        assert_eq!(requested_floor(None, None), None);
        assert_eq!(requested_floor(Some("invalid"), Some("No")), None);
        assert_eq!(requested_floor(Some("1"), None), Some(25_000));
        assert_eq!(requested_floor(Some("yes"), Some("900")), Some(900));
        assert_eq!(requested_floor(Some("0"), Some("TRUE")), Some(25_000));
        assert_eq!(requested_floor(Some("450"), Some("900")), Some(450));
    }
}
