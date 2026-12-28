//! Object-target slot selection, aiming/pre-attack gates and approach paths.
use super::*;

enum ObjectAttackStep {
    Hold,
    Approach,
    Aim(u8),
}

impl GameLogic {
    #[cfg(test)]
    pub(super) fn update_object_target_combat(
        &mut self,
        input: CombatAttackInput,
        target_id: ObjectId,
    ) -> CombatShotResult {
        self.update_object_target_combat_with_effects(input, target_id, &mut Default::default())
    }

    pub(super) fn update_object_target_combat_with_effects(
        &mut self,
        input: CombatAttackInput,
        target_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> CombatShotResult {
        let CombatAttackInput {
            attacker_id,
            attacker_team,
            current_time,
            ..
        } = input;
        // A restored GuardRetaliate attack child is recreated from the
        // machine's nemesis, not the Object's stale target projection.
        // A missing nemesis makes that child succeed without firing.
        if self.objects.get(&attacker_id).is_some_and(|attacker| {
            attacker.ai_state() == AIState::GuardRetaliating
                && attacker.guard_retaliate_victim() != Some(target_id)
        }) {
            return CombatShotResult::NoShot;
        }
        let target_status = self.objects.get(&target_id).map(|target| {
            (
                target.is_alive(),
                target.apply_sneaky_targeting_offset(target.get_position(), self.frame),
            )
        });

        let Some((target_alive, target_position)) = target_status else {
            self.stop_attack_decision_aware(attacker_id);
            return CombatShotResult::NoShot;
        };

        if !target_alive {
            if let Some(atk) = self.objects.get_mut(&attacker_id) {
                atk.notify_jet_victim_is_dead(self.frame);
            }
            self.stop_attack_decision_aware(attacker_id);
            return CombatShotResult::NoShot;
        }
        if let Err(error) =
            self.admit_jet_targeter_with_effects(target_id, attacker_id, true, effects)
        {
            return CombatShotResult::Failed(error);
        }
        if self
            .objects
            .get(&target_id)
            .is_none_or(|target| target.is_temporarily_preventing_aim_success(self.frame))
        {
            return CombatShotResult::NoShot;
        }

        let selected = self.choose_object_weapon(attacker_id, target_id, current_time);
        let slot = match selected {
            ObjectAttackStep::Hold => return CombatShotResult::NoShot,
            ObjectAttackStep::Approach => {
                if !self.fires_on_the_move(attacker_id, None) {
                    self.approach_object_target(attacker_id, target_id, target_position);
                }
                return CombatShotResult::NoShot;
            }
            ObjectAttackStep::Aim(slot) => slot,
        };
        let under_way = self.fires_on_the_move(attacker_id, Some(slot));

        // Hold the order while the sightline is obscured. Do not spend
        // ammunition, start wind-up or ask pathfinding to route around air.
        if !self.atmosphere.parcels().is_empty()
            && let (Some(source), Some(target)) =
                (self.objects.get(&attacker_id), self.objects.get(&target_id))
            && self.screened(source, target)
        {
            return CombatShotResult::NoShot;
        }
        if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            let flying = Self::airborne_attacker(attacker);
            if attacker.has_max_shots_remaining()
                && !under_way
                && attacker.ai_state() != AIState::AttackMoving
                && (!attacker.movement.path.is_empty()
                    || attacker.movement.velocity.x != 0.0
                    || attacker.movement.velocity.z != 0.0)
            {
                attacker.movement.clear_path();
                attacker.movement.target_position = None;
                attacker.scrub_velocity_2d(0.);
                attacker.set_status_moving(false);
            }
            if flying
                && attacker.has_max_shots_remaining()
                && attacker.ai_state() != AIState::AttackMoving
            {
                attacker.requested_destination = None;
            }
        }
        // DeployStyleAIUpdate::update deploys only after range selection.
        // An out-of-range attack keeps its target and approach path.
        if !self.ensure_deploy_style_ready_to_fire(attacker_id) {
            return CombatShotResult::NoShot;
        }

        // Same predicate AIAttackState uses. In-range was already
        // required to reach here, so a true result is the obstacle check.
        if self.out_of_weapon_range_object_with_solo_set(
            attacker_id,
            target_id,
            &self.solo_weapon_bonus_set,
        ) {
            if under_way {
                return CombatShotResult::NoShot;
            }
            self.reposition_for_line_of_sight(attacker_id, target_id, target_position);
            return CombatShotResult::NoShot;
        }

        // Preserve target and state notifications on each blocked attack branch.
        self.note_object_attack(attacker_id, target_id, under_way, effects);
        if !self.aim_object_weapon(attacker_id, target_position, slot, effects) {
            return CombatShotResult::NoShot;
        }
        if !self.object_pitch_allows(attacker_id, target_id, target_position, slot) {
            self.note_object_attack(attacker_id, target_id, under_way, effects);
            return CombatShotResult::NoShot;
        }
        if self.waiting_for_object_prefire(attacker_id, target_id, slot, current_time) {
            self.note_object_attack(attacker_id, target_id, under_way, effects);
            if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                attacker.set_status_attacking(true);
            }
            return CombatShotResult::NoShot;
        }

        // C++ Object::fireCurrentWeapon fires the selected WeaponTemplate;
        // every authored weapon shares the one shot delivery operation.
        if self.slot_fires_authored_weapon(attacker_id, slot) {
            return self.fire_authored_object_shot_with_effects(input, target_id, slot, effects);
        }

        let weapon_damage = self
            .objects
            .get(&attacker_id)
            .map(|attacker| {
                let base = attacker
                    .weapon_slot(slot)
                    .map_or(0.0, |weapon| weapon.damage);
                base * self
                    .receiving_weapon_bonus_fields_for_slot(attacker, slot)
                    .0
            })
            .unwrap_or(0.0);
        let origin = self
            .objects
            .get(&attacker_id)
            .map_or(Vec3::ZERO, Object::get_position);
        let visual = match self.begin_owned_weapon_effects_with_effects(
            attacker_id,
            slot,
            Some(target_id),
            Some(target_position),
            origin,
            None,
            effects,
        ) {
            Ok(visual) => visual,
            Err(error) => return CombatShotResult::Failed(error),
        };
        let shot = CombatShotResult::Fired(slot, visual);

        if let Err(error) = self.apply_combat_object_hit_with_effects(
            attacker_id,
            attacker_team,
            target_id,
            target_position,
            slot,
            weapon_damage,
            effects,
        ) {
            return CombatShotResult::Failed(error);
        }
        shot
    }

    // AIStates.cpp:5444 and WeaponSet.cpp:782–783. Commit the chosen
    // slot before reading readiness, even when approaching or reloading.
    fn choose_object_weapon(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        current_time: f32,
    ) -> ObjectAttackStep {
        let (Some(attacker), Some(target)) =
            (self.objects.get(&attacker_id), self.objects.get(&target_id))
        else {
            return ObjectAttackStep::Hold;
        };
        let is_enemy = if self.has_object_ownership_provenance(attacker, target) {
            self.object_relationship(attacker, target)
                == game_engine::common::game_common::Relationship::Enemies
        } else {
            attacker.team != target.team
        };
        if is_enemy && (target.is_effectively_stealthed() || target.is_eject_invulnerable()) {
            self.stop_attack_decision_aware(attacker_id);
            return ObjectAttackStep::Hold;
        }
        if !attacker.force_attack && !is_enemy {
            return ObjectAttackStep::Hold;
        }
        let Some(slot) = self.select_receiving_combat_weapon_slot(attacker, target, current_time)
        else {
            return ObjectAttackStep::Approach;
        };
        if slot == attacker.active_weapon_slot {
            return self.object_slot_readiness(attacker, target, slot);
        }
        if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            attacker.set_active_weapon_slot(slot);
        }
        let (Some(attacker), Some(target)) =
            (self.objects.get(&attacker_id), self.objects.get(&target_id))
        else {
            return ObjectAttackStep::Hold;
        };
        self.object_slot_readiness(attacker, target, slot)
    }

    fn object_slot_readiness(
        &self,
        attacker: &Object,
        target: &Object,
        slot: u8,
    ) -> ObjectAttackStep {
        let rof = self
            .receiving_weapon_bonus_fields_for_slot(attacker, slot)
            .2;
        let ready = attacker.weapon_ready_vs_target_with_owned_rof(slot, self.frame, rof);
        let in_range = attacker.weapon_slot(slot).is_some_and(|weapon| {
            attacker.can_target_with_slot_and_solo_set(
                target,
                weapon,
                Some(slot),
                Some(&self.solo_weapon_bonus_set),
            )
        });
        if !ready {
            ObjectAttackStep::Hold
        } else if in_range {
            ObjectAttackStep::Aim(slot)
        } else {
            ObjectAttackStep::Approach
        }
    }

    fn fires_on_the_move(&self, id: ObjectId, selected: Option<u8>) -> bool {
        self.motion_rules.enhanced()
            && self.objects.get(&id).is_some_and(|unit| {
                unit.ai_state() == AIState::Moving
                    && unit
                        .weapon_slot_has_turning_turret(selected.unwrap_or(unit.active_weapon_slot))
            })
    }

    fn note_object_attack(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        under_way: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(attacker) = self.objects.get_mut(&attacker_id) else {
            return;
        };
        attacker.note_attack_target_with_operation(
            target_id,
            &mut self.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.frame,
            &mut effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
        );
        if !under_way
            && !matches!(
                attacker.ai_state(),
                AIState::Patrolling
                    | AIState::AttackMoving
                    | AIState::Attacking
                    | AIState::GuardRetaliating
            )
        {
            attacker.set_ai_state(
                AIState::Attacking,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
    }

    // AIStates.cpp:5057. Turn in place until inside AcceptableAimDelta.
    fn aim_object_weapon(
        &mut self,
        attacker_id: ObjectId,
        target_position: Vec3,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(attacker) = self.objects.get_mut(&attacker_id) else {
            return true;
        };
        // C++ AIStates.cpp:4998-5023: when the firing slot is on a
        // turning turret, the turret owns rotation — the hull must
        // not snap-turn toward the target. Held, immobile, or
        // locomotor-less units (e.g. AmericaVehicleBattleShip with
        // `Locomotor = SET_NORMAL None` and `NAMED_SET_HELD`) also
        // cannot rotate their hull.
        let no_authored_locomotor = attacker.selected_locomotor_definition.is_none()
            && attacker.thing().template.authored_locomotor_sets.is_some();
        if attacker.weapon_slot_has_turning_turret(slot)
            || attacker.status.disabled_held
            || attacker.is_kind_of(KindOf::Immobile)
            || no_authored_locomotor
        {
            true
        } else {
            // Stationary / can-turn-in-place: complete the yaw
            // this frame (fail-closed vs loco turn-rate matrix). Moving
            // attackers use a bounded step so chase still turns gradually.
            let max_step = if attacker.status.moving && attacker.can_move() {
                0.2
            } else {
                std::f32::consts::PI
            };
            attacker.turn_toward_position_with_operation(
                target_position,
                slot,
                max_step,
                self.frame,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
            )
        }
    }

    fn object_pitch_allows(
        &self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        target_position: Vec3,
        slot: u8,
    ) -> bool {
        self.objects.get(&attacker_id).is_none_or(|attacker| {
            attacker
                .weapon_rule_for_targeting(slot, self.weapon_definitions.as_ref())
                .is_none_or(|rule| {
                    // Weapon.cpp:2757: contact weapons bypass target pitch.
                    if rule.is_contact_weapon() {
                        return true;
                    }
                    let limits = crate::game_logic::weapon_bootstrap::HostTargetPitchLimits {
                        min_pitch: rule.min_target_pitch,
                        max_pitch: rule.max_target_pitch,
                    };
                    let src_center = (*attacker.geometry_info()).center_height();
                    let (tgt_above, tgt_below) = self
                        .objects
                        .get(&target_id)
                        .map(|target| {
                            (
                                (*target.geometry_info()).max_height_above_position(),
                                (*target.geometry_info()).max_height_below_position(),
                            )
                        })
                        .unwrap_or((0.0, 0.0));
                    crate::game_logic::weapon_bootstrap::is_pitch_within_limits_geom(
                        attacker.get_position(),
                        target_position,
                        &limits,
                        src_center,
                        tgt_above,
                        tgt_below,
                    )
                })
        })
    }

    fn waiting_for_object_prefire(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        slot: u8,
        current_time: f32,
    ) -> bool {
        // C++ Weapon::getPreAttackDelay (Weapon.cpp:2820-2838) composes
        // the attacker WeaponBonus and getPreAttackDelay(bonus)
        // (Weapon.cpp:501-504) scales the wind-up by its PRE_ATTACK
        // field, truncating to whole logic frames. Computed before the
        // mutable borrow; matches attack.rs:784-808.
        let pre_delay = if let Some(attacker) = self.objects.get(&attacker_id) {
            let base = attacker
                .weapon_slot(slot)
                .map(|w| w.pre_attack_delay.max(0.0))
                .unwrap_or(0.0);
            let bonus = self
                .receiving_weapon_bonus_fields_for_slot(attacker, slot)
                .3;
            attacker
                .selected_native_weapon_rule(slot)
                .map_or(base * bonus, |rule| {
                    ((rule.pre_attack_delay.max(0) as f32 * bonus) as u32) as f32 / 30.0
                })
        } else {
            0.0
        };
        let Some(attacker) = self.objects.get_mut(&attacker_id) else {
            return false;
        };
        // Mirror Object::fire_at pre-attack gate without spawning.
        let prefire = {
            attacker
                .selected_native_weapon_rule(slot)
                .map(|rule| {
                    use crate::game_logic::weapon_bootstrap::HostPrefireType;
                    use generals_sim::weapon::WeaponPrefireType;
                    match rule.prefire_type {
                        WeaponPrefireType::PrefirePerAttack => HostPrefireType::PerAttack,
                        WeaponPrefireType::PrefirePerClip => HostPrefireType::PerClip,
                        WeaponPrefireType::PrefirePerShot => HostPrefireType::PerShot,
                    }
                })
                .unwrap_or_else(|| {
                    attacker
                        .weapon_name_for_slot(slot)
                        .map(crate::game_logic::weapon_bootstrap::host_prefire_type_for_weapon_name)
                        .unwrap_or(crate::game_logic::weapon_bootstrap::HostPrefireType::PerShot)
                })
        };
        let apply = attacker.pre_attack_delay_applies(slot, target_id, prefire, pre_delay);

        if !apply {
            attacker.pre_attack_target = Some(target_id);
            return false;
        }
        let needs_arm =
            attacker.pre_attack_target != Some(target_id) || attacker.pre_attack_ready_at <= 0.0;
        if needs_arm {
            attacker.pre_attack_target = Some(target_id);
            attacker.pre_attack_ready_at = current_time + pre_delay;
            attacker.activate_leech_range_for_slot(slot);
            attacker.blow_defector_cover();
        }

        current_time + 1e-6 < attacker.pre_attack_ready_at
    }

    fn airborne_attacker(attacker: &Object) -> bool {
        attacker.is_above_terrain()
            && (attacker.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
    }

    fn may_chase_on_ground(attacker: &Object) -> bool {
        attacker.can_move()
            && !Self::airborne_attacker(attacker)
            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(attacker)
            && matches!(
                attacker.ai_state(),
                AIState::Idle
                    | AIState::Moving
                    | AIState::Attacking
                    | AIState::AttackMoving
                    | AIState::Patrolling
                    | AIState::AttackingGround
            )
    }

    fn attack_goal_for_object(
        &self,
        attacker: &Object,
        target_id: ObjectId,
        target_position: Vec3,
        fallback_range: f32,
    ) -> Vec3 {
        let slot = attacker.selected_weapon_slot();
        let range = slot
            .and_then(|slot| {
                attacker.weapon_slot(slot).map(|weapon| {
                    attacker.attack_range_for_slot_with_solo_set(
                        slot,
                        weapon.range,
                        &self.solo_weapon_bonus_set,
                    )
                })
            })
            .unwrap_or(fallback_range);
        let name = slot.and_then(|slot| attacker.weapon_name_for_slot(slot));
        self.approach_pos_for_attack(attacker.id, target_position, range, name, Some(target_id))
    }

    fn request_air_attack_goal(attacker: &mut Object, goal: Vec3) {
        attacker.requested_destination = Some(goal);
        let stale = attacker.movement.path.last().is_some_and(|point| {
            let dx = point.x - goal.x;
            let dz = point.z - goal.z;
            dx * dx + dz * dz > 0.25
        });
        if stale {
            attacker.movement.clear_path();
            attacker.movement.target_position = None;
        }
    }

    fn reposition_for_line_of_sight(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        target_position: Vec3,
    ) {
        let Some(attacker) = self.objects.get(&attacker_id) else {
            return;
        };
        let ground = Self::may_chase_on_ground(attacker);
        if !(ground || (attacker.can_move() && Self::airborne_attacker(attacker))) {
            return;
        }
        let goal = self.attack_goal_for_object(attacker, target_id, target_position, 50.);
        if ground {
            let _ = self.assign_unit_attack_path(attacker_id, Some(target_id), goal);
        } else if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            Self::request_air_attack_goal(attacker, goal);
            attacker.set_status_moving(true);
        }
    }

    fn approach_object_target(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        target_position: Vec3,
    ) {
        let Some(attacker) = self.objects.get(&attacker_id) else {
            return;
        };
        let air = Self::airborne_attacker(attacker);
        // Do not replace paths owned by repair, capture or transport commands.
        if !air && !Self::may_chase_on_ground(attacker) {
            return;
        }
        let (min_r, max_r) = attacker
            .selected_weapon_slot()
            .and_then(|slot| {
                attacker.weapon_slot(slot).map(|weapon| {
                    (
                        generals_sim::weapon::minimum_attack_range(weapon.min_range),
                        attacker.attack_range_for_slot_with_solo_set(
                            slot,
                            weapon.range,
                            &self.solo_weapon_bonus_set,
                        ),
                    )
                })
            })
            .unwrap_or((0., 0.));
        let src = attacker.get_position();
        let target_radius = self
            .objects
            .get(&target_id)
            .map_or(0., |target| target.geometry_info().bounding_circle_radius());
        let distance = generals_sim::weapon::boundary_distance_2d(
            (src.x, src.z),
            attacker.geometry_info().bounding_circle_radius(),
            (target_position.x, target_position.z),
            target_radius,
        );
        if generals_sim::weapon::minimum_range_backup_required(distance, min_r) {
            let _ = self.try_min_range_backup_between(
                attacker_id,
                target_position,
                min_r,
                max_r,
                Some(target_id),
            );
        } else if air {
            let goal = self.attack_goal_for_object(attacker, target_id, target_position, 0.);
            if let Some(attacker) = self.objects.get_mut(&attacker_id)
                && attacker.can_move()
            {
                Self::request_air_attack_goal(attacker, goal);
                let moving = !attacker.movement.path.is_empty()
                    || attacker.movement.target_position.is_some();
                attacker.set_status_moving(moving);
            }
        } else if distance > max_r {
            // Keep a live path for 15 logic frames. An exhausted path can
            // be replaced immediately. A failed attack path leaves us halted.
            let active = attacker.movement.path_cursor.current().is_some()
                || attacker.movement.target_position.is_some();
            if !active || self.frame % 15 == 0 {
                let goal = self.attack_goal_for_object(attacker, target_id, target_position, 50.);
                let _ = self.assign_unit_attack_path(attacker_id, Some(target_id), goal);
            }
        }
    }
}
