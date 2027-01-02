//! The command buttons of a selection, evaluated once per frame.
//!
//! `ControlBar::evaluateContextUI` (ControlBar.cpp:1580-1877) picks the context
//! and `populateCommand` (ControlBarCommand.cpp:246-420) fills it. Every
//! interface shows this result; none of them evaluates a button again.

use super::*;
use game_engine::common::ini::ini_command_button::{
    CommandButton as IniCommandButton, map_gui_command_to_command_type,
};
use game_engine::common::message_stream::CommandType;
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType};
use generals_game_domain::command_options::{
    CommandAvailability, SpecialPowerCommandOption as Options,
};
use generals_presentation::command::{CommandBar, CommandContext, UnitCommandButton};
use generals_presentation::hud::{
    MAX_STRUCTURE_INVENTORY_BUTTONS, OclTimerButtonKind, STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME,
    STRUCTURE_INVENTORY_EVACUATE_ID, STRUCTURE_INVENTORY_EXIT_COMMAND_NAME,
    STRUCTURE_INVENTORY_STOP_COMMAND_NAME, STRUCTURE_INVENTORY_STOP_ID, StructureInventoryOccupant,
    ocl_timer_button_kind,
};
use generals_sim::command::{
    BattlePlan, BattlePlanState, BuildQuote, COMMAND_STRIP_SLOTS, CasterFacts, CommandCatalog,
    DisabledState, PlayerFacts, PowerState, WeaponState, command_state, shared_command_state,
};

use crate::game_logic::KindOf;

/// Module state that buttons of a selected object depend on and that its
/// rendered row does not carry.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct CommandModules {
    pub battle_plans: Option<BattlePlanState>,
    pub dock_open: bool,
    pub mine_clearing: bool,
}

impl CommandModules {
    fn of(logic: &GameLogic, object: &RenderableObject) -> Self {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlan, HostBattlePlanTransition, is_strategy_center_template,
        };
        let plan = |plan: HostBattlePlan| match plan {
            HostBattlePlan::Bombardment => BattlePlan::Bombardment,
            HostBattlePlan::HoldTheLine => BattlePlan::HoldTheLine,
            HostBattlePlan::SearchAndDestroy => BattlePlan::SearchAndDestroy,
        };
        let has_plans = object.kind_of.contains(&KindOf::FSStrategyCenter)
            || is_strategy_center_template(&object.template_name);
        let battle_plans = has_plans.then(|| {
            let door = logic.battle_plans().door_state_for_center(object.id);
            BattlePlanState {
                chosen: door.and_then(|door| door.desired_plan.or(door.door_plan)).map(plan),
                bombarding: door.is_some_and(|door| {
                    door.status == HostBattlePlanTransition::Active
                        && door.door_plan == Some(HostBattlePlan::Bombardment)
                }),
            }
        });
        let live = logic.host_object(object.id);
        Self {
            battle_plans,
            dock_open: live.is_some_and(|live| {
                live.is_railed_transport() && !live.transit.railed_transit.in_transit
            }),
            mine_clearing: live.is_some_and(|live| live.test_weapon_condition(8)),
        }
    }
}

impl PresentationFrame {
    pub(crate) fn freeze_command_modules(&mut self, logic: &GameLogic) {
        self.commands.modules = self
            .objects
            .selected_for_ui(&self.selected)
            .map(|object| (object.id, CommandModules::of(logic, object)))
            .collect();
    }

    /// Resolve an authored button against this frame's own command catalog,
    /// including map overrides.
    pub fn command_button_definition(&self, name: &str) -> Option<IniCommandButton> {
        self.hud.command_definitions.as_ref()?.find_command_button(name)
    }

    /// Authored promotion buttons for the local player, in rank and slot order.
    pub fn purchase_science_buttons(
        &self,
    ) -> impl Iterator<Item = &generals_presentation::command::ScienceButtonState> {
        self.commands.purchase_science.iter().flatten().filter(|button| {
            !button.is_hidden && !button.command_name.is_empty() && button.science_type != SCIENCE_INVALID
        })
    }

    /// The command bar of the local selection. With `shared_training`, several
    /// selected factories offer the units they can all train.
    pub fn command_bar(&self, shared_training: bool) -> CommandBar {
        let mut selected: Vec<_> = self.objects.selected_for_ui(&self.selected).collect();
        let casters = selected.iter().map(|object| object.id.0).collect();
        // An angry mob is a nexus plus members that the interface ignores.
        if selected.iter().any(|object| !object.kind_of.contains(&KindOf::IgnoredInGui)) {
            selected.retain(|object| !object.kind_of.contains(&KindOf::IgnoredInGui));
        }
        CommandBar { casters, ..self.command_bar_for(&selected, shared_training) }
    }

    /// Everything the client's bar needs to know about this frame.
    #[cfg(feature = "game_client")]
    pub(crate) fn control_bar_frame<'a>(
        &'a self,
        shared_training: bool,
        promotions: &'a game_client::gui::control_bar::PromotionFacts,
    ) -> game_client::gui::control_bar::ControlBarFrame<'a> {
        game_client::gui::control_bar::ControlBarFrame {
            definitions: self.hud.command_definitions.as_ref(),
            player_id: self.local.player_id,
            commands: self.command_bar(shared_training),
            shortcuts: self.commands.shortcuts.clone(),
            promotions,
            cameo_flashes: &self.indicators.cameo_flash,
            logic_frame: self.frame.0,
            game_ending: false,
            roster: None,
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn promotion_facts(&self) -> game_client::gui::control_bar::PromotionFacts {
        game_client::gui::control_bar::PromotionFacts {
            rows: self.commands.purchase_science.clone(),
            points: self.local.science_purchase_points,
            rank: self.local.rank_level as i32,
            progress_percent: self.local.rank_progress_percent,
        }
    }

    #[cfg(feature = "game_client")]
    pub fn apply_to_control_bar(
        &self,
        bar: &mut game_client::gui::control_bar::ControlBar,
        effects: &mut game_client::gui::ui_effects::UiEffects<'_>,
    ) {
        bar.present(self.control_bar_frame(false, &self.promotion_facts()), effects);
    }

    /// The selection's buttons, as the headless interfaces show them.
    pub fn unit_command_buttons(&self) -> Vec<UnitCommandButton> {
        self.command_bar(false).slots
    }

    /// The buttons of one object, whatever is selected.
    pub(super) fn object_command_buttons(&self, object: &RenderableObject) -> Vec<UnitCommandButton> {
        self.command_bar_for(&[object], false).slots
    }

    fn command_bar_for(&self, selected: &[&RenderableObject], shared_training: bool) -> CommandBar {
        let Some(&primary) = selected.first() else {
            return CommandBar::default();
        };
        let (context, slots) = self.command_context(primary, selected, shared_training);
        CommandBar {
            context,
            casters: selected.iter().map(|object| object.id.0).collect(),
            slots,
        }
    }

    fn command_context(
        &self,
        primary: &RenderableObject,
        selected: &[&RenderableObject],
        shared_training: bool,
    ) -> (CommandContext, Vec<UnitCommandButton>) {
        let garrison = primary.occupants.max_garrison > 0;
        let beacon = || (CommandContext::Beacon, vec![always_enabled("Command_BeaconDelete")]);
        if !self.is_owned_by_local(primary) {
            return if primary.indicators.is_beacon {
                beacon()
            } else if garrison && primary.team == crate::game_logic::Team::Neutral {
                (CommandContext::StructureInventory, self.structure_inventory(primary))
            } else {
                Default::default()
            };
        }
        if selected.len() > 1 {
            return (CommandContext::MultiSelect, self.command_set_slots(selected, shared_training));
        }
        if primary.construction.under_construction {
            let cancel = always_enabled("Command_CancelConstruction");
            return (CommandContext::UnderConstruction, vec![cancel]);
        }
        let has_command_set = !primary.commands.effective_set_name().is_empty();
        if garrison && !has_command_set {
            return (CommandContext::StructureInventory, self.structure_inventory(primary));
        }
        // ControlBarOCLTimer.cpp:55-104
        if primary.indicators.ocl_timer_seconds > 0 {
            let button = match ocl_timer_button_kind(
                primary.kind_of.contains(&KindOf::TechBuilding),
                primary.kind_of.contains(&KindOf::AutoRallypoint),
            ) {
                OclTimerButtonKind::Sell => Some("Command_Sell"),
                OclTimerButtonKind::RallyPoint => Some("Command_SetRallyPoint"),
                OclTimerButtonKind::Hidden => None,
            };
            let context = CommandContext::OclTimer { seconds: primary.indicators.ocl_timer_seconds };
            return (context, button.map(always_enabled).into_iter().collect());
        }
        if has_command_set {
            return (CommandContext::Command, self.command_set_slots(selected, shared_training));
        }
        if primary.indicators.is_beacon { beacon() } else { Default::default() }
    }

    /// Evaluate the selection's command set. Authored holes and hidden buttons
    /// keep their slot.
    fn command_set_slots(
        &self,
        selected: &[&RenderableObject],
        shared_training: bool,
    ) -> Vec<UnitCommandButton> {
        let Some(definitions) = self.hud.command_definitions.as_ref() else {
            return Vec::new();
        };
        let player = PlayerFacts {
            upgrades: &self.local.completed_upgrades,
            queued_upgrades: &self.local.queued_upgrades,
            sciences: self.local_sciences(),
            money: self.local.supplies,
        };
        let casters: Vec<_> =
            selected.iter().map(|object| (*object, self.caster_facts(object))).collect();
        definitions.with_catalog(|buttons, sets| {
            let catalog = CommandCatalog { buttons, sets, overrides: &self.hud.control_bar_overrides };
            let names = selected.iter().map(|object| object.commands.effective_set_name());
            let Some(authored) = (match selected {
                [one] => catalog.single(one.commands.effective_set_name()),
                _ => catalog.shared(names, shared_training),
            }) else {
                return Vec::new();
            };
            let mut slots = Vec::with_capacity(COMMAND_STRIP_SLOTS);
            slots.extend(authored.map(|button| {
                let Some(button) = button else {
                    return UnitCommandButton::default();
                };
                let required = button
                    .special_power_template
                    .as_deref()
                    .and_then(|power| definitions.required_science(power));
                self.command_slot(button, required, &casters, &player)
            }));
            self.bind_passengers(&mut slots, &authored, selected[0]);
            slots
        })
    }

    fn command_slot(
        &self,
        button: &IniCommandButton,
        required_science: Option<ScienceType>,
        casters: &[(&RenderableObject, CasterFacts<'_>)],
        player: &PlayerFacts<'_>,
    ) -> UnitCommandButton {
        // ControlBarCommand.cpp:337-415: a power without its science is hidden,
        // and a higher level of it borrows the look of its promotion button.
        let gated = button.options_bits & Options::NEED_SPECIAL_POWER_SCIENCE.bits() != 0
            && required_science.is_some_and(|science| science != SCIENCE_INVALID);
        let owns = |science: &ScienceType| player.sciences.binary_search(science).is_ok();
        if gated && !required_science.as_ref().is_some_and(owns) {
            return UnitCommandButton::default();
        }
        let quote = self.build_quote(button);
        let state = shared_command_state(casters.iter().map(|(object, facts)| {
            let power = button
                .special_power_template
                .as_deref()
                .and_then(|power| power_state(object, power));
            command_state(button, facts, player, power, quote)
        }));
        if state.availability == CommandAvailability::Hidden {
            return UnitCommandButton::default();
        }
        let level = gated
            .then(|| button.parsed_science_required.iter().take_while(|science| owns(science)).last())
            .flatten();
        UnitCommandButton {
            command_name: button.name.clone(),
            enabled: state.availability.can_act(),
            availability: state.availability,
            clock_percent: state.clock_percent,
            promotion_command: level.and_then(|level| {
                super::shortcuts::promotion_button(&self.commands.purchase_science, *level)
            }),
            ..Default::default()
        }
    }

    fn local_sciences(&self) -> &[ScienceType] {
        self.local.receiving_science_player.as_deref().map_or(&[], |player| player.science_ids())
    }

    /// The first quote for what a button makes. Any quote can hide the button.
    fn build_quote(&self, button: &IniCommandButton) -> Option<BuildQuote> {
        let made = if button.object.is_empty() { &button.upgrade } else { &button.object };
        if made.is_empty() {
            return None;
        }
        let mut quotes = self
            .commands
            .can_make_cameos
            .iter()
            .filter(|cameo| cameo.template_name.eq_ignore_ascii_case(made))
            .peekable();
        let available = quotes.peek()?.available;
        Some(if quotes.any(|cameo| cameo.buildable_hidden) {
            BuildQuote::Unbuildable
        } else if available {
            BuildQuote::Available
        } else {
            BuildQuote::Blocked
        })
    }

    fn caster_facts<'a>(&self, object: &'a RenderableObject) -> CasterFacts<'a> {
        let modules = self.commands.modules.get(&object.id).copied().unwrap_or_default();
        let weapon = |equipped: bool| match equipped {
            false => WeaponState::Missing,
            true if object.weapon.reload_time != 0. && object.weapon.fire_status != 0 => {
                WeaponState::Reloading
            }
            true => WeaponState::Ready,
        };
        let queue = &object.production.queue;
        CasterFacts {
            script_disabled: object.disables.script_disabled,
            script_unpowered: object.disables.script_underpowered,
            unmanned: object.disables.unmanned,
            script_unsellable: object.construction.script_unsellable,
            single_use_spent: object.commands.single_use_command_used,
            moving: object.motion.moving,
            disabled: if !object.disables.disabled {
                DisabledState::No
            } else if self.commands.disabled_only_underpowered.contains(&object.id.0) {
                DisabledState::OnlyUnderpowered
            } else {
                DisabledState::Yes
            },
            subdued: object.disables.subdued,
            upgrades: &object.applied_upgrades,
            unaffected_upgrades: crate::game_logic::host_slave_drones::slave_drone_unaffected_upgrade_names(
                object.applied_upgrades.iter().map(String::as_str),
            ),
            queue_length: queue.len(),
            queued_upgrades: queue
                .iter()
                .filter(|item| item.is_upgrade)
                .map(|item| item.template_name.as_str())
                .collect(),
            occupants: object.normal_enter_occupant_count(),
            rappellers: usize::from(object.occupants.rappeller_count),
            hacking: object.orders.hacking_packing_or_unpacking,
            builder_busy: object.construction.is_dozer_task_pending && !self.commands.builders_queue,
            dock_open: modules.dock_open,
            overcharged: object.power.overcharge_enabled,
            battle_plans: modules.battle_plans,
            weapons: [
                weapon(object.weapon.present),
                weapon(object.weapon.set.has_secondary_weapon),
                weapon(
                    object.weapon.projectile_clip_statuses[2].is_some()
                        || object.weapon.active_weapon_slot == 2,
                ),
            ],
            active_weapon: object.weapon.active_weapon_slot,
            mine_clearing: modules.mine_clearing,
        }
    }

    /// `doTransportInventoryUI` (ControlBarCommand.cpp:118-241): exit buttons
    /// show the passengers. Seats taken by large passengers lose their button.
    fn bind_passengers(
        &self,
        slots: &mut [UnitCommandButton],
        authored: &[Option<&IniCommandButton>],
        transport: &RenderableObject,
    ) {
        let extra_seats: usize = transport
            .occupants
            .garrisoned_units
            .iter()
            .filter_map(|id| self.objects.matching(*id, |object| !object.destroyed))
            .map(|object| object.transport.transport_slot_count.max(1) - 1)
            .sum();
        let seats = match transport.occupants.max_garrison {
            0 => usize::MAX,
            seats => seats.saturating_sub(extra_seats),
        };
        let mut passengers = self.passengers(transport).into_iter();
        let exits = slots.iter_mut().zip(authored).filter(|(_, button)| {
            button.is_some_and(|button| {
                map_gui_command_to_command_type(&button.command) == CommandType::Exit
            })
        });
        for (seat, (slot, _)) in exits.enumerate() {
            if seat >= seats {
                *slot = UnitCommandButton::default();
            } else {
                bind_passenger(slot, passengers.next());
            }
        }
    }

    /// Passengers in boarding order. A repeated ID takes only one seat.
    fn passengers(&self, transport: &RenderableObject) -> Vec<StructureInventoryOccupant> {
        let ids = &transport.occupants.garrisoned_units;
        ids.iter()
            .enumerate()
            .filter(|(index, id)| !ids[..*index].contains(id))
            .filter_map(|(_, id)| self.commands.inventory_occupants.get(&id.0).cloned())
            .collect()
    }

    /// `populateStructureInventory` (ControlBarStructureInventory.cpp:78-178).
    fn structure_inventory(&self, building: &RenderableObject) -> Vec<UnitCommandButton> {
        let passengers = self.passengers(building);
        let seats = building.occupants.max_garrison.max(passengers.len());
        let occupied = !passengers.is_empty() || building.normal_enter_occupant_count() > 0;
        let mut slots = vec![UnitCommandButton::default(); COMMAND_STRIP_SLOTS];
        let mut passengers = passengers.into_iter();
        for slot in &mut slots[..seats.min(MAX_STRUCTURE_INVENTORY_BUTTONS)] {
            *slot = always_enabled(STRUCTURE_INVENTORY_EXIT_COMMAND_NAME);
            bind_passenger(slot, passengers.next());
        }
        for (index, name) in [
            (STRUCTURE_INVENTORY_STOP_ID, STRUCTURE_INVENTORY_STOP_COMMAND_NAME),
            (STRUCTURE_INVENTORY_EVACUATE_ID, STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME),
        ] {
            slots[index] = UnitCommandButton { enabled: occupied, ..always_enabled(name) };
        }
        slots
    }
}

fn always_enabled(name: &str) -> UnitCommandButton {
    UnitCommandButton { command_name: name.into(), enabled: true, ..Default::default() }
}

/// An exit button without a passenger stays visible and disabled.
fn bind_passenger(slot: &mut UnitCommandButton, passenger: Option<StructureInventoryOccupant>) {
    let passenger = passenger.unwrap_or_default();
    slot.exit_object_id = (passenger.object_id != 0).then_some(passenger.object_id);
    slot.enabled &= slot.exit_object_id.is_some();
    slot.button_image = passenger.button_image;
    slot.overlay_image = passenger.overlay_image;
}

fn power_state(object: &RenderableObject, template: &str) -> Option<PowerState> {
    object
        .special_power
        .module_states
        .iter()
        .find(|module| module.template_name.eq_ignore_ascii_case(template))
        .map(|module| PowerState {
            ready: module.ready,
            progress: module.percent_ready,
            in_use: module.in_use,
            nothing_to_detonate: module.detonate_without_charges,
        })
}
