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
            Event, HashSet, Key, NamedKey, WindowEvent, reset_pressed_keys_for_focus_event,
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
            reset_pressed_keys_for_focus_event(&mut keys, &event, other_window);
            assert_eq!(keys, held);
            reset_pressed_keys_for_focus_event(&mut keys, &Event::AboutToWait, window);
            assert_eq!(keys, held);
            reset_pressed_keys_for_focus_event(&mut keys, &event, window);
            assert!(
                keys.is_empty(),
                "focus={focused} must release all held keys"
            );
        }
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
