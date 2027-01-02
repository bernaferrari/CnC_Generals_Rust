#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::cnc_game_engine::gpui_menu_host::native_shell::ShellAction;

impl CnCGameEngine {


    /// C++ `GameState::findNextSaveFilename` LOWEST_NUMBER `%08d.sav`.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn next_popup_save_slot(&self) -> String {
        for index in 0..=99_999_999 {
            let slot = format!("{index:08}");
            if !self.saves.save_file_manager.save_exists(&slot) {
                return slot;
            }
        }
        "00000000".to_string()
    }



    /// A load confirmed in the pause menu. A rejected archive keeps the
    /// current match and its pause.
    pub(in crate::cnc_game_engine) fn finish_popup_restore(
        &mut self,
        slot: &str,
        result: Result<(), String>,
    ) {
        self.finish_native_popup_gallery(result.is_ok());
        match result {
            Ok(()) => {
                // The next quit-menu tick releases the pause.
                self.control.game_client.with_ui_effects(
                    None,
                    game_client::gui::callbacks::quit_menu::hide_quit_menu,
                );
                if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
                    self.request_state_change(GameState::InGame);
                }
                self.host.last_gameplay_cmd = format!("load_ok:{slot}");
                let windowed = !self.host.headless;
                self.host.interactive_playability.note_popup_load_confirmation_succeeded(windowed);
            }
            Err(err) => {
                warn!("Load of '{slot}' failed: {err}");
                self.host.last_gameplay_cmd = format!("load_fail:{slot}:{err}");
            }
        }
    }




    pub(super) fn runtime_host_cmd_save_game(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "save_fail_not_ingame".into();
        } else {
            let slot = args
                .get("slot")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "quicksave".to_string());
            let display = args
                .get("name")
                .cloned()
                .unwrap_or_else(|| format!("HostSave-{slot}"));
            self.host.last_gameplay_cmd = match self.save_game_from_ui(&slot, &display) {
                Ok(()) => format!("save_ok:{slot}"),
                Err(err) => format!("save_fail:{slot}:{err}"),
            };
        }
    }

    pub(super) fn runtime_host_cmd_quickload(&mut self, _args: &HashMap<String, String>) {
        if !self.saves.save_file_manager.save_exists("quicksave") {
            self.host.last_gameplay_cmd = "load_fail_no_quicksave".into();
        } else {
            self.set_runtime_host_ui_screen_override(None);
            // Host residual: report real load Result (do not claim ok on deserialize fail).
            match self.load_game_from_ui("quicksave") {
                Ok(()) => {
                    if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
                        self.request_state_change(GameState::InGame);
                    }
                    log::debug!(target: "match_handoff", "handoff restored={}", self.game_logic.timing.frame);
                    self.host.last_gameplay_cmd = "load_ok:quicksave".into();
                }
                Err(err) => {
                    warn!("quickload failed: {err}");
                    self.host.last_gameplay_cmd = format!("load_fail:quicksave:{err}");
                }
            }
        }
    }





    pub(super) fn runtime_host_cmd_load_game(&mut self, args: &HashMap<String, String>) {
        let slot = args.get("slot").map(|slot| slot.trim()).unwrap_or_default();
        if !slot.is_empty() {
            self.set_runtime_host_ui_screen_override(None);
            match self.load_game_from_ui(slot) {
                Ok(()) => {
                    self.host.last_gameplay_cmd = format!("load_ok:{slot}");
                    if matches!(self.control.ui_manager.current_screen(), Some(Screen::GameHUD)) {
                        self.request_state_change(GameState::InGame);
                    }
                }
                Err(err) => {
                    warn!("load_game failed for '{slot}': {err}");
                    self.host.last_gameplay_cmd = format!("load_fail:{slot}:{err}");
                }
            }
        }
    }

    pub(super) fn runtime_host_cmd_replay(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let slot = args
            .get("slot")
            .cloned()
            .unwrap_or_else(|| "latest".to_string());
        log::debug!("Runtime host opens the replay library (slot '{slot}')");
        self.enter_shell_page("Replay", ShellAction::Replay)
    }

    pub(super) fn runtime_host_cmd_enqueue_production(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "train_fail_not_ingame".into();
        } else {
            self.host.last_gameplay_cmd = "train_begin".into();
            let allow_default_template = default_template(args);
            let requested = match args.get("template").cloned() {
                Some(t) if !t.trim().is_empty() => t,
                _ if allow_default_template => "AmericaInfantryRanger".to_string(),
                _ => {
                    self.host.last_gameplay_cmd = "train_fail_no_template".into();
                    return;
                }
            };
            // Prefer presentation local team (no live player roster).
            // Team via presentation-first local_team_for_ui.
            let team = self.local_team_for_ui();
            let exact_producer = if let Some(id) = args.get("construction_id") {
                let Some(id) = id.parse::<u32>().ok().filter(|id| {
                    self.runtime_host_construction_status().is_some_and(|status| status.is_ready_for(*id))
                }) else {
                    self.host.last_gameplay_cmd = "train_fail_no_ready_barracks".into();
                    return;
                };
                Some(crate::game_logic::ObjectId(id))
            } else {
                None
            };
            let allow_force_complete = opted_in(
                args,
                &["force_complete"],
                "GENERALS_RUNTIME_HOST_TRAIN_FORCE_COMPLETE",
            );
            let mut force_completed: Vec<crate::game_logic::ObjectId> = Vec::new();
            if allow_force_complete && exact_producer.is_none() {
                let mut unfinished: Vec<crate::game_logic::ObjectId> = if let Some(frame) =
                    self.last_presentation_frame.as_ref()
                {
                    frame
                                .objects
                                .iter()
                                .filter(|o| {
                                    o.team == team
                                        && !o.destroyed
                                        && o.construction.under_construction
                                        && (o.production.building_type
                                            == Some(
                                                crate::presentation_frame::PresentationBuildingType::Barracks,
                                            )
                                            || o.template_name
                                                .to_ascii_lowercase()
                                                .contains("barracks")
                                            || o.production.can_produce
                                            || o.production.building_type.is_some()
                                            || crate::presentation_frame::PresentationFrame::object_has_kind(
                                                o,
                                                crate::game_logic::KindOf::FSBarracks,
                                            ))
                                })
                                .map(|o| o.id)
                                .collect()
                } else {
                    // Presentation required (no live get_objects dual-read).
                    Vec::new()
                };
                unfinished.sort_by_key(|id| id.0);
                for id in unfinished.into_iter().take(2) {
                    // Authority mutation via GameLogic API (no engine get_object_mut).
                    if self.host_force_complete_construction(id) {
                        force_completed.push(id);
                    }
                }
            }
            let allow_auto_target = auto_target(args);
            // Prefer force-completed + presentation constructed producers.
            // Live full dual-scan is boot residual or fail-open when presentation
            // still marks force-completed barracks under_construction.
            let producer = if exact_producer.is_some() {
                exact_producer
            } else {
                let mut barracks: Vec<crate::game_logic::ObjectId> = Vec::new();
                let mut any: Vec<crate::game_logic::ObjectId> = Vec::new();
                let push = |is_barracks: bool,
                            id: crate::game_logic::ObjectId,
                            barracks: &mut Vec<crate::game_logic::ObjectId>,
                            any: &mut Vec<crate::game_logic::ObjectId>| {
                    if is_barracks {
                        if !barracks.contains(&id) {
                            barracks.push(id);
                        }
                    } else if !any.contains(&id) {
                        any.push(id);
                    }
                };
                // Force-completed IDs classified from presentation freeze only
                // (no live GameLogic dual-read residual).
                for id in force_completed.iter().copied() {
                    let classified = if let Some(frame) = self.last_presentation_frame.as_ref() {
                        frame.objects.iter().find_map(|o| {
                                    if o.id != id || o.destroyed || o.team != team {
                                        return None;
                                    }
                                    if o.construction.under_construction {
                                        return None;
                                    }
                                    let is_barracks = o.production.building_type
                                        == Some(
                                            crate::presentation_frame::PresentationBuildingType::Barracks,
                                        )
                                        || o.template_name
                                            .to_ascii_lowercase()
                                            .contains("barracks")
                                        || crate::presentation_frame::PresentationFrame::object_has_kind(
                                            o,
                                            crate::game_logic::KindOf::FSBarracks,
                                        );
                                    let is_producer = o.production.can_produce
                                        || is_barracks
                                        || matches!(
                                            o.production.building_type,
                                            Some(
                                                crate::presentation_frame::PresentationBuildingType::WarFactory
                                                    | crate::presentation_frame::PresentationBuildingType::Airfield
                                                    | crate::presentation_frame::PresentationBuildingType::Barracks
                                            )
                                        )
                                        || crate::presentation_frame::PresentationFrame::object_has_kind(
                                            o,
                                            crate::game_logic::KindOf::FSWarFactory,
                                        )
                                        || crate::presentation_frame::PresentationFrame::object_has_kind(
                                            o,
                                            crate::game_logic::KindOf::FSAirfield,
                                        );
                                    if !is_producer {
                                        return None;
                                    }
                                    Some((is_barracks, id))
                                })
                    } else {
                        None
                    };
                    if let Some((is_b, id)) = classified {
                        push(is_b, id, &mut barracks, &mut any);
                    }
                }
                if let Some(frame) = self.last_presentation_frame.as_ref() {
                    for o in &frame.objects {
                        if o.team != team || o.destroyed {
                            continue;
                        }
                        if o.construction.under_construction && !force_completed.contains(&o.id) {
                            continue;
                        }
                        let is_barracks = o.production.building_type
                            == Some(crate::presentation_frame::PresentationBuildingType::Barracks)
                            || o.template_name.to_ascii_lowercase().contains("barracks")
                            || crate::presentation_frame::PresentationFrame::object_has_kind(
                                o,
                                crate::game_logic::KindOf::FSBarracks,
                            );
                        let is_producer = o.production.can_produce
                                    || is_barracks
                                    || matches!(
                                        o.production.building_type,
                                        Some(
                                            crate::presentation_frame::PresentationBuildingType::WarFactory
                                                | crate::presentation_frame::PresentationBuildingType::Airfield
                                                | crate::presentation_frame::PresentationBuildingType::Barracks
                                        )
                                    )
                                    || crate::presentation_frame::PresentationFrame::object_has_kind(
                                        o,
                                        crate::game_logic::KindOf::FSWarFactory,
                                    )
                                    || crate::presentation_frame::PresentationFrame::object_has_kind(
                                        o,
                                        crate::game_logic::KindOf::FSAirfield,
                                    );
                        if !is_producer {
                            continue;
                        }
                        push(is_barracks, o.id, &mut barracks, &mut any);
                    }
                } else {
                    // Presentation required (no live get_objects dual-read).
                }
                // When auto_target + force_complete are opt-in and the
                // presentation freeze still lacks the just-built barracks (construct
                // → train same control drain), fall back to host-stamped producer
                // residuals (refreshed if cold). Default path stays presentation-only.
                if allow_auto_target && barracks.is_empty() && any.is_empty() {
                    // Ensure residuals are warm (single stamp dual-read if needed).
                    self.ensure_train_producer();
                    // Force-complete unfinished local producers from residual.
                    if allow_force_complete {
                        let unfinished = self
                            .local.local_unfinished_producer_ids
                            .clone()
                            .unwrap_or_default();
                        for id in unfinished.into_iter().take(4) {
                            if self.host_force_complete_construction(id) {
                                force_completed.push(id);
                            }
                        }
                        if !force_completed.is_empty() {
                            self.host_refresh_local_train_producer();
                        }
                    }
                    for id in self
                        .local.local_barracks_ids
                        .clone()
                        .unwrap_or_default()
                    {
                        if !barracks.contains(&id) {
                            barracks.push(id);
                        }
                    }
                    for id in self
                        .local.local_producer_ids
                        .clone()
                        .unwrap_or_default()
                    {
                        if !any.contains(&id) {
                            any.push(id);
                        }
                    }
                    // If still no local barracks, spawn + complete one at a
                    // team sample position so auto_target train can enqueue honestly.
                    if barracks.is_empty() && allow_force_complete {
                        let spawn_at = self
                            .last_presentation_frame
                            .as_ref()
                            .and_then(|f| {
                                f.objects.iter().find_map(|o| {
                                    (o.team == team && !o.destroyed).then_some(o.position)
                                })
                            })
                            .or_else(|| {
                                self.match_view.local_team_sample_pos
                                    .map(|p| glam::Vec3::new(p[0], p[1], p[2]))
                            })
                            .unwrap_or(glam::Vec3::new(500.0, 0.0, 500.0))
                            + glam::Vec3::new(120.0, 0.0, 40.0);
                        for bname in ["AmericaBarracks", "USA_Barracks", "AmericaBarracks"] {
                            if let Some(id) = self.host_create_object(bname, team, spawn_at) {
                                let _ = self.host_force_complete_construction(id);
                                let _ = self.host_ensure_barracks_building_data(id);
                                barracks.push(id);
                                self.host_refresh_local_train_producer();
                                break;
                            }
                        }
                    }
                }

                barracks.sort_by_key(|id| id.0);
                any.sort_by_key(|id| id.0);
                // Infantry (Ranger) must train at a completed barracks — never the
                // Command Center fallback that produced train_fail_enqueue:prod=CC.
                let infantry_unit = {
                    let n = requested.to_ascii_lowercase();
                    n.contains("ranger") || n.contains("infantry")
                };
                let pick = if infantry_unit {
                    barracks.into_iter().next()
                } else {
                    barracks
                        .into_iter()
                        .next()
                        .or_else(|| any.into_iter().next())
                };
                if let Some(id) = pick {
                    let allow_ensure_barracks = allow_force_complete || opted_in(
                        args,
                        &["ensure_barracks"],
                        "GENERALS_RUNTIME_HOST_ENSURE_BARRACKS",
                    );
                    if allow_ensure_barracks {
                        // Authority mutation via GameLogic API (no engine get_object_mut).
                        let stamped = self.host_ensure_barracks_building_data(id);
                        // auto_target residual force-stamps when name/kind
                        // gate misses host-spawned producers.
                        if !stamped && allow_auto_target {
                            let _ = self.host_force_ensure_barracks_building_data(id);
                        }
                    } else if allow_auto_target && allow_force_complete {
                        let _ = self.host_force_ensure_barracks_building_data(id);
                    }
                }
                if allow_auto_target && !infantry_unit {
                    pick.or_else(|| {
                        self.last_presentation_frame
                            .as_ref()
                            .and_then(|f| f.first_constructed_producer_id(team))
                    })
                } else if infantry_unit && pick.is_none() && allow_auto_target {
                    // Presentation freeze can omit a just-built barracks.
                    // Prefer GameWorld construction when mapped — HashMap UC/percent
                    // can lag writeback mid-frame.
                    let candidates: Vec<_> = self
                        .game_logic
                        .host_objects()
                        .registered_values()
                        .filter(|o| o.team == team && o.is_alive() && !o.status.destroyed)
                        .filter(|o| {
                            o.identity.template_name.to_ascii_lowercase().contains("barracks")
                                || o.is_kind_of(crate::game_logic::KindOf::FSBarracks)
                        })
                        .map(|o| (o.id, o.work.construction.percent, o.status.under_construction))
                        .collect();
                    candidates.into_iter().find_map(|(id, hpct, huc)| {
                        let (pct, uc) = self
                            .game_logic
                            .host_authoritative_construction(id)
                            .unwrap_or((hpct, huc));
                        // Finished (or stuck at 100% with UC still set) is trainable.
                        if !uc || pct + 1e-6 >= 1.0 {
                            Some(id)
                        } else {
                            None
                        }
                    })
                } else {
                    pick
                }
            };
            let allow_alias_fallback = alias_fallback(args);
            let allow_golden_template = opted_in(
                args,
                &["golden_template", "ensure_golden_ranger"],
                "GENERALS_RUNTIME_HOST_ENSURE_GOLDEN_RANGER",
            );
            let mut unit_candidates = vec![requested.as_str()];
            if allow_alias_fallback {
                unit_candidates.extend(["AmericaInfantryRanger", "USA_Ranger", "USARanger"]);
            }
            if allow_golden_template {
                unit_candidates.push("GoldenRanger");
            }
            // Template residual prefers presentation freeze names.
            let template = unit_candidates
                .iter()
                .find(|n| self.presentation_or_boot_has_template(n))
                .map(|s| (*s).to_string())
                .unwrap_or(requested);
            if let Some(pid) = producer {
                // Canonical construction completes in the host's construction phase.
                // Training cannot flush a shadow readiness receipt or finish a scaffold.
                let host_ready = self
                    .game_logic
                    .host_object(pid)
                    .is_some_and(|o| o.is_constructed() && o.work.building_data.is_some());
                if !host_ready {
                    self.host.last_gameplay_cmd = "train_fail_no_ready_barracks".into();
                    return;
                }
                // Only insert GoldenRanger host template when opted in.
                if allow_golden_template {
                    self.host_ensure_golden_ranger_template();
                }
                if let Some(floor) = supply_floor(args) {
                    self.host_ensure_player_min_supplies(floor);
                }
                // Alias + GoldenRanger enqueue fallbacks are opt-in only.
                let mut try_names = vec![template.clone()];
                if allow_alias_fallback {
                    for n in ["AmericaInfantryRanger", "USA_Ranger", "USARanger"] {
                        if !try_names.iter().any(|s| s == n) {
                            try_names.push(n.to_string());
                        }
                    }
                }
                if allow_golden_template {
                    try_names.push("GoldenRanger".into());
                }
                // Freeze/residual name lists can contain AmericaInfantryRanger
                // while GameLogic.templates only has the INI-loaded key
                // (case / USA_ alias). Resolve to a real host template.
                if let Some(resolved) = self.host_resolve_unit_template(&template)
                    && !try_names.iter().any(|s| s == &resolved)
                {
                    try_names.insert(0, resolved);
                }
                let mut ok_name = None;
                let mut last_fail = template.clone();
                for name in &try_names {
                    if !self.presentation_or_live_has_template(name)
                        && !self.game_logic.definitions.templates.contains_key(name)
                    {
                        continue;
                    }
                    if self.host_enqueue_production(pid, name.clone()) {
                        ok_name = Some(name.clone());
                        break;
                    }
                    last_fail = name.clone();
                }
                if let Some(name) = ok_name {
                    self.host.last_gameplay_cmd = format!("train_ok:{}:{}", pid.0, name);
                } else {
                    let can = self.game_logic.can_make_unit(pid, &last_fail);
                    self.host.last_gameplay_cmd = format!(
                        "train_fail_enqueue:{}:prod={}:can={}",
                        last_fail, pid.0, can
                    );
                }
            } else if template.to_ascii_lowercase().contains("ranger")
                || template.to_ascii_lowercase().contains("infantry")
            {
                self.host.last_gameplay_cmd = "train_fail_no_ready_barracks".into();
            } else {
                self.host.last_gameplay_cmd = "train_fail_no_producer".into();
            }
        }
    }

    /// Map a freeze/residual unit name onto a key that exists in
    /// `GameLogic.templates` (enqueue reads that map, not the freeze list).
    fn host_resolve_unit_template(&self, requested: &str) -> Option<String> {
        if self.game_logic.definitions.templates.contains_key(requested) {
            return Some(requested.to_string());
        }
        if let Some(k) = self
            .game_logic
            .definitions.templates
            .keys()
            .find(|k| k.eq_ignore_ascii_case(requested))
        {
            return Some(k.clone());
        }
        let want = requested.to_ascii_lowercase();
        if !(want.contains("ranger") || want.contains("infantry")) {
            return None;
        }
        self.game_logic
            .definitions.templates
            .keys()
            .find(|k| {
                let n = k.to_ascii_lowercase();
                n.contains("ranger")
            })
            .cloned()
            .or_else(|| {
                self.game_logic
                    .definitions.templates
                    .keys()
                    .find(|k| {
                        let n = k.to_ascii_lowercase();
                        n.contains("infantry") && (n.contains("america") || n.contains("usa"))
                    })
                    .cloned()
            })
    }

    pub(super) fn runtime_host_cmd_select_local_unit(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "select_fail_not_ingame".into();
        } else {
            // Keep the same faction-first ordering as the local_mobile_units report.
            let pick = self.last_presentation_frame.as_ref().and_then(|frame| {
                frame.first_mobile_friendly_id(frame.local_team())
                    .or_else(|| frame.first_selectable_local_mobile())
            });
            if let Some(id) = pick {
                self.host_set_selection(self.current_player_id, vec![id]);
                self.host.last_gameplay_cmd = format!("select_ok:{}", id.0);
            } else {
                self.host.last_gameplay_cmd = "select_fail_no_mobile".into();
            }
        }
    }

    pub(super) fn runtime_host_cmd_move(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "move_fail_not_ingame".into();
        } else {
            let x: f32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let y: f32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f32 = args.get("z").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            // Selection count via presentation-first ui_selected_ids.
            let selected = self.ui_selected_ids(self.current_player_id).len();
            if selected == 0 {
                self.host.last_gameplay_cmd = "move_fail_no_selection".into();
            } else {
                // Push presentation-first selection into host before move.
                let ids = self.ui_selected_ids(self.current_player_id);
                let destination = glam::Vec3::new(x, y, z);
                if self.modern_camera_enabled() && ids.len() > 1 {
                    // Exercise the same formation allocation and attack cancellation
                    // as a player click. Direct moves target one cell for every actor.
                    self.host_set_selection(self.current_player_id, ids.clone());
                    self.host_admit_user_command(crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::MoveTo {
                            destination,
                            waypoints: Vec::new(),
                        },
                        player_id: self.current_player_id,
                        command_id: 0,
                        timestamp: game_engine::common::clock::wall_time(),
                        selected_units: ids,
                        modifier_keys: Default::default(),
                    });
                } else {
                    self.host_set_selection(self.current_player_id, ids);
                    self.host_command_move(self.current_player_id, destination);
                    self.mark_move_destination(destination);
                }
                self.host.last_gameplay_cmd =
                    format!("move_ok:n={selected}:x={x:.1}:y={y:.1}:z={z:.1}");
            }
        }
    }

    pub(super) fn runtime_host_cmd_attack_nearest_enemy(
        &mut self,
        _args: &HashMap<String, String>,
    ) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "attack_fail_not_ingame".into();
        } else {
            self.host.last_gameplay_cmd = "attack_begin".into();
            // Team via presentation-first local_team_for_ui.
            let team = Some(self.local_team_for_ui());
            // Prefer combat-capable mobiles (select_all often arms structures/dozers).
            if let Some(team) = team {
                let mut attackers: Vec<_> = self
                    .selection.selected_objects
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.last_presentation_frame.as_ref().is_some_and(|frame| {
                            frame.objects.iter().any(|o| {
                                o.id == *id && o.team == team && !o.destroyed && o.weapon.present
                            })
                        })
                    })
                    .collect();
                if attackers.is_empty() {
                    attackers = if let Some(frame) = self.last_presentation_frame.as_ref() {
                        let mut ids = frame.alive_selectable_friendly_combat_ids(team);
                        ids.truncate(8);
                        ids
                    } else {
                        // Presentation required (no live get_objects dual-read).
                        Vec::new()
                    };
                }
                if !attackers.is_empty() {
                    self.host_set_selection(self.current_player_id, attackers.clone());
                }
            }
            // Selection count via presentation-first ui_selected_ids.
            let selected = self.ui_selected_ids(self.current_player_id).len();
            if selected == 0 {
                self.host.last_gameplay_cmd = "attack_fail_no_selection".into();
            } else if let Some(team) = team {
                // Prefer FOW-clear attackable enemy (parity
                // is_enemy_attackable), then force-attack residual fallback.
                let enemy = if let Some(frame) = self.last_presentation_frame.as_ref() {
                    frame.first_enemy_attack_command_id(team)
                } else {
                    // Presentation required (no live get_objects dual-read).
                    None
                };
                if let Some(tid) = enemy {
                    self.host_command_attack(self.current_player_id, tid);
                    self.host.last_gameplay_cmd = format!("attack_ok:{}", tid.0);
                } else {
                    self.host.last_gameplay_cmd = "attack_fail_no_enemy".into();
                }
            } else {
                self.host.last_gameplay_cmd = "attack_fail_no_player".into();
            }
        }
    }

    pub(super) fn runtime_host_cmd_report_ai_activity(
        &mut self,
        _args: &HashMap<String, String>,
    ) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "ai_activity_fail_not_ingame".into();
            return;
        }
        let local_player = self.current_player_id;
        let (activity, structures, units_or_queue, ai_players) =
            self.with_native_camera_input_effects(|logic, _effects, _| {
                use crate::game_logic::KindOf;
                let activity = logic.host_ai_activity_count();
                let structures = logic
                    .host_objects()
                    .registered_values()
                    .filter(|o| {
                        o.owner_player_id != Some(local_player)
                            && o.is_kind_of(KindOf::Structure)
                    })
                    .count();
                let units_or_queue = logic
                    .host_objects()
                    .registered_values()
                    .filter(|o| {
                        o.owner_player_id != Some(local_player)
                            && (o.is_kind_of(KindOf::Infantry)
                                || o.is_kind_of(KindOf::Vehicle)
                                || o
                                    .work.building_data
                                    .as_ref()
                                    .map(|b| !b.production_queue.is_empty())
                                    .unwrap_or(false))
                    })
                    .count();
                let ai_players = logic.host_ai_player_count();
                (activity, structures, units_or_queue, ai_players)
            });
        self.host.last_gameplay_cmd = format!(
            "ai_activity_ok:act={activity}:struct={structures}:units={units_or_queue}:ai={ai_players}"
        );
    }

    /// Compact retail-world residual for the P0 save/load gate.
    /// Samples map leaf, frame, player-0 supplies, unit count, and one owned
    /// unit (id/pos/hp/owner) so a post-load snap can prove restore fidelity.
    pub(super) fn runtime_host_cmd_report_world_snapshot(
        &mut self,
        _args: &HashMap<String, String>,
    ) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "world_snap_fail_not_ingame".into();
            return;
        }
        let local_player = self.current_player_id;
        let snap = self.with_native_camera_input_effects(|logic, _effects, _| {
            let map_raw = logic.get_current_map_name().to_string();
            let map_leaf = std::path::Path::new(&map_raw)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(map_raw.as_str())
                .to_string();
            let frame = logic.get_current_frame();
            let p0 = logic
                .get_player(0)
                .map(|p| p.resources.supplies as i64)
                .unwrap_or(-1);
            let mut units = 0u32;
            // Prefer the lowest-id alive object owned by the local player so
            // pre/post snaps stay comparable after staged restore.
            let mut sample: Option<(u32, f32, f32, f32, f32, u32)> = None;
            for obj in logic.host_objects().registered_values() {
                let Some(owner) = obj.owner_player_id else {
                    continue;
                };
                if !obj.is_alive() {
                    continue;
                }
                units = units.saturating_add(1);
                if owner != local_player {
                    continue;
                }
                let pos = obj.get_position();
                let cand = (obj.id.0, pos.x, pos.y, pos.z, obj.active_body_ledger.health.current, owner);
                match sample {
                    Some((id, ..)) if cand.0 >= id => {}
                    _ => sample = Some(cand),
                }
            }
            (map_leaf, frame, p0, units, sample)
        });
        let (map_leaf, frame, p0, units, sample) = snap;
        if let Some((id, x, y, z, hp, owner)) = sample {
            self.host.last_gameplay_cmd = format!(
                "world_snap_ok:map={map_leaf}:frame={frame}:p0={p0}:units={units}:id={id}:x={x:.3}:y={y:.3}:z={z:.3}:hp={hp:.3}:owner={owner}"
            );
        } else {
            self.host.last_gameplay_cmd = format!(
                "world_snap_ok:map={map_leaf}:frame={frame}:p0={p0}:units={units}:id=0:x=0:y=0:z=0:hp=0:owner=0"
            );
        }
    }

    pub(super) fn runtime_host_cmd_stop_all(&mut self, _args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "stop_fail_not_ingame".into();
        } else {
            let n = self.selection.selected_objects.len();
            if n > 0 {
                // Stop only selection when present.
                self.host_command_stop(self.current_player_id);
                self.host.last_gameplay_cmd = format!("stop_ok:selected:{n}");
            } else {
                self.stop_all_friendly_units();
                self.host.last_gameplay_cmd = "stop_ok:all".into();
            }
        }
    }

    pub(super) fn runtime_host_cmd_sell(&mut self, args: &HashMap<String, String>) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "sell_fail_not_ingame".into();
        } else {
            // Team via presentation-first local_team_for_ui.
            let team = self.local_team_for_ui();
            // Presentation required for sell identity (no live get_object).
            let mut targets: Vec<crate::game_logic::ObjectId> =
                crate::game_logic::presentation_selected_sellable_structure_ids(
                    self.last_presentation_frame.as_deref(),
                    &self.selection.selected_objects,
                    team,
                );
            // Auto-pick newest sellable structure is opt-in only.
            // Default fail-closed: sell requires a selected structure.
            // Smoke may set auto_target=1 / GENERALS_RUNTIME_HOST_SELL_AUTO_TARGET=1.
            if targets.is_empty() {
                let allow_auto_target = opted_in(
                    args,
                    &["auto_target", "pick_structure"],
                    "GENERALS_RUNTIME_HOST_SELL_AUTO_TARGET",
                );
                if allow_auto_target {
                    targets = if let Some(frame) = self.last_presentation_frame.as_ref() {
                        // Newest id first (mirrors host reverse sort residual).
                        frame
                            .alive_sellable_friendly_structure_ids(team)
                            .into_iter()
                            .rev()
                            .take(1)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    // When freeze has no sellable structure (kind/selectability
                    // residual lag after construct), fall back to host-stamped local
                    // barracks/producer residuals (no live get_objects dual-read).
                    if targets.is_empty() {
                        self.ensure_train_producer();
                        let mut candidates = self
                            .local.local_barracks_ids
                            .clone()
                            .unwrap_or_default();
                        candidates.extend(
                            self.local.local_producer_ids
                                .clone()
                                .unwrap_or_default(),
                        );
                        // Prefer newest residual producer (non-CC path already filtered).
                        candidates.sort_by_key(|id| id.0);
                        if let Some(id) = candidates.into_iter().next_back() {
                            targets.push(id);
                        }
                    }
                }
            }
            if targets.is_empty() {
                self.host.last_gameplay_cmd = "sell_fail_no_structure".into();
            } else {
                // Selection residual via host_set_selection.
                self.host_set_selection(self.current_player_id, targets.clone());
                self.issue_named_command_from_ui("Command_Sell");
                self.host.last_gameplay_cmd = format!("sell_ok:{}", targets[0].0);
            }
        }
    }
}

