//! CPP ScriptEngine5573 -> Player::updateTeamStates -> Team::updateState.
use super::*;
use generals_sim::scripting::team_scripts::{TeamStateObservation, TeamStateStep};
use generals_sim::team_destruction::{
    EmptyTeamInstanceFacts, EmptyTeamSweepHost, execute_empty_team_sweep,
};

/// Owning-world adapter for the sim-owned empty-team scan. Instance updates
/// above remain host/script work; only the filter/restart/deletion order is
/// extracted here.
struct OwnedEmptyTeamSweepHost<'w, 'e> {
    world: &'w mut GameLogic,
    execution: crate::game_logic::ScriptExecution<'e>,
}

impl EmptyTeamSweepHost for OwnedEmptyTeamSweepHost<'_, '_> {
    fn prototype_instance_order(&mut self, prototype: &str) -> Vec<u32> {
        let factory = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        factory
            .instances()
            .snapshot_for_prototype(prototype)
            .into_iter()
            .map(|team| {
                team.read()
                    .unwrap_or_else(|error| error.into_inner())
                    .get_id()
            })
            .collect()
    }

    fn empty_team_facts(&mut self, team_id: u32) -> Option<EmptyTeamInstanceFacts> {
        let factory = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let team = factory.instances().find_by_id(team_id)?;
        let (empty, active, controller) = {
            let team = team.read().unwrap_or_else(|error| error.into_inner());
            (
                team.get_members().is_empty(),
                team.is_active(),
                team.get_controlling_player_id(),
            )
        };
        drop(factory);
        // Only an empty active team can be eligible for empty-team deletion;
        // skip the controller-default check on all populated or inactive teams.
        let controller_default = if empty && active {
            controller.and_then(|player| self.world.host_default_team_id(player)) == Some(team_id)
        } else {
            false
        };
        Some(EmptyTeamInstanceFacts {
            empty,
            active,
            controller_default,
        })
    }

    fn delete_empty_team(&mut self, team: u32) -> generals_sim::GameLogicResult<bool> {
        Ok(self
            .world
            .delete_canonical_ai_team_with_interpreter(team, self.execution.interpreter()))
    }
}

impl GameLogic {
    /// Execute one Player::update generic Team-script phase with this match's
    /// interpreter, factory and synchronous script driver.
    pub(crate) fn update_owned_team_generic_scripts_for_player_with_effects(
        &mut self,
        player_id: u32,
        engine: crate::game_logic::ScriptExecution<'_>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.get_player(player_id).is_none() {
            return Ok(());
        }
        let team_factory = self.team_factory.clone();
        let mut driver = super::script_execution_driver::HostScriptExecutionDriver::with_effects(
            self,
            engine,
            ui.reborrow(),
        );
        driver.with_script_program(|runtime, frame, program| {
            runtime.run_generic_team_scripts(player_id, frame, &team_factory, program)
        })
    }

    /// Run a Team script with this session's interpreter and calling context
    /// after the Team borrow has ended.
    pub(crate) fn run_owned_team_script_with_effects_checked(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        name: &str,
        team_id: u32,
        player_id: Option<u32>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let player_name = player_id.and_then(|id| {
            self.get_player(id)
                .map(|player| player.map_side.map_player_name.clone())
        });
        let mut driver = super::script_execution_driver::HostScriptExecutionDriver::with_effects(
            self,
            engine,
            ui.reborrow(),
        );
        driver.with_script_program(|runtime, frame, program| {
            runtime.run_team_subroutine(name, Some(team_id), player_name.as_deref(), frame, program)
        })?;
        Ok(())
    }

    fn observe_owned_team_state(
        &self,
        members: &[u32],
        needs_enemy_sighting: bool,
    ) -> TeamStateObservation {
        let mut observation = TeamStateObservation {
            member_count: members.len() as i32,
            all_ai_idle: true,
            ..Default::default()
        };
        for id in members {
            let Some(object) = self.host_object(ObjectId(*id)) else {
                continue;
            };
            if object.status.effectively_dead {
                continue;
            }
            observation.live_count += 1;
            observation.any_live_member = true;
            if object.has_ai_update_interface() {
                observation.any_live_ai = true;
                observation.all_ai_idle &= object.ai_state() == AIState::Idle
                    || (matches!(
                        object.ai_state(),
                        AIState::GuardingArea | AIState::GuardingObject
                    ) && object.unit_ai_runtime.guard_phase()
                        == Some(generals_sim::object::ai::GuardPhase::Idle));
            }
            if needs_enemy_sighting && !observation.enemy_sighted {
                let position = object.get_position();
                let radius_sq = object.vision_range * object.vision_range;
                observation.enemy_sighted =
                    self.host_objects()
                        .registered()
                        .any(|(&candidate_id, candidate)| {
                            if candidate_id.0 == *id
                                || !candidate.is_alive()
                                || candidate.status.effectively_dead
                                || candidate.status.off_map != object.status.off_map
                                || self.script_sighting_relationship(object, candidate)
                                    != game_engine::common::game_common::Relationship::Enemies
                            {
                                return false;
                            }
                            let delta = candidate.get_position() - position;
                            delta.x * delta.x + delta.z * delta.z < radius_sq
                        });
            }
        }
        observation
    }

    pub(crate) fn update_owned_script_team_states_with_effects(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // CPP PlayerList executes numeric slots, each player's prototype list
        // retains admission order, and each prototype visits its live instances.
        let mut players_stack = [0u32; 16];
        let mut players_heap = Vec::new();
        let players: &[u32] = if self.get_players().len() <= players_stack.len() {
            let mut n = 0usize;
            for &id in self.get_players().keys() {
                players_stack[n] = id;
                n += 1;
            }
            players_stack[..n].sort_unstable();
            &players_stack[..n]
        } else {
            players_heap.extend(self.get_players().keys().copied());
            players_heap.sort_unstable();
            &players_heap
        };
        // PlayerList slot 0 is the neutral player: prototypes admitted without
        // a controller (empty owner) belong to it and update first.
        for owner in std::iter::once(None).chain(players.iter().copied().map(Some)) {
            // Fast single-lock collection of prototypes that currently have at
            // least one live instance, along with their admission-order indices.
            // If no callback creates a new team (`admission_epoch` unchanged),
            // we skip all empty prototypes without cloning their Arcs or
            // re-acquiring the factory lock for each of them.
            let (mut live_prototypes, mut initial_epoch) = {
                let factory = self
                    .team_factory
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                let mut live: Vec<(usize, std::sync::Arc<generals_sim::team::TeamPrototype>)> =
                    Vec::new();
                let mut ordinal = 0usize;
                factory.visit_owned_prototype_names(owner, |name| {
                    if factory.instances().condition_after(name, None).is_some() {
                        if let Some(proto) = factory.find_team_prototype(name) {
                            live.push((ordinal, proto));
                        }
                    }
                    ordinal += 1;
                    true
                });
                if live.is_empty() {
                    continue;
                }
                (live, factory.instances().admission_epoch())
            };
            let mut next_live_idx = 0usize;
            while next_live_idx < live_prototypes.len() {
                let (current_ordinal, prototype) = live_prototypes[next_live_idx].clone();
                next_live_idx += 1;
                let name = prototype.get_name().as_str();
                let mut cursor = self
                    .team_factory
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .instances()
                    .condition_after(name, None);
                if cursor.is_none() {
                    continue;
                }
                while let Some(id) = cursor {
                    let (team, successor) = {
                        let factory = self
                            .team_factory
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        let Some(team) = factory.instances().find_by_id(id) else {
                            break;
                        };
                        let successor = factory.instances().condition_after(name, Some(id));
                        (team, successor)
                    };
                    let mut step = TeamStateStep::default();
                    while step != TeamStateStep::Done {
                        let (members, needs_enemy_sighting) = {
                            let team = team.read().unwrap_or_else(|error| error.into_inner());
                            (
                                team.get_members().to_vec(),
                                team.needs_enemy_sighting_observation(&step),
                            )
                        };
                        let observation =
                            self.observe_owned_team_state(&members, needs_enemy_sighting);
                        let callback = {
                            let mut team = team.write().unwrap_or_else(|error| error.into_inner());
                            team.advance_owned_state(&mut step, observation)
                                .map(|name| (name, team.get_controlling_player_id()))
                        };
                        if let Some((cb_name, controller)) = callback {
                            self.run_owned_team_script_with_effects_checked(
                                engine, &cb_name, id, controller, ui,
                            )?;
                            let current = self
                                .team_factory
                                .lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .instances()
                                .find_by_id(id);
                            if !current.is_some_and(|current| Arc::ptr_eq(&current, &team)) {
                                break;
                            }
                        }
                    }
                    let factory = self
                        .team_factory
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    cursor = if factory.instances().find_by_id(id).is_some() {
                        factory.instances().condition_after(name, Some(id))
                    } else {
                        successor.filter(|id| factory.instances().find_by_id(*id).is_some())
                    };
                }
                // TeamPrototype::updateState removes empty active non-singletons,
                // restarting after each synchronous deletion notification.
                if !prototype.is_singleton() {
                    let mut sweep = OwnedEmptyTeamSweepHost {
                        world: &mut *self,
                        execution: engine,
                    };
                    execute_empty_team_sweep(name, false, &mut sweep)?;
                }
                // If a callback admitted a new team instance, refresh the
                // remaining live prototypes strictly after `current_ordinal` in
                // exact admission order.
                let refreshed = {
                    let factory = self
                        .team_factory
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    let cur_epoch = factory.instances().admission_epoch();
                    if cur_epoch != initial_epoch {
                        initial_epoch = cur_epoch;
                        let mut tail = Vec::new();
                        let mut ordinal = 0usize;
                        factory.visit_owned_prototype_names(owner, |proto_name| {
                            if ordinal > current_ordinal
                                && factory.instances().condition_after(proto_name, None).is_some()
                            {
                                if let Some(proto) = factory.find_team_prototype(proto_name) {
                                    tail.push((ordinal, proto));
                                }
                            }
                            ordinal += 1;
                            true
                        });
                        Some(tail)
                    } else {
                        None
                    }
                };
                if let Some(tail) = refreshed {
                    live_prototypes = tail;
                    next_live_idx = 0;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "owned_team_observation_tests.rs"]
mod owned_team_observation_tests;
