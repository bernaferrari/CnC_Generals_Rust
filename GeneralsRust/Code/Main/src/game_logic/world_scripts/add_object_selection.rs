//! Host scripts `impl GameLogic` — `add_object_selection`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! add_object / selection / visibility / AI / initialize_scripts
#![allow(unused_imports, non_snake_case)]
use super::super::*;

use crate::lock_or_recover;

fn validate_object_turrets(object: &Object) -> generals_sim::GameLogicResult<()> {
    if let Some(source) = &object.thing().template.draw.receiving_client_template {
        source.validate_turret_slots().map_err(|error| {
            generals_sim::GameLogicError::Configuration(format!(
                "Object '{}' turret definition: {error}",
                object.identity.template_name
            ))
        })?;
    }
    Ok(())
}

mod faction_templates;

impl GameLogic {
    /// An externally supplied authored Object must carry this session's
    /// admitted definition. Detached and foreign definitions require a real
    /// reconstruction through the receiving session, not a name-only rebind.
    fn validate_external_object_template(&self, object: &Object) -> generals_sim::GameLogicResult<()> {
        let template = &object.thing().template;
        let carried = template.draw.receiving_client_template.as_ref();
        let receiver = self
            .definitions.templates
            .get(&template.name)
            .and_then(|template| template.draw.receiving_client_template.as_ref());
        let named_receiver = self
            .definitions.templates
            .get(&object.identity.template_name)
            .and_then(|template| template.draw.receiving_client_template.as_ref());
        if (carried.is_some() || receiver.is_some() || named_receiver.is_some())
            && (object.identity.template_name != template.name
                || carried.is_none()
                || carried != receiver)
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{}' does not carry the receiving session's authored template",
                object.identity.template_name
            )));
        }
        Ok(())
    }

    /// Validate the actual Object and any authored definition owned by this
    /// receiving world before team or object admission can have side effects.
    fn validate_receiving_object_turrets(&self, object: &Object) -> generals_sim::GameLogicResult<()> {
        validate_object_turrets(object)?;
        if let Some(template) = self.definitions.templates.get(&object.identity.template_name)
            && let Some(source) = &template.draw.receiving_client_template
        {
            source.validate_turret_slots().map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{}' receiving turret definition: {error}",
                    object.identity.template_name
                ))
            })?;
        }
        Ok(())
    }

    /// Test fixtures must supply a valid object and a free ID.
    #[cfg(test)]
    #[track_caller]
    pub(crate) fn add_object(&mut self, object: Object) -> ObjectId {
        self.try_add_object(object)
            .expect("fixture object admission failed")
    }

    /// Admit an external object after validating its template and ID.
    pub fn try_add_object(&mut self, object: Object) -> generals_sim::GameLogicResult<ObjectId> {
        self.try_add_object_with_effects(object, &mut Default::default())
    }

    pub(crate) fn try_add_object_with_effects(
        &mut self,
        object: Object,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<ObjectId> {
        self.try_add_object_with_team_interpreter(object, None, effects)
    }

    pub(crate) fn try_add_object_with_team_interpreter(
        &mut self,
        mut object: Object,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<ObjectId> {
        self.validate_external_object_template(&object)?;
        self.validate_receiving_object_turrets(&object)?;
        if object.identity.team_instance_name.trim().is_empty() && object.owner_player_id.is_some() {
            object.identity.team_instance_name =
                self.default_host_team_instance_name(object.owner_player_id, object.team);
        }
        self.validate_host_object_admission(object.id)?;
        let prepared = self.prepare_external_host_object_team(&object, interpreter, effects)?;
        let id = self.admit_external_object_to_prepared_team(object, prepared)?;
        self.choose_admitted_ai_locomotor(id);
        self.attach_admitted_object(id)?;
        self.host_radar_add_object_with_effects(id, effects);
        Ok(id)
    }

    /// C++ `AIUpdateInterface` ctor (AIUpdate.cpp:278) calls
    /// `chooseLocomotorSet(LOCOMOTORSET_NORMAL)`, which jams the authored set
    /// and runs `chooseGoodLocomotorFromCurrentSet` (AIUpdate.cpp:792-872): a
    /// newborn AI owns `m_curLocomotor` before any movement phase. Only an
    /// authored INI Locomotor set qualifies (no name heuristics), and an
    /// Object that already carries a current Locomotor keeps it.
    pub(in crate::game_logic) fn choose_admitted_ai_locomotor(&mut self, id: ObjectId) {
        let Some((pos, layer)) = self
            .objects
            .get(&id)
            .filter(|unit| {
                unit.motion.locomotor.selected_locomotor_definition.is_none()
                    && unit.thing().template.locomotion.authored_locomotor_sets.is_some()
                    && unit.has_ai_update_interface()
            })
            .map(|unit| (unit.get_position(), unit.motion.pathfind_layer))
        else {
            return;
        };
        let cell_type = self.pathfinding_system.grid.locomotor_cell_type(pos, layer);
        let store = self.rules.combat_rules.locomotor_definitions.receiving();
        if let Some(mut unit) = self.objects.get_mut(&id) {
            unit.choose_good_locomotor_from_current_set(cell_type, store);
        }
    }

    #[cfg(test)]
    /// Compatibility ingress: duplicate IDs are a caller error, never an
    /// implicit replacement or acknowledgement of native retirement.
    pub(crate) fn admit_host_object(&mut self, object: Object) {
        self.try_admit_host_object(object)
            .expect("Object admission requires an unoccupied, fully retired ID");
    }

    pub(crate) fn validate_host_object_admission(
        &self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if id.0 == 0
            || self.objects.contains_key(&id)
            || self.objects_to_destroy.iter().any(|event| event.id == id)
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object admission ID {} is invalid, occupied, or awaiting physical retirement",
                id.0
            )));
        }
        Ok(())
    }

    #[cfg(test)]
    /// Admit a distinct lifetime only after the old identity has completed its
    /// ordinary callbacks and physical removal. Detached/query clone state is
    /// not a birth constructor; preserve its scalars, including score receipts.
    pub(crate) fn try_admit_host_object(
        &mut self,
        object: Object,
    ) -> generals_sim::GameLogicResult<()> {
        self.admit_host_object_storage(object)
    }

    /// Snapshot owns the subsequent whole-roster Energy reconstruction. It
    /// must not publish partial Player callbacks while saved tails are absent.
    pub(crate) fn try_admit_restored_host_object(
        &mut self,
        object: Object,
    ) -> generals_sim::GameLogicResult<()> {
        let id = object.id;
        self.admit_host_object_storage(object)?;
        self.attach_admitted_object(id)
    }

    fn attach_admitted_object(&mut self, id: ObjectId) -> generals_sim::GameLogicResult<()> {
        let object = self
            .objects
            .get_mut(&id)
            .ok_or(generals_sim::GameLogicError::InvalidObject(id.0))?;
        self.partition_manager.attach_receiving_object(object);
        Ok(())
    }

    pub(in crate::game_logic) fn admit_host_object_storage(
        &mut self,
        mut object: Object,
    ) -> generals_sim::GameLogicResult<()> {
        self.prepare_host_object_admission(&mut object)?;
        let id = object.id;
        let has_pilot_update = object.get_template().destruction.pilot_find_vehicle.is_some();
        self.objects.admit(id, object);
        if has_pilot_update {
            self.objects.initialize_pilot_find_vehicle(id, self.timing.frame);
        }
        Ok(())
    }

    pub(in crate::game_logic) fn begin_host_object_constructor(
        &mut self,
        mut object: Object,
    ) -> generals_sim::GameLogicResult<generals_sim::object::ConstructorLookupReceipt> {
        self.prepare_host_object_admission(&mut object)?;
        let id = object.id;
        let has_pilot_update = object.get_template().destruction.pilot_find_vehicle.is_some();
        let receipt = self.objects.admit_constructor_lookup(object).map_err(|(object, reason)| {
            generals_sim::GameLogicError::Configuration(format!(
                "Object {} constructor lookup: {reason}", object.id,
            ))
        })?;
        if has_pilot_update {
            self.objects.initialize_pilot_find_vehicle(id, self.timing.frame);
        }
        Ok(receipt)
    }

    fn prepare_host_object_admission(&mut self, object: &mut Object) -> generals_sim::GameLogicResult<()> {
        // Validate before touching old reservations, identities or callback state.
        self.validate_receiving_object_turrets(object)?;
        self.validate_host_object_admission(object.id)?;
        // Reserve the generation before retiring any previous visibility state.
        object.display.visual_object_generation = self.allocate_visual_object_generation()?;
        // C++ allocates fresh PartitionData for every admitted Object. The
        // retired lifetime's ghost keeps its own captured cells and snapshots,
        // but the new Object must not inherit its ID-keyed visibility history.
        lock_or_recover(self.services.world_services.shroud())
            .forget_host_object(object.id.0);
        // Observation copies retain scalar history, not a receipt authorizing
        // subtraction from another receiving grid. New admission starts clean.
        if object.partition_namespace.is_detached_clone() {
            object.forget_retired_partition_scalar_receipt();
        }
        // Every admission, including detached clones, receives this world's
        // immutable runtime rules. Preserve resolved module/snapshot scalars.
        object.bind_body_damage_policy(self.body_damage_policy());
        object.motion.physics.physics_rules = self.rules.combat_rules.physics_definitions.effective;
        if let Some(catalog) = self.rules.combat_rules.armor_definitions.as_ref() {
            object.template_mut().body.armor_definitions = Some(catalog.clone());
        }
        // Object-local C++ behavior state starts with the new admitted
        // lifetime. Retire the host mirror even when a replacement reuses ID.
        self.economy.income.warehouse_healing.remove(object.id);
        object.display.visual_draw_identity_token = std::sync::Arc::new(());
        // Roster birth generations are local to their admitting world. A clone
        // cannot carry them into a new lifetime, even when IDs and generations
        // happen to coincide. Discard cached poses too. Snapshot restoration
        // rebinds the saved roster after all objects have been admitted.
        if let Some(spawner) = object.life.spawn_behavior.present_mut() {
            spawner.clear_admission_identities();
        }
        object.partition_namespace = Default::default();
        let idle_bits = object
            .thing()
            .template
            .draw.receiving_client_template
            .as_ref()
            .and_then(|definition| definition.receiving_ai_policy())
            .map(|policy| policy.0)
            .unwrap_or(object.thing().template.ai.auto_acquire_enemies_when_idle);
        if object.unit_ai_runtime.panic().is_some() {
            object.orders.is_panicking = false;
            let panicking_bit = crate::game_logic::host_enum_table_residual::panicking_model_bit();
            object.model_condition_bits &= !(1u128 << panicking_bit);
        }
        object.unit_ai_runtime.reset_control_for_admission(
            idle_bits & game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE != 0,
        );
        Ok(())
    }

    /// Runtime visual identity belongs to an admission, including replacing a
    /// cloned object. Temporary extraction/reinsertion preserves its identity.
    fn allocate_visual_object_generation(&mut self) -> generals_sim::GameLogicResult<u64> {
        let generation = self.view.next_visual_object_generation.max(1);
        self.view.next_visual_object_generation = generation.checked_add(1).ok_or_else(|| {
            generals_sim::GameLogicError::Configuration("visual object generation exhausted".into())
        })?;
        Ok(generation)
    }

    pub(crate) fn host_visual_world_epoch(&self) -> u64 {
        self.view.visual_world_epoch
    }

    // ====== ENHANCED RTS COMMAND SYSTEM ======

    /// Get all objects visible to the receiving player (for rendering and UI).
    pub fn get_visible_objects(&self, player_id: u32) -> Vec<ObjectId> {
        let shroud_snapshot = self.shroud_visibility_snapshot_for_player(player_id);
        self.objects
            .registered()
            .filter_map(|(id, obj)| {
                if self.is_object_visible_for_player(*id, obj, player_id, shroud_snapshot.as_ref())
                {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Get visual information for all visible objects
    pub fn get_visual_object_info(
        &self,
        player_id: u32,
    ) -> Vec<(ObjectId, super::super::ObjectVisualInfo)> {
        let shroud_snapshot = self.shroud_visibility_snapshot_for_player(player_id);
        self.objects
            .registered()
            .filter_map(|(id, obj)| {
                if self.is_object_visible_for_player(*id, obj, player_id, shroud_snapshot.as_ref())
                {
                    Some((*id, obj.get_visual_info()))
                } else {
                    None
                }
            })
            .collect()
    }

    #[cfg(test)]
    /// Select objects within a rectangular area
    pub fn select_objects_in_area(
        &mut self,
        player_id: u32,
        min_pos: Vec3,
        max_pos: Vec3,
        add_to_selection: bool,
    ) -> Vec<ObjectId> {
        if !self.roster.players.contains_key(&player_id) {
            return Vec::new();
        }
        let selected: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, object)| {
                if object.owner_player_id != Some(player_id) || !object.is_selectable() {
                    return None;
                }
                let position = object.get_position();
                let closest_x = position.x.clamp(min_pos.x, max_pos.x);
                let closest_z = position.z.clamp(min_pos.z, max_pos.z);
                let distance_squared =
                    (position.x - closest_x).powi(2) + (position.z - closest_z).powi(2);
                (distance_squared <= object.display.selection_radius * object.display.selection_radius)
                    .then_some(id)
            })
            .collect();
        self.apply_player_drawable_selection(player_id, &selected, !add_to_selection);
        selected
    }

    #[cfg(test)]
    /// Select a single object by click
    pub fn select_object_at_position(
        &mut self,
        player_id: u32,
        position: Vec3,
        selection_radius: f32,
        add_to_selection: bool,
    ) -> Option<ObjectId> {
        if let Some(player) = self.roster.players.get(&player_id) {
            let team = player.team;
            // Pure residual acquire: nearest selectable friendly in click radius (3D).
            // Per-object selection_radius expands the pick disk (C++ pick residual).
            let candidates: Vec<_> = self
                .objects
                .registered()
                .filter_map(|(&id, obj)| {
                    if obj.owner_player_id != Some(player_id) || !obj.is_selectable() {
                        return None;
                    }
                    Some((
                        generals_sim::target_acquisition::AcquisitionCandidate {
                            id,
                            team: obj.team,
                            position: obj.get_position(),
                            is_alive: obj.is_alive(),
                            is_neutral: false,
                            under_construction: obj.status.under_construction,
                            combat_kind: true,
                            effectively_stealthed: false,
                            is_air: false,
                            eject_invulnerable: false,
                        },
                        obj.display.selection_radius,
                    ))
                })
                .collect();
            let closest_object =
                generals_sim::target_acquisition::pick_nearest_target(
                    ObjectId(u32::MAX),
                    team,
                    position,
                    candidates.iter().map(|(c, _)| c.clone()),
                    |_| selection_radius + 256.0, // upper bound; legality enforces per-object radius
                    |c| {
                        let sel_r = candidates
                            .iter()
                            .find(|(cand, _)| cand.id == c.id)
                            .map(|(_, r)| *r)
                            .unwrap_or(0.0);
                        let dist = position.distance(c.position);
                        dist <= selection_radius.max(sel_r)
                    },
                )
                .map(|(id, dist, _)| (id, dist));

            let selected_id = closest_object.map(|(id, _)| id);
            let selected: Vec<_> = selected_id.into_iter().collect();
            self.apply_player_drawable_selection(player_id, &selected, !add_to_selection);
            selected_id
        } else {
            None
        }
    }

    /// Command selected units to stop all actions
    pub(crate) fn command_stop_with_effects(
        &mut self,
        player_id: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(player) = self.roster.players.get(&player_id) {
            let selected: Vec<ObjectId> = player
                .selected_objects
                .iter()
                .copied()
                .filter(|object_id| {
                    self.objects
                        .get(object_id)
                        .is_some_and(|obj| obj.owner_player_id == Some(player_id))
                })
                .collect();
            for &object_id in &selected {
                if self.unit_refuses_ai_orders(object_id) {
                    continue;
                }
                if self.flight_deck_ai_do_command_with_effects(
                    object_id,
                    crate::game_logic::host_flight_deck::HostFlightDeckCommand::Idle,
                    None,
                    None,
                    effects,
                ) {
                    continue;
                }

                if let Some(obj) = self.objects.get_mut(&object_id) {
                    obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    obj.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    if obj.ai_state() != AIState::Idle {
                        obj.set_ai_state(
                            AIState::Idle,
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
                    {}
                }
            }
            log::trace!("{} commanded {} units to stop", player_id, selected.len());
        }
    }

    pub(crate) fn command_attack_move_with_effects(
        &mut self,
        player_id: u32,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(player) = self.roster.players.get(&player_id) {
            let selected: Vec<ObjectId> = player
                .selected_objects
                .iter()
                .copied()
                .filter(|object_id| {
                    self.objects
                        .get(object_id)
                        .is_some_and(|obj| obj.owner_player_id == Some(player_id))
                })
                .collect();
            for &object_id in &selected {
                if self.unit_refuses_ai_orders(object_id) {
                    continue;
                }
                if self.flight_deck_ai_do_command_with_effects(
                    object_id,
                    crate::game_logic::host_flight_deck::HostFlightDeckCommand::AttackMoveToPosition,
                    None,
                    Some(target_position),
                 effects) {
                    continue;
                }

                let (is_mobile, can_attack) = self
                    .objects
                    .get(&object_id)
                    .map(|obj| (obj.is_mobile(), obj.can_attack() || obj.armament.weapon.is_some()))
                    .unwrap_or((false, false));
                if is_mobile {
                    if can_attack && let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                    }
                    let installed = self.move_object_with_pathfinding(
                        object_id,
                        target_position,
                        Some(if can_attack {
                            AIState::AttackMoving
                        } else {
                            AIState::Moving
                        }),
                    );
                    if can_attack && installed {
                        if let Some(obj) = self.objects.get_mut(&object_id) {
                            obj.set_auto_acquire_when_idle(true);
                            obj.set_max_shots_to_fire(-1);
                            obj.motion.navigation.requested_destination = Some(target_position);
                            obj.set_ai_state(
                                AIState::AttackMoving,
                                self.timing.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                        }
                    } else if can_attack && let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.motion.navigation.requested_destination = None;
                        obj.motion.blocking.retry_path = false;
                        if obj.ai_state() != AIState::Idle {
                            obj.set_ai_state(
                                AIState::Idle,
                                self.timing.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                        }
                    }
                }
            }
            // C++ MSG_DO_ATTACKMOVETO VoiceMove (`CommandXlat.cpp:384-412`).
            let local = self
                .roster.players
                .get(&player_id)
                .map(|_| self.is_local_player(player_id))
                .unwrap_or(false);
            if local {
                self.queue_picked_move_voice(&selected);
            }
        }
    }

    /// Get detailed information about an object (for UI display)
    pub fn get_object_info(&self, object_id: ObjectId) -> Option<ObjectInfo> {
        self.objects.get(&object_id).map(|obj| ObjectInfo {
            id: object_id,
            name: obj.get_display_name(),
            team: obj.team,
            object_type: obj.identity.object_type,
            health: obj.active_body_ledger.health.clone(),
            max_health: obj.active_body_ledger.max_health,
            position: obj.get_position(),
            is_selected: obj.status.selected,
            is_moving: obj.status.moving,
            is_attacking: obj.status.attacking,
            under_construction: obj.status.under_construction,
            construction_percent: obj.work.construction.percent,
            experience_level: obj.veterancy.experience.level,
            ai_state: obj.ai_state(),
            can_attack: obj.can_attack(),
            can_move: obj.is_mobile(),
        })
    }

    pub(in super::super) fn template_team_hint(name: &str) -> Option<Team> {
        let upper = name.to_ascii_uppercase();
        if upper.starts_with("USA_") || upper.starts_with("AMERICA_") {
            Some(Team::USA)
        } else if upper.starts_with("CHINA_") {
            Some(Team::China)
        } else if upper.starts_with("GLA_") {
            Some(Team::GLA)
        } else if upper.starts_with("NEUTRAL_") || upper.starts_with("CIVILIAN_") {
            Some(Team::Neutral)
        } else {
            None
        }
    }

    /// Get available unit/building templates for a team.
    ///
    /// This keeps a broad fallback for generic templates while avoiding obvious
    /// cross-faction leakage for names with clear faction prefixes.
    pub fn get_available_templates(&self, team: Team) -> Vec<String> {
        let mut templates = self
            .definitions.templates
            .iter()
            .filter(|(name, template)| {
                // Exclude non-interactive map/decorative templates.
                let is_interactive = template.is_kind_of(KindOf::Selectable)
                    || template.is_kind_of(KindOf::Infantry)
                    || template.is_kind_of(KindOf::Vehicle)
                    || template.is_kind_of(KindOf::Aircraft)
                    || template.is_kind_of(KindOf::Structure)
                    || template.is_kind_of(KindOf::Worker)
                    || template.is_kind_of(KindOf::SupplyCenter)
                    || template.is_kind_of(KindOf::CommandCenter);
                if !is_interactive {
                    return false;
                }

                // Keep generic templates for all teams; faction-tagged names are filtered.
                match Self::template_team_hint(name.as_str()) {
                    Some(hinted_team) => hinted_team == team || team == Team::Neutral,
                    None => true,
                }
            })
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        templates.sort();
        templates
    }

    /// Get templates registry (immutable access)
    pub fn get_templates(&self) -> &HashMap<String, ThingTemplate> {
        &self.definitions.templates
    }

    #[cfg(test)]
    /// Get templates registry (mutable access)
    pub fn get_templates_mut(&mut self) -> &mut HashMap<String, ThingTemplate> {
        &mut self.definitions.templates
    }

    /// Demonstrate RTS functionality (for testing)
    pub fn demonstrate_rts_features(&mut self) {
        println!("\n🎮 DEMONSTRATING RTS FUNCTIONALITY:");

        // Show all objects and their status
        println!("\n📊 CURRENT GAME STATE:");
        println!("   Total Objects: {}", self.objects.registered_len());
        println!("   Players: {}", self.roster.players.len());

        // Show objects by team
        for team in [Team::USA, Team::China, Team::GLA, Team::Neutral] {
            let team_objects: Vec<_> = self
                .objects
                .registered()
                .filter(|(_, obj)| obj.team == team && obj.is_alive())
                .collect();

            if !team_objects.is_empty() {
                println!(
                    "\n   {} Team Objects ({}): ",
                    team.get_name(),
                    team_objects.len()
                );
                for (id, obj) in team_objects.iter().take(5) {
                    // Show first 5
                    let health_percent = (obj.active_body_ledger.health.percentage() * 100.0) as u32;
                    let pos = obj.get_position();
                    println!(
                        "      {} - {} [{}% HP] at ({:.0}, {:.0}, {:.0})",
                        id,
                        obj.get_display_name(),
                        health_percent,
                        pos.x,
                        pos.y,
                        pos.z
                    );
                }
                if team_objects.len() > 5 {
                    println!("      ... and {} more", team_objects.len() - 5);
                }
            }
        }

        // Demonstrate selection
        println!("\n🖱️ TESTING SELECTION SYSTEM:");
        let usa_objects: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if obj.team == Team::USA && obj.is_alive() && obj.is_selectable() {
                    Some(*id)
                } else {
                    None
                }
            })
            .take(3)
            .collect();

        if !usa_objects.is_empty() {
            let local_player = self.local_player_id().unwrap_or(0);
            self.select_objects(local_player, usa_objects.clone());
            println!("   Selected {} USA units", usa_objects.len());
        }

        // Demonstrate movement command
        println!("\n⚡ TESTING MOVEMENT COMMANDS:");
        if let Some(player) = self.roster.players.get(&0)
            && !player.selected_objects.is_empty()
        {
            let target_pos = Vec3::new(50.0, 0.0, 50.0);
            self.command_move(0, target_pos);
            println!(
                "   Commanded selected units to move to ({}, {}, {})",
                target_pos.x, target_pos.y, target_pos.z
            );
        }

        // Show visual info for rendering
        println!("\n🎨 VISUAL INFORMATION:");
        let visual_info = self
            .local_player_id()
            .map(|player_id| self.get_visual_object_info(player_id))
            .unwrap_or_default();
        println!("   {} objects visible to local player", visual_info.len());

        for (id, info) in visual_info.iter().take(3) {
            println!(
                "      {} - {} {} [Selected: {}, Health: {:.0}%]",
                id,
                info.team.get_name(),
                if let Some(ref model) = info.model_name {
                    model
                } else {
                    "Unknown"
                },
                info.is_selected,
                info.health_percentage * 100.0
            );
        }

        // Show available templates
        println!("\n🏭 AVAILABLE UNIT TEMPLATES:");
        let templates = self.get_available_templates(Team::USA);
        println!("   {} unit templates available:", templates.len());
        for template in templates.iter().take(8) {
            println!("      - {}", template);
        }
        if templates.len() > 8 {
            println!("      ... and {} more", templates.len() - 8);
        }

        println!("\n✅ RTS FUNCTIONALITY DEMONSTRATION COMPLETE!\n");
    }

    /// Add one AI opponent with an explicit difficulty (skirmish config path).
    pub fn add_ai_opponent(&mut self, player_id: u32, team: Team, difficulty: AIDifficulty) {
        self.with_own_services_mut(|this| {
            this.ensure_ai_faction_templates(team);
            this.behavior.ai_manager.add_ai_player(player_id, team, difficulty);
            if let Some(player) = this.get_player_mut(player_id) {
                // C++ Player::isSkirmishAIPlayer dispatches on the installed
                // AISkirmishPlayer subclass (Player.cpp:1156-1159).
                player.map_side.is_skirmish_ai = true;
            }
            crate::ai::AIManager::apply_ctor_can_build_units(this, player_id);
            // C++ AISkirmishPlayer ctor runs after the AIPlayer base ctor and
            // re-enables production (AISkirmishPlayer.cpp:61).
            crate::ai::AIManager::apply_skirmish_can_build_units(this, player_id);
        })
    }

    /// After `load_map` wipes world objects, rebind host AI rebuild soup and
    /// re-ensure faction structure/unit templates used by the AI build path.
    ///
    /// Preserves: registered AI players, difficulty, `is_active`, base layout
    /// template names, and host `players` (cash/slots). Does **not** claim full
    /// C++ AI parity — only keeps the host AI update path non-panicking and able
    /// to issue builds after a skirmish preserve load.
    pub fn rebind_host_ai_after_map_load(&mut self) {
        let mut teams = self.behavior.ai_manager.registered_teams();
        for player in self.roster.players.values() {
            if player.team != Team::Neutral && !teams.contains(&player.team) {
                teams.push(player.team);
            }
        }
        for team in teams {
            self.ensure_ai_faction_templates(team);
        }
        self.behavior.ai_manager.rebind_after_world_reset();
        // Skirmish residual: AI must have enough cash to start rebuild soup after
        // preserve load. Never wipe intentional positive cash; only top-up empty
        // AI slots (e.g. map path that recreated players without starting_cash).
        self.ensure_skirmish_ai_starting_cash(10_000);
        // Map residual: synthetic default bases (e.g. 120,120) are often shrouded /
        // far from the retail start. Anchor each AI rebuild soup on that team's
        // living CommandCenter (or any structure) so LegalBuildCode can pass FOW.
        self.relocate_host_ai_bases_to_map_starts();
        log::info!(
            "Host AI rebound after map load: ai_players={}, host_players={}",
            self.behavior.ai_manager.ai_players.len(),
            self.roster.players.len()
        );
    }

    /// After load_map, move host AI base layouts onto map start structures.
    pub fn relocate_host_ai_bases_to_map_starts(&mut self) {
        let ai_ids: Vec<(u32, Team)> = self
            .behavior.ai_manager
            .ai_players
            .iter()
            .map(|(&id, ai)| (id, ai.team))
            .collect();
        for (pid, team) in ai_ids {
            let anchor = self
                .objects
                .registered_values()
                .filter(|o| o.team == team && o.is_alive() && o.is_kind_of(KindOf::CommandCenter))
                .map(|o| o.get_position())
                .next()
                .or_else(|| {
                    self.objects
                        .registered_values()
                        .filter(|o| {
                            o.team == team && o.is_alive() && o.is_kind_of(KindOf::Structure)
                        })
                        .map(|o| o.get_position())
                        .next()
                });
            if let Some(pos) = anchor {
                // Offset slightly so soup pads are not stacked on the CC footprint.
                self.relocate_host_ai_base(pid, pos + glam::Vec3::new(40.0, 0.0, 40.0));
            }
        }
    }

    /// Ensure registered host AI players have at least `min_cash` supplies.
    /// Used after load_map rebind so Medium AI can produce/rebuild without a
    /// full C++ economy parity pass.
    pub fn ensure_skirmish_ai_starting_cash(&mut self, min_cash: u32) {
        let ai_ids: Vec<u32> = self.behavior.ai_manager.ai_players.keys().copied().collect();
        for pid in ai_ids {
            if let Some(player) = self.roster.players.get_mut(&pid)
                && player.effective_supplies() < min_cash
            {
                let need = min_cash.saturating_sub(player.effective_supplies());
                log::info!(
                    "Topping up AI player {} cash {} -> {} after map rebind",
                    pid,
                    player.effective_supplies(),
                    min_cash
                );
                // Economy authority: gain delta to absolute floor, not host poke.
                player.apply_supply_gain(need, &mut self.events.economy_events);
                self.events.economy_events.record(
                    player.id,
                    player.effective_supplies(),
                    player.power_available,
                );
            }
        }
    }

    /// Whether a host AI player is registered and currently active.
    pub fn is_host_ai_active(&self, player_id: u32) -> bool {
        self.behavior.ai_manager.is_ai_active(player_id)
    }

    /// Configured host AI difficulty, if the player is a registered AI opponent.
    pub fn host_ai_difficulty(&self, player_id: u32) -> Option<AIDifficulty> {
        self.behavior.ai_manager.ai_difficulty(player_id)
    }

    /// Total host-AI activity counter (builds/production/attacks issued).
    pub fn host_ai_activity_count(&self) -> u64 {
        self.behavior.ai_manager.total_activity_count()
    }

    /// Snapshot the bounded host-AI registration and decision state that is
    /// safe to restore after a map/object load.  Transient commands and target
    /// pointers intentionally remain outside this surface.
    pub fn snapshot_host_ai_players_for_save(&self) -> Vec<crate::save_load::AIPlayerSnapshot> {
        self.behavior.ai_manager.snapshot_players_for_save()
    }

    /// Restore host-AI players after `PlayerSnapshot` and `ObjectSnapshot`
    /// have rebuilt their owning ids.  Invalid defensive-unit references are
    /// dropped rather than becoming stale post-load orders.
    pub fn restore_host_ai_players_from_save(
        &mut self,
        snapshots: &[crate::save_load::AIPlayerSnapshot],
    ) {
        self.behavior.ai_manager
            .restore_players_from_save(snapshots, &self.roster.players);

        let valid_object_ids: std::collections::HashSet<ObjectId> =
            self.objects.registered_keys().copied().collect();
        for ai_player in self.behavior.ai_manager.ai_players.values_mut() {
            ai_player
                .defensive_units
                .retain(|id| valid_object_ids.contains(id));
        }
    }

    pub fn capture_ai_player_queue_persist(
        &self,
    ) -> Vec<crate::save_load::snapshot::ai_player_queue_persist::AIPlayerQueuePersist> {
        self.behavior.ai_manager.capture_queue_persist()
    }

    pub fn apply_ai_player_queue_persist(
        &mut self,
        rows: Vec<crate::save_load::snapshot::ai_player_queue_persist::AIPlayerQueuePersist>,
    ) {
        self.behavior.ai_manager.apply_queue_persist(rows);
        let valid_object_ids: std::collections::HashSet<ObjectId> =
            self.objects.registered_keys().copied().collect();
        for ai_player in self.behavior.ai_manager.ai_players.values_mut() {
            ai_player.retain_queue_object_ids(&valid_object_ids);
        }
    }

    pub fn clear_ai_player_queue_persist(&mut self) {
        self.behavior.ai_manager.clear_queue_persist();
    }

    /// Number of registered host AI players.
    pub fn host_ai_player_count(&self) -> usize {
        self.behavior.ai_manager.ai_players.len()
    }

    /// Set up AI opponents for skirmish matches
    pub fn setup_skirmish_ai(&mut self, human_player_id: u32) {
        println!("🤖 Setting up AI opponents for skirmish match...");

        // Add AI players for non-human players
        for player_id in 0..4 {
            if player_id == human_player_id {
                continue;
            }
            let team = self.roster.players.get(&player_id).and_then(|p| {
                if p.is_human || !p.is_alive || p.is_replay_observer() || p.team == Team::Neutral {
                    None
                } else {
                    Some(p.team)
                }
            });
            if let Some(team) = team {
                // Legacy fallback when no SkirmishMatchConfig was supplied:
                // difficulty-by-player-id. Prefer apply_skirmish_config.
                let difficulty = match player_id {
                    1 => AIDifficulty::Medium,
                    2 => AIDifficulty::Hard,
                    3 => AIDifficulty::Easy,
                    _ => AIDifficulty::Medium,
                };

                self.add_ai_opponent(player_id, team, difficulty);
                println!(
                    "  Added AI player {} ({}) with {:?} difficulty",
                    player_id,
                    team.get_name(),
                    difficulty
                );
            }
        }

        println!("✅ AI opponents configured for challenging gameplay!");
    }

    /// Relocate host AI base layout (building queue positions) without mutating
    /// the template catalog. Keeps AI active while placing rebuild sites in range.
    pub fn relocate_host_ai_base(&mut self, player_id: u32, base_position: glam::Vec3) {
        self.behavior.ai_manager.relocate_ai_base(player_id, base_position);
    }

    /// Enable/disable AI for specific player
    pub fn set_ai_active(&mut self, player_id: u32, active: bool) {
        self.behavior.ai_manager.set_ai_active(player_id, active);
    }

    /// Whether this object belongs to a computer player that is paused.
    pub fn skirmish_ai_auto_engage_paused(&self, object_id: ObjectId) -> bool {
        let Some(player_id) = self
            .objects
            .get(&object_id)
            .and_then(|object| object.owner_player_id)
        else {
            return false;
        };
        self.behavior.ai_manager.is_ai_paused(player_id)
    }

    /// Pause skirmish AI for `player_id` and clear that player's combat targets so
    /// residual unit AI does not keep counterfiring after the manager pause.
    /// Also cancels that player's production queues so barracks/factories do not
    /// keep spawning units during a golden map clear while AI is paused.
    /// Used by golden map clear (AI rebuild off + no structure auto-engage).
    pub fn pause_skirmish_ai_and_clear_combat(&mut self, player_id: u32) {
        self.set_ai_active(player_id, false);
        if !self.roster.players.contains_key(&player_id) {
            return;
        }
        let ids: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|o| o.owner_player_id == Some(player_id) && o.is_alive())
            .map(|o| o.id)
            .collect();
        // Cancel production first (needs building_data); then clear combat state.
        for id in ids.iter().copied() {
            let _ = self.cancel_all_production(id);
        }
        for id in ids {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                obj.targeting.target = None;
                obj.targeting.target_location = None;
                obj.set_status_force_attack(false);
                // Halt workers/dozers mid-rebuild so paused AI does not finish distant CCs.
                if obj.is_kind_of(KindOf::Worker) || obj.is_kind_of(KindOf::Dozer) {
                    obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    obj.movement.target_position = None;
                    if matches!(
                        obj.ai_state(),
                        AIState::Moving | AIState::Constructing | AIState::Repairing
                    ) && obj.ai_state() != AIState::Idle
                    {
                        obj.set_ai_state(
                            AIState::Idle,
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
                }
                if matches!(
                    obj.ai_state(),
                    AIState::Attacking | AIState::AttackMoving | AIState::AttackingGround
                ) {
                    obj.set_ai_state(
                        AIState::Idle,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
            }
        }
    }

    /// Set AI difficulty for a player
    pub fn set_ai_difficulty(&mut self, player_id: u32, difficulty: AIDifficulty) {
        self.behavior.ai_manager.set_difficulty(player_id, difficulty);
    }

    /// Get AI status information
    pub fn get_ai_status(&self, player_id: u32) -> Option<String> {
        self.behavior.ai_manager.get_ai_info(player_id)
    }

    /// Demonstrate AI capabilities
    pub fn demonstrate_ai_functionality(&mut self) {
        println!("\n🤖 DEMONSTRATING AI FUNCTIONALITY:");

        // Show AI status for each AI player
        for player_id in 1..4 {
            if let Some(status) = self.get_ai_status(player_id) {
                println!("\n{}", status);
            }
        }

        // Show AI decision making
        println!("\n🧠 AI DECISION MAKING:");
        println!("   - Economic management: Resource optimization and base construction");
        println!("   - Military strategy: Unit production and attack coordination");
        println!("   - Intelligence gathering: Enemy assessment and reconnaissance");
        println!("   - Base defense: Defensive positioning and threat response");
        println!("   - Advanced tactics: Combined arms and veteran unit management");

        println!("\n✅ AI SYSTEM FULLY OPERATIONAL!\n");
    }

    /// Add comprehensive faction-specific building templates
    /// This ensures perfect alignment with C++ template expectations
    pub(in super::super) fn add_faction_building_templates(&mut self) {
        log::debug!("Adding faction-specific building templates for C++ alignment");

        // Integrate the comprehensive building templates from buildings.rs
        let building_templates = create_building_templates();
        let template_count = building_templates.len();

        for (name, template) in building_templates {
            self.definitions.templates.insert(name, template);
        }

        log::info!(
            "Added {} faction-specific building templates",
            template_count
        );
    }

    #[cfg(test)]
    /// Initialize script system for mission/level scripting
    /// Called once per map load to set up script engine and load mission scripts
    pub fn initialize_scripts(&mut self, map_name: &str) {
        self.initialize_scripts_with_map_data(map_name, None);
    }

    #[cfg(test)]
    pub(in super::super) fn initialize_scripts_with_map_data(
        &mut self,
        map_name: &str,
        decoded_map: Option<&super::super::script_loader::ChunkyMap>,
    ) {
        let difficulty = self.script_interpreter().map(|runtime| runtime.frame().difficulty);
        self.initialize_scripts_with_map_data_and_difficulty(map_name, decoded_map, difficulty);
    }

    pub(in super::super) fn initialize_scripts_with_map_data_and_difficulty(
        &mut self,
        map_name: &str,
        decoded_map: Option<&super::super::script_loader::ChunkyMap>,
        difficulty: Option<generals_game_domain::AIDifficulty>,
    ) {
        if self.scenario.scripts_loaded {
            return;
        }
        if self.scenario.scripting.session_scripts.is_none()
            && !self.admit_map_script_definitions_with_difficulty(map_name, decoded_map, difficulty)
        {
            return;
        }
        let handler = Arc::new(
            MissionScriptActionHandler::new(self.scenario.scripting.mission_scripts.clone())
                .in_world(&self.services.world_services),
        );
        if let Some(interpreter) = self.script_interpreter_mut() {
            interpreter.set_action_handler(Some(handler));
        }
        self.finish_map_script_foundation();
    }

    pub(crate) fn read_authored_map_scripts(
        &self,
        map_name: &str,
        decoded_map: Option<&super::super::script_loader::ChunkyMap>,
    ) -> generals_sim::GameLogicResult<Option<super::super::script_loader::MapScriptLoadResult>> {
        use super::super::script_loader;

        let interpreter = self.script_interpreter().ok_or_else(|| {
            generals_sim::GameLogicError::Configuration(
                "Map script admission requires the receiving interpreter loan to be returned"
                    .into(),
            )
        })?;
        let templates = interpreter.template_lookup();
        let mut names = lock_or_recover(&self.services.world_services.common().name_key_namespace);
        let services = self.services.world_services.clone();
        let new_group = move || services.allocate_script_group();
        match decoded_map {
            Some(map) => script_loader::load_map_scripts_from_chunky_with_catalog(
                map, templates, &mut names, new_group,
            ),
            None => script_loader::load_map_scripts_with_catalog(
                map_name, templates, &mut names, new_group,
            ),
        }
    }

    pub(in super::super) fn admit_map_script_definitions_with_difficulty(
        &mut self,
        map_name: &str,
        decoded_map: Option<&super::super::script_loader::ChunkyMap>,
        difficulty: Option<generals_game_domain::AIDifficulty>,
    ) -> bool {
        let result = match self.read_authored_map_scripts(map_name, decoded_map) {
            Ok(result) => result,
            Err(error) => {
                log::error!("Failed to decode map scripts for '{}': {}", map_name, error);
                return false;
            }
        };
        let lists = result
            .map(|result| result.script_lists)
            .unwrap_or_default();
        let handler = Arc::new(
            MissionScriptActionHandler::new(self.scenario.scripting.mission_scripts.clone())
                .in_world(&self.services.world_services),
        );
        let Some(scripts) = self.scenario.scripting.session_scripts.as_mut() else {
            log::error!(
                "Cannot admit map scripts for '{map_name}' without a receiving interpreter"
            );
            return false;
        };
        let interpreter = scripts.interpreter_mut();
        if let Err(error) = interpreter.admit_map_scripts(
            &lists,
            difficulty,
            handler,
            |lo, hi| self.timing.logic_random.next_int(lo, hi),
            |name| self.team_factory.script_team_is_singleton(name),
        ) {
            log::error!("Failed to admit map scripts for '{}': {error}", map_name);
            return false;
        }
        self.scenario.scripting.loaded_script_lists = lists;
        true
    }

    pub(in super::super) fn finish_map_script_foundation(&mut self) -> bool {
        let Some(interpreter) = self.script_interpreter_mut() else {
            return false;
        };
        interpreter.new_map();
        self.scenario.scripts_loaded = true;
        true
    }
}

#[cfg(test)]
mod vision_floor_tests;

#[cfg(test)]
mod map_script_difficulty_tests;

#[cfg(test)]
#[path = "successful_script_owner_tests.rs"]
mod successful_script_owner_tests;

#[cfg(test)]
mod admission_lifetime_tests;

#[test]
fn generation_exhaustion_rejects_new_birth_before_installation() {
    let mut world = GameLogic::new();
    world.view.next_visual_object_generation = u64::MAX - 1;
    let new_object = |id| {
        Object::new(
            ThingTemplate::new("GenerationProbe"),
            ObjectId(id),
            Team::USA,
        )
    };
    world.try_admit_host_object(new_object(98)).unwrap();
    let result = world.try_admit_host_object(new_object(99));
    assert!(
        matches!(result, Err(generals_sim::GameLogicError::Configuration(message))
        if message.contains("generation exhausted"))
    );
    assert!(!world.objects.contains_key(&ObjectId(99)));
    assert_eq!(world.view.next_visual_object_generation, u64::MAX);
    assert_eq!(
        world.objects[&ObjectId(98)]
            .display
            .visual_object_generation,
        u64::MAX - 1
    );
}
