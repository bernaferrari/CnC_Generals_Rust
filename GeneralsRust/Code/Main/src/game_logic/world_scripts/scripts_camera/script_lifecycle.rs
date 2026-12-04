//! CPP Team2223/2414: evacuation precedes a fresh canonical roster walk.
use super::*;
use generals_sim::scripting::lifecycle_actions::LifecycleAction;

struct LifecycleNeutralTransfer {
    player: Option<u32>,
    default_name: String,
    destination: std::sync::Arc<std::sync::RwLock<gamelogic::team::Team>>,
    destination_id: u32,
}

struct OwnedTeamLifecycleHost<'w, 's, 'e> {
    world: &'w mut GameLogic,
    team_id: u32,
    team_name: String,
    beacon: Option<String>,
    neutral: Option<LifecycleNeutralTransfer>,
    interpreter: Option<crate::game_logic::ScriptExecution<'s>>,
    effects: &'w mut crate::game_logic::ScriptPresentationEffects<'e>,
}

impl generals_sim::team_lifecycle::TeamLifecycleHost for OwnedTeamLifecycleHost<'_, '_, '_> {
    fn roster_members(&mut self) -> Vec<u32> {
        let factory = self
            .world
            .team_factory
            .lock()
            .expect("owned lifecycle roster");
        let Some(team) = factory.instances().find_by_id(self.team_id) else {
            return Vec::new();
        };
        team.read()
            .expect("owned lifecycle roster read")
            .get_members()
            .to_vec()
    }

    fn member_facts(
        &mut self,
        object_id: u32,
    ) -> Option<generals_sim::team_lifecycle::TeamLifecycleMemberFacts> {
        let object = self.world.host_object(ObjectId(object_id))?;
        Some(generals_sim::team_lifecycle::TeamLifecycleMemberFacts {
            destroyed: object.status.destroyed,
            effectively_dead: object.status.effectively_dead,
            occupied: !object.contained_units().is_empty(),
            beacon: self
                .beacon
                .as_ref()
                .and_then(|name| self.world.templates.get(name))
                .is_some_and(|template| object.get_template().is_equivalent_to(template)),
            tech_building: object.is_kind_of(KindOf::TechBuilding),
            same_team: object.team_instance_id == Some(self.team_id),
        })
    }

    fn evacuate_container(&mut self, object_id: u32) -> generals_sim::GameLogicResult<()> {
        self.world.evacuate_container_now_with_effects(
            ObjectId(object_id),
            false,
            self.effects,
        )?;
        Ok(())
    }

    fn destroy_object(&mut self, object_id: u32) -> generals_sim::GameLogicResult<()> {
        self.world
            .destroy_object_with_effects(ObjectId(object_id), self.effects)
    }

    fn transfer_to_neutral(&mut self, object_id: u32) -> generals_sim::GameLogicResult<()> {
        let Some(neutral) = &self.neutral else {
            return Ok(());
        };
        let source = self
            .world
            .team_factory
            .lock()
            .expect("owned lifecycle transfer source")
            .instances()
            .find_by_id(self.team_id);
        if let Some((object, ownership_events, partition)) = self
            .world
            .host_object_ownership_partition_mut(ObjectId(object_id))
        {
            object.set_team_and_owner_with_partition_owner(
                Team::Neutral,
                neutral.player,
                ownership_events,
                partition,
            );
            object.team_instance_name = neutral.default_name.clone();
            object.team_instance_id = Some(neutral.destination_id);
        }
        if let Some(source) = source {
            source
                .write()
                .expect("owned lifecycle transfer source roster")
                .remove_member(object_id);
        }
        neutral
            .destination
            .write()
            .expect("neutral lifecycle destination roster")
            .add_member(object_id);
        Ok(())
    }

    fn kill_object(&mut self, object_id: u32) -> generals_sim::GameLogicResult<()> {
        self.world.host_script_damage_with_interpreter_with_effects(
            ObjectId(object_id),
            0.0,
            true,
            self.interpreter,
            self.effects,
        )
    }
}

impl GameLogic {
    pub(super) fn apply_owned_script_lifecycle_with_effects(
        &mut self,
        request: &LifecycleAction,
        this_object: Option<ObjectId>,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        match request {
            LifecycleAction::NamedDelete { unit } => {
                if let Some(id) = self.owned_named_script_object(unit, this_object) {
                    self.destroy_object_with_effects(id, effects)?;
                }
            }
            LifecycleAction::NamedKill { unit } => {
                if let Some(id) = self.owned_named_script_object(unit, this_object) {
                    self.host_script_damage_with_interpreter_with_effects(
                        id,
                        0.0,
                        true,
                        interpreter,
                        effects,
                    )?;
                }
            }
            LifecycleAction::NamedDamage { unit, amount } => {
                if let Some(id) = self.owned_named_script_object(unit, this_object) {
                    self.host_script_damage_with_interpreter_with_effects(
                        id,
                        *amount as f32,
                        false,
                        interpreter,
                        effects,
                    )?;
                }
            }
            LifecycleAction::TeamDamage { team, amount } => {
                self.apply_owned_team_damage_with_effects(
                    team,
                    *amount,
                    calling,
                    condition,
                    interpreter,
                    effects,
                )?;
            }
            LifecycleAction::TeamDelete { team, ignore_dead } => {
                self.apply_owned_team_lifecycle_with_effects(
                    team,
                    calling,
                    condition,
                    Some(*ignore_dead),
                    interpreter,
                    effects,
                )?;
            }
            LifecycleAction::TeamKill { team } => {
                self.apply_owned_team_lifecycle_with_effects(
                    team,
                    calling,
                    condition,
                    None,
                    interpreter,
                    effects,
                )?;
            }
            LifecycleAction::DestroyAllContained { unit } => {
                if let Some(id) = self.owned_named_script_object(unit, this_object) {
                    for id in self.script_containment_roster(id) {
                        self.host_script_damage_with_interpreter_with_effects(
                            id,
                            0.0,
                            true,
                            interpreter,
                            effects,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// TunnelContain.cpp:164 and CaveContain.cpp:108 iterate the shared tracker,
    /// including occupants that entered through another structure.
    fn script_containment_roster(&self, id: ObjectId) -> Vec<ObjectId> {
        let Some(object) = self.host_object(id) else {
            return Vec::new();
        };
        let container = self.redirected_containment_object(object);
        match container.thing().template.contain_module.kind {
            ContainModuleKind::Tunnel => container
                .owner_player_id
                .map(|player| self.tunnel_network.contained_for_player(player))
                .unwrap_or_default(),
            ContainModuleKind::Cave => self
                .cave_system
                .index_of(container.id)
                .map(|index| self.cave_system.contained_for_index(index))
                .unwrap_or_default(),
            ContainModuleKind::None => Vec::new(),
            _ => container.contained_units(),
        }
    }

    fn apply_owned_team_lifecycle_with_effects(
        &mut self,
        raw: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        delete: Option<bool>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((team_id, _initial)) = self.resolve_owned_script_team(raw, calling, condition)?
        else {
            return Ok(());
        };
        let (name, controller) = {
            let factory = self.team_factory.lock().expect("owned lifecycle team");
            let Some(team) = factory.instances().find_by_id(team_id) else {
                return Ok(());
            };
            let team = team.read().expect("owned lifecycle identity");
            (
                team.get_name().to_string(),
                team.get_controlling_player_id(),
            )
        };
        let default = controller
            .and_then(|id| self.players.get(&id))
            .is_some_and(|p| self.default_host_team_instance_name(Some(p.id), p.team) == name);
        let beacon = controller
            .and_then(|id| self.resolved_player_template(id))
            .map(|p| p.get_beacon_template().to_string());
        let neutral = self
            .players
            .values()
            .find(|p| p.team == Team::Neutral && !p.is_observer)
            .map(|p| p.id);
        let neutral_transfer = neutral.and_then(|player| {
            let default_name = self.default_host_team_instance_name(Some(player), Team::Neutral);
            let destination = {
                let mut factory = self
                    .team_factory
                    .lock()
                    .expect("neutral lifecycle destination");
                factory.find_team(&default_name)
            }?;
            let destination_id = destination
                .read()
                .expect("neutral lifecycle destination identity")
                .get_id();
            Some(LifecycleNeutralTransfer {
                player: Some(player),
                default_name,
                destination,
                destination_id,
            })
        });
        let mode = match delete {
            Some(ignore_dead) => generals_sim::team_lifecycle::TeamLifecycleMode::Delete {
                ignore_dead,
            },
            None => generals_sim::team_lifecycle::TeamLifecycleMode::Kill,
        };
        let mut host = OwnedTeamLifecycleHost {
            world: self,
            team_id,
            team_name: name,
            beacon,
            neutral: neutral_transfer,
            interpreter,
            effects,
        };
        generals_sim::team_lifecycle::execute_team_lifecycle(mode, default, &mut host)
    }
}
