use super::*;

impl CnCGameEngine {
    /// Prefer presentation-frozen game mode when a frame is installed.
    /// Via `host_presentation_or_live_game_mode`.
    pub(in crate::cnc_game_engine) fn presentation_or_live_game_mode(&self) -> GameMode {
        // Thin wrapper — UI/presentation residual via host helper.
        self.host_presentation_or_live_game_mode()
    }

    /// Prefer presentation-frozen game mode when a frame is installed.
    pub(in crate::cnc_game_engine) fn host_presentation_or_live_game_mode(&self) -> GameMode {
        // Host UI/presentation residual helper.
        // Prefer freeze, then host-owned match mode residual, then boot GameLogic.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.match_info.game_mode;
        }
        if let Some(mode) = self.match_view.game_mode {
            return mode;
        }
        // Fail-closed boot default (menu/shell).
        GameMode::Shell
    }

    pub(in crate::cnc_game_engine) fn ensure_train_producer(&mut self) {
        if self.local.local_barracks_ids.is_none() {
            self.host_refresh_local_train_producer();
        }
    }

    pub(in crate::cnc_game_engine) fn host_refresh_local_train_producer(&mut self) {
        let team = self
            .match_view.local_team
            .or_else(|| {
                self.last_presentation_frame
                    .as_ref()
                    .map(|f| f.local_team())
            })
            .unwrap_or(crate::game_logic::Team::USA);
        let mut barracks = Vec::new();
        let mut any = Vec::new();
        let mut unfinished = Vec::new();
        let mut sample = None;

        if let Some(pres) = self.last_presentation_frame.as_ref() {
            for o in &pres.objects {
                if o.team != team || o.destroyed || o.health_current <= 0.0 {
                    continue;
                }
                if sample.is_none() {
                    let p = o.position;
                    sample = Some([p.x, p.y, p.z]);
                }
                let name = o.template_name.to_ascii_lowercase();
                let is_barracks = name.contains("barracks")
                    || o.production.building_type
                        == Some(crate::presentation_frame::PresentationBuildingType::Barracks);
                let is_producer = o.production.can_produce
                    || is_barracks
                    || name.contains("warfactory")
                    || name.contains("airfield")
                    || name.contains("helipad");
                if !is_producer {
                    continue;
                }
                if o.construction.under_construction {
                    unfinished.push(o.id);
                    continue;
                }
                if is_barracks {
                    barracks.push(o.id);
                } else {
                    any.push(o.id);
                }
            }
        } else {
            // Cold residual fail-closed (no get_objects dual-read).
            // InGame stamps via presentation freeze path above.
            let _ = team;
        }
        barracks.sort_by_key(|id| id.0);
        any.sort_by_key(|id| id.0);
        unfinished.sort_by_key(|id| id.0);
        self.local.local_barracks_ids = Some(barracks);
        self.local.local_producer_ids = Some(any);
        self.local.local_unfinished_producer_ids = Some(unfinished);
        self.match_view.local_team_sample_pos = sample;
    }

    pub(in crate::cnc_game_engine) fn host_refresh_match_sim_from_logic(&mut self) {
        // Prefer presentation freeze for sim timing + replay/team when live.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.match_view.visual_speed = Some(pres.timing.visual_speed_multiplier);
            self.match_view.time_frozen = Some(pres.timing.time_frozen_for_simulation);
            self.match_view.total_play_time = Some(pres.match_info.total_play_time_seconds);
            self.match_view.logic_frame = Some(pres.frame.0);
            self.match_view.logic_steps = Some((
                pres.timing.logic_steps_run,
                pres.timing.logic_steps_budget_hit,
                pres.timing.logic_steps_accumulated_seconds,
            ));
            self.match_view.in_replay = Some(pres.match_info.in_replay_game);
            self.match_view.local_player_id = Some(self.current_player_id);
            self.match_view.in_shell = Some(false);
            self.match_view.local_team = Some(pres.local.team);
            // AI difficulty residual from freeze (no get_difficulty dual-read).
            self.match_view.ai_difficulty = Some(pres.match_info.ai_difficulty);
        } else {
            // Cold residual after match-start — keep prior tick stamp or
            // fail-closed zeros until presentation seed / next update snapshot. No live probe.
            self.match_view.visual_speed = self.match_view.visual_speed.or(Some(1.0));
            self.match_view.time_frozen = Some(self.pause.game_paused);
            self.match_view.total_play_time = self.match_view.total_play_time.or(Some(0.0));
            self.match_view.logic_frame = self.match_view.logic_frame.or(Some(0));
            self.match_view.logic_steps = self.match_view.logic_steps.or(Some((0, false, 0.0)));
            self.match_view.in_replay = Some(false);
            self.match_view.local_player_id = Some(self.current_player_id);
            self.match_view.in_shell = Some(false);
            self.match_view.local_team = Some(crate::game_logic::Team::USA);
        }
        // Diplomacy / template / sciences host.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.match_view.diplomacy_players
                .get_or_insert_with(Vec::new)
                .clone_from(&pres.players);
            self.match_view.known_template_names = Some(std::sync::Arc::clone(&pres.hud.known_template_names));
            // Sciences residual from freeze only (no player_unlocked dual-read).
            let sciences = self
                .match_view.unlocked_sciences
                .get_or_insert_with(|| std::collections::HashMap::with_capacity(pres.players.len().max(1)));
            sciences.clear();
            sciences.insert(pres.local.player_id, pres.local.unlocked_sciences.clone());
            for p in &pres.players {
                sciences.entry(p.id).or_insert_with(Vec::new);
            }
        } else {
            // Cold residual fail-closed (boot_player_info already residual-only).
            self.match_view.diplomacy_players = Some(Vec::new());
            self.match_view.known_template_names = Some(Default::default());
            self.match_view.unlocked_sciences = Some(std::collections::HashMap::new());
        }
        // Only auto-target training needs the sorted producer lists. Expire
        // all four together on publication, including when the world changes.
        self.local.local_barracks_ids = None;
        self.local.local_producer_ids = None;
        self.local.local_unfinished_producer_ids = None;
        self.match_view.local_team_sample_pos = None;
        // Skirmish host is never multiplayer (no dual-read).
        self.match_view.in_multiplayer = Some(false);
        // Stamp world bounds (freeze first).
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.match_view.world_bounds = Some(pres.world_env.world_bounds_vec3());
        } else if let Some(b) = self.match_view.world_bounds {
            let _ = b; // keep prior stamp
        } else {
            // Cold residual fail-closed.
            self.match_view.world_bounds = Some((glam::Vec3::ZERO, glam::Vec3::ZERO));
        }
        // Stamp first-opponent residual from diplomacy residual only.
        let local = self
            .match_view.local_player_id
            .unwrap_or(self.current_player_id);
        if let Some(players) = self.match_view.diplomacy_players.as_ref() {
            self.match_view.first_opponent_id =
                Some(players.iter().find(|p| p.id != local).map(|p| p.id));
        } else if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.match_view.first_opponent_id =
                Some(pres.players.iter().find(|p| p.id != local).map(|p| p.id));
        } else {
            // Cold residual fail-closed.
            self.match_view.first_opponent_id = Some(None);
        }
        // Removed Wave 855 clear that wiped camera/mp/bounds/opponent stamps.
        // Stamp match outcome residuals from freeze (or clear when none).
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.match_view.over = Some(pres.match_info.match_over);
            self.match_view.victory_label.clone_from(&pres.match_info.victory_label);
            self.match_view.victory_summary.clone_from(&pres.match_info.victory_summary);
            if pres.match_info.match_over {
                self.match_view.victory_winner = Some(pres.victory_winner_id());
            } else {
                self.match_view.victory_winner = None;
            }
        }
        // An installed freeze owns the match selection residual, including
        // an empty deselect. The engine list is only the boot residual.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            let dst = self.local.selected_ids.get_or_insert_with(Vec::new);
            if !pres.selected.is_empty() {
                dst.clone_from(&pres.selected);
            } else {
                dst.clear();
                dst.extend(
                    pres.objects
                        .iter()
                        .filter(|o| o.selected && !o.destroyed && o.health_current > 0.0)
                        .map(|o| o.id),
                );
            }
        } else if !self.selection.selected_objects.is_empty() {
            self.local.selected_ids
                .get_or_insert_with(Vec::new)
                .clone_from(&self.selection.selected_objects);
        }
        // Purchasable science residual fail-closed (no can_purchase dual-read).
        {
            let mut map = std::collections::HashMap::new();
            if let Some(players) = self.match_view.diplomacy_players.as_ref() {
                for p in players {
                    map.insert(p.id, std::collections::HashSet::new());
                }
            }
            self.local.purchasable_sciences = Some(map);
        }
        // Local science purchase points from freeze only.
        self.local.local_science_purchase_points =
            Some(if let Some(frame) = self.last_presentation_frame.as_ref() {
                frame.local_science_purchase_points()
            } else {
                0
            });
        // Local supplies residual from freeze only.
        self.local.local_supplies =
            Some(if let Some(frame) = self.last_presentation_frame.as_ref() {
                frame.local.supplies as u32
            } else {
                0
            });
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_visual_speed(&self) -> f32 {
        #[cfg(feature = "game_client")]
        if let Some(frame) = self.game_logic.displayed() {
            return frame.visual_speed;
        }
        self.game_logic.visual_speed_multiplier()
    }

    /// Presentation freeze owns time-frozen residual when installed.
    /// Boot residual without freeze uses host GameLogic probe.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_time_frozen(&self) -> bool {
        // Presentation freeze owns time-frozen residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.timing.time_frozen_for_simulation;
        }
        if let Some(v) = self.match_view.time_frozen {
            return v;
        }
        // Fail-closed boot default (no dual-read).
        false
    }

    /// Presentation freeze owns total play-time residual when installed
    /// (pipeline freeze preferred, then last frame). Boot residual without freeze
    /// uses host `get_total_play_time`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_total_play_time(&self) -> f32 {
        // Presentation freeze owns total play-time residual when installed.
        if let Some(pres) = self
            .render.render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
        {
            return pres.match_info.total_play_time_seconds;
        }
        if let Some(v) = self.match_view.total_play_time {
            return v;
        }
        // Fail-closed boot default (no dual-read).
        0.0
    }

    /// Presentation freeze owns local player id residual when installed.
    /// Boot residual without freeze uses host `local_player_id` probe.
    #[inline]

    /// Script message residual — prefer pipeline/last presentation freeze
    /// `new_script_messages`, drain live queue when freeze installed; boot residual takes live.
    /// Via `host_take_presentation_or_boot_new_script_messages`.
    pub(in crate::cnc_game_engine) fn take_presentation_or_boot_new_script_messages(
        &mut self,
    ) -> Vec<String> {
        // Thin wrapper — presentation/boot drain via host helper.
        self.host_take_presentation_or_boot_new_script_messages()
    }

    /// Script message residual — prefer pipeline/last presentation freeze
    /// `new_script_messages`, drain live queue when freeze installed; boot residual takes live.
    pub(in crate::cnc_game_engine) fn host_take_presentation_or_boot_new_script_messages(
        &mut self,
    ) -> Vec<String> {
        // Presentation freeze owns script message residual when installed.
        // No live take drain dual-read; boot fail-closed empty.
        if let Some(pres) = self
            .render.render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
        {
            return pres.messages.new_script_messages.clone();
        }
        // Fail-closed boot default.
        Vec::new()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_local_player_id(&self) -> Option<u32> {
        // Presentation freeze owns local player id residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return Some(pres.local.player_id);
        }
        if let Some(id) = self.match_view.local_player_id {
            return Some(id);
        }
        // Host current_player_id (no GameLogic dual-read).
        Some(self.current_player_id)
    }

    /// Presentation freeze owns map-name residual when installed
    /// (even if empty). Boot residual without freeze uses host map probe.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_map_name(&self) -> String {
        // Presentation freeze owns map-name residual when installed.
        // If freeze still holds shell residual after match load, prefer
        // host_match_map_name (no live GameLogic dual-read). Live probe only when residual cold.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            let freeze = pres.world_env.map_name.as_str();
            if matches!(
                self.transition.current_state,
                GameState::InGame | GameState::Paused | GameState::Loading
            ) && Self::map_name_is_shell(freeze)
            {
                if let Some(host) = self.match_view.map_name.as_ref() {
                    // Warm residual wins (even if shell) with no live dual-read.
                    return host.clone();
                }
                // Residual cold under InGame shell freeze — fail-closed to freeze
                // (no get_current_map_name dual-read). Match-start stamps host_match_map_name.
            }
            return freeze.to_owned();
        }
        if let Some(host) = self.match_view.map_name.as_ref() {
            return host.clone();
        }
        // Fail-closed boot default (no dual-read).
        String::new()
    }

    /// Presentation freeze owns AI difficulty residual when installed.
    /// Boot residual without freeze uses host difficulty probe.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_ai_difficulty(
        &self,
    ) -> crate::ai::AIDifficulty {
        // Presentation freeze owns AI difficulty residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.match_info.ai_difficulty;
        }
        if let Some(d) = self.match_view.ai_difficulty {
            return d;
        }
        // Fail-closed boot default (no dual-read).
        crate::ai::AIDifficulty::Medium
    }

    /// Presentation freeze owns replay-mode residual when installed.
    /// Boot residual without freeze uses host `isInReplayGame`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_in_replay_game(&self) -> bool {
        // Presentation freeze owns replay-mode residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.match_info.in_replay_game;
        }
        if let Some(v) = self.match_view.in_replay {
            return v;
        }
        // Fail-closed boot default (no dual-read).
        false
    }

    /// Presentation freeze owns diplomacy roster residual when installed.
    /// Boot residual without freeze uses host player_* probes (no get_players dual-read).
    /// Boot roster build via `boot_player_info_from_host`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_diplomacy_players(
        &self,
    ) -> Vec<crate::presentation_frame::PresentationPlayerInfo> {
        // Presentation freeze owns diplomacy roster residual when installed.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            return frame.players.clone();
        }
        if let Some(players) = self.match_view.diplomacy_players.as_ref() {
            return players.clone();
        }
        // Fail-closed boot default (no dual-read). Diplomacy residual is
        // stamped into host_match_diplomacy_players on match sim refresh.
        Vec::new()
    }

    /// Presentation freeze owns logic-frame residual when installed.
    /// Boot residual without freeze uses host `get_frame`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_logic_frame(&self) -> u32 {
        // Presentation freeze owns logic-frame residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.frame.0;
        }
        if let Some(v) = self.match_view.logic_frame {
            return v;
        }
        // Fail-closed boot default (no dual-read).
        0
    }

    /// Presentation freeze owns fixed-step catch-up residual when installed.
    /// Boot residual without freeze uses host `fixed_step_diagnostics().steps_run`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_logic_steps(&self) -> u32 {
        self.presentation_or_boot_fixed_step_diagnostics().0
    }

    /// Presentation freeze owns full fixed-step diagnostics residual when
    /// installed (`steps_run`, `budget_hit`, `accumulated_time_seconds`). Boot residual
    /// without freeze uses host `fixed_step_diagnostics`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_fixed_step_diagnostics(
        &self,
    ) -> (u32, bool, f32) {
        // Presentation freeze owns fixed-step diagnostics residual when installed.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return (
                pres.timing.logic_steps_run,
                pres.timing.logic_steps_budget_hit,
                pres.timing.logic_steps_accumulated_seconds,
            );
        }
        if let Some(v) = self.match_view.logic_steps {
            return v;
        }
        // Fail-closed boot default (no dual-read).
        (0, false, 0.0)
    }

    /// Presentation freeze owns template-name residual when installed
    /// (train + construct). Boot residual without freeze uses host `templates.contains_key`.
    #[inline]
    pub(in crate::cnc_game_engine) fn presentation_or_boot_has_template(&self, name: &str) -> bool {
        // Presentation freeze owns template-name residual when installed.
        // Construct residual shares this helper with train.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.has_template_name(name);
        }
        // Warm host residual is fail-closed (no live dual-read on miss).
        if let Some(names) = self.match_view.known_template_names.as_ref() {
            return names.binary_search_by(|s| s.as_str().cmp(name)).is_ok()
                || names.iter().any(|n| n.eq_ignore_ascii_case(name));
        }
        // Fail-closed boot default (no dual-read).
        false
    }

    /// Ensure GoldenRanger host template residual for train honesty path.
    pub(in crate::cnc_game_engine) fn host_ensure_golden_ranger_template(&mut self) {
        // Mid-command host insert (callers must opt in).
        // Prefer residual template table when warm (no live dual-read on hit).
        if let Some(names) = self.match_view.known_template_names.as_ref() {
            if names
                .binary_search_by(|s| s.as_str().cmp("GoldenRanger"))
                .is_ok()
                || names.iter().any(|n| n.eq_ignore_ascii_case("GoldenRanger"))
            {
                return;
            }
        } else if self.last_presentation_frame.is_some() {
            // Presentation freeze without residual table — fail-closed skip
            // mid-match template dual-write (boot residual still inserts below).
            return;
        }
        // Residual miss / boot → insert host template (or_insert via insert).
        // No contains_key dual-read probe before write.
        let mut tpl = crate::game_logic::ThingTemplate::new("GoldenRanger");
        tpl.set_health(120.0);
        tpl.set_cost(100, 0);
        tpl.construction.build_time = 0.05;
        tpl.add_kind_of(crate::game_logic::KindOf::Infantry);
        tpl.add_kind_of(crate::game_logic::KindOf::Selectable);
        tpl.add_kind_of(crate::game_logic::KindOf::Attackable);
        let _ = self.host_game_logic_mut().apply_host_support_op(
            crate::game_logic::HostSupportOp::InsertThingTemplate {
                name: "GoldenRanger".into(),
                template: tpl,
            },
        );
        self.host_stamp_known_template_name("GoldenRanger");
    }

    /// Keep host_match_known_template_names residual warm after inserts.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_stamp_known_template_name(&mut self, name: &str) {
        let entry = std::sync::Arc::make_mut(
            self.match_view.known_template_names
                .get_or_insert_with(Default::default),
        );
        if let Err(i) = entry.binary_search_by(|s| s.as_str().cmp(name)) {
            if !entry.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                entry.insert(i, name.to_string());
            }
        }
    }

    /// Template residual for train/construct mid-command host inserts.
    /// Prefer freeze known names; if freeze misses, allow live host `templates`
    /// (inserts after last PresentationFrame). Boot without freeze uses host only.
    #[inline]
    /// Via `host_presentation_or_live_has_template`.
    pub(in crate::cnc_game_engine) fn presentation_or_live_has_template(&self, name: &str) -> bool {
        // Thin wrapper — residual via host helper.
        self.host_presentation_or_live_has_template(name)
    }

    /// Template residual for train/construct mid-command host inserts.
    /// Prefer freeze known names; if freeze misses, allow live host `templates`
    /// (inserts after last PresentationFrame). Boot without freeze uses host only.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_presentation_or_live_has_template(
        &self,
        name: &str,
    ) -> bool {
        // Host residual helper.
        // Freeze known names OR host residual OR live host insert residual.
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            if pres.has_template_name(name) {
                return true;
            }
            // Freeze lag miss uses host residual only (no dual-read).
            if let Some(names) = self.match_view.known_template_names.as_ref() {
                return names.binary_search_by(|s| s.as_str().cmp(name)).is_ok()
                    || names.iter().any(|n| n.eq_ignore_ascii_case(name));
            }
            return false;
        }
        if let Some(names) = self.match_view.known_template_names.as_ref() {
            return names.binary_search_by(|s| s.as_str().cmp(name)).is_ok()
                || names.iter().any(|n| n.eq_ignore_ascii_case(name));
        }
        // Fail-closed boot default (no dual-read).
        false
    }
}
