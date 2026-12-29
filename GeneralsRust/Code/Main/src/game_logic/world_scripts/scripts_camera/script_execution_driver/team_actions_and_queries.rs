//! Team selection, membership, status, formation, and combat/movement script operations.
use super::*;
use crate::{lock_factory, read_or_recover};

impl HostScriptExecutionDriver<'_> {
    pub(super) fn drive_update_team_states(
        &mut self,
        runtime: &generals_sim::scripting::interpreter::ScriptInterpreter,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(engine) = self
            .interpreter
            .filter(|engine| std::ptr::eq(engine.interpreter(), runtime))
        else {
            return Some(Err(generals_sim::GameLogicError::Configuration(
                "Team-state phase requires the running interpreter's script executor".into(),
            )));
        };
        Some(
            self.world
                .update_owned_script_team_states_with_effects(engine, &mut self.ui),
        )
    }

    pub(super) fn drive_team_attack_named(
        &mut self,
        team: &str,
        target: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_team_attack_named(
            team,
            target,
            this_object.map(ObjectId),
            calling,
            condition,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_team_guard_area(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return Some(Ok(()));
        };
        Some(
            self.world
                .apply_owned_team_guard_area(team, &area, calling, condition),
        )
    }

    pub(super) fn drive_team_attack_team(
        &mut self,
        source: &str,
        target: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let force_normal = match self.choose_victim_uses_normal() {
            Ok(value) => value,
            Err(error) => return Some(Err(error)),
        };
        Some(self.world.apply_owned_team_attack_team(
            source,
            target,
            calling,
            condition,
            force_normal,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_team_attack_area(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_team_attack_area(
            team,
            area,
            current_player,
            calling,
            condition,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_team_capture_nearest_unowned_faction_unit(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if team == generals_sim::scripting::program::TEAM_THE_PLAYER && self.world.is_challenge_session()
        {
            let result = (|| {
                let Some(player_id) = self.world.local_player_id() else {
                    return Ok(());
                };
                let Some((team_id, roster)) =
                    self.world.resolve_owned_player_default_team(player_id)?
                else {
                    return Ok(());
                };
                self.world
                    .apply_owned_team_capture_nearest_roster(team_id, roster)
            })();
            return Some(result);
        }
        Some(
            self.world
                .apply_owned_team_capture_nearest_unowned(team, calling, condition),
        )
    }

    pub(super) fn drive_team_transfer(
        &mut self,
        team: &str,
        player: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(player) = self.script_player_id(player, current_player) else {
            return Some(Ok(()));
        };
        Some(self.world.apply_owned_team_transfer(
            team,
            player,
            calling,
            condition,
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_team_move_to_waypoint(
        &mut self,
        team: &str,
        waypoint: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if team == generals_sim::scripting::program::TEAM_THE_PLAYER && self.world.is_challenge_session()
        {
            let Some(player_id) = self.world.local_player_id() else {
                return Some(Err(generals_sim::GameLogicError::Configuration(
                    "challenge TeamMove has no receiving local Player".into(),
                )));
            };
            let members = match self.world.resolve_owned_player_default_team(player_id) {
                Ok(Some((_, members))) => members,
                Ok(None) => {
                    return Some(Err(generals_sim::GameLogicError::Configuration(
                        "challenge TeamMove has no admitted local default Team".into(),
                    )));
                }
                Err(error) => return Some(Err(error)),
            };
            return Some(
                self.world
                    .apply_owned_team_move_members_to_waypoint(&members, waypoint),
            );
        }
        Some(
            self.world
                .apply_owned_team_move_to_waypoint(team, waypoint, calling, condition),
        )
    }

    pub(super) fn drive_skirmish_attack_nearest_group(
        &mut self,
        team: &str,
        comparison: Option<generals_sim::scripting::program::ComparisonType>,
        value: i32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.apply_owned_skirmish_attack_nearest_group(
            team,
            comparison,
            value,
            calling,
            condition,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_skirmish_button_on_most_valuable(
        &mut self,
        team: &str,
        button: &str,
        range: f32,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let Some(interpreter) = self.interpreter else {
            return Some(Err(generals_sim::GameLogicError::Configuration(
                "Skirmish command-button action requires its receiving interpreter".into(),
            )));
        };
        Some(self.world.apply_owned_skirmish_button_on_most_valuable(
            team,
            button,
            range,
            calling,
            condition,
            interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_team_waypoint_complete(
        &self,
        team: &str,
        path: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        Self::evaluate_team_query(
            team,
            self.world
                .read_owned_script_team(team, calling, condition, |team| {
                    team.get_members().to_vec()
                }),
            |members| {
                ScriptOwnerQuery::Present(
                    members
                        .into_iter()
                        .filter_map(|id| self.world.host_object(ObjectId(id)))
                        .any(|object| {
                            object.has_ai_update_interface()
                                && object
                                    .motion
                                    .navigation
                                    .completed_waypoint_labels
                                    .iter()
                                    .any(|label| label == path)
                        }),
                )
            },
        )
    }

    pub(super) fn drive_team_for_sequence(
        &mut self,
        team: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        starting: bool,
    ) -> Option<generals_sim::GameLogicResult<Option<u32>>> {
        Some((|| {
            let Some((id, members)) =
                self.world.resolve_owned_script_team(team, calling, condition)?
            else {
                return Ok(None);
            };
            if starting {
                // ScriptActions.cpp:4746 forms an AIGroup and idles it before
                // append, so readiness and later group commands see this roster.
                let group = self.world.create_team_ai_group(&members);
                for member in self.world.ai_group_members(group) {
                    self.world.apply_owned_script_idle(member);
                }
            }
            Ok(Some(id))
        })())
    }

    pub(super) fn drive_create_reinforcements(
        &mut self,
        team: &str,
        waypoint: &str,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        self.world
            .host_script_create_reinforcement_team_with_effects(
                team,
                waypoint,
                self.interpreter,
                &mut self.ui,
            );
        Some(Ok(()))
    }

    pub(super) fn drive_merge_team(
        &mut self,
        source: &str,
        destination: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some(self.world.merge_owned_script_team_with_effects(
            source,
            destination,
            calling,
            condition,
            self.interpreter,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_condition_team_roster(
        &self,
        name: &str,
        calling: Option<u32>,
        contextual: Option<u32>,
    ) -> generals_sim::GameLogicResult<ScriptOwnerQuery<ScriptConditionTeam>> {
        let team = self
            .world
            .read_owned_script_team(name, calling, contextual, |team| ScriptConditionTeam {
                controller: team.get_controlling_player_id(),
                members: team.get_members().to_vec(),
            })?;
        Ok(team.map_or(ScriptOwnerQuery::Missing, ScriptOwnerQuery::Present))
    }

    pub(super) fn drive_script_team_id(
        &self,
        name: &str,
        calling: Option<u32>,
        context: Option<u32>,
    ) -> generals_sim::GameLogicResult<ScriptOwnerQuery<u32>> {
        let id = self.world.read_owned_script_team(name, calling, context, |team| team.get_id())?;
        Ok(id.map_or(ScriptOwnerQuery::Missing, ScriptOwnerQuery::Present))
    }

    pub(super) fn drive_team_instances(&self, name: &str) -> ScriptOwnerQuery<Vec<u32>> {
        let factory = lock_factory(&self.world.team_factory);
        if factory.find_team_prototype(name).is_none() {
            return ScriptOwnerQuery::Missing;
        }
        ScriptOwnerQuery::Present(
            factory
                .instances()
                .snapshot_for_prototype(name)
                .into_iter()
                .map(|team| read_or_recover(&team).get_id())
                .collect(),
        )
    }

    pub(super) fn drive_team_name(&self, id: u32) -> ScriptOwnerQuery<String> {
        let Some(team) = self.owned_team(id) else {
            return ScriptOwnerQuery::Missing;
        };
        let name = read_or_recover(&team).get_name().to_string();
        ScriptOwnerQuery::Present(name)
    }

    pub(super) fn drive_team_state(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<String> {
        Self::evaluate_team_query(
            name,
            self.world
                .read_owned_script_team(name, calling, condition, |team| team.get_id()),
            |id| {
                let Some(team) = self.owned_team(id) else {
                    return ScriptOwnerQuery::Missing;
                };
                ScriptOwnerQuery::Present(read_or_recover(&team).get_state().to_string())
            },
        )
    }

    pub(super) fn drive_set_team_state(
        &mut self,
        name: &str,
        state: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        Some((|| {
            let Some(id) = self
                .world
                .read_owned_script_team(name, calling, condition, |team| team.get_id())?
            else {
                return Ok(());
            };
            let Some(team) = self.owned_team(id) else {
                return Ok(());
            };
            team.write()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                .set_state(state.to_owned().into());
            Ok(())
        })())
    }

    pub(super) fn drive_condition_team_after(
        &self,
        name: &str,
        after: Option<u32>,
    ) -> ScriptOwnerQuery<Option<u32>> {
        let factory = lock_factory(&self.world.team_factory);
        if factory.find_team_prototype(name).is_none()
            || after.is_some_and(|id| {
                factory.instances().find_by_id(id).is_none_or(|team| {
                    read_or_recover(&team).get_name() != name
                })
            })
        {
            return ScriptOwnerQuery::Missing;
        }
        ScriptOwnerQuery::Present(factory.instances().condition_after(name, after))
    }

    pub(super) fn drive_team_current_player(&self, id: u32) -> ScriptOwnerQuery<Option<String>> {
        let Some(team) = self.owned_team(id) else {
            return ScriptOwnerQuery::Missing;
        };
        let owner = read_or_recover(&team).get_controlling_player_id();
        ScriptOwnerQuery::Present(
            owner
                .and_then(|id| self.world.roster.players.get(&id))
                .map(|player| Self::player_script_name(player).to_string()),
        )
    }

    pub(super) fn drive_team_contained(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        all: bool,
    ) -> ScriptOwnerQuery<bool> {
        Self::evaluate_team_query(
            name,
            self.world
                .read_owned_script_team(name, calling, condition, |team| {
                    team.get_members().to_vec()
                }),
            |members| {
                ScriptOwnerQuery::Present(generals_sim::scripting::world::script_team_is_contained(
                    members.into_iter().map(|id| {
                        self.world
                            .host_object(ObjectId(id))
                            .map(|object| object.transit.contained_by.is_some())
                    }),
                    all,
                ))
            },
        )
    }

    pub(super) fn drive_team_presence(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<ScriptTeamPresence> {
        Self::evaluate_team_query(
            name,
            self.world
                .read_owned_script_team(name, calling, condition, |team| {
                    (team.get_id(), team.get_members().to_vec())
                }),
            |(id, members)| {
                let Some(team) = self.owned_team(id) else {
                    return ScriptOwnerQuery::Missing;
                };
                let created = read_or_recover(&team).is_created();
                let has_objects = members.into_iter().any(|id| {
                    self.world.host_object(ObjectId(id)).is_some_and(|object| {
                        !Self::status(object).effectively_dead
                            && !object.is_kind_of(KindOf::Projectile)
                            && !object.is_kind_of(KindOf::Inert)
                            && !object.is_kind_of(KindOf::Mine)
                    })
                });
                ScriptOwnerQuery::Present(ScriptTeamPresence {
                    created,
                    has_objects,
                })
            },
        )
    }

    pub(super) fn drive_team_has_units(
        &self,
        name: &str,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> ScriptOwnerQuery<bool> {
        let contextual = name == generals_sim::scripting::program::THIS_TEAM
            || calling.or(condition).is_some_and(|id| {
                self.owned_team(id)
                    .is_some_and(|team| read_or_recover(&team).get_name().as_str() == name)
            });
        let has_units = |id| {
            let Some(team) = self.owned_team(id) else {
                return false;
            };
            read_or_recover(&team).get_members().iter().any(|&id| {
                self.world.host_object(ObjectId(id)).is_some_and(|object| {
                    !Self::status(object).effectively_dead
                        && !object.is_kind_of(KindOf::Structure)
                        && !object.is_kind_of(KindOf::Projectile)
                        && !object.is_kind_of(KindOf::Mine)
                })
            })
        };
        if contextual {
            Self::evaluate_team_query(
                name,
                self.world
                    .read_owned_script_team(name, calling, condition, |team| team.get_id()),
                |id| ScriptOwnerQuery::Present(has_units(id)),
            )
        } else {
            match self.team_instances(name) {
                ScriptOwnerQuery::Present(ids) => {
                    ScriptOwnerQuery::Present(ids.into_iter().any(has_units))
                }
                ScriptOwnerQuery::Missing => ScriptOwnerQuery::Missing,
                ScriptOwnerQuery::Unavailable => ScriptOwnerQuery::Unavailable,
            }
        }
    }

    pub(super) fn drive_team_status(&self, id: u32) -> ScriptOwnerQuery<ScriptTeamStatus> {
        let Some(team) = self.owned_team(id) else {
            return ScriptOwnerQuery::Missing;
        };
        let members = read_or_recover(&team).get_members().to_vec();
        let mut idle = true;
        let mut dead = true;
        for id in members {
            let Some(object) = self.world.host_object(ObjectId(id)) else {
                continue;
            };
            let status = Self::status(object);
            // CPP AIGroup.cpp3086/3151: non-AI members do not affect idle;
            // every admitted live member affects all-dead. Empty groups are both.
            idle &= !status.has_ai || status.idle || status.effectively_dead;
            dead &= status.effectively_dead;
        }
        ScriptOwnerQuery::Present(ScriptTeamStatus {
            has_group: true,
            idle,
            dead,
        })
    }
}
