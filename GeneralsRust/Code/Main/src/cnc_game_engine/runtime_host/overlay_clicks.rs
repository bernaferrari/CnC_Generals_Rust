#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

impl CnCGameEngine {
    pub(super) fn runtime_host_cmd_click_replay_control(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "play".to_string());
        let position = args
            .get("position")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::callbacks::{
                drive_os_wnd_replay_control_fast_forward_like_cpp,
                drive_os_wnd_replay_control_pause_like_cpp,
                drive_os_wnd_replay_control_play_like_cpp,
                drive_os_wnd_replay_control_prepare_play_at_like_cpp,
                drive_os_wnd_replay_control_stop_like_cpp, simulate_replay_control_pause,
                simulate_replay_control_play, simulate_replay_control_prepare_play_at,
                simulate_replay_control_seek, simulate_replay_control_stop,
                simulate_replay_control_toggle_fast_forward,
            };
            wnd_ok = self.with_receiving_menu_effects(|effects| match action.as_str() {
                "pause" => {
                    drive_os_wnd_replay_control_pause_like_cpp(effects)
                        || simulate_replay_control_pause(effects)
                }
                "stop" => {
                    drive_os_wnd_replay_control_stop_like_cpp(effects)
                        || simulate_replay_control_stop(effects)
                }
                "ff" | "fast_forward" => {
                    drive_os_wnd_replay_control_fast_forward_like_cpp(effects)
                        || simulate_replay_control_toggle_fast_forward(effects)
                }
                "seek" => simulate_replay_control_seek(position, effects),
                "prepare" | "prepare_play" => {
                    drive_os_wnd_replay_control_prepare_play_at_like_cpp(position, effects)
                        || simulate_replay_control_prepare_play_at(position, effects)
                }
                _ => {
                    drive_os_wnd_replay_control_play_like_cpp(effects)
                        || simulate_replay_control_play(effects)
                }
            })?;
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_replay_control_ok_wnd_{action}")
        } else {
            "click_replay_control_miss".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_toggle_shell_map(&mut self, _args: &HashMap<String, String>) {
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            wnd_ok = game_client::gui::simulate_shell_map_toggle(
                &self.game_client.window_manager_owner(),
            );
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            "toggle_shell_map_ok_wnd".into()
        } else {
            "toggle_shell_map_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_shell_map(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "show".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::{
                simulate_shell_map_hide, simulate_shell_map_prepare_cycle, simulate_shell_map_show,
                simulate_shell_map_toggle,
            };
            wnd_ok = match action.as_str() {
                "hide" => simulate_shell_map_hide(&self.game_client.window_manager_owner()),
                "toggle" => simulate_shell_map_toggle(&self.game_client.window_manager_owner()),
                "prepare_cycle" | "cycle" => {
                    simulate_shell_map_prepare_cycle(&self.game_client.window_manager_owner())
                }
                _ => simulate_shell_map_show(&self.game_client.window_manager_owner()),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_shell_map_ok_wnd_{action}")
        } else {
            "click_shell_map_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_beacon(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "place".to_string());
        let player = args
            .get("player")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let x = args
            .get("x")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let y = args
            .get("y")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let z = args
            .get("z")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let text = args
            .get("text")
            .cloned()
            .unwrap_or_else(|| "beacon".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::system::{
                simulate_beacon_drain_notifications, simulate_beacon_place,
                simulate_beacon_prepare_place_with_text, simulate_beacon_remove,
                simulate_beacon_set_text,
            };
            let beacons = self.game_client.beacons_mut();
            wnd_ok = match action.as_str() {
                "remove" => simulate_beacon_remove(beacons, player, x, y, z),
                "text" => simulate_beacon_set_text(beacons, player, x, y, z, &text),
                "drain" => {
                    let _ = simulate_beacon_drain_notifications(beacons);
                    true
                }
                "prepare" | "prepare_text" => {
                    simulate_beacon_prepare_place_with_text(beacons, player, x, y, z, &text)
                }
                _ => simulate_beacon_place(beacons, player, x, y, z, Some(text.as_str())),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_beacon_ok_wnd_{action}")
        } else {
            "click_beacon_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_eva(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let message = args
            .get("message")
            .cloned()
            .unwrap_or_else(|| "LOWPOWER".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        if action == "verify" {
            let context = self
                .last_presentation_frame
                .as_ref()
                .map(|pres| pres.eva_context.clone())
                .unwrap_or_default();
            let (infos, pending, last, enabled, host_lp, frame) =
                self.eva_recipient.speaker.check_snapshot(&context);
            let played = self.eva_recipient.speaker.played_count();
            self.runtime_host_last_gameplay_cmd = format!(
                "click_eva_verify_infos={infos}_pending={pending}_last={last:?}_played={played}_en={enabled}_hlp={host_lp}_fr={frame}"
            );
            return;
        }
        match action.as_str() {
            "enable" | "logic_enable" => {
                self.host_game_logic_mut().set_eva_enabled(true);
                wnd_ok = true;
            }
            "disable" | "logic_disable" => {
                self.host_game_logic_mut().set_eva_enabled(false);
                wnd_ok = true;
            }
            "reset" => {
                self.host_game_logic_mut().feedback.eva_announcements.reset();
                wnd_ok = true;
            }
            "update" => {
                self.update_owned_eva();
                wnd_ok = true;
            }
            "should_play" | "play" | "prepare" => {
                let token = if action == "prepare" {
                    "LOWPOWER"
                } else {
                    &message
                };
                if let Some(event) =
                    crate::game_logic::host_eva_log::eva_event_from_table_token(token)
                {
                    self.host_game_logic_mut().feedback.eva_announcements.request(event);
                    wnd_ok = true;
                }
            }
            _ => {}
        }
        // Diagnostic inputs enter the same owned handoff as ordinary commands.
        // Power/side remain actual frozen match facts; no synthetic global player.
        if wnd_ok && action != "update" {
            let local = self.host_game_logic().local_player_id().unwrap_or(0);
            let pres = match crate::presentation_frame::PresentationFrame::try_build_from_logic(
                self.host_game_logic_mut(),
                local,
            ) {
                Ok(frame) => frame,
                Err(error) => {
                    self.runtime_host_last_gameplay_cmd = format!("click_eva_frame_error:{error}");
                    return;
                }
            };
            self.apply_presentation_eva_alerts(&pres);
            self.last_presentation_frame = Some(std::sync::Arc::new(pres));
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_eva_ok_wnd_{action}")
        } else {
            "click_eva_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_ime(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let text = args
            .get("text")
            .cloned()
            .unwrap_or_else(|| "nihao".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::{
                drive_os_wnd_ime_clear_candidates_like_cpp,
                drive_os_wnd_ime_prepare_composition_cycle_like_cpp,
                drive_os_wnd_ime_result_like_cpp, simulate_ime_clear_candidates,
                simulate_ime_disable, simulate_ime_enable, simulate_ime_end_composition,
                simulate_ime_prepare_composition_cycle, simulate_ime_reset,
                simulate_ime_result_string, simulate_ime_start_composition,
                simulate_ime_update_composition,
            };
            wnd_ok = self.with_receiving_menu_effects(|effects| match action.as_str() {
                "enable" => simulate_ime_enable(effects),
                "disable" => simulate_ime_disable(effects),
                "start" => simulate_ime_start_composition(effects),
                "update" => simulate_ime_update_composition(&text, text.chars().count(), effects),
                "result" => {
                    drive_os_wnd_ime_result_like_cpp(&text, effects)
                        || simulate_ime_result_string(&text, effects)
                }
                "clear" => {
                    drive_os_wnd_ime_clear_candidates_like_cpp(effects)
                        || simulate_ime_clear_candidates(effects)
                }
                "end" => simulate_ime_end_composition(effects),
                "reset" => simulate_ime_reset(effects),
                _ => {
                    drive_os_wnd_ime_prepare_composition_cycle_like_cpp(&text, effects)
                        || simulate_ime_prepare_composition_cycle(&text, effects)
                }
            })?;
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_ime_ok_wnd_{action}")
        } else {
            "click_ime_miss".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_smudge(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let size = args
            .get("size")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(12.0);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::system::{
                simulate_smudge_add, simulate_smudge_add_set,
                simulate_smudge_prepare_set_with_smudge, simulate_smudge_remove_first,
                simulate_smudge_remove_set, simulate_smudge_reset,
                simulate_smudge_set_count_last_frame,
            };
            wnd_ok = match action.as_str() {
                "add_set" => simulate_smudge_add_set(),
                "add" => simulate_smudge_add(size, 1.0),
                "remove" => simulate_smudge_remove_first(),
                "remove_set" => simulate_smudge_remove_set(),
                "reset" => simulate_smudge_reset(),
                "count" => simulate_smudge_set_count_last_frame(size as i32),
                _ => simulate_smudge_prepare_set_with_smudge(size),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_smudge_ok_wnd_{action}")
        } else {
            "click_smudge_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_ocl_timer(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let remaining = args
            .get("remaining")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(870);
        let total = args
            .get("total")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(900);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                OclTimerLatch, simulate_ocl_timer_format, simulate_ocl_timer_frames_to_display,
                simulate_ocl_timer_prepare_display, simulate_ocl_timer_should_update,
            };
            let mut latch = OclTimerLatch::default();
            wnd_ok = match action.as_str() {
                "format" => {
                    let _ = simulate_ocl_timer_format(&mut latch, remaining, 0.5);
                    true
                }
                "frames" => {
                    let _ = simulate_ocl_timer_frames_to_display(&mut latch, remaining, total);
                    true
                }
                "should_update" => simulate_ocl_timer_should_update(&mut latch, 0, remaining),
                _ => simulate_ocl_timer_prepare_display(&mut latch, remaining, total).is_some(),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_ocl_timer_ok_wnd_{action}")
        } else {
            "click_ocl_timer_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_control_bar_resizer(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let name = args
            .get("name")
            .cloned()
            .unwrap_or_else(|| "ControlBar.wnd:ControlBarParent".to_string());
        let width = args
            .get("width")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1024);
        let height = args
            .get("height")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(768);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                ControlBarResizerLatch, simulate_control_bar_resizer_add_window,
                simulate_control_bar_resizer_clear, simulate_control_bar_resizer_get_optimal_size,
                simulate_control_bar_resizer_prepare_default, simulate_control_bar_resizer_resize,
                simulate_control_bar_resizer_set_base_resolution,
            };
            let mut latch = ControlBarResizerLatch::default();
            wnd_ok = match action.as_str() {
                "add" => simulate_control_bar_resizer_add_window(&mut latch, &name),
                "clear" => simulate_control_bar_resizer_clear(&mut latch),
                "base" => simulate_control_bar_resizer_set_base_resolution(&mut latch, width, height),
                "resize" => simulate_control_bar_resizer_resize(&mut latch, width, height),
                "optimal" => {
                    let _ = simulate_control_bar_resizer_get_optimal_size(&mut latch);
                    true
                }
                _ => simulate_control_bar_resizer_prepare_default(&mut latch),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_control_bar_resizer_ok_wnd_{action}")
        } else {
            "click_control_bar_resizer_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_under_construction(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let name = args
            .get("name")
            .cloned()
            .unwrap_or_else(|| "Strategy Center".to_string());
        let percent = args
            .get("percent")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(66);
        let next = args
            .get("next")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(75);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                UnderConstructionLatch, simulate_under_construction_cancel_command_name,
                simulate_under_construction_complete, simulate_under_construction_populate,
                simulate_under_construction_prepare_cycle,
                simulate_under_construction_update_percent,
            };
            let mut latch = UnderConstructionLatch::default();
            wnd_ok = match action.as_str() {
                "populate" => simulate_under_construction_populate(&mut latch, &name, percent),
                "update" => {
                    let _ = simulate_under_construction_update_percent(&mut latch, percent);
                    true
                }
                "complete" => simulate_under_construction_complete(&mut latch),
                "cancel" => {
                    simulate_under_construction_cancel_command_name(&mut latch)
                        == "Command_CancelConstruction"
                }
                _ => simulate_under_construction_prepare_cycle(&mut latch, &name, percent, next),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_under_construction_ok_wnd_{action}")
        } else {
            "click_under_construction_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_structure_inventory(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let max_g = args
            .get("max")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(10);
        let count = args
            .get("count")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(3);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                StructureInventoryLatch, simulate_structure_inventory_clear,
                simulate_structure_inventory_evacuate_command_name,
                simulate_structure_inventory_exit_command_name,
                simulate_structure_inventory_populate,
                simulate_structure_inventory_prepare_occupied,
                simulate_structure_inventory_stop_command_name,
            };
            let mut latch = StructureInventoryLatch::default();
            wnd_ok = match action.as_str() {
                "populate" => simulate_structure_inventory_populate(&mut latch, max_g, count),
                "clear" => simulate_structure_inventory_clear(&mut latch),
                "exit" => {
                    simulate_structure_inventory_exit_command_name(&mut latch)
                        == "Command_StructureExit"
                }
                "evacuate" => {
                    simulate_structure_inventory_evacuate_command_name(&mut latch)
                        == "Command_Evacuate"
                }
                "stop" => {
                    simulate_structure_inventory_stop_command_name(&mut latch) == "Command_Stop"
                }
                _ => simulate_structure_inventory_prepare_occupied(&mut latch, max_g, count),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_structure_inventory_ok_wnd_{action}")
        } else {
            "click_structure_inventory_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_multi_select(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                MultiSelectLatch, simulate_multi_select_clear,
                simulate_multi_select_prepare_divergent, simulate_multi_select_prepare_same_commands,
            };
            let mut latch = MultiSelectLatch::default();
            wnd_ok = match action.as_str() {
                "clear" => simulate_multi_select_clear(&mut latch),
                "divergent" => simulate_multi_select_prepare_divergent(&mut latch),
                _ => simulate_multi_select_prepare_same_commands(&mut latch),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_multi_select_ok_wnd_{action}")
        } else {
            "click_multi_select_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_credits_roll(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let text = args
            .get("text")
            .cloned()
            .unwrap_or_else(|| "COMMAND & CONQUER".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            let credits_owner = self.game_client.window_manager_owner();
            use game_client::credits::{
                drive_os_wnd_credits_roll_finished_like_cpp,
                drive_os_wnd_credits_roll_prepare_like_cpp,
                drive_os_wnd_credits_roll_update_like_cpp, simulate_credits_add_blank,
                simulate_credits_add_text, simulate_credits_init,
                simulate_credits_is_finished_probe, simulate_credits_prepare_short_roll,
                simulate_credits_reset, simulate_credits_update,
            };
            wnd_ok = match action.as_str() {
                "init" => simulate_credits_init(&credits_owner),
                "reset" => simulate_credits_reset(&credits_owner),
                "add" => simulate_credits_add_text(&credits_owner, &text),
                "blank" => simulate_credits_add_blank(&credits_owner),
                "update" => {
                    self.with_receiving_menu_effects(|effects| {
                        drive_os_wnd_credits_roll_update_like_cpp(effects)
                    })? || simulate_credits_update(&credits_owner)
                }
                "finished" => {
                    self.with_receiving_menu_effects(|effects| {
                        drive_os_wnd_credits_roll_finished_like_cpp(effects)
                    })? || simulate_credits_is_finished_probe(&credits_owner)
                }
                _ => {
                    self.with_receiving_menu_effects(|effects| {
                        drive_os_wnd_credits_roll_prepare_like_cpp(effects)
                    })? || simulate_credits_prepare_short_roll(&credits_owner)
                }
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_credits_roll_ok_wnd_{action}")
        } else {
            "click_credits_roll_miss".into()
        };

        Ok(())
    }

    pub(super) fn runtime_host_cmd_click_challenge_generals(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let name = args
            .get("name")
            .cloned()
            .unwrap_or_else(|| "General Alexander".to_string());
        let difficulty = args
            .get("difficulty")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(2);
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::{
                simulate_challenge_generals_init, simulate_challenge_generals_prepare_default,
                simulate_challenge_generals_set_bio_name,
                simulate_challenge_generals_set_difficulty,
                simulate_challenge_generals_set_starts_enabled,
                simulate_challenge_generals_set_template_num,
            };
            let mut catalog = self.game_client.challenge_generals().clone();
            let campaign = self.game_client.campaign_manager_mut();
            wnd_ok = match action.as_str() {
                "init" => simulate_challenge_generals_init(&mut catalog),
                "starts" => simulate_challenge_generals_set_starts_enabled(&mut catalog, 0, true),
                "bio" => simulate_challenge_generals_set_bio_name(&mut catalog, 0, &name),
                "difficulty" => simulate_challenge_generals_set_difficulty(campaign, difficulty),
                "template" => simulate_challenge_generals_set_template_num(campaign, 0),
                _ => simulate_challenge_generals_prepare_default(&mut catalog, campaign),
            };
            self.game_client.admit_challenge_generals(catalog);
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_challenge_generals_ok_wnd_{action}")
        } else {
            "click_challenge_generals_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_window_video(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::{
                simulate_window_video_init, simulate_window_video_pause_all,
                simulate_window_video_prepare_control_cycle, simulate_window_video_reset,
                simulate_window_video_resume_all, simulate_window_video_stop_all,
                simulate_window_video_update,
            };
            wnd_ok = match action.as_str() {
                "init" => simulate_window_video_init(self.game_client.window_video_manager_mut()),
                "reset" => simulate_window_video_reset(self.game_client.window_video_manager_mut()),
                "pause" => {
                    simulate_window_video_pause_all(self.game_client.window_video_manager_mut())
                }
                "resume" => {
                    simulate_window_video_resume_all(self.game_client.window_video_manager_mut())
                }
                "stop" => {
                    simulate_window_video_stop_all(self.game_client.window_video_manager_mut())
                }
                "update" => {
                    simulate_window_video_update(self.game_client.window_video_manager_mut())
                }
                _ => simulate_window_video_prepare_control_cycle(
                    self.game_client.window_video_manager_mut(),
                ),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_window_video_ok_wnd_{action}")
        } else {
            "click_window_video_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_main_menu_layout(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let wnd_ok = match action.as_str() {
            "create" => crate::ui::simulate_main_menu_layout_create(),
            "clear" => crate::ui::simulate_main_menu_layout_clear(),
            "hit" => crate::ui::simulate_main_menu_layout_hit_test_single_player(),
            _ => crate::ui::simulate_main_menu_layout_prepare_default(),
        };
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_main_menu_layout_ok_wnd_{action}")
        } else {
            "click_main_menu_layout_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_control_bar_scheme(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let name = args
            .get("name")
            .cloned()
            .unwrap_or_else(|| "America8x6".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            // rewiring: drive the LIVE INI ControlBarSchemeManager
            // (Common ini_control_bar_scheme.rs). The fabricated GameClient
            // DefaultControlBarSchemeManager was deleted; these peels now
            // exercise the same manager the in-game control bar reads.
            use game_engine::common::ini::{
                ensure_control_bar_scheme_manager,
                ini_control_bar_scheme::initialize_control_bar_scheme_manager,
            };
            let manager = ensure_control_bar_scheme_manager();
            wnd_ok = match action.as_str() {
                // C++ ControlBarSchemeManager scheme select by retail name.
                "load" => manager.write().set_active_scheme(name.clone()).is_ok(),
                "get" => manager.read().get_active_scheme().is_some(),
                // Reload the authored ControlBarScheme.ini set, no active scheme.
                "clear" => {
                    initialize_control_bar_scheme_manager();
                    manager.read().get_active_scheme().is_none()
                }
                // C++ setControlBarSchemeByPlayer for the default America side.
                _ => manager
                    .write()
                    .set_active_scheme_for_side("America")
                    .is_ok(),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_control_bar_scheme_ok_wnd_{action}")
        } else {
            "click_control_bar_scheme_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_control_bar_print_positions(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let mut wnd_ok = false;
        #[cfg(feature = "game_client")]
        {
            use game_client::gui::control_bar::{
                simulate_control_bar_print_positions_format_line,
                simulate_control_bar_print_positions_parent_name,
                simulate_control_bar_print_positions_prepare_sample,
                simulate_control_bar_print_positions_script_names,
            };
            let owner = self.game_client.window_manager_owner();
            wnd_ok = match action.as_str() {
                "parent" => simulate_control_bar_print_positions_parent_name(&owner),
                "script" => simulate_control_bar_print_positions_script_names(&owner),
                "format" => {
                    let block = simulate_control_bar_print_positions_format_line(
                        &owner,
                        "ControlBar.wnd:ControlBarParent",
                        0,
                        450,
                        800,
                        150,
                    );
                    block.contains("END")
                }
                _ => simulate_control_bar_print_positions_prepare_sample(&owner),
            };
        }
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_control_bar_print_positions_ok_wnd_{action}")
        } else {
            "click_control_bar_print_positions_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_main_menu_wnd(&mut self, args: &HashMap<String, String>) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "prepare".to_string());
        let wnd_ok = match action.as_str() {
            "resolve" => {
                crate::gameplay_layout::resolve_main_menu_wnd_path().is_some()
                    || crate::gameplay_layout::main_menu_wnd_report().assets_unavailable
            }
            "validate" => {
                let h = crate::gameplay_layout::main_menu_wnd_report();
                h.shell_layout_ok()
            }
            "load" => crate::gameplay_layout::simulate_main_menu_wnd_prepare_load_report(),
            "materialise" => false,
            _ => crate::gameplay_layout::simulate_main_menu_wnd_prepare_report(),
        };
        self.runtime_host_last_gameplay_cmd = if wnd_ok {
            format!("click_main_menu_wnd_ok_wnd_{action}")
        } else {
            "click_main_menu_wnd_miss".into()
        };
    }

    pub(super) fn runtime_host_cmd_click_shell_skirmish_nav(
        &mut self,
        args: &HashMap<String, String>,
    ) {
        let action = args
            .get("action")
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "push".to_string());
        let ok = match action.as_str() {
            "windows" => {
                #[cfg(feature = "game_client")]
                {
                    self.game_client
                        .window_manager_owner()
                        .with_manager_ref(|wm| wm.window_count() > 0)
                }
                #[cfg(not(feature = "game_client"))]
                {
                    true
                }
            }
            "push" | "prepare" | "skirmish" => false,
            _ => self.host_unknown_action_fail_closed(false),
        };
        self.runtime_host_last_gameplay_cmd = if ok {
            format!("click_shell_skirmish_nav_ok_wnd_{action}")
        } else {
            format!("click_shell_skirmish_nav_miss_{action}")
        };
    }
}
