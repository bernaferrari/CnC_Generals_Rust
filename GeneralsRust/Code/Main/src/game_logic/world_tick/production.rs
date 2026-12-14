//! Host tick `impl GameLogic` — `production`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
#[path = "production/construction_action.rs"]
mod construction_action;

/// The two original callback points cannot be interchanged by exit helpers.
struct RetainedUpgradeEntry {
    entry_identity: u64,
    producer_identity: std::sync::Arc<()>,
}


impl GameLogic {
    /// C++ DozerActionDoActionState BUILD (DozerAIUpdate.cpp:482-526):
    /// progress only after idle at ACTION dock (`DOZER_DO_BUILD_AT_DOCK`).
    /// C++ DozerAIUpdate.cpp:305 — one exclusive builder per structure.

    /// C++ `DozerAIUpdate::internalTaskComplete(DOZER_TASK_BUILD)`.
    /// Clears the task slot and the actively-constructing bit. The end dock
    /// must already have been copied; this also drops `dozer_dock_action`.

    pub(crate) fn update_construction(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_construction_with_effects(object_ids, dt, &mut Default::default())?;

        Ok(())
    }

    pub(crate) fn update_construction_with_effects(
        &mut self,
        _object_ids: &[ObjectId],
        dt: f32,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_enum_table_residual::actively_constructing_model_bit;
        use generals_sim::dozer::{DozerBuildSubTask, DozerTask};
        let ac_mask = 1u128 << actively_constructing_model_bit();
        let frame = self.frame;
        let mut ready_superweapons: Vec<ObjectId> = Vec::new();
        let mut ready_superweapon_modules: Vec<(ObjectId, u32)> = Vec::new();
        let mut radar_extend_done: Vec<ObjectId> = Vec::new();
        let mut construction_complete_clears = 0u32;
        let mut actively_constructing_updates = 0u32;
        let events = &mut self.queued_audio_events;
        // Single direct-slab pass combining timer, radar-extend, door,
        // construction-clear, and ACTIVELY_CONSTRUCTING model-condition updates
        // without 189 `get_mut` lookups or a second full-roster scan.
        self.objects.for_each_registered_entry_mut(|id, obj| {
            let (legacy_ready, ready_modules) = obj.tick_timers_with_ready_modules(
                dt,
                &mut crate::game_logic::ObjectAudio::queue(events),
            );
            if legacy_ready || !ready_modules.is_empty() {
                let has_authored_public_superweapons = obj
                    .thing()
                    .template
                    .special_power_modules
                    .iter()
                    .any(|module| module.public_timer && !module.shared_n_sync);
                if has_authored_public_superweapons {
                    for module_index in ready_modules {
                        ready_superweapon_modules.push((id, module_index));
                    }
                } else if legacy_ready {
                    // Defer EVA until after borrow ends.
                    ready_superweapons.push(id);
                }
            }
            if obj.tick_radar_extend(frame) {
                radar_extend_done.push(id);
            }
            let _ = obj.tick_production_door(frame);
            if obj.tick_construction_complete_clear(frame) {
                construction_complete_clears = construction_complete_clears.saturating_add(1);
            }
            if obj.is_alive() {
                let is_producing = obj
                    .building_data
                    .as_ref()
                    .is_some_and(|b| !b.production_queue.is_empty());
                if is_producing || obj.can_construct() || (obj.model_condition_bits & ac_mask) != 0
                {
                    let is_dozer_building = (obj.dozer_tasks.action_is_running(DozerTask::Build)
                        && obj.dozer_tasks.build_sub_task == DozerBuildSubTask::DoBuildAtDock)
                        || obj.dozer_tasks.action_is_running(DozerTask::Repair);
                    let want = is_dozer_building || is_producing;
                    let bit_before = obj.model_condition_bits;
                    obj.set_actively_constructing(want);
                    if obj.model_condition_bits != bit_before {
                        actively_constructing_updates =
                            actively_constructing_updates.saturating_add(1);
                    }
                }
            }
        });
        if construction_complete_clears > 0 {
            self.construction_complete_clears = self
                .construction_complete_clears
                .saturating_add(construction_complete_clears);
        }
        if actively_constructing_updates > 0 {
            self.actively_constructing_updates = self
                .actively_constructing_updates
                .saturating_add(actively_constructing_updates);
        }
        // C++ Player sharedNSync timers advance with the logic frame.
        self.tick_shared_special_power_timers(dt);

        for (id, module_index) in ready_superweapon_modules {
            self.try_eva_superweapon_ready_for_source_module(id, module_index);
        }
        for id in ready_superweapons {
            self.try_eva_superweapon_ready_for_source(id);
        }
        // Wave 618: under sole-tick, GameWorld writeback records SP ready flips;
        // Wave 717: host EVA drain runs after writeback same frame (not mid-update).

        for _id in radar_extend_done {
            self.radar_extend_completes = self.radar_extend_completes.saturating_add(1);
        }

        // Construction contributions belong to each Dozer action callback.
        // This independent tick owns only timers, doors, SP and radar.
        Ok(())
    }
    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    pub(crate) fn update_construction_with_ui(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        Ok(self.update_construction_with_effects(object_ids, dt, &mut effects)?)
    }

    /// C++ DozerAIUpdate.cpp:318-348 — PICK_ACTION_POS re-issues the approach
    /// order until arrival. The host issues the walk once; an approach path
    /// queued the same frame its scaffold was created can install without ever
    /// integrating (velocity stays zero, percent frozen at 0). Called from
    /// `update()` AFTER the fixed step — the proven integration timing (paths
    /// queued between ticks install and walk). Throttled to once a second.

    /// C++ `DozerAIUpdate::startBuildingSound` / Worker twin.
    /// Plays the building's PerUnitSound "UnderConstruction" on the site.

    pub fn start_building_sound(&mut self, site_id: ObjectId, _template_name: &str, pos: Vec3) {
        let Some(event) = self.objects.get(&site_id).and_then(|site| {
            crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                site.get_template(),
                "UnderConstruction",
            )
        }) else {
            return;
        };
        if self.objects.construction_audio_loop(site_id) == Some(event.as_str()) {
            return;
        }
        if let Some(old) = self.objects.take_construction_audio_loop(site_id) {
            self.queue_audio_event(
                crate::game_logic::AudioEventRequest::new(&old)
                    .with_object(site_id)
                    .with_position(pos)
                    .stopping(),
            );
        }
        self.objects
            .replace_construction_audio_loop(site_id, Some(event.clone()));
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new(&event)
                .with_object(site_id)
                .with_position(pos)
                .with_priority(80)
                .looping(),
        );
    }

    /// C++ `DozerAIUpdate::finishBuildingSound` / Worker twin.
    pub fn finish_building_sound(&mut self, site_id: ObjectId) {
        let Some(event) = self.objects.take_construction_audio_loop(site_id) else {
            return;
        };
        let pos = self
            .objects
            .get(&site_id)
            .map(|o| o.get_position())
            .unwrap_or(Vec3::ZERO);
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new(&event)
                .with_object(site_id)
                .with_position(pos)
                .stopping(),
        );
    }

    /// End transient playback before replacing this world's object roster.
    /// Stop requests retain the outgoing objects' positions; no playback state
    /// is serialized or inherited by recreated IDs.
    pub(in crate::game_logic) fn finish_all_building_sounds(&mut self) {
        let mut sites: Vec<_> = self.objects.construction_audio_loop_ids().collect();
        sites.sort();
        for site_id in sites {
            self.finish_building_sound(site_id);
        }
    }

    /// ProductionUpdate and AI work orders retain the master ThingTemplate.
    /// Live objects instead receive the template's final Map.ini override.
    pub(crate) fn production_template_is_dozer(&self, name: &str) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        if let Some(content) = &self.receiving_module_content {
            if let Some(master) = content.master_template(name) {
                return master.template().is_kind_of_mask(KindOfMask::DOZER.bits());
            }
            if self.map_definition_source.is_some() {
                return false;
            }
        }
        self.templates
            .get(name)
            .is_some_and(|template| template.is_kind_of(KindOf::Dozer))
    }

    /// Player::allowedToBuild reads the original master template's structure bit.
    fn script_disallows_production_unit(&self, producer: &Object, name: &str) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        let Some(player) = self
            .player_owner_for_host_object(producer)
            .and_then(|owner| self.get_player(owner))
        else {
            return false;
        };
        if player.can_build_base && player.can_build_units {
            return false;
        }
        let is_structure = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.master_template(name))
            .map_or_else(
                || self.templates.get(name).is_some_and(|t| t.is_kind_of(KindOf::Structure)),
                |master| master.template().is_kind_of_mask(KindOfMask::STRUCTURE.bits()),
            );
        !player.allowed_to_build(is_structure) && !self.production_template_is_dozer(name)
    }

    pub(crate) fn update_production(&mut self, dt: f32) {
        self.update_production_with_effects(dt, &mut Default::default())
            .expect("production update failed");
    }

    pub(crate) fn update_production_with_effects(
        &mut self,
        dt: f32,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Wave 613: production complete collect + apply via host helpers.
        // Under PRODUCTION_AUTHORITY sole-tick, GameWorld advances queue progress
        // and writeback finishes heads; host try_complete + spawn runs after
        // shadow writeback same frame (Wave 714) so ready-log is not a frame late.
        // Wave 875: sole-tick early-return honesty — no host dual-advance.
        {}

        let unit_completions = self.host_collect_production_completions(dt, ui)?;
        // Wave 595/608: host production complete/spawn apply residual via host helpers.
        self.apply_unit_production_completions_with_effects(unit_completions, ui)?;
        Ok(())
    }

    /// Wave 613: host production completion collection residual.
    ///
    /// Sole-tick path: GameWorld sole-ticks progress/exit delay; host
    /// `try_complete_production` only when writeback finished the head.
    /// Non-sole path: host still advances production via building.update_production.
    pub(crate) fn host_collect_production_completions(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)>> {
        // Research is completed synchronously on each producer before advancing the next.

        // Ownership and Energy are sampled at each producer's boundary below,
        // after any earlier producer's synchronous upgrade callbacks.
        use crate::game_logic::buildings::ProductionKind;
        // Unit completions: (team, template, spawn_pos, rally, producer_id)
        let mut unit_completions: Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)> = Vec::new();
        let producers: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                obj.building_data
                    .as_ref()
                    .is_some_and(|building| !building.production_queue.is_empty())
                    .then_some(id)
            })
            .collect();
        for id in producers {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            // Door and construction-complete timers tick separately. Queue
            // admission is read here because an earlier completion can change it.
            let Some(head) = obj
                .building_data
                .as_ref()
                .and_then(|building| building.production_queue.first())
            else {
                continue;
            };
            if !obj.is_constructed() || !obj.is_alive() {
                continue;
            }
            // C++ GameLogic.cpp:3677 / ProductionUpdate.cpp:86 — process mask is
            // DISABLED_HELD only. UNDERPOWERED does not intersect, so brownout
            // freezes ProductionUpdate instead of applying 50-80% power-factor.
            if obj.is_disabled() && !obj.status.disabled_held {
                continue;
            }
            if obj.status.sold {
                continue;
            }
            // ProductionUpdate.cpp:671–682 cancels one head and returns
            // before advancing the next one. The normal cancellation path
            // releases any reserved exit and refunds the controlling player.
            if !head.is_upgrade() && self.script_disallows_production_unit(obj, &head.template_name) {
                self.cancel_production_at_index(id, 0);
                continue;
            }
            let power_factor = obj
                .owner_player_id
                .map(|owner| self.production_power_factor_for_player(owner))
                .unwrap_or(1.0);
            // C++ ProductionEntry::m_exitDoor: every reserving queue entry holds
            // one exit-reserved stall from queue time (admission fails when no
            // stall can be reserved).  Count them before the mutable borrow so
            // the completion gate can grant the head access to its own
            // reservation instead of deadlocking on a fully reserved airfield.
            let (reserving_queue_entries, head_holds_exit_reservation) = obj
                .building_data
                .as_ref()
                .map(|building| {
                    let mut count = 0usize;
                    let mut head_reserving = false;
                    for (index, item) in building.production_queue.iter().enumerate() {
                        if item.is_upgrade() {
                            continue;
                        }
                        let reserving = self
                            .templates
                            .get(&item.template_name)
                            .is_some_and(|template| {
                                self.should_reserve_airfield_door_when_queued(id, template)
                            });
                        if reserving {
                            count = count.saturating_add(1);
                            if index == 0 {
                                head_reserving = true;
                            }
                        }
                    }
                    (count, head_reserving)
                })
                .unwrap_or((0, false));
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let mut ready_research = None;
            let mut start_door_cycle = false;
            let mut pop_closing_door = false;
            let door_spawn_phase = obj.production_door_spawn_phase();
            let exit_metadata = obj.thing().template.production_exit_metadata;
            let producer_template = obj.template_name.clone();
            let parking_place = obj.thing().template.parking_place.clone();
            let is_airfield = obj.is_kind_of(KindOf::FSAirfield);
            let (head_exit_available, exit_release_limit) = match exit_metadata.as_ref() {
                Some(metadata) if metadata.is_queue() => {
                    let available = obj.queue_exit_available(metadata);
                    let state = obj.production_exit_state;
                    let limit = if metadata.exit_delay_frames == 0 {
                        u32::MAX
                    } else if state.burst_remaining > 0 {
                        state.burst_remaining
                    } else {
                        u32::from(available)
                    };
                    (available, limit)
                }
                _ => (true, u32::MAX),
            };
            if let Some(building) = obj.building_data.as_mut() {
                let pf = power_factor;
                // C++ ProductionUpdate checks an exit door only for completed
                // unit entries; upgrades complete independently of the door.
                // Resolved only when a ready unit asks for an exit door: the
                // template door INI lookup locks the asset manager.
                let doors = || crate::game_logic::host_production_buildable_command_residual::producer_num_door_animations(
                    &producer_template,
                );
                let airfield_holds_parking = is_airfield
                    && parking_place.is_some()
                    && building.production_queue.first().is_some_and(|head| {
                        !head.is_upgrade()
                            && !crate::game_logic::host_helicopter_slow_death::is_helicopter_slow_death_template(
                                &head.template_name,
                            )
                    });
                let parking_free = if airfield_holds_parking {
                    let cap = parking_place.and_then(|m| m.capacity()).unwrap_or(0);
                    Self::count_free_airfield_parking_slots(
                        self.airfield_parking_spaces.stalls(id),
                        cap,
                    )
                } else {
                    usize::MAX
                };
                // C++ ProductionUpdate completion checks only that the entry's
                // exit door exists — there is no free-stall count gate, because
                // queue admission already reserved the output stall
                // (ProductionEntry::m_exitDoor).  Grant the head entry access to
                // its own reservation: exactly one exit-reserved stall per
                // reserving queue entry, so the head owns whatever count remains
                // after covering every entry behind it (clamped to one).  A
                // partial quantity batch that already consumed the head's stall
                // drops the count to zero, forcing the rest of the batch to wait
                // for genuinely free parking.
                let head_exit_slots = if airfield_holds_parking {
                    let exit_reserved = self
                        .airfield_parking_spaces
                        .stalls(id)
                        .map(|spaces| {
                            spaces
                                .iter()
                                .filter(|space| space.is_exit_reserved())
                                .count()
                        })
                        .unwrap_or(0);
                    let own_reservation = if head_holds_exit_reservation {
                        exit_reserved
                            .saturating_add(1)
                            .saturating_sub(reserving_queue_entries)
                            .min(1)
                    } else {
                        0
                    };
                    parking_free.saturating_add(own_reservation)
                } else {
                    parking_free
                };

                // Under PRODUCTION_AUTHORITY, GameWorld ticks queue progress;
                // host only exits delay + completes when writeback already finished the head.
                let completed_prod = {
                    // `ProductionUpdate::update` increments the integer frame
                    // counter before it handles the completed unit's exit
                    // interface.  Splitting the residual here prevents a unit
                    // becoming ready on this terminal frame from bypassing a
                    // closed factory door.
                    // QueueProductionExitUpdate is ticked separately for every object.
                    building.advance_production_progress(dt, pf);
                    let head_ready = building.production_head_complete_at_power(pf);
                    let head_is_unit = building
                        .production_queue
                        .first()
                        .is_some_and(|item| !item.is_upgrade());
                    let head_exit_available = !head_is_unit || head_exit_available;
                    if head_ready && !head_is_unit {
                        if let Some((name, entry_identity)) = building.ready_upgrade_entry(pf) {
                            ready_research = Some((obj.team, name, RetainedUpgradeEntry {
                                entry_identity,
                                producer_identity: std::sync::Arc::clone(&obj.visual_draw_identity_token),
                            }));
                        }
                        None
                    } else if head_ready
                        && head_is_unit
                        && head_exit_available
                        && airfield_holds_parking
                        && head_exit_slots == 0
                    {
                        None
                    } else if head_ready
                        && head_is_unit
                        && head_exit_available
                        && !crate::game_logic::host_production_buildable_command_residual::production_door_allows_spawn(
                            doors(),
                            door_spawn_phase,
                        )
                    {
                        if door_spawn_phase == 4 || door_spawn_phase == 3 {
                            // C++ ProductionUpdate.cpp:762-776: CLOSING pops to
                            // WAITING_OPEN so the next unit exits this frame.
                            pop_closing_door = true;
                            building.try_complete_production_at_power_with_limit(
                                pf,
                                Some(exit_release_limit.min(if airfield_holds_parking {
                                    head_exit_slots.min(u32::MAX as usize) as u32
                                } else {
                                    u32::MAX
                                })),
                            )
                        } else {
                            // C++ ProductionUpdate.cpp:746-754: start OPENING only
                            // when the reserved door is fully closed. Already-
                            // OPENING must not rewrite DoorOpeningTime.
                            start_door_cycle = door_spawn_phase == 0;
                            None
                        }
                    } else {
                        building.try_complete_production_at_power_with_limit(
                            pf,
                            Some(exit_release_limit.min(if airfield_holds_parking {
                                head_exit_slots.min(u32::MAX as usize) as u32
                            } else {
                                u32::MAX
                            })),
                        )
                    }
                };
                // End the `BuildingData` field read before using producer
                // geometry below; the object owns both fields.
                let completion_rally = building.rally_point;
                if let Some(completed) = completed_prod {
                    let completed_template = completed.template_name;
                    match completed.kind {
                        ProductionKind::Upgrade => {
                            // C++ upgrades do not enter the unit exit batch loop.
                            unreachable!("research uses the retained entry transaction");
                        }
                        ProductionKind::Unit => {
                            // C++ ProductionUpdate loops every remaining unit in
                            // a completed QuantityModifier entry while its exit
                            // remains available.  The sole-tick batch is capped
                            // above by matching entity-first ready events.
                            for _ in 0..completed.quantity {
                                let rally = completion_rally;
                                let spawn_pos = if let Some(exit) = exit_metadata {
                                    // Transform_Vector uses the entire building pose.
                                    // W3D's model Y is host Z, including its sign.
                                    let [x, y, z] = exit.unit_create_point;
                                    obj.thing().transform_point(Vec3::new(x, z, y))
                                } else {
                                    // Legacy templates without an exit module.
                                    let forward = obj.thing().get_direction_vector();
                                    let base =
                                        obj.get_position() + forward * obj.selection_radius.max(10.0);
                                    // Deterministic jitter based on template bytes (simple FNV-1a).
                                    let mut hash: u32 = 0x811c9dc5;
                                    for &b in completed_template.as_bytes() {
                                        hash ^= b as u32;
                                        hash = hash.wrapping_mul(0x01000193);
                                    }
                                    let angle = (hash as f32) * 0.001;
                                    let radius = 3.0 + (hash as f32 % 5.0);
                                    let jitter = Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
                                    base + jitter
                                };
                                unit_completions.push((
                                    obj.team,
                                    completed_template.clone(),
                                    spawn_pos,
                                    rally,
                                    id,
                                ));
                            }
                        }
                    }
                }
            }
            if pop_closing_door {
                obj.pop_closing_production_door_to_waiting_open(self.frame);
            }
            if start_door_cycle {
                obj.start_production_door_cycle(self.frame);
            }
            // End the producer loan before any player/module/native callback.
            if !unit_completions.is_empty() {
                self.apply_unit_production_completions_with_effects(
                    std::mem::take(&mut unit_completions),
                    effects,
                )?;
            }
            if let Some((team, name, retained)) = ready_research {
                self.complete_upgrade_on_owner_with_effects(
                    None,
                    team,
                    name,
                    id,
                    Some(retained),
                    effects,
                );
            }
        }

        Ok(unit_completions)
    }

    /// Wave 595: host upgrade production completion residual (still host-side under
    /// PRODUCTION_AUTHORITY; GameWorld sole-ticks queue progress only).
    /// Wave 608: via `host_apply_upgrade_production_completions`.
    pub(in super::super) fn apply_upgrade_production_completions(
        &mut self,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
    ) {
        self.apply_upgrade_production_completions_with_effects(
            upgrade_completions,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn apply_upgrade_production_completions_with_effects(
        &mut self,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Wave 608: thin wrapper — production complete apply via host helper.
        self.host_apply_upgrade_production_completions_with_effects(upgrade_completions, effects)
    }

    /// Wave 595: host upgrade production completion residual (still host-side under
    /// PRODUCTION_AUTHORITY; GameWorld sole-ticks queue progress only).
    pub(in super::super) fn host_apply_upgrade_production_completions(
        &mut self,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
    ) {
        self.host_apply_upgrade_production_completions_with_effects(
            upgrade_completions,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn host_apply_upgrade_production_completions_with_effects(
        &mut self,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.apply_upgrade_completions_on_owner_with_effects(None, upgrade_completions, effects);
    }

    /// The borrowed interpreter comes from the driving operation, never an
    /// active/global slot. Ordinary updates keep the owner's engine installed
    /// so upgrade effects that create objects can run their attached callbacks.
    pub(crate) fn host_apply_upgrade_production_completions_with_interpreter(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
    ) {
        self.host_apply_upgrade_production_completions_with_interpreter_with_effects(
            engine,
            upgrade_completions,
            &mut Default::default(),
        )
    }

    pub(crate) fn host_apply_upgrade_production_completions_with_interpreter_with_effects(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.apply_upgrade_completions_on_owner_with_effects(
            Some(engine),
            upgrade_completions,
            effects,
        );
    }

    fn apply_upgrade_completions_on_owner(
        &mut self,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
    ) {
        self.apply_upgrade_completions_on_owner_with_effects(
            interpreter,
            upgrade_completions,
            &mut Default::default(),
        )
    }

    fn apply_upgrade_completions_on_owner_with_effects(
        &mut self,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        upgrade_completions: Vec<(Team, String, ObjectId)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        for (team, name, producer) in upgrade_completions {
            self.complete_upgrade_on_owner_with_effects(
                interpreter,
                team,
                name,
                producer,
                None,
                effects,
            );
        }
    }

    fn complete_upgrade_on_owner_with_effects(
        &mut self,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        team: Team,
        upgrade_name: String,
        producer_id: ObjectId,
        retained: Option<RetainedUpgradeEntry>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.complete_upgrade_on_owner_with_observer(
            interpreter,
            team,
            upgrade_name,
            producer_id,
            retained,
            effects,
            |_| {},
        );
    }

    /// One synchronous transaction. Its observer is also used by lifetime witnesses.
    fn complete_upgrade_on_owner_with_observer(
        &mut self,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        team: Team,
        upgrade_name: String,
        producer_id: ObjectId,
        retained: Option<RetainedUpgradeEntry>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        mut observe_before_retirement: impl FnMut(&mut GameLogic),
    ) {
        // Production completion carries its producer ObjectId, which in
        // turn carries the authoritative PlayerId.  Resolve it before the
        // mutable producer borrow; never credit the first same-faction
        // player just because this older event also contains a Team.
        let producer_owner_player_id = self
            .objects
            .get(&producer_id)
            .and_then(|producer| self.player_owner_for_host_object(producer))
            .filter(|player_id| {
                self.players
                    .get(player_id)
                    .is_some_and(|player| player.team == team)
            });
        // `ProductionUpdate::update` handles PRODUCTION_UPGRADE directly:
        // unlike a unit it does not reserve an exit, open a factory door,
        // or set MODELCONDITION_CONSTRUCTION_COMPLETE.  Keep the producer
        // ID below solely for the authoritative research completion event.
        // Wave 483: refresh GW producer queue after host pop (sole-tick skips
        // per-frame progress log; Complete path snapshots host queue).

        // Unlock via player queue drain + host apply path.
        if let Some(pid) = producer_owner_player_id {
            let upgrade_type = self.upgrade_type(&upgrade_name);
            let definition = self.upgrade_template(&upgrade_name);
            // CPP ProductionUpdate.cpp878: score before script notification.
            if let (Some(player), Some(definition)) =
                (self.players.get_mut(&pid), definition.as_deref())
            {
                player.record_upgrade_production_spending(definition);
            }
            // CPP ProductionUpdate.cpp879-925: edge precedes addUpgrade /
            // giveUpgrade, including an already-recorded completion.
            interpreter
                .map(crate::game_logic::ScriptExecution::interpreter)
                .or_else(|| self.script_interpreter())
                .expect("research completion requires its driving interpreter")
                .events()
                .record_player_event(
                    generals_sim::scripting::events::PlayerEventKind::UpgradeCompleted,
                    pid as usize,
                    &upgrade_name,
                    producer_id.0,
                );
            if definition
                .as_ref()
                .is_some_and(|template| !template.get_display_name().is_empty())
            {
                self.present_host_upgrade_completion(team, pid, &upgrade_name, Some(producer_id));
            }
            if let Some(player) = self.players.get_mut(&pid) {
                player.complete_researched_upgrade(&upgrade_name, upgrade_type);
            }
            let affected = self
                .apply_host_upgrade_modules_from_source_with_interpreter_and_effects(
                    team,
                    pid,
                    &upgrade_name,
                    Some(producer_id),
                    interpreter,
                    effects,
                );
            // Player.cpp3035–3045: addUpgrade(COMPLETE) dirties local UI
            // after module callbacks, before ProductionUpdate records Academy.
            // OBJECT giveUpgrade does not execute this Player-specific edge.
            if upgrade_type == game_engine::common::system::upgrade::UpgradeType::Player && self.is_local_player(pid)
            {
                if let Some(ui) = effects.ui.as_deref_mut() {
                    ui.mark_control_bar_dirty();
                }
            }
            self.record_host_upgrade_completion(
                team,
                pid,
                &upgrade_name,
                Some(producer_id),
                affected,
            );
            if let (Some(player), Some(definition)) =
                (self.players.get_mut(&pid), definition.as_deref())
            {
                player.record_upgrade_production_academy(definition, self.frame);
            }
        }
        let selected_has_cameo = self
            .local_player_id()
            .and_then(|id| self.players.get(&id))
            .and_then(|player| player.selected_objects.first())
            .and_then(|id| self.objects.get(id))
            .is_some_and(|object| {
                object
                    .thing()
                    .template
                    .upgrade_cameo_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&upgrade_name))
            });
        if selected_has_cameo {
            if let Some(ui) = effects.ui.as_deref_mut() {
                ui.mark_control_bar_dirty();
            }
        }
        observe_before_retirement(self);
        if let Some(retained) = retained {
            if let Some(producer) = self.objects.get_mut(&producer_id).filter(|producer| {
                std::sync::Arc::ptr_eq(
                    &producer.visual_draw_identity_token,
                    &retained.producer_identity,
                )
            }) {
                if let Some(building) = producer.building_data.as_mut() {
                    building.retire_upgrade_entry(retained.entry_identity);
                }
            }
        }
        self.production_events
            .record_complete(producer_id, upgrade_name, ObjectId(0));
    }

    /// Wave 595: host unit production completion residual — spawn, door, exit delay,
    /// rally path. GameWorld sole-ticks progress; host still completes/spawns.
    /// Wave 608: via `host_apply_unit_production_completions`.
    pub(in super::super) fn apply_unit_production_completions(
        &mut self,
        unit_completions: Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)>,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_unit_production_completions_with_effects(
            unit_completions,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn apply_unit_production_completions_with_effects(
        &mut self,
        unit_completions: Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.host_apply_unit_production_completions_with_effects(unit_completions, ui)
    }

    /// Wave 615: host production unit spawn residual.
    ///
    /// Still host ObjectId authority (`create_object` + spawn log). GameWorld
    /// observes the created unit through the receiving host and production Complete channel after
    /// sole-tick readiness (Waves 614/608). Wave 679: successful IDs enter
    /// `host_production_spawn_ready_log` before door/notify/exit residual.
    /// Not full GW spawn-ID authority.

    /// Wave 740: rebuild-hole worker/structure spawn with optional GW entity bind.
    /// Under construction sole-tick, prefers free GW entity raw as ObjectId and
    /// binds without a second Spawn.
    /// Wave 741: missing GW entity raw under construction sole-tick is fail-closed
    /// (default). Incomplete harnesses may set
    /// GENERALS_RUNTIME_HOST_REBUILD_SPAWN_WITHOUT_GW_BIND=1.
    /// playable_claim stays false.
    pub(in super::super) fn host_spawn_rebuild_object(
        &mut self,
        template: &str,
        team: Team,
        owner_player_id: Option<u32>,
        spawn_pos: Vec3,
    ) -> Option<ObjectId> {
        self.host_spawn_rebuild_object_with_effects(
            template,
            team,
            owner_player_id,
            spawn_pos,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn host_spawn_rebuild_object_with_effects(
        &mut self,
        template: &str,
        team: Team,
        owner_player_id: Option<u32>,
        spawn_pos: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.create_object_for_owner_or_team_with_effects(
            template,
            team,
            owner_player_id,
            spawn_pos,
            None,
            effects,
        )
    }

    pub(in super::super) fn host_spawn_production_unit(
        &mut self,
        template: &str,
        team: Team,
        spawn_pos: Vec3,
    ) -> Option<ObjectId> {
        self.host_spawn_production_unit_with_owner(template, team, None, spawn_pos)
    }

    /// Complete a production queue for the exact player that owns its
    /// producer.  `team` remains in the lower-level spawning path for
    /// template/faction behavior, but must not choose between same-faction
    /// skirmish slots.
    pub(in super::super) fn host_spawn_production_unit_for_player(
        &mut self,
        template: &str,
        owner_player_id: u32,
        spawn_pos: Vec3,
    ) -> Option<ObjectId> {
        let team = self.players.get(&owner_player_id)?.team;
        self.host_spawn_production_unit_with_owner(template, team, Some(owner_player_id), spawn_pos)
    }

    fn host_spawn_production_unit_with_owner(
        &mut self,
        template: &str,
        team: Team,
        owner_player_id: Option<u32>,
        spawn_pos: Vec3,
    ) -> Option<ObjectId> {
        self.host_spawn_production_unit_with_effects(
            template,
            team,
            owner_player_id,
            spawn_pos,
            &mut Default::default(),
        )
    }

    pub(crate) fn host_spawn_production_unit_with_effects(
        &mut self,
        template: &str,
        team: Team,
        owner_player_id: Option<u32>,
        spawn_pos: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // C++ ThingFactory::newObject (ThingFactory.cpp:286-292) picks a
        // BuildVariations chassis before create.
        let template_owned = resolve_production_build_variation(self, template);
        let template = template_owned.as_str();
        // Wave 615: host production spawn residual.
        // Wave 736: under sole-tick, bind host ObjectId to GW pre-spawned entity
        // (entity-first).
        // Wave 737: when the GW entity raw id is free on the host, prefer it as the
        // production ObjectId so host ID space tracks GW entity-first spawns.
        // Wave 738: under sole-tick, spawn without a GW entity bind is fail-closed
        // (default). Incomplete harnesses may set
        // GENERALS_RUNTIME_HOST_PRODUCTION_SPAWN_WITHOUT_GW_BIND=1.
        // Collision on preferred id still falls back to allocate_object_id *with* bind.
        // playable_claim stays false.
        // Wave 761: entity-first ObjectId bind under production sole-tick OR
        // coupled shadow (dual path still prefers GW pre-spawned entity raw id).
        {}
        self.create_production_object_for_owner_or_team_with_effects(
            template,
            team,
            owner_player_id,
            spawn_pos,
            ui,
        )
    }

    /// Wave 595: host unit production completion residual — spawn, door, exit delay,
    /// rally path. GameWorld sole-ticks progress; host still completes/spawns.
    pub(in super::super) fn host_apply_unit_production_completions(
        &mut self,
        unit_completions: Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)>,
    ) -> generals_sim::GameLogicResult<()> {
        self.host_apply_unit_production_completions_with_effects(
            unit_completions,
            &mut Default::default(),
        )
    }

    pub(crate) fn host_apply_unit_production_completions_with_effects(
        &mut self,
        unit_completions: Vec<(Team, String, Vec3, Option<Vec3>, ObjectId)>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Wave 608: host production complete/spawn apply residual.
        // Wave 595: host unit production completion residual.
        for (team, template, spawn_pos, rally, producer_id) in unit_completions {
            // ProductionUpdate.cpp creates the unit, then immediately links it
            // to the factory before handing it to QueueProductionExitUpdate.
            // Preserve that relationship and the factory's exit-facing rather
            // than leaving a completed unit indistinguishable from a generic
            // script spawn.  The link is used by real airfield parking and by
            // presentation consumers that retain the producer identity.
            let Some(producer) = self.objects.get(&producer_id) else {
                // A completion is only valid while its producing building is
                // live.  Do not create a unit with a dangling producer id.
                log::warn!(
                    "Ignoring production completion for missing producer {:?} ({template})",
                    producer_id
                );
                continue;
            };
            let producer_birth = std::sync::Arc::downgrade(&producer.visual_draw_identity_token);
            let producer_orientation = producer.get_orientation();
            // Preserve a concrete player owner, and only use the compatibility
            // unique-team owner for genuinely ownerless legacy producers.
            let owner_player_id = self.player_owner_for_host_object(producer);
            // Wave 615: production unit spawn via host helper (still host ID authority).
            let new_id = match self.apply_production_authority_op_with_effects(
                ProductionAuthorityOp::SpawnUnit {
                    template: template.clone(),
                    team,
                    owner_player_id,
                    spawn_pos,
                },
                ui,
            )? {
                ProductionAuthorityResult::Spawned(id) => id,
                _ => None,
            };
            #[cfg(test)]
            if let Some(new_id) = new_id {
                spawn_callback_hook::run(self, producer_id, new_id);
            }
            if let Some(new_id) = new_id {
                // ThingFactory::newObject has already admitted the unit and
                // run creation callbacks. Keep that successful birth and its
                // committed effects, but do not attach it to a replacement
                // factory or apply the retired factory's orientation/exit data.
                if !self.objects.get(&producer_id).is_some_and(|producer| {
                    std::sync::Weak::ptr_eq(
                        &producer_birth,
                        &std::sync::Arc::downgrade(&producer.visual_draw_identity_token),
                    )
                }) {
                    continue;
                }
                let Some(new_birth) = self
                    .objects
                    .get(&new_id)
                    .map(|unit| std::sync::Arc::downgrade(&unit.visual_draw_identity_token))
                else {
                    continue;
                };
                if let Some((unit, partition)) = self.host_object_and_partition_mut(new_id) {
                    unit.producer_id = Some(producer_id);
                    unit.set_orientation_with_partition_owner(producer_orientation, partition);
                }

                // C++ `ParkingPlaceBehavior::exitObjectViaDoor` reserves an
                // authored m_spaces slot before a non-helipad aircraft leaves
                // its airfield.  Do not model that relation through a generic
                // building garrison: producer_id is retained only if the
                // exact producer controller could reserve real ParkingPlace
                // metadata for this completed aircraft.
                let airfield_output = self
                    .host_object(producer_id)
                    .is_some_and(|producer| producer.is_kind_of(KindOf::FSAirfield))
                    && self.host_object(new_id).is_some_and(|unit| {
                        unit.is_kind_of(KindOf::Aircraft)
                            || unit.object_type == ObjectType::Aircraft
                    });
                if airfield_output {
                    if self.reserve_produced_aircraft_parking_space(producer_id, new_id) {
                        let _ = self.place_produced_jet_at_parking_pose_with_effects(
                            producer_id,
                            new_id,
                            ui,
                        );
                    } else {
                        log::warn!(
                            "Production aircraft {:?} from airfield {:?} held: no ParkingPlace stall",
                            new_id,
                            producer_id
                        );
                        self.destroy_object_with_effects(new_id, ui)?;
                        continue;
                    }
                }

                // Position FX can destroy/recreate either endpoint. A numeric
                // ID replacement is not this factory completion's recipient.
                let same_birth = |id, birth: &std::sync::Weak<()>| {
                    self.objects.get(&id).is_some_and(|object| {
                        std::sync::Weak::ptr_eq(
                            birth,
                            &std::sync::Arc::downgrade(&object.visual_draw_identity_token),
                        )
                    })
                };
                if !same_birth(new_id, &new_birth) || !same_birth(producer_id, &producer_birth) {
                    continue;
                }
                self.production_events
                    .record_complete(producer_id, template.clone(), new_id);
                // Wave 679: production spawn ObjectId ready residual —
                // host door/notify/exit/path apply drains the ready log.
                self.record_production_spawn_completion(
                    new_id,
                    producer_id,
                    template,
                    [spawn_pos.x, spawn_pos.y, spawn_pos.z],
                    rally.map(|r| [r.x, r.y, r.z]),
                );
                self.apply_production_authority_op_with_effects(
                    ProductionAuthorityOp::ApplySpawnReadyCompletions,
                    ui,
                )?;
            }
        }
        Ok(())
    }

    /// DefaultProductionExitUpdate::getNaturalRallyPoint adds two cells
    /// radially. At an off-center door that can leave less than a vehicle's
    /// turning radius perpendicular to the wall. Only extend the final stop,
    /// in model space before the producer's rotation is applied.
    fn clear_vehicle_exit_wall(producer: &Object, unit: &Object, point: [f32; 3]) -> [f32; 3] {
        use crate::game_logic::HostGeometryType;
        use glam::Vec2;

        let wall = producer.geometry_info();
        let vehicle = unit.geometry_info();
        if !wall.authored
            || !vehicle.authored
            || !producer.is_kind_of(KindOf::Structure)
            || !unit.is_kind_of(KindOf::Vehicle)
            || unit.is_kind_of(KindOf::Infantry)
            || unit.is_kind_of(KindOf::Worker)
            || unit.is_kind_of(KindOf::Aircraft)
            || unit.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR != 0
        {
            return point;
        }

        let p = Vec2::new(point[0], point[1]);
        let radius = vehicle.bounding_circle_radius();
        if !p.is_finite() || p == Vec2::ZERO || !radius.is_finite() || radius <= 0. {
            return point;
        }
        let clearance = radius + 2.;
        let stop = if wall.geom_type == HostGeometryType::Box {
            let half = Vec2::new(wall.major_radius, wall.minor_radius);
            if !half.is_finite() || half.min_element() <= 0. {
                return point;
            }
            let closest = p.clamp(-half, half);
            let gap = p - closest;
            if gap.length_squared() >= clearance * clearance {
                return point;
            }
            if gap == Vec2::ZERO {
                // A point on or inside the footprint has no outward normal.
                // Leave through the face intersected by its authored bearing.
                if p.x.abs() * half.y >= p.y.abs() * half.x {
                    Vec2::new((half.x + clearance).copysign(p.x), p.y)
                } else {
                    Vec2::new(p.x, (half.y + clearance).copysign(p.y))
                }
            } else {
                closest + gap.normalize() * clearance
            }
        } else {
            let distance = wall.major_radius + clearance;
            if !distance.is_finite()
                || wall.major_radius <= 0.
                || p.length_squared() >= distance * distance
            {
                return point;
            }
            p.normalize() * distance
        };
        [stop.x, stop.y, point[2]]
    }

    /// C++ `Pathfinder::adjustCoordToCell` on the host XZ ground plane.
    fn factory_exit_coord_to_cell(
        &self,
        cell: crate::game_logic::pathfinding::GridPos,
        center_in_cell: bool,
        y: f32,
    ) -> Vec3 {
        let grid = &self.pathfinding_system.grid;
        let size = grid.grid_size();
        let origin = grid.origin();
        let bias = if center_in_cell { 0.5 } else { 0.05 };
        let mut pos = Vec3::new(
            origin.x + (cell.x as f32 + bias) * size,
            y,
            origin.z + (cell.y as f32 + bias) * size,
        );
        if let Some(h) = self.terrain_height_at(pos) {
            pos.y = h;
        }
        pos
    }

    /// C++ `Pathfinder::snapPosition` (AIPathfind.cpp:5082-5095).
    pub(in crate::game_logic) fn snap_factory_exit_position(
        &self,
        pos: Vec3,
        unit_radius: f32,
    ) -> Vec3 {
        let cell_size = self.pathfinding_system.grid.grid_size();
        let (_, center_in_cell) =
            crate::game_logic::PathfindingGrid::radius_and_center(unit_radius, cell_size);
        let mut adjust = pos;
        if !center_in_cell {
            adjust.x += cell_size * 0.5;
            adjust.z += cell_size * 0.5;
        }
        let cell = self.pathfinding_system.grid.world_to_grid(adjust);
        self.factory_exit_coord_to_cell(cell, center_in_cell, pos.y)
    }

    /// Check the newborn unit's footprint, team relationships and reachable
    /// layer before committing a custom rally (AIPathfind.cpp:5177-5226).
    pub(in crate::game_logic) fn adjust_factory_exit_destination(
        &self,
        unit: ObjectId,
        dest: Vec3,
    ) -> Option<Vec3> {
        let mover = self.objects.get(&unit)?;
        let owner = self.world_services.terrain();
        let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
        let grid = &self.pathfinding_system.grid;
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            self.map_loaded,
            self.terrain.as_ref(),
            grid,
        );
        grid.adjust_destination_for_object(
            mover,
            self.objects
                .read()
                .with_players(&self.players)
                .with_team_factory(&self.team_factory),
            dest,
            &ground,
        )
    }

    /// AIPlayer::onUnitProduced follows its current exit goal to team home
    /// with no ignored factory (C++ passes NULL for ignoreObstacle).
    pub(crate) fn follow_ai_production_home_path(&mut self, unit: ObjectId, path: &[Vec3]) {
        self.follow_exit_production_path(unit, path, None);
    }

    /// C++ `AIUpdateInterface::aiFollowExitProductionPath`.
    /// Ignore the producer, walk the authored points, and path through units.
    pub(in crate::game_logic) fn follow_exit_production_path(
        &mut self,
        unit_id: ObjectId,
        path: &[Vec3],
        ignore_producer: Option<ObjectId>,
    ) {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return;
        };
        // AIUpdateInterface::privateFollowPath checks mobility before changing state.
        if path.is_empty() || !unit.is_mobile_for_ai_command() {
            return;
        }
        // C++ AI_FOLLOW_EXITPRODUCTION_PATH clears adjust before the nested
        // move, so the first exit search does not spiral.
        unit.set_adjust_destinations(false);
        unit.set_can_path_through_units(true);
        // AIStates.cpp:3250 and AIUpdate.cpp:1674-1683 apply to every ground
        // production exit. A regular search from inside a factory can defer
        // the move or route vehicles sideways through the building.
        let ground_exit = ignore_producer.is_some()
            && unit.can_move()
            && !unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && unit.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR == 0;
        if ground_exit {
            let start = unit.get_position();
            let nodes = crate::game_logic::PathfindingSystem::leftover_compute_quick_path_nodes(
                start, path[0],
            );
            let mut route = crate::game_logic::pathfinding::PathRoute::from_coords(nodes);
            route.set_node_layer(0, Some(unit.pathfind_layer));
            route.set_node_layer(1, Some(1)); // LAYER_GROUND
            unit.requested_destination = Some(path[0]);
            unit.is_final_goal = path.len() == 1;
            unit.ignored_obstacle_id = ignore_producer;
            // Consume the exit-only permission before searching the rally leg.
            unit.set_can_path_through_units(false);
            self.apply_computed_unit_path(unit_id, start, path[0], route, false);
            self.start_move_sound(unit_id);
        } else {
            self.path_approach_with_state_ignoring(
                unit_id,
                path[0],
                AIState::Moving,
                ignore_producer,
            );
        }
        for &wp in path.iter().skip(1) {
            // The A*-installed end and the authored snapped point can differ
            // only in ground Y; C++ path cells live on the 2D ground grid
            // (AIUpdateInterface::aiFollowExitProductionPath), so compare X/Z.
            let already_at = self.objects.get(&unit_id).is_some_and(|unit| {
                let same_cell = |a: Vec3, b: Vec3| {
                    let dx = a.x - b.x;
                    let dz = a.z - b.z;
                    dx * dx + dz * dz < 0.1 * 0.1
                };
                unit.movement
                    .path
                    .last()
                    .is_some_and(|last| same_cell(*last, wp))
                    || unit
                        .movement
                        .target_position
                        .is_some_and(|dest| same_cell(dest, wp))
            });
            if already_at {
                // C++ Queue pushes the snapped natural twice so Red Guards
                // do not stack. A* append would collapse the duplicate; keep
                // the installed end's exact pose so both entries repeat it.
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    let end = unit
                        .movement
                        .path
                        .last()
                        .copied()
                        .or(unit.movement.target_position)
                        .unwrap_or(wp);
                    unit.movement.path.push(end);
                    if unit.movement.path_cursor.current().is_none() {
                        unit.movement.path_cursor.advance(&unit.movement.path);
                    }
                    if unit.movement.target_position.is_some_and(|dest| {
                        let dx = dest.x - wp.x;
                        let dz = dest.z - wp.z;
                        dx * dx + dz * dz < 0.1 * 0.1
                    }) {
                        unit.movement.target_position = Some(end);
                    }
                }
            } else {
                let _ = self.append_unit_waypoint(unit_id, wp);
            }
        }
        self.resolve_installed_path_layers(unit_id);
        // After the path is installed — move_object_with_pathfinding
        // clears this on new orders (C++ FollowPath onExit).
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            if let Some(node) = unit.movement.path_cursor.current()
                .and_then(|i| unit.movement.path.node(i))
                .map(|node| node.position)
            {
                unit.movement.target_position = Some(node);
                {}
            }
            if !ground_exit {
                unit.set_can_path_through_units(true);
            }
            unit.ignored_obstacle_id = ignore_producer;
            unit.is_attack_path = false;
            unit.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            // C++ AIFollowPathState::onEnter writes m_adjustFinal after
            // requestPath has already copied the pre-search false.
            unit.set_adjust_destinations(
                unit.movement.path_cursor.current().and_then(|i| unit.movement.path.node(i)).and_then(|n| n.next_optimized).is_none(),
            );
            unit.refresh_follow_path_extra_distance();
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            if !unit.movement.path.is_empty() {
                unit.set_status_moving(true);
            }
        }
        // computeQuickPath ok → leftover moveAlliesAwayFromDestination.
        self.move_allies_away_from_destination(unit_id, path[0]);
        // privateFollowPath setGoalPosition is the last node (AIUpdate.cpp:3373-3375).
        self.register_path_goal(unit_id, path[path.len() - 1]);
    }

    /// Wave 679: drain production-spawn ready log and apply host presentation residual
    /// (notify/door/exit/path) for the newly allocated host ObjectId.
    /// Still host ObjectId authority — not full GameWorld spawn-ID ownership.
    /// Preserve accepted factory callback order on this receiving match.
    pub(crate) fn record_production_spawn_completion(
        &mut self,
        unit: ObjectId,
        producer: ObjectId,
        template: String,
        spawn_pos: [f32; 3],
        rally: Option<[f32; 3]>,
    ) {
        self.production_spawn_completions.push(
            crate::game_logic::host_production_spawn_ready_log::HostProductionSpawnReadyEvent {
                unit,
                producer,
                template,
                spawn_pos,
                rally,
            },
        );
    }

    pub fn host_apply_production_spawn_ready_completions(
        &mut self,
    ) -> generals_sim::GameLogicResult<usize> {
        self.host_apply_production_spawn_ready_completions_with_effects(&mut Default::default())
    }

    pub(crate) fn host_apply_production_spawn_ready_completions_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<usize> {
        let events = std::mem::take(&mut self.production_spawn_completions);
        self.apply_spawn_ready_events(
            events,
            |world, id, ui| world.apply_create_modules_on_build_complete_with_effects(id, None, ui),
            ui,
        )
    }

    pub(crate) fn host_apply_production_spawn_ready_completions_with_build_complete(
        &mut self,
        mut on_build_complete: impl FnMut(&mut Self, ObjectId),
    ) -> generals_sim::GameLogicResult<usize> {
        // Wave 679: paid ProductionUpdate deliveries retain the drain boundary.
        let events = std::mem::take(&mut self.production_spawn_completions);
        self.apply_spawn_ready_events(
            events,
            |world, id, _| on_build_complete(world, id),
            &mut Default::default(),
        )
    }


    fn apply_spawn_ready_events(
        &mut self,
        events: impl IntoIterator<Item = crate::game_logic::host_production_spawn_ready_log::HostProductionSpawnReadyEvent>,
        mut on_build_complete: impl FnMut(
            &mut Self,
            ObjectId,
            &mut crate::game_logic::ScriptPresentationEffects<'_>,
        ),
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<usize> {
        let pose_frame = self.frame;
        let mut n = 0usize;
        let mut voice_create_played: std::collections::HashSet<ObjectId> =
            std::collections::HashSet::new();
        for ev in events {
            let new_id = ev.unit;
            let producer_id = ev.producer;
            let template = ev.template;
            let producer_exit_metadata = self
                .objects
                .get(&producer_id)
                .and_then(|producer| producer.thing().template.production_exit_metadata);
            let mut spawn_pos = Vec3::new(ev.spawn_pos[0], ev.spawn_pos[1], ev.spawn_pos[2]);
            let rally = ev.rally.map(|r| Vec3::new(r[0], r[1], r[2]));
            // Wave 739: under production sole-tick, GameWorld ready-log pose is
            // authoritative — do not reposition the unit here (host
            // create_object already placed at GW exit pose). Non-sole path
            // places at the exact transformed UnitCreatePoint (C++ Queue/Default
            // exitObjectViaDoor). Anti-stack is the doubled natural-rally
            // waypoint, not a spawn offset.

            // C++ ProductionUpdate door + CONSTRUCTION_COMPLETE residual on producer.
            // Completing a unit opens only the reserved ExitDoorType (DOOR_1..4).
            let reserved_door = self.aircraft_parking_stall(new_id).map(|slot| slot % 4);
            if let Some(prod) = self.objects.get_mut(&producer_id) {
                let now = self.frame.max(1);
                prod.set_construction_complete_condition_at(now);
                let door_count = crate::game_logic::host_production_buildable_command_residual::producer_num_door_animations(
                    &prod.template_name,
                );
                let door = reserved_door
                    .unwrap_or(prod.production_doors.active_index as usize)
                    .min(3);
                if door_count > 0 && prod.production_doors.phases[door] == 2 {
                    // C++ ProductionUpdate's `m_doorWaitOpenFrame = now` keeps
                    // an already-open reserved exit available for every member
                    // of the terminal QuantityModifier batch.  Do not restart
                    // the door-opening animation after a successful exit.
                    let wait = crate::game_logic::host_production_buildable_command_residual::producer_door_phase_duration(
                        &prod.template_name,
                        2,
                    );
                    prod.production_doors.phase_end_frames[door] = now.saturating_add(wait);
                } else if door_count > 0 && prod.production_doors.phases[door] == 0 {
                    prod.start_production_door_cycle_at(self.frame, door);
                    self.production_door_cycles = self.production_door_cycles.saturating_add(1);
                }
                // C++ QueueProductionExitUpdate mutates its own per-Object
                // delay/burst state after each successful exit.  This is not
                // a China/Barracks-name delay table.
                if let Some(metadata) = producer_exit_metadata.as_ref().filter(|m| m.is_queue()) {
                    prod.queue_exit_record(metadata);
                }
            }
            // SCIENCE_StealthFighter residual: record gated production spawn.
            if crate::game_logic::host_stealth_fighter::requires_stealth_fighter_science(&template)
            {
                self.stealth_fighter_science.record_production_spawn();
            }
            // Airfield outputs are placed by ParkingPlace exitObjectViaDoor:
            // ParkInHangars=Yes jets are already docked (is_parked_at_airfield);
            // ParkInHangars=No jets hold a reserved stall and taxi
            // hangarInternal -> parkingSpace, so neither may be repositioned
            // to the factory exit pose nor given the rally exit path.
            let parked_jet = self
                .objects
                .get(&new_id)
                .is_some_and(|unit| unit.is_parked_at_airfield())
                || self.aircraft_parking_stall(new_id).is_some();

            // Wave 739: sole-tick keeps create_object/GW exit pose; non-sole
            // applies factory exit pose residual at UnitCreatePoint (no spawn jitter).
            if !parked_jet {
                // C++ Default/SupplyCenter snap spawn Z to terrain. Queue keeps
                // transformed Z only when AllowAirborneCreation is set.
                // creationInAir is pre-snap Y != ground (QueueProductionExitUpdate.cpp:69-73).
                let queue_exit = producer_exit_metadata.is_some_and(|exit| exit.is_queue());
                // DefaultProductionExitUpdate.cpp:64-73 uses the building's
                // layer for both the initial height and pathfinding registration.
                let exit_layer = producer_exit_metadata
                    .filter(|exit| exit.is_default())
                    .and_then(|_| self.objects.get(&producer_id))
                    .map(|producer| producer.pathfind_layer);
                let ground_y = self.terrain_height_at(spawn_pos).map(|height| {
                    exit_layer.map_or(height, |layer| {
                        self.pathfinding_system
                            .grid
                            .layer_height_clipped(spawn_pos, layer, height)
                    })
                });
                let creation_in_air = queue_exit && ground_y.is_some_and(|h| spawn_pos.y != h);
                let snap_spawn_z = !producer_exit_metadata
                    .is_some_and(|exit| exit.is_queue() && exit.allow_airborne_creation);
                if snap_spawn_z {
                    if let Some(h) = ground_y {
                        spawn_pos.y = h;
                    }
                }
                if !self.set_owned_object_position_with_effects(new_id, spawn_pos, pose_frame, ui) {
                    continue;
                }
                if let Some(layer) = exit_layer {
                    self.set_owned_pathfinder_layer(new_id, layer);
                }
                // C++ QueueProductionExitUpdate.cpp:91-105: kick after snap when
                // creationInAir (not AllowAirborneCreation). startingForce =
                // producer velocity * newborn mass, then pitchRate = COM * 0.04.
                if creation_in_air {
                    let producer_vel = self
                        .objects
                        .get(&producer_id)
                        .map(|producer| producer.movement.velocity);
                    if let (Some(vel), Some(unit)) = (producer_vel, self.objects.get_mut(&new_id)) {
                        let mass = unit.physics_get_mass();
                        unit.apply_motive_force(vel * mass, self.frame);
                        const STARTING_PITCH_COEFF: f32 = 0.04;
                        unit.shock.pitch_rate = unit.center_of_mass_offset * STARTING_PITCH_COEFF;
                    }
                }
            }
            // C++ ExitInterface::exitObjectViaDoor → aiFollowExitProductionPath.
            // Queue snaps the natural rally and doubles it when no custom rally
            // is set so Red Guards do not stack. Custom rallies go through
            // adjustDestination. The producer is ignoreObstacle.
            if !parked_jet {
                let unit_radius = self
                    .objects
                    .get(&new_id)
                    .map(|unit| unit.selection_radius)
                    .unwrap_or(8.0);
                let ground_move = self.objects.get(&new_id).is_some_and(|unit| {
                    unit.locomotor_surfaces == 0
                        || unit.locomotor_surfaces & crate::game_logic::LOCO_SURFACE_GROUND != 0
                });
                let mut natural = if let Some(prod) = self.objects.get(&producer_id) {
                    if let Some(exit) = producer_exit_metadata {
                        let point = if exit.is_supply_center() {
                            exit.natural_rally_point
                        } else {
                            exit.natural_rally_point_with_path_offset(
                                generals_sim::pathfinding::PATHFIND_CELL_SIZE_F,
                            )
                        };
                        let [x, y, z] = if exit.is_default()
                            && rally.is_none()
                            && ground_move
                            && let Some(unit) = self.objects.get(&new_id)
                        {
                            Self::clear_vehicle_exit_wall(prod, unit, point)
                        } else {
                            point
                        };
                        prod.thing().transform_point(Vec3::new(x, z, y))
                    } else {
                        prod.get_position()
                            + prod.thing().get_direction_vector() * prod.selection_radius.max(10.0)
                    }
                } else {
                    spawn_pos
                };
                let is_queue = producer_exit_metadata.is_some_and(|exit| exit.is_queue());
                if is_queue {
                    natural = self.snap_factory_exit_position(natural, unit_radius);
                }
                let mut exit_path = vec![natural];
                if let Some(rally_point) = rally {
                    if producer_exit_metadata.is_some_and(|exit| exit.is_supply_center()) {
                        exit_path.push(rally_point);
                    } else if ground_move
                        && let Some(adj) = self.adjust_factory_exit_destination(new_id, rally_point)
                    {
                        exit_path.push(adj);
                    }
                } else if is_queue {
                    exit_path.push(natural);
                }
                self.follow_exit_production_path(new_id, &exit_path, Some(producer_id));
            }

            // SupplyCenterProductionExitUpdate performs the ordinary exit
            // route first, then forces only SupplyTruckAI-capable outputs into
            // their Wanting state, then GrantTemporaryStealth (cpp:114-126).
            // This completion path handles paid ProductionUpdate output.
            if producer_exit_metadata.is_some_and(|exit| exit.is_supply_center()) {
                let _ = self.force_supply_center_collector_wanting(new_id, producer_id);
                self.grant_supply_center_exit_temporary_stealth(producer_id, new_id);
            }
            // ProductionUpdate.cpp:798-825 exits before notifying Player/AI
            // and Create modules. AI home/dock orders must not be overwritten
            // by a factory exit installed after onBuildComplete.
            // C++ VoiceCreated + UnitReady residual.
            self.notify_unit_production_complete_with_build_complete(
                new_id,
                producer_id,
                &template,
                ui,
                |world, id, effects| on_build_complete(world, id, effects),
            )?;
            // C++ ProductionUpdate.cpp:827-832: first unit of a QuantityModifier
            // batch also plays per-unit VoiceCreate (before oneProductionSuccessful).
            if voice_create_played.insert(producer_id) {
                if let Some(unit) = self.objects.get(&new_id) {
                    if let Some(event) =
                        crate::game_logic::audio_dispatch_impl::resolve_receiving_unit_voice(
                            unit.get_template(),
                            crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Create,
                        )
                    {
                        let pos = unit.get_position();
                        self.queue_audio_event(
                            crate::game_logic::game_logic::AudioEventRequest::new(&event)
                                .with_object(new_id)
                                .with_position(pos)
                                .with_priority(141),
                        );
                    }
                }
            }
            n = n.saturating_add(1);
        }
        Ok(n)
    }

    /// Spawns each active skirmish/SP player's starting construction unit near their
    /// base if they do not already own a matching mobile builder.
    pub(crate) fn spawn_skirmish_starting_units(&mut self) {
        self.spawn_skirmish_starting_units_with_effects(&mut Default::default())
    }

    pub(crate) fn spawn_skirmish_starting_units_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) = self.spawn_skirmish_starting_units_with_effects_checked(effects) {
            log::error!("{error}");
        }
    }

    pub(crate) fn spawn_skirmish_starting_units_with_effects_checked(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_faction_skirmish_residual::{
            find_player_template_by_side, find_player_template_residual,
        };

        let mut player_ids: Vec<u32> = self.players.keys().copied().collect();
        player_ids.sort_unstable();

        for pid in player_ids {
            let Some(player) = self.players.get(&pid).cloned() else {
                continue;
            };
            if !player.is_alive || player.team == Team::Neutral {
                continue;
            }

            // GameLogic.cpp:1916–1972 places starters only for occupied
            // GameInfo slots. The opponent already owns an authored base.
            if self.is_challenge_session() && player.script_identity() != Some("player0") {
                continue;
            }

            // C++ GameLogic uses the Player's exact PlayerTemplate for both
            // StartingBuilding and StartingUnit0..9.  A selected General must
            // never degrade to the base-side residual table merely because a
            // late Common-store lookup failed.
            let selected_template = self.player_template_identity(pid).cloned();
            let (starting_building, starting_units, exact_player_template) = if selected_template
                .is_some()
            {
                let Some(template) = self.resolved_player_template(pid) else {
                    log::error!(
                        "Rejecting selected PlayerTemplate starter spawn for player {}: identity no longer resolves",
                        pid
                    );
                    continue;
                };
                (
                    template.get_starting_building().to_string(),
                    (0..game_engine::common::rts::player_template::MAX_MP_STARTING_UNITS)
                        .map(|index| template.get_starting_unit(index as i32).to_string())
                        .collect::<Vec<_>>(),
                    true,
                )
            } else {
                let side = match player.team {
                    Team::USA => "America",
                    Team::China => "China",
                    Team::GLA => "GLA",
                    Team::Neutral => continue,
                };
                let residual = find_player_template_by_side(side)
                    .or_else(|| find_player_template_residual("FactionAmerica"));
                let Some(residual) = residual else {
                    log::warn!(
                        "Skirmish starting unit residual: no player template for side={} player={}",
                        side,
                        pid
                    );
                    continue;
                };
                (
                    residual.starting_building.to_string(),
                    residual
                        .starting_units
                        .iter()
                        .map(|unit| (*unit).to_string())
                        .collect::<Vec<_>>(),
                    false,
                )
            };

            // --- Starting building (C++ placeNetworkBuildingsForPlayer) ---
            // GameLogic.cpp:524-553: the starting yard is placed at
            // Player_N_Start for every occupied slot. Pre-placed player objects
            // (scouts, bunkers, even a matching command center) never suppress
            // it; a missing start waypoint, an empty template or a failed
            // creation skips the player and the starting units with it. This
            // spawner can run twice within one map load, so the per-load
            // roster reproduces the single C++ startNewGame pass.
            if !self.skirmish_starter_players.insert(pid) {
                continue;
            }

            // GameLogic.cpp:530-541: Player_%d_Start is 1-based off the slot
            // start position. Retail has no first-waypoint or pre-placed-object
            // fallback; the environment seed remains an explicit host-only
            // mapless testing hook.
            let want_idx = if player.start_position >= 0 {
                player.start_position as u32
            } else {
                pid
            };
            // Prefer already-parsed map settings so load_map does not
            // RefPack-decompress the chunky map again per player.
            // C++ TerrainLogic::loadMap (TerrainLogic.cpp:1248-1262)
            // opens the .map once via CachedFileInputStream.
            let waypoint_pos = self
                .cached_player_start_waypoints()
                .or_else(|| {
                    super::super::script_loader::parse_player_start_waypoints(&self.map_name).ok()
                })
                .and_then(|starts| {
                    starts
                        .iter()
                        .find(|(idx, _, _)| *idx == want_idx)
                        .map(|(_, wp, _)| *wp)
                });
            let seed_without_waypoint =
                std::env::var_os("GENERALS_RUNTIME_HOST_SEED_STARTING_BUILDING").is_some_and(|v| {
                    let s = v.to_string_lossy();
                    !(s.is_empty()
                        || s == "0"
                        || s.eq_ignore_ascii_case("false")
                        || s.eq_ignore_ascii_case("no"))
                });
            let fallback_pos = seed_without_waypoint.then(|| {
                let (bmin, bmax) = self.world_bounds();
                let t = (pid as f32 + 1.0) / (self.players.len().max(1) as f32 + 1.0);
                Vec3::new(
                    bmin.x + (bmax.x - bmin.x) * t,
                    0.0,
                    bmin.z + (bmax.z - bmin.z) * 0.2,
                )
            });
            let Some(mut base_pos) = waypoint_pos
                .map(|wp| Vec3::new(wp.x, wp.z, wp.y))
                .or(fallback_pos)
            else {
                // GameLogic.cpp:543-546: no starting waypoint, no starters.
                continue;
            };
            // C++ pos.z = TheTerrainLogic->getGroundHeight(pos.x, pos.y).
            if let Some(h) = self.terrain_height_at(Vec3::new(base_pos.x, 0.0, base_pos.z)) {
                base_pos.y = h;
            }

            // GameLogic.cpp:549-550: no starting building template, no starters.
            if starting_building.is_empty() {
                continue;
            }
            self.ensure_ai_faction_templates(player.team);
            // GameLogic.cpp:552-553: when the yard cannot be created, the
            // starting units are skipped with it.
            let Some(yard_id) =
                self.create_skirmish_starter(&starting_building, pid, base_pos, true, effects)?
            else {
                continue;
            };
            log::info!(
                "Wave 831/832: seeded starting building {} for player {} at {:?}",
                starting_building,
                pid,
                base_pos
            );
            // GameLogic.cpp:555-556 -> Player.cpp:1636-1658
            // Player::onStructureConstructionComplete at frame zero: census
            // invalidation after placement, power admission and the
            // AIPlayer::onStructureProduced callback. The factory already
            // recorded ScoreKeeper statistics and money spent, blocked the
            // pathfinder footprint and ran BuildComplete Create modules, so
            // only the Player-owned arms the starter purpose skips run here.
            if effects.script_interpreter().is_some() || self.script_interpreter().is_some() {
                self.notify_script_object_count_changed(effects.script_interpreter())?;
            }
            self.admit_completed_structure_power(yard_id);
            self.notify_owned_ai_structure_produced_with_effects(yard_id, None, effects);

            // C++ uses conYard->getGeometryInfo().getBoundingSphereRadius().
            let building_radius = self
                .objects
                .get(&yard_id)
                .map(|object| object.geometry_info().bounding_sphere_radius());

            // C++ placeNetworkBuildingsForPlayer: units at Player_%d_Rally when present.
            let rally_pos = self.player_rally_spawn_pos(want_idx);
            // --- Starting units 0..9 (C++ GameLogic.cpp:568-585 / MAX_MP_STARTING_UNITS) ---
            // Loop directly over StartingUnit0..9 without compacting empty slots,
            // injecting KindOf::Selectable, or substituting a fallback dozer/worker
            // when a template fails to create.
            for unit_name in starting_units.iter().map(String::as_str) {
                if unit_name.is_empty() {
                    continue;
                }
                // GameLogic.cpp:568-592 — every non-empty StartingUnitN is created
                // unconditionally; there is no existence check against pre-placed
                // units or other builders, so duplicates are preserved like C++.

                // GameLogic.cpp:578: every successive starting-unit placement
                // queries after the previous birth's dirty partition phase.
                self.update_owned_partition_with_effects(effects)?;

                // GameLogic.cpp:563-578 — positions are always relative to the
                // freshly placed yard: findPositionAround the rally waypoint
                // (or the yard center offset by half its bounding radius) with
                // the yard's bounding circle radius. A failed search skips the
                // unit; there is no offset fallback placement.
                let Some(radius) = building_radius else {
                    break;
                };
                let center = rally_pos.unwrap_or(base_pos + Vec3::new(0.0, 0.0, -radius / 2.0));
                let Some(mut unit_pos) = self.find_owned_starting_unit_position(center, radius, unit_name)
                else {
                    continue;
                };
                if let Some(h) = self.terrain_height_at(Vec3::new(unit_pos.x, 0.0, unit_pos.z)) {
                    unit_pos.y = h;
                }
                if let Some(id) = self.create_skirmish_starter(
                    unit_name, pid, unit_pos, false, effects,
                )? {
                    // GameLogic.cpp:582-585 -> Player.cpp:1558-1570
                    // Player::onUnitCreated: the script census invalidates after
                    // placement and the ScoreKeeper entry was already recorded
                    // by the starter factory scoring. C++ passes a null factory
                    // to AIPlayer::onUnitProduced, which returns before any
                    // work-order or dozer bookkeeping (AIPlayer.cpp:1028-1031).
                    if effects.script_interpreter().is_some() || self.script_interpreter().is_some()
                    {
                        self.notify_script_object_count_changed(effects.script_interpreter())?;
                    }
                    log::info!(
                        "Wave 832: starting unit player={} team={:?} spawned {} id={:?}",
                        pid,
                        player.team,
                        unit_name,
                        id
                    );
                }
            }
        }

        Ok(())
    }
}

/// C++ ThingFactory.cpp:286-292 GameLogicRandomValue over BuildVariations.
fn resolve_production_build_variation(logic: &GameLogic, template: &str) -> String {
    // ThingFactory::newObject (ThingFactory.cpp:286-292) resolves the source
    // template before drawing. HashMap lookup preserves ThingFactory's exact,
    // case-sensitive name identity within this receiving session.
    let Some(source) = logic.templates.get(template) else {
        return template.to_string();
    };
    let variations = source.build_variations.as_slice();
    if variations.is_empty() {
        return template.to_string();
    }

    // Retail draws exactly once before resolving the selected name. A missing
    // selected template falls back to the source without retrying or redrawing.
    let max = variations.len().saturating_sub(1) as i32;
    let index = logic.logic_random.next_int(0, max) as usize;
    let Some(name) = variations.get(index) else {
        return template.to_string();
    };
    if logic.templates.contains_key(name) {
        name.clone()
    } else {
        template.to_string()
    }
}

#[cfg(test)]
#[path = "allied_construction_tests.rs"]
mod allied_construction_tests;

#[cfg(test)]
#[path = "upgrade_accounting_tests.rs"]
mod upgrade_accounting_tests;

impl GameLogic {
    pub(in super::super) fn host_spawn_rebuild_object_with_effects_checked(
        &mut self,
        template: &str,
        team: Team,
        owner_player_id: Option<u32>,
        spawn_pos: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_for_owner_or_team_with_effects_checked(
            template,
            team,
            owner_player_id,
            spawn_pos,
            None,
            effects,
        )
    }
}

#[cfg(test)]
#[path = "production_variation_owner_tests.rs"]
mod production_variation_owner_tests;

/// Test-only stand-in for a ThingFactory creation callback that runs inside
/// `SpawnUnit` with mutable world access (e.g. one that replaces the producer
/// at the same ObjectId). Production builds compile no hook.
#[cfg(test)]
pub(crate) mod spawn_callback_hook {
    use super::*;
    type Hook = Box<dyn FnMut(&mut GameLogic, ObjectId, ObjectId)>;
    // cfg(test) repeated on the macro so count_globals.sh attributes it as test-only
    // (its module-body walk misses pub(crate) mod under #[cfg(test)]).
    #[cfg(test)]
    thread_local! {
        static HOOK: std::cell::RefCell<Option<Hook>> = std::cell::RefCell::new(None);
    }
    pub(crate) fn install(hook: impl FnMut(&mut GameLogic, ObjectId, ObjectId) + 'static) {
        HOOK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    }
    pub(crate) fn clear() {
        HOOK.with(|h| *h.borrow_mut() = None);
    }
    pub(super) fn run(logic: &mut GameLogic, producer: ObjectId, newborn: ObjectId) {
        let hook = HOOK.with(|h| h.borrow_mut().take());
        if let Some(mut hook) = hook {
            hook(logic, producer, newborn);
            HOOK.with(|h| {
                let mut slot = h.borrow_mut();
                if slot.is_none() {
                    *slot = Some(hook);
                }
            });
        }
    }
}

#[cfg(test)]
#[path = "production_replace_self_callback_tests.rs"]
mod production_replace_self_callback_tests;
