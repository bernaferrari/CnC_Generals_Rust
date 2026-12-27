//! Leftover team instance queries, destruction/disband/purge, ready-team activation, reinforcement join, and `OnCreate` host orders.

use super::*;

use crate::lock_factory;

impl AITeamQueue {
    /// Check the live controller and team before acting on an old roster.
    pub(in super::super) fn still_controls(&self, world: &GameLogic, player: u32, id: ObjectId) -> bool {
        world.host_object(id).is_some_and(|obj| {
            world.object_owned_by_player(obj, player)
                && obj.team_instance_id.is_none_or(|current| Some(current) == self.team_id)
        })
    }
}

impl AIPlayer {
    /// C++ `AIPlayer::aiPreTeamDestroy(const Team *deletedTeam)`.
    /// Drop TeamInQueue entries whose `m_team` is the deleted instance.
    pub fn ai_pre_team_destroy(&mut self, deleted_team_id: Option<u32>, deleted_name: &str) {
        let keep = |q: &AITeamQueue| -> bool {
            if let (Some(qid), Some(did)) = (q.team_id, deleted_team_id) {
                // C++: team->m_team == deletedTeam
                return qid != did;
            }
            // Legacy unstamped notification only. A real deleted instance
            // cannot equal a null queue handle, even with the same name.
            if deleted_team_id.is_none() && q.team_id.is_none() && !deleted_name.is_empty() {
                return q.name != deleted_name;
            }
            true
        };
        self.team_queue.retain(keep);
        self.team_ready_queue.retain(keep);
    }

    pub(in super::super) fn team_instance_gone(&self, team_id: Option<u32>) -> bool {
        let Some(id) = team_id else {
            return false;
        };
        self.team_factory
            .lock()
            .ok()
            .map(|factory| factory.instances().find_by_id(id).is_none())
            .unwrap_or(false)
    }

    pub(in super::super) fn instance_member_ids(&self, team_id: Option<u32>) -> Vec<u32> {
        let Some(id) = team_id else {
            return Vec::new();
        };
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| factory.instances().find_by_id(id))
            .and_then(|arc| arc.read().ok().map(|tg| tg.get_members().to_vec()))
            .unwrap_or_default()
    }

    /// C++ `Team::hasAnyUnits` on one instance, using live host objects.
    pub(in super::super) fn instance_has_any_host_units(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_id: u32,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        self.instance_member_ids(Some(team_id))
            .into_iter()
            .any(|id| {
                game_logic.host_object(ObjectId(id)).is_some_and(|o| {
                    o.is_alive()
                        && !o.is_kind_of(KindOf::Structure)
                        && !o.is_kind_of(KindOf::Projectile)
                        && !o.is_kind_of(KindOf::Mine)
                })
            })
    }

    /// C++ `Team::countObjectsByThingTemplate` on one instance.
    pub(in super::super) fn instance_count_template(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_id: u32,
        template_name: &str,
    ) -> u32 {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(wanted) = game_logic.template(template_name) else {
            return 0;
        };
        self.instance_member_ids(Some(team_id))
            .into_iter()
            .filter(|&id| {
                game_logic
                    .host_object(ObjectId(id))
                    .is_some_and(|o| o.get_template().is_equivalent_to(wanted))
            })
            .count() as u32
    }

    pub(in super::super) fn instance_first_member_pos(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_id: u32,
    ) -> Option<Vec3> {
        let game_logic = &AiWorldView::new(game_logic);
        for id in self.instance_member_ids(Some(team_id)) {
            if let Some(obj) = game_logic.host_object(ObjectId(id)) {
                return Some(obj.get_position());
            }
        }
        None
    }

    pub(in super::super) fn prototype_is_singleton(&self, team_name: &str) -> bool {
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(team_name)
                    .map(|p| p.is_singleton())
            })
            .unwrap_or(false)
    }

    pub(in super::super) fn receiving_is_skirmish_ai(&self, source: &(impl AiReadSource + ?Sized)) -> bool {
        AiWorldView::new(source).player_is_skirmish_ai(self.player_id)
    }

    /// C++ `Object::setTeam` onto the destination leftover instance.
    pub(in super::super) fn assign_host_unit_to_team(
        &self,
        game_logic: &mut GameLogic,
        unit_id: ObjectId,
        dest_team_id: Option<u32>,
        dest_team_name: &str,
    ) {
        if let Ok(factory) = self.team_factory.lock() {
            for team in factory.instances().snapshot() {
                if let Ok(mut tg) = team.write() {
                    if dest_team_id != Some(tg.get_id()) {
                        tg.remove_member(unit_id.0);
                    }
                }
            }
            if let Some(id) = dest_team_id {
                if let Some(arc) = factory.instances().find_by_id(id) {
                    if let Ok(mut tg) = arc.write() {
                        tg.add_member(unit_id.0);
                    }
                }
            }
        }
        if let Some(obj) = game_logic.host_object_mut(unit_id) {
            obj.team_instance_name = dest_team_name.to_string();
            obj.team_instance_id = dest_team_id;
        }
    }

    pub(in super::super) fn disband_queued_team_with_owner(
        &mut self,
        game_logic: &mut GameLogic,
        team: &AITeamQueue,
        skirmish: bool,
        notify: &mut super::super::team_lifecycle::TeamDestroyObserver<'_>,
    ) {
        // The reinforcement request borrows an existing squad. Expiry
        // cancels the request alone, even when its factory was destroyed.
        if team.reinforcement { return; }
        let default_name =
            game_logic.default_host_team_instance_name(Some(self.player_id), self.team);
        // A work order remembers production, not subsequent transfer or
        // capture. Clean the old roster, but only move current members.
        let mut roster = self.instance_member_ids(team.team_id);
        roster.extend(team.work_orders.iter().flat_map(|order| {
            order.observed_unit_ids.iter().map(|id| id.0)
        }));
        roster.sort_unstable();
        roster.dedup();
        let members: Vec<_> = roster.iter().copied().map(ObjectId)
            .filter(|&id| team.still_controls(game_logic, self.player_id, id))
            .collect();

        let Some(src_id) = team.team_id else {
            for &id in &members {
                if let Some(obj) = game_logic.host_object_mut(id) {
                    obj.team_instance_name = default_name.clone();
                }
            }
            if skirmish {
                if let Some(engine) = game_logic.script_interpreter() {
                    engine
                        .frame_mut()
                        .variables
                        .clear_team_flags(game_engine::common::game_common::MAX_PLAYER_COUNT);
                }
            }
            return;
        };
        let default_arc = lock_factory(&self.team_factory)
            .instances()
            .first_for_prototype(&default_name);
        let default_id = default_arc
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|tg| tg.get_id()));
        if default_id == Some(src_id) {
            return;
        }
        if let Some(default_arc) = default_arc {
            if let Ok(mut dg) = default_arc.write() {
                for id in &members {
                    dg.add_member(id.0);
                }
            }
        }
        for id in members {
            if let Some(obj) = game_logic.host_object_mut(id) {
                obj.team_instance_name = default_name.clone();
                obj.team_instance_id = default_id;
            }
        }
        if let Ok(factory) = self.team_factory.lock() {
            if let Some(src) = factory.instances().find_by_id(src_id) {
                if let Ok(mut sg) = src.write() {
                    for id in roster {
                        sg.remove_member(id);
                    }
                }
            }
        }
        if !self.prototype_is_singleton(&team.name) {
            game_logic.delete_ai_team_owned(self, src_id, notify);
        }
        if skirmish {
            if let Some(engine) = game_logic.script_interpreter() {
                engine
                    .frame_mut()
                    .variables
                    .clear_team_flags(game_engine::common::game_common::MAX_PLAYER_COUNT);
            }
        }
    }

    pub(in super::super) fn queue_team_members_wiped(
        game_logic: &(impl AiReadSource + ?Sized),
        team: &AITeamQueue,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let mut any = false;
        for order in &team.work_orders {
            for &id in &order.observed_unit_ids {
                any = true;
                if game_logic.host_object(id).is_some_and(|o| o.is_alive()) {
                    return false;
                }
            }
        }
        any
    }

    /// C++ Team::~Team → Player::preTeamDestroy: free the AI slot immediately.
    pub(in super::super) fn purge_destroyed_or_wiped_queued_teams(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        let mut doomed: Vec<(Option<u32>, String)> = Vec::new();
        for team in self.team_ready_queue.iter() {
            if self.team_instance_gone(team.team_id)
                || Self::queue_team_members_wiped(game_logic, team)
            {
                doomed.push((team.team_id, team.name.clone()));
            }
        }
        for team in self.team_queue.iter() {
            if self.team_instance_gone(team.team_id)
                || ((team.completed || team.is_all_built())
                    && Self::queue_team_members_wiped(game_logic, team))
            {
                doomed.push((team.team_id, team.name.clone()));
            }
        }
        for (id, name) in doomed {
            self.ai_pre_team_destroy(id, &name);
        }
    }

    /// C++ `TeamInQueue::m_team = TheTeamFactory->createInactiveTeam(...)`.
    pub(in super::super) fn bind_inactive_team_handle(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        team: &mut AITeamQueue,
    ) {
        if team.team_id.is_some() {
            return;
        }
        team.team_id = team_factory
            .lock()
            .ok()
            .and_then(|mut factory| factory.create_inactive_team(&team.name))
            .and_then(|arc| arc.read().ok().map(|t| t.get_id()));
    }

    /// C++ `AIPlayer::checkReadyTeams` (`AIPlayer.cpp:2729-2803`).
    pub(in super::super) fn check_ready_teams(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        const READY_TEAM_FORCE_SECONDS: f32 = 60.0;
        let mut i = 0;
        while i < self.team_ready_queue.len() {
            let time_expired = {
                let started =
                    self.team_ready_queue[i].frame_started as f32 / LOGIC_FRAMES_PER_SECOND;
                current_time - started >= READY_TEAM_FORCE_SECONDS
            };
            let (mut all_idle, mut any_idle) = (true, false);
            if self.team_ready_queue[i].reinforcement {
                // C++ AIPlayer.cpp:2740-2745 — only the reinforcement object.
                if let Some(obj_id) = self.team_ready_queue[i].reinforcement_id {
                    if let Some(obj) = game_logic.host_object(obj_id) {
                        let idle = obj.is_alive() && obj.ai_state() == AIState::Idle;
                        all_idle = idle;
                        any_idle = idle;
                    }
                }
            } else {
                let member_ids: Vec<ObjectId> = self.team_ready_queue[i]
                    .work_orders
                    .iter()
                    .flat_map(|order| order.observed_unit_ids.iter().copied())
                    .collect();
                if member_ids.is_empty() {
                    all_idle = false;
                } else {
                    for id in &member_ids {
                        // C++ guard-at-post settles into AIGuardMachine's
                        // AI_GUARD_IDLE ("Wait till something shows up to
                        // attack", AIGuard.h:33) — behaviorally idle for
                        // checkReadyTeams readiness, so the team activates and
                        // its setActive counts as player activity.
                        let idle = game_logic
                            .host_object(*id)
                            .map(|o| {
                                o.is_alive()
                                    && matches!(
                                        o.ai_state(),
                                        AIState::Idle
                                            | AIState::GuardingArea
                                            | AIState::GuardingObject
                                    )
                            })
                            .unwrap_or(false);
                        if idle {
                            any_idle = true;
                        } else {
                            all_idle = false;
                        }
                    }
                }
            }
            // C++ AIPlayer.cpp:2755-2761 — anyIdle shortcut only when
            // ExecutesActionsOnCreate and ProductionCondition has an Action.
            if any_idle && self.team_ready_queue[i].execute_actions {
                if self.production_condition_has_action(&self.team_ready_queue[i].name, game_logic)
                {
                    all_idle = true;
                }
            }
            if time_expired {
                all_idle = true;
            }
            if !all_idle {
                i += 1;
                continue;
            }
            let mut team = self.team_ready_queue.remove(i).expect("ready idx");
            team.sent_to_start_location = true;
            team.activated = true;
            team.completed = true;
            // C++ Team::setActive() → m_created; OnCreate Hunt/Guard/AttackMove
            // scripts run for this team's members only (not the whole army).
            self.activate_ready_team(game_logic, &team, current_time);
            log::debug!(
                "AI Player {} activated ready team: {}",
                self.player_id,
                team.name
            );
        }
    }

    /// C++ `Team::setActive` + OnCreate + `joinTeam` / `clearTeamFlags`.
    /// Host orders come from the OnCreate script, never a forced AttackMove.
    pub(in super::super) fn activate_ready_team(
        &mut self,
        game_logic: &mut GameLogic,
        team: &AITeamQueue,
        current_time: f32,
    ) {
        let members: Vec<ObjectId> = team
            .work_orders
            .iter()
            .flat_map(|order| order.observed_unit_ids.iter().copied())
            .filter(|&id| game_logic.host_object(id).is_some_and(|o| {
                o.is_alive() && game_logic.object_owned_by_player(o, self.player_id)
            }))
            .collect();

        let mut activated_id = None;
        if let Ok(mut factory) = self.team_factory.lock() {
            let team_arc = factory
                .instances()
                .first_for_prototype(&team.name)
                .or_else(|| factory.create_inactive_team(&team.name));
            if let Some(team_arc) = team_arc {
                if let Ok(mut tg) = team_arc.write() {
                    for id in &members {
                        tg.add_member(id.0);
                    }
                    tg.set_active();
                    activated_id = Some(tg.get_id());
                }
            }
        }
        // C++ members already carry m_team for this instance (Object::setTeam).
        if let Some(id) = activated_id {
            for member in &members {
                if let Some(obj) = game_logic.host_object_mut(*member) {
                    obj.team_instance_id = Some(id);
                }
            }
        }

        let on_create = self
            .team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(&team.name)
                    .map(|proto| proto.get_script_on_create().to_string())
            })
            .unwrap_or_default();
        // C++ AIPlayer.cpp:2788-2792 only Team::setActive. OnCreate runs once
        // from Team::updateState on the next ScriptEngine tick.

        if team.reinforcement {
            if let Some(obj_id) = team.reinforcement_id {
                Self::join_team_reinforcement_host(game_logic, self.player_id, obj_id, &members);
            }
        } else {
            if let Some(engine) = game_logic.script_interpreter() {
                engine
                    .frame_mut()
                    .variables
                    .clear_team_flags(game_engine::common::game_common::MAX_PLAYER_COUNT);
            }
            self.apply_on_create_host_orders(game_logic, &members, &on_create, current_time);
        }
        self.activity_count = self.activity_count.saturating_add(1);
    }

    /// C++ `AIUpdateInterface::joinTeam` (`AIUpdate.cpp:2516`) — copy a
    /// teammate's current order. Reinforcements never invent AttackMove.
    pub(in super::super) fn join_team_reinforcement_host(
        game_logic: &mut GameLogic,
        player: u32,
        obj_id: ObjectId,
        members: &[ObjectId],
    ) {
        // A captured reinforcement must neither receive our orders nor
        // act as a leader whose target or location we can still read.
        let ours = |id| game_logic.host_object(id).is_some_and(|o| {
            o.is_alive() && o.is_mobile() && game_logic.object_owned_by_player(o, player)
        });
        if !ours(obj_id) {
            return;
        }
        let Some(other_id) = members.iter().copied().find(|&id| id != obj_id && ours(id)) else {
            return;
        };
        let (other_idle, other_pos, other_state, other_target) =
            match game_logic.host_object(other_id) {
                Some(other) => (
                    other.ai_state() == AIState::Idle,
                    other.get_position(),
                    other.ai_state().clone(),
                    other.target,
                ),
                None => return,
            };
        if other_idle {
            if let Some(unit) = game_logic.host_object_mut(obj_id) {
                unit.is_final_goal = true;
            }
            if game_logic.assign_unit_path(obj_id, other_pos, &[]) {
                let _ = game_logic.set_ai_state_decision_aware_for_ai(obj_id, AIState::Moving);
            } else if let Some(unit) = game_logic.objects.get_mut(&obj_id) {
                unit.move_to(
                    other_pos,
                    game_logic.frame,
                    &mut game_logic.movement_events.writer(game_logic.frame),
                    &mut crate::game_logic::ObjectAudio::queue(&mut game_logic.queued_audio_events),
                );
                let _ = game_logic.set_ai_state_decision_aware_for_ai(obj_id, AIState::Moving);
            }
            return;
        }
        if let Some(unit) = game_logic.host_object_mut(obj_id) {
            unit.target = other_target;
        }
        let _ = game_logic.set_ai_state_decision_aware_for_ai(obj_id, other_state);
    }

    /// Apply leftover OnCreate script intent to live host members.
    /// C++ `checkReadyTeams` only `setActive`; Hunt/Guard/AttackMove come
    /// from the team's OnCreate script actions.
    pub(in super::super) fn apply_on_create_host_orders(
        &mut self,
        game_logic: &mut GameLogic,
        members: &[ObjectId],
        on_create: &str,
        current_time: f32,
    ) {
        if members.is_empty() {
            return;
        }
        match Self::classify_on_create_script_with_interpreter(
            on_create,
            game_logic.script_interpreter(),
        ) {
            OnCreateIntent::Hunt => self.hunt_units(game_logic, members),
            OnCreateIntent::HuntWithCommandButton => {
                self.hunt_units_with_command_button(game_logic, members, on_create)
            }
            OnCreateIntent::Guard => self.guard_units(game_logic, members),
            OnCreateIntent::AttackMove => self.attack_move_units(game_logic, members, current_time),
            OnCreateIntent::None => {}
        }
    }

    #[cfg(test)]
    pub(in super::super) fn classify_on_create_script(on_create: &str) -> OnCreateIntent {
        Self::classify_on_create_script_with_interpreter(on_create, None)
    }

    pub(in super::super) fn classify_on_create_script_with_interpreter(
        on_create: &str,
        engine: Option<&generals_sim::scripting::interpreter::ScriptInterpreter>,
    ) -> OnCreateIntent {
        if on_create.is_empty() || on_create == "<none>" {
            return OnCreateIntent::None;
        }
        use generals_sim::scripting::program::ScriptActionType;
        if let Some(e) = engine {
            if let Some(script) = e.find_script_clone_by_name(on_create) {
                let mut act = script.get_action();
                while let Some(a) = act {
                    match a.get_action_type() {
                        ScriptActionType::TeamHunt
                        | ScriptActionType::NamedHunt
                        | ScriptActionType::PlayerHunt => {
                            return OnCreateIntent::Hunt;
                        }
                        ScriptActionType::TeamHuntWithCommandButton => {
                            // C++ doTeamHuntWithCommandButton arms
                            // CommandButtonHuntUpdate, not groupHunt.
                            return OnCreateIntent::HuntWithCommandButton;
                        }
                        ScriptActionType::TeamGuard | ScriptActionType::NamedGuard => {
                            return OnCreateIntent::Guard;
                        }
                        ScriptActionType::TeamGuardArea
                        | ScriptActionType::TeamGuardPosition
                        | ScriptActionType::TeamGuardObject
                        | ScriptActionType::TeamGuardSupplyCenter
                        | ScriptActionType::TeamGuardInTunnelNetwork => {
                            // Leftover run_script queues the scripted anchor.
                            // Do not collapse to guard-at-current-position.
                            return OnCreateIntent::None;
                        }
                        ScriptActionType::TeamAttackArea
                        | ScriptActionType::TeamAttackTeam
                        | ScriptActionType::TeamAttackNamed => {
                            return OnCreateIntent::AttackMove;
                        }
                        _ => {}
                    }
                    act = a.get_next();
                }
            }
        }
        let n = on_create.to_ascii_lowercase();
        if n.contains("guardposition")
            || n.contains("guard_position")
            || n.contains("guardobject")
            || n.contains("guard_object")
            || n.contains("guardarea")
            || n.contains("guard_area")
            || n.contains("tunnel")
            || n.contains("supplycenter")
            || n.contains("supply_center")
        {
            OnCreateIntent::None
        } else if n.contains("guard") {
            OnCreateIntent::Guard
        } else if n.contains("attackmove") || n.contains("attack_move") || n.contains("team_attack")
        {
            OnCreateIntent::AttackMove
        } else if n.contains("huntwithcommand")
            || n.contains("hunt_with_command")
            || (n.contains("hunt") && n.contains("command"))
        {
            OnCreateIntent::HuntWithCommandButton
        } else if n.contains("hunt") {
            OnCreateIntent::Hunt
        } else {
            OnCreateIntent::None
        }
    }

    /// C++ `AIGroup::groupHunt` (`ScriptActions::doTeamHunt`).
    pub(in super::super) fn hunt_units(&mut self, game_logic: &mut GameLogic, units: &[ObjectId]) {
        // C++ AIGroup::groupHunt: every member with AIUpdateInterface → aiHunt.
        // No can_move / Immobile / Structure gate.
        for &unit_id in units {
            let alive = game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.is_alive());
            if alive {
                let _ = game_logic.unit_command_patrol(unit_id);
            }
        }
    }

    /// C++ `ScriptActions::doTeamHuntWithCommandButton` — arm CommandButtonHuntUpdate.
    pub(in super::super) fn hunt_units_with_command_button(
        &mut self,
        game_logic: &mut GameLogic,
        units: &[ObjectId],
        on_create: &str,
    ) {
        let button =
            Self::on_create_command_button_name(on_create, game_logic.script_interpreter());
        for &unit_id in units {
            if game_logic.unit_can_team_hunt_with_command_button(unit_id, button.as_deref()) {
                let _ = game_logic.start_command_button_hunt_named(unit_id, button.as_deref());
            }
        }
    }

    pub(in super::super) fn on_create_command_button_name(
        on_create: &str,
        engine: Option<&generals_sim::scripting::interpreter::ScriptInterpreter>,
    ) -> Option<String> {
        use generals_sim::scripting::program::ScriptActionType;
        let e = engine?;
        let script = e.find_script_clone_by_name(on_create)?;
        let mut act = script.get_action();
        while let Some(a) = act {
            if a.get_action_type() == ScriptActionType::TeamHuntWithCommandButton {
                if let Some(name) = a.get_parameter(1).map(|p| p.get_string().to_string()) {
                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
            act = a.get_next();
        }
        None
    }

    /// C++ `ScriptActions::doTeamGuard` — guard at current positions.
    pub(in super::super) fn guard_units(&mut self, game_logic: &mut GameLogic, units: &[ObjectId]) {
        for &unit_id in units {
            let pos = game_logic.host_object(unit_id).and_then(|u| {
                game_logic
                    .host_unit_can_guard(unit_id)
                    .then_some(u.get_position())
            });
            if let Some(pos) = pos {
                let _ = game_logic.unit_command_guard_position(unit_id, pos);
            }
        }
    }
}
