//! GameLogic.cpp registerObject, destroyObject and processDestroyList.
use super::{GameLogic, GameLogicError, Object, ObjectID, WorldServices};
use crate::common::INVALID_ID;
use crate::object::registry::{ObjectRegistry, SharedObjectHandle};
use crate::object::{
    DeleteOwner, ObjectDeletionServices, ObjectDestroyServiceAction, ObjectStatusTypes,
};
use std::sync::Arc;

impl GameLogic {
    pub fn find_object_by_id(&self, id: ObjectID) -> Option<SharedObjectHandle> {
        self.objects.get_object(id)
    }

    pub fn register_object(
        &mut self,
        actor: SharedObjectHandle,
    ) -> Result<ObjectID, GameLogicError> {
        let id = self.track_object_in_update_list(Arc::clone(&actor))?;
        self.register_scaffold_with_partition(id, &actor)
            .map_err(GameLogicError::InvalidState)?;
        Ok(id)
    }

    pub fn register_object_with_partition(&mut self, id: ObjectID, actor: &SharedObjectHandle) {
        if let Err(error) = self.register_scaffold_with_partition(id, actor) {
            log::error!("cannot register object {id} with partition: {error}");
        }
    }

    pub(crate) fn register_scaffold_with_partition(
        &mut self,
        id: ObjectID,
        actor: &SharedObjectHandle,
    ) -> Result<(), String> {
        let object = actor.read().map_err(|_| "object lock poisoned")?;
        if id != object.get_id() || id == INVALID_ID {
            return Err(format!("invalid partition object {id}"));
        }
        let mut partition = self.partition_manager_mut();
        if partition.get_object_info(id).is_some() {
            return Ok(());
        }
        partition
            .register_object_oriented(
                id,
                *object.get_position(),
                Object::collision_geometry_from_bounds(
                    object.get_geometry_info(),
                    object.get_template_geometry_type(),
                ),
                object.get_orientation(),
            )
            .map_err(|error| error.to_string())
    }

    pub fn track_object_in_update_list(
        &mut self,
        actor: SharedObjectHandle,
    ) -> Result<ObjectID, GameLogicError> {
        self.track_object_in_update_list_with_borrowed_head(actor, None)
    }

    pub(crate) fn track_object_in_update_list_with_borrowed_head(
        &mut self,
        actor: SharedObjectHandle,
        _borrowed_head: Option<&mut Object>,
    ) -> Result<ObjectID, GameLogicError> {
        let mut object = actor
            .write()
            .map_err(|_| GameLogicError::InvalidState("object lock poisoned".into()))?;
        let id = object.get_id();
        if id == INVALID_ID
            || self
                .find_object_by_id(id)
                .is_some_and(|live| !Arc::ptr_eq(&live, &actor))
        {
            return Err(GameLogicError::InvalidState(format!(
                "invalid or duplicate object ID {id}"
            )));
        }
        if self.all_objects.contains(&id) {
            return Ok(id);
        }
        if let Some(world) = self.owning_world_services()
            && !object.admit_to_world(&world)
        {
            return Err(GameLogicError::InvalidState(format!(
                "object {id} belongs to another world"
            )));
        }
        let updates: Vec<_> = object.initial_update_schedule().collect();
        object.record_admission(&actor);
        drop(object);
        self.object_ids.observe(id);
        self.objects.register_admitted(id, &actor);
        for (module, wake) in updates {
            if let Err(error) = super::Schedule::register(
                &self.schedule,
                id,
                module,
                wake,
                self.get_frame(),
                &self.objects,
            ) {
                self.remove_scheduled_owner(id, &actor);
                self.objects.unregister_if_same(id, &actor);
                return Err(error);
            }
        }
        self.all_objects.insert(0, id);
        Ok(id)
    }

    fn destruction(&self) -> Destruction<'_> {
        Destruction {
            objects: &self.objects,
            world: self.owning_world_services(),
        }
    }

    pub fn destroy_object(&mut self, id: ObjectID) {
        self.destruction().request(id);
    }

    pub(crate) fn destroy_object_with_borrowed_owner(&mut self, object: &mut Object) {
        self.destruction().request_borrowed(object);
    }

    pub fn cleanup_dead_objects(&mut self) -> Result<(), GameLogicError> {
        self.process_destroy_list()
    }

    pub fn process_destroy_list(&mut self) -> Result<(), GameLogicError> {
        // Destructors may append children. Drain in the same frame, in order.
        while let Some((id, actor)) = self.objects.pop_destroy() {
            let mut object = match actor.try_write() {
                Ok(object) => object,
                Err(error) => {
                    self.objects.retry_destroy(id, &actor);
                    return Err(GameLogicError::InvalidState(format!(
                        "cannot retire {id}: {error}"
                    )));
                }
            };
            if object.get_id() != id {
                continue;
            }
            if !object.is_destroyed() {
                drop(object);
                if self
                    .find_object_by_id(id)
                    .is_some_and(|live| Arc::ptr_eq(&live, &actor))
                {
                    self.destroy_object(id);
                }
                continue;
            }
            self.remove_scheduled_owner(id, &actor);
            self.all_objects.retain(|other| *other != id);
            if !self.objects.unregister_if_same(id, &actor) && self.objects.contains(id) {
                object.retire_replaced_instance();
                continue;
            }
            self.unregister_spatial_object(id, &actor)?;
            object.finish_destroy_with_game_logic_services(|id, action| {
                self.apply_destroy_service(id, action)
            });
        }
        Ok(())
    }

    fn apply_destroy_service(&mut self, id: ObjectID, action: ObjectDestroyServiceAction) {
        use ObjectDestroyServiceAction::*;
        match action {
            UnregisterUpdateModule(module) => self.unregister_update_module(id, module),
            MarkTriggerAreasChanged => self.update_objects_changed_trigger_areas(),
            NotifyObjectCountChanged => {
                if let Some(world) = self.owning_world_services()
                    && let Ok(engine) = world.scripts().engine().read()
                    && let Some(engine) = engine.as_ref()
                {
                    engine.notify_of_object_creation_or_destruction();
                }
            }
            SendObjectDestroyed => {
                if let Some(world) = self.owning_world_services() {
                    crate::helpers::TheGameClient::clear_object_model_draws_in(&world, id);
                }
            }
            DestroyObject(child) => self.destroy_object(child),
        }
    }

    fn unregister_spatial_object(
        &mut self,
        id: ObjectID,
        actor: &SharedObjectHandle,
    ) -> Result<(), GameLogicError> {
        let result = if let Some(world) = self.owning_world_services() {
            world.legacy_object_registry().unregister_if_same(id, actor);
            crate::write_or_recover(&world.logic_managers().collision).unregister_object(id)
        } else {
            self.partition_manager_mut().unregister_object(id)
        };
        result.map_err(|error| GameLogicError::PhysicsError(error.to_string()))
    }

    pub fn clear_all_objects(&mut self) {
        self.clear_schedule();
        for id in std::mem::take(&mut self.all_objects) {
            if let Some(actor) = self.objects.get_object(id)
                && let Err(error) = self.unregister_spatial_object(id, &actor)
            {
                log::error!("cannot clear object {id}: {error}");
            }
        }
        self.objects.clear();
    }
}

/// onDelete callbacks can run under the driver lock. They only need the
/// receiving registry and world, never another borrow of GameLogic.
pub(crate) struct Destruction<'a> {
    objects: &'a ObjectRegistry,
    world: Option<Arc<WorldServices>>,
}

impl<'a> Destruction<'a> {
    pub(crate) fn in_world(world: &'a Arc<WorldServices>) -> Self {
        Self {
            objects: world.object_registry(),
            world: Some(Arc::clone(world)),
        }
    }

    pub(crate) fn request(&mut self, id: ObjectID) {
        if id == INVALID_ID {
            return;
        }
        let Some(actor) = self.objects.get_object(id) else {
            return;
        };
        // A caller may hold the victim's guard. Retry after the callback
        // returns instead of trying to lock the same object recursively.
        let Ok(mut victim) = actor.try_write() else {
            self.objects.queue_destroy(id, &actor);
            return;
        };
        if victim.get_id() != id
            || victim.is_destroyed()
            || self
                .world
                .as_ref()
                .is_some_and(|world| !victim.admit_to_world(world))
        {
            return;
        }
        drop(victim);
        self.notify_destroy(id, &actor, &mut DeleteOwner::Handle(&actor));
    }

    pub(crate) fn request_borrowed(&mut self, object: &mut Object) {
        let id = object.get_id();
        let Some(actor) = self.objects.get_object(id) else {
            return;
        };
        if !object.is_admitted_as(&actor)
            || object.is_destroyed()
            || self
                .world
                .as_ref()
                .is_some_and(|world| !object.admit_to_world(world))
        {
            return;
        }
        self.notify_destroy(id, &actor, &mut DeleteOwner::Borrowed(object));
    }

    fn notify_destroy(
        &mut self,
        id: ObjectID,
        actor: &SharedObjectHandle,
        owner: &mut DeleteOwner<'_>,
    ) {
        // C++ runs behavior callbacks before setting DESTROYED. Release the
        // object lock first so a module can resolve its owner.
        for mut behavior in owner
            .with_ref(Object::get_behavior_modules)
            .unwrap_or_default()
        {
            if let Ok(mut module) = behavior.access()
                && let Some(destroy) = module.get_destroy()
            {
                destroy.on_destroy(id);
            }
        }
        owner.with_mut(|object| {
            object.set_status(ObjectStatusTypes::Destroyed.into(), true);
            if let Some(ai) = object.get_ai_update_interface()
                && let Ok(mut ai) = ai.lock()
            {
                ai.set_locomotor_goal_none();
                ai.destroy_path();
            }
        });
        self.objects.queue_destroy(id, actor);
        Object::on_destroy_with_owner(owner, None, Some(self));
        owner.with_ref(|object| {
            if object.has_any_special_power() && object.is_locally_controlled() {
                crate::control_bar::mark_ui_dirty_for(object);
            }
        });
    }
}

impl ObjectDeletionServices for Destruction<'_> {
    fn destroy_object(&mut self, id: ObjectID) {
        self.request(id);
    }

    fn refresh_destroyed_partition(&mut self, object: &mut Object) {
        if let Some(world) = &self.world {
            object.maintain_partition_for_world_at_frame(world, world.logic_frame());
        }
    }
}
