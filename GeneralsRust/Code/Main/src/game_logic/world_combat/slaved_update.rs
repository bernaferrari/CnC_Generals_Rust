//! Receiving Main SlavedUpdate: one original ordered callback and saved owner.
use generals_game_domain::math::PortableMath as _;
use super::super::*;
use crate::game_logic::host_slave_drones::{
    BattleDroneRepairState as Repair, SlavedUpdateMetadata as Data, SlavedUpdateState as State,
};

impl GameLogic {
    /// SlavedUpdate::onSlaverDie calls stopSlavedEffects synchronously,
    /// before SpawnBehavior clears the child's producer.
    pub(in crate::game_logic) fn stop_owned_slaved_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        if let Some(state) = object.squad.slaved_update.as_mut() {
            state.master = None;
            state.guard_offset = Vec3::ZERO;
            object.set_status_unselectable(false);
            self.set_owned_passenger_held(id, false, effects);
            return;
        }
        if object.squad.angry_mob_member {
            object.squad.angry_mob_nexus_id = None;
            object.set_status_unselectable(false);
            self.set_owned_passenger_held(id, false, effects);
        }
    }

    /// C++ SpawnBehavior::onDamage (SpawnBehavior.cpp:776-798) visits the
    /// exact live m_spawnIDs roster in order. SlavedUpdate::onSlaverDamage
    /// forwards the same actual DamageInfo amount through aiGoProne; AIUpdate
    /// then only has an effect when the child owns ProneUpdate
    /// (SlavedUpdate.cpp:81-87, AIUpdate.cpp:3920-3927, ProneUpdate.cpp:68-91).
    pub(in crate::game_logic) fn apply_spawn_behavior_slaver_damage(
        &mut self,
        parent_id: ObjectId,
        actual_damage: f32,
    ) {
        if actual_damage <= 0.0 {
            return;
        }
        let Some(children) = self.objects.get(&parent_id).and_then(|parent| {
            GameLogic::supports_spawn_behavior_child_roster(parent)
                .then(|| parent.life.spawn_behavior.child_births())
        }) else {
            return;
        };
        for (child_id, birth) in children {
            let eligible = self
                .objects
                .get(&parent_id)
                .zip(self.objects.get(&child_id))
                .is_some_and(|(parent, child)| {
                    parent.spawn_behavior_child_birth_matches(child_id, &birth, child)
                        && child.squad.slaved_update.is_some()
                        && child.has_ai_update_interface()
                        && child.display.collapse.prone_update.is_some()
                });
            if eligible {
                self.record_prone_go_if_needed(child_id, actual_damage);
            }
        }
    }

    pub(in crate::game_logic) fn enslave_owned_drone(
        &mut self,
        drone: ObjectId,
        master: ObjectId,
        expected_master_birth: (u64, u64),
    ) -> bool {
        let Some(data) = self
            .objects
            .get(&drone)
            .and_then(|o| o.thing().template.ai.slaved_update_metadata.clone())
        else {
            return false;
        };
        let Some(master_object) = self.objects.get(&master) else {
            return false;
        };
        if expected_master_birth.0 == 0 || self.view.visual_world_epoch != expected_master_birth.1
            || expected_master_birth.0 != master_object.display.visual_object_generation {
            return false;
        }
        let master_stealthed = master_object.status.stealthed;
        let angle = self.slave_random_direction();
        let Some(object) = self.objects.get_mut(&drone) else {
            return false;
        };
        // C++ startSlavedEffects changes only binding and guard offset.
        // Retain the existing repair/countdown continuation on re-enslavement.
        let state = object.squad.slaved_update.get_or_insert_with(State::default);
        state.master = Some(master);
        state.guard_offset = Vec3::new(
            data.guard_max_range * angle.p_cos(),
            0.0,
            data.guard_max_range * angle.p_sin(),
        );
        object.status.unselectable = true;
        if master_stealthed && object.sensors.concealment.innate_stealth {
            self.receive_stealth_grant(drone, true, 0);
        }
        true
    }
    fn slave_random_real(&self, low: f32, high: f32) -> f32 {
        self.timing.logic_random.next_real(low, high)
    }
    fn slave_random_frames(&self, low: i32, high: i32) -> i32 {
        self.timing.logic_random.next_int(low, high)
    }
    fn slave_random_direction(&self) -> f32 {
        self.slave_random_frames(0, std::f32::consts::TAU as i32) as f32
    }
    fn slave_boundary_distance(source: &Object, goal: Vec3) -> f32 {
        let delta = source.get_position() - goal;
        let radius = (*source.geometry_info()).bounding_sphere_radius();
        ((delta.x * delta.x + delta.z * delta.z).sqrt() - radius)
            .max(0.0)
            .powi(2)
    }
    fn slave_move(&mut self, object: ObjectId, goal: Vec3) {
        let _ = self.move_object_with_pathfinding(object, goal, Some(AIState::Moving));
    }
    fn slave_end_repair(&mut self, id: ObjectId, state: &mut State) {
        if state.repair_state == Repair::None {
            return;
        }
        state.end_repair();
        if let Some(object) = self.objects.get_mut(&id) {
            Self::slave_set_model(object, game_engine::common::model_condition::ModelConditionFlags::PACKING);
            object.set_precise_z_and_ultra_accurate(false);
            crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in(
                object,
                crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
                0,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
        }
    }
    #[cfg(test)]
    pub(in crate::game_logic) fn update_owned_slaved_object(
        &mut self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_owned_slaved_object_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    /// SlavedUpdate clears spotting before choosing work, then sets it again
    /// after moving over the victim. Even equal ROF values restart busy weapons.
    fn set_owned_drone_spotting_bonus(&mut self, id: ObjectId, enabled: bool) {
        let Some(master) = self.objects.get_mut(&id) else { return };
        if master.armament.bonuses.drone_spotting == enabled {
            return;
        }
        master.set_weapon_bonus_drone_spotting(enabled);
        self.notify_owned_weapon_bonus_change(id);
    }

    pub(in crate::game_logic) fn update_owned_slaved_object_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((data, mut state)) =
            self.objects
                .get(&id)
                .filter(|o| o.is_alive())
                .and_then(|o| {
                    Some((
                        o.thing().template.ai.slaved_update_metadata.clone()?,
                        o.squad.slaved_update.clone()?,
                    ))
                })
        else {
            return Ok(());
        };
        if state.frames_to_wait > 0 {
            state.frames_to_wait -= 1;
        }
        if state.repair_state == Repair::None {
            if state.frames_to_wait > 0 {
                self.store_slave_state(id, state);
                return Ok(());
            }
            state.frames_to_wait = 7;
        }
        let Some(master_id) = state.master else {
            self.store_slave_state(id, state);
            return Ok(());
        };
        // Source SlavedUpdate.cpp ages the module before testing AI/current
        // locomotor. Persist the countdown even while no member is selected.
        if !self
            .objects
            .get(&id)
            .is_some_and(|o| o.motion.locomotor.selected_locomotor_definition.is_some())
        {
            self.store_slave_state(id, state);
            return Ok(());
        }
        let Some(master) = self
            .objects
            .get(&master_id)
            .filter(|o| !o.status.effectively_dead && !o.is_unmanned())
        else {
            let birth = self.objects[&id].display.visual_object_generation;
            let epoch = self.view.visual_world_epoch;
            self.store_slave_state(id, state);
            self.stop_owned_slaved_effects(id, presentation_effects);
            if !self.spawn_identity_matches(id, birth, epoch) {
                return Ok(());
            }
            self.set_owned_unmanned(id, presentation_effects)?;
            if self.spawn_identity_matches(id, birth, epoch) {
                if let Some(drone) = self.objects.get_mut(&id) {
                    drone.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, presentation_effects)?;
                }
            }
            return Ok(());
        };
        let mpos = master.get_position();
        let master_identity = master.identity.team_instance_id;
        let master_layer = master.motion.pathfind_layer;
        let hp_percent = if data.repair_rate > 0.0 {
            (master.active_body_ledger.health.current / master.active_body_ledger.health.maximum * 100.0) as i32
        } else {
            100
        };
        let victim = master.targeting.target.and_then(|target| {
            self.objects
                .get(&target)
                .map(|o| (target, o.get_position()))
        });
        let destination = master.movement.path.last().copied();
        let drone_identity = self
            .objects
            .get(&id)
            .and_then(|drone| drone.identity.team_instance_id);
        if let (Some(master_team), Some(drone_team)) = (master_identity, drone_identity) {
            if self.host_team_relationship(master_team, drone_team)
                != Some(game_engine::common::game_common::Relationship::Allies)
            {
                self.defect_host_object_with_effects(id, master_team, 0, presentation_effects)?;
            }
        }
        if data.stay_on_master_layer {
            self.set_owned_pathfinder_layer(id, master_layer);
        }
        self.set_owned_drone_spotting_bonus(master_id, false);
        // CPP188: urgent repair precedes master's victim and scouting.
        if hp_percent <= data.repair_priority_percent {
            self.slave_repair_with_effects(id, master_id, &data, &mut state, presentation_effects)?;
            self.store_slave_state(id, state);
            return Ok(());
        }
        if let Some((_target, position)) = victim.filter(|_| data.attack_range != 0.0) {
            self.slave_end_repair(id, &mut state);
            let Some(drone) = self.objects.get(&id) else {
                return Ok(());
            };
            let distance = Self::slave_boundary_distance(drone, position);
            let mut goal = self.slave_clamped_goal(mpos, position, distance, data.attack_range);
            self.slave_wander(&mut goal, &mut state, data.attack_wander_range);
            self.store_slave_state(id, state);
            self.slave_move(id, goal);
            if distance < data.range_bonus_distance.powi(2) {
                self.set_owned_drone_spotting_bonus(master_id, true);
            }
            return Ok(());
        }
        if let Some(destination) = destination.filter(|destination| {
            data.scout_range != 0.0
                && self.objects.get(&master_id).is_some_and(|master| {
                    Self::slave_boundary_distance(master, *destination)
                        > (data.guard_max_range * 0.5).powi(2)
                })
        }) {
            self.slave_end_repair(id, &mut state);
            let Some(drone) = self.objects.get(&id) else {
                return Ok(());
            };
            let distance = Self::slave_boundary_distance(drone, destination);
            let mut goal = self.slave_clamped_goal(mpos, destination, distance, data.scout_range);
            self.slave_wander(&mut goal, &mut state, data.scout_wander_range);
            self.store_slave_state(id, state);
            self.slave_move(id, goal);
            return Ok(());
        }
        if hp_percent < 100 {
            self.slave_repair_with_effects(id, master_id, &data, &mut state, presentation_effects)?;
            self.store_slave_state(id, state);
            return Ok(());
        }
        let mut pinned = mpos + Vec3::new(state.guard_offset.x, 0.0, state.guard_offset.z);
        state.guard_offset.y = self.terrain_height_at(pinned).unwrap_or(0.0);
        let Some(object) = self.objects.get(&id) else {
            return Ok(());
        };
        if data.guard_max_range != 0.0
            && ((object.ai_state() == AIState::Idle
                && object.get_position().distance_squared(pinned) > 225.0)
                || object.get_position().distance_squared(mpos)
                    > (2.0 * data.guard_max_range).powi(2))
        {
            self.slave_end_repair(id, &mut state);
            // Original guard uses guardMaxRange, gated by guardWanderRange.
            if data.guard_wander_range != 0.0 {
                self.slave_wander(&mut pinned, &mut state, data.guard_max_range);
            }
            self.store_slave_state(id, state);
            self.slave_move(id, pinned);
        } else {
            self.store_slave_state(id, state);
        }
        Ok(())
    }

    fn store_slave_state(&mut self, id: ObjectId, state: State) {
        if let Some(object) = self.objects.get_mut(&id) {
            object.squad.slaved_update = Some(state);
        }
    }
    fn slave_clamped_goal(&self, master: Vec3, target: Vec3, distance: f32, range: f32) -> Vec3 {
        if distance > range * range {
            master + (target - master).normalize_or_zero() * range
        } else {
            target
        }
    }
    fn slave_wander(&self, goal: &mut Vec3, state: &mut State, range: f32) {
        if range == 0.0 {
            return;
        }
        let angle = self.slave_random_direction();
        state.guard_offset = Vec3::new(range * angle.p_cos(), 0.0, range * angle.p_sin());
        goal.x += state.guard_offset.x;
        goal.z += state.guard_offset.z;
        state.guard_offset.y = self.terrain_height_at(*goal).unwrap_or(0.0);
    }

    fn slave_repair_with_effects(
        &mut self,
        id: ObjectId,
        master: ObjectId,
        data: &Data,
        state: &mut State,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let (Some(source), Some(target)) = (self.objects.get(&id), self.objects.get(&master))
        else {
            return Ok(());
        };
        let mpos = target.get_position();
        // CPP Partition object/object distance subtracts both bounding spheres.
        let delta = source.get_position() - mpos;
        let radii = (*source.geometry_info()).bounding_sphere_radius()
            + (*target.geometry_info()).bounding_sphere_radius();
        let distance = ((delta.x * delta.x + delta.z * delta.z).sqrt() - radii)
            .max(0.0)
            .powi(2);
        let close = distance < 144.0;
        if close {
            match state.repair_state {
                Repair::None => self.slave_set_repair(
                    id,
                    master,
                    data,
                    state,
                    Repair::Ready,
                    presentation_effects,
                ),
                Repair::Ready | Repair::Extending if state.frames_to_wait == 0 => self
                    .slave_set_repair(
                        id,
                        master,
                        data,
                        state,
                        Repair::Welding,
                        presentation_effects,
                    ),
                Repair::Unpacking | Repair::Welding | Repair::Retracting
                    if state.frames_to_wait == 0 =>
                {
                    self.slave_set_repair(
                        id,
                        master,
                        data,
                        state,
                        Repair::Ready,
                        presentation_effects,
                    )
                }
                _ => {}
            }
        } else {
            state.repairing = false;
            let Some(radius) = self.objects.get(&master).map(|o| {
                o.thing()
                    .template
                    .geometry.geometry_info
                    .bounding_sphere_radius()
            }) else {
                return Ok(());
            };
            if let Some(object) = self.objects.get_mut(&id) {
                object.set_precise_z_pos(distance < (radius * 2.0).powi(2));
            }
            let mut goal = mpos;
            goal.y += self.slave_random_real(data.repair_min_altitude, data.repair_max_altitude);
            self.store_slave_state(id, state.clone());
            self.slave_move(id, goal);
            if state.frames_to_wait == 0 {
                self.slave_set_repair(id, master, data, state, Repair::Ready, presentation_effects);
            }
        }
        if close && state.repairing {
            self.store_slave_state(id, state.clone());
            let Some(before) = self.objects.get(&master).map(|o| o.active_body_ledger.health.current) else {
                return Ok(());
            };
            // CPP SlavedUpdate493 enters Body::attemptHealing directly.
            self.apply_owned_healing_with_effects(
                master,
                data.repair_rate / 30.0,
                None,
                presentation_effects,
            )?;
            let gain = self
                .objects
                .get(&master)
                .map_or(0.0, |o| o.active_body_ledger.health.current - before);
            if gain > 0.0 {
                #[cfg(test)] { self.observations.combat.battle_drone_repairs += 1; }
                #[cfg(test)] { self.observations.combat.battle_drone_repair_amount += gain; }
            }
        }
        Ok(())
    }
    fn slave_set_model(object: &mut Object, flag: game_engine::common::model_condition::ModelConditionFlags) {
        use game_engine::common::model_condition::ModelConditionFlags as M;
        let clear = M::PACKING
            | M::UNPACKING
            | M::FIRING_B
            | M::FIRING_C
            | M::BETWEEN_FIRING_SHOTS_B
            | M::BETWEEN_FIRING_SHOTS_C
            | M::RELOADING_B
            | M::RELOADING_C;
        object.model_condition_bits =
            (object.model_condition_bits & !(clear.bits() as u128)) | flag.bits() as u128;
    }
    fn slave_set_repair(
        &mut self,
        id: ObjectId,
        master: ObjectId,
        data: &Data,
        state: &mut State,
        desired: Repair,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if state.repair_state == desired {
            return;
        }
        let mut move_spot = false;
        let mut sparks = false;
        let flag = match desired {
            Repair::Ready => match state.repair_state {
                Repair::None => {
                    state.repair_state = Repair::Unpacking;
                    state.frames_to_wait = 15;
                    Some(game_engine::common::model_condition::ModelConditionFlags::UNPACKING)
                }
                Repair::Welding => {
                    state.repair_state = Repair::Retracting;
                    state.frames_to_wait = 5;
                    move_spot = true;
                    Some(game_engine::common::model_condition::ModelConditionFlags::FIRING_C)
                }
                _ => {
                    state.repair_state = Repair::Ready;
                    state.frames_to_wait =
                        self.slave_random_frames(data.min_ready_frames, data.max_ready_frames);
                    None
                }
            },
            Repair::Welding if state.repair_state == Repair::Ready => {
                state.repair_state = Repair::Extending;
                state.frames_to_wait = 5;
                Some(game_engine::common::model_condition::ModelConditionFlags::FIRING_B)
            }
            Repair::Welding => {
                state.repair_state = Repair::Welding;
                state.frames_to_wait =
                    self.slave_random_frames(data.min_weld_frames, data.max_weld_frames);
                state.repairing = true;
                sparks = true;
                None
            }
            _ => None,
        };
        if let Some(flag) = flag {
            if let Some(object) = self.objects.get_mut(&id) {
                Self::slave_set_model(object, flag);
            }
        }
        self.store_slave_state(id, state.clone());
        if move_spot && data.repair_range != 0.0 {
            let angle = self.slave_random_direction();
            if let Some(mut goal) = self.objects.get(&master).map(|o| o.get_position()) {
                goal.x += data.repair_range * angle.p_cos();
                goal.z += data.repair_range * angle.p_sin();
                goal.y = self.terrain_height_at(goal).unwrap_or(0.0)
                    + self.slave_random_real(data.repair_min_altitude, data.repair_max_altitude);
                state.guard_offset = goal;
                if let Some(object) = self.objects.get_mut(&id) {
                    crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in(
                        object,
                        crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
                        0,
                        self.rules.combat_rules.locomotor_definitions.receiving(),
                    );
                    object.set_precise_z_and_ultra_accurate(true);
                }
                self.store_slave_state(id, state.clone());
                self.slave_move(id, goal);
            }
        }
        if sparks && !data.welding_system.is_empty() {
            let Some(object) = self.objects.get(&id) else {
                return;
            };
            let pose = object.get_position();
            // SlavedUpdate.cpp:611–620 adds a local pristine offset directly
            // to the drone's position, without rotating it by the drone's yaw.
            let local = self.query_pristine_local_bone_transforms(
                object, presentation_effects.pristine_bones, &data.welding_bone, 0, 1, 0, 0,
            ).ok().and_then(|bones| bones.into_iter().next());
            let pose = pose + local.map_or(Vec3::ZERO, |bone| {
                let translation = bone.w_axis;
                Vec3::new(translation.x, translation.z, translation.y)
            });
            self.weapons.combat_particles.spawn_named(
                crate::game_logic::combat_particles::CombatParticleKind::ParticleSysBone,
                &data.welding_system,
                pose,
                self.timing.frame,
                Some(id),
                None,
                presentation_effects,
            );
            let event = self.misc_audio_event("RepairSparks");
            self.queue_audio_event(AudioEventRequest::new(&event).with_position(pose));
            // Emitted-particle lifetime override remains a separately tracked
            // native presentation provider, not a fake system expiration.
        }
    }
}
