//! Health, damage, healing, rubble pose, subdual/status damage, shockwave, and kill methods for [`Object`].

use super::*;

struct MountedMinefieldDrain<'a> {
    module: &'a BehaviorModuleHandle,
    destroy: &'a mut dyn FnMut(&mut Object),
}

impl Object {
    /// C++ ActiveBody::setCorrectDamageState rubble effects. Used when the
    /// body cannot `try_write` this object because the caller already holds it.
    pub fn apply_structure_rubble_pose(&mut self) {
        let state = self
            .body
            .as_ref()
            .and_then(|body| body.lock().ok().map(|guard| guard.get_damage_state()))
            .unwrap_or(crate::common::BodyDamageType::Pristine);
        self.apply_structure_rubble_pose_for_state(state);
    }

    /// Apply C++ ActiveBody.cpp:184-212 structure-rubble pose without locking `self.body`.
    pub(crate) fn apply_structure_rubble_pose_for_state(
        &mut self,
        state: crate::common::BodyDamageType,
    ) {
        if !self.is_kind_of(KindOf::Structure)
            || state != crate::common::BodyDamageType::Rubble
        {
            return;
        }
        let authored = self.get_template().structure_rubble_height().unwrap_or(0);
        let rubble_height = if authored > 0 {
            authored as f32
        } else {
            game_engine::common::global_data::read_safe()
                .map(|g| g.default_structure_rubble_height)
                .unwrap_or(1.0)
        };
        self.set_geometry_info_z(rubble_height);
        // ActiveBody.cpp:199-208 changes geometry before reclassifying this
        // exact Object. The caller owns it; numeric-ID lookup would reenter
        // that loan or select a foreign same-ID object during construction.
        let footprint = crate::ai::object_footprint_positions(self).unwrap_or_default();
        if crate::system::engine_stores::published_core_for_game_logic().is_some() {
            let ai_store = crate::ai::the_ai();
            if let Ok(ai_guard) = ai_store.read() {
                if let Some(pathfinder) = ai_guard.pathfinder() {
                    if let Ok(mut pf_guard) = pathfinder.write() {
                        pf_guard.remove_object_from_map_at_positions(&footprint);
                        pf_guard.add_object_to_map_at_positions(&footprint);
                    }
                }
            }
        }
        self.set_status(crate::common::ObjectStatusMaskType::NO_COLLISIONS, true);
    }

    /// C++ ActiveBody.cpp:655-701 after doDamageFX. The body cannot lock this object.
    fn apply_post_damage_object_effects(
        &mut self,
        damage_info: &crate::damage::DamageInfo,
        attacker: Option<&Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) {
        let enable_repulsors = crate::ai::the_ai()
            .read()
            .ok()
            .map(|ai| ai.get_ai_data().enable_repulsors)
            .unwrap_or(false);
        if enable_repulsors && self.is_kind_of(KindOf::CanBeRepulsed) {
            self.set_status(ObjectStatusTypes::Repulsor.into(), true);
        }
        let source_id = damage_info.input.source_id;
        // with_object would read-lock this object while attempt_damage holds the write.
        // ActiveBody.cpp:667–670 tests the victim's retaliation policy before
        // inspecting the aggressor, which may be borrowed by the firing call.
        if source_id != crate::common::INVALID_ID
            && source_id != self.id
            && self.with_controlling_player(|player| {
                player.is_logical_retaliation_mode_enabled()
                    && player.get_player_type() == PlayerType::Human
            }) == Some(true)
        {
            use crate::object::body::active_body::retaliate_nearby_friends;
            if let Some(attacker) = attacker {
                retaliate_nearby_friends(
                    self,
                    crate::modules::AiCommandTarget {
                        object: attacker,
                        base_targeter,
                    },
                );
            } else {
                let _ = crate::object::registry::OBJECT_REGISTRY
                    .with_object(source_id, |damager| {
                        retaliate_nearby_friends(
                            self,
                            crate::modules::AiCommandTarget {
                                object: damager,
                                base_targeter: None,
                            },
                        );
                    });
            }
        }
    }

    // Health and damage
    /// Legacy attempt_damage method (backward compatible)
    /// Wraps attempt_damage_with_return for existing code
    pub fn attempt_damage(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.attempt_damage_with_attacker(damage_info, None)
    }

    /// A firing Object may already be borrowed across synchronous damage.
    pub(crate) fn attempt_damage_with_attacker(
        &mut self,
        damage_info: &mut DamageInfo,
        attacker: Option<&mut Object>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.attempt_damage_with_attacker_targeter(damage_info, attacker, None)
    }

    pub(crate) fn attempt_damage_with_attacker_targeter(
        &mut self,
        damage_info: &mut DamageInfo,
        attacker: Option<&mut Object>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        match self.attempt_damage_inner(damage_info, attacker, None, base_targeter) {
            Ok(_) => Ok(()),
            Err(ObjectError::AlreadyDead) => Ok(()), // Silently ignore damage to dead objects for compatibility
            Err(e) => Err(Box::new(e) as Box<dyn std::error::Error + Send + Sync>),
        }
    }

    pub fn attempt_healing(
        &mut self,
        amount: Real,
        source: Option<&Object>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let source_id = source.map(|obj| obj.get_id()).unwrap_or(INVALID_ID);
        let mut healing_info = DamageInfo {
            input: DamageInfoInput {
                damage_type: DamageType::Healing,
                death_type: DeathType::None,
                source_id,
                amount,
                ..Default::default()
            },
            ..Default::default()
        };
        healing_info.sync_from_input();

        if let Some(body) = &self.body {
            if let Ok(mut body_guard) = body.lock() {
                body_guard.attempt_healing(&mut healing_info)?;
            }
        }
        self.sync_effectively_dead_from_body();
        self.apply_structure_rubble_pose();

        Ok(())
    }
    pub fn attempt_healing_from_source_id(
        &mut self,
        amount: Real,
        source_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut healing_info = DamageInfo {
            input: DamageInfoInput {
                damage_type: DamageType::Healing,
                death_type: DeathType::None,
                source_id,
                amount,
                ..Default::default()
            },
            ..Default::default()
        };
        healing_info.sync_from_input();
        if let Some(body) = &self.body {
            if let Ok(mut body_guard) = body.lock() {
                body_guard.attempt_healing(&mut healing_info)?;
            }
        }
        self.sync_effectively_dead_from_body();
        self.apply_structure_rubble_pose();
        Ok(())
    }

    pub fn attempt_healing_from_sole_benefactor_id(
        &mut self,
        amount: Real,
        source_id: ObjectID,
        duration: UnsignedInt,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let now = TheGameLogic::get_frame();
        if now > self.sole_healing_benefactor_expiration_frame
            || self.sole_healing_benefactor_id == source_id
        {
            self.sole_healing_benefactor_id = source_id;
            self.sole_healing_benefactor_expiration_frame = now + duration;
            self.attempt_healing_from_source_id(amount, source_id)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn attempt_healing_from_sole_benefactor(
        &mut self,
        amount: Real,
        source: Option<&Object>,
        duration: UnsignedInt,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let Some(source) = source else {
            return Ok(false);
        };

        let now = TheGameLogic::get_frame();
        let source_id = source.get_id();

        if now > self.sole_healing_benefactor_expiration_frame
            || self.sole_healing_benefactor_id == source_id
        {
            self.sole_healing_benefactor_id = source_id;
            self.sole_healing_benefactor_expiration_frame = now + duration;

            let mut healing_info = DamageInfo {
                input: DamageInfoInput {
                    damage_type: DamageType::Healing,
                    death_type: DeathType::None,
                    source_id,
                    amount,
                    ..Default::default()
                },
                ..Default::default()
            };
            healing_info.sync_from_input();

            if let Some(body) = &self.body {
                if let Ok(mut body_guard) = body.lock() {
                    body_guard.attempt_healing(&mut healing_info)?;
                }
            }
            self.apply_structure_rubble_pose();

            return Ok(true);
        }

        Ok(false)
    }

    pub fn get_sole_healing_benefactor(&self) -> ObjectID {
        let now = TheGameLogic::get_frame();
        if now > self.sole_healing_benefactor_expiration_frame {
            return INVALID_ID;
        }
        self.sole_healing_benefactor_id
    }

    pub fn estimate_damage(&self, damage_info: &DamageInfoInput) -> Real {
        if let Some(body) = &self.body {
            if let Ok(body_guard) = body.lock() {
                return body_guard.estimate_damage(damage_info).unwrap_or(0.0);
            }
        }
        // C++ InactiveBody::estimateDamage: Unresistable still applies when the
        // object has no active health pool (raw/test objects, stripped modules).
        if damage_info.damage_type == DamageType::Unresistable {
            return damage_info.amount;
        }
        0.0
    }

    /// Legacy kill method (backward compatible)
    /// Wraps kill_with_type for existing code compatibility
    pub fn kill(&mut self, damage_type: Option<DamageType>, death_type: Option<DeathType>) {
        let _ = self.kill_with_type(damage_type, death_type);
    }

    pub fn notify_subdual_damage(&mut self, amount: Real) {
        if self.subdual_damage_helper.is_some() {
            let heal_rate = self
                .get_body_module()
                .and_then(|body| {
                    body.lock()
                        .ok()
                        .map(|guard| guard.get_subdual_damage_heal_rate())
                })
                .unwrap_or(0);
            if let Some(helper) = &mut self.subdual_damage_helper {
                helper.notify_subdual_damage(amount, heal_rate);
            }
        }

        if let Some(drawable) = self.get_drawable() {
            if let Ok(mut draw_guard) = drawable.write() {
                if amount > 0.0 {
                    draw_guard.set_tint_status(
                        crate::object::drawable::TintStatus::GAINING_SUBDUAL_DAMAGE,
                    );
                } else {
                    draw_guard.clear_tint_status(
                        crate::object::drawable::TintStatus::GAINING_SUBDUAL_DAMAGE,
                    );
                }
            }
        }
    }

    pub fn do_status_damage(&mut self, status: ObjectStatusTypes, duration: Real) {
        let Some(mut helper) = self.status_damage_helper.take() else {
            return;
        };
        helper.do_status_damage_in_owner(status, duration, self);
        self.status_damage_helper = Some(helper);
    }

    pub fn do_temp_weapon_bonus(
        &mut self,
        status: WeaponBonusConditionType,
        duration: UnsignedInt,
    ) {
        let Some(mut helper) = self.temp_weapon_bonus_helper.take() else {
            return;
        };
        let current_frame = crate::helpers::TheGameLogic::get_frame();
        helper.do_temp_weapon_bonus_in_owner(status, duration, current_frame, self);
        self.temp_weapon_bonus_helper = Some(helper);
    }

    pub(crate) fn sync_effectively_dead_from_body(&mut self) {
        let dead = self
            .body
            .as_ref()
            .and_then(|body| body.lock().ok())
            .map(|guard| guard.get_health() <= 0.0);
        if let Some(dead) = dead {
            if self.is_effectively_dead() != dead {
                self.set_effectively_dead(dead);
            }
        }
    }

    pub fn get_health_percentage(&self) -> f32 {
        if let Some(body) = &self.body {
            if let Ok(guard) = body.lock() {
                let max_health = guard.get_max_health().max(f32::EPSILON);
                return (guard.get_health() / max_health).clamp(0.0, 1.0);
            }
        }
        1.0
    }

    //=========================================================================
    // CRITICAL OBJECT SYSTEM METHODS
    // C++ Reference: Object.cpp lines 1424-1976
    //=========================================================================

    /// Get current health
    /// C++ Reference: Object.cpp - health accessor
    pub fn get_health(&self) -> f32 {
        if let Some(body) = &self.body {
            if let Ok(body_guard) = body.lock() {
                return body_guard.get_health();
            }
        }
        100.0 // Default health
    }

    /// Last DamageInfo recorded by the body module (`BodyModule::getLastDamageInfo`).
    /// Includes the death type of a killing blow (e.g. `DeathType::Flooded`).
    pub fn get_last_damage_info(&self) -> Option<DamageInfo> {
        self.body.as_ref().and_then(|body| {
            body.lock()
                .ok()
                .and_then(|body_guard| body_guard.get_last_damage_info())
        })
    }

    /// Last death type stored on this object via the body last-damage snapshot.
    /// C++: `getBodyModule()->getLastDamageInfo()->in.m_deathType`.
    pub fn get_last_death_type(&self) -> Option<DeathType> {
        self.get_last_damage_info()
            .map(|info| info.input.death_type)
    }

    /// Get maximum health
    /// C++ Reference: Object.cpp - max health accessor
    pub fn get_max_health(&self) -> f32 {
        if let Some(body) = &self.body {
            if let Ok(body_guard) = body.lock() {
                return body_guard.get_max_health();
            }
        }
        100.0 // Default max health
    }

    /// Set health to a specific value
    /// C++ Reference: Object.cpp lines 1424-1459 (implied through body module)
    ///
    /// # Arguments
    /// * `new_health` - The health value to set (will be clamped between 0 and max_health)
    ///
    /// # Returns
    /// * `Ok(())` - Health set successfully
    /// * `Err(ObjectError::AlreadyDead)` - Object is already dead
    /// * `Err(ObjectError::NoBodyModule)` - Object has no body module
    ///
    /// # Behavior
    /// - Clamps health between 0 and max_health
    /// - If setting to 0 or below, triggers death
    /// - Returns error if object is already effectively dead
    pub fn set_health(&mut self, new_health: f32) -> Result<(), ObjectError> {
        // Check if already dead
        if self.is_effectively_dead() {
            return Err(ObjectError::AlreadyDead);
        }

        // Get body module
        let body = self.body.as_ref().ok_or(ObjectError::NoBodyModule)?;

        let max_health = {
            let body_guard = body.lock().map_err(|_| ObjectError::LockPoisoned)?;
            body_guard.get_max_health()
        };

        // Clamp health between 0 and max
        let clamped_health = new_health.max(0.0).min(max_health);

        // Apply the health change through body module's internal method
        {
            let mut body_guard = body.lock().map_err(|_| ObjectError::LockPoisoned)?;

            let current_health = body_guard.get_health();
            let delta = clamped_health - current_health;

            // Use internal_change_health to bypass armor/fx
            body_guard
                .internal_change_health(delta)
                .map_err(|e| ObjectError::BodyModuleError(e.to_string()))?;
        }

        // Check if this caused death
        if clamped_health <= 0.0 {
            self.check_health_and_die(None);
        }

        Ok(())
    }

    /// Heal the object by a specific amount
    /// Helper method that adds to current health up to maximum
    pub fn heal(&mut self, amount: f32) -> Result<(), ObjectError> {
        let current = self.get_health();
        let max = self.get_max_health();
        let new_health = (current + amount).min(max);
        self.set_health(new_health)
    }

    /// Restore object to full health
    /// C++ Reference: Object.cpp lines 1973-1976 (healCompletely)
    ///
    /// # Returns
    /// * `Ok(())` - Healed successfully
    /// * `Err(ObjectError::NoBodyModule)` - Object has no body module
    ///
    /// # Behavior
    /// - Sets health to max_health
    /// - Fires healing event
    /// - Dead non-bridges are ignored by the body; dead bridges still heal
    pub fn heal_completely(&mut self) -> Result<(), ObjectError> {
        // C++ Object::healCompletely is attemptHealing(HUGE_DAMAGE_AMOUNT, NULL).
        // The body returns for a dead non-bridge and still heals a dead bridge.

        // Use attemptHealing with huge amount (legacy approach)
        let _max_health = self.get_max_health();
        let mut healing_info = DamageInfo {
            input: DamageInfoInput {
                damage_type: DamageType::Healing,
                death_type: DeathType::None,
                amount: HUGE_DAMAGE_AMOUNT, // Will be clamped to max
                source_id: INVALID_ID,
                ..Default::default()
            },
            ..Default::default()
        };

        if let Some(body) = &self.body {
            let mut body_guard = body.lock().map_err(|_| ObjectError::LockPoisoned)?;

            body_guard
                .attempt_healing(&mut healing_info)
                .map_err(|e| ObjectError::BodyModuleError(e.to_string()))?;
        } else {
            return Err(ObjectError::NoBodyModule);
        }
        self.apply_structure_rubble_pose();

        // Fire healing event (if health changed)
        if healing_info.output.actual_damage_dealt > 0.0 {
            log::debug!(
                "Object {} healed completely to {}",
                self.id,
                self.get_health()
            );
        }

        Ok(())
    }

    /// Attempt to damage this object
    /// C++ Reference: Object.cpp lines 1818-1880 (attemptDamage)
    /// **THE CRITICAL BLOCKER** - Foundation of all combat
    ///
    /// # Arguments
    /// * `damage_info` - Mutable damage information (input and output)
    ///
    /// # Returns
    /// * `Ok(damage_dealt)` - Damage applied successfully, returns actual damage amount
    /// * `Err(ObjectError::AlreadyDead)` - Object is already dead
    /// * `Err(ObjectError::InvalidDamage)` - Invalid damage parameters
    /// * `Err(ObjectError::Invulnerable)` - Object is invulnerable to this damage
    ///
    /// # Behavior
    /// - Checks if object is dead (returns error if so)
    /// - Delegates to body module for armor/resistance calculations
    /// - Processes shockwave forces if present (applies physics impulse)
    /// - Triggers death if health <= 0
    /// - Fires radar/event notifications
    /// - Returns actual damage applied
    pub fn attempt_damage_with_return(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<f32, ObjectError> {
        self.attempt_damage_inner(damage_info, None, None, None)
    }

    pub(crate) fn attempt_minefield_drain(
        &mut self,
        amount: Real,
        current: &UpdateModulePtr,
        destroy: &mut dyn FnMut(&mut Object),
    ) -> Result<f32, ObjectError> {
        let module = self
            .update_module_registrations
            .iter()
            .find(|registration| Arc::ptr_eq(&registration.module, current))
            .and_then(|registration| self.modules.get(registration.module_index?))
            .filter(|entry| entry.name().as_str().eq_ignore_ascii_case("MinefieldBehavior"))
            .cloned()
            .map(BehaviorModuleHandle::new)
            .ok_or_else(|| {
                ObjectError::BodyModuleError("scheduled Minefield is no longer installed".into())
            })?;
        let mut damage =
            DamageInfo::with_simple(amount, self.id, DamageType::Unresistable, DeathType::Normal);
        self.attempt_damage_inner(
            &mut damage,
            None,
            Some(MountedMinefieldDrain {
                module: &module,
                destroy,
            }),
            None,
        )
    }

    fn attempt_damage_inner(
        &mut self,
        damage_info: &mut DamageInfo,
        attacker: Option<&mut Object>,
        mut minefield: Option<MountedMinefieldDrain<'_>>,
        base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<f32, ObjectError> {
        // C++ DamageInfo only has input.m_deathType / m_damageType. Callers that
        // set input (OCL diesOnBadLand: DAMAGE_WATER + DEATH_FLOODED) must have
        // those values visible on the compatibility fields after this call.
        damage_info.sync_from_input();
        // Weapon.cpp:1460–1467 may attribute a projectile's damage to its
        // launcher. The loan must name that source in this victim's world.
        let mut attacker = attacker.filter(|source| {
            if source.id != damage_info.input.source_id {
                return false;
            }
            match (source.owning_world_services(), self.owning_world_services()) {
                (Some(source_world), Some(victim_world)) => {
                    Arc::ptr_eq(&source_world, &victim_world)
                }
                (None, None) => source.owner_world.is_none() && self.owner_world.is_none(),
                _ => false,
            }
        });

        // C++ InactiveBody.cpp:22-26, 70-83 & Object.cpp:1800-1834:
        // 1) InactiveBody starts effectively dead, yet UNRESISTABLE damage (including kill)
        //    must still reach InactiveBody and invoke onDie once.
        // 2) Ordinary already-dead objects still receive explosion shockwave impulse/spin/flail.
        let inactive_unresistable_die = damage_info.input.damage_type == DamageType::Unresistable
            && self
                .body
                .as_ref()
                .and_then(|body| body.lock().ok().map(|b| b.pending_inactive_unresistable_die()))
                .unwrap_or(false);
        if self.is_effectively_dead() && !inactive_unresistable_die {
            self.apply_shockwave_from_damage(damage_info);
            return Err(ObjectError::AlreadyDead);
        }
        let health_before_damage = self.get_health();
        if damage_info.input.source_id == self.id {
            damage_info.input.source_template = Some(self.get_template().clone());
        }

        // C++ does not reject a negative non-healing amount here. Armor clamps
        // it to 0, except unresistable, and doDamageFX still runs.

        // Delegate to body module for damage processing
        if let Some(body) = &self.body {
            let mut body_guard = body.lock().map_err(|_| ObjectError::LockPoisoned)?;
            let body_context = crate::object::body::BodyDamageContext {
                recipient: self,
                attacker: attacker.as_deref(),
            };

            body_guard
                .attempt_damage_with_context(damage_info, &body_context)
                .map_err(|e| ObjectError::BodyModuleError(e.to_string()))?;
            drop(body_guard);
        }
        if let Some(drain) = &minefield
            && self.get_health() < health_before_damage
        {
            use crate::object::behavior::minefield_behavior::MinefieldBehaviorModule;
            drain.module.with_module_downcast::<MinefieldBehaviorModule, _, _>(|module| {
                module.behavior_mut().apply_drain_damage(self);
            });
        }
        self.apply_structure_rubble_pose();
        // C++ ActiveBody.cpp:649-653: onDie, then doDamageFX. The body skipped
        // FX because this caller holds the object write lock.
        if self.get_health() <= 0.0 {
            if health_before_damage > 0.0 && damage_info.input.source_id != INVALID_ID {
                if damage_info.input.source_id == self.id {
                    self.score_self_kill();
                } else if let Some(attacker) = attacker.as_deref_mut() {
                    attacker.score_the_kill(self);
                } else {
                    let _ = crate::object::registry::OBJECT_REGISTRY
                        .with_object_mut(damage_info.input.source_id, |damager| {
                            damager.score_the_kill(self)
                        });
                }
            }
            let destroy = minefield.take().map(|drain| drain.destroy);
            self.handle_death_with_destroy(Some(damage_info), destroy);
            if let Some(body) = &self.body {
                if let Ok(mut body_guard) = body.lock() {
                    body_guard.do_damage_fx_after_death(damage_info);
                }
            }
        }
        self.apply_post_damage_object_effects(damage_info, attacker.as_deref(), base_targeter);

        if let Some(contain) = &self.contain {
            if let Ok(mut contain_guard) = contain.lock() {
                if let Err(err) = contain_guard.on_damage(damage_info) {
                    log::warn!("Object {} contain on_damage failed: {}", self.id, err);
                }
            }
        }

        // Process shockwave forces (C++ Object.cpp:1800-1835).
        self.apply_shockwave_from_damage(damage_info);

        // Get actual damage dealt for return value
        let actual_damage = damage_info.output.actual_damage_dealt;

        // C++ Object.cpp:1847-1854 Object::attemptDamage radar event:
        // actualDamageDealt>0 && type not PENALTY/HEALING && controllingPlayer
        // && !BitTest(sourcePlayerMask, controllingPlayerMask) && m_radarData
        // && controllingPlayer == ThePlayerList->getLocalPlayer().
        if actual_damage > 0.0
            && damage_info.input.damage_type != DamageType::Penalty
            && damage_info.input.damage_type != DamageType::Healing
        {
            let attacker_id = if damage_info.input.source_id != INVALID_ID {
                Some(damage_info.input.source_id)
            } else {
                None
            };
            self.fire_damaged_event(actual_damage, attacker_id);

            if self.radar_data.is_some() {
                // C++ Object.cpp:1847-1854 gate: source mask differs from the
                // controlling player's and the victim is the local player.
                let under_attack_local = self
                    .get_controlling_player()
                    .and_then(|player| {
                        player.read().ok().map(|guard| {
                            !damage_info
                                .input
                                .source_player_mask
                                .intersects(guard.get_player_mask())
                                && guard.is_local_player()
                        })
                    })
                    .unwrap_or(false);
                if under_attack_local {
                    // C++ Object.cpp:1854 — TheRadar->tryUnderAttackEvent(this):
                    // single pipeline — throttled UnderAttack ping, then
                    // per-kind message/audio/EVA (Radar.cpp:1147-1226) gated
                    // on the event actually being created. The player read
                    // guard is dropped above: tryUnderAttackEvent re-reads the
                    // controlling player.
                    let _ = crate::helpers::TheRadar::try_under_attack_event_for_object(self);
                }
            }
        }

        // Check if object died from damage
        let died = self.check_health_and_die(Some(damage_info));

        if died {
            log::debug!(
                "Object {} died from damage (took {} damage)",
                self.id,
                actual_damage
            );
        }

        Ok(actual_damage)
    }

    /// Apply blast shockwave impulse, random spin, stun, and flailing
    /// (C++ `Object.cpp:1800-1835`), including on already-dead objects with physics.
    fn apply_shockwave_from_damage(&mut self, damage_info: &DamageInfo) {
        if damage_info.input.shock_wave_amount <= 0.0 || damage_info.input.shock_wave_radius <= 0.0
        {
            return;
        }
        if !self.shockwave_applies() {
            return;
        }
        let shock_wave_length = damage_info.input.shock_wave_vector.length();
        let distance_from_center =
            (shock_wave_length / damage_info.input.shock_wave_radius).min(1.0);
        let distance_taper = distance_from_center * (1.0 - damage_info.input.shock_wave_taper_off);
        let shock_taper_mult = 1.0 - distance_taper;

        let mut shock_wave_force = damage_info.input.shock_wave_vector;
        let _ = shock_wave_force.normalize();
        shock_wave_force *= damage_info.input.shock_wave_amount * shock_taper_mult;
        shock_wave_force.z = shock_wave_force.length();

        let physics = self.physics.clone();
        let shocked = if let Some(physics) = physics {
            if let Ok(mut physics_guard) = physics.access() {
                physics_guard.apply_shock(&shock_wave_force);
                physics_guard.apply_random_rotation();
                physics_guard.set_stunned(true);
                true
            } else {
                false
            }
        } else {
            false
        };
        if shocked {
            self.set_shockwave_stunned_flailing();
        }
    }

    /// Kill the object instantly
    /// C++ Reference: Object.cpp lines 1954-1968 (kill)
    ///
    /// # Arguments
    /// * `damage_type` - Optional damage type (defaults to Unresistable)
    /// * `death_type` - Optional death type (defaults to Normal)
    ///
    /// # Returns
    /// * `Ok(())` - Object killed successfully
    /// * `Err(ObjectError::AlreadyDead)` - Object is already dead
    ///
    /// # Behavior
    /// - Creates DamageInfo with damage = max_health
    /// - Sets kill flag to TRUE (bypasses armor)
    /// - Calls attemptDamage()
    /// - Object dies regardless of resistance
    pub fn kill_with_type(
        &mut self,
        damage_type: Option<DamageType>,
        death_type: Option<DeathType>,
    ) -> Result<(), ObjectError> {
        // Prevent killing already dead objects, except InactiveBody whose
        // one-time unresistable onDie has not run yet (InactiveBody.cpp:70-83).
        let kill_damage_type = damage_type.unwrap_or(DamageType::Unresistable);
        let inactive_unresistable_die = kill_damage_type == DamageType::Unresistable
            && self
                .body
                .as_ref()
                .and_then(|body| body.lock().ok().map(|b| b.pending_inactive_unresistable_die()))
                .unwrap_or(false);
        if self.is_effectively_dead() && !inactive_unresistable_die {
            return Err(ObjectError::AlreadyDead);
        }

        // Objects without a body module still need to be killable for compatibility with
        // tests and legacy call sites (the C++ `Object::kill` forces a death state).
        if self.body.is_none() {
            self.handle_death(None);
            return Ok(());
        }

        // Get max health for lethal damage
        let max_health = self.get_max_health();

        // Create damage info for instant kill
        let mut damage_info = DamageInfo {
            input: DamageInfoInput {
                damage_type: damage_type.unwrap_or(DamageType::Unresistable),
                death_type: death_type.unwrap_or(DeathType::Normal),
                amount: max_health, // Exactly max health to ensure death
                kill: true,         // Force kill flag - bypasses armor/resistance
                source_id: INVALID_ID,
                ..Default::default()
            },
            ..Default::default()
        };

        // Apply the lethal damage
        let _ = self.attempt_damage_with_return(&mut damage_info)?;

        // Verify object died (should always be true with kill flag)
        if !damage_info.output.no_effect {
            Ok(())
        } else {
            // This shouldn't happen with kill flag set
            log::warn!(
                "Object {} failed to die despite kill command (might be InactiveBody)",
                self.id
            );
            Err(ObjectError::IndestructibleBody)
        }
    }
}
