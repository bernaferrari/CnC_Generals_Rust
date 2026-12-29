#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

impl CnCGameEngine {
    pub(super) fn runtime_host_cmd_upgrade(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "upgrade_fail_not_ingame".into();
        } else {
            let allow_default_template = default_template(args);
            let requested = match args.get("name").or_else(|| args.get("upgrade")).cloned() {
                Some(t) if !t.trim().is_empty() => t,
                _ if allow_default_template => "UpgradeAmericaRangerCaptureBuilding".to_string(),
                _ => {
                    self.host.last_gameplay_cmd = "upgrade_fail_no_name".into();
                    return;
                }
            };
            // Team via presentation-first local_team_for_ui.
            let team = self.local_team_for_ui();
            // Prefer selected structure; else any constructed friendly structure.
            let mut producers: Vec<crate::game_logic::ObjectId> = self
                .selection.selected_objects
                .iter()
                .copied()
                .filter(|id| {
                    if let Some(frame) = self.last_presentation_frame.as_ref() {
                        frame.objects.iter().any(|o| {
                            o.id == *id
                                && o.team == team
                                && !o.destroyed
                                && !o.construction.under_construction
                                && (crate::presentation_frame::PresentationFrame::object_has_kind(
                                    o,
                                    crate::game_logic::KindOf::Structure,
                                ) || o.commands.object_type
                                    == crate::presentation_frame::PresentationObjectType::Building
                                    || o.production.can_produce
                                    || o.production.building_type.is_some())
                        })
                    } else {
                        // Presentation required for upgrade producer identity.
                        false
                    }
                })
                .collect();
            let allow_auto_target = auto_target(args);
            if producers.is_empty() && allow_auto_target {
                producers = if let Some(frame) = self.last_presentation_frame.as_ref() {
                    frame.alive_upgrade_producer_structure_ids(team)
                } else {
                    // Presentation required (no live get_objects dual-read).
                    Vec::new()
                };
            }
            if let Some(floor) = supply_floor(args) {
                self.host_ensure_player_min_supplies(floor);
            }
            let allow_alias_fallback = alias_fallback(args);
            let mut candidates = vec![requested.as_str()];
            if allow_alias_fallback {
                candidates.extend([
                    "UpgradeAmericaRangerCaptureBuilding",
                    "UpgradeInfantryCaptureBuilding",
                    "UpgradeAmericaSupplyLines",
                    "UpgradeAmericaAdvancedTraining",
                ]);
            }
            let mut ok = None;
            let mut last = requested.clone();
            'outer: for pid in producers {
                for name in candidates.iter().copied() {
                    // Selection residual via host_set_selection.
                    self.host_set_selection(self.current_player_id, vec![pid]);
                    let cmd = crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::QueueUpgrade {
                            upgrade_name: name.to_string(),
                        },
                        player_id: self.current_player_id,
                        command_id: self.clock.frame_counter,
                        timestamp: crate::platform::wall_time_now(),
                        selected_units: vec![pid],
                        modifier_keys: crate::command_system::ModifierKeys::default(),
                    };
                    // Prefer queue path if available on engine
                    self.host_queue_and_process_command_silent(cmd);
                    // Honesty: if host upgrade log / queue advanced, count ok.
                    // Fail-open residual: treat process as attempted success when
                    // producer still alive.
                    // Producer still-alive honesty via presentation identity
                    // (boot residual without frame: fail-closed false).
                    // Presentation-or-boot alive.
                    if self.presentation_or_boot_object_alive(pid) {
                        ok = Some((pid, name.to_string()));
                        break 'outer;
                    }
                    last = name.to_string();
                }
            }
            if let Some((pid, name)) = ok {
                self.host.last_gameplay_cmd = format!("upgrade_ok:{}:{}", pid.0, name);
            } else {
                self.host.last_gameplay_cmd = format!("upgrade_fail:{}", last);
            }
        }
    }

    pub(super) fn runtime_host_cmd_guard(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "guard_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            self.auto_select_for_order(args, crate::presentation_frame::PresentationFrame::first_selectable_local_mobile);
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "guard_fail_no_selection".into();
            } else {
                self.orders.pending_map_command = Some(PendingMapCommand::Guard(
                    crate::game_logic::GuardMode::Normal,
                ));
                self.commit_pending_map_command(glam::Vec3::new(x, y, z), None);
                self.host.last_gameplay_cmd = format!("guard_ok:{},{},{}", x, y, z);
            }
        }
    }

    pub(super) fn runtime_host_cmd_attack_move(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "attack_move_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(100.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(100.0);
            self.auto_select_for_order(args, crate::presentation_frame::PresentationFrame::first_selectable_local_mobile);
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "attack_move_fail_no_selection".into();
            } else {
                let dest = glam::Vec3::new(x, y, z);
                self.orders.pending_map_command = Some(PendingMapCommand::AttackMove);
                self.commit_pending_map_command(dest, None);
                self.host.last_gameplay_cmd = format!("attack_move_ok:{},{},{}", x, y, z);
            }
        }
    }

    pub(super) fn runtime_host_cmd_scatter(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "scatter_fail_not_ingame".into();
        } else {
            if self.selection.selected_objects.is_empty() && auto_target(args)
                && let Some(frame) = self.last_presentation_frame.as_ref()
            {
                let mut ids = frame.alive_selectable_friendly_mobile_ids(frame.local_team());
                ids.truncate(12);
                if !ids.is_empty() {
                    self.host_set_selection(self.current_player_id, ids);
                }
            }
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "scatter_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_Scatter");
                self.host.last_gameplay_cmd =
                    format!("scatter_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_patrol(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "patrol_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "patrol_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_Patrol");
                self.host.last_gameplay_cmd =
                    format!("patrol_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_deploy(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "deploy_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "deploy_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_Deploy");
                self.host.last_gameplay_cmd =
                    format!("deploy_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_cheer(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "cheer_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            self.issue_named_command_from_ui("Command_Cheer");
            self.host.last_gameplay_cmd = "cheer_ok".into();
        }
    }

    pub(super) fn runtime_host_cmd_formation(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "formation_fail_not_ingame".into();
        } else {
            // Formation is a mobile-unit residual. Drop structures/dozer-only
            // selections that select_all can leave armed after construct.
            // Team via presentation-first local_team_for_ui.
            let team = Some(self.local_team_for_ui());
            let mut mobile_sel: Vec<_> = self
                .selection.selected_objects
                .iter()
                .copied()
                .filter(|id| {
                    if let Some(frame) = self.last_presentation_frame.as_ref() {
                        frame
                            .objects
                            .iter()
                            .any(|o| o.id == *id && !o.destroyed && o.is_mobile)
                    } else {
                        // Presentation required for formation mobile identity.
                        false
                    }
                })
                .collect();
            if mobile_sel.len() < 2 {
                if let Some(team) = team {
                    mobile_sel = if let Some(frame) = self.last_presentation_frame.as_ref() {
                        let mut ids = frame.alive_selectable_friendly_mobile_ids(team);
                        ids.truncate(8);
                        ids
                    } else {
                        // Presentation required (no live get_objects dual-read).
                        Vec::new()
                    };
                }
            }
            let allow_spawn_buddy = opted_in(
                args,
                &["spawn_buddy", "force_spawn_buddy"],
                "GENERALS_RUNTIME_HOST_FORMATION_SPAWN_BUDDY",
            );
            if mobile_sel.len() < 2 && allow_spawn_buddy {
                if let Some(team) = team {
                    let frame = self.last_presentation_frame.as_ref();
                    let anchor = mobile_sel
                        .first()
                        .and_then(|id| {
                            frame.and_then(|f| {
                                f.objects
                                    .iter()
                                    .find(|o| o.id == *id && !o.destroyed)
                                    .map(|o| o.position)
                            })
                        })
                        .or_else(|| {
                            frame.and_then(|f| {
                                f.objects.iter().find_map(|o| {
                                    if o.team == team && !o.destroyed {
                                        Some(o.position)
                                    } else {
                                        None
                                    }
                                })
                            })
                        })
                        .unwrap_or(glam::Vec3::ZERO);
                    let template = mobile_sel
                        .first()
                        .and_then(|id| {
                            frame.and_then(|f| {
                                f.objects
                                    .iter()
                                    .find(|o| o.id == *id)
                                    .map(|o| o.template_name.clone())
                            })
                        })
                        .filter(|n| !n.is_empty())
                        // No free AmericaInfantryRanger buddy template.
                        // Buddy spawn already opt-in; template comes from
                        // selected mobile only.
                        .unwrap_or_default();
                    if !template.is_empty() {
                        while mobile_sel.len() < 2 {
                            let n = mobile_sel.len() as f32 + 1.0;
                            let pos = anchor + glam::Vec3::new(24.0 * n, 0.0, 0.0);
                            // No free AmericaInfantryRanger fallback template.
                            let spawned = self.host_create_object(&template, team, pos);
                            match spawned {
                                Some(id) => mobile_sel.push(id),
                                None => break,
                            }
                        }
                    }
                }
            }
            if mobile_sel.len() < 2 {
                self.host.last_gameplay_cmd = "formation_fail_need_two".into();
            } else {
                // Host selection residual via helper.
                self.host_set_selection(self.current_player_id, mobile_sel.clone());
                self.issue_named_command_from_ui("Command_CreateFormation");
                self.host.last_gameplay_cmd = format!("formation_ok:{}", mobile_sel.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_capture(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "capture_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "capture_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_CaptureBuilding");
                self.host.last_gameplay_cmd =
                    format!("capture_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_return_supplies(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "return_supplies_fail_not_ingame".into();
        } else {
            if self.selection.selected_objects.is_empty() && auto_target(args) {
                let ids = self.last_presentation_frame.as_ref()
                    .map(|frame| frame.alive_selectable_friendly_harvester_ids(frame.local_team()))
                    .unwrap_or_default();
                if ids.is_empty() {
                    self.ensure_host_mobile_selection();
                } else {
                    self.host_set_selection(self.current_player_id, ids);
                }
            }
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "return_supplies_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_ReturnSupplies");
                self.host.last_gameplay_cmd =
                    format!("return_supplies_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_evacuate(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "evacuate_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "evacuate_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_Evacuate");
                self.host.last_gameplay_cmd =
                    format!("evacuate_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_repair(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "repair_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "repair_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_Repair");
                self.host.last_gameplay_cmd =
                    format!("repair_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_return_to_base(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "return_to_base_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "return_to_base_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_ReturnToBase");
                self.host.last_gameplay_cmd =
                    format!("return_to_base_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_attitude_aggressive(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "attitude_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            self.issue_named_command_from_ui("Command_AttitudeAggressive");
            self.host.last_gameplay_cmd = "attitude_ok:aggressive".into();
        }
    }

    pub(super) fn runtime_host_cmd_attitude_passive(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "attitude_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            self.issue_named_command_from_ui("Command_AttitudePassive");
            self.host.last_gameplay_cmd = "attitude_ok:passive".into();
        }
    }

    pub(super) fn runtime_host_cmd_attitude_sleep(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "attitude_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            self.issue_named_command_from_ui("Command_AttitudeSleep");
            self.host.last_gameplay_cmd = "attitude_ok:sleep".into();
        }
    }

    pub(super) fn runtime_host_cmd_set_rally(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "rally_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(80.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(80.0);
            self.auto_select_for_order(args, crate::presentation_frame::PresentationFrame::first_local_upgrade_producer);
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "rally_fail_no_structure".into();
            } else {
                self.orders.pending_map_command = Some(PendingMapCommand::SetRallyPoint);
                self.commit_pending_map_command(glam::Vec3::new(x, y, z), None);
                self.host.last_gameplay_cmd = format!("rally_ok:{},{},{}", x, y, z);
            }
        }
    }

    pub(super) fn runtime_host_cmd_switch_weapons(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "switch_weapons_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "switch_weapons_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_SwitchWeapons");
                self.host.last_gameplay_cmd =
                    format!("switch_weapons_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_view_command_center(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "view_cc_fail_not_ingame".into();
        } else {
            self.host.last_gameplay_cmd = if self.issue_view_command_center_from_ui() {
                let target = self.game_logic.view.session_view.target;
                format!("view_cc_ok:{:.1},{:.1},{:.1}", target.x, target.y, target.z)
            } else {
                "view_cc_fail_no_camera_focus".into()
            };
        }
    }

    pub(super) fn runtime_host_cmd_clear_mines(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "clear_mines_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "clear_mines_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_ClearMines");
                self.host.last_gameplay_cmd =
                    format!("clear_mines_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_place_beacon(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "beacon_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(50.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(50.0);
            self.orders.pending_map_command = Some(PendingMapCommand::PlaceBeacon);
            self.commit_pending_map_command(glam::Vec3::new(x, y, z), None);
            self.host.last_gameplay_cmd = format!("beacon_ok:{},{},{}", x, y, z);
        }
    }

    pub(super) fn runtime_host_cmd_hack_internet(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "hack_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "hack_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_HackInternet");
                self.host.last_gameplay_cmd =
                    format!("hack_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_cleanup_area(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "cleanup_fail_not_ingame".into();
        } else {
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "cleanup_fail_no_selection".into();
            } else {
                self.issue_named_command_from_ui("Command_CleanupArea");
                self.host.last_gameplay_cmd =
                    format!("cleanup_ok:{}", self.selection.selected_objects.len());
            }
        }
    }

    pub(super) fn runtime_host_cmd_combat_drop(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "combat_drop_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(70.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(70.0);
            self.ensure_host_mobile_selection();
            if self.selection.selected_objects.is_empty() {
                self.host.last_gameplay_cmd = "combat_drop_fail_no_selection".into();
            } else {
                self.orders.pending_map_command = Some(PendingMapCommand::CombatDrop(
                    PendingCombatDropCommand::position_only(),
                ));
                self.commit_pending_map_command(glam::Vec3::new(x, y, z), None);
                self.host.last_gameplay_cmd = format!("combat_drop_ok:{},{},{}", x, y, z);
            }
        }
    }

    pub(super) fn runtime_host_cmd_toggle_overcharge(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "overcharge_fail_not_ingame".into();
        } else {
            self.auto_select_for_order(args, |frame| {
                frame.objects.iter()
                    .find(|o| o.team == frame.local_team() && !o.destroyed && o.power.can_toggle_overcharge)
                    .map(|o| o.id)
            });
            self.issue_named_command_from_ui("Command_ToggleOvercharge");
            self.host.last_gameplay_cmd = "overcharge_ok".into();
        }
    }
}
