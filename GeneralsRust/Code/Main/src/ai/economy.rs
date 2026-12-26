use super::*;
use game_engine::common::system::kind_of::KindOfMask;
use generals_sim::{ai_placement, dozer::DozerTask};

pub(super) struct DozerReadiness {
    pub(super) available: Option<ObjectId>,
    pub(super) needs_dozer: bool,
}

#[derive(Default)]
struct BaseBuildingPlans {
    selected: Option<usize>,
    first_automatic: Option<usize>,
}

impl AIPlayer {
    /// Update economic management (base building, resource optimization)
    #[cfg(test)]
    pub(super) fn update_economic_management(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) -> generals_sim::GameLogicResult<()> {
        let ai_data = AiDataView::from_world(game_logic);
        self.update_economic_management_with_ai_data(game_logic, current_time, &ai_data)?;
        Ok(())
    }

    pub(super) fn update_economic_management_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> generals_sim::GameLogicResult<()> {
        if current_time < self.next_building_time {
            return Ok(());
        }

        // Check if we need more resources
        // Check resources first
        let should_build_supply = if let Some(player) = game_logic.get_player(self.player_id) {
            let resource_threshold = match self.difficulty {
                AIDifficulty::Easy => 500,
                AIDifficulty::Medium => 800,
                AIDifficulty::Hard => 1200,
            };
            player.resources.supplies < resource_threshold
        } else {
            false
        };

        let should_build_power = if let Some(player) = game_logic.get_player(self.player_id) {
            !player.has_sufficient_energy_at(game_logic.get_frame())
        } else {
            false
        };

        // C++ processBaseBuilding never invents extra supply/power pads.
        // Scripts stamp priority; emergency power picks an existing FS_POWER
        // list entry. Extra-pad invention is leftover of try_build_*.
        let _ = (should_build_supply, should_build_power);

        // `AISkirmishPlayer::processBaseBuilding` selects and starts one
        // structure per economic pass.  Starting every eligible entry here
        // spends the AI's money in a burst and leaves most scaffolds without a
        // dozer, which is not a viable skirmish base build lifecycle.
        self.process_building_queue_with_ai_data(game_logic, current_time, ai_data)?;

        // StructureSeconds residual + wealth/poor rate (AIData Structures*Rate).
        let interval = self.scaled_interval_seconds(game_logic, Self::STRUCTURE_SECONDS, true);
        self.next_building_time = current_time + interval;
        Ok(())
    }

    /// Update military management (unit production, attack coordination).
    ///
    /// Retail `AISkirmishPlayer::doTeamBuilding` calls `queueUnits` every
    /// `m_teamDelay` (2 seconds), but only selects a *new* team after its
    /// `m_teamTimer` (`TeamSeconds`) expires.  Coupling both to TeamSeconds
    /// leaves a just-selected skirmish team idle for ten seconds.
    #[cfg(test)]
    pub(super) fn update_military_management(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) {
        let ai_data = AiDataView::from_world(game_logic);
        self.update_military_management_with_ai_data(game_logic, current_time, &ai_data);
    }

    pub(super) fn update_military_management_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) {
        let queue_due = current_time >= self.next_team_queue_time;
        // Factory callbacks synchronously clear this timer at delivery.
        if queue_due {
            // C++ queueUnits runs before selection, so established orders get
            // first use of an idle factory.
            self.process_team_queue_with_ai_data(game_logic, current_time, ai_data)
                .expect("AI team queue failed");

            let selected_team = if current_time >= self.next_team_time
                && self.can_attempt_team_selection(game_logic)
            {
                self.select_team_to_build_with_ai_data(game_logic, current_time, ai_data)
            } else {
                false
            };

            if selected_team {
                // C++ processTeamBuilding invokes queueUnits immediately after
                // a successful selectTeamToBuild. Timer is armed only on a new
                // pick inside selectTeamToBuild; reinforce returns with ready set.
                self.process_team_queue_with_ai_data(game_logic, current_time, ai_data)
                    .expect("AI team queue failed");
            } else if current_time >= self.next_team_time {
                // A failed selection leaves m_readyToBuildTeam set.  Retry on
                // the short m_teamDelay cadence rather than sleeping 10 sec.
                self.next_team_time = current_time + Self::TEAM_QUEUE_RETRY_SECONDS;
            }

            self.next_team_queue_time = current_time + Self::TEAM_QUEUE_RETRY_SECONDS;
        }

        // The host attack policy has its own 60-second guard.  Evaluate it on
        // manager cadence so a newly produced force is not held behind the
        // new-team selection timer.
        self.evaluate_attack_opportunities(game_logic, current_time);
    }

    /// Update strategic decisions and long-term planning
    pub(super) fn update_strategic_decisions(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) {
        // Update strategy based on game state
        self.update_strategy_phase(game_logic, current_time);

        // Update build phase
        self.update_build_phase(game_logic, current_time);
    }

    /// Pick a real, available construction unit as C++ `AIPlayer::findDozer`
    /// does before `AISkirmishPlayer::processBaseBuilding` starts a structure.
    /// Prefer the closest dozer with no derived task, then the first eligible
    /// busy dozer. Registration order breaks distance ties.
    pub(super) fn find_available_dozer(
        game_logic: &(impl AiReadSource + ?Sized),
        player: u32,
        target: Vec3,
        skip: Option<ObjectId>,
    ) -> Option<ObjectId> {
        Self::scan_dozer_readiness(game_logic, player, target, skip).available
    }

    pub(super) fn scan_dozer_readiness(
        game_logic: &(impl AiReadSource + ?Sized),
        player: u32,
        target: Vec3,
        repair_dozer: Option<ObjectId>,
    ) -> DozerReadiness {
        let game_logic = &AiWorldView::new(game_logic);
        let mut closest = None;
        let mut first_busy = None;
        let mut needs_dozer = true;
        for object in game_logic.host_objects().registered_values() {
            if !object.is_alive()
                || !object.is_kind_of(KindOf::Dozer)
                || !game_logic.object_owned_by_player(object, player)
            {
                continue;
            }
            let has_dozer_interface = object.thing().template.receiving_client_template
                .as_ref()
                .map_or_else(
                    || object.can_construct(),
                    |template| template.dozer_ai_is_worker().is_some(),
                );
            if !has_dozer_interface {
                continue;
            }
            let has_task = object.dozer_tasks.requests.iter().any(|task| task.target.is_some());
            // WorkerAIUpdate implements SupplyTruckAIInterface. A worker
            // already on a Dozer task bypasses the ferry/forced-Wanting gate.
            if !has_task && object.worker_ai_update
                && (object.supply_truck_force_pending
                    || matches!(
                        object.supply_truck_state,
                        SupplyTruckState::Wanting
                            | SupplyTruckState::DockingWarehouse
                            | SupplyTruckState::DockingCenter
                    ))
            {
                continue;
            }
            if repair_dozer == Some(object.id) {
                continue;
            }
            // AIPlayer.cpp:3230–3236 records that a Dozer exists before it
            // excludes the current builders from candidate selection.
            needs_dozer = false;
            if !object.can_construct()
                || object.dozer_tasks.requests[DozerTask::Build as usize].target.is_some()
            {
                continue;
            }
            if has_task {
                first_busy.get_or_insert(object.id);
                continue;
            }
            let position = object.get_position();
            let dx = position.x - target.x;
            let dz = position.z - target.z;
            let distance = dx * dx + dz * dz;
            if closest.is_none_or(|(_, best_distance)| distance < best_distance) {
                closest = Some((object.id, distance));
            }
        }
        DozerReadiness {
            available: closest.map(|(id, _)| id).or(first_busy),
            needs_dozer,
        }
    }

    pub(super) fn dozer_already_queued(&self, world: &GameLogic) -> bool {
        self.team_queue.iter().any(|team| {
            team.work_orders.iter().any(|order| {
                // AIPlayer.cpp:3523–3534: GLA Workers bought for a supply
                // assignment do not count as pending builder replacements.
                !order.is_resource_gatherer
                    && world.production_template_is_dozer(&order.template_name)
            })
        })
    }

    /// C++ `AIPlayer::queueDozer` walks TheThingFactory for KINDOF_DOZER and
    /// queues the first template that has a busyOK factory. There is no
    /// faction name fallback: an empty catalog queues nothing.
    fn first_dozer_template_with_factory(
        &self,
        world: &GameLogic,
        mut capture: impl FnMut(usize),
    ) -> Option<(String, crate::game_logic::ObjectId)> {
        let mut find = |name: &str| {
            self.find_factory_visiting_captures(world, name, true, &mut capture)
                .map(|factory| (name.to_owned(), factory))
        };
        let content = world.receiving_module_content.as_ref();
        if let Some(content) = content {
            let authored = content
                .master_templates()
                .filter(|master| master.template().is_kind_of_mask(KindOfMask::DOZER.bits()))
                .find_map(|master| find(master.name()));
            if authored.is_some() || world.map_definition_source.is_some() {
                return authored;
            }
        }

        // Standalone synthetic templates have no receiving master-list node.
        let mut names: Vec<_> = world
            .templates
            .iter()
            .filter(|(name, template)| {
                template.is_kind_of(KindOf::Dozer)
                    && content.is_none_or(|content| content.master_template(name).is_none())
            })
            .map(|(name, _)| name.as_str())
            .collect();
        names.sort_unstable();
        names.into_iter().find_map(find)
    }

    /// C++ `AIPlayer::queueDozer` (AIPlayer.cpp:3128–3171): start a priority
    /// Dozer work order once the caller has requested a builder.
    pub(super) fn queue_dozer(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        use super::economic_owner::DozerQueueAttempt;
        if self.dozer_already_queued(game_logic) {
            return;
        }
        let started = DozerQueueAttempt::start(game_logic, self.player_id, |world| {
            let mut captured = Vec::new();
            let attempt = self.prepare_dozer_queue(world, |index| captured.push(index));
            self.clear_factory_captures(captured);
            attempt
        });
        if let Some((attempt, queued)) = started {
            self.finish_dozer_queue(attempt, queued, current_time);
        }
    }

    pub(super) fn prepare_dozer_queue(
        &self,
        world: &GameLogic,
        capture: impl FnMut(usize),
    ) -> Option<super::economic_owner::DozerQueueAttempt> {
        let (template, factory) = self.first_dozer_template_with_factory(world, capture)?;
        Some(super::economic_owner::DozerQueueAttempt { template, factory })
    }

    pub(super) fn finish_dozer_queue(
        &mut self,
        attempt: super::economic_owner::DozerQueueAttempt,
        queued: bool,
        now: f32,
    ) {
        // AIPlayer.cpp:3143–3148 starts a new work order without members.
        // Delivery and recruitment own subsequent membership observations.
        let mut order = AIWorkOrder::new(attempt.template, 1, 100);
        if queued {
            order.factory_id = Some(attempt.factory);
            order.queued_count = 1;
        }
        self.team_queue.push_front(AITeamQueue::new(
            "DOZER - building one at the factory".into(),
            vec![order],
            true,
            (now * LOGIC_FRAMES_PER_SECOND) as u32,
        ));
        self.next_team_queue_time = now;
        if queued {
            self.activity_count = self.activity_count.saturating_add(1);
        }
    }

    /// How long a building waits after no spot near it was free.
    const CROWDED_SITE_SECONDS: f32 = 5.0;
    /// Farthest the search below looks from the planned spot, corner to corner.
    const SITE_SEARCH_REACH: f32 = 62.0 * 1.5 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;

    /// C++ `AIPlayer::buildStructureWithDozer` position wiggle
    /// (`AIPlayer.cpp:530-583`): when the intended pad fails
    /// CLEAR_PATH | TERRAIN_RESTRICTIONS | NO_OBJECT_OVERLAP, re-test an
    /// expanding square of candidates around it and take the first legal
    /// one.  Skirmish limit is `120 * PATHFIND_CELL_SIZE_F`
    /// (`AIPlayer.cpp:533-536`); the skirmish `posOffset` bumps make both
    /// the ring half-width and the edge walk advance two pathfind cells at a
    /// time, and the pre-bump `posOffset < limit` check caps the rings at
    /// odd cell counts 1, 3, …, 59 (`AIPlayer.cpp:538-541`). The inner
    /// skirmish bump occurs after the loop condition, shifting each edge's
    /// samples by one cell and including one sample past the positive edge.
    pub(super) fn wiggle_find_legal_build_position(
        seed: Vec3,
        is_legal: impl Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        // Ring half-widths 1, 3, …, 59 cells; 120-cell skirmish limit.
        let max_ring = 59.0 * cell;
        let mut ring = cell;
        while ring <= max_ring {
            // Top and bottom rows, paired per column (AIPlayer.cpp:544-561).
            let top = seed.z - ring;
            let mut lateral = seed.x - ring;
            let mut edge_result = None;
            while lateral <= seed.x + ring {
                lateral += cell;
                let candidate = Vec3::new(lateral, seed.y, top);
                if is_legal(candidate) {
                    return Some(candidate);
                }
                // C++ only checks this second result after the edge loop.
                // A subsequent iteration can overwrite a successful query.
                let candidate = Vec3::new(lateral, seed.y, top + 2.0 * ring);
                edge_result = is_legal(candidate).then_some(candidate);
                lateral += cell;
            }
            if edge_result.is_some() {
                return edge_result;
            }
            // Left and right columns, paired per row (AIPlayer.cpp:563-581).
            let left = seed.x - ring;
            let mut vertical = seed.z - ring;
            while vertical <= seed.z + ring {
                vertical += cell;
                let candidate = Vec3::new(left, seed.y, vertical);
                if is_legal(candidate) {
                    return Some(candidate);
                }
                let candidate = Vec3::new(left + 2.0 * ring, seed.y, vertical);
                edge_result = is_legal(candidate).then_some(candidate);
                vertical += cell;
            }
            if edge_result.is_some() {
                return edge_result;
            }
            ring += 2.0 * cell;
        }
        None
    }

    /// Process one building construction start, matching
    /// `AISkirmishPlayer::processBaseBuilding`.
    ///
    /// C++ does not mass-place scaffolds and later invent construction work:
    /// it chooses one legal plan, finds a dozer, and gives that dozer the live
    /// build task immediately.  Keep an unstartable plan in the queue instead
    /// of fabricating a builder or charging the player.
    #[cfg(test)]
    pub(super) fn process_building_queue(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) -> generals_sim::GameLogicResult<()> {
        let ai_data = AiDataView::from_world(game_logic);
        self.process_building_queue_with_ai_data(game_logic, current_time, &ai_data)?;
        Ok(())
    }

    pub(super) fn process_building_queue_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> generals_sim::GameLogicResult<()> {
        let sites = self.building_queue.iter().filter_map(|pad| pad.object_id).collect();
        game_logic.resume_owned_ai_construction(self.player_id, self.repair_dozer, sites, |world| {
            self.queue_dozer(world, current_time);
        })?;
        use super::economic_owner::BaseBuildingAction;
        match self.prepare_base_building_action(game_logic, current_time, ai_data) {
            BaseBuildingAction::Wait => {}
            BaseBuildingAction::QueueDozer => self.queue_dozer(game_logic, current_time),
            BaseBuildingAction::Scaffold(attempt) => {
                if let Some(object) = attempt.execute(game_logic)? {
                    self.finish_scaffold_attempt(&attempt, object);
                }
            }
        }
        self.sync_build_list_object_status(game_logic, current_time);
        Ok(())
    }

    pub(super) fn prepare_base_building_action(
        &mut self,
        game_logic: &GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> super::economic_owner::BaseBuildingAction {
        use super::economic_owner::BaseBuildingAction;
        let Some(player) = game_logic.get_player(self.player_id) else {
            return BaseBuildingAction::Wait;
        };
        let under_powered = !player.has_sufficient_energy_at(game_logic.get_frame());
        let plans = self.eligible_base_building_plans(
            game_logic,
            current_time,
            under_powered,
            ai_data,
        );
        let Some(probe_index) = plans.selected.or(plans.first_automatic) else {
            return BaseBuildingAction::Wait;
        };
        // Either automatic-row findDozer or the final selected-plan findDozer
        // can request a replacement. Which actor is closest depends on the
        // target. Whether one exists, or is only busy building, does not.
        let readiness = Self::scan_dozer_readiness(
            game_logic,
            self.player_id,
            self.building_queue[probe_index].position,
            self.repair_dozer,
        );
        // AISkirmishPlayer.cpp:199–205 asks again on brownout when all
        // eligible Dozers are already building. queueDozer deduplicates work.
        if readiness.needs_dozer
            || (plans.first_automatic.is_some() && under_powered && readiness.available.is_none())
        {
            return BaseBuildingAction::QueueDozer;
        }
        let (Some(index), Some(dozer)) = (plans.selected, readiness.available) else {
            return BaseBuildingAction::Wait;
        };
        self.prepare_scaffold_at(game_logic, index, dozer, current_time)
            .map_or(BaseBuildingAction::Wait, BaseBuildingAction::Scaffold)
    }

    pub(super) fn prepare_scaffold_at(
        &mut self,
        game_logic: &GameLogic,
        index: usize,
        dozer: ObjectId,
        current_time: f32,
    ) -> Option<super::economic_owner::ScaffoldAttempt> {
        let template_name = self.building_queue.get(index)?.template_name.clone();
        let mut cost = game_logic.templates.get(&template_name)?.build_cost;
        cost.supplies =
            game_logic.modified_build_cost_supplies(self.player_id, &template_name, cost.supplies);
        // AIPlayer.cpp:494–501 calls findDozer before checking funds.
        if !game_logic.get_player(self.player_id)?.can_afford(&cost) {
            return None;
        }
        self.relocate_defense_if_illegal(game_logic, index);
        let position = self.building_queue.get(index)?.position;
        let player = self.player_id;
        let survey = game_logic.survey_building_site(position, Self::SITE_SEARCH_REACH);
        let legal = |candidate| {
            survey.legal_for_ai(player, candidate, &template_name, Some(dozer))
        };
        let found = if legal(position) {
            Some(position)
        } else {
            Self::wiggle_find_legal_build_position(position, legal)
        };
        if !self.serves_its_pile(game_logic, index, found) {
            return None;
        }
        let Some(position) = found else {
            // Nothing fits here now. Let the rest of the base go ahead and
            // look again later, when units have moved or a wreck is gone.
            self.building_queue[index].retry_at = current_time + Self::CROWDED_SITE_SECONDS;
            return None;
        };
        let building = self.building_queue.get_mut(index)?;
        building.position = position;
        if building.runtime_visit_token == 0 {
            building.runtime_visit_token = self.next_building_visit_token;
            self.next_building_visit_token = self
                .next_building_visit_token
                .checked_add(1)
                .expect("AI building token exhaustion");
        }
        Some(super::economic_owner::ScaffoldAttempt {
            player: self.player_id,
            token: building.runtime_visit_token,
            template_name,
            position,
            angle: 0.0,
            dozer,
            cost,
        })
    }

    /// Places that differ more than this in height are not on the same level.
    pub(super) const LEVEL: f32 = 30.0;

    /// A supply center far from its pile, or down in the valley while the pile
    /// is up on a plateau, is money thrown away. Such a plan is dropped and
    /// the pile left alone. Anything else is fine as it is.
    fn serves_its_pile(&mut self, game_logic: &GameLogic, index: usize, site: Option<Vec3>) -> bool {
        const NEAR_THE_PILE: f32 = 300.0;
        let pad = &self.building_queue[index];
        if !game_logic.motion_rules.enhanced() || !pad.is_priority
            || !game_logic.templates.get(&pad.template_name)
                .is_some_and(|t| t.is_kind_of(KindOf::SupplyCenter) || t.is_kind_of(KindOf::FSSupplyCenter))
        {
            return true;
        }
        let planned = pad.position;
        let near = |at: Vec3| (at.x - planned.x).hypot(at.z - planned.z) < NEAR_THE_PILE;
        let ground = |at: Vec3| game_logic.terrain_ground_height_at(at).unwrap_or(at.y);
        let pile = game_logic.host_objects().registered_values()
            .filter(|o| o.is_alive() && o.thing().template.dock_kind == DockKind::SupplyWarehouse && near(o.get_position()))
            .map(|o| (o.get_position().with_y(planned.y).distance_squared(planned), o.id, o.get_position()))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let Some((_, _, pile_at)) = pile else { return true };
        if site.is_some_and(|at| near(at) && (ground(at) - ground(pile_at)).abs() < Self::LEVEL) {
            return true;
        }
        self.leave_piles_alone(game_logic, planned, u32::MAX);
        self.building_queue.remove(index);
        false
    }

    /// Small piles lie in heaps. What is true of one is true of its neighbors.
    pub(super) fn leave_piles_alone(&mut self, game_logic: &GameLogic, around: Vec3, until: u32) {
        const HEAP: f32 = 150.0;
        for pile in game_logic.host_objects().registered_values().filter(|o| o.is_alive()
            && o.thing().template.dock_kind == DockKind::SupplyWarehouse
            && o.get_position().with_y(around.y).distance(around) < HEAP)
        {
            let old = self.general.left_alone.entry(pile.id).or_insert(until);
            *old = until.max(*old);
        }
    }

    /// Look for the place of a planned supply center before saving up for it.
    pub(super) fn vet_supply_site(&mut self, game_logic: &GameLogic, index: usize) {
        let pad = &self.building_queue[index];
        let (planned, name, player) = (pad.position, pad.template_name.clone(), self.player_id);
        let survey = game_logic.survey_building_site(planned, Self::SITE_SEARCH_REACH);
        let legal = |at| survey.legal_for_ai(player, at, &name, None);
        if legal(planned) {
            return;
        }
        let site = Self::wiggle_find_legal_build_position(planned, legal);
        if self.serves_its_pile(game_logic, index, site) && let Some(site) = site {
            self.building_queue[index].position = site;
        }
    }

    pub(super) fn finish_scaffold_attempt(
        &mut self,
        attempt: &super::economic_owner::ScaffoldAttempt,
        object: ObjectId,
    ) {
        let Some(building) = self
            .building_queue
            .iter_mut()
            .find(|building| building.runtime_visit_token == attempt.token)
        else {
            return;
        };
        building.object_id = Some(object);
        // C++ BuildListInfo::decrementNumRebuilds stops at zero, even
        // when a priority or power plan reaches construction anyway.
        if building.is_buildable() {
            building.decrement_num_rebuilds();
        }
        building.destroyed_at_time = None;
        self.activity_count = self.activity_count.saturating_add(1);
    }

    pub(super) fn pad_object_still_ours(
        object: &crate::game_logic::Object,
        player_id: u32,
        team: Team,
    ) -> bool {
        match object.owner_player_id {
            Some(owner) => owner == player_id,
            None => object.team == team,
        }
    }

    pub(super) fn find_rebuild_hole_for_spawner(
        game_logic: &(impl AiReadSource + ?Sized),
        prior_id: ObjectId,
    ) -> Option<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic
            .host_objects()
            .registered()
            .find_map(|(&id, object)| {
                (object.rebuild_hole.present && object.rebuild_hole.spawner_id == Some(prior_id))
                    .then_some(id)
            })
    }

    pub(super) fn sync_build_list_object_status(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        for building in &mut self.building_queue {
            let Some(object_id) = building.object_id else {
                continue;
            };
            let prior_id = object_id;
            match game_logic
                .host_object(object_id)
                .filter(|object| object.is_alive())
            {
                // C++ findObjectByID is an existence test on the live map; a
                // destroyed-but-not-yet-reaped husk must take the destroyed path
                // (unbind + timestamp + GLA-hole scan), not the captured path.
                Some(object) => {
                    if Self::pad_object_still_ours(object, self.player_id, self.team) {
                        building.is_built = object.is_constructed() && !object.rebuild_hole.present;
                    } else {
                        // C++: captured — clear objectID + stamp timestamp.
                        building.object_id = None;
                        building.is_built = false;
                        if building.destroyed_at_time.is_none() {
                            building.destroyed_at_time = Some(current_time);
                        }
                    }
                }
                None => {
                    building.object_id = None;
                    building.is_built = false;
                    if building.destroyed_at_time.is_none() {
                        building.destroyed_at_time = Some(current_time);
                    }
                    if let Some(hole_id) = Self::find_rebuild_hole_for_spawner(game_logic, prior_id)
                    {
                        building.object_id = Some(hole_id);
                    }
                }
            }
        }
    }

    /// C++ `KINDOF_FS_POWER && !KINDOF_CASH_GENERATOR`.
    pub(super) fn template_is_power_plan(
        game_logic: &(impl AiReadSource + ?Sized),
        template_name: &str,
    ) -> bool {
        // C++ KINDOF_FS_POWER && !KINDOF_CASH_GENERATOR — no name peel.
        let game_logic = &AiWorldView::new(game_logic);
        let Some(template) = game_logic.template(template_name) else {
            return false;
        };
        let is_power =
            template.is_kind_of(KindOf::FSPower) || template.is_kind_of(KindOf::PowerPlant);
        let is_cash = template.is_kind_of(KindOf::SupplyCenter)
            || template.is_kind_of(KindOf::FSSupplyCenter);
        is_power && !is_cash
    }

    /// C++ `AISkirmishPlayer::processBaseBuilding` pick: first priority pad,
    /// then underpowered / automatic FS_POWER. Ordinary automatic pads never win
    /// (`canMakeUnit(dozer, NULL)` → `CANMAKE_NO_PREREQ`).
    #[cfg(test)]
    pub(super) fn select_priority_or_power_build(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
        is_under_powered: bool,
    ) -> Option<usize> {
        let ai_data = AiDataView::from_source(game_logic);
        self.eligible_base_building_plans(game_logic, current_time, is_under_powered, &ai_data)
            .selected
    }

    fn eligible_base_building_plans(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
        is_under_powered: bool,
        ai_data: &AiDataView,
    ) -> BaseBuildingPlans {
        let game_logic = &AiWorldView::new(game_logic);
        let mut plans = BaseBuildingPlans::default();
        let Some(cash) = game_logic.get_player(self.player_id).map(|p| p.resources.supplies) else {
            return plans;
        };
        let mut power_idx: Option<usize> = None;
        let mut power_under_construction = false;

        for (index, building) in self.building_queue.iter().enumerate() {
            if let Some(object_id) = building.object_id {
                if let Some(object) = game_logic.host_object(object_id) {
                    if object.status.under_construction
                        && Self::template_is_power_plan(game_logic, &building.template_name)
                    {
                        power_under_construction = true;
                    }
                    continue;
                }
            }
            if building.object_id.is_some()
                || building.is_built
                || current_time < building.retry_at
                || !building.rebuild_delay_elapsed(current_time, Self::REBUILD_DELAY_SECONDS)
            {
                continue;
            }
            let Some(template) = game_logic.template(&building.template_name) else {
                continue;
            };
            let supplies = |name: &str| game_logic.template(name)
                .is_some_and(|t| t.is_kind_of(KindOf::SupplyCenter) || t.is_kind_of(KindOf::FSSupplyCenter));
            if self.general.can_wait(template, cash) || self.general.saves && !supplies(&building.template_name)
                && !Self::template_is_power_plan(game_logic, &building.template_name)
            {
                continue;
            }
            let priority_candidate = building.is_priority && plans.selected.is_none_or(|other: usize| {
                self.general.wants_supplies && supplies(&building.template_name)
                    && !supplies(&self.building_queue[other].template_name)
            });
            let power_candidate = power_idx.is_none()
                && (is_under_powered || building.automatic_build)
                && Self::template_is_power_plan(game_logic, &building.template_name);
            let automatic_probe = building.automatic_build && plans.first_automatic.is_none();
            // Safety is a read-only world query. Once an automatic row
            // reaches findDozer, repeating the same availability query
            // cannot change the replacement decision in this pass.
            if !(priority_candidate || power_candidate || automatic_probe)
                || !self.is_location_safe_in_view(
                    game_logic,
                    building.position,
                    Some(template),
                    ai_data,
                )
            {
                continue;
            }

            if priority_candidate {
                plans.selected = Some(index);
            }
            if power_candidate {
                power_idx = Some(index);
            }
            // AISkirmishPlayer.cpp:196–218 probes Dozer availability even
            // when the current row has no rebuilds or cannot be afforded.
            // Its canMakeUnit(dozer, bldgPlan) rejects a null selected plan,
            // so an ordinary automatic row never becomes the chosen plan.
            if automatic_probe {
                plans.first_automatic = Some(index);
            }
        }
        // C++: `if (powerPlan && powerInfo && !powerPlan->isEquivalentTo(bldgPlan))`
        // — while no FS_POWER scaffold is under construction, the power plan
        // overrides ANY selection (the isEquivalentTo check only skips an
        // identical replacement when the selection is already this power
        // plan, which changes nothing).
        if let Some(power) = power_idx {
            if !power_under_construction {
                plans.selected = Some(power);
            }
        }
        plans
    }
    /// C++ `AISkirmishPlayer::buildSpecificAIBuilding` — mark an existing
    /// unbuilt list entry as priority. Does not invent a new pad.
    pub fn build_specific_ai_building(&mut self, thing_name: &str) -> bool {
        // AIPlayer.cpp:1716 only reports a diagnostic for the ordinary AI.
        if self.ordinary_timing.is_some() {
            return false;
        }
        for building in &mut self.building_queue {
            if building.template_name != thing_name {
                continue;
            }
            if building.object_id.is_some() || building.is_built {
                continue;
            }
            if building.is_priority {
                continue;
            }
            building.is_priority = true;
            // AISkirmishPlayer.cpp:421 clears the delay after marking a pad.
            self.next_building_time = 0.0;
            return true;
        }
        false
    }

    /// C++ `AIPlayer::buildBySupplies` — named template near `findSupplyCenter`.
    /// Never invents a random offset around base center.
    pub fn build_by_supplies(
        &mut self,
        game_logic: &GameLogic,
        minimum_cash: i32,
        thing_name: &str,
    ) -> bool {
        self.build_by_supplies_in_view(game_logic, minimum_cash, thing_name)
    }

    fn build_by_supplies_in_view(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        minimum_cash: i32,
        thing_name: &str,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let is_cash = game_logic
            .template(thing_name)
            .is_some_and(|t| t.is_kind_of(KindOf::SupplyCenter) || t.is_kind_of(KindOf::FSSupplyCenter));
        // C++ always findSupplyCenter first; non-cash may then use m_curWarehouseID.
        let mut warehouse_id = self.find_supply_center_in_view(game_logic, minimum_cash);
        if !is_cash {
            if let Some(id) = self.current_warehouse_id {
                if game_logic.host_object(id).is_some() {
                    warehouse_id = Some(id);
                }
            }
        }
        let Some(warehouse_id) = warehouse_id else {
            return false;
        };
        let Some(warehouse) = game_logic.host_object(warehouse_id) else {
            return false;
        };
        let warehouse_pos = warehouse.get_position();
        let mut offset = warehouse_pos - self.base_center;
        let mut radius = 30.0;
        if !is_cash {
            if let Some(enemy_id) = self.enemy_player_id {
                if game_logic.get_player(enemy_id).is_some() {
                    let enemy_center = self.find_enemy_base_center(game_logic, enemy_id);
                    offset = warehouse_pos - enemy_center;
                }
            }
            radius = warehouse.selection_radius.max(20.0);
        }
        let len = Vec3::new(offset.x, 0.0, offset.z).length();
        if len > 0.0001 {
            offset.x /= len;
            offset.z /= len;
        } else {
            offset = Vec3::new(1.0, 0.0, 0.0);
        }
        let position = Vec3::new(
            warehouse_pos.x - offset.x * radius,
            0.0,
            warehouse_pos.z - offset.z * radius,
        );
        self.add_building(thing_name, position, 2);
        self.current_warehouse_id = Some(warehouse_id);
        true
    }

    /// C++ `AIPlayer::buildUpgrade` — named player upgrade at a ready factory.
    pub fn build_upgrade(&mut self, game_logic: &mut GameLogic, upgrade_name: &str) -> bool {
        let Some(attempt) = self.prepare_script_upgrade(game_logic, upgrade_name) else {
            return false;
        };
        if !attempt.execute(game_logic) {
            return false;
        }
        self.activity_count = self.activity_count.saturating_add(1);
        true
    }

    pub(super) fn prepare_script_upgrade(
        &self,
        game_logic: &GameLogic,
        upgrade_name: &str,
    ) -> Option<super::postmilitary_owner::UpgradeAttempt> {
        if upgrade_name.trim().is_empty() {
            return None;
        }
        let upgrade_type = game_logic.upgrade_type(upgrade_name);
        if upgrade_type == game_engine::common::system::upgrade::UpgradeType::Object {
            return None;
        }
        let Some(player) = game_logic.get_player(self.player_id) else {
            return None;
        };
        if !player.is_alive
            || player.has_unlocked_upgrade(upgrade_name)
            || player.has_queued_upgrade(upgrade_name)
        {
            return None;
        }
        let leftover_cost = game_logic
            .upgrade_template(upgrade_name)
            .map(|template| template.get_cost().max(0) as u32);
        let cost_supplies = leftover_cost.unwrap_or_else(|| {
            crate::game_logic::host_upgrades::resolve_upgrade_retail_cost_supplies(upgrade_name)
        });
        let cost = crate::game_logic::Resources {
            supplies: cost_supplies,
            power: 0,
        };
        if cost_supplies > 0 && !player.can_afford(&cost) {
            return None;
        }
        let Some(producer_id) = self.find_upgrade_producer(game_logic, upgrade_name, upgrade_type)
        else {
            return None;
        };
        Some(super::postmilitary_owner::UpgradeAttempt {
            player: self.player_id,
            team: self.team,
            name: upgrade_name.into(),
            producer: producer_id,
            cost,
        })
    }

    /// C++ `AIPlayer::findSupplyCenter`.
    pub(crate) fn find_supply_center(
        &self,
        game_logic: &GameLogic,
        minimum_cash: i32,
    ) -> Option<ObjectId> {
        self.find_supply_center_in_view(game_logic, minimum_cash)
    }

    fn find_supply_center_in_view(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        minimum_cash: i32,
    ) -> Option<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        // The middle of everything the enemy owns moves towards us with every
        // outpost of his, until no pile is left to us. A pile is his when he
        // stands there, which the look at the site finds out.
        let enemy_center = (!game_logic.motion_rules().enhanced())
            .then(|| self.enemy_structure_bounds_midpoint(game_logic)).flatten()
            .map(|p| (p.x, p.z));
        let value_per_box = game_logic.supply_box_value();
        let mut candidates: Vec<ai_placement::SupplyCenterCandidate> =
            Vec::new();
        let mut own_cash_gens: Vec<ai_placement::OwnedCashGenerator> =
            Vec::new();
        for (&id, source) in game_logic.host_objects().registered() {
            if !source.is_alive() || self.general.left_alone.contains_key(&id) {
                continue;
            }
            if Self::is_host_cash_generator(source) && self.host_owned_by_us(game_logic, source) {
                let p = source.get_position();
                own_cash_gens
                    .push(ai_placement::OwnedCashGenerator { x: p.x, y: p.z });
            }
            let p = source.get_position();
            if !game_logic.road_leads_to(self.base_center, p) {
                continue;
            }
            candidates.push(ai_placement::SupplyCenterCandidate {
                id: id.0,
                x: p.x,
                y: p.z,
                bounding_circle: Self::host_object_bounding_circle(source),
                available_cash: source.warehouse_boxes().wrapping_mul(value_per_box),
                is_structure: source.is_kind_of(KindOf::Structure),
                is_supply_source: source.is_kind_of(KindOf::SupplySource),
                has_warehouse_dock: source.thing().template.dock_kind == DockKind::SupplyWarehouse,
                // C++ AIPlayer.cpp:2180 checks m_player->getRelationship(obj->getTeam()) == ENEMIES.
                is_enemy: self.host_object_is_enemy(game_logic, source),
            });
        }
        ai_placement::find_supply_center(
            &candidates,
            &own_cash_gens,
            self.base_center.x,
            self.base_center.z,
            enemy_center,
            minimum_cash,
        )
        .map(ObjectId)
    }

    pub(super) fn host_object_bounding_circle(obj: &crate::game_logic::Object) -> f32 {
        crate::game_logic::host_supply_gather::host_bounding_circle_radius(
            (*obj.geometry_info()).authored,
            (*obj.geometry_info()).bounding_circle_radius(),
            obj.thing().geometry.radius.max(obj.selection_radius),
        )
    }

    pub(super) fn host_owned_by_us(
        &self,
        game_logic: &AiWorldView<'_>,
        obj: &crate::game_logic::Object,
    ) -> bool {
        game_logic.object_owned_by_player(obj, self.player_id)
    }

    /// C++ `m_player->getRelationship(obj->getTeam()) == ENEMIES` (AIPlayer.cpp:983, :2180).
    /// Handles mirror matches (USA vs USA) and mixed-faction alliances via player relationships.
    pub(super) fn host_object_is_enemy(
        &self,
        game_logic: &AiWorldView<'_>,
        obj: &crate::game_logic::Object,
    ) -> bool {
        match obj.owner_player_id {
            Some(owner) => {
                game_logic.player_relationship(self.player_id, owner)
                    == game_engine::common::game_common::Relationship::Enemies
            }
            None => obj.team != Team::Neutral && obj.team != self.team && self.team != Team::Neutral,
        }
    }

    pub(super) fn is_host_cash_generator(obj: &crate::game_logic::Object) -> bool {
        obj.is_kind_of(KindOf::SupplyCenter) || obj.is_kind_of(KindOf::FSSupplyCenter)
    }

    pub(super) fn enemy_structure_bounds_midpoint(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> Option<Vec3> {
        let game_logic = &AiWorldView::new(game_logic);
        let enemy_player_id = self.enemy_player_id?;
        game_logic.get_player(enemy_player_id)?;
        // AIPlayer::findSupplyCenter calls getAiEnemy directly, not the script
        // engine's human fallback. Empty structure bounds are the origin.
        let (lo_x, lo_z, hi_x, hi_z) =
            self.player_structure_bounds(game_logic, enemy_player_id);
        Some(Vec3::new((lo_x + hi_x) * 0.5, 0.0, (lo_z + hi_z) * 0.5))
    }

    /// C++ `AIPlayer::isLocationSafe`.
    /// Leftover-calls leftover AIData radius + enemy/alive/stealth/harvester/dozer filters.
    pub fn is_location_safe(
        &self,
        game_logic: &GameLogic,
        pos: Vec3,
        template: Option<&ThingTemplate>,
    ) -> bool {
        let ai_data = AiDataView::from_world(game_logic);
        self.is_location_safe_in_view(game_logic, pos, template, &ai_data)
    }

    fn is_location_safe_in_view(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        pos: Vec3,
        template: Option<&ThingTemplate>,
        ai_data: &AiDataView,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(template) = template else {
            return false;
        };
        let template_r = if template.geometry_info.authored {
            template.geometry_info.bounding_circle_radius()
        } else {
            0.0
        };
        let radius = ai_placement::location_safety_radius(
            Self::aidata_supply_center_safe_radius(ai_data),
            template_r,
        );
        let radius_sqr = radius * radius;
        // The original partition range test happens before the expensive
        // affiliation and KindOf filters. Keep its exact comparison, including
        // boundary and NaN behavior, before building candidate observations.
        let candidates = game_logic
            .host_objects()
            .registered_values()
            .filter(|other| {
                let p = other.get_position();
                let dx = p.x - pos.x;
                let dy = p.z - pos.z;
                !(dx * dx + dy * dy > radius_sqr)
            })
            .map(|other| {
                let p = other.get_position();
                ai_placement::LocationSafetyCandidate {
                    x: p.x,
                    y: p.z,
                    is_destroyed: other.status.destroyed,
                    is_effectively_dead: other.status.effectively_dead || !other.is_alive(),
                    is_harvester: other.is_kind_of(KindOf::Harvester),
                    is_dozer: other.is_kind_of(KindOf::Dozer),
                    stealthed: other.status.stealthed,
                    detected: other.status.detected,
                    disguised: other.status.disguised,
                    // C++ AIPlayer.cpp:983 PartitionFilterPlayerAffiliation allows ENEMIES only.
                    is_enemy: self.host_object_is_enemy(game_logic, other),
                    insignificant_building_rejected: other.is_non_faction_structure()
                        && match other.thing().template.contain_module.kind {
                            crate::game_logic::ContainModuleKind::Garrison => {
                                other.occupants.is_empty()
                            }
                            crate::game_logic::ContainModuleKind::None => {
                                other.thing().template.garrison_contain_max.is_some()
                                    && other.occupants.is_empty()
                            }
                            _ => true,
                        },
                }
            });
        ai_placement::is_location_safe(pos.x, pos.z, radius, candidates)
    }

    /// C++ `AIPlayer::isSupplySourceSafe` — find + isLocationSafe.
    pub fn is_supply_source_safe(&self, game_logic: &GameLogic, min_supplies: i32) -> bool {
        let ai_data = AiDataView::from_world(game_logic);
        self.is_supply_source_safe_in_view(game_logic, min_supplies, &ai_data)
    }

    fn is_supply_source_safe_in_view(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        min_supplies: i32,
        ai_data: &AiDataView,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(warehouse_id) = self.find_supply_center_in_view(game_logic, min_supplies) else {
            return true;
        };
        let Some(warehouse) = game_logic.host_object(warehouse_id) else {
            return true;
        };
        let template = game_logic.template(&warehouse.template_name);
        self.is_location_safe_in_view(game_logic, warehouse.get_position(), template, ai_data)
    }

    pub(super) fn aidata_supply_center_safe_radius(ai_data: &AiDataView) -> Option<f32> {
        ai_data.catalog().map(|data| data.supply_center_safe_radius)
    }

    /// C++ `AIPlayer::isSupplySourceAttacked`.
    ///
    /// Rate-limited (`SCAN_RATE = 10` frames). After a recent player attack,
    /// scan cash generators / dozers / harvesters for recent damage and latch
    /// `m_attackedSupplyCenter`.
    pub fn is_supply_source_attacked(&mut self, game_logic: &GameLogic) -> bool {
        self.is_supply_source_attacked_in_view(game_logic)
    }

    fn is_supply_source_attacked_in_view(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        const SCAN_RATE: u32 = 10;
        let cur_frame = game_logic.get_frame();
        if cur_frame == 0 {
            self.supply_source_attack_check_frame = cur_frame.saturating_add(SCAN_RATE);
            return false;
        }
        self.attacked_supply_center = None;
        if cur_frame < self.supply_source_attack_check_frame {
            return false;
        }
        let Some(player) = game_logic.get_player(self.player_id) else {
            return false;
        };
        if player.get_attacked_frame().saturating_add(SCAN_RATE) < cur_frame {
            return false;
        }
        self.supply_source_attack_check_frame = cur_frame.saturating_add(SCAN_RATE);

        for (&id, obj) in game_logic.host_objects().registered() {
            if !game_logic.object_owned_by_player(obj, self.player_id) || !obj.is_alive() {
                continue;
            }
            // C++ KINDOF_CASH_GENERATOR | DOZER | HARVESTER.
            let is_econ = obj.is_kind_of(KindOf::SupplyCenter)
                || obj.is_kind_of(KindOf::FSSupplyCenter)
                || obj.is_kind_of(KindOf::Dozer)
                || obj.is_kind_of(KindOf::Harvester)
                || obj.is_kind_of(KindOf::Worker);
            if !is_econ {
                continue;
            }
            let Some(timestamp) = obj.last_damage_timestamp else {
                continue;
            };
            if timestamp.saturating_add(SCAN_RATE) > cur_frame {
                self.attacked_supply_center = Some(id);
                return true;
            }
        }
        false
    }

    /// The skirmish enemy player: the acquired enemy, else the (lowest-slot)
    /// local non-neutral player.
    pub(super) fn skirmish_enemy_player(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> Option<u32> {
        let game_logic = &AiWorldView::new(game_logic);
        if let Some(enemy_id) = self.enemy_player_id {
            if let Some(enemy) = game_logic.get_player(enemy_id) {
                if enemy.team != Team::Neutral {
                    return Some(enemy_id);
                }
            }
        }
        game_logic.local_player_id().filter(|id| {
            game_logic
                .get_player(*id)
                .is_some_and(|player| player.team != Team::Neutral)
        })
    }

    /// C++ `AIPlayer::guardSupplyCenter`.
    ///
    /// Force attack check; prefer attacked warehouse else `findSupplyCenter`;
    /// `groupGuardPosition` toward enemy structure-bounds offset by
    /// warehouse radius * 0.8 (`CMD_FROM_SCRIPT` / `GUARDMODE_NORMAL`).
    pub fn guard_supply_center(
        &mut self,
        game_logic: &mut GameLogic,
        members: &[u32],
        min_supplies: i32,
    ) {
        self.supply_source_attack_check_frame = 0;
        let mut warehouse_id = None;
        if self.is_supply_source_attacked_in_view(game_logic) {
            warehouse_id = self.attacked_supply_center;
        }
        if warehouse_id.is_none() {
            if self.receiving_is_skirmish_ai(game_logic) {
                self.update_enemy_assessment(game_logic, 0.0);
            }
            warehouse_id = self.find_supply_center_in_view(game_logic, min_supplies);
        }
        let Some(warehouse_id) = warehouse_id else {
            return;
        };
        let Some(warehouse) = game_logic.host_object(warehouse_id) else {
            return;
        };
        let mut location = warehouse.get_position();
        let radius = Self::host_object_bounding_circle(warehouse) * 0.8;
        let group = game_logic.create_team_ai_group(members);
        if let Some(enemy_player_id) = self.skirmish_enemy_player(game_logic) {
            let (lo_x, lo_z, hi_x, hi_z) =
                self.player_structure_bounds(game_logic, enemy_player_id);
            let mut ox = location.x - (lo_x + hi_x) * 0.5;
            let mut oz = location.z - (lo_z + hi_z) * 0.5;
            let len = (ox * ox + oz * oz).sqrt();
            if len > 0.0001 {
                ox /= len;
                oz /= len;
                location.x -= ox * radius;
                location.z -= oz * radius;
            }
        }

        for id in game_logic.ai_group_members(group) {
            if game_logic.ai_group_id_of(id) == Some(group) {
                game_logic.apply_owned_script_guard_position(id, location);
            }
        }
    }

    /// Default/AIData.ini `SideInfo::* ResourceGatherers*` plus the free
    /// SupplyCenter/Stash SpawnBehavior collector.  All three difficulty
    /// entries use these same values in the retail data.
    pub(super) fn desired_gatherers_per_supply_center(&self) -> u32 {
        match self.team {
            Team::USA | Team::China => 3,
            Team::GLA => 6,
            Team::Neutral => 0,
        }
    }

    /// Completed allied SupplyCenterDockUpdate owners, in stable object-id
    /// order.  C++ discovers these through its BuildListInfo records; Main's
    /// live objects are the authoritative equivalent after construction.
    pub(super) fn live_supply_centers(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> Vec<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        let mut centers: Vec<ObjectId> = game_logic
            .host_objects()
            .registered()
            .filter_map(|(&id, object)| {
                (game_logic.object_owned_by_player(object, self.player_id)
                    && object.is_alive()
                    && object.is_constructed()
                    && !object.status.sold
                    && (object.is_kind_of(KindOf::SupplyCenter)
                        || object.is_kind_of(KindOf::FSSupplyCenter)))
                .then_some(id)
            })
            .collect();
        centers.sort_by_key(|id| id.0);
        centers
    }

    /// Typed `KINDOF_SUPPLY_SOURCE` lookup near a concrete supply center.
    /// The host stores this source capability as `Resource` + `Harvestable`;
    /// do not infer sources from object names.  A finite source must still
    /// hold supplies, matching C++ SupplyWarehouseDockUpdate's available-cash
    /// check before the AI assigns additional collectors.
    pub(super) fn nearest_supply_source_for_center(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        center_id: ObjectId,
    ) -> Option<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        let center = game_logic.host_object(center_id)?;
        let center_position = center.get_position();
        let value_per_box = game_logic.supply_box_value();
        let maximum_distance = ai_placement::SUPPLY_CENTER_CLOSE_DIST + center.selection_radius;
        let maximum_distance_squared = maximum_distance * maximum_distance;

        game_logic
            .host_objects()
            .registered()
            .filter_map(|(&id, source)| {
                if !source.is_alive()
                    || source.status.under_construction
                    // C++ PartitionFilterPlayer(m_player, false) (AIPlayer.cpp:265)
                    // admits only sources controlled by ANOTHER player.
                    || Self::pad_object_still_ours(source, self.player_id, self.team)
                    || !(source.is_kind_of(KindOf::Resource)
                        || source.is_kind_of(KindOf::Harvestable))
                {
                    return None;
                }
                // C++ gates cash and relationship on the SupplyWarehouseDockUpdate
                // module only (AIPlayer.cpp:275-283): a warehouse-dock source must
                // hold boxes and must not be an ENEMY (allies and neutral pass);
                // non-dock sources carry no cash or relationship gate.
                if source.thing().template.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
                {
                    if source.warehouse_boxes().wrapping_mul(value_per_box) <= 0 {
                        return None;
                    }
                    // C++ m_player->getRelationship(supplySource->getTeam()).
                    let relationship = match source.owner_player_id {
                        Some(owner) => game_logic.player_relationship(self.player_id, owner),
                        None if source.team != Team::Neutral && source.team != self.team => {
                            game_engine::common::game_common::Relationship::Enemies
                        }
                        None => game_engine::common::game_common::Relationship::Neutral,
                    };
                    if relationship == game_engine::common::game_common::Relationship::Enemies {
                        return None;
                    }
                }
                let delta = source.get_position() - center_position;
                let distance_squared = delta.x * delta.x + delta.z * delta.z;
                (distance_squared <= maximum_distance_squared).then_some((distance_squared, id))
            })
            .min_by(|left, right| {
                left.0
                    .total_cmp(&right.0)
                    .then_with(|| left.1.0.cmp(&right.1.0))
            })
            .map(|(_, id)| id)
    }

    pub(super) fn collector_count_for_supply_center(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        center_id: ObjectId,
    ) -> u32 {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic
            .host_objects()
            .registered_values()
            .filter(|object| {
                game_logic.object_owned_by_player(object, self.player_id)
                    && object.is_alive()
                    // C++ `AIPlayer::queueSupplyTruck` counts each
                    // SupplyTruckAIUpdate::getPreferredDockID(), not the
                    // factory/spawner that happened to create the unit.  A
                    // collector rescued after its old center dies must count
                    // toward its newly assigned depot immediately.
                    && object.preferred_dock_id == Some(center_id)
                    && object.is_resource_collector()
            })
            .count() as u32
    }

    pub(super) fn total_live_collectors(&self, game_logic: &(impl AiReadSource + ?Sized)) -> u32 {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic
            .host_objects()
            .registered_values()
            .filter(|object| {
                game_logic.object_owned_by_player(object, self.player_id)
                    && object.is_alive()
                    && object.is_resource_collector()
            })
            .count() as u32
    }

    /// C++ `AIPlayer::onUnitProduced`: a resource-gatherer work order makes
    /// the newly created collector want supplies and docks it at the matching
    /// SupplyCenter.  Main's typed gather state carries the source target;
    /// `preferred_dock_id` retains the C++ CMD_FROM_PLAYER dock assignment
    /// for the later ReturningResources leg.
    pub(super) fn route_collector_to_supply_center(
        &self,
        game_logic: &mut GameLogic,
        collector_id: ObjectId,
        center_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(source_id) = self.nearest_supply_source_for_center(game_logic, center_id) else {
            return Ok(false);
        };
        let valid_collector = game_logic
            .host_object(collector_id)
            .is_some_and(|collector| {
                game_logic.object_owned_by_player(collector, self.player_id)
                    && collector.is_alive()
                    && collector.is_resource_collector()
            });
        if !valid_collector {
            return Ok(false);
        }
        if !game_logic.unit_command_stop_moving_order_target(collector_id, Some(source_id))? {
            return Ok(false);
        }
        let routed = game_logic.unit_command_set_ai_state(collector_id, AIState::Gathering)?;
        if routed {
            if let Some(collector) = game_logic.host_object_mut(collector_id) {
                // C++ AIPlayer::queueSupplyTruck uses aiDock(...,
                // CMD_FROM_PLAYER) specifically so SupplyTruckAIUpdate stores
                // this center in m_preferredDock.
                collector.preferred_dock_id = Some(center_id);
            }
        }
        Ok(routed)
    }

    /// The SpawnBehavior collector has no AI work order, so give an idle
    /// producer-linked collector the same SupplyTruckAI wanting/dock handoff
    /// that paid collector output receives in C++ `onUnitProduced`.
    pub(super) fn route_idle_supply_center_collectors(
        &self,
        game_logic: &mut GameLogic,
        center_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let mut collectors: Vec<ObjectId> = game_logic
            .host_objects()
            .registered()
            .filter_map(|(&id, object)| {
                let spawned_here_without_a_dock =
                    object.producer_id == Some(center_id) && object.preferred_dock_id.is_none();
                let already_assigned_to_this_center = object.preferred_dock_id == Some(center_id);
                (game_logic.object_owned_by_player(object, self.player_id)
                    && object.is_alive()
                    && object.is_resource_collector()
                    // The one-shot SpawnBehavior collector initially has a
                    // producer link but no preferred dock.  Once assigned,
                    // C++ only reissues aiDock to a non-ferrying collector
                    // whose preferred dock is this center.
                    && (spawned_here_without_a_dock || already_assigned_to_this_center)
                    && !Self::collector_is_currently_ferrying_supplies(object))
                .then_some(id)
            })
            .collect();
        collectors.sort_by_key(|id| id.0);
        for collector_id in collectors {
            self.route_collector_to_supply_center(game_logic, collector_id, center_id)?;
        }
        Ok(())
    }

    /// C++ `SupplyTruckAIUpdate::isCurrentlyFerryingSupplies` returns true
    /// only in its Wanting or Docking substates.  Main's economy state owns
    /// those live legs as Gathering, ReturningResources, and Docking; do not
    /// use a generic "not idle" test here because GLA workers also carry
    /// `KINDOF_HARVESTER` while building or repairing.
    #[inline]
    pub(super) fn collector_is_currently_ferrying_supplies(collector: &Object) -> bool {
        matches!(
            collector.ai_state(),
            AIState::Gathering | AIState::ReturningResources | AIState::Docking
        )
    }

    /// C++ `AIPlayer::queueSupplyTruck` first rescues one active collector
    /// whose preferred dock no longer resolves (typically after its supply
    /// center was destroyed), assigns it to the currently-understaffed center,
    /// and returns before it spends money on a replacement truck.
    pub(super) fn reattach_one_loose_supply_collector(
        &self,
        game_logic: &mut GameLogic,
        center_id: ObjectId,
    ) -> bool {
        let mut candidates: Vec<ObjectId> = game_logic
            .host_objects()
            .registered()
            .filter_map(|(&id, collector)| {
                let missing_preferred_dock = collector
                    .preferred_dock_id
                    .is_none_or(|dock_id| game_logic.host_object(dock_id).is_none());
                (game_logic.object_owned_by_player(collector, self.player_id)
                    && collector.is_alive()
                    && collector.is_resource_collector()
                    && missing_preferred_dock
                    && Self::collector_is_currently_ferrying_supplies(collector))
                .then_some(id)
            })
            .collect();
        candidates.sort_by_key(|id| id.0);

        let Some(collector_id) = candidates.into_iter().next() else {
            return false;
        };
        let Some(collector) = game_logic.host_object_mut(collector_id) else {
            return false;
        };
        // `aiDock(center, CMD_FROM_PLAYER)` persists m_preferredDock while
        // preserving the supply sub-brain's active ferry leg.  Do not require
        // a new local warehouse here: retail reattaches before its subsequent
        // resource scan, and an already-full collector must be able to return
        // directly to the replacement center.
        collector.preferred_dock_id = Some(center_id);
        true
    }

    /// A collector work order is tied to the concrete SupplyCenter/Stash whose
    /// authored SpawnBehavior identified the collector template.  This avoids
    /// the old unit-name factory guessing and preserves C++'s real typed
    /// ProductionUpdate authorization/queue/money path.
    pub(super) fn supply_center_factory_for_collector(
        game_logic: &(impl AiReadSource + ?Sized),
        center_id: ObjectId,
        collector_template: &str,
        team: Team,
    ) -> Option<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        let center = game_logic.host_object(center_id)?;
        if center.team != team
            || !center.is_alive()
            || !center.is_constructed()
            || !Self::factory_is_idle(center)
            || (!center.is_kind_of(KindOf::SupplyCenter)
                && !center.is_kind_of(KindOf::FSSupplyCenter))
            || !game_logic
                .template(collector_template)
                .is_some_and(|template| template.is_kind_of(KindOf::Harvester))
        {
            return None;
        }
        (game_logic.can_make_unit(center_id, collector_template)
            == crate::game_logic::host_production_buildable_command_residual::CANMAKE_OK)
            .then_some(center_id)
    }

    /// C++ `AIPlayer::queueSupplyTruck`: retain the free SpawnBehavior
    /// collector separately, then prepend one paid, priority collector work
    /// order when a completed supply center has a nearby live source and is
    /// below its SideInfo gatherer target.
    pub(super) fn queue_supply_truck(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) -> generals_sim::GameLogicResult<()> {
        if self.team_queue.iter().any(|team| {
            team.work_orders
                .iter()
                .any(|order| order.is_resource_gatherer)
        }) {
            return Ok(());
        }

        let fallback_desired = self.desired_gatherers_per_supply_center();
        let total_collectors = self.total_live_collectors(game_logic);
        let centers = self.live_supply_centers(game_logic);
        for center_id in centers {
            // CPP queueSupplyTruck consumes the completed BuildListInfo target.
            // Non-authored centers retain the retail side default.
            let desired = self
                .building_queue
                .iter()
                .find(|pad| pad.object_id == Some(center_id) && pad.supply_building)
                .map_or(fallback_desired, |pad| pad.desired_gatherers.max(0) as u32);
            if desired == 0 {
                continue;
            }
            // The retail count leaned on scripted gifts. Players who live off
            // what they collect hire more hands, the good ones most of all.
            let desired = if game_logic.motion_rules.enhanced() && self.ordinary_timing.is_none() {
                desired + match self.difficulty {
                    AIDifficulty::Hard => 2,
                    AIDifficulty::Medium => 1,
                    AIDifficulty::Easy => 0,
                }
            } else {
                desired
            };
            self.route_idle_supply_center_collectors(game_logic, center_id)?;

            let current = self.collector_count_for_supply_center(game_logic, center_id);
            if current >= desired {
                continue;
            }
            // Do not create a paid replacement while a surviving active
            // harvester from a destroyed center can fill this slot.  C++
            // returns after one such rescue, which also preserves its
            // one-collector-per-economic-tick reassignment cadence.
            if self.reattach_one_loose_supply_collector(game_logic, center_id) {
                return Ok(());
            }
            // The first collector must be the actual one-shot SpawnBehavior
            // result, not an unpaid factory item.  Once that behavior has
            // fired, a later dead starter is eligible for normal paid
            // replacement just as C++ does after its initial `current = -1`
            // handoff becomes a real counted gatherer.
            let spawn_behavior_fired = game_logic
                .host_object(center_id)
                .is_some_and(|center| center.spawn_behavior.schedule.initial_times_inited
                    && !center.spawn_behavior.schedule.active
                    && center.spawn_behavior.schedule.oneshot_remaining <= 0);
            if game_logic.supply_center_one_shot_collector_template(center_id).is_some()
                && !spawn_behavior_fired
            {
                continue;
            }
            if total_collectors >= desired.saturating_mul(3)
                || self
                    .nearest_supply_source_for_center(game_logic, center_id)
                    .is_none()
            {
                continue;
            }
            let Some(collector_template) =
                game_logic.supply_center_one_shot_collector_template(center_id)
            else {
                continue;
            };
            if Self::supply_center_factory_for_collector(
                game_logic,
                center_id,
                &collector_template,
                self.team,
            )
            .is_none()
            {
                continue;
            }

            let mut order = AIWorkOrder::new(collector_template, 1, 100);
            order.is_resource_gatherer = true;
            order.supply_center_id = Some(center_id);
            let started = if let Some(timing) = self.ordinary_timing.as_mut() {
                timing.team_delay = 0;
                game_logic.frame
            } else {
                (current_time * LOGIC_FRAMES_PER_SECOND) as u32
            };
            // AIPlayer.cpp:379–390 puts paid gatherers on the default team.
            // checkReadyTeams needs that identity to retire the work order.
            let mut team = AITeamQueue::new("Supply truck".into(), vec![order], true, started);
            team.team_id = game_logic.host_default_team_id(self.player_id);
            self.team_queue.push_front(team);
            // C++ sets m_teamDelay=0 and proceeds through queueUnits in this
            // same pass, so process_team_queue will enqueue it immediately.
            // Do not return: retail keeps walking completed centers and may
            // begin one collector order for each in the same economic tick.
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "upgrade_rules_tests.rs"]
mod upgrade_rules_tests;
