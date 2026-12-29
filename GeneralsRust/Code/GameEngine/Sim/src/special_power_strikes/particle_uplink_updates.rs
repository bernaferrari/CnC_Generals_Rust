//! Particle Uplink Cannon charge, beam effects, and scorch timing.
use super::types::*;
use super::*;
use crate::terrain::{TerrainMap, WaypointGraph};
use game_engine::common::{ascii_string::AsciiString, random_value::SessionRandom};

impl HostSpecialPowerStrikeRegistry {
    /// C++ ParticleUplinkCannonUpdate.cpp:483-584: position one live beam
    /// frame, then ground the shared current target before laser/scorch/damage.
    /// No consumer repositions the target or rereads terrain after callbacks.
    pub fn advance_beam_targets(
        &mut self,
        current_frame: u32,
        terrain: &TerrainMap,
        random: &SessionRandom,
    ) {
        for field in &mut self.beam_fields {
            if current_frame < field.spawn_frame
                || field.is_expired(current_frame)
                || field.drive.last_drive_update_frame == current_frame
            {
                continue;
            }
            if field.drive.manual_target_mode || field.drive.scripted_waypoint_mode {
                let fast = field.drive.scripted_waypoint_mode
                    || field.uplink_settings.manual_drive.is_fast_drive(
                        field.drive.last_driving_click_frame,
                        field.drive.second_last_driving_click_frame,
                    );
                let mut step = field.uplink_settings.manual_drive.speed_per_frame(fast);
                let dx = field.drive.override_destination.x - field.drive.current_target_position.x;
                let dz = field.drive.override_destination.z - field.drive.current_target_position.z;
                let dy = field.drive.override_destination.y - field.drive.current_target_position.y;
                // Original Coord3D x/y/height accumulation in host Y-up.
                let distance = ((dx * dx + dz * dz) + dy * dy).sqrt();
                if distance < step {
                    step = distance;
                    if field.drive.scripted_waypoint_mode
                        && let Some((next_id, next_pos)) = particle_waypoint_next(
                            &terrain.waypoints,
                            random,
                            field.drive.next_dest_waypoint_id,
                        )
                    {
                        field.drive.next_dest_waypoint_id = next_id;
                        field.drive.override_destination = next_pos;
                    }
                }
                // Keep the old vector for this step after admitting the next link.
                if distance != 0.0 {
                    field.drive.current_target_position.x += (dx / distance) * step;
                    field.drive.current_target_position.z += (dz / distance) * step;
                    field.drive.manual_drive_distance_total += step;
                    field.drive.manual_drive_applications =
                        field.drive.manual_drive_applications.saturating_add(1);
                    if fast {
                        field.drive.fast_drive_applications =
                            field.drive.fast_drive_applications.saturating_add(1);
                    }
                }
            } else {
                field.drive.current_target_position = particle_swath_position(
                    field.source_position,
                    field.position,
                    current_frame,
                    field.spawn_frame,
                    field.expires_frame,
                    field.uplink_settings.swath.swath_of_death_distance,
                    field.uplink_settings.swath.swath_of_death_amplitude,
                );
            }
            field.drive.current_target_position.y = terrain.geometry.height_map.get_ground_height(
                field.drive.current_target_position.x,
                field.drive.current_target_position.z,
                None,
            );
            field.drive.last_drive_update_frame = current_frame;
        }
    }

    /// Immediate dispatch supplied by the driving session; no callback escapes.
    pub fn advance_particle_intensity_schedule_with_dispatch(
        &mut self,
        current_frame: u32,
        dispatch_fx: &mut super::particle_uplink::UplinkFxDispatch<'_>,
    ) {
        self.advance_particle_intensity_schedule_with_effects(
            current_frame,
            &mut DispatchOnlyUplinkEffects(dispatch_fx),
        )
    }

    pub fn advance_particle_intensity_schedule_with_effects(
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
            if let Some(strike) = self.strikes.get_mut(&id)
                && let Some(cue) = apply_particle_charge_status(strike, current_frame)
            {
                pending_puc_audio.push((strike.source_object, strike.target_position, cue));
            }
        }
        for (src, pos, cue) in pending_puc_audio {
            self.note_puc_loop_audio(src, pos, cue);
        }

        // ScudStorm PreAttack residual frame counter (until first missile wave).
        for strike in self.strikes.values_mut() {
            if strike.kind == HostSuperweaponKind::ScudStorm
                && strike.phase == HostStrikePhase::Queued
                && strike.scud().pre_attack_active
                && current_frame >= strike.activate_frame
                && current_frame < strike.impact_frame
            {
                strike.scud_mut().pre_attack_frames = strike.scud().pre_attack_frames.saturating_add(1);
            }
        }

        // Beam attack-phase intensity residual (FIRING → POSTFIRE → PACKING).
        for field in &mut self.beam_fields {
            if field.is_expired(current_frame) && field.cycle.status != ParticleUplinkStatus::Packing {
                // Past orbital death: PACKING residual (effects cleared).
                field.cycle.intensity_transitions = field.cycle.intensity_transitions.saturating_add(1);
                field.cycle.status = ParticleUplinkStatus::Packing;
                field.cycle.packing_applications = field.cycle.packing_applications.saturating_add(1);
                field.cycle.outer_intensity = ParticleIntensity::None;
                field.cycle.connector_intensity = ParticleIntensity::None;
                field.cycle.laser_base_intensity = ParticleIntensity::None;
                field.emitters.outer_node_systems_created = 0;
                field.emitters.connector_lasers_created = 0;
                field.emitters.laser_base_flare_created = 0;
                field.emitters.ground_to_orbit_laser_created = 0;
                field.emitters.connector_flare_created = 0;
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
            if next_status != field.cycle.status {
                field.cycle.intensity_transitions = field.cycle.intensity_transitions.saturating_add(1);
                field.cycle.status = next_status;
                let fx = particle_client_effects_for_status(next_status);
                field.emitters.outer_node_systems_created = fx.outer_nodes;
                field.cycle.outer_intensity = fx.outer_intensity;
                field.emitters.connector_lasers_created = fx.connector_lasers;
                field.cycle.connector_intensity = fx.connector_intensity;
                field.emitters.connector_flare_created = fx.connector_flare;
                field.emitters.laser_base_flare_created = fx.laser_base;
                field.cycle.laser_base_intensity = fx.laser_base_intensity;
                field.emitters.ground_to_orbit_laser_created = fx.ground_to_orbit;
                let flare_origin = if field.source_axis_set {
                    field.source_position
                } else {
                    field.position
                };
                effects.outer_flares(field.source_object, flare_origin, field.cycle.outer_intensity);
                match next_status {
                    ParticleUplinkStatus::Postfire => {
                        field.cycle.postfire_applications = field.cycle.postfire_applications.saturating_add(1);
                        // Medium connector soft-edge residual (NumBeams 4, 0.4→1.2).
                        if field.cycle.connector_intensity == ParticleIntensity::Medium {
                            field.connectors.medium_connector_soft_edge_armed =
                                field.connectors.medium_connector_soft_edge_armed.saturating_add(1);
                            let peak = particle_connector_medium_soft_edge_width(
                                PARTICLE_CONNECTOR_MEDIUM_NUM_BEAMS.saturating_sub(1),
                            );
                            if peak > field.connectors.peak_medium_connector_soft_edge_outer_width {
                                field.connectors.peak_medium_connector_soft_edge_outer_width = peak;
                            }
                        }
                        // LaserUpdate setDecayFrames(WidthGrow) residual at POSTFIRE.
                        field.laser.decaying = true;
                        field.laser.widening = false;
                        field.laser.dirty = true;
                    }
                    ParticleUplinkStatus::Packing => {
                        field.cycle.packing_applications = field.cycle.packing_applications.saturating_add(1);
                    }
                    _ => {}
                }
            }
            // BeamLaunchFX residual refresh while STATUS_FIRING.
            if field.cycle.status == ParticleUplinkStatus::Firing
                && current_frame >= field.cycle.next_launch_fx_frame
            {
                field.cycle.next_launch_fx_frame = field.uplink_settings.fx.next_launch_frame(current_frame);
                if let Some(fx) = field.uplink_settings.fx.launch() {
                    field.cycle.beam_launch_fx_applications =
                        field.cycle.beam_launch_fx_applications.saturating_add(1);
                    let origin = if field.source_axis_set {
                        field.source_position
                    } else {
                        field.position
                    };
                    effects.dispatch(fx, origin, None, 0.0, 0.0, None);
                }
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
                field.scorch.scorch_marks_made = field.scorch.scorch_marks_made.saturating_add(1);
                let ground_hit_fx = field.uplink_settings.fx.ground_hit().map(Box::from);
                field.pulse.ground_hit_fx_applications =
                    field.pulse.ground_hit_fx_applications.saturating_add(u32::from(ground_hit_fx.is_some()));
                field.pulse.reveal_applications = field.pulse.reveal_applications.saturating_add(1);
                field.scorch.last_scorch_position = epicenter;
                field.scorch.last_scorch_radius = scorch_r;
                let scheduled =
                    particle_next_scorch_frame(field.spawn_frame, field.scorch.scorch_marks_made, field.expires_frame);
                field.scorch.next_scorch_frame = scheduled;
                events.push(HostParticleScorchRevealEvent {
                    field_id: field.id,
                    source_object: field.source_object,
                    source_team: field.source_team,
                    position: epicenter,
                    scorch_radius: scorch_r,
                    ground_hit_fx,
                    reveal_range: PARTICLE_REVEAL_RANGE,
                    scorch_mark_index: field.scorch.scorch_marks_made,
                });
            }
        }
        events.sort_by_key(|e| (e.field_id, e.scorch_mark_index));
        events
    }
}

/// One source waypoint observation, borrowed from the driving session.
/// Positive link counts consume one existing stream draw, in authored link order.
fn particle_waypoint_next(
    waypoints: &WaypointGraph<AsciiString>,
    random: &SessionRandom,
    id: u32,
) -> Option<(u32, Vec3)> {
    let waypoint = waypoints.by_id(id)?;
    let count = waypoint.get_num_links();
    if count == 0 {
        return None;
    }
    let which = (random.next_u32() % count as u32) as usize;
    let next_id = waypoint.get_link(which)?;
    let next = waypoints.by_id(next_id)?;
    let pos = next.get_location();
    Some((next.get_id(), Vec3::new(pos.x, pos.z, pos.y)))
}

/// Initial target selection uses the original waypoint when no link resolves.
pub fn particle_waypoint_initial_override(
    waypoints: &WaypointGraph<AsciiString>,
    random: &SessionRandom,
    id: u32,
) -> Option<(u32, Vec3)> {
    particle_waypoint_next(waypoints, random, id).or_else(|| {
        let pos = waypoints.by_id(id)?.get_location();
        Some((id, Vec3::new(pos.x, pos.z, pos.y)))
    })
}
