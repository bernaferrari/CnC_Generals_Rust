//! Chinook, listening outpost and troop crawler flows.

use super::*;
use generals_sim::chinook::{ChinookFlightEntry, ChinookPendingCommand};

impl GameLogic {
    /// Residual Combat Chinook honesty: successful load count.
    pub fn combat_chinook_residual_loads(&self) -> u32 {
        self.combat_chinook.loads
    }

    /// Residual Combat Chinook honesty: successful unload/evacuate count.
    pub fn combat_chinook_residual_unloads(&self) -> u32 {
        self.combat_chinook.unloads
    }

    /// Residual Combat Chinook honesty: passenger fire-from-chinook shots.
    pub fn combat_chinook_residual_passenger_fires(&self) -> u32 {
        self.combat_chinook.passenger_fires
    }

    /// Residual Combat Chinook honesty: armed-riders weapon-set upgrades.
    pub fn combat_chinook_residual_weapon_set_upgrades(&self) -> u32 {
        self.combat_chinook.weapon_set_upgrades
    }

    /// Record a residual Combat Chinook load (tests / host path).
    pub fn record_combat_chinook_residual_load(&mut self) {
        self.combat_chinook.record_load();
    }

    /// Record a residual Combat Chinook unload/evacuate (tests / host path).
    pub fn record_combat_chinook_residual_unload(&mut self) {
        self.combat_chinook.record_unload();
    }

    /// C++ `ChinookAIUpdate::update` residual: auto-land / evac / HeadOffMap / combat-drop height.
    pub fn tick_chinook_ai(&mut self, _dt: f32) -> generals_sim::GameLogicResult<()> {
        self.tick_chinook_ai_with_effects(
            _dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    /// ChinookAIUpdate.cpp:207–269,460–475. Consume the actual entry result
    /// before an arrival check or a receiving passenger removal can run.
    pub(crate) fn apply_chinook_flight_entry(
        &mut self,
        id: ObjectId,
        entry: ChinookFlightEntry,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if entry == ChinookFlightEntry::None {
            return Ok(());
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        if object.get_template().supply_truck_metadata.is_some() {
            self.drain_receiving_supply_boxes(id, effects);
        } else {
            object.set_stored_supplies(0);
        }
        if entry != ChinookFlightEntry::Landing {
            return Ok(());
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        // Scrub drift and choose NORMAL before searching. The locomotor alone
        // performs movement; entry contributes only properties and a goal.
        object.scrub_velocity_2d(0.0);
        if let Some(locomotors) = self.locomotor_definitions.receiving() {
            use crate::game_logic::host_upgrade_module_residuals::{
                HostLocomotorSetKind, apply_locomotor_set_kind_for_surfaces_in,
            };
            let _ = apply_locomotor_set_kind_for_surfaces_in(
                object,
                HostLocomotorSetKind::Normal,
                0,
                Some(locomotors),
            );
        }
        object.set_precise_z_and_ultra_accurate(true);
        self.choose_landing_site(id, None)
    }

    // Retrying a full pad must not replay entry callbacks or consume another
    // random ring angle. The grid spiral is deterministic around the hover.
    fn choose_landing_site(
        &mut self,
        id: ObjectId,
        recheck: Option<Vec3>,
    ) -> generals_sim::GameLogicResult<()> {
        let object = &self.objects[&id];
        let from = object.get_position();
        let fallback_ground = object.ground_height;
        let radius = object.geometry_info().bounding_circle_radius();

        let landing_surface = |pos: Vec3| {
            let view = crate::game_logic::game_logic::FlightTerrainView {
                grid: &self.pathfinding_system.grid,
                logical: Some(self.world_services.terrain().as_ref()),
                terrain: self.terrain.as_ref(),
            };
            let ground = view.raw_ground(pos, fallback_ground);
            view.support_below(pos, ground, true)
        };
        let (_, seed_height) = landing_surface(from);
        let seed = Vec3::new(from.x, seed_height, from.z);
        let enhanced = self.motion_rules.enhanced();
        let found = match recheck {
            Some(site) => Some(site),
            None => self.find_owned_chinook_landing_position(seed, radius)?,
        };
        let selected = if let Some(found) = found.or(enhanced.then_some(seed)) {
            let ground_owner = self.world_services.terrain();
            let ground = ground_owner.read().unwrap_or_else(|error| error.into_inner());
            let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            if enhanced {
                self.pathfinding_system.adjust_landing_where(
                    from, found, radius, &source, self.landing_clearance(object),
                )
            } else {
                Some(self.pathfinding_system.adjust_to_landing_destination_radius(
                    from, found, radius, &source,
                ))
            }
        } else {
            Some(seed)
        };
        // Preserve the current flight layer and altitude until a site opens.
        let dest = if let Some(mut dest) = selected {
            let (layer, height) = landing_surface(Vec3::new(dest.x, from.y, dest.z));
            dest.y = height;
            self.set_owned_pathfinder_layer(id, layer);
            dest
        } else {
            from
        };
        if let Some(object) = self.objects.get_mut(&id) {
            if let Some(ai) = object.chinook_ai.as_mut() {
                ai.pad_search_applied = selected.is_some();
                ai.dest = [dest.x, dest.z, dest.y];
            }
            object.set_locomotor_goal_position_explicit(dest);
        }
        Ok(())
    }

    pub(crate) fn tick_chinook_ai_with_effects(
        &mut self,
        _dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Flight states observe the owned locomotor's pose. Render/update dt
        // must not grant this callback a second movement integration.
        let mut ids: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, o)| o.chinook_ai.is_some())
            .map(|(id, _)| *id)
            .collect();
        // Landing entries reserve their destination for subsequent pilots.
        // Match Enhanced movement priority even after archive reconstruction.
        if self.motion_rules.enhanced() {
            ids.sort_unstable_by_key(|id| std::cmp::Reverse(id.0));
        }
        for id in ids {
            // ChinookAIUpdate.cpp: stored commands run before the parent
            // update's auto-land and state-machine advance.
            let command = self
                .objects
                .get_mut(&id)
                .filter(|object| {
                    object.thing().template.contain_module.kind
                        != crate::game_logic::ContainModuleKind::None
                        && !object.status.moving
                        && object.movement.path.is_empty()
                })
                .and_then(|object| object.chinook_ai.as_mut())
                .filter(|ai| ai.state == generals_sim::chinook::ChinookAiState::Idle)
                .and_then(|ai| {
                    ai.pending_command.take_if(|command| {
                        !matches!(command, ChinookPendingCommand::MoveAndEvacuate { .. })
                    })
                });
            match command {
                Some(ChinookPendingCommand::Idle) => {
                    self.unit_command_ai_idle_owned_with_effects(id, presentation_effects)?;
                }
                Some(ChinookPendingCommand::Evacuate) => {
                    self.apply_owned_script_evacuate(id, presentation_effects)?;
                }
                Some(ChinookPendingCommand::MoveTo([x, z, y])) => {
                    self.unit_command_script_move_to(id, Vec3::new(x, y, z));
                }
                _ => {}
            }
            let wanting = self.objects.registered_values().any(|o| {
                o.target == Some(id)
                    && matches!(
                        o.ai_state(),
                        AIState::Entering | AIState::Docking | AIState::Exiting
                    )
            }) || self
                .objects
                .get(&id)
                .is_some_and(|c| c.transport_movement().pending_evacuate);
            let (was_landing, was_taking_off, previous_state, entry) = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                let p = obj.get_position();
                let contained = obj.contained_units().len() as u32;
                let idle = !obj.status.moving && obj.movement.path.is_empty();
                let Some(ai) = obj.chinook_ai.as_mut() else {
                    continue;
                };
                ai.pos = [p.x, p.z, p.y];
                ai.parent_idle = idle;
                ai.wanting_enter_or_exit = wanting;
                ai.contained_count = contained;
                let was_landing = matches!(
                    ai.flight_status,
                    generals_sim::chinook::ChinookFlightStatus::Landing
                );
                let was_taking_off = matches!(
                    ai.flight_status,
                    generals_sim::chinook::ChinookFlightStatus::TakingOff
                );
                let previous_state = ai.state;
                let entry = ai.prepare_observed_update(command.is_some());
                (was_landing, was_taking_off, previous_state, entry)
            };
            self.apply_chinook_flight_entry(id, entry, presentation_effects)?;
            let was_landing = was_landing || entry == ChinookFlightEntry::Landing;
            // Recheck the reserved point, not a new point under the moving
            // cabin. Stagger searches across half a second and always check
            // before touchdown, including after reloading mid-approach.
            let enhanced = self.motion_rules.enhanced();
            if enhanced && was_landing && entry == ChinookFlightEntry::None
                && let Some(ai) = self.objects.get(&id).and_then(|o| o.chinook_ai.as_ref())
                && ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landing
            {
                let period = generals_sim::time::LOGIC_HZ / 2;
                let close = ai.pad_search_applied
                    && Vec3::from_array(ai.pos).distance_squared(Vec3::from_array(ai.dest))
                        <= generals_sim::chinook::ARRIVAL_DISTANCE_SQUARED;
                if close || self.frame % period == id.0 % period {
                    let [x, z, y] = ai.dest;
                    self.choose_landing_site(id, Some(Vec3::new(x, y, z)))?;
                }
            }
            let Some(ai) = self.objects.get_mut(&id).and_then(|obj| obj.chinook_ai.as_mut()) else {
                continue;
            };
            // ChinookAIUpdate.cpp:271 checks a fixed 3D point. For a
            // departing helicopter the climb completes at the same height
            // over the current footprint, even after a lateral translation.
            if ai.flight_status == generals_sim::chinook::ChinookFlightStatus::TakingOff {
                ai.dest[0] = ai.pos[0];
                ai.dest[1] = ai.pos[1];
            }
            // A hover order keeps the controller active but cannot complete
            // landing or unload passengers while all sites are occupied.
            let holding = enhanced && !ai.pad_search_applied
                && ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landing;
            let (entry, effect) = if holding {
                (ChinookFlightEntry::None, None)
            } else {
                ai.advance_observed_state()
            };
            self.apply_chinook_flight_entry(id, entry, presentation_effects)?;
            // OnRemoving may access the owner and passengers. Never hold an
            // Object borrow while invoking the immediate contain-domain action.
            if let Some(effect) = effect {
                if self.evacuate_chinook_flight_with_effects(id, presentation_effects)? {
                    if let Some(obj) = self.objects.get_mut(&id) {
                        let p = obj.get_position();
                        let remaining = obj.contained_units().len() as u32;
                        if let Some(ai) = obj.chinook_ai.as_mut() {
                            ai.pos = [p.x, p.z, p.y];
                            let _ = ai.complete_evacuation(effect, remaining);
                        }
                    }
                }
            }
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let p = obj.get_position();
            let Some(ai) = obj.chinook_ai.as_mut() else {
                continue;
            };
            let landing_now = matches!(
                ai.flight_status,
                generals_sim::chinook::ChinookFlightStatus::Landing
            );
            let taking_off_now = matches!(
                ai.flight_status,
                generals_sim::chinook::ChinookFlightStatus::TakingOff
            );
            let precise_now = landing_now || taking_off_now;
            let landing_dest = glam::Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]);
            let path_fly = matches!(
                ai.state,
                generals_sim::chinook::ChinookAiState::MoveToAndLand
                    | generals_sim::chinook::ChinookAiState::MoveToAndEvac
                    | generals_sim::chinook::ChinookAiState::MoveToAndEvacAndExit
                    | generals_sim::chinook::ChinookAiState::HeadOffMap
            )
            .then_some(glam::Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]));
            let landed = matches!(
                ai.flight_status,
                generals_sim::chinook::ChinookFlightStatus::Landed
            );
            let head_off_map = matches!(
                ai.state,
                generals_sim::chinook::ChinookAiState::HeadOffMap
            );
            let entered_head_off_map = head_off_map && ai.state != previous_state;
            let evacuating = matches!(
                ai.state,
                generals_sim::chinook::ChinookAiState::MoveToAndEvac
                    | generals_sim::chinook::ChinookAiState::MoveToAndEvacAndExit
            );
            let preferred = if matches!(
                ai.flight_status,
                generals_sim::chinook::ChinookFlightStatus::Landed
                    | generals_sim::chinook::ChinookFlightStatus::Landing
            ) {
                0.0
            } else {
                ai.preferred_height
            };
            let destroyed = ai.destroyed;
            obj.loco_preferred_height = preferred;
            if head_off_map {
                // C++ ChinookHeadOffMapState::onEnter: original-position
                // move order permits leaving the map through the locomotor.
                obj.set_allow_invalid_position(true);
            }
            if let Some(dest) = path_fly {
                if entered_head_off_map || (obj.movement.path.is_empty() && !obj.status.moving) {
                    obj.movement.set_path_coords(vec![p, dest]);
                    obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
                    obj.movement.target_position = Some(dest);
                    obj.set_locomotor_goal_position_on_path();
                    obj.is_attack_path = false;
                    obj.is_exact_path = false;
                    obj.refresh_follow_path_extra_distance();
                    obj.set_ai_state(
                        AIState::Moving,
                        self.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    obj.status.moving = true;
                    obj.unit_ai_runtime.update_transport_movement(|movement| {
                        movement.pending_evacuate = evacuating;
                    });
                }
            }
            if landed {
                // C++ ChinookAIUpdate::chooseLocomotorSet — CHINOOK_LANDED → TAXIING.
                obj.apply_taxiing_locomotor_set_for_surfaces_in(
                    0,
                    self.locomotor_definitions.receiving(),
                );
            } else if obj
                .jet_ai
                .cur_locomotor_set
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("SET_TAXIING"))
            {
                obj.apply_airborne_locomotor_set_in(self.locomotor_definitions.receiving());
            }
            // C++ ChinookTakeoffOrLandingState::onEnter/onExit (ChinookAIUpdate.cpp:223-225, :294-295).
            if precise_now {
                obj.set_precise_z_and_ultra_accurate(true);
            } else if was_landing || was_taking_off {
                obj.set_precise_z_and_ultra_accurate(false);
            }
            if destroyed {
                obj.status.destroyed = true;
            }
            let _ = obj;
            self.resolve_installed_path_layers(id);
            if precise_now {
                // C++ setLocomotorGoalPositionExplicit(m_destLoc) each update.
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.set_locomotor_goal_position_explicit(landing_dest);
                }
            }
        }

        Ok(())
    }

    /// C++ TransportContain armed-riders weapon-set residual.
    /// When `armed_riders_upgrade_weapon_set` and any infantry rider has a non-contact
    /// damage weapon in any installed slot, set WEAPONSET_PLAYER_UPGRADE and bind the passenger
    /// dummy weapon. Clears the flag when no armed riders remain.
    /// Battle Bus binds BattleBusPassengerDummyWeapon; Combat Chinook and
    /// Listening Outpost bind ListeningOutpostUpgradedDummyWeapon.
    pub fn refresh_battle_bus_armed_riders_weapon_set(&mut self, container_id: ObjectId) {
        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        if !container.armed_riders_upgrade_weapon_set {
            return;
        }
        let is_combat_chinook = container.is_combat_chinook_style_container();
        let is_listening_outpost = container.is_listening_outpost_style_container();
        let is_battle_bus = container.is_battle_bus_style_container();
        let occupant_ids = container.contained_unit_ids();
        let was_upgraded = container.test_weapon_condition(3);

        let any_armed = occupant_ids.iter().any(|id| {
            self.objects.get(id).is_some_and(|rider| {
                generals_sim::weapon::transport_rider_arms_weapon_set(
                    rider.is_kind_of(KindOf::Infantry),
                    |slot| {
                        let Some(weapon) = rider.weapon_slot(slot) else {
                            return false;
                        };
                        rider.borrow_selected_native_weapon_rule(slot).map_or_else(
                            || !generals_sim::weapon::is_contact_weapon(weapon.range) && weapon.damage > 0.0,
                            |rule| !rule.is_contact_weapon() && rule.is_damage_weapon(),
                        )
                    },
                )
            })
        });

        let mut newly_upgraded = false;
        if let Some(container) = self.objects.get_mut(&container_id) {
            let receiving = container.thing().template.has_receiving_weapon_sets();
            container.set_weapon_condition_at_frame(3, any_armed, self.frame);
            if any_armed && !receiving {
                // Bind residual dummy weapon when primary is empty or still a
                // passenger dummy (PLAYER_UPGRADE weapon set residual).
                let need_dummy = match container.weapon.as_ref() {
                    None => true,
                    Some(w) => {
                        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(w)
                            || w.damage < 0.01
                    }
                };
                if need_dummy {
                    // Combat Chinook + Listening Outpost share ListeningOutpost dummy.
                    let _ = container.replace_weapon_set_slot(
                        0,
                        Some(if is_combat_chinook || is_listening_outpost {
                            crate::game_logic::host_combat_chinook::listening_outpost_upgraded_dummy_weapon(
                            )
                        } else {
                            crate::game_logic::host_battle_bus::battle_bus_passenger_dummy_weapon()
                        }),
                    );
                }
            }
            if any_armed {
                newly_upgraded = !was_upgraded;
            } else if was_upgraded && !receiving {
                // Clear dummy primary when no armed riders remain.
                if container
                    .weapon
                    .as_ref()
                    .map(|w| {
                        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(w)
                            || w.damage < 0.01
                    })
                    .unwrap_or(false)
                {
                    let _ = container.replace_weapon_set_slot(0, None);
                }
            }
        }
        if newly_upgraded {
            if is_listening_outpost {
                self.listening_outpost.record_weapon_set_upgrade();
            } else if is_combat_chinook {
                self.combat_chinook.record_weapon_set_upgrade();
            } else if is_battle_bus {
                self.battle_bus.record_weapon_set_upgrade();
            }
        }
    }

    /// Residual Listening Outpost honesty: successful infantry load count.
    pub fn listening_outpost_residual_loads(&self) -> u32 {
        self.listening_outpost.loads
    }

    /// Residual Listening Outpost honesty: successful unload/evacuate count.
    pub fn listening_outpost_residual_unloads(&self) -> u32 {
        self.listening_outpost.unloads
    }

    /// Residual Listening Outpost honesty: passenger fire-from-outpost shots.
    pub fn listening_outpost_residual_passenger_fires(&self) -> u32 {
        self.listening_outpost.passenger_fires
    }

    /// Residual Listening Outpost honesty: armed-riders weapon-set upgrades.
    pub fn listening_outpost_residual_weapon_set_upgrades(&self) -> u32 {
        self.listening_outpost.weapon_set_upgrades
    }

    /// Residual Listening Outpost honesty: InitialPayload TankHunter docks.
    pub fn listening_outpost_residual_initial_payload_docks(&self) -> u32 {
        self.listening_outpost.initial_payload_docks
    }

    /// Record a residual Listening Outpost load (tests / host path).
    pub fn record_listening_outpost_residual_load(&mut self) {
        self.listening_outpost.record_load();
    }

    /// Record a residual Listening Outpost unload/evacuate (tests / host path).
    pub fn record_listening_outpost_residual_unload(&mut self) {
        self.listening_outpost.record_unload();
    }


    /// Residual Troop Crawler counter accessors.
    pub fn troop_crawler_residual_loads(&self) -> u32 {
        self.troop_crawler.loads
    }
    pub fn troop_crawler_residual_unloads(&self) -> u32 {
        self.troop_crawler.unloads
    }
    pub fn troop_crawler_residual_assault_deploys(&self) -> u32 {
        self.troop_crawler.assault_deploys
    }
    pub fn troop_crawler_residual_initial_payloads(&self) -> u32 {
        self.troop_crawler.initial_payloads
    }
    pub fn record_troop_crawler_residual_load(&mut self) {
        self.troop_crawler.record_load();
    }
    pub fn record_troop_crawler_residual_unload(&mut self) {
        self.troop_crawler.record_unload();
    }
    /// Dock InitialPayload TankHunter × 2 into a Listening Outpost residual.
    ///
    /// Fail-closed: no dock when TankHunter template is missing or capacity full.
    pub(in super::super::super) fn apply_listening_outpost_initial_payload(
        &mut self,
        outpost_id: ObjectId,
        team: Team,
        position: Vec3,
    ) {
        self.apply_listening_outpost_initial_payload_with_effects(
            outpost_id,
            team,
            position,
            None,
            &mut Default::default(),
        );
    }

    pub(in super::super::super) fn apply_listening_outpost_initial_payload_with_effects(
        &mut self,
        outpost_id: ObjectId,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) = self.apply_listening_outpost_initial_payload_with_effects_checked(
            outpost_id,
            team,
            position,
            interpreter,
            ui,
        ) {
            log::error!("{error}");
        }
    }

    pub(in super::super::super) fn apply_listening_outpost_initial_payload_with_effects_checked(
        &mut self,
        outpost_id: ObjectId,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_listening_outpost::{
            LISTENING_OUTPOST_INITIAL_PAYLOAD_COUNT, LISTENING_OUTPOST_PAYLOAD_TEMPLATE,
            LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT, preferred_payload_template,
            tank_hunter_missile_weapon,
        };

        // Ensure a payload template is available (retail or host seed).
        if !self
            .templates
            .contains_key(LISTENING_OUTPOST_PAYLOAD_TEMPLATE)
            && !self
                .templates
                .contains_key(LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT)
        {
            // Inject residual TankHunter template for host playability residual.
            let mut th = ThingTemplate::new(LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT);
            th.add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable)
                .add_kind_of(KindOf::Attackable)
                .set_health(70.0)
                .set_cost(110, 0)
                // ChinaInfantry.ini SET_NORMAL. Without a ground locomotor,
                // the exit-door terrain check strands the fallback passengers.
                .set_locomotor_name(crate::game_logic::locomotor_bootstrap::MISSILE_DEFENDER_LOCOMOTOR);
            self.templates
                .insert(LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT.to_string(), th);
        }

        let payload_name = preferred_payload_template(
            self.templates
                .contains_key(LISTENING_OUTPOST_PAYLOAD_TEMPLATE),
            self.templates
                .contains_key(LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT),
        );
        let Some(payload_name) = payload_name else {
            return Ok(());
        };

        for _ in 0..LISTENING_OUTPOST_INITIAL_PAYLOAD_COUNT {
            // Capacity check before spawn (avoid orphan infantry on full residual).
            let has_space = self
                .objects
                .get(&outpost_id)
                .map(|o| o.has_capacity_for(1))
                .unwrap_or(false);
            if !has_space {
                break;
            }

            let owner = self
                .objects
                .get(&outpost_id)
                .and_then(|parent| parent.owner_player_id);
            let Some(hunter_id) = self.create_object_for_owner_or_team_with_effects_checked(
                payload_name,
                team,
                owner,
                position,
                interpreter,
                ui,
            )?
            else {
                break;
            };

            // Ensure TankHunter residual missile weapon for armed-riders residual.
            if let Some(hunter) = self.objects.get_mut(&hunter_id) {
                if hunter.weapon.is_none()
                    || hunter
                        .weapon
                        .as_ref()
                        .map(|w| w.damage < 1.0)
                        .unwrap_or(true)
                {
                    hunter.weapon = Some(tank_hunter_missile_weapon());
                }
                let containment_actor_id = hunter.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    Some(outpost_id),
                    true,
                );
                let hunter = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                hunter.set_ai_state(
                    AIState::Docked,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                {}
                hunter.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                hunter.set_status_moving(false);
                hunter.set_status_attacking(false);
                hunter.target = None;
                let _ = hunter;
                if !self.set_owned_object_position_with_effects(containment_actor_id, position, self.frame, ui) {
                    continue;
                }
            }

            if let Some(outpost) = self.objects.get_mut(&outpost_id) {
                outpost.add_occupant(hunter_id);
            }
            self.listening_outpost.record_initial_payload_dock();
        }

        self.refresh_battle_bus_armed_riders_weapon_set(outpost_id);

        Ok(())
    }

    /// Dock InitialPayload Redguard × 8 into a Troop Crawler residual.
    ///
    /// Fail-closed: injects host seed RedGuard template when retail name missing.
    pub(in super::super::super) fn apply_troop_crawler_initial_payload(
        &mut self,
        crawler_id: ObjectId,
        team: Team,
        position: Vec3,
    ) {
        self.apply_troop_crawler_initial_payload_with_effects(
            crawler_id,
            team,
            position,
            None,
            &mut Default::default(),
        );
    }

    pub(in super::super::super) fn apply_troop_crawler_initial_payload_with_effects(
        &mut self,
        crawler_id: ObjectId,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) = self.apply_troop_crawler_initial_payload_with_effects_checked(
            crawler_id,
            team,
            position,
            interpreter,
            ui,
        ) {
            log::error!("{error}");
        }
    }

    pub(in super::super::super) fn apply_troop_crawler_initial_payload_with_effects_checked(
        &mut self,
        crawler_id: ObjectId,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_troop_crawler::{
            TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT, TROOP_CRAWLER_PAYLOAD_TEMPLATE,
            TROOP_CRAWLER_PAYLOAD_TEMPLATE_ALIAS, resolve_payload_template_name,
        };
        use crate::game_logic::weapon_bootstrap::REDGUARD_PRIMARY_WEAPON;

        // Ensure a payload template is available (retail or host seed).
        if !self.templates.contains_key(TROOP_CRAWLER_PAYLOAD_TEMPLATE)
            && !self
                .templates
                .contains_key(TROOP_CRAWLER_PAYLOAD_TEMPLATE_ALIAS)
            && !self.templates.contains_key("TestInfantry")
        {
            let mut rg = ThingTemplate::new(TROOP_CRAWLER_PAYLOAD_TEMPLATE_ALIAS);
            rg.add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable)
                .add_kind_of(KindOf::Attackable)
                .set_health(55.0)
                .set_cost(70, 0)
                .set_primary_weapon_name(REDGUARD_PRIMARY_WEAPON);
            self.templates
                .insert(TROOP_CRAWLER_PAYLOAD_TEMPLATE_ALIAS.to_string(), rg);
        }

        let payload_name = resolve_payload_template_name(|n| self.templates.contains_key(n));
        let Some(payload_name) = payload_name else {
            return Ok(());
        };

        for i in 0..TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT {
            let has_space = self
                .objects
                .get(&crawler_id)
                .map(|o| o.has_capacity_for(1))
                .unwrap_or(false);
            if !has_space {
                break;
            }

            let owner = self
                .objects
                .get(&crawler_id)
                .and_then(|parent| parent.owner_player_id);
            let Some(guard_id) = self.create_object_for_owner_or_team_with_effects_checked(
                payload_name,
                team,
                owner,
                position,
                interpreter,
                ui,
            )?
            else {
                break;
            };

            if let Some(guard) = self.objects.get_mut(&guard_id) {
                // Ensure residual combat weapon so assault-deploy attack residual works.
                if guard.weapon.is_none() {
                    guard.weapon = Some(Weapon {
                        damage: 15.0,
                        range: 100.0,
                        reload_time: 1.0,
                        last_fire_time: 0.0,
                        ..Weapon::default()
                    });
                }
                let containment_actor_id = guard.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    Some(crawler_id),
                    true,
                );
                let guard = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                guard.set_ai_state(
                    AIState::Docked,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                {}
                guard.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                guard.set_status_moving(false);
                guard.set_status_attacking(false);
                guard.target = None;
                let _ = guard;
                if !self.set_owned_object_position_with_effects(containment_actor_id, position, self.frame, ui) {
                    continue;
                }
            }

            if let Some(crawler) = self.objects.get_mut(&crawler_id) {
                crawler.add_occupant(guard_id);
            }
            self.troop_crawler.record_initial_payload();
            // Initial payload docks count as residual loads for honesty bookkeeping.
            let _ = i;
        }

        Ok(())
    }

    /// Residual Troop Crawler assault deploy: unload docked infantry and order attack.
    ///
    /// C++ AssaultTransportAIUpdate::beginAssault + update exit/attack residual.
    /// Fail-closed: not wounded-retrieve / multi-exit stagger / heal matrix.
    pub(in super::super::super) fn apply_troop_crawler_assault_deploy(
        &mut self,
        crawler_id: ObjectId,
        target_id: ObjectId,
    ) -> u32 {
        self.apply_troop_crawler_assault_deploy_with_effects(
            crawler_id,
            target_id,
            &mut Default::default(),
        )
    }

    pub(in super::super::super) fn apply_troop_crawler_assault_deploy_with_effects(
        &mut self,
        crawler_id: ObjectId,
        target_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_troop_crawler::{
            HostAssaultTransportState, TROOP_CRAWLER_DEPLOY_AUDIO, is_assault_member_wounded,
        };

        let Some(crawler) = self.objects.get(&crawler_id) else {
            return 0;
        };
        if !crawler.is_troop_crawler_style_container() {
            return 0;
        }
        let crawler_pos = crawler.get_position();
        let occupants = crawler.contained_units();
        if occupants.is_empty() {
            // Still record deploy attempt residual (weapon fired DEPLOY pulse).
            self.troop_crawler.record_assault_deploy();
            return 0;
        }

        // C++ update ejects healthy contained members; wounded stay aboard to heal.
        let mut eject_ids: Vec<ObjectId> = Vec::new();
        for occ_id in occupants.iter().copied() {
            let wounded = self
                .objects
                .get(&occ_id)
                .map(|u| is_assault_member_wounded(u.health.current, u.health.maximum))
                .unwrap_or(false);
            if !wounded {
                eject_ids.push(occ_id);
            }
        }

        let mut ordered = 0u32;
        let mut outside_members: Vec<u32> = Vec::new();
        for (i, occ_id) in eject_ids.into_iter().enumerate() {
            // Remove from container.
            if let Some(crawler) = self.objects.get_mut(&crawler_id) {
                crawler.remove_occupant_with_partition_owner(
                    occ_id,
                    &mut self.ownership_events,
                    &mut self.partition_manager,
                );
            }
            // Drop near crawler and order attack.
            let angle = (occ_id.0 as f32 + i as f32 * 1.37).sin().atan2(1.0) + i as f32 * 0.7;
            let offset = Vec3::new(angle.cos(), 0.0, angle.sin()) * 8.0;
            if let Some(unit) = self.objects.get_mut(&occ_id) {
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                let _ = unit;
                if !self.set_owned_object_position_with_effects(occ_id, crawler_pos + offset, self.frame, presentation_effects) {
                    continue;
                }
                let Some(unit) = self.objects.get_mut(&occ_id) else { continue };
                let containment_actor_id = unit.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let unit = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                unit.set_status_moving(false);
            }
            // GoAggressiveOnExit residual: attack designated target.
            if self.apply_engagement_decision_aware(occ_id, target_id) {
                // The helper has already stored the legal target and attack
                // state.  Do not re-stamp it here: that used to bypass the
                // C++ WeaponSet gate for an incompatible assault passenger.
                if let Some(unit) = self.objects.get_mut(&occ_id) {
                    unit.set_status_attacking(true);
                }
            }
            outside_members.push(occ_id.0);
            ordered = ordered.saturating_add(1);
            self.troop_crawler.record_deploy_attack_order();
            self.troop_crawler.record_unload();
        }

        // Track assault members (outside + still-contained wounded) for retrieve residual.
        // Preserve Attack / AttackMove flags from the player's prior order.
        if let Some(crawler) = self.objects.get_mut(&crawler_id) {
            for occ in crawler.occupants.iter() {
                if !outside_members.contains(&occ.0) {
                    outside_members.push(occ.0);
                }
            }
            let prev = crawler.assault_transport.clone();
            crawler.assault_transport = Some(HostAssaultTransportState::begin_from(
                target_id.0,
                outside_members,
                prev.as_ref(),
            ));
        }

        self.troop_crawler.record_assault_deploy();
        self.queue_audio_event(
            AudioEventRequest::new(TROOP_CRAWLER_DEPLOY_AUDIO)
                .with_object(crawler_id)
                .with_position(crawler_pos)
                .with_priority(140),
        );
        ordered
    }

    #[cfg(test)]
    pub fn apply_troop_crawler_assault_deploy_for_test(
        &mut self,
        crawler_id: ObjectId,
        target_id: ObjectId,
    ) -> u32 {
        self.apply_troop_crawler_assault_deploy(crawler_id, target_id)
    }
}
