//! Runtime continuations can outlive the actor that started them. A handle
//! names one occupied slot in one roster, independently of drawable identity.
//! Save games retain ObjectIDs and rebind live handles only after admission.
use super::{Arc, ObjectHotSnapshot, ObjectId, ObjectRoster, RosterEntry};

#[derive(Clone, Debug)]
pub struct ActorHandle {
    namespace: Arc<()>,
    slot: usize,
    generation: u32,
    id: ObjectId,
}

impl ActorHandle {
    pub fn id(&self) -> ObjectId {
        self.id
    }
}

impl<T: RosterEntry> ObjectRoster<T> {
    pub(super) fn begin_lifetime(&mut self, slot: usize, id: ObjectId) {
        self.hot.sync_slot(slot, id, ObjectHotSnapshot::default());
        // A generation wraps only after 2^32 admissions to this exact slot.
        // Invalidate outstanding continuations instead of aliasing an old one.
        if self.hot.generations()[slot] == 0 {
            self.namespace = Arc::new(());
        }
    }

    /// Retain across a callback instead of carrying a bare reusable ID.
    /// Like get(), this is owner access, including actors in teardown.
    pub fn handle(&self, id: ObjectId) -> Option<ActorHandle> {
        let slot = self.slot_for_id(&id)?;
        Some(ActorHandle {
            namespace: Arc::clone(&self.namespace),
            slot,
            generation: self.hot.generations()[slot],
            id,
        })
    }

    /// Resolve an owner continuation without repeating a numeric ID lookup.
    pub fn resolve(&self, actor: &ActorHandle) -> Option<&T> {
        if !Arc::ptr_eq(&actor.namespace, &self.namespace)
            || self.hot.generations().get(actor.slot) != Some(&actor.generation)
        {
            return None;
        }
        let (id, object) = self.slots[actor.slot].as_ref()?;
        (*id == actor.id).then_some(object.as_ref())
    }

    /// Rejection must not dirty the replacement's activity or spatial caches.
    pub fn resolve_mut(&mut self, actor: &ActorHandle) -> Option<&mut T> {
        self.resolve(actor)?;
        self.mark_objects_mutably_accessed();
        self.activity.touch(actor.slot);
        self.slots[actor.slot].as_mut().map(|(_, obj)| obj.as_mut())
    }
}
