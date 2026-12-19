//! Publish registered poses, then resume effects against the same live actor.
use super::*;

impl crate::game_logic::GameLogic {
    /// Direct world-owned pose write for registered Objects. The Object loan
    /// ends before synchronous receiving-world callbacks are continued.
    pub fn set_registered_object_position(&mut self, id: ObjectId, position: Vec3) -> bool {
        self.set_registered_object_position_with_effects(
            id,
            position,
            self.frame,
            &mut Default::default(),
        )
    }

    /// Install a complete transform through the same receiving partition and
    /// synchronous pose callbacks as other registered Object movement.
    pub fn set_registered_object_transform(&mut self, id: ObjectId, transform: Mat4) -> bool {
        let frame = self.frame;
        let mut effects = crate::game_logic::ScriptPresentationEffects::default();
        self.set_owned_object_transform_with_effects(id, transform, frame, &mut effects)
    }

    pub(in crate::game_logic) fn set_owned_object_transform_with_effects(
        &mut self,
        id: ObjectId,
        transform: Mat4,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let trigger_position = self
            .host_trigger_world
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .object_integer_position(id.0);
        let reaction = {
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            object.prepare_owned_transform_tree_reaction(
                transform,
                frame,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
                trigger_position,
            )
        };
        self.complete_owned_position_reaction(id, reaction, effects)
    }

    pub(crate) fn set_registered_object_position_with_effects(
        &mut self,
        id: ObjectId,
        position: Vec3,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.set_owned_object_position_with_effects(id, position, frame, effects)
    }

    #[cfg(feature = "game_client")]
    pub(in crate::game_logic) fn observe_owned_track_transform<'object>(
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        logic: &std::sync::RwLock<gamelogic::terrain::TerrainLogic>,
        observation: impl FnOnce() -> Option<(&'object Object, crate::assets::LiveDrawPlaybackIdentity)>,
    ) {
        if let Some(view) = effects.view.as_deref_mut()
            && let Some(terrain) = effects
                .terrain
                .as_deref_mut()
                .and_then(|terrain| terrain.track_terrain())
            && terrain.has_receiving_tracks()
            && let Some((object, identity)) = observation()
        {
            view.on_owned_track_position_installed(&identity, object, terrain, logic);
        }
    }

    /// One lexical original-position callback boundary. The caller has ended
    /// its Object/terrain loans; the actor remains in the authoritative store.
    pub(in crate::game_logic) fn complete_owned_position_reaction(
        &mut self,
        id: ObjectId,
        mut reaction: PositionReaction,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        #[cfg(feature = "game_client")]
        Self::observe_owned_track_transform(
            effects,
            self.world_services.terrain().as_ref(),
            || {
                let object = self
                    .objects
                    .get(&id)
                    .filter(|object| reaction.still_applies(object))?;
                Some((object, self.live_draw_playback_identity(object)))
            },
        );
        #[cfg(feature = "game_client")]
        if let Some(mut cursor) = reaction.tree_move.take() {
            loop {
                let unit = self
                    .objects
                    .get(&id)
                    .filter(|object| reaction.still_applies(object))
                    .map(Object::current_tree_move_observation);
                let terrain = effects
                    .terrain
                    .as_deref_mut()
                    .expect("tree continuation retains its receiving terrain");
                let Some(unit) = unit else {
                    terrain.finish_tree_move_fx(&mut cursor);
                    return false;
                };
                let Some(event) = terrain.advance_tree_move(&mut cursor, unit) else {
                    break;
                };
                self.dispatch_fx_list_at_host_position_oriented_with_effects(
                    &event.fx_name,
                    Vec3::new(event.position.x, event.position.z, event.position.y),
                    None,
                    0.0,
                    0.0,
                    None,
                    effects,
                );
            }
        }
        // C++ updates pathfinder occupancy after terrain notification and
        // before trigger exit/entry, while the actor is still registered.
        if reaction.trigger
            && self
                .objects
                .get(&id)
                .is_some_and(|object| reaction.still_applies(object))
        {
            self.update_owned_pathfinder_position(id);
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        if !reaction.still_applies(object) {
            return false;
        }
        let triggers = ObjectTriggerEdges::new(&self.host_trigger_world, &self.team_factory);
        object.finish_position_reaction_with_triggers(reaction, Some(triggers));
        true
    }
}

impl crate::game_logic::GameLogic {
    /// C++ Pathfinder::updatePos, operating on the driving session's actor and grid.
    pub(crate) fn update_owned_pathfinder_position(&mut self, id: ObjectId) {
        if !self.pathfinding_system.map_ready {
            return;
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        if object.is_kind_of(KindOf::Immobile) || !object.has_ai_update_interface() {
            return;
        }
        let radius = object.geometry_info().bounding_circle_radius();
        let layer = object.pathfind_layer;
        if !crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement(object) {
            let old = object.pathfind_cur_cell;
            if old.0 >= 0 && old.1 >= 0 {
                self.pathfinding_system
                    .grid
                    .clear_path_position_square(id.0, radius, old, layer);
                object.pathfind_cur_cell = (-1, -1);
            }
            return;
        }
        let position = object.get_position();
        let footprint = self.pathfinding_system.grid.path_position_footprint(object);
        object.pathfind_cur_cell = self.pathfinding_system.grid.update_path_position_cell(
            &footprint,
            object.pathfind_cur_cell,
            position,
        );
    }

    /// C++ Object::setLayer removes the old position before publishing the new layer.
    pub(in crate::game_logic) fn set_owned_pathfinder_layer(&mut self, id: ObjectId, layer: u8) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        if object.pathfind_layer == layer {
            return;
        }
        if self.pathfinding_system.map_ready
            && !object.is_kind_of(KindOf::Immobile)
            && object.has_ai_update_interface()
        {
            self.pathfinding_system.grid.clear_path_position_square(
                id.0,
                object.geometry_info().bounding_circle_radius(),
                object.pathfind_cur_cell,
                object.pathfind_layer,
            );
            object.pathfind_cur_cell = (-1, -1);
        }
        object.pathfind_layer = layer;
        self.update_owned_pathfinder_position(id);
    }
}

impl crate::game_logic::GameLogic {
    /// Direct driving-owner position operation. All original source callbacks
    /// complete before the caller proceeds to the next operation on that actor.
    pub(in crate::game_logic) fn set_owned_object_position_with_effects(
        &mut self,
        id: ObjectId,
        position: Vec3,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let applied = self.publish_position(id, position, frame, effects, TreeReaction::Placement);
        if applied {
            self.objects.sync_hot_slot(id);
        }
        applied
    }

    // Only integrated travel sweeps vegetation. Spawns, teleports and
    // restored poses must leave trees between unrelated positions alone.
    pub(in crate::game_logic) fn publish_travel_position(
        &mut self,
        id: ObjectId,
        position: Vec3,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let applied = self.publish_position(id, position, frame, effects, TreeReaction::Travel);
        if applied {
            self.objects.sync_hot_slot(id);
        }
        applied
    }

    fn publish_position(
        &mut self,
        id: ObjectId,
        position: Vec3,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        mode: TreeReaction,
    ) -> bool {
        let trigger_position = self
            .host_trigger_world
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .object_integer_position(id.0);
        let reaction = {
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            let mut scoped = effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            );
            let old = object.install_position_with_partition_context(position, &mut scoped, None);
            object.prepare_position_reaction(old, frame, &mut scoped, mode, Some(trigger_position))
        };
        self.complete_owned_position_reaction(id, reaction, effects)
    }
}
