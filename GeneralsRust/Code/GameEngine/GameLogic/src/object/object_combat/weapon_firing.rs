//! Weapon firing, linked turrets, pre-fire, and firing-tracker methods for [`Object`].

use super::*;

impl Object {
    pub fn fire_current_weapon_at_position(
        &mut self,
        pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 264: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let source_bonus_flags = self.weapon_bonus_condition;
        let container_bonus_flags = self.get_container_id().and_then(|container_id| {
            crate::object::registry::OBJECT_REGISTRY
                .with_object(container_id, |container| {
                    if let Some(contain_module) = &container.contain {
                        if let Ok(contain) = contain_module.try_lock() {
                            if contain.passes_weapon_bonus_to_passengers() {
                                return Some(container.weapon_bonus_condition);
                            }
                        }
                    }
                    None
                })
                .flatten()
        });

        let mut weapon_set = std::mem::take(&mut self.weapon_set);
        let weapon_result = (|| {
            let (name, reloaded) = {
                let weapon = weapon_set
                    .get_current_weapon_mut()
                    .ok_or(ObjectError::NoWeapon)?;

                if weapon.observe_status() != WeaponStatus::ReadyToFire {
                    return Err(ObjectError::WeaponNotReady);
                }

                weapon.set_caller_held_source(
                    self,
                    crate::weapon::helpers::map_common_bonus_flags(
                        source_bonus_flags | container_bonus_flags.unwrap_or_default(),
                    ),
                );
                weapon.set_caller_veterancy(self.get_veterancy_level());
                weapon.set_caller_team(self.get_team());
                if let Some(player) = self.get_controlling_player() {
                    weapon.set_caller_player(Some(std::sync::Arc::clone(&player)));
                    if let Ok(guard) = player.try_read() {
                        weapon.set_caller_player_mask(guard.get_player_mask());
                    }
                }
                if let Some(drawable) = self.get_drawable() {
                    if let Ok(draw) = drawable.try_read() {
                        weapon.set_caller_barrel_count(
                            draw.get_barrel_count(weapon.get_weapon_slot()),
                        );
                    }
                }
                let reloaded = weapon
                    .fire_weapon_at_position_with_bonus_and_reload_flag_with_source(
                        self.id,
                        pos,
                        source_bonus_flags,
                        container_bonus_flags,
                        Some(self),
                    );
                weapon.clear_caller_held_source();
                let reloaded =
                    reloaded.map_err(|e| ObjectError::WeaponFireFailed(e.to_string()))?;

                // Note: C++ Object.cpp does NOT set OBJECT_STATUS_IS_FIRING_WEAPON here;
                // that is done in AIUpdate, not in fireCurrentWeapon.
                self.notify_firing_tracker_shot_fired(weapon, INVALID_ID);
                (weapon.get_name().to_string(), reloaded)
            };

            if reloaded {
                weapon_set.release_weapon_lock(WeaponLockType::LockedTemporarily);
            }

            Ok(name)
        })();
        weapon_set.apply_pending_shared_fire();
        self.weapon_set = weapon_set;
        self.record_pending_mine_cleared();
        let weapon_name = weapon_result?;

        self.friend_set_undetected_defector(false);
        self.fire_weapon_fired_event(&weapon_name, None);
        Ok(())
    }

    /// C++ linked turrets call `Weapon::fireWeapon` directly. That is not
    /// `fireCurrentWeapon`: no defector clear, no fired-event, and the tracker
    /// runs even when the shot is refused after leech/assist.
    pub fn fire_linked_turret_slot_at_position(&mut self, slot: WeaponSlotType, pos: &Coord3D) {
        if dual_world_registry_unavailable() {
            return;
        }

        let mut weapon_set = std::mem::take(&mut self.weapon_set);
        let reloaded = if let Some(weapon) = weapon_set.get_weapon_in_slot_mut(slot) {
            let mut flags =
                crate::weapon::helpers::map_common_bonus_flags(self.get_weapon_bonus_condition());
            let container = crate::weapon::weapon_bonus::container_passenger_bonus_flags(
                self.get_contained_by(),
            );
            flags.union(crate::weapon::helpers::map_common_bonus_flags(container));
            weapon.set_caller_held_source(self, flags);
            weapon.set_caller_veterancy(self.get_veterancy_level());
            weapon.set_caller_team(self.get_team());
            if let Some(player) = self.get_controlling_player() {
                weapon.set_caller_player(Some(std::sync::Arc::clone(&player)));
                if let Ok(guard) = player.try_read() {
                    weapon.set_caller_player_mask(guard.get_player_mask());
                }
            }
            if let Some(drawable) = self.get_drawable() {
                if let Ok(draw) = drawable.try_read() {
                    weapon.set_caller_barrel_count(draw.get_barrel_count(weapon.get_weapon_slot()));
                }
            }
            match weapon.fire_weapon_at_position_no_range_check_with_source(
                self.id,
                pos,
                flags,
                Some(self),
            ) {
                Ok(reloaded) => {
                    weapon.clear_caller_held_source();
                    self.notify_firing_tracker_shot_fired(weapon, INVALID_ID);
                    reloaded
                }
                Err(_) => {
                    weapon.clear_caller_held_source();
                    false
                }
            }
        } else {
            false
        };
        weapon_set.apply_pending_shared_fire();
        self.weapon_set = weapon_set;
        self.record_pending_mine_cleared();
        if reloaded {
            self.weapon_set
                .release_weapon_lock(WeaponLockType::LockedTemporarily);
        }
    }

    fn record_pending_mine_cleared(&mut self) {
        if let Some(mut info) = self.weapon_set.take_pending_self_damage() {
            let _ = self.attempt_damage(&mut info);
        }
        if !self.weapon_set.take_pending_mine_cleared() {
            return;
        }
        let Some(player) = self.get_controlling_player() else {
            return;
        };
        if let Ok(mut player_guard) = player.write() {
            player_guard.get_academy_stats_mut().record_mine_cleared();
        }
    }

    /// C++ Object.cpp:1504-1518 at this session's exact pre-fire boundary.
    pub(crate) fn pre_fire_current_weapon_with_observations(
        &mut self,
        frame: u32,
        victim: ObjectID,
        bonus: &crate::weapon::WeaponBonus,
    ) -> crate::GameLogicResult<()> {
        let Some((weapon, _)) = self.weapon_set.get_current_weapon() else {
            return Ok(());
        };
        if frame.wrapping_add(1) < weapon.get_possible_next_shot_frame() {
            return Ok(());
        }
        let consecutive = self.get_num_consecutive_shots_fired_at_target(victim);
        if let Some(weapon) = self.weapon_set.get_current_weapon_mut() {
            weapon.pre_fire_with_observations_at(consecutive, bonus, frame)?;
            self.friend_set_undetected_defector(false);
        }
        Ok(())
    }

    pub fn pre_fire_current_weapon(&mut self, victim: Option<ObjectID>) {
        let mut weapon_set = std::mem::take(&mut self.weapon_set);
        let started = if let Some(weapon) = weapon_set.get_current_weapon_mut() {
            let next_frame = TheGameLogic::get_frame().wrapping_add(1);
            if next_frame >= weapon.get_possible_next_shot_frame() {
                let victim_id = victim.unwrap_or(INVALID_ID);
                let consecutive = self.get_num_consecutive_shots_fired_at_target(victim_id);
                let mut flags = crate::weapon::helpers::map_common_bonus_flags(
                    self.get_weapon_bonus_condition(),
                );
                let container = crate::weapon::weapon_bonus::container_passenger_bonus_flags(
                    self.get_contained_by(),
                );
                flags.union(crate::weapon::helpers::map_common_bonus_flags(container));
                let _ = weapon.pre_fire_weapon_with_consecutive(
                    self.id,
                    victim_id,
                    Some(consecutive),
                    Some(flags),
                );
                true
            } else {
                false
            }
        } else {
            false
        };
        self.weapon_set = weapon_set;
        if started {
            self.friend_set_undetected_defector(false);
        }
    }

    pub fn set_firing_condition_for_current_weapon(&mut self) {
        self.set_status(
            ObjectStatusMaskType::from_status(ObjectStatusTypes::IsFiringWeapon),
            true,
        );
    }

    pub fn cancel_pre_attack_for_current_weapon(&mut self) {
        let mut weapon_set = std::mem::take(&mut self.weapon_set);
        if let Some(weapon) = weapon_set.get_current_weapon_mut() {
            weapon.set_pre_attack_finished_frame(0);
        }
        self.weapon_set = weapon_set;
    }

    pub(in super::super) fn notify_firing_tracker_shot_fired(
        &mut self,
        weapon: &crate::weapon::Weapon,
        victim_id: ObjectID,
    ) {
        // C++ Object::notifyFiringTrackerShotFired calls the ctor-owned
        // `m_firingTracker` pointer directly (Object.cpp:1496-1500) — no module
        // scan exists upstream.
        if let Some(mut tracker) = self.firing_tracker.take() {
            tracker.shot_fired_with_owner(self, weapon, victim_id);
            self.firing_tracker = Some(tracker);
        }
    }

    /// C++ `AIAttackFireWeaponState` linked-turret position shot (`AIStates.cpp:5268-5280`).
    pub fn fire_linked_turrets_at_position(&mut self, position: &Coord3D) {
        for slot in [
            crate::weapon::WeaponSlotType::Primary,
            crate::weapon::WeaponSlotType::Secondary,
            crate::weapon::WeaponSlotType::Tertiary,
        ] {
            self.fire_linked_turret_slot_at_position(slot, position);
        }
    }

    pub fn fire_current_weapon_at_target_id(
        &mut self,
        target_id: ObjectID,
    ) -> Result<(), ObjectError> {
        self.fire_current_weapon_at_target_id_with_targeter(target_id, None)
    }

    pub(crate) fn fire_current_weapon_at_target_id_with_targeter(
        &mut self,
        target_id: ObjectID,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<(), ObjectError> {
        // Wave 264: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let destroyed = crate::helpers::TheGameLogic::find_object_by_id(target_id)
            .and_then(|arc| arc.read().ok().map(|guard| guard.is_destroyed()))
            .unwrap_or(true);
        if destroyed {
            return Err(ObjectError::TargetInvalid);
        }

        // Get bonus flags from this object (matches C++ Weapon.cpp line 1800)
        let source_bonus_flags = self.weapon_bonus_condition;

        // Get container bonus flags if we're in a transport (matches C++ Weapon.cpp lines 1804-1810)
        let container_bonus_flags = self.get_container_id().and_then(|container_id| {
            crate::object::registry::OBJECT_REGISTRY
                .with_object(container_id, |container| {
                    if let Some(contain_module) = &container.contain {
                        if let Ok(contain) = contain_module.try_lock() {
                            if contain.passes_weapon_bonus_to_passengers() {
                                return Some(container.weapon_bonus_condition);
                            }
                        }
                    }
                    None
                })
                .flatten()
        });

        // Get current frame from game logic
        let current_frame = crate::helpers::TheGameLogic::get_frame();

        // Get current weapon
        // Temporarily take the weapon set to avoid aliasing `self` during firing.
        let mut weapon_set = std::mem::take(&mut self.weapon_set);
        let weapon_result = (|| {
            let (name, reloaded) = {
                let weapon = weapon_set
                    .get_current_weapon_mut()
                    .ok_or(ObjectError::NoWeapon)?;
                if weapon.observe_status() != WeaponStatus::ReadyToFire {
                    return Err(ObjectError::WeaponNotReady);
                }
                weapon.set_caller_held_source(
                    self,
                    crate::weapon::helpers::map_common_bonus_flags(
                        source_bonus_flags | container_bonus_flags.unwrap_or_default(),
                    ),
                );
                weapon.set_caller_veterancy(self.get_veterancy_level());
                weapon.set_caller_team(self.get_team());
                if let Some(player) = self.get_controlling_player() {
                    weapon.set_caller_player(Some(std::sync::Arc::clone(&player)));
                    if let Ok(guard) = player.try_read() {
                        weapon.set_caller_player_mask(guard.get_player_mask());
                    }
                }
                if let Some(drawable) = self.get_drawable() {
                    if let Ok(draw) = drawable.try_read() {
                        weapon.set_caller_barrel_count(
                            draw.get_barrel_count(weapon.get_weapon_slot()),
                        );
                    }
                }
                let reloaded = weapon.fire_weapon_with_bonus_and_reload_flag_with_source(
                    self.id,
                    target_id,
                    current_frame,
                    source_bonus_flags,
                    container_bonus_flags,
                    Some(self),
                    base_targeter,
                );
                weapon.clear_caller_held_source();
                let reloaded =
                    reloaded.map_err(|e| ObjectError::WeaponFireFailed(e.to_string()))?;

                // Notify firing tracker for statistics
                // Note: C++ Object.cpp does NOT set OBJECT_STATUS_IS_FIRING_WEAPON here;
                // that is done in AIUpdate, not in fireCurrentWeapon.
                self.notify_firing_tracker_shot_fired(weapon, target_id);
                (weapon.get_name().to_string(), reloaded)
            };

            if reloaded {
                weapon_set.release_weapon_lock(WeaponLockType::LockedTemporarily);
            }

            Ok(name)
        })();
        // Restore the weapon set before propagating results.
        weapon_set.apply_pending_shared_fire();
        self.weapon_set = weapon_set;
        self.record_pending_mine_cleared();
        let weapon_name = weapon_result?;

        // Clear undetected defector flag - firing reveals us
        self.friend_set_undetected_defector(false);

        // Fire weapon fired event
        self.fire_weapon_fired_event(&weapon_name, Some(target_id));

        log::trace!("Object {} fired weapon at object {}", self.id, target_id);

        Ok(())
    }

    /// Get the last frame when this object fired a weapon
    /// Returns 0 if no firing tracker exists or never fired
    pub fn get_last_shot_fired_frame(&self) -> u32 {
        self.firing_tracker
            .as_ref()
            .map_or(0, |tracker| tracker.get_last_shot_frame())
    }

    pub fn get_num_consecutive_shots_fired_at_target(&self, victim_id: ObjectID) -> i32 {
        self.firing_tracker
            .as_ref()
            .map(|t| t.get_num_consecutive_shots_at_victim(victim_id))
            .unwrap_or(0)
    }
}
