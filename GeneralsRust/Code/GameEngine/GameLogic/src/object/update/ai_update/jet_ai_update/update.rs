//! JetAIUpdate tick loop, producer location setup, afterburners, and engine/exhaust updates.

use super::*;

impl JetAIUpdate {
    pub fn update_with_ai(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        inherited_is_moving: bool,
    ) {
        self.get_producer_location(Some(ai));
        self.update_with_moving_or_waiting(Some(inherited_is_moving || ai.is_waiting_for_path()));
        let now = TheGameLogic::get_frame();
        let is_reloading = matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo));
        let is_idle = (driver.get_current_state_id()
            == Some(crate::ai::states::AIStateType::Idle as u32)
            || driver.is_idle())
            || is_reloading;

        let mut allow_air_loco = self.allow_air_loco();
        let has_pending = self.get_flag(JetFlag::HasPendingCommand);
        let owner_snapshot = self.with_object(|guard| {
            let is_helipad = guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad);
            let mut fully_healed = false;
            if let Some(body) = guard.get_body_module() {
                let max_health = body.get_max_health();
                let health = body.get_health();
                fully_healed = max_health > 0.0 && health >= max_health;
            }
            (is_helipad, fully_healed)
        });
        if owner_snapshot.is_some() || self.get_object_id() != INVALID_ID {
            if is_idle {
                if let Some((is_helipad, fully_healed)) = owner_snapshot {
                    let mut should_takeoff = false;
                    let _ = self.with_producer_parking_place(|pp| {
                        if !allow_air_loco && !has_pending && is_helipad && fully_healed {
                            should_takeoff = true;
                            pp.set_healee(None, false);
                        } else {
                            pp.set_healee(
                                if allow_air_loco {
                                    None
                                } else {
                                    Some(self.object_id)
                                },
                                !allow_air_loco,
                            );
                        }
                    });
                    if should_takeoff {
                        self.set_allow_air_loco(true);
                        allow_air_loco = true;
                        self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                        ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                        self.with_state_machine(|machine, jet| {
                            machine.set_state(
                                JetAIStateType::TakingOffAwaitClearance,
                                ai,
                                driver,
                                jet,
                            )
                        });
                    }
                }

                if self.is_out_of_special_reload_ammo() && allow_air_loco {
                    self.return_to_base_frame = 0;
                    self.prune_dead_targeters();
                    self.set_use_special_return_loco(true);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                } else if has_pending && !is_reloading {
                    self.return_to_base_frame = 0;
                    let params = self.reconstitute_command_params();
                    self.set_has_pending_command(false);
                    let _ = ai.execute_command_native(&params, driver);
                } else if self.return_to_base_frame != 0
                    && now >= self.return_to_base_frame
                    && allow_air_loco
                {
                    self.return_to_base_frame = 0;
                    self.set_use_special_return_loco(false);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                } else if self.return_to_base_frame == 0
                    && self.data().return_to_base_idle_time > 0
                    && allow_air_loco
                {
                    let idle_time = self.data().return_to_base_idle_time;
                    self.return_to_base_frame = now.saturating_add(idle_time);
                }
            } else {
                let _ = self.with_producer_parking_place(|pp| {
                    pp.set_healee(None, false);
                });
                self.return_to_base_frame = 0;
                if self.get_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload)
                    && self.is_out_of_special_reload_ammo()
                    && allow_air_loco
                {
                    self.set_use_special_return_loco(true);
                    self.set_has_pending_command(true);
                    self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                }
            }
        }
        self.with_state_machine(|machine, jet| machine.update(ai, driver, jet));
    }

    fn init_afterburner_sound(&mut self) {
        if let Some(mut sound) = self
            .with_object(|guard| guard.get_template().get_per_unit_sound("Afterburner"))
            .flatten()
        {
            sound.set_object_id(self.object_id);
            self.afterburner_sound = sound;
        }
    }

    pub(super) fn friend_enable_afterburners(&mut self, obj: &mut crate::object::Object, enable: bool) {
        if enable {
            obj.set_model_condition_state(ModelConditionFlags::JETAFTERBURNER);
            if !TheAudio::of_object(obj).is_some_and(|audio| {
                audio.is_currently_playing(self.afterburner_sound.get_playing_handle())
            })
                && !self.afterburner_sound.event_name.is_empty()
            {
                self.afterburner_sound.set_object_id(self.object_id);
                if let Some(audio) = TheAudio::of_object(obj) {
                    let handle = audio.add_audio_event(&self.afterburner_sound);
                    self.afterburner_sound.set_playing_handle(handle);
                }
            }
        } else {
            obj.clear_model_condition_state(ModelConditionFlags::JETAFTERBURNER);
            if TheAudio::of_object(obj).is_some_and(|audio| {
                audio.is_currently_playing(self.afterburner_sound.get_playing_handle())
            }) {
                if let Some(audio) = TheAudio::of_object(obj) {
                    audio.remove_audio_event(self.afterburner_sound.get_playing_handle());
                }
                self.afterburner_sound.set_playing_handle(0);
            }
        }
        self.afterburners_on = enable;
    }

    pub(super) fn get_producer_location(&mut self, ai: Option<&mut UnitAiStateLoan<'_, '_>>) {
        if self.producer_location.position().is_some() {
            return;
        }
        let Some(producer_id) = self.with_object(|guard| guard.get_producer_id()) else {
            return;
        };

        let mut allow_air_loco = true;
        let mut has_parking_place = false;

        let producer_found = crate::object::registry::OBJECT_REGISTRY
            .with_object(producer_id, |air_guard| {
                let p = air_guard.get_position();
                self.producer_location.remember([p.x, p.y, p.z]);
                air_guard.with_parking_place_behavior(|pp| {
                    has_parking_place = true;
                    if pp.has_reserved_space(self.object_id) {
                        allow_air_loco = false;
                    }
                });
            })
            .is_some();
        if !producer_found {
            if let Some(pos) = self.with_object(|obj_guard| *obj_guard.get_position()) {
                self.producer_location.remember([pos.x, pos.y, pos.z]);
                allow_air_loco = true;
            }
        }

        if !has_parking_place {
            allow_air_loco = true;
        }
        self.set_allow_air_loco(allow_air_loco);
        if let Some(ai) = ai {
            let _ = if allow_air_loco {
                ai.choose_locomotor_set(LocomotorSetType::Normal)
            } else {
                ai.choose_locomotor_set(LocomotorSetType::Taxiing)
            };
        }
    }

    pub fn notify_victim_is_dead(&mut self) {
        if self.data().needs_runway {
            self.return_to_base_frame = TheGameLogic::get_frame();
        }
    }

    pub fn update(&mut self) {
        self.update_with_moving_or_waiting(None);
    }

    fn update_with_moving_or_waiting(&mut self, moving_or_waiting: Option<bool>) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.afterburner_sound.event_name.is_empty() {
            self.init_afterburner_sound();
        }
        self.get_producer_location(None);

        let now = TheGameLogic::get_frame();
        if self.attack_loco_expire_frame != 0 && now >= self.attack_loco_expire_frame {
            self.attack_loco_expire_frame = 0;
        }
        if self.attackers_miss_expire_frame != 0 && now >= self.attackers_miss_expire_frame {
            self.attackers_miss_expire_frame = 0;
        }
        if self.untargetable_expire_frame != 0 && now >= self.untargetable_expire_frame {
            self.untargetable_expire_frame = 0;
        }

        // Snapshot attack status, then apply expire timers on self.
        if self
            .with_object(|guard| {
                guard.test_status(crate::common::ObjectStatusTypes::OBJECT_STATUS_IS_ATTACKING)
            })
            .unwrap_or(false)
        {
            let attack_loco_persist_time = self.data().attack_loco_persist_time;
            let attackers_miss_persist_time = self.data().attackers_miss_persist_time;
            self.attack_loco_expire_frame = now.saturating_add(attack_loco_persist_time);
            self.attackers_miss_expire_frame = now.saturating_add(attackers_miss_persist_time);
        }

        let mut min_height = self.data().min_height;
        if let Some(producer_id) = self.with_object(|guard| guard.get_producer_id()) {
            if producer_id != INVALID_ID {
                let _ = OBJECT_REGISTRY.with_object(producer_id, |air_guard| {
                    air_guard.with_parking_place_behavior(|pp| {
                        min_height += pp.get_landing_deck_height_offset();
                    });
                });
            }
        }

        let state_active = self.state_machine.state.is_some();
        let allow_air_loco = self.get_flag(JetFlag::AllowAirLoco);
        let takeoff = self.get_flag(JetFlag::TakeoffInProgress);
        let landing = self.get_flag(JetFlag::LandingInProgress);
        let engines_on = self.engines_on;

        let engine_decision = self.with_object_mut(|guard| {
            if let Some(drawable) = guard.get_drawable() {
                let need_min_height = state_active
                    || !guard.is_above_terrain()
                    || !allow_air_loco
                    || guard.test_status(crate::common::ObjectStatusTypes::DeckHeightOffset);
                if need_min_height {
                    let height = if guard.is_above_terrain() {
                        guard.get_height_above_terrain()
                    } else {
                        0.0
                    };
                    if height < min_height {
                        let offset = Matrix3D::from_translation(glam::Vec3::new(
                            0.0,
                            0.0,
                            min_height - height,
                        ));
                        drawable.set_instance_matrix(Some(&offset));
                    } else {
                        drawable.set_instance_matrix(None);
                    }
                } else {
                    drawable.set_instance_matrix(None);
                }
            }

            if let Some(physics) = guard.get_physics() {
                if let Ok(phys_guard) = physics.access() {
                    let speed = phys_guard.get_velocity().length();
                    // C++ JetAIUpdate::update only drives JETEXHAUST from velocity
                    // (JetAIUpdate.cpp:1944-1948). Afterburner is takeoff-window only.
                    if speed > 0.0 && allow_air_loco {
                        guard.set_model_condition_state(ModelConditionFlags::JETEXHAUST);
                    } else {
                        guard.clear_model_condition_state(ModelConditionFlags::JETEXHAUST);
                    }
                }
            }

            let mut engine_toggle = None;
            if !guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad)
                && let Some(drawable) = guard.get_drawable()
            {
                // JetAIUpdate.cpp:1979–2004 reads inherited movement and waiting.
                // During an installed UnitAI update that runtime is already borrowed.
                let should_enable = takeoff
                    || landing
                    || guard.is_significantly_above_terrain()
                    || moving_or_waiting.unwrap_or_else(|| {
                        guard.is_moving()
                            || guard
                                .get_ai_update_interface()
                                .and_then(|ai| {
                                    ai.lock()
                                        .ok()
                                        .map(|ai_guard| ai_guard.is_waiting_for_path())
                                })
                                .unwrap_or(false)
                    });
                if should_enable && !engines_on {
                    engine_toggle = Some((drawable, true));
                } else if !should_enable && engines_on {
                    engine_toggle = Some((drawable, false));
                }
            }

            engine_toggle
        });

        if let Some((drawable, enable)) = engine_decision.flatten() {
            // Restarting sound reads the Drawable's owning Object. The pose
            // and engine decision are complete, so no Object guard spans it.
            if let Ok(mut drawable) = drawable.write() {
                drawable.enable_ambient_sound_from_script(enable);
            }
            self.engines_on = enable;
        }

        // C++ JetAIUpdate.cpp:1862 calls pruneDeadTargeters only in the
        // out-of-special-reload-ammo branch, not on every update.
        self.position_lockon();
    }
}
