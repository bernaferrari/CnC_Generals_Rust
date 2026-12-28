//! CPP AIPlayer::checkQueuedTeams and buildSpecificAITeam callback phases.
use super::*;
#[cfg(test)]
use gamelogic::scripting::engine::ScriptEngine;

use crate::{lock_factory, write_or_recover};

/// Runs a team's authored production condition on the driving world's scripts,
/// remembering the script and its next evaluation frame in `state`.
fn evaluate_team_condition(
    world: &mut GameLogic,
    player: u32,
    difficulty: AIDifficulty,
    condition: String,
    state: &mut OwnedProductionConditionState,
) -> bool {
    if state.condition_name != condition {
        *state = OwnedProductionConditionState {
            condition_name: condition.clone(),
            ..Default::default()
        };
    }
    if state.always_false {
        false
    } else if condition.is_empty() {
        state.always_false = true;
        false
    } else {
        world.with_script_execution(|engine, world| {
            let cached = state.script.is_some();
            if !cached {
                state.script = engine.interpreter().find_script_clone_by_name(&condition);
                let allowed = state
                    .script
                    .as_ref()
                    .is_some_and(|script| match difficulty {
                        AIDifficulty::Easy => script.easy,
                        AIDifficulty::Medium => script.normal,
                        AIDifficulty::Hard => script.hard,
                    });
                if !allowed {
                    state.always_false = true;
                    return false;
                }
            }
            let Some(script) = state.script.as_mut() else {
                state.always_false = true;
                return false;
            };
            if cached {
                if world.frame < script.frame_to_evaluate_at {
                    return false;
                }
                if script.delay_evaluation_seconds > 0 {
                    script.frame_to_evaluate_at = world.frame.wrapping_add(
                        (script.delay_evaluation_seconds as u32).wrapping_mul(30),
                    );
                }
            }
            let owner_name = world.get_player(player).map(|p| p.name.clone());
            world.evaluate_owned_script_conditions(engine, script, owner_name.as_deref())
        })
        .unwrap_or(false)
    }
}

impl AIPlayer {
    /// Whether the team's production condition holds now, for a controller
    /// borrowed out of the world.
    #[cfg(test)]
    pub(super) fn team_production_condition_allowed(
        &mut self,
        world: &mut GameLogic,
        team: &str,
    ) -> bool {
        let condition = self.prototype_production_condition(team);
        let mut state = self
            .production_condition_states
            .remove(team)
            .unwrap_or_default();
        let allowed =
            evaluate_team_condition(world, self.player_id, self.difficulty, condition, &mut state);
        self.production_condition_states
            .insert(team.to_owned(), state);
        allowed
    }
}

impl GameLogic {
    /// AISkirmishPlayer::adjustBuildList (957–959). Release the footprint
    /// before building the replacement. Cells accept only one owner, and
    /// end-of-frame deletion can only clear cells still owned by the old ID.
    pub(super) fn retire_skirmish_command_center(
        &mut self,
        player: u32,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<Vec3> {
        let (id, position) = self.host_objects().registered().find_map(|(&id, object)| {
            (object.is_alive()
                && object.is_kind_of(KindOf::CommandCenter)
                && self.object_owned_by_player(object, player))
            .then_some((id, object.get_position()))
        })?;
        // Player::onStructureUndone removes the starter from ScoreKeeper
        // before the footprint is released. Spending is not reversed.
        if self.is_scoring_enabled() {
            let object = self.host_object(id)?;
            let name = object.template_name.clone();
            let kind = crate::game_logic::game_logic::score_kind_of(object.get_template());
            if let Some(owner) = self.get_player_mut(player) {
                owner.statistics.undo_structure_built(&name, &kind);
            }
        }
        self.unclassify_object_path(id);
        let _ = self.destroy_object_with_effects(id, ui);
        Some(position)
    }

    /// Resolve `Player::getCurrentEnemy` against this world's skirmish controllers.
    ///
    /// This is the C++ query site, not a passive cache read: at the receiving
    /// controller's deadline it runs `AISkirmishPlayer::acquireEnemy` and advances
    /// `m_frameToCheckEnemy` by five seconds of logic frames.
    pub fn query_owned_ai_enemy(&mut self, player: u32) -> Option<u32> {
        if !self.get_player(player).is_some_and(|p| p.map_side.is_skirmish_ai) {
            return None;
        }
        AIPlayer::query_peer_enemy(self, player, &mut Vec::new())
    }

    /// C++ GameLogic::startNewGame final step (GameLogic.cpp:2069-2071):
    /// PlayerList::newMap runs each Player's AI newMap before the first
    /// script frame, so script build requests mark the AIData build list.
    pub(crate) fn new_map_owned_ai_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let data = AiDataView::from_world(self);
        let mut ids: Vec<u32> = self.ai_manager.ai_players.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(ai) = self.ai_manager.ai_players.get(&id) else {
                continue;
            };
            if ai.ordinary_timing.is_some() {
                self.new_map_owned_ordinary_ai(id, ui)?;
            } else {
                self.initialize_owned_skirmish_ai_with_effects(id, &data, ui);
            }
        }
        Ok(())
    }

    /// AIPlayer.cpp:3010–3027 and Player.cpp:653–663. Admit the
    /// preplaced producers for each installed ordinary campaign controller.
    /// Two prepends in C++ leave oldest Object birth first in the BuildList.
    #[cfg(test)]
    pub(crate) fn admit_preplaced_campaign_factories(&mut self) {
        if !self.is_single_player_scenario()
            || self.ai_definitions.data().force_skirmish_ai
        {
            return;
        }
        let owners: Vec<_> = self
            .ai_manager
            .ai_players
            .keys()
            .copied()
            .filter(|&id| self.get_player(id).is_some_and(|player| {
                !player.is_human && !player.is_reserved_neutral() && !player.map_side.is_skirmish_ai
            }))
            .collect();
        for owner in owners {
            self.prepend_owned_campaign_factories(owner);
        }
    }

    pub(super) fn prepend_owned_campaign_factories(&mut self, owner: u32) {
        let mut preplaced = Vec::new();
        for object in self.host_objects().registered_values().rev() {
            if self.object_owned_by_player(object, owner)
                && AIPlayer::has_factory_production_interface(object)
            {
                preplaced.push(AIBuildingInfo::preplaced_campaign_factory(object));
            }
        }
        let has_authored_rows = self.get_player(owner)
            .is_some_and(|player| !player.map_side.build_list.is_empty());
        if let Some(ai) = self.ai_manager.ai_players.get_mut(&owner) {
            if has_authored_rows || ai.ordinary_timing.is_some() {
                preplaced.append(&mut ai.building_queue);
            }
            ai.building_queue = preplaced;
            ai.skirmish_new_map_applied = true;
        }
        self.compute_owned_ai_base_extent(owner);
    }

    /// Initial-map destruction and factory callbacks observe the installed AI.
    #[cfg(test)]
    pub(crate) fn initialize_owned_skirmish_ai(&mut self, player: u32, data: &AiDataView) {
        self.initialize_owned_skirmish_ai_with_effects(player, data, &mut Default::default())
    }

    pub(crate) fn initialize_owned_skirmish_ai_with_effects(
        &mut self,
        player: u32,
        data: &AiDataView,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
            return;
        };
        if !ai.is_active || ai.skirmish_new_map_applied || ai.ordinary_timing.is_some() {
            return;
        }
        ai.skirmish_new_map_applied = true;
        let fallback = ai.base_center;
        if self
            .get_player(player)
            .is_some_and(|p| !p.map_side.build_list.is_empty())
        {
            self.compute_owned_ai_base_extent(player);
            return;
        }
        let Some(entries) = self
            .ai_manager
            .ai_players
            .get(&player)
            .and_then(|ai| ai.authored_skirmish_build_pads(self, data))
        else {
            return;
        };
        let start = self.retire_skirmish_command_center(player, ui).unwrap_or(fallback);
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return;
        };
        let pads = ai.prepare_skirmish_new_map(self, data, start, entries);
        self.ai_manager.ai_players.insert(player, ai);
        let Some(pads) = pads else {
            return;
        };
        for (mut building, initially_built) in pads {
            if initially_built {
                building.is_built = true;
                building.object_id = self.build_initial_skirmish_structure(
                    &building.template_name,
                    player,
                    building.position,
                    ui,
                );
            }
            if let Some(ai) = self.ai_manager.ai_players.get_mut(&player) {
                ai.building_queue.push(building);
            }
        }
        self.compute_owned_ai_base_extent(player);
    }

    fn compute_owned_ai_base_extent(&mut self, player: u32) {
        if let Some(mut ai) = self.ai_manager.ai_players.remove(&player) {
            ai.compute_center_and_radius_of_base(self);
            self.ai_manager.ai_players.insert(player, ai);
        }
    }

    fn evaluate_owned_team_condition(&mut self, player: u32, team: &str) -> bool {
        let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
            return false;
        };
        let condition = ai.prototype_production_condition(team);
        let difficulty = ai.difficulty;
        let mut state = ai
            .production_condition_states
            .remove(team)
            .unwrap_or_default();
        let result = evaluate_team_condition(self, player, difficulty, condition, &mut state);
        if let Some(ai) = self.ai_manager.ai_players.get_mut(&player) {
            ai.production_condition_states
                .insert(team.to_owned(), state);
        }
        result
    }

    /// CPP queueUnits → selectTeamToBuild → immediate queueUnits. The
    /// selection script runs with all canonical controllers installed.
    #[cfg(test)]
    pub(crate) fn update_owned_ai_military(&mut self, player: u32, now: f32, data: &AiDataView) {
        self.update_owned_ai_military_with_effects(player, now, data, &mut Default::default())
            .expect("owned AI military update failed");
    }

    pub(crate) fn update_owned_ai_military_with_effects(
        &mut self,
        player: u32,
        now: f32,
        data: &AiDataView,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use super::teams::OwnedTeamSelection;
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return Ok(());
        };
        let due = now >= ai.next_team_queue_time;
        let queue_result = if due {
            ai.process_team_queue_with_ai_data(self, now, data)
        } else {
            Ok(())
        };
        self.ai_manager.ai_players.insert(player, ai);
        queue_result?;
        let candidates = self
            .ai_manager
            .ai_players
            .get(&player)
            .filter(|ai| {
                now >= ai.next_team_queue_time
                    && now >= ai.next_team_time
                    && ai.can_attempt_team_selection(self)
            })
            .map_or_else(Vec::new, AIPlayer::player_team_prototype_candidates);
        let conditions = self.evaluate_owned_ai_team_conditions(player, &candidates);
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return Ok(());
        };
        // selectTeamToBuild considers reinforcement even when every new
        // prototype fails its production condition or instance limit.
        let selection = if due && now >= ai.next_team_time && ai.can_attempt_team_selection(self) {
            ai.prepare_team_selection_with_conditions(
                self,
                now,
                data,
                &conditions,
                candidates,
            )
        } else {
            OwnedTeamSelection::None
        };
        self.ai_manager.ai_players.insert(player, ai);
        let (selected, new_pick) = match selection {
            OwnedTeamSelection::None => (false, false),
            OwnedTeamSelection::Reinforced => (true, false),
            OwnedTeamSelection::New(name) => {
                let selected =
                    self.build_owned_specific_ai_team_with_effects(player, &name, false, None, ui);
                (selected, selected)
            }
        };
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return Ok(());
        };
        let queue_result = if due {
            if new_pick {
                ai.arm_team_timer_after_build_with_ai_data(self, now, data);
            }
            let result = if selected {
                ai.process_team_queue_with_ai_data(self, now, data)
            } else {
                Ok(())
            };
            if !selected && now >= ai.next_team_time {
                ai.next_team_time = now + AIPlayer::TEAM_QUEUE_RETRY_SECONDS;
            }
            ai.next_team_queue_time = now + AIPlayer::TEAM_QUEUE_RETRY_SECONDS;
            result
        } else {
            Ok(())
        };
        if queue_result.is_ok() {
            ai.evaluate_attack_opportunities(self, now);
        }
        self.ai_manager.ai_players.insert(player, ai);
        queue_result?;
        Ok(())
    }
    fn evaluate_owned_ai_team_conditions(
        &mut self,
        player: u32,
        candidates: &[(String, i32)],
    ) -> game_engine::common::fast_hash::FxHashMap<String, bool> {
        candidates
            .iter()
            .map(|(name, _)| {
                let result = self.evaluate_owned_team_condition(player, name);
                (name.clone(), result)
            })
            .collect()
    }

    fn run_owned_ordinary_ai_queue_units(
        &mut self,
        player: u32,
        now: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return Ok(());
        };
        let epoch = self.host_visual_world_epoch();
        let result = ai.process_ordinary_team_queue(self, now, effects);
        if self.host_visual_world_epoch() == epoch {
            self.ai_manager.ai_players.insert(player, ai);
        }
        result
    }

    /// AIPlayer.cpp:2620–2626, 2877–2902. Player permission pauses both
    /// countdowns; only the ordinary controller runs this 150-frame cadence.
    pub(super) fn update_owned_ordinary_ai_team_building_with_effects(
        &mut self,
        player: u32,
        now: f32,
        data: &AiDataView,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use super::teams::OwnedTeamSelection;

        if !self.get_player(player).is_some_and(|p| p.can_build_units) {
            return Ok(());
        }
        let Some(timing) = self
            .ai_manager
            .ai_players
            .get_mut(&player)
            .and_then(|ai| ai.ordinary_timing.as_mut())
        else {
            return Ok(());
        };
        if !timing.ready_to_build_team {
            timing.team_timer = timing.team_timer.wrapping_sub(1);
            if timing.team_timer <= 0 {
                timing.ready_to_build_team = true;
                timing.team_delay = 0;
            }
        }
        timing.team_delay = timing.team_delay.wrapping_sub(1);
        if timing.team_delay >= 1 {
            return Ok(());
        }

        self.run_owned_ordinary_ai_queue_units(player, now, ui)?;
        let candidates = self
            .ai_manager
            .ai_players
            .get(&player)
            .filter(|ai| {
                // Supplies first: without them there are no further teams at all.
                !ai.general.saves && ai.ordinary_timing
                    .is_some_and(|timing| timing.ready_to_build_team)
            })
            .map(AIPlayer::player_team_prototype_candidates);
        let selection = if let Some(candidates) = candidates {
            // Evaluate authored conditions with the canonical controllers installed.
            let conditions = self.evaluate_owned_ai_team_conditions(player, &candidates);
            let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
                return Ok(());
            };
            let selection = ai.prepare_team_selection_with_conditions(
                self,
                now,
                data,
                &conditions,
                candidates,
            );
            self.ai_manager.ai_players.insert(player, ai);
            selection
        } else {
            OwnedTeamSelection::None
        };
        let selected = match selection {
            OwnedTeamSelection::None => false,
            OwnedTeamSelection::Reinforced => true,
            OwnedTeamSelection::New(name) => {
                // AIPlayer.cpp:1699–1707 arms the timer after the void build
                // call even when the admission or an authored action fails.
                self.build_owned_specific_ai_team_with_effects(player, &name, false, None, ui);
                let money = self.get_player(player).map_or(0, |p| p.resources.supplies);
                let definitions = self.ai_definitions.data();
                if let Some(timing) = self
                    .ai_manager
                    .ai_players
                    .get_mut(&player)
                    .and_then(|ai| ai.ordinary_timing.as_mut())
                {
                    timing.ready_to_build_team = false;
                    let timer = timing.team_seconds.wrapping_mul(30);
                    timing.team_timer = if money < definitions.resources_poor as u32 {
                        (timer as f32 / definitions.team_poor_mod) as i32
                    } else if money > definitions.resources_wealthy as u32 {
                        (timer as f32 / definitions.team_wealthy_mod) as i32
                    } else {
                        timer
                    };
                }
                true
            }
        };
        let result = if selected {
            self.run_owned_ordinary_ai_queue_units(player, now, ui)
        } else {
            Ok(())
        };

        // The final write wins over any synchronous team admission shortcut.
        if let Some(timing) = self
            .ai_manager
            .ai_players
            .get_mut(&player)
            .and_then(|ai| ai.ordinary_timing.as_mut())
        {
            timing.team_delay = 5 * 30;
        }
        result
    }

    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    #[cfg(test)]
    pub(crate) fn update_owned_ai_military_with_ui(
        &mut self,
        player: u32,
        now: f32,
        data: &AiDataView,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        self.update_owned_ai_military_with_effects(player, now, data, &mut effects)
            .expect("owned AI military UI update failed");
    }

    /// Commit queue admission before its synchronous production-condition action.
    #[cfg(test)]
    pub(crate) fn build_owned_specific_ai_team(
        &mut self,
        player: u32,
        name: &str,
        priority: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> bool {
        self.build_owned_specific_ai_team_with_effects(
            player,
            name,
            priority,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(crate) fn build_owned_specific_ai_team_with_effects(
        &mut self,
        player: u32,
        name: &str,
        priority: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let prepared = (|| {
            let ai = self.ai_manager.ai_players.get(&player)?;
            if !self.get_player(player).is_some_and(|p| p.can_build_units) {
                return None;
            }
            let factory = ai.team_factory.clone();
            let execute = {
                let mut definitions = factory.lock().ok()?;
                let prototype = definitions.find_team_prototype(name)?;
                if priority
                    && prototype.is_singleton()
                    && definitions
                        .find_team(name)
                        .is_some_and(|team| team.read().ok().is_some_and(|t| t.has_any_objects()))
                {
                    return None;
                }
                prototype.get_execute_actions_on_create()
            };
            let orders = ai.build_team_work_orders(self, name);
            Some((factory, orders, execute))
        })();
        let Some((factory, orders, execute)) = prepared else {
            return false;
        };
        let Some(mut ai) = self.ai_manager.ai_players.remove(&player) else {
            return false;
        };
        let available = ai.team_factories_exist(self, &orders);
        self.ai_manager.ai_players.insert(player, ai);
        if !available {
            return false;
        }
        if let Err(error) = self.require_owned_team_creation_interpreter(name, true, interpreter) {
            log::error!("AI queued Team creation failed: {error}");
            return false;
        }
        // CPP AIPlayer.cpp2480 admits the work-order node before the
        // factory's null-team action. Nested actions must observe that node.
        let mut team = AITeamQueue::new(name.to_owned(), orders, priority, self.frame);
        team.execute_actions = execute;
        let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
            return false;
        };
        let token = ai.next_queue_visit_token;
        team.visit_token = token;
        ai.next_queue_visit_token = token
            .checked_add(1)
            .expect("AI queue node token exhaustion");
        if priority {
            ai.team_queue.push_front(team);
        } else {
            ai.team_queue.push_back(team);
        }
        let creation = factory
            .lock()
            .ok()
            .and_then(|mut definitions| definitions.create_inactive_team_with_owned_effects(name));
        let Some((created, effects)) = creation else {
            if let Some(ai) = self.ai_manager.ai_players.get_mut(&player) {
                ai.team_queue.retain(|node| node.visit_token != token);
            }
            return false;
        };
        let Some(team_id) = created.read().ok().map(|team| team.get_id()) else {
            return false;
        };
        if let Err(error) = self.run_owned_team_creation_actions(&created, effects, interpreter, ui)
        {
            // C++ assigns TeamInQueue::m_team only after createInactiveTeam's
            // null-Team action returns. Keep that ordering here: after the
            // callback has returned (even with an error), bind the exact Team
            // receipt so a later queue pass cannot recreate it through the
            // legacy ambient TeamFactory path. A reentrant callback may have
            // removed/replaced the Team or its queue node; only bind when both
            // original identities still exist.
            let still_admitted = lock_factory(&factory)
                .instances()
                .find_by_id(team_id)
                .filter(|current| std::sync::Arc::ptr_eq(current, &created));
            if let Some(ai) = self.ai_manager.ai_players.get_mut(&player) {
                if let Some(index) = ai
                    .team_queue
                    .iter()
                    .position(|node| node.visit_token == token)
                {
                    if still_admitted.is_some() {
                        ai.team_queue[index].team_id = Some(team_id);
                    } else {
                        ai.team_queue.retain(|node| node.visit_token != token);
                    }
                }
            }
            log::error!("AI queued Team creation failed: {error}");
            return false;
        }
        // Never attach a removed/replaced team or another node after a callback.
        let admitted_actions = factory.lock().ok().and_then(|definitions| {
            let current = definitions.instances().find_by_id(team_id)?;
            if !std::sync::Arc::ptr_eq(&current, &created) {
                return None;
            }
            let prototype = definitions.find_team_prototype(name)?;
            Some((
                prototype.get_execute_actions_on_create(),
                prototype.get_production_condition().to_owned(),
            ))
        });
        let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
            return false;
        };
        let Some(node) = ai
            .team_queue
            .iter_mut()
            .find(|node| node.visit_token == token)
        else {
            return false;
        };
        let Some((execute, condition)) = admitted_actions else {
            ai.team_queue.retain(|node| node.visit_token != token);
            return false;
        };
        node.team_id = Some(team_id);
        ai.wake_team_queue();
        ai.activity_count = ai.activity_count.saturating_add(1);
        // CPP rereads the admitted prototype after the null-team callback.
        if execute && !condition.is_empty() {
            if let Some(engine) = interpreter {
                self.execute_owned_ai_condition_with_effects(engine, &condition, Some(team_id), ui);
            } else {
                self.with_script_execution(|engine, world| {
                    world.execute_owned_ai_condition_with_effects(
                        engine,
                        &condition,
                        Some(team_id),
                        ui,
                    );
                });
            }
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn execute_owned_ai_condition(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        name: &str,
        team: Option<u32>,
    ) {
        self.execute_owned_ai_condition_with_effects(engine, name, team, &mut Default::default())
    }

    pub(crate) fn execute_owned_ai_condition_with_effects(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        name: &str,
        team: Option<u32>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) =
            self.execute_owned_ai_condition_with_effects_checked(engine, name, team, ui)
        {
            log::error!("{error}");
        }
    }

    pub(crate) fn execute_owned_ai_condition_with_effects_checked(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        name: &str,
        team: Option<u32>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(action) = engine
            .interpreter()
            .find_script_clone_by_name(name)
            .and_then(|script| script.get_action().cloned())
        {
            self.execute_script_team_actions_with_effects_checked(engine, &action, team, ui)?;
        }

        Ok(())
    }

    /// Only the queue-decision borrow survives within one phase. Scripts and
    /// destruction execute with every controller installed in its session.
    #[cfg(test)]
    pub(crate) fn check_owned_ai_queued_teams(&mut self, player: u32, now: f32) {
        self.check_owned_ai_queued_teams_with_effects(player, now, &mut Default::default())
    }

    pub(crate) fn check_owned_ai_queued_teams_with_effects(
        &mut self,
        player: u32,
        now: f32,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let skirmish = AiWorldView::new(self).player_is_skirmish_ai(player);
        let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
            return;
        };
        let frame = self.frame;
        let ordinary = ai.ordinary_timing.is_some();
        let skirmish = skirmish && !ordinary;
        for node in ai.team_queue.iter_mut() {
            if node.visit_token == 0 {
                node.visit_token = ai.next_queue_visit_token;
                ai.next_queue_visit_token = ai
                    .next_queue_visit_token
                    .checked_add(1)
                    .expect("AI queue node token exhaustion");
            }
        }
        // Node identities survive synchronous insertion/removal. Promotion
        // restarts at the head, exactly as the original linked-list iterator.
        loop {
            let decision = self.ai_manager.ai_players.get(&player).and_then(|ai| {
                ai.team_queue.iter().enumerate().find_map(|(index, team)| {
                    let expired = if ordinary {
                        team.is_ordinary_build_time_expired(&ai.team_factory, frame)
                    } else {
                        team.is_build_time_expired(&ai.team_factory, now)
                    };
                    let minimum = team.is_minimum_built();
                    (expired && (!minimum || team.are_builds_complete()))
                        .then_some((index, minimum))
                })
            });
            let Some((index, minimum)) = decision else {
                break;
            };
            let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
                break;
            };
            let Some(team) = ai.team_queue.remove(index) else {
                break;
            };
            if minimum {
                ai.team_ready_queue.push_front(team);
            } else {
                self.disband_owned_ai_queued_team(player, &team, skirmish);
            }
            // CPP explicitly restarts the iterator after each removal.
        }
        let mut cursor = self
            .ai_manager
            .ai_players
            .get(&player)
            .and_then(|ai| ai.team_queue.front().map(|node| node.visit_token));
        while let Some(token) = cursor {
            let Some((index, complete)) = self.ai_manager.ai_players.get(&player).and_then(|ai| {
                ai.team_queue
                    .iter()
                    .position(|n| n.visit_token == token)
                    .map(|index| {
                        (
                            index,
                            ai.team_queue[index].is_all_built() || ai.team_queue[index].completed,
                        )
                    })
            }) else {
                break;
            };
            if complete {
                let Some(ai) = self.ai_manager.ai_players.get_mut(&player) else {
                    break;
                };
                let Some(team) = ai.team_queue.remove(index) else {
                    break;
                };
                ai.team_ready_queue.push_front(team);
                cursor = ai.team_queue.front().map(|node| node.visit_token);
                continue;
            }
            let successors: Vec<_> = self.ai_manager.ai_players[&player]
                .team_queue
                .iter()
                .skip(index + 1)
                .map(|node| node.visit_token)
                .collect();
            let prepared = {
                let ai = &self.ai_manager.ai_players[&player];
                let team = &ai.team_queue[index];
                let members: Vec<_> = ai
                    .instance_member_ids(team.team_id)
                    .into_iter()
                    .map(ObjectId)
                    .collect();
                let idle = members.iter().any(|id| {
                    self.host_object(*id)
                        .is_some_and(|o| o.has_ai_update_interface() && (o.ai_state() == AIState::Idle
                            || (matches!(o.ai_state(), AIState::GuardingArea | AIState::GuardingObject)
                                && o.unit_ai_runtime.guard_phase() == Some(generals_sim::object::ai::GuardPhase::Idle))))
                });
                (idle && ai.prototype_execute_actions_on_create(&team.name))
                    .then(|| (ai.prototype_production_condition(&team.name), team.team_id))
            };
            if let Some((condition, team)) = prepared {
                self.with_script_execution(|engine, world| {
                    world.execute_owned_ai_condition_with_effects(engine, &condition, team, ui)
                });
            }
            cursor = self.ai_manager.ai_players.get(&player).and_then(|ai| {
                match ai
                    .team_queue
                    .iter()
                    .position(|node| node.visit_token == token)
                {
                    Some(index) => ai.team_queue.get(index + 1).map(|node| node.visit_token),
                    None => successors
                        .iter()
                        .copied()
                        .find(|next| ai.team_queue.iter().any(|node| node.visit_token == *next)),
                }
            });
        }
    }

    fn disband_owned_ai_queued_team(&mut self, player: u32, team: &AITeamQueue, skirmish: bool) {
        // Reinforcement nodes point at the existing receiving squad.
        // Timing out a replacement must not dismantle that squad.
        if team.reinforcement { return; }
        let Some(ai) = self.ai_manager.ai_players.get(&player) else {
            return;
        };
        let default = self.default_host_team_instance_name(Some(player), ai.team);
        // CPP transferUnitsTo walks the live linked roster, in its current
        // order. Work-order observations are not team membership.
        let members = ai.instance_member_ids(team.team_id);
        let singleton = ai.prototype_is_singleton(&team.name);
        let factory = ai.team_factory.clone();
        if let Some(source) = team.team_id {
            let destination = lock_factory(&factory)
                .instances()
                .first_for_prototype(&default);
            if destination
                .as_ref()
                .and_then(|t| t.read().ok().map(|t| t.get_id()))
                == Some(source)
            {
                return;
            }
            let Some(destination) = destination else {
                return;
            };
            let destination_id = destination.read().ok().map(|t| t.get_id());
            let source_team = lock_factory(&factory).instances().find_by_id(source);
            let Some(source_team) = source_team else {
                return;
            };
            for id in members {
                if !team.still_controls(self, player, ObjectId(id)) {
                    write_or_recover(&source_team).remove_member(id);
                    continue;
                }
                let Some(object) = self.host_object_mut(ObjectId(id)) else {
                    continue;
                };
                object.team_instance_name = default.clone();
                // C++ Team::transferUnitsTo -> Object::setTeam retargets m_team.
                object.team_instance_id = destination_id;
                object.apply_named_team_ai_profile(&factory, true);

                write_or_recover(&source_team).remove_member(id);
                write_or_recover(&destination).add_member(id);
            }
            write_or_recover(&destination).set_active();
            if !singleton {
                self.delete_canonical_ai_team(source);
            }
        }
        if skirmish {
            if let Some(engine) = self.script_interpreter() {
                engine
                    .frame_mut()
                    .variables
                    .clear_team_flags(game_engine::common::game_common::MAX_PLAYER_COUNT);
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
impl GameLogic {
    pub(crate) fn initialize_owned_skirmish_ai_from_definitions_for_test(
        &mut self,
        player: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let data = AiDataView::from_world(self);
        self.initialize_owned_skirmish_ai_with_effects(player, &data, effects);
    }
}
