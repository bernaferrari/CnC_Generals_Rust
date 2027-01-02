// Member count, recruit, iterate, and occupancy queries
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

impl Team {

    /// Check if team has any objects
    pub fn has_any_objects(&self) -> Bool {
        if OBJECT_REGISTRY.is_empty() {
            return false;
        }
        for &object_id in &self.members {
            if OBJECT_REGISTRY
                .with_object(object_id, |object_guard| {
                    !(object_guard.is_effectively_dead()
                        || object_guard.is_destroyed()
                        || object_guard.is_kind_of(KindOf::Projectile)
                        || object_guard.is_kind_of(KindOf::Inert) || object_guard.is_kind_of(KindOf::Mine))
                })
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    pub(crate) fn is_idle_in_registry(
        &self,
        registry: &crate::object::registry::ObjectRegistry,
    ) -> Bool {
        for &object_id in &self.members {
            let Some(idle) = registry.with_object(object_id, |object_guard| {
                if object_guard.is_effectively_dead() {
                    return true; // skip dead
                }
                let Some(ai_arc) = object_guard.get_ai_update_interface() else {
                    return true; // skip non-AI
                };
                let Ok(ai_guard) = ai_arc.lock() else {
                    return false; // lock fail => not idle
                };
                ai_guard.is_idle()
            }) else {
                continue;
            };
            if !idle {
                return false;
            }
        }
        true
    }
}
