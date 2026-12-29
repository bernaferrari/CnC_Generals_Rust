//! OpenContain's recursive registration over the existing contained-item roster.
//! A parking link is not a Contain module and is handled at its own boundary.
use super::PartitionManager;
use crate::game_logic::game_logic::ai_group_owner::AiGroupOwner;
use crate::game_logic::pathfinding::PathfindingSystem;
use crate::game_logic::{
    GameLogic, HostObjectStore, KindOf, Object, ObjectId, ScriptPresentationEffects,
};
use std::sync::Arc;

/// The world operations that a containment walk can perform. Membership
/// changes never replace objects or alter the contained-item roster.
struct ContainmentWorld<'a> {
    objects: &'a mut HostObjectStore,
    partition: &'a mut PartitionManager,
    ai_groups: &'a mut AiGroupOwner,
    pathfinding: &'a mut PathfindingSystem,
    on_effective_hide: &'a mut dyn FnMut(&Object),
}

impl GameLogic {
    fn with_containment<R>(
        &mut self,
        _effects: Option<&mut ScriptPresentationEffects<'_>>,
        apply: impl FnOnce(ContainmentWorld<'_>) -> R,
    ) -> R {
        #[cfg(feature = "game_client")]
        let mut effects = _effects;
        apply(ContainmentWorld {
            objects: &mut self.objects,
            partition: &mut self.partition_manager,
            ai_groups: &mut self.roster.ai_groups,
            pathfinding: &mut self.pathfinding_system,
            on_effective_hide: &mut |_actor| {
                #[cfg(feature = "game_client")]
                if let Some(effects) = &mut effects {
                    effects.cap_owned_drawable_tracks(
                        _actor,
                        self.services.world_services.terrain().as_ref(),
                        || {
                            Self::live_draw_playback_identity_in_world(
                                &self.view.live_draw_playback_world,
                                self.view.visual_world_epoch,
                                _actor,
                            )
                        },
                    );
                }
            },
        })
    }

    /// Keep membership separate from onContainedBy/onRemovedFrom so
    /// module callbacks observe the original intermediate state.
    pub(crate) fn change_owned_containment_world_membership(&mut self, id: ObjectId, add: bool) {
        self.with_containment(None, |mut world| world.walk(id, add, &mut Vec::new()));
    }

    pub(in crate::game_logic) fn change_owned_containment_world_membership_with_track_effects(
        &mut self,
        id: ObjectId,
        add: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        self.with_containment(Some(effects), |mut world| {
            world.walk(id, add, &mut Vec::new())
        });
    }

    /// Cave/Tunnel tracker loadPostProcess visits only the saved passenger itself.
    pub(crate) fn restore_shared_tracker_passenger_world_membership(&mut self, id: ObjectId) {
        self.with_containment(None, |mut world| world.change_one(id, false));
    }

    /// A previous callback may already have removed the passenger. Missing
    /// ids must not cause partition or AI group changes.
    pub(in crate::game_logic) fn release_enclosed_object(&mut self, id: ObjectId) -> bool {
        self.with_containment(None, |mut world| world.set_container(id, None, true))
    }

    pub(in crate::game_logic) fn release_passenger_to_idle(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut Object> {
        self.release_enclosed_object(id);
        let passenger = self.objects.get_mut(&id)?;
        passenger.set_ai_state(
            crate::game_logic::AIState::Idle,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        Some(passenger)
    }

    pub(in crate::game_logic) fn enclose_passenger(
        &mut self,
        id: ObjectId,
        container: ObjectId,
    ) -> bool {
        self.with_containment(None, |mut world| {
            world.set_container(id, Some(container), true)
        })
    }

    /// Both ownership transfer and destruction redirect the riders of the
    /// lost entrance. Only capture invalidates the local selection.
    pub(in crate::game_logic) fn remap_tunnel_passengers(
        &mut self,
        player: u32,
        old: ObjectId,
        new: ObjectId,
        captured: bool,
    ) {
        for rider in self
            .economy
            .infrastructure
            .tunnel_network
            .contained_for_player(player)
        {
            if self
                .objects
                .get(&rider)
                .is_some_and(|o| o.transit.contained_by == Some(old))
            {
                self.enclose_passenger(rider, new);
                if captured {
                    self.admit_object_drawable_deselection(rider);
                }
                self.economy
                    .infrastructure
                    .tunnel_network
                    .stamp_contained_by_frame(rider, self.timing.frame);
            }
        }
    }

    pub(in crate::game_logic) fn set_owned_containment_with_track_effects(
        &mut self,
        id: ObjectId,
        container: ObjectId,
        enclosing: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        self.with_containment(Some(effects), |mut world| {
            world.set_container(id, Some(container), enclosing)
        });
    }

    /// Explicit split fields permit audio/movement loans to remain independent.
    pub(crate) fn set_owned_containment_in_parts(
        objects: &mut HostObjectStore,
        partition: &mut PartitionManager,
        ai_groups: &mut AiGroupOwner,
        pathfinding: &mut PathfindingSystem,
        id: ObjectId,
        container: Option<ObjectId>,
        enclosing: bool,
    ) {
        ContainmentWorld {
            objects,
            partition,
            ai_groups,
            pathfinding,
            on_effective_hide: &mut |_| {},
        }
        .set_container(id, container, enclosing);
    }
}

impl ContainmentWorld<'_> {
    fn set_container(
        &mut self,
        id: ObjectId,
        container: Option<ObjectId>,
        enclosing: bool,
    ) -> bool {
        let Some(actor) = self.objects.get(&id) else {
            return false;
        };
        actor.require_partition_owner(Some(self.partition));
        let previous = actor.transit.contained_by;
        // OpenContain::addToContain ignores an already-contained rider.
        if container.is_some() && enclosing && previous != container {
            self.walk(id, false, &mut Vec::new());
        } else if container.is_none()
            && previous.is_some()
            && actor.status.masked
            && !self.partition.is_registered(id.0)
        {
            self.walk(id, true, &mut Vec::new());
        }
        self.objects[&id].finish_containment_reference_with_partition_owner(
            container,
            enclosing,
            self.partition,
        );
        true
    }

    /// Children follow the actual list order. Re-read each pair of installed
    /// actors at its turn because the parent classifies each rider separately.
    fn walk(&mut self, id: ObjectId, add: bool, path: &mut Vec<ObjectId>) {
        assert!(
            !path.contains(&id),
            "runtime containment must remain acyclic"
        );
        path.push(id);
        self.change_one(id, add);
        for child in self.objects[&id].contained_units() {
            if !self.objects[&id].is_enclosing_container_for(&self.objects[&child]) {
                self.walk(child, add, path);
            }
        }
        assert_eq!(path.pop(), Some(id));
    }

    fn change_one(&mut self, id: ObjectId, add: bool) {
        let actor = &mut self.objects[&id];
        actor.require_partition_owner(Some(self.partition));
        if add {
            self.partition.attach_receiving_object(actor);
        } else {
            // OpenContain leaves the group before unregistering and hiding.
            self.ai_groups.remove_if_birth(
                id,
                &Arc::downgrade(&actor.display.visual_draw_identity_token),
            );
            self.partition.unregister_object(id.0);
        }
        let was_hidden = actor.display.appearance.drawable_hidden;
        actor.set_drawable_hidden(!add);
        if was_hidden != actor.display.appearance.drawable_hidden
            && actor.drawable_is_effectively_hidden()
        {
            (self.on_effective_hide)(actor);
        }
        let pathfinding = &mut self.pathfinding;
        // OpenContain removes the rider from the pathfinder after hiding it.
        // Mobile position and goal cells remain owned by the receiving grid.
        if !add
            && !actor.is_kind_of(KindOf::Mine)
            && !actor.is_kind_of(KindOf::Projectile)
            && !actor.is_kind_of(KindOf::BridgeTower)
            && !actor.is_kind_of(KindOf::BlastCrater)
            && !(actor.get_template().geometry.fence_width > 0.0
                && !actor.is_kind_of(KindOf::DefensiveWall))
            && !actor.is_kind_of(KindOf::Immobile)
            && actor.has_ai_update_interface()
        {
            let radius = actor.geometry_info().bounding_circle_radius();
            if pathfinding.map_ready {
                pathfinding.grid.clear_path_position_square(
                    id.0,
                    radius,
                    actor.motion.navigation.pathfind_cur_cell,
                    actor.motion.pathfind_layer,
                );
                actor.motion.navigation.pathfind_cur_cell = (-1, -1);
            }
            pathfinding.grid.clear_path_goal_square(
                id.0,
                radius,
                actor.motion.navigation.pathfind_goal_cell,
                actor.motion.navigation.pathfind_goal_layer,
            );
            actor.motion.navigation.pathfind_goal_cell = (-1, -1);
        }
    }
}
