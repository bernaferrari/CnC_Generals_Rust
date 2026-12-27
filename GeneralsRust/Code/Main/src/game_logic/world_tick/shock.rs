//! Host tick `impl GameLogic` — `shock`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

use crate::read_or_recover;

fn needs_stun_or_landing(object: &Object) -> bool {
    object.shock.stun_frames > 0 || object.landing_bounce.audio_pending > 0
}

// C++ Weapon.cpp uses source->getRelationship(victim) only for
// DOESNT_AFFECT_SIMILAR, then reverses the query for the radius mask.
fn receiving_shock_splash_source_to_victim_relationship(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    source_owner: Option<u32>,
    source_team_id: Option<u32>,
    source_team_instance: &str,
    source_is_defector: bool,
    victim: &crate::game_logic::object::Object,
) -> game_engine::common::game_common::Relationship {
    use game_engine::common::game_common::Relationship;

    if source_is_defector {
        Relationship::Neutral
    } else if victim.is_undetected_defector() {
        Relationship::Allies
    } else {
        GameLogic::object_relationship_from_identities(
            team_factory,
            players,
            source_owner,
            source_team_id,
            source_team_instance,
            victim.owner_player_id,
            victim.team_instance_id,
            &victim.team_instance_name,
        )
    }
}

fn receiving_shock_splash_victim_to_source_relationship(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    source_owner: Option<u32>,
    source_team_id: Option<u32>,
    source_team_instance: &str,
    source_is_defector: bool,
    victim: &crate::game_logic::object::Object,
) -> game_engine::common::game_common::Relationship {
    use game_engine::common::game_common::Relationship;

    if victim.is_undetected_defector() {
        Relationship::Neutral
    } else if source_is_defector {
        Relationship::Allies
    } else {
        GameLogic::object_relationship_from_identities(
            team_factory,
            players,
            victim.owner_player_id,
            victim.team_instance_id,
            &victim.team_instance_name,
            source_owner,
            source_team_id,
            source_team_instance,
        )
    }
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
        let lift_water = self.motion_rules.enhanced() && self.frame.is_multiple_of(6);
        let mut sprays = Vec::new();
        // Water picked up below may create the first mist this tick.
        let sample_air = self.motion_rules.enhanced()
            && (lift_water || !self.atmosphere.fronts().is_empty() || !self.atmosphere.parcels().is_empty());
        let mut aircraft = Vec::new();
        let mut any_stun_or_bounce = false;
        let mut loose = Vec::new();
        // Per-frame blocked bookkeeping (before new collide pairs).
        // Snapshot ground heights before mut pass (terrain borrow).
        // Only mobile / physics-active bodies need terrain samples + motion step —
        // sampling every structure on Lone Eagle (~900 objs) dominated host frames.
        let mut ground_heights = std::mem::take(&mut self.physics_ground_heights_scratch);
        ground_heights.clear();
        {
            let projectiles = self.combat_system.get_projectiles();
            let has_strike_flights = self.objects.has_neutron_missile_flights();
            let has_projectile_actors = !projectiles.is_empty()
                && projectiles
                    .values()
                    .any(|shot| shot.projectile_actor_birth.is_some());
            // Hold one terrain read guard across the entire snapshot pass
            // rather than re-acquiring the RwLock once per mobile unit.
            let terrain_owner = self.world_services.terrain();
            let terrain_guard = read_or_recover(terrain_owner);
            let geometry = terrain_guard.geometry();
            let terrain_gen = self.pathfinding_system.grid.terrain_gen;
            if self.physics_ground_cache_terrain_gen != terrain_gen {
                self.physics_ground_cache.clear();
                self.physics_ground_cache_terrain_gen = terrain_gen;
            }
            let mut ground_cache = std::mem::take(&mut self.physics_ground_cache);
            let enhanced = self.motion_rules.enhanced();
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
                if o.retired_blast_shell() || o.loose.is_some() {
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
                let wreck_airborne = wreck && o.get_position().y > o.ground_height + 0.05;
                if (o.is_kind_of(KindOf::Immobile) || o.is_kind_of(KindOf::Structure))
                    && !o.physics_motion.allow_to_fall
                    && !wreck_airborne
                    && o.shock.stun_frames == 0
                    && o.landing_bounce.audio_pending == 0
                    && !o.physics_motion.pending_ground_collide
                    && o.movement.velocity.length_squared() <= 1e-6
                    && o.physics_accel.length_squared() <= 1e-6
                    && !o.is_physics_held()
                    && !o.is_motive(self.frame)
                {
                    continue;
                }
                let physics_active = o.can_move()
                    || o.shock.stun_frames > 0
                    || o.landing_bounce.audio_pending > 0
                    || o.physics_motion.pending_ground_collide
                    || o.movement.velocity.length_squared() > 1e-6
                    || o.physics_accel.length_squared() > 1e-6
                    || o.physics_motion.allow_to_fall
                    || o.is_physics_held()
                    || o.is_motive(self.frame)
                    || (o.selected_locomotor_definition.is_some()
                        && o.has_ai_update_interface()
                        && !matches!(o.loco_behavior_z, LocomotorBehaviorZ::NoZMotiveForce))
                    || wreck_airborne;
                if !physics_active {
                    continue;
                }
                if o.is_kind_of(KindOf::Structure) && !o.physics_motion.allow_to_fall && !wreck_airborne {
                    continue;
                }
                let p = o.get_position();
                let x_bits = p.x.to_bits();
                let z_bits = p.z.to_bits();
                let layer_height = if let Some(&(cx, cz, cl, cached_y)) = ground_cache.get(id)
                    && cx == x_bits
                    && cz == z_bits
                    && cl == o.pathfind_layer
                {
                    cached_y
                } else {
                    let terrain_y = self
                        .terrain_height_with_geometry(glam::Vec3::new(p.x, 0.0, p.z), geometry)
                        .unwrap_or(0.0);
                    let lh = self.pathfinding_system.grid.layer_height_clipped(
                        p,
                        o.pathfind_layer,
                        terrain_y,
                    );
                    ground_cache.insert(*id, (x_bits, z_bits, o.pathfind_layer, lh));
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
                    std::sync::Arc::downgrade(&o.visual_draw_identity_token),
                    self.physics_ground_y_with_deck(o, layer_height),
                ));
            }
            self.physics_ground_cache = ground_cache;
        }
        loose.retain(|id| {
            self.objects.get_mut(id).is_some_and(Object::admit_loose_body)
        });
        // Spend the shared reservoir in registration order after releasing
        // the terrain read guard. Dry travel stores no temporary contacts.
        for spray in sprays {
            spray.release(&mut self.atmosphere, &mut self.landscape.ground);
        }
        // Ground sampling is mass independent. Refresh nested payloads
        // before the first force is applied without another roster walk.
        for carrier in carriers {
            self.sync_contained_items_mass(carrier);
        }
        // Sample cover after all spray has entered the atmosphere, before
        // borrowing the roster for integration. Ground units need no second walk.
        if !self.atmosphere.fronts().is_empty() || !self.atmosphere.parcels().is_empty() {
            for index in aircraft {
                let (id, ref birth, floor) = ground_heights[index];
                let Some(o) = self.objects.get(&id) else { continue };
                if !std::ptr::eq(birth.as_ptr(), std::sync::Arc::as_ptr(&o.visual_draw_identity_token)) {
                    continue;
                }
                let kick = self.aircraft_air_acceleration(o, floor);
                if kick != glam::Vec3::ZERO && let Some(o) = self.objects.get_mut(&id) {
                    o.accumulate_acceleration(kick);
                }
            }
        }
        // The terrain reads above and this force pass visit the same receiving
        // registrations in order. Per-object work here cannot add or retire
        // Objects, so the sampled actors can be consumed as a subsequence.
        let mut physics_due = ground_heights.iter().peekable();
        let surface = self.ground_surface.as_ref();
        let ground = &self.landscape.ground;
        let rules = self.motion_rules;
        let frame = self.frame;
        let locomotors = self.locomotor_definitions.receiving();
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
                if object.movement_yield.move_away_frames > 0 {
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
            if !std::ptr::eq(birth.as_ptr(), std::sync::Arc::as_ptr(&object.visual_draw_identity_token)) {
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
                let on_deck = object.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                    || object.has_object_status_bit("DECK_HEIGHT_OFFSET");
                let (cliff, water) = if on_deck {
                    (false, false)
                } else {
                    self.sample_stun_surface_at(at)
                };
                if let Some(o) = self.objects.get_mut(&id) {
                    o.cell_is_cliff = cliff;
                    o.cell_is_underwater = water;
                    o.last_surface_sample = None;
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
                if o.physics_motion.pending_ground_collide {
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
        self.physics_ground_heights_scratch = ground_heights;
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
            || o.ignored_obstacle_id.is_some() || o.contained_by.is_some()
            || o.is_kind_of(KindOf::Projectile) || o.is_kind_of(KindOf::Structure)
            || o.is_kind_of(KindOf::Hulk) || o.status.no_collisions
            || o.status.destroyed || o.status.disabled_unmanned
            || o.authored_crate_collides().is_some()
            || o.get_template().veterancy_crate_collide.is_some()
            || o.get_template().receiving_client_template.as_ref().is_some_and(|t| t.has_fire_weapon_collide)
            || self.host_money_crates.contains(o.id) || self.railroad.get(o.id).is_some()
        {
            return None;
        }
        Some((owner, o.pathfind_layer, role == GroundRole::Walker))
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
        let mut contacts = std::mem::take(&mut self.partition_contacts_scratch);
        // Gather large formations from one immutable set of current
        // poses. No callback runs between stamping and gathering. Small
        // groups and classic rules retain interleaved maintenance.
        let large = self.motion_rules.enhanced() && self.objects.registered_len() >= 256;
        let batch = large && self.partition_manager.many_dirty();
        let mut patches = crate::game_logic::partition_manager::ContactPatches::new(self.frame);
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
                dirty.matches(&object.visual_draw_identity_token),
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
                if added > self.tick_work.busiest_contact.map_or(0, |(_, n)| n) {
                    self.tick_work.busiest_contact = Some((id.0, added));
                }
            }
        }
        self.tick_work.contacts += contacts.len();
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
            if self.motion_rules.enhanced() {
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
                        let p = wreck.get_position().with_y(wreck.ground_height);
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
                            &object.visual_draw_identity_token,
                            false,
                        );
                    }
                }
            }
        }
        contacts.clear();
        self.partition_contacts_scratch = contacts;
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
                if o.landing_bounce.audio_pending == 0 {
                    continue;
                }
            }
            let muffled = self.motion_rules.enhanced()
                && self.objects.lookup(&id).is_some_and(|o| {
                    if o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                        || o.has_object_status_bit("DECK_HEIGHT_OFFSET")
                    {
                        return false;
                    }
                    let p = o.get_position();
                    self.is_underwater_at(p)
                        || self.ground_surface.as_ref()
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

    #[cfg(test)]
    pub(crate) fn apply_shock_wave_at_impact(
        &mut self,
        impact: glam::Vec3,
        source_pos: glam::Vec3,
        search_radius: f32,
        rule: &generals_sim::weapon::WeaponDefinition,
        skip_id: Option<ObjectId>,
    ) -> u32 {
        use crate::game_logic::weapon_bootstrap::compute_shock_wave_force;

        let amount = rule.shock_wave_amount;
        let radius = rule.shock_wave_radius;
        let taper = rule.shock_wave_taper_off;
        if amount <= 0.0 || radius <= 0.0 || search_radius <= 0.0 {
            return 0;
        }
        let r2 = search_radius * search_radius;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if skip_id == Some(*id) {
                    return None;
                }
                if !obj.is_alive() {
                    return None;
                }
                let p = obj.get_position();
                let dx = p.x - impact.x;
                let dz = p.z - impact.z;
                if dx * dx + dz * dz > r2 {
                    return None;
                }
                Some(*id)
            })
            .collect();
        let mut n = 0u32;
        for id in ids {
            let pos = match self.objects.lookup(&id) {
                Some(o) => o.get_position(),
                None => continue,
            };
            let Some(force) = compute_shock_wave_force(source_pos, pos, amount, radius, taper)
            else {
                continue;
            };
            if let Some(o) = self.objects.get_mut(&id) {
                if o.apply_shock_wave_impulse_with_operation(
                    force,
                    self.frame,
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                ) {
                    n = n.saturating_add(1);
                }
            }
        }
        n
    }

    /// Execute residual radius splash victims with `dealDamageInternal`'s
    /// sim-owned victim admission, hit construction, cone, and shock force.
    /// Hosts retain partition enumeration, object lookup, Body/death execution,
    /// physics impulse execution, and presentation effects.
    fn execute_sim_admitted_radius_splash(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        excluded_victim: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        filter_enclosing_hidden: bool,
        team_relationship_fallback: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        use game_engine::common::game_common::Relationship;
        use generals_sim::combat::damage_admission::{
            DamageHitWeaponFacts, DamageSourceFacts, RadiusVictimAdmission,
        };

        let max_r = primary_radius.max(secondary_radius);
        if max_r <= 0.0 {
            if self.motion_rules.enhanced()
                && let Some(rule) = native_rule
                && rule.shock_wave_amount > 0.
                && rule.shock_wave_radius > 0.
            {
                self.atmosphere.release_pressure(
                    impact,
                    attacker_id.0,
                    rule.shock_wave_radius,
                    rule.shock_wave_amount * 0.5,
                    false,
                );
            }
            return Ok(0);
        }
        let (
            shooter_template,
            attacker_owner,
            attacker_team_id,
            attacker_team_instance,
            attacker_producer,
            attacker_is_defector,
        ) = self
            .objects
            .lookup(&attacker_id)
            .map(|a| {
                (
                    a.template_name.clone(),
                    a.owner_player_id,
                    a.team_instance_id,
                    a.team_instance_name.clone(),
                    a.producer_id,
                    a.is_undetected_defector(),
                )
            })
            .unwrap_or_default();
        let (shock_wave_amount, shock_wave_radius, shock_wave_taper_off) =
            native_rule.map_or((0.0, 0.0, 0.0), |rule| {
                (rule.shock_wave_amount, rule.shock_wave_radius, rule.shock_wave_taper_off)
            });
        let weapon_name = native_rule.map(|rule| rule.name.as_str());
        let radius_damage_angle = native_rule.map_or(std::f32::consts::PI, |rule| rule.radius_damage_angle);
        let affects = native_rule.map_or(generals_sim::weapon::WeaponAffectsMask::DEFAULT, |rule| rule.affects_mask.bits());
        let damage_type = native_rule.map_or(crate::game_logic::combat::DamageType::Explosive, |rule| {
            crate::game_logic::armor::map_store_damage_type(rule.damage_type)
        });
        let death_type = native_rule.map_or(crate::game_logic::host_usa_pilot::HostDeathType::Normal, |rule| {
            crate::game_logic::host_usa_pilot::HostDeathType::from_store(rule.death_type)
        });

        self.deliver_air_impact(
            impact,
            max_r,
            damage_type,
            primary_damage.max(secondary_damage),
            shock_wave_amount,
            shock_wave_radius,
            attacker_id,
        );
        if self.harms_through_ground(damage_type, attacker_id) {
            return Ok(0);
        }
        // Weapon.cpp:1283 iterateObjectsInRange — partition fastest-iterator
        // order, never HostObjectStore registration order. Distances freeze at
        // iterator creation; admission and pose are live at each victim's turn.
        let tunnel_held: std::collections::HashSet<u32> = if filter_enclosing_hidden {
            self.tunnel_network
                .occupant_player_ids()
                .into_iter()
                .flat_map(|pid| self.tunnel_network.contained_for_player(pid))
                .map(|id| id.0)
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        let ordered_ids =
            self.partition_manager
                .ids_in_radius_iterator_order(impact.x, impact.z, max_r, |_| true);
        let candidates: Vec<(ObjectId, f32)> = ordered_ids
            .into_iter()
            .filter_map(|raw| {
                let id = ObjectId(raw);
                if id == excluded_victim {
                    return None;
                }
                let obj = self.objects.lookup(&id)?;
                if !obj.is_alive() || obj.is_eject_invulnerable() {
                    return None;
                }
                if tunnel_held.contains(&id.0) {
                    return None;
                }
                // The enclosing-container test is frozen at candidate
                // collection, before any victim callback can change riders.
                if filter_enclosing_hidden
                    && obj.contained_by.is_some_and(|container| {
                        self.objects.get_registered(&id).is_some()
                            && self
                                .objects
                                .lookup(&container)
                                .is_some_and(|container| container.is_enclosing_container_for(obj))
                    })
                {
                    return None;
                }
                let distance_squared =
                    crate::game_logic::combat::splash_distance_squared(impact, obj);
                (distance_squared < max_r * max_r).then_some((id, distance_squared))
            })
            .collect();

        let host_to_cpp = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let cpp_to_host = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let mut hits = 0u32;
        for (id, distance_squared) in candidates {
            let (hit, shock, offset) = {
                let Some(obj) = self.objects.lookup(&id) else {
                    continue;
                };
                // Earlier victims may synchronously kill another snapshotted
                // candidate through onDie. Re-fetch instead of replaying that hit.
                if !obj.is_alive() || obj.is_eject_invulnerable() {
                    continue;
                }
                let victim_pos = obj.get_position();
                let source = self.objects.lookup(&attacker_id);
                let source_present = source.is_some();
                let (source_pos, source_x_axis) =
                    crate::game_logic::combat::splash_cone_source(source);
                let source_to_victim = || {
                    let relationship = receiving_shock_splash_source_to_victim_relationship(
                        &self.team_factory,
                        &self.players,
                        attacker_owner,
                        attacker_team_id,
                        &attacker_team_instance,
                        attacker_is_defector,
                        obj,
                    );
                    if team_relationship_fallback
                        && attacker_owner.is_none()
                        && obj.owner_player_id.is_none()
                        && relationship == Relationship::Neutral
                    {
                        // C++ Team-only fallback when neither object has an owner.
                        if attacker_team == obj.team {
                            Relationship::Allies
                        } else if attacker_team != Team::Neutral && obj.team != Team::Neutral {
                            Relationship::Enemies
                        } else {
                            Relationship::Neutral
                        }
                    } else {
                        relationship
                    }
                };
                let victim_to_source = || {
                    let relationship = receiving_shock_splash_victim_to_source_relationship(
                        &self.team_factory,
                        &self.players,
                        attacker_owner,
                        attacker_team_id,
                        &attacker_team_instance,
                        attacker_is_defector,
                        obj,
                    );
                    if team_relationship_fallback
                        && attacker_owner.is_none()
                        && obj.owner_player_id.is_none()
                        && relationship == Relationship::Neutral
                    {
                        // C++ Team-only fallback when neither object has an owner.
                        if obj.team == attacker_team {
                            Relationship::Allies
                        } else if obj.team != Team::Neutral {
                            Relationship::Enemies
                        } else {
                            Relationship::Neutral
                        }
                    } else {
                        relationship
                    }
                };
                // Weapon.cpp:1313-1376. Sim owns KILLS_SELF precedence,
                // self/producer, similar/airborne gates, relationship-mask order,
                // and the lazy fact order. The excluded direct victim never enters
                // this residual splash executor, so no candidate is primary here.
                let admission =
                    generals_sim::combat::damage_admission::evaluate_radius_victim_admission(
                        affects,
                        source_present,
                        attacker_id,
                        id,
                        false,
                        attacker_producer,
                        || {
                            crate::game_logic::weapon_bootstrap::receiving_splash_templates_equivalent(
                            &self.templates,
                            &shooter_template,
                            &obj.template_name,
                        )
                        },
                        source_to_victim,
                        || obj.is_significantly_above_terrain(),
                        victim_to_source,
                    );
                let kills_self = match admission {
                    RadiusVictimAdmission::Admit => false,
                    RadiusVictimAdmission::KillSelf => true,
                    RadiusVictimAdmission::Skip => continue,
                };
                let source_position_cpp = source_pos.map(host_to_cpp);
                let source_x_axis_cpp = source_x_axis.map(host_to_cpp);
                // Weapon.cpp:1393-1408. The cone uses source and victim positions
                // live at this victim's turn.
                if !generals_sim::combat::damage_admission::radius_damage_cone_allows(
                    radius_damage_angle,
                    source_position_cpp,
                    source_x_axis_cpp,
                    host_to_cpp(victim_pos),
                ) {
                    continue;
                }
                let source_facts = if source_present {
                    source_position_cpp.map(|position| DamageSourceFacts {
                        position,
                        x_axis: source_x_axis_cpp.unwrap_or(Vec3::ZERO),
                        producer_id: attacker_producer,
                        controlling_player_mask: attacker_owner
                            .map(|pid| 1u32 << pid.min(31))
                            .unwrap_or(0),
                        projectile_launcher_id: None,
                    })
                } else {
                    None
                };
                // Weapon.cpp:1378-1468. Amount-band selection, KILLS_SELF,
                // shock-vector input construction, attribution, and mask inputs
                // are sim-owned. C++ attempts even a zero-damage victim hit.
                let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
                    id,
                    host_to_cpp(victim_pos),
                    distance_squared,
                    kills_self,
                    source_facts,
                    DamageHitWeaponFacts {
                        source_id: attacker_id,
                        primary_damage,
                        secondary_damage,
                        primary_radius,
                        shock_wave_amount,
                        shock_wave_radius,
                        shock_wave_taper_off,
                    },
                );
                let shock = generals_sim::combat::damage_admission::evaluate_shockwave_force(
                    hit.shock_wave_vector,
                    shock_wave_amount,
                    hit.shock_wave_radius,
                    hit.shock_wave_taper_off,
                )
                .map(cpp_to_host);
                (hit, shock, victim_pos - impact)
            };

            let context = crate::game_logic::object::DamageHitContext::new_selected(
                self.objects.lookup(&attacker_id),
                weapon_name,
                damage_type,
                native_rule,
            )
            .with_source_player_mask(hit.source_player_mask)
            .with_blast_offset(offset, max_r)
            .with_shock_wave_force(shock);
            // C++ Weapon::dealDamageInternal completes each attemptDamage:
            // body callbacks -> scoreTheKill -> onDie -> fresh-source FX.
            let result = self.apply_owned_damage_with_killer_team_with_effects(
                id,
                hit.amount,
                Some(hit.attributed_source_id),
                damage_type,
                death_type,
                None,
                &context,
                Some(attacker_team),
                effects,
            )?;
            if result.is_some() {
                hits = hits.saturating_add(1);
            }
            // Object.cpp:1794-1835: shock is post-Body for this victim, before
            // the next victim iteration. The host only executes the impulse.
            if let Some(force) = shock {
                if let Some(victim) = self.objects.get_mut(&id) {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.frame,
                        &mut effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world, &self.team_factory,
                        ),
                    );
                }
            }
        }
        Ok(hits)
    }

    #[cfg(test)]
    pub(crate) fn apply_instant_hit_splash_at(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        intended_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.with_own_services_mut(|this| {
            this.apply_instant_hit_splash_at_with_effects(
                impact,
                primary_damage,
                secondary_damage,
                primary_radius,
                secondary_radius,
                attacker_id,
                attacker_team,
                intended_id,
                native_rule,
                &mut Default::default(),
            )
        })
    }

    pub(crate) fn apply_instant_hit_splash_at_with_effects(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        intended_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.execute_sim_admitted_radius_splash(
            impact,
            primary_damage,
            secondary_damage,
            primary_radius,
            secondary_radius,
            attacker_id,
            attacker_team,
            intended_id,
            native_rule,
            true,
            false,
            effects,
        )
    }

    #[cfg(test)]
    pub(crate) fn apply_scatter_miss_splash_at(
        &mut self,
        impact: glam::Vec3,
        weapon_damage: f32,
        splash_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        skip_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.with_own_services_mut(|this| {
            let (primary_radius, secondary_radius, secondary_damage) =
                native_rule.map_or((splash_radius, 0.0, 0.0), |rule| {
                    let (damage, _, _, _, radius) = this.objects.lookup(&attacker_id)
                        .map_or((1.0, 1.0, 1.0, 1.0, 1.0), |source| {
                            this.receiving_weapon_bonus_fields(source, Some(rule))
                        });
                    (
                        rule.primary_damage_radius * radius,
                        rule.secondary_damage_radius * radius,
                        rule.secondary_damage * damage,
                    )
                });
            this.execute_sim_admitted_radius_splash(
                impact,
                weapon_damage,
                secondary_damage,
                primary_radius,
                secondary_radius,
                attacker_id,
                attacker_team,
                skip_id,
                native_rule,
                false,
                true,
                &mut Default::default(),
            )
        })
    }
    /// Host-owned terrain clipping for the C++ backup branch. Main's ground
    /// plane is XZ; the sim arithmetic deliberately leaves this host effect out.
    pub(crate) fn clip_weapon_backup_to_terrain_extent(&self, mut dest: glam::Vec3) -> glam::Vec3 {
        let (lo_x, lo_z, hi_x, hi_z) = self.ocl_map_extents();
        let cell = crate::game_logic::weapon_bootstrap::PATHFIND_CELL_SIZE;
        let lo_x = lo_x + cell;
        let hi_x = hi_x - cell;
        let lo_z = lo_z + cell;
        let hi_z = hi_z - cell;
        if hi_x > lo_x {
            dest.x = dest.x.clamp(lo_x, hi_x);
        }
        if hi_z > lo_z {
            dest.z = dest.z.clamp(lo_z, hi_z);
        }
        dest
    }

    /// C++ `Weapon::computeApproachTarget` minimum-range backup admission and
    /// destination selection. Even when max <= min, C++ still uses the
    /// midpoint; there is no degenerate backup fallback in Weapon.cpp.
    pub(crate) fn try_min_range_backup_between(
        &mut self,
        attacker_id: ObjectId,
        target_pos: glam::Vec3,
        min_range: f32,
        max_range: f32,
        target_id: Option<ObjectId>,
    ) -> bool {
        let Some(attacker) = self.objects.lookup(&attacker_id) else {
            return false;
        };
        if !attacker.can_move() || !attacker.is_alive() {
            return false;
        }
        let src = attacker.get_position();
        let orientation = attacker.get_orientation();
        let above = attacker.is_above_terrain();
        let src_r = (*attacker.geometry_info()).bounding_circle_radius();
        let tgt_r = target_id
            .and_then(|id| self.objects.lookup(&id))
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        // C++ getVectorTo FROM_BOUNDINGSPHERE_2D.
        let dist = generals_sim::weapon::boundary_distance_2d(
            (src.x, src.z),
            src_r,
            (target_pos.x, target_pos.z),
            tgt_r,
        );
        if !generals_sim::weapon::minimum_range_backup_required(dist, min_range) {
            return false;
        }
        let target = if target_id.is_some() {
            generals_sim::weapon::WeaponApproachTarget::Object {
                position: crate::game_logic::weapon_bootstrap::main_weapon_approach_point(
                    target_pos,
                ),
                bounding_radius: tgt_r,
            }
        } else {
            generals_sim::weapon::WeaponApproachTarget::Position(
                crate::game_logic::weapon_bootstrap::main_weapon_approach_point(target_pos),
            )
        };
        let dest = crate::game_logic::weapon_bootstrap::world_pos_from_weapon_approach(
            generals_sim::weapon::minimum_range_backup_position(
                crate::game_logic::weapon_bootstrap::main_weapon_approach_point(src),
                src_r,
                orientation,
                above,
                target,
                max_range,
                min_range,
                0.0,
            ),
        );
        let dest = self.clip_weapon_backup_to_terrain_extent(dest);
        // Direct backup (fail-closed vs full reverse-pathfind matrix).
        if let Some(a) = self.objects.get_mut(&attacker_id) {
            a.movement.clear_path();

            a.movement.target_position = Some(dest);
            let entered_attack = !matches!(
                a.ai_state(),
                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
            );
            if entered_attack {
                a.set_ai_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            a.set_status_attacking(true);
            {}
            a.set_status_moving(true);
            self.movement_events
                .record(self.frame, attacker_id, Some([dest.x, dest.y, dest.z]));
            return true;
        }
        false
    }

    pub(crate) fn approach_pos_for_attack(
        &self,
        attacker_id: ObjectId,
        target_pos: glam::Vec3,
        weapon_range: f32,
        weapon_name: Option<&str>,
        target_id: Option<ObjectId>,
    ) -> glam::Vec3 {
        let Some(attacker) = self.objects.lookup(&attacker_id) else {
            return target_pos;
        };
        let (min_range, contact) = attacker
            .selected_weapon_slot()
            .and_then(|slot| attacker.weapon_slot(slot))
            .map(|w| {
                (
                    generals_sim::weapon::minimum_attack_range(w.min_range),
                    // C++ Weapon.cpp:531 isContactWeapon: authored range only.
                    generals_sim::weapon::is_contact_weapon(w.range),
                )
            })
            .unwrap_or_else(|| {
                (
                    0.0,
                    crate::game_logic::weapon_bootstrap::is_contact_effective_range(weapon_range),
                )
            });
        let src = attacker.get_position();
        let src_r = (*attacker.geometry_info()).bounding_circle_radius();
        let tgt_r = target_id
            .and_then(|id| self.objects.lookup(&id))
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        let approach_target_pos =
            crate::game_logic::weapon_bootstrap::main_weapon_approach_point(target_pos);
        let target = if target_id.is_some() {
            generals_sim::weapon::WeaponApproachTarget::Object {
                position: approach_target_pos,
                bounding_radius: tgt_r,
            }
        } else {
            generals_sim::weapon::WeaponApproachTarget::Position(approach_target_pos)
        };
        let evaluation = generals_sim::weapon::evaluate_weapon_approach(
            generals_sim::weapon::WeaponApproachFacts {
                source_position: crate::game_logic::weapon_bootstrap::main_weapon_approach_point(
                    src,
                ),
                source_bounding_radius: src_r,
                source_orientation: attacker.get_orientation(),
                source_above_terrain: attacker.is_above_terrain(),
                target,
                attack_range: weapon_range,
                minimum_attack_range: min_range,
                contact_weapon: contact,
                angle_offset: 0.0,
            },
        );
        let dest = crate::game_logic::weapon_bootstrap::world_pos_from_weapon_approach(
            evaluation.position,
        );
        match evaluation.branch {
            generals_sim::weapon::WeaponApproachBranch::MinimumRangeBackup => {
                self.clip_weapon_backup_to_terrain_extent(dest)
            }
            generals_sim::weapon::WeaponApproachBranch::NormalStandoff => self
                .adjust_aircraft_attack_approach(
                    attacker_id,
                    dest,
                    target_pos,
                    weapon_range,
                    min_range,
                ),
            generals_sim::weapon::WeaponApproachBranch::CloseEnough
            | generals_sim::weapon::WeaponApproachBranch::ContactTarget => dest,
        }
    }

    /// C++ `isAircraftThatAdjustsDestination` + leftover `adjustTargetDestination`
    /// after range*0.9 so HOVER/WINGS do not stack on one hover cell.
    pub(crate) fn adjust_aircraft_attack_approach(
        &self,
        attacker_id: ObjectId,
        dest: glam::Vec3,
        target_pos: glam::Vec3,
        weapon_range: f32,
        min_range: f32,
    ) -> glam::Vec3 {
        let Some(obj) = self.objects.lookup(&attacker_id) else {
            return dest;
        };
        if !PathfindingGrid::is_aircraft_that_adjusts_destination(obj) {
            return dest;
        }
        let src_r = (*obj.geometry_info()).bounding_circle_radius();
        let unit_radius = obj.selection_radius.max(src_r);
        let tgt_r = self
            .objects
            .registered_values()
            .filter(|o| o.id != attacker_id && o.is_alive())
            .find(|o| {
                let p = o.get_position();
                let dx = p.x - target_pos.x;
                let dz = p.z - target_pos.z;
                dx * dx + dz * dz < 1.0
            })
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        let min_range = self
            .objects
            .lookup(&attacker_id)
            .and_then(|a| {
                a.selected_weapon_slot()
                    .and_then(|s| a.weapon_slot(s))
                    .map(|w| w.min_range)
            })
            .unwrap_or(min_range);
        let airborne = obj.status.airborne_target
            || obj.is_kind_of(KindOf::Aircraft)
            || obj.object_type == crate::game_logic::ObjectType::Aircraft;
        let surfaces = if airborne {
            generals_sim::pathfinding::SURFACE_AIR
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let ground_owner = self.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.map_loaded,
            self.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system.adjust_target_destination(
            attacker_id.0,
            self.objects.read(),
            dest,
            target_pos,
            unit_radius,
            surfaces,
            obj.crusher_level > 0,
            src_r,
            tgt_r,
            weapon_range,
            min_range,
            &ground_source,
        )
    }

    pub(crate) fn find_continue_attack_target(
        &self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
    ) -> Option<(ObjectId, Vec3)> {
        if continue_range <= 0.0 {
            return None;
        }
        let from_player = self
            .objects
            .lookup(&attacker_id)
            .map(|attacker| {
                attacker.last_command_source
                    == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
            })
            .unwrap_or(false);
        let attacker_off_map = self
            .objects
            .lookup(&attacker_id)
            .map(|attacker| attacker.status.off_map)
            .unwrap_or(false);
        let victim_owner = self
            .objects
            .lookup(&dead_victim_id)
            .and_then(|victim| victim.owner_player_id);
        // C++ searches the partition around the original victim position,
        // retaining the first strictly closest candidate in its traversal.
        let next_id = ObjectId(self.partition_manager.closest_in_radius(
            original_victim_pos.x,
            original_victim_pos.z,
            continue_range,
            |raw| {
                let id = ObjectId(raw);
                let obj = self.objects.lookup(&id)?;
                if id == attacker_id || id == dead_victim_id || !obj.is_alive() {
                    return None;
                }
                if obj.owner_player_id != victim_owner
                    || obj.status.off_map != attacker_off_map
                    || !matches!(
                        self.get_able_to_attack_specific_object(
                            attacker_id,
                            id,
                            AbleToAttackType::NewTarget,
                            from_player,
                        ),
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    )
                {
                    return None;
                }
                let position = obj.get_position();
                let dx = original_victim_pos.x - position.x;
                let dz = original_victim_pos.z - position.z;
                Some(dx * dx + dz * dz)
            },
        )?);
        Some((next_id, self.objects.lookup(&next_id)?.get_position()))
    }

    pub(crate) fn try_continue_attack_after_kill(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
        _victim_team: Team,
    ) -> bool {
        let Some((next_id, next_pos)) = self.find_continue_attack_target(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            continue_range,
        ) else {
            return false;
        };
        let armed = if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            attacker.target = Some(next_id);
            attacker.set_ai_state(
                AIState::Attacking,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            attacker.set_status_attacking(true);
            true
        } else {
            false
        };
        if armed {
            let _ = self.assign_unit_attack_path(attacker_id, Some(next_id), next_pos);
        }
        armed
    }

    #[cfg(test)]
    pub fn try_continue_attack_after_kill_for_test(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
        victim_team: Team,
    ) -> bool {
        self.try_continue_attack_after_kill(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            continue_range,
            victim_team,
        )
    }

    /// C++ ExperienceTracker::addExperiencePoints sink + trainable gate.
    pub fn award_experience(&mut self, recipient_id: ObjectId, amount: f32) {
        self.award_experience_with_effects_and_interpreter(
            recipient_id,
            amount,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("standalone experience award must complete");
    }

    pub(crate) fn award_experience_with_effects_and_interpreter(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.award_experience_with_scaling(recipient_id, amount, true, interpreter, effects)
    }

    pub(in crate::game_logic) fn award_unscaled_experience_with_effects(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.award_experience_with_scaling(recipient_id, amount, false, None, effects)
    }

    fn award_experience_with_scaling(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        scale_for_bonus: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if amount <= 0.0 || !amount.is_finite() {
            return Ok(());
        }
        let Some(obj) = self.objects.lookup(&recipient_id) else {
            return Ok(());
        };
        if !obj.is_accepting_experience_points() {
            return Ok(());
        }
        // C++ forwards `experienceGain * m_experienceScalar` to the sink, then
        // the sink may scale again. Untrainable objects without an explicit
        // sink do not accept XP (no implicit producer_id).
        let source_scalar = if obj.experience_scalar.is_finite() {
            obj.experience_scalar
        } else {
            1.0
        };
        // Sim owns the forwarding arithmetic: the source scalar multiplies
        // unconditionally before the sink re-applies its own scaling.
        let dest = generals_sim::object::veterancy::sink_forward_target(
            recipient_id,
            obj.experience_sink,
            |sid| self.objects.contains_key(&sid),
        );
        let (dest_id, forwarded) = if let Some(sink_id) = dest {
            (
                sink_id,
                generals_sim::object::veterancy::forwarded_sink_amount(amount, source_scalar),
            )
        } else {
            // C++ ExperienceTracker::addExperiencePoints(Int experienceGain, ...)
            // truncates at the call boundary even for unscaled awards.
            (recipient_id, amount.trunc())
        };
        let transition = self
            .objects
            .get_mut(&dest_id)
            .and_then(|object| object.commit_experience_gain_for_world(forwarded, scale_for_bonus));
        if let Some((previous, level)) = transition {
            self.finish_experience_rank_change_with_upgrade_callback(
                dest_id,
                previous,
                level,
                interpreter,
                effects,
            )?;
        }
        Ok(())
    }

    /// C++ Object::scoreTheKill unit XP for residual apply / capture paths.
    pub(crate) fn award_score_the_kill_experience(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
    ) {
        self.award_score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("compatibility kill XP award must complete");
    }

    pub(crate) fn award_score_the_kill_experience_with_effects_and_interpreter(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(victim) = self.objects.lookup(&victim_id) else {
            return Ok(());
        };
        if victim.is_alive() && victim.health.current > 0.0 && !victim.status.destroyed {
            return Ok(());
        }
        self.score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            interpreter,
            effects,
        )
    }

    /// Explicit CPP Object::scoreTheKill may precede Body death, as in
    /// AIRappelState. Ordinary combat admission keeps its dead-victim gate.
    pub(crate) fn score_the_kill_experience(&mut self, killer_id: ObjectId, victim_id: ObjectId) {
        self.score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("compatibility score-the-kill XP must complete");
    }

    pub(crate) fn score_the_kill_experience_with_effects_and_interpreter(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::kill_credit::KillScorePhase;
        let Some((victim_score_ready, victim_birth)) =
            self.objects.lookup(&victim_id).map(|victim| {
                (
                    victim.kill_score_phase == KillScorePhase::Ready,
                    std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                )
            })
        else {
            return Ok(());
        };
        if !victim_score_ready {
            return Ok(());
        }
        if let Some(victim) = self.objects.get_mut(&victim_id) {
            victim.kill_score_phase = KillScorePhase::Running;
        }
        self.record_owned_score_the_kill(killer_id, victim_id);
        // Preserve the independently persisted historical XP receipt. It must
        // never be reinterpreted as proof that full Player scoring occurred.
        let award = self
            .objects
            .lookup(&victim_id)
            .filter(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            })
            .and_then(|victim| {
                (!victim.kill_experience_awarded).then_some(victim.kill_experience_value())
            });
        if let Some(xp) = award {
            if let Some(victim) = self.objects.get_mut(&victim_id).filter(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                victim.kill_experience_awarded = true;
            }
            if self.kill_awards_unit_experience(killer_id, victim_id) {
                self.award_experience_with_effects_and_interpreter(
                    killer_id,
                    xp,
                    interpreter,
                    effects,
                )?;
            }
        }
        if let Some(victim) = self.objects.get_mut(&victim_id).filter(|victim| {
            victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                &victim.visual_draw_identity_token,
            ))
        }) {
            victim.kill_score_phase = KillScorePhase::Complete;
        }
        Ok(())
    }

    /// C++ Object::scoreTheKill + getExperienceValue: only ENEMIES, not own/allies.
    /// Also skips non-playable sides and KINDOF_IGNORED_IN_GUI (Object.cpp:2898-2905).
    fn kill_awards_unit_experience(&self, killer_id: ObjectId, victim_id: ObjectId) -> bool {
        use game_engine::common::game_common::Relationship;
        let Some(killer) = self.objects.lookup(&killer_id) else {
            return false;
        };
        let Some(victim) = self.objects.lookup(&victim_id) else {
            return false;
        };
        let killer_owner = self.player_owner_for_host_object(killer);
        let victim_owner = self.player_owner_for_host_object(victim);
        self.score_the_kill_victim_counts(victim)
            && !(killer_owner.is_some() && killer_owner == victim_owner)
            && self.object_relationship(killer, victim) == Relationship::Enemies
    }

    /// Effective radii from this session's immutable catalog. Missing entries
    /// in an admitted catalog are not supplied by another world's store.
    pub(crate) fn receiving_weapon_radii(
        &self,
        name: &str,
    ) -> crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii {
        use crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii;
        match self.weapon_definitions.as_ref() {
            Some(definitions) => definitions
                .get(&name.trim().to_ascii_lowercase())
                .map_or_else(ReceivingWeaponRadii::default, |weapon| {
                    ReceivingWeaponRadii::from_template(weapon)
                }),
            None => ReceivingWeaponRadii {
                primary_damage: crate::game_logic::weapon_bootstrap::seed_primary_damage_radius_for(
                    name,
                ),
                scatter: crate::game_logic::weapon_bootstrap::seed_scatter_radius_for(name),
                scatter_target_scalar: 0.0,
            },
        }
    }

    /// Append this weapon's extra set after the receiving world's SOLO bonuses
    /// and existing condition handling, including container conditions.
    pub(in crate::game_logic) fn receiving_weapon_bonus_fields(
        &self,
        source: &Object,
        definition: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> (f32, f32, f32, f32, f32) {
        let container = source.contained_by.and_then(|id| self.host_object(id));
        source.weapon_bonus_fields_with_owned_extra(
            container,
            &self.solo_weapon_bonus_set,
            definition.and_then(|weapon| weapon.extra_bonus.as_ref()),
        )
    }

    /// Choose against an already borrowed receiving pair, including passive fire.
    pub(in crate::game_logic) fn select_receiving_combat_weapon_slot(
        &self,
        source: &Object,
        target: &Object,
        current_time: f32,
    ) -> Option<u8> {
        source.select_combat_weapon_slot_for_source(
            target,
            current_time,
            Some(&self.solo_weapon_bonus_set),
            source.last_command_source,
            |rule| self.receiving_weapon_bonus_fields(source, Some(rule)),
        )
    }

    pub(in crate::game_logic) fn receiving_weapon_bonus_fields_for_slot(
        &self,
        source: &Object,
        slot: u8,
    ) -> (f32, f32, f32, f32, f32) {
        let native = source.selected_native_weapon_rule(slot);
        let name = source
            .selected_weapon_name(slot)
            .or_else(|| source.authored_weapon_name_for_slot(slot));
        let definition = native.as_deref().or_else(|| {
            self.weapon_definitions.as_ref().and_then(|definitions| {
                name.and_then(|name| definitions.get(&name.trim().to_ascii_lowercase()))
                    .map(AsRef::as_ref)
            })
        });
        self.receiving_weapon_bonus_fields(source, definition)
    }

    pub(in crate::game_logic) fn receiving_weapon_rates_of_fire(
        &self,
        source: &Object,
    ) -> [f32; 3] {
        std::array::from_fn(|slot| {
            self.receiving_weapon_bonus_fields_for_slot(source, slot as u8)
                .2
        })
    }

    /// C++ InGameUI::setRadiusCursor reads the requested WeaponSet slot from
    /// the selected object. The session owns both its definition and bonuses.
    pub fn weapon_cursor_radii(
        &self,
        id: ObjectId,
        slot: generals_sim::weapon::WeaponSlotType,
    ) -> Option<crate::game_logic::weapon_bootstrap::WeaponCursorRadii> {
        use crate::game_logic::weapon_bootstrap::{ReceivingWeaponRadii, WeaponCursorRadii};
        let object = self.host_object(id)?;
        let slot = slot as u8;
        let weapon = object.weapon_slot(slot)?;
        let name = object
            .selected_weapon_name(slot)
            .or_else(|| object.authored_weapon_name_for_slot(slot));
        let native = object.selected_native_weapon_rule(slot);
        let radii = native
            .as_deref()
            .map(ReceivingWeaponRadii::from_template)
            .or_else(|| name.map(|name| self.receiving_weapon_radii(name)))
            .unwrap_or(ReceivingWeaponRadii {
                primary_damage: weapon.splash_radius,
                ..Default::default()
            });
        let continue_attack = native.as_ref().map_or_else(
            || name.map_or(0.0, |name| self.receiving_continue_attack_range(name)),
            |rule| rule.continue_attack_range.max(0.0),
        );
        let multiplier = self.receiving_weapon_bonus_fields_for_slot(object, slot).4;
        Some(WeaponCursorRadii {
            damage: radii.primary_damage * multiplier,
            scatter: radii.scatter + radii.scatter_target_scalar,
            continue_attack,
        })
    }

    /// Resolve the effective definition in this session. An admitted zero is
    /// authoritative; seed data is only for sessions without a catalog.
    pub(crate) fn receiving_continue_attack_range(&self, name: &str) -> f32 {
        match self.weapon_definitions.as_ref() {
            Some(definitions) => definitions
                .get(&name.trim().to_ascii_lowercase())
                .map_or(0.0, |weapon| weapon.continue_attack_range.max(0.0)),
            None => crate::game_logic::weapon_bootstrap::seed_continue_attack_range_for(name),
        }
    }

    /// After a combat kill: grant XP, ContinueAttackRange retarget, else stop.
    pub(crate) fn continue_or_stop_after_kill(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        victim_team: Team,
        weapon_name: Option<&str>,
    ) {
        // The owned damage executor scores before onDie/FX. Retain once-only
        // credit for residual callers that have not migrated to that executor.
        self.award_score_the_kill_experience(attacker_id, dead_victim_id);
        let cont = weapon_name.map_or(0.0, |name| self.receiving_continue_attack_range(name));
        if self.try_continue_attack_after_kill(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            cont,
            victim_team,
        ) {
            return;
        }
        self.stop_attack_decision_aware(attacker_id);
    }
}

#[cfg(test)]
mod scheduling_tests {
    use super::*;
    use generals_sim::world_rules::MotionRules;

    const BODY: ObjectId = ObjectId(41);

    fn integrate(world: &mut GameLogic) -> bool {
        world
            .integrate_owned_physics_motion_with_stun_hint(&mut Default::default())
            .unwrap()
    }

    fn toss(height: f32, speed: f32) -> GameLogic {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("TossedVehicle");
        template.add_kind_of(KindOf::Vehicle).set_health(1000.);
        let mut body = Object::new(template, BODY, Team::USA);
        body.set_position(Vec3::new(200., height, 200.));
        body.movement.velocity = Vec3::Y * speed;
        body.physics_motion.was_airborne_last_frame = true;
        body.shock.arm_no_duration_stun();
        body.shock.allow_bounce = true;
        body.shock.was_airborne = true;
        body.set_bounce_sound("DebrisBounce");
        body.immune_to_falling_damage = true;
        world.add_object(body);
        world.queued_audio_events.clear();
        world
    }

    #[test]
    fn stunned_motion_has_one_swept_step_and_status_never_moves_the_body() {
        let mut world = toss(30., 3.);
        let g = world.objects[&BODY].physics_gravity();
        for tick in 1..=4 {
            world.frame = tick;
            assert!(integrate(&mut world));
            let before_status = world.objects[&BODY].get_position();
            let t = tick as f32;
            let expected = 30. + 3. * t + g * t * (t + 1.) * 0.5;
            assert!((before_status.y - expected).abs() < 0.0001);
            world.finish_stuns_and_queue_landing_audio();
            let body = &world.objects[&BODY];
            assert_eq!(body.get_position(), before_status);
            assert!((body.movement.velocity.y - (3. + g * t)).abs() < 0.0001);
            assert!(body.status.disabled_freefall && body.is_shock_stunned());
        }
    }

    #[test]
    fn stunned_rebound_is_independent_of_where_the_tick_crosses_the_floor() {
        for height in [0.25, 3.75] {
            let mut world = toss(height, -4.);
            let body = &world.objects[&BODY];
            let g = body.physics_gravity();
            let kick = (4. - g) * body.physics_ground_rebound();
            world.tick_shock_stun_all();
            let body = &world.objects[&BODY];
            assert_eq!(body.get_position().y, 0.);
            assert_eq!(body.movement.velocity.y, 0.);
            assert!((body.physics_accel.y - kick).abs() < 0.0001);
            assert!(body.is_shock_stunned() && body.shock.grounded_once);
            assert_eq!(body.landing_bounce.events, 1);
            world.frame += 1;
            world.tick_shock_stun_all();
            let body = &world.objects[&BODY];
            assert!((body.get_position().y - (kick + g)).abs() < 0.0001);
            assert_eq!(body.landing_bounce.events, 1);
            assert_eq!(world.queued_audio_events.iter().filter(|e| e.event_type == "DebrisBounce").count(), 1);
        }
    }

    #[test]
    fn stunned_held_cargo_never_tumbles_or_falls_out_of_its_carrier() {
        let mut world = toss(10., -4.);
        let body = world.objects.get_mut(&BODY).unwrap();
        body.status.disabled_held = true;
        body.shock.pitch_rate = 0.5;
        let pose = body.get_transform_matrix();
        world.tick_shock_stun_all();
        let body = &world.objects[&BODY];
        assert_eq!(body.get_transform_matrix(), pose);
        assert_eq!(body.movement.velocity, -Vec3::Y * 4.);
        assert_eq!(body.landing_bounce.events, 0);
    }

    #[test]
    fn stunned_body_lands_on_its_bridge_without_resampling_the_riverbed() {
        use crate::game_logic::pathfinding::PathfindingGround;
        let mut world = toss(22., -4.);
        let grid = &mut world.pathfinding_system.grid;
        grid.stamp_bridge_deck(
            Vec3::new(160., 20., 160.),
            Vec3::new(240., 20., 160.),
            Vec3::new(160., 20., 240.),
            Vec3::new(240., 20., 240.),
            false,
            &PathfindingGround::Flat(0.),
        );
        let layer = grid.first_bridge_layer_id().expect("bridge layer");
        let body = world.objects.get_mut(&BODY).unwrap();
        body.pathfind_layer = layer;
        body.cell_is_cliff = true;
        body.cell_is_underwater = true;
        world.tick_shock_stun_all();
        let body = &world.objects[&BODY];
        assert!(body.is_alive());
        assert_eq!(body.ground_height, 20.);
        assert_eq!(body.get_position().y, 20.);
        assert!(body.physics_accel.y > 0.);
        assert!(!body.cell_is_cliff && !body.cell_is_underwater);
        assert!(!body.status.disabled_freefall && body.shock.grounded_once);
    }

    #[test]
    fn landing_audio_does_not_wake_a_resting_peer_or_advance_an_inactive_body() {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("FixedBody");
        template.add_kind_of(KindOf::Structure);
        let mut stationary = Object::new(template, BODY, Team::Neutral);
        stationary.set_position(Vec3::new(200., 0., 200.));
        stationary.set_bounce_sound("DebrisBounce");
        stationary.record_bounce_land(1.);
        let pose = stationary.get_transform_matrix();
        world.add_object(stationary);
        let peer = ObjectId(42);
        let mut template = ThingTemplate::new("ParkedTank");
        template.add_kind_of(KindOf::Vehicle);
        world.add_object(Object::new(template, peer, Team::USA));
        world.objects.settle(|o| o.id == peer);
        assert!(world.objects.is_resting(&peer));
        world.tick_shock_stun_all();
        let body = &world.objects[&BODY];
        assert_eq!(body.get_transform_matrix(), pose);
        assert_eq!(body.movement.velocity, Vec3::ZERO);
        assert_eq!(body.landing_bounce.audio_pending, 0);
        assert!(world.objects.is_resting(&peer));
    }

    #[test]
    fn quiet_physics_keeps_clean_rows_and_still_services_yield_and_stun() {
        let mut world = GameLogic::new();
        world.motion_rules = MotionRules::Enhanced;
        let mut body = Object::new(ThingTemplate::new("Hulk"), BODY, Team::Neutral);
        body.set_position(Vec3::new(200., 0., 200.));
        body.set_loose(Vec3::ONE).rest();
        body.clear_blocked_frame_state();
        world.add_object(body);
        world.refresh_surface_cells_and_water_edge_damage(0.);
        assert_eq!(world.objects.active_mask() & GameLogic::STUN_OR_LANDING, 0);

        world.refresh_surface_cells_and_water_edge_damage(0.);
        assert!(!integrate(&mut world));
        // Dirty rows would match every mask until the next active_mask call.
        assert_eq!(world.objects.candidates(GameLogic::STUN_OR_LANDING).count(), 0);

        world.objects[&BODY].movement_yield.request_other_move_away = Some(ObjectId(7));
        assert!(!integrate(&mut world));
        assert!(world.objects[&BODY].movement_yield.request_other_move_away.is_none());
        world.objects[&BODY].movement_yield.move_away_frames = 1;
        assert!(!integrate(&mut world));
        assert_eq!(world.objects[&BODY].movement_yield.move_away_frames, 0);

        world.objects[&BODY].shock.stun_frames = 2;
        assert!(!world.objects[&BODY].needs_physics_bookkeeping());
        assert!(integrate(&mut world));
    }

    #[test]
    fn loose_landing_schedules_audio_in_the_impact_tick() {
        let mut world = GameLogic::new();
        world.motion_rules = MotionRules::Enhanced;
        world.world_services.terrain().write().unwrap().height_map_mut()
            .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
        let mut body = Object::new(ThingTemplate::new("Crate"), BODY, Team::Neutral);
        body.set_position(Vec3::new(200., 0.5, 200.));
        body.physics_mass = 25.;
        body.landing_bounce.sound_name = "DebrisBounce".into();
        body.set_loose(Vec3::ONE).push(-Vec3::Y * 60., Vec3::ZERO);
        world.add_object(body);
        world.queued_audio_events.clear();
        assert_eq!(world.objects.active_mask() & GameLogic::STUN_OR_LANDING, 0);

        assert!(integrate(&mut world));
        assert!(world.objects[&BODY].landing_bounce.audio_pending > 0);
        world.finish_stuns_and_queue_landing_audio();
        assert_eq!(world.objects[&BODY].landing_bounce.audio_pending, 0);
        assert!(world.queued_audio_events.iter().any(|e| e.event_type == "DebrisBounce"));
    }
}
