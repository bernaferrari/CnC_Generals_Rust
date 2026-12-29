use super::*;

impl GameLogic {
    /// C++ AIUpdateInterface::privateFaceObject residual.
    ///
    /// Enter persist-until-faced Face (ANGLE vs POSITION_EXPLICIT). Do not
    /// one-frame yaw-snap; leftover `AIFaceState` marches via doLocomotor.
    pub fn private_face_object(&mut self, unit_id: ObjectId, target_id: ObjectId) -> bool {
        let Some(target_pos) = self.objects.get(&target_id).map(|o| o.get_position()) else {
            return false;
        };
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        if !u.is_mobile_for_ai_command() {
            return false;
        }
        u.motion.blocking.is_blocked = false;
        u.motion.blocking.is_blocked_and_stuck = false;
        u.targeting.target = Some(target_id);
        u.set_face_goal_pos(None);
        u.set_face_can_turn_in_place(u.motion.locomotor.min_speed == 0.0);
        u.set_face_active(true);
        u.set_face_loco_frame(0);
        let _ = u.arm_face_locomotor_goal(target_pos);
        u.targeting.target_location = None;
        u.set_status_attacking(false);
        u.set_status_force_attack(false);
        u.set_ai_state(
            AIState::FacingObject,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// C++ AIUpdateInterface::privateFacePosition residual.
    pub fn private_face_position(&mut self, unit_id: ObjectId, pos: glam::Vec3) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        if !u.is_mobile_for_ai_command() {
            return false;
        }
        u.motion.blocking.is_blocked = false;
        u.motion.blocking.is_blocked_and_stuck = false;
        u.set_face_goal_pos(Some(pos));
        u.set_face_can_turn_in_place(u.motion.locomotor.min_speed == 0.0);
        u.set_face_active(true);
        u.set_face_loco_frame(0);
        let _ = u.arm_face_locomotor_goal(pos);
        u.targeting.target = None;
        u.targeting.target_location = None;
        u.set_status_attacking(false);
        u.set_status_force_attack(false);
        u.set_ai_state(
            AIState::FacingPosition,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// C++ AIUpdateInterface::privateIdle residual.
    pub fn private_idle(&mut self, unit_id: ObjectId) -> bool {
        let Some(u) = self.objects.get(&unit_id) else {
            return false;
        };
        if u.is_kind_of(crate::game_logic::KindOf::Projectile) {
            return false;
        }

        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            u.set_status_attacking(false);
            u.targeting.target = None;
            u.targeting.target_location = None;

            u.set_status_force_attack(false);
            u.motion.blocking.ignored_obstacle_id = None;
            if u.ai_state() != AIState::Idle {
                u.set_ai_state(
                    AIState::Idle,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        }
        {}
        true
    }

    #[cfg(test)]
    pub fn private_idle_for_test(&mut self, unit_id: ObjectId) -> bool {
        self.private_idle(unit_id)
    }

    /// C++ AIAttackAimAtTargetState::onEnter residual.

    /// C++ AIAttackState::onEnter residual — start nested AttackStateMachine at AIM.

    /// C++ Object::chooseBestWeaponForTarget / AIAttackState::chooseWeapon residual.
    ///
    /// Locks `active_weapon_slot` to the PreferMostDamage residual choice.
    /// Returns false when no legal weapon exists for the victim (or ground).
    pub fn choose_best_weapon_for_target(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        current_time: f32,
    ) -> bool {
        self.choose_best_weapon_for_target_with_source(unit_id, victim_id, current_time, None)
    }

    pub(in super::super) fn choose_best_weapon_for_target_with_source(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        current_time: f32,
        command_source: Option<u32>,
    ) -> bool {
        let Some(u) = self.objects.get(&unit_id) else {
            return false;
        };
        if !u.is_alive() {
            return false;
        }
        // C++ WeaponSet::chooseBestWeaponForTarget immediately accepts the
        // current slot while locked.  In particular, do not auto-choose
        // PRIMARY/SECONDARY over an explicitly requested TERTIARY while its
        // clip is reloading or the target is currently out of range.
        if u.armament.firing.weapon_lock_type != WeaponLockType::NotLocked {
            return u.armament.slot(u.armament.firing.weapon_lock_slot).is_some();
        }
        // Leftover chooseBest no-victim: lock already returned; else PRIMARY.
        let Some(vid) = victim_id else {
            let has =
                u.armament.weapon.is_some() || u.armament.secondary_weapon.is_some() || u.armament.tertiary_weapon.is_some();
            if has {
                if let Some(uu) = self.objects.get_mut(&unit_id) {
                    uu.leftover_choose_best_reset_primary_for_ground();
                }
            }
            return has;
        };
        let Some(v) = self.objects.get(&vid) else {
            return false;
        };
        // The admitted WeaponSet already borrows its rules and target from
        // this owner. Hand-built rows can still consult the legacy store.
        let slot = if let Some(row) = u.selected_authored_weapon_row() {
            u.select_authored_combat_weapon_slot(
                row,
                v,
                current_time,
                command_source.unwrap_or(u.orders.last_command_source),
                |rule| self.receiving_weapon_bonus_fields(u, Some(rule)),
            )
        } else {
            self.with_own_services(|| {
                u.select_legacy_combat_weapon_slot(
                    v,
                    current_time,
                    Some(&self.rules.combat_rules.solo_weapon_bonus_set),
                )
            })
        };
        let Some(slot) = slot else {
            // Leftover chooseBest: no valid weapon → reset PRIMARY, return FALSE.
            if let Some(uu) = self.objects.get_mut(&unit_id) {
                uu.set_active_weapon_slot(0);
            }
            return false;
        };
        if let Some(uu) = self.objects.get_mut(&unit_id) {
            uu.set_active_weapon_slot(slot);
        }
        true
    }

    /// C++ cannotPossiblyAttackObject state condition residual.
    ///
    /// True when the attacker cannot possibly continue attacking the victim
    /// (dead, no weapon, same team residual, stealthed undetected).

    /// C++ WeaponSet::getAbleToAttackSpecificObject residual (host-simplified).

    /// C++ AIUpdateInterface::transferAttack residual.
    ///
    /// Retargets units attacking `from_id` onto `to_id` (rebuild hole / create-object die).
    pub fn transfer_attack(&mut self, from_id: ObjectId, to_id: ObjectId) -> usize {
        let new_alive = self
            .objects
            .get(&to_id)
            .map(|o| o.is_alive() && !o.status.destroyed)
            .unwrap_or(false);
        if !new_alive {
            return 0;
        }

        let mut transferred = 0usize;
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            if id == from_id || id == to_id {
                continue;
            }
            if self.transfer_attack_on_object(id, from_id, to_id) {
                transferred += 1;
            }
        }
        transferred
    }

    /// C++ `AIUpdateInterface::transferAttack` for one object. Returns whether
    /// any victim, goal-object, or turret reference moved to the replacement.
    pub(in crate::game_logic) fn transfer_attack_on_object(
        &mut self,
        id: ObjectId,
        from_id: ObjectId,
        to_id: ObjectId,
    ) -> bool {
        // Snapshot engagement before mut borrow.
        let (had_target, had_turret) = {
            let Some(u) = self.objects.get(&id) else {
                return false;
            };
            (
                u.targeting.target == Some(from_id),
                u.turrets.turret_ai.turret_target_id == Some(from_id),
            )
        };
        // C++ transferAttack (AIUpdate.cpp:4149-4151): the state machine
        // goal object follows the transfer independently of currentVictim.
        if self
            .objects
            .get(&id)
            .is_some_and(|u| u.unit_ai_runtime.machine().goals.object == Some(from_id))
        {
            let to_pos = self.objects.get(&to_id).map(|o| o.get_position());
            if let (Some(pos), Some(u)) = (to_pos, self.objects.get_mut(&id)) {
                u.unit_ai_runtime
                    .set_machine_goal_object(Some((to_id, pos)));
            }
        }
        if !had_target && !had_turret {
            return false;
        }
        if had_target {
            // C++ transferAttack always retargets on the host immediately
            // (rebuild-hole / death handoff). Still log under decision authority
            // so GameWorld can last-write, but never leave host pointing at a corpse.
            if let Some(u) = self.objects.get_mut(&id) {
                u.targeting.target = Some(to_id);
            }
            {}
        }
        if had_turret {
            // Turret aim residual stays host (not AI decision channel).
            let initial_team = self.objects.get(&to_id).map(|victim| victim.team);
            if let Some(u) = self.objects.get_mut(&id) {
                u.turrets.turret_ai.turret_target_id = Some(to_id);
                u.turrets.turret_runtime.target_pos = None;
                u.turrets.turret_runtime.victim_team = initial_team;
                u.turrets.turret_ai.turret_force_attacking = true;
                if matches!(
                    u.turrets.turret_ai.turret_substate,
                    crate::game_logic::object::TurretSubState::Idle
                        | crate::game_logic::object::TurretSubState::Hold
                        | crate::game_logic::object::TurretSubState::Recenter
                ) {
                    u.turrets.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
                }
            }
        }
        true
    }
}
