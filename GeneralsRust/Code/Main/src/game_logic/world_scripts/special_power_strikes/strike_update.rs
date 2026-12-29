//! Special power strike impact update loop and pending override application.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Advance pending host superweapon strikes to impact and apply area damage.
    /// NuclearMissile residual also ticks radiation fields after impact.
    /// AnthraxBomb residual also ticks toxin fields after impact.
    /// SpectreGunship residual also ticks orbit fields after orbit insertion.
    /// CarpetBomb residual applies multi-point line damage after approach delay.
    /// ArtilleryBarrage residual applies multi-shell scatter damage after delay.
    /// CruiseMissile residual applies MOAB area damage after loft delay.
    pub fn update_special_power_strikes(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_special_power_strikes_with_effects(&mut Default::default())
    }

    #[cfg(test)]
    pub(crate) fn update_special_power_strikes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_special_power_strikes_with_mask(effects, true, true)
    }

    pub(crate) fn update_special_power_strikes_with_mask(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        mut has_wave_guide: bool,
        has_superweapon_fx: bool,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_TOXIN_AUDIO, HostSuperweaponKind, NUKE_RADIATION_AUDIO, SPECTRE_ORBIT_AUDIO,
        };

        self.special_ops.special_power_strikes.clear_frame_events();
        #[cfg(feature = "game_client")]
        let mut fx_operation_environment = None;

        loop {
            // Each delivery can destroy, create, or move objects through its
            // callbacks. Plan the next one against the resulting world.
            let Some(mut plan) = self.special_ops.special_power_strikes.plan_next_due_impact(self.timing.frame, || {
                self.objects
                    .registered()
                    .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                    .collect::<Vec<_>>()
            }) else {
                break;
            };
            #[cfg(feature = "game_client")]
            let environment = fx_operation_environment
                .get_or_insert_with(|| self.observe_object_fx_environment());
            assert!(
                self.special_ops.special_power_strikes.commit_plan_deliveries(&plan),
                "a freshly planned strike delivery must remain uncommitted"
            );
            let (damage_type, death_type) =
                plan.kind.blast_damage_types(self.rules.combat_rules.weapon_definitions.as_ref());
            if plan.owns_payload {
                self.prepare_radial_impact(
                    plan.target_position, plan.kind.damage_radius(), damage_type,
                    plan.kind.max_damage(), plan.source_object,
                    plan.hits.iter_mut().map(|hit| (hit.target_id, &mut hit.damage)), effects,
                );
            }
            let mut total_damage = 0.0_f32;
            let mut objects_hit = 0_u32;
            let mut objects_destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ Weapon.cpp dealDamage / NeutronMissileSlowDeath: authored
                    // DamageType through Armor.ini. Not DAMAGE_UNRESISTABLE.
                    let destroyed = {
                        let owned_victim_id = target.id;
                        self.apply_settled_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            damage_type,
                            death_type,
                            None,
                            effects,
                        )?
                    };

                    total_damage += hit.damage;
                    objects_hit += 1;
                    if destroyed {
                        objects_destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            // Damage is already applied and the deliveries reserved. Finish this
            // wave even if one death callback fails, then propagate the error:
            // retrying the wave would duplicate damage or lose its residuals.
            let mut destruction_error = None;
            for (id, killer_team) in destroy_ids {
                if let Err(error) =
                    self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)
                {
                    if destruction_error.is_none() {
                        destruction_error = Some(error);
                    }
                }
            }

            // C++ one SlowDeath on the flying missile — no registry instant blast.
            // C++ A10 is OCL jets + per-missile FX — no DeathExplosion at the click.
            // C++ one FireWeaponWhenDead on AnthraxBomb — flight leftover owns FX.
            let skip_registry_nuke_blast = plan.kind.spawns_radiation()
                && self
                    .special_ops.special_power_strikes
                    .get(plan.strike_id)
                    .is_some_and(|s| s.delivery.is_neutron());
            let skip_a10_consolidated_blast = plan.kind == HostSuperweaponKind::A10Strike;
            let skip_anthrax_live_blast = plan.kind == HostSuperweaponKind::AnthraxBomb
                && self
                    .special_ops.special_power_strikes
                    .get(plan.strike_id)
                    .is_some_and(|s| s.delivery.is_anthrax());
            if !skip_registry_nuke_blast && !skip_a10_consolidated_blast && !skip_anthrax_live_blast
            {
                if plan.kind == HostSuperweaponKind::NapalmStrike {
                    let mut at = plan.target_position;
                    at.y = self.terrain_ground_height_at(at).unwrap_or(at.y);
                    for fx in ["WeaponFX_BlackNapalmExplosion", "FX_FireStorm"] {
                        let _ = self.dispatch_fx_list_at_host_position_with_effects(fx, at, effects);
                    }
                }
                // Impact feedback: explosion particle + audio at epicenter.
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.timing.frame,
                    Some(plan.source_object),
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.impact_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(200),
                );
            }

            {
                let (fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5, fx_arg_6) = (
                    plan.strike_id,
                    total_damage,
                    objects_hit,
                    objects_destroyed,
                    plan.wave_shell_count,
                    plan.is_final_wave,
                    &plan.epicenters,
                );
                #[cfg(feature = "game_client")]
                {
                    let player = self.local_player_id();
                    let receiver = &mut self.special_ops.special_power_strikes;
                    Self::with_object_fx_services(
                        &mut self.view.session_view,
                        &mut self.queued_audio_events,
                        player,
                        self.services.world_services.shroud(),
                        effects,
                        environment,
                        self.services.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.timing.logic_random,
                        |view| {
                            receiver.record_impact_wave_with_view(
                                fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5,
                                fx_arg_6, view,
                            )
                        },
                    )
                }
                #[cfg(not(feature = "game_client"))]
                {
                    self.special_power_strikes.record_impact_wave(
                        fx_arg_0, fx_arg_1, fx_arg_2, fx_arg_3, fx_arg_4, fx_arg_5, fx_arg_6,
                    )
                }
            };

            // NuclearMissile residual: radiation field ambient cue on spawn.
            if plan.is_final_wave
                && plan.kind.spawns_radiation()
                && !self
                    .special_ops.special_power_strikes
                    .radiation_spawned_this_frame()
                    .is_empty()
            {
                self.queue_audio_event(
                    AudioEventRequest::new(NUKE_RADIATION_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // AnthraxBomb final / ScudStorm per-missile residual toxin ambient.
            if plan.kind.spawns_toxin_field()
                && !self
                    .special_ops.special_power_strikes
                    .toxin_spawned_this_frame()
                    .is_empty()
                && (plan.is_final_wave || plan.kind.spawns_scud_poison_field())
            {
                let cue = if plan.kind.spawns_scud_poison_field() {
                    crate::game_logic::special_power_strikes::SCUD_STORM_POISON_AUDIO
                } else {
                    ANTHRAX_TOXIN_AUDIO
                };
                self.queue_audio_event(
                    AudioEventRequest::new(cue)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // SpectreGunship residual: orbit ambient cue on insertion.
            if plan.is_final_wave
                && plan.kind.spawns_orbit_field()
                && !self
                    .special_ops.special_power_strikes
                    .orbit_spawned_this_frame()
                    .is_empty()
            {
                self.queue_audio_event(
                    AudioEventRequest::new(SPECTRE_ORBIT_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }

            // ParticleCannon residual: continuous beam annihilation cue on start.
            if plan.is_final_wave
                && plan.kind.spawns_beam_field()
                && !self
                    .special_ops.special_power_strikes
                    .beam_spawned_this_frame()
                    .is_empty()
            {
                use crate::game_logic::special_power_strikes::PARTICLE_BEAM_AUDIO;
                self.queue_audio_event(
                    AudioEventRequest::new(PARTICLE_BEAM_AUDIO)
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(150),
                );
            }
            self.drain_puc_loop_audio();

            log::info!(
                "Host superweapon {} strike {} completed at {:?} (dmg={:.1}, hit={}, killed={})",
                plan.kind.label(),
                plan.strike_id,
                plan.target_position,
                total_damage,
                objects_hit,
                objects_destroyed
            );

            if plan.is_final_wave {
                // C++ SpecialPowerCompletionDie::onDie analog: strike finished.
                if let Some(power) = plan.kind.command_power_for_notify() {
                    self.notify_script_engine_special_power_event_with_recipient(
                        plan.source_object,
                        &power,
                        false,
                        true,
                        effects.script_events,
                    );
                }
            }
            if let Some(error) = destruction_error {
                return Err(error);
            }
        }

        // NuclearMissile residual radiation field ticks (after impact blasts).
        {
            self.update_nuclear_radiation_fields_with_effects(effects)?;
        }
        let before_strikes_next_id = self.roster.object_ids.next();
        {
            self.update_neutron_slow_death_fields_with_effects(effects)?;
        }
        if self.roster.object_ids.next() != before_strikes_next_id {
            has_wave_guide = true;
        }
        let mut has_spectre_shell = has_superweapon_fx;
        let mut has_particle_orbital = has_superweapon_fx;
        let mut has_particle_connector = has_superweapon_fx;
        let mut has_particle_remnant = has_superweapon_fx;
        if has_wave_guide {
            self.update_wave_guides_with_effects(effects)?;
        }
        // AnthraxBomb residual toxin field ticks (after impact blasts).
        {
            self.update_anthrax_toxin_fields_with_effects(effects)?;
        }
        // SpectreGunship residual orbit damage ticks (after insertion).
        {
            self.update_spectre_orbit_fields_with_effects(effects)?;
        }
        self.land_howitzer_shells(effects)?;
        let before_spectre_id = self.roster.object_ids.next();
        self.spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(effects);
        if self.roster.object_ids.next() != before_spectre_id {
            has_spectre_shell = true;
        }
        if has_spectre_shell {
            self.update_spectre_howitzer_shell_objects_with_effects(effects)?;
        }
        // ParticleCannon residual continuous beam pulses (after charge residual).
        self.update_particle_beam_fields_with_effects(effects)?;
        if !self.special_ops.special_power_strikes.beam_spawned_this_frame().is_empty() {
            self.spawn_particle_orbital_laser_objects_for_new_beams_with_effects(effects);
            self.spawn_particle_connector_laser_objects_for_new_beams_with_effects(effects);
            has_particle_orbital = true;
            has_particle_connector = true;
        }
        if has_particle_orbital {
            self.update_particle_orbital_laser_objects_with_effects(effects)?;
        }
        if has_particle_connector {
            self.update_particle_connector_laser_objects_with_effects(effects)?;
        }
        // Particle Uplink DamagePulseRemnant trail residual ticks.
        if !self.special_ops.special_power_strikes.remnant_spawned_this_frame().is_empty() {
            self.spawn_particle_trail_remnant_objects_for_new_fields_with_effects(effects);
            has_particle_remnant = true;
        }
        if has_particle_remnant {
            self.update_particle_trail_remnant_objects_with_effects(effects)?;
        }
        self.update_particle_remnant_fields_with_effects(effects)?;
        Ok(())
    }

    pub(super) fn apply_pending_special_power_overrides(&mut self) {
        if self.special_ops.special_power_strikes.beam_fields().is_empty()
            && self.special_ops.special_power_strikes.orbit_fields().is_empty()
        {
            return;
        }
        let frame = self.timing.frame;
        for (&id, object) in self.objects.registered() {
            let Some(destination) = object.abilities.special_powers.override_destination else {
                continue;
            };
            if !object.is_alive() || object.is_disabled() {
                continue;
            }
            let producer = object.work.producer_id;
            self.special_ops.special_power_strikes
                .apply_source_override_destination(id, destination, frame);
            // C++ SpectreGunshipUpdate owns the dest; live orbit fields are
            // sourced from the command-center caster that spawned the gunship.
            if let Some(producer) = producer {
                if producer != id {
                    self.special_ops.special_power_strikes
                        .apply_source_override_destination(producer, destination, frame);
                }
            }
        }
    }
}
