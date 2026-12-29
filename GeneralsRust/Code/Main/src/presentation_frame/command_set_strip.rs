// C++ `ControlBar::evaluateContextUI` + `populateCommand` (`ControlBar.cpp:1830-1871`,
// `ControlBarCommand.cpp:246-323`).
//
// After UNDER_CONSTRUCTION: OCLUpdate → OCLTimerWindow (hides CommandSet).
// Empty CommandSet + garrisonable → StructureInventory (10 exits + Stop/Evacuate).
// Otherwise GameHUD binds CommandSet.ini slots 1-14. Empty and SCRIPT_ONLY stay
// holes. Never invent Patrol / Scatter / Attitude / Cheer / Deploy /
// PurchaseScience or name-heuristic extras.

use super::*;
use crate::ui::{UnitCommandAvailability, UnitCommandButton};
use game_engine::common::ini::ini_command_button::{
    CommandButton as IniCommandButton, map_gui_command_to_command_type,
};
use game_engine::common::message_stream::CommandType;
use game_engine::common::rts::{SCIENCE_INVALID, WeaponSlotType};
use generals_game_domain::command_options::SpecialPowerCommandOption as CommandOptions;

/// The receiving instance's CommandButton/CommandSet catalog frozen on this frame.
type Defs<'a> = Option<&'a game_engine::common::ini::command_definitions::CommandDefinitions>;

impl PresentationFrame {
    /// Resolve an authored button against this snapshot's own command catalog,
    /// including map overrides. Availability comes from the command strip.
    pub fn command_button_definition(&self, name: &str) -> Option<IniCommandButton> {
        self.hud.command_definitions.as_ref()?.find_command_button(name)
    }

    /// Authored promotion buttons for the local player, in rank and slot order.
    #[cfg(feature = "game_client")]
    pub fn purchase_science_buttons(
        &self,
    ) -> impl Iterator<Item = &game_client::gui::control_bar::control_bar::ScienceButtonState> {
        self.commands.purchase_science.iter().flatten().filter(|button| {
            !button.is_hidden && !button.command_name.is_empty() && button.science_type != SCIENCE_INVALID
        })
    }

    /// Live GameHUD / unit-command-panel strip. Context first, then CommandSet.
    pub fn populate_command_set_strip(&self) -> Vec<UnitCommandButton> {
        let panel = self.control_bar_selection_panel();
        let Some(id) = panel.primary_object_id else {
            return Vec::new();
        };
        let Some(ro) = self
            .objects
            .iter()
            .find(|o| o.id == id && !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked)
        else {
            return Vec::new();
        };
        if !self.is_owned_by_local(ro) {
            let mut cmds = Vec::new();
            // C++ ControlBar.cpp:1736-1741: the beacon context is for the
            // Object whose template is its controller's authored BeaconName.
            if ro.is_beacon {
                cmds.push(UnitCommandButton {
                    command_name: "Command_BeaconDelete".into(),
                    enabled: true,
                    ..Default::default()
                });
                return cmds;
            }
            if ro.team == crate::game_logic::Team::Neutral && ro.occupants.max_garrison > 0 {
                return self.populate_structure_inventory_strip(ro);
            }
            return Vec::new();
        }

        if ro.construction.under_construction {
            // C++ populateUnderConstruction — Cancel stays; script-disabled
            // wipe is for CommandSet context only (apply_host_disabled).
            return vec![UnitCommandButton {
                command_name: "Command_CancelConstruction".into(),
                enabled: true,
                ..Default::default()
            }];
        }

        // C++ ControlBar.cpp:1830-1871 — after UC, OCLUpdate replaces the 14
        // ButtonCommand slots with OCLTimerWindow (countdown + Sell/Rally).
        if ro.indicators.ocl_timer_seconds > 0 {
            return self.populate_ocl_timer_strip(ro);
        }

        // C++ ControlBar.cpp:1850-1865 — garrisonable + empty CommandSet
        // rebuilds StructureInventory (not a blank strip).
        if ro.occupants.max_garrison > 0
            && ro.commands.command_set_name.is_empty()
            && ro.commands.command_set_override.is_empty()
        {
            let selected = self.command_strip_selected_objects();
            if selected.len() <= 1 {
                return self.populate_structure_inventory_strip(ro);
            }
        }

        let selected = self.command_strip_selected_objects();
        let multi = selected.len() > 1;
        let slots = if multi {
            intersect_command_set_slots(
                self.hud.command_definitions.as_ref(),
                &self.selected_command_set_names(),
                &self.hud.control_bar_overrides,
            )
        } else {
            let cs_name = command_set_name_for_object(ro);
            command_set_slots_for(
                self.hud.command_definitions.as_ref(),
                &cs_name,
                &self.hud.control_bar_overrides,
            )
            .unwrap_or_default()
        };
        if slots.is_empty() {
            return Vec::new();
        }

        let mut cmds = Vec::with_capacity(slots.len());
        for slot in &slots {
            match slot {
                Some(command_name) => {
                    let enabled = self.command_set_slot_enabled(ro, command_name);
                    cmds.push(UnitCommandButton {
                        command_name: command_name.clone(),
                        enabled,
                        ..Default::default()
                    });
                }
                None => cmds.push(UnitCommandButton::default()),
            }
        }

        // NEED_SPECIAL_POWER_SCIENCE hides in place (C++ populateCommand).
        for cmd in cmds.iter_mut() {
            if !cmd.command_name.is_empty()
                && !self.host_need_special_power_science_owned(&cmd.command_name)
            {
                *cmd = UnitCommandButton::default();
            }
        }
        self.overlay_command_set_occupants(&mut cmds, ro);
        self.apply_command_set_upgrade_restrictions(&mut cmds, ro, &panel);
        self.apply_command_set_can_make(&mut cmds, ro);
        self.apply_host_disabled_command_strip(&mut cmds, ro);
        let evaluated = if multi {
            selected.as_slice()
        } else {
            std::slice::from_ref(&ro)
        };
        self.apply_selection_command_availability(&mut cmds, ro, evaluated);
        cmds
    }

    pub(super) fn command_strip_selected_objects(&self) -> Vec<&RenderableObject> {
        let usable =
            |o: &&RenderableObject| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked;
        let mut selected = Vec::with_capacity(self.selected.len());
        match self.selected.as_slice() {
            [] => {}
            [id] => selected.extend(
                self.objects
                    .iter()
                    .rev()
                    .find(|o| o.id == *id)
                    .filter(usable),
            ),
            ids => {
                let by_id: game_engine::common::fast_hash::FxHashMap<_, _> =
                    self.objects.iter().map(|o| (o.id, o)).collect();
                selected.extend(
                    ids.iter()
                        .filter_map(|id| by_id.get(id).copied().filter(usable)),
                );
            }
        }
        if selected.is_empty() {
            selected.extend(self.objects.iter().filter(|o| o.selected && usable(o)));
        }
        selected
    }

    /// ControlBarMultiSelect.cpp hides a slot if any selected object hides it
    /// and enables the remaining slot if at least one selected object can act.
    fn apply_selection_command_availability(
        &self,
        cmds: &mut [UnitCommandButton],
        primary: &RenderableObject,
        selected: &[&RenderableObject],
    ) {
        use UnitCommandAvailability::{Active, Available, Hidden, Restricted};
        for slot in cmds.iter_mut().filter(|slot| !slot.command_name.is_empty()) {
            let definition = self
                .hud.command_definitions
                .as_ref()
                .and_then(|defs| defs.find_command_button(&slot.command_name));
            let operation = definition.as_ref().map_or(CommandType::Invalid, |button| {
                map_gui_command_to_command_type(&button.command)
            });
            let Some(button) = definition.filter(|_| operation != CommandType::Invalid) else {
                self.apply_slot_without_operation(slot, primary);
                continue;
            };

            let mut availability = Restricted;
            let mut enabled = false;
            for object in selected {
                let restrict = self
                    .commands.selected_restrict_a
                    .get(&object.id)
                    .or_else(|| (object.id == primary.id).then_some(&self.commands.restrict_a));
                availability =
                    self.selection_command_availability(object, &button, operation, restrict);
                if availability == Hidden {
                    break;
                }
                enabled |= matches!(availability, Available | Active);
            }
            if availability == Hidden {
                *slot = UnitCommandButton::default();
                continue;
            }
            slot.enabled =
                enabled && (operation != CommandType::Exit || slot.exit_object_id.is_some());
            slot.availability = if selected.len() > 1 && enabled {
                Available
            } else {
                availability
            };
        }
    }

    fn apply_slot_without_operation(
        &self,
        slot: &mut UnitCommandButton,
        primary: &RenderableObject,
    ) {
        let name = slot.command_name.to_ascii_lowercase();
        if primary.construction.script_unsellable && name.contains("sell") {
            *slot = UnitCommandButton::default();
            return;
        }
        if primary.commands.single_use_command_used
            || (primary.disables.subdued
                && (name.contains("sell")
                    || name.contains("evacuate")
                    || (name.contains("exit") && !name.contains("beacon"))))
        {
            slot.enabled = false;
        }
        self.apply_host_restrict_a_command_strip(std::slice::from_mut(slot), primary);
    }

    /// ControlBarCommand.cpp getCommandAvailability. All facts belong to the
    /// selected object or the receiving player on this completed frame.
    fn selection_command_availability(
        &self,
        ro: &RenderableObject,
        button: &IniCommandButton,
        operation: CommandType,
        restrict: Option<&PresentationRestrictA>,
    ) -> UnitCommandAvailability {
        use CommandType::*;
        use UnitCommandAvailability::*;
        let opts = CommandOptions::from_bits_retain(button.options_bits);
        let queue_full = ro.production.queue.len()
            >= crate::game_logic::host_production_buildable_command_residual::MAX_BUILD_QUEUE_BUTTONS_RESIDUAL;
        let can_make = if self.commands.can_make_producer_id == Some(ro.id.0)
            && matches!(operation, DozerConstruct | QueueUnitCreate | QueueUpgrade)
        {
            let target = if operation == QueueUpgrade {
                &button.upgrade
            } else {
                &button.object
            };
            self.commands.can_make_cameos
                .iter()
                .find(|cameo| cameo.template_name.eq_ignore_ascii_case(target))
        } else {
            None
        };
        if ro.disables.script_disabled
            || ro.disables.script_underpowered
            || ro.disables.unmanned
            || (operation == Sell && ro.construction.script_unsellable)
            || can_make.is_some_and(|cameo| cameo.buildable_hidden)
        {
            return Hidden;
        }
        let can_eval_disabled = matches!(
            operation,
            Sell | Evacuate | Exit | RemoveBeacon | SetRallyPoint | DoStop | SwitchWeapons
        );
        let ignores_underpowered = opts.contains(CommandOptions::IGNORES_UNDERPOWERED)
            && self.commands.disabled_only_underpowered.contains(&ro.id.0);
        if ro.commands.single_use_command_used
            || (opts.contains(CommandOptions::MUST_BE_STOPPED) && ro.motion.moving)
            || (ro.disables.disabled && !can_eval_disabled && !ignores_underpowered)
            || (ro.disables.subdued && matches!(operation, Sell | Evacuate | Exit))
            || (opts.contains(CommandOptions::NOT_QUEUEABLE) && !ro.production.queue.is_empty())
            || (queue_full && matches!(operation, QueueUnitCreate | QueueUpgrade))
            || (operation == DozerConstruct && ro.construction.is_dozer_task_pending && !self.commands.builders_queue)
        {
            return Restricted;
        }
        let has_upgrade = |upgrades: &[String]| {
            upgrades
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&button.upgrade))
        };
        if opts.contains(CommandOptions::NEED_UPGRADE)
            && !button.upgrade.is_empty()
            && !has_upgrade(&ro.applied_upgrades)
            && !has_upgrade(&self.local.completed_upgrades)
        {
            return Restricted;
        }
        if operation == QueueUpgrade {
            let object_upgrade = button.command.eq_ignore_ascii_case("OBJECT_UPGRADE");
            let has_or_queued =
                if object_upgrade {
                    has_upgrade(&ro.applied_upgrades)
                    || ro.production.queue.iter().any(|item| {
                        item.is_upgrade && item.template_name.eq_ignore_ascii_case(&button.upgrade)
                    })
                    || crate::game_logic::host_slave_drones::slave_drone_unaffected_upgrade_names(
                        ro.applied_upgrades.iter().map(String::as_str),
                    ).iter().any(|name| name.eq_ignore_ascii_case(&button.upgrade))
                } else {
                    has_upgrade(&self.local.completed_upgrades)
                        || has_upgrade(&self.local.queued_upgrades)
                };
            if has_or_queued {
                return CantAfford;
            }
            let sciences = self
                .local.receiving_science_player
                .as_ref()
                .map_or(&[][..], |player| player.science_ids());
            if button.parsed_science_required.iter().any(|science| {
                *science != SCIENCE_INVALID && sciences.binary_search(science).is_err()
            }) {
                return Restricted;
            }
        }
        if matches!(operation, DozerConstruct | QueueUnitCreate | QueueUpgrade)
            && (can_make.is_some_and(|cameo| !cameo.available)
                || (can_make.is_none()
                    && button.purchase_cost > 0
                    && self.local.supplies < button.purchase_cost as u32))
        {
            return Restricted;
        }

        match operation {
            Evacuate if ro.normal_enter_occupant_count() == 0 => Restricted,
            CombatDropAtLocation | CombatDropAtObject if self.host_rappeller_count(ro) == 0 => {
                Restricted
            }
            InternetHack if ro.hacking_packing_or_unpacking => Restricted,
            ExecuteRailedTransport if !restrict.is_some_and(|state| state.dock_open) => Restricted,
            DoStop
                if opts.contains(CommandOptions::OPTION_ONE)
                    && restrict.is_some_and(|state| {
                        state.has_battle_plan_update && !state.active_bombardment
                    }) =>
            {
                Restricted
            }
            ToggleOvercharge if ro.power.overcharge_enabled => Active,
            CommandType::FireWeapon | SwitchWeapons => {
                let (index, equipped) = match button.weapon_slot {
                    WeaponSlotType::Primary => (0, ro.weapon.present),
                    WeaponSlotType::Secondary => (1, ro.weapon_set.has_secondary_weapon),
                    WeaponSlotType::Tertiary => (
                        2,
                        ro.weapon.projectile_clip_statuses[2].is_some() || ro.weapon.active_weapon_slot == 2,
                    ),
                };
                if !equipped {
                    if operation == CommandType::FireWeapon
                        && opts.contains(CommandOptions::USES_MINE_CLEARING_WEAPONSET)
                        && !restrict.is_some_and(|state| state.mine_clearing_weapon_set)
                    {
                        Available
                    } else {
                        Restricted
                    }
                } else if operation == SwitchWeapons {
                    if ro.weapon.active_weapon_slot == index {
                        Active
                    } else {
                        Available
                    }
                } else if ro.weapon.reload_time != 0.0 && ro.weapon.fire_status != 0 {
                    NotReady
                } else {
                    Available
                }
            }
            DoSpecialPower => {
                let Some(power) = button
                    .special_power_template
                    .as_deref()
                    .filter(|name| !name.is_empty())
                else {
                    return Restricted;
                };
                if let Some(exact) = ro
                    .special_power.module_states
                    .iter()
                    .find(|state| state.template_name.eq_ignore_ascii_case(power))
                {
                    if !exact.ready {
                        return NotReady;
                    }
                    let is_detonate_button = !opts.contains(CommandOptions::CONTEXTMODE_COMMAND);
                    if (exact.detonate_without_charges && is_detonate_button)
                        || (host_remote_detonate_button(&button.name)
                            && !self.has_remote_charge(ro.id))
                        || (exact.in_use
                            && !restrict.is_some_and(|state| state.has_battle_plan_update))
                    {
                        return Restricted;
                    }
                    if restrict.is_some_and(|state| {
                        (state.desired_bombardment && opts.contains(CommandOptions::OPTION_ONE))
                            || (state.desired_hold_the_line
                                && opts.contains(CommandOptions::OPTION_TWO))
                            || (state.desired_search_and_destroy
                                && opts.contains(CommandOptions::OPTION_THREE))
                    }) {
                        return Active;
                    }
                    return Available;
                }
                let capture =
                    crate::game_logic::CapturePowerKind::from_special_power_template(power);
                let ready = if capture != crate::game_logic::CapturePowerKind::None {
                    ro.capture.capture_power == capture && ro.capture.capture_power_ready
                } else {
                    ro.special_power.ready
                };
                if !ready {
                    NotReady
                } else if (host_remote_detonate_button(&button.name)
                    && !self.has_remote_charge(ro.id))
                    || (ro.orders.using_ability
                        && !restrict.is_some_and(|state| state.has_battle_plan_update))
                {
                    Restricted
                } else if restrict.is_some_and(|state| {
                    (state.desired_bombardment && opts.contains(CommandOptions::OPTION_ONE))
                        || (state.desired_hold_the_line
                            && opts.contains(CommandOptions::OPTION_TWO))
                        || (state.desired_search_and_destroy
                            && opts.contains(CommandOptions::OPTION_THREE))
                }) {
                    Active
                } else {
                    Available
                }
            }
            _ => Available,
        }
    }

    /// The remote detonate button needs at least one live charge bonded to the planter.
    fn has_remote_charge(&self, planter: ObjectId) -> bool {
        self.objects
            .iter()
            .any(|charge| charge.explosives.remote_charge_planter == Some(planter))
    }

    fn command_set_slot_enabled(&self, ro: &RenderableObject, name: &str) -> bool {
        let n = name.to_ascii_lowercase();
        if n.contains("combatdrop") {
            return self.host_rappeller_count(ro) > 0;
        }
        if n.contains("capture") {
            return ro.capture.capture_power_ready && !ro.orders.using_ability;
        }
        if host_remote_detonate_button(name) {
            return self.has_remote_charge(ro.id);
        }
        if (n.contains("hackinternet") || n.contains("internethack"))
            && ro.hacking_packing_or_unpacking
        {
            return false;
        }
        // C++ ControlBarCommand.cpp:1361-1372 — Evacuate Restricted at containCount<=0.
        if n.contains("evacuate") {
            return ro.normal_enter_occupant_count() > 0;
        }
        // C++ ControlBarCommand.cpp:1385-1424 — not ready => NOT_READY; in-use => RESTRICTED.
        // Live strip only had capture; PUC / snipe / leaflet stayed clickable on cooldown.
        if host_command_uses_special_power_ready(&n) {
            return ro.special_power.ready && !ro.orders.using_ability;
        }
        true
    }

    fn apply_command_set_upgrade_restrictions(
        &self,
        cmds: &mut [UnitCommandButton],
        ro: &RenderableObject,
        panel: &crate::ui::ControlBarSelectionPanelState,
    ) {
        let queued = &self.local.queued_upgrades;
        let unlocked = &self.local.unlocked_sciences;
        let norm = |s: &str| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .flat_map(|c| c.to_lowercase())
                .collect::<String>()
        };
        let queue_full = ro.production.queue.len()
            == crate::game_logic::host_production_buildable_command_residual::MAX_BUILD_QUEUE_BUTTONS_RESIDUAL;
        for cmd in cmds.iter_mut() {
            let cn = norm(&cmd.command_name);
            if !cn.contains("upgrade") {
                continue;
            }
            let owned = unlocked.iter().any(|x| {
                let u = norm(x);
                cn.contains(&u) || u.contains(&cn)
            });
            let researching = queued.iter().any(|x| {
                let u = norm(x);
                cn.contains(&u) || u.contains(&cn)
            }) || (panel.production_is_upgrade
                && panel
                    .production_template
                    .as_ref()
                    .map(|t| {
                        let u = norm(t);
                        cn.contains(&u) || u.contains(&cn)
                    })
                    .unwrap_or(false));
            if owned || researching || queue_full {
                cmd.enabled = false;
            }
        }
    }

    fn apply_command_set_can_make(&self, cmds: &mut Vec<UnitCommandButton>, ro: &RenderableObject) {
        if self.commands.can_make_producer_id != Some(ro.id.0) {
            return;
        }
        let queue_full = ro.production.queue.len()
            == crate::game_logic::host_production_buildable_command_residual::MAX_BUILD_QUEUE_BUTTONS_RESIDUAL;
        for cmd in cmds.iter_mut() {
            let cn = cmd.command_name.to_ascii_lowercase();
            let target = command_button_build_target(self.hud.command_definitions.as_ref(), &cmd.command_name);
            if target.is_none() && !cn.contains("construct") {
                continue;
            }
            if self.commands.can_make_cameos.iter().any(|cameo| {
                cameo.buildable_hidden
                    && target.as_deref().map_or_else(
                        || cn.contains(&cameo.template_name.to_ascii_lowercase()),
                        |target| target == cameo.template_name,
                    )
            }) {
                *cmd = UnitCommandButton::default();
            }
        }
        for cmd in cmds.iter_mut() {
            let cn = cmd.command_name.to_ascii_lowercase();
            let target = command_button_build_target(self.hud.command_definitions.as_ref(), &cmd.command_name);
            if target.is_none() && !cn.contains("construct") {
                continue;
            }
            if ro.construction.is_dozer_task_pending && !self.commands.builders_queue {
                cmd.enabled = false;
                continue;
            }
            if queue_full {
                cmd.enabled = false;
                continue;
            }
            if let Some(cameo) = self.commands.can_make_cameos.iter().find(|cameo| {
                target.as_deref().map_or_else(
                    || cn.contains(&cameo.template_name.to_ascii_lowercase()),
                    |target| target == cameo.template_name,
                )
            }) {
                cmd.enabled = cameo.available;
            }
        }
    }

    fn overlay_command_set_occupants(&self, cmds: &mut [UnitCommandButton], ro: &RenderableObject) {
        // C++ doTransportInventoryUI: empty EXIT_CONTAINER starts disabled;
        // extraSlotsInUse hides overflow slots; unmanned hides all exits.
        let extra_slots: usize = ro
            .occupants.garrisoned_units
            .iter()
            .filter_map(|id| self.objects.iter().find(|o| o.id == *id && !o.destroyed))
            .map(|o| o.transport.transport_slot_count.max(1).saturating_sub(1))
            .sum();
        let transport_max = if ro.occupants.max_garrison > 0 {
            ro.occupants.max_garrison.saturating_sub(extra_slots)
        } else {
            usize::MAX
        };
        let unmanned = ro.disables.unmanned;
        let occupants = self.presentation_inventory_occupants(ro);
        let mut occ_iter = occupants.into_iter();
        let mut inventory_command_count = 0usize;
        for cmd in cmds.iter_mut() {
            let n = cmd.command_name.to_ascii_lowercase();
            let is_exit = (n.contains("exit") || n.contains("transport"))
                && !n.contains("evacuate")
                && !n.contains("beacon");
            if !is_exit {
                continue;
            }
            inventory_command_count += 1;
            cmd.enabled = false;
            cmd.exit_object_id = None;
            cmd.overlay_image = None;
            if unmanned || inventory_command_count > transport_max {
                *cmd = UnitCommandButton::default();
                continue;
            }
            let Some(occ) = occ_iter.next() else {
                continue;
            };
            if occ.object_id != 0 {
                cmd.exit_object_id = Some(occ.object_id);
                cmd.enabled = true;
            }
            if !occ.button_image.is_empty() {
                cmd.button_image = occ.button_image;
            }
            cmd.overlay_image = occ.overlay_image;
        }
    }

    fn presentation_inventory_occupants(
        &self,
        ro: &RenderableObject,
    ) -> Vec<generals_presentation::hud::StructureInventoryOccupant> {
        // C++ Object::getContain()->getContainedObjects() is a single list; the
        // host carries it split across garrisoned_units (structures) and
        // occupants (transports), so both feed inventory/exit binding.
        // Contained riders are render-excluded (drawable-hidden) so the exit
        // button binds the roster id itself when no portrait residual exists
        // (C++ doTransportInventoryUI binds the contain-list identity).
        let mut contained: Vec<ObjectId> = Vec::new();
        for id in ro.occupants.garrisoned_units.iter() {
            if !contained.contains(id) {
                contained.push(*id);
            }
        }
        contained
            .iter()
            .filter_map(|id| self.commands.inventory_occupants.get(&id.0).cloned())
            .collect()
    }

    /// C++ `populateOCLTimer` — countdown display plus Sell or SetRallyPoint.
    fn populate_ocl_timer_strip(&self, ro: &RenderableObject) -> Vec<UnitCommandButton> {
        use generals_presentation::hud::{
            OclTimerButtonKind, format_ocl_timer_display, ocl_timer_button_kind,
        };
        let is_tech = Self::object_has_kind(ro, crate::game_logic::KindOf::TechBuilding);
        let is_rally = Self::object_has_kind(ro, crate::game_logic::KindOf::AutoRallypoint);
        let kind = ocl_timer_button_kind(is_tech, is_rally);
        let (text, _) = format_ocl_timer_display(ro.indicators.ocl_timer_seconds, 0.0);
        let mut cmds = vec![UnitCommandButton {
            command_name: String::new(),
            enabled: false,
            button_image: text,
            ..Default::default()
        }];
        match kind {
            OclTimerButtonKind::Sell => cmds.push(UnitCommandButton {
                command_name: "Command_Sell".into(),
                enabled: true,
                ..Default::default()
            }),
            OclTimerButtonKind::RallyPoint => cmds.push(UnitCommandButton {
                command_name: "Command_SetRallyPoint".into(),
                enabled: true,
                ..Default::default()
            }),
            OclTimerButtonKind::Hidden => {}
        }
        // C++ populateOCLTimer does not run getCommandAvailability wipe.
        cmds
    }

    /// C++ `populateStructureInventory` — slots 0-9 StructureExit + Stop/Evacuate.
    fn populate_structure_inventory_strip(&self, ro: &RenderableObject) -> Vec<UnitCommandButton> {
        use generals_presentation::hud::{
            MAX_STRUCTURE_INVENTORY_BUTTONS, STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME,
            STRUCTURE_INVENTORY_EVACUATE_ID, STRUCTURE_INVENTORY_EXIT_COMMAND_NAME,
            STRUCTURE_INVENTORY_STOP_COMMAND_NAME, STRUCTURE_INVENTORY_STOP_ID,
            StructureInventoryOccupant,
        };
        let mut occupants = self.presentation_inventory_occupants(ro);
        let max_capacity = ro.occupants.max_garrison.max(occupants.len());
        if occupants.is_empty() {
            let count = ro
                .occupants.garrisoned_units
                .len()
                .max(ro.occupants.occupant_count as usize)
                .min(max_capacity);
            occupants.resize(count, StructureInventoryOccupant::default());
        }
        let slot_count = max_capacity.min(MAX_STRUCTURE_INVENTORY_BUTTONS);
        let contained = occupants.len();
        let mut cmds = Vec::with_capacity(14);
        for i in 0..14 {
            if i < MAX_STRUCTURE_INVENTORY_BUTTONS {
                if i < slot_count {
                    let occ = occupants.get(i);
                    cmds.push(UnitCommandButton {
                        command_name: STRUCTURE_INVENTORY_EXIT_COMMAND_NAME.into(),
                        enabled: occ.is_some(),
                        exit_object_id: occ.and_then(|o| (o.object_id != 0).then_some(o.object_id)),
                        button_image: occ.map(|o| o.button_image.clone()).unwrap_or_default(),
                        overlay_image: occ.and_then(|o| o.overlay_image.clone()),
                        ..Default::default()
                    });
                } else {
                    cmds.push(UnitCommandButton::default());
                }
            } else if i == STRUCTURE_INVENTORY_STOP_ID {
                cmds.push(UnitCommandButton {
                    command_name: STRUCTURE_INVENTORY_STOP_COMMAND_NAME.into(),
                    enabled: contained > 0,
                    ..Default::default()
                });
            } else if i == STRUCTURE_INVENTORY_EVACUATE_ID {
                cmds.push(UnitCommandButton {
                    command_name: STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME.into(),
                    enabled: contained > 0,
                    ..Default::default()
                });
            } else {
                cmds.push(UnitCommandButton::default());
            }
        }
        self.apply_host_disabled_command_strip(&mut cmds, ro);
        cmds
    }
}

/// C++ `ControlBar::populateCommand` reads `Object::getCommandSetString`
/// (the authored ThingTemplate CommandSet or its script override). An Object
/// with neither has no command set; no retail name is inferred from its template.
fn command_set_name_for_object(ro: &RenderableObject) -> String {
    if !ro.commands.command_set_name.is_empty() {
        ro.commands.command_set_name.clone()
    } else {
        ro.commands.command_set_override.clone()
    }
}

/// C++ `ControlBar::populateCommand` — 14 WND slots, empty/SCRIPT_ONLY stay holes.
/// `CommandSet::getCommandButton` consults leftover `GameLogic::findControlBarOverride`
/// before the INI buttons so COMMANDBAR_ADD/REMOVE hide or replace slots.
fn command_set_slots_for(
    defs: Defs<'_>,
    set_name: &str,
    overrides: &generals_sim::command::ControlBarOverrides,
) -> Option<Vec<Option<String>>> {
    // C++ TheControlBar->findCommandSet (ControlBar.cpp) resolves only the
    // session's loaded CommandSet.ini; a missing set shows no buttons.
    let mut slots = command_set_slots_from_ini(defs, set_name)?;
    apply_receiving_control_bar_overrides(defs, set_name, &mut slots, overrides);
    Some(slots)
}

/// C++ `CommandSet::getCommandButton` (`ControlBar.cpp:810-817`).
fn apply_receiving_control_bar_overrides(
    defs: Defs<'_>,
    set_name: &str,
    slots: &mut [Option<String>],
    overrides: &generals_sim::command::ControlBarOverrides,
) {
    if set_name.is_empty() {
        return;
    }
    for (i, slot) in slots.iter_mut().enumerate() {
        match overrides.button(set_name, i as i32) {
            None => {}
            Some(None) => *slot = None,
            Some(Some(name)) => {
                *slot = if command_is_script_only(defs, name) {
                    None
                } else {
                    Some(name.to_string())
                };
            }
        }
    }
}

fn command_set_slots_from_ini(defs: Defs<'_>, set_name: &str) -> Option<Vec<Option<String>>> {
    if set_name.is_empty() {
        return None;
    }
    let set = defs?.find_command_set_nocase(set_name)?;
    if set.is_empty() {
        return None;
    }
    let mut slots = vec![None; 14];
    for (i, button) in set.buttons.iter().take(14).enumerate() {
        match button {
            Some(name) if !command_is_script_only(defs, name) => {
                slots[i] = Some(name.clone());
            }
            _ => {}
        }
    }
    Some(slots)
}

/// C++ `ControlBar::addCommonCommands` — slot intersection, OK_FOR_MULTI_SELECT only.
fn intersect_command_set_slots(
    defs: Defs<'_>,
    set_names: &[String],
    overrides: &generals_sim::command::ControlBarOverrides,
) -> Vec<Option<String>> {
    let mut common = vec![None; 14];
    let mut saw_first = false;
    for name in set_names {
        let name = name.trim();
        if name.is_empty() {
            return vec![None; 14];
        }
        let Some(slots) = command_set_slots_for(defs, name, overrides) else {
            // C++ clears the shared set when a selected object has no CommandSet.
            return vec![None; 14];
        };
        if !saw_first {
            for i in 0..14 {
                if let Some(cmd) = slots.get(i).and_then(|s| s.as_deref()) {
                    if command_ok_for_multi_select(defs, cmd) {
                        common[i] = Some(cmd.to_string());
                    }
                }
            }
            saw_first = true;
            continue;
        }
        for i in 0..14 {
            let incoming = slots.get(i).and_then(|s| s.as_deref());
            let existing = common[i].as_deref();
            let attack = incoming.is_some_and(command_is_attack_move)
                || existing.is_some_and(command_is_attack_move);
            if attack && common[i].is_none() {
                common[i] = incoming.map(str::to_string);
                continue;
            }
            if attack {
                continue;
            }
            let matches = match (incoming, existing) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (None, None) => true,
                _ => false,
            };
            if !matches {
                common[i] = None;
            }
        }
    }
    if !saw_first {
        return Vec::new();
    }
    common
}

fn command_is_attack_move(name: &str) -> bool {
    name.to_ascii_lowercase().contains("attackmove")
}

fn command_ok_for_multi_select(defs: Defs<'_>, name: &str) -> bool {
    if let Some(button) = defs.and_then(|defs| defs.find_command_button(name)) {
        return button.options.ok_for_multi_select;
    }
    let n = name.to_ascii_lowercase();
    n.contains("attackmove") || n.contains("guard") || n.ends_with("stop") || n.contains("evacuate")
}

fn command_is_script_only(defs: Defs<'_>, name: &str) -> bool {
    if name.to_ascii_uppercase().contains("FAKECOMMAND") {
        return true;
    }
    defs.and_then(|defs| defs.find_command_button(name))
        .is_some_and(|button| button.options.scripted_only)
}

/// C++ GUI_COMMAND_SPECIAL_POWER* readiness. Capture/detonate/drop stay on their own gates.
fn host_command_uses_special_power_ready(n: &str) -> bool {
    n.contains("particleuplink")
        || n.contains("particlecannon")
        || n.contains("leafletdrop")
        || n.contains("snipe")
        || n.contains("specialpower")
        || n.contains("spysatellite")
        || n.contains("spectregunship")
        || n.contains("a10thunderbolt")
        || n.contains("scudstorm")
        || n.contains("nuclearmissile")
        || n.contains("neutronmissile")
        || n.contains("cashhack")
        || n.contains("sneakattack")
        || n.contains("ciaintelligence")
        || n.contains("gpsscrambler")
}

fn command_button_build_target(defs: Defs<'_>, name: &str) -> Option<String> {
    let button = defs?.find_command_button(name)?;
    matches!(button.command.as_str(), "UNIT_BUILD" | "DOZER_CONSTRUCT")
        .then(|| button.object.clone())
}

/// The authored remote-charge detonate buttons gated by
/// [`PresentationFrame::command_set_slot_enabled`] on the host charge list.
fn host_remote_detonate_button(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("detonate") && (n.contains("charge") || n.contains("demo"))
}
