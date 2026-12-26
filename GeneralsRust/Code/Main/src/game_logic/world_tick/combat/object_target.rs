//! Object-target slot selection, aiming/pre-attack gates and approach paths.
use super::*;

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
        let mut shot = CombatShotResult::NoShot;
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

        // Choose a legal explicit/automatic combat slot, then fire.
        // Stealthed + undetected: drop the engagement (C++ AIStates residual).
        let (
            selected_slot,
            enemy_or_forced,
            target_stealthed_hidden,
            active_weapon_slot,
            precomputed_ready_in_range,
        ) = {
            if let (Some(attacker), Some(target)) =
                (self.objects.get(&attacker_id), self.objects.get(&target_id))
            {
                let is_enemy = if self.has_object_ownership_provenance(attacker, target) {
                    self.object_relationship(attacker, target)
                        == game_engine::common::game_common::Relationship::Enemies
                } else {
                    attacker.team != target.team
                };
                let stealthed_hidden = target.is_effectively_stealthed() && is_enemy;
                // InvulnerableTime residual: enemies treat as ALLIES (skip auto fire).
                let invuln_hidden = target.is_eject_invulnerable() && is_enemy;
                let enemy_or_forced = attacker.force_attack || is_enemy;
                let active_slot = attacker.active_weapon_slot;
                let slot = if enemy_or_forced && !stealthed_hidden && !invuln_hidden {
                    self.select_receiving_combat_weapon_slot(attacker, target, current_time)
                } else {
                    None
                };
                let ready_in_range = slot
                    .filter(|&slot| slot == active_slot)
                    .map(|slot| {
                        let rof = self.receiving_weapon_bonus_fields_for_slot(attacker, slot).2;
                        let ready = attacker.weapon_ready_vs_target_with_owned_rof(
                            slot, self.frame, rof,
                        );
                        let in_range = attacker.weapon_slot(slot).is_some_and(|w| {
                            attacker.can_target_with_slot_and_solo_set(
                                target,
                                w,
                                Some(slot),
                                Some(&self.solo_weapon_bonus_set),
                            )
                        });
                        (ready, in_range)
                    });
                (
                    slot,
                    enemy_or_forced,
                    stealthed_hidden || invuln_hidden,
                    active_slot,
                    ready_in_range,
                )
            } else {
                (None, false, false, 0, None)
            }
        };

        if target_stealthed_hidden {
            self.stop_attack_decision_aware(attacker_id);
            return CombatShotResult::NoShot;
        }

        // C++ chooseBestWeaponForTarget commits m_curWeapon before
        // the attack state asks current-weapon range or line of sight.
        // Keep the same owned slot for all remaining checks, including
        // an unready backup weapon chosen for approaching the victim.
        let selected_slot = if let Some(slot) = selected_slot {
            let (ready, in_range) = if let Some(pair) = precomputed_ready_in_range {
                pair
            } else {
                if slot != active_weapon_slot {
                    if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                        attacker.set_active_weapon_slot(slot);
                    }
                }
                // C++ WeaponSet.cpp:782-783 chooseBest lock returns TRUE;
                // FireCurrentWeapon then waits if that slot is not READY or
                // not in range. Do not PreferMostDamage-fall-through to PRIMARY.
                if let (Some(attacker), Some(target)) =
                    (self.objects.get(&attacker_id), self.objects.get(&target_id))
                {
                    let rof = self.receiving_weapon_bonus_fields_for_slot(attacker, slot).2;
                    let ready = attacker.weapon_ready_vs_target_with_owned_rof(
                        slot, self.frame, rof,
                    );
                    let in_range = attacker.weapon_slot(slot).is_some_and(|w| {
                        attacker.can_target_with_slot_and_solo_set(
                            target,
                            w,
                            Some(slot),
                            Some(&self.solo_weapon_bonus_set),
                        )
                    });
                    (ready, in_range)
                } else {
                    (false, false)
                }
            };
            if !ready {
                return CombatShotResult::NoShot;
            }
            in_range.then_some(slot)
        } else {
            None
        };

        // A hull under orders drives on while its turret fires at what it passes.
        let under_way = self.motion_rules.enhanced() && self.objects.get(&attacker_id).is_some_and(|o| {
            o.ai_state() == AIState::Moving && o.weapon_slot_has_turning_turret(selected_slot.unwrap_or(o.active_weapon_slot))
        });
        if under_way && selected_slot.is_none() { return shot; }
        if let Some(slot) = selected_slot {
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
                let flying = attacker.is_above_terrain()
                    && (attacker.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR)
                        != 0;
                if attacker.has_max_shots_remaining() && !under_way
                    && attacker.ai_state() != AIState::AttackMoving
                    && (!attacker.movement.path.is_empty()
                        || attacker.movement.velocity.x != 0.0
                        || attacker.movement.velocity.z != 0.0)
                {
                    attacker.movement.clear_path();
                    attacker.movement.target_position = None;
                    attacker.movement.velocity.x = 0.0;
                    attacker.movement.velocity.z = 0.0;
                    attacker.set_status_moving(false);
                }
                if flying
                    && attacker.has_max_shots_remaining()
                    && attacker.ai_state() != AIState::AttackMoving
                {
                    attacker.requested_destination = None;
                }
            }
            // C++ DeployStyleAIUpdate::update only enters DEPLOY once
            // its current victim is within the current weapon's attack
            // range.  Do this after slot/range selection, rather than
            // before it, so an out-of-range attack can keep its target
            // and approach path instead of packing in place.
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
                if under_way { return CombatShotResult::NoShot; }
                // Ready but LOS blocked → findAttackPath residual (firing cell).
                let combat_chase_ok = self
                    .objects
                    .get(&attacker_id)
                    .map(|attacker| {
                        attacker.can_move()
                            && !(attacker.is_above_terrain()
                                && (attacker.locomotor_surfaces
                                    & crate::game_logic::object::LOCO_SURFACE_AIR)
                                    != 0)
                            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
                                attacker,
                            )
                            && matches!(
                                attacker.ai_state(),
                                AIState::Idle
                                    | AIState::Moving
                                    | AIState::Attacking
                                    | AIState::AttackMoving
                                    | AIState::Patrolling
                                    | AIState::AttackingGround
                            )
                    })
                    .unwrap_or(false);
                if combat_chase_ok {
                    let wname = self.objects.get(&attacker_id).and_then(|a| {
                        a.selected_weapon_slot().and_then(|slot| {
                            a.weapon_name_for_slot(slot).map(|name| name.to_owned())
                        })
                    });
                    let wrange = self
                        .objects
                        .get(&attacker_id)
                        .and_then(|a| {
                            a.selected_weapon_slot().and_then(|slot| {
                                a.weapon_slot(slot).map(|w| {
                                    a.attack_range_for_slot_with_solo_set(slot, w.range, &self.solo_weapon_bonus_set)
                                })
                            })
                        })
                        .unwrap_or(50.0);
                    let approach = self.approach_pos_for_attack(
                        attacker_id,
                        target_position,
                        wrange,
                        wname.as_deref(),
                        Some(target_id),
                    );
                    let _ = self.assign_unit_attack_path(attacker_id, Some(target_id), approach);
                } else if self.objects.get(&attacker_id).is_some_and(|attacker| {
                    attacker.can_move()
                        && attacker.is_above_terrain()
                        && (attacker.locomotor_surfaces
                            & crate::game_logic::object::LOCO_SURFACE_AIR)
                            != 0
                }) {
                    let wname = self.objects.get(&attacker_id).and_then(|a| {
                        a.selected_weapon_slot().and_then(|slot| {
                            a.weapon_name_for_slot(slot).map(|name| name.to_owned())
                        })
                    });
                    let wrange = self
                        .objects
                        .get(&attacker_id)
                        .and_then(|a| {
                            a.selected_weapon_slot().and_then(|slot| {
                                a.weapon_slot(slot).map(|w| {
                                    a.attack_range_for_slot_with_solo_set(slot, w.range, &self.solo_weapon_bonus_set)
                                })
                            })
                        })
                        .unwrap_or(50.0);
                    let goal = self.approach_pos_for_attack(
                        attacker_id,
                        target_position,
                        wrange,
                        wname.as_deref(),
                        Some(target_id),
                    );
                    if let Some(attacker) = self.objects.get_mut(&attacker_id) {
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
                        attacker.set_status_moving(true);
                    }
                }
                return CombatShotResult::NoShot;
            }

            // C++ AIStates AcceptableAimDelta: do not fire until facing
            // is within aim delta; turn in place toward the target instead.
            {
                let aim_ok = if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                    attacker.note_attack_target_with_operation(
                        target_id,
                        &mut self.attack_events,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                        self.frame,
                        &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                    );
                    if !under_way && !matches!(
                        attacker.ai_state(),
                        AIState::Patrolling | AIState::AttackMoving | AIState::Attacking | AIState::GuardRetaliating
                    ) {
                        attacker.set_ai_state(
                            AIState::Attacking,
                            self.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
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
                            &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                        )
                    }
                } else {
                    true
                };
                if !aim_ok {
                    return CombatShotResult::NoShot;
                }
            }

            // C++ Weapon MinTargetPitch/MaxTargetPitch: reject shots
            // whose elevation angle is outside the weapon loft window.
            {
                let pitch_ok = self.objects.get(&attacker_id).is_none_or(|attacker| {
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
                });
                if !pitch_ok {
                    // Out of pitch: keep engagement but do not fire this frame
                    // (C++ AI continues aiming / repositioning).
                    let mut entered_attack = false;
                    if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                        attacker.note_attack_target_with_operation(
                            target_id,
                            &mut self.attack_events,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                            self.frame,
                            &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                        );
                        if !under_way && !matches!(
                            attacker.ai_state(),
                            AIState::Patrolling | AIState::AttackMoving | AIState::Attacking | AIState::GuardRetaliating
                        ) {
                            attacker.set_ai_state(
                                AIState::Attacking,
                                self.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                            entered_attack = true;
                        }
                    }
                    {}
                    return CombatShotResult::NoShot;
                }
            }

            // C++ PreAttackType: wind-up before first discharge of
            // shot / attack / clip. Shared Object helpers match fire_at.
            {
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
                    let bonus = self.receiving_weapon_bonus_fields_for_slot(attacker, slot).3;
                    attacker
                        .selected_native_weapon_rule(slot)
                        .map_or(base * bonus, |rule| {
                            ((rule.pre_attack_delay.max(0) as f32 * bonus) as u32) as f32 / 30.0
                        })
                } else {
                    0.0
                };
                let pre_blocked = if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                    // Mirror Object::fire_at pre-attack gate without spawning.
                    let prefire = {
                        attacker.selected_native_weapon_rule(slot).map(|rule| {
                            use generals_sim::weapon::WeaponPrefireType;
                            use crate::game_logic::weapon_bootstrap::HostPrefireType;
                            match rule.prefire_type {
                                WeaponPrefireType::PrefirePerAttack => HostPrefireType::PerAttack,
                                WeaponPrefireType::PrefirePerClip => HostPrefireType::PerClip,
                                WeaponPrefireType::PrefirePerShot => HostPrefireType::PerShot,
                            }
                        }).unwrap_or_else(|| attacker.weapon_name_for_slot(slot)
                            .map(crate::game_logic::weapon_bootstrap::host_prefire_type_for_weapon_name)
                            .unwrap_or(crate::game_logic::weapon_bootstrap::HostPrefireType::PerShot))
                    };
                    let apply =
                        attacker.pre_attack_delay_applies(slot, target_id, prefire, pre_delay);
                    if apply {
                        let needs_arm = attacker.pre_attack_target != Some(target_id)
                            || attacker.pre_attack_ready_at <= 0.0;
                        if needs_arm {
                            attacker.pre_attack_target = Some(target_id);
                            attacker.pre_attack_ready_at = current_time + pre_delay;
                            attacker.activate_leech_range_for_slot(slot);
                            attacker.blow_defector_cover();
                        }
                        if current_time + 1e-6 < attacker.pre_attack_ready_at {
                            attacker.note_attack_target_with_operation(
                                target_id,
                                &mut self.attack_events,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                                self.frame,
                                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                            );
                            let entered_attack = !under_way && !matches!(
                                attacker.ai_state(),
                                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking | AIState::GuardRetaliating
                            );
                            if entered_attack {
                                attacker.set_ai_state(
                                    AIState::Attacking,
                                    self.frame,
                                    &mut crate::game_logic::ObjectAudio::queue(
                                        &mut self.queued_audio_events,
                                    ),
                                );
                            }
                            attacker.set_status_attacking(true);
                            {}
                            true
                        } else {
                            false
                        }
                    } else {
                        attacker.pre_attack_target = Some(target_id);
                        false
                    }
                } else {
                    false
                };
                if pre_blocked {
                    return CombatShotResult::NoShot;
                }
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
                    let base = attacker.weapon_slot(slot).map_or(0.0, |weapon| weapon.damage);
                    base * self.receiving_weapon_bonus_fields_for_slot(attacker, slot).0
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
            shot = CombatShotResult::Fired(slot, visual);

            if let Err(error) = self.apply_combat_object_hit_with_effects(
                attacker_id,
                attacker_team,
                target_id,
                target_position,
                slot,
                enemy_or_forced,
                weapon_damage,
                effects,
            ) {
                return CombatShotResult::Failed(error);
            }
        } else if enemy_or_forced {
            // Ready weapons but out of range / cannot hit.
            // MinimumAttackRange residual: if too close, back away instead
            // of chasing into the dead zone (artillery / rocket safety).
            let (min_r, max_r, can_chase, air, boundary_dist, has_active_path, ground_move) = {
                let tgt_r = self
                    .objects
                    .get(&target_id)
                    .map(|o| (*o.geometry_info()).bounding_circle_radius())
                    .unwrap_or(0.0);
                self.objects
                    .get(&attacker_id)
                    .map(|attacker| {
                        let slot = attacker.selected_weapon_slot();
                        let (min_r, max_r) = slot
                            .and_then(|s| {
                                attacker.weapon_slot(s).map(|w| {
                                    (
                                        generals_sim::weapon::minimum_attack_range(w.min_range),
                                        attacker.attack_range_for_slot_with_solo_set(
                                            s,
                                            w.range,
                                            &self.solo_weapon_bonus_set,
                                        ),
                                    )
                                })
                            })
                            .unwrap_or((0.0, 0.0));
                        let air = attacker.is_above_terrain()
                            && (attacker.locomotor_surfaces
                                & crate::game_logic::object::LOCO_SURFACE_AIR)
                                != 0;
                        let ground_move = !air
                            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
                                attacker,
                            );
                        let can = attacker.can_move()
                            && ground_move
                            && matches!(
                                attacker.ai_state(),
                                AIState::Idle
                                    | AIState::Moving
                                    | AIState::Attacking
                                    | AIState::AttackMoving
                                    | AIState::Patrolling
                                    | AIState::AttackingGround
                            );
                        let src = attacker.get_position();
                        let src_r = (*attacker.geometry_info()).bounding_circle_radius();
                        let dist = generals_sim::weapon::boundary_distance_2d(
                            (src.x, src.z),
                            src_r,
                            (target_position.x, target_position.z),
                            tgt_r,
                        );
                        let has_active_path = attacker.movement.path_cursor.current().is_some()
                            || attacker.movement.target_position.is_some();
                        (min_r, max_r, can, air, dist, has_active_path, ground_move)
                    })
                    .unwrap_or((0.0, 0.0, false, false, 0.0, false, false))
            };
            let too_close = generals_sim::weapon::minimum_range_backup_required(boundary_dist, min_r);
            if air {
                if too_close {
                    let _ = self.try_min_range_backup_between(
                        attacker_id,
                        target_position,
                        min_r,
                        max_r,
                        Some(target_id),
                    );
                    return CombatShotResult::NoShot;
                } else {
                    let wname = self.objects.get(&attacker_id).and_then(|a| {
                        a.selected_weapon_slot().and_then(|slot| {
                            a.weapon_name_for_slot(slot).map(|name| name.to_owned())
                        })
                    });
                    let goal = self.approach_pos_for_attack(
                        attacker_id,
                        target_position,
                        max_r,
                        wname.as_deref(),
                        Some(target_id),
                    );
                    if let Some(attacker) = self.objects.get_mut(&attacker_id) {
                        if attacker.can_move() {
                            attacker.requested_destination = Some(goal);
                            // C++ keeps the one-node path when squared distance < 0.25.
                            let stale = attacker.movement.path.last().is_some_and(|point| {
                                let dx = point.x - goal.x;
                                let dz = point.z - goal.z;
                                dx * dx + dz * dz > 0.25
                            });
                            if stale {
                                attacker.movement.clear_path();
                                attacker.movement.target_position = None;
                            }
                            if !attacker.movement.path.is_empty()
                                || attacker.movement.target_position.is_some()
                            {
                                attacker.set_status_moving(true);
                            } else {
                                attacker.set_status_moving(false);
                            }
                        }
                    }
                }
            } else if too_close && can_chase {
                let _ = self.try_min_range_backup_between(
                    attacker_id,
                    target_position,
                    min_r,
                    max_r,
                    Some(target_id),
                );
                return CombatShotResult::NoShot;
            }
            // Pathfind toward target (not straight-line through buildings).
            // Do not clobber interaction orders that also set `target`
            // (CaptureBuilding, SpecialAbility, Repair, Enter, etc.).
            let combat_chase_ok = can_chase && boundary_dist > max_r;
            if combat_chase_ok {
                // findAttackPath residual: path to in-range LOS cell, not target cell.
                // Contact weapons path to the target; others stand off at range*0.9.
                //
                // Repath throttle: A* every OOR frame thrash-hangs Lone Eagle
                // (hundreds of attackers × large static grid). Keep following an
                // existing path; repath periodically or when path is exhausted.
                // ~0.5s at 30 Hz when already marching; always plan when idle/stuck.
                let repath_due = !has_active_path || (self.frame % 15 == 0);
                if repath_due && ground_move {
                    let (wrange, wname) = self
                        .objects
                        .get(&attacker_id)
                        .map(|a| {
                            let slot = a.selected_weapon_slot();
                            let r = slot
                                .and_then(|s| {
                                    a.weapon_slot(s).map(|w| {
                                        a.attack_range_for_slot_with_solo_set(s, w.range, &self.solo_weapon_bonus_set)
                                    })
                                })
                                .unwrap_or(50.0);
                            let n = slot.and_then(|s| a.weapon_name_for_slot(s).map(str::to_owned));
                            (r, n)
                        })
                        .unwrap_or((50.0, None));
                    let approach = self.approach_pos_for_attack(
                        attacker_id,
                        target_position,
                        wrange,
                        wname.as_deref(),
                        Some(target_id),
                    );
                    let _ = self.assign_unit_attack_path(attacker_id, Some(target_id), approach);
                    // C++ findAttackPath NULL: leave the unit halted
                    // (AIStates.cpp:1771-1778). Do not install a
                    // straight-line through walls.
                }
            }
        }
        shot
    }
}
