//! Capture shortcut inputs from the receiving player, content and live objects.
use super::*;
use game_client::gui::control_bar::{
    CommandAvailability, CommandOption, ReceivingShortcutEntry, ReceivingShortcutSnapshot,
};
use game_engine::common::rts::SCIENCE_INVALID;
use game_engine::common::message_stream::CommandType;

pub(super) fn freeze(logic: &GameLogic, player_id: u32) -> ReceivingShortcutSnapshot {
    let Some(player) = logic.get_player(player_id) else {
        return ReceivingShortcutSnapshot::default();
    };
    let Some(template) = logic
        .definitions.player_setup.player_template_definitions
        .as_ref()
        .and_then(|store| logic.player_template_identity(player_id)?.resolve_in(store))
    else {
        return ReceivingShortcutSnapshot::default();
    };
    let mut snapshot = ReceivingShortcutSnapshot {
        layout: template.get_special_power_shortcut_win_name().to_owned(),
        button_count: template.get_special_power_shortcut_button_count().max(0) as usize,
        player_active: player.is_alive && !player.is_observer,
        ..Default::default()
    };
    let Some(content) = logic.definitions.object_content.receiving_module_content.as_ref() else {
        return snapshot;
    };
    let actions = content.action_definitions();
    let objects: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|object| object.owner_player_id == Some(player_id))
        .filter(|object| {
            !object.status.under_construction
                && !object.status.sold
                && !object.status.effectively_dead
        })
        .collect();
    snapshot.has_any_power = objects.iter().any(|object| {
        object
            .thing()
            .template
            .powers.special_power_modules
            .iter()
            .any(|module| module.shortcut_power && !module.scripted_special_power_only)
    });
    let set_name = template.get_special_power_shortcut_command_set();
    let Some(set) = actions.sets.find_command_set_resolved(set_name) else {
        return snapshot;
    };
    let science_facts = content.science_facts_ref();
    let has_science = |science| {
        science_facts
            .name(science)
            .is_some_and(|name| player.has_unlocked_science(name))
    };
    for slot in 0..snapshot.button_count.min(set.buttons.len()) {
        let name = logic
            .find_control_bar_override(&set.name, slot as i32)
            .unwrap_or_else(|| set.get_button_at_position(slot).map(String::as_str));
        let Some(button) = name.and_then(|name| actions.buttons.find_command_button_resolved(name))
        else {
            continue;
        };
        if button.options_bits & CommandOption::NeedUpgrade as u32 != 0
            && !button.upgrade.is_empty()
            && logic
                .definitions.map_definitions.upgrade_definitions
                .find_upgrade(&button.upgrade)
                .is_some()
            && !player
                .completed_upgrades
                .iter()
                .any(|upgrade| upgrade.eq_ignore_ascii_case(&button.upgrade))
        {
            continue;
        }
        let command_type =
            game_engine::common::ini::ini_command_button::map_gui_command_to_command_type(&button.command);
        let mut entry = ReceivingShortcutEntry {
            command_name: button.name.clone(),
            availability: CommandAvailability::Available,
            ready_count: 1,
            ranked_purchase_command: None,
            selects_objects: command_type == CommandType::MetaSelectMatchingUnits,
            source_object_id: None,
            inverse_clock_percent: None,
        };
        let needs_science = button.options_bits & CommandOption::NeedSpecialPowerScience as u32 != 0;
        if needs_science || button.special_power_template.is_some() {
            let Some(power) = button
                .special_power_template
                .as_deref()
                .and_then(|name| actions.powers.find_template(name))
            else {
                continue;
            };
            if needs_science && power.required_science != SCIENCE_INVALID
                && !has_science(power.required_science)
            {
                continue;
            }
            let Some(source) = logic.shortcut_power_source(player_id, power.power_type) else {
                // Only science-gated shortcuts are omitted during population
                // (ControlBar.cpp:3314). Other powers stay visible but unavailable.
                if !needs_science {
                    entry.availability = CommandAvailability::Restricted;
                    snapshot.entries.push(entry);
                }
                continue;
            };
            entry.source_object_id = Some(source.id.0);
            entry.ready_count = source.ready_count;
            entry.availability = if source.disabled || source.remaining.is_none() {
                CommandAvailability::Restricted
            } else if source.paused || source.remaining.is_some_and(|seconds| seconds > 0.0) {
                // ControlBarCommand.cpp:1403–1408 uses the source module’s
                // percent ready, even when another object is selected.
                entry.inverse_clock_percent = logic
                    .exact_special_power_module_readiness(source.id, source.module)
                    .map(|(_, progress)| (progress * 100.0).clamp(0.0, 100.0) as u8);
                CommandAvailability::NotReady
            } else {
                CommandAvailability::Available
            };
            if needs_science && power.required_science != SCIENCE_INVALID {
                if let Some(science) = button
                    .parsed_science_required
                    .iter()
                    .copied()
                    .take_while(|science| has_science(*science))
                    .last()
                {
                    let rank_names = [
                        template.get_purchase_science_command_set_rank1(),
                        template.get_purchase_science_command_set_rank3(),
                        template.get_purchase_science_command_set_rank8(),
                    ];
                    if rank_names.iter().any(|name| name.is_empty()) {
                        continue;
                    }
                    let sets: Option<Vec<_>> = rank_names
                        .iter()
                        .map(|name| actions.sets.find_command_set_resolved(name))
                        .collect();
                    let Some(sets) = sets else { continue };
                    for (rank_set, limit) in sets.into_iter().zip([
                        game_client::gui::control_bar::control_bar::MAX_PURCHASE_SCIENCE_RANK_1,
                        game_client::gui::control_bar::control_bar::MAX_PURCHASE_SCIENCE_RANK_3,
                        game_client::gui::control_bar::control_bar::MAX_PURCHASE_SCIENCE_RANK_8,
                    ]) {
                        for rank_slot in 0..limit {
                            let name = logic
                                .find_control_bar_override(&rank_set.name, rank_slot as i32)
                                .unwrap_or_else(|| {
                                    rank_set
                                        .get_button_at_position(rank_slot)
                                        .map(String::as_str)
                                });
                            let Some(purchase) = name.and_then(|name| {
                                actions.buttons.find_command_button_resolved(name)
                            }) else {
                                continue;
                            };
                            if game_engine::common::ini::ini_command_button::map_gui_command_to_command_type(
                                &purchase.command,
                            ) == CommandType::PurchaseScience
                                && purchase.parsed_science_required.first().copied()
                                    == Some(science)
                            {
                                entry.ranked_purchase_command = Some(purchase.name.clone());
                                break;
                            }
                        }
                        if entry.ranked_purchase_command.is_some() {
                            break;
                        }
                    }
                }
            }
        } else if entry.selects_objects {
            let Some(wanted) = logic.get_templates().get(&button.object) else {
                continue;
            };
            if !objects
                .iter()
                .any(|object| object.get_template().is_equivalent_to(wanted))
            {
                continue;
            }
        }
        snapshot.entries.push(entry);
    }
    snapshot
}

#[test]
fn shortcut_clock_follows_the_most_ready_source_without_selection() {
    use crate::game_logic::{
        Player, PlayerTemplateIdentity, SpecialPowerModuleKind, SpecialPowerModuleMetadata,
        ThingTemplate,
    };
    use game_engine::common::{
        ini::INILoadType,
        name_key_generator::NameKeyNamespace,
        rts::player_template::PlayerTemplateStore,
        thing::{module_factory::ModuleFactory, receiving_module_content::ReceivingModuleContent},
    };

    let mut logic = GameLogic::new();
    let mut templates = PlayerTemplateStore::new_owned();
    templates.apply_source(
        "PlayerTemplate FactionAmerica\n Side = America\n SpecialPowerShortcutCommandSet = Shortcuts\n SpecialPowerShortcutButtonCount = 1\n SpecialPowerShortcutWinName = Shortcuts.wnd\nEnd\n",
        INILoadType::Overwrite,
    ).unwrap();
    logic.admit_player_template_definitions(templates).unwrap();
    logic.add_player(Player::new(1, Team::USA, "Player", true));
    assert!(logic.bind_player_template_identity(1, PlayerTemplateIdentity {
        template_name: "FactionAmerica".into(),
        template_index: Some(0),
    }));
    let mut building = ThingTemplate::new("ShortcutSource");
    building.add_kind_of(KindOf::Structure).set_health(100.0);
    building.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 7,
        module_tag: Some("ModuleTag_Scan".into()),
        module_kind: SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialPowerSpySatellite".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::SpySatellite),
        reload_time_frames: 300,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: true,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    });
    logic.definitions.templates.insert(building.name.clone(), building);
    let slow = logic.create_object_for_player("ShortcutSource", 1, Vec3::ZERO).unwrap();
    let fast = logic.create_object_for_player("ShortcutSource", 1, Vec3::X).unwrap();
    let mut content = ReceivingModuleContent::new(ModuleFactory::new_receiving(NameKeyNamespace::new()));
    content.admit_action_overrides(&[
        "SpecialPower SpecialPowerSpySatellite\n Enum = SPECIAL_SPY_SATELLITE\n ShortcutPower = Yes\nEnd\n\
         CommandButton Scan\n Command = SPECIAL_POWER_FROM_SHORTCUT\n SpecialPower = SpecialPowerSpySatellite\n Options = NEED_SPECIAL_POWER_SCIENCE\nEnd\n\
         CommandSet Shortcuts\n 1 = Scan\nEnd\n".into(),
    ]).unwrap();
    logic.definitions.object_content.receiving_module_content = Some(content);
    let timer = |world: &mut GameLogic, id, remaining| {
        world.host_object_mut(id).unwrap().abilities.special_powers.authored_special_power_timers.insert(7, (remaining, 0));
    };
    timer(&mut logic, slow, 8.0);
    timer(&mut logic, fast, 5.0);
    let cooling = freeze(&logic, 1);
    let entry = &cooling.entries[0];
    assert_eq!(entry.source_object_id, Some(fast.0));
    assert_eq!(entry.availability, CommandAvailability::NotReady);
    assert_eq!(entry.inverse_clock_percent, Some(50));
    timer(&mut logic, slow, 0.0);
    let ready = freeze(&logic, 1);
    assert_eq!(ready.entries[0].source_object_id, Some(slow.0));
    assert_eq!(ready.entries[0].availability, CommandAvailability::Available);
    assert_eq!(ready.entries[0].inverse_clock_percent, None);
    assert_eq!(entry.inverse_clock_percent, Some(50));
}
