//! Receiving Main MobMemberSlavedUpdate: autonomous member-side update logic.
//!
//! Source: GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Update/
//! MobMemberSlavedUpdate.cpp. The module is instance-owned here; no dual-world
//! compatibility registry or process-global object lookup participates.
use super::super::*;
use generals_sim::object::mob_member_slaved_update::{
    MobMemberMobState, MobMemberSlavedUpdateRuntime,
};

#[derive(Clone, Copy)]
struct MobMemberModuleFacts {
    must_catch_up_radius: f32,
    squirrelliness: f32,
    catch_up_crisis_bail_time: u32,
}

fn mob_member_module_facts(object: &Object) -> Option<MobMemberModuleFacts> {
    let receiving = object.get_template().draw.receiving_client_template.as_ref()?;
    let module = receiving.behavior_modules().iter().find(|module| {
        module.name.as_str().eq_ignore_ascii_case("MobMemberSlavedUpdate")
    })?;
    let guard = module.data.read();
    let data = guard.downcast_ref::<generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateModuleData>()?;
    Some(MobMemberModuleFacts {
        must_catch_up_radius: data.must_catch_up_radius as f32,
        squirrelliness: data.squirrelliness_ratio.clamp(0.0, 1.0),
        catch_up_crisis_bail_time: data.catch_up_crisis_bail_time,
    })
}

fn model_bit(bit: u32) -> u128 {
    1u128 << bit
}

fn goal_position(object: &Object) -> Vec3 {
    object
        .motion.navigation.path_goal_position
        .or_else(|| object.movement.path.last().copied())
        .or(object.motion.navigation.requested_destination)
        .or(object.movement.target_position)
        .unwrap_or(Vec3::ZERO)
}

fn locomotor_distance_to_goal(object: &Object) -> f32 {
    let Some(goal) = object
        .movement
        .path
        .last()
        .copied()
        .or(object.motion.navigation.path_goal_position)
        .or(object.movement.target_position)
    else {
        return 0.0;
    };
    object.host_locomotor_distance_to_goal(object.get_position(), goal)
}

impl GameLogic {
    /// Construct the receiving module state, including the exact constructor
    /// RNG consumption: one integer 0..20 followed by three real color draws.
    /// The color is retained because Xfer carries it even though the retail
    /// colorTint call is commented out.
    pub(in crate::game_logic) fn construct_mob_member_slaved_update_state(
        &mut self,
        id: ObjectId,
    ) {
        let Some((generation, facts)) = self
            .objects
            .get(&id)
            .filter(|object| object.squad.angry_mob_member)
            .and_then(|object| mob_member_module_facts(object).map(|facts| {
                (object.display.visual_object_generation, facts)
            }))
        else {
            return;
        };
        let epoch = self.view.visual_world_epoch;
        if self
            .special_ops.unit_abilities.mob_member_slaved_updates
            .get_valid(id, generation, epoch)
            .is_some()
        {
            return;
        }
        let frames_to_wait = self.timing.logic_random.next_int(0, 20);
        let personal_color = [
            self.timing.logic_random.next_real(0.2, 0.4),
            self.timing.logic_random.next_real(0.2, 0.4),
            self.timing.logic_random.next_real(0.2, 0.4),
        ];
        self.special_ops.unit_abilities.mob_member_slaved_updates.insert(
            id,
            MobMemberSlavedUpdateRuntime::new(
                generation,
                epoch,
                frames_to_wait,
                personal_color,
                facts.squirrelliness,
            ),
        );
    }

    /// MobMemberSlavedUpdate::stopSlavedEffects. This is deliberately not a
    /// drone unmanned transition: mob members suicide through Object::kill on
    /// the next update after their slaver link is gone.
    pub(in crate::game_logic) fn stop_owned_mob_member_slaved_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(object) = self.objects.get_mut(&id) {
            object.squad.angry_mob_nexus_id = None;
            object.set_status_unselectable(false);
        }
        self.set_owned_passenger_held(id, false, effects);
    }

    fn kill_mob_member_like_object_kill(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // C++ Object::kill submits DAMAGE_UNRESISTABLE / DEATH_NORMAL through
        // the body and die modules. Direct deletion would bypass those modules.
        let _ = self.apply_owned_kill_with_effects(
            id,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            effects,
        )?;
        Ok(())
    }

    fn mob_member_ai_move_to(
        &mut self,
        id: ObjectId,
        goal: Vec3,
    ) {
        if let Some(object) = self.objects.get_mut(&id) {
            object.orders.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        }
        let _ = self.move_object_with_pathfinding(id, goal, Some(AIState::Moving));
    }

    fn mob_member_ai_attack_object(
        &mut self,
        id: ObjectId,
        victim: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let result = self.private_attack_object_with_effects(id, victim, 999, effects);
        // AIUpdate.cpp:3411 writes the command source after entering the
        // attack state, regardless of whether that entry continues.
        if let Some(object) = self.objects.get_mut(&id) {
            object.orders.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        }
        let _ = result?;
        Ok(())
    }

    fn update_one_mob_member_slaved_update(
        &mut self,
        id: ObjectId,
        generation: u64,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let epoch = self.view.visual_world_epoch;
        let Some(facts) = self.objects.get(&id).and_then(mob_member_module_facts) else {
            return Ok(());
        };
        if self
            .special_ops.unit_abilities.mob_member_slaved_updates
            .get_valid(id, generation, epoch)
            .is_none()
        {
            // Objects admitted outside canonical SpawnBehavior construction
            // still construct their module before the first update.
            self.construct_mob_member_slaved_update_state(id);
        }

        let slaver = self.objects.get(&id).and_then(|object| object.squad.angry_mob_nexus_id);
        let master_present = slaver.is_some_and(|master| self.objects.get(&master).is_some());
        if !master_present {
            self.stop_owned_mob_member_slaved_effects(id, effects);
            self.special_ops.unit_abilities.mob_member_slaved_updates.remove(id);
            self.kill_mob_member_like_object_kill(id, effects)?;
            return Ok(());
        }
        let master_id = slaver.expect("master presence checked");

        let interfaces_ready = self.objects.get(&id).is_some_and(|object| {
            object.has_ai_update_interface()
                && object.motion.locomotor.selected_locomotor_definition.is_some()
                && object.display.visuals.has_drawable
        }) && self.objects.get(&master_id).is_some_and(|master| {
            master.has_ai_update_interface() && master.display.visuals.has_drawable
        });
        if !interfaces_ready {
            return Ok(());
        }

        // This model-condition maintenance is intentionally before the
        // throttle in C++: player-upgrade weapon sets suppress stale firing
        // conditions every frame, even on non-scan frames.
        if let Some(object) = self.objects.get_mut(&id) {
            use crate::game_logic::host_enum_table_residual as mc;
            let upgrade = model_bit(mc::weaponset_player_upgrade_model_bit());
            if object.model_condition_bits & upgrade != 0 {
                let clear = model_bit(mc::reloading_a_model_bit())
                    | model_bit(mc::between_firing_shots_a_model_bit())
                    | model_bit(mc::preattack_a_model_bit())
                    | model_bit(mc::firing_a_model_bit())
                    | model_bit(mc::using_weapon_a_model_bit());
                object.model_condition_bits &= !clear;
            }
        }

        let Some(runtime) = self.special_ops.unit_abilities.mob_member_slaved_updates.get_valid_mut(id, generation, epoch)
        else {
            return Ok(());
        };
        runtime.state.frames_to_wait += 1;
        if runtime.state.frames_to_wait < 16 {
            return Ok(());
        }
        runtime.state.frames_to_wait = 0;
        let squirrelliness_ratio = runtime.state.squirrelliness_ratio();

        let (
            member_pos,
            member_victim,
            member_moving,
            member_goal,
            member_path_distance,
            member_last_source,
        ) = {
            let Some(object) = self.objects.get(&id) else { return Ok(()) };
            (
                object.get_position(),
                object.targeting.target,
                object.host_ai_is_moving(),
                goal_position(object),
                locomotor_distance_to_goal(object),
                object.orders.last_command_source,
            )
        };
        let (
            master_pos,
            master_victim,
            master_moving,
            master_idle,
            master_attacking,
            master_goal,
            master_path_distance,
            master_last_source,
            spawn_count,
            self_tasking_count,
        ) = {
            let Some(master) = self.objects.get(&master_id) else { return Ok(()) };
            (
                master.get_position(),
                master.targeting.target,
                master.host_ai_is_moving(),
                master.ai_state() == AIState::Idle,
                master.status.attacking || master.ai_state() == AIState::Attacking,
                goal_position(master),
                locomotor_distance_to_goal(master),
                master.orders.last_command_source,
                master.life.spawn_behavior.schedule.spawn_count,
                master.life.spawn_behavior.schedule.self_tasking_spawn_count,
            )
        };

        if let Some(victim) = master_victim
            && let Some(runtime) = self
                .special_ops
                .unit_abilities
                .mob_member_slaved_updates
                .get_valid_mut(id, generation, epoch)
        {
            runtime.state.primary_victim = Some(victim);
        }
        let primary_victim = self
            .special_ops.unit_abilities.mob_member_slaved_updates
            .get_valid(id, generation, epoch)
            .and_then(|runtime| runtime.state.primary_victim)
            .filter(|victim| self.objects.get(victim).is_some());

        let catch_up_radius_squared = member_pos.distance_squared(master_pos);
        if catch_up_radius_squared > facts.must_catch_up_radius.powi(2) {
            if master_moving {
                if master_path_distance > member_path_distance {
                    self.apply_host_locomotor_set_at_cell(
                        id,
                        crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Wander,
                        false,
                    );
                } else {
                    self.apply_host_locomotor_set_at_cell(
                        id,
                        crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
                        true,
                    );
                }
                if master_goal.length() < 1.0 {
                    self.mob_member_ai_move_to(id, master_pos);
                } else if (member_goal - master_goal).length() > 5.0 * crate::game_logic::host_supply_gather::PATHFIND_CELL_SIZE_F {
                    self.mob_member_ai_move_to(id, master_goal);
                }
            } else {
                self.apply_host_locomotor_set_at_cell(
                    id,
                    crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
                    true,
                );
                self.mob_member_ai_move_to(id, master_pos);
            }

            if catch_up_radius_squared > (facts.must_catch_up_radius * 3.0).powi(2) {
                let mut kill = false;
                let mut beeline = false;
                if let Some(runtime) = self.special_ops.unit_abilities.mob_member_slaved_updates.get_valid_mut(id, generation, epoch) {
                    runtime.state.catch_up_crisis_timer += 1;
                    kill = runtime.state.catch_up_crisis_timer > facts.catch_up_crisis_bail_time;
                    beeline = !kill && runtime.state.catch_up_crisis_timer > facts.catch_up_crisis_bail_time / 3;
                }
                if kill {
                    self.kill_mob_member_like_object_kill(id, effects)?;
                    return Ok(());
                }
                if beeline {
                    self.mob_member_ai_move_to(id, master_pos);
                }
            }
            return Ok(());
        }

        if member_moving {
            if let Some(runtime) = self.special_ops.unit_abilities.mob_member_slaved_updates.get_valid_mut(id, generation, epoch) {
                runtime.state.catch_up_crisis_timer = 0;
            }
            match self.timing.logic_random.next_int(0, 10) {
                1 => self.apply_host_locomotor_set_at_cell(
                    id,
                    crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Wander,
                    false,
                ),
                2 => self.apply_host_locomotor_set_at_cell(
                    id,
                    crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
                    true,
                ),
                3 => self.apply_host_locomotor_set_at_cell(
                    id,
                    crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
                    false,
                ),
                _ => false,
            };
            return Ok(());
        }

        if let Some(runtime) = self.special_ops.unit_abilities.mob_member_slaved_updates.get_valid_mut(id, generation, epoch) {
            runtime.state.catch_up_crisis_timer = 0;
        }
        if !GameLogic::supports_spawn_behavior_child_roster(
            self.objects.get(&master_id).expect("master presence checked"),
        ) {
            return Ok(());
        }
        if master_idle {
            let _ = self.unit_command_ai_idle_owned_with_effects(id, effects)?;
            if let Some(object) = self.objects.get_mut(&id) {
                object.orders.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            }
            if let Some(runtime) = self.special_ops.unit_abilities.mob_member_slaved_updates.get_valid_mut(id, generation, epoch) {
                runtime.state.primary_victim = None;
            }
            return Ok(());
        }

        let may_self_task = spawn_count != 0
            && squirrelliness_ratio != 0.0
            && master_last_source == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
            && (self_tasking_count as f32 / spawn_count as f32) < squirrelliness_ratio;
        let mut victim = member_victim;
        if may_self_task
            && member_last_source != crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
            && let Some(new_target) = self.get_next_mood_target(id, false, false)
            && victim != Some(new_target)
        {
            victim = Some(new_target);
            self.mob_member_ai_attack_object(id, new_target, effects)?;
            if let Some(runtime) = self
                .special_ops
                .unit_abilities
                .mob_member_slaved_updates
                .get_valid_mut(id, generation, epoch)
            {
                runtime.state.mob_state = MobMemberMobState::None;
            }
            if let Some(object) = self.objects.get_mut(&id) {
                object.squad.mob_member_self_tasking = true;
            }
        }

        if victim.is_none() {
            if let Some(primary_victim) = primary_victim {
                self.mob_member_ai_attack_object(id, primary_victim, effects)?;
            } else if !master_attacking {
                // C++ leaves the commented-out auto-acquire idle call commented out.
            }
            if let Some(object) = self.objects.get_mut(&id) {
                object.squad.mob_member_self_tasking = false;
            }
        }
        Ok(())
    }

    /// Update every live receiving MobMemberSlavedUpdate in object order.
    pub(in crate::game_logic) fn update_mob_member_slaved_updates_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let actors: Vec<(ObjectId, u64)> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                (object.squad.angry_mob_member && !object.status.destroyed && object.is_alive())
                    .then_some((*id, object.display.visual_object_generation))
            })
            .collect();
        for (id, generation) in actors {
            if self.spawn_identity_matches(id, generation, self.view.visual_world_epoch) {
                self.update_one_mob_member_slaved_update(id, generation, effects)?;
            }
        }
        Ok(())
    }
}
