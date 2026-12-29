//! Integrate motion, dispatch contacts, then settle stuns and landing audio.
use super::super::*;
use crate::read_or_recover;

mod attack_control;
mod experience;
mod radius_damage;
#[cfg(test)]
mod scheduling_tests;

fn needs_stun_or_landing(object: &Object) -> bool {
    object.motion.shock.stun_frames > 0 || object.motion.collision.landing_bounce.audio_pending > 0
}

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn tick_physics_collisions_all(&mut self) -> u32 {
        self.tick_physics_collisions_all_with_effects(&mut Default::default())
            .expect("receiving Physics tick failed")
    }

    #[cfg(test)]
    pub(crate) fn tick_physics_collisions_all_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.integrate_owned_physics_motion_with_effects(effects)?;
        self.update_owned_partition_with_effects(effects)
    }

    #[cfg(test)]
    pub(crate) fn integrate_owned_physics_motion_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.integrate_owned_physics_motion_with_stun_hint(effects)
            .map(|_| ())
    }

    pub(in super::super) fn integrate_owned_physics_motion_with_stun_hint(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let mut carriers = Vec::new();
        let lift_water = self.rules.motion_rules.enhanced() && self.timing.frame.is_multiple_of(6);
        let mut sprays = Vec::new();
        // Water picked up below may create the first mist this tick.
        let sample_air = self.rules.motion_rules.enhanced()
            && (lift_water || !self.battle.environment.atmosphere.fronts().is_empty() || !self.battle.environment.atmosphere.parcels().is_empty());
        let mut aircraft = Vec::new();
        let mut any_stun_or_bounce = false;
        let mut loose = Vec::new();
        // Per-frame blocked bookkeeping (before new collide pairs).
        // Snapshot ground heights before mut pass (terrain borrow).
        // Only mobile / physics-active bodies need terrain samples + motion step —
        // sampling every structure on Lone Eagle (~900 objs) dominated host frames.
        let mut ground_heights = std::mem::take(&mut self.work.frame_scratch.physics_ground_heights_scratch);
        ground_heights.clear();
        {
            let projectiles = self.weapons.combat_system.get_projectiles();
            let has_strike_flights = self.objects.has_neutron_missile_flights();
            let has_projectile_actors = !projectiles.is_empty()
                && projectiles
                    .values()
                    .any(|shot| shot.projectile_actor_birth.is_some());
            // Hold one terrain read guard across the entire snapshot pass
            // rather than re-acquiring the RwLock once per mobile unit.
            let terrain_owner = self.services.world_services.terrain();
            let terrain_guard = read_or_recover(terrain_owner);
            let geometry = terrain_guard.geometry();
            let terrain_gen = self.pathfinding_system.grid.terrain_gen;
            if self.work.frame_scratch.physics_ground_cache_terrain_gen != terrain_gen {
                self.work.frame_scratch.physics_ground_cache.clear();
                self.work.frame_scratch.physics_ground_cache_terrain_gen = terrain_gen;
            }
            let mut ground_cache = std::mem::take(&mut self.work.frame_scratch.physics_ground_cache);
            let enhanced = self.rules.motion_rules.enhanced();
            for (id, o) in self.objects.awake() {
                // A mutable walk of the registered roster wakes every sleeping
                // soldier. Only loose bodies need a force transfer, in the
                // same registration order as the rest of this pass.
                if enhanced && o.uses_loose_motion() {
                    // Resting boxes still take part in blasts and timers, but
                    // do not dirty their roster rows just to clear zero force.
                    if o.needs_loose_step() {
                        loose.push(*id);
                    }
                    continue;
                }
                // Collect even stationary and scripted containers before
                // motion filtering, in the original registration order.
                if !o.contained_unit_ids().is_empty() {
                    carriers.push(*id);
                }
                // The cargo delivery update already installs this plane's position.
                if self.authored_paradrop_owns_motion(*id, o) {
                    continue;
                }
                // Strike guidance already moved and collision-tested this missile.
                // Integrating its reported velocity again can retire it before impact.
                if has_strike_flights && self.objects.neutron_missile_flight(*id).is_some() && o.is_alive() {
                    continue;
                }
                if o.retired_blast_shell() || o.motion.loose.is_some() {
                    continue;
                }
                // The projectile phase advances the actor's owned flight.
                if has_projectile_actors
                    && projectiles.get(id).is_some_and(|shot| {
                        shot.projectile_actor_birth
                            .is_some_and(|birth| self.spawn_identity_matches(*id, birth.0, birth.1))
                    })
                {
                    continue;
                }
                let wreck = o.status.destroyed || !o.is_alive();
                let wreck_airborne = wreck && o.get_position().y > o.motion.surface.ground_height + 0.05;
                if (o.is_kind_of(KindOf::Immobile) || o.is_kind_of(KindOf::Structure))
                    && !o.motion.physics_motion.allow_to_fall
                    && !wreck_airborne
                    && o.motion.shock.stun_frames == 0
                    && o.motion.collision.landing_bounce.audio_pending == 0
                    && !o.motion.physics_motion.pending_ground_collide
                    && o.movement.velocity.length_squared() <= 1e-6
                    && o.motion.physics.pending_velocity_change.length_squared() <= 1e-6
                    && !o.is_physics_held()
                    && !o.is_motive(self.timing.frame)
                {
                    continue;
                }
                let physics_active = o.can_move()
                    || o.motion.shock.stun_frames > 0
                    || o.motion.collision.landing_bounce.audio_pending > 0
                    || o.motion.physics_motion.pending_ground_collide
                    || o.movement.velocity.length_squared() > 1e-6
                    || o.motion.physics.pending_velocity_change.length_squared() > 1e-6
                    || o.motion.physics_motion.allow_to_fall
                    || o.is_physics_held()
                    || o.is_motive(self.timing.frame)
                    || (o.motion.locomotor.selected_locomotor_definition.is_some()
                        && o.has_ai_update_interface()
                        && !matches!(o.motion.locomotor.loco_behavior_z, LocomotorBehaviorZ::NoZMotiveForce))
                    || wreck_airborne;
                if !physics_active {
                    continue;
                }
                if o.is_kind_of(KindOf::Structure) && !o.motion.physics_motion.allow_to_fall && !wreck_airborne {
                    continue;
                }
                let p = o.get_position();
                let x_bits = p.x.to_bits();
                let z_bits = p.z.to_bits();
                let layer_height = if let Some(&(cx, cz, cl, cached_y)) = ground_cache.get(id)
                    && cx == x_bits
                    && cz == z_bits
                    && cl == o.motion.pathfind_layer
                {
                    cached_y
                } else {
                    let terrain_y = self
                        .terrain_height_with_geometry(glam::Vec3::new(p.x, 0.0, p.z), geometry)
                        .unwrap_or(0.0);
                    let lh = self.pathfinding_system.grid.layer_height_clipped(
                        p,
                        o.motion.pathfind_layer,
                        terrain_y,
                    );
                    ground_cache.insert(*id, (x_bits, z_bits, o.motion.pathfind_layer, lh));
                    lh
                };
                if lift_water
                    && let Some(source) = crate::game_logic::atmosphere::Pickup::of(o)
                    && let Some(spray) = self.water_pickup(&terrain_guard, p, source)
                {
                    sprays.push(spray);
                }
                if (sample_air && o.is_kind_of(KindOf::Aircraft)) || (enhanced && o.under_canopy()) {
                    aircraft.push(ground_heights.len());
                }
                ground_heights.push((
                    *id,
                    std::sync::Arc::downgrade(&o.display.visual_draw_identity_token),
                    self.physics_ground_y_with_deck(o, layer_height),
                ));
            }
            self.work.frame_scratch.physics_ground_cache = ground_cache;
        }
        loose.retain(|id| {
            self.objects.get_mut(id).is_some_and(Object::admit_loose_body)
        });
        // Spend the shared reservoir in registration order after releasing
        // the terrain read guard. Dry travel stores no temporary contacts.
        for spray in sprays {
            spray.release(&mut self.battle.environment.atmosphere, &mut self.battle.environment.landscape.ground);
        }
        // Ground sampling is mass independent. Refresh nested payloads
        // before the first force is applied without another roster walk.
        for carrier in carriers {
            self.sync_contained_items_mass(carrier);
        }
        // Sample cover after all spray has entered the atmosphere, before
        // borrowing the roster for integration. Ground units need no second walk.
        // An open canopy also follows the prevailing wind in clear air.
        for index in aircraft {
            let (id, ref birth, floor) = ground_heights[index];
            let Some(o) = self.objects.get(&id) else { continue };
            if !std::ptr::eq(birth.as_ptr(), std::sync::Arc::as_ptr(&o.display.visual_draw_identity_token)) {
                continue;
            }
            let kick = self.aircraft_air_acceleration(o, floor);
            if kick != glam::Vec3::ZERO && let Some(o) = self.objects.get_mut(&id) {
                o.queue_velocity_change(kick);
            }
        }
        // The terrain reads above and this force pass visit the same receiving
        // registrations in order. Per-object work here cannot add or retire
        // Objects, so the sampled actors can be consumed as a subsequence.
        let mut physics_due = ground_heights.iter().peekable();
        let surface = self.battle.environment.ground_surface.as_ref();
        let ground = &self.battle.environment.landscape.ground;
        let rules = self.rules.motion_rules;
        let frame = self.timing.frame;
        let locomotors = self.rules.combat_rules.locomotor_definitions.receiving();
        let events = &mut self.queued_audio_events;
        self.objects.for_each_awake_mut_if(
            |id, object| {
                // A pending sound or stun needs the later pass even when
                // the actor needs no mutable work in this one.
                any_stun_or_bounce |= needs_stun_or_landing(object);
                let height = physics_due.next_if(|row| row.0 == id).map(|row| row.2);
                (height.is_some() || object.needs_physics_bookkeeping()).then_some(height)
            },
            |_, object, height| {
                object.clear_blocked_frame_state();
                if object.motion.movement_yield.move_away_frames > 0 {
                    object.tick_move_away_state(locomotors);
                }
                if object.has_temporary_ai_move() {
                    object.tick_temporary_move_overlay(
                        frame,
                        &mut crate::game_logic::ObjectAudio::queue(events),
                    );
                }
                if object.is_kind_of(KindOf::Infantry) {
                    object.observe_gait(rules.enhanced());
                }
                let Some(ground_y) = height else { return };
                if rules.enhanced() && Self::rolling_body(object, frame) {
                    return;
                }
                let (grip, drag) = object.contact_friction(rules, surface, ground, ground_y);
                object.integrate_force_with_contact(frame, grip, drag);
            },
        );
        debug_assert!(physics_due.next().is_none());
        let mut result = Ok(());
        let mut travel_pass = super::motion_sweep::TravelPass::for_movers(ground_heights.len());
        let order = super::motion_sweep::TravelPass::traffic_order(self, &ground_heights, |entry| entry.0);
        for &(id, ref birth, ground_y) in order {
            let Some(object) = self.objects.get(&id) else { continue };
            if !std::ptr::eq(birth.as_ptr(), std::sync::Arc::as_ptr(&object.display.visual_draw_identity_token)) {
                continue;
            }
            if rules.enhanced() && Self::rolling_body(object, frame) {
                self.roll_supported_body(id, effects);
                continue;
            }
            let stunned = object.is_shock_stunned() && !object.is_physics_held();
            let motion = self.swept_motion_start(id, ground_y, &mut travel_pass);
            if stunned {
                // Test the arrival cell, not the launch cell. The sampled
                // support from the sweep already includes the bridge layer.
                use crate::game_logic::object::MotionContact;
                let object = &self.objects[&id];
                let at = match &motion {
                    MotionContact::Swept(_, pos) => *pos,
                    _ => object.get_position(),
                };
                let on_deck = object.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                    || object.has_object_status_bit("DECK_HEIGHT_OFFSET");
                let (cliff, water) = if on_deck {
                    (false, false)
                } else {
                    self.sample_stun_surface_at(at)
                };
                if let Some(o) = self.objects.get_mut(&id) {
                    o.motion.surface.cell_is_cliff = cliff;
                    o.motion.surface.cell_is_underwater = water;
                    o.motion.surface.last_surface_sample = None;
                }
            }
            let driven = self.drive_owned_contact_with_effects(
                id,
                motion,
                Object::step_motion_contact_with_effects,
                effects,
            );
            self.clear_ground_rebound(id);
            if let Err(err) = driven {
                result = Err(err);
                break;
            }
            if let Some(o) = self.objects.lookup(&id) {
                any_stun_or_bounce |= needs_stun_or_landing(o);
                if o.motion.physics_motion.pending_ground_collide {
                    if let Err(err) = self.dispatch_physics_ground_collide_with_effects(id, effects)
                    {
                        result = Err(err);
                        break;
                    }
                    if self
                        .objects
                        .lookup(&id)
                        .is_some_and(needs_stun_or_landing)
                    {
                        any_stun_or_bounce = true;
                    }
                }
            }
        }
        ground_heights.clear();
        self.work.frame_scratch.physics_ground_heights_scratch = ground_heights;
        for id in loose {
            self.step_loose_body(id, effects)?;
            // A heavy landing can create the first bounce sound of this tick.
            if !any_stun_or_bounce {
                any_stun_or_bounce = self.objects.get(&id).is_some_and(needs_stun_or_landing);
            }
        }
        self.clear_old_wreckage(effects)?;
        result.map(|()| any_stun_or_bounce)
    }

    /// Original PartitionManager::update: consume first-dirty order, gather
    /// contacts while each module is visited, dispatch after the list is empty.
    /// New dirtiness from contact callbacks belongs to the next phase.
    pub(crate) fn update_owned_partition_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.with_own_services_mut(|this| this.update_owned_partition_with_effects_inner(effects))
    }

    /// Frame-loop entry point when `with_own_services_mut` is already active.
    pub(in super::super) fn update_owned_partition_within_services_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.update_owned_partition_with_effects_inner(effects)
    }

    // Keep rare gameplay interactions in a separate patch so a mass
    // of ordinary units cannot crowd them out of the contact budget.
    pub(super) fn traffic_class(&self, o: &Object) -> Option<crate::game_logic::partition_manager::TrafficClass> {
        use super::contact_policy::GroundRole;
        let owner = o.owner_player_id?;
        let role = GroundRole::active(o)?;
        if !matches!(o.ai_state(), AIState::Moving | AIState::AttackMoving | AIState::Idle | AIState::Attacking)
            || o.motion.blocking.ignored_obstacle_id.is_some() || o.transit.contained_by.is_some()
            || o.is_kind_of(KindOf::Projectile) || o.is_kind_of(KindOf::Structure)
            || o.is_kind_of(KindOf::Hulk) || o.status.no_collisions
            || o.status.destroyed || o.status.disabled_unmanned
            || o.authored_crate_collides().is_some()
            || o.get_template().destruction.veterancy_crate_collide.is_some()
            || o.get_template().draw.receiving_client_template.as_ref().is_some_and(|t| t.has_fire_weapon_collide)
            || self.economy.income.host_money_crates.contains(o.id) || self.economy.infrastructure.railroad.get(o.id).is_some()
        {
            return None;
        }
        Some((owner, o.motion.pathfind_layer, role == GroundRole::Walker))
    }

    fn update_owned_partition_with_effects_inner(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let mut contacts_solver = super::world_contacts::WorldContacts::default();
        if !self.partition_manager.has_receiving_dirty() {
            // A turret-only change need not dirty the chassis cells. Do
            // not advance unrelated overlap timers on this quiet path.
            contacts_solver.resolve_attachments(self);
            contacts_solver.commit(self, effects);
            return Ok(0);
        }
        let mut contacts = std::mem::take(&mut self.work.frame_scratch.partition_contacts_scratch);
        // Gather large formations from one immutable set of current
        // poses. No callback runs between stamping and gathering. Small
        // groups and classic rules retain interleaved maintenance.
        let large = self.rules.motion_rules.enhanced() && self.objects.registered_len() >= 256;
        let batch = large && self.partition_manager.many_dirty();
        let mut patches = crate::game_logic::partition_manager::ContactPatches::new(self.timing.frame);
        if batch {
            let objects = &self.objects;
            self.partition_manager.refresh_moving_cells(|id| {
                let o = &objects[&ObjectId(id)];
                let at = o.get_position();
                (at.x, at.z, super::collide_dispatch::host_object_footprint(o))
            });
        }
        while let Some(dirty) = self.partition_manager.take_next_receiving_dirty() {
            let id = ObjectId(dirty.object_id);
            let object = self.objects.get(&id).expect(
                "attached partition dirty Object remains installed until physical retirement",
            );
            assert!(
                dirty.matches(&object.display.visual_draw_identity_token),
                "partition phase cannot consume a different Object lifetime"
            );
            if dirty.update_cells {
                let position = object.get_position();
                if !batch {
                    let footprint = super::collide_dispatch::host_object_footprint(object);
                    self.partition_manager.register_object_geometry(id.0, position.x, position.z, footprint);
                }
                let (changed, cell) = self
                    .partition_manager
                    .scalar_cell_observation(id.0, position.x, position.z);
                if changed {
                    let object = self.objects.get_mut(&id).expect("partition actor");
                    object.handle_partition_cell_maintenance_with_partition_owner(
                        &mut self.partition_manager,
                    );
                    self.partition_manager
                        .finish_scalar_cell_observation(id.0, cell);
                }
            }
            // End the cell-maintenance mutable loan before neighboring actors
            // are observed. The same installed birth remains the contact source.
            let object = self.objects.get(&id).expect("partition-maintained Object");
            if dirty.check_collisions && !object.is_kind_of(KindOf::Immobile) {
                let partition = &self.partition_manager;
                let objects = &self.objects;
                let bounds = super::motion_sweep::ContactBounds::of(object);
                let previous = contacts.len();
                partition.collect_reachable_contacts(
                    object,
                    bounds.position,
                    bounds.radius,
                    &mut contacts,
                    batch.then_some(&mut patches),
                    |other| self.traffic_class(objects.get(&ObjectId(other))?),
                    |other| {
                        let other_object = objects.get(&ObjectId(other))?;
                        bounds.may_touch(other_object).then_some(other_object)
                    },
                );
                let added = contacts.len() - previous;
                if added > self.work.tick_work.busiest_contact.map_or(0, |(_, n)| n) {
                    self.work.tick_work.busiest_contact = Some((id.0, added));
                }
            }
        }
        self.work.tick_work.contacts += contacts.len();
        // PartitionContactList::addToContactList prepends each first pair.
        let mut handled = 0u32;
        let mut result = Ok(());
        for (first, second) in contacts.reversed() {
            let a_id = ObjectId(first.id);
            let b_id = ObjectId(second.id);
            let (Some(a), Some(b)) = (self.objects.get(&a_id), self.objects.get(&b_id)) else {
                continue;
            };
            if !self
                .partition_manager
                .contact_object_is_current(first, a)
                || !self
                    .partition_manager
                    .contact_object_is_current(second, b)
            {
                continue;
            }
            // Wrecks often disable collision callbacks. Use the same
            // partition pair and exact footprint before that early exit.
            if self.rules.motion_rules.enhanced() {
                use super::contact_policy::tread_on_wreck;
                let crushed = if tread_on_wreck(a, b) {
                    Some(b_id)
                } else if tread_on_wreck(b, a) {
                    Some(a_id)
                } else {
                    None
                };
                if let Some(id) = crushed {
                    // Glancing contact can roll a loose shell clear. Preserve
                    // crushing for a direct overrun or a fixed death shell.
                    let (driver, shell) = if id == b_id { (a, b) } else { (b, a) };
                    let travel = driver.movement.velocity.with_y(0.).normalize_or_zero();
                    let offset = (shell.get_position() - driver.get_position()).with_y(0.);
                    let side = travel.cross(offset).y.abs();
                    if shell.loose_remnant()
                        && side > driver.geometry_info().minor_radius.max(1.) * 0.45
                        && contacts_solver.receive(self, driver, shell)
                    {
                        handled = handled.saturating_add(1);
                        continue;
                    }
                    let Some(wreck) = self.objects.get_mut(&id) else {
                        continue;
                    };
                    // Retire the physical shell and its mesh together. The
                    // death owner still dispatches scheduled weapons and credit.
                    super::contact_policy::flatten_wreck(wreck);
                    if let Some(terrain) = effects.terrain.as_deref_mut() {
                        let p = wreck.get_position().with_y(wreck.motion.surface.ground_height);
                        let radius = wreck.geometry_info().major_radius.clamp(3., 24.);
                        terrain.add_world_scorch(p, radius, (id.0 % 4) as i32);
                    }
                    continue;
                }
            }
            if self.objects.is_resting(&a_id) && self.objects.is_resting(&b_id) {
                continue;
            }
            if a.status.no_collisions || b.status.no_collisions {
                continue;
            }
            let Some((contact_point, _)) = super::collide_dispatch::host_geom_collides(a, b) else {
                continue;
            };
            let a_radius = a.physics_on_collide_radius();
            let b_radius = b.physics_on_collide_radius();
            if contacts_solver.receive(self, a, b) {
                handled = handled.saturating_add(1);
                continue;
            }
            // Main actors dispatch receiving modules in try_physics_collide.
            // Core OBJECT_REGISTRY is a different world and must not be probed.
            let separated = contacts_solver.separated_last_pair();
            match self.try_physics_contact_after_separation(
                a_id,
                b_id,
                a_radius,
                Some(contact_point),
                effects,
                separated,
            ) {
                Ok(true) => handled = handled.saturating_add(1),
                Ok(false) => {}
                Err(err) => {
                    result = Err(err);
                    break;
                }
            }
            let reverse = self
                .objects
                .get(&a_id)
                .is_some_and(|object| !object.status.destroyed)
                && self
                    .objects
                    .get(&b_id)
                    .is_some_and(|object| !object.status.destroyed);
            if reverse {
                match self.try_physics_contact_with_effects(
                    b_id,
                    a_id,
                    b_radius,
                    Some(contact_point),
                    effects,
                ) {
                    Ok(true) => handled = handled.saturating_add(1),
                    Ok(false) => {}
                    Err(err) => {
                        result = Err(err);
                        break;
                    }
                }
            }
            // Source rereads partition attachment after both onCollide calls.
            // Contact-caused geometry replacement may have a NEW module.
            for id in [a_id, b_id] {
                if let Some(object) = self.objects.get(&id) {
                    if !object.status.destroyed && !object.is_kind_of(KindOf::Immobile) {
                        self.partition_manager.mark_receiving_object_dirty(
                            id.0,
                            &object.display.visual_draw_identity_token,
                            false,
                        );
                    }
                }
            }
        }
        contacts.clear();
        self.work.frame_scratch.partition_contacts_scratch = contacts;
        result?;
        contacts_solver.resolve_attachments(self);
        contacts_solver.commit(self, effects);
        self.finish_contact_frame();
        Ok(handled)
    }

    #[cfg(test)]
    pub(crate) fn tick_shock_stun_all(&mut self) {
        // A complete world tick for fixtures that request shock motion.
        let mut effects = Default::default();
        self.integrate_owned_physics_motion_with_effects(&mut effects)
            .expect("receiving shock motion failed");
        self.finish_stuns_and_queue_landing_audio();
    }

    pub(super) fn finish_stuns_and_queue_landing_audio(&mut self) {
        // Include bounce_audio_pending so land audio drains even after stun ends.
        let ids: Vec<ObjectId> = self
            .objects
            .candidates(Self::STUN_OR_LANDING)
            .filter(|(_, o)| needs_stun_or_landing(o))
            .map(|(id, _)| *id)
            .collect();
        let mut bounce_audio: Vec<(ObjectId, String, glam::Vec3, f32)> = Vec::new();
        for id in ids {
            if let Some(o) = self.objects.get_mut(&id) {
                o.finish_shock_motion();
                if o.motion.collision.landing_bounce.audio_pending == 0 {
                    continue;
                }
            }
            let muffled = self.rules.motion_rules.enhanced()
                && self.objects.lookup(&id).is_some_and(|o| {
                    if o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                        || o.has_object_status_bit("DECK_HEIGHT_OFFSET")
                    {
                        return false;
                    }
                    let p = o.get_position();
                    self.is_underwater_at(p)
                        || self.battle.environment.ground_surface.as_ref()
                            .and_then(|map| map.at(p.x, p.z))
                            .is_some_and(|m| m.muffles_impacts())
                });
            if let Some(o) = self.objects.get_mut(&id) {
                while let Some((name, vol)) = o.take_bounce_audio_pending() {
                    // Enhanced: sand, snow, mud and water swallow the knock.
                    if !muffled {
                        bounce_audio.push((id, name, o.get_position(), vol));
                    }
                }
            }
        }
        // C++ TheAudio->addAudioEvent bounce.
        for (id, name, pos, vol) in bounce_audio {
            let pri = (64.0 + vol * 136.0).clamp(0.0, 255.0) as u8;
            self.queue_audio_event(
                AudioEventRequest::new(&name)
                    .with_object(id)
                    .with_position(pos)
                    .with_priority(pri),
            );
        }
    }
}
