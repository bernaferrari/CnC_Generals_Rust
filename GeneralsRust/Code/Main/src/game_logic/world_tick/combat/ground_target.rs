//! Attacks on a spot of ground: reach it, aim at it, fire at it.
use super::*;

impl GameLogic {
    /// The ground half of the attack routine, with the same steps as
    /// `engage_target`: close in, stop, aim, fire.
    pub(super) fn engage_ground(
        &mut self,
        id: ObjectId,
        spot: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // A lock keeps its weapon; otherwise ground fire uses the primary.
        let Some(slot) = self.objects.get(&id).and_then(|unit| {
            let chosen = unit.choose_best_ground_slot();
            [chosen, 0].into_iter().find(|&slot| unit.armament.slot(slot).is_some())
        }) else {
            return Ok(());
        };
        if !self.ground_in_reach(id, spot, slot) {
            self.cancel_ground_wind_up(id);
            self.close_in_on_ground(id, spot, slot);
            return Ok(());
        }
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        if !unit.movement.path.is_empty() || unit.movement.velocity.x != 0.0 || unit.movement.velocity.z != 0.0 {
            unit.movement.clear_path();
            unit.movement.target_position = None;
            unit.scrub_velocity_2d(0.);
            unit.set_status_moving(false);
        }
        if unit.airborne_flier() && unit.ai_state() != AIState::AttackMoving {
            unit.motion.navigation.requested_destination = None;
        }
        // A unit that has to unpack does so once it is in range, not on the way.
        if !self.ensure_deploy_style_ready_to_fire(id) {
            return Ok(());
        }
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        unit.set_ai_state(
            AIState::AttackingGround,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.set_status_attacking(true);
        if unit.weapon_slot_has_turning_turret(slot) && unit.turrets.turret_ai.turret_enabled {
            // The turret lays the gun and fires it, as it does at a unit.
            self.set_turret_target_position(id, Some(spot));
            return Ok(());
        }
        let aimed = !unit.hull_can_turn()
            || unit.turn_toward_position_with_operation(
                spot,
                slot,
                crate::game_logic::world_tick::attack::HULL_TURN_PER_TICK,
                self.timing.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        if aimed {
            self.fire_at_ground(id, spot, slot, effects)?;
        } else {
            self.cancel_ground_wind_up(id);
        }
        Ok(())
    }

    /// In range of the spot, able to hit ground, and nothing in the way.
    fn ground_in_reach(&self, id: ObjectId, spot: Vec3, slot: u8) -> bool {
        let Some(unit) = self.objects.get(&id) else {
            return false;
        };
        let in_range = unit.armament.slot(slot).is_some_and(|weapon| {
            unit.has_max_shots_remaining()
                && unit.weapon_allows_target_anti_mask_with_catalog(
                    self.rules.combat_rules.weapon_definitions.as_ref(),
                    weapon,
                    Some(slot),
                    generals_sim::weapon::WeaponAntiMask::GROUND,
                )
                && unit.is_within_attack_range_pos_for_slot_with_solo_set(slot, spot, &self.rules.combat_rules.solo_weapon_bonus_set)
        });
        if !in_range {
            return false;
        }
        let on_ground = unit.is_kind_of(KindOf::Immobile)
            || unit.is_kind_of(KindOf::SpawnsAreTheWeapons)
            || unit.transit.contained_by.and_then(|id| self.objects.get(&id)).is_some_and(|container| {
                container.is_kind_of(KindOf::Structure) || !container.status.airborne_target
            })
            || crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit);
        !(on_ground && self.attack_view_blocked(id, None, spot))
    }

    fn cancel_ground_wind_up(&mut self, id: ObjectId) {
        let Some(rates) = self
            .objects
            .get(&id)
            .filter(|unit| unit.armament.firing.pre_attack_target.is_none() && unit.armament.firing.pre_attack_ready_at > 0.0)
            .map(|unit| self.receiving_weapon_rates_of_fire(unit))
        else {
            return;
        };
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.armament.firing.pre_attack_ready_at = 0.0;
            unit.clear_leech_range_mode_for_all_weapons();
            unit.refresh_weapon_fire_status_at_frame(self.timing.frame, &rates);
        }
    }

    fn close_in_on_ground(&mut self, id: ObjectId, spot: Vec3, slot: u8) {
        let Some(unit) = self.objects.get(&id) else {
            return;
        };
        if !unit.can_move() || !unit.has_max_shots_remaining() {
            return;
        }
        if unit.airborne_flier() {
            let mut goal = self.ground_attack_post(id, spot, slot);
            let Some(unit) = self.objects.get_mut(&id) else {
                return;
            };
            goal.y = unit.get_position().y;
            unit.motion.navigation.requested_destination = Some(goal);
            let stale = unit.movement.path.last().is_some_and(|point| {
                (*point - goal).with_y(0.).length_squared() > 0.25
            });
            if stale {
                unit.movement.clear_path();
                unit.movement.target_position = None;
            }
            unit.set_status_moving(true);
        } else {
            let free = unit.can_attack()
                && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
                && unit.movement.path.is_empty()
                && !unit.motion.navigation.waiting_for_path;
            let goal = self.ground_attack_post(id, spot, slot);
            if !free || !self.assign_unit_path(id, goal, &[]) {
                return;
            }
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.motion.blocking.ignored_obstacle_id = None;
            }
            self.set_turret_target_position(id, Some(spot));
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.set_ai_state(
                AIState::AttackingGround,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
    }

    /// Wind up if the weapon has to, then fire. Hull and turret guns both end
    /// here. Returns whether a shot left the barrel.
    pub(in super::super) fn fire_at_ground(
        &mut self,
        id: ObjectId,
        spot: Vec3,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let now = self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
        let Some(unit) = self.objects.get(&id) else {
            return Ok(false);
        };
        let (_, _, rate, wind_up, _) = self.receiving_weapon_bonus_fields_for_slot(unit, slot);
        if !unit.can_fire_slot_at_frame_with_owned_rof(slot, self.timing.frame, rate) {
            return Ok(false);
        }
        if let Some(unit) = self.objects.get_mut(&id)
            && let Some(rule) = unit.selected_native_weapon_rule(slot)
        {
            let full_clip = unit.armament.slot(slot).is_some_and(|weapon| {
                weapon.clip_size == 0 || weapon.ammo.unwrap_or(weapon.clip_size) >= weapon.clip_size
            });
            let applies = full_clip || rule.prefire_type != generals_sim::weapon::WeaponPrefireType::PrefirePerClip;
            let delay = ((rule.pre_attack_delay.max(0) as f32 * wind_up) as u32) as f32 / 30.0;
            if applies && delay > 0.0 {
                if unit.armament.firing.pre_attack_target.is_some() || unit.armament.firing.pre_attack_ready_at <= 0.0 {
                    unit.armament.firing.pre_attack_target = None;
                    unit.armament.firing.pre_attack_ready_at = now + delay;
                    unit.armament.firing.weapon_fire_status = crate::game_logic::object::WeaponFireStatus::PreAttack;
                    unit.sync_weapon_model_conditions_from_status();
                    unit.activate_leech_range_for_slot(slot);
                    unit.blow_defector_cover();
                }
                if now + 1e-6 < unit.armament.firing.pre_attack_ready_at {
                    return Ok(false);
                }
            }
        }
        self.fire_authored_ground_shot_with_effects(id, spot, slot, now, effects)
    }

    /// Where to stand to hit a spot on the ground: back off if it is inside
    /// the weapon's minimum range, else close in.
    fn ground_attack_post(&self, attacker_id: ObjectId, target: Vec3, slot: u8) -> Vec3 {
        use crate::game_logic::weapon_bootstrap::{main_weapon_approach_point, world_pos_from_weapon_approach};
        use generals_sim::weapon::{
            WeaponApproachTarget, minimum_attack_range, minimum_range_backup_position, minimum_range_backup_required,
        };
        let attacker = &self.objects[&attacker_id];
        let (min_range, max_range) = attacker.armament.slot(slot).map_or((0., 0.), |w| (
            minimum_attack_range(w.min_range),
            attacker.attack_range_for_slot_with_solo_set(slot, w.range, &self.rules.combat_rules.solo_weapon_bonus_set),
        ));
        if minimum_range_backup_required(attacker.distance_to_pos(target), min_range) {
            return world_pos_from_weapon_approach(minimum_range_backup_position(
                main_weapon_approach_point(attacker.get_position()),
                attacker.geometry_info().bounding_circle_radius(),
                attacker.get_orientation(),
                attacker.is_above_terrain(),
                WeaponApproachTarget::Position(main_weapon_approach_point(target)),
                max_range,
                min_range,
                0.,
            ));
        }
        let weapon = attacker.armament.selected_slot().and_then(|s| attacker.weapon_name_for_slot(s));
        self.approach_pos_for_attack(attacker_id, target, max_range, weapon, None)
    }
}
