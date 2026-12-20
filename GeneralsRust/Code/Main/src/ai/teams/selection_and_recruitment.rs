//! Team and reinforcement selection, build timers, production-condition gating, and unit recruitment.

use super::*;
use generals_sim::ai_economy::TEAM_WEALTH_RATES;
use generals_sim::team_production::{
    select_recruit_candidate, TeamProductionChoiceSet, TeamRecruitmentCandidate,
};

use crate::lock_factory;

impl AIPlayer {
    /// Pick candidate team name for the current strategy (same as select_team_to_build).
    pub(in super::super) fn candidate_team_name(&self) -> Option<String> {
        match self.current_strategy {
            AIStrategy::EarlyGame => self.select_early_game_team(),
            AIStrategy::MidGame => self.select_mid_game_team(),
            AIStrategy::LateGame => self.select_late_game_team(),
            AIStrategy::Desperate => self.select_desperate_team(),
        }
    }

    pub(in super::super) fn can_attempt_team_selection(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> bool {
        // C++ AIPlayer::selectTeamToBuild (AIPlayer.cpp:1630-1711) has no
        // queue-length cap; gating is solely per-prototype limits, factories,
        // money, and `Player::getCanBuildUnits`.
        game_logic
            .ai_view()
            .get_player(self.player_id)
            .is_none_or(|player| player.can_build_units)
    }

    #[cfg(test)]
    pub(in super::super) fn should_build_new_team(&self, game_logic: &(impl AiReadSource + ?Sized)) -> bool {
        let ai_data = AiDataView::from_source(game_logic);
        self.can_attempt_team_selection(game_logic)
            && self
                .player_team_prototype_candidates()
                .iter()
                .any(|(name, _)| {
                    self.is_a_good_idea_to_build_team_with_ai_data(game_logic, name, &ai_data)
                })
    }

    /// C++ `AIPlayer::selectTeamToBuild` — player TeamPrototypes only.
    /// Reinforce returns before the TeamSeconds arm. A new pick then sets
    /// `next_team_time` from TeamSeconds*FPS / wealth rate (no difficulty).
    pub(in super::super) fn select_team_to_build(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
    ) -> bool {
        let ai_data = AiDataView::from_world(game_logic);
        self.select_team_to_build_with_ai_data(game_logic, current_time, &ai_data)
    }

    pub(in super::super) fn select_team_to_build_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> bool {
        let name = match self.prepare_team_selection(game_logic, current_time, ai_data) {
            OwnedTeamSelection::None => return false,
            OwnedTeamSelection::Reinforced => return true,
            OwnedTeamSelection::New(name) => name,
        };
        // C++ `buildSpecificAITeam(teamProto, false)` — auto pick is low
        // priority. Work orders come from TeamPrototype min/max split
        // (optional max-min, then required min including 0), not invented
        // max-as-required compositions.
        if !self.build_specific_ai_team(game_logic, &name, false) {
            return false;
        }
        log::debug!("AI Player {} queued team: {}", self.player_id, name);
        // C++ arms m_teamTimer only after a new-team pick, never after reinforce.
        self.arm_team_timer_after_build_with_ai_data(game_logic, current_time, ai_data);
        true
    }

    /// The chosen new-team effect runs only after the controller borrow ends.
    pub(in super::super) fn prepare_team_selection(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> OwnedTeamSelection {
        self.prepare_team_selection_with_conditions(game_logic, current_time, ai_data, None, None)
    }

    pub(in super::super) fn prepare_team_selection_with_conditions(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
        conditions: Option<&game_engine::common::fast_hash::FxHashMap<String, bool>>,
        candidates: Option<Vec<(String, i32)>>,
    ) -> OwnedTeamSelection {
        let candidates = candidates.unwrap_or_else(|| self.player_team_prototype_candidates());
        let mut choices = TeamProductionChoiceSet::new();
        for (name, pri) in candidates {
            let allowed = match conditions {
                Some(results) => results.get(&name).copied().unwrap_or(false),
                None => self.team_production_condition_allowed(game_logic, &name),
            };
            let mut captured = Vec::new();
            let eligible = self.is_a_good_idea_with_condition(
                game_logic, &name, ai_data, allowed, |index| captured.push(index),
            );
            self.clear_factory_captures(captured);
            if eligible {
                choices.admit(name, pri);
            }
        }
        let hi_pri = choices.highest_priority();
        if self.select_team_to_reinforce_with_ai_data(game_logic, hi_pri, current_time, ai_data) {
            return OwnedTeamSelection::Reinforced;
        }
        let Some(name) = choices.choose_new_team(|upper| {
            game_logic.logic_random.next_int(0, upper as i32) as usize
        }) else {
            return OwnedTeamSelection::None;
        };
        OwnedTeamSelection::New(name)
    }

    /// C++ `selectTeamToBuild` new-pick arm: ready=false, teamTimer =
    /// TeamSeconds*FPS divided by TeamsPoorRate / TeamsWealthyRate only.
    /// Difficulty does not rewrite TeamSeconds (`setAIDifficulty` assigns
    /// `m_difficulty` only).
    pub(in super::super) fn arm_team_timer_after_build(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
    ) {
        let ai_data = AiDataView::from_source(game_logic);
        self.arm_team_timer_after_build_with_ai_data(game_logic, current_time, &ai_data);
    }

    pub(in super::super) fn arm_team_timer_after_build_with_ai_data(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        current_time: f32,
        ai_data: &AiDataView,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        let timer = (self.team_seconds.max(0.0) * LOGIC_FRAMES_PER_SECOND) as u32;
        let money = game_logic
            .get_player(self.player_id)
            .map(|p| p.resources.supplies as i32)
            .unwrap_or(0);
        let rates = ai_data.catalog().map_or(TEAM_WEALTH_RATES, |data| {
            TEAM_WEALTH_RATES.with_overrides(
                data.resources_poor,
                data.resources_wealthy,
                data.team_poor_mod,
                data.team_wealthy_mod,
            )
        });
        let timer = rates.scale_timer_frames(timer, money);
        self.next_team_time = current_time + (timer as f32 / LOGIC_FRAMES_PER_SECOND);
    }

    pub(in super::super) fn player_team_prototype_candidates(&self) -> Vec<(String, i32)> {
        lock_factory(&self.team_factory)
            .owned_team_prototypes_for_controller(self.player_id)
            .into_iter()
            .map(|prototype| {
                (
                    prototype.get_name().to_string(),
                    prototype.get_production_priority(),
                )
            })
            .collect()
    }

    /// C++ `AIPlayer::isAGoodIdeaToBuildTeam`.
    pub(in super::super) fn is_a_good_idea_to_build_team(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> bool {
        let ai_data = AiDataView::from_source(game_logic);
        self.is_a_good_idea_to_build_team_with_ai_data(game_logic, team_name, &ai_data)
    }

    pub(in super::super) fn is_a_good_idea_to_build_team_with_ai_data(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
        ai_data: &AiDataView,
    ) -> bool {
        let allowed = self.team_production_condition_allowed(game_logic, team_name);
        self.is_a_good_idea_with_condition(game_logic, team_name, ai_data, allowed, |_| {})
    }

    fn team_production_condition_allowed(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> bool {
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| factory.find_team_prototype(team_name))
            .is_some_and(|prototype| {
                {
                    let view = game_logic.ai_view();
                    let mut host = view.team_production_condition_host();
                    prototype.evaluate_production_condition_at_frame_with_host(
                        game_logic.logic_frame(),
                        &mut host,
                    )
                }
            })
    }

    fn is_a_good_idea_with_condition(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
        ai_data: &AiDataView,
        allowed: bool,
        captured: impl FnMut(usize),
    ) -> bool {
        if !allowed {
            return false;
        }
        let game_logic = &AiWorldView::new(game_logic);
        let Ok(guard) = self.team_factory.lock() else {
            return false;
        };
        let Some(proto) = guard.find_team_prototype(team_name) else {
            return false;
        };
        let instances = guard.instances().for_prototype(team_name).count() as i32;
        if instances >= proto.get_max_instances() {
            return false;
        }
        // C++ AIPlayer.cpp:1487-1492 — only iterate_TeamBuildQueue.
        // Ready-queue teams are idle / 60s force, not a "currently building" veto.
        // countTeamInstances() >= maxInstances is the only instance cap.
        if self.team_queue.iter().any(|t| t.name == team_name) {
            return false;
        }
        drop(guard);
        // AIPlayer.cpp:1439–1456 observes factory rows before comparing
        // the accumulated team cost. Capture cleanup therefore still runs
        // when a candidate team will be rejected for insufficient money.
        self.team_factories_ready_for_names(
            game_logic, &self.team_unit_template_names(game_logic, team_name), captured,
        ) && self.can_afford_team_start_with_ai_data(game_logic, team_name, ai_data)
    }

    /// C++ `AIPlayer::selectTeamToReinforce` (`AIPlayer.cpp:1513-1625`).
    pub(in super::super) fn select_team_to_reinforce(
        &mut self,
        game_logic: &mut GameLogic,
        min_priority: i32,
        current_time: f32,
    ) -> bool {
        let ai_data = AiDataView::from_world(game_logic);
        self.select_team_to_reinforce_with_ai_data(game_logic, min_priority, current_time, &ai_data)
    }

    pub(in super::super) fn select_team_to_reinforce_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        min_priority: i32,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> bool {
        let candidates = self.collect_auto_reinforce_candidates();
        let mut best: Option<(u32, String, String, i32)> = None;
        let mut cur = min_priority;
        for cand in candidates {
            if cand.priority <= cur {
                continue;
            }
            if self.team_queue.iter().any(|t| t.name == cand.name) {
                continue;
            }
            let instances = self
                .team_factory
                .lock()
                .ok()
                .map(|factory| factory.instances().snapshot_for_prototype(&cand.name))
                .unwrap_or_default();
            for inst in instances {
                let Ok(tg) = inst.read() else {
                    continue;
                };
                let inst_id = tg.get_id();
                drop(tg);
                if !self.leftover_instance_has_any_host_units(game_logic, inst_id) {
                    continue;
                }
                for unit in &cand.units {
                    if unit.max_units < 1 || unit.thing.is_empty() {
                        continue;
                    }
                    let count =
                        self.leftover_instance_count_template(game_logic, inst_id, &unit.thing);
                    if count >= unit.max_units as u32 {
                        continue;
                    }
                    if self.find_factory_and_clear_captures(game_logic, &unit.thing, false).is_none()
                    {
                        continue;
                    }
                    best = Some((
                        inst_id,
                        cand.name.clone(),
                        unit.thing.clone(),
                        cand.priority,
                    ));
                    cur = cand.priority;
                }
            }
        }
        let Some((inst_id, team_name, thing, _)) = best else {
            return false;
        };
        let mut order = AIWorkOrder::new(thing.clone(), 1, 100);
        let home = self
            .leftover_instance_first_member_pos(game_logic, inst_id)
            .unwrap_or_else(|| self.team_home_or_base(&team_name));
        if let Some(unit_id) =
            self.try_to_recruit(game_logic, &team_name, &thing, home, None, ai_data)
        {
            order.num_completed = 1;
            order.observed_unit_ids.push(unit_id);
            self.assign_host_unit_to_leftover_team(game_logic, unit_id, Some(inst_id), &team_name);
            // C++ AIPlayer.cpp:1614-1617 `ai->aiIdle(CMD_FROM_AI)`: full
            // AI-source idle (machine clear, CMD_FROM_AI stamp, passenger
            // recursion), not a bare AIState::Idle assignment.
            let _ = game_logic.unit_command_ai_idle_owned(unit_id);
        }
        let ordinary = self.ordinary_timing.is_some();
        // AIPlayer.cpp:1618–1620 attempts ordinary reinforcement before
        // returning to queueUnits (which starts by checking supply trucks).
        if ordinary && order.num_completed == 0 {
            if let Some(factory) = self.find_factory_and_clear_captures(game_logic, &thing, false)
                && game_logic.enqueue_production(factory, thing)
            {
                order.factory_id = Some(factory);
                order.queued_count = 1;
            }
        }
        let started = if ordinary {
            game_logic.frame
        } else {
            (current_time * LOGIC_FRAMES_PER_SECOND) as u32
        };
        let mut q = AITeamQueue::new(team_name, vec![order], false, started);
        q.reinforcement = true;
        if let Some(id) = q
            .work_orders
            .first()
            .and_then(|o| o.observed_unit_ids.first())
        {
            q.reinforcement_id = Some(*id);
        }
        // C++ reinforce uses the existing team instance, not a new inactive team.
        q.team_id = Some(inst_id);
        self.team_queue.push_front(q);
        // C++ m_teamDelay = 0
        if let Some(timing) = self.ordinary_timing.as_mut() {
            timing.team_delay = 0;
        } else {
            self.next_team_queue_time = current_time;
        }
        self.activity_count = self.activity_count.saturating_add(1);
        true
    }

    pub(in super::super) fn collect_auto_reinforce_candidates(&self) -> Vec<ReinforceCandidate> {
        lock_factory(&self.team_factory)
            .owned_team_prototypes_for_controller(self.player_id)
            .into_iter()
            .filter(|prototype| prototype.automatically_reinforce())
            .map(|prototype| ReinforceCandidate {
                name: prototype.get_name().to_string(),
                priority: prototype.get_production_priority(),
                units: prototype
                    .units_info()
                    .iter()
                    .map(|unit| ReinforceUnit {
                        thing: unit.unit_thing_name.to_string(),
                        max_units: unit.max_units,
                    })
                    .collect(),
            })
            .collect()
    }

    pub(in super::super) fn count_owned_template_units(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        template_name: &str,
    ) -> u32 {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic
            .host_objects()
            .registered_values()
            .filter(|object| {
                Self::pad_object_still_ours(object, self.player_id, self.team)
                    && object.is_alive()
                    && !object.is_kind_of(KindOf::Structure)
                    && object.template_name.eq_ignore_ascii_case(template_name)
            })
            .count() as u32
    }

    pub(in super::super) fn team_home_or_base(&self, team_name: &str) -> Vec3 {
        self.team_recruit_home(team_name).0
    }

    pub(super) fn team_recruit_home(&self, team_name: &str) -> (Vec3, bool) {
        // Leftover Coord3D (X east, Y north, Z up) → host Vec3 (X, Y=up, Z=north).
        // Recruit rank uses leftover XY only in the sim-owned scan; leftover
        // Z/up must not flip nearest or push a default-team fallback past maxDist.
        if let Ok(factory) = self.team_factory.lock() {
            if let Some(proto) = factory.find_team_prototype(team_name) {
                if proto.has_home_location() {
                    let loc = proto.home_location();
                    return (Vec3::new(loc.x, loc.z, loc.y), true);
                }
            }
        }
        (self.base_center, self.base_center_set)
    }

    pub(in super::super) fn try_to_recruit(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        dest_team_name: &str,
        template_name: &str,
        home: Vec3,
        max_dist: Option<f32>,
        ai_data: &AiDataView,
    ) -> Option<ObjectId> {

        let game_logic = &AiWorldView::new(game_logic);
        let mut assigned: HashSet<ObjectId> = HashSet::new();
        for team in self.team_queue.iter().chain(self.team_ready_queue.iter()) {
            for order in &team.work_orders {
                assigned.extend(order.observed_unit_ids.iter().copied());
            }
        }
        self.try_to_recruit_excluding(
            game_logic,
            dest_team_name,
            template_name,
            home,
            max_dist.unwrap_or_else(|| Self::aidata_max_recruit_distance(ai_data)),
            &assigned,
        )

    
    }

    pub(in super::super) fn dest_team_production_priority(&self, dest_team_name: &str) -> i32 {
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(dest_team_name)
                    .map(|proto| proto.get_production_priority())
            })
            .unwrap_or(i32::MAX)
    }

    pub(in super::super) fn source_is_default_team(
        game_logic: &(impl AiReadSource + ?Sized),
        object: &crate::game_logic::Object,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let name = object.team_instance_name.trim();
        if name.is_empty() {
            return true;
        }
        let default =
            game_logic.default_host_team_instance_name(object.owner_player_id, object.team);
        if name.eq_ignore_ascii_case(&default) {
            return true;
        }
        name.eq_ignore_ascii_case(&format!("team{}", object.team.get_name()))
    }

    /// `(active, proto_ai_recruitable, recruitability_set, priority, override_recruitable)`.
    fn source_team_recruitment_state(
        &self,
        name: &str,
        team_id: Option<u32>,
    ) -> (bool, bool, bool, i32, bool) {
        let Ok(factory) = self.team_factory.lock() else {
            return (true, false, false, 0, false);
        };
        let proto = factory.find_team_prototype(name);
        let priority = proto
            .as_ref()
            .map(|p| p.get_production_priority())
            .unwrap_or(0);
        let proto_ai = proto
            .as_ref()
            .map(|p| p.is_ai_recruitable())
            .unwrap_or(false);
        // Both regular and skirmish recruitment consult the object's actual
        // Team. Older name-only rows can still resolve their prototype.
        let team = team_id
            .and_then(|id| factory.instances().find_by_id(id))
            .filter(|team| team.read().ok().is_some_and(|team| team.get_name() == name))
            .or_else(|| factory.instances().first_for_prototype(name));
        if let Some(team) = team {
            if let Ok(tg) = team.read() {
                return (
                    tg.is_active(),
                    proto_ai,
                    tg.is_recruitability_set(),
                    priority,
                    tg.is_recruitable(),
                );
            }
        }
        (true, proto_ai, false, priority, false)
    }

    pub(in super::super) fn try_to_recruit_excluding(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        dest_team_name: &str,
        template_name: &str,
        home: Vec3,
        max_dist: f32,
        assigned: &HashSet<ObjectId>,
    ) -> Option<ObjectId> {

        let game_logic = &AiWorldView::new(game_logic);
        let dest_priority = self.dest_team_production_priority(dest_team_name);
        let wanted_template = game_logic.template(template_name);
        let mut candidates = Vec::new();
        for (&id, object) in game_logic.host_objects().registered() {
            // Host object-retention and queue-batch facts stay outside the C++ scan:
            // dead rows are not admission candidates in this host, and `assigned`
            // prevents the deferred queue pass from awarding one object twice.
            if !object.is_alive() || assigned.contains(&id) {
                continue;
            }
            let source_name = if object.team_instance_name.is_empty() {
                game_logic.default_host_team_instance_name(object.owner_player_id, object.team)
            } else {
                object.team_instance_name.clone()
            };
            let (active, proto_ai, recruitability_set, source_priority, override_recruitable) =
                self.source_team_recruitment_state(&source_name, object.team_instance_id);
            let pos = object.get_position();
            candidates.push(TeamRecruitmentCandidate {
                object_id: id.0,
                template_matches: wanted_template
                    .is_some_and(|wanted| object.get_template().is_equivalent_to(wanted)),
                controlled_by_requesting_player: Self::pad_object_still_ours(
                    object, self.player_id, self.team,
                ),
                source_team_active: active,
                source_team_production_priority: source_priority,
                source_prototype_ai_recruitable: proto_ai,
                source_recruitability_set: recruitability_set,
                source_recruitable: override_recruitable,
                source_default_team: Self::source_is_default_team(game_logic, object),
                object_ai_recruitable: object.is_recruitable,
                disabled_held: object.status.disabled_held,
                planar_x: pos.x,
                planar_y: pos.z,
            });
        }
        select_recruit_candidate(home.x, home.z, max_dist, dest_priority, candidates)
            .map(ObjectId)

    
    }

    pub(in super::super) fn recruit_waiting_work_orders(&mut self, game_logic: &mut GameLogic) {
        game_logic.with_own_services_mut(|game_logic| {

            let ai_data = AiDataView::from_world(game_logic);
            self.recruit_waiting_work_orders_with_ai_data(game_logic, &ai_data);
    
        })
    }

    pub(in super::super) fn recruit_waiting_work_orders_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        ai_data: &AiDataView,
    ) {
        let max_dist = Self::aidata_max_recruit_distance(ai_data);
        let team_factory = self.team_factory.clone();
        for team in self.team_queue.iter_mut() {
            Self::bind_inactive_team_handle(&team_factory, team);
        }
        let mut assigned: HashSet<ObjectId> = HashSet::new();
        for team in self.team_queue.iter().chain(self.team_ready_queue.iter()) {
            for order in &team.work_orders {
                assigned.extend(order.observed_unit_ids.iter().copied());
            }
        }
        let jobs: Vec<(usize, usize, String, Option<u32>, String, Vec3, bool, u32)> = self
            .team_queue
            .iter()
            .enumerate()
            .flat_map(|(ti, team)| {
                let home = self.team_home_or_base(&team.name);
                let dest_name = team.name.clone();
                let dest_id = team.team_id;
                let has_home = self
                    .team_factory
                    .lock()
                    .ok()
                    .and_then(|f| {
                        f.find_team_prototype(&team.name)
                            .map(|p| p.has_home_location())
                    })
                    .unwrap_or(false);
                team.work_orders
                    .iter()
                    .enumerate()
                    .filter_map(move |(oi, order)| {
                        // C++ queueSupplyTruck prepends the paid collector
                        // order and startTraining produces it through the
                        // SupplyCenter; the free SpawnBehavior starter is a
                        // default-team unit that must not be recruited into
                        // it (it is already ferrying for its center, and the
                        // paid order must complete only via real output).
                        // Combat work orders recruit map units as C++ does.
                        if !order.is_resource_gatherer
                            && order.num_completed < order.num_required
                            && order.factory_id.is_none()
                        {
                            Some((
                                ti,
                                oi,
                                dest_name.clone(),
                                dest_id,
                                order.template_name.clone(),
                                home,
                                has_home,
                                order.num_required - order.num_completed,
                            ))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut found: Vec<(usize, usize, ObjectId, Option<u32>, String, Vec3, bool)> = Vec::new();
        for (ti, oi, dest_name, dest_id, thing, home, has_home, need) in jobs {
            let mut got = 0u32;
            while got < need {
                let Some(unit_id) = self.try_to_recruit_excluding(
                    game_logic, &dest_name, &thing, home, max_dist, &assigned,
                ) else {
                    break;
                };
                assigned.insert(unit_id);
                found.push((ti, oi, unit_id, dest_id, dest_name.clone(), home, has_home));
                got = got.saturating_add(1);
            }
        }
        for (ti, oi, unit_id, dest_id, dest_name, home, has_home) in found {
            if let Some(order) = self
                .team_queue
                .get_mut(ti)
                .and_then(|t| t.work_orders.get_mut(oi))
            {
                order.num_completed = order.num_completed.saturating_add(1);
                order.observed_unit_ids.push(unit_id);
            }
            self.assign_host_unit_to_leftover_team(game_logic, unit_id, dest_id, &dest_name);
            // C++ AIPlayer.cpp:2670-2675 `aiMoveToPosition(&home, CMD_FROM_AI)`
            // / `aiIdle(CMD_FROM_AI)`. The AI-source move enters a temporary
            // move state without clearing a non-idle machine (AIUpdate.cpp:2864-2888);
            // the player path would stamp CMD_FROM_PLAYER and clear the machine.
            if has_home {
                game_logic.unit_command_ai_move_to(unit_id, home);
            } else {
                let _ = game_logic.unit_command_ai_idle_owned(unit_id);
            }
        }
    }
}
