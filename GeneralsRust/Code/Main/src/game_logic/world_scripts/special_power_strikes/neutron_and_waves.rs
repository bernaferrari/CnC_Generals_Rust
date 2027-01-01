//! NeutronMissileSlowDeath multi-blast and WaveGuide flood-wave updates.
#![allow(unused_imports, non_snake_case)]
use super::*;

use crate::game_logic::object::blast::BlastLoad;

fn wave_object_is_bridge_tower(obj: &Object) -> bool {
    obj.is_kind_of(crate::game_logic::KindOf::BridgeTower)
        || (obj.get_template().modules.receiving_object_definition.is_none()
            && obj
                .identity
                .template_name
                .to_ascii_lowercase()
                .contains("bridgetower"))
}

fn wave_object_is_bridge_span(obj: &Object) -> bool {
    if obj.is_kind_of(crate::game_logic::KindOf::BridgeTower) {
        return false;
    }
    if obj.is_kind_of(crate::game_logic::KindOf::Bridge)
        || obj.get_template().receiving_bridge() == Some(true)
    {
        return true;
    }
    obj.get_template().modules.receiving_object_definition.is_none()
        && is_bridge_span_template(&obj.identity.template_name)
}

impl GameLogic {
    #[cfg(test)]
    /// C++ NeutronMissileSlowDeathBehavior multi-blast.
    pub(in crate::game_logic) fn update_neutron_slow_death_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_neutron_slow_death_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_neutron_slow_death_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_neutron_missile_slow_death::{
            MC_BIT_BURNED, neutron_blast_can_topple, plan_neutron_frame,
        };

        let n = self.special_ops.special_power_strikes.neutron_slow_death_field_count();
        if n == 0 {
            return Ok(());
        }

        // Share one pre-wave sample across simultaneous strikes. Between
        // waves the cloud can keep rising without walking the entire roster.
        let mut objects = Vec::new();
        let mut xyz = Vec::new();
        if self.special_ops.special_power_strikes.neutron_slow_death_fields().iter()
            .any(|state| state.needs_targets(self.timing.frame))
        {
            let roster = self.objects.registered();
            let capacity = roster.len();
            objects.reserve(capacity);
            xyz.reserve(capacity);
            for (id, object) in roster {
                let p = object.get_position();
                objects.push((*id, object.is_alive()));
                xyz.push((p.x, p.y, p.z));
            }
        }

        // Access fields via temporary steal pattern.
        let fields = self
            .special_ops.special_power_strikes
            .neutron_slow_death_fields_mut_for_tick();
        let metas = self
            .special_ops.special_power_strikes
            .neutron_slow_death_meta()
            .to_vec();

        let frame = self.timing.frame;
        let mut destroy_ids = Vec::new();
        let mut impacts = Vec::new();
        // Lazily allocate on a lethal wave, never on the rising cloud ticks.
        let mut loads: Vec<BlastLoad> = Vec::new();
        let mut keep_fields = Vec::new();
        let mut keep_metas = Vec::new();

        // The same falloff that inflicts damage defines the flash core.
        let blasts = crate::game_logic::host_neutron_missile_slow_death::retail_neutron_blasts();
        for (mut state, meta) in fields.into_iter().zip(metas) {
            let epicenter = (meta.position.x, meta.position.y, meta.position.z);
            let prior = state.completed_blasts;
            let (mut hits, place_scorch, done) = plan_neutron_frame(&mut state, frame, epicenter, &xyz);

            if !hits.is_empty() {
                let radius = Self::neutron_reach();
                self.screen_pressure_wave(meta.position, radius, meta.source_object, &objects, &mut hits);
            }

            // One thermal footprint per detonation, even over empty ground.
            // The existing surface field combines pressure, char and soil
            // response. A separate impact per casualty would add false heat.
            if self.rules.motion_rules.enhanced() {
                use generals_sim::special_power_strikes::{NEUTRON_PEAK_DAMAGE, neutron_front};
                let age = frame.saturating_sub(state.activation_frame);
                if age > 0 {
                    let inner = neutron_front((age - 1) as f32).0;
                    let reach = Self::neutron_reach();
                    if inner < reach {
                        let outer = neutron_front(age as f32).0;
                        if age == 1 {
                            self.battle.environment.atmosphere.release_pressure(
                                meta.position,
                                meta.source_object.0,
                                reach,
                                55.,
                                true,
                            );
                        }
                        self.heat_band(meta.position, reach, NEUTRON_PEAK_DAMAGE, meta.source_object, inner..outer);
                    }
                }
                for (i, wave) in blasts.iter().enumerate() {
                    if !prior[i] && state.completed_blasts[i] && wave.max_damage > 0. {
                        let radius = (wave.inner_radius + wave.outer_radius) * 0.5;
                        self.surface_impact(meta.position, radius, crate::game_logic::combat::DamageType::Explosive, wave.max_damage, true, Default::default());
                        impacts.push((meta.position, wave.inner_radius));
                        if let Some(terrain) = effects.terrain.as_deref_mut() {
                            terrain.add_world_scorch(meta.position, radius, (meta.id % 4) as i32);
                        }
                    }
                }
            }

            // C++ SlowDeath MIDPOINT OCL_NukeRadiationField.
            if state.take_radiation_ocl_request(frame) {
                self.special_ops.special_power_strikes.spawn_radiation_field(
                    meta.source_object,
                    meta.source_team,
                    meta.position,
                    frame,
                    meta.parent_strike_id,
                );
                // The field's ambient cue starts with the field (the strike-
                // registry cue only fires on the fallback blob path).
                use crate::game_logic::special_power_strikes::NUKE_RADIATION_AUDIO;
                self.queue_audio_event(
                    AudioEventRequest::new(NUKE_RADIATION_AUDIO)
                        .with_object(meta.source_object)
                        .with_position(meta.position)
                        .with_priority(150),
                );
            }

            if place_scorch {
                // Presentation residual: combat particle at epicenter.
                let _ = self.weapons.combat_particles.spawn(
                    crate::game_logic::combat_particles::CombatParticleKind::DeathExplosion,
                    meta.position,
                    frame,
                    Some(meta.source_object),
                    None,
                );
            }

            #[cfg(feature = "game_client")]
            let fx_player = self.local_player_id();
            for hit in hits {
                let Some((id, alive)) = objects.get(hit.target_index).copied() else {
                    continue;
                };
                if id == meta.source_object {
                    continue;
                }
                let can_topple = hit.topple_speed > 0.0
                    && self.objects.get(&id).is_some_and(|object| {
                        let data = object.display.collapse.topple_data.as_ref();
                        neutron_blast_can_topple(
                            data.is_some(),
                            data.is_some_and(|t| t.is_able_to_be_toppled()),
                        )
                    });
                #[cfg(feature = "game_client")]
                let topple = can_topple.then(|| self.observe_object_fx_environment_for(id));
                #[cfg(not(feature = "game_client"))]
                let topple = can_topple.then_some(());
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                if hit.set_burned {
                    obj.model_condition_bits |= 1u128 << MC_BIT_BURNED;
                }
                if let Some(_environment) = topple {
                    #[cfg(feature = "game_client")]
                    Self::with_object_fx_services(
                        &mut self.view.session_view,
                        &mut self.queued_audio_events,
                        fx_player,
                        self.services.world_services.shroud(),
                        effects,
                        &_environment,
                        self.services.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.timing.logic_random,
                        |view| {
                            obj.apply_topple_with_fx(
                                hit.topple_dx,
                                hit.topple_dz,
                                hit.topple_speed,
                                crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_BOUNCE
                                    | crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_FX,
                                &mut |name, object, at_object| {
                                    Self::dispatch_object_phase_fx_with_view(
                                        name,
                                        object,
                                        at_object,
                                        fx_player,
                                        self.services.world_services.shroud(),
                                        view,
                                    )
                                },
                            )
                        },
                    );
                    #[cfg(not(feature = "game_client"))]
                    let _ = obj.apply_topple(
                        hit.topple_dx,
                        hit.topple_dz,
                        hit.topple_speed,
                        crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_BOUNCE
                            | crate::game_logic::host_topple::TOPPLE_OPTIONS_NO_FX,
                    );
                }
                if hit.damage > 0.0 {
                    if self.rules.motion_rules.enhanced() && obj.blast_response_threshold().is_some()
                        && obj.presentation_ash() == 0.
                    {
                        if loads.is_empty() {
                            loads.resize(objects.len(), BlastLoad::default());
                        }
                        loads[hit.target_index].add(
                            Vec3::new(hit.topple_dx, 0., hit.topple_dz),
                            hit.push_force,
                            hit.damage,
                        );
                    }
                    if !alive { continue; }
                    // Sample all simultaneous waves, but deliver death only once.
                    if !obj.is_alive() {
                        continue;
                    }
                    let destroyed = {
                        let owned_victim_id = obj.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Explosive;
                        self.apply_owned_damage_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(meta.source_object),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
                            None,
                            &crate::game_logic::object::DamageHitContext::combined_blast(
                                meta.position,
                            ),
                            effects,
                        )?.is_some_and(|result| result.destroyed)
                    };

                    if destroyed {
                        destroy_ids.push((id, meta.source_team));
                    }
                }
            }

            if !done {
                keep_fields.push(state);
                keep_metas.push(meta);
            }
        }

        self.special_ops.special_power_strikes
            .restore_neutron_slow_death_fields(keep_fields, keep_metas);

        if !impacts.is_empty() {
            self.breach_banks(&impacts, effects);
        }
        // A wreck from an earlier blast can still be consumed. Combine all
        // heat once, without replaying damage, death callbacks or a fling.
        for ((id, alive), load) in objects.into_iter().zip(loads) {
            if load.has_heat() && let Some(body) = self.objects.get_mut(&id) {
                if alive {
                    load.resolve(body);
                } else {
                    load.consume_shell(body);
                }
            }
        }
        for (id, team) in destroy_ids {
            self.mark_object_for_destruction_with_effects(id, Some(team), effects)?;
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ WaveGuideUpdate residual — flood wave motion + damage after DamDie.
    pub(in super::super::super) fn update_wave_guides(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_wave_guides_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_wave_guides_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let tree_move_frame = self.timing.frame;
        use generals_sim::bridge_behavior::is_bridge_span_template;
        use crate::game_logic::host_topple::{
            TOPPLE_OPTIONS_NO_BOUNCE, TOPPLE_OPTIONS_NO_FX,
        };
        use crate::game_logic::host_usa_pilot::HostDeathType;
        use crate::game_logic::host_wave_guide::{
            MC_BIT_FLOODED, WAVE_DAMAGE_RADIUS, WAVE_TOPPLE_FORCE, is_wave_guide_template,
            wave_damage_at_distance,
        };

        let frame = self.timing.frame;
        let is_wave_guide = |object: &Object| {
            object.is_kind_of(crate::game_logic::KindOf::WaveGuide)
                || object.plays(crate::game_logic::Role::WaveGuide)
        };
        let mut guides = Vec::new();
        let mut waiting = Vec::new();
        let mut uninitialized = Vec::new();
        for (&id, object) in self.objects.registered() {
            if !is_wave_guide(object) {
                continue;
            }
            let Some(guide) = &object.display.collapse.wave_guide_data else {
                uninitialized.push((id, object.get_orientation()));
                continue;
            };
            if object.status.disabled.default {
                continue;
            }
            if guide.is_moving(frame) {
                guides.push((id, object.get_position(), object.get_orientation()));
            } else {
                waiting.push(id);
            }
        }

        // C++ WaveGuideUpdate.cpp:93-101, 739-743 disables newly driven
        // guides before movement or audio. Only those guides need a write.
        for (id, facing) in uninitialized {
            let object = &mut self.objects[&id];
            let guide = crate::game_logic::host_wave_guide::HostWaveGuideData {
                facing,
                ..Default::default()
            };
            object.display.collapse.wave_guide_data = Some(Box::new(guide));
            object.status.disabled.default = true;
        }

        if guides.is_empty() {
            // Preserve the waiting-clock update only when no guide is moving.
            for id in waiting {
                if let Some(guide) = self.objects.get_mut(&id)
                    .and_then(|object| object.display.collapse.wave_guide_data.as_mut())
                {
                    guide.ensure_active(frame.max(1));
                }
            }
            return Ok(());
        }

        // C++ startMoving + splash roll, delivered by this world's audio queue.
        let mut audio_jobs: Vec<(ObjectId, String, bool, glam::Vec3)> = Vec::new();
        for (gid, gpos, _) in &guides {
            let Some(obj) = self.objects.get_mut(gid) else {
                continue;
            };
            let (looping, splash) = obj.tick_wave_guide_audio(&self.timing.logic_random, frame);
            if let Some(name) = looping {
                audio_jobs.push((*gid, name, true, *gpos));
            }
            if let Some(name) = splash {
                audio_jobs.push((*gid, name, false, *gpos));
            }
        }
        for (id, name, looping, pos) in audio_jobs {
            let mut req = AudioEventRequest::new(&name)
                .with_object(id)
                .with_position(pos);
            if looping {
                req = req.looping();
            }
            self.queue_audio_event(req);
        }

        let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

        for (gid, gpos, gori) in guides {
            // C++ startMoving: bind WaveGuide1, snap, face the first link.
            let mut apply_ori: Option<f32> = None;
            let mut apply_pos: Option<glam::Vec3> = None;
            // Resolve the complete authored chain at the original startMoving point.
            // The receiving loan ends before object motion, water, damage or callbacks.
            let binding = self
                .objects
                .get(&gid)
                .and_then(|obj| obj.display.collapse.wave_guide_data.as_ref())
                .filter(|wg| !wg.initialized)
                .map(|_| {
                    let owner = self.services.world_services.terrain();
                    let terrain = read_or_recover(owner);
                    terrain.waypoints().bind_wave_guide1()
                });
            if let Some(obj) = self.objects.get_mut(&gid) {
                let cur = obj.get_position();
                if let Some(wg) = obj.display.collapse.wave_guide_data.as_mut() {
                    if !wg.initialized {
                        match binding {
                            Some(generals_sim::terrain::WaveGuide1Bind::Follow {
                                first,
                                last,
                                angle,
                            }) => {
                                wg.final_destination = Some((last.x, last.y));
                                wg.facing = angle;
                                apply_ori = Some(angle);
                                apply_pos = Some(glam::Vec3::new(first.x, first.z, first.y));
                            }
                            Some(generals_sim::terrain::WaveGuide1Bind::InvalidPath) => {
                                wg.mark_done();
                            }
                            Some(generals_sim::terrain::WaveGuide1Bind::MissingWaypoint) | None => {
                                // C++ WaveGuideUpdate.cpp:795-822 compares the wave
                                // against the LAST WaveGuide1 waypoint. With no
                                // authored path there is no destination to reach —
                                // binding the spawn corner (0,0) here let a fresh
                                // flood wave hit "reached destination" on its first
                                // moving tick and die before motion/damage/water.
                                // Leave final_destination unset; the wave keeps
                                // moving along its authored facing.
                                wg.facing = gori;
                            }
                        }
                    } else {
                        wg.facing = gori;
                    }
                    if let Some((dx, dz)) = wg.motion_delta(frame) {
                        let mut p = apply_pos.unwrap_or(cur);
                        p.x += dx;
                        p.z += dz;
                        apply_pos = Some(p);
                    }
                }
            }
            if let Some(obj) = self.objects.get_mut(&gid) {
                if let Some(angle) = apply_ori {
                    obj.set_orientation_with_partition_owner(angle, &mut self.partition_manager);
                }
                let _ = obj;
                if let Some(p) = apply_pos
                    && !self.set_owned_object_position_with_effects(
                        gid,
                        p,
                        tree_move_frame,
                        effects,
                    )
                {
                    continue;
                }
                let Some(obj) = self.objects.get_mut(&gid) else { continue };
                let p = obj.get_position();
                let team = obj.team;
                if let Some(wg) = obj.display.collapse.wave_guide_data.as_mut() {
                    if wg.reached_destination(p.x, p.z) {
                        wg.mark_done();
                        destroy_ids.push((gid, team));
                        continue;
                    }
                    if wg.done {
                        destroy_ids.push((gid, team));
                        continue;
                    }
                }
            }
            let gpos = self
                .objects
                .get(&gid)
                .map(|o| o.get_position())
                .unwrap_or(gpos);

            let preferred = self
                .objects
                .get(&gid)
                .and_then(|o| o.display.collapse.wave_guide_data.as_ref())
                .map(|w| w.preferred_height)
                .unwrap_or(crate::game_logic::host_wave_guide::WAVE_PREFERRED_HEIGHT);

            // C++ WaveGuideUpdate.cpp:411-415 `doWaterMotion` → addWaterVelocity.
            let facing = self.objects.get(&gid).map(|o| o.get_orientation()).unwrap_or(gori);
            let vel = crate::game_logic::host_wave_guide::WAVE_WATER_VELOCITY;
            for (wx, wy) in crate::game_logic::host_wave_guide::wave_shape_world_points(
                gpos.x, gpos.z, facing,
            ) {
                if let Some(tv) = effects.terrain.as_mut() {
                    tv.add_water_velocity(wx, wy, vel, preferred);
                }
                if self.rules.motion_rules.enhanced() && frame.is_multiple_of(3) {
                    let p = glam::Vec2::new(wx, wy);
                    self.battle.environment.landscape.ground.wet(p, 0.35);
                    self.battle.environment.landscape.ground.wave(p, glam::Vec2::from_angle(facing) * 2.);
                }
            }

            let victims: Vec<ObjectId> = self
                .objects
                .registered()
                .filter_map(|(id, o)| {
                    if *id == gid {
                        return None;
                    }
                    if is_wave_guide(o) {
                        return None;
                    }
                    if wave_object_is_bridge_tower(o) {
                        return None;
                    }
                    if o.status.wet {
                        return None;
                    }
                    if !o.is_alive() {
                        return None;
                    }
                    if o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        || o.is_kind_of(crate::game_logic::KindOf::Projectile)
                    {
                        return None;
                    }
                    let p = o.get_position();
                    let is_bridge = wave_object_is_bridge_span(o);
                    if p.y > preferred && !is_bridge {
                        return None;
                    }
                    let dx = p.x - gpos.x;
                    let dz = p.z - gpos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist <= WAVE_DAMAGE_RADIUS {
                        Some(*id)
                    } else {
                        None
                    }
                })
                .collect();

            for vid in victims {
                let Some(obj) = self.objects.get_mut(&vid) else {
                    continue;
                };
                if obj.status.wet {
                    continue;
                }
                obj.status.wet = true;
                let p = obj.get_position();
                let dx = p.x - gpos.x;
                let dz = p.z - gpos.z;
                let dist = (dx * dx + dz * dz).sqrt();
                let dmg = wave_damage_at_distance(dist);
                obj.model_condition_bits |= 1u128 << MC_BIT_FLOODED;
                let is_bridge = wave_object_is_bridge_span(obj);
                // WaveGuideUpdate.cpp:622-629 calls Object::topple before water damage.
                self.topple_with_options(
                    vid,
                    gpos,
                    WAVE_TOPPLE_FORCE,
                    TOPPLE_OPTIONS_NO_BOUNCE | TOPPLE_OPTIONS_NO_FX,
                    effects,
                )?;
                if dmg > 0.0 {
                    if let Some(wg) = self
                        .objects
                        .get_mut(&gid)
                        .and_then(|o| o.display.collapse.wave_guide_data.as_mut())
                    {
                        wg.damage_applications = wg.damage_applications.saturating_add(1);
                    }
                    let team = self
                        .objects
                        .get(&gid)
                        .map(|o| o.team)
                        .unwrap_or(Team::Neutral);
                    if let Some(obj) = self.objects.get_mut(&vid) {
                        let destroyed = {
                            let owned_victim_id = obj.id;
                            let owned_damage_type = crate::game_logic::combat::DamageType::Water;
                            self.apply_settled_damage_owned_with_effects(
                                owned_victim_id,
                                dmg,
                                Some(gid),
                                owned_damage_type,
                                HostDeathType::Flooded,
                                None,
                                effects,
                            )?
                        };
                        if destroyed {
                            destroy_ids.push((vid, team));
                        }
                    }
                    // C++ WaveGuideUpdate.cpp:639-649: apply FLOODED after damage
                    // so the post-damage model state retains FLOODED (and shadows off).
                    if let Some(obj) = self.objects.get_mut(&vid) {
                        obj.model_condition_bits |= 1u128 << MC_BIT_FLOODED;
                    }
                    if is_bridge {
                        self.ensure_named_bridge_template("WaterWaveBridge", 1.0);
                        let _ = self.create_object_with_script_effects(
                            "WaterWaveBridge",
                            Team::Neutral,
                            p,
                            None,
                            effects,
                        );
                        self.delete_owned_bridge_at_with_effects(p, effects);
                    }
                }
            }
        }

        for (id, team) in destroy_ids {
            self.mark_object_for_destruction_with_effects(id, Some(team), effects)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod wave_bridge_tests {
    use super::{wave_object_is_bridge_span, wave_object_is_bridge_tower};
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use std::sync::Arc;

    fn admitted(name: &str, body: &str, kind: Option<KindOf>) -> Object {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(&format!("Object {name}\n{body}\nEnd\n"), "wave_bridge.ini")
            .expect("parse object");
        let mut tmpl = ThingTemplate::new(name);
        if let Some(k) = kind {
            tmpl.add_kind_of(k);
        }
        tmpl.modules.receiving_object_definition =
            Some(Arc::new(parser.get_definition(name).expect("def").clone()));
        Object::new(tmpl, ObjectId(1), Team::Neutral)
    }

    #[test]
    fn wave_bridge_predicates_fail_closed_on_admitted_ini() {
        let fake_tower = admitted("BridgeTowerLookalike", "KindOf = STRUCTURE", None);
        assert!(!wave_object_is_bridge_tower(&fake_tower));

        let real_tower = admitted("ModTower", "KindOf = BRIDGE_TOWER", Some(KindOf::BridgeTower));
        assert!(wave_object_is_bridge_tower(&real_tower));
        assert!(!wave_object_is_bridge_span(&real_tower));

        let fake_span = admitted("GoldenGateBridge", "KindOf = STRUCTURE", None);
        assert!(!wave_object_is_bridge_span(&fake_span));

        let real_span = admitted("ModCrossing", "KindOf = BRIDGE", Some(KindOf::Bridge));
        assert!(wave_object_is_bridge_span(&real_span));

        let flag_span = admitted("ModIsBridge", "IsBridge = Yes", None);
        assert!(wave_object_is_bridge_span(&flag_span));

        let bare = Object::new(
            ThingTemplate::new("BridgeSpan_01"),
            ObjectId(2),
            Team::Neutral,
        );
        assert!(wave_object_is_bridge_span(&bare));
    }
}
