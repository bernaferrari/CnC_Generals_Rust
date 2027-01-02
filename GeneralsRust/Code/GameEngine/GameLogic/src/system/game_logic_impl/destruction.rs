//! GameLogic.cpp registerObject, destroyObject and processDestroyList.
use super::{GameLogic, GameLogicError, Object, ObjectID, WorldServices};
use crate::common::INVALID_ID;
use crate::object::registry::{ObjectRegistry, SharedObjectHandle};
use crate::object::{
    DeleteOwner, ObjectDeletionServices, ObjectStatusTypes,
};
use std::sync::Arc;

impl GameLogic {
    pub(crate) fn find_object_by_id(&self, id: ObjectID) -> Option<SharedObjectHandle> {
        self.objects.get_object(id)
    }

    #[cfg(test)]
    pub(crate) fn destroy_object_with_borrowed_owner(&mut self, object: &mut Object) {
        self.destruction().request_borrowed(object);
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

    pub(crate) fn clear_all_objects(&mut self) {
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
    fn refresh_destroyed_partition(&mut self, object: &mut Object) {
        if let Some(world) = &self.world {
            object.maintain_partition_for_world_at_frame(world, world.logic_frame());
        }
    }
}
