impl GameLogic {
    pub(crate) fn spawn_countermeasure_flare_object_with_effects(
        &mut self,
        aircraft_id: ObjectId,
        volley_index: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let tree_move_frame = self.timing.frame;
        use generals_sim::combat::countermeasures::{
            FLARE_LIFETIME_FRAMES, FLARE_MAX_HEALTH, FLARE_TEMPLATE_NAME, VOLLEY_SIZE,
            flare_volley_motive_force,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        if !self.definitions.templates.contains_key(FLARE_TEMPLATE_NAME) {
            let mut t = ThingTemplate::new(FLARE_TEMPLATE_NAME);
            t.add_kind_of(KindOf::Projectile)
                .set_health(FLARE_MAX_HEALTH)
                .set_cost(0, 0);
            self.definitions.templates.insert(FLARE_TEMPLATE_NAME.to_string(), t);
        }
        let (team, origin, ori, vel, facing, speed, owner_player_id) = {
            let o = self.objects.get(&aircraft_id)?;
            let owner_player_id = if o.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(o)?)
            } else {
                None
            };
            let facing = o.unit_direction_xz();
            let vel = o.physical_velocity();
            let speed = vel.length();
            (
                o.team,
                o.get_position(),
                o.get_orientation(),
                vel,
                facing,
                speed,
                owner_player_id,
            )
        };
        // C++ launchVolley: spawn at aircraft pose, not a static ring.
        let fid = self.create_object_for_owner_or_team_with_effects(
            FLARE_TEMPLATE_NAME,
            team,
            owner_player_id,
            origin,
            None,
            effects,
        )?;
        let expires = self.timing.frame.saturating_add(FLARE_LIFETIME_FRAMES.max(1));
        if let Some(o) = self.objects.get_mut(&fid) {
            let _ = o;
            if !self.set_owned_object_position_with_effects(fid, origin, tree_move_frame, effects) {
                return None;
            }
            let o = self.objects.get_mut(&fid)?;
            o.set_orientation_with_partition_owner(ori, &mut self.partition_manager);
            o.add_velocity(vel);
            let (mx, my, mz) = flare_volley_motive_force(facing, volley_index, VOLLEY_SIZE, speed);
            o.apply_motive_force(glam::Vec3::new(mx, my, mz), self.timing.frame);
            o.apply_pending_velocity_change();
            o.effects.payload.countermeasure_flare = true;
            o.effects.payload.countermeasure_flare_expires_frame = Some(expires);
            o.work.producer_id = Some(aircraft_id);
            o.active_body_ledger.health.maximum = FLARE_MAX_HEALTH;
            Self::write_object_health_authority_aware(o, FLARE_MAX_HEALTH, &mut self.feedback.health_events);
            o.armament.weapon = None;
            o.armament.secondary_weapon = None;
        }
        self.special_ops.countermeasures.record_flare_spawned(1);
        self.special_ops.countermeasures.record_flare_id(aircraft_id, fid);
        Some(fid)
    }

    #[cfg(test)]
    pub fn flush_countermeasure_flare_spawns(&mut self) {
        self.flush_countermeasure_flare_spawns_with_effects(&mut Default::default())
    }

    pub(crate) fn flush_countermeasure_flare_spawns_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.update_countermeasure_volleys();
        let pending = self.special_ops.countermeasures.take_pending_flare_spawns();
        for spawn in pending {
            let _ = self.spawn_countermeasure_flare_object_with_effects(
                spawn.aircraft_id,
                spawn.volley_index,
                effects,
            );
        }
    }

    /// C++ CountermeasuresBehavior::update volley launch while airborne.
    pub fn update_countermeasure_volleys(&mut self) {
        use generals_sim::combat::countermeasures::update_countermeasures;
        let frame = self.timing.frame;
        let ids = self.special_ops.countermeasures.aircraft_ids();
        for id in ids {
            // CountermeasuresBehavior.cpp:190-197 leaves the entire update —
            // including flare-list validation — asleep for dead or inactive
            // modules. Validation itself is lines 199-212.
            let behavior_update_active = self.objects.get(&id).is_some_and(|o| {
                o.is_alive()
                    && generals_sim::combat::countermeasures::aircraft_has_countermeasures_upgrade(
                        &o.armament.upgrades.applied_upgrades,
                    )
            });
            if behavior_update_active {
                let objects = &self.objects;
                self.special_ops.countermeasures
                    .validate_countermeasure_objects(id, |flare_id| {
                        objects.get(&flare_id).is_some()
                    });
            }
            let airborne = behavior_update_active
                && self
                    .objects
                    .get(&id)
                    .is_some_and(|o| o.status.airborne_target);
            update_countermeasures(&mut self.special_ops.countermeasures, id, frame, airborne);
        }
    }

    #[cfg(test)]
    pub fn update_countermeasure_flare_objects(&mut self) {
        self.update_countermeasure_flare_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_countermeasure_flare_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        let frame = self.timing.frame;
        let live: Vec<ObjectId> = self
            .objects
            .awake()
            .filter(|(_, o)| o.effects.payload.countermeasure_flare)
            .map(|(id, _)| *id)
            .collect();
        if live.is_empty() {
            return;
        }
        for id in live {
            if let Some(o) = self.objects.get_mut(&id) {
                o.apply_pending_velocity_change();
                let p = o.get_position() + o.velocity_per_tick();
                self.set_owned_object_position_with_effects(id, p, tree_move_frame, effects);
            }
        }
        let due: Vec<(ObjectId, Option<ObjectId>)> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.effects.payload.countermeasure_flare {
                    return None;
                }
                if let Some(exp) = o.effects.payload.countermeasure_flare_expires_frame {
                    if exp <= frame {
                        return Some((*id, o.work.producer_id));
                    }
                }
                None
            })
            .collect();
        for (id, producer) in due {
            if let Some(o) = self.objects.get_mut(&id) {
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.effects.payload.countermeasure_flare = false;
            }
            if let Some(pid) = producer {
                self.special_ops.countermeasures.retire_flare(pid, id);
            }
            let _ = self.mark_object_for_destruction_with_effects(id, None, effects);
        }
    }
}
