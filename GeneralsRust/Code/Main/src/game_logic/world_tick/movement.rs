//! Host tick `impl GameLogic` — `movement`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
impl GameLogic {
    /// Update movement for all objects
    #[cfg(test)]
    pub(in super::super) fn update_movement(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_movement_with_effects(object_ids, dt, &mut Default::default())
    }

    pub(in super::super) fn update_movement_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Receiving projectile actors are advanced by the projectile phase.
        let projectiles = self.weapons.combat_system.get_projectiles();
        let has_projectile_actors = !projectiles.is_empty()
            && projectiles
                .values()
                .any(|shot| shot.projectile_actor_birth.is_some());
        let mut filtered_storage = if has_projectile_actors {
            let mut buf = std::mem::take(&mut self.work.frame_scratch.movement_filtered_ids_scratch);
            buf.clear();
            for &id in object_ids {
                let owned_proj = projectiles.get(&id).is_some_and(|shot| {
                    shot.projectile_actor_birth
                        .is_some_and(|birth| self.spawn_identity_matches(id, birth.0, birth.1))
                });
                if !owned_proj {
                    buf.push(id);
                }
            }
            Some(buf)
        } else {
            None
        };
        let active_ids = filtered_storage.as_deref().unwrap_or(object_ids);
        // Delivery carriers consume their quick-path receipt after the
        // delivery state has run, in the dedicated flight update.
        for &id in active_ids {
            if self.objects.lookup(&id).is_some_and(|unit| {
                unit.motion.navigation.pending_quick_path_goal
                    && !unit.motion.navigation.waiting_for_path
                    && !unit
                        .aircraft.flights.artillery_barrage_transport
                        .as_ref()
                        .is_some_and(|flight| flight.uses_wing_physics())
                    && !unit.is_disabled()
                    && !unit.host_skip_dead_locomotor()
                    && !unit.is_kind_of(KindOf::Immobile)
            }) {
                self.on_waited_path_arrived(id);
            }
        }
        self.refresh_movement_goal_objects(Some(active_ids));
        self.repath_airborne_projectiles(active_ids);
        self.repath_if_move_goal_moved(active_ids);
        self.reconsider_exposed_moves(active_ids);
        let result = self.update_movement_locomotor_pass_with_effects(active_ids, dt, effects)
            .and_then(|()| self.run_over(dt, effects));
        if let Some(mut buf) = filtered_storage.take() {
            buf.clear();
            self.work.frame_scratch.movement_filtered_ids_scratch = buf;
        }
        result
    }

    #[cfg(test)]
    pub fn drain_pending_transport_exits_for_test(&mut self) {
        self.drain_pending_transport_exits().expect("transport exit succeeds");
    }

    #[cfg(test)]
    pub fn update_movement_for_test(&mut self, object_ids: &[ObjectId], dt: f32) {
        self.with_own_services_mut(|this| {
            this.update_movement(object_ids, dt)
                .expect("movement owner fixture remains valid");
        })
    }

    #[cfg(test)]
    pub fn move_object_with_pathfinding_for_test(
        &mut self,
        object_id: ObjectId,
        target_position: Vec3,
        ai_state_override: Option<AIState>,
    ) {
        self.move_object_with_pathfinding(object_id, target_position, ai_state_override);
    }
}

#[cfg(test)]
#[path = "movement_fixtures.rs"]
mod fixtures;

#[cfg(test)]
#[path = "movement_tests.rs"]
mod tests;
