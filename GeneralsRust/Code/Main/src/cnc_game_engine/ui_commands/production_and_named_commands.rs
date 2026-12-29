impl CnCGameEngine {
    pub(super) fn place_structure_from_ui(&mut self, template_name: &str, location: glam::Vec3) {
        self.confirm_structure_placement(template_name, location, None);
    }

    pub(super) fn confirm_structure_placement(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        line_end: Option<glam::Vec3>,
    ) -> bool {
        self.confirm_build_order(template_name, location, line_end, false)
    }

    pub(super) fn confirm_build_order(
        &mut self, template_name: &str, location: glam::Vec3,
        line_end: Option<glam::Vec3>, from_layout: bool,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;

        let template = resolve_ui_structure_template_name(template_name);
        if template.is_empty()
            || !location.x.is_finite()
            || !location.z.is_finite()
            || line_end.is_some_and(|end| !end.is_finite())
        {
            return false;
        }

        // Prefer presentation local player/team freeze; selected from engine selection residual.
        let player_id = self.local_player_id_for_ui();
        let team = self.local_team_for_ui();

        // Selection via presentation-first ui_selected_ids.
        let mut selected = self.ui_selected_ids(player_id);
        // C++ PlaceEventTranslator.cpp:160-164 — the confirm builds with the
        // armed pending place source; it never re-picks a different builder.
        // Structure place builder threads the armed source.
        let armed_source = self
            .orders.pending_structure_placement
            .as_ref()
            .and_then(|pending| pending.source);
        let orientation = self.orders.pending_structure_placement.as_ref().map_or_else(
            || self.game_logic.placement_preview_facts(&template).0,
            |pending| pending.facing,
        );
        if let Some(source) = armed_source {
            // Thread the armed source like the sneak-attack branch below.
            selected = vec![source];
        } else {
            let is_dozer = |id: crate::game_logic::ObjectId| self.ui_object_is_dozer(id);
            let dozers: Vec<_> = selected
                .iter()
                .copied()
                .filter(|&id| is_dozer(id))
                .collect();

            if !dozers.is_empty() {
                selected = dozers;
            }
            // C++ residual: if no builder in selection, auto-pick nearest friendly dozer/worker.
            if selected.is_empty() || !selected.iter().any(|&id| is_dozer(id)) {
                if let Some(auto) = self.find_nearest_friendly_dozer(player_id, location) {
                    selected = vec![auto];
                    self.host_set_selection(player_id, selected.clone());
                }
            }
        }

        if selected.is_empty() {
            // C++ PlaceEventTranslator.cpp:70-77 — a missing builder cancels the
            // whole placement; it is never silently re-armed for another try.
            log::info!("PlaceStructureAt {template_name} canceled — no construct builder");
            self.host.last_gameplay_cmd = "construct_fail_no_dozer".into();
            self.cancel_structure_placement_from_ui();
            return false;
        }

        let builder_id = selected.first().copied();
        // PlaceEventTranslator asks CanMake before location legality. Resolve
        // it from the receiving producer, including the exact transient
        // ProductionUpdate button installed by SPECIAL_POWER_CONSTRUCT.
        let cmt = builder_id.map(|id| self.game_logic.can_make_unit_for_place(id, &template));
        if let Some(cmt) =
            cmt.filter(|cmt| *cmt != game_engine::common::system::build_assistant::CanMakeType::Ok)
        {
            if self.report_placement_can_make_failure(cmt) {
                return false;
            }
            self.cancel_structure_placement_from_ui();
            return false;
        }

        // C++ confirms canMakeUnit before isLocationLegalToBuild.
        // The player can turn the footprint without moving the cursor. Recheck
        // the released orientation even if a preview was cached this frame.
        let lbc = self.with_native_camera_input_effects(|logic, effects, _| {
            use crate::game_logic::host_production_buildable_command_residual::{
                LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
            };
            logic.legal_build_code_at_angle_for_builder_ex_with_effects(
                team, location, &template, orientation, builder_id,
                LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
                effects,
            )
        });

        if lbc != LBC_OK {
            if self.orders.pending_structure_placement.is_none() {
                self.arm_structure_placement(template_name, builder_id);
            } else {
                self.clear_structure_placement_anchor();
            }
            // C++ InGameUI::displayCantBuildMessage resolves the chosen label.
            let (cpp_key, _) = placement_error(lbc);
            let (msg, _) = self.receiving_game_text(cpp_key);
            // The modern hint over the battlefield already gives the reason.
            #[cfg(gpui_menu_native)]
            let told = self.modern_production_enabled() && self.native_bar_visible();
            #[cfg(not(gpui_menu_native))]
            let told = false;
            if !told {
                self.host_push_info_message(&msg);
            }
            if let Some(id) = builder_id {
                play_host_illegal_place_feedback(self, id);
            }

            return false;
        }

        if let Some(source_id) = builder_id {
            if let Some(pending) = self
                .game_logic
                .pending_special_power_construction_for_template(source_id, &template)
            {
                let Some(power_type) = crate::command_system::special_power_type_from_template_name(
                    &pending.special_power_name,
                ) else {
                    self.host_reject_control_bar_request(
                        "admitted special-power construction lost its power mapping",
                    );
                    self.cancel_structure_placement_from_ui();
                    return false;
                };
                self.host_admit_user_command(crate::command_system::GameCommand {
                    command_type: crate::command_system::CommandType::DoSpecialPowerWithMetadata {
                        power_type,
                        special_power_name: pending.special_power_name,
                        command_button_name: pending.command_button_name,
                        options_bits: pending.options_bits,
                        source_object_id: source_id.0,
                        target: crate::command_system::PowerTarget::LocationFacing {
                            pos: location,
                            angle: orientation,
                        },
                    },
                    player_id,
                    command_id: 0,
                    timestamp: crate::platform::wall_time_now(),
                    selected_units: selected.clone(),
                    modifier_keys: crate::command_system::ModifierKeys::default(),
                });
                self.cancel_structure_placement_from_ui();
                return true;
            }
        }

        let previous_site = self.orders.pending_structure_placement.as_ref().and_then(|p| p.grid_sites[0]);
        self.cancel_structure_placement_from_ui();
        if let Some(builder_id) = builder_id.filter(|id| Some(*id) != armed_source) {
            self.game_logic.clear_special_power_construction(builder_id);
        }
        // C++ InGameUI.cpp:2981 protects the next alternate-mouse blank LMB.
        self.host_set_prevent_left_click_deselection(true);
        self.play_sound_effect(SoundType::Command);

        // Keep the same builder and facing for consecutive Shift placements.
        if !from_layout && self.modern_shift_order() && line_end.is_none() {
            self.arm_structure_placement(template_name, builder_id);
            self.apply_structure_placement_angle(orientation);
            if !self.is_wall_structure_template(template_name)
                && let Some(next) = self.orders.pending_structure_placement.as_mut()
            {
                next.grid_sites = [Some(location), previous_site];
            }
        }
        // A builder at work finishes what it is on and then does this one.
        let after_present_work = builder_id.is_some_and(|id| self.builder_has_a_site(id));
        let command_type = match line_end {
            Some(end) => crate::command_system::CommandType::DozerConstructLineFacing {
                template_name: template,
                start: location,
                end,
                orientation,
            },
            None => crate::command_system::CommandType::DozerConstruct {
                template_name: template,
                location,
                orientation,
            },
        };
        self.admit_order(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        }, from_layout || after_present_work || self.modern_shift_order());
        true
    }

    /// C++ retains placement for failures that show a retry message.
    pub(super) fn report_placement_can_make_failure(
        &mut self,
        failure: game_engine::common::system::build_assistant::CanMakeType,
    ) -> bool {
        use game_engine::common::system::build_assistant::CanMakeType;
        if failure == CanMakeType::NoMoney {
            let player_id = self.local_player_id_for_ui();
            self.game_logic.try_eva_insufficient_funds(player_id);
        }
        if let Some(key) = failure.placement_failure_message() {
            let (message, _) = self.receiving_game_text(key);
            self.host_push_info_message(&message);
            true
        } else {
            false
        }
    }

    /// HDB targeting is armed from the frozen presentation frame.  The live
    /// executor repeats C++ ActionManager authority later; this preflight only
    /// prevents a stale control-bar click from manufacturing a cursor for a
    /// name-matched Hacker whose paired module is missing, paused, or cooling
    /// down.
    pub(super) fn host_control_bar_selection_has_ready_hacker_disable(
        &self,
        selected: &[crate::game_logic::ObjectId],
    ) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        selected.iter().any(|id| {
            frame.objects.iter().any(|object| {
                object.id == *id
                    && frame.is_owned_by_local(object)
                    && !object.destroyed
                    && !object.construction.sold
                    && !object.disables.disabled
                    && object.capture.hacker_disable_building_capable
                    && object.capture.hacker_disable_building_ready
            })
        })
    }

    pub(super) fn host_reject_control_bar_request(&mut self, reason: &str) {
        // C++ leftover-WND rejects are silent except CanMake `GUI:*` labels.
        debug!("Control Bar host request rejected: {reason}");
    }

    /// Cancel production queue head on selected producers (Delete key).
    pub(super) fn cancel_selected_production_queue_head(&mut self) -> bool {
        let player_id = self.current_player_id;
        // Selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return false;
        }
        let mut any = false;
        for id in selected {
            if self.host_queue_cancel_production_head(id) {
                any = true;
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
        any
    }

    /// Cancel entire production queue on selected producers (Ctrl+Delete).
    pub(super) fn cancel_all_selected_production(&mut self) -> bool {
        let player_id = self.current_player_id;
        // Selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return false;
        }
        let mut any = false;
        for id in selected {
            // Commands execute later, so snapshot the displayed queue length
            // before admission. Repeating positional index zero is intentional:
            // each executed command removes the then-current head, matching the
            // synchronous drain order without mutating the world at input time.
            let queue_len = if self.last_presentation_frame.is_none() {
                self.game_logic
                    .host_object(id)
                    .and_then(|object| object.work.building_data.as_ref())
                    .map(|building| building.production_queue.len())
                    .unwrap_or(0)
            } else {
                self.presentation_ro(id)
                    .map(|object| object.production.queue.len())
                    .unwrap_or(0)
            };
            for _ in 0..queue_len {
                if self.host_queue_cancel_production_head(id) {
                    any = true;
                }
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
        any
    }

    pub(super) fn cancel_unit_production_from_ui(
        &mut self,
        template_name: &str,
        production_id: u32,
        queue_index: usize,
    ) {
        let _ = template_name;
        let player_id = self.current_player_id;
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return;
        }
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        let targets = if producers.is_empty() {
            selected
        } else {
            producers
        };
        // C++ ControlBarCommandProcessing.cpp:466-479 — cancel the clicked
        // slot productionID. Host ProductionItem aliases production_id as index.
        let cancel_index = if production_id != 0 {
            production_id as usize
        } else {
            queue_index
        };
        let mut any = false;
        // C++ ControlBarCommandProcessing.cpp:469-479 — one producer, one slot.
        if let Some(&id) = targets.first() {
            if self.host_queue_cancel_production_at_index(player_id, id, cancel_index) {
                any = true;
            }
        }
        if any {
            self.play_sound_effect(SoundType::Command);
        }
    }

    pub(super) fn cancel_upgrade_production_from_ui(
        &mut self,
        upgrade_name: &str,
        _production_id: u32,
        _queue_index: usize,
    ) {
        let player_id = self.current_player_id;
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            return;
        }
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        let targets = if producers.is_empty() {
            selected
        } else {
            producers
        };
        // C++ ControlBarCommandProcessing.cpp:592-601 — MSG_CANCEL_UPGRADE
        // by name on the single UI producer. Do not also cancel_at_index:
        // execute_cancel_upgrade already refunds and strips the queue entry.
        if let Some(&id) = targets.first() {
            self.host_admit_user_command(crate::command_system::GameCommand {
                command_type: crate::command_system::CommandType::CancelUpgrade {
                    upgrade_name: upgrade_name.to_string(),
                },
                player_id,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: vec![id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
        }
    }

    pub(super) fn modern_production_enabled(&self) -> bool {
        // The displayed mode owns density and group actions between ticks.
        self.modern_camera_enabled()
            && self.live_multiplayer.is_none()
            && matches!(
                self.presentation_or_live_game_mode(),
                crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish
            )
    }

    pub(super) fn queue_unit_production_from_ui(&mut self, template_name: &str, quantity: u32) {
        if template_name.trim().is_empty() || quantity == 0 {
            return;
        }
        let player_id = self.local_player_id_for_ui();
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty() {
            log::debug!(
                "QueueUnitProduction ignored — no selection for '{}'",
                template_name
            );
            return;
        }
        // Prefer constructed producers in selection (presentation-first).
        let producers: Vec<_> = selected
            .iter()
            .copied()
            .filter(|&id| self.ui_object_can_produce(id))
            .collect();
        if self.modern_production_enabled() && producers.len() > 1 {
            let Some(frame) = self.last_presentation_frame.as_ref() else { return };
            let lanes = producers.iter().filter_map(|&id| {
                let producer = self.presentation_ro(id)?;
                if !frame.is_owned_by_local(producer) || producer.construction.sold || producer.disables.disabled {
                    return None;
                }
                // Multiple clicks during a planning pause share a frozen frame.
                // Include commands already admitted but not executed yet.
                let mut depth = producer.production.queue.len();
                for queued in &self.game_logic.command_queue {
                    if queued.player_id == player_id && queued.selected_units.contains(&id) {
                        use crate::command_system::CommandType;
                        match &queued.command_type {
                            CommandType::QueueUnitCreate { quantity, .. } => {
                                depth = depth.saturating_add(*quantity as usize);
                            }
                            CommandType::QueueUpgrade { .. } => depth = depth.saturating_add(1),
                            CommandType::CancelProductionAtIndex { .. } => depth = depth.saturating_sub(1),
                            _ => {}
                        }
                    }
                }
                Some((id, depth, producer.production.paused))
            });
            let batches = distribute_training(lanes, quantity);
            // QueueUnitCreate in retail replays has no factory ID. Bracket each
            // batch with the same silent selection messages a player can issue.
            // UI selection never changes and replay follows the same FIFO.
            if !batches.is_empty() {
                for (id, count) in batches {
                    self.host_admit_selection_command(player_id, vec![id], false);
                    self.admit_training(player_id, vec![id], template_name, count);
                }
                self.host_admit_selection_command(player_id, selected, false);
            }
            return;
        }
        let units = if producers.is_empty() { selected } else { producers };
        self.admit_training(player_id, units, template_name, quantity);
    }

    pub(super) fn admit_training(
        &mut self,
        player_id: u32,
        units: Vec<crate::game_logic::ObjectId>,
        template_name: &str,
        quantity: u32,
    ) {
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::QueueUnitCreate {
                template_name: template_name.to_string(),
                quantity,
            },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: units,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// C++ ControlBar named command button (Upgrade/Cancel/Stop/…).

    pub(super) fn arm_pending_unit_ability(&mut self, ability: PendingUnitAbility) {
        if self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        self.orders.pending_map_command = Some(PendingMapCommand::UnitAbility(ability));
        self.arm_radius_cursor_for_pending("OFFENSIVE_SPECIALPOWER");
    }

    pub(super) fn issue_view_command_center_from_ui(&mut self) -> bool {
        if self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        play_named_command_button_unit_specific_sound(self, "Command_ViewCommandCenter");
        self.with_native_camera_input_effects(|world, effects, _input| {
            execute_named_view_command_center(world, effects)
        })
    }

    pub(super) fn issue_named_command_from_ui(&mut self, command_name: &str) {
        let Some(command_type) = crate::command_system::command_type_from_button_name(command_name)
        else {
            log::debug!("IssueCommand unmapped: {command_name}");
            return;
        };
        if matches!(command_type, crate::command_system::CommandType::ViewCommandCenter) {
            self.issue_view_command_center_from_ui();
            return;
        }

        if self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        // C++ ControlBarCommandProcessing.cpp:183-189 — every command-button
        // activation plays UnitSpecificSound with the local player index.
        play_named_command_button_unit_specific_sound(self, command_name);

        // C++ ControlBar: AttackMove toggles InGameUI::m_attackMoveToMode
        // (ControlBarCommandProcessing.cpp:608 -> CommandXlat.cpp:3178), and
        // clears after the map click (CommandXlat.cpp:3690, 3762).
        match command_type {
            crate::command_system::CommandType::AttackMoveTo { .. } => {
                self.toggle_attack_move_from_ui();
                return;
            }
            crate::command_system::CommandType::Guard { mode, .. } => {
                self.orders.pending_map_command = Some(PendingMapCommand::Guard(mode));
                self.arm_radius_cursor_for_pending("GUARD_AREA");
                return;
            }
            crate::command_system::CommandType::SetRallyPoint { .. } => {
                self.orders.pending_map_command = Some(PendingMapCommand::SetRallyPoint);
                self.arm_radius_cursor_for_pending("FRIENDLY_SPECIALPOWER");
                return;
            }
            crate::command_system::CommandType::CombatDrop { .. } => {
                self.orders.pending_map_command = Some(PendingMapCommand::CombatDrop(
                    PendingCombatDropCommand::position_only(),
                ));
                self.arm_radius_cursor_for_pending("COMBATDROP");
                return;
            }
            crate::command_system::CommandType::DoSpecialPower { ref power_type, .. }
                if generals_sim::command::special_power_is_no_target(power_type) =>
            {
                // Leftover ActionManager::can_do_special_power / C++ CommandXlat
                // no-option MSG_DO_SPECIAL_POWER. CIA, CommunicationsDownload,
                // DetonateDirtyNuke, RemoteCharges detonate, BattlePlan*, Baikonur.
            }
            crate::command_system::CommandType::DoSpecialPower { power_type, .. } => {
                // Resolve SW type from selected ready structure.
                // Named buttons (SpySatellite, ParticleCannon, …) prefer their type.
                let player_id = self.current_player_id;
                // Selection via presentation-first ui_selected_ids.
                let selected = self.ui_selected_ids(player_id);
                let requested = power_type.clone();
                let mut resolved = None;
                for id in &selected {
                    if let Some(object) = self.presentation_ro(*id) {
                        if object.destroyed || object.health_current <= 0.0 || object.construction.under_construction {
                            continue;
                        }
                        if let Some((power, module)) = selected_module_for_button(
                            &requested, &object.special_power.module_states,
                        ) {
                            if module.ready && !module.in_use && !module.detonate_without_charges {
                                resolved = Some(power);
                                break;
                            }
                            continue;
                        }
                    }
                    if self.ui_special_power_ready(*id) {
                        if let Some(p) = self.ui_special_power_type_if_ready(*id) {
                            if let Some(parsed) =
                                exact_parsed_structure_power_for_button(&requested, p)
                            {
                                // Keep the exact parsed module identity.  The shared
                                // UI button family is presentation-only; execution
                                // must charge and fire the selected retail variant.
                                resolved = Some(parsed);
                                break;
                            }
                        }
                    }
                    // Live host special-power ready is boot residual only (no presentation UI residual).
                    // Boot special-power ready residual via helper.
                    if self.last_presentation_frame.is_none()
                        && self.host_is_special_power_ready_for(*id, &requested)
                    {
                        resolved = Some(requested.clone());
                        break;
                    }
                }
                // Only the generic hotkey has no specific module identity.
                if resolved.is_none() && matches!(
                    command_name.trim().to_ascii_lowercase().replace('_', "").as_str(),
                    "commandspecialpower" | "commanddospecialpower" | "specialpower" | "dospecialpower"
                ) {
                    for id in &selected {
                        if let Some(p) = self.ui_special_power_type_if_ready(*id) {
                            resolved = Some(p);
                            break;
                        }
                        // Presentation special_power residual is authoritative for InGame UI.
                    }
                }
                let Some(power) = resolved else {
                    return;
                };
                if generals_sim::command::special_power_is_no_target(&power) {
                    let player_id = self.local_player_id_for_ui();
                    let selected = self.ui_selected_ids(player_id);
                    if selected.is_empty() {
                        return;
                    }
                    self.host_admit_user_command(
                        crate::command_system::GameCommand {
                            command_type: crate::command_system::CommandType::DoSpecialPower {
                                power_type: power,
                                target: crate::command_system::PowerTarget::None,
                            },
                            player_id,
                            command_id: 0,
                            timestamp: crate::platform::wall_time_now(),
                            selected_units: selected,
                            modifier_keys: crate::command_system::ModifierKeys::default(),
                        },
                    );
                    return;
                }
                // Map before move into pending.  The same table also serves
                // native ControlBar special-power requests, so faction module
                // variants retain their authored radius cursor.
                let cursor = Self::radius_cursor_type_for_special_power(&power);
                self.orders.pending_map_command = Some(PendingMapCommand::SpecialPower(power));
                self.arm_radius_cursor_for_pending(cursor);
                return;
            }
            crate::command_system::CommandType::PlaceBeacon { .. } => {
                // C++ MSG_META_PLACE_BEACON: MP and not replay; refuse at MaxBeacons.
                if !self.host_command_xlat_multiplayer_meta() {
                    return;
                }
                let player_id = self.local_player_id_for_ui();
                if !crate::command_executor::host_local_player_can_place_beacon(
                    &self.game_logic,
                    player_id,
                ) {
                    return;
                }
                self.orders.pending_map_command = Some(PendingMapCommand::PlaceBeacon);
                self.arm_radius_cursor_for_pending("RADAR");
                return;
            }
            // Unit special-ability buttons: arm target click residual.
            crate::command_system::CommandType::Hijack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Hijack);
                return;
            }
            crate::command_system::CommandType::Sabotage { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Sabotage);
                return;
            }
            crate::command_system::CommandType::CaptureBuilding { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::CaptureBuilding);
                return;
            }
            crate::command_system::CommandType::SnipeVehicle { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::SnipeVehicle);
                return;
            }
            crate::command_system::CommandType::PlantTimedDemoCharge { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantTimedDemoCharge);
                return;
            }
            crate::command_system::CommandType::PlantRemoteDemoCharge { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantRemoteDemoCharge);
                return;
            }
            crate::command_system::CommandType::StealCashHack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::StealCashHack);
                return;
            }
            crate::command_system::CommandType::DisableVehicleHack { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::DisableVehicleHack);
                return;
            }
            crate::command_system::CommandType::HackerDisableBuilding { .. } => {
                let selected = self.ui_selected_ids(self.current_player_id);
                if !self.host_control_bar_selection_has_ready_hacker_disable(&selected) {
                    return;
                }
                self.arm_pending_unit_ability(PendingUnitAbility::HackerDisableBuilding);
                return;
            }
            crate::command_system::CommandType::DisguiseAsVehicle { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::DisguiseAsVehicle);
                return;
            }
            crate::command_system::CommandType::PlantBoobyTrap { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantBoobyTrap);
                return;
            }
            crate::command_system::CommandType::ConvertToCarbomb { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::ConvertToCarbomb);
                return;
            }
            crate::command_system::CommandType::Repair { .. } => {
                self.arm_pending_unit_ability(PendingUnitAbility::Repair);
                return;
            }
            crate::command_system::CommandType::PurchaseScience { science_name } => {
                // C++ populatePurchaseScience / Alt+G opens the screen only.
                // Named science is the clicked purchase (GameLogicDispatch.cpp:1961).
                if science_name.trim().is_empty() {
                    self.try_purchase_next_generals_science();
                } else {
                    let player_id = self.current_player_id;
                    self.host_admit_user_command(crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::PurchaseScience {
                            science_name: science_name.clone(),
                        },
                        player_id,
                        command_id: 0,
                        timestamp: crate::platform::wall_time_now(),
                        selected_units: Vec::new(),
                        modifier_keys: crate::command_system::ModifierKeys::default(),
                    });
                }
                return;
            }
            crate::command_system::CommandType::ResumeConstruction { .. } => {
                self.resume_selected_construction();
                return;
            }
            crate::command_system::CommandType::Cheer => {
                // C++ MSG_META_ALL_CHEER only in multiplayer.
                if !self.host_is_in_multiplayer_game() {
                    return;
                }
                // C++ CommandXlat.cpp:3473 — play MiscAudio AllCheerSound
                // before appending MSG_DO_CHEER.
                play_all_cheer_sound(&gamelogic::helpers::TheAudio::of(
                    &self.game_logic.services.world_services,
                ));
            }
            crate::command_system::CommandType::RemoveBeacon => {
                if !self.host_command_xlat_multiplayer_meta() {
                    return;
                }
            }
            _ => {}
        }

        let mut command_type = command_type;
        // Prefer engine current player; fall back to lowest id residual.
        let player_id = self.local_player_id_for_ui();

        // Selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(player_id);
        if selected.is_empty()
            && !matches!(
                command_type,
                crate::command_system::CommandType::Stop
                    | crate::command_system::CommandType::Scatter
                    | crate::command_system::CommandType::ViewCommandCenter
                    | crate::command_system::CommandType::ViewLastRadarEvent
                    | crate::command_system::CommandType::PlaceBeacon { .. }
                    | crate::command_system::CommandType::RemoveBeacon
                    | crate::command_system::CommandType::SetBeaconText { .. }
                    | crate::command_system::CommandType::SelfDestruct { .. }
                    | crate::command_system::CommandType::EnableRetaliationMode { .. }
            )
        {
            return;
        }
        match &mut command_type {
            crate::command_system::CommandType::DozerCancelConstruct { object_id }
            | crate::command_system::CommandType::Sell { object_id } => {
                if let Some(id) = selected.first() {
                    *object_id = *id;
                }
            }
            crate::command_system::CommandType::ResumeConstruction { target_id } => {
                // Prefer unfinished structure in selection.
                let unfinished = selected
                    .iter()
                    .copied()
                    .find(|&id| self.ui_object_under_construction(id));
                if let Some(id) = unfinished.or_else(|| selected.first().copied()) {
                    *target_id = id;
                }
            }
            _ => {}
        }
        if named_command_is_single_use(&self.game_logic.command_definitions(), command_name) {
            for id in &selected {
                if let Some(obj) = self.game_logic.host_object_mut(*id) {
                    obj.mark_single_use_command_used();
                }
            }
        }
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }
}

/// C++ ControlBarCommandProcessing.cpp:183-189.
fn play_named_command_button_unit_specific_sound(
    engine: &mut CnCGameEngine,
    command_name: &str,
) {
    let Some(event_name) =
        named_command_unit_specific_sound(&engine.game_logic.command_definitions(), command_name)
    else {
        return;
    };
    engine.play_receiving_ui_cue(&event_name, Some(engine.local_player_id_for_ui()));
}

/// The receiving catalog's `UnitSpecificSound` event for a command button.
fn named_command_unit_specific_sound(definitions: &game_engine::common::ini::command_definitions::CommandDefinitions, command_name: &str) -> Option<String> {
    {
        let Some(button) = definitions.find_command_button(command_name) else {
            return None;
        };
        let name = button.unit_specific_sound.playable_event_name();
        (!name.is_empty()).then(|| name.to_string())
    }
}

/// C++ ControlBarCommandProcessing.cpp:167-178.
fn named_command_is_single_use(definitions: &game_engine::common::ini::command_definitions::CommandDefinitions, command_name: &str) -> bool {
    let Some(button) = definitions.find_command_button(command_name) else {
        return false;
    };
    button.options.one_shot
        || (button.options_bits
            & crate::game_logic::host_production_buildable_command_residual::COMMAND_OPTION_SINGLE_USE_COMMAND)
            != 0
}

/// C++ CommandXlat.cpp:3473 — `TheAudio->addAudioEvent(&m_allCheerSound)`
/// of the engine whose player cheers.
fn play_all_cheer_sound(audio: &gamelogic::helpers::TheAudio) {
    let _ = audio.add_audio_event(&audio.misc_audio().all_cheer_sound);
}

fn special_power_pending_options(power: &crate::command_system::SpecialPowerType) -> u32 {
    use crate::command_system::SpecialPowerType as P;
    const NEED_ENEMY: u32 = 0x0000_0001;
    const NEED_POS: u32 = 0x0000_0020;
    // Leftover ActionManager::can_do_special_power: no-option immediate fire.
    if generals_sim::command::special_power_is_no_target(power) {
        return 0;
    }
    match power {
        P::BlackLotusStealCash
        | P::BlackLotusDisableVehicle
        | P::HackerDisableBuilding
        | P::MicrowaveDisableBuilding
        | P::CashHack
        | P::RangerCaptureBuilding
        | P::RedGuardCaptureBuilding
        | P::RebelCaptureBuilding
        | P::BlackLotusCaptureBuilding
        | P::DisguiseAsVehiclePower => NEED_ENEMY,
        _ => NEED_POS,
    }
}

/// A Modern click is one order across the selected factories. Preserve the
/// assignment order so a partly affordable batch still goes to the shortest
/// queues first. A paused queue is a last resort. The simulation still applies
/// authored queue limits, prerequisite checks and actual costs per unit.
fn distribute_training(
    lanes: impl Iterator<Item = (crate::game_logic::ObjectId, usize, bool)>,
    quantity: u32,
) -> Vec<(crate::game_logic::ObjectId, u32)> {
    use crate::game_logic::host_production_buildable_command_residual::MAX_BUILD_QUEUE_BUTTONS_RESIDUAL as LIMIT;
    let mut lanes: Vec<_> = lanes.collect();
    let mut batches = Vec::new();
    for _ in 0..quantity.min(LIMIT as u32) {
        let Some((id, queued, _)) = lanes.iter_mut()
            .filter(|(_, queued, _)| *queued < LIMIT)
            .min_by_key(|(_, queued, paused)| (*paused, *queued))
        else {
            // Preserve the authoritative queue-full message for stale clicks.
            if batches.is_empty() && let Some((id, _, _)) = lanes.first() {
                batches.push((*id, 1));
            }
            break;
        };
        *queued += 1;
        if let Some((previous, count)) = batches.last_mut() && *previous == *id {
            *count += 1;
        } else {
            batches.push((*id, 1));
        }
    }
    batches
}
