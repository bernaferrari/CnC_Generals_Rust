use super::*;

impl PendingBodyHealing {
    /// ActiveBody.cpp:825–851. The healing callbacks can inspect or change
    /// the body. Re-read its state after those callbacks and emit FX last.
    pub(crate) fn deliver(
        self,
        owner: &Arc<RwLock<Object>>,
        body: &std::sync::Mutex<dyn BodyModuleInterface>,
        healing_info: &mut DamageInfo,
    ) {
        if self.healed {
            let behaviors = owner
                .read()
                .map(|owner| owner.get_behavior_modules())
                .unwrap_or_default();
            for mut behavior in behaviors {
                if let Err(error) = behavior.on_healing_after_body(healing_info) {
                    log::trace!("ActiveBody healing callback failed: {error}");
                }
            }
        }
        if let Some(old_state) = self.old_state {
            let new_state = body.lock().ok().map(|body| body.get_damage_state());
            if let Some(new_state) = new_state.filter(|state| *state != old_state) {
                ActiveBody::notify_damage_state_for_owner(
                    owner,
                    healing_info,
                    old_state,
                    new_state,
                );
            }
        }
        if let Ok(mut body) = body.lock() {
            body.emit_damage_fx(healing_info);
        }
    }
}

impl ActiveBody {
    pub(super) fn heal_body(
        &mut self,
        healing_info: &mut DamageInfo,
        loading_map: Option<bool>,
        scheduled: bool,
    ) -> BodyResult<Option<PendingBodyHealing>> {
        self.validate_armor_and_damage_fx()?;

        if healing_info.input.damage_type != DamageType::Healing {
            self.attempt_damage(healing_info)?;
            return Ok(None);
        }

        // C++ ActiveBody.cpp:792-795 returns before clearing output.
        if let Some(owner) = self.get_owner() {
            if let Ok(owner_guard) = owner.read() {
                let is_bridge = owner_guard.is_kind_of(KindOf::Bridge)
                    || owner_guard.is_kind_of(KindOf::BridgeTower);
                if owner_guard.is_effectively_dead() && !is_bridge {
                    return Ok(None);
                }
            }
        } else {
            let state = &self.state;
            if state.current_health <= 0.0 {
                return Ok(None);
            }
        }

        healing_info.output.actual_damage_dealt = 0.0;
        healing_info.output.actual_damage_clipped = 0.0;

        let amount =
            self.adjust_damage_by_armor(healing_info.input.damage_type, healing_info.input.amount);

        if amount > 0.0 {
            let old_state = self.get_damage_state();

            // Do the healing
            self.change_health_with_loading_state(amount, loading_map)?;

            let (previous_health, current_health) = {
                let state = &self.state;
                healing_info.output.actual_damage_dealt = amount;
                healing_info.output.actual_damage_clipped =
                    state.previous_health - state.current_health;
                (state.previous_health, state.current_health)
            };

            let frame_now = current_frame();

            {
                let state = &mut self.state;
                state.last_damage_info = Some(healing_info.clone());
                state.last_damage_cleared = false;
                state.last_damage_timestamp = frame_now;
                state.last_healing_timestamp = frame_now;
            }

            let healed = current_health > previous_health;
            if scheduled {
                return Ok(Some(PendingBodyHealing {
                    healed,
                    old_state: Some(old_state),
                }));
            }
            if healed {
                self.notify_damage_modules_on_healing(healing_info);
            }

            // Re-read after onHealing, which may itself adjust health.
            let new_state = self.get_damage_state();
            if new_state != old_state {
                self.notify_damage_modules_on_state_change(healing_info, old_state, new_state);
            }
        }

        if scheduled {
            return Ok(Some(PendingBodyHealing {
                healed: false,
                old_state: None,
            }));
        }
        // Do damage FX. A failed FX call must not undo or retry the heal.
        let _ = self.do_damage_fx(healing_info);
        Ok(None)
    }

    pub(super) fn change_health_with_loading_state(
        &mut self,
        delta: f32,
        loading_map: Option<bool>,
    ) -> BodyResult<()> {
        let is_structure = self.is_structure_for_damage_state();
        let transition = self.change_health_for_borrowed_owner(delta, is_structure)?;
        if is_structure && transition.damage_state == BodyDamageType::Rubble {
            if let Some(owner) = self.get_owner() {
                if let Ok(mut owner_guard) = owner.try_write() {
                    owner_guard.apply_structure_rubble_pose_for_state(transition.damage_state);
                }
            }
        }
        if transition.changed_state {
            // C++ ActiveBody.cpp:1219 — skip damaged-art while building.
            let under_construction = match self.get_owner() {
                // try_read, matching attempt_damage/evaluate_visual_condition:
                // the owner's write guard may be held by this very thread while
                // the body mutates (self-sourced ticks like fall splat or
                // FlammableUpdate aflame damage applied through the owner's
                // lock); a blocking read() there self-deadlocks.
                Some(owner) => owner
                    .try_read()
                    .map(|guard| guard.test_status(ObjectStatusTypes::UnderConstruction))
                    .unwrap_or(false),
                None => false,
            };
            if !under_construction {
                let _ = self.evaluate_visual_condition_with_loading_state(loading_map);
            }
        }

        // Only clear the bit here. Setting it before handle_death makes that
        // function return and skip on_die. try_write fails when the caller
        // already holds the object; those paths sync after death handling.
        if !transition.effectively_dead {
            if let Some(owner) = self.get_owner() {
                if let Ok(mut owner_guard) = owner.try_write() {
                    if owner_guard.is_effectively_dead() {
                        owner_guard.set_effectively_dead(false);
                    }
                }
            }
        }

        Ok(())
    }

    pub(super) fn evaluate_visual_condition_with_loading_state(
        &mut self,
        loading_map: Option<bool>,
    ) -> BodyResult<()> {
        // C++ ActiveBody::evaluateVisualCondition:
        //   Drawable* draw = getObject()->getDrawable();
        //   if (draw) draw->reactToBodyDamageStateChange(m_curDamageState);
        //   updateBodyParticleSystems();
        let damage_state = self.get_damage_state();
        if let Some(owner) = self.get_owner() {
            if let Ok(owner_guard) = owner.try_read() {
                if let Some(drawable) = owner_guard.get_drawable() {
                    if let Ok(mut draw_guard) = drawable.write() {
                        draw_guard.react_to_body_damage_state_change_with_owner(
                            damage_state,
                            &owner_guard,
                            loading_map,
                        );
                    }
                }
            }
        }

        self.update_body_particle_systems()
    }
}
