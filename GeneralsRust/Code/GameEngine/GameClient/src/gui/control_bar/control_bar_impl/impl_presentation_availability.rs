// Live-host getCommandAvailability residual when OBJECT_REGISTRY is empty.
// C++ ControlBarCommand.cpp:1032-1514.

/// C++ Weapon::getStatus READY_TO_FIRE / RELOADING_CLIP ordinals.
const WEAPON_FIRE_READY: u8 = 0;
const WEAPON_FIRE_RELOADING_CLIP: u8 = 3;

/// Presentation-stamped facts leftover ControlBar uses instead of dual-world Object.
#[derive(Debug, Clone, Default)]
pub struct PresentationAvailabilityResidual {
    pub single_use_used: bool,
    pub moving: bool,
    pub completed_upgrades: Vec<String>,
    pub has_production: bool,
    pub occupant_count: usize,
    /// C++ `getRappellerCount` (`ControlBarCommand.cpp:972-987`): contained
    /// occupants carrying `KINDOF_CAN_RAPPEL`.
    pub rappeller_count: usize,
    pub hacking_packing_or_unpacking: bool,
    pub dock_open: bool,
    /// C++ Strategy Center BattlePlanUpdate present.
    pub has_battle_plan_update: bool,
    /// C++ PLANSTATUS_BOMBARDMENT (active door).
    pub active_battle_plan_bombardment: bool,
    pub battle_plan_bombardment: bool,
    pub battle_plan_hold_the_line: bool,
    pub battle_plan_search_and_destroy: bool,
    pub overcharge_active: bool,
    pub special_power_in_use: bool,
    pub weapon_reload_time: f32,
    pub weapon_fire_status: u8,
    pub has_primary_weapon: bool,
    pub has_secondary_weapon: bool,
    pub has_tertiary_weapon: bool,
    pub active_weapon_slot: u8,
    pub mine_clearing_weaponset: bool,
    /// C++ OBJECT_STATUS_SCRIPT_DISABLED — entire command set Hidden.
    pub script_disabled: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNPOWERED — entire command set Hidden.
    pub script_unpowered: bool,
    /// C++ DISABLED_UNMANNED — entire command set Hidden.
    pub unmanned: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE — hide Sell.
    pub script_unsellable: bool,
    /// C++ DISABLED_SUBDUED — restrict Sell / Evacuate / Exit.
    pub disabled_subdued: bool,
    /// Object-level applied upgrades (OBJECT_UPGRADE hasUpgrade).
    pub object_applied_upgrades: Vec<String>,
    /// Player-level completed upgrades (PLAYER_UPGRADE hasUpgradeComplete).
    pub player_completed_upgrades: Vec<String>,
    /// OBJECT_UPGRADE names this object is not affected by.
    pub object_unaffected_upgrades: Vec<String>,
    /// C++ `dozerAI->isTaskPending(DOZER_TASK_BUILD)` — construct cameos Restricted.
    pub is_dozer_task_pending: bool,
}

impl ControlBar {
    pub fn apply_presentation_availability(&mut self, residual: PresentationAvailabilityResidual) {
        self.presentation_availability = residual;
    }

    pub fn presentation_availability(&self) -> &PresentationAvailabilityResidual {
        &self.presentation_availability
    }
}

fn leftover_presentation_has_upgrade(
    residual: &PresentationAvailabilityResidual,
    upgrade: &str,
) -> bool {
    residual
        .completed_upgrades
        .iter()
        .any(|owned| owned.eq_ignore_ascii_case(upgrade))
}

fn leftover_presentation_has_weapon_slot(
    residual: &PresentationAvailabilityResidual,
    slot: WeaponSlotType,
) -> bool {
    match slot {
        WeaponSlotType::Primary => residual.has_primary_weapon,
        WeaponSlotType::Secondary => residual.has_secondary_weapon,
        WeaponSlotType::Tertiary => residual.has_tertiary_weapon,
    }
}

fn leftover_presentation_slot_index(slot: WeaponSlotType) -> u8 {
    match slot {
        WeaponSlotType::Primary => 0,
        WeaponSlotType::Secondary => 1,
        WeaponSlotType::Tertiary => 2,
    }
}

/// C++ ControlBarCommand.cpp:1032-1106, 1361-1372, 1474-1486.
fn leftover_presentation_common_restricted(
    bar: &ControlBar,
    command: &CommandButton,
    entry: Option<&crate::presentation_translator_residual::TranslatorCatalogEntry>,
) -> bool {
    let residual = &bar.presentation_availability;
    if residual.single_use_used {
        return true;
    }
    if (command.options & CommandOption::MustBeStopped as u32) != 0 && residual.moving {
        return true;
    }
    if (command.options & CommandOption::NeedUpgrade as u32) != 0 && !command.upgrade.is_empty() {
        if !leftover_presentation_has_upgrade(residual, &command.upgrade) {
            return true;
        }
    }
    if (command.options & CommandOption::NotQueueable as u32) != 0 && residual.has_production {
        return true;
    }
    if command.command_type == CommandType::Evacuate {
        let count = entry
            .map(|e| e.occupant_count as usize)
            .unwrap_or(residual.occupant_count);
        if count == 0 {
            return true;
        }
    }
    if command.command_type == CommandType::InternetHack && residual.hacking_packing_or_unpacking {
        return true;
    }
    if command.command_type == CommandType::DozerConstruct && residual.is_dozer_task_pending {
        return true;
    }
    false
}

/// C++ ControlBarCommand.cpp:1375-1383, 1488-1503.
fn leftover_presentation_stop_or_rail(
    bar: &ControlBar,
    command: &CommandButton,
) -> Option<CommandAvailability> {
    let residual = &bar.presentation_availability;
    match command.command_type {
        CommandType::DoStop if (command.options & CommandOption::OptionOne as u32) != 0 => {
            let non_bombardment = residual.battle_plan_hold_the_line
                || residual.battle_plan_search_and_destroy;
            if non_bombardment && !residual.battle_plan_bombardment {
                Some(CommandAvailability::Restricted)
            } else {
                Some(CommandAvailability::Available)
            }
        }
        CommandType::ExecuteRailedTransport => {
            if residual.dock_open {
                Some(CommandAvailability::Available)
            } else {
                Some(CommandAvailability::Restricted)
            }
        }
        _ => None,
    }
}

/// C++ ControlBarCommand.cpp:1184-1196, 1361-1372 — SCRIPT_UNSELLABLE / SUBDUED.
fn leftover_presentation_sell_or_subdued(
    bar: &ControlBar,
    command: &CommandButton,
) -> Option<CommandAvailability> {
    let residual = &bar.presentation_availability;
    if command.command_type == CommandType::Sell && residual.script_unsellable {
        return Some(CommandAvailability::Hidden);
    }
    if residual.disabled_subdued
        && matches!(
            command.command_type,
            CommandType::Sell | CommandType::Evacuate | CommandType::Exit
        )
    {
        return Some(CommandAvailability::Restricted);
    }
    None
}

fn leftover_presentation_fire_weapon(
    residual: &PresentationAvailabilityResidual,
    command: &CommandButton,
) -> CommandAvailability {
    if leftover_presentation_has_weapon_slot(residual, command.weapon_slot) {
        if residual.weapon_reload_time == 0.0 {
            return CommandAvailability::Available;
        }
        if residual.weapon_fire_status == WEAPON_FIRE_RELOADING_CLIP
            || residual.weapon_fire_status != WEAPON_FIRE_READY
        {
            return CommandAvailability::NotReady;
        }
        return CommandAvailability::Available;
    }
    if (command.options & CommandOption::UsesMineClearingWeaponSet as u32) != 0
        && !residual.mine_clearing_weaponset
    {
        return CommandAvailability::Available;
    }
    CommandAvailability::Restricted
}

fn leftover_presentation_switch_weapon(
    residual: &PresentationAvailabilityResidual,
    command: &CommandButton,
) -> CommandAvailability {
    if !leftover_presentation_has_weapon_slot(residual, command.weapon_slot) {
        return CommandAvailability::Restricted;
    }
    if residual.active_weapon_slot == leftover_presentation_slot_index(command.weapon_slot) {
        CommandAvailability::Active
    } else {
        CommandAvailability::Available
    }
}

fn leftover_presentation_battle_plan_active(
    residual: &PresentationAvailabilityResidual,
    command: &CommandButton,
) -> bool {
    let opts = command.options;
    (residual.battle_plan_bombardment && (opts & CommandOption::OptionOne as u32) != 0)
        || (residual.battle_plan_hold_the_line && (opts & CommandOption::OptionTwo as u32) != 0)
        || (residual.battle_plan_search_and_destroy
            && (opts & CommandOption::OptionThree as u32) != 0)
}

impl ControlBar {
    // ControlBarCommand.cpp:1393–1427 queries the selected object by power
    // template. A shortcut can legitimately have a different source object.
    fn selected_power_module(
        &self,
        object_id: u32,
        command: &CommandButton,
    ) -> Option<&generals_presentation::SpecialPowerModulePresentationState> {
        if command.command_type != CommandType::DoSpecialPower || command.special_power.is_empty() {
            return None;
        }
        self.presentation_selected_objects
            .get(&object_id)?
            .special_power_module_states
            .iter()
            .find(|state| state.template_name.eq_ignore_ascii_case(&command.special_power))
    }

    fn power_module_availability(
        &self,
        command: &CommandButton,
        state: &generals_presentation::SpecialPowerModulePresentationState,
    ) -> CommandAvailability {
        if !state.ready {
            return CommandAvailability::NotReady;
        }
        let is_detonate_button = (command.options & CommandOption::ContextmodeCommand as u32) == 0;
        if (state.detonate_without_charges && is_detonate_button) || state.in_use {
            return CommandAvailability::Restricted;
        }
        if leftover_presentation_battle_plan_active(&self.presentation_availability, command) {
            return CommandAvailability::Active;
        }
        CommandAvailability::Available
    }
}

fn leftover_presentation_clock_availability(
    bar: &ControlBar,
    command: &CommandButton,
    entry: Option<&crate::presentation_translator_residual::TranslatorCatalogEntry>,
) -> CommandAvailability {
    let residual = &bar.presentation_availability;
    match command.command_type {
        CommandType::DoSpecialPower => {
            if command.special_power.is_empty() {
                return CommandAvailability::Restricted;
            }
            let exact = entry.and_then(|entry| {
                entry
                    .special_power_module_states
                    .iter()
                    .find(|state| state.template_name.eq_ignore_ascii_case(&command.special_power))
            });
            if let Some(state) = exact {
                return bar.power_module_availability(command, state);
            }
            let ready = entry
                .map(|e| e.special_power_ready)
                .unwrap_or(false)
                || bar.portrait_state.special_power_ready;
            if !ready {
                CommandAvailability::NotReady
            } else if residual.special_power_in_use {
                CommandAvailability::Restricted
            } else if leftover_presentation_battle_plan_active(residual, command) {
                CommandAvailability::Active
            } else {
                CommandAvailability::Available
            }
        }
        CommandType::ToggleOvercharge => {
            if residual.overcharge_active {
                CommandAvailability::Active
            } else {
                CommandAvailability::Available
            }
        }
        CommandType::FireWeapon => leftover_presentation_fire_weapon(residual, command),
        CommandType::SwitchWeapons => leftover_presentation_switch_weapon(residual, command),
        _ => CommandAvailability::Restricted,
    }
}

#[cfg(test)]
mod presentation_availability_tests {
    use super::*;

    fn button(command_type: CommandType) -> CommandButton {
        let mut button = CommandButton::default();
        button.command_type = command_type;
        button.command_name = "Command_Test".to_string();
        button
    }

    fn catalog_entry(
        states: Vec<generals_presentation::SpecialPowerModulePresentationState>,
    ) -> crate::presentation_translator_residual::TranslatorCatalogEntry {
        crate::presentation_translator_residual::TranslatorCatalogEntry {
            object_id: 1,
            template_name: "Object".into(),
            team_name: "USA".into(),
            selectable: true,
            kind_names: std::sync::Arc::new(Vec::new()),
            special_power_ready: true,
            special_power_module_states: states,
            position: [0.0; 3],
            orientation: 0.0,
            disabled: false,
            under_construction: false,
            construction_percent: 1.0,
            max_garrison: 0,
            occupant_count: 0,
            rappeller_count: 0,
            ocl_timer_seconds: 0,
            sold: false,
            script_unsellable: false,
            unselectable: false,
            destroyed: false,
            masked: false,
            effectively_stealthed: false,
            disguised: false,
            disguise_as_template: None,
            disguise_as_team: None,
            airborne_target: false,
            shroud_status: 0,
            slaver_object_id: None,
            health_current: 1.0,
            health_maximum: 1.0,
            veterancy_overlay: None,
            production_progress: None,
            production_template: None,
            production_paused: false,
            command_set_name: String::new(),
            hotkey_group: -1,
            caption: String::new(),
        }
    }

    #[test]
    fn selected_module_clock_uses_this_objects_frozen_timer_at_every_update() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        let context = SelectedContextFacts { controllable: true, ..Default::default() };
        bar.apply_presentation_selected_context(context);
        // The legacy object aggregate can remain at 0% across a restored match.
        bar.sync_upgrades_and_specials_from_presentation(&[], None, false, 60.0, 60.0);
        let mut command = button(CommandType::DoSpecialPower);
        command.special_power = "SpecialPowerSpySatellite".into();
        let module = |name: &str, progress| generals_presentation::SpecialPowerModulePresentationState {
            template_name: name.into(),
            ready: progress == 1.0,
            percent_ready: progress,
            in_use: false,
            detonate_without_charges: false,
        };
        let source = |object_id, progress| SelectedObjectCommandFacts {
            object_id,
            context,
            availability: Default::default(),
            special_power_ready: false,
            ignored_in_gui: false,
            special_power_module_states: vec![
                module("Unrelated", 0.0),
                module("specialpowerspysatellite", progress),
            ],
        };
        for (progress, clock) in [(0.0, Some(0)), (0.5, Some(50)), (1.0, None)] {
            bar.apply_presentation_selected_objects(vec![source(8, 0.25), source(7, progress)]);
            assert_eq!(
                bar.get_command_availability(&command, 7, 1).unwrap(),
                if clock.is_some() { CommandAvailability::NotReady } else { CommandAvailability::Available }
            );
            assert_eq!(bar.command_not_ready_clock(&command, 7), clock);
            assert_eq!(bar.command_not_ready_clock(&command, 8), Some(25));
        }
    }

    #[test]
    fn exact_power_module_overrides_object_aggregate_readiness() {
        crate::test_support::ensure_ambient_host();
        let bar = ControlBar::new();
        let mut command = button(CommandType::DoSpecialPower);
        command.special_power = "SpecialPowerExact".into();
        let cooling = catalog_entry(vec![
            generals_presentation::SpecialPowerModulePresentationState {
                template_name: "SpecialPowerExact".into(),
                ready: false,
                percent_ready: 0.5,
                in_use: false,
                detonate_without_charges: false,
            },
        ]);
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &command, Some(&cooling)),
            CommandAvailability::NotReady,
            "the exact module remains not-ready even though the aggregate is true"
        );

        let mut ready = cooling.clone();
        ready.special_power_ready = false;
        ready.special_power_module_states[0].ready = true;
        ready.special_power_module_states[0].percent_ready = 1.0;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &command, Some(&ready)),
            CommandAvailability::Available,
            "the exact ready module is not blocked by the aggregate"
        );
    }

    #[test]
    fn exact_power_in_use_only_restricts_matching_module_not_siblings() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        // Object-wide using_ability is true while one ability executes.
        bar.presentation_availability.special_power_in_use = true;

        let entry = catalog_entry(vec![
            generals_presentation::SpecialPowerModulePresentationState {
                template_name: "SpecialAbilityBlackLotusStealCashHack".into(),
                ready: true,
                percent_ready: 1.0,
                in_use: true,
                detonate_without_charges: false,
            },
            generals_presentation::SpecialPowerModulePresentationState {
                template_name: "SpecialAbilityBlackLotusCaptureBuilding".into(),
                ready: true,
                percent_ready: 1.0,
                in_use: false,
                detonate_without_charges: false,
            },
            generals_presentation::SpecialPowerModulePresentationState {
                template_name: "SpecialAbilityColonelBurtonRemoteCharges".into(),
                ready: true,
                percent_ready: 1.0,
                in_use: false,
                detonate_without_charges: true,
            },
        ]);

        let mut steal_btn = button(CommandType::DoSpecialPower);
        steal_btn.special_power = "SpecialAbilityBlackLotusStealCashHack".into();
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &steal_btn, Some(&entry)),
            CommandAvailability::Restricted,
            "the actively executing power must be restricted"
        );

        let mut capture_btn = button(CommandType::DoSpecialPower);
        capture_btn.special_power = "SpecialAbilityBlackLotusCaptureBuilding".into();
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &capture_btn, Some(&entry)),
            CommandAvailability::Available,
            "an unrelated ready power on the same object must NOT be restricted by object-wide using_ability"
        );

        let mut plant_remote = button(CommandType::DoSpecialPower);
        plant_remote.special_power = "SpecialAbilityColonelBurtonRemoteCharges".into();
        plant_remote.options = CommandOption::ContextmodeCommand as u32;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &plant_remote, Some(&entry)),
            CommandAvailability::Available,
            "planting remote charges remains available when zero charges are active"
        );

        let mut detonate_remote = button(CommandType::DoSpecialPower);
        detonate_remote.special_power = "SpecialAbilityColonelBurtonRemoteCharges".into();
        detonate_remote.options = 0;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &detonate_remote, Some(&entry)),
            CommandAvailability::Restricted,
            "detonate remote charges button restricts when zero charges are active"
        );
    }

    #[test]
    fn need_upgrade_must_be_stopped_evacuate_hack_and_single_use_restrict() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        let mut need = button(CommandType::DoSpecialPower);
        need.options = CommandOption::NeedUpgrade as u32;
        need.upgrade = "Upgrade_AmericaRangerCaptureBuilding".to_string();
        assert!(leftover_presentation_common_restricted(&bar, &need, None));
        bar.presentation_availability
            .completed_upgrades
            .push("Upgrade_AmericaRangerCaptureBuilding".into());
        assert!(!leftover_presentation_common_restricted(&bar, &need, None));

        let mut stop = button(CommandType::DoSpecialPower);
        stop.options = CommandOption::MustBeStopped as u32;
        bar.presentation_availability.moving = true;
        assert!(leftover_presentation_common_restricted(&bar, &stop, None));

        let evac = button(CommandType::Evacuate);
        bar.presentation_availability.occupant_count = 0;
        assert!(leftover_presentation_common_restricted(&bar, &evac, None));
        bar.presentation_availability.occupant_count = 2;
        assert!(!leftover_presentation_common_restricted(&bar, &evac, None));

        // C++ ControlBarCommand.cpp:972-987,1337-1342: COMBATDROP checks
        // KINDOF_CAN_RAPPEL count, not total occupant_count.
        let drop = button(CommandType::CombatDropAtLocation);
        bar.presentation_availability.rappeller_count = 0;
        assert!(
            leftover_presentation_queue_or_drop_restricted(&bar, &drop, None),
            "transport with non-rappelling occupants only must restrict COMBATDROP"
        );
        let mut entry = catalog_entry(Vec::new());
        entry.occupant_count = 2;
        entry.rappeller_count = 0;
        assert!(
            leftover_presentation_queue_or_drop_restricted(&bar, &drop, Some(&entry)),
            "catalog entry with occupants but 0 rappellers must restrict COMBATDROP"
        );
        entry.rappeller_count = 1;
        assert!(
            !leftover_presentation_queue_or_drop_restricted(&bar, &drop, Some(&entry)),
            "catalog entry with >=1 rappeller must allow COMBATDROP"
        );

        let hack = button(CommandType::InternetHack);
        bar.presentation_availability.hacking_packing_or_unpacking = true;
        assert!(leftover_presentation_common_restricted(&bar, &hack, None));

        bar.presentation_availability.single_use_used = true;
        assert!(leftover_presentation_common_restricted(
            &bar,
            &button(CommandType::DoSpecialPower),
            None
        ));
    }

    #[test]
    fn sell_unsellable_hidden_and_subdued_restricts_sell_evac_exit() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.presentation_availability.script_unsellable = true;
        assert_eq!(
            leftover_presentation_sell_or_subdued(&bar, &button(CommandType::Sell)),
            Some(CommandAvailability::Hidden)
        );
        bar.presentation_availability.script_unsellable = false;
        bar.presentation_availability.disabled_subdued = true;
        for command_type in [
            CommandType::Sell,
            CommandType::Evacuate,
            CommandType::Exit,
        ] {
            assert_eq!(
                leftover_presentation_sell_or_subdued(&bar, &button(command_type)),
                Some(CommandAvailability::Restricted)
            );
        }
        assert_eq!(
            leftover_presentation_sell_or_subdued(&bar, &button(CommandType::DoSpecialPower)),
            None
        );
    }

    #[test]
    fn strategy_center_stop_option_one_and_railed_transport_restrict() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        let mut stop = button(CommandType::DoStop);
        stop.options = CommandOption::OptionOne as u32;
        assert_eq!(
            leftover_presentation_stop_or_rail(&bar, &stop),
            Some(CommandAvailability::Available)
        );
        bar.presentation_availability.battle_plan_hold_the_line = true;
        assert_eq!(
            leftover_presentation_stop_or_rail(&bar, &stop),
            Some(CommandAvailability::Restricted)
        );
        bar.presentation_availability.battle_plan_bombardment = true;
        assert_eq!(
            leftover_presentation_stop_or_rail(&bar, &stop),
            Some(CommandAvailability::Available)
        );

        let rail = button(CommandType::ExecuteRailedTransport);
        bar.presentation_availability.dock_open = false;
        assert_eq!(
            leftover_presentation_stop_or_rail(&bar, &rail),
            Some(CommandAvailability::Restricted)
        );
        bar.presentation_availability.dock_open = true;
        assert_eq!(
            leftover_presentation_stop_or_rail(&bar, &rail),
            Some(CommandAvailability::Available)
        );
    }

    #[test]
    fn fire_weapon_and_switch_weapons_use_clip_and_slot() {
        crate::test_support::ensure_ambient_host();
        let residual = PresentationAvailabilityResidual {
            weapon_reload_time: 0.0,
            has_primary_weapon: true,
            ..PresentationAvailabilityResidual::default()
        };
        let fire = button(CommandType::FireWeapon);
        assert_eq!(
            leftover_presentation_fire_weapon(&residual, &fire),
            CommandAvailability::Available
        );

        let reloading = PresentationAvailabilityResidual {
            weapon_reload_time: 4.0,
            weapon_fire_status: WEAPON_FIRE_RELOADING_CLIP,
            has_primary_weapon: true,
            ..PresentationAvailabilityResidual::default()
        };
        assert_eq!(
            leftover_presentation_fire_weapon(&reloading, &fire),
            CommandAvailability::NotReady
        );

        let missing = PresentationAvailabilityResidual::default();
        assert_eq!(
            leftover_presentation_fire_weapon(&missing, &fire),
            CommandAvailability::Restricted
        );
        let mut mine = fire.clone();
        mine.options = CommandOption::UsesMineClearingWeaponSet as u32;
        assert_eq!(
            leftover_presentation_fire_weapon(&missing, &mine),
            CommandAvailability::Available
        );

        let mut switch = button(CommandType::SwitchWeapons);
        switch.weapon_slot = WeaponSlotType::Secondary;
        let empty = PresentationAvailabilityResidual::default();
        assert_eq!(
            leftover_presentation_switch_weapon(&empty, &switch),
            CommandAvailability::Restricted
        );
        let active = PresentationAvailabilityResidual {
            has_secondary_weapon: true,
            active_weapon_slot: 1,
            ..PresentationAvailabilityResidual::default()
        };
        assert_eq!(
            leftover_presentation_switch_weapon(&active, &switch),
            CommandAvailability::Active
        );
        let other = PresentationAvailabilityResidual {
            has_secondary_weapon: true,
            active_weapon_slot: 0,
            ..PresentationAvailabilityResidual::default()
        };
        assert_eq!(
            leftover_presentation_switch_weapon(&other, &switch),
            CommandAvailability::Available
        );
    }

    #[test]
    fn presentation_typed_availability_uses_leftover_fire_and_switch() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_availability(PresentationAvailabilityResidual {
            weapon_reload_time: 0.0,
            has_primary_weapon: true,
            has_secondary_weapon: true,
            active_weapon_slot: 0,
            ..PresentationAvailabilityResidual::default()
        });
        let fire = button(CommandType::FireWeapon);
        assert_eq!(
            bar.presentation_typed_availability(&fire, None),
            CommandAvailability::Available
        );
        let mut switch = button(CommandType::SwitchWeapons);
        switch.weapon_slot = WeaponSlotType::Secondary;
        assert_eq!(
            bar.presentation_typed_availability(&switch, None),
            CommandAvailability::Available
        );
        bar.presentation_availability.active_weapon_slot = 1;
        assert_eq!(
            bar.presentation_typed_availability(&switch, None),
            CommandAvailability::Active
        );
        bar.apply_presentation_availability(PresentationAvailabilityResidual::default());
        assert_eq!(
            bar.presentation_typed_availability(&switch, None),
            CommandAvailability::Restricted
        );
    }

    #[test]
    fn special_power_in_use_battle_plan_and_overcharge_states() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.portrait_state.special_power_ready = true;
        let mut special = button(CommandType::DoSpecialPower);
        special.special_power = "SpecialPowerChangeBattlePlans".to_string();
        special.options = CommandOption::OptionOne as u32;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &special, None),
            CommandAvailability::Available
        );
        bar.presentation_availability.special_power_in_use = true;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &special, None),
            CommandAvailability::Restricted
        );
        bar.presentation_availability.special_power_in_use = false;
        bar.presentation_availability.battle_plan_bombardment = true;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &special, None),
            CommandAvailability::Active
        );

        let over = button(CommandType::ToggleOvercharge);
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &over, None),
            CommandAvailability::Available
        );
        bar.presentation_availability.overcharge_active = true;
        assert_eq!(
            leftover_presentation_clock_availability(&bar, &over, None),
            CommandAvailability::Active
        );
    }
}
