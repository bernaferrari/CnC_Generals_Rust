#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectionCommand {
    Voice,
    Silent,
    MirrorOnly,
}

/// Multiple mob members can resolve to the same nexus. Keep the first
/// occurrence and the player's order before applying the selection cap.
fn unique_selection_ids(
    mut ids: Vec<ObjectId>,
    mut resolve: impl FnMut(ObjectId) -> ObjectId,
) -> Vec<ObjectId> {
    if let [id] = ids.as_mut_slice() {
        *id = resolve(*id);
        return ids;
    }
    let mut seen = game_engine::common::fast_hash::FxHashSet::default();
    ids.retain_mut(|id| {
        *id = resolve(*id);
        seen.insert(*id)
    });
    ids
}

impl CnCGameEngine {
    pub(super) fn cancel_structure_placement_from_ui(&mut self) {
        if let Some(source) = self
            .orders.pending_structure_placement
            .take()
            .and_then(|pending| pending.source)
        {
            self.game_logic.clear_special_power_construction(source);
        }
        self.game_hud_mut()
            .construction_panel
            .clear_structure_placement();
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.place_build_available(None, None);
            ui.clear_pending_special_power();
        }
    }

    pub(super) fn clear_structure_placement_anchor(&mut self) {
        if let Some(pending) = self.orders.pending_structure_placement.as_mut() {
            pending.anchor = None;
            pending.row_drag = false;
            pending.row = Default::default();
        }
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.set_placement_start(None);
        }
    }

    pub(super) fn radius_cursor_type_for_special_power(
        power: &crate::command_system::SpecialPowerType,
    ) -> &'static str {
        use crate::command_system::SpecialPowerType as P;
        match power {
            P::ParticleCannon | P::SuperweaponParticleCannon | P::LaserCannon => "PARTICLECANNON",
            P::NuclearMissile
            | P::NukeNeutronMissile
            | P::SuperweaponNeutronMissile
            | P::BlackMarketNuke
            | P::DetonateDirtyNuke => "NUCLEARMISSILE",
            P::ScudStorm => "SCUDSTORM",
            P::Airstrike => "A10STRIKE",
            P::CarpetBomb | P::EarlyChinaCarpetBomb | P::AirForceCarpetBomb => "CARPETBOMB",
            P::DaisyCutter | P::FuelAirBomb => "DAISYCUTTER",
            P::Paradrop | P::InfantryParadrop | P::TankParadrop => "PARADROP",
            P::NapalmStrike => "NAPALMSTRIKE",
            P::Artillery => "ARTILLERYBARRAGE",
            P::EmpPulse => "EMPPULSE",
            P::SpectreGunship => "SPECTREGUNSHIP",
            P::SpySatellite | P::CiaIntelligence => "SPYSATELLITE",
            P::ClusterMines => "CLUSTERMINES",
            P::Ambush | P::TerrorCell => "AMBUSH",
            P::Frenzy | P::EarlyFrenzy => "FRENZY",
            P::AnthraxBomb => "ANTHRAXBOMB",
            P::EmergencyRepair | P::EarlyEmergencyRepair => "EMERGENCY_REPAIR",
            P::SpyDrone => "SPYDRONE",
            P::RadarScan => "RADAR",
            _ => "OFFENSIVE_SPECIALPOWER",
        }
    }

    /// C++ InGameUI::setRadiusCursor uses the pending command's weapon slot.
    pub(super) fn resolve_radius_cursor_radius(&self, cursor_type: &str) -> f32 {
        let seed = self.ui_selection_seed_id();
        if cursor_type == "GUARD_AREA" {
            return self.radius_cursor_guard_range(seed);
        }
        let slot = match self.orders.pending_map_command.as_ref() {
            Some(PendingMapCommand::Weapon(weapon)) => weapon.weapon_slot.concrete(),
            _ => Some(generals_sim::weapon::WeaponSlotType::Primary),
        };
        let radii = seed
            .zip(slot)
            .and_then(|(id, slot)| self.game_logic.weapon_cursor_radii(id, slot));
        match cursor_type {
            "ATTACK_DAMAGE_AREA" => radii.map_or(0.0, |radii| radii.damage),
            "ATTACK_SCATTER_AREA" => radii.map_or(0.0, |radii| radii.scatter),
            "ATTACK_CONTINUE_AREA" | "CLEARMINES" => {
                radii.map_or(0.0, |radii| radii.continue_attack)
            }
            _ => {
                let special = self.special_power_radius_cursor(cursor_type);
                if special > 0.0 { special } else { 0.0 }
            }
        }
    }

    fn radius_cursor_guard_range(&self, seed: Option<crate::game_logic::ObjectId>) -> f32 {
        owned_radius_cursor_guard_range(&self.game_logic, seed)
    }

    fn special_power_radius_cursor(&self, cursor_type: &str) -> f32 {
        #[cfg(feature = "game_client")]
        {
            if let Some(pending) = self
                .control.game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_special_power()
            {
                if let Some(radius) = self
                    .game_logic
                    .definitions.object_content.receiving_module_content
                    .as_ref()
                    .and_then(|content| {
                        content
                            .action_definitions()
                            .powers
                            .find_template_by_id(pending.power_id)
                    })
                    .map(|template| template.radius_cursor_radius)
                    .filter(|radius| *radius > 0.0)
                {
                    return radius;
                }
            }
        }
        if let Some(
            PendingMapCommand::SpecialPower(power)
            | PendingMapCommand::ShortcutSpecialPower {
                power_type: power, ..
            },
        ) = self.orders.pending_map_command.as_ref()
        {
            if let Some(name) = special_template_name_for_power(power) {
                let radius = receiving_special_power_radius(&self.game_logic, name);
                if radius > 0.0 {
                    return radius;
                }
            }
        }
        receiving_special_radius_for_type(&self.game_logic, cursor_type)
    }

    pub(super) fn arm_radius_cursor_for_pending(&mut self, cursor_type: &str) {
        use crate::ui::construction_panel::RadiusCursorOverlay;
        let r = self.resolve_radius_cursor_radius(cursor_type);
        if r <= 0.0 {
            return;
        }
        if self.pointer.is_rmb_scrolling {
            self.update_mouse_world_position();
        }
        let mut ov = RadiusCursorOverlay::new(cursor_type, r);
        let loc = self.pointer.mouse_world_position;
        ov.centre = (loc.x, loc.z);
        self.game_hud_mut()
            .construction_panel
            .set_radius_overlay(Some(ov));
    }

    pub(super) fn clear_radius_cursor_overlays(&mut self) {
        self.game_hud_mut()
            .construction_panel
            .clear_radius_overlay();
    }

    /// C++ `MSG_META_TOGGLE_ATTACKMOVE` (`ControlBarCommandProcessing.cpp:608`,
    /// `CommandXlat.cpp:3178`): toggle attack-move mode on/off and mirror it on
    /// `InGameUISubsystem`. The mode clears once a map command executes
    /// (`CommandXlat.cpp:3690,3762`, `ControlBarCallback.cpp:309`).
    pub(super) fn toggle_attack_move_from_ui(&mut self) {
        if matches!(
            self.orders.pending_map_command,
            Some(PendingMapCommand::AttackMove)
        ) {
            self.orders.pending_map_command = None;
            self.clear_radius_cursor_overlays();
            if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
                ui.clear_attack_move_to_mode();
            }
        } else {
            self.cancel_structure_placement_from_ui();
            self.orders.pending_map_command = Some(PendingMapCommand::AttackMove);
            self.arm_radius_cursor_for_pending("ATTACK_CONTINUE_AREA");
            if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
                ui.set_attack_move_to_mode(true);
            }
        }
    }

    pub(super) fn sync_pending_map_command_radius_cursor(&mut self) {
        let Some(kind) = self.orders.pending_map_command.clone() else {
            // Keep structure placement path separate; clear only if no pending map cmd.
            return;
        };
        let cursor = match kind {
            PendingMapCommand::AttackMove => "ATTACK_CONTINUE_AREA",
            PendingMapCommand::Guard(_) => "GUARD_AREA",
            PendingMapCommand::SetRallyPoint => "FRIENDLY_SPECIALPOWER",
            PendingMapCommand::CombatDrop(_) => "COMBATDROP",
            PendingMapCommand::PlaceBeacon => "RADAR",
            PendingMapCommand::SpecialPower(ref p)
            | PendingMapCommand::ShortcutSpecialPower {
                power_type: ref p, ..
            } => Self::radius_cursor_type_for_special_power(p),
            PendingMapCommand::Weapon(ref weapon) if weapon.uses_mine_clearing_weapon_set() => {
                "CLEARMINES"
            }
            PendingMapCommand::Weapon(_) => "ATTACK_DAMAGE_AREA",
            PendingMapCommand::UnitAbility(_) => "OFFENSIVE_SPECIALPOWER",
        };
        // Ensure overlay exists (re-arm if missing).
        if self
            .game_hud()
            .construction_panel
            .radius_overlay()
            .is_none()
        {
            self.arm_radius_cursor_for_pending(cursor);
        }
        let loc = self.pointer.mouse_world_position;
        self.game_hud_mut()
            .construction_panel
            .sync_radius_overlay_cursor(loc.x, loc.z);
    }

    pub(super) fn sync_pending_structure_placement_cursor(&mut self) {
        let Some(placement) = self.orders.pending_structure_placement.as_ref() else {
            return;
        };
        let (template, source, facing) = (placement.template.clone(), placement.source, placement.facing);
        let loc = self.placement_origin(placement.anchor);
        let team = self.local_team_for_ui();
        let code = self.host_legal_build_code_at_for_preview(team, loc, &template, source, facing);
        let legal = code == crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        let row = self.preview_build_row(loc, legal);
        if let Some(placement) = self.orders.pending_structure_placement.as_mut() {
            placement.row = row;
            placement.preview_code = code;
        }
        if self.game_hud().construction_panel.pending_structure_placement() != Some(template.as_str()) {
            let (_, footprint) = self.game_logic.placement_preview_facts(&template);
            self.game_hud_mut().construction_panel.arm_structure_placement_with_facts(template, facing, footprint);
        }
        self.game_hud_mut()
            .construction_panel
            .sync_structure_placement_cursor(loc.x, loc.z, legal);
    }

    pub(super) fn begin_structure_placement_from_ui(&mut self, template_name: &str) {
        let selected = self.ui_selected_ids(self.current_player_id);
        let source = selected
            .iter()
            .copied()
            .find(|&id| self.ui_object_is_dozer(id))
            .or_else(|| selected.first().copied())
            .or_else(|| {
                self.orders.pending_structure_placement
                    .as_ref()
                    .and_then(|pending| pending.source)
            });
        self.arm_structure_placement(template_name, source);
    }

    /// The producing object remains fixed when the selected objects change.
    pub(super) fn begin_structure_placement_from_ui_for_source(
        &mut self,
        template_name: &str,
        source: crate::game_logic::ObjectId,
    ) {
        self.arm_structure_placement(template_name, Some(source));
    }

    fn arm_structure_placement(
        &mut self,
        template_name: &str,
        source: Option<crate::game_logic::ObjectId>,
    ) {
        if template_name.trim().is_empty() {
            return;
        }
        self.cancel_structure_placement_from_ui();
        self.orders.pending_map_command = None;
        self.clear_radius_cursor_overlays();
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.clear_attack_move_to_mode();
        }
        let (facing, footprint) = self.game_logic.placement_preview_facts(template_name);
        self.game_hud_mut()
            .construction_panel
            .arm_structure_placement_with_facts(template_name.to_owned(), facing, footprint);
        self.orders.pending_structure_placement = Some(PendingStructurePlacement {
            template: template_name.to_owned(),
            source,
            facing,
            anchor: None,
            grid_sites: [None; 2],
            row_drag: false,
            row: Default::default(),
            neighborhood: Default::default(),
            preview_code: crate::game_logic::host_production_buildable_command_residual::LBC_OK,
        });
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.place_build_available(Some(template_name.to_owned()), source.map(|id| id.0));
            ui.set_placement_angle(facing);
        }
    }

    /// Pick nearest alive friendly construct builder (dozer/worker) for placement.
    pub(super) fn find_nearest_friendly_dozer(
        &self,
        player_id: u32,
        location: glam::Vec3,
    ) -> Option<crate::game_logic::ObjectId> {
        // Team prefers presentation freeze, then host player boot residual.
        let team = self
            .last_presentation_frame
            .as_ref()
            .map(|f| f.local_team())
            .or_else(|| self.ui_player_team(player_id))
            .unwrap_or(crate::game_logic::Team::USA);
        let frame = self.last_presentation_frame.as_ref()?;
        let cands: Vec<_> = frame
            .objects
            .iter()
            .filter_map(|o| {
                if o.destroyed || o.construction.sold || o.disables.disabled || o.team != team {
                    return None;
                }
                if !object_is_construct_builder(o) {
                    return None;
                }
                if !crate::unit_control::UnitControlSystem::presentation_is_selectable(o) {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: o.id,
                        team: o.team,
                        position: o.position,
                        is_alive: true,
                        is_neutral: false,
                        under_construction: o.construction.under_construction,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_nearest_target_xz(
            None,
            (location.x, location.z),
            cands,
            f32::MAX,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    pub(super) fn is_wall_structure_template(&self, template_name: &str) -> bool {
        let key = resolve_ui_structure_template_name(template_name);
        self.game_logic
            .definitions.templates
            .get(&key)
            .is_some_and(|template| template.is_kind_of(crate::game_logic::KindOf::LineBuild))
    }

    pub(super) fn host_selection_can_set_rally(&self) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let ids = self.ui_selected_ids(self.current_player_id);
        if ids.is_empty() {
            return false;
        }
        ids.iter().all(|id| {
            frame
                .objects.by_id(*id)
                .map(|o| {
                    !o.destroyed
                        && frame.is_owned_by_local(o)
                        && crate::presentation_frame::PresentationFrame::object_has_kind(
                            o,
                            crate::game_logic::KindOf::AutoRallypoint,
                        )
                })
                .unwrap_or(false)
        })
    }

    /// With orders on the right button, something in the way that takes no
    /// order itself stands for the ground it stands on. The classic layout
    /// has to select it instead.
    pub(super) fn ground_under(
        &self, target: crate::game_logic::ObjectId, clicked: Vec3,
        selected: &[crate::command_system::PresentationSelectedUnitHint],
    ) -> Option<Vec3> {
        if !self.pointer.use_alternate_mouse || !self.modern_camera_enabled() || self.ui_selected_ids(self.current_player_id).contains(&target) { return None; }
        if !self.host_selection_can_set_rally() && !selected.iter().any(|u| u.is_alive && u.can_move) { return None; }
        let o = self.presentation_ro(target)?;
        Some(if o.is_structure { o.position } else { clicked })
    }

    /// A tunnel, bunker or house under the cursor that new units can go into.
    pub(super) fn rally_shelter(&self, target: crate::game_logic::ObjectId) -> Option<Vec3> {
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.contains(&target) || !self.host_selection_can_set_rally()
            || !self.game_logic.shelters(self.current_player_id, target) { return None; }
        self.game_logic.host_object(target).map(|o| o.get_position())
    }

    /// Presentation-owned object identity for UI/command (InGame).
    /// Live GameLogic is boot residual only when no frame is installed.
    #[inline]
    pub(super) fn presentation_ro(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<&crate::presentation_frame::RenderableObject> {
        self.last_presentation_frame
            .as_ref()?
            .objects.by_id(id)
    }

    /// Admit cancellation of one production-queue slot without mutating the
    /// world at input time. Presentation (or the boot live-logic fallback when
    /// no frame exists) is only input-time validation; `cancel_production_at_index`
    /// runs when the command phase executes the queued order.
    pub(super) fn host_queue_cancel_production_at_index(
        &mut self,
        player_id: u32,
        id: crate::game_logic::ObjectId,
        queue_index: usize,
    ) -> bool {
        if player_id != self.current_player_id || self.presentation_or_boot_in_replay_game() {
            return false;
        }
        let displayed = self.last_presentation_frame.as_deref();
        if !self.game_logic.is_simulating()
            && !super::selection::can_edit_actor(self.host_game_logic(), displayed, player_id, id)
        {
            return false;
        }
        let slot_exists = if let Some(frame) = displayed {
            frame.local.player_id == player_id && frame.objects.by_id(id).is_some_and(|object| {
                frame.is_owned_by_local(object)
                    && !object.destroyed
                    && !object.construction.sold
                    && !object.drawable_hidden
                    && queue_index < object.production.queue.len()
            })
        } else {
            !self.game_logic.is_simulating() && self.game_logic.host_object(id)
                .and_then(|object| object.work.building_data.as_ref())
                .is_some_and(|building| queue_index < building.production_queue.len())
        };
        if !slot_exists {
            return false;
        }
        let Ok(queue_index) = u32::try_from(queue_index) else {
            return false;
        };
        // Explicit cancellation always wins over automatic replenishment.
        self.orders.production_loops.stop(id);
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::CancelProductionAtIndex {
                queue_index,
            },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: vec![id],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        true
    }

    /// Queue-head cancellation used by Delete/Ctrl+Delete.  No queue row is
    /// removed optimistically here: the paid production entry, refund, and HUD
    /// queue display all become authoritative when the queued command executes
    /// and the next presentation frame is published.
    pub(super) fn host_queue_cancel_production_head(
        &mut self,
        id: crate::game_logic::ObjectId,
    ) -> bool {
        self.host_queue_cancel_production_at_index(self.current_player_id, id, 0)
    }

    pub(super) fn live_max_select_count(&self) -> i32 {
        #[cfg(feature = "game_client")]
        {
            let v = self
                .control.game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_max_select_count();
            if v != 0 {
                return v;
            }
        }
        game_engine::common::ini::ini_in_game_ui::get_in_game_ui_settings()
            .map(|s| s.max_selection_size)
            .unwrap_or(-1)
    }

    fn cap_selection_ids(
        &mut self,
        mut ids: Vec<crate::game_logic::ObjectId>,
    ) -> Vec<crate::game_logic::ObjectId> {
        let max = self.live_max_select_count();
        if max > 0 && ids.len() > max as usize {
            ids.truncate(max as usize);
            if !self.selection.displayed_max_selection_warning {
                self.selection.displayed_max_selection_warning = true;
                let template = self.receiving_game_text("GUI:MaxSelectionSize").0;
                let msg = format_max_selection_size_message(&template, max);
                self.host_push_info_message(&msg);
            }
        } else if max > 0 {
            self.selection.displayed_max_selection_warning = false;
        }
        ids
    }

    /// C++ evaluateSoloNexus: clicking a member selects/commands the nexus.
    fn remap_angry_mob_selection_ids(
        &self,
        ids: Vec<crate::game_logic::ObjectId>,
    ) -> Vec<crate::game_logic::ObjectId> {
        use crate::game_logic::host_angry_mob::remap_angry_mob_selection_id;
        unique_selection_ids(ids, |id| {
            self.host_game_logic()
                .host_object(id)
                .map(|o| {
                    remap_angry_mob_selection_id(o.squad.angry_mob_member, o.squad.angry_mob_nexus_id, o.id)
                })
                .unwrap_or(id)
        })
    }

    /// C++ `ControlBar::onDrawableSelected` / empty `onDrawableDeselected`:
    /// `TheInGameUI->setGUICommand(NULL)`. `selectDrawable` only notifies when
    /// a drawable becomes selected. `setGUICommand` is a playback no-op.
    fn cancel_armed_gui_command_on_selection_change(
        &mut self,
        new_ids: &[crate::game_logic::ObjectId],
    ) {
        if self
            .game_logic
            .timing.replay_pending
            .recorder_owned()
            .is_playback()
        {
            return;
        }
        if new_ids == self.selection.selected_objects {
            return;
        }
        let newly_selected = if new_ids.len() > 1 && self.selection.selected_objects.len() > 1 {
            let old: game_engine::common::fast_hash::FxHashSet<_> =
                self.selection.selected_objects.iter().copied().collect();
            new_ids.iter().any(|id| !old.contains(id))
        } else {
            new_ids.iter().any(|id| !self.selection.selected_objects.contains(id))
        };
        let deselected_all = new_ids.is_empty() && !self.selection.selected_objects.is_empty();
        if !newly_selected && !deselected_all {
            return;
        }
        if self.orders.pending_map_command.take().is_some() {
            self.clear_radius_cursor_overlays();
        }
        #[cfg(feature = "game_client")]
        {
            let ui = self
                .control.game_client
                .in_game_ui_subsystem_mut()
                .expect("receiving InGameUI initialized");
            ui.clear_attack_move_to_mode();
            ui.clear_pending_command();
            ui.clear_pending_special_power();
        }
    }

    /// Admit the authoritative half of a selection change without executing it.
    /// The command queue is the single user-input FIFO, so this selection keeps
    /// its exact position relative to move/attack/control-bar commands admitted
    /// before or after it; the logic-frame command phase performs the writeback.
    pub(super) fn host_admit_selection_command(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
        play_voice: bool,
    ) {
        let command_type = if play_voice {
            crate::command_system::CommandType::CreateSelectedGroup {
                create_new: true,
                units: ids,
            }
        } else {
            crate::command_system::CommandType::CreateSelectedGroupNoSound {
                create_new: true,
                units: ids,
            }
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            // Ownership validation must not reject enemy/civilian point selection;
            // CreateSelectedGroup carries its authoritative object list in the
            // command payload, not in the issuing-selection capture.
            selected_units: Vec::new(),
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// C++ `SelectionXlat`: drawable/UI selection is synchronous client
    /// feedback, while `MSG_CREATE_SELECTED_GROUP` is only admitted here and
    /// executes authoritatively in the logic-frame command phase.
    #[inline]
    pub(super) fn host_set_selection(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        self.apply_selection(player_id, ids, SelectionCommand::Voice);
    }

    /// C++ `MSG_CREATE_SELECTED_GROUP_NO_SOUND` / `MSG_ADD_TEAM` /
    /// `MSG_REMOVE_FROM_SELECTED_GROUP` — update selection without VoiceSelect.
    pub(super) fn host_set_selection_no_sound(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        self.apply_selection(player_id, ids, SelectionCommand::Silent);
    }

    /// Reflect an already-applied Player selection in native UI state without
    /// writing it back through GameLogic. Player squad operations may preserve
    /// duplicate IDs in C++ order while the drawable/UI selection is unique.
    pub(super) fn host_mirror_owned_selection(
        &mut self,
        player_id: u32,
        ids: Vec<crate::game_logic::ObjectId>,
    ) {
        self.apply_selection(player_id, ids, SelectionCommand::MirrorOnly);
    }

    fn apply_selection(
        &mut self,
        player_id: u32,
        ids: Vec<ObjectId>,
        command: SelectionCommand,
    ) {
        let ids = self.remap_angry_mob_selection_ids(ids);
        let ids = self.cap_selection_ids(ids);
        self.cancel_armed_gui_command_on_selection_change(&ids);
        let changed = self.selection.selected_objects != ids
            || self.local.selected_ids.as_ref() != Some(&ids);
        if changed {
            if command != SelectionCommand::MirrorOnly {
                self.host_admit_selection_command(
                    player_id,
                    ids.clone(),
                    command == SelectionCommand::Voice,
                );
            }
            self.selection.selected_objects.clone_from(&ids);
            self.local.selected_ids = Some(ids.clone());
        }
        if let Some(frame) = self.last_presentation_frame.as_mut() {
            crate::presentation_frame::PresentationFrame::mirror_selection(frame, ids);
        }
    }
}
