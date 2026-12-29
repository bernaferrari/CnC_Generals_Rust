use super::{
    disabled_input_command_map_is_system, fallback_gameplay_key, os_key_to_command_map_vk,
};
use winit::keyboard::{Key, KeyCode, PhysicalKey};

#[test]
fn alt_selection_chords_distinguish_modifiers_even_on_uppercase_layouts() {
    use super::{AltShortcut::*, alt_shortcut};
    let h = 'h';
    let t = 'T';
    assert_eq!(alt_shortcut(h, false, false), Some(HealthBars));
    assert_eq!(alt_shortcut(h, true, false), Some(Gathering));
    assert_eq!(alt_shortcut(t, true, false), Some(Attacking));
    assert_eq!(alt_shortcut(t, true, true), Some(TrackSelection));
    assert_eq!(alt_shortcut(t, false, true), None);
}

#[test]
fn alt_z_clears_waypoints_on_the_physical_key_with_or_without_shift() {
    use super::{AltShortcut, alt_shortcut};
    let key = fallback_gameplay_key(
        &Key::Character("y".into()),
        Some(&PhysicalKey::Code(KeyCode::KeyZ)),
    );
    let Key::Character(letter) = key else {
        panic!("expected a physical letter")
    };
    for shift in [false, true] {
        let key = letter.chars().next().unwrap();
        assert_eq!(
            alt_shortcut(key, false, shift),
            Some(AltShortcut::ClearWaypoints)
        );
        assert_eq!(alt_shortcut(key, true, shift), None);
    }
}

#[test]
fn unit_buttons_leave_control_chords_and_single_use_shift_chords_unclaimed() {
    use super::{ModifierKeys, unit_button};
    for shift in [false, true] {
        let plain = ModifierKeys {
            shift,
            ..Default::default()
        };
        let alt = ModifierKeys { alt: true, ..plain };
        assert_eq!(unit_button('r', plain), Some("Command_Repair"));
        assert_eq!(unit_button('r', alt), Some("Command_ReturnToBase"));
        assert_eq!(unit_button('c', alt), Some("Command_CombatDrop"));
        assert_eq!(unit_button('s', plain), None);
        assert_eq!(unit_button('s', alt), Some("Command_AttitudeSleep"));
        for key in ['s', 'r', 'c', 'v'] {
            assert_eq!(
                unit_button(
                    key,
                    ModifierKeys {
                        ctrl: true,
                        ..plain
                    }
                ),
                None
            );
            assert_eq!(unit_button(key, ModifierKeys { ctrl: true, ..alt }), None);
        }
        assert_eq!(
            unit_button('c', plain),
            (!shift).then_some("Command_CaptureBuilding")
        );
        assert_eq!(
            unit_button('v', plain),
            (!shift).then_some("Command_DoSpecialPower")
        );
    }
}

#[test]
fn delete_shortcut_only_cancels_production_outside_queue_mode() {
    use super::{ProductionCancel, delete_shortcut};
    assert_eq!(delete_shortcut(false, false), Some(ProductionCancel::Head));
    assert_eq!(delete_shortcut(true, false), Some(ProductionCancel::All));
    for ctrl in [false, true] {
        assert_eq!(delete_shortcut(ctrl, true), None);
    }
}

#[test]
fn modern_group_center_keeps_the_squad_in_view_when_a_scout_splits_off() {
    use glam::Vec3;
    let squad = vec![-Vec3::X * 10., Vec3::X * 10., Vec3::Z * 1000.];
    assert_eq!(super::modern_group_center(squad, 100.), Some(Vec3::ZERO));
    assert_eq!(super::modern_group_center(vec![Vec3::NAN], 100.), None);
}

#[test]
fn modern_group_center_never_jumps_between_two_distant_wings() {
    use glam::Vec3;
    let wings = vec![Vec3::X * 1000., Vec3::ZERO];
    assert_eq!(super::modern_group_center(wings, 100.), Some(Vec3::ZERO));
}

#[test]
fn modern_group_shortcuts_preserve_selection_and_squads_when_members_are_unavailable() {
    use super::{GroupRecall, modern_group_assignment, modern_group_recall};
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Other", false));
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.).add_kind_of(KindOf::Selectable);
    world.definitions.templates.insert(unit.name.clone(), unit);
    let [lead, wing, passenger, enemy] = [0, 0, 0, 1].map(|owner| {
        world
            .create_object_for_player("Scout", owner, glam::Vec3::ZERO)
            .unwrap()
    });
    world.host_object_mut(passenger).unwrap().transit.contained_by = Some(wing);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let squad = [wing, passenger, lead, enemy, wing];
    let visible = [wing, lead];
    assert_eq!(modern_group_assignment(&frame, &[]), Some(vec![]));
    assert_eq!(modern_group_assignment(&frame, &[enemy, passenger]), None);
    assert_eq!(
        modern_group_assignment(&frame, &squad),
        Some(visible.to_vec())
    );

    assert_eq!(
        modern_group_recall(&frame, &[], &visible, false),
        GroupRecall::Unavailable
    );
    assert_eq!(
        modern_group_recall(&frame, &[enemy, passenger], &visible, true),
        GroupRecall::Unavailable
    );
    assert_eq!(
        modern_group_recall(&frame, &squad, &[lead], false),
        GroupRecall::SelectMembers(visible.to_vec())
    );
    assert_eq!(
        modern_group_recall(&frame, &squad, &visible, true),
        GroupRecall::Focus(visible.to_vec())
    );
    assert_eq!(
        modern_group_recall(&frame, &visible, &[lead], true),
        GroupRecall::SelectTeam
    );
    assert_eq!(
        modern_group_recall(&frame, &visible, &visible, false),
        GroupRecall::SelectTeam
    );
}

#[test]
fn modern_control_groups_only_change_ctrl_shift_number() {
    use super::{ControlGroupAction::*, control_group_action};
    for modern in [false, true] {
        assert_eq!(control_group_action(modern, false, false, false), Select);
        assert_eq!(control_group_action(modern, false, false, true), View);
        assert_eq!(
            control_group_action(modern, false, true, false),
            AddToSelection
        );
        assert_eq!(
            control_group_action(modern, false, true, true),
            AddToSelection
        );
        assert_eq!(control_group_action(modern, true, false, false), Assign);
        assert_eq!(control_group_action(modern, true, false, true), Assign);
        assert_eq!(control_group_action(modern, true, true, true), Assign);
        assert_eq!(
            control_group_action(modern, true, true, false),
            if modern { Reinforce } else { Assign }
        );
    }
}

#[test]
fn disabled_input_passthrough_is_limited_to_system_metas() {
    assert!(disabled_input_command_map_is_system("OPTIONS"));
    assert!(disabled_input_command_map_is_system("clear_game_data"));
    assert!(!disabled_input_command_map_is_system("STOP"));
    assert!(!disabled_input_command_map_is_system("CAMERA_RESET"));
    assert!(!disabled_input_command_map_is_system("SELECT_ALL"));
}

#[test]
fn os_key_maps_numpad_and_oem_punctuation_to_command_map_vks() {
    let kp5 = PhysicalKey::Code(KeyCode::Numpad5);
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("5".into()), Some(&kp5)),
        Some(0x65),
        "Numpad5 is KEY_KP5, not KEY_5"
    );
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("5".into()), None),
        Some(0x35),
        "logical 5 without physical stays KEY_5"
    );
    let comma = PhysicalKey::Code(KeyCode::Comma);
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character(",".into()), Some(&comma)),
        Some(0xBC)
    );
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("-".into()), None),
        Some(0xBD)
    );
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("[".into()), None),
        Some(0xDB)
    );
}

#[test]
fn command_map_letters_follow_retail_physical_keys_across_layouts() {
    let physical_a = PhysicalKey::Code(KeyCode::KeyA);
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("q".into()), Some(&physical_a)),
        Some(b'A' as u32),
        "retail KEY_A is the physical DirectInput key, regardless of the typed character"
    );
    let physical_one = PhysicalKey::Code(KeyCode::Digit1);
    assert_eq!(
        os_key_to_command_map_vk(&Key::Character("&".into()), Some(&physical_one)),
        Some(b'1' as u32),
        "retail KEY_1 is the number-row scan code"
    );
}

#[test]
fn fallback_gameplay_orders_follow_physical_keys_but_text_stays_logical() {
    let typed = Key::Character("d".into());
    let physical_stop = PhysicalKey::Code(KeyCode::KeyS);
    assert_eq!(
        fallback_gameplay_key(&typed, Some(&physical_stop)),
        Key::Character("S".into()),
        "retail DIK_S must dispatch Stop rather than the typed D/Deploy fallback"
    );
    assert_eq!(typed, Key::Character("d".into()));
    assert_eq!(fallback_gameplay_key(&typed, None), typed);

    let typed_digit = Key::Character("&".into());
    let physical_one = PhysicalKey::Code(KeyCode::Digit1);
    assert_eq!(
        fallback_gameplay_key(&typed_digit, Some(&physical_one)),
        Key::Character("1".into()),
        "number-row control groups use KEY_1 even when the layout types '&'"
    );
    let numpad_five = PhysicalKey::Code(KeyCode::Numpad5);
    assert_eq!(
        fallback_gameplay_key(&Key::Character("5".into()), Some(&numpad_five)),
        Key::Character("5".into()),
        "numpad remains a separate CommandMap key"
    );
}

#[test]
fn command_map_view_slot_parses_save_and_view() {
    assert_eq!(
        super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW1"),
        Some(0)
    );
    assert_eq!(
        super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW8"),
        Some(7)
    );
    assert_eq!(
        super::command_map_view_slot("VIEW_VIEW", "VIEW_VIEW4"),
        Some(3)
    );
    assert_eq!(
        super::command_map_view_slot("VIEW_VIEW", "VIEW_LAST_RADAR_EVENT"),
        None
    );
    assert_eq!(
        super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW9"),
        None
    );
    assert_eq!(
        super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW0"),
        None
    );
    assert_eq!(super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW"), None);
}
