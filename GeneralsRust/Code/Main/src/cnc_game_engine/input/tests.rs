#[cfg(test)]
mod tests {
    use super::{CnCGameEngine, WorldMouseAction, world_mouse_action};
    use winit::event::MouseButton;
    use winit::keyboard::{KeyCode, PhysicalKey};

    #[test]
    fn open_chat_escape_owns_the_key_with_or_without_pending_placement() {
        use crate::ui::KeyCode as UiKey;
        use crate::ui::{ChatPanel, Screen, UIManager};
        for placement_pending in [false, true] {
            let mut ui = UIManager::new(1024, 768);
            ui.transition_to_screen(Screen::GameHUD);
            assert!(matches!(
                ui.pop_event(),
                Some(crate::ui::UIEvent::PlayGuiClick)
            ));
            if placement_pending {
                ui.game_hud_mut()
                    .construction_panel
                    .arm_structure_placement_with_facts(
                        "AmericaBarracks".into(),
                        0.0,
                        (30.0, 30.0),
                    );
            }
            let mut chat = ChatPanel::new();
            chat.open();
            let consumed = super::route_host_ui_key(&mut ui, UiKey::Escape, chat.is_open(), true);
            // This is the actual host arbitration used before mapped key handling.
            if !consumed {
                assert!(chat.press_key(UiKey::Escape));
            }
            assert!(
                !chat.is_open(),
                "focused chat must close instead of pausing the game"
            );
            assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
            assert!(
                ui.pop_event().is_none(),
                "chat Escape must not queue a pause or placement cancel"
            );
            assert_eq!(
                ui.game_hud()
                    .construction_panel
                    .pending_structure_placement()
                    .is_some(),
                placement_pending
            );
        }
    }

    #[test]
    fn closed_chat_escape_retains_cpp_disabled_input_options_exception() {
        use crate::ui::{Screen, UIManager};
        let mut ui = UIManager::new(1024, 768);
        ui.transition_to_screen(Screen::GameHUD);
        assert!(!super::route_host_ui_key(
            &mut ui,
            crate::ui::KeyCode::Escape,
            false,
            false
        ));
        assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
    }

    #[test]
    fn escape_keeps_placement_cancel_and_options_back_on_their_ui_owner() {
        use crate::ui::{KeyCode as UiKey, Screen, UIEvent, UIManager};
        let mut ui = UIManager::new(1024, 768);
        ui.transition_to_screen(Screen::GameHUD);
        while ui.pop_event().is_some() {}
        ui.game_hud_mut()
            .construction_panel
            .arm_structure_placement_with_facts("AmericaBarracks".into(), 0.0, (30.0, 30.0));
        assert!(super::route_host_ui_key(
            &mut ui,
            UiKey::Escape,
            false,
            true
        ));
        assert_eq!(ui.current_screen(), Some(Screen::GameHUD));
        assert!(matches!(
            ui.pop_event(),
            Some(UIEvent::CancelStructurePlacement)
        ));
        assert!(ui.pop_event().is_none());

        for underlying in [Screen::GameHUD, Screen::PauseMenu] {
            ui.transition_to_screen(underlying);
            ui.transition_to_screen(Screen::Options);
            while ui.pop_event().is_some() {}
            assert!(super::route_host_ui_key(
                &mut ui,
                UiKey::Escape,
                false,
                true
            ));
            assert_eq!(ui.current_screen(), Some(underlying));
        }
    }

    #[test]
    fn ordinary_escape_defers_to_authoritative_options_instead_of_ui_only_pause() {
        use crate::ui::{KeyCode as UiKey, Screen, UIManager};
        for screen in [Screen::GameHUD, Screen::PauseMenu] {
            for input_enabled in [false, true] {
                let mut ui = UIManager::new(1024, 768);
                ui.transition_to_screen(screen);
                while ui.pop_event().is_some() {}
                // The real OS path calls the mapped OPTIONS handler only
                // when this arbitration declines the key. C++ QuitMenu,
                // rather than a UI-only screen change, owns offline pause.
                assert!(!super::route_host_ui_key(
                    &mut ui,
                    UiKey::Escape,
                    false,
                    input_enabled,
                ));
                assert_eq!(ui.current_screen(), Some(screen));
                assert!(ui.pop_event().is_none());
            }
        }
    }

    #[test]
    fn focus_transitions_release_camera_keys_and_modifiers_for_only_the_owner() {
        use super::{
            Event, HashSet, Key, NamedKey, WindowEvent, owned_focus_change, release_held_keys,
        };
        let window = winit::window::WindowId::from(1);
        let other_window = winit::window::WindowId::from(2);
        let held = HashSet::from([
            Key::Named(NamedKey::ArrowUp),
            Key::Named(NamedKey::Control),
            Key::Named(NamedKey::Shift),
            Key::Named(NamedKey::Alt),
        ]);
        for focused in [false, true] {
            let mut keys = held.clone();
            let event = Event::WindowEvent {
                window_id: window,
                event: WindowEvent::Focused(focused),
            };
            assert_eq!(owned_focus_change(&event, other_window), None);
            assert_eq!(owned_focus_change(&Event::AboutToWait, window), None);
            assert_eq!(owned_focus_change(&event, window), Some(focused));
            let mut latches = [true; 6];
            release_held_keys(&mut keys, latches.each_mut());
            assert_eq!(latches, [false; 6]);
            assert!(
                keys.is_empty(),
                "focus={focused} must release all held keys"
            );
        }
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn focus_loss_drops_mouse_capture_without_a_release_or_double_click() {
        use game_client::input::mouse::{MouseButton as Button, MouseState};

        let mut mouse = MouseState::new();
        let now = crate::platform::MonotonicInstant::now();
        let buttons = [Button::Left, Button::Right, Button::Middle];
        mouse.update_position(40., 90.);
        mouse.set_captured(true);
        for button in buttons {
            mouse.update_button(button, true, now);
        }
        mouse.update_position(100., 180.);
        assert!(mouse.is_dragging());
        super::cancel_mouse_device_capture(&mut mouse);
        assert!(!mouse.is_captured());
        assert!(!mouse.is_dragging());
        assert_eq!(mouse.position(), (100., 180.));
        assert_eq!(mouse.raw_delta(), (0., 0.));
        for button in buttons {
            assert!(!mouse.is_button_down(button));
            assert!(!mouse.is_button_just_released(button));
            assert_eq!(mouse.click_count(button), 0);
            assert!(!mouse.update_button(button, false, now));
            assert!(mouse.update_button(button, true, now));
            assert_eq!(mouse.click_count(button), 1);
        }
    }

    #[test]
    fn remapped_keypad_keys_do_not_start_camera_motion() {
        use super::super::hotkeys::{HeldAction, keypad_camera_fallback};
        for (code, action, hold) in [
            (
                KeyCode::Numpad4,
                "BEGIN_CAMERA_ROTATE_LEFT",
                HeldAction::RotateLeft,
            ),
            (
                KeyCode::Numpad6,
                "BEGIN_CAMERA_ROTATE_RIGHT",
                HeldAction::RotateRight,
            ),
            (KeyCode::Numpad8, "BEGIN_CAMERA_ZOOM_IN", HeldAction::ZoomIn),
            (
                KeyCode::Numpad2,
                "BEGIN_CAMERA_ZOOM_OUT",
                HeldAction::ZoomOut,
            ),
        ] {
            let key = PhysicalKey::Code(code);
            assert_eq!(keypad_camera_fallback(&key, |_| false), Some(hold));
            assert_eq!(keypad_camera_fallback(&key, |name| name == action), None);
        }
        for code in [KeyCode::Digit4, KeyCode::Numpad5, KeyCode::KeyA] {
            assert_eq!(
                keypad_camera_fallback(&PhysicalKey::Code(code), |_| false),
                None
            );
        }
    }

    #[test]
    fn camera_slot_one_and_chat_bypass_the_global_debug_key() {
        use crate::ui::{KeyCode as UiKey, Screen, UIManager};
        let mut ui = UIManager::new(1024, 768);
        for screen in [Screen::GameHUD, Screen::PauseMenu] {
            ui.transition_to_screen(screen);
            assert!(!super::route_host_ui_key(&mut ui, UiKey::F1, false, true));
        }
        ui.transition_to_screen(Screen::MainMenu);
        assert!(!super::route_host_ui_key(&mut ui, UiKey::F1, true, true));
        assert!(super::route_host_ui_key(&mut ui, UiKey::F1, false, true));
    }

    #[test]
    fn physical_release_preserves_other_shift_and_ends_the_original_remapped_hold() {
        use super::super::hotkeys::HeldAction;
        use super::{Key, KeyPress, KeyRelease, NamedKey, PhysicalPresses, finish_key_press};
        let shift = Key::Named(NamedKey::Shift);
        let letter = Key::Character("A".into());
        let mut keys = super::HashSet::from([shift.clone(), letter.clone()]);
        let mut presses = PhysicalPresses::new();
        let code = PhysicalKey::Code;
        for side in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            presses.insert(
                code(side),
                KeyPress {
                    logical: Some(shift.clone()),
                    release: KeyRelease::None,
                },
            );
        }
        presses.insert(
            code(KeyCode::KeyA),
            KeyPress {
                logical: Some(letter),
                release: KeyRelease::Hold(HeldAction::ForceMove),
            },
        );
        finish_key_press(&mut presses, &mut keys, &code(KeyCode::ShiftLeft));
        assert!(keys.contains(&shift));
        finish_key_press(&mut presses, &mut keys, &code(KeyCode::ShiftRight));
        assert!(!keys.contains(&shift));
        // The OS can now report lowercase a, but it is the same key.
        let press = finish_key_press(&mut presses, &mut keys, &code(KeyCode::KeyA)).unwrap();
        assert_eq!(press.release, KeyRelease::Hold(HeldAction::ForceMove));
        assert!(keys.is_empty());
        assert!(finish_key_press(&mut presses, &mut keys, &code(KeyCode::KeyA)).is_none());
    }

    #[test]
    fn number_row_release_cannot_clear_a_keypad_hold_after_shift_changes() {
        use super::{Key, KeyPress, KeyRelease, PhysicalPresses, finish_key_press};
        let digit = Key::Character("1".into());
        let row = PhysicalKey::Code(KeyCode::Digit1);
        let keypad = PhysicalKey::Code(KeyCode::Numpad1);
        let mut keys = super::HashSet::from([digit.clone()]);
        let mut presses = PhysicalPresses::from([
            (
                row,
                KeyPress {
                    logical: None,
                    release: KeyRelease::None,
                },
            ),
            (
                keypad,
                KeyPress {
                    logical: Some(digit.clone()),
                    release: KeyRelease::Hud,
                },
            ),
        ]);
        // The number row was consumed by a control group. Its release might
        // now read "!", but only the original physical key identifies it.
        let up = finish_key_press(&mut presses, &mut keys, &row).unwrap();
        assert_eq!(up.release, KeyRelease::None);
        assert!(keys.contains(&digit));
        let up = finish_key_press(&mut presses, &mut keys, &keypad).unwrap();
        assert_eq!(up.logical, Some(digit));
        assert!(keys.is_empty() && presses.is_empty());
    }

    #[test]
    fn captured_and_abandoned_releases_cannot_dispatch_a_hud_or_mapped_order() {
        use super::{KeyPress, KeyRelease, PhysicalPresses, finish_key_press};
        let mut keys = super::HashSet::new();
        let key = PhysicalKey::Code(KeyCode::KeyQ);
        let mut presses = PhysicalPresses::new();
        presses.insert(
            key,
            KeyPress {
                logical: None,
                release: KeyRelease::None,
            },
        );
        assert_eq!(
            finish_key_press(&mut presses, &mut keys, &key)
                .unwrap()
                .release,
            KeyRelease::None
        );
        presses.insert(
            key,
            KeyPress {
                logical: None,
                release: KeyRelease::Command("OPTIONS".into()),
            },
        );
        presses.clear();
        assert!(finish_key_press(&mut presses, &mut keys, &key).is_none());
    }

    #[test]
    fn held_key_repeats_and_chat_cannot_start_camera_or_hud_commands() {
        for enabled in [true, false] {
            for chat in [true, false] {
                assert!(!super::allow_gameplay_key(enabled, chat, true));
            }
        }
        assert!(!super::allow_gameplay_key(true, true, false));
        assert!(!super::allow_gameplay_key(false, false, false));
        assert!(super::allow_gameplay_key(true, false, false));
    }

    #[test]
    fn alternate_mouse_preserves_cpp_world_button_roles_and_lmb_targeting_priority() {
        // C++ CommandXlat/SelectionXlat: classic mode gives LMB the context
        // route and RMB cancel/deselect; Alternate Mouse restores the modern
        // LMB-select/RMB-context layout.  Place/GUI targeting remains LMB.
        assert_eq!(
            world_mouse_action(MouseButton::Left, false, false),
            Some(WorldMouseAction::ContextCommand)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Right, false, false),
            Some(WorldMouseAction::CancelOrDeselect)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, true, false),
            Some(WorldMouseAction::Selection)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Right, true, false),
            Some(WorldMouseAction::ContextCommand)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, false, true),
            Some(WorldMouseAction::Targeting)
        );
        assert_eq!(
            world_mouse_action(MouseButton::Left, true, true),
            Some(WorldMouseAction::Targeting)
        );
    }

    #[test]
    fn control_groups_use_physical_number_row_not_shifted_text_or_numpad() {
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Digit0,
            )),
            Some(0)
        );
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Digit1,
            )),
            Some(1)
        );
        assert_eq!(
            CnCGameEngine::control_group_from_physical_number_row(&PhysicalKey::Code(
                KeyCode::Numpad1,
            )),
            None,
            "retail CommandMap only binds KEY_1, never KEY_KP1"
        );
    }

    #[test]
    fn quit_menu_destroys_world_left_click() {
        assert!(!super::selection_hud::world_lmb_selection_allowed(true));
    }
}
