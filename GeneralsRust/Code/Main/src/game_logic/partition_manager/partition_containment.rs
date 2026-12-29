//! OpenContain's recursive registration over the existing contained-item roster.
//! A parking link is not a Contain module and is handled at its own boundary.
use super::PartitionManager;
use crate::game_logic::game_logic::ai_group_owner::AiGroupOwner;
use crate::game_logic::pathfinding::PathfindingSystem;
use crate::game_logic::{
    GameLogic, HostObjectStore, KindOf, Object, ObjectId, ScriptPresentationEffects,
};
use std::sync::Arc;
impl GameLogic {
    /// Split OpenContain world membership from onContainedBy/onRemovedFrom so
    /// module callbacks observe the original intermediate state.
    pub(crate) fn change_owned_containment_world_membership(&mut self, id: ObjectId, add: bool) {
        change_world_membership(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            id,
            add,
            &mut Vec::new(),
            true,
            &mut |_| {},
        );
    }

    pub(in crate::game_logic) fn change_owned_containment_world_membership_with_track_effects(
        &mut self,
        id: ObjectId,
        add: bool,
        _effects: &mut ScriptPresentationEffects<'_>,
    ) {
        change_world_membership(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            id,
            add,
            &mut Vec::new(),
            true,
            &mut |_actor| {
                #[cfg(feature = "game_client")]
                _effects.cap_owned_drawable_tracks(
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
            },
        );
    }

    /// Cave/Tunnel tracker loadPostProcess visits only the saved passenger itself.
    pub(crate) fn restore_shared_tracker_passenger_world_membership(&mut self, id: ObjectId) {
        change_world_membership(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            id,
            false,
            &mut Vec::new(),
            false,
            &mut |_| {},
        );
    }

    /// Clear the passenger link and reveal the drawable. Open carriers
    /// that preserve visibility on release use the non-enclosing path.
    pub(in crate::game_logic) fn release_enclosed_object(&mut self, id: ObjectId) {
        Self::set_owned_containment_in_parts(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            id,
            None,
            true,
        );
    }

    pub(in crate::game_logic) fn set_owned_containment_with_track_effects(
        &mut self,
        id: ObjectId,
        container: ObjectId,
        enclosing: bool,
        _effects: &mut ScriptPresentationEffects<'_>,
    ) {
        Self::set_owned_containment_in_parts_observed(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            id,
            Some(container),
            enclosing,
            &mut |_actor| {
                #[cfg(feature = "game_client")]
                _effects.cap_owned_drawable_tracks(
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
            },
        );
    }

    /// Explicit split fields permit audio/movement loans to remain independent.
    /// Children follow their container's actual list order; no ID sorting or
    /// inverse contained_by scan is used to manufacture a hierarchy.
    pub(crate) fn set_owned_containment_in_parts(
        objects: &mut HostObjectStore,
        partition: &mut PartitionManager,
        ai_groups: &mut AiGroupOwner,
        pathfinding: &mut PathfindingSystem,
        id: ObjectId,
        container: Option<ObjectId>,
        enclosing: bool,
    ) {
        Self::set_owned_containment_in_parts_observed(
            objects, partition, ai_groups, pathfinding, id, container, enclosing, &mut |_| {},
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn set_owned_containment_in_parts_observed(
        objects: &mut HostObjectStore,
        partition: &mut PartitionManager,
        ai_groups: &mut AiGroupOwner,
        pathfinding: &mut PathfindingSystem,
        id: ObjectId,
        container: Option<ObjectId>,
        enclosing: bool,
        on_effective_hide: &mut impl FnMut(&Object),
    ) {
        let actor = objects
            .get(&id)
            .expect("receiving containment actor remains installed");
        actor.require_partition_owner(Some(partition));
        let was_enclosed = actor.transit.contained_by.is_some() && actor.status.masked;
        // OpenContain::addToContain ignores an already-contained rider. Avoid
        // replaying the world-removal and leaveGroup phase for the same link.
        let is_new_container = actor.transit.contained_by != container;
        if container.is_some() && enclosing && is_new_container {
            change_world_membership(
                objects,
                partition,
                ai_groups,
                pathfinding,
                id,
                false,
                &mut Vec::new(),
                true,
                on_effective_hide,
            );
        } else if container.is_none() && was_enclosed && !partition.is_registered(id.0) {
            change_world_membership(
                objects,
                partition,
                ai_groups,
                pathfinding,
                id,
                true,
                &mut Vec::new(),
                true,
                on_effective_hide,
            );
        }
        let actor = objects
            .get_mut(&id)
            .expect("containment membership does not replace actors");
        actor.finish_containment_reference_with_partition_owner(container, enclosing, partition);
    }
}
#[allow(clippy::too_many_arguments)]
fn change_world_membership(
    objects: &mut HostObjectStore,
    partition: &mut PartitionManager,
    ai_groups: &mut AiGroupOwner,
    pathfinding: &mut PathfindingSystem,
    id: ObjectId,
    add: bool,
    path: &mut Vec<ObjectId>,
    recurse: bool,
    on_effective_hide: &mut impl FnMut(&Object),
) {
    assert!(
        !path.contains(&id),
        "runtime containment must remain acyclic"
    );
    path.push(id);
    {
        let actor = objects
            .get_mut(&id)
            .expect("contained roster references an installed Object");
        actor.require_partition_owner(Some(partition));
        if add {
            partition.attach_receiving_object(actor);
        } else {
            // OpenContain::addOrRemoveObjFromWorld leaves each visited actor's
            // group before removing its partition and hiding its drawable.
            ai_groups.remove_if_birth(id, &Arc::downgrade(&actor.display.visual_draw_identity_token));
            partition.unregister_object(id.0);
        }
        let was_hidden = actor.display.appearance.drawable_hidden;
        actor.set_drawable_hidden(!add);
        // Drawable::setDrawableHidden dispatches its effective flag on a raw state change.
        if was_hidden != actor.display.appearance.drawable_hidden && actor.drawable_is_effectively_hidden() {
            on_effective_hide(actor);
        }
        // OpenContain removes the rider from the pathfinder after hiding it.
        // Mobile position and goal cells remain owned by the receiving grid.
        if !add
            && !actor.is_kind_of(KindOf::Mine)
            && !actor.is_kind_of(KindOf::Projectile)
            && !actor.is_kind_of(KindOf::BridgeTower)
            && !actor.is_kind_of(KindOf::BlastCrater)
            && !(actor.get_template().geometry.fence_width > 0.0 && !actor.is_kind_of(KindOf::DefensiveWall))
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
    if !recurse {
        assert_eq!(path.pop(), Some(id));
        return;
    }
    let children = objects
        .get(&id)
        .expect("installed container")
        .contained_units();
    for child_id in children {
        // Re-read this birth and source classifier at its original visit.
        let actor = objects
            .get(&id)
            .expect("installed parent during contained-item walk");
        let child = objects
            .get(&child_id)
            .expect("contained item remains installed until physical retirement");
        if !actor.is_enclosing_container_for(child) {
            change_world_membership(
                objects,
                partition,
                ai_groups,
                pathfinding,
                child_id,
                add,
                path,
                true,
                on_effective_hide,
            );
        }
    }
    assert_eq!(path.pop(), Some(id));
}
