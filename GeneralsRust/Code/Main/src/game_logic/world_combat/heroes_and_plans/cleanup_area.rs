//! Cleanup Area hazard-clearing orders and CleanupStreamProjectile flight.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    /// Activate Cleanup Area: C++ CleanupAreaPower → setCleanupAreaParameters.
    /// Never recharges. Ambulance drives to the click, then sprays until clean.
    pub fn activate_cleanup_area(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_AREA_ACTIVATE_AUDIO, HOST_CLEANUP_AREA_RADIUS, HOST_CLEANUP_MAX_MOVE_DISTANCE,
            HostCleanupArea, HostCleanupAreaOrder, is_cleanup_area_caster,
        };

        let Some(cid) = caster_id else {
            return false;
        };
        let Some(caster) = self.objects.get(&cid) else {
            return false;
        };
        if !caster.is_alive()
            || caster.is_disabled()
            || !caster.plays(crate::game_logic::Role::CleanupCaster)
        {
            return false;
        }
        let from = caster.get_position();

        // C++ CleanupHazardUpdate::setCleanupAreaParameters: store pos/range, aiMoveToPosition.
        self.special_ops.tactical_powers.cleanup_areas
            .set_cleanup_area_parameters(HostCleanupAreaOrder {
                caster_id: cid,
                player_id,
                location,
                move_range: HOST_CLEANUP_MAX_MOVE_DISTANCE,
                next_shot_frame: self.timing.frame,
            });
        // C++ CleanupHazardUpdate::setCleanupAreaParameters issues
        // `aiMoveToPosition(pos, CMD_FROM_AI)` — explicitly AI-sourced so a
        // later player/script order is detectable and aborts the cleanup.
        self.unit_command_ai_move_to(cid, location);

        let entry_id = self.special_ops.tactical_powers.cleanup_areas.alloc_id();
        self.special_ops.tactical_powers.cleanup_areas.record_activation(HostCleanupArea {
            id: entry_id,
            player_id,
            location,
            radius: HOST_CLEANUP_AREA_RADIUS,
            activate_frame: self.timing.frame,
            caster_id: Some(cid),
            radiation_cleared: 0,
            toxin_cleared: 0,
            mines_cleared: 0,
        });
        self.queue_audio_event(
            AudioEventRequest::new(CLEANUP_AREA_ACTIVATE_AUDIO)
                .with_position(from)
                .with_priority(170),
        );
        true
    }

    #[cfg(test)]
    /// C++ CleanupHazardUpdate::update — drive first, then scan/spray until clean.
    pub fn update_cleanup_area_orders(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_cleanup_area_orders_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_cleanup_area_orders_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_cleanup_area::{
            HOST_CLEANUP_ARRIVE_DISTANCE, HOST_CLEANUP_SCAN_RANGE,
            HOST_CLEANUP_WEAPON_ATTACK_RANGE, HOST_CLEANUP_WEAPON_DELAY_FRAMES,
        };

        let frame = self.timing.frame;
        let orders = self.special_ops.tactical_powers.cleanup_areas.take_orders();
        let mut keep = Vec::new();
        for mut order in orders {
            let Some(caster) = self.objects.get(&order.caster_id) else {
                continue;
            };
            if !caster.is_alive() {
                continue;
            }
            if caster.is_disabled() {
                keep.push(order);
                continue;
            }
            let cpos = caster.get_position();
            let dest = caster.movement.target_position;
            let ai = caster.ai_state().clone();
            let caster_team = caster.team;

            // Player cancel: a new move far from the click is not AI cleanup.
            if let Some(d) = dest {
                let dx = d.x - order.location.x;
                let dz = d.z - order.location.z;
                let max = order.move_range + HOST_CLEANUP_SCAN_RANGE;
                if dx * dx + dz * dz > max * max
                    && matches!(ai, AIState::Moving | AIState::AttackMoving)
                {
                    continue;
                }
            }

            let arriving = {
                let dx = cpos.x - order.location.x;
                let dz = cpos.z - order.location.z;
                dx * dx + dz * dz <= HOST_CLEANUP_ARRIVE_DISTANCE * HOST_CLEANUP_ARRIVE_DISTANCE
            };
            // C++ fireWhenReady only attacks when idle/busy. Drive first while Moving.
            let can_spray =
                arriving || matches!(ai, AIState::Idle | AIState::SpecialAbility) || dest.is_none();
            if !can_spray {
                keep.push(order);
                continue;
            }

            let scan_r = HOST_CLEANUP_SCAN_RANGE + order.move_range;
            let hazard = self.find_cleanup_hazard_near(order.location, scan_r, caster_team);
            if let Some(hpos) = hazard {
                let dx = cpos.x - hpos.x;
                let dz = cpos.z - hpos.z;
                let attack = HOST_CLEANUP_WEAPON_ATTACK_RANGE;
                if dx * dx + dz * dz > attack * attack {
                    // C++ CleanupHazardUpdate moves are CMD_FROM_AI (cpp:165).
                    self.unit_command_ai_move_to(order.caster_id, hpos);
                    keep.push(order);
                    continue;
                }
                if frame >= order.next_shot_frame {
                    if self
                        .spawn_cleanup_stream_projectile_with_effects(
                            order.caster_id,
                            cpos,
                            hpos,
                            order.player_id,
                            presentation_effects,
                        )
                        .is_none()
                    {
                        self.apply_cleanup_area_at_with_effects(
                            order.player_id,
                            hpos,
                            Some(order.caster_id),
                            presentation_effects,
                        )?;
                    }
                    order.next_shot_frame = frame.saturating_add(HOST_CLEANUP_WEAPON_DELAY_FRAMES);
                }

                keep.push(order);
            } else if arriving {
                // Area is clean and we are at the click — C++ m_moveRange = 0.
            } else {
                // C++ CleanupHazardUpdate.cpp:165 `aiMoveToPosition(&m_pos, CMD_FROM_AI)`.
                self.unit_command_ai_move_to(order.caster_id, order.location);
                keep.push(order);
            }
        }
        self.special_ops.tactical_powers.cleanup_areas.restore_orders(keep);
        Ok(())
    }

    /// Closest toxin/radiation field or enemy/neutral mine around `center`.
    fn find_cleanup_hazard_near(
        &self,
        center: Vec3,
        radius: f32,
        caster_team: Team,
    ) -> Option<Vec3> {
        let r2 = radius * radius;
        let mut best: Option<(f32, Vec3)> = None;
        let consider = |pos: Vec3, best: &mut Option<(f32, Vec3)>| {
            let dx = pos.x - center.x;
            let dz = pos.z - center.z;
            let d2 = dx * dx + dz * dz;
            if d2 <= r2 && best.map(|(bd, _)| d2 < bd).unwrap_or(true) {
                *best = Some((d2, pos));
            }
        };
        for field in self.special_ops.special_power_strikes.toxin_fields() {
            consider(field.position, &mut best);
        }
        for field in self.special_ops.special_power_strikes.radiation_fields() {
            consider(field.position, &mut best);
        }
        for obj in self.objects.registered_values() {
            if !obj.is_alive() {
                continue;
            }
            let Some(mine) = obj.effects.mine_data.as_ref() else {
                continue;
            };
            if mine.detonated || obj.team == caster_team {
                continue;
            }
            consider(obj.get_position(), &mut best);
        }
        best.map(|(_, p)| p)
    }

    pub(crate) fn apply_cleanup_area_at_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_AREA_ACTIVATE_AUDIO, CLEANUP_AREA_HAZARD_AUDIO, CLEANUP_AREA_MINE_AUDIO,
            HOST_CLEANUP_AREA_RADIUS, HostCleanupArea,
        };

        let frame = self.timing.frame;
        let radius = HOST_CLEANUP_AREA_RADIUS;

        // Clear residual radiation + toxin fields in radius.
        let radiation_cleared = self
            .special_ops.special_power_strikes
            .clear_radiation_fields_in_radius(location, radius);
        let toxin_cleared = self
            .special_ops.special_power_strikes
            .clear_toxin_fields_in_radius(location, radius);

        // Clear residual enemy/neutral mines in radius (safe disarm, no splash).
        let mut mines_to_clear: Vec<ObjectId> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if !obj.is_alive() {
                continue;
            }
            let Some(mine) = obj.effects.mine_data.as_ref() else {
                continue;
            };
            if mine.detonated {
                continue;
            }
            // Never clear own/ally residual mines.
            if let Some(cid) = caster_id {
                if let Some(caster) = self.objects.get(&cid) {
                    if obj.team == caster.team {
                        continue;
                    }
                }
            }
            let pos = obj.get_position();
            let dx = pos.x - location.x;
            let dz = pos.z - location.z;
            if dx * dx + dz * dz <= radius * radius {
                mines_to_clear.push(*id);
            }
        }

        let mut mines_cleared = 0_u32;
        for mine_id in mines_to_clear {
            let clearer = caster_id.unwrap_or(ObjectId(0));
            if self.clear_mine_internal_with_effects(mine_id, clearer, presentation_effects)? {
                mines_cleared = mines_cleared.saturating_add(1);
            }
        }

        // Bookkeeping entry (even if nothing cleared — activation honesty).
        let entry_id = self.special_ops.tactical_powers.cleanup_areas.alloc_id();
        self.special_ops.tactical_powers.cleanup_areas.record_activation(HostCleanupArea {
            id: entry_id,
            player_id,
            location,
            radius,
            activate_frame: frame,
            caster_id,
            radiation_cleared,
            toxin_cleared,
            mines_cleared,
        });

        self.queue_audio_event(
            AudioEventRequest::new(CLEANUP_AREA_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(170),
        );
        if radiation_cleared > 0 || toxin_cleared > 0 {
            self.queue_audio_event(
                AudioEventRequest::new(CLEANUP_AREA_HAZARD_AUDIO)
                    .with_position(location)
                    .with_priority(150),
            );
        }
        if mines_cleared > 0 {
            self.queue_audio_event(
                AudioEventRequest::new(CLEANUP_AREA_MINE_AUDIO)
                    .with_position(location)
                    .with_priority(150),
            );
        }

        Ok(true)
    }

    #[cfg(test)]
    /// Spawn CleanupStreamProjectile (MissileAI non-seek cleanup stream).
    pub fn spawn_cleanup_stream_projectile(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        player_id: u32,
    ) -> Option<ObjectId> {
        self.spawn_cleanup_stream_projectile_with_effects(
            source_id,
            from,
            aim,
            player_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_cleanup_stream_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        player_id: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_STREAM_MISSILE_FUEL_FRAMES, CLEANUP_STREAM_MISSILE_IGNITION_DELAY_FRAMES,
            CLEANUP_STREAM_MISSILE_MAX_HEALTH, HOST_CLEANUP_PROJECTILE,
            HOST_CLEANUP_PROJECTILE_STREAM,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        if self.definitions.object_content.receiving_module_content.is_some() {
            // Projectile rows can be absent from map seeding. Lazy
            // creation must still use this world's already admitted definition.
            if !self.ensure_host_spawn_template(HOST_CLEANUP_PROJECTILE) {
                return None;
            }
        } else if !self.definitions.templates.contains_key(HOST_CLEANUP_PROJECTILE) {
            if let Some(authored) =
                Self::build_template_from_asset_definition(HOST_CLEANUP_PROJECTILE)
            {
                self.definitions.templates
                    .insert(HOST_CLEANUP_PROJECTILE.to_string(), authored);
            } else {
                let mut t = ThingTemplate::new(HOST_CLEANUP_PROJECTILE);
                t.add_kind_of(KindOf::Projectile)
                    .set_health(CLEANUP_STREAM_MISSILE_MAX_HEALTH)
                    .set_cost(0, 0);
                t.body.body_initial_health = Some(CLEANUP_STREAM_MISSILE_MAX_HEALTH);
                self.definitions.templates
                    .insert(HOST_CLEANUP_PROJECTILE.to_string(), t);
            }
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let mut start = from;
        start.y = start.y.max(2.0);
        let pid = self.create_object_with_script_effects(
            HOST_CLEANUP_PROJECTILE,
            team,
            start,
            None,
            presentation_effects,
        )?;
        let expires = self
            .timing.frame
            .saturating_add(CLEANUP_STREAM_MISSILE_FUEL_FRAMES.max(1));
        let ignites = self
            .timing.frame
            .saturating_add(CLEANUP_STREAM_MISSILE_IGNITION_DELAY_FRAMES);
        if let Some(projectile) = self.objects.get_mut(&pid) {
            projectile.note_producer(source_id);
            self.objects.replace_cleanup_stream_flight(
                pid,
                Some(generals_sim::object::CleanupStreamFlight {
                    aim,
                    travelled: 0.0,
                    fuel_expires_frame: expires,
                    ignition_frame: ignites,
                    shooter: source_id,
                    player_id,
                }),
            );
        }
        self.weapons.weapon_fire.projectile_streams.add_projectile(
            source_id,
             0,
            HOST_CLEANUP_PROJECTILE_STREAM,
            start,
            None,
            Some(aim),
            self.timing.frame,
        );
        self.weapons.contamination.cleanup_stream_missiles_spawned =
            self.weapons.contamination.cleanup_stream_missiles_spawned.saturating_add(1);
        Some(pid)
    }

    #[cfg(test)]
    pub fn update_cleanup_stream_projectiles(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_cleanup_stream_projectiles_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_cleanup_stream_projectiles_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_STREAM_MISSILE_TURN_DISTANCE, HOST_CLEANUP_PROJECTILE_STREAM,
            cleanup_stream_missile_step_speed,
        };
        if !self.objects.has_cleanup_stream_flights() {
            return Ok(());
        }
        let frame = self.timing.frame;
        let flying: Vec<_> = self.objects.registered()
            .filter(|(_, object)| object.is_alive())
            .filter_map(|(&id, _)| self.objects.cleanup_stream_flight(id).map(|flight| (id, flight)))
            .collect();
        let mut impact: Vec<(ObjectId, Option<ObjectId>, glam::Vec3, u32)> = Vec::new();
        let mut stream_pts: Vec<(ObjectId, glam::Vec3, glam::Vec3)> = Vec::new();
        for (id, flight) in flying {
            let Some(projectile) = self.objects.get(&id) else {
                continue;
            };
            let source = projectile.work.producer_id;
            let pos = projectile.get_position();
            let aim = flight.aim;
            let fuel_done = flight.fuel_expires_frame <= frame;
            let ignited = flight.ignition_frame <= frame;
            let can_steer = flight.travelled >= CLEANUP_STREAM_MISSILE_TURN_DISTANCE;
            let speed = cleanup_stream_missile_step_speed(ignited && can_steer);
            let to_aim = aim - pos;
            let dist = to_aim.length();
            let step_speed = if dist > 0.001 { speed.min(dist) } else { speed };
            let vel = if dist > 0.001 {
                to_aim.normalize() * step_speed
            } else {
                glam::Vec3::new(0.0, -step_speed, 0.0)
            };
            let step = vel.length().max(step_speed);
            let new_pos = pos + vel;
            if let Some(o) = self.objects.get_mut(&id) {
                o.set_velocity_per_tick(vel);
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(active) = self.objects.cleanup_stream_flight_mut(id) else {
                    continue;
                };
                active.travelled += step;
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_orientation_with_partition_owner(
                    vel.z.p_atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            stream_pts.push((flight.shooter, new_pos, aim));
            let near = dist <= speed + 0.001 || (aim - new_pos).length() < 6.0;
            if fuel_done || near {
                impact.push((id, source, if near { aim } else { new_pos }, flight.player_id));
            }
        }
        for (sid, pos, aim) in stream_pts {
            self.weapons.weapon_fire.projectile_streams.add_projectile(
                sid,
                 0,
                HOST_CLEANUP_PROJECTILE_STREAM,
                pos,
                None,
                Some(aim),
                frame,
            );
        }
        for (id, source, pos, player_id) in impact {
            self.objects.replace_cleanup_stream_flight(id, None);
            let team = self.objects.get(&id).map(|o| o.team);
            if let Some(o) = self.objects.get_mut(&id) {
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, pos, self.timing.frame, presentation_effects) {
                    continue;
                }
            }
            self.apply_cleanup_area_at_with_effects(
                player_id,
                pos,
                source,
                presentation_effects,
            )?;
            self.mark_object_for_destruction_with_effects(id, team, presentation_effects)?;
        }
        Ok(())
    }
}
