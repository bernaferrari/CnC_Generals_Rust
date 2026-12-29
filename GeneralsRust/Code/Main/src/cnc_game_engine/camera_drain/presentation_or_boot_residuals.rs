use super::*;

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn presentation_or_live_game_mode(&self) -> GameMode {
        self.last_presentation_frame()
            .map(|frame| frame.match_info.game_mode)
            .or(self.match_view.game_mode)
            .unwrap_or(GameMode::Shell)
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

    pub(in crate::cnc_game_engine) fn presentation_or_boot_time_frozen(&self) -> bool {
        self.last_presentation_frame()
            .map(|frame| frame.timing.time_frozen_for_simulation)
            .or(self.match_view.time_frozen)
            .unwrap_or_default()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_total_play_time(&self) -> f32 {
        self.render
            .render_pipeline
            .presentation_frame()
            .or_else(|| self.last_presentation_frame())
            .map(|frame| frame.match_info.total_play_time_seconds)
            .or(self.match_view.total_play_time)
            .unwrap_or_default()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_local_player_id(&self) -> Option<u32> {
        self.last_presentation_frame()
            .map(|frame| frame.local.player_id)
            .or(self.match_view.local_player_id)
            .or(Some(self.current_player_id))
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_map_name(&self) -> String {
        let current = self.match_view.map_name.as_deref();
        let Some(frame) = self.last_presentation_frame() else {
            return current.unwrap_or_default().to_owned();
        };
        let name = frame.world_env.map_name.as_str();
        // During a transition the outgoing shell can still own the last frame.
        if matches!(
            self.transition.current_state,
            GameState::InGame | GameState::Paused | GameState::Loading
        ) && Self::map_name_is_shell(name)
        {
            return current.unwrap_or(name).to_owned();
        }
        name.to_owned()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_ai_difficulty(
        &self,
    ) -> crate::ai::AIDifficulty {
        self.last_presentation_frame()
            .map(|frame| frame.match_info.ai_difficulty)
            .or(self.match_view.ai_difficulty)
            .unwrap_or(crate::ai::AIDifficulty::Medium)
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_in_replay_game(&self) -> bool {
        self.last_presentation_frame()
            .map(|frame| frame.match_info.in_replay_game)
            .or(self.match_view.in_replay)
            .unwrap_or_default()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_diplomacy_players(
        &self,
    ) -> &[crate::presentation_frame::PresentationPlayerInfo] {
        self.last_presentation_frame()
            .map(|frame| frame.players.as_slice())
            .or(self.match_view.diplomacy_players.as_deref())
            .unwrap_or_default()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_logic_frame(&self) -> u32 {
        self.last_presentation_frame()
            .map(|frame| frame.frame.0)
            .or(self.match_view.logic_frame)
            .unwrap_or_default()
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_logic_steps(&self) -> u32 {
        self.presentation_or_boot_fixed_step_diagnostics().0
    }

    pub(in crate::cnc_game_engine) fn presentation_or_boot_fixed_step_diagnostics(
        &self,
    ) -> (u32, bool, f32) {
        self.last_presentation_frame()
            .map(|frame| {
                let timing = &frame.timing;
                (
                    timing.logic_steps_run,
                    timing.logic_steps_budget_hit,
                    timing.logic_steps_accumulated_seconds,
                )
            })
            .or(self.match_view.logic_steps)
            .unwrap_or_default()
    }

    fn host_knows_template(&self, name: &str) -> bool {
        self.match_view
            .known_template_names
            .as_ref()
            .is_some_and(|names| {
                names.binary_search_by(|s| s.as_str().cmp(name)).is_ok()
                    || names.iter().any(|n| n.eq_ignore_ascii_case(name))
            })
    }

    /// A published frame is authoritative for ordinary template selection.
    pub(in crate::cnc_game_engine) fn presentation_or_boot_has_template(&self, name: &str) -> bool {
        self.last_presentation_frame().map_or_else(
            || self.host_knows_template(name),
            |frame| frame.has_template_name(name),
        )
    }

    /// Mid-command inserts may be newer than the published frame.
    pub(in crate::cnc_game_engine) fn presentation_or_live_has_template(&self, name: &str) -> bool {
        self.last_presentation_frame()
            .is_some_and(|frame| frame.has_template_name(name))
            || self.host_knows_template(name)
    }

    pub(in crate::cnc_game_engine) fn host_ensure_golden_ranger_template(&mut self) {
        if self.host_knows_template("GoldenRanger")
            || (self.match_view.known_template_names.is_none()
                && self.last_presentation_frame.is_some())
        {
            return;
        }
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
}
