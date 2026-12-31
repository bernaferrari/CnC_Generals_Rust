use super::*;

#[test]
fn modern_production_quantity_stays_with_each_input_across_modifier_changes() {
    use game_client::gui::control_bar::{CommandSourceType, HostControlBarInputProvenance};
    let published = HostControlBarPublishedRequest {
        request: HostControlBarRequest::Production {
            command_name: "Train".into(),
            template_name: "Worker".into(),
            player_id: 0,
            producer_ids: vec![1],
            source: CommandSourceType::FromUser,
        },
        input_provenance: HostControlBarInputProvenance::PhysicalWindowMouseInput,
    };
    let mut keys = HashSet::from([Key::Named(NamedKey::Shift)]);
    let shifted = CapturedBarInput::new(published.clone(), &keys);
    keys.insert(Key::Named(NamedKey::Control));
    let full = CapturedBarInput::new(published.clone(), &keys);
    keys.clear();
    let single = CapturedBarInput::new(published.clone(), &keys);
    assert_eq!(
        [shifted.quantity, full.quantity, single.quantity],
        [5, 9, 1]
    );
    assert_eq!(shifted.published, published);
}

#[test]
fn popup_pause_ownership_releases_only_the_pause_it_created() {
    // pause -> nonpause: replacement releases the popup-owned pause.
    let paused_popup = resolve_popup_pause_transition(false, false, true, false);
    assert_eq!(
        paused_popup,
        PopupPauseTransition {
            popup_pause_owned: true,
            set_paused: Some(true),
        }
    );
    assert_eq!(
        resolve_popup_pause_transition(true, true, false, false),
        PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: Some(false),
        }
    );

    // nonpause -> pause: only the newer pause becomes host-owned.
    assert_eq!(
        resolve_popup_pause_transition(false, false, false, false),
        PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: None,
        }
    );
    assert_eq!(
        resolve_popup_pause_transition(false, false, true, false),
        paused_popup
    );

    // An acknowledgement/replacement while another owner has paused the
    // match clears Main's stale popup marker but never resumes that owner.
    assert_eq!(
        resolve_popup_pause_transition(true, true, false, true),
        PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: None,
        }
    );
    assert_eq!(
        resolve_popup_pause_transition(false, true, false, true),
        PopupPauseTransition {
            popup_pause_owned: false,
            set_paused: None,
        }
    );
}

#[test]
fn paused_bridge_accepts_only_popup_acknowledgement() {
    assert!(host_control_bar_request_allowed_in_state(
        false,
        true,
        &HostControlBarRequest::DismissInGamePopupMessage {
            popup_generation: 17,
        },
    ));
    assert!(
        !host_control_bar_request_allowed_in_state(
            false,
            true,
            &HostControlBarRequest::CancelStructurePlacement,
        ),
        "paused state must not admit world-mutating Control Bar work"
    );
    assert!(host_control_bar_request_allowed_in_state(
        true,
        false,
        &HostControlBarRequest::CancelStructurePlacement,
    ));
}

#[test]
fn physical_evidence_latch_keeps_offline_product_scope() {
    // The acceptance latch is narrower than command delivery: only
    // physical input during an offline product match may promote it.
    use crate::game_logic::GameMode;
    assert!(host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Skirmish
    )));
    assert!(host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::SinglePlayer
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Multiplayer
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Lan
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Internet
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Replay
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
        GameMode::Shell
    )));
    assert!(!host_control_bar_bridge_is_offline_product_mode(None));
}

#[test]
fn popup_acknowledgements_require_the_current_live_generation() {
    const POPUP_A: usize = 71;
    const POPUP_B: usize = 72;

    assert!(popup_acknowledgement_matches_active_generation(
        Some(POPUP_B),
        POPUP_B
    ));
    assert!(
        !popup_acknowledgement_matches_active_generation(Some(POPUP_B), POPUP_A),
        "a delayed acknowledgement for replacement A must not consume B"
    );
    assert!(
        !popup_acknowledgement_matches_active_generation(Some(POPUP_B), 0),
        "zero is an explicit fail-closed no-popup identity"
    );
    assert!(
        !popup_acknowledgement_matches_active_generation(None, POPUP_B),
        "a world reset/replacement has no retained popup to dismiss"
    );
}

#[test]
fn fire_weapon_slots_are_explicit_and_fail_closed() {
    use crate::command_system::WeaponSlot;

    assert_eq!(parse_weapon_slot(Some(0)), Some(WeaponSlot::Primary));
    assert_eq!(parse_weapon_slot(Some(1)), Some(WeaponSlot::Secondary));
    assert_eq!(parse_weapon_slot(Some(2)), Some(WeaponSlot::Tertiary));
    assert_eq!(parse_weapon_slot(Some(3)), None);
    assert_eq!(parse_weapon_slot(None), None);
}

#[test]
fn fire_weapon_target_arm_retains_parsed_shot_limit_and_options() {
    let options = 0x0000_0001 | 0x0000_0002 | 0x0000_0100;
    assert_eq!(
        generic_target_action(
            LegacyCommandType::DoAttackObject,
            "Command_ChinaJetMIGFireNapalmMissile",
            Some(0),
            options,
            Some(1),
        ),
        Ok(TargetAction::Weapon(PendingWeaponCommand {
            weapon_slot: crate::command_system::WeaponSlot::Primary,
            max_shots_to_fire: 1,
            options,
        },))
    );
    assert!(
        generic_target_action(
            LegacyCommandType::DoAttackObject,
            "Command_ChinaJetMIGFireNapalmMissile",
            Some(0),
            options,
            None,
        )
        .is_err()
    );
}

#[test]
fn retail_disarm_mines_option_is_typed_without_a_button_name_authority() {
    const USES_MINE_CLEARING_WEAPONSET: u32 = 0x0020_0000;
    // Command_DisarmMinesAtPosition: NEED_TARGET_POS | OK_FOR_MULTI_SELECT
    // | USES_MINE_CLEARING_WEAPONSET.  The generic DoWeapon translation
    // deliberately keys off the parsed option, not this string.
    let retail = generic_target_action(
        LegacyCommandType::DoAttackObject,
        "Command_DisarmMinesAtPosition",
        Some(0),
        0x0000_0120 | USES_MINE_CLEARING_WEAPONSET,
        Some(-1),
    )
    .expect("retail mine button translates");
    let TargetAction::Weapon(retail_weapon) = retail else {
        panic!("retail mine button must remain an ordinary FIRE_WEAPON");
    };
    assert!(retail_weapon.uses_mine_clearing_weapon_set());

    let spoofed_name_without_option = generic_target_action(
        LegacyCommandType::DoAttackObject,
        "Command_DisarmMinesAtPosition",
        Some(0),
        0x0000_0120,
        Some(-1),
    )
    .expect("ordinary FIRE_WEAPON translates");
    let TargetAction::Weapon(ordinary_weapon) = spoofed_name_without_option else {
        panic!("ordinary FIRE_WEAPON remains a weapon command");
    };
    assert!(
        !ordinary_weapon.uses_mine_clearing_weapon_set(),
        "a button spelling cannot authorise mine-clearing detail"
    );
}

#[test]
fn battle_plan_options_require_one_retail_choice() {
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
    use crate::command_system::SpecialPowerType;

    assert_eq!(
        battle_plan_from_options(Options::OPTION_ONE.bits()),
        Some(SpecialPowerType::BattlePlanBombardment)
    );
    assert_eq!(
        battle_plan_from_options(Options::OPTION_TWO.bits()),
        Some(SpecialPowerType::BattlePlanHoldTheLine)
    );
    assert_eq!(
        battle_plan_from_options(Options::OPTION_THREE.bits()),
        Some(SpecialPowerType::BattlePlanSearchAndDestroy)
    );
    assert_eq!(
        battle_plan_from_options(Options::OPTION_ONE.bits() | Options::OPTION_TWO.bits()),
        None
    );
}

#[test]
fn direct_legacy_commands_stay_typed_and_switch_weapons_keeps_its_slot() {
    use crate::command_system::CommandType as HostCommandType;

    assert!(matches!(
        direct_action(LegacyCommandType::Exit, "Command_TransportExit", None),
        Ok(DirectAction::Queue(HostCommandType::Exit))
    ));
    assert!(matches!(
        direct_action(LegacyCommandType::Evacuate, "Command_Evacuate", None),
        Ok(DirectAction::Queue(HostCommandType::Evacuate))
    ));
    assert!(matches!(
        direct_action(
            LegacyCommandType::ExecuteRailedTransport,
            "Command_ExecuteRailedTransport",
            None,
        ),
        Ok(DirectAction::Queue(HostCommandType::ExecuteRailedTransport))
    ));
    assert!(matches!(
        direct_action(
            LegacyCommandType::InternetHack,
            "Command_ChinaInfantryHackerInternetHack",
            None,
        ),
        Ok(DirectAction::Queue(HostCommandType::HackInternet))
    ));
    assert!(matches!(
        direct_action(
            LegacyCommandType::ToggleOvercharge,
            "Command_Overcharge",
            None,
        ),
        Ok(DirectAction::Queue(HostCommandType::ToggleOvercharge))
    ));
    assert!(matches!(
        direct_action(LegacyCommandType::DoStop, "Command_Stop", None),
        Ok(DirectAction::Queue(HostCommandType::Stop))
    ));
    assert!(matches!(
        direct_action(LegacyCommandType::MetaDeploy, "Command_Deploy", None),
        Ok(DirectAction::Queue(HostCommandType::Deploy))
    ));
    assert!(matches!(
        direct_action(LegacyCommandType::DoCheer, "Command_Cheer", None),
        Ok(DirectAction::Queue(HostCommandType::Cheer))
    ));
    assert!(matches!(
        direct_action(LegacyCommandType::Sell, "Command_Sell", None),
        Ok(DirectAction::Queue(HostCommandType::Sell { .. }))
    ));
    assert!(matches!(
        direct_action(
            LegacyCommandType::SwitchWeapons,
            "Command_SetDemoTrapManualDetonation",
            Some(2),
        ),
        Ok(DirectAction::Queue(HostCommandType::SwitchWeapons {
            slot: 2
        }))
    ));
    assert!(
        direct_action(
            LegacyCommandType::SwitchWeapons,
            "Command_SetDemoTrapManualDetonation",
            Some(3),
        )
        .is_err()
    );
}

#[test]
fn ambiguous_legacy_target_aliases_require_exact_retail_button_keys() {
    assert_eq!(
        target_unit_ability(LegacyCommandType::Enter, "Command_GLAInfantryHijack",),
        Some(PendingUnitAbility::Hijack)
    );
    assert_eq!(
        target_unit_ability(LegacyCommandType::Enter, "Command_SabotageBuilding",),
        Some(PendingUnitAbility::Sabotage)
    );
    assert_eq!(
        target_unit_ability(
            LegacyCommandType::ConvertToCarBomb,
            "Command_GLAInfantryTerroristMakeCarBomb",
        ),
        Some(PendingUnitAbility::ConvertToCarbomb)
    );

    assert!(
        generic_target_action(LegacyCommandType::Enter, "Command_Enter", None, 0, None,).is_err()
    );
    assert!(
        generic_target_action(
            LegacyCommandType::Enter,
            "Command-GLAInfantryHijack",
            None,
            0,
            None,
        )
        .is_err()
    );
    assert!(
        direct_action(
            LegacyCommandType::ConvertToCarBomb,
            "Command_ConvertToCarBomb",
            None,
        )
        .is_err()
    );
}

#[test]
fn target_buttons_translate_without_name_based_ui_fallback() {
    assert!(matches!(
        generic_target_action(
            LegacyCommandType::DoAttackMoveTo,
            "Command_AttackMove",
            None,
            0,
            None,
        ),
        Ok(TargetAction::AttackMove)
    ));
    assert!(matches!(
        generic_target_action(
            LegacyCommandType::DoGuardPosition,
            "Command_GuardFlyingUnitsOnly",
            None,
            0,
            None,
        ),
        Ok(TargetAction::Guard(
            crate::game_logic::GuardMode::FlyingUnitsOnly
        ))
    ));
    assert!(matches!(
        generic_target_action(
            LegacyCommandType::SetRallyPoint,
            "Command_SetRallyPoint",
            None,
            0,
            None,
        ),
        Ok(TargetAction::SetRallyPoint)
    ));
    assert!(matches!(
        generic_target_action(
            LegacyCommandType::CombatDropAtLocation,
            "Command_CombatDrop",
            None,
            // Exact parsed retail Command_CombatDrop options:
            // enemy | neutral | ally | position | multi-select | context.
            0x0000_0327,
            None,
        ),
        Ok(TargetAction::CombatDrop(PendingCombatDropCommand {
            options: 0x0000_0327,
        }))
    ));
    assert!(matches!(
        generic_target_action(
            LegacyCommandType::PlaceBeacon,
            "Command_PlaceBeacon",
            None,
            0,
            None,
        ),
        Ok(TargetAction::PlaceBeacon)
    ));
}

#[test]
fn targetless_fire_weapon_translates_to_do_weapon_none() {
    // C++ ControlBarCommandProcessing.cpp:799-808: targetless FIRE_WEAPON
    // (e.g. Command_BombTruckDetonateNow, Command_DetonateFakeBuilding,
    // Command_DetonateConvoyTruckNuke, Slth_Command_BattleBusBuildSlthTrap)
    // emits MSG_DO_WEAPON(slot, maxShotsToFire).
    assert_eq!(
        targetless_weapon_command(Some(0), Some(1)),
        Ok(crate::command_system::CommandType::DoWeapon {
            weapon_slot: crate::command_system::WeaponSlot::Primary,
            max_shots_to_fire: 1,
            target: crate::command_system::WeaponTarget::None,
        })
    );
    assert_eq!(
        targetless_weapon_command(Some(1), Some(-1)),
        Ok(crate::command_system::CommandType::DoWeapon {
            weapon_slot: crate::command_system::WeaponSlot::Secondary,
            max_shots_to_fire: -1,
            target: crate::command_system::WeaponTarget::None,
        })
    );
    assert!(targetless_weapon_command(None, Some(1)).is_err());
    assert!(targetless_weapon_command(Some(0), None).is_err());
}

#[test]
fn queue_cancel_uses_production_id_or_index_not_template() {
    // C++ ControlBarCommandProcessing.cpp:466-479 cancels by productionID
    // from the clicked queue slot, not first-match-by-template.
    assert_eq!(resolve_host_queue_cancel_index(1, 0, 3), Some(1));
    assert_eq!(resolve_host_queue_cancel_index(0, 2, 3), Some(2));
    assert_eq!(resolve_host_queue_cancel_index(17, 1, 3), Some(1));
    assert_eq!(resolve_host_queue_cancel_index(0, 5, 3), None);
    assert_eq!(resolve_host_queue_cancel_index(9, 5, 3), None);
}

#[test]
fn bar_selection_uses_any_visible_duplicate_and_keeps_first_click_order() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("BarVehicle");
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(100.0);
    logic
        .definitions
        .templates
        .insert(template.name.clone(), template);
    let first = logic
        .create_object("BarVehicle", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut visible = frame.objects.by_id(first).unwrap().clone();
    visible.team = frame.local_team();
    visible.selection.selectable = true;
    visible.selection.unselectable = false;
    visible.drawable_hidden = false;
    let mut hidden = visible.clone();
    hidden.drawable_hidden = true;
    let mut second = visible.clone();
    second.id = ObjectId(first.0 + 1);
    let id = second.id;
    let mut hidden_only = hidden.clone();
    hidden_only.id = ObjectId(first.0 + 2);
    frame.objects.clear();
    frame.objects.extend([hidden, visible, second, hidden_only]);
    let clicks = [id.0, first.0 + 2, first.0, id.0, first.0 + 3];
    assert_eq!(selectable_units(&frame, &clicks), [id, first]);
    assert_eq!(selectable_units(&frame, &[first.0]), [first]);
}
