//! CPP AIPlayer::checkReadyTeams (2729-2803), using canonical session teams.
use super::*;

use crate::{lock_factory, read_or_recover, write_or_recover};

impl GameLogic {
    fn ready_object_is_idle(&self, id: ObjectId) -> bool {
        self.host_object(id).is_some_and(|object| {
            object.has_ai_update_interface()
                && (object.ai_state() == AIState::Idle
                    || (matches!(
                        object.ai_state(),
                        AIState::GuardingArea | AIState::GuardingObject
                    ) && object.unit_ai_runtime.guard_phase()
                        == Some(generals_sim::object::ai::GuardPhase::Idle)))
        })
    }

    pub(crate) fn check_owned_ai_ready_teams(&mut self, player: u32) {
        // AIPlayer.cpp:2790 checks the controller, including during playback.
        let skirmish = AiWorldView::new(self).player_is_skirmish_ai(player);
        let mut index = 0;
        loop {
            let Some(node) = self
                .behavior.ai_manager
                .ai_players
                .get(&player)
                .and_then(|ai| ai.team_ready_queue.get(index))
                .cloned()
            else {
                return;
            };
            let team = node.team_id.and_then(|id| {
                lock_factory(&self.team_factory)
                    .instances()
                    .find_by_id(id)
            });
            // C++ always has m_team here. A stale reference cannot authorize
            // manufacturing another instance or executing a creation callback.
            let Some(team) = team else {
                index += 1;
                continue;
            };
            let members: Vec<ObjectId> = read_or_recover(&team)
                .get_members()
                .iter()
                .copied()
                .map(ObjectId)
                .collect();
            // A queued reinforcement may have changed teams or been
            // captured while the rest of its old squad was still forming.
            let reinforcement = node.reinforcement_id.filter(|id| {
                members.contains(id) && self.host_object(*id).is_some_and(|object| {
                    object.has_ai_update_interface() && self.object_owned_by_player(object, player)
                })
            });
            let (mut all_idle, any_idle) = if node.reinforcement {
                match reinforcement {
                    Some(id) => {
                        let idle = self.ready_object_is_idle(id);
                        (idle, idle)
                    }
                    None => (true, false),
                }
            } else {
                // Team::isIdle ignores effectively dead and non-AI members;
                // the independent anyIdle probe does not filter dead objects.
                (
                    members.iter().all(|id| {
                        self.host_object(*id).is_none_or(|object| {
                            !object.has_ai_update_interface()
                                || object.status.effectively_dead
                                || self.ready_object_is_idle(*id)
                        })
                    }),
                    members.iter().any(|id| self.ready_object_is_idle(*id)),
                )
            };
            let prototype = lock_factory(&self.team_factory).find_team_prototype(&node.name);
            if any_idle {
                if let Some(prototype) = prototype
                    .as_ref()
                    .filter(|prototype| prototype.get_execute_actions_on_create())
                {
                    let name = prototype.get_production_condition().to_string();
                    if self
                        .script_interpreter()
                        .and_then(|engine| engine.find_script_clone_by_name(&name))
                        .is_some_and(|script| script.get_action().is_some())
                    {
                        all_idle = true;
                    }
                }
            }
            // Original unsigned logic-frame deadline is strict, not >= and
            // not elapsed floating-point seconds.
            if node.frame_started.wrapping_add(60 * 30) < self.timing.frame {
                all_idle = true;
            }
            if !all_idle {
                index += 1;
                continue;
            }
            let Some(ai) = self.behavior.ai_manager.ai_players.get_mut(&player) else {
                return;
            };
            ai.team_ready_queue.remove(index);
            let ordinary = ai.ordinary_timing.is_some();
            ai.activity_count = ai.activity_count.saturating_add(1);
            if node.reinforcement {
                if let Some(id) = reinforcement {
                    AIPlayer::join_team_reinforcement_host(self, player, id, &members);
                }
            } else {
                write_or_recover(&team).set_active();
                if !ordinary && skirmish {
                    if let Some(engine) = self.script_interpreter() {
                        engine
                            .frame_mut()
                            .variables
                            .clear_team_flags(game_engine::common::game_common::MAX_PLAYER_COUNT);
                    }
                }
                // Team::updateState executes OnCreate at the subsequent script
                // phase. No script-name classification or immediate host order.
            }
            // C++ restarts the linked-list iterator after deleting its node.
            index = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, ThingTemplate};
    use gamelogic::scripting::engine::ScriptEngine;

    fn fixture() -> (GameLogic, ObjectId, u32) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "ReadyOwner", false));
        world.add_ai_opponent(1, Team::USA, AIDifficulty::Medium);
        let mut template = ThingTemplate::new("ReadyInfantry");
        template.add_kind_of(KindOf::Infantry);
        world.definitions.templates.insert(template.name.clone(), template);
        let unit = world
            .create_object_for_player("ReadyInfantry", 1, Vec3::ZERO)
            .unwrap();
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team_owned(
                "ReadyTeam".into(),
                "ReadyOwner".into(),
                false,
                None,
                Some(1),
            )
            .unwrap();
        let team = factory
            .create_inactive_team_with_owned_effects("ReadyTeam")
            .unwrap()
            .0;
        drop(factory);
        let id = {
            let mut team = team.write().unwrap();
            team.add_member(unit.0);
            team.get_id()
        };
        world.host_object_mut(unit).unwrap().identity.team_instance_name = "ReadyTeam".into();
        world.install_owned_script_engine(ScriptEngine::new_in_published_world().unwrap());
        let mut node = AITeamQueue::new("ReadyTeam".into(), Vec::new(), false, 100);
        node.team_id = Some(id);
        world
            .behavior.ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .team_ready_queue
            .push_back(node);
        (world, unit, id)
    }
    fn active(world: &GameLogic, id: u32) -> bool {
        world
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(id)
            .unwrap()
            .read()
            .unwrap()
            .is_active()
    }

    #[test]
    fn ready_deadline_is_strict_logic_frames_and_does_not_invent_host_orders() {
        let (mut world, unit, id) = fixture();
        world
            .host_object_mut(unit)
            .unwrap()
            .restore_ai_state(AIState::Moving);
        // A name alone is never permission to issue a Hunt order.
        let mut prototype = (*world
            .team_factory
            .lock()
            .unwrap()
            .find_team_prototype("ReadyTeam")
            .unwrap())
        .clone();
        prototype.set_script_on_create("HuntLikeNameWithoutScript".into());
        world
            .team_factory
            .lock()
            .unwrap()
            .replace_team_prototype(prototype);
        for frame in [1899, 1900] {
            world.timing.frame = frame;
            world.check_owned_ai_ready_teams(1);
            assert!(!active(&world, id));
            assert_eq!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.len(), 1);
        }
        world.timing.frame = 1901;
        world.check_owned_ai_ready_teams(1);
        assert!(active(&world, id));
        assert!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.is_empty());
        assert_eq!(world.host_object(unit).unwrap().ai_state(), AIState::Moving);
        assert_eq!(world.behavior.ai_manager.ai_players.len(), 1);
    }

    #[test]
    fn ready_team_reads_live_roster_and_ignores_dead_or_non_ai_members() {
        let (mut world, unit, id) = fixture();
        world
            .host_object_mut(unit)
            .unwrap()
            .restore_ai_state(AIState::Moving);
        world.host_object_mut(unit).unwrap().status.effectively_dead = true;
        world.timing.frame = 101;
        world.check_owned_ai_ready_teams(1);
        assert!(active(&world, id));
        assert!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.is_empty());
    }

    #[test]
    fn missing_ready_team_does_not_create_replacement_or_run_callback() {
        let (mut world, unit, _) = fixture();
        world
            .behavior.ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .team_ready_queue
            .front_mut()
            .unwrap()
            .team_id = Some(99_999);
        let before = world
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .snapshot_for_prototype("ReadyTeam")
            .len();
        world.timing.frame = 9999;
        world.check_owned_ai_ready_teams(1);
        assert_eq!(
            world
                .team_factory
                .lock()
                .unwrap()
                .instances()
                .snapshot_for_prototype("ReadyTeam")
                .len(),
            before
        );
        assert_eq!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.len(), 1);
        assert_eq!(world.host_object(unit).unwrap().ai_state(), AIState::Idle);
    }
    #[test]
    fn ready_reinforcement_joins_actual_team_order_without_activating_team() {
        let (mut world, leader, id) = fixture();
        world
            .host_object_mut(leader)
            .unwrap()
            .restore_ai_state(AIState::Moving);
        let reinforcement = world
            .create_object_for_player("ReadyInfantry", 1, Vec3::new(5.0, 0.0, 0.0))
            .unwrap();
        world
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(id)
            .unwrap()
            .write()
            .unwrap()
            .add_member(reinforcement.0);
        let node = world
            .behavior.ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .team_ready_queue
            .front_mut()
            .unwrap();
        node.reinforcement = true;
        node.reinforcement_id = Some(reinforcement);
        world.timing.frame = 101;
        world.check_owned_ai_ready_teams(1);
        assert_eq!(
            world.host_object(reinforcement).unwrap().ai_state(),
            AIState::Moving
        );
        assert!(!active(&world, id));
        assert!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.is_empty());
        assert_eq!(world.behavior.ai_manager.ai_players.len(), 1);
    }
    #[test]
    fn stale_reinforcement_cannot_give_or_receive_orders_after_capture_or_transfer() {
        let (mut world, leader, team) = fixture();
        world.add_player(Player::new(2, Team::USA, "Other", false));
        world.host_object_mut(leader).unwrap().restore_ai_state(AIState::Moving);
        let escort = world.create_object_for_player("ReadyInfantry", 1, Vec3::X).unwrap();
        let roster = world.team_factory.lock().unwrap().instances().find_by_id(team).unwrap();
        let mut node = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap()
            .team_ready_queue.pop_front().unwrap();
        node.reinforcement = true;
        node.reinforcement_id = Some(escort);
        for (leader_owner, escort_owner, still_member) in [(1, 1, false), (1, 2, true), (2, 1, true)] {
            if still_member {
                roster.write().unwrap().add_member(escort.0);
            }
            world.host_object_mut(leader).unwrap().owner_player_id = Some(leader_owner);
            world.host_object_mut(escort).unwrap().owner_player_id = Some(escort_owner);
            world.behavior.ai_manager.ai_players.get_mut(&1).unwrap().team_ready_queue.push_back(node.clone());
            world.check_owned_ai_ready_teams(1);
            assert!(world.behavior.ai_manager.ai_players[&1].team_ready_queue.is_empty());
            assert_eq!(world.host_object(escort).unwrap().ai_state(), AIState::Idle);
            assert!(world.host_object(escort).unwrap().motion.navigation.requested_destination.is_none());
        }
    }

    #[test]
    fn activation_runs_real_on_create_once_at_next_owned_script_tick() {
        use generals_sim::scripting::program::{
            Parameter, ParameterType, Script, ScriptAction, ScriptActionType, ScriptList,
        };
        let (mut world, unit, id) = fixture();
        let (mut peer, _, peer_id) = fixture();
        let mut prototype = (*world
            .team_factory
            .lock()
            .unwrap()
            .find_team_prototype("ReadyTeam")
            .unwrap())
        .clone();
        prototype.set_script_on_create("ActualCreate".into());
        world
            .team_factory
            .lock()
            .unwrap()
            .replace_team_prototype(prototype);
        // Existing instance copied its prototype scripts at construction, so
        // recreate the actual team after definitions are admitted.
        let deletion = world
            .team_factory
            .lock()
            .unwrap()
            .prepare_host_team_deletion(id)
            .unwrap();
        world
            .team_factory
            .lock()
            .unwrap()
            .finalize_host_team_deletion(deletion);
        let team = world
            .team_factory
            .lock()
            .unwrap()
            .create_inactive_team_with_owned_effects("ReadyTeam")
            .unwrap()
            .0;
        let id = {
            let mut team = team.write().unwrap();
            team.add_member(unit.0);
            team.get_id()
        };
        world
            .behavior.ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .team_ready_queue
            .front_mut()
            .unwrap()
            .team_id = Some(id);
        let mut action = ScriptAction::new(ScriptActionType::IncrementCounter);
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, 1))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Counter,
                "ActualCreateReceipt".into(),
            ))
            .unwrap();
        let mut script = Script::new();
        script.script_name = "ActualCreate".into();
        script.is_subroutine = true;
        let mut condition = generals_sim::scripting::program::OrCondition::new();
        condition.set_first_and_condition(Some(Box::new(generals_sim::scripting::program::Condition::new(
            generals_sim::scripting::program::ConditionType::ConditionTrue,
        ))));
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        world
            .with_owned_script_engine(|engine, _| {
                engine.set_script_list_for_player(0, Some(Box::new(list)))
            })
            .unwrap()
            .unwrap();
        world
            .script_interpreter()
            .unwrap()
            .frame_mut()
            .variables
            .set_counter("ActualCreateReceipt", 0)
            .unwrap();
        peer.script_interpreter()
            .unwrap()
            .frame_mut()
            .variables
            .set_counter("ActualCreateReceipt", 91)
            .unwrap();
        world.check_owned_ai_ready_teams(1);
        assert!(active(&world, id));
        assert_eq!(
            world
                .script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("ActualCreateReceipt")
                .unwrap()
                .value,
            0
        );
        world.behavior.ai_manager.ai_players.get_mut(&1).unwrap().is_active = false;
        world.scenario.scripts_loaded = true;
        world.update();
        assert_eq!(
            world
                .script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("ActualCreateReceipt")
                .unwrap()
                .value,
            1
        );
        world.update();
        assert_eq!(
            world
                .script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("ActualCreateReceipt")
                .unwrap()
                .value,
            1
        );
        assert_eq!(
            peer.script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("ActualCreateReceipt")
                .unwrap()
                .value,
            91
        );
        assert!(!active(&peer, peer_id));
    }
}
