//! Player rank changes, science admission and acquisition effects.
use super::*;

impl GameLogic {
    /// C++ `Player::addSkillPoints` with the synchronous side effects of every
    /// crossed `setRankLevel`: rank-science `addScience`, special-power wake,
    /// script acquisition notification, and GeneralLevelUp feedback.
    ///
    /// Pure point/rank arithmetic remains identical to `Player::add_skill_points`;
    /// world-owned effects cannot live on `Player` because they need the object
    /// roster, receiving science catalog, and script interpreter.
    pub(crate) fn add_player_skill_points_with_rank_effects(&mut self, id: u32, points: i32) -> bool {
        let ranks = self.authored_ranks();
        let count = ranks.rank_level_count();
        let rank_level_limit = self.rank_level_limit();
        let level_cap = (rank_level_limit.max(1) as u32).min(count);
        let point_cap = ranks.get(level_cap).map_or(i32::MAX, |rank| rank.skill_points_needed);
        let Some(player) = self.roster.players.get(&id) else {
            return false;
        };
        let Some(points) = generals_sim::player_rank::skill_points_after_award(
            player.skill_points,
            points,
            player.skill_points_modifier,
            point_cap,
        ) else {
            return false;
        };
        let Some(player) = self.roster.players.get_mut(&id) else {
            return false;
        };
        player.skill_points = points;
        if count == 0 {
            return false;
        }

        let mut level_gained = false;
        loop {
            let (old_rank, skill_points) = match self.roster.players.get(&id) {
                Some(player) => (player.rank_level.max(1), player.skill_points),
                None => return level_gained,
            };
            if skill_points < ranks.level_up_threshold(old_rank) {
                break;
            }
            let new_rank = old_rank.saturating_add(1);
            if new_rank > count || new_rank > rank_level_limit.max(1) as u32 {
                break;
            }
            let Some(rank) = ranks.get(new_rank).cloned() else {
                break;
            };

            let mut acquired_sciences = Vec::new();
            {
                let Some(player) = self.roster.players.get_mut(&id) else {
                    return level_gained;
                };
                player.science_purchase_points = player
                    .science_purchase_points
                    .saturating_add(rank.science_purchase_points_granted)
                    .max(0);
                player.skill_points = player.skill_points.max(rank.skill_points_needed);
                for science in rank.sciences_granted {
                    if player.unlock_science(&science) {
                        acquired_sciences.push(science);
                    }
                }
                player.rank_level = new_rank;
            }

            for science_name in acquired_sciences {
                self.on_special_power_science_creation(id, &science_name);
                let science_id = self.definitions.object_content.receiving_module_content.as_ref().and_then(|content| {
                    content.science_facts_ref().science(&science_name)
                });
                if let (Some(science), Some(interpreter)) = (science_id, self.script_interpreter()) {
                    interpreter.events().record_science(id as usize, science);
                }
            }
            self.try_eva_general_level_up(id);
            level_gained = true;
        }
        level_gained
    }

    /// Apply a science to the native player and deliver its immediate
    /// special-power and script callbacks in the receiving world.
    fn add_receiving_science(
        &mut self,
        id: u32,
        science: i32,
        name: &str,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> Result<bool, String> {
        if !self
            .roster.players
            .get(&id)
            .is_some_and(|player| !player.has_unlocked_science(name))
        {
            return Ok(false);
        }
        if interpreter.is_none() && self.script_interpreter().is_none() {
            return Err("science callback requires the receiving script interpreter".to_owned());
        }
        if !self
            .roster.players
            .get_mut(&id)
            .is_some_and(|player| player.unlock_science(name))
        {
            return Ok(false);
        }
        self.on_special_power_science_creation(id, name);
        ui(ReceivingRankScienceUi::ScienceAdded);
        interpreter
            .or_else(|| self.script_interpreter())
            .ok_or_else(|| {
                "science callback requires the receiving script interpreter".to_owned()
            })?
            .events()
            .record_science(id as usize, science);
        Ok(true)
    }

    /// Execute against this native player and its world's authored definitions.
    /// During a script walk the exact interpreter is loaned by the caller.
    pub(crate) fn apply_receiving_rank_science(
        &mut self,
        id: u32,
        action: game_engine::common::message_stream::ReceivingRankScienceAction,
        default_general_name: Option<String>,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> Result<(), String> {
        use game_engine::common::message_stream::ReceivingRankScienceAction as Action;
        if !self.roster.players.contains_key(&id) {
            return Ok(());
        }
        if action == Action::AddPurchasePoint {
            let Some(player) = self.roster.players.get_mut(&id) else {
                return Ok(());
            };
            let old = player.science_purchase_points;
            player.science_purchase_points = old.saturating_add(1).max(0);
            if old != player.science_purchase_points {
                ui(ReceivingRankScienceUi::PurchasePointsChanged {
                    purchase_points: player.science_purchase_points,
                });
            }
            return Ok(());
        }
        if action == Action::GrantAllSciences {
            let facts = self
                .definitions.object_content.receiving_module_content
                .as_ref()
                .ok_or_else(|| {
                    "rank/science input requires the receiving science catalog".to_owned()
                })?
                .science_facts();
            for (&science, _) in facts.definitions().iter() {
                if facts.definitions().is_science_grantable(science) {
                    if let Some(name) = facts.name(science) {
                        self.add_receiving_science(id, science, name, interpreter, ui)?;
                    }
                }
            }
            return Ok(());
        }
        let ranks: Vec<_> = {
            let gameplay = self.services.world_services.common().ini.gameplay_defs.read();
            let ranks = &gameplay.rank;
            (1..=ranks.get_rank_level_count())
                .filter_map(|level| ranks.get_rank_info(level).cloned())
                .collect()
        };
        let cap = (self.rank_level_limit() as u32).min(ranks.len() as u32);
        let player = &self.roster.players[&id];
        let old_rank = player.rank_level.max(1);
        if ranks.is_empty() && !matches!(action, Action::AddSkillPoints(_)) {
            return Err("rank input requires the receiving Rank.ini catalog".into());
        }
        let (target, awarded_points) = match action {
            Action::GiveRank => (old_rank.saturating_add(1).min(cap), None),
            Action::TakeRank => (old_rank.saturating_sub(1).max(1).min(cap), None),
            Action::SetRank(level) => (level.max(1).min(cap), None),
            Action::AddSkillPoints(delta) => {
                let point_cap = ranks
                    .get(cap.saturating_sub(1) as usize)
                    .map_or(i32::MAX, |rank| rank.skill_points_needed);
                let Some(points) = generals_sim::player_rank::skill_points_after_award(
                    player.skill_points,
                    delta,
                    player.skill_points_modifier,
                    point_cap,
                ) else {
                    return Ok(());
                };
                let crossed = ranks
                    .iter()
                    .take(cap as usize)
                    .skip(old_rank as usize)
                    .take_while(|rank| points >= rank.skill_points_needed)
                    .count() as u32;
                (old_rank + crossed, Some(points))
            }
            _ => unreachable!(),
        };
        if target == old_rank {
            if let Some(points) = awarded_points {
                let Some(player) = self.roster.players.get_mut(&id) else {
                    return Ok(());
                };
                player.skill_points = points;
            }
            return Ok(());
        }
        let receiving_facts = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .map(|content| content.science_facts());
        let empty_facts;
        let facts = match receiving_facts.as_deref() {
            Some(facts) => facts,
            None if awarded_points.is_some() => {
                // A numeric-only skill award can cross a rank that grants no sciences.
                empty_facts = game_engine::common::rts::science::ScienceNameFacts::default();
                &empty_facts
            }
            None => return Err("rank/science input requires the receiving science catalog".into()),
        };
        let first_row = if target < old_rank {
            0
        } else {
            old_rank as usize
        };
        if ranks[first_row..target as usize]
            .iter()
            .flat_map(|rank| &rank.sciences_granted)
            .any(|&science| facts.name(science).is_none())
        {
            return Err("Rank.ini references a science missing from the receiving catalog".into());
        }
        let mut old_points = self.roster.players[&id].science_purchase_points;
        if let Some(points) = awarded_points {
            let Some(player) = self.roster.players.get_mut(&id) else {
                return Ok(());
            };
            player.skill_points = points;
        }
        if target < old_rank {
            let general_name = default_general_name
                .ok_or_else(|| "rank reset requires receiving GameText".to_owned())?;
            let template = self.resolved_player_template(id);
            let mut reset_sciences: Vec<i32> = template
                .as_ref()
                .into_iter()
                .flat_map(|template| template.get_intrinsic_sciences())
                .filter_map(|name| facts.science(name))
                .collect();
            let Some(player) = self.roster.players.get_mut(&id) else {
                return Ok(());
            };
            player.rank_level = 1;
            player.skill_points = 0;
            player.general_name = general_name;
            player.unlocked_sciences.clear();
            if let Some(template) = template.as_ref() {
                player
                    .unlocked_sciences
                    .extend(template.get_intrinsic_sciences().iter().cloned());
            }
            player.science_purchase_points = template
                .as_ref()
                .map(|template| template.get_intrinsic_science_purchase_points())
                .unwrap_or(0)
                .saturating_add(ranks[0].science_purchase_points_granted as i32);
            for &science in &ranks[0].sciences_granted {
                if !reset_sciences.contains(&science) {
                    reset_sciences.push(science);
                }
                if let Some(name) = facts.name(science) {
                    self.add_receiving_science(id, science, name, interpreter, ui)?;
                }
            }
            let interpreter = interpreter
                .or_else(|| self.script_interpreter())
                .ok_or_else(|| {
                    "science reset requires the receiving script interpreter".to_owned()
                })?;
            for science in reset_sciences {
                interpreter.events().record_science(id as usize, science);
            }
        }
        // Player::addSkillPoints calls setRankLevel once per crossed rank.
        // An explicit set completes its whole range in one callback.
        let first_target = if awarded_points.is_some() {
            old_rank + 1
        } else {
            target
        };
        for end in first_target..=target {
            let from = self.roster.players[&id].rank_level.max(1);
            for level in (from + 1)..=end {
                let rank = &ranks[(level - 1) as usize];
                let Some(player) = self.roster.players.get_mut(&id) else {
                    return Ok(());
                };
                player.science_purchase_points = player
                    .science_purchase_points
                    .saturating_add(rank.science_purchase_points_granted as i32)
                    .max(0);
                player.skill_points = player.skill_points.max(rank.skill_points_needed);
                for &science in &rank.sciences_granted {
                    if let Some(name) = facts.name(science) {
                        self.add_receiving_science(id, science, name, interpreter, ui)?;
                    }
                }
            }
            let Some(player) = self.roster.players.get_mut(&id) else {
                return Ok(());
            };
            player.rank_level = end;
            self.try_eva_general_level_up(id);
            let points = self.roster.players[&id].science_purchase_points;
            ui(ReceivingRankScienceUi::RankChanged {
                purchase_points: points,
            });
            if old_points != points {
                ui(ReceivingRankScienceUi::PurchasePointsChanged {
                    purchase_points: points,
                });
            }
            old_points = points;
        }
        Ok(())
    }

    /// Purchase through this session's science definitions and live player.
    pub(crate) fn attempt_player_science_purchase(&mut self, id: u32, name: &str) -> bool {
        let Some(content) = self.definitions.object_content.receiving_module_content.as_ref() else {
            let canonical = normalize_science_name(name);
            return self.purchase_fallback_player_science(id, &canonical);
        };
        let facts = content.science_facts_ref();
        let canonical = if facts.science(name.trim()).is_some() {
            name.trim().to_owned()
        } else {
            normalize_science_name(name)
        };
        let Some(player) = self.roster.players.get_mut(&id) else {
            return false;
        };
        let Some(cost) = player.science_purchase_cost_with_facts(&canonical, facts) else {
            return false;
        };
        player.science_purchase_points = player.science_purchase_points.wrapping_sub(cost);
        let learned = player.unlock_science(&canonical);
        player.academy_stats.record_generals_points_spent(cost);
        learned
    }

    /// C++ Player::grantScience / attemptToPurchaseScience and addScience.
    /// The action and its acquisition event belong to the same receiving player.
    pub(crate) fn apply_receiving_science_action(
        &mut self,
        id: u32,
        name: &str,
        grant: bool,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> bool {
        let Some(old_points) = self.roster.players.get(&id).map(|p| p.science_purchase_points) else {
            return false;
        };
        let science = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| {
                let facts = content.science_facts_ref();
                facts
                    .science(name.trim())
                    .or_else(|| facts.science(&normalize_science_name(name)))
            })
            .or_else(|| {
                let canonical = normalize_science_name(name);
                self.fallback_science_id(name.trim())
                    .or_else(|| self.fallback_science_id(&canonical))
            });
        let gained = if grant {
            self.grant_player_science(id, name)
        } else {
            self.attempt_player_science_purchase(id, name)
        };
        if !gained {
            return false;
        }
        let purchase_points = self.roster.players[&id].science_purchase_points;
        if old_points != purchase_points {
            ui(ReceivingRankScienceUi::PurchasePointsChanged { purchase_points });
        }
        self.on_special_power_science_creation(id, name);
        ui(ReceivingRankScienceUi::ScienceAdded);
        if let (Some(science), Some(interpreter)) =
            (science, interpreter.or_else(|| self.script_interpreter()))
        {
            interpreter.events().record_science(id as usize, science);
        }
        true
    }

    /// Grant only a science marked grantable by this session's definitions.
    pub(crate) fn grant_player_science(&mut self, id: u32, name: &str) -> bool {
        let Some(content) = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .filter(|content| !content.science_facts_ref().definitions().is_empty())
        else {
            let canonical = normalize_science_name(name);
            return self.fallback_science_grantable(&canonical)
                && self.roster.players.get_mut(&id).is_some_and(|player| player.unlock_science(&canonical));
        };
        let facts = content.science_facts_ref();
        let canonical = if facts.science(name.trim()).is_some() {
            name.trim().to_owned()
        } else {
            normalize_science_name(name)
        };
        if !facts
            .science(&canonical)
            .is_some_and(|science| facts.definitions().is_science_grantable(science))
        {
            return false;
        }
        self.roster.players
            .get_mut(&id)
            .is_some_and(|player| player.unlock_science(&canonical))
    }
}
