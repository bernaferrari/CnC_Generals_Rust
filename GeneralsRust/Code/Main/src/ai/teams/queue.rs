//! Team production queue processing, cost/affordability checks, queued-team expiration, and production condition actions.

use super::*;

impl AIPlayer {
    /// Process team production queue
    #[cfg(test)]
    pub(in super::super) fn process_team_queue(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        let ai_data = AiDataView::from_world(game_logic);
        self.process_team_queue_with_ai_data(game_logic, current_time, &ai_data)
            .expect("AI team queue failed");
    }

    pub(in super::super) fn process_team_queue_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> generals_sim::GameLogicResult<()> {
        if self.ordinary_timing.is_some() {
            return self.process_ordinary_team_queue(
                game_logic,
                current_time,
                &mut Default::default(),
            );
        }
        // Existing skirmish orders retry destroyed producers in this pass.
        for team in &mut self.team_queue {
            for order in &mut team.work_orders {
                if order.factory_id.is_some_and(|id| {
                    !game_logic
                        .host_object(id)
                        .is_some_and(|factory| factory.is_alive())
                }) {
                    order.factory_id = None;
                    order.queued_count = 0;
                }
            }
        }
        self.queue_supply_truck(game_logic, current_time)?;
        let can_build_units = game_logic
            .get_player(self.player_id)
            .map(|p| p.can_build_units)
            .unwrap_or(true);
        if can_build_units {
            self.recruit_waiting_work_orders_with_ai_data(game_logic, ai_data);
        }

        let mut factory_assignments = Vec::new();
        for (team_index, team) in self.team_queue.iter_mut().enumerate() {
            for (order_index, order) in team.work_orders.iter().enumerate() {
                if order.num_completed < order.num_required
                    && order.factory_id.is_none()
                    && (can_build_units
                        || game_logic.production_template_is_dozer(&order.template_name)
                        || order.is_resource_gatherer)
                {
                    factory_assignments.push((team_index, order_index));
                }
            }
            team.completed |= team.is_all_built();
        }
        for (team, order) in factory_assignments {
            self.start_work_order_training(game_logic, team, order);
        }
        Ok(())
    }

    /// AIPlayer.cpp:2633–2691. Finish each linked work order's recruit,
    /// training or validation before observing the next order.
    pub(in super::super) fn process_ordinary_team_queue(
        &mut self,
        game_logic: &mut GameLogic,
        now: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let epoch = game_logic.host_visual_world_epoch();
        self.queue_supply_truck(game_logic, now)?;
        let distance = game_logic.ai_definitions.data().max_recruit_distance;
        let mut recruited_by_order = HashSet::new();
        for team_index in 0..self.team_queue.len() {
            for order_index in 0..self.team_queue[team_index].work_orders.len() {
                let team = &self.team_queue[team_index];
                let order = &team.work_orders[order_index];
                if let Some(factory) = order.factory_id {
                    if !game_logic.host_object(factory).is_some_and(|factory| {
                        game_logic.player_owner_for_host_object(factory) == Some(self.player_id)
                    }) {
                        let order = &mut self.team_queue[team_index].work_orders[order_index];
                        order.factory_id = None;
                        order.queued_count = 0;
                    }
                    continue;
                }
                if order.num_completed >= order.num_required {
                    continue;
                }

                if let Some(team_id) = team.team_id
                    && !order.is_resource_gatherer
                {
                    let team_name = team.name.clone();
                    let template = order.template_name.clone();
                    let (home, has_home) = self.team_recruit_home(&team_name);
                    recruited_by_order.clear();
                    // Immediate membership is visible to later work. An
                    // active, recruitable singleton can lose the recruit to
                    // a higher-priority order later in this very pass.
                    while let Some(unit) = self.try_to_recruit_excluding(
                        game_logic,
                        &team_name,
                        &template,
                        home,
                        distance,
                        &recruited_by_order,
                    ) {
                        recruited_by_order.insert(unit);
                        let joined =
                            game_logic.set_host_object_team_with_effects(unit, team_id, effects)?;
                        if game_logic.host_visual_world_epoch() != epoch {
                            return Ok(());
                        }
                        if !joined {
                            continue;
                        }
                        let order = &mut self.team_queue[team_index].work_orders[order_index];
                        order.num_completed += 1;
                        order.observed_unit_ids.push(unit);
                        let complete = order.num_completed >= order.num_required;
                        if has_home {
                            game_logic.unit_command_ai_move_to(unit, home);
                        } else {
                            game_logic.unit_command_ai_idle_owned(unit)?;
                        }
                        if complete {
                            break;
                        }
                    }
                }

                let order = &self.team_queue[team_index].work_orders[order_index];
                if order.num_completed < order.num_required {
                    self.start_work_order_training(game_logic, team_index, order_index);
                }
            }
            let team = &mut self.team_queue[team_index];
            team.completed |= team.is_all_built();
        }
        Ok(())
    }

    fn start_work_order_training(
        &mut self,
        game_logic: &mut GameLogic,
        team_index: usize,
        order_index: usize,
    ) {
        let team = &self.team_queue[team_index];
        let order = &team.work_orders[order_index];
        if self.general.saves && !order.is_resource_gatherer {
            return;
        }
        let template = order.template_name.clone();
        let producer = if order.is_resource_gatherer {
            order.supply_center_id.and_then(|center| {
                Self::supply_center_factory_for_collector(game_logic, center, &template, self.team)
            })
        } else {
            self.find_factory_and_clear_captures(game_logic, &template, team.priority_build)
        };
        if let Some(producer) = producer
            && game_logic.enqueue_production(producer, template)
        {
            let order = &mut self.team_queue[team_index].work_orders[order_index];
            order.factory_id = Some(producer);
            order.queued_count = order.queued_count.saturating_add(1);
            self.activity_count = self.activity_count.saturating_add(1);
        }
    }

    /// C++ `isPossibleToBuildTeam` unit-cost:
    /// `cost += thingCost * ((minUnits+maxUnits)/2.0f)` then Int-truncate.
    pub(in super::super) fn estimate_team_unit_cost(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> u32 {
        let game_logic = &AiWorldView::new(game_logic);
        let units = self.prototype_unit_infos(team_name);
        if !units.is_empty() {
            let mut cost: i32 = 0;
            for (name, min_u, max_u) in units {
                // C++ AIPlayer.cpp:1438: thing->calcCostToBuild(m_player)
                let unit_cost = game_logic.calc_cost_to_build(self.player_id, &name) as i32;
                // C++: cost += thingCost * ((maxUnits+minUnits)/2.0f);
                cost += (unit_cost as f32 * ((max_u as f32 + min_u as f32) / 2.0)) as i32;
            }
            return cost.max(0) as u32;
        }
        let orders = self.create_work_orders_for_team(team_name);
        let mut cost = 0u32;
        for order in orders {
            let unit_cost = game_logic.calc_cost_to_build(self.player_id, &order.template_name);
            cost = cost.saturating_add(unit_cost.saturating_mul(order.num_required as u32));
        }
        cost
    }

    /// AIData `TeamResourcesToStart` (`m_teamResourcesToBuild`). Store first,
    /// then same-world runtime definitions, then the retail 0.1 default.
    pub(in super::super) fn team_resources_to_start_frac(ai_data: &AiDataView) -> f32 {
        ai_data
            .catalog()
            .map(|data| data.team_resources_to_build)
            .filter(|value| *value > 0.0)
            .unwrap_or(Self::TEAM_RESOURCES_TO_START)
    }

    /// C++ `isPossibleToBuildTeam` money:
    /// `cost *= m_teamResourcesToBuild` then require `money >= cost`.
    #[cfg(test)]
    pub(in super::super) fn can_afford_team_start(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> bool {
        let ai_data = AiDataView::from_source(game_logic);
        self.can_afford_team_start_with_ai_data(game_logic, team_name, &ai_data)
    }

    pub(in super::super) fn can_afford_team_start_with_ai_data(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
        ai_data: &AiDataView,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(player) = game_logic.get_player(self.player_id) else {
            return false;
        };
        let full = self.estimate_team_unit_cost(game_logic, team_name) as f32;
        // C++: `cost *= m_teamResourcesToBuild` (Int *= Real truncates).
        let required = (full * Self::team_resources_to_start_frac(ai_data)) as u32;
        player.resources.supplies >= required
    }

    /// C++ `isPossibleToBuildTeam` (money + factory existence + any idle).
    /// Production-condition scripts / maxInstances remain unported.
    #[cfg(test)]
    pub(in super::super) fn is_possible_to_build_team(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> bool {
        let ai_data = AiDataView::from_source(game_logic);
        self.is_possible_to_build_team_with_ai_data(game_logic, team_name, &ai_data)
    }

    #[cfg(test)]
    pub(in super::super) fn is_possible_to_build_team_with_ai_data(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
        ai_data: &AiDataView,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        self.can_afford_team_start_with_ai_data(game_logic, team_name, ai_data)
            && self.team_factories_ready(game_logic, team_name)
    }

    /// C++ `AIPlayer::checkQueuedTeams` (`AIPlayer.cpp:2810-2870`).
    #[cfg(test)]
    pub(in super::super) fn check_queued_teams(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        game_logic.with_own_services_mut(|game_logic| {

            let skirmish = self.receiving_is_skirmish_ai(game_logic);
            self.check_queued_teams_with_owner(
                game_logic,
                current_time,
                skirmish,
                &mut super::super::team_lifecycle::notify_installed_team_destroy,
            );
    
        })
    }

    pub(in super::super) fn check_queued_teams_with_owner(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        skirmish: bool,
        notify: &mut super::super::team_lifecycle::TeamDestroyObserver<'_>,
    ) {
        let mut i = 0;
        while i < self.team_queue.len() {
            if !self.team_queue[i].is_build_time_expired(&self.team_factory, current_time) {
                i += 1;
                continue;
            }
            if self.team_queue[i].is_minimum_built() {
                if self.team_queue[i].are_builds_complete() {
                    if let Some(team) = self.team_queue.remove(i) {
                        self.team_ready_queue.push_front(team);
                    }
                } else {
                    i += 1;
                }
            } else if let Some(team) = self.team_queue.remove(i) {
                self.disband_queued_team_with_owner(game_logic, &team, skirmish, notify);
                log::debug!(
                    "AI Player {} disbanded expired team: {}",
                    self.player_id,
                    team.name
                );
            }
        }

        let mut i = 0;
        while i < self.team_queue.len() {
            if self.team_queue[i].is_all_built() || self.team_queue[i].completed {
                if let Some(team) = self.team_queue.remove(i) {
                    self.team_ready_queue.push_front(team);
                }
                continue;
            }
            let member_ids: Vec<ObjectId> = self.team_queue[i]
                .work_orders
                .iter()
                .flat_map(|order| order.observed_unit_ids.iter().copied())
                .collect();
            let any_idle = member_ids.iter().any(|id| {
                game_logic
                    .host_object(*id)
                    .map(|o| o.is_alive() && o.ai_state() == AIState::Idle)
                    .unwrap_or(false)
            });
            if any_idle {
                let team_name = self.team_queue[i].name.clone();
                let script_team_id = self.team_queue[i].team_id;
                let execute = self.team_queue[i].execute_actions
                    || self.prototype_execute_actions_on_create(&team_name);
                if execute {
                    self.execute_production_condition_actions(
                        game_logic,
                        &team_name,
                        script_team_id,
                        &member_ids,
                        current_time,
                    );
                }
            }
            i += 1;
        }
    }

    pub(in super::super) fn prototype_execute_actions_on_create(&self, team_name: &str) -> bool {
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(team_name)
                    .map(|proto| proto.get_execute_actions_on_create())
            })
            .unwrap_or(false)
    }

    pub(in super::super) fn prototype_production_condition(&self, team_name: &str) -> String {
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(team_name)
                    .map(|proto| proto.get_production_condition().to_string())
            })
            .unwrap_or_default()
    }

    /// C++ `TheScriptEngine->findScriptByName(m_productionCondition)` + `getAction()`.
    pub(in super::super) fn production_condition_has_action(
        &self,
        team_name: &str,
        game_logic: &GameLogic,
    ) -> bool {
        let cond = self.prototype_production_condition(team_name);
        if cond.is_empty() {
            return false;
        }
        game_logic
            .script_interpreter()
            .and_then(|engine| engine.find_script_clone_by_name(&cond))
            .and_then(|script| script.get_action().cloned())
            .is_some()
    }

    pub(in super::super) fn execute_production_condition_actions(
        &mut self,
        game_logic: &mut GameLogic,
        team_name: &str,
        team_id: Option<u32>,
        members: &[ObjectId],
        current_time: f32,
    ) {
        let cond = self.prototype_production_condition(team_name);
        if cond.is_empty() {
            return;
        }
        game_logic.with_script_execution(|engine, world| {
            if let Some(action) = engine
                .interpreter()
                .find_script_clone_by_name(&cond)
                .and_then(|script| script.get_action().cloned())
            {
                world.execute_script_team_actions(engine, &action, team_id);
            }
        });
        let idle: Vec<ObjectId> = members
            .iter()
            .copied()
            .filter(|id| {
                game_logic
                    .host_object(*id)
                    .map(|o| o.is_alive() && o.ai_state() == AIState::Idle)
                    .unwrap_or(false)
            })
            .collect();
        self.apply_on_create_host_orders(game_logic, &idle, &cond, current_time);
    }

    pub(in super::super) fn with_can_build_units<R>(
        game_logic: &mut GameLogic,
        player_id: u32,
        force: bool,
        f: impl FnOnce(&mut GameLogic) -> R,
    ) -> R {
        let prev = game_logic
            .get_player(player_id)
            .map(|p| p.can_build_units)
            .unwrap_or(true);
        if let Some(player) = game_logic.get_player_mut(player_id) {
            player.set_can_build_units(force);
        }
        let result = f(game_logic);
        if let Some(player) = game_logic.get_player_mut(player_id) {
            player.set_can_build_units(prev);
        }
        result
    }
}
