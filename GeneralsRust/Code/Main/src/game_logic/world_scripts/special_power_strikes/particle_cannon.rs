//! Particle Uplink Cannon beam schedule, laser/remnant objects, and remnant field ticks.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    #[cfg(not(feature = "game_client"))]
    fn with_clientless_uplink_effects(
        &mut self,
        run: impl FnOnce(
            &mut generals_sim::special_power_strikes::HostSpecialPowerStrikeRegistry,
            &mut dyn generals_sim::special_power_strikes::ParticleUplinkEffects,
        ),
    ) {
        use crate::game_logic::host_fx_list_dispatch::{DetachedFxSource, queue_detached_fx};
        use generals_sim::special_power_strikes::DispatchOnlyUplinkEffects;

        let viewer = self.local_player_id();
        let shroud = self.world_services.shroud();
        let catalog = &self.world_services.common().ini.fx_list;
        let audio = &mut self.queued_audio_events;
        let mut dispatch = |name: &str, position, _, _, _, _| {
            queue_detached_fx(
                name,
                DetachedFxSource::Position(position),
                viewer,
                shroud,
                catalog,
                audio,
            )
        };
        run(
            &mut self.special_power_strikes,
            &mut DispatchOnlyUplinkEffects(&mut dispatch),
        );
    }

    /// C++ ParticleUplinkCannonUpdate.cpp:398-401 — the not-attacking charge
    /// staging anchors ready-to-fire at the owning structure's special-power
    /// ready frame (`m_specialPowerModule->isReady() ? now : getReadyFrame()`),
    /// not the strike impact frame. The host owns object special-power timers
    /// (countdown seconds, 30 logic frames/sec); stamps every queued
    /// ParticleCannon strike before the intensity schedule advances.
    /// Retired/missing owners keep their last stamp (Sim resolver `None`).
    fn stamp_particle_ready_frames(&mut self) {
        let frame = self.frame;
        let objects = &self.objects;
        self.special_power_strikes
            .stamp_particle_ready_frames(|source| {
                let object = objects.get(&source)?;
                for power in [
                    crate::command_system::SpecialPowerType::SuperweaponParticleCannon,
                    crate::command_system::SpecialPowerType::ParticleCannon,
                ] {
                    if object
                        .thing()
                        .template
                        .special_power_module_for_command(&power)
                        .is_some()
                    {
                        // Ready when remaining hits 0 → anchor `now` (C++ isReady);
                        // paused/disabled countdowns freeze, so the frame slides
                        // exactly like C++ pauseCountdown sliding availableOnFrame.
                        let remaining = object.special_power_countdown_seconds(&power);
                        let frames_left = (remaining.max(0.0) * 30.0).ceil() as u32;
                        return Some(frame.saturating_add(frames_left));
                    }
                }
                None
            });
    }

    /// Tick residual Particle Uplink continuous beam fields after charge residual.
    /// Manual drive + WidthGrow grow/hold/decay + outer-node honesty residual closed.
    /// Intensity schedule (CHARGING/PREPARING/ALMOST_READY/POSTFIRE/PACKING) +
    /// BeamLaunchFX residual closed.
    /// Fail-closed vs full bone-extract lasers / GPU OuterBeamWidth matrix.
    /// Swath + DamagePulseRemnant residual closed.
    pub(in super::super::super) fn update_particle_beam_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_particle_beam_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_particle_beam_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        // Recharge ready-countdown anchor (C++ 398-401) precedes both advance paths.
        self.stamp_particle_ready_frames();
        if self.special_power_strikes.beam_fields().is_empty() {
            self.apply_pending_special_power_overrides();
            // Queued Particle Cannon charge audio and SCUD pre-attack still run.
            self.special_power_strikes.advance_particle_intensity_schedule_with_dispatch(
                frame,
                &mut |_, _, _, _, _, _| false,
            );
            self.drain_puc_loop_audio();
            return Ok(());
        }

        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        self.apply_pending_special_power_overrides();
        let objects = &self.objects;
        self.special_power_strikes.abort_beam_fields_on_owner_disable(frame, |id| {
            objects
                .get_registered(&id)
                .is_some_and(Object::puc_live_beam_abort_disabled)
        });
        // Pre-fire intensity schedule + BeamLaunchFX + POSTFIRE/PACKING residual
        // (also advances ScudStorm PreAttack residual frame counter).
        {
            let (fx_arg_0,) = (frame,);
            #[cfg(feature = "game_client")]
            {
                let player = self.local_player_id();
                let receiver = &mut self.special_power_strikes;
                Self::with_object_fx_services(
                    &mut self.session_view,
                    &mut self.queued_audio_events,
                    player,
                    self.world_services.shroud(),
                    effects,
                    &fx_operation_environment,
                    self.world_services.terrain(),
                    &self.pathfinding_system.grid,
                    &self.logic_random,
                    |view| receiver.advance_particle_intensity_schedule_with_effects(fx_arg_0, view),
                )
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.with_clientless_uplink_effects(|registry, effects| {
                    registry.advance_particle_intensity_schedule_with_effects(fx_arg_0, effects);
                });
            }
        };
        self.drain_puc_loop_audio();
        let object_positions: Vec<(ObjectId, Vec3, Team, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
            .collect();
        // C++ SwathOfDeath rotates onto building→target, not world +X.
        {
            let (fx_arg_0,) = (&object_positions,);
            #[cfg(feature = "game_client")]
            {
                let player = self.local_player_id();
                let receiver = &mut self.special_power_strikes;
                Self::with_object_fx_services(
                    &mut self.session_view,
                    &mut self.queued_audio_events,
                    player,
                    self.world_services.shroud(),
                    effects,
                    &fx_operation_environment,
                    self.world_services.terrain(),
                    &self.pathfinding_system.grid,
                    &self.logic_random,
                    |view| receiver.bind_beam_source_axes_with_effects(fx_arg_0, view),
                )
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.with_clientless_uplink_effects(|registry, effects| {
                    registry.bind_beam_source_axes_with_effects(fx_arg_0, effects);
                });
            }
        };

        // Original common positioning point: the receiving cannon axis is now
        // admitted; ground once before any laser/scorch/reveal/damage callbacks.
        {
            let terrain = read_or_recover(self.world_services.terrain());
            self.special_power_strikes
                .advance_beam_targets(frame, terrain.map_state(), &self.logic_random);
        }

        // WidthGrow grow/hold/decay honesty sample (even when no damage pulse due).
        // Retail LASERSTATUS_DECAYING after TotalFiringTime shrinks m_currentWidthScalar.
        self.special_power_strikes.update_beam_widths(frame);

        // TotalScorchMarks / GroundHitFX / RevealRange (retail STATUS_FIRING).
        // C++: addScorch + FXList::doFXPos(m_groundHitFX) then do/undoShroudReveal
        // at current target with RevealRange (instant vision pulse, not duration).
        let scorch_events = self
            .special_power_strikes
            .apply_due_beam_scorch_reveals(frame);
        for event in &scorch_events {
            #[cfg(feature = "game_client")]
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                fx_operation_environment.player,
                self.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    crate::game_logic::special_power_strikes::apply_particle_beam_scorch_and_ground_hit_fx_with_view(
                        event,
                        view,
                    );
                },
            );
            #[cfg(not(feature = "game_client"))]
            {
                if let Some(terrain) = effects.terrain.as_mut() {
                    let position = event.position;
                    // The C++ Scorch_1 through Scorch_4 ordinals.
                    let scorch = self.session_view.client_random.next_int(0, 3);
                    terrain.add_scorch(
                        [position.x, position.z, position.y],
                        event.scorch_radius,
                        scorch,
                    );
                }
                if let Some(fx) = event.ground_hit_fx.as_deref() {
                    self.dispatch_fx_list_at_host_position(fx, event.position);
                }
            }
        }
        if !scorch_events.is_empty() {
            use crate::game_logic::special_power_strikes::PARTICLE_REVEAL_RANGE;
            use glam::Vec3 as Coord3D;
            if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
                for event in &scorch_events {
                    let mut player_mask = 0u32;
                    for (&pid, player) in &self.players {
                        if player.team == event.source_team {
                            player_mask |= 1u32 << pid.min(31);
                        }
                    }
                    if player_mask == 0 {
                        // No registered players for team: skip FOW write (honesty
                        // counters already recorded on the beam field).
                        continue;
                    }
                    // Host gameplay plane (x,z) → shroud (x,y).
                    let center = Coord3D::new(event.position.x, event.position.z, event.position.y);
                    let range = if event.reveal_range > 0.0 {
                        event.reveal_range
                    } else {
                        PARTICLE_REVEAL_RANGE
                    };
                    // Retail: do + undo same frame (pulse reveal, not duration FOW).
                    shroud_mgr.do_shroud_reveal(&center, range, player_mask);
                    shroud_mgr.queue_undo_shroud_reveal(&center, range, player_mask, 0, frame);
                }
            }
        }

        // Original range admission occurs after scorch/FX/reveal callbacks.
        let plans = self.special_power_strikes.plan_due_beam_ticks_with_objects(frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ ParticleUplinkCannonUpdate.cpp:633-634 module DamageType/DeathType.
                    let killed = {
                        let owned_victim_id = target.id;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            plan.damage_type,
                            plan.death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            self.special_power_strikes.record_beam_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.special_power_strikes.prune_expired_beam(frame);
        Ok(())
    }

    /// C++ Medium/Intense ConnectorLaser ThingFactory Objects (STATUS_FIRING residual).
    pub fn spawn_particle_connector_laser_objects_for_new_beams(&mut self) {
        self.spawn_particle_connector_laser_objects_for_new_beams_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_particle_connector_laser_objects_for_new_beams_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_CONNECTOR_INTENSE_LASER, PARTICLE_CONNECTOR_LASER_MAX_HEALTH,
            PARTICLE_CONNECTOR_MEDIUM_LASER,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
            .special_power_strikes
            .beam_spawned_this_frame()
            .iter()
            .filter_map(|bid| {
                self.special_power_strikes
                    .beam_fields()
                    .iter()
                    .find(|f| f.id == *bid && f.connector_object_ids.is_empty())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            // Connector residual originates at caster building.
                            self.objects
                                .get(&f.source_object)
                                .map(|o| o.get_position())
                                .unwrap_or(f.position),
                            f.expires_frame.saturating_sub(f.spawn_frame),
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        for name in [
            PARTICLE_CONNECTOR_MEDIUM_LASER,
            PARTICLE_CONNECTOR_INTENSE_LASER,
        ] {
            if !self.templates.contains_key(name) {
                let mut t = ThingTemplate::new(name);
                t.add_kind_of(KindOf::Immobile)
                    .set_health(PARTICLE_CONNECTOR_LASER_MAX_HEALTH)
                    .set_cost(0, 0);
                self.templates.insert(name.to_string(), t);
            }
        }
        for (bid, source, team, pos, lifetime) in pending {
            let expires = self.frame.saturating_add(lifetime.max(1));
            // Medium connector slightly above building; intense higher toward orbit.
            let placements = [
                (
                    PARTICLE_CONNECTOR_MEDIUM_LASER,
                    Vec3::new(pos.x, pos.y + 40.0, pos.z),
                ),
                (
                    PARTICLE_CONNECTOR_INTENSE_LASER,
                    Vec3::new(pos.x, pos.y + 120.0, pos.z),
                ),
            ];
            let mut ids = Vec::new();
            for (name, cpos) in placements {
                if let Some(oid) =
                    self.create_object_with_script_effects(name, team, cpos, None, effects)
                {
                    if let Some(o) = self.objects.get_mut(&oid) {
                        o.particle_connector_laser = true;
                        o.note_producer(source);
                        o.particle_connector_laser_expires_frame = Some(expires);
                        o.health.maximum = PARTICLE_CONNECTOR_LASER_MAX_HEALTH;
                        Self::write_object_health_authority_aware(
                            o,
                            PARTICLE_CONNECTOR_LASER_MAX_HEALTH,
                            &mut self.health_events,
                        );
                    }
                    ids.push(oid);
                }
            }
            if !ids.is_empty() {
                let _ = self.special_power_strikes.bind_connector_objects(bid, &ids);
            }
        }
    }

    pub fn update_particle_connector_laser_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_connector_laser_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_connector_laser_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_connector_laser {
                    if let Some(exp) = o.particle_connector_laser_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_connector_laser = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// C++ ParticleUplinkCannon_OrbitalLaser ThingFactory Object residual.
    pub fn spawn_particle_orbital_laser_objects_for_new_beams(&mut self) {
        self.spawn_particle_orbital_laser_objects_for_new_beams_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_particle_orbital_laser_objects_for_new_beams_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_ORBITAL_LASER_MAX_HEALTH, PARTICLE_ORBITAL_LASER_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
            .special_power_strikes
            .beam_spawned_this_frame()
            .iter()
            .filter_map(|bid| {
                self.special_power_strikes
                    .beam_fields()
                    .iter()
                    .find(|f| f.id == *bid && f.object_id.is_none())
                    .map(|f| {
                        (
                            f.id,
                            f.source_object,
                            f.source_team,
                            f.position,
                            f.expires_frame.saturating_sub(f.spawn_frame),
                        )
                    })
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(PARTICLE_ORBITAL_LASER_NAME) {
            let mut t = ThingTemplate::new(PARTICLE_ORBITAL_LASER_NAME);
            t.add_kind_of(KindOf::Immobile)
                .set_health(PARTICLE_ORBITAL_LASER_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates
                .insert(PARTICLE_ORBITAL_LASER_NAME.to_string(), t);
        }
        for (bid, source, team, pos, lifetime) in pending {
            let expires = self.frame.saturating_add(lifetime.max(1));
            // Place orbital laser residual above target (retail laser origin altitude).
            let laser_pos = Vec3::new(pos.x, pos.y + 500.0, pos.z);
            if let Some(oid) = self.create_object_with_script_effects(
                PARTICLE_ORBITAL_LASER_NAME,
                team,
                laser_pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.particle_orbital_laser = true;
                    o.note_producer(source);
                    o.particle_orbital_laser_expires_frame = Some(expires);
                    o.health.maximum = PARTICLE_ORBITAL_LASER_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        PARTICLE_ORBITAL_LASER_MAX_HEALTH,
                        &mut self.health_events,
                    );
                }
                let _ = self.special_power_strikes.bind_beam_object(bid, oid);
            }
        }
    }

    pub fn update_particle_orbital_laser_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_orbital_laser_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_orbital_laser_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_orbital_laser {
                    if let Some(exp) = o.particle_orbital_laser_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_orbital_laser = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// C++ ParticleUplinkCannonTrailRemnant ThingFactory Object residual.
    pub fn spawn_particle_trail_remnant_objects_for_new_fields(&mut self) {
        self.spawn_particle_trail_remnant_objects_for_new_fields_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_particle_trail_remnant_objects_for_new_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::special_power_strikes::{
            PARTICLE_REMNANT_DURATION_FRAMES, PARTICLE_REMNANT_MAX_HEALTH,
            PARTICLE_REMNANT_OBJECT_NAME,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending: Vec<(u32, ObjectId, Team, Vec3)> = self
            .special_power_strikes
            .remnant_spawned_this_frame()
            .iter()
            .filter_map(|rid| {
                self.special_power_strikes
                    .remnant_fields()
                    .iter()
                    .find(|f| f.id == *rid && f.object_id.is_none())
                    .map(|f| (f.id, f.source_object, f.source_team, f.position))
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        if !self.templates.contains_key(PARTICLE_REMNANT_OBJECT_NAME) {
            let mut t = ThingTemplate::new(PARTICLE_REMNANT_OBJECT_NAME);
            t.add_kind_of(KindOf::Immobile)
                .set_health(PARTICLE_REMNANT_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates
                .insert(PARTICLE_REMNANT_OBJECT_NAME.to_string(), t);
        }
        let expires = self.frame.saturating_add(PARTICLE_REMNANT_DURATION_FRAMES);
        for (rid, source, team, pos) in pending {
            if let Some(oid) = self.create_object_with_script_effects(
                PARTICLE_REMNANT_OBJECT_NAME,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.particle_trail_remnant = true;
                    o.note_producer(source);
                    o.particle_trail_remnant_expires_frame = Some(expires);
                    o.health.maximum = PARTICLE_REMNANT_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        PARTICLE_REMNANT_MAX_HEALTH,
                        &mut self.health_events,
                    );
                }
                let _ = self.special_power_strikes.bind_remnant_object(rid, oid);
            }
        }
    }

    pub fn update_particle_trail_remnant_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_particle_trail_remnant_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_particle_trail_remnant_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.particle_trail_remnant {
                    if let Some(exp) = o.particle_trail_remnant_expires_frame {
                        if exp <= frame {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect();
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.particle_trail_remnant = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }

    /// Tick residual DamagePulseRemnant trail fields spawned by Particle Uplink
    /// beam pulses. ParticleUplinkCannonTrailRemnant Object residual closed.
    pub(in super::super::super) fn update_particle_remnant_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_particle_remnant_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_particle_remnant_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.special_power_strikes.plan_due_remnant_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let (damage_type, death_type) =
                crate::game_logic::special_power_strikes::particle_remnant_authored_types(
                    self.weapon_definitions.as_ref(),
                );

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = damage_type;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            owned_damage_type,
                            death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            self.special_power_strikes.record_remnant_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.special_power_strikes.prune_expired_remnant(frame);
        Ok(())
    }
}
