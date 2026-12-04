//! C++ TeamFactory::teamAboutToBeDeleted followed by Team::~Team.
//! Main owns the objects and controllers; Core supplies only team metadata.
//! The destruction observation order itself is owned by generals-sim.

use super::*;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::team_destruction::{
    TeamDepartureFacts, TeamDepartureHost, TeamInstanceDestructionHost,
};

pub(super) type TeamDestroyObserver<'a> = dyn FnMut(&mut AIPlayer, &mut GameLogic, u32, &str) + 'a;

/// Direct AIPlayer callers notify the installed peers and the borrowed actor.
/// The frame manager supplies its actual borrowed peers instead.
pub(super) fn notify_installed_team_destroy(
    current: &mut AIPlayer,
    world: &mut GameLogic,
    id: u32,
    name: &str,
) {
    for (_, peer) in world.ai_manager.ai_players.range_mut(..current.player_id) {
        peer.ai_pre_team_destroy(Some(id), name);
    }
    current.ai_pre_team_destroy(Some(id), name);
    for (_, peer) in world.ai_manager.ai_players.range_mut((
        std::ops::Bound::Excluded(current.player_id),
        std::ops::Bound::Unbounded,
    )) {
        peer.ai_pre_team_destroy(Some(id), name);
    }
}

/// Synchronous owning-world adapter for sim-owned Team destruction order.
/// `notify` is the already borrowed observer walk: direct AI callers interleave
/// their borrowed actor with preceding/following installed peers, while the
/// canonical frame walk supplies numeric installed-player order. The sim owns
/// where that observer phase sits relative to scripts, members and finalization.
struct OwnedTeamDestructionHost<'w, 'i, N> {
    world: &'w mut GameLogic,
    interpreter: Option<&'i ScriptInterpreter>,
    notify: Option<N>,
    deletion: Option<gamelogic::team::HostTeamDeletion>,
}

impl<N> TeamDepartureHost for OwnedTeamDestructionHost<'_, '_, N> {
    fn team_departure_facts(&mut self, object_id: u32) -> Option<TeamDepartureFacts> {
        let object = self.world.host_object(ObjectId(object_id))?;
        Some(TeamDepartureFacts {
            current_team: object.team_instance_id,
        })
    }

    fn remove_departing_roster_member(&mut self, object_id: u32, team: u32) -> bool {
        let factory = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(team) = factory.instances().find_by_id(team) else {
            return false;
        };
        let mut team = team.write().unwrap_or_else(|error| error.into_inner());
        let present = team.has_member(object_id);
        team.remove_member(object_id);
        present
    }

    fn departing_team_member(&mut self, object_id: u32) {
        self.world
            .adjust_object_team_energy(ObjectId(object_id), false);
    }

    fn commit_team_departure(&mut self, object_id: u32) {
        if let Some((object, ownership_events, partition)) = self
            .world
            .host_object_ownership_partition_mut(ObjectId(object_id))
        {
            object.team_instance_id = None;
            object.team_instance_name.clear();
            object.set_team_and_owner_with_partition_owner(
                Team::Neutral,
                None,
                ownership_events,
                partition,
            );
        }
    }
}

impl<N> TeamInstanceDestructionHost for OwnedTeamDestructionHost<'_, '_, N>
where
    N: FnOnce(&mut GameLogic, &str),
{
    fn prepare_team_instance_destruction(&mut self, team: u32) -> bool {
        let deletion = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .prepare_host_team_deletion(team);
        let Some(deletion) = deletion else {
            return false;
        };
        // C++ teamAboutToBeDeleted removes relationship entries before dtor.
        for player in self.world.get_players_mut().values_mut() {
            player.remove_team_relationship_override(team);
        }
        self.deletion = Some(deletion);
        true
    }

    fn notify_script_team_destruction(&mut self, team: u32) {
        if let Some(interpreter) = self.interpreter.or_else(|| self.world.script_interpreter()) {
            interpreter.notify_team_destruction(team);
        }
    }

    fn team_destruction_observers(&mut self) -> Vec<u32> {
        // The borrowed observer walk is one host effect because direct callers
        // can hold their actor outside the installed player map. Slot zero is
        // only the sim's phase token, not a player index.
        self.notify.as_ref().map(|_| vec![0]).unwrap_or_default()
    }

    fn pre_team_destroy(&mut self, observer: u32, _team: u32) {
        if observer != 0 {
            return;
        }
        let Some(notify) = self.notify.take() else {
            return;
        };
        let name = self
            .deletion
            .as_ref()
            .map(|deletion| deletion.name().to_owned())
            .unwrap_or_default();
        notify(self.world, &name);
    }

    fn first_team_member(&mut self, team: u32) -> Option<u32> {
        let factory = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        factory.instances().find_by_id(team).and_then(|team| {
            team.read()
                .unwrap_or_else(|error| error.into_inner())
                .get_members()
                .first()
                .copied()
        })
    }

    fn finalize_team_instance_destruction(&mut self, _team: u32) -> bool {
        let Some(deletion) = self.deletion.take() else {
            return false;
        };
        self.world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .finalize_host_team_deletion(deletion)
    }
}

impl GameLogic {
    /// Keep the team visible until every synchronous destruction callback has
    /// completed. No Core player/controller/object lookup is permitted here.
    pub(super) fn delete_ai_team_owned(
        &mut self,
        actor: &mut AIPlayer,
        id: u32,
        notify: &mut TeamDestroyObserver<'_>,
    ) -> bool {
        self.delete_ai_team_with_observer(id, None, |world, name| notify(actor, world, id, name))
    }

    pub(crate) fn delete_canonical_ai_team(&mut self, id: u32) -> bool {
        self.delete_canonical_ai_team_with_scripts(id, None)
    }

    pub(crate) fn delete_canonical_ai_team_with_interpreter(
        &mut self,
        id: u32,
        interpreter: &ScriptInterpreter,
    ) -> bool {
        self.delete_canonical_ai_team_with_scripts(id, Some(interpreter))
    }

    fn delete_canonical_ai_team_with_scripts(
        &mut self,
        id: u32,
        interpreter: Option<&ScriptInterpreter>,
    ) -> bool {
        self.delete_ai_team_with_observer(id, interpreter, |world, name| {
            for ai in world.ai_manager.ai_players.values_mut() {
                ai.ai_pre_team_destroy(Some(id), name);
            }
        })
    }

    fn delete_ai_team_with_observer(
        &mut self,
        id: u32,
        interpreter: Option<&ScriptInterpreter>,
        notify: impl FnOnce(&mut Self, &str),
    ) -> bool {
        let mut host = OwnedTeamDestructionHost {
            world: &mut *self,
            interpreter,
            notify: Some(notify),
            deletion: None,
        };
        generals_sim::team_destruction::execute_team_instance_destruction(&mut host, id)
            .unwrap_or(false)
    }
}
