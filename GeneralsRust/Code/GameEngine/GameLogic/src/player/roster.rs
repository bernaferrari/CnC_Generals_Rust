//! Exact-world Player/Team object roster traversal.
//!
//! C++ `Player::iterateObjects` walks the Player's own team-prototype list,
//! then each prototype's `TeamInstanceList`, then each Team's member linked
//! list. The legacy Rust `Player::iterate_objects` instead asks the ambient
//! object manager for objects owned by the player, which loses all three
//! ordering levels and can resolve another world when several instances are
//! published. This provider pins those lookups to one world's player roster,
//! team factory, and object registry.
//!
//! The traversal is a roster snapshot taken before the callback begins. The
//! C++ scan callbacks ported through this provider do not mutate team
//! membership, so the snapshot preserves observable order while avoiding
//! factory/team locks across object callbacks.

use crate::common::ObjectID;
use crate::object::registry::ObjectRegistry;
use crate::player::{PlayerIndex, PlayerList};
use crate::team::TeamFactoryHandle;
use std::sync::{Arc, RwLock};

/// Narrow exact-world roster/team provider.
///
/// The handles are instance-owned state already present on `WorldServices`;
/// constructing this value publishes nothing and captures no mutable object,
/// player, team, or gameplay borrow. Missing players, poisoned compatibility
/// locks, or missing objects fail closed by skipping that input rather than
/// consulting a process-active world.
#[derive(Clone)]
pub struct ExactWorldPlayerRoster {
    players: Arc<RwLock<PlayerList>>,
    team_factory: TeamFactoryHandle,
    objects: Arc<ObjectRegistry>,
}

impl ExactWorldPlayerRoster {
    pub(crate) fn new(
        players: Arc<RwLock<PlayerList>>,
        team_factory: TeamFactoryHandle,
        objects: Arc<ObjectRegistry>,
    ) -> Self {
        Self {
            players,
            team_factory,
            objects,
        }
    }

    /// Object IDs in C++ `Player::iterateObjects` order for `player_index`.
    ///
    /// Ordering is exactly: the Player object's prototype-list order; within
    /// each prototype, the admission order of that prototype's Team instances;
    /// within each Team, its member linked-list order. IDs are not deduplicated
    /// or sorted. Membership is returned even when an object has already left
    /// the registry; object-resolving consumers decide how to treat that miss,
    /// just as C++ callback filters decide which visited objects they accept.
    pub fn player_object_ids_in_cpp_order(&self, player_index: PlayerIndex) -> Option<Vec<ObjectID>> {
        let player = self
            .players
            .read()
            .ok()?
            .get_player(player_index)
            .cloned()?;
        let prototype_names = {
            let player = player.read().ok()?;
            player
                .get_player_team_prototypes()
                .iter()
                .map(|prototype| prototype.get_name().to_string())
                .collect::<Vec<_>>()
        };

        self.team_factory
            .with_read_without_flushing(|factory| {
                let mut ids = Vec::new();
                for prototype_name in prototype_names {
                    for team in factory.instances().snapshot_for_prototype(&prototype_name) {
                        let team = match team.read() {
                            Ok(team) => team,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        ids.extend(team.get_members().iter().copied());
                    }
                }
                ids
            })
            .ok()
    }

    /// Invoke `func` for each roster object ID in C++ visitation order.
    ///
    /// Returns `None` when the player or factory cannot be resolved. Registry
    /// misses are still reported as IDs here; use
    /// [`Self::iterate_player_objects_in_cpp_order`] when object existence is
    /// part of the query.
    pub fn iterate_player_object_ids_in_cpp_order(
        &self,
        player_index: PlayerIndex,
        mut func: impl FnMut(ObjectID),
    ) -> Option<()> {
        let ids = self.player_object_ids_in_cpp_order(player_index)?;
        for id in ids {
            func(id);
        }
        Some(())
    }

    /// Resolve each roster ID in this provider's owning world and invoke
    /// `func` in C++ visitation order. Objects absent from that exact world's
    /// registry are skipped; no active-world object manager is consulted.
    pub fn iterate_player_objects_in_cpp_order(
        &self,
        player_index: PlayerIndex,
        mut func: impl FnMut(ObjectID, &crate::object::Object),
    ) -> Option<()> {
        self.iterate_player_object_ids_in_cpp_order(player_index, |id| {
            let _ = self.objects.with_object(id, |object| func(id, object));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::engine_stores::{new_world_services, with_world_services};

    fn add_player(world: &Arc<crate::system::engine_stores::WorldServices>, index: PlayerIndex) {
        let player = crate::player::Player::new_for_world(index, world);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
    }

    fn admit_prototype(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        name: &str,
        controller: u32,
    ) -> Arc<crate::team::TeamPrototype> {
        world
            .team_factory()
            .lock()
            .unwrap()
            .init_team_owned(name.into(), "Owner".into(), false, None, Some(controller))
            .unwrap()
    }

    fn restore_team(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        prototype: &str,
        id: u32,
        members: &[ObjectID],
    ) {
        let team = world
            .team_factory()
            .lock()
            .unwrap()
            .restore_owned_team_instance(prototype, id, Some(1))
            .unwrap();
        team.write().unwrap().restore_owned_members(members);
    }

    #[test]
    fn exact_world_roster_preserves_player_prototype_instance_and_member_order() {
        let owner = new_world_services();
        let foreign = new_world_services();
        add_player(&owner, 1);
        add_player(&foreign, 1);

        // Factory/catalog admission is Zulu then Alpha. The Player object's
        // own list is Alpha then Zulu, matching C++ Player::m_playerTeamPrototypes
        // as the authoritative first traversal level.
        let zulu = admit_prototype(&owner, "Zulu", 1);
        let alpha = admit_prototype(&owner, "Alpha", 1);
        {
            let players = owner.players().read().unwrap();
            let player = players.get_player(1).unwrap();
            let mut player = player.write().unwrap();
            player.add_team_to_list(Arc::clone(&alpha));
            player.add_team_to_list(Arc::clone(&zulu));
        }

        // Instance admission prepends, so Alpha instance 12 precedes 11.
        restore_team(&owner, "Alpha", 11, &[101, 102]);
        restore_team(&owner, "Alpha", 12, &[103, 104]);
        restore_team(&owner, "Zulu", 21, &[201, 202]);

        // The foreign world deliberately has the same controller but a disjoint
        // roster. Publishing it must have no effect on the owner-bound provider.
        let foreign_proto = admit_prototype(&foreign, "Foreign", 1);
        {
            let players = foreign.players().read().unwrap();
            let player = players.get_player(1).unwrap();
            player.write().unwrap().add_team_to_list(foreign_proto);
        }
        restore_team(&foreign, "Foreign", 99, &[999]);

        let roster = crate::system::engine_stores::WorldServices::player_roster(&owner);
        let ids = with_world_services(&foreign, || {
            roster.player_object_ids_in_cpp_order(1)
        })
        .expect("owner roster resolves while foreign world is active");

        assert_eq!(ids, vec![103, 104, 101, 102, 201, 202]);
    }
}
