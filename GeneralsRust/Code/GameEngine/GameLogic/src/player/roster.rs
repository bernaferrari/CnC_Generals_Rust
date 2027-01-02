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
pub(crate) struct ExactWorldPlayerRoster {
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
    pub(crate) fn player_object_ids_in_cpp_order(&self, player_index: PlayerIndex) -> Option<Vec<ObjectID>> {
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
                        let team = crate::read_or_recover(&team);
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
    pub(crate) fn iterate_player_object_ids_in_cpp_order(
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
    pub(crate) fn iterate_player_objects_in_cpp_order(
        &self,
        player_index: PlayerIndex,
        mut func: impl FnMut(ObjectID, &crate::object::Object),
    ) -> Option<()> {
        self.iterate_player_object_ids_in_cpp_order(player_index, |id| {
            let _ = self.objects.with_object(id, |object| func(id, object));
        })
    }
}
