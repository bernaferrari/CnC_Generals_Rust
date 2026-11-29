//! Particle Uplink Cannon charge, beam effects, and scorch timing.
use super::types::*;
use super::*;

impl HostSpecialPowerStrikeRegistry {
    /// Advance charge, beam phases, and recurring launch effects before impact.
    pub fn advance_particle_intensity_schedule(&mut self, current_frame: u32) {
        self.advance_particle_intensity_schedule_with_dispatch(
            current_frame,
            &mut |name, position, secondary, speed, radius, matrix| {
                crate::game_logic::dispatch_fx_list_at_pos_oriented(
                    name, position, secondary, speed, radius, matrix,
                )
            },
        )
    }

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    #[cfg(feature = "game_client")]
    pub fn advance_particle_intensity_schedule_with_view(
        &mut self,
        current_frame: u32,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        self.advance_particle_intensity_schedule_with_effects(current_frame, view)
    }

    pub fn advance_particle_intensity_schedule_with_dispatch(
        &mut self,
        current_frame: u32,
        dispatch_fx: &mut dyn FnMut(&str, Vec3, Option<Vec3>, f32, f32, Option<glam::Mat4>) -> bool,
    ) {
        self.advance_particle_intensity_schedule_with_effects(
            current_frame,
            &mut DispatchOnlyUplinkEffects(dispatch_fx),
        )
    }

    fn advance_particle_intensity_schedule_with_effects(
        &mut self,
        current_frame: u32,
        effects: &mut dyn ParticleUplinkEffects,
    ) {
        // Pre-fire charge residual on queued ParticleCannon strikes.
        let particle_ids: Vec<u32> = self
            .strikes
            .values()
            .filter(|s| {
                s.kind == HostSuperweaponKind::ParticleCannon && s.phase == HostStrikePhase::Queued
            })
            .map(|s| s.id)
            .collect();
        let mut pending_puc_audio: Vec<(ObjectId, Vec3, &'static str)> = Vec::new();
        for id in particle_ids {
            if let Some(strike) = self.strikes.get_mut(&id) {
                if let Some(cue) = apply_particle_charge_status(strike, current_frame) {
                    pending_puc_audio.push((strike.source_object, strike.target_position, cue));
                }
            }
        }
        for (src, pos, cue) in pending_puc_audio {
            self.note_puc_loop_audio(src, pos, cue);
        }

        // ScudStorm PreAttack residual frame counter (until first missile wave).
        for strike in self.strikes.values_mut() {
            if strike.kind == HostSuperweaponKind::ScudStorm
                && strike.phase == HostStrikePhase::Queued
                && strike.scud_pre_attack_active
                && current_frame >= strike.activate_frame
                && current_frame < strike.impact_frame
            {
                strike.scud_pre_attack_frames = strike.scud_pre_attack_frames.saturating_add(1);
            }
        }

        // Beam attack-phase intensity residual (FIRING → POSTFIRE → PACKING).
        for field in &mut self.beam_fields {
            if field.is_expired(current_frame) && field.status != ParticleUplinkStatus::Packing {
                // Past orbital death: PACKING residual (effects cleared).
                if field.status != ParticleUplinkStatus::Packing {
                    field.intensity_transitions = field.intensity_transitions.saturating_add(1);
                }
                field.status = ParticleUplinkStatus::Packing;
                field.packing_applications = field.packing_applications.saturating_add(1);
                field.outer_intensity = ParticleIntensity::None;
                field.connector_intensity = ParticleIntensity::None;
                field.laser_base_intensity = ParticleIntensity::None;
                field.outer_node_systems_created = 0;
                field.connector_lasers_created = 0;
                field.laser_base_flare_created = 0;
                field.ground_to_orbit_laser_created = 0;
                field.connector_flare_created = 0;
                continue;
            }
            if field.is_expired(current_frame) {
                continue;
            }
            let firing_frames = field
                .live_decay_start_frame()
                .saturating_sub(field.spawn_frame);
            let next_status = particle_status_for_attack(
                current_frame,
                field.spawn_frame,
                firing_frames,
                PARTICLE_WIDTH_GROW_FRAMES,
            );
            if next_status != field.status {
                field.intensity_transitions = field.intensity_transitions.saturating_add(1);
                field.status = next_status;
                let fx = particle_client_effects_for_status(next_status);
                field.outer_node_systems_created = fx.outer_nodes;
                field.outer_intensity = fx.outer_intensity;
                field.connector_lasers_created = fx.connector_lasers;
                field.connector_intensity = fx.connector_intensity;
                field.connector_flare_created = fx.connector_flare;
                field.laser_base_flare_created = fx.laser_base;
                field.laser_base_intensity = fx.laser_base_intensity;
                field.ground_to_orbit_laser_created = fx.ground_to_orbit;
                let flare_origin = if field.source_axis_set {
                    field.source_position
                } else {
                    field.position
                };
                effects.outer_flares(field.source_object, flare_origin, field.outer_intensity);
                match next_status {
                    ParticleUplinkStatus::Postfire => {
                        field.postfire_applications = field.postfire_applications.saturating_add(1);
                        // Medium connector soft-edge residual (NumBeams 4, 0.4→1.2).
                        if field.connector_intensity == ParticleIntensity::Medium {
                            field.medium_connector_soft_edge_armed =
                                field.medium_connector_soft_edge_armed.saturating_add(1);
                            let peak = particle_connector_medium_soft_edge_width(
                                PARTICLE_CONNECTOR_MEDIUM_NUM_BEAMS.saturating_sub(1),
                            );
                            if peak > field.peak_medium_connector_soft_edge_outer_width {
                                field.peak_medium_connector_soft_edge_outer_width = peak;
                            }
                        }
                        // LaserUpdate setDecayFrames(WidthGrow) residual at POSTFIRE.
                        field.laser_update_decaying = true;
                        field.laser_update_widening = false;
                        field.laser_update_dirty = true;
                    }
                    ParticleUplinkStatus::Packing => {
                        field.packing_applications = field.packing_applications.saturating_add(1);
                    }
                    _ => {}
                }
            }
            // BeamLaunchFX residual refresh while STATUS_FIRING.
            if field.status == ParticleUplinkStatus::Firing
                && current_frame >= field.next_launch_fx_frame
            {
                field.beam_launch_fx_applications =
                    field.beam_launch_fx_applications.saturating_add(1);
                field.next_launch_fx_frame = current_frame
                    .saturating_add(PARTICLE_LAUNCH_FX_INTERVAL_FRAMES)
                    .max(field.next_launch_fx_frame.saturating_add(1));
                let origin = if field.source_axis_set {
                    field.source_position
                } else {
                    field.position
                };
                effects.dispatch(PARTICLE_BEAM_LAUNCH_FX, origin, None, 0.0, 0.0, None);
            }
        }
    }

    /// Schedule scorch, GroundHitFX, and shroud reveal at the current target.
    /// The world delivers these events through its presentation and shroud owners.
    pub fn apply_due_beam_scorch_reveals(
        &mut self,
        current_frame: u32,
    ) -> Vec<HostParticleScorchRevealEvent> {
        let mut events = Vec::new();
        for field in &mut self.beam_fields {
            // CPP ParticleUplinkCannonUpdate.cpp:598 admits one mark per
            // update. Skipping frames must not replay omitted scorch effects.
            if field.is_due_scorch(current_frame) {
                let epicenter = field.residual_epicenter();
                let scorch_r = particle_scorch_radius(field.spawn_frame, current_frame);
                field.scorch_marks_made = field.scorch_marks_made.saturating_add(1);
                field.ground_hit_fx_applications =
                    field.ground_hit_fx_applications.saturating_add(1);
                field.reveal_applications = field.reveal_applications.saturating_add(1);
                field.last_scorch_position = epicenter;
                field.last_scorch_radius = scorch_r;
                let scheduled =
                    particle_next_scorch_frame(field.spawn_frame, field.scorch_marks_made);
                field.next_scorch_frame = scheduled;
                events.push(HostParticleScorchRevealEvent {
                    field_id: field.id,
                    source_object: field.source_object,
                    source_team: field.source_team,
                    position: epicenter,
                    scorch_radius: scorch_r,
                    reveal_range: PARTICLE_REVEAL_RANGE,
                    scorch_mark_index: field.scorch_marks_made,
                });
            }
        }
        events.sort_by_key(|e| (e.field_id, e.scorch_mark_index));
        events
    }
}
