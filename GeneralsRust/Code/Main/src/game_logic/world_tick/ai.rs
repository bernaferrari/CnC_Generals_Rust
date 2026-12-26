//! Host tick `impl GameLogic` — `ai`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
impl GameLogic {
    /// Advance the movement state before doLocomotor observes or patches its path.
    pub(in super::super) fn tick_host_pre_locomotor_movement_states(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &object_id in object_ids {
            let Some(object) = self.objects.get_mut(&object_id) else {
                continue;
            };
            if object.unit_ai_runtime.linked_waypoint().is_some() {
                let done = self.tick_linked_aircraft_waypoint(object_id, effects);
                self.carry_on("tick_linked_aircraft_waypoint", done)?;
            } else if object.has_active_selected_follow_path() {
                let done = self.tick_selected_ground_follow_path(object_id, effects);
                self.carry_on("tick_selected_ground_follow_path", done)?;
            } else {
                let ready = !object.has_temporary_ai_move()
                    && !object.waiting_for_path
                    && !object.movement.path.is_empty();
                object.unit_ai_runtime.update_tighten_path_check(ready);
                self.update_tighten_blocked_path(object_id);
            }
        }
        Ok(())
    }

    /// AIMoveAndTightenState::computePath owns one retry when blocked and stuck.
    /// This is a path request, not a new move order or a locomotor patch.
    fn update_tighten_blocked_path(&mut self, object_id: ObjectId) {
        let decision = self.objects.get_mut(&object_id).and_then(|object| {
            if object.has_temporary_ai_move()
                || object.waiting_for_path
                || !object.is_blocked_and_stuck
            {
                return None;
            }
            let destination = object.requested_destination?;
            object
                .unit_ai_runtime
                .take_tighten_repath()
                .map(|retry| (retry, destination))
        });
        let Some((retry, destination)) = decision else {
            return;
        };
        if !retry {
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.set_ai_root_state_from_result(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            return;
        }
        let queue_now = self.objects.get_mut(&object_id).is_some_and(|object| {
            object.begin_request_move_path(destination, self.frame) && object.waiting_for_path
        });
        self.resolve_installed_path_layers(object_id);
        if queue_now && !self.try_install_flying_quick_path(object_id, destination) {
            self.queue_initialized_path_request(object_id);
        }
    }

    /// AIUpdate checks this actor's retry after its state update, before the
    /// derived dozer update and the later match-wide pathfinder drain.
    pub(in crate::game_logic) fn update_owned_path_retry(&mut self, object_id: ObjectId) {
        let due = self
            .objects
            .get_mut(&object_id)
            .is_some_and(|object| object.consume_due_path_retry(self.frame));
        if due {
            self.requeue_expired_path_request(object_id);
        }
    }

    #[cfg(test)]
    pub(crate) fn update_ai(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|this| {
            this.update_ai_with_effects(
                object_ids,
                dt,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
        })
    }

    pub(crate) fn update_ai_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::ai_decisions::*;
        self.flush_countermeasure_flare_spawns_with_effects(presentation_effects);
        {
            self.update_countermeasure_flare_objects_with_effects(presentation_effects);
        }

        let current_time = self.frame as f32 * LOGIC_FRAME_TIMESTEP; // Convert frame to seconds
        let game_phase = GamePhase::from_time(current_time);
        // Campaign maps place thousands of decorative props. Skip AI for
        // non-combat, non-structure objects so frame cost stays reasonable.
        let dense_world = self.objects.registered_len() > 400;

        // BattlePlan pack/unpack door (AnimationTime 7000ms → 210 frames).
        let done = self.tick_battle_plan_door_with_effects(presentation_effects);
        self.carry_on("tick_battle_plan_door_with_effects", done)?;
        // C++ ActiveBody.cpp:574-581 Player::setAttackedBy for PLAYER_ATTACKED_BY.

        #[cfg(feature = "game_client")]
        let fx_player = self.local_player_id();
        let auto_heal_scan_due =
            crate::game_logic::host_usa_pilot::auto_find_healing_scan_frame(self.frame);
        let enable_repulsors = self.enable_repulsors;
        let mut falls = Vec::new();
        // First pass: Dispatch object AI through the existing state machine.
        for &object_id in object_ids {
            // Advance local update timers. DISABLED_HACKED/EMP expire in
            // the separate end-of-frame disabled-status phase.
            let mut topple_kill = false;
            let mut final_death_destroy = false;
            let mut lifetime_kill = false;
            let mut poison_kill = false;
            let mut ai_dead_entered_this_tick = false;
            let mut pending_stump: Option<(String, glam::Vec3, f32, bool)> = None;
            let mut disguise_halfpoint: Option<(glam::Vec3, bool, bool)> = None;
            let mut missile_idle_audio: Option<(Option<String>, bool, Option<String>, glam::Vec3)> =
                None;
            let mut fire_weapon_power_shot = false;
            let Some(mut obj) = self.objects.get_mut(&object_id) else {
                continue;
            };
            let active_topple = obj.topple_data.as_ref().is_some_and(|td| {
                td.state != crate::game_logic::host_topple::HostToppleState::Upright
                    || (td.ash > 0. && td.ash < 1.)
                    || !td.pending_stump_name.is_empty()
                    || !td.pending_topple_fx.is_empty()
            });
            // Fast-skip completely inert live objects (static props, upright
            // trees, rocks, idle non-combat buildings) that carry no weapons,
            // active timers, lifecycle/death/topple hooks, or AI state work.
            if obj.is_kind_of(KindOf::Immobile)
                && obj.weapon.is_none()
                && obj.secondary_weapon.is_none()
                && obj.tertiary_weapon.is_none()
                && matches!(obj.ai_state(), AIState::Idle)
                && obj.is_alive()
                && !auto_heal_scan_due
                && obj.thing().template.native_lifecycle_definitions.is_some()
                && obj.thing().template.has_missile_launcher_behavior == Some(false)
                && obj.thing().template.pilot_find_vehicle.is_none()
                && (u8::from(obj.native_lifecycle.is_some())
                    | u8::from(obj.missile_launcher_building.is_some())
                    | u8::from(active_topple)
                    | u8::from(obj.structure_collapse_data.is_some())
                    | u8::from(obj.structure_topple_data.is_some())
                    | u8::from(obj.slow_death.is_some())
                    | u8::from(obj.jet_slow_death.is_some())
                    | u8::from(obj.helicopter_slow_death.is_some())
                    | u8::from(obj.height_die.is_some())
                    | u8::from(obj.lifetime_update.is_some())
                    | u8::from(obj.poisoned_behavior.is_some())
                    | u8::from(obj.defection_helper.is_some())
                    | u8::from(obj.fire_weapon_power.is_some())
                    | u8::from(obj.crate_created.is_some())
                    | u8::from(obj.bone_fx_damage.is_some())
                    | u8::from(obj.death_effects.pending_death_fx.is_some())
                    | u8::from(obj.death_effects.pending_death_audio.is_some())
                    | u8::from(obj.native_die_runtime.pending_create.is_some()))
                    == 0
                && (u8::from(obj.weapon_bonus_frenzy)
                    | u8::from(obj.status.faerie_fire)
                    | u8::from(obj.status.eject_invulnerable)
                    | u8::from(obj.status.disabled_subdued)
                    | u8::from(obj.status.repulsor)
                    | u8::from(obj.status.rappelling)
                    | u8::from(obj.dozer_tasks.primary.control.initialized)
                    | u8::from(obj.unit_ai_runtime.machine().idle_initialized)
                    | u8::from(obj.idle_mood_reset_pending))
                    == 0
                && (obj.frame_to_force_reload
                    | obj.continuous_fire_coast_until_frame
                    | obj.status.spy_vision_disabled_until_frame
                    | obj.status.disguise_transition_frames
                    | obj.queue_for_path_frame)
                    == 0
                && obj.death_effects.pending_transition_damage_fx.is_empty()
                && obj.temporary_weapon_runtime.damaged.is_empty()
                && obj.death_effects.pending_create_object_die_spawns.is_empty()
                && obj.status_damage_tracked.is_empty()
                && !obj.is_parachuting()
                && !obj.ai_death_pending()
                && !obj.has_temporary_ai_move()
                && !obj.face_active()
                && !obj.is_hunting()
                && !obj.dozer_tasks.requests.iter().any(|r| r.target.is_some())
                && (!enable_repulsors || !obj.is_kind_of(KindOf::CanBeRepulsed))
                && obj.thing().template.matches_name(&obj.template_name)
            {
                obj.tick_terrain_decal_fade();
                obj.tick_selection_flash();
                continue;
            }
            // Resolve `LegacyTemplateTraits` ONCE per object per frame instead
            // of repeating `memcmp` across height-die, lifetime, and missile-launcher
            // checks on every static prop and unit.
            let (
                traits_matched,
                traits_has_height_die,
                traits_has_lifetime,
                traits_has_missile_launcher,
                has_ml_behavior_false,
            ) = {
                let tmpl = obj.get_template();
                let ml_false = tmpl.has_missile_launcher_behavior == Some(false);
                match tmpl.legacy_traits_for_name(&obj.template_name) {
                    Some(traits) => (
                        true,
                        traits.height_die.is_some(),
                        traits.lifetime_msec_range.is_some(),
                        traits.missile_launcher.is_some(),
                        ml_false,
                    ),
                    None => (false, false, false, false, ml_false),
                }
            };
            // Pre-compute rare read-only inputs that borrow `&self` only when
            // the object actually carries those modules.
            let needs_height_die = obj.native_lifecycle.is_none()
                && (obj.height_die.is_some()
                    || (obj.thing().template.native_lifecycle_definitions.is_none()
                        && if traits_matched {
                            traits_has_height_die
                        } else {
                            obj.legacy_height_die_ini().is_some()
                        }));
            let frenzy_expired = obj.weapon_bonus_frenzy
                && obj.weapon_bonus_frenzy_until_frame > 0
                && self.frame >= obj.weapon_bonus_frenzy_until_frame;
            let needs_defection_fx = obj
                .defection_helper
                .as_ref()
                .is_some_and(|helper| helper.undetected_defector && helper.do_defector_fx);
            let mut height_die_terrain = None;
            let mut defection_fx_available = false;
            if needs_height_die || frenzy_expired || needs_defection_fx {
                let _ = obj;
                if needs_height_die || needs_defection_fx {
                    if let Some(object) = self.objects.get(&object_id) {
                        if needs_height_die {
                            let ini = object.legacy_height_die_ini();
                            let terrain = self.height_die_terrain_at(
                                object.get_position(),
                                ini,
                                object.ground_height,
                            );
                            height_die_terrain = Some((terrain, ini));
                        }
                        if needs_defection_fx {
                            defection_fx_available =
                                self.receiving_drawable_available(object, presentation_effects);
                        }
                    }
                }
                if frenzy_expired {
                    self.set_owned_frenzy_bonus(object_id, None, 0);
                }
                let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                    continue;
                };
                obj = reborrowed;
            }
            {
                // CPP Drawable.cpp:1174-1204 advances opacity once per frame.
                obj.tick_terrain_decal_fade();
                if let Some(td) = obj.topple_data.as_mut() {
                    if let Some(name) = td.take_pending_stump_name() {
                        let burned = td.burned_at_topple;
                        pending_stump = Some((name, obj.get_position(), obj.get_orientation(), burned));
                    }
                }
                obj.tick_selection_flash();
                obj.tick_faerie_fire(self.frame);
                obj.tick_status_damage(self.frame);
                obj.tick_eject_invulnerable(self.frame);
                let defection_flash = if obj.defection_helper.is_some() {
                    obj.tick_defection_helper(self.frame, defection_fx_available)
                } else {
                    None
                };
                // Snapshot FireWeaponPower residual before further mut uses.
                let fwp_shot = obj.fire_weapon_power.as_ref().and_then(|req| {
                    if req.shots_remaining == 0 {
                        None
                    } else if req.has_location {
                        Some((req.target_x, req.target_z, true))
                    } else {
                        let p = obj.get_position();
                        Some((p.x, p.z, false))
                    }
                });
                if let Some((tx, tz, _has_loc)) = fwp_shot {
                    obj.target_location = Some(glam::Vec3::new(tx, 0.0, tz));
                    fire_weapon_power_shot = true;
                    if let Some(req) = obj.fire_weapon_power.as_mut() {
                        req.shots_remaining = req.shots_remaining.saturating_sub(1);
                        if req.shots_remaining == 0 {
                            obj.fire_weapon_power = None;
                        }
                    }
                }
                if defection_flash.is_some() || fire_weapon_power_shot {
                    let _ = obj;
                    if let Some(flash) = defection_flash {
                        self.present_defection_flash(object_id, flash);
                    }
                    if fire_weapon_power_shot {
                        self.unit_command_set_ai_state_with_effects(
                            object_id,
                            crate::game_logic::AIState::Attacking,
                            presentation_effects,
                        )?;
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = reborrowed;
                }
                // CPP PoisonedBehavior owns its timer on this Object. Movement
                // authority only changes pose ownership; its diagnostic shadow
                // does not schedule or apply another poison pulse.
                let poison_damage = if obj.poisoned_behavior.is_some() {
                    obj.tick_poisoned_behavior(self.frame)
                } else {
                    None
                };
                if let Some((dot, death_ty)) = poison_damage {
                    let _ = obj;
                    poison_kill = self.apply_settled_damage_owned_with_effects(
                        object_id,
                        dot,
                        None,
                        crate::game_logic::combat::DamageType::Unresistable,
                        death_ty,
                        Some(crate::game_logic::host_poisoned_behavior::poison_dot_fx_override()),
                        presentation_effects,
                    )?;
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = reborrowed;
                }
                // CPP LifetimeUpdate::update calls Object::kill at this point,
                // then sleeps forever. End the module/Object loan before the
                // receiving Body dispatch; its immediate callbacks can reenter.
                let lifetime_due = if obj.native_lifecycle.is_some()
                    || (obj.lifetime_update.is_none()
                        && (obj.thing().template.native_lifecycle_definitions.is_some()
                            || (traits_matched && !traits_has_lifetime)))
                {
                    false
                } else {
                    obj.tick_lifetime_update_with_hulk_override(
                        self.frame,
                        self.native_hulk_max_lifetime_override,
                    )
                };
                let has_native_lifecycle = obj.native_lifecycle.is_some();
                if has_native_lifecycle || lifetime_due {
                    let _ = obj;
                    if has_native_lifecycle {
                        let done = self.tick_native_lifecycle_with_effects(object_id, presentation_effects);
                        self.carry_on("tick_native_lifecycle_with_effects", done)?;
                    }
                    if lifetime_due {
                        lifetime_kill = self
                            .apply_owned_kill_with_effects(
                                object_id,
                                crate::game_logic::combat::DamageType::Unresistable,
                                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                                presentation_effects,
                            )?
                            .is_some_and(|result| result.destroyed());
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = reborrowed;
                }
                let maybe_missile_launcher = !obj.status.under_construction
                    && (obj.missile_launcher_building.is_some()
                        || !(has_ml_behavior_false && traits_matched && !traits_has_missile_launcher)
                            && obj.missile_launcher_ini().is_some());
                #[cfg(feature = "game_client")]
                let needs_fx_env = active_topple
                    || obj.structure_collapse_data.is_some()
                    || maybe_missile_launcher;
                #[cfg(feature = "game_client")]
                let fx_operation_environment = if needs_fx_env {
                    let _ = obj;
                    let env = Some(self.observe_object_fx_environment_for(object_id));
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = reborrowed;
                    env
                } else {
                    None
                };
                // C++ MissileLauncherBuildingUpdate::update (ready-frame door SM).
                let ml_pos = obj.get_position();
                #[cfg(feature = "game_client")]
                let (play, stop) = if let Some(fx_operation_environment) =
                    fx_operation_environment.as_ref()
                {
                    Self::with_object_fx_services(
                        &mut self.session_view,
                        &mut self.queued_audio_events,
                        fx_player,
                        self.world_services.shroud(),
                        presentation_effects,
                        &fx_operation_environment,
                        self.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.logic_random,
                        |view| {
                            let shroud = self.world_services.shroud();
                            let mut dispatch = |name: &str, object: &Object, at_object: bool| {
                                Self::dispatch_object_phase_fx_with_view(
                                    name, object, at_object, fx_player, shroud, view,
                                );
                            };
                            obj.tick_missile_launcher_building_with_fx(self.frame, &mut dispatch)
                        },
                    )
                } else {
                    (None, false)
                };
                #[cfg(not(feature = "game_client"))]
                let (play, stop) = if maybe_missile_launcher {
                    obj.tick_missile_launcher_building(self.frame)
                } else {
                    (None, false)
                };
                if play.is_some() || stop {
                    let stop_name = obj
                        .missile_launcher_building
                        .as_ref()
                        .and_then(|d| d.ini.open_idle_audio.clone());
                    missile_idle_audio = Some((play, stop, stop_name, ml_pos));
                }
                let was_subdued = obj.status.disabled_subdued;
                obj.tick_continuous_fire_coast(
                    self.frame,
                    &mut self.combat_system.fire_sound_loop_events,
                    &mut self.health_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                // ActiveBody::onSubdualChange clears the aggregate disabled
                // edge only when subdual was the last disable reason.
                let reenabled_from_subdual =
                    was_subdued && !obj.status.disabled_subdued && !obj.has_disabled_type();
                obj.tick_repulsor_status(self.frame);
                {
                    obj.tick_force_reload_when_idle(self.frame);
                }
                let firing_coast_due = obj.continuous_fire_coast_until_frame != 0
                    && self.frame > obj.continuous_fire_coast_until_frame;
                let has_weapons = obj.weapon.is_some()
                    || obj.secondary_weapon.is_some()
                    || obj.tertiary_weapon.is_some();
                // `refresh_weapon_fire_status_at_frame` only reads `rates` on the
                // legacy non-frame-clock fallback without a native weapon rule.
                let needs_legacy_weapon_rates = has_weapons
                    && obj
                        .weapon_slot(obj.active_weapon_slot)
                        .is_some_and(|weapon| !weapon.frame_clock_active)
                    && obj
                        .selected_native_weapon_rule(obj.active_weapon_slot)
                        .is_none();
                let rates = if reenabled_from_subdual
                    || firing_coast_due
                    || needs_legacy_weapon_rates
                {
                    let _ = obj;
                    if reenabled_from_subdual {
                        self.admit_host_radar_disabled_edges(object_id);
                        self.admit_owned_producer_energy_edge(object_id, false);
                    }
                    if firing_coast_due {
                        self.tick_owned_firing_tracker_coast(object_id);
                    }
                    let rates = if needs_legacy_weapon_rates {
                        let Some(object) = self.objects.get(&object_id) else {
                            continue;
                        };
                        Some(self.receiving_weapon_rates_of_fire(object))
                    } else {
                        None
                    };
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = reborrowed;
                    rates
                } else {
                    None
                };
                #[cfg(not(feature = "game_client"))]
                let topple_viewer = self.local_player_id();
                // C++ ObjectWeaponStatusHelper every-frame getStatus:
                // refill auto-reload clips and flip READY when ClipReloadTime elapses.
                if let Some(rates) = rates {
                    obj.refresh_weapon_fire_status_at_frame(self.frame, &rates);
                } else if has_weapons {
                    obj.refresh_weapon_fire_status_at_frame(self.frame, &[1.0; 3]);
                }
                obj.tick_spy_vision_disabled(self.frame);
                if obj.tick_disguise_transition() {
                    // changeVisualDisguise constructs a replacement Drawable.
                    let visual_template = if obj.status.disguised {
                        obj.disguise.shown_template
                            .as_deref()
                            .and_then(|name| self.templates.get(name))
                    } else {
                        None
                    }
                    .unwrap_or_else(|| obj.get_template());
                    obj.drawable_instance_scale =
                        crate::assets::mesh_asset_resolve::mesh_scale_from_template(
                            visual_template,
                        );

                    self.bomb_truck_disguise.record_transition_halfpoint();
                    disguise_halfpoint = Some((
                        obj.get_position(),
                        obj.status.disguise_transitioning_to,
                        obj.target.is_some(),
                    ));
                }
                if disguise_halfpoint.is_some_and(|(_, gaining, _)| !gaining) {
                    let _ = obj;
                    self.refresh_sub_objects_after_disguise(object_id);
                    let Some(revealed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    obj = revealed;
                }
                if let Some(td) = obj.topple_data.as_mut() {
                    td.ash = generals_sim::environment::landscape::crumble(td.ash);
                }
                // Advance the receiving object's topple state before height death.
                if obj.topple_data.is_some() {
                    if self.motion_rules.enhanced() && obj.is_kind_of(KindOf::Shrubbery) {
                        if let Some(fall) = crate::game_logic::falling_tree::Sweep::from_object(
                            obj, self.ground_surface.as_ref(), self.frame,
                        ) {
                            fall.advance_object(self, &mut falls);
                            let Some(current) = self.objects.get_mut(&object_id) else { continue };
                            obj = current;
                        }
                    }
                    // Enhanced: a toppled prop lies where it fell instead of
                    // dying on landing. The choice is saved with the topple.
                    if self.motion_rules.enhanced()
                        && let Some(td) = obj.topple_data.as_mut()
                        && td.state == crate::game_logic::host_topple::HostToppleState::Falling
                    {
                        td.kill_when_toppled = false;
                    }
                    #[cfg(feature = "game_client")]
                    {
                        topple_kill = if let Some(fx_operation_environment) =
                            fx_operation_environment.as_ref()
                        {
                            Self::with_object_fx_services(
                                &mut self.session_view,
                                &mut self.queued_audio_events,
                                fx_player,
                                self.world_services.shroud(),
                                presentation_effects,
                                fx_operation_environment,
                                self.world_services.terrain(),
                                &self.pathfinding_system.grid,
                                &self.logic_random,
                                |view| {
                                    let shroud = self.world_services.shroud();
                                    let mut dispatch =
                                        |name: &str, object: &Object, at_object: bool| {
                                            Self::dispatch_object_phase_fx_with_view(
                                                name, object, at_object, fx_player, shroud, view,
                                            );
                                        };
                                    obj.tick_topple_with_fx(&mut dispatch)
                                },
                            )
                        } else {
                            false
                        };
                    }
                    #[cfg(not(feature = "game_client"))]
                    {
                        let mut dispatch = |name: &str, object: &Object, at_object: bool| {
                            crate::game_logic::host_fx_list_dispatch::queue_detached_phase_fx(
                                name,
                                object,
                                at_object,
                                topple_viewer,
                                self.world_services.shroud(),
                                &self.world_services.common().ini.fx_list,
                                &mut self.queued_audio_events,
                            );
                        };
                        topple_kill = obj.tick_topple_with_fx(&mut dispatch);
                    }
                    if let Some(td) = obj.topple_data.as_mut() {
                        if let Some(name) = td.take_pending_stump_name() {
                            let burned = td.burned_at_topple;
                            pending_stump =
                                Some((name, obj.get_position(), obj.get_orientation(), burned));
                        }
                    }
                }
                // C++ StructureToppleUpdate::update (buildings).
                // C++ HeightDieUpdate (bombs/missiles).
                // Apply the receiving object's height-death result.
                if !topple_kill
                    && let Some((terrain, ini)) = height_die_terrain
                    && obj.height_die_due(self.frame, terrain, ini)
                {
                    // Restored legacy HeightDie uses the same armed payload
                    // as an authored module or a direct collision.
                    let birth = (obj.visual_object_generation, self.visual_world_epoch);
                    let _ = obj;
                    if self.objects.neutron_missile_flight(object_id).is_some() {
                        let done = self.detonate_strike_missile(object_id, presentation_effects);
                        self.carry_on("detonate_strike_missile", done)?;
                        if !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                            continue;
                        }
                    }
                    let Some(current) = self.objects.get_mut(&object_id) else { continue };
                    obj = current;
                    obj.finish_height_die(self.frame);
                    topple_kill = true;
                }
                // JetSlowDeathBehavior::update extends the base update in the same slot.
                if !topple_kill && obj.jet_slow_death.as_ref().is_some_and(|jet| jet.is_active()) {
                    if obj.native_die_runtime.slow_death.is_some() {
                        let birth = (obj.visual_object_generation, self.visual_world_epoch);
                        let _ = obj;
                        let done = self.tick_authored_jet_slow_death(object_id, presentation_effects)?;
                        if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                            continue;
                        }
                        let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                            continue;
                        };
                        obj = reborrowed;
                    } else {
                        let pos = obj.get_position();
                        let ori = obj.get_orientation();
                        let tick = obj.jet_slow_death.as_mut().map(|jet| {
                            let (dy, d_roll, done) = jet.tick(self.frame, pos.y.max(0.0));
                            let event = jet.take_pending_effects();
                            (dy, d_roll, done, event)
                        });
                        if let Some((dy, d_roll, done, event)) = tick {
                            let mut position = pos;
                            position.y = (position.y + dy).max(0.0);
                            let _ = obj;
                            if !self.set_owned_object_position_with_effects(object_id, position, self.frame, presentation_effects) {
                                continue;
                            }
                            let Some(reborrowed) = self.objects.get_mut(&object_id) else { continue };
                            reborrowed.set_orientation_with_effects(ori + d_roll, &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory));
                            reborrowed.apply_jet_death_phase(event);
                            topple_kill = done;
                            final_death_destroy = done;
                            obj = reborrowed;
                        }
                    }
                }
                if !topple_kill
                    && obj.native_die_runtime.slow_death.is_some_and(|state| state.helicopter.is_some())
                {
                    let birth = (obj.visual_object_generation, self.visual_world_epoch);
                    let _ = obj;
                    let done = self.tick_authored_helicopter_slow_death(object_id, presentation_effects)?;
                    if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                        continue;
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else { continue };
                    obj = reborrowed;
                }
                {
                    // C++ HelicopterSlowDeathBehavior.
                    if !topple_kill
                        && obj
                            .helicopter_slow_death
                            .as_ref()
                            .map(|h| h.is_active())
                            .unwrap_or(false)
                    {
                        let pos = obj.get_position();
                        let ori = obj.get_orientation();
                        let birth = obj.visual_object_generation;
                        let tick = obj.helicopter_slow_death.as_mut().map(|helicopter| {
                            let (dx, dy, dz, dori, done, _) = helicopter.tick(self.frame, pos.y.max(0.0));
                            let event = helicopter.take_pending_effects();
                            (dx, dy, dz, dori, done, event)
                        });
                        if let Some((dx, dy, dz, dori, done, mut event)) = tick {
                            let epoch = self.visual_world_epoch;
                            let position = glam::Vec3::new(pos.x + dx, (pos.y + dy).max(0.0), pos.z + dz);
                            let _ = obj;
                            if !self.set_owned_object_position_with_effects(object_id, position, self.frame, presentation_effects) {
                                continue;
                            }
                            let Some(reborrowed) = self.objects.get_mut(&object_id) else { continue };
                            reborrowed.set_orientation_with_effects(ori + dori, &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory));
                            let reborrowed = if std::mem::take(&mut event.held) {
                                self.set_owned_passenger_held(object_id, true, presentation_effects);
                                if !self.spawn_identity_matches(object_id, birth, epoch) {
                                    continue;
                                }
                                let Some(r) = self.objects.get_mut(&object_id) else { continue };
                                r
                            } else {
                                reborrowed
                            };
                            reborrowed.apply_heli_death_phase(event);
                            topple_kill = done;
                            final_death_destroy = done;
                            obj = reborrowed;
                        }
                    }
                }
                let ordinary_death_active = !topple_kill
                    && obj.native_die_runtime.slow_death.is_none_or(|state| {
                        obj.jet_slow_death.is_none() && state.helicopter.is_none()
                    })
                    && obj.slow_death.as_ref().is_some_and(|timer| timer.is_active());
                if ordinary_death_active && obj.native_die_runtime.slow_death.is_some() {
                    let birth = (obj.visual_object_generation, self.visual_world_epoch);
                    let _ = obj;
                    let done = self.tick_authored_slow_death_base(
                        object_id, presentation_effects,
                    )?;
                    if done || !self.spawn_identity_matches(object_id, birth.0, birth.1) {
                        continue;
                    }
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else { continue };
                    obj = reborrowed;
                } else if ordinary_death_active {
                    topple_kill = obj.tick_slow_death(self.frame);
                    final_death_destroy = topple_kill;
                }
                // Optional movement authority advances the animation; DONE never deletes.
                if !topple_kill && obj.structure_collapse_data.is_some() {
                    let collapse_birth = (obj.visual_object_generation, self.visual_world_epoch);
                    let mut collapse_phase_ocls = Vec::new();
                    #[cfg(feature = "game_client")]
                    let completed = Self::with_object_fx_services(
                        &mut self.session_view,
                        &mut self.queued_audio_events,
                        fx_player,
                        self.world_services.shroud(),
                        presentation_effects,
                        fx_operation_environment
                            .as_ref()
                            .expect("collapse requires an FX environment"),
                        self.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.logic_random,
                        |view| {
                            let shroud = self.world_services.shroud();
                            let logic_random = view.logic_random;
                            let mut dispatch =
                                |name: &str, object: &Object, at_object: bool| {
                                    Self::dispatch_object_phase_fx_with_view(
                                        name, object, at_object, fx_player, shroud, view,
                                    );
                                };
                            let completed = obj.tick_structure_collapse_with_fx(
                                self.frame,
                                &mut dispatch,
                                logic_random,
                            );
                            collapse_phase_ocls = obj
                                .structure_collapse_data
                                .as_mut()
                                .map(|data| data.take_pending_phase_ocl())
                                .unwrap_or_default();
                            completed
                        },
                    );
                    #[cfg(not(feature = "game_client"))]
                    let completed = {
                        let completed = obj.tick_structure_collapse(self.frame, &self.logic_random);
                        collapse_phase_ocls = obj
                            .structure_collapse_data
                            .as_mut()
                            .map(|data| data.take_pending_phase_ocl())
                            .unwrap_or_default();
                        completed
                    };
                    // Enhanced: release the footprint as rubble once the
                    // building starts to come down, not when it is removed.
                    if self.motion_rules.enhanced()
                        && let Some(data) = obj.structure_collapse_data.as_mut()
                        && data.state == crate::game_logic::host_structure_collapse::HostStructureCollapseState::Collapsing
                        && !data.nav_released
                    {
                        data.nav_released = true;
                        let _ = obj;
                        let fall_dir = self.collapse_fall_direction(object_id);
                        if let Some(data) = self
                            .objects
                            .get_mut(&object_id)
                            .and_then(|o| o.structure_collapse_data.as_mut())
                        {
                            data.fall_dir = fall_dir;
                        }
                        self.release_collapsing_footprint(object_id);
                        let done = self.drop_structure(object_id, fall_dir.unwrap_or_default().into(), presentation_effects);
                        self.carry_on("drop_structure", done)?;
                        if !self.spawn_identity_matches(object_id, collapse_birth.0, collapse_birth.1) {
                            continue;
                        }
                        let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                            continue;
                        };
                        obj = reborrowed;
                    }
                    if !collapse_phase_ocls.is_empty() {
                        let _ = obj;
                        self.execute_structure_collapse_phase_ocls_with_effects(
                            object_id,
                            collapse_phase_ocls,
                            presentation_effects,
                        );
                        if !self.spawn_identity_matches(object_id, collapse_birth.0, collapse_birth.1) {
                            continue;
                        }
                        let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                            continue;
                        };
                        obj = reborrowed;
                    }
                    if completed {
                        let _ = obj;
                        self.finish_owned_structure_collapse(object_id, presentation_effects);
                        let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                            continue;
                        };
                        obj = reborrowed;
                    }
                }
                // StructureTopple lends this Object only for bounded phases;
                // its original FX/crushing callbacks run on the owner below.
                if pending_stump.is_none() && obj.structure_collapse_data.is_none() {
                    obj.poll_slow_death_phase_fx(self.frame);
                } else {
                    let _ = obj;
                    if let Some((name, pos, ori, burned)) = pending_stump.take() {
                        self.spawn_topple_stump_with_effects(
                            &name,
                            pos,
                            ori,
                            burned,
                            presentation_effects,
                        );
                    }
                    #[cfg(feature = "game_client")]
                    let collapse_fx_env = self
                        .objects
                        .get(&object_id)
                        .is_some_and(|object| object.structure_collapse_data.is_some())
                        .then(|| self.observe_object_fx_environment_for(object_id));
                    let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                        continue;
                    };
                    reborrowed.poll_slow_death_phase_fx(self.frame);
                    let collapse_poll_birth =
                        (reborrowed.visual_object_generation, self.visual_world_epoch);
                    let mut collapse_poll_ocls = Vec::new();
                    #[cfg(feature = "game_client")]
                    if let Some(fx_operation_environment) = collapse_fx_env.as_ref() {
                        let _ = Self::with_object_fx_services(
                            &mut self.session_view,
                            &mut self.queued_audio_events,
                            fx_player,
                            self.world_services.shroud(),
                            presentation_effects,
                            fx_operation_environment,
                            self.world_services.terrain(),
                            &self.pathfinding_system.grid,
                            &self.logic_random,
                            |view| {
                                let shroud = self.world_services.shroud();
                                let logic_random = view.logic_random;
                                let mut dispatch = |name: &str, object: &Object, at_object: bool| {
                                    Self::dispatch_object_phase_fx_with_view(
                                        name, object, at_object, fx_player, shroud, view,
                                    );
                                };
                                reborrowed.poll_structure_collapse_phase_with_fx(
                                    self.frame,
                                    &mut dispatch,
                                    logic_random,
                                );
                                collapse_poll_ocls = reborrowed
                                    .structure_collapse_data
                                    .as_mut()
                                    .map(|data| data.take_pending_phase_ocl())
                                    .unwrap_or_default();
                            },
                        );
                    }
                    #[cfg(not(feature = "game_client"))]
                    {
                        let _ = reborrowed
                            .poll_structure_collapse_phase_fx(self.frame, &self.logic_random);
                        collapse_poll_ocls = reborrowed
                            .structure_collapse_data
                            .as_mut()
                            .map(|data| data.take_pending_phase_ocl())
                            .unwrap_or_default();
                    }
                    if !collapse_poll_ocls.is_empty() {
                        let _ = reborrowed;
                        self.execute_structure_collapse_phase_ocls_with_effects(
                            object_id,
                            collapse_poll_ocls,
                            presentation_effects,
                        );
                        if !self.spawn_identity_matches(
                            object_id,
                            collapse_poll_birth.0,
                            collapse_poll_birth.1,
                        ) {
                            continue;
                        }
                        let Some(reborrowed) = self.objects.get_mut(&object_id) else {
                            continue;
                        };
                        obj = reborrowed;
                    } else {
                        obj = reborrowed;
                    }
                }

                // Fast-check rare death/effect/lifecycle tail passes while we
                // already hold `obj` mutably.
                let has_heli_slow_death = obj.helicopter_slow_death.is_some();
                let has_active_structure_topple = !topple_kill
                    && obj.structure_topple_data.as_ref().is_some_and(|data| {
                        !matches!(
                            data.state,
                            crate::game_logic::host_structure_topple::HostStructureToppleState::Standing
                                | crate::game_logic::host_structure_topple::HostStructureToppleState::Done
                        )
                    });
                let has_temp_weapon_damaged = !obj.temporary_weapon_runtime.damaged.is_empty();
                let has_effects = !obj.death_effects.pending_transition_damage_fx.is_empty()
                    || obj.death_effects.pending_death_fx.is_some()
                    || obj.death_effects.pending_death_audio.is_some();
                let has_bone_fx = obj.bone_fx_damage.is_some();
                let has_create_die = obj.native_die_runtime.pending_create.is_some()
                    || !obj.death_effects.pending_create_object_die_spawns.is_empty();
                let needs_ai_dead_entry =
                    obj.ai_death_pending() && obj.ai_state() != AIState::Dead;

                // Single-borrow fast path for ordinary live objects (static props,
                // structures, idle units with no active death/effect/special states).
                if !final_death_destroy
                    && !has_heli_slow_death
                    && !has_active_structure_topple
                    && !has_temp_weapon_damaged
                    && !has_effects
                    && !has_bone_fx
                    && !has_create_die
                    && !needs_ai_dead_entry
                    && !lifetime_kill
                    && missile_idle_audio.is_none()
                    && disguise_halfpoint.is_none()
                    && !poison_kill
                    && !topple_kill
                    && !obj.is_parachuting()
                    && !obj.status.rappelling
                    && obj.get_template().pilot_find_vehicle.is_none()
                    && !auto_heal_scan_due
                    && (!enable_repulsors || !obj.is_kind_of(KindOf::CanBeRepulsed))
                    && obj.crate_created.is_none()
                    && !(obj.is_hunting()
                        && matches!(obj.ai_state(), AIState::Idle)
                        && obj.target.is_none()
                        && obj.is_alive())
                    && !(matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                        && (obj.unit_ai_runtime.machine().idle_initialized
                            || obj.idle_mood_reset_pending))
                    && matches!(obj.ai_state(), AIState::Idle)
                    && !obj.has_temporary_ai_move()
                    && !obj.face_active()
                    && !obj.dozer_tasks.primary.control.initialized
                    && !obj.dozer_tasks.requests.iter().any(|r| r.target.is_some())
                {
                    let retry_due = obj.consume_due_path_retry(self.frame);
                    let _ = obj;
                    if retry_due {
                        self.requeue_expired_path_request(object_id);
                    }
                    continue;
                }
                let _ = obj;
                // C++ doPhaseStuff(FINAL) runs the FX before the weapon. Drain the
                // FX at this callback boundary, rather than after weapon damage.
                if final_death_destroy {
                    let birth = self.objects.get(&object_id)
                        .map(|object| object.visual_draw_identity_token.clone());
                    let epoch = self.visual_world_epoch;
                    let has_weapon = self.objects.get(&object_id)
                        .and_then(|object| object.slow_death.as_ref())
                        .is_some_and(|slow| slow.weapon_final.is_some());
                    if has_weapon {
                        let fx = self.objects.get_mut(&object_id)
                            .and_then(|object| object.death_effects.pending_death_fx.take());
                        if let Some(fx) = fx {
                            let position = self.objects.get(&object_id)
                                .map(|object| object.get_position())
                                .unwrap_or(Vec3::ZERO);
                            if !self.dispatch_fx_list_at_host_object_with_effects(
                                &fx, object_id, None, presentation_effects,
                            ) {
                                #[cfg(feature = "game_client")]
                                let mut sounds = self.fx_list_sound_names(&fx);
                                #[cfg(not(feature = "game_client"))]
                                let mut sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                                if sounds.is_empty() {
                                    sounds = heli_fx_fallback_sounds(&fx);
                                }
                                for sound in sounds {
                                    self.queue_audio_event(
                                        AudioEventRequest::new(&sound)
                                            .with_object(object_id)
                                            .with_position(position)
                                            .with_priority(190),
                                    );
                                }
                            }
                        }
                        if self.visual_world_epoch != epoch || !self.objects.get(&object_id)
                            .is_some_and(|object| birth.as_ref().is_some_and(|birth|
                                std::sync::Arc::ptr_eq(birth, &object.visual_draw_identity_token)))
                        {
                            continue;
                        }
                        // Take before firing: weapon effects can synchronously re-enter.
                        let weapon = self.objects.get_mut(&object_id)
                            .and_then(|object| object.slow_death.as_mut())
                            .and_then(|slow| slow.weapon_final.take());
                        if let Some(weapon) = weapon {
                            let spec = crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec {
                                module_source_index: 0,
                                weapon_template_name: weapon.clone(),
                                weapon_slot: crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponSlot::Primary,
                            };
                            if !self.weapon_definitions.as_ref().is_some_and(|weapons| weapons.contains_key(&weapon.to_ascii_lowercase()))
                                || self.create_and_fire_temp_weapon_with_effects(object_id, &spec, presentation_effects)?.is_none()
                            {
                                log::error!("SlowDeath FINAL weapon '{weapon}' is not available in the receiving world");
                            }
                            if self.visual_world_epoch != epoch || !self.objects.get(&object_id)
                                .is_some_and(|object| birth.as_ref().is_some_and(|birth|
                                    std::sync::Arc::ptr_eq(birth, &object.visual_draw_identity_token)))
                            {
                                continue;
                            }
                        }
                    }
                }
                if has_heli_slow_death {
                    self.sync_helicopter_attach_particle(object_id);
                }
                if has_active_structure_topple {
                    self.update_owned_structure_topple_with_effects(object_id, presentation_effects)
                        .map_err(generals_sim::GameLogicError::Configuration)?;
                }
                // Reactions ran in the Body callback. Only continuous weapons tick here.
                if has_temp_weapon_damaged
                    || self
                        .objects
                        .get(&object_id)
                        .is_some_and(|object| !object.temporary_weapon_runtime.damaged.is_empty())
                {
                    let done = self.execute_temporary_weapon_continuous_with_effects(object_id, presentation_effects);
                    self.carry_on("execute_temporary_weapon_continuous_with_effects", done)?;
                }
                // C++ TransitionDamageFX + FXListDie → FXList::doFXObj / doFXPos.
                let (transition_evs, death_fx, death_audio, death_audio_stop, death_killer) =
                    if has_effects
                        || final_death_destroy
                        || has_heli_slow_death
                        || has_active_structure_topple
                        || has_temp_weapon_damaged
                    {
                        if let Some(o) = self.objects.get_mut(&object_id) {
                            let te = o.take_pending_transition_damage_fx();
                            let (df, da) = o.take_pending_death_fx_audio();
                            let stop = o.take_pending_death_audio_stop();
                            let killer = o.last_damage_source;
                            (te, df, da, stop, killer)
                        } else {
                            (Vec::new(), None, None, false, None)
                        }
                    } else {
                        (Vec::new(), None, None, false, None)
                    };
                let has_effects =
                    !transition_evs.is_empty() || death_fx.is_some() || death_audio.is_some();
                if has_effects {
                    // Draining the fields above changes neither pose nor Draw state.
                    // Capture both before the first synchronous effect can change
                    // the Object or replace its allocation under the same ID.
                    let (pos, transition_owner_identity) = self
                        .objects
                        .get(&object_id)
                        .map(|object| {
                            (
                                object.get_position(),
                                Some(self.live_draw_playback_identity(object)),
                            )
                        })
                        .unwrap_or((glam::Vec3::ZERO, None));
                    for ev in transition_evs {
                        if let Some(a) = ev.audio_name {
                            self.queue_audio_event(
                                AudioEventRequest::new(&a)
                                    .with_object(object_id)
                                    .with_position(pos)
                                    .with_priority(140),
                            );
                        }
                        if let Some(fx) = ev.fx_name {
                            if !self.dispatch_fx_list_at_host_object_with_effects(
                                &fx,
                                object_id,
                                None,
                                presentation_effects,
                            ) {
                                #[cfg(feature = "game_client")]
                                let sounds = self.fx_list_sound_names(&fx);
                                #[cfg(not(feature = "game_client"))]
                                let sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                                for sound in sounds {
                                    self.queue_audio_event(
                                        AudioEventRequest::new(&sound)
                                            .with_object(object_id)
                                            .with_position(pos)
                                            .with_priority(130),
                                    );
                                }
                            }
                        }
                        for fx in ev.extra_fx_names {
                            let _ = self.dispatch_fx_list_at_host_object_with_effects(
                                &fx,
                                object_id,
                                None,
                                presentation_effects,
                            );
                        }
                        if !ev.ocl_names.is_empty()
                            && let Some(identity) = transition_owner_identity.as_ref()
                        {
                            let ocl = crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent {
                                ocl_names: ev.ocl_names,
                                ocl_locs: ev.ocl_locs,
                                ..Default::default()
                            };
                            self.execute_receiving_transition_damage_fx(
                                object_id,
                                identity,
                                ocl,
                                None,
                                self.frame,
                                self.local_player_id(),
                                presentation_effects,
                            )?;
                        }
                        // A queued OCL can retire and replace its source before
                        // particle retirement or later effects on that actor.
                        if !transition_owner_identity
                            .as_ref()
                            .is_some_and(|expected_identity| {
                                self.objects.get(&object_id).is_some_and(|object| {
                                    self.live_draw_playback_identity(object) == *expected_identity
                                })
                            })
                        {
                            break;
                        }
                        if let Some(old) = ev.clear_old_state {
                            if let Some(cfg) = self
                                .objects
                                .get_mut(&object_id)
                                .and_then(|o| o.transition_damage_fx.as_mut())
                            {
                                for id in cfg.take_attached_ids(old) {
                                    self.combat_particles.deactivate(id, presentation_effects);
                                }
                            }
                        }
                        if !ev.particles.is_empty() {
                            let ids = self.spawn_queued_transition_particles(
                                object_id,
                                &ev.particles,
                                presentation_effects,
                            );
                            if let Some(cfg) = self
                                .objects
                                .get_mut(&object_id)
                                .and_then(|o| o.transition_damage_fx.as_mut())
                            {
                                cfg.store_attached_ids(ev.new_state, ids);
                            }
                        }
                    }
                    // The death callbacks below were drained from the same
                    // incarnation as the transition events. A reentrant OCL may
                    // have retired it and admitted a new object with the same ID.
                    if transition_owner_identity.as_ref().is_some_and(|expected| {
                        !self
                            .objects
                            .get(&object_id)
                            .is_some_and(|object| self.live_draw_playback_identity(object) == *expected)
                    }) {
                        continue;
                    }
                    if let Some(a) = death_audio {
                        let mut req = AudioEventRequest::new(&a)
                            .with_object(object_id)
                            .with_position(pos)
                            .with_priority(200);
                        if death_audio_stop {
                            req = req.stopping();
                        } else if a.contains("DamagedLoop") || a.contains("DeathLoop") {
                            req = req.looping();
                        }
                        self.queue_audio_event(req);
                    }
                    if let Some(fx) = death_fx {
                        if !self.dispatch_fx_list_at_host_object_with_effects(
                            &fx,
                            object_id,
                            death_killer,
                            presentation_effects,
                        ) {
                            #[cfg(feature = "game_client")]
                            let mut sounds = self.fx_list_sound_names(&fx);
                            #[cfg(not(feature = "game_client"))]
                            let mut sounds = crate::game_logic::sound_names_for_fx_list(&fx);
                            if sounds.is_empty() {
                                sounds = heli_fx_fallback_sounds(&fx);
                            }
                            for sound in sounds {
                                self.queue_audio_event(
                                    AudioEventRequest::new(&sound)
                                        .with_object(object_id)
                                        .with_position(pos)
                                        .with_priority(190),
                                );
                            }
                        }
                    }
                }
            }
            // C++ BoneFXUpdate::update: bounded borrow -> effect -> timer -> next slot.
            if self
                .objects
                .get(&object_id)
                .is_some_and(|object| object.bone_fx_damage.is_some())
            {
                let done = self.update_owned_bone_fx_with_effects(object_id, presentation_effects);
                self.carry_on("update_owned_bone_fx_with_effects", done)?;
            }
            // C++ CreateObjectDie (spawn after death FX).
            if self.objects.get(&object_id).is_some_and(|object| {
                object.native_die_runtime.pending_create.is_some()
                    || !object.death_effects.pending_create_object_die_spawns.is_empty()
            }) {
                let done = self.apply_pending_create_object_die_with_effects(object_id, presentation_effects);
                self.carry_on("apply_pending_create_object_die_with_effects", done)?;
            }
            // C++ AIUpdateInterface::update transitions a marked AI to AI_DEAD
            // only after the die callbacks and provider update have run. The
            // transition locks AI commands but does not skip locomotor/physics.
            if self.objects.get(&object_id).is_some_and(|object| {
                object.ai_death_pending() && object.ai_state() != AIState::Dead
            }) {
                ai_dead_entered_this_tick =
                    match self.enter_base_ai_dead_owned(object_id, presentation_effects) {
                        Ok(entered) => entered,
                        Err(error) if self.faults.absorb("enter_base_ai_dead", &error) => true,
                        Err(error) => return Err(error),
                    };
            }
            if lifetime_kill {
                // The receiving kill driver already delivered onDie/retention.
                // Never turn a retained corpse into a second forced destroy.
                continue;
            }
            if let Some((play, stop, stop_name, pos)) = missile_idle_audio {
                if let Some(name) = play {
                    if !name.is_empty() {
                        self.queue_audio_event(
                            AudioEventRequest::new(&name)
                                .with_object(object_id)
                                .with_position(pos)
                                .with_priority(160)
                                .looping(),
                        );
                    }
                }
                if stop {
                    if let Some(name) = stop_name.filter(|n| !n.is_empty()) {
                        self.queue_audio_event(
                            AudioEventRequest::new(&name)
                                .with_object(object_id)
                                .with_position(pos)
                                .with_priority(160)
                                .stopping(),
                        );
                    }
                }
            }
            if let Some((pos, gaining, has_victim)) = disguise_halfpoint {
                use crate::game_logic::host_bomb_truck_disguise::{
                    BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO,
                    BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO, BOMB_TRUCK_DISGUISE_STARTED_AUDIO,
                };
                let sound = if gaining {
                    BOMB_TRUCK_DISGUISE_STARTED_AUDIO
                } else if has_victim {
                    BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO
                } else {
                    BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO
                };
                self.queue_audio_event(
                    crate::game_logic::AudioEventRequest::new(sound)
                        .with_object(object_id)
                        .with_position(pos)
                        .with_priority(160),
                );
                let fx = self.objects.get(&object_id).and_then(|object| {
                    let template = &object.thing().template;
                    if gaining {
                        template.stealth_disguise_fx.as_ref()
                    } else {
                        template.stealth_disguise_reveal_fx.as_ref()
                    }
                }).cloned();
                if let Some(fx) = fx {
                    self.dispatch_fx_list_at_host_position_with_effects(
                        &fx, pos, presentation_effects,
                    );
                }
            }
            if poison_kill {
                self.mark_object_for_destruction_with_effects(
                    object_id,
                    None,
                    presentation_effects,
                )?;
                continue;
            }
            if topple_kill {
                if final_death_destroy {
                    // CPP SlowDeath/JetSlowDeath/HelicopterSlowDeath finish with
                    // destroyObject; they must not re-enter the onDie latch.
                    // Preserve the team admitted at lethal for DestructionEvent.killer
                    // (scoreTheKill already ran; destroy_list fallback still needs credit).
                    let credit = self
                        .objects
                        .get(&object_id)
                        .and_then(|object| object.deferred_destruction_credit);
                    self.request_object_destruction_with_effects(
                        object_id,
                        credit,
                        presentation_effects,
                    )?;
                } else {
                    // Topple and HeightDie trigger damage/kill. Preserve the
                    // existing structure completion policy separately.
                    self.mark_object_for_destruction_with_effects(
                        object_id,
                        None,
                        presentation_effects,
                    )?;
                }
                continue;
            }
            // Read the remaining AI-phase guard bits once before dispatching
            // optional residuals (parachute, rappel, pilot/heal/repair, repulse, crate).
            let Some((
                is_parachuting,
                is_rappelling,
                has_pilot_find_vehicle,
                can_be_repulsed,
                has_crate_created,
            )) = self.objects.get(&object_id).map(|obj| {
                (
                    obj.is_parachuting(),
                    obj.status.rappelling,
                    obj.get_template().pilot_find_vehicle.is_some(),
                    enable_repulsors && obj.is_kind_of(KindOf::CanBeRepulsed),
                    obj.crate_created.is_some(),
                )
            }) else {
                continue;
            };
            // OCL_EjectPilotViaParachute residual sink (elevated pilot → ground).
            if is_parachuting && !self.uses_authored_parachute_path(object_id) {
                let done = self.tick_eject_parachute_residual_with_effects(object_id, presentation_effects);
                self.carry_on("tick_eject_parachute_residual_with_effects", done)?;
                // Separately tracked synthetic cargo residual; genuine authored
                // ParachuteContain advances only through its selected locomotor/Physics.
                self.tick_crate_parachute_with_effects(object_id, presentation_effects);
            }
            // C++ AIRappelState: combat-drop rappel dest Z / kill-2 / addToContain.
            if is_rappelling {
                let done = self.tick_rappel_into_with_effects(object_id, presentation_effects);
                self.carry_on("tick_rappel_into_with_effects", done)?;
            }
            // PilotFindVehicleUpdate checks the actor's authored scan and controller.
            if has_pilot_find_vehicle {
                self.try_pilot_find_vehicle(object_id);
            }
            // AutoFindHealingUpdate / AutoFindRepair (30-frame cadence).
            if auto_heal_scan_due {
                self.try_auto_find_healing(object_id);
                self.try_auto_find_repair(object_id);
            }
            // C++ AIIdleState: CAN_BE_REPULSED idle units flee closest repulsor.
            if can_be_repulsed {
                let _ = self.try_idle_repulse(object_id);
            }
            // C++ AIIdleState: checkForCrateToPickup → aiMoveToObject.
            if has_crate_created {
                let _ = self.try_idle_crate_pickup(object_id);
            }
            // C++ AIHuntState parent machine: after AttackThenIdle kill, stay in hunt.
            let (resume_hunt, needs_mood_reset) =
                self.objects.get(&object_id).map_or((false, false), |obj| {
                    let resume = obj.is_hunting()
                        && matches!(obj.ai_state(), AIState::Idle)
                        && obj.target.is_none()
                        && obj.is_alive();
                    let mood = matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                        && (obj.unit_ai_runtime.machine().idle_initialized
                            || obj.idle_mood_reset_pending);
                    (resume, mood)
                });
            if resume_hunt {
                self.unit_command_set_ai_state_with_effects(
                    object_id,
                    AIState::Patrolling,
                    presentation_effects,
                )?;
            }
            // C++ AIIdleState::onEnter → resetNextMoodCheckTime, before the scan.
            if needs_mood_reset || resume_hunt {
                self.apply_pending_idle_mood_reset_with_effects(object_id, presentation_effects);
            }
            // C++ AIIdleState::update: mood scan / attack only — never AI_HUNT wander.
            if let Some(obj) = self.objects.get(&object_id) {
                if obj.has_temporary_ai_move() && obj.ai_state() != AIState::Dead {
                    self.update_owned_path_retry(object_id);
                    let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
                    self.carry_on("dozer_update_primary_owned_with_effects", done)?;
                    continue;
                }
                let ai_state = obj.ai_state().clone();
                let face_active = obj.face_active();
                if matches!(ai_state, AIState::Idle) && !face_active {
                    let has_dozer = obj.dozer_tasks.primary.control.initialized
                        || obj.dozer_tasks.requests.iter().any(|r| r.target.is_some());
                    self.update_owned_path_retry(object_id);
                    if has_dozer {
                        self.dozer_update_primary_owned_with_effects(
                            object_id,
                            presentation_effects,
                        )?;
                    }
                    continue;
                }
                let can_attack = obj.can_attack();
                if dense_world
                    && !can_attack
                    && !obj.is_kind_of(KindOf::Structure)
                    && !obj.is_kind_of(KindOf::Worker)
                    && !obj.is_kind_of(KindOf::Infantry)
                    && !obj.is_kind_of(KindOf::Vehicle)
                    && !obj.is_kind_of(KindOf::Aircraft)
                    && obj.target.is_none()
                    && matches!(ai_state, AIState::Idle)
                {
                    self.update_owned_path_retry(object_id);
                    let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
                    self.carry_on("dozer_update_primary_owned_with_effects", done)?;
                    continue;
                }
                let position = obj.get_position();
                let team = obj.team;
                let current_target = obj.target;
                if let Some(command) = self.process_ai_behavior_with_effects(
                    object_id,
                    ai_state.clone(),
                    current_target,
                    position,
                    team,
                    can_attack,
                    self.frame,
                    dt,
                    presentation_effects,
                ) {
                    let done = self.apply_ai_command_with_effects(command, presentation_effects);
                    self.carry_on("apply_ai_command_with_effects", done)?;
                }
                if ai_state == AIState::Dead && !ai_dead_entered_this_tick {
                    self.update_base_ai_dead_owned(object_id);
                }
            }
            self.update_owned_path_retry(object_id);
            // C++ DozerAIUpdate::update invokes the retained derived machine
            // immediately after this actor's inherited AI update and command.
            let done = self.dozer_update_primary_owned_with_effects(object_id, presentation_effects);
            self.carry_on("dozer_update_primary_owned_with_effects", done)?;
        }

        // Resolve after all trees advance so a newly struck neighbour
        // cannot fall an extra tick just because of object iteration order.
        if self.motion_rules.enhanced() {
            let done = self.resolve_tree_falls(falls, presentation_effects);
            self.carry_on("resolve_tree_falls", done)?;
        }

        // Second pass: Handle production buildings (checked every 10 seconds).
        if self.frame.is_multiple_of(600) {
            for &object_id in object_ids {
                let (team, is_production_building) = match self.objects.get(&object_id) {
                    Some(obj)
                        if obj.is_kind_of(KindOf::Structure)
                            && obj.is_constructed()
                            && obj.is_alive() =>
                    {
                        // C++ production factories are KINDOF_FS_FACTORY kinds /
                        // WarFactory/Barracks FS flags — not name peels.
                        let is_production_building = obj.is_kind_of(KindOf::FSBarracks)
                            || obj.is_kind_of(KindOf::FSWarFactory)
                            || obj.is_kind_of(KindOf::FSAirfield);
                        (obj.team, is_production_building)
                    }
                    _ => continue,
                };

                if !is_production_building {
                    continue;
                }

                // Find which player owns this building.
                let player_id = self
                    .players
                    .iter()
                    .find_map(|(pid, player)| (player.team == team).then_some(*pid));

                let Some(pid) = player_id else {
                    continue;
                };
                if self.is_local_player(pid) {
                    continue;
                }

                if let Some(unit_to_produce) =
                    AIDecisionSystem::select_production_unit(self, team, game_phase, pid)
                {
                    // Queue unit production (in a full implementation)
                    log::trace!(
                        "AI Building {} queuing production of {}",
                        object_id,
                        unit_to_produce
                    );

                    self.enqueue_production(object_id, unit_to_produce);
                }
            }
        }

        // GuardRetaliate victim-death / return.
        let done = self.tick_guard_retaliate_states_with_effects(presentation_effects);
        self.carry_on("tick_guard_retaliate_states_with_effects", done)?;
        // HijackerUpdate ride.
        let done = self.tick_hijacker_updates_with_effects(presentation_effects);
        self.carry_on("tick_hijacker_updates_with_effects", done)?;
        // C++ UndeadBody + BattleBusSlowDeathBehavior.
        let done = self.tick_battle_bus_slow_deaths_with_effects(presentation_effects);
        self.carry_on("tick_battle_bus_slow_deaths_with_effects", done)?;
        // C++ ChinookAIUpdate idle auto-land / evac / combat-drop.
        let done = self.tick_chinook_ai_with_effects(1.0 / 30.0, presentation_effects);
        self.carry_on("tick_chinook_ai_with_effects", done)?;

        // C++ AssaultTransportAIUpdate wounded-retrieve.
        let done = self.tick_assault_transport_updates_with_effects(presentation_effects);
        self.carry_on("tick_assault_transport_updates_with_effects", done)?;
        // C++ DeployStyleAIUpdate pack/unpack.
        self.tick_deploy_style_updates();
        // C++ CommandButtonHuntUpdate.
        self.tick_command_button_hunt_updates_with_effects(presentation_effects);

        // Resolve command-driven support states (guard/repair/docking/garrison) after AI decisions.
        // C++ SlavedUpdate.cpp:91-261 follow / guard / 2x GuardMaxRange recall.
        let done = self.update_slaved_drone_follow_with_effects(object_ids, presentation_effects);
        self.carry_on("update_slaved_drone_follow_with_effects", done)?;
        // C++ DemoTrapUpdate.cpp:124-130 isEffectivelyDead + DetonateWhenKilled.
        let done = self.update_demo_trap_detonate_when_killed_with_effects(presentation_effects);
        self.carry_on("update_demo_trap_detonate_when_killed_with_effects", done)?;
        let done = self.update_support_states_with_effects(object_ids, dt, presentation_effects);
        self.carry_on("update_support_states_with_effects", done)?;

        // ParachuteContain inherits the normal-phase OpenContain update.
        // Keep it after the AI-entry pass and run it exactly once per object.
        if self.frame != 0 {
            for &id in object_ids {
                if self.objects.get(&id).is_some_and(|object| {
                    object.thing().template.contain_module.kind == ContainModuleKind::Parachute
                        && !object.has_disabled_type()
                }) {
                    let done = self.tick_parachute_contain_owned(id, presentation_effects);
                    self.carry_on("tick_parachute_contain_owned", done)?;
                }
            }
        }

        Ok(())
    }

    pub(in super::super) fn update_slaved_drone_follow_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &object in object_ids {
            let done = self.update_owned_slaved_object_with_effects(object, presentation_effects);
            self.carry_on("update_owned_slaved_object_with_effects", done)?;
        }
        Ok(())
    }

    pub(in super::super) fn update_demo_trap_detonate_when_killed_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_mines::{
            HostMineDetonateReason, demo_trap_detonates_when_killed, should_detonate_when_killed,
        };
        let due: Vec<ObjectId> = self
            .objects
            .awake()
            .filter_map(|(id, obj)| {
                let data = obj.mine_data.as_ref()?;
                if should_detonate_when_killed(
                    data.kind,
                    demo_trap_detonates_when_killed(obj),
                    !obj.is_alive(),
                    data.detonated,
                    obj.status.under_construction || obj.status.sold,
                ) {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in due {
            self.detonate_mine_internal_with_effects(
                id,
                HostMineDetonateReason::Killed,
                None,
                presentation_effects,
            )?;
        }
        Ok(())
    }

    /// C++ HelicopterSlowDeath beginSlowDeath attachParticle + follow object.
    fn sync_helicopter_attach_particle(&mut self, id: ObjectId) {
        let pos = self.objects.get(&id).map(|o| o.get_position());
        let Some(pos) = pos else {
            return;
        };
        let Some(mut h) = self
            .objects
            .get_mut(&id)
            .and_then(|o| o.helicopter_slow_death.take())
        else {
            return;
        };
        if h.pending_attach {
            h.spawn_attach_particle(&mut self.combat_particles, pos, self.frame, id);
        } else if h.is_active() || h.attach_system_id.is_some() {
            h.sync_attach_particle_position(&mut self.combat_particles, pos);
        }
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.helicopter_slow_death = Some(h);
        }
    }
}

/// Retail FXList.ini Sound nuggets when the FX store is not loaded.
fn heli_fx_fallback_sounds(fx: &str) -> Vec<String> {
    match fx {
        "FX_HelicopterHitGround" => vec!["ComancheCrash".into()],
        "FX_GroundedHelicopterBlowUp" | "FX_HelixHelicopterBlowUpBig" => {
            vec!["CarDie".into()]
        }
        "FX_HelicopterBladeExplosion" => vec!["ComancheSpinExplosion".into()],
        _ => Vec::new(),
    }
}
