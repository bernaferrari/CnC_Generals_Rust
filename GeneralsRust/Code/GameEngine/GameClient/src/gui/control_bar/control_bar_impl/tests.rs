use std::sync::RwLock;
// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

#[cfg(test)]
mod tests {
    use super::*;

    include!("presentation_input_owner_tests.rs");

    #[test]
    fn first_multi_selection_enables_shared_order_when_one_unit_can_act() {
        crate::test_support::ensure_ambient_host();
        let mut control_bar = ControlBar::new();
        let mut attack_move = CommandButton::default();
        attack_move.command_name = "Command_AttackMove".to_string();
        attack_move.command_type = CommandType::DoAttackMoveTo;
        assert!(control_bar.button_states.is_empty());

        // First selected unit is restricted; second can execute this shared
        // button. C++ updateContextMultiSelect enables it after both visits.
        let first_can = control_bar
            .record_multi_select_button_availability(&attack_move, CommandAvailability::Restricted);
        let second_can = control_bar
            .record_multi_select_button_availability(&attack_move, CommandAvailability::Available);
        assert!(!first_can && second_can);
        control_bar.finish_multi_select_button_state(&attack_move, u32::from(second_can));
        let state = control_bar.button_states.get("Command_AttackMove").unwrap();
        assert!(state.visible && state.enabled);
        assert_eq!(state.availability, CommandAvailability::Available);

        // The last object's Restricted result must not cancel an earlier
        // capable group member in the C++ final any-object pass.
        assert!(
            control_bar.record_multi_select_button_availability(
                &attack_move,
                CommandAvailability::Available,
            )
        );
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        control_bar.finish_multi_select_button_state(&attack_move, 1);
        let state = control_bar.button_states.get("Command_AttackMove").unwrap();
        assert!(state.enabled);
        assert_eq!(state.availability, CommandAvailability::Available);

        // A later group with no capable unit disables the same button again.
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        control_bar.finish_multi_select_button_state(&attack_move, 0);
        assert!(!control_bar.button_states["Command_AttackMove"].enabled);
    }

    #[test]
    fn two_bars_resolve_logic_buttons_only_from_their_own_world_bridge() {
        // C++ each engine's TheControlBar resolves its own CommandButtons; a
        // bar reads the bridge of the world it was bound to, never a peer's.
        crate::test_support::ensure_ambient_host();
        const NAME: &str = "Command_TwoWorldBridgeButton";
        let a = game_engine::common::common_services::CommonServices::new();
        let b = game_engine::common::common_services::CommonServices::new();
        a.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "STOP".into();
        b.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "GUARD".into();
        let bridge_a = std::sync::Arc::new(
            gamelogic::control_bar::ControlBarBridge::build_from_common(&a).expect("bridge a"),
        );
        let bridge_b = std::sync::Arc::new(
            gamelogic::control_bar::ControlBarBridge::build_from_common(&b).expect("bridge b"),
        );
        // Bind only the bridges so the lookup cannot be satisfied by INI defs.
        let mut bar_a = ControlBar::new();
        let mut bar_b = ControlBar::new();
        bar_a.bind_logic_owner(None, Some(bridge_a));
        bar_b.bind_logic_owner(None, Some(bridge_b));
        let unbound = ControlBar::new();

        let from_a = bar_a.leftover_command_button_by_name(NAME).expect("a's button");
        let from_b = bar_b.leftover_command_button_by_name(NAME).expect("b's button");
        assert_ne!(from_a.command_type, from_b.command_type);
        assert!(unbound.control_bar_bridge().is_none());
        assert!(
            unbound.leftover_command_button_by_name(NAME).is_none(),
            "an unbound bar must not read a published peer bridge"
        );
    }

    #[test]
    fn modern_common_production_preserves_other_multi_select_restrictions() {
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        crate::test_support::ensure_ambient_host();
        let mut actions = ReceivingActionDefinitions::default();
        for (name, command) in [("Train", "UNIT_BUILD"), ("Upgrade", "OBJECT_UPGRADE")] {
            actions.buttons.new_command_button(name.into()).command = command.into();
        }
        let set = actions.sets.new_command_set("Factory".into());
        set.set_button_at_position(0, "Train".into()).unwrap();
        set.set_button_at_position(1, "Upgrade".into()).unwrap();
        actions.sets.new_command_set("Other".into());
        let mut bar = ControlBar::new();
        bar.receiving_upgrade_actions = Some(Arc::new(actions));
        let same = ["Factory".to_owned(), "Factory".to_owned()];
        for enabled in [false, true, false] {
            bar.set_shared_unit_production(enabled);
            bar.sync_multi_select_command_sets_from_presentation(&same);
            let slots = &bar.get_context().available_commands;
            assert_eq!(slots[0].command_name, if enabled { "Train" } else { "" });
            assert!(slots[1].command_name.is_empty());
            let mixed = ["Factory".to_owned(), "Other".to_owned()];
            bar.sync_multi_select_command_sets_from_presentation(&mixed);
            assert!(
                bar.get_context().available_commands[0]
                    .command_name
                    .is_empty()
            );
        }
    }

    #[test]
    fn exit_slots_follow_the_passengers_of_the_presented_container() {
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        use generals_presentation::hud::StructureInventoryOccupant;

        crate::test_support::ensure_ambient_host();
        let mut actions = ReceivingActionDefinitions::default();
        let set = actions.sets.new_command_set("TestExitSet".into());
        for (slot, name) in ["Command_TransportExit", "Command_StructureExit"]
            .into_iter()
            .enumerate()
        {
            actions.buttons.new_command_button(name.into()).command = "EXIT_CONTAINER".into();
            set.set_button_at_position(slot, name.into()).unwrap();
        }
        let mut bar = ControlBar::new();
        bar.receiving_upgrade_actions = Some(Arc::new(actions));
        bar.presentation_primary_command_set = "TestExitSet".into();
        bar.presentation_max_garrison = 2;
        let mut context = ControlBarContext {
            current_state: ControlBarState::Command,
            selected_objects: vec![11],
            ..Default::default()
        };
        let passengers = |bar: &ControlBar, context: &mut ControlBarContext| {
            bar.add_object_commands(context).unwrap();
            context
                .available_commands
                .iter()
                .take(2)
                .map(|button| button.exit_object_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(passengers(&bar, &mut context), [None, None]);

        bar.presentation_occupants.push(StructureInventoryOccupant {
            object_id: 37,
            button_image: "TestPassenger".into(),
            overlay_image: Some("TestChevron".into()),
        });
        assert_eq!(passengers(&bar, &mut context), [Some(37), None]);
        assert_eq!(context.contain_data[0], Some(37));
        let button = &context.available_commands[0];
        assert_eq!(button.button_image, "TestPassenger");
        assert_eq!(button.overlay_image.as_deref(), Some("TestChevron"));

        bar.presentation_occupants.clear();
        assert_eq!(passengers(&bar, &mut context), [None, None]);
    }

    #[test]
    fn satellite_shortcut_survives_repaints_selection_and_recharge() {
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        crate::test_support::ensure_ambient_host();
        let mut actions = ReceivingActionDefinitions::default();
        let command = actions.buttons.new_command_button("Scan".into());
        command.command = "SPECIAL_POWER_FROM_SHORTCUT".into();
        command.special_power_template = Some("SpecialPowerSpySatellite".into());
        let mut bar = ControlBar::new();
        bar.receiving_upgrade_actions = Some(Arc::new(actions));
        let mut snapshot = ReceivingShortcutSnapshot {
            player_active: true,
            has_any_power: true,
            button_count: 1,
            entries: vec![ReceivingShortcutEntry {
                command_name: "Scan".into(),
                availability: CommandAvailability::Available,
                ready_count: 1,
                ranked_purchase_command: None,
                selects_objects: false,
                source_object_id: Some(12),
                inverse_clock_percent: None,
            }],
            ..Default::default()
        };
        let mut state = ButtonState::default();
        state.visible = true;
        state.enabled = true;
        state.availability = CommandAvailability::Available;
        bar.button_states.insert("CenterScan".into(), state);
        bar.context.available_commands = vec![CommandButton {
            command_name: "CenterScan".into(),
            special_power: "SpecialPowerSpySatellite".into(),
            button_hidden: false,
            ..Default::default()
        }];
        for (selected, clock) in [(false, None), (true, None), (true, Some(4)), (false, Some(51)), (false, None)] {
            bar.context.selected_objects = if selected { vec![12] } else { vec![] };
            snapshot.entries[0].inverse_clock_percent = clock;
            snapshot.entries[0].availability = if clock.is_some() {
                CommandAvailability::NotReady
            } else {
                CommandAvailability::Available
            };
            bar.apply_receiving_shortcuts(snapshot.clone());
            bar.ui_dirty = false;
            for _ in 0..3 {
                bar.apply_receiving_shortcuts(snapshot.clone());
                assert!(!bar.ui_dirty);
                let buttons = bar.native_commands().collect::<Vec<_>>();
                assert_eq!(buttons.len(), 1 + usize::from(selected));
                let tray = buttons.last().unwrap();
                assert_eq!(tray.slot, NativeCommandSlot::Shortcut(0));
                assert_eq!(tray.button.special_power, "SpecialPowerSpySatellite");
                assert_eq!(tray.ready_percent, clock);
                assert_eq!(tray.enabled, clock.is_none());
            }
        }
        snapshot.entries.clear();
        bar.apply_receiving_shortcuts(snapshot);
        assert!(bar.native_commands().next().is_none());
    }

    /// Two-world wiring regression for the exact command-availability port:
    /// the client button evaluation itself must use the bar's bound owner world,
    /// not the process-active foreign object registry.
    #[test]
    fn control_bar_command_availability_reads_the_bound_world_object() {
        use gamelogic::common::DefaultThingTemplate;
        use generals_sim::object::ObjectStatusMaskType;
        use gamelogic::player::Player;
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_D021;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let admit = |world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
                     script_disabled: bool| {
            let player = Player::new_for_world(1, world);
            let mut list = world.players().write().unwrap();
            list.add_player(std::sync::Arc::new(std::sync::RwLock::new(player)));
            list.set_local_player_index(1);
            drop(list);

            let mut template = DefaultThingTemplate::new("ControlBarAvailabilityObject".into());
            template.add_kind_of(generals_sim::kind_of::classic::KindOf::AlwaysVisible);
            let object = std::sync::Arc::new(std::sync::RwLock::new(
                gamelogic::object::Object::new_raw(
                    std::sync::Arc::new(template),
                    OBJECT_ID,
                    ObjectStatusMaskType::none(),
                    None,
                ),
            ));
            let team = std::sync::Arc::new(std::sync::RwLock::new(gamelogic::team::Team::new(
                format!("ControlBarAvailabilityTeam{OBJECT_ID}").into(),
                OBJECT_ID + 1,
            )));
            team.write().unwrap().set_controlling_player_id(Some(1));
            object.write().unwrap().set_team(Some(team)).unwrap();
            if script_disabled {
                object.write().unwrap().set_script_status(
                    generals_game_domain::primitives::ObjectScriptStatusBit::ScriptDisabled,
                    true,
                );
            }
            gamelogic::system::engine_stores::with_world_services(world, || {
                gamelogic::helpers::TheGameLogic::register_object(std::sync::Arc::clone(&object))
                    .unwrap();
            });
        };
        admit(&owner, false);
        admit(&foreign, true);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        bar.context.selected_objects.push(OBJECT_ID);
        bar.context.player_id = 1;
        let mut button = CommandButton::default();
        button.command_type = CommandType::DoStop;
        button.gui_command = "STOP".to_string();
        let availability = gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.get_command_availability(&button, OBJECT_ID, 1).unwrap()
        });
        assert_eq!(
            availability,
            CommandAvailability::Available,
            "the foreign object is script-disabled, but the bound owner object is not"
        );
    }

    #[derive(Debug)]
    struct ExactInventoryContain {
        objects: Vec<u32>,
    }

    impl gamelogic::modules::ContainModuleInterface for ExactInventoryContain {
        fn can_contain(&self, _object_id: u32) -> bool {
            true
        }
        fn contain_object(&mut self, object_id: u32) -> Result<(), String> {
            self.objects.push(object_id);
            Ok(())
        }
        fn release_object(&mut self, object_id: u32) -> Result<(), String> {
            self.objects.retain(|id| *id != object_id);
            Ok(())
        }
        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [u32]> {
            std::borrow::Cow::Borrowed(&self.objects)
        }
        fn get_contained_count(&self) -> usize {
            self.objects.len()
        }
        fn get_max_capacity(&self) -> usize {
            1
        }
    }

    fn exact_control_bar_test_object(
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        id: u32,
        template_name: &str,
        contained: Option<Vec<u32>>,
    ) {
        use gamelogic::common::DefaultThingTemplate;
        use generals_sim::object::ObjectStatusMaskType;
        let object = std::sync::Arc::new(std::sync::RwLock::new(
            gamelogic::object::Object::new_raw(
                std::sync::Arc::new(DefaultThingTemplate::new(template_name.into())),
                id,
                ObjectStatusMaskType::none(),
                None,
            ),
        ));
        if let Some(objects) = contained {
            let contain: std::sync::Arc<std::sync::Mutex<dyn gamelogic::modules::ContainModuleInterface>> =
                std::sync::Arc::new(std::sync::Mutex::new(ExactInventoryContain { objects }));
            object.write().unwrap().set_contain(Some(contain));
        }
        gamelogic::system::engine_stores::with_world_services(world, || {
            gamelogic::helpers::TheGameLogic::register_object(std::sync::Arc::clone(&object))
                .unwrap();
        });
    }

    /// Two-world wiring regression for selected-object portrait facts: the
    /// bound owner object's template wins even when a same-ID foreign object is
    /// process-active.
    #[test]
    fn control_bar_portrait_reads_the_bound_world_object() {
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_E021;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&owner, OBJECT_ID, "OwnerPortraitTemplate", None);
        exact_control_bar_test_object(&foreign, OBJECT_ID, "ForeignPortraitTemplate", None);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_portrait_for_object(OBJECT_ID);
        });
        assert_eq!(
            bar.get_portrait_state().portrait_image,
            "OwnerPortraitTemplate"
        );
    }

    /// Two-world wiring regression for structure inventory: the owner world's
    /// contained occupant enables the exit slot while the same-ID foreign
    /// container is empty.
    #[test]
    fn control_bar_inventory_reads_the_bound_world_contain_scan() {
        crate::test_support::ensure_ambient_host();
        const CONTAINER: u32 = 0x00A7_E022;
        const OCCUPANT: u32 = 0x00A7_E023;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&owner, OCCUPANT, "OwnerInventoryOccupant", None);
        exact_control_bar_test_object(&owner, CONTAINER, "OwnerInventoryContainer", Some(vec![OCCUPANT]));
        exact_control_bar_test_object(&foreign, OCCUPANT, "ForeignInventoryOccupant", None);
        exact_control_bar_test_object(&foreign, CONTAINER, "ForeignInventoryContainer", Some(Vec::new()));

        let bar = {
            let mut bar = ControlBar::new();
            bar.bind_logic_world(Some(&owner));
            bar
        };
        let mut context = ControlBarContext {
            selected_objects: vec![CONTAINER],
            ..ControlBarContext::default()
        };
        context.available_commands.push(CommandButton {
            command_name: "Command_StructureExit".to_string(),
            command_type: CommandType::Exit,
            ..CommandButton::default()
        });
        let (exact_bound, exact_scan, exact_occupants) =
            bar.exact_control_bar_inventory_facts(CONTAINER);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            super::super::control_bar_structure_inventory::do_transport_inventory_ui(
                &mut context,
                0,
                0,
                &[],
                None,
                exact_scan.as_ref(),
                exact_occupants.as_deref(),
                exact_bound,
            )
            .unwrap();
        });
        let button = &context.available_commands[0];
        assert_eq!(button.exit_object_id, Some(OCCUPANT));
        assert!(button.button_enabled);
    }

    /// Empty-owner structure inventory fail-closed wiring: a foreign occupied
    /// container with the same ObjectID must not enable the owner's exit slot.
    #[test]
    fn control_bar_inventory_empty_owner_never_uses_foreign_contain_scan() {
        crate::test_support::ensure_ambient_host();
        const CONTAINER: u32 = 0x00A7_E025;
        const OCCUPANT: u32 = 0x00A7_E026;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&foreign, OCCUPANT, "ForeignInventoryOccupant", None);
        exact_control_bar_test_object(&foreign, CONTAINER, "ForeignInventoryContainer", Some(vec![OCCUPANT]));

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        let mut context = ControlBarContext {
            selected_objects: vec![CONTAINER],
            ..ControlBarContext::default()
        };
        context.available_commands.push(CommandButton {
            command_name: "Command_StructureExit".to_string(),
            command_type: CommandType::Exit,
            ..CommandButton::default()
        });
        let (exact_bound, exact_scan, exact_occupants) =
            bar.exact_control_bar_inventory_facts(CONTAINER);
        assert!(exact_bound);
        assert!(exact_scan.is_none());
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            super::super::control_bar_structure_inventory::do_transport_inventory_ui(
                &mut context,
                1,
                0,
                &[],
                None,
                exact_scan.as_ref(),
                exact_occupants.as_deref(),
                exact_bound,
            )
            .unwrap();
        });
        let button = &context.available_commands[0];
        assert_eq!(button.exit_object_id, None);
        assert!(!button.button_enabled);
    }

    /// A bound owner with no object must not probe the foreign process-active
    /// registry as a substitute portrait/inventory object.
    #[test]
    fn control_bar_selected_object_empty_owner_never_uses_foreign_active_world() {
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_E024;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&foreign, OBJECT_ID, "ForeignPortraitTemplate", None);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        bar.portrait_state.is_visible = true;
        bar.portrait_state.portrait_image = "StalePresentation".to_string();
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_portrait_for_object(OBJECT_ID);
        });
        assert_ne!(
            bar.get_portrait_state().portrait_image,
            "ForeignPortraitTemplate",
            "empty owner must not substitute the foreign same-ID object"
        );
    }

    fn observer_test_player(
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        name: &str,
    ) {
        let mut player = gamelogic::player::Player::new_for_world(1, world);
        player.set_display_name(name);
        player.set_player_type(generals_game_domain::primitives::PlayerType::Human, false);
        world
            .players()
            .write()
            .unwrap()
            .add_player(std::sync::Arc::new(std::sync::RwLock::new(player)));
    }

}
