//! Prone, float, checkpoint, radius-decal, steering, enemy-near, base-regenerate, and tensile-formation updates.
use super::*;

impl GameLogic {
    /// C++ BaseRegenerateUpdate (structure auto-heal after delay).
    /// C++ EnemyNearUpdate (scan vision for enemies → ENEMYNEAR).
    /// C++ AnimationSteeringUpdate (Battle Bus turn model conditions).
    /// Apply the slaver's actual damage to the child's authored ProneUpdate.
    pub(in crate::game_logic) fn record_prone_go_if_needed(&mut self, id: ObjectId, damage: f32) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        let Some(prone) = object.display.collapse.prone_update.as_mut() else {
            return;
        };
        let before = prone.prone_frames;
        let started = prone.go_prone_damage(damage);
        if prone.prone_frames > before {
            self.behavior.behavior_modules.prone_update_reg
                .record_go_prone(prone.prone_frames.saturating_sub(before) as u32);
        }
        if started {
            let _ = object.apply_status_bits_upgrade_masks(&["NO_ATTACK"], &[]);
            if let Some(bit) = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("PRONE") {
                object.model_condition_bits |= 1u128 << bit;
            }
        }
    }

    /// C++ FloatUpdate (boat sway / optional water snap).
    #[cfg(any(test, feature = "integration-tests"))]
    pub(in super::super::super) fn update_float_update(&mut self) {
        self.update_float_update_with_effects(&mut Default::default())
            .expect("receiving FloatUpdate failed");
    }

    /// Exercise the actual FloatUpdate phase without the enclosing world-services
    /// publication, so integration tests can detect accidental ambient lookup.
    #[cfg(feature = "integration-tests")]
    #[doc(hidden)]
    pub fn update_float_for_owner_test(&mut self) {
        self.update_float_update();
    }

    pub(in super::super::super) fn update_float_update_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame;
        let ids: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, object)| object.is_alive() && object.display.collapse.float_update.is_some())
            .map(|(id, object)| {
                (
                    *id,
                    std::sync::Arc::downgrade(&object.display.visual_draw_identity_token),
                )
            })
            .collect();
        for (id, birth) in ids {
            let original = |world: &Self| {
                world.objects.get(&id).is_some_and(|object| {
                    birth.ptr_eq(&std::sync::Arc::downgrade(
                        &object.display.visual_draw_identity_token,
                    ))
                })
            };
            let Some(object) = self.objects.get(&id).filter(|_| original(self)) else {
                continue;
            };
            let position = object.get_position();
            let Some(enabled) = object.display.collapse.float_update.as_ref().map(|float| float.enabled) else {
                continue;
            };
            if enabled {
                if let Some(water_y) = self.water_surface_at(position) {
                    let mut target = position;
                    target.y = water_y;
                    if !self.set_owned_object_position_with_effects(id, target, frame, effects)
                        || !original(self)
                    {
                        continue;
                    }
                    self.behavior.behavior_modules.float_update_reg.record_snap();
                }
            }
            let Some(object) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(data) = object.display.collapse.float_update.as_mut() else {
                continue;
            };
            data.tick_sway(frame);
            let (yaw, pitch) = (data.yaw, data.pitch);
            self.behavior.behavior_modules.float_update_reg.record_sway();
            let Some(local_player_id) = effects.view.as_ref().map(|view| view.local_player_id()) else {
                continue;
            }; // Explicit headless: there is no Drawable to mutate.
            let source = self
                .current_native_slave_source(id, local_player_id)
                .map_err(|error| {
                    generals_sim::GameLogicError::Configuration(format!(
                        "FloatUpdate receiving source: {error}"
                    ))
                })?;
            let Some(view) = effects.view.as_deref_mut() else {
                continue;
            };
            let previous = view
                .drawable_instance_transform(&source)
                .map_err(generals_sim::GameLogicError::Configuration)?;
            if let Some(previous) = previous {
                if !original(self) {
                    continue;
                }
                let matrix = crate::game_logic::host_float_update::rebuild_receiving_instance(
                    previous, yaw, pitch,
                );
                let Some(view) = effects.view.as_deref_mut() else {
                    continue;
                };
                view.set_drawable_instance_transform(&source, Some(matrix))
                    .map_err(generals_sim::GameLogicError::Configuration)?;
            }
        }
        Ok(())
    }

    pub(in super::super::super) fn update_checkpoint_update(&mut self) {
        if !self.objects.has_proximity_updates() {
            return;
        }
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && self.objects.proximity_updates(o.id).is_some_and(|state| state.checkpoint.is_some()))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let (team, pos, vision, needs_scan) = {
                let Some(obj) = self.objects.get(&id) else {
                    continue;
                };
                let Some(cp) = self.objects.proximity_updates(id).and_then(|state| state.checkpoint.as_ref()) else {
                    continue;
                };
                (
                    obj.team,
                    obj.get_position(),
                    cp.vision_range.max(obj.sensors.vision.vision_range),
                    cp.needs_scan(),
                )
            };

            let scan = if needs_scan {
                let mut enemy = false;
                let mut ally = false;
                for (oid, o) in self.objects.registered() {
                    if *oid == id || !o.is_alive() {
                        continue;
                    }
                    let op = o.get_position();
                    let dx = op.x - pos.x;
                    let dz = op.z - pos.z;
                    if (dx * dx + dz * dz).sqrt() > vision {
                        continue;
                    }
                    if o.is_targetable_by_enemy_of(team) {
                        enemy = true;
                    } else if o.team == team {
                        ally = true;
                    }
                    if enemy && ally {
                        break;
                    }
                }
                Some((enemy, ally))
            } else {
                None
            };

            let anim = self.objects.proximity_updates_mut(id)
                .and_then(|state| state.checkpoint.as_mut())
                .and_then(|state| state.tick(scan).then_some(state.door_anim));
            if let Some(anim) = anim
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.set_checkpoint_door_anim(anim);
            }
        }
    }

    pub(in super::super::super) fn update_radius_decal_update(&mut self) {
        let frame = self.timing.frame as u32;
        let draw_icon_ui = self.get_draw_icon_ui();
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.display.appearance.radius_decal_update.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            // RadiusDecalUpdate::update reads OBJECT_STATUS_IS_ATTACKING.
            // Stop may clear it while the AI machine retains its attack state.
            let attacking = obj.status.attacking;
            let Some(rd) = obj.display.appearance.radius_decal_update.as_mut() else {
                continue;
            };
            if !rd.awake {
                continue;
            }
            self.behavior.behavior_modules.radius_decal_update_reg.record_update();
            if rd.tick(frame, attacking, draw_icon_ui) {
                self.behavior.behavior_modules.radius_decal_update_reg.record_kill(true);
            }
        }
    }

    pub(in super::super::super) fn update_prone_update(&mut self) {
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.display.collapse.prone_update.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(pu) = obj.display.collapse.prone_update.as_mut() else {
                continue;
            };
            let was_prone = pu.is_prone();
            let recovered = pu.tick();
            let prone_now = pu.is_prone();
            let no_attack = pu.no_attack;
            let model_prone = pu.model_prone;
            if recovered {
                self.behavior.behavior_modules.prone_update_reg.record_recovery();
            }
            // Mirror NO_ATTACK status bit.
            if no_attack {
                let _ = obj.apply_status_bits_upgrade_masks(&["NO_ATTACK"], &[]);
            } else if was_prone && !prone_now {
                let _ = obj.apply_status_bits_upgrade_masks(&[], &["NO_ATTACK"]);
            }
            if model_prone {
                if let Some(bit) =
                    crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                        "PRONE",
                    )
                {
                    obj.model_condition_bits |= 1u128 << bit;
                }
            } else if recovered {
                if let Some(bit) =
                    crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                        "PRONE",
                    )
                {
                    obj.model_condition_bits &= !(1u128 << bit);
                }
            }
        }
    }

    pub(in super::super::super) fn update_animation_steering(&mut self) {
        let frame = self.timing.frame;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, object)| {
                object.display.collapse.animation_steering.is_some()
                    && object.is_alive()
                    && object.display.visuals.has_drawable
                    && object.get_template().authors_behavior_module("PhysicsBehavior")
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let turning = obj.motion.physics.physics_turning;
            let Some(anim) = obj.display.collapse.animation_steering.as_mut() else {
                continue;
            };
            if let Some(transition) = anim.tick(frame, turning) {
                self.behavior.behavior_modules.animation_steering_reg.record_transition(transition);
            }
        }
    }

    pub(in super::super::super) fn update_enemy_near(&mut self) {
        if !self.objects.has_proximity_updates() {
            return;
        }
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && self.objects.proximity_updates(o.id).is_some_and(|state| state.enemy_near.is_some()))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let (team, pos, vision, needs_scan) = {
                let Some(obj) = self.objects.get(&id) else {
                    continue;
                };
                let Some(en) = self.objects.proximity_updates(id).and_then(|state| state.enemy_near.as_ref()) else {
                    continue;
                };
                (
                    obj.team,
                    obj.get_position(),
                    en.vision_range.max(obj.sensors.vision.vision_range),
                    en.scan_delay == 0,
                )
            };

            let enemy_present = if needs_scan {
                let mut found = false;
                for (oid, o) in self.objects.registered() {
                    if *oid == id || !o.is_alive() {
                        continue;
                    }
                    let op = o.get_position();
                    let dx = op.x - pos.x;
                    let dz = op.z - pos.z;
                    if (dx * dx + dz * dz).sqrt() <= vision && o.is_targetable_by_enemy_of(team) {
                        found = true;
                        break;
                    }
                }
                Some(found)
            } else {
                None
            };

            if let Some(state) = self.objects.proximity_updates_mut(id)
                .and_then(|state| state.enemy_near.as_mut())
            {
                state.tick(enemy_present);
                let near = state.model_enemy_near || state.enemy_near;
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_enemy_near_model_condition(near);
                }
            }
        }
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_base_regenerate(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_base_regenerate_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn update_base_regenerate_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame as u32;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.condition.healing.base_regenerate.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            // The timer owns only scheduling. End both module and Object loans
            // before CPP BaseRenerateUpdate.cpp:118 attempts Healing on this
            // receiving world; callbacks can observe the committed body now.
            let (amount, consumed_damage_delay) = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                let max_h = obj.active_body_ledger.health.maximum.max(obj.active_body_ledger.max_health).max(1.0);
                let cur = obj.active_body_ledger.health.current;
                let under = obj.status.under_construction;
                let sold = obj.status.sold;
                let Some(br) = obj.condition.healing.base_regenerate.as_mut() else {
                    continue;
                };
                let had_pending = br.pending_damage;
                let amount = br.tick_heal_amount(frame, cur, max_h, under, sold);
                (amount, had_pending && !br.pending_damage)
            };
            if consumed_damage_delay {
                self.behavior.behavior_modules.base_regenerate_reg.record_damage_delay();
            }
            if amount > 0.0 {
                // CPP BaseRenerateUpdate118 uses Object::attemptHealing.
                self.apply_owned_healing_with_effects(
                    id,
                    amount,
                    Some(id),
                    presentation_effects,
                )?;
                self.behavior.behavior_modules.base_regenerate_reg.record_heal(amount);
            }
        }
        Ok(())
    }

    /// Notify BaseRegenerateUpdate residual after non-heal damage.
    pub fn notify_base_regenerate_damage(&mut self, id: ObjectId, is_healing: bool) {
        let frame = self.timing.frame as u32;
        if let Some(obj) = self.objects.get_mut(&id) {
            if obj.condition.healing.base_regenerate.is_some() {
                obj.notify_base_regenerate_damage(frame, is_healing);
                if !is_healing {
                    self.behavior.behavior_modules.base_regenerate_reg.record_damage_delay();
                }
            }
        }
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_tensile_formations(&mut self) {
        self.update_tensile_formations_with_effects(&mut Default::default());
    }

    pub(in super::super::super) fn update_tensile_formations_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::AudioEventRequest;
        use crate::game_logic::host_tensile_formation::{
            TENSILE_BODY_DAMAGED_HEALTH_FRAC, TENSILE_CRACK_SOUND, TENSILE_PROPAGATE_RADIUS,
        };

        let frame = self.timing.frame as u32;
        let members: Vec<(ObjectId, Vec3)> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.has_tensile_formation())
            .map(|(id, o)| (*id, o.get_position()))
            .collect();
        if members.is_empty() {
            return;
        }

        let ids: Vec<ObjectId> = members.iter().map(|(id, _)| *id).collect();
        let mut crack_events: Vec<Vec3> = Vec::new();
        let mut propagate_centers: Vec<Vec3> = Vec::new();
        let mut rubble_ids: Vec<ObjectId> = Vec::new();
        let mut position_updates: Vec<(ObjectId, Vec3)> = Vec::new();

        for id in ids {
            let (pos, health_frac, terrain_y_fallback) = {
                let Some(obj) = self.objects.get(&id) else {
                    continue;
                };
                (
                    obj.get_position(),
                    obj.health_fraction(),
                    obj.get_position().y,
                )
            };

            let eps = 4.0;
            let h0 = self.terrain_height_at(pos).unwrap_or(terrain_y_fallback);
            let h_x = self
                .terrain_height_at(Vec3::new(pos.x + eps, pos.y, pos.z))
                .unwrap_or(h0);
            let h_z = self
                .terrain_height_at(Vec3::new(pos.x, pos.y, pos.z + eps))
                .unwrap_or(h0);
            let mut normal = Vec3::new(h0 - h_x, eps, h0 - h_z);
            if normal.length_squared() < 1.0e-8 {
                normal = Vec3::Y;
            } else {
                normal = normal.normalize();
            }

            // Sample terrain heights without holding object borrows.
            let gh_samples: Vec<(f32, f32, f32)> = {
                let mut samples = Vec::new();
                // Freeze bounded observations before the mutable object tick.
                for dx in [-8.0_f32, 0.0, 8.0] {
                    for dz in [-8.0_f32, 0.0, 8.0] {
                        let x = pos.x + dx;
                        let z = pos.z + dz;
                        if let Some(height) = self.terrain_ground_height_at(Vec3::new(x, 0.0, z)) {
                            samples.push((x, z, height));
                        }
                    }
                }
                samples
            };
            let flat_y = h0;
            let ground_height_at = move |x: f32, z: f32| -> f32 {
                if gh_samples.is_empty() {
                    return flat_y;
                }
                let mut best = flat_y;
                let mut best_d = f32::MAX;
                for &(sx, sz, h) in &gh_samples {
                    let d = (sx - x) * (sx - x) + (sz - z) * (sz - z);
                    if d < best_d {
                        best_d = d;
                        best = h;
                    }
                }
                best
            };

            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            if obj.squad.tensile_formation.is_none() {
                continue;
            }
            // Init links before exclusive data tick.
            let needs_init = obj
                .squad.tensile_formation
                .as_ref()
                .map(|d| !d.links_inited)
                .unwrap_or(false);
            if needs_init {
                if let Some(data) = obj.squad.tensile_formation.as_mut() {
                    data.init_links(id, pos, &members);
                }
            }
            let Some(data) = obj.squad.tensile_formation.as_mut() else {
                continue;
            };
            let result = data.tick(frame, pos, health_frac, normal, &ground_height_at, &members);
            if result.became_enabled {
                self.behavior.behavior_modules.tensile_formation_reg.record_enable();
            }
            if result.play_crack {
                crack_events.push(pos);
            }
            if result.propagate {
                propagate_centers.push(result.new_pos.unwrap_or(pos));
            }
            if result.became_rubble {
                rubble_ids.push(id);
            }
            if result.slid {
                self.behavior.behavior_modules.tensile_formation_reg.record_slide();
            }
            if let Some(np) = result.new_pos {
                position_updates.push((id, np));
            }
        }

        for (id, np) in position_updates {
            self.set_owned_object_position_with_effects(id, np, self.timing.frame, presentation_effects);
        }

        for pos in crack_events {
            self.behavior.behavior_modules.tensile_formation_reg.record_crack();
            self.queue_audio_event(
                AudioEventRequest::new(TENSILE_CRACK_SOUND)
                    .with_position(pos)
                    .with_priority(120),
            );
        }

        for center in propagate_centers {
            self.behavior.behavior_modules.tensile_formation_reg.record_propagate();
            let hurt: Vec<ObjectId> = self
                .objects
                .registered()
                .filter(|(_, o)| o.is_alive() && o.has_tensile_formation())
                .filter(|(_, o)| {
                    let p = o.get_position();
                    let dx = p.x - center.x;
                    let dz = p.z - center.z;
                    (dx * dx + dz * dz).sqrt() <= TENSILE_PROPAGATE_RADIUS
                })
                .map(|(hid, _)| *hid)
                .collect();
            for hid in hurt {
                if let Some(o) = self.objects.get_mut(&hid) {
                    let max_h = o.active_body_ledger.health.maximum.max(o.active_body_ledger.max_health).max(1.0);
                    let cap = max_h * TENSILE_BODY_DAMAGED_HEALTH_FRAC;
                    if o.active_body_ledger.health.current > cap {
                        o.internal_change_health(cap - o.active_body_ledger.health.current);
                    }
                    if let Some(tf) = o.squad.tensile_formation.as_mut() {
                        tf.set_enabled(true);
                    }
                }
            }
        }

        for id in rubble_ids {
            self.behavior.behavior_modules.tensile_formation_reg.record_rubble();
            if let Some(o) = self.objects.get_mut(&id) {
                // Tensile rubble flags remain host.
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                if let Some(tf) = o.squad.tensile_formation.as_mut() {
                    tf.rubble = true;
                    tf.done = true;
                    tf.moving = false;
                    tf.freefall = false;
                    tf.post_collapse = true;
                }
            }
        }
    }
}
